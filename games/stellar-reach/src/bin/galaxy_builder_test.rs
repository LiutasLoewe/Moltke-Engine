use eframe::egui;
use stellar_reach::galaxy_builder_port::{
    GalaxyBuilderPortGenerator, PortGalaxy, PortGalaxyShape, PortGenerationParameters,
    PortStarType, PORT_MAX_SYSTEM_COUNT, PORT_MIN_SYSTEM_COUNT,
};

struct GalaxyBuilderTestApp {
    parameters: PortGenerationParameters,
    galaxy: Option<PortGalaxy>,
    seed_text: String,
    show_lanes: bool,
    status: String,
}

impl Default for GalaxyBuilderTestApp {
    fn default() -> Self {
        let parameters = PortGenerationParameters::default();
        let seed_text = parameters.seed.to_string();
        let mut app = Self {
            parameters,
            galaxy: None,
            seed_text,
            show_lanes: true,
            status: String::from("Ready to generate a comparison galaxy."),
        };
        app.generate();
        app
    }
}

impl GalaxyBuilderTestApp {
    fn generate(&mut self) {
        match self.seed_text.trim().parse::<u64>() {
            Ok(seed) => self.parameters.seed = seed,
            Err(_) => {
                self.status = String::from("Seed must be an unsigned integer.");
                return;
            }
        }

        match GalaxyBuilderPortGenerator::generate(self.parameters) {
            Ok(galaxy) => {
                self.status = format!(
                    "Generated {} systems and {} lanes with seed {}.",
                    galaxy.systems.len(),
                    galaxy.travel_lanes.len(),
                    galaxy.seed
                );
                self.galaxy = Some(galaxy);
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
        egui::SidePanel::left("galaxy-builder-test-controls")
            .resizable(true)
            .default_width(290.0)
            .show(context, |ui| {
                ui.heading("GalaxyBuilder Rust port");
                ui.label("Isolated comparison generator");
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

                ui.add(
                    egui::Slider::new(
                        &mut self.parameters.system_count,
                        PORT_MIN_SYSTEM_COUNT..=PORT_MAX_SYSTEM_COUNT,
                    )
                    .text("Star systems"),
                );

                ui.add(
                    egui::Slider::new(&mut self.parameters.spiral_arms, 1..=12)
                        .text("Spiral arms"),
                );

                ui.add(
                    egui::Slider::new(&mut self.parameters.spiral_tightness, 0.0..=3.0)
                        .text("Spiral tightness"),
                );

                ui.add(
                    egui::Slider::new(&mut self.parameters.minimum_system_spacing, 12.0..=40.0)
                        .text("Minimum spacing"),
                );

                ui.add(
                    egui::Slider::new(&mut self.parameters.edge_radius, 0.61..=1.0)
                        .text("Edge radius"),
                );

                ui.horizontal(|ui| {
                    ui.label("Seed");
                    ui.text_edit_singleline(&mut self.seed_text);
                });

                ui.checkbox(&mut self.show_lanes, "Show hyperlanes");
                ui.add_space(8.0);

                if ui
                    .add_sized([ui.available_width(), 34.0], egui::Button::new("Generate galaxy"))
                    .clicked()
                {
                    self.generate();
                }

                ui.separator();
                ui.heading("Generation result");
                ui.label(&self.status);
                if let Some(galaxy) = &self.galaxy {
                    ui.monospace(format!("Seed: {}", galaxy.seed));
                    ui.monospace(format!("Systems: {}", galaxy.systems.len()));
                    ui.monospace(format!("Planets: {}", galaxy.systems.iter().map(|s| s.planets.len()).sum::<usize>()));
                    ui.monospace(format!("Hyperlanes: {}", galaxy.travel_lanes.len()));
                    ui.monospace(format!(
                        "Backbone lanes: {}",
                        galaxy.travel_lanes.iter().filter(|lane| lane.is_backbone).count()
                    ));
                }

                ui.separator();
                ui.small("This tool does not modify the live Stellar Reach galaxy generator.");
            });

        egui::CentralPanel::default().show(context, |ui| {
            ui.heading("Galaxy map");
            ui.label("Pan and zoom are not required for this first visual comparison.");
            let available = ui.available_size();
            let (response, painter) =
                ui.allocate_painter(available, egui::Sense::hover());
            let map_rect = response.rect.shrink(14.0);
            painter.rect_filled(map_rect, 0.0, egui::Color32::from_rgb(4, 8, 20));

            let Some(galaxy) = &self.galaxy else {
                painter.text(
                    map_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "No galaxy generated",
                    egui::FontId::proportional(20.0),
                    egui::Color32::LIGHT_RED,
                );
                return;
            };

            let to_screen = |x: f64, y: f64| {
                let normalized_x = x / galaxy.parameters.width - 0.5;
                let normalized_y = y / galaxy.parameters.height - 0.5;
                egui::pos2(
                    map_rect.center().x + normalized_x as f32 * map_rect.width() * 0.92,
                    map_rect.center().y - normalized_y as f32 * map_rect.height() * 0.92,
                )
            };

            if self.show_lanes {
                for lane in &galaxy.travel_lanes {
                    let from = &galaxy.systems[lane.from_system as usize - 1];
                    let to = &galaxy.systems[lane.to_system as usize - 1];
                    let color = if lane.is_backbone {
                        egui::Color32::from_rgb(53, 117, 153)
                    } else {
                        egui::Color32::from_rgba_unmultiplied(35, 83, 112, 90)
                    };
                    painter.line_segment(
                        [
                            to_screen(from.position.x, from.position.y),
                            to_screen(to.position.x, to.position.y),
                        ],
                        egui::Stroke::new(if lane.is_backbone { 1.15 } else { 0.65 }, color),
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
                let radius = if system.star_type == PortStarType::BlackHole {
                    2.8
                } else {
                    2.0
                };
                painter.circle_filled(
                    to_screen(system.position.x, system.position.y),
                    radius,
                    color,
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
