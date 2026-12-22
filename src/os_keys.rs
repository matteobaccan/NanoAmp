// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use eframe::egui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalKeyEvent {
    PlayPause,
    Next,
    Prev,
    Stop,
}

const HK_MEDIA_PLAY_PAUSE: usize = 1;
const HK_MEDIA_NEXT: usize = 2;
const HK_MEDIA_PREV: usize = 3;
const HK_MEDIA_STOP: usize = 4;
const HK_COMBO_PLAY_PAUSE: usize = 5;
const HK_COMBO_NEXT: usize = 6;
const HK_COMBO_PREV: usize = 7;
const HK_COMBO_STOP: usize = 8;

#[cfg(any(target_os = "windows", test))]
fn hotkey_id_to_event(id: usize) -> Option<GlobalKeyEvent> {
    match id {
        HK_MEDIA_PLAY_PAUSE | HK_COMBO_PLAY_PAUSE => Some(GlobalKeyEvent::PlayPause),
        HK_MEDIA_NEXT | HK_COMBO_NEXT => Some(GlobalKeyEvent::Next),
        HK_MEDIA_PREV | HK_COMBO_PREV => Some(GlobalKeyEvent::Prev),
        HK_MEDIA_STOP | HK_COMBO_STOP => Some(GlobalKeyEvent::Stop),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::Arc;

    const HWND_MESSAGE: isize = -3;
    const WM_DESTROY: u32 = 0x0002;
    const WM_CLOSE: u32 = 0x0010;
    const WM_HOTKEY: u32 = 0x0312;
    const WM_APP: u32 = 0x8000;
    const WM_HK_SET_ENABLED: u32 = WM_APP + 21;

    const MOD_ALT: u32 = 0x0001;
    const MOD_CONTROL: u32 = 0x0002;
    const MOD_NOREPEAT: u32 = 0x4000;

    const VK_SPACE: u32 = 0x20;
    const VK_LEFT: u32 = 0x25;
    const VK_RIGHT: u32 = 0x27;
    const VK_DOWN: u32 = 0x28;
    const VK_MEDIA_NEXT_TRACK: u32 = 0xB0;
    const VK_MEDIA_PREV_TRACK: u32 = 0xB1;
    const VK_MEDIA_STOP: u32 = 0xB2;
    const VK_MEDIA_PLAY_PAUSE: u32 = 0xB3;

    const HOTKEY_SPECS: &[(i32, u32, u32)] = &[
        (HK_MEDIA_PLAY_PAUSE as i32, MOD_NOREPEAT, VK_MEDIA_PLAY_PAUSE),
        (HK_MEDIA_NEXT as i32, MOD_NOREPEAT, VK_MEDIA_NEXT_TRACK),
        (HK_MEDIA_PREV as i32, MOD_NOREPEAT, VK_MEDIA_PREV_TRACK),
        (HK_MEDIA_STOP as i32, MOD_NOREPEAT, VK_MEDIA_STOP),
        (
            HK_COMBO_PLAY_PAUSE as i32,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            VK_SPACE,
        ),
        (
            HK_COMBO_NEXT as i32,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            VK_RIGHT,
        ),
        (
            HK_COMBO_PREV as i32,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            VK_LEFT,
        ),
        (
            HK_COMBO_STOP as i32,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            VK_DOWN,
        ),
    ];

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: isize,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: Point,
        l_private: u32,
    }

    #[repr(C)]
    struct WndClassW {
        style: u32,
        lpfn_wnd_proc: Option<unsafe extern "system" fn(isize, u32, usize, isize) -> isize>,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: isize,
        h_icon: isize,
        h_cursor: isize,
        hbr_background: isize,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> isize;
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(lp_wnd_class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            h_wnd_parent: isize,
            h_menu: isize,
            h_instance: isize,
            lp_param: *const std::ffi::c_void,
        ) -> isize;
        fn DestroyWindow(h_wnd: isize) -> i32;
        fn DefWindowProcW(h_wnd: isize, msg: u32, w_param: usize, l_param: isize) -> isize;
        fn GetMessageW(
            lp_msg: *mut Msg,
            h_wnd: isize,
            w_msg_filter_min: u32,
            w_msg_filter_max: u32,
        ) -> i32;
        fn DispatchMessageW(lp_msg: *const Msg) -> isize;
        fn PostMessageW(h_wnd: isize, msg: u32, w_param: usize, l_param: isize) -> i32;
        fn PostQuitMessage(n_exit_code: i32);
        fn RegisterHotKey(h_wnd: isize, id: i32, fs_modifiers: u32, vk: u32) -> i32;
        fn UnregisterHotKey(h_wnd: isize, id: i32) -> i32;
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn register_all(hwnd: isize) {
        for &(id, mods, vk) in HOTKEY_SPECS {
            let _ = RegisterHotKey(hwnd, id, mods, vk);
        }
    }

    unsafe fn unregister_all(hwnd: isize) {
        for &(id, _, _) in HOTKEY_SPECS {
            let _ = UnregisterHotKey(hwnd, id);
        }
    }

    unsafe extern "system" fn hk_wnd_proc(
        hwnd: isize,
        msg: u32,
        w_param: usize,
        l_param: isize,
    ) -> isize {
        match msg {
            WM_CLOSE => {
                unregister_all(hwnd);
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w_param, l_param),
        }
    }

    pub struct GlobalHotkeys {
        rx: Receiver<GlobalKeyEvent>,
        hwnd: Arc<AtomicIsize>,
        enabled: Arc<AtomicBool>,
    }

    impl GlobalHotkeys {
        pub fn new(ctx: egui::Context, initial_enabled: bool) -> Self {
            let (tx, rx): (Sender<GlobalKeyEvent>, Receiver<GlobalKeyEvent>) = mpsc::channel();
            let hwnd_cell = Arc::new(AtomicIsize::new(0));
            let enabled = Arc::new(AtomicBool::new(initial_enabled));

            let hwnd_bg = Arc::clone(&hwnd_cell);
            let enabled_bg = Arc::clone(&enabled);

            std::thread::spawn(move || unsafe {
                let hinst = GetModuleHandleW(ptr::null());
                let class_name = to_wide("NanoAmpGlobalHotkeysWnd");
                let wc = WndClassW {
                    style: 0,
                    lpfn_wnd_proc: Some(hk_wnd_proc),
                    cb_cls_extra: 0,
                    cb_wnd_extra: 0,
                    h_instance: hinst,
                    h_icon: 0,
                    h_cursor: 0,
                    hbr_background: 0,
                    lpsz_menu_name: ptr::null(),
                    lpsz_class_name: class_name.as_ptr(),
                };
                let _ = RegisterClassW(&wc);

                let hwnd = CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    class_name.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    0,
                    hinst,
                    ptr::null(),
                );
                if hwnd == 0 {
                    return;
                }
                hwnd_bg.store(hwnd, Ordering::Release);

                let mut registered = false;
                if enabled_bg.load(Ordering::Acquire) {
                    register_all(hwnd);
                    registered = true;
                }

                let mut msg = Msg {
                    hwnd: 0,
                    message: 0,
                    w_param: 0,
                    l_param: 0,
                    time: 0,
                    pt: Point::default(),
                    l_private: 0,
                };
                while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                    if msg.message == WM_HOTKEY {
                        if let Some(ev) = hotkey_id_to_event(msg.w_param) {
                            let _ = tx.send(ev);
                            ctx.request_repaint();
                        }
                    } else if msg.message == WM_HK_SET_ENABLED {
                        let want = msg.w_param != 0;
                        if want && !registered {
                            register_all(hwnd);
                            registered = true;
                        } else if !want && registered {
                            unregister_all(hwnd);
                            registered = false;
                        }
                    } else {
                        DispatchMessageW(&msg);
                    }
                }
                if registered {
                    unregister_all(hwnd);
                }
                hwnd_bg.store(0, Ordering::Release);
            });

            Self {
                rx,
                hwnd: hwnd_cell,
                enabled,
            }
        }

        pub fn set_enabled(&self, on: bool) {
            self.enabled.store(on, Ordering::Release);
            let hwnd = self.hwnd.load(Ordering::Acquire);
            if hwnd != 0 {
                unsafe {
                    PostMessageW(hwnd, WM_HK_SET_ENABLED, usize::from(on), 0);
                }
            }
        }

        pub fn poll(&self) -> Vec<GlobalKeyEvent> {
            let mut out = Vec::new();
            while let Ok(ev) = self.rx.try_recv() {
                out.push(ev);
            }
            out
        }

        pub fn shutdown(&self) {
            let hwnd = self.hwnd.swap(0, Ordering::AcqRel);
            if hwnd != 0 {
                unsafe {
                    unregister_all(hwnd);
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
        }
    }

    impl Drop for GlobalHotkeys {
        fn drop(&mut self) {
            self.shutdown();
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::*;

    pub struct GlobalHotkeys;

    impl GlobalHotkeys {
        pub fn new(_ctx: egui::Context, _initial_enabled: bool) -> Self {
            Self
        }

        pub fn set_enabled(&self, _on: bool) {}

        pub fn poll(&self) -> Vec<GlobalKeyEvent> {
            Vec::new()
        }

        pub fn shutdown(&self) {}
    }
}

pub use imp::GlobalHotkeys;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_media_and_combo_hotkey_ids_to_events() {
        assert_eq!(hotkey_id_to_event(HK_MEDIA_PLAY_PAUSE), Some(GlobalKeyEvent::PlayPause));
        assert_eq!(hotkey_id_to_event(HK_COMBO_PLAY_PAUSE), Some(GlobalKeyEvent::PlayPause));
        assert_eq!(hotkey_id_to_event(HK_MEDIA_NEXT), Some(GlobalKeyEvent::Next));
        assert_eq!(hotkey_id_to_event(HK_COMBO_NEXT), Some(GlobalKeyEvent::Next));
        assert_eq!(hotkey_id_to_event(HK_MEDIA_PREV), Some(GlobalKeyEvent::Prev));
        assert_eq!(hotkey_id_to_event(HK_COMBO_PREV), Some(GlobalKeyEvent::Prev));
        assert_eq!(hotkey_id_to_event(HK_MEDIA_STOP), Some(GlobalKeyEvent::Stop));
        assert_eq!(hotkey_id_to_event(HK_COMBO_STOP), Some(GlobalKeyEvent::Stop));
        assert_eq!(hotkey_id_to_event(999), None);
    }
}
