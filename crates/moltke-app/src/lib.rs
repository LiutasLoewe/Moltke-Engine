use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use moltke_core::{
    CommandAction, CountryId, CountryTag, EdgeId, FixedStepClock, MapEdge, MapGraph, MapNode,
    PlayerId, Position3, ProvinceId, QueuedCommand, Simulation, Tick,
};
use moltke_presentation::{
    MapModeDefinition, MapModeId, MapRenderSnapshot, NodeStyle, TooltipNode, UiDataView, UiField,
    UiValue,
};
use moltke_renderer::{GpuMapRenderer, MapMesh, RenderSettings, build_map_mesh};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TICKS_PER_FRAME_LIMIT: u32 = 8;
/// Longest pause between two frames that still counts as game time. Without a
/// limit, a hidden window or a sleeping laptop would leave a backlog that the
/// game then races through at full speed.
const MAX_FRAME_TIME: Duration = Duration::from_millis(250);
const IDLE_REPAINT_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ScenarioCountry {
    pub id: CountryId,
    pub tag: String,
    pub stability_bp: i16,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ScenarioProvince {
    pub id: ProvinceId,
    pub node: moltke_core::NodeId,
    pub owner: Option<CountryId>,
    pub starting_value: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ScenarioDocument {
    pub title: String,
    pub seed: u64,
    pub graph: MapGraph,
    pub countries: BTreeMap<CountryId, ScenarioCountry>,
    pub provinces: BTreeMap<ProvinceId, ScenarioProvince>,
}

impl ScenarioDocument {
    pub fn demo() -> Self {
        let mut graph = MapGraph::default();
        let node_data = [
            (1, "north", 180, 160),
            (2, "east", 430, 210),
            (3, "south", 330, 470),
            (4, "west", 110, 390),
        ];
        for (id, key, x, y) in node_data {
            graph
                .add_node(MapNode {
                    id: moltke_core::NodeId(id),
                    key: key.to_owned(),
                    position: Some(Position3 {
                        x: i64::from(x),
                        y: i64::from(y),
                        z: 0,
                    }),
                    tags: BTreeSet::new(),
                })
                .expect("static demo map has unique nodes");
        }
        let edge_data = [(1, 1, 2), (2, 2, 3), (3, 3, 4), (4, 4, 1), (5, 1, 3)];
        for (id, from, to) in edge_data {
            graph
                .add_edge(MapEdge {
                    id: EdgeId(id),
                    from: moltke_core::NodeId(from),
                    to: moltke_core::NodeId(to),
                    base_cost: 1,
                    tags: BTreeSet::new(),
                })
                .expect("static demo map has unique edges");
        }
        let country_a = CountryId(1);
        let country_b = CountryId(2);
        Self {
            title: "Moltke Frontier".to_owned(),
            seed: 7,
            graph,
            countries: BTreeMap::from([
                (
                    country_a,
                    ScenarioCountry {
                        id: country_a,
                        tag: "NTH".to_owned(),
                        stability_bp: 2_500,
                    },
                ),
                (
                    country_b,
                    ScenarioCountry {
                        id: country_b,
                        tag: "STH".to_owned(),
                        stability_bp: 1_000,
                    },
                ),
            ]),
            provinces: BTreeMap::from([
                (
                    ProvinceId(1),
                    ScenarioProvince {
                        id: ProvinceId(1),
                        node: moltke_core::NodeId(1),
                        owner: Some(country_a),
                        starting_value: 10,
                    },
                ),
                (
                    ProvinceId(2),
                    ScenarioProvince {
                        id: ProvinceId(2),
                        node: moltke_core::NodeId(2),
                        owner: Some(country_a),
                        starting_value: 12,
                    },
                ),
                (
                    ProvinceId(3),
                    ScenarioProvince {
                        id: ProvinceId(3),
                        node: moltke_core::NodeId(3),
                        owner: Some(country_b),
                        starting_value: 8,
                    },
                ),
                (
                    ProvinceId(4),
                    ScenarioProvince {
                        id: ProvinceId(4),
                        node: moltke_core::NodeId(4),
                        owner: Some(country_b),
                        starting_value: 9,
                    },
                ),
            ]),
        }
    }

    pub fn validate(&mut self) -> Result<(), String> {
        self.graph
            .rebuild_indexes()
            .map_err(|error| format!("Kartenfehler: {error:?}"))?;
        self.graph
            .validate()
            .map_err(|error| format!("Kartenfehler: {error:?}"))?;
        if self.title.trim().is_empty() {
            return Err("Szenariotitel darf nicht leer sein.".to_owned());
        }
        let mut tags = BTreeSet::new();
        for (id, country) in &self.countries {
            if *id != country.id
                || CountryTag::new(country.tag.clone()).is_err()
                || !tags.insert(country.tag.as_str())
                || !(-10_000..=10_000).contains(&country.stability_bp)
            {
                return Err(format!("Ungültiges Land: {}", country.tag));
            }
        }
        for (id, province) in &self.provinces {
            if *id != province.id
                || !self.graph.nodes().contains_key(&province.node)
                || province.id.0 != province.node.0
                || province
                    .owner
                    .is_some_and(|owner| !self.countries.contains_key(&owner))
                || province.starting_value < 0
            {
                return Err(format!("Ungültige Provinz: {}", id.0));
            }
        }
        Ok(())
    }

    pub fn save_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        let mut scenario: Self =
            serde_json::from_str(json).map_err(|error| format!("JSON-Fehler: {error}"))?;
        scenario.validate()?;
        Ok(scenario)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EditorTool {
    Select,
    AddProvince,
    Connect,
}

struct WgpuMapCallback {
    mesh: MapMesh,
    target_format: eframe::wgpu::TextureFormat,
    error_sink: Arc<Mutex<Option<String>>>,
    prepared: AtomicBool,
}

impl WgpuMapCallback {
    fn report_error(&self, message: String) {
        if let Ok(mut error) = self.error_sink.lock() {
            *error = Some(message);
        }
    }
}

impl eframe::egui_wgpu::CallbackTrait for WgpuMapCallback {
    fn prepare(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        _screen_descriptor: &eframe::egui_wgpu::ScreenDescriptor,
        _egui_encoder: &mut eframe::wgpu::CommandEncoder,
        callback_resources: &mut eframe::egui_wgpu::CallbackResources,
    ) -> Vec<eframe::wgpu::CommandBuffer> {
        self.prepared.store(false, Ordering::Relaxed);
        if callback_resources.get::<GpuMapRenderer>().is_none() {
            let _ = callback_resources.insert(GpuMapRenderer::new(device, self.target_format));
        }
        let Some(renderer) = callback_resources.get_mut::<GpuMapRenderer>() else {
            self.report_error("could not create the GPU map renderer".to_owned());
            return Vec::new();
        };
        if renderer.format() != self.target_format {
            self.report_error("GPU map target format changed after initialization".to_owned());
            return Vec::new();
        }
        match renderer.prepare(device, queue, &self.mesh) {
            Ok(()) => self.prepared.store(true, Ordering::Relaxed),
            Err(error) => self.report_error(format!("GPU map upload failed: {error:?}")),
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: eframe::egui::PaintCallbackInfo,
        render_pass: &mut eframe::wgpu::RenderPass<'static>,
        callback_resources: &eframe::egui_wgpu::CallbackResources,
    ) {
        if !self.prepared.load(Ordering::Relaxed) {
            return;
        }
        let Some(renderer) = callback_resources.get::<GpuMapRenderer>() else {
            self.report_error("GPU map renderer was not prepared".to_owned());
            return;
        };
        if let Err(error) = renderer.paint(render_pass, &self.mesh) {
            self.report_error(format!("GPU map draw failed: {error:?}"));
        }
    }
}

pub struct MoltkeApp {
    scenario: ScenarioDocument,
    simulation: Simulation,
    clock: FixedStepClock,
    last_frame: Instant,
    selected_province: Option<ProvinceId>,
    selected_node: Option<moltke_core::NodeId>,
    pending_connection: Option<moltke_core::NodeId>,
    tool: EditorTool,
    editor_mode: bool,
    map_mode: String,
    country_tag_input: String,
    file_path: String,
    error: Option<String>,
    next_sequence: u64,
    gpu_target_format: Option<eframe::wgpu::TextureFormat>,
    gpu_render_error: Arc<Mutex<Option<String>>>,
    camera_zoom: f32,
    camera_offset: [f32; 2],
}

impl MoltkeApp {
    pub fn new(creation_context: &eframe::CreationContext<'_>) -> Self {
        let gpu_target_format = creation_context
            .wgpu_render_state
            .as_ref()
            .map(|state| state.target_format);
        Self::with_target_format(gpu_target_format)
    }

    fn with_target_format(gpu_target_format: Option<eframe::wgpu::TextureFormat>) -> Self {
        let mut app = Self {
            scenario: ScenarioDocument::demo(),
            simulation: Simulation::new(7),
            clock: FixedStepClock::new(2).expect("positive tick rate"),
            last_frame: Instant::now(),
            selected_province: Some(ProvinceId(1)),
            selected_node: Some(moltke_core::NodeId(1)),
            pending_connection: None,
            tool: EditorTool::Select,
            editor_mode: false,
            map_mode: "political".to_owned(),
            country_tag_input: "NEW".to_owned(),
            file_path: "scenario.json".to_owned(),
            error: None,
            next_sequence: 0,
            gpu_target_format,
            gpu_render_error: Arc::new(Mutex::new(None)),
            camera_zoom: 1.0,
            camera_offset: [0.0, 0.0],
        };
        app.reset_simulation();
        app
    }

    fn reset_simulation(&mut self) {
        let mut simulation = Simulation::new(self.scenario.seed);
        *simulation.state_mut().map_graph_mut() = self.scenario.graph.clone();
        let tick = Tick(1);
        let mut commands = Vec::new();
        let mut sequence = 0;
        for country in self.scenario.countries.values() {
            let tag = match CountryTag::new(country.tag.clone()) {
                Ok(tag) => tag,
                Err(error) => {
                    self.error = Some(format!("Ungültiger Länder-Tag: {error}"));
                    return;
                }
            };
            commands.push(QueuedCommand::new(
                tick,
                PlayerId(0),
                sequence,
                CommandAction::AddCountry {
                    country_id: country.id,
                    tag,
                },
            ));
            sequence += 1;
            commands.push(QueuedCommand::new(
                tick,
                PlayerId(0),
                sequence,
                CommandAction::SetCountryStability {
                    country_id: country.id,
                    stability_bp: country.stability_bp,
                },
            ));
            sequence += 1;
        }
        for province in self.scenario.provinces.values() {
            commands.push(QueuedCommand::new(
                tick,
                PlayerId(0),
                sequence,
                CommandAction::AddProvince {
                    province_id: province.id,
                    owner: province.owner,
                },
            ));
            sequence += 1;
        }
        if let Err(error) = simulation.schedule_commands(commands) {
            self.error = Some(format!("Szenario konnte nicht geladen werden: {error:?}"));
            return;
        }
        match simulation.step() {
            Ok(outcomes) => {
                if let Some(error) = outcomes
                    .into_iter()
                    .find_map(|outcome| outcome.result.err())
                {
                    self.error = Some(format!("Szenario konnte nicht gestartet werden: {error:?}"));
                    return;
                }
            }
            Err(error) => {
                self.error = Some(format!("Szenario konnte nicht gestartet werden: {error:?}"));
                return;
            }
        }
        self.next_sequence = sequence;
        self.simulation = simulation;
        self.error = None;
    }

    fn queue_action(&mut self, action: CommandAction) -> bool {
        let Some(tick_value) = self.simulation.state().tick().0.checked_add(1) else {
            self.error = Some("Tick-Zähler ist übergelaufen.".to_owned());
            return false;
        };
        let Some(next_sequence) = self.next_sequence.checked_add(1) else {
            self.error = Some("Command-Sequenz ist übergelaufen.".to_owned());
            return false;
        };
        let command = QueuedCommand::new(Tick(tick_value), PlayerId(0), self.next_sequence, action);
        match self.simulation.schedule_command(command) {
            Ok(()) => {
                self.next_sequence = next_sequence;
                self.error = None;
                true
            }
            Err(error) => {
                self.error = Some(format!("Command konnte nicht eingeplant werden: {error:?}"));
                false
            }
        }
    }

    fn add_province_at(&mut self, world: (i64, i64)) {
        let Some(next) = self
            .scenario
            .graph
            .nodes()
            .keys()
            .map(|id| id.0)
            .max()
            .unwrap_or(0)
            .checked_add(1)
        else {
            self.error = Some("Keine freie Provinz-ID mehr verfügbar.".to_owned());
            return;
        };
        let node = moltke_core::NodeId(next);
        let province = ProvinceId(next);
        let mut graph = self.scenario.graph.clone();
        let add_result = graph.add_node(MapNode {
            id: node,
            key: format!("province_{next}"),
            position: Some(Position3 {
                x: world.0,
                y: world.1,
                z: 0,
            }),
            tags: BTreeSet::new(),
        });
        if let Err(error) = add_result {
            self.error = Some(format!("Provinz konnte nicht angelegt werden: {error:?}"));
            return;
        }
        let owner = self.scenario.countries.keys().next().copied();
        if !self.queue_action(CommandAction::AddProvince {
            province_id: province,
            owner,
        }) {
            return;
        }
        self.scenario.graph = graph;
        self.scenario.provinces.insert(
            province,
            ScenarioProvince {
                id: province,
                node,
                owner,
                starting_value: 0,
            },
        );
        *self.simulation.state_mut().map_graph_mut() = self.scenario.graph.clone();
        self.selected_node = Some(node);
        self.selected_province = Some(province);
    }

    fn connect_nodes(&mut self, from: moltke_core::NodeId, to: moltke_core::NodeId) {
        if from == to {
            return;
        }
        // Add only the directions that are missing, so connecting two
        // neighbors twice does not pile up duplicate borders.
        let missing: Vec<_> = [(from, to), (to, from)]
            .into_iter()
            .filter(|(start, end)| {
                !self
                    .scenario
                    .graph
                    .edges()
                    .values()
                    .any(|edge| edge.from == *start && edge.to == *end)
            })
            .collect();
        let mut last_id = self
            .scenario
            .graph
            .edges()
            .keys()
            .map(|id| id.0)
            .max()
            .unwrap_or(0);
        let mut graph = self.scenario.graph.clone();
        for (start, end) in missing {
            let Some(id) = last_id.checked_add(1) else {
                self.error = Some("Keine freie Grenz-/Kanten-ID mehr verfügbar.".to_owned());
                return;
            };
            last_id = id;
            if let Err(error) = graph.add_edge(MapEdge {
                id: EdgeId(id),
                from: start,
                to: end,
                base_cost: 1,
                tags: BTreeSet::new(),
            }) {
                self.error = Some(format!(
                    "Verbindung konnte nicht erstellt werden: {error:?}"
                ));
                return;
            }
        }
        self.scenario.graph = graph;
        *self.simulation.state_mut().map_graph_mut() = self.scenario.graph.clone();
    }

    fn load_scenario(&mut self) {
        match std::fs::read_to_string(&self.file_path) {
            Ok(contents) => match ScenarioDocument::from_json(&contents) {
                Ok(scenario) => {
                    self.scenario = scenario;
                    self.selected_node = None;
                    self.selected_province = None;
                    self.pending_connection = None;
                    self.reset_simulation();
                }
                Err(error) => self.error = Some(error),
            },
            Err(error) => {
                self.error = Some(format!("Szenario konnte nicht gelesen werden: {error}"))
            }
        }
    }

    fn save_scenario(&mut self) {
        let mut scenario = self.scenario.clone();
        if let Err(error) = scenario.validate() {
            self.error = Some(error);
            return;
        }
        match scenario.save_json() {
            Ok(contents) => match std::fs::write(&self.file_path, contents) {
                Ok(()) => self.error = None,
                Err(error) => {
                    self.error = Some(format!("Szenario konnte nicht gespeichert werden: {error}"))
                }
            },
            Err(error) => {
                self.error = Some(format!(
                    "Szenario konnte nicht serialisiert werden: {error}"
                ))
            }
        }
    }

    fn current_snapshot(&self) -> Option<MapRenderSnapshot> {
        let default = NodeStyle {
            fill_rgba: [91, 122, 132, 255],
            border_rgba: [210, 220, 226, 255],
        };
        let mode = MapModeDefinition {
            id: MapModeId::new(self.map_mode.clone()).ok()?,
            tag_priority: Vec::new(),
            styles: BTreeMap::new(),
            default_style: default,
        };
        let mut snapshot = MapRenderSnapshot::build(
            self.simulation.state().map_graph(),
            &mode,
            self.simulation.state().tick(),
        )
        .ok()?;
        for node in &mut snapshot.nodes {
            if self.map_mode == "political" {
                if let Some(country) = self
                    .scenario
                    .provinces
                    .get(&ProvinceId(node.id.0))
                    .and_then(|province| province.owner)
                    .and_then(|owner| self.scenario.countries.get(&owner))
                {
                    node.style.fill_rgba = color_for_id(country.id.0);
                }
            } else if self.map_mode == "terrain" {
                node.style.fill_rgba = color_for_id(node.id.0.wrapping_mul(3).wrapping_add(11));
            } else {
                node.style.fill_rgba = [81, 115, 145, 255];
            }
            if self.selected_node == Some(node.id) {
                node.style.border_rgba = [255, 220, 90, 255];
            }
        }
        Some(snapshot)
    }

    fn map_mesh(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        snapshot: &MapRenderSnapshot,
    ) -> Option<MapMesh> {
        let pixels_per_point = ui.ctx().pixels_per_point();
        let viewport = [
            (rect.width() * pixels_per_point)
                .round()
                .clamp(1.0, u32::MAX as f32) as u32,
            (rect.height() * pixels_per_point)
                .round()
                .clamp(1.0, u32::MAX as f32) as u32,
        ];
        let settings = RenderSettings {
            camera_zoom: self.camera_zoom,
            camera_offset: self.camera_offset,
            node_radius_px: 8.0,
            border_width_px: 2.0,
            ..RenderSettings::default()
        };
        match build_map_mesh(snapshot, viewport, settings) {
            Ok(mesh) => Some(mesh),
            Err(error) => {
                self.error = Some(format!(
                    "Kartennetz konnte nicht gerendert werden: {error:?}"
                ));
                None
            }
        }
    }

    fn map_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(&self.scenario.title);
            ui.separator();
            egui::ComboBox::from_label("Kartenmodus")
                .selected_text(&self.map_mode)
                .show_ui(ui, |ui| {
                    for mode in ["political", "terrain", "routes"] {
                        ui.selectable_value(&mut self.map_mode, mode.to_owned(), mode);
                    }
                });
            if self.editor_mode {
                ui.separator();
                ui.selectable_value(&mut self.tool, EditorTool::Select, "Auswählen");
                ui.selectable_value(&mut self.tool, EditorTool::AddProvince, "Provinz setzen");
                ui.selectable_value(&mut self.tool, EditorTool::Connect, "Grenze verbinden");
            }
            ui.separator();
            ui.small("Ziehen: verschieben · Mausrad: zoomen");
            if ui.button("Ansicht zurücksetzen").clicked() {
                self.camera_zoom = 1.0;
                self.camera_offset = [0.0, 0.0];
            }
        });
        let available = ui.available_size_before_wrap();
        let map_size = Vec2::new(available.x.max(200.0), available.y.max(200.0));
        let (rect, response) = ui.allocate_exact_size(map_size, Sense::click_and_drag());
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 4.0, Color32::from_rgb(17, 24, 39));

        if response.dragged_by(egui::PointerButton::Primary) {
            let delta = response.drag_delta();
            self.camera_offset[0] =
                (self.camera_offset[0] + 2.0 * delta.x / rect.width()).clamp(-64.0, 64.0);
            self.camera_offset[1] =
                (self.camera_offset[1] - 2.0 * delta.y / rect.height()).clamp(-64.0, 64.0);
        }
        if response.hovered() {
            let scroll_y = ui.input(|input| input.smooth_scroll_delta.y);
            if scroll_y != 0.0
                && let Some(pointer) = ui.input(|input| input.pointer.hover_pos())
            {
                self.zoom_map_at(scroll_y, pointer, rect);
            }
        }

        let Some(snapshot) = self.current_snapshot() else {
            self.error = Some("Kartendarstellung konnte nicht erstellt werden.".to_owned());
            return;
        };
        let map_mesh = self.map_mesh(ui, rect, &snapshot);
        let clicked = response
            .clicked()
            .then(|| response.interact_pointer_pos())
            .flatten()
            .map(|pointer| (pointer, map_coordinates(pointer, rect, map_mesh.as_ref())));
        let positions: BTreeMap<_, _> = if let Some(mesh) = &map_mesh {
            mesh.node_positions()
                .iter()
                .map(|(id, ndc)| {
                    (
                        *id,
                        Pos2::new(
                            rect.center().x + ndc[0] * rect.width() * 0.5,
                            rect.center().y - ndc[1] * rect.height() * 0.5,
                        ),
                    )
                })
                .collect()
        } else {
            snapshot
                .nodes
                .iter()
                .map(|node| (node.id, canvas_position(node.position, node.id.0, rect)))
                .collect()
        };
        let gpu_drawn = if let (Some(mesh), Some(target_format)) =
            (map_mesh, self.gpu_target_format)
        {
            painter.add(egui::Shape::Callback(
                eframe::egui_wgpu::Callback::new_paint_callback(
                    rect,
                    WgpuMapCallback {
                        mesh,
                        target_format,
                        error_sink: Arc::clone(&self.gpu_render_error),
                        prepared: AtomicBool::new(false),
                    },
                ),
            ));
            true
        } else {
            for edge in &snapshot.edges {
                if let (Some(from), Some(to)) = (positions.get(&edge.from), positions.get(&edge.to))
                {
                    if !Rect::from_two_pos(*from, *to).expand(2.0).intersects(rect) {
                        continue;
                    }
                    painter.line_segment(
                        [*from, *to],
                        Stroke::new(2.0_f32, Color32::from_rgb(120, 139, 158)),
                    );
                }
            }
            false
        };
        for node in &snapshot.nodes {
            let Some(position) = positions.get(&node.id) else {
                continue;
            };
            if !rect.expand(64.0).contains(*position) {
                continue;
            }
            let selected = self.selected_node == Some(node.id);
            let color = Color32::from_rgba_unmultiplied(
                node.style.fill_rgba[0],
                node.style.fill_rgba[1],
                node.style.fill_rgba[2],
                node.style.fill_rgba[3],
            );
            if !gpu_drawn {
                painter.circle_filled(*position, 18.0, color);
                painter.circle_stroke(
                    *position,
                    if selected { 20.0 } else { 18.0 },
                    Stroke::new(
                        if selected { 3.0_f32 } else { 1.5_f32 },
                        if selected {
                            Color32::YELLOW
                        } else {
                            Color32::WHITE
                        },
                    ),
                );
            }
            painter.text(
                *position + Vec2::new(0.0, 27.0),
                egui::Align2::CENTER_TOP,
                &node.key,
                egui::FontId::proportional(13.0),
                Color32::WHITE,
            );
            let hit = Rect::from_center_size(*position, Vec2::splat(38.0));
            if response.hovered()
                && ui
                    .input(|input| input.pointer.hover_pos())
                    .is_some_and(|pointer| hit.contains(pointer))
            {
                let hover = ui.interact(
                    hit,
                    ui.make_persistent_id(("node", node.id.0)),
                    Sense::hover(),
                );
                hover.on_hover_ui(|ui| {
                    ui.label(&node.key);
                    ui.label(format!("ID: {}", node.id.0));
                    if let Some(province) = self.scenario.provinces.get(&ProvinceId(node.id.0)) {
                        ui.label(format!("Startwert: {}", province.starting_value));
                        if let Some(owner) = province
                            .owner
                            .and_then(|id| self.scenario.countries.get(&id))
                        {
                            ui.label(format!("Eigentümer: {}", owner.tag));
                        }
                    }
                });
            }
        }
        if let Some((pointer, map_position)) = clicked {
            self.handle_map_click(pointer, map_position, &positions);
        }
    }

    fn zoom_map_at(&mut self, scroll_y: f32, pointer: Pos2, rect: Rect) {
        if !scroll_y.is_finite() || scroll_y == 0.0 || self.camera_zoom <= 0.0 {
            return;
        }
        let next_zoom = (self.camera_zoom * (scroll_y * 0.002).exp()).clamp(0.25, 16.0);
        let ratio = next_zoom / self.camera_zoom;
        let pointer_ndc = [
            2.0 * (pointer.x - rect.center().x) / rect.width(),
            -2.0 * (pointer.y - rect.center().y) / rect.height(),
        ];
        self.camera_offset[0] =
            (pointer_ndc[0] - (pointer_ndc[0] - self.camera_offset[0]) * ratio).clamp(-64.0, 64.0);
        self.camera_offset[1] =
            (pointer_ndc[1] - (pointer_ndc[1] - self.camera_offset[1]) * ratio).clamp(-64.0, 64.0);
        self.camera_zoom = next_zoom;
    }

    fn handle_map_click(
        &mut self,
        pointer: Pos2,
        map_position: (i64, i64),
        positions: &BTreeMap<moltke_core::NodeId, Pos2>,
    ) {
        match self.tool {
            EditorTool::AddProvince if self.editor_mode => {
                self.add_province_at(map_position);
            }
            EditorTool::Connect if self.editor_mode => {
                if let Some(node) = nearest_node(pointer, positions) {
                    if let Some(from) = self.pending_connection.take() {
                        self.connect_nodes(from, node);
                    } else {
                        self.pending_connection = Some(node);
                    }
                }
            }
            _ => {
                if let Some(node) = nearest_node(pointer, positions) {
                    self.selected_node = Some(node);
                    self.selected_province = self
                        .scenario
                        .provinces
                        .contains_key(&ProvinceId(node.0))
                        .then_some(ProvinceId(node.0));
                }
            }
        }
    }

    fn inspector(&mut self, ui: &mut egui::Ui) {
        ui.heading("Inspektor");
        if let Some(province_id) = self.selected_province {
            ui.label(format!("Provinz {}", province_id.0));
            if self.scenario.provinces.contains_key(&province_id) {
                self.province_inspector(ui, province_id);
            } else {
                ui.label("Keine Szenariodaten für diese Provinz.");
            }
        } else {
            ui.label("Klicke auf eine Provinz in der Karte.");
        }
        if self.editor_mode {
            ui.separator();
            ui.heading("Länder");
            let countries: Vec<_> = self.scenario.countries.values().cloned().collect();
            for country in countries {
                ui.label(format!("{} ({})", country.tag, country.id.0));
                let mut stability = country.stability_bp;
                if ui
                    .add(egui::Slider::new(&mut stability, -10_000..=10_000).text("Stabilität bp"))
                    .changed()
                {
                    if !self.queue_action(CommandAction::SetCountryStability {
                        country_id: country.id,
                        stability_bp: stability,
                    }) {
                        return;
                    }
                    if let Some(item) = self.scenario.countries.get_mut(&country.id) {
                        item.stability_bp = stability;
                    }
                }
            }
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut self.country_tag_input);
                if ui.button("Land hinzufügen").clicked() {
                    self.add_country();
                }
            });
        }
    }

    fn province_inspector(&mut self, ui: &mut egui::Ui, province_id: ProvinceId) {
        let Some(province) = self.scenario.provinces.get(&province_id).cloned() else {
            return;
        };
        if self.editor_mode {
            let mut selected_owner = province.owner;
            egui::ComboBox::from_label("Eigentümer")
                .selected_text(
                    selected_owner
                        .and_then(|id| self.scenario.countries.get(&id))
                        .map(|country| country.tag.clone())
                        .unwrap_or_else(|| "Neutral".to_owned()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut selected_owner, None, "Neutral");
                    for country in self.scenario.countries.values() {
                        ui.selectable_value(&mut selected_owner, Some(country.id), &country.tag);
                    }
                });
            if selected_owner != province.owner {
                if !self.queue_action(CommandAction::TransferProvince {
                    province_id,
                    new_owner: selected_owner,
                }) {
                    return;
                }
                if let Some(item) = self.scenario.provinces.get_mut(&province_id) {
                    item.owner = selected_owner;
                }
            }
            if let Some(item) = self.scenario.provinces.get_mut(&province_id) {
                ui.add(
                    egui::DragValue::new(&mut item.starting_value)
                        .range(0..=1_000_000)
                        .prefix("Startwert "),
                );
            }
        } else {
            let owner = province
                .owner
                .and_then(|id| self.scenario.countries.get(&id))
                .map(|country| country.tag.as_str())
                .unwrap_or("Neutral");
            ui.label(format!("Eigentümer: {owner}"));
            ui.label(format!("Startwert: {}", province.starting_value));
        }
        let view = UiDataView {
            fields: vec![
                UiField {
                    key: "province.owner".to_owned(),
                    value: UiValue::Text(
                        province
                            .owner
                            .and_then(|id| self.scenario.countries.get(&id))
                            .map(|country| country.tag.clone())
                            .unwrap_or_else(|| "Neutral".to_owned()),
                    ),
                    tooltip: Some(TooltipNode {
                        title_key: "province.owner.tooltip".to_owned(),
                        value: Some(UiValue::Text("Szenario-Eigentümer".to_owned())),
                        children: vec![TooltipNode {
                            title_key: "province.id.tooltip".to_owned(),
                            value: Some(UiValue::Integer(i64::from(province_id.0))),
                            children: Vec::new(),
                        }],
                    }),
                },
                UiField {
                    key: "province.starting_value".to_owned(),
                    value: UiValue::Integer(province.starting_value),
                    tooltip: None,
                },
            ],
        };
        if view.validate().is_ok() {
            ui.label("Datenbindung aktiv (Hover über Felder für Details).");
            for field in view.fields {
                ui.horizontal(|ui| {
                    ui.label(&field.key);
                    ui.label(format!("{:?}", field.value))
                        .on_hover_ui(|ui| render_tooltip(ui, field.tooltip.as_ref()));
                });
            }
        }
    }

    fn add_country(&mut self) {
        let tag = self.country_tag_input.trim().to_ascii_uppercase();
        let tag_value = match CountryTag::new(tag.clone()) {
            Ok(tag) => tag,
            Err(error) => {
                self.error = Some(format!("Ungültiger Länder-Tag: {error}"));
                return;
            }
        };
        let Some(next) = self
            .scenario
            .countries
            .keys()
            .map(|id| id.0)
            .max()
            .unwrap_or(0)
            .checked_add(1)
        else {
            self.error = Some("Keine freie Länder-ID mehr verfügbar.".to_owned());
            return;
        };
        if self
            .scenario
            .countries
            .values()
            .any(|country| country.tag == tag)
        {
            self.error = Some(format!("Länder-Tag {tag} ist bereits vergeben."));
            return;
        }
        let id = CountryId(next);
        if !self.queue_action(CommandAction::AddCountry {
            country_id: id,
            tag: tag_value,
        }) {
            return;
        }
        self.scenario.countries.insert(
            id,
            ScenarioCountry {
                id,
                tag: tag.clone(),
                stability_bp: 0,
            },
        );
        self.country_tag_input.clear();
    }

    fn time_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.label(format!("Tick {}", self.simulation.state().tick().0));
            let mut paused = self.clock.is_paused();
            if ui.checkbox(&mut paused, "Pausiert").changed() {
                self.set_paused(paused);
            }
            let mut speed = self.clock.tick_rate_hz();
            if ui
                .add(egui::Slider::new(&mut speed, 1..=20).text("Ticks/s"))
                .changed()
            {
                let paused = self.clock.is_paused();
                let mut clock =
                    FixedStepClock::new(speed).expect("tick-rate slider uses positive values");
                clock.set_paused(paused);
                self.clock = clock;
            }
            if ui.button("Ein Tick").clicked() {
                self.advance_one_tick();
            }
            if ui
                .button(if self.editor_mode {
                    "Spielmodus"
                } else {
                    "Editor"
                })
                .clicked()
            {
                self.editor_mode = !self.editor_mode;
                self.set_paused(true);
                self.pending_connection = None;
            }
        });
        // A paused game only needs redrawing on input, plus a slow refresh that
        // picks up errors reported by the GPU callback.
        ctx.request_repaint_after(if self.clock.is_paused() {
            IDLE_REPAINT_INTERVAL
        } else {
            Duration::from_millis(16)
        });
    }

    fn advance_one_tick(&mut self) {
        match self.simulation.step() {
            // Leave an earlier message alone: clearing it on every tick would
            // hide load and save errors before anyone can read them.
            Ok(outcomes) => {
                if let Some(error) = outcomes
                    .into_iter()
                    .find_map(|outcome| outcome.result.err())
                {
                    self.error = Some(format!("Command fehlgeschlagen: {error:?}"));
                }
            }
            Err(error) => {
                self.error = Some(format!("Tick konnte nicht ausgeführt werden: {error:?}"))
            }
        }
    }

    fn set_paused(&mut self, paused: bool) {
        let mut clock = FixedStepClock::new(self.clock.tick_rate_hz())
            .expect("existing tick clock uses a positive rate");
        clock.set_paused(paused);
        self.clock = clock;
    }
}

