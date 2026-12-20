// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use eframe::egui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    Restore,
    PlayPause,
    Next,
    Prev,
    Stop,
    Exit,
}

#[derive(Debug, Clone)]
pub struct TrayMenuLabels {
    pub restore: String,
    pub play_pause: String,
    pub next: String,
    pub prev: String,
    pub stop: String,
    pub exit: String,
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Mutex};

    const TRAY_ICON_PNG: &[u8] = include_bytes!("../assets/icon-64.png");

    const WM_NULL: u32 = 0x0000;
    const WM_DESTROY: u32 = 0x0002;
    const WM_CLOSE: u32 = 0x0010;
    const WM_LBUTTONUP: isize = 0x0202;
    const WM_LBUTTONDBLCLK: isize = 0x0203;
    const WM_RBUTTONUP: isize = 0x0205;
    const WM_CONTEXTMENU: isize = 0x007B;
    const WM_APP: u32 = 0x8000;
    const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
    const WM_TRAY_SHOW: u32 = WM_APP + 10;
    const WM_TRAY_HIDE: u32 = WM_APP + 11;
    const WM_TRAY_UPDATE_TIP: u32 = WM_APP + 12;
    const WM_TRAY_UPDATE_ICON: u32 = WM_APP + 13;

    const NIM_ADD: u32 = 0x0000_0000;
    const NIM_MODIFY: u32 = 0x0000_0001;
    const NIM_DELETE: u32 = 0x0000_0002;

    const NIF_MESSAGE: u32 = 0x0000_0001;
    const NIF_ICON: u32 = 0x0000_0002;
    const NIF_TIP: u32 = 0x0000_0004;

    const IMAGE_ICON: u32 = 1;
    const LR_DEFAULTCOLOR: u32 = 0x0000_0000;
    const IDI_APPLICATION: usize = 32512;

    const MF_STRING: u32 = 0x0000_0000;
    const MF_SEPARATOR: u32 = 0x0000_0800;
    const TPM_RIGHTBUTTON: u32 = 0x0002;
    const TPM_NONOTIFY: u32 = 0x0080;
    const TPM_RETURNCMD: u32 = 0x0100;

    const CMD_RESTORE: usize = 1001;
    const CMD_PLAY_PAUSE: usize = 1002;
    const CMD_NEXT: usize = 1003;
    const CMD_PREV: usize = 1004;
    const CMD_STOP: usize = 1005;
    const CMD_EXIT: usize = 1006;

    const GWLP_USERDATA: i32 = -21;
    const BI_RGB: u32 = 0;
    const DIB_RGB_COLORS: u32 = 0;

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    struct BitmapInfo {
        bmi_header: BitmapInfoHeader,
        bmi_colors: [u32; 1],
    }

    #[repr(C)]
    struct IconInfo {
        f_icon: i32,
        x_hotspot: u32,
        y_hotspot: u32,
        hbm_mask: isize,
        hbm_color: isize,
    }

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

    #[repr(C)]
    struct NotifyIconDataW {
        cb_size: u32,
        hwnd: isize,
        u_id: u32,
        u_flags: u32,
        u_callback_message: u32,
        h_icon: isize,
        sz_tip: [u16; 128],
        dw_state: u32,
        dw_state_mask: u32,
        sz_info: [u16; 256],
        u_timeout_or_version: u32,
        sz_info_title: [u16; 64],
        dw_info_flags: u32,
        guid_item: [u8; 16],
        h_balloon_icon: isize,
    }

    impl NotifyIconDataW {
        fn new(hwnd: isize, h_icon: isize) -> Self {
            Self {
                cb_size: std::mem::size_of::<Self>() as u32,
                hwnd,
                u_id: 1,
                u_flags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                u_callback_message: WM_TRAY_CALLBACK,
                h_icon,
                sz_tip: [0; 128],
                dw_state: 0,
                dw_state_mask: 0,
                sz_info: [0; 256],
                u_timeout_or_version: 0,
                sz_info_title: [0; 64],
                dw_info_flags: 0,
                guid_item: [0; 16],
                h_balloon_icon: 0,
            }
        }

        fn set_tip(&mut self, tip: &str) {
            self.sz_tip.fill(0);
            for (dst, ch) in self.sz_tip.iter_mut().take(127).zip(tip.encode_utf16()) {
                *dst = ch;
            }
        }
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> isize;
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(lp_wnd_class: *const WndClassW) -> u16;
        fn RegisterWindowMessageW(lp_string: *const u16) -> u32;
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
            lp_param: *const c_void,
        ) -> isize;
        fn DestroyWindow(hwnd: isize) -> i32;
        fn DefWindowProcW(hwnd: isize, msg: u32, w_param: usize, l_param: isize) -> isize;
        fn GetMessageW(lp_msg: *mut Msg, hwnd: isize, w_msg_filter_min: u32, w_msg_filter_max: u32) -> i32;
        fn TranslateMessage(lp_msg: *const Msg) -> i32;
        fn DispatchMessageW(lp_msg: *const Msg) -> isize;
        fn PostQuitMessage(n_exit_code: i32);
        fn PostMessageW(hwnd: isize, msg: u32, w_param: usize, l_param: isize) -> i32;
        fn SendMessageW(hwnd: isize, msg: u32, w_param: usize, l_param: isize) -> isize;
        fn SetWindowLongPtrW(hwnd: isize, n_index: i32, dw_new_long: isize) -> isize;
        fn GetWindowLongPtrW(hwnd: isize, n_index: i32) -> isize;
        fn LoadImageW(
            h_inst: isize,
            name: *const u16,
            r#type: u32,
            cx: i32,
            cy: i32,
            fu_load: u32,
        ) -> isize;
        fn LoadIconW(h_instance: isize, lp_icon_name: *const u16) -> isize;
        fn CreateIconIndirect(piconinfo: *const IconInfo) -> isize;
        fn DestroyIcon(h_icon: isize) -> i32;
        fn CreatePopupMenu() -> isize;
        fn AppendMenuW(h_menu: isize, u_flags: u32, u_id_new_item: usize, lp_new_item: *const u16) -> i32;
        fn TrackPopupMenu(
            h_menu: isize,
            u_flags: u32,
            x: i32,
            y: i32,
            n_reserved: i32,
            hwnd: isize,
            prc_rect: *const c_void,
        ) -> i32;
        fn DestroyMenu(h_menu: isize) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn GetCursorPos(lp_point: *mut Point) -> i32;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn Shell_NotifyIconW(dw_message: u32, lp_data: *const NotifyIconDataW) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateDIBSection(
            hdc: isize,
            pbmi: *const BitmapInfo,
            usage: u32,
            ppv_bits: *mut *mut c_void,
            h_section: isize,
            offset: u32,
        ) -> isize;
        fn CreateBitmap(
            n_width: i32,
            n_height: i32,
            n_planes: u32,
            n_bit_count: u32,
            lp_bits: *const c_void,
        ) -> isize;
        fn DeleteObject(ho: isize) -> i32;
    }

    /// Creates a crisp 32x32 Win32 HICON from the embedded NanoAmp logo with a
    /// high-contrast glowing red `REC` LED dot in the bottom-right corner.
    unsafe fn create_rec_badge_icon() -> Option<isize> {
        let img = image::load_from_memory(TRAY_ICON_PNG).ok()?.to_rgba8();
        let size = 32usize;
        let resized = image::imageops::resize(
            &img,
            size as u32,
            size as u32,
            image::imageops::FilterType::Triangle,
        );

        let mut bgra = vec![0u8; size * size * 4];
        let cx = 23.2_f32;
        let cy = 23.2_f32;
        let outer_r = 8.0_f32;
        let inner_r = 6.3_f32;

        for y in 0..size {
            for x in 0..size {
                let p = resized.get_pixel(x as u32, y as u32).0;
                let mut r = p[0];
                let mut g = p[1];
                let mut b = p[2];
                let mut a = p[3];

                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let dist = dx.hypot(dy);

                if dist <= outer_r {
                    if dist <= inner_r {
                        // Bright hardware LED red with subtle top-left specular highlight
                        let hl = ((dx + 2.2).hypot(dy + 2.2) / 3.2).clamp(0.0, 1.0);
                        r = 255;
                        g = (40.0 + (1.0 - hl) * 85.0) as u8;
                        b = (40.0 + (1.0 - hl) * 85.0) as u8;
                        a = 255;
                    } else {
                        // Crisp dark bezel ring so the red dot stands out on light & dark taskbars
                        r = 18;
                        g = 18;
                        b = 20;
                        a = 255;
                    }
                }

                let idx = (y * size + x) * 4;
                bgra[idx] = b;
                bgra[idx + 1] = g;
                bgra[idx + 2] = r;
                bgra[idx + 3] = a;
            }
        }

        let bmi = BitmapInfo {
            bmi_header: BitmapInfoHeader {
                bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                bi_width: size as i32,
                bi_height: -(size as i32), // top-down DIB
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: BI_RGB,
                bi_size_image: (size * size * 4) as u32,
                bi_x_pels_per_meter: 0,
                bi_y_pels_per_meter: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            },
            bmi_colors: [0],
        };

        let mut bits: *mut c_void = ptr::null_mut();
        let hbm_color = CreateDIBSection(0, &bmi, DIB_RGB_COLORS, &mut bits, 0, 0);
        if hbm_color == 0 || bits.is_null() {
            if hbm_color != 0 {
                DeleteObject(hbm_color);
            }
            return None;
        }
        ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());

        let hbm_mask = CreateBitmap(size as i32, size as i32, 1, 1, ptr::null());
        let ii = IconInfo {
            f_icon: 1,
            x_hotspot: 0,
            y_hotspot: 0,
            hbm_mask,
            hbm_color,
        };
        let h_icon = CreateIconIndirect(&ii);
        DeleteObject(hbm_color);
        if hbm_mask != 0 {
            DeleteObject(hbm_mask);
        }
        if h_icon != 0 {
            Some(h_icon)
        } else {
            None
        }
    }

    fn to_wide_nul(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct TrayShared {
        tooltip: Mutex<String>,
        labels: Mutex<TrayMenuLabels>,
        recording: AtomicBool,
        tx: Sender<TrayEvent>,
        ctx: egui::Context,
    }

    struct WndState {
        shared: Arc<TrayShared>,
        h_icon: isize,
        owns_icon: bool,
        h_icon_rec: Option<isize>,
        shown: bool,
        taskbar_created_msg: u32,
    }

    impl WndState {
        fn active_icon(&self) -> isize {
            if self.shared.recording.load(Ordering::Acquire) {
                self.h_icon_rec.unwrap_or(self.h_icon)
            } else {
                self.h_icon
            }
        }
    }

    unsafe extern "system" fn tray_wnd_proc(
        hwnd: isize,
        msg: u32,
        w_param: usize,
        l_param: isize,
    ) -> isize {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WndState;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, w_param, l_param);
        }
        let state = &mut *ptr;

        if state.taskbar_created_msg != 0 && msg == state.taskbar_created_msg {
            if state.shown {
                let mut nid = NotifyIconDataW::new(hwnd, state.active_icon());
                if let Ok(tip) = state.shared.tooltip.lock() {
                    nid.set_tip(&tip);
                }
                Shell_NotifyIconW(NIM_ADD, &nid);
            }
            return 0;
        }

        match msg {
            WM_TRAY_SHOW => {
                let mut nid = NotifyIconDataW::new(hwnd, state.active_icon());
                if let Ok(tip) = state.shared.tooltip.lock() {
                    nid.set_tip(&tip);
                }
                if !state.shown {
                    Shell_NotifyIconW(NIM_ADD, &nid);
                    state.shown = true;
                } else {
                    nid.u_flags = NIF_ICON | NIF_TIP;
                    Shell_NotifyIconW(NIM_MODIFY, &nid);
                }
                0
            }
            WM_TRAY_HIDE => {
                if state.shown {
                    let nid = NotifyIconDataW::new(hwnd, state.active_icon());
                    Shell_NotifyIconW(NIM_DELETE, &nid);
                    state.shown = false;
                }
                0
            }
            WM_TRAY_UPDATE_TIP => {
                if state.shown {
                    let mut nid = NotifyIconDataW::new(hwnd, state.active_icon());
                    nid.u_flags = NIF_TIP;
                    if let Ok(tip) = state.shared.tooltip.lock() {
                        nid.set_tip(&tip);
                    }
                    Shell_NotifyIconW(NIM_MODIFY, &nid);
                }
                0
            }
            WM_TRAY_UPDATE_ICON => {
                if state.shown {
                    let mut nid = NotifyIconDataW::new(hwnd, state.active_icon());
                    nid.u_flags = NIF_ICON;
                    Shell_NotifyIconW(NIM_MODIFY, &nid);
                }
                0
            }
            WM_TRAY_CALLBACK => {
                if l_param == WM_LBUTTONUP || l_param == WM_LBUTTONDBLCLK {
                    let _ = state.shared.tx.send(TrayEvent::Restore);
                    state.shared.ctx.request_repaint();
                } else if l_param == WM_RBUTTONUP || l_param == WM_CONTEXTMENU {
                    show_context_menu(hwnd, state);
                }
                0
            }
            WM_CLOSE => {
                if state.shown {
                    let nid = NotifyIconDataW::new(hwnd, state.h_icon);
                    Shell_NotifyIconW(NIM_DELETE, &nid);
                    state.shown = false;
                }
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                if state.shown {
                    let nid = NotifyIconDataW::new(hwnd, state.h_icon);
                    Shell_NotifyIconW(NIM_DELETE, &nid);
                    state.shown = false;
                }
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w_param, l_param),
        }
    }

    unsafe fn show_context_menu(hwnd: isize, state: &WndState) {
        let hmenu = CreatePopupMenu();
        if hmenu == 0 {
            return;
        }
        let labels = state
            .shared
            .labels
            .lock()
            .map(|g| g.clone())
            .unwrap_or(TrayMenuLabels {
                restore: "Restore NanoAmp".to_string(),
                play_pause: "Play / Pause".to_string(),
                next: "Next".to_string(),
                prev: "Previous".to_string(),
                stop: "Stop".to_string(),
                exit: "Exit".to_string(),
            });

        let add_item = |id: usize, text: &str| {
            let w = to_wide_nul(text);
            AppendMenuW(hmenu, MF_STRING, id, w.as_ptr());
        };
        add_item(CMD_RESTORE, &labels.restore);
        AppendMenuW(hmenu, MF_SEPARATOR, 0, ptr::null());
        add_item(CMD_PLAY_PAUSE, &labels.play_pause);
        add_item(CMD_PREV, &labels.prev);
        add_item(CMD_NEXT, &labels.next);
        add_item(CMD_STOP, &labels.stop);
        AppendMenuW(hmenu, MF_SEPARATOR, 0, ptr::null());
        add_item(CMD_EXIT, &labels.exit);

        let mut pt = Point::default();
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            hmenu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            0,
            hwnd,
            ptr::null(),
        ) as usize;
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(hmenu);

        let ev = match cmd {
            CMD_RESTORE => Some(TrayEvent::Restore),
            CMD_PLAY_PAUSE => Some(TrayEvent::PlayPause),
            CMD_NEXT => Some(TrayEvent::Next),
            CMD_PREV => Some(TrayEvent::Prev),
            CMD_STOP => Some(TrayEvent::Stop),
            CMD_EXIT => Some(TrayEvent::Exit),
            _ => None,
        };
        if let Some(e) = ev {
            let _ = state.shared.tx.send(e);
            state.shared.ctx.request_repaint();
        }
    }

    pub struct SystemTray {
        hwnd: Arc<AtomicIsize>,
        shared: Arc<TrayShared>,
        rx: Receiver<TrayEvent>,
        visible: bool,
        last_tooltip: String,
        last_recording: bool,
    }

    impl SystemTray {
        pub fn new(ctx: egui::Context, labels: TrayMenuLabels) -> Self {
            let (tx, rx) = mpsc::channel();
            let shared = Arc::new(TrayShared {
                tooltip: Mutex::new("NanoAmp".to_string()),
                labels: Mutex::new(labels),
                recording: AtomicBool::new(false),
                tx,
                ctx,
            });
            let hwnd_slot = Arc::new(AtomicIsize::new(0));
            let hwnd_bg = Arc::clone(&hwnd_slot);
            let shared_bg = Arc::clone(&shared);

            std::thread::spawn(move || unsafe {
                let hinst = GetModuleHandleW(ptr::null());
                let class_name = to_wide_nul("NanoAmpSystemTrayWnd");
                let wc = WndClassW {
                    style: 0,
                    lpfn_wnd_proc: Some(tray_wnd_proc),
                    cb_cls_extra: 0,
                    cb_wnd_extra: 0,
                    h_instance: hinst,
                    h_icon: 0,
                    h_cursor: 0,
                    hbr_background: 0,
                    lpsz_menu_name: ptr::null(),
                    lpsz_class_name: class_name.as_ptr(),
                };
                RegisterClassW(&wc);

                let hwnd = CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    class_name.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    hinst,
                    ptr::null(),
                );
                if hwnd == 0 {
                    return;
                }

                // Load embedded icon resource ID 1 from assets/nanoamp.rc
                let loaded = LoadImageW(
                    hinst,
                    1usize as *const u16,
                    IMAGE_ICON,
                    16,
                    16,
                    LR_DEFAULTCOLOR,
                );
                let (h_icon, owns_icon) = if loaded != 0 {
                    (loaded, true)
                } else {
                    (LoadIconW(0, IDI_APPLICATION as *const u16), false)
                };

                let h_icon_rec = create_rec_badge_icon();
                let tb_msg = RegisterWindowMessageW(to_wide_nul("TaskbarCreated").as_ptr());
                let state = Box::new(WndState {
                    shared: shared_bg,
                    h_icon,
                    owns_icon,
                    h_icon_rec,
                    shown: false,
                    taskbar_created_msg: tb_msg,
                });
                let state_ptr = Box::into_raw(state);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
                hwnd_bg.store(hwnd, Ordering::Release);

                let mut msg: Msg = std::mem::zeroed();
                while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let boxed = Box::from_raw(state_ptr);
                if boxed.owns_icon && boxed.h_icon != 0 {
                    DestroyIcon(boxed.h_icon);
                }
                if let Some(rec_ic) = boxed.h_icon_rec {
                    DestroyIcon(rec_ic);
                }
                hwnd_bg.store(0, Ordering::Release);
            });

            Self {
                hwnd: hwnd_slot,
                shared,
                rx,
                visible: false,
                last_tooltip: "NanoAmp".to_string(),
                last_recording: false,
            }
        }

        pub fn set_visible(&mut self, visible: bool) {
            if self.visible == visible {
                return;
            }
            self.visible = visible;
            let hwnd = self.hwnd.load(Ordering::Acquire);
            if hwnd != 0 {
                unsafe {
                    PostMessageW(
                        hwnd,
                        if visible { WM_TRAY_SHOW } else { WM_TRAY_HIDE },
                        0,
                        0,
                    );
                }
            }
        }

        pub fn set_tooltip(&mut self, tooltip: &str) {
            if self.last_tooltip == tooltip {
                return;
            }
            self.last_tooltip = tooltip.to_string();
            if let Ok(mut guard) = self.shared.tooltip.lock() {
                *guard = self.last_tooltip.clone();
            }
            if self.visible {
                let hwnd = self.hwnd.load(Ordering::Acquire);
                if hwnd != 0 {
                    unsafe {
                        PostMessageW(hwnd, WM_TRAY_UPDATE_TIP, 0, 0);
                    }
                }
            }
        }

        pub fn set_recording(&mut self, recording: bool) {
            if self.last_recording == recording {
                return;
            }
            self.last_recording = recording;
            self.shared.recording.store(recording, Ordering::Release);
            if self.visible {
                let hwnd = self.hwnd.load(Ordering::Acquire);
                if hwnd != 0 {
                    unsafe {
                        PostMessageW(hwnd, WM_TRAY_UPDATE_ICON, 0, 0);
                    }
                }
            }
        }

        pub fn set_labels(&mut self, labels: TrayMenuLabels) {
            if let Ok(mut guard) = self.shared.labels.lock() {
                *guard = labels;
            }
        }

        pub fn try_recv(&self) -> Option<TrayEvent> {
            self.rx.try_recv().ok()
        }

        pub fn shutdown(&mut self) {
            self.visible = false;
            let hwnd = self.hwnd.load(Ordering::Acquire);
            if hwnd != 0 {
                unsafe {
                    // Synchronous delete so no ghost tray icon remains on immediate process exit
                    SendMessageW(hwnd, WM_TRAY_HIDE, 0, 0);
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
        }
    }

    impl Drop for SystemTray {
        fn drop(&mut self) {
            self.shutdown();
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::*;

    pub struct SystemTray;

    impl SystemTray {
        pub fn new(_ctx: egui::Context, _labels: TrayMenuLabels) -> Self {
            Self
        }

        pub fn set_visible(&mut self, _visible: bool) {}

        pub fn set_tooltip(&mut self, _tooltip: &str) {}

        pub fn set_recording(&mut self, _recording: bool) {}

        pub fn set_labels(&mut self, _labels: TrayMenuLabels) {}

        pub fn try_recv(&self) -> Option<TrayEvent> {
            None
        }

        pub fn shutdown(&mut self) {}
    }
}

pub use imp::SystemTray;
