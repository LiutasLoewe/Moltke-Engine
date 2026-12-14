use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(egui::vec2(1600.0, 1000.0))
            .with_min_inner_size(egui::vec2(1100.0, 700.0)),
        ..Default::default()
    };
    eframe::run_native(
        "Stellar Reach",
        options,
        Box::new(|creation_context| {
            Ok(Box::new(stellar_reach::StellarReachApp::new(
                creation_context,
            )))
        }),
    )
}
