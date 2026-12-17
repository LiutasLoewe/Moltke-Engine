fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "Moltke Engine",
        options,
        Box::new(|creation_context| Ok(Box::new(moltke_app::MoltkeApp::new(creation_context)))),
    )
}
