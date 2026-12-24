// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use std::path::Path;

/// All audio and playlist file extensions registered for Windows Default Apps and Explorer menus.
pub const REGISTERED_AUDIO_EXTENSIONS: &[&str] = &[
    ".mp3", ".flac", ".wav", ".ogg", ".m4a", ".aac", ".opus",
];

pub const REGISTERED_PLAYLIST_EXTENSIONS: &[&str] = &[".m3u", ".m3u8"];

/// Localized labels for Windows Explorer right-click context menu verbs.
#[derive(Debug, Clone)]
pub struct ContextMenuLabels {
    pub play_file: String,
    pub enqueue_file: String,
    pub play_folder: String,
    pub enqueue_folder: String,
    pub app_description: String,
}

impl Default for ContextMenuLabels {
    fn default() -> Self {
        Self {
            play_file: "Play with NanoAmp".to_string(),
            enqueue_file: "Enqueue in NanoAmp".to_string(),
            play_folder: "Play folder with NanoAmp".to_string(),
            enqueue_folder: "Enqueue folder in NanoAmp".to_string(),
            app_description:
                "Lightweight Winamp-style cross-platform audio & Internet radio player".to_string(),
        }
    }
}

/// Current Windows per-user (`HKCU`) integration status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistrationStatus {
    /// Not registered in `HKCU\Software\RegisteredApplications`.
    NotRegistered,
    /// Registered and pointing to the currently running `nanoamp.exe`.
    RegisteredCurrentExe,
    /// Registered, but pointing to a different/moved `nanoamp.exe` path.
    RegisteredOtherPath,
}

pub fn format_open_command(exe_path: &Path) -> String {
    format!("\"{}\" \"%1\"", exe_path.display())
}

pub fn format_enqueue_command(exe_path: &Path) -> String {
    format!("\"{}\" --enqueue \"%1\"", exe_path.display())
}

pub fn format_icon_location(exe_path: &Path) -> String {
    format!("{},0", exe_path.display())
}

