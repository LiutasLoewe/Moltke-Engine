use eframe::egui;
use moltke_core::NodeId;

use crate::{
    EmpireState, Galaxy, GalaxyShape, GameSession, MAX_SYSTEM_COUNT, MIN_SYSTEM_COUNT, PlanetType,
    StarSystem,
};

const SEARCH_FIELD_ID: &str = "stellar-reach-system-search";
const MIN_MAP_ZOOM: f32 = 0.25;
const MAX_MAP_ZOOM: f32 = 12.0;

#[derive(Default)]
struct MapInteraction {
    clicked_system: Option<NodeId>,
    double_clicked_system: Option<NodeId>,
}

#[derive(Default)]
struct GalaxyMapCamera {
    zoom: f32,
    offset: egui::Vec2,
    last_drag_pointer: Option<egui::Pos2>,
    focus_request: Option<NodeId>,
}

impl GalaxyMapCamera {
    fn new() -> Self {
        Self {
            zoom: 1.0,
            ..Self::default()
        }
    }

    fn reset(&mut self) {
        self.zoom = 1.0;
        self.offset = egui::Vec2::ZERO;
        self.last_drag_pointer = None;
        self.focus_request = None;
    }
}

/// Main desktop shell for Stellar Reach.
pub struct StellarReachApp {
    session: GameSession,
    seed_input: String,
    system_count: usize,
    galaxy_shape: GalaxyShape,
    camera: GalaxyMapCamera,
    selected_system: Option<NodeId>,
    system_view: Option<NodeId>,
    search_query: String,
    status_message: String,
}

impl StellarReachApp {
    pub fn new(_creation_context: &eframe::CreationContext<'_>) -> Self {
        Self {
            session: GameSession::new(42),
            seed_input: "42".to_owned(),
            system_count: crate::DEFAULT_SYSTEM_COUNT,
            galaxy_shape: GalaxyShape::default(),
            camera: GalaxyMapCamera::new(),
            selected_system: None,
            system_view: None,
            search_query: String::new(),
            status_message: "Campaign initialized. Select a star system to inspect it.".to_owned(),
        }
    }

    fn generate_galaxy(&mut self) {
        let seed = match self.seed_input.trim().parse::<u64>() {
            Ok(seed) => seed,
            Err(_) => {
                self.status_message =
                    "Please enter a valid unsigned integer for the galaxy seed.".to_owned();
                return;
            }
        };

        match self
            .session
            .reset_with_configuration(seed, self.system_count, self.galaxy_shape)
        {
            Ok(()) => {
                self.camera.reset();
                self.selected_system = None;
                self.system_view = None;
                self.status_message = format!(
                    "Generated {} galaxy · seed {seed} · {} systems.",
                    self.galaxy_shape.label(),
                    self.system_count
                );
            }
            Err(error) => {
                self.status_message = format!("Galaxy generation failed: {error}");
            }
        }
    }

    fn advance_tick(&mut self) {
        match self.session.advance_tick() {
            Ok(tick) => {
                self.status_message = format!("Simulation advanced to tick {}.", tick.0);
            }
            Err(error) => {
                self.status_message = format!("Simulation error: {error}");
            }
        }
    }

    fn focus_system(&mut self, system_id: NodeId) {
        self.selected_system = Some(system_id);
        self.camera.focus_request = Some(system_id);
    }

    fn focus_home_system(&mut self) {
        if let Some(empire) = self.session.empires().empires().first() {
            let capital = empire.capital_system();
            self.focus_system(capital);
            self.status_message =
                format!("Focused on the Terran Union capital: system {}.", capital.0);
        }
    }

    fn enter_selected_system(&mut self) {
        if let Some(system_id) = self.selected_system {
            self.system_view = Some(system_id);
            self.status_message = format!("Entered star system {}.", system_id.0);
        } else {
            self.status_message = "Select a star system first.".to_owned();
        }
    }

    fn find_system(&mut self) {
        let query = self.search_query.trim().to_ascii_lowercase();
        if query.is_empty() {
            self.status_message = "Enter a system or planet name to search.".to_owned();
            return;
        }

        let found = self.session.galaxy().systems().iter().find(|system| {
            system.name.to_ascii_lowercase().contains(&query)
                || system
                    .planets
                    .iter()
                    .any(|planet| planet.name.to_ascii_lowercase().contains(&query))
        });

        if let Some(system_id) = found.map(|system| system.id) {
            self.focus_system(system_id);
            self.status_message = format!("Found system {}.", system_id.0);
        } else {
            self.status_message = format!("No system or planet matched \"{}\".", self.search_query);
        }
    }