impl eframe::App for MoltkeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.draw(ctx);
    }
}

impl MoltkeApp {
    fn draw(&mut self, ctx: &egui::Context) {
        if let Ok(mut gpu_error) = self.gpu_render_error.lock()
            && let Some(message) = gpu_error.take()
        {
            self.error = Some(message);
        }
        let now = Instant::now();
        let elapsed = now
            .saturating_duration_since(self.last_frame)
            .min(MAX_FRAME_TIME);
        self.last_frame = now;
        if let Err(error) = self.clock.accumulate(elapsed) {
            self.error = Some(format!("Tick-Pacer Fehler: {error:?}"));
        }
        let ticks = if self.clock.is_paused() {
            0
        } else {
            self.clock.take_due_ticks(TICKS_PER_FRAME_LIMIT)
        };
        for _ in 0..ticks {
            self.advance_one_tick();
        }

        egui::TopBottomPanel::top("time_controls").show(ctx, |ui| self.time_controls(ui, ctx));
        egui::TopBottomPanel::bottom("scenario_files").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Szenario-Datei");
                ui.text_edit_singleline(&mut self.file_path);
                if ui.button("Laden").clicked() {
                    self.load_scenario();
                }
                if ui.button("Speichern").clicked() {
                    self.save_scenario();
                }
            });
            let mut dismissed = false;
            if let Some(error) = &self.error {
                ui.horizontal(|ui| {
                    dismissed = ui.small_button("Schließen").clicked();
                    ui.colored_label(Color32::LIGHT_RED, error);
                });
            }
            if dismissed {
                self.error = None;
            }
        });
        egui::SidePanel::right("inspector")
            .default_width(260.0)
            .show(ctx, |ui| self.inspector(ui));
        egui::CentralPanel::default().show(ctx, |ui| self.map_panel(ui));
    }
}

