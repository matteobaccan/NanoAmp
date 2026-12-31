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
mod single_instance;
mod tray;
mod ui;
mod ui_scale;
mod win_assoc;
mod win_drag;

use eframe::egui;
use single_instance::{OpenMode, SingleInstanceGuard, SingleInstanceResult};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/icon-64.png");

#[derive(Debug, Default, PartialEq, Eq)]
struct CliArgs {
    paths: Vec<PathBuf>,
    enqueue: bool,
    new_instance: bool,
    register_os: bool,
    unregister_os: bool,
    screenshot_out: Option<PathBuf>,
}

fn parse_cli_args<I>(args: I) -> CliArgs
where
    I: IntoIterator<Item = OsString>,
{
    let mut parsed = CliArgs::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        if let Some(s) = arg.to_str() {
            match s {
                "--screenshot" => {
                    if let Some(dest) = iter.next() {
                        parsed.screenshot_out = Some(PathBuf::from(dest));
                    }
                    continue;
                }
                "--enqueue" | "-e" | "/ADD" | "/add" => {
                    parsed.enqueue = true;
                    continue;
                }
                "--new-instance" => {
                    parsed.new_instance = true;
                    continue;
                }
                "--register" => {
                    parsed.register_os = true;
                    continue;
                }
                "--unregister" => {
                    parsed.unregister_os = true;
                    continue;
                }
                _ => {}
            }
        }
        parsed.paths.push(PathBuf::from(arg));
    }
    parsed
}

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
    let mut cli = parse_cli_args(std::env::args_os().skip(1));
    cli.paths.retain(|p| p.exists());

    let config = config::AppConfig::load();

    if cli.register_os {
        let s = i18n::strings(config.language);
        let labels = win_assoc::ContextMenuLabels {
            play_file: s.ctx_play_file.to_string(),
            enqueue_file: s.ctx_enqueue_file.to_string(),
            play_folder: s.ctx_play_folder.to_string(),
            enqueue_folder: s.ctx_enqueue_folder.to_string(),
            app_description: s.win_app_desc.to_string(),
        };
        if win_assoc::register_windows_integration(&labels).is_ok() {
            win_assoc::open_windows_default_apps();
        }
        return Ok(());
    }
    if cli.unregister_os {
        let _ = win_assoc::unregister_windows_integration();
        return Ok(());
    }

    let open_mode = if cli.enqueue {
        OpenMode::Enqueue
    } else {
        OpenMode::Play
    };

    let single_instance = if cli.screenshot_out.is_some() || cli.new_instance {
        SingleInstanceGuard::dummy()
    } else {
        match SingleInstanceGuard::init_or_forward(open_mode, &cli.paths) {
            SingleInstanceResult::Primary(guard) => guard,
            SingleInstanceResult::Forwarded => return Ok(()),
        }
    };

    // The scale is only applied once the app runs, so size the first window for it here
    let ui_scale = ui_scale::sanitize(config.ui_scale);
    let initial_size =
        egui::Vec2::new(ui_scale::BASE_WIDTH, config.initial_window_height()) * ui_scale;

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("NanoAmp — Winamp-Style AI MP3 Player")
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(true)
        .with_inner_size(initial_size)
        .with_min_inner_size(ui_scale::MIN_SIZE * ui_scale)
        .with_drag_and_drop(true);

    if let Some(icon) = load_embedded_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let initial_paths = cli.paths;
    let screenshot_out = cli.screenshot_out;

    eframe::run_native(
        "NanoAmp",
        options,
        Box::new(move |cc| {
            Ok(Box::new(ui::NanoAmpApp::new(
                cc,
                config,
                initial_paths,
                open_mode,
                single_instance,
                screenshot_out,
            )))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_flags_and_paths() {
        let args = vec![
            OsString::from("--enqueue"),
            OsString::from("song1.mp3"),
            OsString::from("song2.flac"),
        ];
        let parsed = parse_cli_args(args);
        assert!(parsed.enqueue);
        assert!(!parsed.new_instance);
        assert_eq!(
            parsed.paths,
            vec![PathBuf::from("song1.mp3"), PathBuf::from("song2.flac")]
        );

        let args2 = vec![
            OsString::from("--new-instance"),
            OsString::from("--screenshot"),
            OsString::from("out.png"),
            OsString::from("/ADD"),
        ];
        let parsed2 = parse_cli_args(args2);
        assert!(parsed2.new_instance);
        assert!(parsed2.enqueue);
        assert_eq!(parsed2.screenshot_out, Some(PathBuf::from("out.png")));
        assert!(parsed2.paths.is_empty());

        let args3 = vec![OsString::from("--register")];
        assert!(parse_cli_args(args3).register_os);
        let args4 = vec![OsString::from("--unregister")];
        assert!(parse_cli_args(args4).unregister_os);
    }
}