    fn cycle_system(&mut self, backwards: bool) {
        let systems = self.session.galaxy().systems();
        if systems.is_empty() {
            return;
        }

        let current_index = self
            .selected_system
            .and_then(|selected| systems.iter().position(|system| system.id == selected));
        let next_index = match (current_index, backwards) {
            (Some(0), true) | (None, true) => systems.len() - 1,
            (Some(index), true) => index - 1,
            (Some(index), false) if index + 1 < systems.len() => index + 1,
            _ => 0,
        };
        let next_system = systems[next_index].id;
        self.focus_system(next_system);
        self.status_message = format!("Selected system {}.", next_system.0);
    }

    fn handle_hotkeys(&mut self, context: &egui::Context) {
        if context.wants_keyboard_input() {
            return;
        }

        let (escape, map_toggle, enter, home, tab, shift, focus, find, up, left, down, right) =
            context.input(|input| {
                (
                    input.key_pressed(egui::Key::Escape),
                    input.key_pressed(egui::Key::M),
                    input.key_pressed(egui::Key::Enter),
                    input.key_pressed(egui::Key::Home) || input.key_pressed(egui::Key::Backspace),
                    input.key_pressed(egui::Key::Tab),
                    input.modifiers.shift,
                    input.key_pressed(egui::Key::Q),
                    input.key_pressed(egui::Key::F),
                    input.key_pressed(egui::Key::W),
                    input.key_pressed(egui::Key::A),
                    input.key_pressed(egui::Key::S),
                    input.key_pressed(egui::Key::D),
                )
            });

        if escape && self.system_view.take().is_some() {
            self.status_message = "Returned to the galaxy map.".to_owned();
        }
        if map_toggle {
            if self.system_view.is_some() {
                self.system_view = None;
                self.status_message = "Galaxy map opened.".to_owned();
            } else {
                self.enter_selected_system();
            }
        }
        if enter && self.system_view.is_none() {
            self.enter_selected_system();
        }
        if home {
            self.focus_home_system();
        }
        if tab {
            self.cycle_system(shift);
        }
        if focus && let Some(selected) = self.selected_system {
            self.camera.focus_request = Some(selected);
        }
        if find {
            context.memory_mut(|memory| {
                memory.request_focus(egui::Id::new(SEARCH_FIELD_ID));
            });
        }

        if self.system_view.is_none() {
            let mut movement = egui::Vec2::ZERO;
            if up {
                movement.y += 42.0;
            }
            if down {
                movement.y -= 42.0;
            }
            if left {
                movement.x += 42.0;
            }
            if right {
                movement.x -= 42.0;
            }
            self.camera.offset += movement;
        }
    }

    fn selected_system_data(&self) -> Option<&StarSystem> {
        let selected = self.selected_system?;
        self.session
            .galaxy()
            .systems()
            .iter()
            .find(|system| system.id == selected)
    }
}

impl eframe::App for StellarReachApp {
    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_hotkeys(context);

