use eframe::egui;

use crate::{
    EmpireState, Galaxy, GalaxyShape, GameSession, MAX_SYSTEM_COUNT, MIN_SYSTEM_COUNT,
};

/// Initial desktop shell for Stellar Reach.
pub struct StellarReachApp {
    session: GameSession,
    seed_input: String,
    system_count: usize,
    galaxy_shape: GalaxyShape,
    map_zoom: f32,
    map_offset: egui::Vec2,
    last_drag_pointer: Option<egui::Pos2>,
    status_message: String,
}

impl StellarReachApp {
    pub fn new(_creation_context: &eframe::CreationContext<'_>) -> Self {
        Self {
            session: GameSession::new(42),
            seed_input: "42".to_owned(),
            system_count: crate::DEFAULT_SYSTEM_COUNT,
            galaxy_shape: GalaxyShape::default(),
            map_zoom: 1.0,
            map_offset: egui::Vec2::ZERO,
            last_drag_pointer: None,
            status_message: "Campaign initialized. The simulation is ready.".to_owned(),
        }
    }
}

impl eframe::App for StellarReachApp {
    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(context, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(20.0);
                ui.heading(egui::RichText::new("STELLAR REACH").size(34.0).strong());
                ui.label("An original sci-fi grand-strategy game powered by Moltke Engine");
                ui.add_space(10.0);
            });

            ui.separator();
            ui.heading("Campaign");
            ui.horizontal(|ui| {
                ui.label("Galaxy seed:");
                ui.text_edit_singleline(&mut self.seed_input);
            });
            ui.horizontal(|ui| {
                egui::ComboBox::from_label("Galaxy shape")
                    .selected_text(self.galaxy_shape.label())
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
                    .text("Star systems"),
                );
            });
            if ui.button("Generate new galaxy").clicked() {
                match self.seed_input.trim().parse::<u64>() {
                    Ok(seed) => {
                        match self.session.reset_with_configuration(
                            seed,
                            self.system_count,
                            self.galaxy_shape,
                        ) {
                            Ok(()) => {
                                self.map_zoom = 1.0;
                                self.map_offset = egui::Vec2::ZERO;
                                self.status_message = format!(
                                    "New {} galaxy initialized: {seed} · {} systems.",
                                    self.galaxy_shape.label(),
                                    self.system_count
                                );
                            }
                            Err(error) => {
                                self.status_message = format!("Galaxy generation error: {error}");
                            }
                        }
                    }
                    Err(_) => {
                        self.status_message =
                            "Please enter a valid unsigned integer for the seed.".to_owned();
                    }
                }
            }

            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Seed: {}", self.session.seed()));
                ui.separator();
                ui.label(format!("Shape: {}", self.session.galaxy().shape().label()));
                ui.separator();
                ui.label(format!(
                    "Simulation tick: {}",
                    self.session.current_tick().0
                ));
                ui.separator();
                ui.label(format!(
                    "{} systems · {} planets · {} moons · {} habitable",
                    self.session.galaxy().systems().len(),
                    self.session.galaxy().total_planets(),
                    self.session.galaxy().total_moons(),
                    self.session.galaxy().habitable_planets()
                ));
            });

            if ui.button("Advance one simulation tick").clicked() {
                match self.session.advance_tick() {
                    Ok(tick) => {
                        self.status_message =
                            format!("Simulation advanced successfully to tick {}.", tick.0);
                    }
                    Err(error) => {
                        self.status_message = format!("Simulation error: {error}");
                    }
                }
            }

            ui.label(&self.status_message);
            ui.add_space(8.0);
            ui.heading("Empires and species");
            ui.horizontal_wrapped(|ui| {
                for empire in self.session.empires().empires() {
                    let Some(species) = self.session.empires().species_for_empire(empire) else {
                        continue;
                    };
                    let [red, green, blue] = empire.color();
                    ui.colored_label(
                        egui::Color32::from_rgb(red, green, blue),
                        format!(
                            "{} · {} · {} systems",
                            empire.name(),
                            species.name(),
                            empire.owned_systems().len()
                        ),
                    );
                }
            });

            ui.add_space(8.0);
            ui.heading("Galaxy map");
            ui.horizontal(|ui| {
                ui.label("Zoom:");
                ui.add(egui::Slider::new(&mut self.map_zoom, 0.5..=5.0).show_value(true));
                if ui.button("Reset view").clicked() {
                    self.map_zoom = 1.0;
                    self.map_offset = egui::Vec2::ZERO;
                }
                ui.label("Drag to pan");
            });

            draw_galaxy_map(
                ui,
                self.session.galaxy(),
                self.session.empires(),
                self.map_zoom,
                &mut self.map_offset,
                &mut self.last_drag_pointer,
            );

            ui.label(
                egui::RichText::new(
                    "Milestone 4 · shaped galaxies, collision-safe star placement and detailed planetary systems",
                )
                .small()
                .weak(),
            );
        });
    }
}

