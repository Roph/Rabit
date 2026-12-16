#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod editor;
mod ipc;
mod midi;
mod midi2tab;
mod model;
mod tbt;
mod theme;
mod ui;

use std::path::PathBuf;
use std::sync::Arc;

pub mod embedded_songs {
    include!(concat!(env!("OUT_DIR"), "/embedded_tbts.rs"));
}

#[cfg(has_embedded_logo)]
pub const EMBEDDED_LOGO_PNG: Option<&[u8]> = Some(include_bytes!("../assets/logo.png"));
#[cfg(not(has_embedded_logo))]
pub const EMBEDDED_LOGO_PNG: Option<&[u8]> = None;

pub fn load_logo_rgba() -> Option<(Vec<u8>, u32, u32)> {
    if let Some(bytes) = EMBEDDED_LOGO_PNG {
        if let Ok(img) = image::load_from_memory(bytes) {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            return Some((rgba.into_raw(), w, h));
        }
    }

    let mut candidates = vec![PathBuf::from("assets/logo.png")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets").join("logo.png"));
            if let Some(up2) = dir.parent().and_then(|p| p.parent()) {
                candidates.push(up2.join("assets").join("logo.png"));
            }
        }
    }
    for p in candidates {
        if p.exists() {
            if let Ok(img) = image::open(&p) {
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                return Some((rgba.into_raw(), w, h));
            }
        }
    }
    None
}

fn main() -> eframe::Result<()> {
    let cli_paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    let ipc_handle = match ipc::startup_or_forward(&cli_paths) {
        ipc::InstanceStartup::ForwardedToExisting => return Ok(()),
        ipc::InstanceStartup::Primary(handle) => handle,
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id("rabit")
        .with_title("Untitled — Rabit")
        .with_decorations(false)
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([840.0, 520.0]);

    if let Some((rgba, width, height)) = load_logo_rgba() {
        viewport = viewport.with_icon(Arc::new(egui::IconData {
            rgba,
            width,
            height,
        }));
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Rabit",
        native_options,
        Box::new(move |cc| {
            ipc_handle.set_egui_context(cc.egui_ctx.clone());
            Ok(Box::new(ui::RabitApp::new(cc, cli_paths, Some(ipc_handle))))
        }),
    )
}