        egui::TopBottomPanel::top("stellar-reach-header")
            .exact_height(68.0)
            .show(context, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.heading(egui::RichText::new("STELLAR REACH").size(27.0).strong());
                        ui.label(
                            egui::RichText::new(
                                "An original sci-fi grand-strategy game powered by Moltke Engine",
                            )
                            .small()
                            .weak(),
                        );
                    });
                });
            });

        egui::SidePanel::left("stellar-reach-campaign")
            .resizable(true)
            .default_width(330.0)
            .min_width(285.0)
            .max_width(430.0)
            .show(context, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.heading("Campaign");
                        ui.label("Galaxy seed");
                        ui.text_edit_singleline(&mut self.seed_input);

                        ui.add_space(4.0);
                        egui::ComboBox::from_label("Galaxy shape")
                            .selected_text(self.galaxy_shape.label())
                            .width(ui.available_width())
                            .show_ui(ui, |ui| {
                                for shape in GalaxyShape::ALL {
                                    ui.selectable_value(
                                        &mut self.galaxy_shape,
                                        shape,
                                        shape.label(),
                                    );
                                }
                            });

                        ui.add(
                            egui::Slider::new(
                                &mut self.system_count,
                                MIN_SYSTEM_COUNT..=MAX_SYSTEM_COUNT,
                            )
                            .text("Star systems")
                            .step_by(1.0),
                        );

                        if ui
                            .add_sized(
                                [ui.available_width(), 32.0],
                                egui::Button::new("Generate new galaxy"),
                            )
                            .clicked()
                        {
                            self.generate_galaxy();
                        }

                        ui.separator();
                        ui.heading("Simulation");
                        ui.label(format!("Seed: {}", self.session.seed()));
                        ui.label(format!("Tick: {}", self.session.current_tick().0));
                        ui.label(format!(
                            "{} systems · {} planets",
                            self.session.galaxy().systems().len(),
                            self.session.galaxy().total_planets()
                        ));
                        ui.label(format!(
                            "{} moons · {} habitable worlds",
                            self.session.galaxy().total_moons(),
                            self.session.galaxy().habitable_planets()
                        ));
                        if ui.button("Advance one simulation tick").clicked() {
                            self.advance_tick();
                        }

                        ui.separator();
                        ui.heading("Empires and species");
                        for empire in self.session.empires().empires() {
                            let [red, green, blue] = empire.color();
                            let species_name = self
                                .session
                                .empires()
                                .species_for_empire(empire)
                                .map(|species| species.name())
                                .unwrap_or("Unknown species");
                            ui.colored_label(
                                egui::Color32::from_rgb(red, green, blue),
                                format!(
                                    "{} · {} · {} systems",
                                    empire.name(),
                                    species_name,
                                    empire.owned_systems().len()
                                ),
                            );
                        }
                        if ui.button("Go to home system  [Home]").clicked() {
                            self.focus_home_system();
                        }

                        ui.separator();
                        ui.heading("System search  [F]");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.search_query)
                                    .id(egui::Id::new(SEARCH_FIELD_ID))
                                    .hint_text("System or planet name")
                                    .desired_width(ui.available_width() - 54.0),
                            );
                            if ui.button("Find").clicked() {
                                self.find_system();
                            }
                        });

                        let selected_details = self.selected_system_data().map(|system| {
                            (
                                system.name.clone(),
                                system.star_class.label(),
                                system.planets.len(),
                                system
                    .planets
                    .iter()
                    .map(|planet| planet.moons.len())
                    .sum::<usize>(),
                            )
                        });
                        if let Some((system_name, star_label, planet_count, moon_count)) =
                            selected_details
                        {
                            ui.separator();
                            ui.heading("Selected system");
                            ui.label(format!("{system_name} · {star_label}"));
                            ui.label(format!("{planet_count} planet(s) · {moon_count} moon(s)"));
                            if ui
                                .add_enabled(
                                    self.system_view.is_none(),
                                    egui::Button::new("Enter system  [Enter]"),
                                )
                                .clicked()
                            {
                                self.enter_selected_system();
                            }
                        }

                        if self.system_view.is_some()
                            && ui.button("Back to galaxy  [M / Esc]").clicked()
                        {
                            self.system_view = None;
                            self.status_message = "Returned to the galaxy map.".to_owned();
                        }

                        ui.separator();
                        ui.heading("Camera");
                        ui.add(
                            egui::Slider::new(&mut self.camera.zoom, MIN_MAP_ZOOM..=MAX_MAP_ZOOM)
                                .text("Zoom")
                                .logarithmic(true),
                        );
                        ui.horizontal(|ui| {
                            if ui.button("−").clicked() {
                                self.camera.zoom = (self.camera.zoom / 1.25).max(MIN_MAP_ZOOM);
                            }
                            if ui.button("+").clicked() {
                                self.camera.zoom = (self.camera.zoom * 1.25).min(MAX_MAP_ZOOM);
                            }
                            if ui.button("Reset view").clicked() {
                                self.camera.zoom = 1.0;
                                self.camera.offset = egui::Vec2::ZERO;
                                self.camera.focus_request = None;
                            }
                        });
                        ui.label(
                            egui::RichText::new(
                                "Wheel: zoom · Drag: pan · Double-click: enter system",
                            )
                            .small()
                            .weak(),
                        );
                        ui.label(
                            egui::RichText::new(
                                "WASD: move · Tab: next system · Q: focus · M: map/system · Esc: back",
                            )
                            .small()
                            .weak(),
                        );

                        ui.separator();
                        ui.label(&self.status_message);
                    });
            });

        egui::CentralPanel::default().show(context, |ui| {
            if let Some(system_id) = self.system_view {
                if let Some(system) = self
                    .session
                    .galaxy()
                    .systems()
                    .iter()
                    .find(|system| system.id == system_id)
                {
                    draw_system_view(ui, system);
                } else {
                    ui.heading("System no longer exists");
                    if ui.button("Back to galaxy").clicked() {
                        self.system_view = None;
                    }
                }
            } else {
                ui.horizontal(|ui| {
                    ui.heading("Galaxy map");
                    ui.separator();
                    ui.label(self.session.galaxy().shape().label());
                    ui.separator();
                    ui.label(format!("{} stars", self.session.galaxy().systems().len()));
                });
                let interaction = draw_galaxy_map(
                    ui,
                    self.session.galaxy(),
                    self.session.empires(),
                    self.selected_system,
                    &mut self.camera,
                );

                if let Some(system_id) = interaction.double_clicked_system {
                    self.selected_system = Some(system_id);
                    self.system_view = Some(system_id);
                    self.status_message = format!("Entered star system {}.", system_id.0);
                } else if let Some(system_id) = interaction.clicked_system {
                    self.selected_system = Some(system_id);
                    self.status_message = format!(
                        "Selected star system {}. Double-click to enter.",
                        system_id.0
                    );
                }
            }
        });
    }
}

