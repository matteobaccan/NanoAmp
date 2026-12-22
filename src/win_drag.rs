// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use eframe::egui;

/// Magnetically snaps a window rectangle `(x, y, w, h)` to any edge of the monitor work area
/// (`work_left..work_right`, `work_top..work_bottom`) within `threshold` physical pixels.
pub fn snap_to_work_area(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
    threshold: i32,
) -> (i32, i32) {
    let mut sx = x;
    let mut sy = y;

    if (x - work_left).abs() <= threshold {
        sx = work_left;
    } else if ((x + w) - work_right).abs() <= threshold {
        sx = work_right - w;
    }

    if (y - work_top).abs() <= threshold {
        sy = work_top;
    } else if ((y + h) - work_bottom).abs() <= threshold {
        sy = work_bottom - h;
    }

    (sx, sy)
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct RectWin {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: RectWin,
        rc_work: RectWin,
        dw_flags: u32,
    }

    impl Default for MonitorInfo {
        fn default() -> Self {
            Self {
                cb_size: std::mem::size_of::<MonitorInfo>() as u32,
                rc_monitor: RectWin::default(),
                rc_work: RectWin::default(),
                dw_flags: 0,
            }
        }
    }

    const VK_LBUTTON: i32 = 0x01;
    const VK_SHIFT: i32 = 0x10;
    const MONITOR_DEFAULTTONEAREST: u32 = 0x0000_0002;
    const SNAP_THRESHOLD_PX: i32 = 14;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;

    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> isize;
        fn GetCursorPos(lp_point: *mut Point) -> i32;
        fn GetWindowRect(hwnd: isize, lp_rect: *mut RectWin) -> i32;
        fn MonitorFromPoint(pt: Point, dw_flags: u32) -> isize;
        fn MonitorFromWindow(hwnd: isize, dw_flags: u32) -> isize;
        fn GetMonitorInfoW(hmonitor: isize, lpmi: *mut MonitorInfo) -> i32;
        fn SetWindowPos(
            hwnd: isize,
            hwnd_insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
        fn GetAsyncKeyState(vkey: i32) -> i16;
    }

    #[derive(Default)]
    struct ActiveDrag {
        hwnd: isize,
        grab_ratio_x: f32,
        grab_y: i32,
        last_x: i32,
        last_y: i32,
    }

    /// Physical-pixel Win32 window dragger that glides seamlessly across all
    /// monitors (including negative-X left monitors and mixed-DPI boundaries)
    /// with gentle magnetic screen-edge snapping (hold Shift to bypass).
    #[derive(Default)]
    pub struct WindowDragger {
        active: Option<ActiveDrag>,
    }

    impl WindowDragger {
        pub fn begin(&mut self, _ctx: &egui::Context) {
            unsafe {
                let hwnd = GetForegroundWindow();
                if hwnd == 0 {
                    return;
                }
                let mut pt = Point::default();
                let mut rect = RectWin::default();
                if GetCursorPos(&mut pt) == 0 || GetWindowRect(hwnd, &mut rect) == 0 {
                    return;
                }
                let width = (rect.right - rect.left).max(1);
                let grab_ratio_x = ((pt.x - rect.left) as f32 / width as f32).clamp(0.0, 1.0);
                let grab_y = (pt.y - rect.top).clamp(0, 64);
                self.active = Some(ActiveDrag {
                    hwnd,
                    grab_ratio_x,
                    grab_y,
                    last_x: rect.left,
                    last_y: rect.top,
                });
            }
        }

        pub fn update(&mut self, ctx: &egui::Context) -> bool {
            let Some(drag) = self.active.as_mut() else {
                return false;
            };
            unsafe {
                let lbutton_down = (GetAsyncKeyState(VK_LBUTTON) as u16 & 0x8000) != 0;
                if !lbutton_down {
                    self.active = None;
                    return false;
                }
                let mut pt = Point::default();
                let mut rect = RectWin::default();
                if GetCursorPos(&mut pt) != 0 && GetWindowRect(drag.hwnd, &mut rect) != 0 {
                    let cur_w = (rect.right - rect.left).max(1);
                    let cur_h = (rect.bottom - rect.top).max(1);
                    let mut new_x = pt.x - (cur_w as f32 * drag.grab_ratio_x).round() as i32;
                    let mut new_y = pt.y - drag.grab_y;

                    // Magnetic screen-edge snap against the current monitor's work area (taskbar-aware);
                    // hold Shift while dragging to bypass snapping.
                    let shift_down = (GetAsyncKeyState(VK_SHIFT) as u16 & 0x8000) != 0;
                    if !shift_down {
                        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
                        if hmon != 0 {
                            let mut mi = MonitorInfo::default();
                            if GetMonitorInfoW(hmon, &mut mi) != 0 {
                                let (sx, sy) = snap_to_work_area(
                                    new_x,
                                    new_y,
                                    cur_w,
                                    cur_h,
                                    mi.rc_work.left,
                                    mi.rc_work.top,
                                    mi.rc_work.right,
                                    mi.rc_work.bottom,
                                    SNAP_THRESHOLD_PX,
                                );
                                new_x = sx;
                                new_y = sy;
                            }
                        }
                    }

                    if new_x != drag.last_x || new_y != drag.last_y {
                        SetWindowPos(
                            drag.hwnd,
                            0,
                            new_x,
                            new_y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                        drag.last_x = new_x;
                        drag.last_y = new_y;
                    }
                }
            }
            ctx.request_repaint();
            true
        }

        /// Docks the foreground NanoAmp window flush to the top or bottom edge of the
        /// current monitor's work area (respecting the taskbar).
        pub fn dock_vertical(&self, top: bool) {
            unsafe {
                let hwnd = GetForegroundWindow();
                if hwnd == 0 {
                    return;
                }
                let mut rect = RectWin::default();
                if GetWindowRect(hwnd, &mut rect) == 0 {
                    return;
                }
                let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                if hmon == 0 {
                    return;
                }
                let mut mi = MonitorInfo::default();
                if GetMonitorInfoW(hmon, &mut mi) == 0 {
                    return;
                }
                let cur_w = (rect.right - rect.left).max(1);
                let cur_h = (rect.bottom - rect.top).max(1);
                let min_x = mi.rc_work.left;
                let max_x = (mi.rc_work.right - cur_w).max(min_x);
                let target_x = rect.left.clamp(min_x, max_x);
                let target_y = if top {
                    mi.rc_work.top
                } else {
                    (mi.rc_work.bottom - cur_h).max(mi.rc_work.top)
                };
                SetWindowPos(
                    hwnd,
                    0,
                    target_x,
                    target_y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::*;
    use egui::ViewportCommand;

    #[derive(Default)]
    pub struct WindowDragger;

    impl WindowDragger {
        pub fn begin(&mut self, ctx: &egui::Context) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }

        pub fn update(&mut self, _ctx: &egui::Context) -> bool {
            false
        }

        pub fn dock_vertical(&self, _top: bool) {}
    }
}

pub use imp::WindowDragger;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magnetic_snap_clamps_near_work_area_edges_including_negative_x() {
        // Left secondary monitor: x in [-1920..0], y in [0..1040] (above 40px taskbar)
        assert_eq!(
            snap_to_work_area(-1912, 8, 760, 66, -1920, 0, 0, 1040, 14),
            (-1920, 0)
        );
        // Bottom-right corner snap
        assert_eq!(
            snap_to_work_area(-768, 966, 760, 66, -1920, 0, 0, 1040, 14),
            (-760, 974)
        );
        // Middle of screen stays untouched
        assert_eq!(
            snap_to_work_area(-1200, 400, 760, 66, -1920, 0, 0, 1040, 14),
            (-1200, 400)
        );
    }
}
