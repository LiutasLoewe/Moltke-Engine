fn main() -> eframe::Result<()> {
    eframe::run_native(
        "Moltke Engine",
        eframe::NativeOptions::default(),
        Box::new(|creation_context| Ok(Box::new(moltke_app::MoltkeApp::new(creation_context)))),
    )
}
