// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

//! UI scale presets and window sizing. All sizes are in egui points unless stated otherwise,
//! so a window of `BASE_WIDTH` points gets physically smaller or larger with the scale.

use eframe::egui::Vec2;

/// Width the main deck is designed for.
pub const BASE_WIDTH: f32 = 760.0;
pub const MIN_SIZE: Vec2 = Vec2::new(680.0, 66.0);

pub const DEFAULT_SCALE: f32 = 1.0;
/// Scales offered in the titlebar selector and stepped through with `Ctrl +` / `Ctrl -`.
pub const PRESETS: [f32; 5] = [0.75, 0.85, 1.0, 1.25, 1.5];

/// Height kept free for the taskbar / dock, in unscaled points. The toolkit only reports
/// the full monitor size, not its work area.
const TASKBAR_RESERVE: f32 = 48.0;

/// Makes a scale read from a hand-edited config safe to use.
pub fn sanitize(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.clamp(PRESETS[0], PRESETS[PRESETS.len() - 1])
    } else {
        DEFAULT_SCALE
    }
}

/// Next preset above or below `scale` (unchanged at either end).
pub fn step(scale: f32, up: bool) -> f32 {
    const EPS: f32 = 0.001;
    let next = if up {
        PRESETS.iter().copied().find(|p| *p > scale + EPS)
    } else {
        PRESETS.iter().rev().copied().find(|p| *p < scale - EPS)
    };
    next.unwrap_or(scale)
}

pub fn label(scale: f32) -> String {
    format!("{:.0}%", scale * 100.0)
}

/// Shrinks `size` to the visible part of the monitor. `monitor` is in points at the given
/// `scale`; when it is unknown (some Wayland compositors) the size is left alone.
pub fn fit_to_monitor(size: Vec2, monitor: Option<Vec2>, scale: f32) -> Vec2 {
    match monitor {
        Some(m) if m.x > 0.0 && m.y > 0.0 => {
            let usable_h = (m.y - TASKBAR_RESERVE / scale).max(MIN_SIZE.y);
            Vec2::new(size.x.min(m.x), size.y.min(usable_h))
        }
        _ => size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_through_presets_and_stops_at_the_ends() {
        assert_eq!(step(1.0, true), 1.25);
        assert_eq!(step(1.0, false), 0.85);
        assert_eq!(step(0.75, false), 0.75);
        assert_eq!(step(1.5, true), 1.5);
        // A hand-edited value between two presets moves to the nearest one in that direction
        assert_eq!(step(0.9, true), 1.0);
        assert_eq!(step(0.9, false), 0.85);
    }

    #[test]
    fn sanitizes_out_of_range_scales() {
        assert_eq!(sanitize(0.0), 0.75);
        assert_eq!(sanitize(40.0), 1.5);
        assert_eq!(sanitize(f32::NAN), DEFAULT_SCALE);
        assert_eq!(sanitize(0.9), 0.9);
    }

    #[test]
    fn fits_window_to_small_monitors_only() {
        let all_panels = Vec2::new(BASE_WIDTH, 922.0);
        let laptop = Vec2::new(1366.0, 768.0);
        assert_eq!(
            fit_to_monitor(all_panels, Some(laptop), 1.0),
            Vec2::new(BASE_WIDTH, 720.0)
        );
        // At 150% the same monitor is only 910x512 points
        assert_eq!(
            fit_to_monitor(all_panels, Some(laptop / 1.5), 1.5),
            Vec2::new(BASE_WIDTH, 480.0)
        );
        let full_hd = Vec2::new(1920.0, 1080.0);
        assert_eq!(fit_to_monitor(all_panels, Some(full_hd), 1.0), all_panels);
        assert_eq!(fit_to_monitor(all_panels, None, 1.0), all_panels);
    }
}
