use eframe::egui;

use crate::GameSession;

/// Initial desktop shell for Stellar Reach.
pub struct StellarReachApp {
    session: GameSession,
    seed_input: String,
    status_message: String,
}

impl StellarReachApp {
    pub fn new(_creation_context: &eframe::CreationContext<'_>) -> Self {
        Self {
            session: GameSession::new(42),
            seed_input: "42".to_owned(),
            status_message: "Campaign initialized. The simulation is ready.".to_owned(),
        }
    }
}

impl eframe::App for StellarReachApp {
    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(context, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(28.0);
                ui.heading(egui::RichText::new("STELLAR REACH").size(34.0).strong());
                ui.label("An original sci-fi grand-strategy game powered by Moltke Engine");
                ui.add_space(12.0);
            });

            ui.separator();
            ui.add_space(8.0);

            ui.heading("Campaign");
            ui.horizontal(|ui| {
                ui.label("Galaxy seed:");
                ui.text_edit_singleline(&mut self.seed_input);
                if ui.button("New campaign").clicked() {
                    match self.seed_input.trim().parse::<u64>() {
                        Ok(seed) => {
                            self.session.reset(seed);
                            self.status_message =
                                format!("New campaign initialized with seed {seed}.");
                        }
                        Err(_) => {
                            self.status_message =
                                "Please enter a valid unsigned integer for the seed.".to_owned();
                        }
                    }
                }
            });

            ui.horizontal(|ui| {
                ui.label(format!("Seed: {}", self.session.seed()));
                ui.separator();
                ui.label(format!(
                    "Simulation tick: {}",
                    self.session.current_tick().0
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

            ui.add_space(8.0);
            ui.label(&self.status_message);

            ui.add_space(20.0);
            ui.separator();
            ui.label(
                egui::RichText::new("Development build · Phase 1: project foundation")
                    .small()
                    .weak(),
            );
        });
    }
}
