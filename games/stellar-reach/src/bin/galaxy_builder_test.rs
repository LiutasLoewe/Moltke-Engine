use eframe::egui;
use stellar_reach::galaxy_builder_port::{
    GalaxyBuilderPortGenerator, PortGalaxy, PortGalaxyShape, PortGenerationParameters,
    PortStarType, MAX_SYSTEM_COUNT, MIN_SYSTEM_COUNT,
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
    status: String,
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
                self.status = String::from("Seed must be an unsigned integer. Use 0 for random.");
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
            }
            Err(error) => {
                self.status = format!("Generation failed: {error}");
                self.galaxy = None;
            }
        }
    }

    fn set_size_preset(&mut self, preset: GalaxySizePreset) {
        self.size_preset = preset;
        if let Some(count) = preset.system_count() {
            self.parameters.system_count = count;
        }
    }
}

impl eframe::App for GalaxyBuilderTestApp {
    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        egui::SidePanel::left("galaxy-builder-test-controls")
            .resizable(true)
            .default_width(310.0)
            .show(context, |ui| {
                ui.heading("GalaxyBuilder Rust port");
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
                            {
                                self.set_size_preset(preset);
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
                        egui::Slider::new(&mut self.parameters.spiral_arms, 1..=12)
                            .text("Spiral arms"),
                    );
                    ui.add(
                        egui::Slider::new(
                            &mut self.parameters.spiral_tightness,
                            0.0..=3.0,
                        )
                        .text("Spiral tightness"),
                    );
                    ui.add(
                        egui::Slider::new(&mut self.parameters.core_radius, 0.0..=0.8)
                            .text("Core radius"),
                    );
                }

                ui.add(
                    egui::Slider::new(&mut self.parameters.edge_radius, 0.1..=1.0)
                        .text("Edge radius"),
                );

                ui.horizontal(|ui| {
                    ui.label("Seed");
                    ui.text_edit_singleline(&mut self.seed_text);
                });
                ui.small("Seed 0 generates a new random galaxy each time.");

                ui.checkbox(&mut self.show_lanes, "Show travel lanes");
                ui.checkbox(&mut self.show_system_names, "Show system names");
                ui.add_space(8.0);

                if ui
                    .add_sized(
                        [ui.available_width(), 34.0],
                        egui::Button::new("Generate galaxy"),
                    )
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
                    ui.monospace(format!(
                        "Planets: {}",
                        galaxy.systems.iter().map(|system| system.planets.len()).sum::<usize>()
                    ));
                    ui.monospace(format!("Travel lanes: {}", galaxy.travel_lanes.len()));
                }

                ui.separator();
                ui.small("The production Stellar Reach generator is not used or modified.");
            });

        egui::CentralPanel::default().show(context, |ui| {
            ui.heading("Galaxy map");
            ui.label("The map is drawn directly from the translated GalaxyBuilder coordinates.");
            let available = ui.available_size();
            let (response, painter) = ui.allocate_painter(available, egui::Sense::hover());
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
                let normalized_x = x / galaxy.width - 0.5;
                let normalized_y = y / galaxy.height - 0.5;
                egui::pos2(
                    map_rect.center().x + normalized_x as f32 * map_rect.width() * 0.92,
                    map_rect.center().y - normalized_y as f32 * map_rect.height() * 0.92,
                )
            };

            if self.show_lanes {
                for lane in &galaxy.travel_lanes {
                    let Some(from) = galaxy.systems.get(lane.from_system as usize - 1) else {
                        continue;
                    };
                    let Some(to) = galaxy.systems.get(lane.to_system as usize - 1) else {
                        continue;
                    };
                    painter.line_segment(
                        [
                            to_screen(from.position.x, from.position.y),
                            to_screen(to.position.x, to.position.y),
                        ],
                        egui::Stroke::new(
                            0.7,
                            egui::Color32::from_rgba_unmultiplied(35, 100, 133, 105),
                        ),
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
                painter.circle_filled(point, 2.0, color);
                if self.show_system_names {
                    painter.text(
                        point + egui::vec2(4.0, -4.0),
                        egui::Align2::LEFT_BOTTOM,
                        &system.name,
                        egui::FontId::proportional(9.0),
                        egui::Color32::from_rgb(190, 202, 220),
                    );
                }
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
