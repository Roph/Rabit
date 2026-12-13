#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod editor;
mod midi;
mod model;
mod tbt;
mod theme;
mod ui;

use std::path::PathBuf;
use std::sync::Arc;

fn load_window_icon() -> Option<egui::IconData> {
    let candidates = [
        PathBuf::from("assets/logo.png"),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("assets").join("logo.png")))
            .unwrap_or_default(),
    ];
    for p in candidates {
        if !p.as_os_str().is_empty() && p.exists() {
            if let Ok(img) = image::open(&p) {
                let rgba = img.to_rgba8();
                let (width, height) = rgba.dimensions();
                return Some(egui::IconData {
                    rgba: rgba.into_raw(),
                    width,
                    height,
                });
            }
        }
    }
    None
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Rabit")
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([840.0, 520.0]);

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Rabit",
        native_options,
        Box::new(|cc| Ok(Box::new(ui::RabitApp::new(cc)))),
    )
}
