use eframe::egui;
use stellar_reach::galaxy_builder_port::{
    GalaxyBuilderPortGenerator, MAX_SYSTEM_COUNT, MIN_SYSTEM_COUNT, PortGalaxy, PortGalaxyShape,
    PortGenerationParameters, PortStarType,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum GalaxySizePreset {
    Tiny,
    Small,
    #[default]
    Medium,
    Large,
    Huge,
    Custom,
}

impl GalaxySizePreset {
    const ALL: [Self; 6] = [
        Self::Tiny,
        Self::Small,
        Self::Medium,
        Self::Large,
        Self::Huge,
        Self::Custom,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Tiny => "Tiny · 200",
            Self::Small => "Small · 400",
            Self::Medium => "Medium · 600",
            Self::Large => "Large · 800",
            Self::Huge => "Huge · 1,000",
            Self::Custom => "Custom",
        }
    }

    const fn system_count(self) -> Option<usize> {
        match self {
            Self::Tiny => Some(200),
            Self::Small => Some(400),
            Self::Medium => Some(600),
            Self::Large => Some(800),
            Self::Huge => Some(1_000),
            Self::Custom => None,
        }
    }
}

struct GalaxyBuilderTestApp {
    parameters: PortGenerationParameters,
    size_preset: GalaxySizePreset,
    galaxy: Option<PortGalaxy>,
    seed_text: String,
    show_lanes: bool,
    show_system_names: bool,
    show_influence_radius: bool,
    selected_system_id: Option<u32>,
    status: String,
    show_controls: bool,
    map_pan: egui::Vec2,
    map_zoom: f32,
}

impl Default for GalaxyBuilderTestApp {
    fn default() -> Self {
        let parameters = PortGenerationParameters {
            system_count: 600,
            ..PortGenerationParameters::default()
        };
        let seed_text = parameters.seed.to_string();
        let mut app = Self {
            parameters,
            size_preset: GalaxySizePreset::Medium,
            galaxy: None,
            seed_text,
            show_lanes: true,
            show_system_names: false,
            show_influence_radius: false,
            selected_system_id: None,
            status: String::from("Ready to generate a comparison galaxy."),
            show_controls: true,
            map_pan: egui::Vec2::ZERO,
            map_zoom: 1.0,
        };
        app.generate();
        app
    }
}

impl GalaxyBuilderTestApp {
    fn generate(&mut self) {
        match self.seed_text.trim().parse::<u64>() {
            Ok(seed) if seed <= 999_999 => self.parameters.seed = seed,
            _ => {
                self.status = String::from("Seed must be between 0 and 999999. Use 0 for random.");
                return;
            }
        }

        match GalaxyBuilderPortGenerator::generate(self.parameters) {
            Ok(galaxy) => {
                self.status = format!(
                    "Generated {} of {} requested systems and {} travel lanes · seed {}.",
                    galaxy.systems.len(),
                    galaxy.parameters.system_count,
                    galaxy.travel_lanes.len(),
                    galaxy.seed
                );
                self.galaxy = Some(galaxy);
                self.selected_system_id = None;
                self.map_pan = egui::Vec2::ZERO;
                self.map_zoom = 1.0;
            }
            Err(error) => {
                self.status = format!("Generation failed: {error}");
                self.galaxy = None;
            }
        }
    }
}