fn draw_galaxy_map(
    ui: &mut egui::Ui,
    galaxy: &Galaxy,
    empires: &EmpireState,
    selected_system: Option<NodeId>,
    camera: &mut GalaxyMapCamera,
) -> MapInteraction {
    let desired_size = egui::vec2(
        ui.available_width().max(480.0),
        ui.available_height().max(420.0),
    );
    let (response, painter) = ui.allocate_painter(desired_size, egui::Sense::click_and_drag());
    let rect = response.rect;

    painter.rect_filled(
        rect,
        egui::CornerRadius::ZERO,
        egui::Color32::from_rgb(4, 7, 18),
    );

    // Layered, seeded nebula clouds create depth while staying behind all map symbols.
    draw_nebula_background(&painter, rect, galaxy.seed());

    // A denser multi-scale starfield: faint distant stars, brighter foreground stars and warm stars.
    for index in 0..720_u64 {
        let hash = galaxy
            .seed()
            .wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let x_fraction = ((hash >> 16) & 0xFFFF) as f32 / 65_535.0;
        let y_fraction = ((hash.rotate_left(27) >> 16) & 0xFFFF) as f32 / 65_535.0;
        let star_position = egui::pos2(
            rect.left() + x_fraction * rect.width(),
            rect.top() + y_fraction * rect.height(),
        );
        let size_roll = (hash.rotate_left(11) & 0xFF) as u8;
        let radius = match size_roll {
            0..=5 => 1.8,
            6..=35 => 1.05,
            _ => 0.55,
        };
        let alpha = if size_roll <= 5 {
            185
        } else if size_roll <= 35 {
            105
        } else {
            48
        };
        let color = match index % 13 {
            0 => egui::Color32::from_rgba_unmultiplied(255, 218, 174, alpha),
            1..=3 => egui::Color32::from_rgba_unmultiplied(151, 190, 255, alpha),
            _ => egui::Color32::from_rgba_unmultiplied(204, 216, 245, alpha),
        };
        painter.circle_filled(star_position, radius, color);
        if size_roll <= 2 {
            painter.line_segment(
                [
                    star_position - egui::vec2(2.8, 0.0),
                    star_position + egui::vec2(2.8, 0.0),
                ],
                egui::Stroke::new(0.45_f32, color),
            );
            painter.line_segment(
                [
                    star_position - egui::vec2(0.0, 2.8),
                    star_position + egui::vec2(0.0, 2.8),
                ],
                egui::Stroke::new(0.45_f32, color),
            );
        }
    }

    let mut max_x = 1.0_f32;
    let mut max_y = 1.0_f32;
    for node in galaxy.graph().nodes().values() {
        if let Some(position) = node.position {
            max_x = max_x.max(position.x.unsigned_abs() as f32);
            max_y = max_y.max(position.y.unsigned_abs() as f32);
        }
    }

    // Fit X and Y independently so wide galaxy layouts use the available map area.
    let fit_x = (rect.width() - 72.0).max(100.0) / (max_x * 2.0);
    let fit_y = (rect.height() - 72.0).max(100.0) / (max_y * 2.0);
    let fit_scale = fit_x.min(fit_y).max(0.01);

    // Zoom toward the pointer, like a strategy-game map camera.
    if response.hovered() {
        let wheel_delta = ui.input(|input| input.raw_scroll_delta.y);
        if wheel_delta.abs() > 0.01 {
            let previous_zoom = camera.zoom;
            let next_zoom =
                (previous_zoom * (wheel_delta * 0.0018).exp()).clamp(MIN_MAP_ZOOM, MAX_MAP_ZOOM);
            if let Some(pointer) = response.hover_pos() {
                let previous_center = rect.center() + camera.offset;
                let zoom_ratio = next_zoom / previous_zoom;
                let next_center = pointer - (pointer - previous_center) * zoom_ratio;
                camera.offset = next_center - rect.center();
            }
            camera.zoom = next_zoom;
        }
    }

    let scale = fit_scale * camera.zoom;
    if let Some(focus_id) = camera.focus_request.take()
        && let Some(position) = galaxy
            .graph()
            .nodes()
            .get(&focus_id)
            .and_then(|node| node.position)
    {
        camera.offset = egui::vec2(-(position.x as f32) * scale, position.y as f32 * scale);
    }
    let center = rect.center() + camera.offset;

    // Elliptical translucent layers approximate the diffuse galactic disk and central glow.
    let core_strength = match galaxy.shape() {
        GalaxyShape::Ring | GalaxyShape::Cartwheel => 0.22,
        GalaxyShape::Spoked => 0.42,
        _ => 0.70,
    };
    for (layer, alpha) in [(1.0_f32, 7_u8), (0.78, 8), (0.56, 10), (0.34, 12)] {
        let vertices = (0..72)
            .map(|step| {
                let angle = step as f32 * std::f32::consts::TAU / 72.0;
                egui::pos2(
                    center.x + max_x * scale * layer * angle.cos(),
                    center.y - max_y * scale * layer * angle.sin(),
                )
            })
            .collect::<Vec<_>>();
        painter.add(egui::Shape::convex_polygon(
            vertices,
            egui::Color32::from_rgba_unmultiplied(
                70,
                62,
                126,
                ((alpha as f32) * core_strength) as u8,
            ),
            egui::Stroke::NONE,
        ));
    }
    for layer in (1..=8).rev() {
        let fraction = layer as f32 / 8.0;
        painter.circle_filled(
            center,
            (max_x.min(max_y) * scale * 0.12 * fraction).max(2.0),
            egui::Color32::from_rgba_unmultiplied(
                255,
                177,
                119,
                (core_strength * (10.0 - layer as f32) * 2.4) as u8,
            ),
        );
    }

    // The central exclusion zone remains visibly empty, as in a galactic bulge/core map.
    let core_radius = crate::GALACTIC_CORE_EXCLUSION_RADIUS as f32 * scale;
    if core_radius > 2.0 {
        painter.circle_filled(
            center,
            core_radius,
            egui::Color32::from_rgba_unmultiplied(3, 5, 14, 220),
        );
        painter.circle_stroke(
            center,
            core_radius,
            egui::Stroke::new(
                1.0_f32,
                egui::Color32::from_rgba_unmultiplied(119, 144, 190, 42),
            ),
        );
        painter.circle_stroke(
            center,
            core_radius * 0.86,
            egui::Stroke::new(
                0.7_f32,
                egui::Color32::from_rgba_unmultiplied(92, 111, 158, 22),
            ),
        );
    }

    let to_screen = |position: moltke_core::Position3| {
        egui::pos2(
            center.x + position.x as f32 * scale,
            center.y - position.y as f32 * scale,
        )
    };

    // Hyperlanes are stored in both directions. Draw each connection once with a teal glow.
    for edge in galaxy.graph().edges().values() {
        if edge.from >= edge.to {
            continue;
        }
        let Some(from_position) = galaxy
            .graph()
            .nodes()
            .get(&edge.from)
            .and_then(|node| node.position)
        else {
            continue;
        };
        let Some(to_position) = galaxy
            .graph()
            .nodes()
            .get(&edge.to)
            .and_then(|node| node.position)
        else {
            continue;
        };
        let endpoints = [to_screen(from_position), to_screen(to_position)];
        painter.line_segment(
            endpoints,
            egui::Stroke::new(
                (1.8 * (0.65 + camera.zoom * 0.08)).clamp(1.2, 3.0),
                egui::Color32::from_rgba_unmultiplied(27, 154, 174, 28),
            ),
        );
        painter.line_segment(
            endpoints,
            egui::Stroke::new(
                (0.55 * (0.7 + camera.zoom * 0.10)).clamp(0.45, 1.25),
                egui::Color32::from_rgba_unmultiplied(74, 190, 205, 118),
            ),
        );
    }

    let symbol_radius = (scale * crate::MIN_SYSTEM_SPACING as f32 * 0.27).clamp(0.85, 4.0);
    for system in galaxy.systems() {
        let Some(position) = galaxy
            .graph()
            .nodes()
            .get(&system.id)
            .and_then(|node| node.position)
        else {
            continue;
        };
        let screen_position = to_screen(position);

        if let Some(owner) = empires.owner_of_system(system.id) {
            let [red, green, blue] = owner.color();
            painter.circle_stroke(
                screen_position,
                symbol_radius + 2.0,
                egui::Stroke::new(
                    1.0_f32,
                    egui::Color32::from_rgba_unmultiplied(red, green, blue, 215),
                ),
            );
        }

        if selected_system == Some(system.id) {
            painter.circle_stroke(
                screen_position,
                symbol_radius + 5.0,
                egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(255, 255, 255)),
            );
        }

        let [red, green, blue] = system.star_class.rgb();
        let depth_alpha = (232_i64 - position.z.abs() * 3).clamp(125, 232) as u8;
        painter.circle_filled(
            screen_position,
            symbol_radius,
            egui::Color32::from_rgba_unmultiplied(red, green, blue, depth_alpha),
        );
        if system.star_class == crate::StarClass::BlackHole {
            painter.circle_stroke(
                screen_position,
                symbol_radius + 2.5,
                egui::Stroke::new(0.9_f32, egui::Color32::from_rgb(155, 118, 211)),
            );
        }
    }

    // Pan with either the primary or middle mouse button.
    let dragging = response.dragged_by(egui::PointerButton::Primary)
        || response.dragged_by(egui::PointerButton::Middle);
    if dragging {
        if let Some(pointer) = ui.input(|input| input.pointer.interact_pos()) {
            if let Some(previous) = camera.last_drag_pointer {
                camera.offset += pointer - previous;
            }
            camera.last_drag_pointer = Some(pointer);
        }
    } else {
        camera.last_drag_pointer = None;
    }

    // Every system uses the same square selection footprint, independent of star class.
    const SYSTEM_SELECTION_HALF_SIZE: f32 = 9.0;
    let mut hovered: Option<(NodeId, f32)> = None;
    if let Some(pointer) = response.hover_pos() {
        for system in galaxy.systems() {
            let Some(position) = galaxy
                .graph()
                .nodes()
                .get(&system.id)
                .and_then(|node| node.position)
            else {
                continue;
            };
            let screen_position = to_screen(position);
            let hit_box = egui::Rect::from_center_size(
                screen_position,
                egui::vec2(
                    SYSTEM_SELECTION_HALF_SIZE * 2.0,
                    SYSTEM_SELECTION_HALF_SIZE * 2.0,
                ),
            );
            if hit_box.contains(pointer) {
                let distance = pointer.distance(screen_position);
                if hovered.is_none_or(|(_, closest_distance)| distance < closest_distance) {
                    hovered = Some((system.id, distance));
                }
            }
        }
    }

    // Make the equal-sized hit areas visible only for the selected or hovered system.
    for system in galaxy.systems() {
        if selected_system != Some(system.id) && hovered.is_none_or(|(id, _)| id != system.id) {
            continue;
        }
        let Some(position) = galaxy
            .graph()
            .nodes()
            .get(&system.id)
            .and_then(|node| node.position)
        else {
            continue;
        };
        let selection_rect = egui::Rect::from_center_size(
            to_screen(position),
            egui::vec2(
                SYSTEM_SELECTION_HALF_SIZE * 2.0,
                SYSTEM_SELECTION_HALF_SIZE * 2.0,
            ),
        );
        let color = if selected_system == Some(system.id) {
            egui::Color32::from_rgba_unmultiplied(245, 249, 255, 220)
        } else {
            egui::Color32::from_rgba_unmultiplied(125, 210, 230, 150)
        };
        painter.rect_stroke(
            selection_rect,
            egui::CornerRadius::same(2),
            egui::Stroke::new(1.0_f32, color),
            egui::StrokeKind::Inside,
        );
    }

    let double_clicked = response.double_clicked();
    let clicked = response.clicked();
    let hit_system = hovered.map(|(system_id, _)| system_id);
    let mut interaction = MapInteraction::default();

    if double_clicked {
        interaction.double_clicked_system = hit_system;
    } else if clicked {
        interaction.clicked_system = hit_system;
    }

    if let Some((system_id, _)) = hovered
        && let Some(system) = galaxy
            .systems()
            .iter()
            .find(|system| system.id == system_id)
    {
        let owner_name = empires
            .owner_of_system(system.id)
            .map(|owner| owner.name())
            .unwrap_or("Unclaimed");
        response.on_hover_text(format!(
            "{} · {}\n{} planets · {} moons\n{} · Double-click to enter",
            system.name,
            system.star_class.label(),
            system.planets.len(),
            system
                .planets
                .iter()
                .map(|planet| planet.moons.len())
                .sum::<usize>(),
            owner_name,
        ));
    }

    interaction
}