pub fn all_registered_extensions() -> impl Iterator<Item = &'static str> {
    REGISTERED_AUDIO_EXTENSIONS
        .iter()
        .chain(REGISTERED_PLAYLIST_EXTENSIONS.iter())
        .copied()
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use std::ptr;

    // In Windows headers: #define HKEY_CURRENT_USER ((HKEY)(ULONG_PTR)((LONG)0x80000001))
    const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
    const KEY_READ: u32 = 0x0002_0019;
    const KEY_WRITE: u32 = 0x0002_0006;
    const REG_OPTION_NON_VOLATILE: u32 = 0;
    const REG_SZ: u32 = 1;
    const ERROR_SUCCESS: i32 = 0;

    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
    const SHCNF_IDLIST: u32 = 0x0000;

    const PROG_ID: &str = "NanoAmp.AudioFile";
    const APP_NAME: &str = "NanoAmp";
    const CAPABILITIES_PATH: &str = r"Software\NanoAmp\Capabilities";

    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyExW(
            h_key: isize,
            lp_sub_key: *const u16,
            reserved: u32,
            lp_class: *const u16,
            dw_options: u32,
            sam_desired: u32,
            lp_security_attributes: *const c_void,
            phk_result: *mut isize,
            lpdw_disposition: *mut u32,
        ) -> i32;
        fn RegOpenKeyExW(
            h_key: isize,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut isize,
        ) -> i32;
        fn RegSetValueExW(
            h_key: isize,
            lp_value_name: *const u16,
            reserved: u32,
            dw_type: u32,
            lp_data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegQueryValueExW(
            h_key: isize,
            lp_value_name: *const u16,
            lp_reserved: *const u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;
        fn RegDeleteValueW(h_key: isize, lp_value_name: *const u16) -> i32;
        fn RegDeleteTreeW(h_key: isize, lp_sub_key: *const u16) -> i32;
        fn RegCloseKey(h_key: isize) -> i32;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHChangeNotify(
            w_event_id: i32,
            u_flags: u32,
            dw_item1: *const c_void,
            dw_item2: *const c_void,
        );
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn set_hkcu_sz(subkey: &str, value_name: Option<&str>, data: &str) -> Result<(), String> {
        let subkey_w = to_wide(subkey);
        let mut hkey: isize = 0;
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                ptr::null(),
                &mut hkey,
                ptr::null_mut(),
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(format!("RegCreateKeyExW({subkey}) failed with code {rc}"));
        }

        let name_w = value_name.map(to_wide);
        let name_ptr = name_w.as_ref().map_or(ptr::null(), |v| v.as_ptr());
        let data_w = to_wide(data);
        let cb_data = (data_w.len() * std::mem::size_of::<u16>()) as u32;

        let set_rc = unsafe {
            RegSetValueExW(
                hkey,
                name_ptr,
                0,
                REG_SZ,
                data_w.as_ptr() as *const u8,
                cb_data,
            )
        };
        unsafe {
            RegCloseKey(hkey);
        }
        if set_rc != ERROR_SUCCESS {
            return Err(format!("RegSetValueExW({subkey}) failed with code {set_rc}"));
        }
        Ok(())
    }

    fn read_hkcu_sz(subkey: &str, value_name: Option<&str>) -> Option<String> {
        let subkey_w = to_wide(subkey);
        let mut hkey: isize = 0;
        let rc = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                KEY_READ,
                &mut hkey,
            )
        };
        if rc != ERROR_SUCCESS {
            return None;
        }

        let name_w = value_name.map(to_wide);
        let name_ptr = name_w.as_ref().map_or(ptr::null(), |v| v.as_ptr());
        let mut reg_type: u32 = 0;
        let mut cb_data: u32 = 0;
        let q1 = unsafe {
            RegQueryValueExW(
                hkey,
                name_ptr,
                ptr::null(),
                &mut reg_type,
                ptr::null_mut(),
                &mut cb_data,
            )
        };
        if q1 != ERROR_SUCCESS || reg_type != REG_SZ || cb_data < 2 {
            unsafe {
                RegCloseKey(hkey);
            }
            return None;
        }

        let mut buf: Vec<u16> = vec![0; (cb_data as usize).div_ceil(2)];
        let q2 = unsafe {
            RegQueryValueExW(
                hkey,
                name_ptr,
                ptr::null(),
                &mut reg_type,
                buf.as_mut_ptr() as *mut u8,
                &mut cb_data,
            )
        };
        unsafe {
            RegCloseKey(hkey);
        }
        if q2 != ERROR_SUCCESS {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }

    fn delete_hkcu_tree(subkey: &str) {
        let subkey_w = to_wide(subkey);
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, subkey_w.as_ptr());
        }
    }

    fn delete_hkcu_value(subkey: &str, value_name: &str) {
        let subkey_w = to_wide(subkey);
        let mut hkey: isize = 0;
        let rc = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                KEY_WRITE,
                &mut hkey,
            )
        };
        if rc == ERROR_SUCCESS {
            let val_w = to_wide(value_name);
            unsafe {
                let _ = RegDeleteValueW(hkey, val_w.as_ptr());
                RegCloseKey(hkey);
            }
        }
    }

    fn notify_shell_assoc_changed() {
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, ptr::null(), ptr::null());
        }
    }

    /// Registers NanoAmp per-user in `HKCU` as a Windows Default Apps audio player
    /// (zero UAC / admin privileges required) and installs Explorer right-click
    /// "Play with NanoAmp" and "Enqueue in NanoAmp" entries on audio files & folders.
    pub fn register_windows_integration(labels: &ContextMenuLabels) -> Result<(), String> {
        let exe_path = std::env::current_exe()
            .map_err(|e| format!("Failed to locate nanoamp.exe: {e}"))?;
        let open_cmd = format_open_command(&exe_path);
        let enqueue_cmd = format_enqueue_command(&exe_path);
        let icon_loc = format_icon_location(&exe_path);

        // 1. ProgID: HKCU\Software\Classes\NanoAmp.AudioFile
        let prog_base = format!(r"Software\Classes\{PROG_ID}");
        set_hkcu_sz(&prog_base, None, "NanoAmp Audio File")?;
        set_hkcu_sz(&format!(r"{prog_base}\DefaultIcon"), None, &icon_loc)?;
        set_hkcu_sz(&format!(r"{prog_base}\shell"), None, "open")?;
        set_hkcu_sz(&format!(r"{prog_base}\shell\open"), None, &labels.play_file)?;
        set_hkcu_sz(&format!(r"{prog_base}\shell\open"), Some("Icon"), &icon_loc)?;
        set_hkcu_sz(&format!(r"{prog_base}\shell\open\command"), None, &open_cmd)?;
        set_hkcu_sz(
            &format!(r"{prog_base}\shell\enqueue"),
            None,
            &labels.enqueue_file,
        )?;
        set_hkcu_sz(
            &format!(r"{prog_base}\shell\enqueue"),
            Some("Icon"),
            &icon_loc,
        )?;
        set_hkcu_sz(
            &format!(r"{prog_base}\shell\enqueue\command"),
            None,
            &enqueue_cmd,
        )?;

        // 2. Applications registration (for "Open with" dialog)
        let app_exe_name = exe_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("nanoamp.exe");
        let app_base = format!(r"Software\Classes\Applications\{app_exe_name}");
        set_hkcu_sz(&app_base, Some("FriendlyAppName"), APP_NAME)?;
        set_hkcu_sz(&format!(r"{app_base}\DefaultIcon"), None, &icon_loc)?;
        set_hkcu_sz(&format!(r"{app_base}\shell\open"), None, &labels.play_file)?;
        set_hkcu_sz(&format!(r"{app_base}\shell\open\command"), None, &open_cmd)?;

        // 3. Capabilities & RegisteredApplications (Windows 10/11 Default Apps page)
        set_hkcu_sz(CAPABILITIES_PATH, Some("ApplicationName"), APP_NAME)?;
        set_hkcu_sz(
            CAPABILITIES_PATH,
            Some("ApplicationDescription"),
            &labels.app_description,
        )?;
        set_hkcu_sz(CAPABILITIES_PATH, Some("ApplicationIcon"), &icon_loc)?;
        set_hkcu_sz(
            r"Software\RegisteredApplications",
            Some(APP_NAME),
            CAPABILITIES_PATH,
        )?;

        // 4. File associations + OpenWithProgids + Explorer right-click menu on audio files
        let assoc_base = format!(r"{CAPABILITIES_PATH}\FileAssociations");
        let supported_base = format!(r"{app_base}\SupportedTypes");
        for ext in all_registered_extensions() {
            set_hkcu_sz(&assoc_base, Some(ext), PROG_ID)?;
            set_hkcu_sz(&supported_base, Some(ext), "")?;
            set_hkcu_sz(
                &format!(r"Software\Classes\{ext}\OpenWithProgids"),
                Some(PROG_ID),
                "",
            )?;

            // SystemFileAssociations right-click menu works even before changing default player
            let sfa_play = format!(
                r"Software\Classes\SystemFileAssociations\{ext}\shell\NanoAmpPlay"
            );
            set_hkcu_sz(&sfa_play, None, &labels.play_file)?;
            set_hkcu_sz(&sfa_play, Some("Icon"), &icon_loc)?;
            set_hkcu_sz(&format!(r"{sfa_play}\command"), None, &open_cmd)?;

            let sfa_enq = format!(
                r"Software\Classes\SystemFileAssociations\{ext}\shell\NanoAmpEnqueue"
            );
            set_hkcu_sz(&sfa_enq, None, &labels.enqueue_file)?;
            set_hkcu_sz(&sfa_enq, Some("Icon"), &icon_loc)?;
            set_hkcu_sz(&format!(r"{sfa_enq}\command"), None, &enqueue_cmd)?;
        }

        // 5. Explorer right-click menu on folders (Play / Enqueue folder in NanoAmp)
        let dir_play = r"Software\Classes\Directory\shell\NanoAmpPlay";
        set_hkcu_sz(dir_play, None, &labels.play_folder)?;
        set_hkcu_sz(dir_play, Some("Icon"), &icon_loc)?;
        set_hkcu_sz(&format!(r"{dir_play}\command"), None, &open_cmd)?;

        let dir_enq = r"Software\Classes\Directory\shell\NanoAmpEnqueue";
        set_hkcu_sz(dir_enq, None, &labels.enqueue_folder)?;
        set_hkcu_sz(dir_enq, Some("Icon"), &icon_loc)?;
        set_hkcu_sz(&format!(r"{dir_enq}\command"), None, &enqueue_cmd)?;

        notify_shell_assoc_changed();
        Ok(())
    }

    /// Removes all per-user `HKCU` registry entries created by `register_windows_integration`.
    pub fn unregister_windows_integration() -> Result<(), String> {
        delete_hkcu_value(r"Software\RegisteredApplications", APP_NAME);
        delete_hkcu_tree(r"Software\NanoAmp");
        delete_hkcu_tree(&format!(r"Software\Classes\{PROG_ID}"));

        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(name) = exe_path.file_name().and_then(|n| n.to_str()) {
                delete_hkcu_tree(&format!(r"Software\Classes\Applications\{name}"));
            }
        }
        delete_hkcu_tree(r"Software\Classes\Applications\nanoamp.exe");

        for ext in all_registered_extensions() {
            delete_hkcu_value(&format!(r"Software\Classes\{ext}\OpenWithProgids"), PROG_ID);
            delete_hkcu_tree(&format!(
                r"Software\Classes\SystemFileAssociations\{ext}\shell\NanoAmpPlay"
            ));
            delete_hkcu_tree(&format!(
                r"Software\Classes\SystemFileAssociations\{ext}\shell\NanoAmpEnqueue"
            ));
        }

        delete_hkcu_tree(r"Software\Classes\Directory\shell\NanoAmpPlay");
        delete_hkcu_tree(r"Software\Classes\Directory\shell\NanoAmpEnqueue");

        notify_shell_assoc_changed();
        Ok(())
    }

    /// Checks whether NanoAmp is currently registered in `HKCU` and whether its path matches.
    pub fn registration_status() -> RegistrationStatus {
        let Some(cap) = read_hkcu_sz(r"Software\RegisteredApplications", Some(APP_NAME)) else {
            return RegistrationStatus::NotRegistered;
        };
        if !cap.eq_ignore_ascii_case(CAPABILITIES_PATH) {
            return RegistrationStatus::NotRegistered;
        }
        let Some(cmd) = read_hkcu_sz(
            &format!(r"Software\Classes\{PROG_ID}\shell\open\command"),
            None,
        ) else {
            return RegistrationStatus::NotRegistered;
        };
        if let Ok(cur_exe) = std::env::current_exe() {
            let expected = format_open_command(&cur_exe);
            if cmd.eq_ignore_ascii_case(&expected) {
                return RegistrationStatus::RegisteredCurrentExe;
            }
        }
        RegistrationStatus::RegisteredOtherPath
    }

    /// Opens Windows 10/11 Default Apps settings directly on NanoAmp's file-type page.
    pub fn open_windows_default_apps() {
        let deep = format!("ms-settings:defaultapps?registeredAppUser={APP_NAME}");
        if open::that(&deep).is_err() {
            let _ = open::that("ms-settings:defaultapps");
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::*;

    pub fn register_windows_integration(_labels: &ContextMenuLabels) -> Result<(), String> {
        Err("Windows file association is only supported on Windows".to_string())
    }

    pub fn unregister_windows_integration() -> Result<(), String> {
        Err("Windows file association is only supported on Windows".to_string())
    }

    pub fn registration_status() -> RegistrationStatus {
        RegistrationStatus::NotRegistered
    }

    pub fn open_windows_default_apps() {}
}

pub use imp::{
    open_windows_default_apps, register_windows_integration, registration_status,
    unregister_windows_integration,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::SUPPORTED_AUDIO_EXTENSIONS;
    use std::path::PathBuf;

    #[test]
    fn command_formatters_quote_paths_with_spaces() {
        let exe = PathBuf::from(r"C:\Program Files\NanoAmp\nanoamp.exe");
        assert_eq!(
            format_open_command(&exe),
            r#""C:\Program Files\NanoAmp\nanoamp.exe" "%1""#
        );
        assert_eq!(
            format_enqueue_command(&exe),
            r#""C:\Program Files\NanoAmp\nanoamp.exe" --enqueue "%1""#
        );
        assert_eq!(
            format_icon_location(&exe),
            r"C:\Program Files\NanoAmp\nanoamp.exe,0"
        );
    }

    #[test]
    fn registered_extensions_cover_all_supported_audio_formats_and_playlists() {
        for ext in SUPPORTED_AUDIO_EXTENSIONS {
            let dotted = format!(".{ext}");
            assert!(
                REGISTERED_AUDIO_EXTENSIONS.contains(&dotted.as_str()),
                "missing registered audio extension {dotted}"
            );
        }
        assert!(REGISTERED_PLAYLIST_EXTENSIONS.contains(&".m3u"));
        assert!(REGISTERED_PLAYLIST_EXTENSIONS.contains(&".m3u8"));
    }
}