impl eframe::App for GalaxyBuilderTestApp {
    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        if self.show_controls {
            // SidePanel::default_width only applies on first creation and can be
            // overridden by egui's remembered resizable width. exact_width is
            // applied every frame, so the settings pane always remains one third
            // of the current viewport and the CentralPanel receives the rest.
            let sidebar_width = context.screen_rect().width() / 3.0;
            egui::SidePanel::left("galaxy-builder-settings-exact-third-v2")
                .exact_width(sidebar_width)
                .resizable(false)
                .show(context, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.heading("Generation settings · 1/3");
                        ui.label("Faithful C++ generator translation · isolated test");
                        ui.separator();

                        egui::ComboBox::from_label("Galaxy size")
                            .selected_text(self.size_preset.label())
                            .width(ui.available_width())
                            .show_ui(ui, |ui| {
                                for preset in GalaxySizePreset::ALL {
                                    if ui
                                        .selectable_value(
                                            &mut self.size_preset,
                                            preset,
                                            preset.label(),
                                        )
                                        .changed()
                                        && let Some(count) = preset.system_count()
                                    {
                                        self.parameters.system_count = count;
                                    }
                                }
                            });

                        if self.size_preset == GalaxySizePreset::Custom {
                            ui.add(
                                egui::Slider::new(
                                    &mut self.parameters.system_count,
                                    MIN_SYSTEM_COUNT..=MAX_SYSTEM_COUNT,
                                )
                                .text("Custom systems"),
                            );
                        } else {
                            ui.label(format!(
                                "Requested systems: {}",
                                self.parameters.system_count
                            ));
                        }

                        ui.separator();
                        ui.label("Galaxy dimensions");
                        ui.add(
                            egui::Slider::new(&mut self.parameters.width, 500.0..=5_000.0)
                                .step_by(100.0)
                                .text("Width"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.parameters.height, 500.0..=5_000.0)
                                .step_by(100.0)
                                .text("Height"),
                        );

                        ui.separator();
                        egui::ComboBox::from_label("Galaxy shape")
                            .selected_text(self.parameters.shape.label())
                            .width(ui.available_width())
                            .show_ui(ui, |ui| {
                                for shape in PortGalaxyShape::ALL {
                                    ui.selectable_value(
                                        &mut self.parameters.shape,
                                        shape,
                                        shape.label(),
                                    );
                                }
                            });

                        if self.parameters.shape == PortGalaxyShape::Spiral {
                            ui.add(
                                egui::Slider::new(&mut self.parameters.spiral_arms, 1..=6)
                                    .text("Spiral arms"),
                            );
                            ui.add(
                                egui::Slider::new(&mut self.parameters.spiral_tightness, 0.1..=1.0)
                                    .step_by(0.1)
                                    .text("Spiral tightness"),
                            );
                            ui.add(
                                egui::Slider::new(&mut self.parameters.core_radius, 0.1..=0.5)
                                    .step_by(0.05)
                                    .text("Core radius"),
                            );
                        }

                        ui.add(
                            egui::Slider::new(&mut self.parameters.edge_radius, 0.5..=1.0)
                                .step_by(0.05)
                                .text("Edge radius"),
                        );

                        ui.horizontal(|ui| {
                            ui.label("Seed");
                            ui.text_edit_singleline(&mut self.seed_text);
                        });
                        ui.small("Seed 0 generates a new random galaxy each time.");

                        ui.checkbox(&mut self.show_lanes, "Show travel lanes");
                        ui.checkbox(&mut self.show_system_names, "Show system names");
                        ui.checkbox(&mut self.show_influence_radius, "Show influence radius");
                        ui.add_space(8.0);

                        ui.horizontal(|ui| {
                            let button_width =
                                (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
                            if ui
                                .add_sized(
                                    [button_width, 34.0],
                                    egui::Button::new("Generate galaxy"),
                                )
                                .clicked()
                            {
                                self.generate();
                            }
                            if ui
                                .add_sized([button_width, 34.0], egui::Button::new("Random galaxy"))
                                .clicked()
                            {
                                self.seed_text = String::from("0");
                                self.generate();
                            }
                        });

                        ui.separator();
                        ui.heading("Generation result");
                        ui.label(&self.status);
                        if let Some(galaxy) = &self.galaxy {
                            ui.monospace(format!("Seed: {}", galaxy.seed));
                            ui.monospace(format!("Systems: {}", galaxy.systems.len()));
                            ui.monospace(format!(
                                "Planets: {}",
                                galaxy
                                    .systems
                                    .iter()
                                    .map(|system| system.planets.len())
                                    .sum::<usize>()
                            ));
                            ui.monospace(format!("Travel lanes: {}", galaxy.travel_lanes.len()));
                            ui.monospace(format!(
                                "Minimum spacing: {:.1}",
                                galaxy.effective_min_system_distance
                            ));
                        }

                        ui.separator();
                        ui.small("The production Stellar Reach generator is not used or modified.");
                    });
                });
        }

        egui::CentralPanel::default().show(context, |ui| {
            ui.horizontal(|ui| {
                ui.strong("Galaxy map · 2/3");
                if self.show_controls {
                    if ui.button("Hide settings").clicked() {
                        self.show_controls = false;
                    }
                } else if ui.button("Show settings").clicked() {
                    self.show_controls = true;
                }

                if ui.button("Reset view").clicked() {
                    self.map_pan = egui::Vec2::ZERO;
                    self.map_zoom = 1.0;
                }

                ui.label(format!("Zoom: {:.0}%", self.map_zoom * 100.0));
                ui.label("Drag to pan · Mouse wheel to zoom");
            });
            ui.separator();

            let available = ui.available_size();
            let (response, painter) = ui.allocate_painter(available, egui::Sense::click_and_drag());
            let map_rect = response.rect.shrink(14.0);

            if response.dragged() {
                self.map_pan += context.input(|input| input.pointer.delta());
            }

            if response.hovered() {
                let (scroll_delta, pointer_position) =
                    context.input(|input| (input.raw_scroll_delta.y, input.pointer.hover_pos()));
                if scroll_delta.abs() > f32::EPSILON {
                    let old_zoom = self.map_zoom;
                    let new_zoom = (old_zoom * (scroll_delta * 0.002).exp()).clamp(0.1, 5.0);
                    if let Some(pointer) = pointer_position {
                        let pointer_offset = pointer - map_rect.center();
                        self.map_pan = pointer_offset
                            - (pointer_offset - self.map_pan) * (new_zoom / old_zoom);
                    }
                    self.map_zoom = new_zoom;
                }
            }

            let map_painter = painter.with_clip_rect(map_rect);
            map_painter.rect_filled(map_rect, 0.0, egui::Color32::from_rgb(4, 8, 20));

            let Some(galaxy) = &self.galaxy else {
                map_painter.text(
                    map_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "No galaxy generated",
                    egui::FontId::proportional(20.0),
                    egui::Color32::LIGHT_RED,
                );
                return;
            };

            let fit_scale = (map_rect.width() / galaxy.width as f32)
                .min(map_rect.height() / galaxy.height as f32)
                * 0.92;
            let to_screen = |x: f64, y: f64| {
                let center = map_rect.center() + self.map_pan;
                let scale = fit_scale * self.map_zoom;
                egui::pos2(
                    center.x + (x as f32 - galaxy.width as f32 * 0.5) * scale,
                    center.y - (y as f32 - galaxy.height as f32 * 0.5) * scale,
                )
            };
            let pointer_position = response.hover_pos();
            let mut clicked_system = None;

            if self.show_influence_radius {
                let radius = 50.0 * fit_scale * self.map_zoom;
                for system in &galaxy.systems {
                    map_painter.circle_stroke(
                        to_screen(system.position.x, system.position.y),
                        radius,
                        egui::Stroke::new(
                            0.7_f32,
                            egui::Color32::from_rgba_unmultiplied(90, 110, 190, 110),
                        ),
                    );
                }
            }

            if self.show_lanes {
                for lane in &galaxy.travel_lanes {
                    let Some(from) = galaxy.systems.get(lane.from_system as usize - 1) else {
                        continue;
                    };
                    let Some(to) = galaxy.systems.get(lane.to_system as usize - 1) else {
                        continue;
                    };
                    let (lane_width, lane_color) = if lane.is_backbone {
                        (
                            1.35_f32,
                            egui::Color32::from_rgba_unmultiplied(110, 190, 245, 190),
                        )
                    } else {
                        (
                            0.65_f32,
                            egui::Color32::from_rgba_unmultiplied(35, 100, 133, 85),
                        )
                    };
                    map_painter.line_segment(
                        [
                            to_screen(from.position.x, from.position.y),
                            to_screen(to.position.x, to.position.y),
                        ],
                        egui::Stroke::new(lane_width, lane_color),
                    );
                }
            }

            for system in &galaxy.systems {
                let color = match system.star_type {
                    PortStarType::RedDwarf => egui::Color32::from_rgb(235, 105, 89),
                    PortStarType::YellowStar => egui::Color32::from_rgb(255, 218, 112),
                    PortStarType::BlueStar => egui::Color32::from_rgb(122, 176, 255),
                    PortStarType::WhiteDwarf => egui::Color32::from_rgb(218, 230, 255),
                    PortStarType::RedGiant => egui::Color32::from_rgb(255, 132, 91),
                    PortStarType::NeutronStar => egui::Color32::from_rgb(177, 165, 255),
                    PortStarType::BlackHole => egui::Color32::from_rgb(174, 133, 220),
                };
                let point = to_screen(system.position.x, system.position.y);
                let world_radius = match system.size {
                    stellar_reach::galaxy_builder_port::PortSystemSize::Small => 15.0,
                    stellar_reach::galaxy_builder_port::PortSystemSize::Medium => 18.0,
                    stellar_reach::galaxy_builder_port::PortSystemSize::Large => 22.0,
                    stellar_reach::galaxy_builder_port::PortSystemSize::Huge => 26.0,
                };
                let marker_radius = (world_radius * fit_scale * self.map_zoom).clamp(2.0, 18.0);
                let is_selected = self.selected_system_id == Some(system.id);
                let is_hovered = pointer_position
                    .is_some_and(|pointer| pointer.distance(point) <= marker_radius.max(7.0));

                if is_hovered {
                    clicked_system = Some(system.id);
                    map_painter.circle_stroke(
                        point,
                        marker_radius + 4.0,
                        egui::Stroke::new(1.2_f32, egui::Color32::WHITE),
                    );
                }
                if is_selected {
                    map_painter.circle_stroke(
                        point,
                        marker_radius + 6.0,
                        egui::Stroke::new(1.8_f32, egui::Color32::from_rgb(255, 130, 65)),
                    );
                }

                map_painter.circle_filled(point, marker_radius, color);
                if self.show_system_names || is_selected {
                    map_painter.text(
                        point + egui::vec2(marker_radius + 4.0, -marker_radius),
                        egui::Align2::LEFT_BOTTOM,
                        &system.name,
                        egui::FontId::proportional(10.0),
                        egui::Color32::from_rgb(210, 220, 235),
                    );
                }
            }

            if response.clicked() {
                self.selected_system_id = clicked_system;
            }

            if let Some(selected_id) = self.selected_system_id
                && let Some(system) = galaxy
                    .systems
                    .iter()
                    .find(|system| system.id == selected_id)
            {
                map_painter.rect_filled(
                    egui::Rect::from_min_size(
                        map_rect.left_bottom() + egui::vec2(12.0, -54.0),
                        egui::vec2(280.0, 40.0),
                    ),
                    4.0,
                    egui::Color32::from_rgba_unmultiplied(18, 24, 38, 220),
                );
                map_painter.text(
                    map_rect.left_bottom() + egui::vec2(22.0, -34.0),
                    egui::Align2::LEFT_CENTER,
                    format!("{} · {} planets", system.name, system.planets.len()),
                    egui::FontId::proportional(13.0),
                    egui::Color32::WHITE,
                );
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(egui::vec2(1450.0, 950.0))
            .with_min_inner_size(egui::vec2(1050.0, 700.0)),
        ..Default::default()
    };

    eframe::run_native(
        "GalaxyBuilder Rust Port Test",
        options,
        Box::new(|_creation_context| Ok(Box::new(GalaxyBuilderTestApp::default()))),
    )
}
