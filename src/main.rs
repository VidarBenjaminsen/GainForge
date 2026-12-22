#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analyze;
mod app;
mod audio;
mod demo;
mod logo;
mod model;
mod mp3;
mod persist;
mod theme;
mod ui;
mod wavio;

#[cfg(windows)]
mod tray;

fn main() -> eframe::Result {
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("GainForge")
            .with_app_id("com.GainForge.GainForge")
            .with_inner_size([1440.0, 860.0])
            .with_min_inner_size([1100.0, 680.0])
            .with_decorations(false),
        ..Default::default()
    };
    eframe::run_native(
        "GainForge",
        native,
        Box::new(|cc| Ok(Box::new(app::GainApp::new(cc)))),
    )
}
