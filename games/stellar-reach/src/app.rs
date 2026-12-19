use std::hash::{BuildHasher, RandomState};
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui;
use moltke_core::{DeterministicRng, NodeId};

use crate::galaxy_density::GalaxyDensityProfile;

use crate::{
    EmpireState, Galaxy, GalaxyShape, GalaxySize, GameSession, MAX_SYSTEM_COUNT, MIN_SYSTEM_COUNT,
    PlanetType, StarSystem,
};

const SEARCH_FIELD_ID: &str = "stellar-reach-system-search";
const MIN_MAP_ZOOM: f32 = 0.25;
const MAX_MAP_ZOOM: f32 = 12.0;
const MIN_SYSTEM_HEX_SCREEN_RADIUS: f32 = 8.5;

fn random_seed() -> u64 {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    RandomState::new().hash_one((timestamp, std::process::id()))
}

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
    system_count: usize,
    galaxy_size: GalaxySize,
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
            session: GameSession::new(random_seed()),
            system_count: crate::DEFAULT_SYSTEM_COUNT,
            galaxy_size: GalaxySize::from_system_count(crate::DEFAULT_SYSTEM_COUNT),
            galaxy_shape: GalaxyShape::default(),
            camera: GalaxyMapCamera::new(),
            selected_system: None,
            system_view: None,
            search_query: String::new(),
            status_message: "Campaign initialized. Select a star system to inspect it.".to_owned(),
        }
    }

    fn generate_galaxy(&mut self) {
        let seed = random_seed();
        match self
            .session
            .reset_with_configuration(seed, self.system_count, self.galaxy_shape)
        {
            Ok(()) => {
                self.camera.reset();
                self.selected_system = None;
                self.system_view = None;
                self.status_message = format!(
                    "Generated {} galaxy · {} systems.",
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
                        ui.add_space(4.0);
                        egui::ComboBox::from_label("Galaxy shape")
                            .selected_text(self.galaxy_shape.label())
                            .width(ui.available_width())
                            .show_ui(ui, |ui| {
                                for shape in GalaxyShape::ALL {
                                    let available = self.system_count < 200
                                        || self.system_count >= shape.minimum_system_count();
                                    ui.add_enabled_ui(available, |ui| {
                                        ui.selectable_value(
                                            &mut self.galaxy_shape,
                                            shape,
                                            shape.label(),
                                        );
                                    });
                                }
                            });

                        egui::ComboBox::from_label("Galaxy size")
                            .selected_text(format!(
                                "{} · {} systems",
                                self.galaxy_size.label(),
                                self.system_count
                            ))
                            .width(ui.available_width())
                            .show_ui(ui, |ui| {
                                for size in GalaxySize::ALL {
                                    let label = match size.system_count() {
                                        Some(count) => {
                                            format!("{} · {count} systems", size.label())
                                        }
                                        None => format!(
                                            "Custom · {MIN_SYSTEM_COUNT}–{MAX_SYSTEM_COUNT} systems"
                                        ),
                                    };
                                    if ui
                                        .selectable_value(&mut self.galaxy_size, size, label)
                                        .changed()
                                        && let Some(count) = size.system_count()
                                    {
                                        self.system_count = count;
                                        if self.system_count >= 200
                                            && self.galaxy_shape.minimum_system_count()
                                                > self.system_count
                                        {
                                            self.galaxy_shape = GalaxyShape::Elliptical;
                                        }
                                    }
                                }
                            });

                        if ui
                            .add(
                                egui::Slider::new(
                                    &mut self.system_count,
                                    MIN_SYSTEM_COUNT..=MAX_SYSTEM_COUNT,
                                )
                                .text("Star systems")
                                .step_by(1.0),
                            )
                            .changed()
                        {
                            self.galaxy_size = GalaxySize::Custom;
                            if self.system_count >= 200
                                && self.galaxy_shape.minimum_system_count() > self.system_count
                            {
                                self.galaxy_shape = GalaxyShape::Elliptical;
                            }
                        }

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
                        ui.label(format!("Tick: {}", self.session.current_tick().0));
                        ui.collapsing("Advanced / debug", |ui| {
                            ui.horizontal(|ui| {
                                ui.label("Internal galaxy seed:");
                                ui.monospace(self.session.seed().to_string());
                            });
                            ui.label("A new seed is generated automatically for each galaxy.");
                        });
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
                let galaxy = self.session.galaxy();
                let neighbors = galaxy
                    .graph()
                    .edges()
                    .values()
                    .filter(|edge| edge.from == system_id)
                    .filter_map(|edge| {
                        let neighbor = galaxy
                            .systems()
                            .iter()
                            .find(|system| system.id == edge.to)?;
                        Some((
                            neighbor.id,
                            neighbor.name.clone(),
                            edge.tags.contains("highway"),
                        ))
                    })
                    .collect::<Vec<_>>();

                let next_system = if let Some(system) = galaxy
                    .systems()
                    .iter()
                    .find(|system| system.id == system_id)
                {
                    draw_system_view(ui, system, &neighbors)
                } else {
                    ui.heading("System no longer exists");
                    if ui.button("Back to galaxy").clicked() {
                        self.system_view = None;
                    }
                    None
                };

                if let Some(next_system_id) = next_system {
                    self.selected_system = Some(next_system_id);
                    self.system_view = Some(next_system_id);
                    self.status_message =
                        format!("Followed hyperlane to system {}.", next_system_id.0);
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

    // A deterministic starfield and layered nebula give the map depth without heavy textures.
    for index in 0..220_u64 {
        let hash = galaxy
            .seed()
            .wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let x_fraction = ((hash >> 16) & 0xFFFF) as f32 / 65_535.0;
        let y_fraction = ((hash.rotate_left(27) >> 16) & 0xFFFF) as f32 / 65_535.0;
        let star_position = egui::pos2(
            rect.left() + x_fraction * rect.width(),
            rect.top() + y_fraction * rect.height(),
        );
        let radius = if index % 17 == 0 { 1.35 } else { 0.65 };
        let alpha = if index % 11 == 0 { 105 } else { 48 };
        painter.circle_filled(
            star_position,
            radius,
            egui::Color32::from_rgba_unmultiplied(155, 175, 220, alpha),
        );
    }

    // Fit the geometry-derived world rectangle, not the sampled star positions.
    // This keeps the complete galactic structure visible even when its edge is sparse.
    let bounds = galaxy.bounds();
    let bounds_width = bounds.width() as f32;
    let bounds_height = bounds.height() as f32;
    let fit_x = (rect.width() - 72.0).max(100.0) / bounds_width.max(1.0);
    let fit_y = (rect.height() - 72.0).max(100.0) / bounds_height.max(1.0);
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

    // Recreate the exact seeded geometry parameters used by the generator so
    // nebula arms, rings, and spokes align with the systems on the map.
    let mut visual_rng = DeterministicRng::seeded(galaxy.seed());
    let visual_profile =
        GalaxyDensityProfile::new(&mut visual_rng, galaxy.shape(), galaxy.radius() as f64);
    draw_galaxy_nebula(
        &painter,
        center,
        scale,
        bounds_width,
        bounds_height,
        galaxy,
        &visual_profile,
    );

    // The central exclusion zone remains visibly empty, as in a galactic bulge/core map.
    let core_radius = galaxy.core_exclusion_radius() as f32 * scale;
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
            center.x + (position.x as f32 - bounds.center_x() as f32) * scale,
            center.y - (position.y as f32 - bounds.center_y() as f32) * scale,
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
        let is_highway = edge.tags.contains("highway");
        let (glow_width, glow_alpha, lane_width, lane_alpha) = if is_highway {
            (2.6, 48, 0.9, 190)
        } else {
            (1.4, 20, 0.45, 92)
        };
        painter.line_segment(
            endpoints,
            egui::Stroke::new(
                (glow_width * (0.65 + camera.zoom * 0.08)).clamp(0.8, 3.4),
                egui::Color32::from_rgba_unmultiplied(27, 154, 174, glow_alpha),
            ),
        );
        painter.line_segment(
            endpoints,
            egui::Stroke::new(
                (lane_width * (0.7 + camera.zoom * 0.10)).clamp(0.35, 1.35),
                egui::Color32::from_rgba_unmultiplied(74, 190, 205, lane_alpha),
            ),
        );
    }

    let symbol_radius = (scale * crate::MIN_SYSTEM_SPACING as f32 * 0.27).clamp(0.65, 4.0);
    // Keep the system marker readable when the complete galaxy is fitted to the map.
    // Its hit-test footprint follows the same screen-space hex used for selection.
    let system_hex_radius =
        (crate::MIN_SYSTEM_SPACING as f32 * 0.5 * scale).max(MIN_SYSTEM_HEX_SCREEN_RADIUS);
    let system_hit_radius = system_hex_radius;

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
        let [star_red, star_green, star_blue] = system.star_class.rgb();

        if selected_system == Some(system.id) && system_hex_radius > 0.25 {
            painter.add(egui::Shape::convex_polygon(
                hexagon_vertices(screen_position, system_hex_radius),
                egui::Color32::TRANSPARENT,
                egui::Stroke::new(1.6_f32, egui::Color32::from_rgb(255, 255, 255)),
            ));
        }

        let depth_alpha = (232_i64 - position.z.abs() * 3).clamp(125, 232) as u8;
        painter.circle_filled(
            screen_position,
            symbol_radius,
            egui::Color32::from_rgba_unmultiplied(star_red, star_green, star_blue, depth_alpha),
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

    // Hit testing follows the same regular hexagon shown around every star system.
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
            if point_in_flat_top_hexagon(pointer, screen_position, system_hit_radius) {
                let distance = pointer.distance(screen_position);
                if hovered.is_none_or(|(_, closest_distance)| distance < closest_distance) {
                    hovered = Some((system.id, distance));
                }
            }
        }
    }

    // Highlight the hovered hex without changing its size or shape.
    if let Some((hovered_id, _)) = hovered
        && selected_system != Some(hovered_id)
        && let Some(position) = galaxy
            .graph()
            .nodes()
            .get(&hovered_id)
            .and_then(|node| node.position)
        && system_hex_radius > 0.25
    {
        painter.add(egui::Shape::convex_polygon(
            hexagon_vertices(to_screen(position), system_hex_radius),
            egui::Color32::TRANSPARENT,
            egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(125, 210, 230)),
        ));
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

fn draw_galaxy_nebula(
    painter: &egui::Painter,
    center: egui::Pos2,
    scale: f32,
    bounds_width: f32,
    bounds_height: f32,
    galaxy: &Galaxy,
    profile: &GalaxyDensityProfile,
) {
    match galaxy.shape() {
        GalaxyShape::Elliptical => {
            draw_elliptical_nebula(painter, center, scale, bounds_width, bounds_height);
        }
        GalaxyShape::Ring => {
            draw_ring_nebula(painter, center, scale, profile);
        }
        GalaxyShape::Spiral2
        | GalaxyShape::Spiral3
        | GalaxyShape::Spiral4
        | GalaxyShape::Spiral6
        | GalaxyShape::Starburst => {
            draw_spiral_nebula(painter, center, scale, galaxy, profile, false);
        }
        GalaxyShape::BarredSpiral => {
            draw_spiral_nebula(painter, center, scale, galaxy, profile, true);
        }
        GalaxyShape::Cartwheel => {
            draw_ring_nebula(painter, center, scale, profile);
            draw_spoke_nebula(painter, center, scale, profile);
            draw_nebula_core(painter, center, scale, galaxy.radius() as f32, 0.18);
        }
        GalaxyShape::Spoked => {
            draw_spoke_nebula(painter, center, scale, profile);
            draw_nebula_core(painter, center, scale, galaxy.radius() as f32, 0.20);
        }
    }
}

fn draw_elliptical_nebula(
    painter: &egui::Painter,
    center: egui::Pos2,
    scale: f32,
    bounds_width: f32,
    bounds_height: f32,
) {
    for (layer, alpha) in [(1.0_f32, 7_u8), (0.78, 8), (0.56, 10), (0.34, 12)] {
        let vertices = (0..72)
            .map(|step| {
                let angle = step as f32 * std::f32::consts::TAU / 72.0;
                egui::pos2(
                    center.x + (bounds_width * 0.5) * scale * layer * angle.cos(),
                    center.y - (bounds_height * 0.5) * scale * layer * angle.sin(),
                )
            })
            .collect::<Vec<_>>();
        painter.add(egui::Shape::convex_polygon(
            vertices,
            egui::Color32::from_rgba_unmultiplied(70, 62, 126, alpha),
            egui::Stroke::NONE,
        ));
    }
    draw_nebula_core(
        painter,
        center,
        scale,
        bounds_width.min(bounds_height),
        0.70,
    );
}

fn draw_nebula_core(
    painter: &egui::Painter,
    center: egui::Pos2,
    scale: f32,
    galaxy_radius: f32,
    strength: f32,
) {
    for layer in (1..=8).rev() {
        let fraction = layer as f32 / 8.0;
        painter.circle_filled(
            center,
            (galaxy_radius * scale * 0.12 * fraction).max(2.0),
            egui::Color32::from_rgba_unmultiplied(
                255,
                177,
                119,
                (strength * (10.0 - layer as f32) * 2.4) as u8,
            ),
        );
    }
}

fn draw_spiral_nebula(
    painter: &egui::Painter,
    center: egui::Pos2,
    scale: f32,
    galaxy: &Galaxy,
    profile: &GalaxyDensityProfile,
    barred: bool,
) {
    let Some(arms) = profile.spiral_parameters() else {
        return;
    };
    let inner_radius = arms
        .start_radius
        .max(galaxy.core_exclusion_radius() as f64 * 1.08);
    let outer_radius = arms.end_radius;
    if inner_radius >= outer_radius {
        return;
    }

    draw_nebula_core(painter, center, scale, galaxy.radius() as f32, 0.30);
    let reference_radius = (arms.end_radius * 0.22).max(1.0);
    let arm_width = (outer_radius as f32 * scale * arms.width as f32 * 2.4).clamp(2.0, 26.0);

    for arm_index in 0..arms.count {
        let mut points = Vec::with_capacity(65);
        for step in 0..=64 {
            let fraction = step as f64 / 64.0;
            let radius = inner_radius + (outer_radius - inner_radius) * fraction;
            let angle = arms.phase
                + arms.pitch * ((radius + arms.end_radius * 0.055) / reference_radius).ln()
                + f64::from(arm_index) * std::f64::consts::TAU / f64::from(arms.count);
            points.push(egui::pos2(
                center.x + radius as f32 * scale * angle.cos() as f32,
                center.y - radius as f32 * scale * angle.sin() as f32,
            ));
        }

        painter.add(egui::Shape::line(
            points.clone(),
            egui::Stroke::new(
                arm_width,
                egui::Color32::from_rgba_unmultiplied(48, 86, 164, 20),
            ),
        ));
        painter.add(egui::Shape::line(
            points,
            egui::Stroke::new(
                (arm_width * 0.28).max(1.0),
                egui::Color32::from_rgba_unmultiplied(106, 151, 220, 25),
            ),
        ));
    }

    if barred {
        let angle = arms.phase;
        let half_length = galaxy.radius() as f32 * 0.34;
        let half_width = galaxy.radius() as f32 * 0.075;
        let direction = egui::vec2(angle.cos() as f32, -angle.sin() as f32);
        let start = center - direction * half_length * scale;
        let end = center + direction * half_length * scale;
        painter.line_segment(
            [start, end],
            egui::Stroke::new(
                (half_width * scale * 2.0).clamp(3.0, 24.0),
                egui::Color32::from_rgba_unmultiplied(183, 109, 91, 24),
            ),
        );
    }
}

fn draw_ring_nebula(
    painter: &egui::Painter,
    center: egui::Pos2,
    scale: f32,
    profile: &GalaxyDensityProfile,
) {
    let Some((ring_radius, ring_width)) = profile.ring_parameters() else {
        return;
    };
    let screen_radius = ring_radius as f32 * scale;
    let screen_width = (ring_width as f32 * scale * 2.1).clamp(2.0, 30.0);
    painter.circle_stroke(
        center,
        screen_radius,
        egui::Stroke::new(
            screen_width,
            egui::Color32::from_rgba_unmultiplied(71, 117, 190, 22),
        ),
    );
    painter.circle_stroke(
        center,
        screen_radius,
        egui::Stroke::new(
            (screen_width * 0.32).max(1.0),
            egui::Color32::from_rgba_unmultiplied(150, 178, 232, 24),
        ),
    );
}

fn draw_spoke_nebula(
    painter: &egui::Painter,
    center: egui::Pos2,
    scale: f32,
    profile: &GalaxyDensityProfile,
) {
    let Some(spokes) = profile.spoke_parameters() else {
        return;
    };
    let inner_radius = 18.0_f32;
    let outer_radius = spokes.outer_radius as f32 * scale;
    let width = (spokes.outer_radius as f32 * scale * spokes.width as f32 * 2.2).clamp(2.0, 22.0);

    for spoke_index in 0..spokes.count {
        let angle =
            spokes.phase as f32 + spoke_index as f32 * std::f32::consts::TAU / spokes.count as f32;
        let direction = egui::vec2(angle.cos(), -angle.sin());
        let endpoints = [
            center + direction * inner_radius.min(outer_radius * 0.15),
            center + direction * outer_radius,
        ];
        painter.line_segment(
            endpoints,
            egui::Stroke::new(
                width,
                egui::Color32::from_rgba_unmultiplied(70, 116, 188, 18),
            ),
        );
        painter.line_segment(
            endpoints,
            egui::Stroke::new(
                (width * 0.25).max(1.0),
                egui::Color32::from_rgba_unmultiplied(145, 180, 232, 22),
            ),
        );
    }
}

fn hexagon_vertices(center: egui::Pos2, radius: f32) -> Vec<egui::Pos2> {
    (0..6)
        .map(|side| {
            let angle = side as f32 * std::f32::consts::TAU / 6.0;
            center + egui::vec2(radius * angle.cos(), radius * angle.sin())
        })
        .collect()
}

fn point_in_flat_top_hexagon(point: egui::Pos2, center: egui::Pos2, radius: f32) -> bool {
    let relative = point - center;
    let dx = relative.x.abs();
    let dy = relative.y.abs();
    let sqrt_three = 3.0_f32.sqrt();

    dx <= radius && dy <= radius * sqrt_three * 0.5 && sqrt_three * dx + dy <= sqrt_three * radius
}

fn draw_system_view(
    ui: &mut egui::Ui,
    system: &StarSystem,
    neighbors: &[(NodeId, String, bool)],
) -> Option<NodeId> {
    let mut next_system = None;
    ui.heading(format!("{} · System view", system.name));
    ui.label(format!(
        "{} · {} stellar component(s) · {} asteroid belt(s)",
        system.star_class.label(),
        system.stellar_components,
        system.asteroid_belts
    ));
    ui.label("Planetary orbits and asteroid belts use this system's generated orbital distances.");
    if !neighbors.is_empty() {
        ui.add_space(4.0);
        ui.strong("Hyperlane exits");
        ui.horizontal_wrapped(|ui| {
            for (system_id, system_name, is_highway) in neighbors {
                let label = if *is_highway {
                    format!("{system_name} · Highway")
                } else {
                    system_name.clone()
                };
                if ui.small_button(label).clicked() {
                    next_system = Some(*system_id);
                }
            }
        });
    }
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
    let component_count = system.stellar_components.clamp(1, 3) as usize;
    if component_count == 1 {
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
    } else {
        let stellar_orbit_radius = 9.5_f32;
        painter.circle_stroke(
            center,
            stellar_orbit_radius,
            egui::Stroke::new(
                0.65_f32,
                egui::Color32::from_rgba_unmultiplied(170, 190, 220, 100),
            ),
        );
        for component in 0..component_count {
            let angle = component as f32 * std::f32::consts::TAU / component_count as f32;
            let position = center
                + egui::vec2(
                    angle.cos() * stellar_orbit_radius * 0.52,
                    angle.sin() * stellar_orbit_radius * 0.52,
                );
            let brightness = if component == 0 { 1.0 } else { 0.78 };
            let color = egui::Color32::from_rgb(
                (star_red as f32 * brightness) as u8,
                (star_green as f32 * brightness) as u8,
                (star_blue as f32 * brightness) as u8,
            );
            let star_radius = if component == 0 { 6.8 } else { 5.2 };
            painter.circle_filled(position, star_radius + 5.0, color.gamma_multiply(0.20));
            painter.circle_filled(position, star_radius, color);
        }
    }

    // Asteroid belts sit in real gaps between generated planetary orbits.
    for (belt_index, belt_orbit) in system.asteroid_belt_orbits.iter().enumerate() {
        let belt_radius = *belt_orbit as f32 * orbit_scale;
        for particle in 0..96 {
            if (particle + belt_index * 11) % 6 >= 4 {
                continue;
            }
            let angle = particle as f32 * std::f32::consts::TAU / 96.0;
            let radial_jitter = ((particle * 7 + belt_index * 3) % 5) as f32 - 2.0;
            let radius = belt_radius + radial_jitter * 0.65;
            let position = egui::pos2(
                center.x + angle.cos() * radius,
                center.y - angle.sin() * radius,
            );
            painter.circle_filled(
                position,
                0.65 + (particle % 3) as f32 * 0.18,
                egui::Color32::from_rgba_unmultiplied(181, 151, 119, 170),
            );
        }
    }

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

        for moon in &planet.moons {
            let moon_orbit_radius = (moon.orbital_distance as f32 * 0.32).clamp(4.0, 18.0);
            painter.circle_stroke(
                position,
                moon_orbit_radius,
                egui::Stroke::new(
                    0.45_f32,
                    egui::Color32::from_rgba_unmultiplied(140, 160, 185, 90),
                ),
            );
            let moon_angle = (moon.orbital_angle_degrees as f32).to_radians();
            let moon_position = position
                + egui::vec2(
                    moon_angle.cos() * moon_orbit_radius,
                    moon_angle.sin() * moon_orbit_radius,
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
    next_system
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