fn render_tooltip(ui: &mut egui::Ui, tooltip: Option<&TooltipNode>) {
    if let Some(tooltip) = tooltip {
        ui.strong(&tooltip.title_key);
        if let Some(value) = &tooltip.value {
            ui.label(format!("{value:?}"));
        }
        for child in &tooltip.children {
            ui.indent(&child.title_key, |ui| render_tooltip(ui, Some(child)));
        }
    }
}

fn color_for_id(id: u32) -> [u8; 4] {
    let value = id.wrapping_mul(2_654_435_761);
    [
        75 + ((value >> 16) as u8 % 130),
        75 + ((value >> 8) as u8 % 130),
        75 + (value as u8 % 130),
        255,
    ]
}

/// Map coordinates under the pointer, matching how the map is drawn. Falls back
/// to the fixed canvas grid while there is no drawn map to measure against.
fn map_coordinates(pointer: Pos2, rect: Rect, mesh: Option<&MapMesh>) -> (i64, i64) {
    let ndc = [
        2.0 * (pointer.x - rect.center().x) / rect.width(),
        -2.0 * (pointer.y - rect.center().y) / rect.height(),
    ];
    match mesh.and_then(|mesh| mesh.map_position(ndc)) {
        Some([x, y]) => (x.round() as i64, y.round() as i64),
        None => (
            ((pointer.x - rect.left()) / rect.width() * 1_000.0).round() as i64,
            ((pointer.y - rect.top()) / rect.height() * 700.0).round() as i64,
        ),
    }
}