fn draw_nebula_background(painter: &egui::Painter, rect: egui::Rect, seed: u64) {
    let palette = [
        [65_u8, 73_u8, 164_u8],
        [104, 49, 157],
        [35, 104, 151],
        [137, 54, 119],
        [48, 91, 135],
    ];

    for cloud_index in 0..11_u64 {
        let hash = seed.wrapping_add((cloud_index + 1).wrapping_mul(0xD6E8_FEB8_6659_FD93));
        let x = rect.left() + (((hash >> 17) & 0xFFFF) as f32 / 65_535.0) * rect.width();
        let y = rect.top()
            + (((hash.rotate_left(31) >> 17) & 0xFFFF) as f32 / 65_535.0) * rect.height();
        let center = egui::pos2(x, y);
        let width = rect.width() * (0.12 + ((hash >> 8) & 0xFF) as f32 / 255.0 * 0.16);
        let height = rect.height() * (0.07 + ((hash >> 40) & 0xFF) as f32 / 255.0 * 0.12);
        let angle = ((hash.rotate_left(7) & 0xFFFF) as f32 / 65_535.0 - 0.5) * 1.1;
        let (sin, cos) = angle.sin_cos();
        let color = palette[cloud_index as usize % palette.len()];

        // Several broad, low-alpha ellipses approximate soft volumetric nebula layers.
        for layer in (0..5).rev() {
            let fraction = 1.0 - layer as f32 * 0.145;
            let rx = width * fraction;
            let ry = height * fraction;
            let vertices = (0..48)
                .map(|step| {
                    let theta = step as f32 * std::f32::consts::TAU / 48.0;
                    let local_x = rx * theta.cos();
                    let local_y = ry * theta.sin();
                    egui::pos2(
                        center.x + local_x * cos - local_y * sin,
                        center.y + local_x * sin + local_y * cos,
                    )
                })
                .collect::<Vec<_>>();
            let alpha = (2 + (4 - layer) * 2) as u8;
            painter.add(egui::Shape::convex_polygon(
                vertices,
                egui::Color32::from_rgba_unmultiplied(color[0], color[1], color[2], alpha),
                egui::Stroke::NONE,
            ));
        }
    }
}