fn draw_galaxy_map(
    ui: &mut egui::Ui,
    galaxy: &Galaxy,
    empires: &EmpireState,
    zoom: f32,
    map_offset: &mut egui::Vec2,
    last_drag_pointer: &mut Option<egui::Pos2>,
) {
    let desired_size = egui::vec2(ui.available_width(), 500.0);
    let (response, painter) = ui.allocate_painter(desired_size, egui::Sense::click_and_drag());
    let rect = response.rect;
    painter.rect_filled(
        rect,
        egui::CornerRadius::ZERO,
        egui::Color32::from_rgb(7, 11, 24),
    );

    if response.dragged() {
        if let Some(pointer) = response.interact_pointer_pos() {
            if let Some(previous) = *last_drag_pointer {
                *map_offset += pointer - previous;
            }
            *last_drag_pointer = Some(pointer);
        }
    } else {
        *last_drag_pointer = None;
    }

    let max_extent = galaxy
        .graph()
        .nodes()
        .values()
        .filter_map(|node| node.position)
        .map(|position| position.x.abs().max(position.y.abs()))
        .max()
        .unwrap_or(1) as f32;
    let fit_scale = ((rect.width().min(rect.height()) - 36.0) * 0.46) / max_extent.max(1.0);
    let scale = fit_scale * zoom.clamp(0.5, 5.0);
    let center = rect.center() + *map_offset;

    let to_screen = |position: moltke_core::Position3| {
        egui::pos2(
            center.x + position.x as f32 * scale,
            center.y - position.y as f32 * scale,
        )
    };

    // Hyperlanes are stored in both directions for pathfinding; draw each visual lane once.
    for edge in galaxy.graph().edges().values() {
        if edge.from >= edge.to {
            continue;
        }
        let Some(from) = galaxy.graph().nodes().get(&edge.from) else {
            continue;
        };
        let Some(to) = galaxy.graph().nodes().get(&edge.to) else {
            continue;
        };
        let (Some(from_position), Some(to_position)) = (from.position, to.position) else {
            continue;
        };
        painter.line_segment(
            [to_screen(from_position), to_screen(to_position)],
            egui::Stroke::new(0.75_f32, egui::Color32::from_rgb(43, 62, 91)),
        );
    }

    for system in galaxy.systems() {
        let Some(node) = galaxy.graph().nodes().get(&system.id) else {
            continue;
        };
        let Some(position) = node.position else {
            continue;
        };

        let symbol_radius = (scale * crate::MIN_SYSTEM_SPACING as f32 * 0.22)
            .clamp(0.7, 2.4);
        if let Some(owner) = empires.owner_of_system(system.id) {
            let [red, green, blue] = owner.color();
            painter.circle_stroke(
                to_screen(position),
                symbol_radius + 0.9,
                egui::Stroke::new(0.8_f32, egui::Color32::from_rgb(red, green, blue)),
            );
        }

        let [red, green, blue] = system.star_class.rgb();
        let color = egui::Color32::from_rgb(red, green, blue);
        painter.circle_filled(to_screen(position), symbol_radius, color);
        painter.circle_stroke(
            to_screen(position),
            symbol_radius + 0.35,
            egui::Stroke::new(0.45_f32, egui::Color32::from_rgb(92, 111, 145)),
        );
    }

    let mut hovered_system: Option<(&crate::StarSystem, f32)> = None;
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
            let distance = pointer.distance(to_screen(position));
            if distance <= 9.0
                && hovered_system.is_none_or(|(_, closest_distance)| distance < closest_distance)
            {
                hovered_system = Some((system, distance));
            }
        }
    }

    if let Some((system, _)) = hovered_system {
        let owner_name = empires
            .owner_of_system(system.id)
            .map(|owner| owner.name())
            .unwrap_or("Unclaimed");
        let planet_details = system
            .planets
            .iter()
            .map(|planet| {
                let habitability = if planet.habitable {
                    "habitable"
                } else {
                    "not habitable"
                };
                let features = planet
                    .features
                    .iter()
                    .map(|feature| feature.label())
                    .collect::<Vec<_>>()
                    .join(", ");
                let modifiers = if planet.modifiers.is_empty() {
                    "none".to_owned()
                } else {
                    planet
                        .modifiers
                        .iter()
                        .map(|modifier| modifier.label())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let moon_details = planet
                    .moons
                    .iter()
                    .map(|moon| format!("{} (orbit {})", moon.name, moon.orbital_distance))
                    .collect::<Vec<_>>()
                    .join(", ");
                let modifier_details = if planet.modifiers.is_empty() {
                    "none".to_owned()
                } else {
                    planet
                        .modifiers
                        .iter()
                        .map(|modifier| format!("{}: {}", modifier.label(), modifier.description()))
                        .collect::<Vec<_>>()
                        .join("; ")
                };
                format!(
                    "{} · {} · size {} · {} · orbit radius {} · phase {}°\n  Moons: {}\n  Features: {}\n  Modifiers: {}",
                    planet.name,
                    planet.planet_type.label(),
                    planet.size,
                    habitability,
                    planet.orbital_distance,
                    planet.orbital_angle_degrees,
                    if moon_details.is_empty() { "none" } else { &moon_details },
                    features,
                    modifier_details
                )
            })
            .collect::<Vec<_>>()
            .join("\n");

        response.on_hover_text(format!(
            "{} · {}\n{} stellar component(s) · {} asteroid belt(s)\n{} planets · {}\n\n{}",
            system.name,
            system.star_class.label(),
            system.stellar_components,
            system.asteroid_belts,
            system.planets.len(),
            owner_name,
            planet_details
        ));
    }
}