fn canvas_position(position: Option<Position3>, id: u32, rect: Rect) -> Pos2 {
    let (x, y) = position
        .map(|position| (position.x, position.y))
        .unwrap_or_else(|| (100 + i64::from(id % 6) * 130, 100 + i64::from(id / 6) * 130));
    Pos2::new(
        rect.left() + (x.clamp(0, 1_000) as f32 / 1_000.0) * rect.width(),
        rect.top() + (y.clamp(0, 700) as f32 / 700.0) * rect.height(),
    )
}

fn nearest_node(
    pointer: Pos2,
    positions: &BTreeMap<moltke_core::NodeId, Pos2>,
) -> Option<moltke_core::NodeId> {
    positions
        .iter()
        .map(|(id, position)| (*id, pointer.distance(*position)))
        .filter(|(_, distance)| *distance <= 26.0)
        .min_by(|left, right| left.1.total_cmp(&right.1))
        .map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_scenario_round_trips_and_rebuilds_graph_indexes() {
        let scenario = ScenarioDocument::demo();
        let json = scenario.save_json().expect("serialize");
        let loaded = ScenarioDocument::from_json(&json).expect("valid scenario");
        assert_eq!(loaded.graph.nodes().len(), 4);
        assert_eq!(loaded.graph.edges().len(), 5);
        assert_eq!(loaded.provinces.len(), 4);
    }

    #[test]
    fn scenario_rejects_province_without_map_node() {
        let mut scenario = ScenarioDocument::demo();
        scenario
            .provinces
            .get_mut(&ProvinceId(1))
            .expect("province")
            .node = moltke_core::NodeId(999);
        assert!(scenario.validate().is_err());
    }

    fn app() -> MoltkeApp {
        MoltkeApp::with_target_format(None)
    }

    #[test]
    fn placed_provinces_land_under_the_pointer_when_the_view_is_moved() {
        let mut app = app();
        app.editor_mode = true;
        app.tool = EditorTool::AddProvince;
        let rect = Rect::from_min_size(Pos2::new(40.0, 60.0), Vec2::new(900.0, 500.0));
        let mesh = |app: &MoltkeApp| {
            let settings = RenderSettings {
                camera_zoom: 2.0,
                camera_offset: [0.3, -0.2],
                ..RenderSettings::default()
            };
            let snapshot = app.current_snapshot().expect("snapshot");
            build_map_mesh(&snapshot, [900, 500], settings).expect("mesh")
        };
        let pointer = Pos2::new(560.0, 330.0);
        let position = map_coordinates(pointer, rect, Some(&mesh(&app)));
        app.handle_map_click(pointer, position, &BTreeMap::new());

        let node = app.selected_node.expect("new province is selected");
        let ndc = mesh(&app).node_positions()[&node];
        let drawn = Pos2::new(
            rect.center().x + ndc[0] * rect.width() * 0.5,
            rect.center().y - ndc[1] * rect.height() * 0.5,
        );
        assert!(drawn.distance(pointer) < 4.0, "{drawn:?} != {pointer:?}");
    }

    #[test]
    fn connecting_neighbors_again_adds_only_missing_directions() {
        let mut app = app();
        let (north, east) = (moltke_core::NodeId(1), moltke_core::NodeId(2));
        app.connect_nodes(north, east);
        assert_eq!(app.scenario.graph.edges().len(), 6);
        app.connect_nodes(east, north);
        assert_eq!(app.scenario.graph.edges().len(), 6);
    }

    #[test]
    fn errors_stay_visible_while_the_game_runs_and_failed_commands_are_shown() {
        let mut app = app();
        app.file_path = "does/not/exist.json".to_owned();
        app.load_scenario();
        let error = app.error.clone();
        assert!(error.is_some());
        app.advance_one_tick();
        assert_eq!(app.error, error);

        assert!(app.queue_action(CommandAction::AddProvince {
            province_id: ProvinceId(1),
            owner: None,
        }));
        assert_eq!(app.error, None);
        app.advance_one_tick();
        assert!(
            app.error
                .is_some_and(|error| error.contains("DuplicateProvince"))
        );
    }

    #[test]
    fn whole_window_renders_in_both_modes_without_a_gpu() {
        let mut app = app();
        let ctx = egui::Context::default();
        for editor_mode in [false, true] {
            app.editor_mode = editor_mode;
            for selected in [Some(ProvinceId(1)), Some(ProvinceId(99)), None] {
                app.selected_province = selected;
                let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw(ctx));
                assert_eq!(app.error, None);
            }
        }
    }
}
