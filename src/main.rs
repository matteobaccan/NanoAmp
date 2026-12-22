// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod config;
mod dsp;
mod i18n;
mod metadata;
mod os_keys;
mod radio;
mod tray;
mod ui;
mod win_drag;

use eframe::egui;
use std::path::PathBuf;
use std::sync::Arc;

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/icon-64.png");

fn load_embedded_icon() -> Option<Arc<egui::IconData>> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}

fn main() -> eframe::Result<()> {
    let mut initial_paths: Vec<PathBuf> = Vec::new();
    let mut screenshot_out: Option<PathBuf> = None;
    let mut raw_args = std::env::args_os().skip(1);
    while let Some(arg) = raw_args.next() {
        if arg == "--screenshot" {
            if let Some(dest) = raw_args.next() {
                screenshot_out = Some(PathBuf::from(dest));
            }
        } else {
            let p = PathBuf::from(arg);
            if p.exists() {
                initial_paths.push(p);
            }
        }
    }

    let config = config::AppConfig::load();
    let initial_h = config.initial_window_height();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("NanoAmp — Winamp-Style AI MP3 Player")
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(true)
        .with_inner_size([760.0, initial_h])
        .with_min_inner_size([680.0, 66.0])
        .with_drag_and_drop(true);

    if let Some(icon) = load_embedded_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "NanoAmp",
        options,
        Box::new(move |cc| {
            Ok(Box::new(ui::NanoAmpApp::new(
                cc,
                config,
                initial_paths,
                screenshot_out,
            )))
        }),
    )
}
