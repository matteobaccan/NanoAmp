// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use eframe::egui;
use std::path::PathBuf;

/// How externally opened paths (Explorer double-click, right-click menu, CLI) should be handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenMode {
    /// Replace playlist (unless coalesced within an Explorer multi-select burst) and play immediately.
    Play,
    /// Append to playlist and enqueue without interrupting current playback.
    Enqueue,
}

/// Payload delivered from a secondary instance to the primary running instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingOpen {
    pub mode: OpenMode,
    pub paths: Vec<PathBuf>,
}

/// Encodes an `IncomingOpen` command as a simple UTF-8 payload for IPC transport.
/// Format: line 1 is `"PLAY"` or `"ENQUEUE"`, followed by one path per line.
pub fn encode_ipc_payload(mode: OpenMode, paths: &[PathBuf]) -> Vec<u8> {
    let header = match mode {
        OpenMode::Play => "PLAY",
        OpenMode::Enqueue => "ENQUEUE",
    };
    let mut out = String::with_capacity(header.len() + 1 + paths.len() * 64);
    out.push_str(header);
    for p in paths {
        let s = p.to_string_lossy();
        if !s.is_empty() && !s.contains('\n') && !s.contains('\r') {
            out.push('\n');
            out.push_str(&s);
        }
    }
    out.into_bytes()
}

/// Decodes a UTF-8 IPC payload produced by `encode_ipc_payload`.
pub fn decode_ipc_payload(bytes: &[u8]) -> Option<IncomingOpen> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.lines();
    let mode = match lines.next()?.trim() {
        "PLAY" => OpenMode::Play,
        "ENQUEUE" => OpenMode::Enqueue,
        _ => return None,
    };
    let paths: Vec<PathBuf> = lines
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .collect();
    Some(IncomingOpen { mode, paths })
}

pub enum SingleInstanceResult {
    /// This process is the primary NanoAmp instance and owns the IPC receiver.
    Primary(SingleInstanceGuard),
    /// Arguments were forwarded to an already-running primary instance; exit cleanly now.
    Forwarded,
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    const HWND_MESSAGE: isize = -3;
    const WM_DESTROY: u32 = 0x0002;
    const WM_CLOSE: u32 = 0x0010;
    const WM_COPYDATA: u32 = 0x004A;
    const ERROR_ALREADY_EXISTS: u32 = 183;
    const SMTO_ABORTIFHUNG: u32 = 0x0002;
    const NANOAMP_IPC_MAGIC: usize = 0x4E41_4D50; // "NAMP"

    const MUTEX_NAME: &str = "Local\\NanoAmp_SingleInstance_Mutex_v1";
    const IPC_CLASS_NAME: &str = "NanoAmp_SingleInstance_IPC_v1";
    const IPC_WINDOW_TITLE: &str = "NanoAmp_IPC_Target";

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
    struct CopyDataStruct {
        dw_data: usize,
        cb_data: u32,
        lp_data: *const c_void,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(
            lp_mutex_attributes: *const c_void,
            b_initial_owner: i32,
            lp_name: *const u16,
        ) -> isize;
        fn GetLastError() -> u32;
        fn CloseHandle(h_object: isize) -> i32;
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
            lp_param: *const c_void,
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
        fn FindWindowExW(
            h_wnd_parent: isize,
            h_wnd_child_after: isize,
            lpsz_class: *const u16,
            lpsz_window: *const u16,
        ) -> isize;
        fn GetWindowThreadProcessId(h_wnd: isize, lpdw_process_id: *mut u32) -> u32;
        fn AllowSetForegroundWindow(dw_process_id: u32) -> i32;
        fn SendMessageTimeoutW(
            h_wnd: isize,
            msg: u32,
            w_param: usize,
            l_param: isize,
            fu_flags: u32,
            u_timeout: u32,
            lpdw_result: *mut usize,
        ) -> isize;
    }

    struct IpcThreadState {
        tx: Sender<IncomingOpen>,
        ctx: Arc<Mutex<Option<egui::Context>>>,
    }

