// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use crate::i18n::Language;
use crate::radio::RadioStation;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RadioRecordMode {
    /// `<Radio Name> - <Title>.<ext>`, automatically splitting on ICY StreamTitle changes.
    ByTrack,
    /// `<Radio Name> - YYYYMMDD_HHMMSS.<ext>`, continuous file with optional max-minutes rotation.
    SingleFile,
}

impl Default for RadioRecordMode {
    fn default() -> Self {
        Self::ByTrack
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RadioSplitMode {
    /// Smart silence / low-energy dip detection across a 40 s window (-20 s .. +20 s around ICY tag,
    /// handling both early and late metadata updates).
    Auto,
    /// Fixed audio-time delay in seconds (0 = immediate on ICY change, >0 = delay split by N seconds).
    DelaySecs(u16),
}

impl Default for RadioSplitMode {
    fn default() -> Self {
        Self::Auto
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomEqPreset {
    pub name: String,
    pub preamp_db: f32,
    pub bands_db: [f32; 10],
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
    pub custom_eq_presets: Vec<CustomEqPreset>,
    pub visualizer_mode: VisualizerMode,
    pub show_remaining_time: bool,
    pub show_lcd_time: bool,
    pub opacity: f32,
    pub language: Language,
    pub theme: Theme,
    pub output_device: Option<String>,
    pub always_on_top: bool,
    pub minimize_to_tray: bool,
    pub global_hotkeys_enabled: bool,
    pub windowshade: bool,
    pub favorites: BTreeSet<PathBuf>,
    pub favorites_only: bool,
    pub favorite_radios: BTreeSet<String>,
    pub custom_radios: Vec<RadioStation>,
    pub radio_subscriptions: Vec<String>,
    pub radio_favorites_only: bool,
    pub radio_record_dir: Option<PathBuf>,
    pub radio_record_mode: RadioRecordMode,
    pub radio_record_max_mins: u32,
    pub radio_split_mode: RadioSplitMode,
    pub radio_split_overrides: BTreeMap<String, RadioSplitMode>,
    pub radio_fetch_artwork: bool,
    pub radio_proxy_url: Option<String>,
    pub sleep_timer_mins: u32,
    pub resume_on_startup: bool,
    pub last_track_path: Option<PathBuf>,
    pub last_track_pos_secs: f32,
    pub last_radio_url: Option<String>,
    pub replay_gain_enabled: bool,
    pub playback_speed: f32,
    /// Size of the whole UI (1.0 = 100%), see `ui_scale::PRESETS`.
    pub ui_scale: f32,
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
            show_prompt: false,
            eq_enabled: false,
            eq_preamp_db: 0.0,
            eq_bands_db: [0.0; 10],
            eq_preset_name: "Flat".to_string(),
            custom_eq_presets: Vec::new(),
            visualizer_mode: VisualizerMode::Spectrum,
            show_remaining_time: false,
            show_lcd_time: true,
            opacity: 1.0,
            language: Language::detect_system(),
            theme: Theme::NanoAmp,
            output_device: None,
            always_on_top: false,
            minimize_to_tray: cfg!(target_os = "windows"),
            global_hotkeys_enabled: true,
            windowshade: false,
            favorites: BTreeSet::new(),
            favorites_only: false,
            favorite_radios: BTreeSet::new(),
            custom_radios: Vec::new(),
            radio_subscriptions: Vec::new(),
            radio_favorites_only: false,
            radio_record_dir: None,
            radio_record_mode: RadioRecordMode::ByTrack,
            radio_record_max_mins: 0,
            radio_split_mode: RadioSplitMode::Auto,
            radio_split_overrides: BTreeMap::new(),
            radio_fetch_artwork: true,
            radio_proxy_url: None,
            sleep_timer_mins: 30,
            resume_on_startup: true,
            last_track_path: None,
            last_track_pos_secs: 0.0,
            last_radio_url: None,
            replay_gain_enabled: false,
            playback_speed: 1.0,
            ui_scale: crate::ui_scale::DEFAULT_SCALE,
        }
    }
}

impl AppConfig {
    /// Effective split strategy for `ByTrack` radio recording (per-station override if saved, else default).
    pub fn effective_radio_split_mode(&self, station_url: Option<&str>) -> RadioSplitMode {
        if let Some(url) = station_url {
            if let Some(&mode) = self.radio_split_overrides.get(url) {
                return mode;
            }
        }
        self.radio_split_mode
    }

    /// Returns true if the given station has a custom per-station split override stored.
    pub fn has_radio_split_override(&self, station_url: Option<&str>) -> bool {
        station_url
            .map(|u| self.radio_split_overrides.contains_key(u))
            .unwrap_or(false)
    }

    /// Sets the split mode for the active station (saved per-station when a station URL is given,
    /// or updates the global default when no station is playing).
    pub fn set_radio_split_mode(&mut self, station_url: Option<&str>, mode: RadioSplitMode) {
        if let Some(url) = station_url {
            if mode == self.radio_split_mode {
                self.radio_split_overrides.remove(url);
            } else {
                self.radio_split_overrides.insert(url.to_string(), mode);
            }
        } else {
            self.radio_split_mode = mode;
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_default_window_keeps_saved_panels() {
        assert_eq!(AppConfig::default().initial_window_height(), 462.0);

        // A config saved before `ui_scale` existed keeps its panels and gets 100%
        let cfg: AppConfig =
            serde_json::from_str(r#"{"show_prompt": true, "show_playlist": true}"#).unwrap();
        assert!(cfg.show_prompt);
        assert_eq!(cfg.ui_scale, 1.0);
    }

    #[test]
    fn per_station_radio_split_mode_overrides() {
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.effective_radio_split_mode(None), RadioSplitMode::Auto);
        assert_eq!(
            cfg.effective_radio_split_mode(Some("https://radio.a/stream")),
            RadioSplitMode::Auto
        );
        assert!(!cfg.has_radio_split_override(Some("https://radio.a/stream")));

        // Setting a custom delay for Station A stores an override without affecting Station B
        cfg.set_radio_split_mode(Some("https://radio.a/stream"), RadioSplitMode::DelaySecs(8));
        assert_eq!(
            cfg.effective_radio_split_mode(Some("https://radio.a/stream")),
            RadioSplitMode::DelaySecs(8)
        );
        assert!(cfg.has_radio_split_override(Some("https://radio.a/stream")));
        assert_eq!(
            cfg.effective_radio_split_mode(Some("https://radio.b/stream")),
            RadioSplitMode::Auto
        );

        // Resetting Station A back to default (`Auto`) cleans up the override entry
        cfg.set_radio_split_mode(Some("https://radio.a/stream"), RadioSplitMode::Auto);
        assert!(!cfg.has_radio_split_override(Some("https://radio.a/stream")));
    }
}
