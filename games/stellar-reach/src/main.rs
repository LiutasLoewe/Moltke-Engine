fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions::default();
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