fn draw_system_view(ui: &mut egui::Ui, system: &StarSystem) {
    ui.heading(format!("{} · System view", system.name));
    ui.label(format!(
        "{} · {} stellar component(s) · {} asteroid belt(s)",
        system.star_class.label(),
        system.stellar_components,
        system.asteroid_belts
    ));
    ui.label("Planetary orbits are shown to scale relative to this system.");
    ui.add_space(8.0);

    let desired_size = egui::vec2(
        ui.available_width(),
        (ui.available_height() * 0.62).max(420.0),
    );
    let (response, painter) = ui.allocate_painter(desired_size, egui::Sense::hover());
    let rect = response.rect;
    painter.rect_filled(
        rect,
        egui::CornerRadius::ZERO,
        egui::Color32::from_rgb(4, 7, 18),
    );

    let center = rect.center();
    let max_orbit = system
        .planets
        .iter()
        .map(|planet| planet.orbital_distance as f32)
        .fold(1.0_f32, f32::max);
    let max_radius = (rect.width().min(rect.height()) * 0.43).max(100.0);
    let orbit_scale = max_radius / max_orbit;

    for planet in &system.planets {
        let orbit_radius = planet.orbital_distance as f32 * orbit_scale;
        painter.circle_stroke(
            center,
            orbit_radius,
            egui::Stroke::new(
                0.8_f32,
                egui::Color32::from_rgba_unmultiplied(90, 132, 160, 105),
            ),
        );
    }

    let [star_red, star_green, star_blue] = system.star_class.rgb();
    painter.circle_filled(
        center,
        18.0,
        egui::Color32::from_rgba_unmultiplied(star_red, star_green, star_blue, 24),
    );
    painter.circle_filled(
        center,
        8.0,
        egui::Color32::from_rgb(star_red, star_green, star_blue),
    );
    painter.circle_stroke(
        center,
        12.0,
        egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(255, 222, 169)),
    );

    for planet in &system.planets {
        let angle = (planet.orbital_angle_degrees as f32).to_radians();
        let orbit_radius = planet.orbital_distance as f32 * orbit_scale;
        let position = egui::pos2(
            center.x + angle.cos() * orbit_radius,
            center.y - angle.sin() * orbit_radius,
        );
        let color = planet_color(planet.planet_type);
        let radius = match planet.planet_type {
            PlanetType::GasGiant | PlanetType::IceGiant => 7.0,
            _ => 4.8,
        };
        painter.circle_filled(position, radius + 3.0, color.gamma_multiply(0.22));
        painter.circle_filled(position, radius, color);
        painter.text(
            position + egui::vec2(10.0, -8.0),
            egui::Align2::LEFT_CENTER,
            &planet.name,
            egui::FontId::proportional(11.0),
            egui::Color32::from_rgb(210, 221, 235),
        );

        for (moon_index, _moon) in planet.moons.iter().enumerate() {
            let moon_angle = angle + moon_index as f32 * 1.8;
            let moon_radius = 12.0 + moon_index as f32 * 3.0;
            let moon_position = position
                + egui::vec2(
                    moon_angle.cos() * moon_radius,
                    moon_angle.sin() * moon_radius,
                );
            painter.circle_filled(moon_position, 1.7, egui::Color32::from_rgb(190, 205, 220));
        }
    }

    ui.add_space(10.0);
    egui::ScrollArea::vertical()
        .max_height((ui.available_height() * 0.36).max(150.0))
        .show(ui, |ui| {
            for planet in &system.planets {
                ui.group(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&planet.name);
                        ui.label(planet.planet_type.label());
                        if planet.habitable {
                            ui.colored_label(egui::Color32::LIGHT_GREEN, "Habitable");
                        }
                    });
                    ui.label(format!(
                        "Orbit {} · phase {}° · size {} · {} moon(s)",
                        planet.orbital_distance,
                        planet.orbital_angle_degrees,
                        planet.size,
                        planet.moons.len()
                    ));
                    if !planet.features.is_empty() {
                        ui.label(format!(
                            "Features: {}",
                            planet
                                .features
                                .iter()
                                .map(|feature| feature.label())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ));
                    }
                    if !planet.modifiers.is_empty() {
                        ui.label(format!(
                            "Modifiers: {}",
                            planet
                                .modifiers
                                .iter()
                                .map(|modifier| modifier.label())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ));
                    }
                });
            }
        });
}

fn planet_color(planet_type: PlanetType) -> egui::Color32 {
    match planet_type {
        PlanetType::Continental => egui::Color32::from_rgb(91, 157, 111),
        PlanetType::Ocean => egui::Color32::from_rgb(65, 135, 205),
        PlanetType::Tropical => egui::Color32::from_rgb(89, 175, 129),
        PlanetType::Arid | PlanetType::Desert | PlanetType::Savannah => {
            egui::Color32::from_rgb(202, 157, 92)
        }
        PlanetType::Arctic | PlanetType::Alpine | PlanetType::Tundra | PlanetType::IceGiant => {
            egui::Color32::from_rgb(173, 211, 235)
        }
        PlanetType::Barren => egui::Color32::from_rgb(138, 139, 151),
        PlanetType::Toxic => egui::Color32::from_rgb(162, 175, 79),
        PlanetType::Molten => egui::Color32::from_rgb(219, 94, 58),
        PlanetType::GasGiant => egui::Color32::from_rgb(203, 164, 119),
    }
}
