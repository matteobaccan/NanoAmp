// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use eframe::egui;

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

    const VK_LBUTTON: i32 = 0x01;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;

    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> isize;
        fn GetCursorPos(lp_point: *mut Point) -> i32;
        fn GetWindowRect(hwnd: isize, lp_rect: *mut RectWin) -> i32;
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
    /// without Windows Aero Snap sticky edge lockups.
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
                    let new_x = pt.x - (cur_w as f32 * drag.grab_ratio_x).round() as i32;
                    let new_y = pt.y - drag.grab_y;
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
    }
}

pub use imp::WindowDragger;
