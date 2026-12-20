// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use crate::i18n::Language;
use crate::radio::RadioStation;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

impl Default for RepeatMode {
    fn default() -> Self {
        Self::Off
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    NanoAmp,
    NanoAmpClassic,
}

impl Default for Theme {
    fn default() -> Self {
        Self::NanoAmp
    }
}

impl Theme {
    pub const ALL: &'static [Theme] = &[Theme::NanoAmp, Theme::NanoAmpClassic];

    pub fn display_name(self) -> &'static str {
        match self {
            Theme::NanoAmp => "NanoAmp",
            Theme::NanoAmpClassic => "NanoAmp Classic",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Theme::NanoAmp => "NANO",
            Theme::NanoAmpClassic => "CLASSIC",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VisualizerMode {
    Spectrum,
    Oscilloscope,
    Off,
}

impl Default for VisualizerMode {
    fn default() -> Self {
        Self::Spectrum
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub last_folder: Option<PathBuf>,
    pub volume: f32,
    pub balance: f32,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub show_eq: bool,
    pub show_playlist: bool,
    pub show_prompt: bool,
    pub eq_enabled: bool,
    pub eq_preamp_db: f32,
    pub eq_bands_db: [f32; 10],
    pub eq_preset_name: String,
    pub visualizer_mode: VisualizerMode,
    pub show_remaining_time: bool,
    pub show_lcd_time: bool,
    pub opacity: f32,
    pub language: Language,
    pub theme: Theme,
    pub output_device: Option<String>,
    pub always_on_top: bool,
    pub windowshade: bool,
    pub favorites: BTreeSet<PathBuf>,
    pub favorites_only: bool,
    pub favorite_radios: BTreeSet<String>,
    pub custom_radios: Vec<RadioStation>,
    pub radio_favorites_only: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            last_folder: None,
            volume: 0.85,
            balance: 0.0,
            shuffle: false,
            repeat: RepeatMode::Off,
            show_eq: false,
            show_playlist: true,
            show_prompt: true,
            eq_enabled: false,
            eq_preamp_db: 0.0,
            eq_bands_db: [0.0; 10],
            eq_preset_name: "Flat".to_string(),
            visualizer_mode: VisualizerMode::Spectrum,
            show_remaining_time: false,
            show_lcd_time: true,
            opacity: 1.0,
            language: Language::detect_system(),
            theme: Theme::NanoAmp,
            output_device: None,
            always_on_top: false,
            windowshade: false,
            favorites: BTreeSet::new(),
            favorites_only: false,
            favorite_radios: BTreeSet::new(),
            custom_radios: Vec::new(),
            radio_favorites_only: false,
        }
    }
}

impl AppConfig {
    pub fn initial_window_height(&self) -> f32 {
        if self.windowshade {
            return 66.0;
        }
        // Main deck (162) + fixed bottom status footer (22) + outer frame padding (8)
        let mut h = 192.0;
        if self.show_eq {
            h += 144.0;
        }
        if self.show_prompt {
            h += 316.0;
        }
        if self.show_playlist {
            h += 270.0;
        }
        h
    }

    /// Standard OS user configuration directory (matching `directories::ProjectDirs::from("com", "nanoamp", "NanoAmp")`):
    /// - Windows: `%APPDATA%\nanoamp\NanoAmp\config`
    /// - macOS: `~/Library/Application Support/com.nanoamp.NanoAmp`
    /// - Linux/Unix: `$XDG_CONFIG_HOME/nanoamp` or `~/.config/nanoamp`
    fn os_config_dir() -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            let roaming = std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("USERPROFILE")
                        .map(|h| PathBuf::from(h).join("AppData").join("Roaming"))
                })?;
            Some(roaming.join("nanoamp").join("NanoAmp").join("config"))
        }
        #[cfg(target_os = "macos")]
        {
            let home = std::env::var_os("HOME").map(PathBuf::from)?;
            Some(
                home.join("Library")
                    .join("Application Support")
                    .join("com.nanoamp.NanoAmp"),
            )
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
                let p = PathBuf::from(xdg);
                if p.is_absolute() {
                    return Some(p.join("nanoamp"));
                }
            }
            let home = std::env::var_os("HOME").map(PathBuf::from)?;
            Some(home.join(".config").join("nanoamp"))
        }
    }

    /// Portable-first configuration path:
    /// - If `nanoamp.json` or `.portable` exists next to the executable,
    ///   stores config right alongside `nanoamp.exe` (100% USB/portable).
    /// - Otherwise uses the standard OS user config directory.
    /// Returns the portable-aware directory where NanoAmp stores config & cached radio lists.
    pub fn storage_dir() -> Option<PathBuf> {
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(exe_dir) = exe_path.parent() {
                let portable_cfg = exe_dir.join("nanoamp.json");
                let portable_flag = exe_dir.join(".portable");
                if portable_cfg.exists() || portable_flag.exists() {
                    return Some(exe_dir.to_path_buf());
                }
            }
        }
        Self::os_config_dir()
    }

    fn config_path() -> Option<PathBuf> {
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(exe_dir) = exe_path.parent() {
                let portable_cfg = exe_dir.join("nanoamp.json");
                let portable_flag = exe_dir.join(".portable");
                if portable_cfg.exists() || portable_flag.exists() {
                    return Some(portable_cfg);
                }
            }
        }
        Some(Self::os_config_dir()?.join("config.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(content) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(content.trim_start_matches('\u{feff}')).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }
}