    thread_local! {
        static IPC_STATE: RefCell<Option<IpcThreadState>> = const { RefCell::new(None) };
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn ipc_wnd_proc(
        hwnd: isize,
        msg: u32,
        w_param: usize,
        l_param: isize,
    ) -> isize {
        match msg {
            WM_COPYDATA => {
                if l_param != 0 {
                    let cds = &*(l_param as *const CopyDataStruct);
                    if cds.dw_data == NANOAMP_IPC_MAGIC
                        && !cds.lp_data.is_null()
                        && cds.cb_data > 0
                        && cds.cb_data <= 4 * 1024 * 1024
                    {
                        let slice = std::slice::from_raw_parts(
                            cds.lp_data as *const u8,
                            cds.cb_data as usize,
                        );
                        if let Some(incoming) = decode_ipc_payload(slice) {
                            IPC_STATE.with(|slot| {
                                if let Some(st) = slot.borrow().as_ref() {
                                    let _ = st.tx.send(incoming);
                                    if let Ok(guard) = st.ctx.lock() {
                                        if let Some(ctx) = guard.as_ref() {
                                            ctx.request_repaint();
                                        }
                                    }
                                }
                            });
                            return 1;
                        }
                    }
                }
                0
            }
            WM_CLOSE => {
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

    fn try_forward_to_existing(mode: OpenMode, paths: &[PathBuf]) -> bool {
        let class_w = to_wide(IPC_CLASS_NAME);
        let title_w = to_wide(IPC_WINDOW_TITLE);
        let payload = encode_ipc_payload(mode, paths);

        // Retry briefly in case the primary instance was just launched simultaneously
        // (e.g. Windows Explorer multi-file Enter spawning N processes in parallel).
        for _ in 0..60 {
            let target = unsafe {
                FindWindowExW(HWND_MESSAGE, 0, class_w.as_ptr(), title_w.as_ptr())
            };
            if target != 0 {
                let mut pid: u32 = 0;
                unsafe {
                    GetWindowThreadProcessId(target, &mut pid);
                    if pid != 0 {
                        let _ = AllowSetForegroundWindow(pid);
                    }
                    let cds = CopyDataStruct {
                        dw_data: NANOAMP_IPC_MAGIC,
                        cb_data: payload.len() as u32,
                        lp_data: payload.as_ptr() as *const c_void,
                    };
                    let mut result: usize = 0;
                    let ok = SendMessageTimeoutW(
                        target,
                        WM_COPYDATA,
                        0,
                        (&cds as *const CopyDataStruct) as isize,
                        SMTO_ABORTIFHUNG,
                        3000,
                        &mut result,
                    );
                    if ok != 0 && result != 0 {
                        return true;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        false
    }

    pub struct SingleInstanceGuard {
        mutex_handle: AtomicIsize,
        hwnd: Arc<AtomicIsize>,
        rx: Option<Receiver<IncomingOpen>>,
        ctx: Arc<Mutex<Option<egui::Context>>>,
    }

    impl SingleInstanceGuard {
        pub fn dummy() -> Self {
            Self {
                mutex_handle: AtomicIsize::new(0),
                hwnd: Arc::new(AtomicIsize::new(0)),
                rx: None,
                ctx: Arc::new(Mutex::new(None)),
            }
        }

        pub fn init_or_forward(mode: OpenMode, paths: &[PathBuf]) -> SingleInstanceResult {
            let mutex_w = to_wide(MUTEX_NAME);
            let handle = unsafe { CreateMutexW(ptr::null(), 0, mutex_w.as_ptr()) };
            let already_exists =
                handle != 0 && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;

            if already_exists {
                let forwarded = try_forward_to_existing(mode, paths);
                unsafe {
                    CloseHandle(handle);
                }
                if forwarded {
                    return SingleInstanceResult::Forwarded;
                }
                // Fallback: if the existing instance hung without an IPC window, launch normally.
                return SingleInstanceResult::Primary(Self::dummy());
            }

            let (tx, rx) = mpsc::channel();
            let hwnd_cell = Arc::new(AtomicIsize::new(0));
            let ctx_cell: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));

            let hwnd_bg = Arc::clone(&hwnd_cell);
            let ctx_bg = Arc::clone(&ctx_cell);
            let _ = std::thread::Builder::new()
                .name("nanoamp-ipc".to_string())
                .spawn(move || unsafe {
                    IPC_STATE.with(|slot| {
                        *slot.borrow_mut() = Some(IpcThreadState { tx, ctx: ctx_bg });
                    });

                    let h_instance = GetModuleHandleW(ptr::null());
                    let class_w = to_wide(IPC_CLASS_NAME);
                    let title_w = to_wide(IPC_WINDOW_TITLE);
                    let wc = WndClassW {
                        style: 0,
                        lpfn_wnd_proc: Some(ipc_wnd_proc),
                        cb_cls_extra: 0,
                        cb_wnd_extra: 0,
                        h_instance,
                        h_icon: 0,
                        h_cursor: 0,
                        hbr_background: 0,
                        lpsz_menu_name: ptr::null(),
                        lpsz_class_name: class_w.as_ptr(),
                    };
                    RegisterClassW(&wc);

                    let hwnd = CreateWindowExW(
                        0,
                        class_w.as_ptr(),
                        title_w.as_ptr(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        HWND_MESSAGE,
                        0,
                        h_instance,
                        ptr::null(),
                    );
                    if hwnd != 0 {
                        hwnd_bg.store(hwnd, Ordering::Release);
                        let mut msg: Msg = std::mem::zeroed();
                        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                            DispatchMessageW(&msg);
                        }
                        hwnd_bg.store(0, Ordering::Release);
                    }

                    IPC_STATE.with(|slot| {
                        *slot.borrow_mut() = None;
                    });
                });

            SingleInstanceResult::Primary(Self {
                mutex_handle: AtomicIsize::new(handle),
                hwnd: hwnd_cell,
                rx: Some(rx),
                ctx: ctx_cell,
            })
        }

        pub fn attach_ctx(&self, ctx: egui::Context) {
            if let Ok(mut guard) = self.ctx.lock() {
                *guard = Some(ctx);
            }
        }

        pub fn poll(&self) -> Vec<IncomingOpen> {
            let mut out = Vec::new();
            if let Some(rx) = &self.rx {
                while let Ok(msg) = rx.try_recv() {
                    out.push(msg);
                }
            }
            out
        }

        pub fn shutdown(&self) {
            let hwnd = self.hwnd.swap(0, Ordering::AcqRel);
            if hwnd != 0 {
                unsafe {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
            let h = self.mutex_handle.swap(0, Ordering::AcqRel);
            if h != 0 {
                unsafe {
                    CloseHandle(h);
                }
            }
        }
    }

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            self.shutdown();
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::*;

    pub struct SingleInstanceGuard;

    impl SingleInstanceGuard {
        pub fn dummy() -> Self {
            Self
        }

        pub fn init_or_forward(_mode: OpenMode, _paths: &[PathBuf]) -> SingleInstanceResult {
            SingleInstanceResult::Primary(Self)
        }

        pub fn attach_ctx(&self, _ctx: egui::Context) {}

        pub fn poll(&self) -> Vec<IncomingOpen> {
            Vec::new()
        }

        pub fn shutdown(&self) {}
    }
}

pub use imp::SingleInstanceGuard;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_payload_roundtrip_play_and_enqueue() {
        let paths = vec![
            PathBuf::from(r"C:\Music\Track 01 (Live).mp3"),
            PathBuf::from(r"C:\Music\Été 2026 — Café.flac"),
        ];
        let encoded = encode_ipc_payload(OpenMode::Play, &paths);
        let decoded = decode_ipc_payload(&encoded).expect("valid PLAY payload");
        assert_eq!(decoded.mode, OpenMode::Play);
        assert_eq!(decoded.paths, paths);

        let encoded_enq = encode_ipc_payload(OpenMode::Enqueue, &paths);
        let decoded_enq = decode_ipc_payload(&encoded_enq).expect("valid ENQUEUE payload");
        assert_eq!(decoded_enq.mode, OpenMode::Enqueue);
        assert_eq!(decoded_enq.paths, paths);
    }

    #[test]
    fn ipc_payload_supports_empty_paths_focus_ping_and_rejects_garbage() {
        let empty = encode_ipc_payload(OpenMode::Play, &[]);
        let decoded = decode_ipc_payload(&empty).expect("valid empty PLAY ping");
        assert_eq!(decoded.mode, OpenMode::Play);
        assert!(decoded.paths.is_empty());

        assert!(decode_ipc_payload(b"INVALID\nfoo.mp3").is_none());
        assert!(decode_ipc_payload(b"").is_none());
    }
}
