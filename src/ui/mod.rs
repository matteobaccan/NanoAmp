// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

mod theme;

use self::theme::ThemePalette;
use crate::audio::{list_output_devices, AudioEngine, PlaybackState};
use crate::config::{
    AppConfig, CustomEqPreset, RadioRecordMode, RadioSplitMode, RepeatMode, Theme, VisualizerMode,
};
use crate::dsp::{
    SharedDspParams, SpectrumAnalyzer, EQ_BAND_COUNT, EQ_LABELS, EQ_PRESETS, SPECTRUM_BARS,
};
use crate::i18n::{strings, Language, Strings};
use crate::metadata::{
    format_duration, is_supported_audio_file, parse_lrc_text, read_track_details,
    read_track_summary, write_track_tags, EditableTags, TrackDetails, TrackSummary,
};
use crate::os_keys::{GlobalHotkeys, GlobalKeyEvent};
use crate::single_instance::{OpenMode, SingleInstanceGuard};
use crate::win_assoc::{
    open_windows_default_apps, register_windows_integration, registration_status,
    unregister_windows_integration, ContextMenuLabels, RegistrationStatus,
};
use crate::radio::{
    fetch_artwork_url, fetch_directory_with_subscriptions, fetch_live_track_artwork,
    fetch_lrclib_lyrics, format_local_timestamp, import_stations_from_url, is_playlist_list_url,
    load_cached_directory, normalize_artwork_track_key, notify_radio_browser_click,
    save_cached_directory, search_radio_browser, set_radio_proxy, split_artist_title,
    validate_proxy_url, FetchedLyrics, LiveStreamInfo, RadioArtwork, RadioBrowserOrder,
    RadioBrowserQuality, RadioBrowserQuery, RadioBrowserStation, RadioRecordSettings,
    RadioStation, RADIO_BROWSER_COUNTRIES, RADIO_BROWSER_HOME_URL, RECOMMENDED_REPO_URL,
};
use crate::tray::{SystemTray, TrayEvent, TrayMenuLabels};
use crate::ui_scale;
use crate::win_drag::WindowDragger;
use eframe::egui;
use egui::{
    Align, Color32, ColorImage, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily,
    FontId, Frame, Key, Layout, Margin, Order, Painter, Pos2, Rect, ResizeDirection, Response,
    RichText, Sense, Shape, Stroke, TextureHandle, TextureOptions, Ui, Vec2, ViewportCommand,
    WindowLevel,
};
use flate2::read::DeflateDecoder;
use std::collections::{BTreeSet, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PromptTab {
    PromptStyle,
    Lyrics,
    RawTags,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlaylistViewMode {
    Files,
    Radio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RadioSourceTab {
    Curated,
    Online,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RadioInfoSubTab {
    None,
    History,
    Lyrics,
}

#[derive(Debug, Clone)]
struct RadioHistoryEntry {
    time_hm: String,
    station_name: String,
    raw_title: String,
}

const MAX_UNDO_HISTORY: usize = 30;

#[derive(Debug, Clone)]
enum UndoEntry {
    Radio {
        custom_radios: Vec<RadioStation>,
        favorite_radios: BTreeSet<String>,
        radio_subscriptions: Vec<String>,
        radio_directory: Vec<RadioStation>,
    },
    Playlist {
        tracks: Vec<TrackSummary>,
        sort_mode: SortMode,
        favorites: BTreeSet<PathBuf>,
        selected_paths: BTreeSet<PathBuf>,
        selection_loop_active: bool,
        play_queue: VecDeque<PathBuf>,
    },
}

fn push_bounded_history(stack: &mut Vec<UndoEntry>, entry: UndoEntry) {
    if stack.len() >= MAX_UNDO_HISTORY {
        stack.remove(0);
    }
    stack.push(entry);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortMode {
    FileName,
    Title,
    Duration,
    CreatedAt,
    Manual,
}

impl SortMode {
    fn label(self, s: &'static Strings) -> &'static str {
        match self {
            SortMode::FileName => s.sort_filename,
            SortMode::Title => s.sort_title,
            SortMode::Duration => s.sort_duration,
            SortMode::CreatedAt => s.sort_created,
            SortMode::Manual => s.sort_manual,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SleepTimerMode {
    AfterMinutes(Instant),
    EndOfTrack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SleepTimerAction {
    StopPlayback,
    CloseApp,
}

#[derive(Debug, Clone)]
struct TagEditorState {
    path: PathBuf,
    title: String,
    artist: String,
    album: String,
    genre: String,
    year_str: String,
    comment: String,
}

fn tray_labels_for(s: &'static Strings) -> TrayMenuLabels {
    TrayMenuLabels {
        restore: s.tray_restore.to_string(),
        play_pause: s.tray_play_pause.to_string(),
        next: s.tray_next.to_string(),
        prev: s.tray_prev.to_string(),
        stop: s.tray_stop.to_string(),
        exit: s.tray_exit.to_string(),
    }
}

enum ScanMsg {
    Track(TrackSummary),
    Finished(usize),
}

struct ActiveScan {
    rx: Receiver<ScanMsg>,
    enqueue_in_queue: bool,
    enqueued_count: usize,
}

fn context_menu_labels_for(s: &'static Strings) -> ContextMenuLabels {
    ContextMenuLabels {
        play_file: s.ctx_play_file.to_string(),
        enqueue_file: s.ctx_enqueue_file.to_string(),
        play_folder: s.ctx_play_folder.to_string(),
        enqueue_folder: s.ctx_enqueue_folder.to_string(),
        app_description: s.win_app_desc.to_string(),
    }
}

pub struct NanoAmpApp {
    config: AppConfig,
    audio: AudioEngine,
    dsp: Arc<SharedDspParams>,
    spectrum: SpectrumAnalyzer,

    // Playlist & scanning
    tracks: Vec<TrackSummary>,
    filtered_indices: Vec<usize>,
    filter_query: String,
    sort_mode: SortMode,
    playing_idx: Option<usize>,
    inspected_idx: Option<usize>,
    inspected_details: Option<TrackDetails>,
    cover_texture: Option<TextureHandle>,
    cover_path_loaded: Option<PathBuf>,
    selected_paths: BTreeSet<PathBuf>,
    selection_anchor: Option<usize>,
    selection_loop_active: bool,
    play_queue: VecDeque<PathBuf>,

    // Background folder scanner
    scan_rxs: Vec<ActiveScan>,
    scanning: bool,
    scan_count: usize,
    active_folder: Option<PathBuf>,
    pending_autoplay_first: bool,
    last_external_play_at: Option<Instant>,

    // Internet Radio directory & live streaming state
    playlist_mode: PlaylistViewMode,
    radio_source_tab: RadioSourceTab,
    radio_directory: Vec<RadioStation>,
    radio_all: Vec<RadioStation>,
    radio_filtered_indices: Vec<usize>,
    radio_genres: Vec<String>,
    radio_selected_genre: Option<String>,
    radio_filter_query: String,
    playing_radio_idx: Option<usize>,
    inspected_radio_idx: Option<usize>,
    scroll_to_playing_radio: bool,
    radio_sync_rx: Option<Receiver<Result<Vec<RadioStation>, String>>>,
    radio_syncing: bool,
    radio_import_rx: Option<Receiver<(String, bool, Result<Vec<RadioStation>, String>)>>,
    radio_importing: bool,
    show_add_radio_bar: bool,
    add_radio_url: String,
    add_radio_name: String,
    show_proxy_bar: bool,
    proxy_input: String,
    // RadioBrowser Online search state
    radio_online_query: String,
    radio_online_country: Option<String>,
    radio_online_quality: RadioBrowserQuality,
    radio_online_order: RadioBrowserOrder,
    radio_online_results: Vec<RadioBrowserStation>,
    radio_online_inspected_idx: Option<usize>,
    radio_online_rx: Option<Receiver<Result<Vec<RadioBrowserStation>, String>>>,
    radio_online_searching: bool,
    radio_online_loaded_once: bool,
    radio_online_error: Option<String>,
    active_online_radio: Option<RadioStation>,
    // Live radio cover art (iTunes/Deezer + station favicon)
    radio_cover_key: Option<String>,
    radio_cover_texture: Option<TextureHandle>,
    radio_cover_rx: Option<Receiver<(String, Option<RadioArtwork>)>>,
    radio_cover_fetching: bool,
    // Radio Recently Played history & online LRCLIB lyrics
    radio_info_sub_tab: RadioInfoSubTab,
    radio_history: VecDeque<RadioHistoryEntry>,
    radio_history_last_key: Option<(String, String)>,
    radio_lyrics_query: Option<String>,
    radio_lyrics_result: Option<Result<Option<FetchedLyrics>, String>>,
    radio_lyrics_rx: Option<Receiver<(String, Result<Option<FetchedLyrics>, String>)>>,
    radio_lyrics_fetching: bool,
    local_lyrics_rx: Option<Receiver<(PathBuf, Result<Option<FetchedLyrics>, String>)>>,
    local_lyrics_fetching: bool,
    local_fetched_lrc: Option<(PathBuf, String)>,

    // UI transient state
    prompt_tab: PromptTab,
    seeking_preview: Option<f32>,
    marquee_offset: f32,
    last_frame_time: Instant,
    status_toast: Option<(String, Instant)>,
    shuffle_seed: u64,
    config_dirty: bool,
    last_config_save: Instant,
    focus_search_next: bool,
    applied_initial_window_level: bool,
    scroll_to_playing: bool,
    last_playlist_height: f32,
    dragger: WindowDragger,
    output_devices: Vec<String>,
    devices_rx: Option<Receiver<Vec<String>>>,
    auto_fit_frames: u8,
    /// Zoom the window was last sized for.
    applied_zoom: f32,
    zoom_changed_at: Instant,
    zoom_resize_pending: bool,
    /// Window size in points before the last zoom change, restored at the new zoom.
    settled_window_size: Vec2,
    screenshot_out: Option<PathBuf>,
    screenshot_requested: bool,
    started_at: Instant,
    vis_pending_click: Option<Instant>,

    // Phase 1: Custom EQ preset editor, Inline Tag Editor, Sleep Timer, Resume, A-B Loop, Synced Lyrics
    eq_saving_preset: bool,
    eq_new_preset_name: String,
    tag_editor: Option<TagEditorState>,
    sleep_timer: Option<(SleepTimerMode, SleepTimerAction)>,
    sleep_action_pref: SleepTimerAction,
    show_sleep_popup: bool,
    pending_resume_track: Option<(PathBuf, f32)>,
    ab_loop_a: Option<f32>,
    ab_loop_b: Option<f32>,
    last_synced_lyric_idx: Option<usize>,

    // Phase 2: Native Win32 Global Hotkeys, System Tray, Single-Instance IPC & Windows Association
    hotkeys: GlobalHotkeys,
    tray: SystemTray,
    hidden_to_tray: bool,
    single_instance: SingleInstanceGuard,
    show_win_assoc_popup: bool,
    win_assoc_status: RegistrationStatus,

    // Multi-step Ctrl+Z / Ctrl+Y Undo-Redo stack for Playlist & Radio edits
    undo_stack: Vec<UndoEntry>,
    redo_stack: Vec<UndoEntry>,
    muted: bool,
}

const FONT_UBUNTU_LIGHT_DEFLATE: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/Ubuntu-Light.ttf.deflate"));
const FONT_HACK_REGULAR_DEFLATE: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/Hack-Regular.ttf.deflate"));

fn inflate_font(deflated: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut dec = DeflateDecoder::new(deflated);
    let _ = dec.read_to_end(&mut out);
    out
}

fn install_compact_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    fonts.font_data.insert(
        "Ubuntu-Light".to_owned(),
        Arc::new(FontData::from_owned(inflate_font(FONT_UBUNTU_LIGHT_DEFLATE))),
    );
    fonts.font_data.insert(
        "Hack".to_owned(),
        Arc::new(FontData::from_owned(inflate_font(FONT_HACK_REGULAR_DEFLATE))),
    );
    fonts.families.insert(
        FontFamily::Proportional,
        vec!["Ubuntu-Light".to_owned(), "Hack".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Monospace,
        vec!["Hack".to_owned(), "Ubuntu-Light".to_owned()],
    );
    ctx.set_fonts(fonts);
}

impl NanoAmpApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        mut config: AppConfig,
        initial_paths: Vec<PathBuf>,
        initial_open_mode: OpenMode,
        single_instance: SingleInstanceGuard,
        screenshot_out: Option<PathBuf>,
    ) -> Self {
        install_compact_fonts(&cc.egui_ctx);
        config.ui_scale = ui_scale::sanitize(config.ui_scale);
        // Zoom shortcuts are handled in `update_ui_scale`, which also resizes the window
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        cc.egui_ctx.set_zoom_factor(config.ui_scale);
        let settled_window_size =
            Vec2::new(ui_scale::BASE_WIDTH, config.initial_window_height());
        single_instance.attach_ctx(cc.egui_ctx.clone());
        ThemePalette::for_theme(config.theme)
            .with_opacity(config.opacity)
            .apply_to_ctx(&cc.egui_ctx);

        let dsp = SharedDspParams::new(
            config.volume,
            config.balance,
            config.eq_enabled,
            config.eq_preamp_db,
            config.eq_bands_db,
        );
        dsp.set_replay_gain_enabled(config.replay_gain_enabled);
        dsp.set_speed(config.playback_speed);
        let audio = AudioEngine::new(Arc::clone(&dsp), config.output_device.clone());
        let devices_rx = Some(spawn_device_list_fetch());
        set_radio_proxy(config.radio_proxy_url.clone());
        let proxy_input = config.radio_proxy_url.clone().unwrap_or_default();
        let radio_directory = load_cached_directory();
        let hotkeys = GlobalHotkeys::new(cc.egui_ctx.clone(), config.global_hotkeys_enabled);
        let tray = SystemTray::new(cc.egui_ctx.clone(), tray_labels_for(strings(config.language)));

        let mut app = Self {
            active_folder: config.last_folder.clone(),
            config,
            audio,
            dsp,
            spectrum: SpectrumAnalyzer::new(),
            tracks: Vec::new(),
            filtered_indices: Vec::new(),
            filter_query: String::new(),
            sort_mode: SortMode::FileName,
            playing_idx: None,
            inspected_idx: None,
            inspected_details: None,
            cover_texture: None,
            cover_path_loaded: None,
            selected_paths: BTreeSet::new(),
            selection_anchor: None,
            selection_loop_active: false,
            play_queue: VecDeque::new(),
            scan_rxs: Vec::new(),
            scanning: false,
            scan_count: 0,
            pending_autoplay_first: false,
            last_external_play_at: None,
            playlist_mode: PlaylistViewMode::Files,
            radio_source_tab: RadioSourceTab::Curated,
            radio_directory,
            radio_all: Vec::new(),
            radio_filtered_indices: Vec::new(),
            radio_genres: Vec::new(),
            radio_selected_genre: None,
            radio_filter_query: String::new(),
            playing_radio_idx: None,
            inspected_radio_idx: None,
            scroll_to_playing_radio: false,
            radio_sync_rx: None,
            radio_syncing: false,
            radio_import_rx: None,
            radio_importing: false,
            show_add_radio_bar: false,
            add_radio_url: String::new(),
            add_radio_name: String::new(),
            show_proxy_bar: false,
            proxy_input,
            radio_online_query: String::new(),
            radio_online_country: None,
            radio_online_quality: RadioBrowserQuality::All,
            radio_online_order: RadioBrowserOrder::Clicks,
            radio_online_results: Vec::new(),
            radio_online_inspected_idx: None,
            radio_online_rx: None,
            radio_online_searching: false,
            radio_online_loaded_once: false,
            radio_online_error: None,
            active_online_radio: None,
            radio_cover_key: None,
            radio_cover_texture: None,
            radio_cover_rx: None,
            radio_cover_fetching: false,
            radio_info_sub_tab: RadioInfoSubTab::None,
            radio_history: VecDeque::with_capacity(32),
            radio_history_last_key: None,
            radio_lyrics_query: None,
            radio_lyrics_result: None,
            radio_lyrics_rx: None,
            radio_lyrics_fetching: false,
            local_lyrics_rx: None,
            local_lyrics_fetching: false,
            local_fetched_lrc: None,
            prompt_tab: PromptTab::Lyrics,
            seeking_preview: None,
            marquee_offset: 0.0,
            last_frame_time: Instant::now(),
            status_toast: None,
            shuffle_seed: 0x517cc1b727220a95,
            config_dirty: false,
            last_config_save: Instant::now(),
            focus_search_next: false,
            applied_initial_window_level: false,
            scroll_to_playing: false,
            last_playlist_height: 0.0,
            dragger: WindowDragger::default(),
            output_devices: Vec::new(),
            devices_rx,
            auto_fit_frames: 3,
            applied_zoom: ui_scale::DEFAULT_SCALE,
            zoom_changed_at: Instant::now(),
            zoom_resize_pending: false,
            settled_window_size,
            screenshot_out,
            screenshot_requested: false,
            started_at: Instant::now(),
            vis_pending_click: None,
            eq_saving_preset: false,
            eq_new_preset_name: String::new(),
            tag_editor: None,
            sleep_timer: None,
            sleep_action_pref: SleepTimerAction::StopPlayback,
            show_sleep_popup: false,
            pending_resume_track: None,
            ab_loop_a: None,
            ab_loop_b: None,
            last_synced_lyric_idx: None,
            hotkeys,
            tray,
            hidden_to_tray: false,
            single_instance,
            show_win_assoc_popup: false,
            win_assoc_status: registration_status(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            muted: false,
        };

        app.rebuild_radio_list();

        if !initial_paths.is_empty() {
            app.open_external_paths(initial_paths, initial_open_mode, false);
        } else {
            if app.config.resume_on_startup {
                if let Some(last_url) = app.config.last_radio_url.clone() {
                    if let Some(ridx) = app.radio_all.iter().position(|s| s.url == last_url) {
                        app.playlist_mode = PlaylistViewMode::Radio;
                        app.inspected_radio_idx = Some(ridx);
                        app.scroll_to_playing_radio = true;
                    }
                } else if let Some(last_path) = app.config.last_track_path.clone() {
                    if last_path.exists() {
                        app.pending_resume_track =
                            Some((last_path, app.config.last_track_pos_secs.max(0.0)));
                    }
                }
            }
            if let Some(folder) = app.config.last_folder.clone() {
                if folder.exists() {
                    app.start_folder_scan(vec![folder], true);
                }
            }
        }

        app
    }

    fn tr(&self) -> &'static Strings {
        strings(self.config.language)
    }

    fn pal(&self) -> ThemePalette {
        ThemePalette::for_theme(self.config.theme).with_opacity(self.config.opacity)
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.status_toast = Some((msg.into(), Instant::now()));
    }

    fn mark_config_dirty(&mut self) {
        self.config_dirty = true;
    }

    fn apply_always_on_top(&self, ctx: &egui::Context) {
        let level = if self.config.always_on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        };
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
    }

    fn calc_target_height(&self) -> f32 {
        self.config.initial_window_height()
    }

    fn sync_window_height(&mut self, ctx: &egui::Context) {
        let current_w = self.current_window_width(ctx);
        let target_h = self.calc_target_height();
        request_window_size(ctx, Vec2::new(current_w, target_h));
        self.auto_fit_frames = 3;
    }

    /// Right after a zoom change the reported window size still belongs to the old zoom.
    fn zoom_settling(&self) -> bool {
        self.zoom_changed_at.elapsed() < Duration::from_millis(400)
    }

    fn current_window_width(&self, ctx: &egui::Context) -> f32 {
        let width = if self.zoom_settling() {
            self.settled_window_size.x
        } else {
            ctx.content_rect().width()
        };
        width.max(ui_scale::BASE_WIDTH)
    }

    fn set_ui_scale(&mut self, ctx: &egui::Context, scale: f32) {
        if self.config.ui_scale != scale {
            self.config.ui_scale = scale;
            ctx.set_zoom_factor(scale);
            self.mark_config_dirty();
        }
    }

    /// Handles the zoom shortcuts and makes the window follow the UI scale.
    fn update_ui_scale(&mut self, ctx: &egui::Context) {
        use egui::gui_zoom::kb_shortcuts::{ZOOM_IN, ZOOM_IN_SECONDARY, ZOOM_OUT, ZOOM_RESET};
        let pressed = |shortcut| ctx.input_mut(|i| i.consume_shortcut(shortcut));
        let scale = self.config.ui_scale;
        if pressed(&ZOOM_RESET) {
            self.set_ui_scale(ctx, ui_scale::DEFAULT_SCALE);
        } else if pressed(&ZOOM_IN) || pressed(&ZOOM_IN_SECONDARY) {
            self.set_ui_scale(ctx, ui_scale::step(scale, true));
        } else if pressed(&ZOOM_OUT) {
            self.set_ui_scale(ctx, ui_scale::step(scale, false));
        }

        // Resize one frame after the new zoom becomes active: window sizes are converted with
        // the active zoom, and the monitor size reported in points lags one frame behind it.
        let zoom = ctx.zoom_factor();
        if (zoom - self.applied_zoom).abs() > 0.001 {
            self.applied_zoom = zoom;
            self.zoom_changed_at = Instant::now();
            self.zoom_resize_pending = true;
            ctx.request_repaint();
        } else if self.zoom_resize_pending {
            self.zoom_resize_pending = false;
            let min_size = ui_scale::fit_to_monitor(ui_scale::MIN_SIZE, monitor_size(ctx), zoom);
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(min_size));
            // At least the default size, so a window cut to the monitor at a larger scale
            // grows back at a smaller one
            let default_size = Vec2::new(ui_scale::BASE_WIDTH, self.calc_target_height());
            request_window_size(ctx, self.settled_window_size.max(default_size));
            self.auto_fit_frames = 3;
        } else if !self.zoom_settling() {
            self.settled_window_size = ctx.content_rect().size();
        }
    }

    fn switch_output_device(&mut self, new_dev: Option<String>, ctx: &egui::Context) {
        let prev_state = self.audio.state();
        let prev_pos = self.audio.position();
        let was_stream = self.audio.is_live_stream();
        let active_idx = self.playing_idx;

        self.config.output_device = new_dev.clone();
        self.mark_config_dirty();

        match self.audio.set_output_device(new_dev.clone()) {
            Ok(()) => {
                // Live radio streams stay decoupled via `LiveRadioFeed` and are re-attached
                // inside `set_output_device()` without interrupting HTTP or active REC!
                if !was_stream {
                    if let Some(idx) = active_idx {
                        if prev_state == PlaybackState::Playing
                            || prev_state == PlaybackState::Paused
                        {
                            if let Some(track) = self.tracks.get(idx) {
                                let path = track.path.clone();
                                self.inspect_track(idx, ctx);
                                let _ = self.audio.play_file_at(
                                    &path,
                                    prev_pos,
                                    prev_state == PlaybackState::Paused,
                                );
                            }
                        }
                    }
                }
                let label = new_dev.unwrap_or_else(|| "System Default".to_string());
                self.set_toast(format!("Audio out: {label}"));
            }
            Err(e) => self.set_toast(e),
        }
    }

    fn toggle_windowshade(&mut self, ctx: &egui::Context) {
        self.config.windowshade = !self.config.windowshade;
        self.mark_config_dirty();
        self.sync_window_height(ctx);
    }

    fn open_external_paths(&mut self, paths: Vec<PathBuf>, mode: OpenMode, from_ipc: bool) {
        let valid: Vec<PathBuf> = paths.into_iter().filter(|p| p.exists()).collect();
        if valid.is_empty() {
            return;
        }
        self.playlist_mode = PlaylistViewMode::Files;

        match mode {
            OpenMode::Play => {
                let now = Instant::now();
                // Windows Explorer multi-file Enter spawns N processes within ~100–350 ms;
                // coalesce rapid Play arrivals into the same playlist without restarting track 1.
                let within_burst = from_ipc
                    && self
                        .last_external_play_at
                        .map(|t| now.duration_since(t) < Duration::from_millis(450))
                        .unwrap_or(false);
                self.last_external_play_at = Some(now);
                self.pending_resume_track = None;

                if !within_burst {
                    self.filter_query.clear();
                    if self.config.favorites_only {
                        self.config.favorites_only = false;
                        self.mark_config_dirty();
                    }
                    self.clear_selection();
                    self.selection_anchor = None;
                    self.play_queue.clear();
                    self.pending_autoplay_first = true;

                    if let Some(first) = valid.first() {
                        let is_dir = first.is_dir();
                        let folder = if is_dir {
                            Some(first.clone())
                        } else {
                            first.parent().map(|p| p.to_path_buf())
                        };
                        if let Some(dir) = folder {
                            self.active_folder = Some(dir.clone());
                            // Preserve user's saved music folder when double-clicking a stray file,
                            // unless opening a folder explicitly or no folder was saved yet.
                            if is_dir || self.config.last_folder.is_none() {
                                self.config.last_folder = Some(dir);
                                self.mark_config_dirty();
                            }
                        }
                    }
                    self.start_folder_scan_ex(valid, true, false);
                } else {
                    self.start_folder_scan_ex(valid, false, false);
                }
            }
            OpenMode::Enqueue => {
                self.start_folder_scan_ex(valid, false, true);
            }
        }
    }

    fn ingest_paths(&mut self, paths: Vec<PathBuf>, replace: bool) {
        if paths.is_empty() {
            return;
        }
        if let Some(first) = paths.first() {
            let folder = if first.is_dir() {
                Some(first.clone())
            } else {
                first.parent().map(|p| p.to_path_buf())
            };
            if let Some(dir) = folder {
                self.active_folder = Some(dir.clone());
                self.config.last_folder = Some(dir);
                self.mark_config_dirty();
            }
        }
        self.start_folder_scan(paths, replace);
    }

    fn start_folder_scan(&mut self, roots: Vec<PathBuf>, replace: bool) {
        self.start_folder_scan_ex(roots, replace, false);
    }

    fn start_folder_scan_ex(&mut self, roots: Vec<PathBuf>, replace: bool, enqueue_in_queue: bool) {
        if replace {
            self.scan_rxs.clear();
            self.audio.stop();
            self.tracks.clear();
            self.filtered_indices.clear();
            self.playing_idx = None;
            self.inspected_idx = None;
            self.inspected_details = None;
            self.cover_texture = None;
            self.cover_path_loaded = None;
            self.scan_count = 0;
        }

        let (tx, rx) = mpsc::channel();
        self.scan_rxs.push(ActiveScan {
            rx,
            enqueue_in_queue,
            enqueued_count: 0,
        });
        self.scanning = true;

        std::thread::spawn(move || {
            let mut audio_files: Vec<PathBuf> = Vec::new();
            for root in roots {
                if root.is_file() {
                    if is_m3u_file(&root) {
                        for entry in parse_m3u_playlist(&root) {
                            if entry.is_file() && is_supported_audio_file(&entry) {
                                audio_files.push(entry);
                            }
                        }
                    } else if is_supported_audio_file(&root) {
                        audio_files.push(root);
                    }
                } else if root.is_dir() {
                    collect_audio_files_recursive(&root, &mut audio_files, 0);
                }
            }
            audio_files.sort();
            audio_files.dedup();
            let total = audio_files.len();
            for path in audio_files {
                let summary = read_track_summary(&path);
                if tx.send(ScanMsg::Track(summary)).is_err() {
                    return;
                }
            }
            let _ = tx.send(ScanMsg::Finished(total));
        });
    }

    fn poll_scanner(&mut self, ctx: &egui::Context) {
        if self.scan_rxs.is_empty() {
            return;
        }

        let mut added = false;
        let mut first_new_idx: Option<usize> = None;
        let mut finished_any = false;
        let mut finished_total = 0usize;
        let mut finished_enqueued = 0usize;
        let mut finished_non_enqueue = false;

        let mut idx = 0;
        while idx < self.scan_rxs.len() {
            let mut done = false;
            for _ in 0..32 {
                match self.scan_rxs[idx].rx.try_recv() {
                    Ok(ScanMsg::Track(summary)) => {
                        let track_path = summary.path.clone();
                        let pos = if let Some(existing) =
                            self.tracks.iter().position(|t| t.path == track_path)
                        {
                            existing
                        } else {
                            let new_idx = self.tracks.len();
                            self.tracks.push(summary);
                            self.scan_count += 1;
                            added = true;
                            new_idx
                        };
                        if first_new_idx.is_none() {
                            first_new_idx = Some(pos);
                        }
                        if self.scan_rxs[idx].enqueue_in_queue
                            && !self.play_queue.contains(&track_path)
                        {
                            self.play_queue.push_back(track_path);
                            self.scan_rxs[idx].enqueued_count += 1;
                        }
                    }
                    Ok(ScanMsg::Finished(total)) => {
                        finished_any = true;
                        finished_total += total;
                        if self.scan_rxs[idx].enqueue_in_queue {
                            finished_enqueued += self.scan_rxs[idx].enqueued_count;
                        } else {
                            finished_non_enqueue = true;
                        }
                        done = true;
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        finished_any = true;
                        if self.scan_rxs[idx].enqueue_in_queue {
                            finished_enqueued += self.scan_rxs[idx].enqueued_count;
                        } else {
                            finished_non_enqueue = true;
                        }
                        done = true;
                        break;
                    }
                }
            }
            if done {
                self.scan_rxs.remove(idx);
            } else {
                idx += 1;
            }
        }

        if added {
            self.rebuild_filtered_indices();
            if self.pending_autoplay_first {
                let target = first_new_idx
                    .or_else(|| self.filtered_indices.first().copied())
                    .or_else(|| (!self.tracks.is_empty()).then_some(0));
                if let Some(play_i) = target {
                    self.pending_autoplay_first = false;
                    self.play_track(play_i, ctx);
                }
            } else if self.inspected_idx.is_none() {
                if let Some(&first) = self.filtered_indices.first() {
                    self.inspect_track(first, ctx);
                } else if !self.config.favorites_only && !self.tracks.is_empty() {
                    self.inspect_track(0, ctx);
                }
            }
        }

        if finished_any && self.scan_rxs.is_empty() {
            self.scanning = false;
            self.sort_tracks();

            if self.pending_autoplay_first {
                self.pending_autoplay_first = false;
                if let Some(play_i) = self
                    .filtered_indices
                    .first()
                    .copied()
                    .or_else(|| (!self.tracks.is_empty()).then_some(0))
                {
                    self.play_track(play_i, ctx);
                }
            }

            // Phase 1.5: Restore last track paused at exact saved position on startup
            if let Some((resume_path, resume_secs)) = self.pending_resume_track.take() {
                if let Some(idx) = self.tracks.iter().position(|t| t.path == resume_path) {
                    self.inspect_track(idx, ctx);
                    self.playing_idx = Some(idx);
                    self.scroll_to_playing = true;
                    let rg_db = self.tracks[idx].replay_gain_db.unwrap_or(0.0);
                    self.dsp.set_replay_gain_db(rg_db);
                    let clamped_secs = resume_secs
                        .min((self.tracks[idx].duration.as_secs_f32() - 1.0).max(0.0));
                    let _ = self.audio.play_file_at(
                        &resume_path,
                        Duration::from_secs_f32(clamped_secs),
                        true,
                    );
                }
            }

            if let Some(&first) = self.filtered_indices.first() {
                let inspected_valid = self
                    .inspected_idx
                    .map(|i| self.filtered_indices.contains(&i))
                    .unwrap_or(false);
                if !inspected_valid {
                    self.inspect_track(first, ctx);
                }
            } else if self.inspected_idx.is_none()
                && !self.config.favorites_only
                && !self.tracks.is_empty()
            {
                self.inspect_track(0, ctx);
            }
            let s = self.tr();
            if finished_enqueued > 0 && !finished_non_enqueue {
                self.set_toast(format!(
                    "{} {finished_enqueued} {}",
                    s.toast_enqueued_external, s.tracks_word
                ));
            } else if finished_total > 0 {
                self.set_toast(format!(
                    "{} {finished_total} {}",
                    s.toast_loaded_prefix, s.tracks_word
                ));
            }
        }
    }

    fn sort_tracks(&mut self) {
        let playing_path = self
            .playing_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path.clone());
        let inspected_path = self
            .inspected_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path.clone());

        match self.sort_mode {
            SortMode::FileName => self.tracks.sort_by(|a, b| {
                a.file_name
                    .to_lowercase()
                    .cmp(&b.file_name.to_lowercase())
            }),
            SortMode::Title => self
                .tracks
                .sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
            SortMode::Duration => self.tracks.sort_by(|a, b| a.duration.cmp(&b.duration)),
            SortMode::CreatedAt => self.tracks.sort_by(|a, b| {
                b.ai_created_at
                    .as_deref()
                    .unwrap_or("")
                    .cmp(a.ai_created_at.as_deref().unwrap_or(""))
            }),
            SortMode::Manual => {}
        }

        self.playing_idx = playing_path.and_then(|p| self.tracks.iter().position(|t| t.path == p));
        self.inspected_idx =
            inspected_path.and_then(|p| self.tracks.iter().position(|t| t.path == p));
        self.rebuild_filtered_indices();
        if self.playing_idx.is_some() {
            self.scroll_to_playing = true;
        }
    }

    fn reindex_after_playlist_mutation(
        &mut self,
        playing_path: Option<PathBuf>,
        inspected_path: Option<PathBuf>,
    ) {
        self.playing_idx = playing_path.and_then(|p| self.tracks.iter().position(|t| t.path == p));
        self.inspected_idx =
            inspected_path.and_then(|p| self.tracks.iter().position(|t| t.path == p));
        let existing: BTreeSet<PathBuf> = self.tracks.iter().map(|t| t.path.clone()).collect();
        self.selected_paths.retain(|p| existing.contains(p));
        if self.selected_paths.is_empty() {
            self.selection_loop_active = false;
        }
        self.play_queue.retain(|p| existing.contains(p));
        self.rebuild_filtered_indices();
    }

    fn snapshot_radio_undo(&self) -> UndoEntry {
        UndoEntry::Radio {
            custom_radios: self.config.custom_radios.clone(),
            favorite_radios: self.config.favorite_radios.clone(),
            radio_subscriptions: self.config.radio_subscriptions.clone(),
            radio_directory: self.radio_directory.clone(),
        }
    }

    fn snapshot_playlist_undo(&self) -> UndoEntry {
        UndoEntry::Playlist {
            tracks: self.tracks.clone(),
            sort_mode: self.sort_mode,
            favorites: self.config.favorites.clone(),
            selected_paths: self.selected_paths.clone(),
            selection_loop_active: self.selection_loop_active,
            play_queue: self.play_queue.clone(),
        }
    }

    fn push_radio_undo(&mut self) {
        let snap = self.snapshot_radio_undo();
        push_bounded_history(&mut self.undo_stack, snap);
        self.redo_stack.clear();
    }

    fn push_playlist_undo(&mut self) {
        let snap = self.snapshot_playlist_undo();
        push_bounded_history(&mut self.undo_stack, snap);
        self.redo_stack.clear();
    }

    fn apply_undo_entry(&mut self, entry: UndoEntry, ctx: &egui::Context) -> UndoEntry {
        match entry {
            UndoEntry::Radio {
                custom_radios,
                favorite_radios,
                radio_subscriptions,
                radio_directory,
            } => {
                let current = self.snapshot_radio_undo();
                self.config.custom_radios = custom_radios;
                self.config.favorite_radios = favorite_radios;
                self.config.radio_subscriptions = radio_subscriptions;
                self.radio_directory = radio_directory;
                save_cached_directory(&self.radio_directory);
                self.mark_config_dirty();
                self.rebuild_radio_list();
                current
            }
            UndoEntry::Playlist {
                tracks,
                sort_mode,
                favorites,
                selected_paths,
                selection_loop_active,
                play_queue,
            } => {
                let current = self.snapshot_playlist_undo();
                let playing_path = self
                    .playing_idx
                    .and_then(|i| self.tracks.get(i))
                    .map(|t| t.path.clone());
                let inspected_path = self
                    .inspected_idx
                    .and_then(|i| self.tracks.get(i))
                    .map(|t| t.path.clone());
                self.tracks = tracks;
                self.sort_mode = sort_mode;
                self.config.favorites = favorites;
                self.selected_paths = selected_paths;
                self.selection_loop_active = selection_loop_active;
                self.play_queue = play_queue;
                self.mark_config_dirty();
                self.reindex_after_playlist_mutation(playing_path, inspected_path);
                if self.inspected_idx.is_none() {
                    if let Some(&first) = self.filtered_indices.first() {
                        self.inspect_track(first, ctx);
                    }
                }
                current
            }
        }
    }

    fn perform_undo(&mut self, ctx: &egui::Context) {
        let Some(entry) = self.undo_stack.pop() else {
            let msg = self.tr().toast_nothing_to_undo;
            self.set_toast(msg);
            return;
        };
        let redo_snap = self.apply_undo_entry(entry, ctx);
        push_bounded_history(&mut self.redo_stack, redo_snap);
        let msg = self.tr().toast_undone;
        self.set_toast(msg);
    }

    fn perform_redo(&mut self, ctx: &egui::Context) {
        let Some(entry) = self.redo_stack.pop() else {
            return;
        };
        let undo_snap = self.apply_undo_entry(entry, ctx);
        push_bounded_history(&mut self.undo_stack, undo_snap);
        let msg = self.tr().toast_redone;
        self.set_toast(msg);
    }

    fn remove_selected_or_inspected_tracks(&mut self, ctx: &egui::Context) {
        let targets: BTreeSet<PathBuf> = if !self.selected_paths.is_empty() {
            self.selected_paths.clone()
        } else if let Some(idx) = self.inspected_idx {
            self.tracks
                .get(idx)
                .map(|t| [t.path.clone()].into_iter().collect())
                .unwrap_or_default()
        } else {
            BTreeSet::new()
        };
        if targets.is_empty() {
            return;
        }
        self.push_playlist_undo();
        let playing_path = self
            .playing_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path.clone());
        let inspected_path = self
            .inspected_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path.clone());
        let before = self.tracks.len();
        self.tracks.retain(|t| !targets.contains(&t.path));
        let removed = before.saturating_sub(self.tracks.len());
        if playing_path.as_ref().map(|p| targets.contains(p)).unwrap_or(false) {
            self.audio.stop();
        }
        self.reindex_after_playlist_mutation(playing_path, inspected_path);
        if self.inspected_idx.is_none() {
            if let Some(&first) = self.filtered_indices.first() {
                self.inspect_track(first, ctx);
            } else {
                self.inspected_details = None;
                self.cover_texture = None;
                self.cover_path_loaded = None;
            }
        }
        if removed > 0 {
            let prefix = self.tr().pl_removed_prefix;
            self.set_toast(format!("{prefix} {removed}"));
        }
    }

    fn move_selected_tracks(&mut self, delta: isize) {
        let target_paths: BTreeSet<PathBuf> = if !self.selected_paths.is_empty() {
            self.selected_paths.clone()
        } else if let Some(idx) = self.inspected_idx {
            self.tracks
                .get(idx)
                .map(|t| [t.path.clone()].into_iter().collect())
                .unwrap_or_default()
        } else {
            return;
        };
        let playing_path = self
            .playing_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path.clone());
        let inspected_path = self
            .inspected_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path.clone());

        let pre_snap = self.snapshot_playlist_undo();
        if playlist_move_items(&mut self.tracks, &target_paths, delta) {
            push_bounded_history(&mut self.undo_stack, pre_snap);
            self.redo_stack.clear();
            self.sort_mode = SortMode::Manual;
            self.reindex_after_playlist_mutation(playing_path, inspected_path);
        }
    }

    fn select_all_visible_tracks(&mut self) {
        if self.filtered_indices.is_empty() {
            return;
        }
        self.selected_paths.clear();
        for &idx in &self.filtered_indices {
            if let Some(t) = self.tracks.get(idx) {
                self.selected_paths.insert(t.path.clone());
            }
        }
        self.selection_anchor = self.filtered_indices.first().copied();
        self.selection_loop_active = self.selected_paths.len() >= 2;
    }

    fn randomize_playlist(&mut self) {
        if self.tracks.len() < 2 {
            return;
        }
        self.push_playlist_undo();
        let playing_path = self
            .playing_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path.clone());
        let inspected_path = self
            .inspected_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path.clone());

        for i in (1..self.tracks.len()).rev() {
            self.shuffle_seed = self
                .shuffle_seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let j = ((self.shuffle_seed >> 33) as usize) % (i + 1);
            self.tracks.swap(i, j);
        }
        self.sort_mode = SortMode::Manual;
        self.reindex_after_playlist_mutation(playing_path, inspected_path);
    }

    fn reverse_playlist(&mut self) {
        if self.tracks.len() < 2 {
            return;
        }
        self.push_playlist_undo();
        let playing_path = self
            .playing_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path.clone());
        let inspected_path = self
            .inspected_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path.clone());
        self.tracks.reverse();
        self.sort_mode = SortMode::Manual;
        self.reindex_after_playlist_mutation(playing_path, inspected_path);
    }

    fn dedup_playlist(&mut self) {
        let pre_snap = self.snapshot_playlist_undo();
        let playing_path = self
            .playing_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path.clone());
        let inspected_path = self
            .inspected_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path.clone());
        let removed = playlist_dedup(&mut self.tracks);
        if removed > 0 {
            push_bounded_history(&mut self.undo_stack, pre_snap);
            self.redo_stack.clear();
        }
        self.reindex_after_playlist_mutation(playing_path, inspected_path);
        let prefix = self.tr().pl_removed_prefix;
        self.set_toast(format!("{prefix} {removed}"));
    }

    fn remove_missing_playlist_files(&mut self) {
        let pre_snap = self.snapshot_playlist_undo();
        let playing_path = self
            .playing_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path.clone());
        let inspected_path = self
            .inspected_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path.clone());
        let before = self.tracks.len();
        self.tracks.retain(|t| t.path.exists());
        let removed = before.saturating_sub(self.tracks.len());
        if removed > 0 {
            push_bounded_history(&mut self.undo_stack, pre_snap);
            self.redo_stack.clear();
        }
        self.reindex_after_playlist_mutation(playing_path, inspected_path);
        let prefix = self.tr().pl_removed_prefix;
        self.set_toast(format!("{prefix} {removed}"));
    }

    fn rebuild_filtered_indices(&mut self) {
        let q = self.filter_query.trim().to_lowercase();
        let terms: Vec<&str> = q.split_whitespace().collect();
        let fav_only = self.config.favorites_only;
        self.filtered_indices = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                if fav_only && !self.config.favorites.contains(&t.path) {
                    return false;
                }
                if terms.is_empty() {
                    true
                } else {
                    terms.iter().all(|term| t.search_blob.contains(term))
                }
            })
            .map(|(i, _)| i)
            .collect();
    }

    fn toggle_favorite(&mut self, idx: usize) {
        let Some(track) = self.tracks.get(idx) else {
            return;
        };
        let path = track.path.clone();
        self.push_playlist_undo();
        if !self.config.favorites.remove(&path) {
            self.config.favorites.insert(path);
        }
        self.mark_config_dirty();
        if self.config.favorites_only {
            self.rebuild_filtered_indices();
        }
    }

    fn toggle_favorites_only_mode(&mut self, ctx: &egui::Context) {
        self.config.favorites_only = !self.config.favorites_only;
        self.rebuild_filtered_indices();
        self.mark_config_dirty();

        if self.config.favorites_only {
            if self.filtered_indices.is_empty() {
                self.audio.stop();
                self.playing_idx = None;
                let msg = self.tr().pl_no_favorites;
                self.set_toast(msg);
                return;
            }

            let cur_playing_is_fav = self
                .playing_idx
                .map(|i| self.filtered_indices.contains(&i))
                .unwrap_or(false);
            let cur_inspected_is_fav = self
                .inspected_idx
                .map(|i| self.filtered_indices.contains(&i))
                .unwrap_or(false);

            let pick_fav = if self.config.shuffle && self.filtered_indices.len() > 1 {
                self.shuffle_seed = self
                    .shuffle_seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let p = (self.shuffle_seed >> 33) as usize % self.filtered_indices.len();
                self.filtered_indices[p]
            } else {
                self.filtered_indices[0]
            };

            match self.audio.state() {
                PlaybackState::Playing => {
                    if !cur_playing_is_fav {
                        self.play_track(pick_fav, ctx);
                    } else {
                        self.scroll_to_playing = true;
                    }
                }
                PlaybackState::Paused => {
                    if !cur_playing_is_fav {
                        self.audio.stop();
                        self.playing_idx = None;
                        self.inspect_track(pick_fav, ctx);
                    } else {
                        self.scroll_to_playing = true;
                    }
                }
                PlaybackState::Stopped => {
                    if !cur_playing_is_fav {
                        self.playing_idx = None;
                    }
                    if !cur_inspected_is_fav {
                        self.inspect_track(pick_fav, ctx);
                    }
                }
            }
        } else if self.playing_idx.is_some() {
            self.scroll_to_playing = true;
        }
    }

    fn favorites_in_playlist_count(&self) -> usize {
        self.tracks
            .iter()
            .filter(|t| self.config.favorites.contains(&t.path))
            .count()
    }

    fn rebuild_radio_list(&mut self) {
        let playing_url = self
            .playing_radio_idx
            .and_then(|i| self.radio_all.get(i))
            .map(|s| s.url.clone());
        let inspected_url = self
            .inspected_radio_idx
            .and_then(|i| self.radio_all.get(i))
            .map(|s| s.url.clone());

        let mut merged = Vec::with_capacity(self.config.custom_radios.len() + self.radio_directory.len());
        let mut seen = std::collections::HashSet::new();
        for st in &self.config.custom_radios {
            if seen.insert(st.url.clone()) {
                merged.push(st.clone());
            }
        }
        for st in &self.radio_directory {
            if seen.insert(st.url.clone()) {
                merged.push(st.clone());
            }
        }

        let mut genres: Vec<String> = merged
            .iter()
            .map(|s| s.genre.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        genres.sort();

        self.radio_all = merged;
        self.radio_genres = genres;
        self.playing_radio_idx =
            playing_url.and_then(|u| self.radio_all.iter().position(|s| s.url == u));
        self.inspected_radio_idx =
            inspected_url.and_then(|u| self.radio_all.iter().position(|s| s.url == u));
        if self.inspected_radio_idx.is_none() && !self.radio_all.is_empty() {
            self.inspected_radio_idx = Some(0);
        }
        self.rebuild_radio_filtered_indices();
    }

    fn rebuild_radio_filtered_indices(&mut self) {
        let q = self.radio_filter_query.trim().to_lowercase();
        let terms: Vec<&str> = q.split_whitespace().collect();
        let fav_only = self.config.radio_favorites_only;
        let genre_filter = self.radio_selected_genre.as_deref();

        self.radio_filtered_indices = self
            .radio_all
            .iter()
            .enumerate()
            .filter(|(_, st)| {
                if fav_only && !self.config.favorite_radios.contains(&st.url) {
                    return false;
                }
                if let Some(g) = genre_filter {
                    if st.genre != g {
                        return false;
                    }
                }
                st.matches_query(&terms)
            })
            .map(|(i, _)| i)
            .collect();
    }

    fn radio_favorites_count(&self) -> usize {
        self.radio_all
            .iter()
            .filter(|s| self.config.favorite_radios.contains(&s.url))
            .count()
    }

    fn toggle_radio_favorite(&mut self, idx: usize) {
        let Some(st) = self.radio_all.get(idx) else {
            return;
        };
        let url = st.url.clone();
        self.push_radio_undo();
        if !self.config.favorite_radios.remove(&url) {
            self.config.favorite_radios.insert(url);
        }
        self.mark_config_dirty();
        if self.config.radio_favorites_only {
            self.rebuild_radio_filtered_indices();
        }
    }

    fn toggle_radio_favorites_only_mode(&mut self) {
        self.config.radio_favorites_only = !self.config.radio_favorites_only;
        self.rebuild_radio_filtered_indices();
        self.mark_config_dirty();

        if self.config.radio_favorites_only {
            if self.radio_filtered_indices.is_empty() {
                let msg = self.tr().radio_no_favs;
                self.set_toast(msg);
                return;
            }
            let cur_is_fav = self
                .playing_radio_idx
                .map(|i| self.radio_filtered_indices.contains(&i))
                .unwrap_or(false);
            if self.audio.is_live_stream()
                && self.audio.state() == PlaybackState::Playing
                && !cur_is_fav
            {
                let first = self.radio_filtered_indices[0];
                self.play_radio_station(first);
            } else if self.playing_radio_idx.is_some() {
                self.scroll_to_playing_radio = true;
            }
        } else if self.playing_radio_idx.is_some() {
            self.scroll_to_playing_radio = true;
        }
    }

    fn play_radio_station(&mut self, idx: usize) {
        let Some(station) = self.radio_all.get(idx).cloned() else {
            return;
        };
        self.playing_idx = None;
        self.active_online_radio = None;
        self.playing_radio_idx = Some(idx);
        self.inspected_radio_idx = Some(idx);
        self.radio_cover_key = None;
        self.radio_cover_texture = None;
        self.radio_cover_rx = None;
        self.radio_cover_fetching = false;
        self.ab_loop_a = None;
        self.ab_loop_b = None;
        self.last_synced_lyric_idx = None;
        self.marquee_offset = 0.0;
        self.seeking_preview = None;
        self.scroll_to_playing_radio = true;
        self.sync_active_recorder_settings();
        match self.audio.play_stream(&station) {
            Ok(()) => {
                self.set_toast(format!("{} {}", self.tr().radio_buffering, station.name));
            }
            Err(err) => self.set_toast(err),
        }
    }

    fn play_online_radio_station(&mut self, online_idx: usize) {
        let Some(rb) = self.radio_online_results.get(online_idx).cloned() else {
            return;
        };
        self.radio_online_inspected_idx = Some(online_idx);
        notify_radio_browser_click(rb.stationuuid.clone());

        if let Some(existing_idx) = self.radio_all.iter().position(|s| s.url == rb.url) {
            self.play_radio_station(existing_idx);
            return;
        }

        let station = rb.to_radio_station();
        self.playing_idx = None;
        self.playing_radio_idx = None;
        self.active_online_radio = Some(station.clone());
        self.radio_cover_key = None;
        self.radio_cover_texture = None;
        self.radio_cover_rx = None;
        self.radio_cover_fetching = false;
        self.ab_loop_a = None;
        self.ab_loop_b = None;
        self.last_synced_lyric_idx = None;
        self.marquee_offset = 0.0;
        self.seeking_preview = None;
        self.sync_active_recorder_settings();
        match self.audio.play_stream(&station) {
            Ok(()) => {
                self.set_toast(format!("{} {}", self.tr().radio_buffering, station.name));
            }
            Err(err) => self.set_toast(err),
        }
    }

    fn save_online_radio_station(&mut self, rb: &RadioBrowserStation, also_favorite: bool) {
        let url = rb.url.clone();
        let is_custom_saved = self.config.custom_radios.iter().any(|c| c.url == url);
        let already_in_list = self.radio_all.iter().any(|s| s.url == url);

        // Clicking the `+` / `●` toggle on an already-saved custom station removes it again!
        if !also_favorite && is_custom_saved {
            let was_playing = self.active_radio_url() == Some(url.as_str());
            self.remove_custom_radio(&url);
            if was_playing && self.playing_radio_idx.is_none() {
                self.active_online_radio = Some(rb.to_radio_station());
            }
            let prefix = self.tr().radio_online_removed;
            self.set_toast(format!("{prefix} {}", rb.name));
            return;
        }

        if !already_in_list || also_favorite {
            self.push_radio_undo();
        }
        if !already_in_list {
            let station = rb.to_radio_station();
            if !is_custom_saved {
                self.config.custom_radios.push(station);
            }
            self.rebuild_radio_list();
        }
        if also_favorite {
            if !self.config.favorite_radios.remove(&url) {
                self.config.favorite_radios.insert(url.clone());
            }
            if self.config.radio_favorites_only {
                self.rebuild_radio_filtered_indices();
            }
        }
        if let Some(idx) = self.radio_all.iter().position(|s| s.url == url) {
            if self
                .active_online_radio
                .as_ref()
                .map(|a| a.url == url)
                .unwrap_or(false)
            {
                self.playing_radio_idx = Some(idx);
                self.inspected_radio_idx = Some(idx);
                self.active_online_radio = None;
            }
        }
        self.mark_config_dirty();
        if !also_favorite {
            let s = self.tr();
            if already_in_list {
                let msg = s.radio_online_already_saved;
                self.set_toast(msg);
            } else {
                self.set_toast(format!("{} {}", s.radio_online_saved, rb.name));
            }
        }
    }

    fn toggle_active_radio_favorite(&mut self) {
        if let Some(idx) = self.playing_radio_idx {
            self.toggle_radio_favorite(idx);
            return;
        }
        if let Some(active) = self.active_online_radio.clone() {
            let url = active.url.clone();
            self.push_radio_undo();
            if !self.radio_all.iter().any(|s| s.url == url)
                && !self.config.custom_radios.iter().any(|c| c.url == url)
            {
                self.config.custom_radios.push(active);
                self.rebuild_radio_list();
            }
            if !self.config.favorite_radios.remove(&url) {
                self.config.favorite_radios.insert(url.clone());
            }
            if let Some(idx) = self.radio_all.iter().position(|s| s.url == url) {
                self.playing_radio_idx = Some(idx);
                self.inspected_radio_idx = Some(idx);
                self.active_online_radio = None;
            }
            self.mark_config_dirty();
            if self.config.radio_favorites_only {
                self.rebuild_radio_filtered_indices();
            }
            return;
        }
        if self.radio_source_tab == RadioSourceTab::Online {
            if let Some(rb) = self
                .radio_online_inspected_idx
                .and_then(|i| self.radio_online_results.get(i))
                .cloned()
            {
                self.save_online_radio_station(&rb, true);
                return;
            }
        }
        if let Some(idx) = self.inspected_radio_idx {
            self.toggle_radio_favorite(idx);
        }
    }

    fn start_radio_browser_search(&mut self) {
        self.radio_online_searching = true;
        self.radio_online_loaded_once = true;
        self.radio_online_error = None;
        let query = RadioBrowserQuery {
            query: self.radio_online_query.trim().to_string(),
            country_code: self.radio_online_country.clone(),
            quality: self.radio_online_quality,
            order: self.radio_online_order,
            limit: 100,
        };
        let (tx, rx) = mpsc::channel();
        self.radio_online_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(search_radio_browser(&query));
        });
    }

    fn playing_radio_station(&self) -> Option<&RadioStation> {
        self.playing_radio_idx
            .and_then(|i| self.radio_all.get(i))
            .or(self.active_online_radio.as_ref())
    }

    fn inspected_or_playing_radio_station(&self) -> Option<RadioStation> {
        if let Some(st) = self.playing_radio_station() {
            return Some(st.clone());
        }
        if self.radio_source_tab == RadioSourceTab::Online {
            if let Some(rb) = self
                .radio_online_inspected_idx
                .and_then(|i| self.radio_online_results.get(i))
            {
                return Some(rb.to_radio_station());
            }
        }
        self.inspected_radio_idx
            .and_then(|i| self.radio_all.get(i))
            .cloned()
    }

    fn next_radio_station(&mut self) {
        if self.radio_source_tab == RadioSourceTab::Online && !self.radio_online_results.is_empty()
        {
            let cur_url = self.active_radio_url().map(ToString::to_string);
            let cur_pos = cur_url
                .as_deref()
                .and_then(|u| self.radio_online_results.iter().position(|r| r.url == u))
                .or(self.radio_online_inspected_idx);
            let len = self.radio_online_results.len();
            let next = match cur_pos {
                Some(pos) if pos + 1 < len => pos + 1,
                _ => 0,
            };
            self.play_online_radio_station(next);
            return;
        }
        let pool = if self.radio_filtered_indices.is_empty() {
            if self.config.radio_favorites_only {
                let msg = self.tr().radio_no_favs;
                self.set_toast(msg);
                return;
            }
            (0..self.radio_all.len()).collect::<Vec<_>>()
        } else {
            self.radio_filtered_indices.clone()
        };
        if pool.is_empty() {
            return;
        }
        if self.config.shuffle && pool.len() > 1 {
            self.shuffle_seed = self
                .shuffle_seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let pick = (self.shuffle_seed >> 33) as usize % pool.len();
            let mut next = pool[pick];
            if Some(next) == self.playing_radio_idx {
                next = pool[(pick + 1) % pool.len()];
            }
            self.play_radio_station(next);
            return;
        }
        let cur_pos = self
            .playing_radio_idx
            .and_then(|c| pool.iter().position(|&i| i == c));
        let next = match cur_pos {
            Some(pos) if pos + 1 < pool.len() => pool[pos + 1],
            _ => pool[0],
        };
        self.play_radio_station(next);
    }

    fn prev_radio_station(&mut self) {
        if self.radio_source_tab == RadioSourceTab::Online && !self.radio_online_results.is_empty()
        {
            let cur_url = self.active_radio_url().map(ToString::to_string);
            let cur_pos = cur_url
                .as_deref()
                .and_then(|u| self.radio_online_results.iter().position(|r| r.url == u))
                .or(self.radio_online_inspected_idx);
            let len = self.radio_online_results.len();
            let prev = match cur_pos {
                Some(0) | None => len - 1,
                Some(pos) => pos - 1,
            };
            self.play_online_radio_station(prev);
            return;
        }
        let pool = if self.radio_filtered_indices.is_empty() {
            if self.config.radio_favorites_only {
                let msg = self.tr().radio_no_favs;
                self.set_toast(msg);
                return;
            }
            (0..self.radio_all.len()).collect::<Vec<_>>()
        } else {
            self.radio_filtered_indices.clone()
        };
        if pool.is_empty() {
            return;
        }
        let cur_pos = self
            .playing_radio_idx
            .and_then(|c| pool.iter().position(|&i| i == c));
        let prev = match cur_pos {
            Some(0) | None => pool[pool.len() - 1],
            Some(pos) => pool[pos - 1],
        };
        self.play_radio_station(prev);
    }

    fn start_radio_sync(&mut self) {
        if self.radio_syncing {
            return;
        }
        self.radio_syncing = true;
        let msg = self.tr().radio_updating;
        self.set_toast(msg);
        let subs = self.config.radio_subscriptions.clone();
        let (tx, rx) = mpsc::channel();
        self.radio_sync_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(fetch_directory_with_subscriptions(&subs));
        });
    }

    fn start_radio_import(&mut self) {
        if self.radio_importing {
            return;
        }
        let url = self.add_radio_url.trim().to_string();
        if url.is_empty() {
            return;
        }
        let is_list = is_playlist_list_url(&url);
        let custom_name = self.add_radio_name.trim().to_string();
        self.radio_importing = true;
        let (tx, rx) = mpsc::channel();
        self.radio_import_rx = Some(rx);
        std::thread::spawn(move || {
            let name_opt = if custom_name.is_empty() {
                None
            } else {
                Some(custom_name.as_str())
            };
            let res = import_stations_from_url(&url, name_opt);
            let _ = tx.send((url, is_list, res));
        });
    }

    fn remove_custom_radio(&mut self, url: &str) {
        if self.config.custom_radios.iter().any(|s| s.url == url)
            || self.config.favorite_radios.contains(url)
        {
            self.push_radio_undo();
        }
        self.config.custom_radios.retain(|s| s.url != url);
        self.config.favorite_radios.remove(url);
        self.mark_config_dirty();
        self.rebuild_radio_list();
    }

    fn active_radio_url(&self) -> Option<&str> {
        self.playing_radio_station().map(|s| s.url.as_str())
    }

    fn current_record_settings(&self) -> Option<RadioRecordSettings> {
        let dir = self.config.radio_record_dir.clone()?;
        Some(RadioRecordSettings {
            output_dir: dir,
            mode: self.config.radio_record_mode,
            max_mins: self.config.radio_record_max_mins,
            split_mode: self.config.effective_radio_split_mode(self.active_radio_url()),
            embed_artwork: self.config.radio_fetch_artwork,
        })
    }

    fn sync_active_recorder_settings(&self) {
        if let Some(settings) = self.current_record_settings() {
            self.audio.update_recording_settings(settings);
        }
    }

    fn pick_radio_record_dir(&mut self) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new();
        if let Some(dir) = self
            .config
            .radio_record_dir
            .as_ref()
            .or(self.active_folder.as_ref())
        {
            if dir.exists() {
                dialog = dialog.set_directory(dir);
            }
        }
        let chosen = dialog.pick_folder()?;
        self.config.radio_record_dir = Some(chosen.clone());
        self.mark_config_dirty();
        self.sync_active_recorder_settings();
        Some(chosen)
    }

    fn toggle_radio_recording(&mut self) {
        if self.audio.is_recording() {
            self.audio.stop_recording();
            let st = self.audio.recording_status();
            let msg = if st.files_saved > 0 {
                format!("{} ({} file)", self.tr().rec_stopped, st.files_saved)
            } else {
                self.tr().rec_stopped.to_string()
            };
            self.set_toast(msg);
            return;
        }
        if !self.audio.is_live_stream() || self.audio.state() == PlaybackState::Stopped {
            let msg = self.tr().rec_need_radio;
            self.set_toast(msg);
            return;
        }
        if self.config.radio_record_dir.is_none() && self.pick_radio_record_dir().is_none() {
            return;
        }
        if let Some(settings) = self.current_record_settings() {
            self.audio.start_recording(settings);
            let msg = self.tr().rec_started;
            self.set_toast(msg);
        }
    }

    fn poll_radio_tasks(&mut self) {
        if let Some(rx) = &self.radio_sync_rx {
            if let Ok(res) = rx.try_recv() {
                self.radio_syncing = false;
                self.radio_sync_rx = None;
                match res {
                    Ok(stations) => {
                        let count = stations.len();
                        self.radio_directory = stations;
                        self.rebuild_radio_list();
                        let s = self.tr();
                        self.set_toast(format!(
                            "{} {count} {}",
                            s.radio_updated_prefix, s.radio_stations_word
                        ));
                    }
                    Err(e) => self.set_toast(e),
                }
            }
        }
        if let Some(rx) = &self.radio_import_rx {
            if let Ok((src_url, is_list, res)) = rx.try_recv() {
                self.radio_importing = false;
                self.radio_import_rx = None;
                match res {
                    Ok(new_stations) => {
                        let added_count = new_stations.len();
                        let first_url = new_stations.first().map(|s| s.url.clone());
                        self.push_radio_undo();
                        if is_list && added_count > 1 {
                            // Subscribe external playlist URL so `↻ SYNC` refreshes it automatically
                            if !self
                                .config
                                .radio_subscriptions
                                .iter()
                                .any(|u| u == &src_url)
                            {
                                self.config.radio_subscriptions.push(src_url);
                            }
                            for mut st in new_stations {
                                if !self.radio_directory.iter().any(|d| d.url == st.url) {
                                    st.custom = false;
                                    self.radio_directory.push(st);
                                }
                            }
                            save_cached_directory(&self.radio_directory);
                        } else {
                            for st in new_stations {
                                if !self.config.custom_radios.iter().any(|c| c.url == st.url) {
                                    self.config.custom_radios.push(st);
                                }
                            }
                        }
                        self.add_radio_url.clear();
                        self.add_radio_name.clear();
                        self.show_add_radio_bar = false;
                        self.mark_config_dirty();
                        self.rebuild_radio_list();
                        if let Some(u) = first_url {
                            if let Some(idx) = self.radio_all.iter().position(|s| s.url == u) {
                                self.inspected_radio_idx = Some(idx);
                                if added_count == 1 {
                                    self.play_radio_station(idx);
                                }
                            }
                        }
                        self.set_toast(format!(
                            "+{added_count} {}",
                            self.tr().radio_stations_word
                        ));
                    }
                    Err(e) => self.set_toast(e),
                }
            }
        }
        if let Some(rx) = &self.radio_online_rx {
            if let Ok(res) = rx.try_recv() {
                self.radio_online_searching = false;
                self.radio_online_rx = None;
                match res {
                    Ok(results) => {
                        self.radio_online_error = None;
                        self.radio_online_results = results;
                        self.radio_online_inspected_idx = if self.radio_online_results.is_empty() {
                            None
                        } else {
                            Some(0)
                        };
                    }
                    Err(e) => {
                        self.radio_online_error = Some(e.clone());
                        self.set_toast(e);
                    }
                }
            }
        }
    }

    fn start_radio_lyrics_fetch(&mut self, raw_title: &str) {
        let trimmed = raw_title.trim();
        if trimmed.is_empty() {
            return;
        }
        let key = trimmed.to_string();
        if self.radio_lyrics_query.as_deref() == Some(key.as_str())
            && (self.radio_lyrics_fetching || self.radio_lyrics_result.is_some())
        {
            return;
        }
        self.radio_lyrics_query = Some(key.clone());
        self.radio_lyrics_result = None;
        self.radio_lyrics_fetching = true;
        let (artist, title) = split_artist_title(trimmed);
        let (tx, rx) = mpsc::channel();
        self.radio_lyrics_rx = Some(rx);
        std::thread::spawn(move || {
            let res = fetch_lrclib_lyrics(artist.as_deref(), &title, None);
            let _ = tx.send((key, res));
        });
    }

    fn start_local_lyrics_fetch(&mut self, details: &TrackDetails) {
        if self.local_lyrics_fetching {
            return;
        }
        let path = details.path.clone();
        let (artist_opt, title) = if !details.artist.trim().is_empty() {
            (Some(details.artist.trim().to_string()), details.title.trim().to_string())
        } else {
            split_artist_title(&details.title)
        };
        if title.is_empty() {
            return;
        }
        let dur_secs = details.duration.as_secs();
        let dur_opt = if dur_secs > 0 { Some(dur_secs as u32) } else { None };
        self.local_lyrics_fetching = true;
        let (tx, rx) = mpsc::channel();
        self.local_lyrics_rx = Some(rx);
        std::thread::spawn(move || {
            let res = fetch_lrclib_lyrics(artist_opt.as_deref(), &title, dur_opt);
            let _ = tx.send((path, res));
        });
    }

    fn save_fetched_lrc_for_inspected(&mut self) {
        let Some((path, lrc_text)) = self.local_fetched_lrc.clone() else {
            return;
        };
        let lrc_path = path.with_extension("lrc");
        match std::fs::write(&lrc_path, &lrc_text) {
            Ok(()) => {
                let fname = lrc_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("lyrics.lrc");
                self.set_toast(format!("{} {fname}", self.tr().lyrics_saved_lrc));
                self.local_fetched_lrc = None;
            }
            Err(e) => self.set_toast(format!("LRC save error: {e}")),
        }
    }

    fn poll_radio_artwork(&mut self, ctx: &egui::Context) {
        // 1. Poll async LRCLIB lyrics for Radio & Local files
        if let Some(rx) = &self.radio_lyrics_rx {
            if let Ok((key, res)) = rx.try_recv() {
                self.radio_lyrics_fetching = false;
                self.radio_lyrics_rx = None;
                if self.radio_lyrics_query.as_deref() == Some(key.as_str()) {
                    self.radio_lyrics_result = Some(res);
                }
            }
        }
        if let Some(rx) = &self.local_lyrics_rx {
            if let Ok((path, res)) = rx.try_recv() {
                self.local_lyrics_fetching = false;
                self.local_lyrics_rx = None;
                match res {
                    Ok(Some(fetched)) => {
                        if let Some(d) = self.inspected_details.as_mut() {
                            if d.path == path {
                                if let Some(lrc) = &fetched.synced_lyrics_lrc {
                                    let parsed = parse_lrc_text(lrc);
                                    if !parsed.is_empty() {
                                        d.synced_lyrics = parsed;
                                        self.local_fetched_lrc = Some((path.clone(), lrc.clone()));
                                    }
                                }
                                if d.lyrics.is_none() {
                                    d.lyrics = fetched.best_plain_text();
                                }
                            }
                        }
                        if fetched.instrumental && fetched.synced_lyrics_lrc.is_none() {
                            let msg = self.tr().lyrics_instrumental;
                            self.set_toast(msg);
                        }
                    }
                    Ok(None) => {
                        let msg = self.tr().lyrics_not_found;
                        self.set_toast(msg);
                    }
                    Err(e) => self.set_toast(e),
                }
            }
        }

        // 2. Record live radio Recently Played history whenever ICY StreamTitle changes
        let live_info = self.audio.live_info();
        if self.audio.is_live_stream() {
            if let Some(info) = &live_info {
                if let Some(np) = info.now_playing.as_deref().map(str::trim).filter(|s| !s.is_empty())
                {
                    if normalize_artwork_track_key(np).is_some() {
                        let st_name = if !info.station_name.trim().is_empty() {
                            info.station_name.trim().to_string()
                        } else {
                            self.playing_radio_station()
                                .map(|s| s.name.clone())
                                .unwrap_or_else(|| "Radio".to_string())
                        };
                        let hist_key = (st_name.clone(), np.to_string());
                        if self.radio_history_last_key.as_ref() != Some(&hist_key) {
                            self.radio_history_last_key = Some(hist_key);
                            let ts = format_local_timestamp();
                            let time_hm = if ts.len() >= 13 {
                                format!("{}:{}", &ts[9..11], &ts[11..13])
                            } else {
                                "--:--".to_string()
                            };
                            self.radio_history.push_front(RadioHistoryEntry {
                                time_hm,
                                station_name: st_name,
                                raw_title: np.to_string(),
                            });
                            while self.radio_history.len() > 30 {
                                self.radio_history.pop_back();
                            }
                            if self.radio_info_sub_tab == RadioInfoSubTab::Lyrics {
                                self.start_radio_lyrics_fetch(np);
                            }
                        }
                    }
                }
            }
        }

        if !self.config.radio_fetch_artwork {
            if self.radio_cover_texture.is_some()
                || self.radio_cover_key.is_some()
                || self.radio_cover_rx.is_some()
            {
                self.radio_cover_key = None;
                self.radio_cover_texture = None;
                self.radio_cover_rx = None;
                self.radio_cover_fetching = false;
            }
            return;
        }

        if let Some(rx) = &self.radio_cover_rx {
            if let Ok((key, art_opt)) = rx.try_recv() {
                self.radio_cover_fetching = false;
                self.radio_cover_rx = None;
                if self.radio_cover_key.as_deref() == Some(key.as_str()) {
                    self.radio_cover_texture = art_opt
                        .as_ref()
                        .and_then(|art| decode_cover_texture_key(ctx, &art.bytes, &key));
                }
            }
        }

        if !self.is_radio_active() {
            return;
        }

        let now_playing = live_info
            .as_ref()
            .and_then(|i| i.now_playing.clone())
            .filter(|t| !t.trim().is_empty());
        let station_favicon = self
            .inspected_or_playing_radio_station()
            .and_then(|st| st.favicon);

        let desired_key = now_playing
            .as_deref()
            .and_then(normalize_artwork_track_key)
            .or_else(|| station_favicon.as_ref().map(|u| format!("url:{u}")));

        if desired_key == self.radio_cover_key {
            return;
        }

        self.radio_cover_key = desired_key.clone();
        self.radio_cover_texture = None;
        self.radio_cover_rx = None;
        self.radio_cover_fetching = false;

        let Some(key) = desired_key else {
            return;
        };

        self.radio_cover_fetching = true;
        let (tx, rx) = mpsc::channel();
        self.radio_cover_rx = Some(rx);
        std::thread::spawn(move || {
            let art = if let Some(np) = now_playing.as_deref() {
                fetch_live_track_artwork(np)
                    .or_else(|| station_favicon.as_deref().and_then(fetch_artwork_url))
            } else {
                station_favicon.as_deref().and_then(fetch_artwork_url)
            };
            let _ = tx.send((key, art));
        });
    }

    fn is_radio_active(&self) -> bool {
        self.audio.is_live_stream()
            || (self.playlist_mode == PlaylistViewMode::Radio
                && self.audio.state() == PlaybackState::Stopped)
    }

    fn inspect_track(&mut self, idx: usize, ctx: &egui::Context) {
        let Some(track) = self.tracks.get(idx) else {
            return;
        };
        let path = track.path.clone();
        self.inspected_idx = Some(idx);

        if self.cover_path_loaded.as_ref() != Some(&path) {
            let details = read_track_details(&path);
            self.cover_texture = details
                .cover_art
                .as_deref()
                .and_then(|bytes| decode_cover_texture(ctx, bytes, &path));
            self.cover_path_loaded = Some(path);
            self.inspected_details = Some(details);
        }
    }

    fn play_track(&mut self, idx: usize, ctx: &egui::Context) {
        let Some(track) = self.tracks.get(idx) else {
            return;
        };
        let path = track.path.clone();
        let rg_db = track.replay_gain_db.unwrap_or(0.0);
        self.dsp.set_replay_gain_db(rg_db);
        self.ab_loop_a = None;
        self.ab_loop_b = None;
        self.last_synced_lyric_idx = None;
        self.inspect_track(idx, ctx);
        match self.audio.play_file(&path) {
            Ok(()) => {
                self.playing_radio_idx = None;
                self.active_online_radio = None;
                self.playing_idx = Some(idx);
                self.marquee_offset = 0.0;
                self.seeking_preview = None;
                self.scroll_to_playing = true;
            }
            Err(err) => {
                self.set_toast(err);
            }
        }
    }

    fn open_inline_tag_editor(&mut self, ctx: &egui::Context) {
        if self.is_radio_active() {
            return;
        }
        let Some(idx) = self.inspected_idx.or(self.playing_idx) else {
            return;
        };
        self.inspect_track(idx, ctx);
        if let Some(d) = &self.inspected_details {
            self.tag_editor = Some(TagEditorState {
                path: d.path.clone(),
                title: d.title.clone(),
                artist: d.artist.clone(),
                album: d.album.clone(),
                genre: d.genre.clone().unwrap_or_default(),
                year_str: d.year.clone().unwrap_or_default(),
                comment: d.comment.clone().unwrap_or_default(),
            });
            self.prompt_tab = PromptTab::RawTags;
            if !self.config.show_prompt {
                self.config.show_prompt = true;
                self.sync_window_height(ctx);
                self.mark_config_dirty();
            }
        }
    }

    fn save_inline_tag_editor(&mut self, ctx: &egui::Context) {
        let Some(ed) = self.tag_editor.clone() else {
            return;
        };
        let year = ed
            .year_str
            .trim()
            .chars()
            .take(4)
            .collect::<String>()
            .parse::<u32>()
            .ok();
        let tags = EditableTags {
            title: ed.title.clone(),
            artist: ed.artist.clone(),
            album: ed.album.clone(),
            genre: ed.genre.clone(),
            year,
            comment: ed.comment.clone(),
        };

        // Release Windows file lock if editing the currently playing/paused track
        let editing_active = self
            .playing_idx
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.path == ed.path)
            .unwrap_or(false);
        let prev_state = self.audio.state();
        let resume_pos = self.audio.position();
        if editing_active && prev_state != PlaybackState::Stopped {
            self.audio.stop();
            std::thread::sleep(Duration::from_millis(75));
        }

        match write_track_tags(&ed.path, &tags) {
            Ok(()) => {
                if let Some(idx) = self.tracks.iter().position(|t| t.path == ed.path) {
                    self.tracks[idx] = read_track_summary(&ed.path);
                    self.cover_path_loaded = None;
                    self.inspect_track(idx, ctx);
                    self.rebuild_filtered_indices();
                }
                self.tag_editor = None;
                let msg = self.tr().tag_saved;
                self.set_toast(msg);
            }
            Err(e) => {
                self.set_toast(e);
            }
        }

        if editing_active && prev_state != PlaybackState::Stopped {
            let _ = self.audio.play_file_at(
                &ed.path,
                resume_pos,
                prev_state == PlaybackState::Paused,
            );
        }
    }

    fn set_ab_loop_a(&mut self) {
        if self.audio.is_live_stream() || self.playing_idx.is_none() {
            return;
        }
        let pos = self.audio.position().as_secs_f32();
        self.ab_loop_a = Some(pos);
        if let Some(b) = self.ab_loop_b {
            if b <= pos + 0.2 {
                self.ab_loop_b = None;
            }
        }
    }

    fn set_ab_loop_b(&mut self) {
        if self.audio.is_live_stream() || self.playing_idx.is_none() {
            return;
        }
        let pos = self.audio.position().as_secs_f32();
        if let Some(a) = self.ab_loop_a {
            if pos < a {
                self.ab_loop_a = Some(pos);
                self.ab_loop_b = Some(a);
            } else if pos > a + 0.2 {
                self.ab_loop_b = Some(pos);
            }
        } else {
            self.ab_loop_a = Some(0.0);
            if pos > 0.2 {
                self.ab_loop_b = Some(pos);
            }
        }
    }

    fn cycle_ab_loop(&mut self) {
        match (self.ab_loop_a, self.ab_loop_b) {
            (None, _) => self.set_ab_loop_a(),
            (Some(_), None) => self.set_ab_loop_b(),
            (Some(_), Some(_)) => {
                self.ab_loop_a = None;
                self.ab_loop_b = None;
            }
        }
    }

    fn cancel_sleep_timer(&mut self) {
        self.sleep_timer = None;
        self.apply_effective_volume();
    }

    fn save_resume_state(&mut self) {
        if !self.config.resume_on_startup {
            return;
        }
        if self.audio.is_live_stream() {
            self.config.last_radio_url = self.active_radio_url().map(ToString::to_string);
            self.config.last_track_path = None;
            self.config.last_track_pos_secs = 0.0;
        } else if let Some(idx) = self.playing_idx.or(self.inspected_idx) {
            if let Some(t) = self.tracks.get(idx) {
                self.config.last_track_path = Some(t.path.clone());
                self.config.last_track_pos_secs = if self.playing_idx == Some(idx)
                    && self.audio.state() != PlaybackState::Stopped
                {
                    self.audio.position().as_secs_f32()
                } else {
                    0.0
                };
                self.config.last_radio_url = None;
            }
        }
    }

    fn minimize_window(&mut self, ctx: &egui::Context) {
        if cfg!(target_os = "windows") && self.config.minimize_to_tray {
            self.hidden_to_tray = true;
            self.update_tray_tooltip();
            self.tray.set_visible(true);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    }

    fn restore_from_tray(&mut self, ctx: &egui::Context) {
        self.hidden_to_tray = false;
        self.tray.set_visible(false);
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn update_tray_tooltip(&mut self) {
        let is_rec = self.audio.is_recording();
        self.tray.set_recording(is_rec);
        let prefix = if is_rec { "● REC — " } else { "" };
        let tip = if let Some(info) = self.audio.live_info() {
            if let Some(np) = info.now_playing {
                format!("{prefix}NanoAmp — {} ({})", np, info.station_name)
            } else {
                format!("{prefix}NanoAmp — {}", info.station_name)
            }
        } else if let Some(t) = self.playing_idx.and_then(|i| self.tracks.get(i)) {
            format!("{prefix}NanoAmp — {}", t.display_label())
        } else {
            format!("{prefix}NanoAmp")
        };
        self.tray.set_tooltip(&tip);
    }

    fn selected_indices_in_order(&self) -> Vec<usize> {
        if self.selected_paths.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<usize> = self
            .filtered_indices
            .iter()
            .copied()
            .filter(|&i| {
                self.tracks
                    .get(i)
                    .map(|t| self.selected_paths.contains(&t.path))
                    .unwrap_or(false)
            })
            .collect();
        if out.is_empty() {
            out = self
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, t)| self.selected_paths.contains(&t.path))
                .map(|(i, _)| i)
                .collect();
        }
        out
    }

    fn clear_selection(&mut self) {
        self.selected_paths.clear();
        self.selection_loop_active = false;
    }

    fn queue_position(&self, path: &Path) -> Option<usize> {
        self.play_queue
            .iter()
            .position(|p| p == path)
            .map(|i| i + 1)
    }

    fn toggle_queue_for_paths(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let all_queued = paths.iter().all(|p| self.play_queue.iter().any(|q| q == p));
        if all_queued {
            self.play_queue.retain(|q| !paths.iter().any(|p| p == q));
        } else {
            for p in paths {
                if !self.play_queue.iter().any(|q| q == &p) {
                    self.play_queue.push_back(p);
                }
            }
        }
    }

    fn pop_next_queued_track(&mut self) -> Option<usize> {
        while let Some(path) = self.play_queue.pop_front() {
            if let Some(idx) = self.tracks.iter().position(|t| t.path == path) {
                return Some(idx);
            }
        }
        None
    }

    fn active_playback_pool(&self) -> Vec<usize> {
        if self.selection_loop_active {
            let sel = self.selected_indices_in_order();
            if !sel.is_empty() {
                return sel;
            }
        }
        if self.config.favorites_only || !self.filter_query.trim().is_empty() {
            self.filtered_indices.clone()
        } else if self.filtered_indices.is_empty() {
            (0..self.tracks.len()).collect::<Vec<_>>()
        } else {
            self.filtered_indices.clone()
        }
    }

    fn next_track(&mut self, ctx: &egui::Context, automatic: bool) {
        if self.tracks.is_empty() {
            return;
        }
        if automatic && self.config.repeat == RepeatMode::One {
            if let Some(cur) = self.playing_idx {
                self.play_track(cur, ctx);
                return;
            }
        }

        // Winamp-style playback queue (`Q`) takes priority over the normal playlist flow
        if let Some(queued_idx) = self.pop_next_queued_track() {
            self.play_track(queued_idx, ctx);
            return;
        }

        let pool = self.active_playback_pool();
        if pool.is_empty() {
            if self.config.favorites_only {
                let msg = self.tr().pl_no_favorites;
                self.set_toast(msg);
            }
            self.audio.stop();
            return;
        }

        if self.config.shuffle && pool.len() > 1 {
            self.shuffle_seed = self
                .shuffle_seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let pick = (self.shuffle_seed >> 33) as usize % pool.len();
            let mut next = pool[pick];
            if Some(next) == self.playing_idx {
                next = pool[(pick + 1) % pool.len()];
            }
            self.play_track(next, ctx);
            return;
        }

        let current_pos = self
            .playing_idx
            .and_then(|cur| pool.iter().position(|&i| i == cur));
        match current_pos {
            Some(pos) if pos + 1 < pool.len() => self.play_track(pool[pos + 1], ctx),
            Some(_) => {
                // Wrap smoothly in Selection Loop, Favorites-only, Repeat All, or manual Next!
                if !automatic
                    || self.config.repeat == RepeatMode::All
                    || self.config.favorites_only
                    || self.selection_loop_active
                {
                    self.play_track(pool[0], ctx);
                } else {
                    self.audio.stop();
                }
            }
            None => self.play_track(pool[0], ctx),
        }
    }

    fn prev_track(&mut self, ctx: &egui::Context) {
        if self.tracks.is_empty() {
            return;
        }
        if self.audio.state() == PlaybackState::Playing && self.audio.position().as_secs_f32() > 3.0
        {
            let _ = self.audio.seek(Duration::ZERO);
            return;
        }

        let pool = self.active_playback_pool();
        if pool.is_empty() {
            if self.config.favorites_only {
                let msg = self.tr().pl_no_favorites;
                self.set_toast(msg);
            }
            return;
        }
        let current_pos = self
            .playing_idx
            .and_then(|cur| pool.iter().position(|&i| i == cur));
        let prev = match current_pos {
            Some(0) | None => pool[pool.len() - 1],
            Some(pos) => pool[pos - 1],
        };
        self.play_track(prev, ctx);
    }

    fn effective_volume(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.config.volume
        }
    }

    fn apply_effective_volume(&self) {
        self.dsp.set_volume(self.effective_volume());
    }

    fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        self.apply_effective_volume();
        let msg = if self.muted {
            self.tr().toast_muted
        } else {
            self.tr().toast_unmuted
        };
        self.set_toast(msg);
    }

    fn pause_active_playback(&mut self) {
        if self.audio.is_live_stream() {
            if self.audio.is_recording() {
                // Keep LiveRadioFeed alive while ● REC is running; mute only speaker output
                self.audio.pause();
                let msg = self.tr().rec_pause_muted;
                self.set_toast(msg);
            } else {
                // Smart Pause: disconnect idle live radio stream (zero bandwidth / no cover updates)
                self.audio.stop();
            }
        } else {
            self.audio.pause();
        }
    }

    fn toggle_play_pause(&mut self, ctx: &egui::Context) {
        match self.audio.state() {
            PlaybackState::Playing => self.pause_active_playback(),
            PlaybackState::Paused => self.audio.resume(),
            PlaybackState::Stopped => {
                if self.playlist_mode == PlaylistViewMode::Radio {
                    if let Some(st) = self.active_online_radio.clone() {
                        self.sync_active_recorder_settings();
                        match self.audio.play_stream(&st) {
                            Ok(()) => {
                                self.set_toast(format!("{} {}", self.tr().radio_buffering, st.name));
                            }
                            Err(err) => self.set_toast(err),
                        }
                    } else if let Some(idx) = self
                        .playing_radio_idx
                        .filter(|i| {
                            !self.config.radio_favorites_only
                                || self.radio_filtered_indices.contains(i)
                        })
                    {
                        self.play_radio_station(idx);
                    } else if self.radio_source_tab == RadioSourceTab::Online
                        && !self.radio_online_results.is_empty()
                    {
                        let idx = self.radio_online_inspected_idx.unwrap_or(0);
                        self.play_online_radio_station(idx);
                    } else if let Some(idx) = self
                        .inspected_radio_idx
                        .filter(|i| {
                            !self.config.radio_favorites_only
                                || self.radio_filtered_indices.contains(i)
                        })
                    {
                        self.play_radio_station(idx);
                    } else if let Some(&first) = self.radio_filtered_indices.first() {
                        self.play_radio_station(first);
                    } else if self.config.radio_favorites_only {
                        let msg = self.tr().radio_no_favs;
                        self.set_toast(msg);
                    }
                } else if let Some(queued_idx) = self.pop_next_queued_track() {
                    self.play_track(queued_idx, ctx);
                } else if self.selection_loop_active {
                    let sel = self.selected_indices_in_order();
                    if let Some(&first) = sel.first() {
                        self.play_track(first, ctx);
                    }
                } else if self.config.favorites_only {
                    if let Some(idx) = self
                        .playing_idx
                        .or(self.inspected_idx)
                        .filter(|i| self.filtered_indices.contains(i))
                    {
                        self.play_track(idx, ctx);
                    } else if let Some(&first) = self.filtered_indices.first() {
                        self.play_track(first, ctx);
                    } else {
                        let msg = self.tr().pl_no_favorites;
                        self.set_toast(msg);
                    }
                } else if let Some(idx) = self.playing_idx.or(self.inspected_idx) {
                    self.play_track(idx, ctx);
                } else if let Some(&first) = self.filtered_indices.first() {
                    self.play_track(first, ctx);
                }
            }
        }
    }

    fn seek_relative(&mut self, delta_secs: f32) {
        let Some(track) = self.playing_idx.and_then(|i| self.tracks.get(i)) else {
            return;
        };
        let total = track.duration.as_secs_f32();
        if total <= 0.1 {
            return;
        }
        let target = (self.audio.position().as_secs_f32() + delta_secs).clamp(0.0, total - 0.1);
        if let Err(e) = self.audio.seek(Duration::from_secs_f32(target)) {
            self.set_toast(e);
        }
    }

    fn open_folder_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new();
        if let Some(dir) = &self.active_folder {
            dialog = dialog.set_directory(dir);
        }
        if let Some(folder) = dialog.pick_folder() {
            self.ingest_paths(vec![folder], true);
        }
    }

    fn add_files_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new().add_filter(
            "Audio & Playlists",
            &[
                "mp3", "flac", "wav", "ogg", "m4a", "aac", "opus", "m3u", "m3u8",
            ],
        );
        if let Some(dir) = &self.active_folder {
            dialog = dialog.set_directory(dir);
        }
        if let Some(files) = dialog.pick_files() {
            if !files.is_empty() {
                self.ingest_paths(files, false);
            }
        }
    }

    fn save_m3u8_dialog(&mut self) {
        let export_indices = if !self.selected_paths.is_empty() {
            self.selected_indices_in_order()
        } else {
            self.filtered_indices.clone()
        };
        if export_indices.is_empty() {
            return;
        }
        let mut dialog = rfd::FileDialog::new()
            .set_file_name("playlist.m3u8")
            .add_filter("M3U8 Playlist", &["m3u8", "m3u"]);
        if let Some(dir) = &self.active_folder {
            dialog = dialog.set_directory(dir);
        }
        if let Some(dest) = dialog.save_file() {
            let mut out = String::from("#EXTM3U\n");
            for &idx in &export_indices {
                if let Some(t) = self.tracks.get(idx) {
                    out.push_str(&format!(
                        "#EXTINF:{},{}\n{}\n",
                        t.duration.as_secs(),
                        t.display_label(),
                        t.path.display()
                    ));
                }
            }
            if std::fs::write(&dest, out).is_ok() {
                let msg = self.tr().toast_saved_m3u;
                self.set_toast(msg);
            }
        }
    }

    fn handle_drag_and_drop(&mut self, ctx: &egui::Context, pal: ThemePalette) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            let replace =
                dropped.len() == 1 && (dropped[0].is_dir() || is_m3u_file(&dropped[0]));
            self.ingest_paths(dropped, replace);
        }

        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if hovering {
            let screen = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                Order::Foreground,
                egui::Id::unique("drop_overlay"),
            ));
            painter.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(4, 18, 12, 200));
            painter.rect_stroke(
                screen.shrink(12.0),
                4.0,
                Stroke::new(2.0_f32, pal.lcd_green),
                egui::StrokeKind::Inside,
            );
            painter.text(
                screen.center(),
                egui::Align2::CENTER_CENTER,
                self.tr().drop_overlay,
                FontId::monospace(16.0),
                pal.lcd_green,
            );
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let mut play_pause = false;
        let mut prev = false;
        let mut next = false;
        let mut stop = false;
        let mut seek_delta = 0.0_f32;
        let mut vol_delta = 0.0_f32;
        let mut opacity_delta = 0.0_f32;
        let mut toggle_shuffle = false;
        let mut cycle_repeat = false;
        let mut toggle_eq = false;
        let mut toggle_pl = false;
        let mut toggle_ai = false;
        let mut toggle_ontop = false;
        let mut toggle_shade = false;
        let mut jump_to_file = false;
        let mut toggle_fav_key = false;
        let mut toggle_queue_key = false;
        let mut clear_queue_key = false;
        let mut clear_sel_key = false;
        let mut delete_tracks_key = false;
        let mut move_tracks_delta: isize = 0;
        let mut select_all_key = false;
        let mut open_tag_editor_key = false;
        let mut ab_set_a = false;
        let mut ab_set_b = false;
        let mut ab_clear = false;
        let mut toggle_sleep_key = false;
        let mut toggle_mute_key = false;
        let mut undo_key = false;
        let mut redo_key = false;

        ctx.input(|i| {
            if i.modifiers.command && !i.modifiers.alt && i.key_pressed(Key::Z) {
                if i.modifiers.shift {
                    redo_key = true;
                } else {
                    undo_key = true;
                }
            }
            if i.modifiers.command && !i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::Y)
            {
                redo_key = true;
            }
            if i.key_pressed(Key::Space) {
                play_pause = true;
            }
            if i.key_pressed(Key::Z) && !i.modifiers.any() {
                prev = true;
            }
            if i.key_pressed(Key::B) && !i.modifiers.any() {
                next = true;
            }
            if i.key_pressed(Key::V) && !i.modifiers.any() {
                stop = true;
            }
            if (i.key_pressed(Key::X) || i.key_pressed(Key::C)) && !i.modifiers.any() {
                play_pause = true;
            }
            if i.key_pressed(Key::ArrowRight) {
                seek_delta += 5.0;
            }
            if i.key_pressed(Key::ArrowLeft) {
                seek_delta -= 5.0;
            }
            if i.key_pressed(Key::ArrowUp) {
                if i.modifiers.alt {
                    opacity_delta += 0.05;
                } else if i.modifiers.ctrl {
                    move_tracks_delta -= 1;
                } else {
                    vol_delta += 0.05;
                }
            }
            if i.key_pressed(Key::ArrowDown) {
                if i.modifiers.alt {
                    opacity_delta -= 0.05;
                } else if i.modifiers.ctrl {
                    move_tracks_delta += 1;
                } else {
                    vol_delta -= 0.05;
                }
            }
            if i.key_pressed(Key::Delete) && !i.modifiers.any() {
                delete_tracks_key = true;
            }
            if i.key_pressed(Key::S) && !i.modifiers.any() {
                toggle_shuffle = true;
            }
            if i.key_pressed(Key::R) && !i.modifiers.any() {
                cycle_repeat = true;
            }
            if i.key_pressed(Key::J) && !i.modifiers.any() {
                jump_to_file = true;
            }
            if i.key_pressed(Key::F) && !i.modifiers.any() {
                toggle_fav_key = true;
            }
            if i.key_pressed(Key::M) && !i.modifiers.any() {
                toggle_mute_key = true;
            }
            if i.key_pressed(Key::Q) && !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command
            {
                if i.modifiers.shift {
                    clear_queue_key = true;
                } else {
                    toggle_queue_key = true;
                }
            }
            if i.key_pressed(Key::Escape) && !i.modifiers.any() {
                clear_sel_key = true;
            }
            if i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(Key::A) {
                select_all_key = true;
            } else if i.modifiers.ctrl && !i.modifiers.shift && i.key_pressed(Key::A) {
                toggle_ontop = true;
            }
            if i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(Key::T) {
                toggle_sleep_key = true;
            }
            if i.modifiers.ctrl && i.key_pressed(Key::W) {
                toggle_shade = true;
            }
            if i.modifiers.alt && i.key_pressed(Key::G) {
                toggle_eq = true;
            }
            if i.modifiers.alt && i.key_pressed(Key::E) {
                toggle_pl = true;
            }
            if i.modifiers.alt && i.key_pressed(Key::P) {
                toggle_ai = true;
            }
            if i.modifiers.alt && i.key_pressed(Key::Num3) {
                open_tag_editor_key = true;
            }
            if i.key_pressed(Key::OpenBracket) && !i.modifiers.ctrl && !i.modifiers.alt {
                ab_set_a = true;
            }
            if i.key_pressed(Key::CloseBracket) && !i.modifiers.ctrl && !i.modifiers.alt {
                ab_set_b = true;
            }
            if i.key_pressed(Key::Backslash) && !i.modifiers.ctrl && !i.modifiers.alt {
                ab_clear = true;
            }
        });

        if play_pause {
            self.toggle_play_pause(ctx);
        }
        if prev {
            if self.is_radio_active() {
                self.prev_radio_station();
            } else {
                self.prev_track(ctx);
            }
        }
        if next {
            if self.is_radio_active() {
                self.next_radio_station();
            } else {
                self.next_track(ctx, false);
            }
        }
        if stop {
            self.audio.stop();
        }
        if seek_delta != 0.0 {
            self.seek_relative(seek_delta);
        }
        if vol_delta != 0.0 {
            self.muted = false;
            self.config.volume = (self.config.volume + vol_delta).clamp(0.0, 1.0);
            self.apply_effective_volume();
            self.mark_config_dirty();
        }
        if toggle_mute_key {
            self.toggle_mute();
        }
        if opacity_delta != 0.0 {
            self.config.opacity = (self.config.opacity + opacity_delta).clamp(0.0, 1.0);
            self.pal().apply_to_ctx(ctx);
            self.mark_config_dirty();
        }
        if toggle_shuffle {
            self.config.shuffle = !self.config.shuffle;
            self.mark_config_dirty();
        }
        if cycle_repeat {
            self.config.repeat = match self.config.repeat {
                RepeatMode::Off => RepeatMode::All,
                RepeatMode::All => RepeatMode::One,
                RepeatMode::One => RepeatMode::Off,
            };
            self.mark_config_dirty();
        }
        if jump_to_file {
            if self.config.windowshade {
                self.config.windowshade = false;
            }
            self.config.show_playlist = true;
            self.focus_search_next = true;
            self.sync_window_height(ctx);
            self.mark_config_dirty();
        }
        if toggle_fav_key {
            if self.is_radio_active() {
                self.toggle_active_radio_favorite();
            } else if let Some(idx) = self.playing_idx.or(self.inspected_idx) {
                self.toggle_favorite(idx);
            }
        }
        if clear_queue_key && !self.play_queue.is_empty() {
            self.play_queue.clear();
            let msg = self.tr().queue_cleared;
            self.set_toast(msg);
        }
        if toggle_queue_key && self.playlist_mode == PlaylistViewMode::Files {
            if !self.selected_paths.is_empty() {
                let paths: Vec<PathBuf> = self
                    .selected_indices_in_order()
                    .into_iter()
                    .filter_map(|i| self.tracks.get(i).map(|t| t.path.clone()))
                    .collect();
                self.toggle_queue_for_paths(paths);
            } else if let Some(path) = self
                .inspected_idx
                .or(self.playing_idx)
                .and_then(|i| self.tracks.get(i))
                .map(|t| t.path.clone())
            {
                self.toggle_queue_for_paths(vec![path]);
            }
        }
        if clear_sel_key {
            if self.show_win_assoc_popup {
                self.show_win_assoc_popup = false;
                self.auto_fit_frames = 3;
            } else if self.show_sleep_popup {
                self.show_sleep_popup = false;
                self.auto_fit_frames = 3;
            } else if !self.selected_paths.is_empty() {
                self.clear_selection();
            }
        }
        if delete_tracks_key && self.playlist_mode == PlaylistViewMode::Files {
            self.remove_selected_or_inspected_tracks(ctx);
        }
        if move_tracks_delta != 0 && self.playlist_mode == PlaylistViewMode::Files {
            self.move_selected_tracks(move_tracks_delta);
        }
        if select_all_key && self.playlist_mode == PlaylistViewMode::Files {
            self.select_all_visible_tracks();
        }
        if open_tag_editor_key {
            self.open_inline_tag_editor(ctx);
        }
        if ab_set_a {
            self.set_ab_loop_a();
        }
        if ab_set_b {
            self.set_ab_loop_b();
        }
        if ab_clear {
            self.ab_loop_a = None;
            self.ab_loop_b = None;
        }
        if toggle_sleep_key {
            self.show_sleep_popup = !self.show_sleep_popup;
        }
        if undo_key {
            self.perform_undo(ctx);
        } else if redo_key {
            self.perform_redo(ctx);
        }
        if toggle_ontop {
            self.config.always_on_top = !self.config.always_on_top;
            self.apply_always_on_top(ctx);
            self.mark_config_dirty();
        }
        if toggle_shade {
            self.toggle_windowshade(ctx);
        }
        if toggle_eq {
            self.config.show_eq = !self.config.show_eq;
            if self.playing_idx.is_some() {
                self.scroll_to_playing = true;
            }
            self.sync_window_height(ctx);
            self.mark_config_dirty();
        }
        if toggle_pl {
            self.config.show_playlist = !self.config.show_playlist;
            if self.config.show_playlist && self.playing_idx.is_some() {
                self.scroll_to_playing = true;
            }
            self.sync_window_height(ctx);
            self.mark_config_dirty();
        }
        if toggle_ai {
            self.config.show_prompt = !self.config.show_prompt;
            if self.playing_idx.is_some() {
                self.scroll_to_playing = true;
            }
            self.sync_window_height(ctx);
            self.mark_config_dirty();
        }
    }

    /// Classic Winamp Windowshade single-row compact bar (draggable borderless)!
    fn request_instant_close(&mut self, ctx: &egui::Context) {
        self.save_resume_state();
        self.single_instance.shutdown();
        self.hotkeys.shutdown();
        self.tray.shutdown();
        self.audio.stop();
        self.config.save();
        self.config_dirty = false;
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        ctx.send_viewport_cmd(ViewportCommand::Close);
        ctx.request_repaint();
    }

    fn draw_windowshade_bar(&mut self, ui: &mut Ui, ctx: &egui::Context, pal: ThemePalette) {
        let s = self.tr();
        let active_track = self
            .playing_idx
            .or(self.inspected_idx)
            .and_then(|i| self.tracks.get(i))
            .cloned();
        let pos = self.audio.position();
        let duration = active_track
            .as_ref()
            .map(|t| t.duration)
            .unwrap_or(Duration::ZERO);
        let state = self.audio.state();

        winamp_module_frame(ui, pal, |ui| {
            ui.horizontal(|ui| {
                let drag_resp = ui.add(
                    egui::Label::new(
                        RichText::new("NANOAMP")
                            .font(FontId::monospace(10.5))
                            .color(pal.title_text)
                            .strong(),
                    )
                    .sense(Sense::click_and_drag()),
                );
                if drag_resp.drag_started() {
                    self.dragger.begin(ctx);
                }
                if drag_resp.double_clicked() {
                    self.toggle_windowshade(ctx);
                }

                let time_str = format_duration(pos);
                Frame::new()
                    .fill(pal.lcd_bg)
                    .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
                    .inner_margin(Margin::symmetric(5, 2))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(time_str)
                                .font(FontId::monospace(11.5))
                                .color(pal.lcd_green)
                                .strong(),
                        );
                    });

                if bevel_button(ui, "|◀", 26.0, false, pal)
                    .on_hover_text(s.tip_prev)
                    .clicked()
                {
                    if self.is_radio_active() {
                        self.prev_radio_station();
                    } else {
                        self.prev_track(ctx);
                    }
                }
                if bevel_button(ui, "▶", 26.0, state == PlaybackState::Playing, pal)
                    .on_hover_text(s.tip_play)
                    .clicked()
                {
                    if state == PlaybackState::Paused {
                        self.audio.resume();
                    } else if state == PlaybackState::Stopped {
                        self.toggle_play_pause(ctx);
                    }
                }
                if bevel_button(ui, "||", 26.0, state == PlaybackState::Paused, pal)
                    .on_hover_text(s.tip_pause)
                    .clicked()
                {
                    self.toggle_play_pause(ctx);
                }
                if bevel_button(ui, "■", 26.0, false, pal)
                    .on_hover_text(s.tip_stop)
                    .clicked()
                {
                    self.audio.stop();
                }
                if bevel_button(ui, "▶|", 26.0, false, pal)
                    .on_hover_text(s.tip_next)
                    .clicked()
                {
                    if self.is_radio_active() {
                        self.next_radio_station();
                    } else {
                        self.next_track(ctx, false);
                    }
                }

                let right_ctrl_reserve = if cfg!(target_os = "windows") {
                    182.0
                } else {
                    134.0
                };
                let title_w = (ui.available_width() - right_ctrl_reserve).max(60.0);
                let live_info = self.audio.live_info();
                let title_txt = if let Some(info) = &live_info {
                    if info.buffering {
                        format!("{} {}", s.radio_buffering, info.station_name)
                    } else if let Some(np) = &info.now_playing {
                        format!("LIVE: {} — {}", info.station_name, np)
                    } else {
                        format!("LIVE: {}", info.station_name)
                    }
                } else {
                    active_track
                        .as_ref()
                        .map(|t| t.display_label())
                        .unwrap_or_else(|| "NanoAmp".to_string())
                };
                let mq = draw_marquee_lcd(ui, &title_txt, self.marquee_offset, title_w, pal);
                if mq.drag_started() {
                    self.dragger.begin(ctx);
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if window_ctrl_button(ui, "×", true, pal).clicked() {
                        self.request_instant_close(ctx);
                    }
                    if window_ctrl_button(ui, "_", false, pal).clicked() {
                        self.minimize_window(ctx);
                    }
                    if cfg!(target_os = "windows")
                        && led_toggle_pill(ui, "T", self.config.minimize_to_tray, pal.lcd_green, pal)
                            .on_hover_text(s.tray_toggle_tip)
                            .clicked()
                    {
                        self.config.minimize_to_tray = !self.config.minimize_to_tray;
                        self.mark_config_dirty();
                    }
                    if led_toggle_pill(ui, "W", self.config.windowshade, pal.lcd_cyan, pal)
                        .on_hover_text(s.tip_shade)
                        .clicked()
                    {
                        self.toggle_windowshade(ctx);
                    }
                    if led_toggle_pill(ui, "A", self.config.always_on_top, pal.lcd_amber, pal)
                        .on_hover_text(s.tip_ontop)
                        .clicked()
                    {
                        self.config.always_on_top = !self.config.always_on_top;
                        self.apply_always_on_top(ctx);
                        self.mark_config_dirty();
                    }
                    if cfg!(target_os = "windows") {
                        if bevel_button(ui, "↓", 20.0, false, pal)
                            .on_hover_text(s.dock_bottom_tip)
                            .clicked()
                        {
                            self.dragger.dock_vertical(false);
                        }
                        if bevel_button(ui, "↑", 20.0, false, pal)
                            .on_hover_text(s.dock_top_tip)
                            .clicked()
                        {
                            self.dragger.dock_vertical(true);
                        }
                    }
                });
            });

            ui.add_space(4.0);
            let total_secs = duration.as_secs_f32().max(0.0);
            let cur_secs = self
                .seeking_preview
                .unwrap_or_else(|| pos.as_secs_f32().min(total_secs));
            if let Some((preview_secs, committed)) =
                winamp_seek_bar(ui, cur_secs, total_secs, (self.ab_loop_a, self.ab_loop_b), pal)
            {
                if committed {
                    self.seeking_preview = None;
                    let _ = self.audio.seek(Duration::from_secs_f32(preview_secs));
                } else {
                    self.seeking_preview = Some(preview_secs);
                }
            }
        });
    }

    fn draw_main_deck(&mut self, ui: &mut Ui, ctx: &egui::Context, pal: ThemePalette) {
        let s = self.tr();
        let mut toggle_shade_req = false;
        let mut switched_theme: Option<Theme> = None;
        let mut opacity_changed = false;

        winamp_module_frame(ui, pal, |ui| {
            // 1. Borderless Winamp Titlebar (drag to move, double-click = Windowshade)
            let deck_title = match self.config.theme {
                Theme::NanoAmp => "NANOAMP",
                Theme::NanoAmpClassic => "WINAMP // NANOAMP",
            };
            let bar_resp = draw_winamp_titlebar(ui, deck_title, true, pal, |ui| {
                if window_ctrl_button(ui, "×", true, pal).clicked() {
                    self.request_instant_close(ctx);
                }
                if window_ctrl_button(ui, "_", false, pal).clicked() {
                    self.minimize_window(ctx);
                }
                if cfg!(target_os = "windows")
                    && led_toggle_pill(ui, "T", self.config.minimize_to_tray, pal.lcd_green, pal)
                        .on_hover_text(s.tray_toggle_tip)
                        .clicked()
                {
                    self.config.minimize_to_tray = !self.config.minimize_to_tray;
                    self.mark_config_dirty();
                }
                if cfg!(target_os = "windows")
                    && led_toggle_pill(
                        ui,
                        "K",
                        self.config.global_hotkeys_enabled,
                        pal.lcd_cyan,
                        pal,
                    )
                    .on_hover_text(s.hotkeys_toggle_tip)
                    .clicked()
                {
                    self.config.global_hotkeys_enabled = !self.config.global_hotkeys_enabled;
                    self.hotkeys.set_enabled(self.config.global_hotkeys_enabled);
                    self.mark_config_dirty();
                }
                if cfg!(target_os = "windows") {
                    let reg_ok = self.win_assoc_status == RegistrationStatus::RegisteredCurrentExe;
                    let reg_moved =
                        self.win_assoc_status == RegistrationStatus::RegisteredOtherPath;
                    let reg_col = if reg_moved {
                        pal.lcd_amber
                    } else {
                        pal.lcd_green
                    };
                    if led_toggle_pill(
                        ui,
                        "DEF",
                        reg_ok || reg_moved || self.show_win_assoc_popup,
                        reg_col,
                        pal,
                    )
                    .on_hover_text(s.win_assoc_tip)
                    .clicked()
                    {
                        self.show_win_assoc_popup = !self.show_win_assoc_popup;
                        if self.show_win_assoc_popup {
                            self.win_assoc_status = registration_status();
                        }
                        self.auto_fit_frames = 3;
                    }
                }

                // Compact 10-language selector
                egui::ComboBox::from_id_salt("lang_selector")
                    .selected_text(
                        RichText::new(self.config.language.code())
                            .font(FontId::monospace(9.5))
                            .color(pal.title_text),
                    )
                    .width(38.0)
                    .show_ui(ui, |ui| {
                        for &lang in Language::ALL {
                            if ui
                                .selectable_label(
                                    self.config.language == lang,
                                    format!("{} — {}", lang.code(), lang.native_name()),
                                )
                                .clicked()
                            {
                                self.config.language = lang;
                                self.tray.set_labels(tray_labels_for(strings(lang)));
                                self.mark_config_dirty();
                            }
                        }
                    });

                // Compact Theme selector (NanoAmp vs NanoAmp Classic Winamp)
                egui::ComboBox::from_id_salt("theme_selector")
                    .selected_text(
                        RichText::new(self.config.theme.short_label())
                            .font(FontId::monospace(9.5))
                            .color(pal.lcd_amber),
                    )
                    .width(62.0)
                    .show_ui(ui, |ui| {
                        for &t in Theme::ALL {
                            if ui
                                .selectable_label(self.config.theme == t, t.display_name())
                                .clicked()
                            {
                                switched_theme = Some(t);
                            }
                        }
                    });

                // UI scale selector
                egui::ComboBox::from_id_salt("scale_selector")
                    .selected_text(
                        RichText::new(ui_scale::label(self.config.ui_scale))
                            .font(FontId::monospace(9.5))
                            .color(pal.title_text),
                    )
                    .width(44.0)
                    .show_ui(ui, |ui| {
                        for scale in ui_scale::PRESETS {
                            if ui
                                .selectable_label(
                                    self.config.ui_scale == scale,
                                    ui_scale::label(scale),
                                )
                                .clicked()
                            {
                                self.set_ui_scale(ctx, scale);
                            }
                        }
                    })
                    .response
                    .on_hover_text(s.tip_scale);

                if led_toggle_pill(ui, "W", self.config.windowshade, pal.lcd_cyan, pal)
                    .on_hover_text(s.tip_shade)
                    .clicked()
                {
                    toggle_shade_req = true;
                }
                if led_toggle_pill(ui, "A", self.config.always_on_top, pal.lcd_amber, pal)
                    .on_hover_text(s.tip_ontop)
                    .clicked()
                {
                    self.config.always_on_top = !self.config.always_on_top;
                    self.apply_always_on_top(ctx);
                    self.mark_config_dirty();
                }
                if led_toggle_pill(
                    ui,
                    "RAD",
                    self.playlist_mode == PlaylistViewMode::Radio && self.config.show_playlist,
                    pal.lcd_cyan,
                    pal,
                )
                .on_hover_text(s.radio_title)
                .clicked()
                {
                    if self.playlist_mode == PlaylistViewMode::Radio && self.config.show_playlist {
                        self.playlist_mode = PlaylistViewMode::Files;
                    } else {
                        self.playlist_mode = PlaylistViewMode::Radio;
                        if !self.config.show_playlist {
                            self.config.show_playlist = true;
                            self.sync_window_height(ctx);
                            self.mark_config_dirty();
                        }
                        if self.playing_radio_idx.is_some() {
                            self.scroll_to_playing_radio = true;
                        }
                    }
                }
                if led_toggle_pill(ui, "PL", self.config.show_playlist, pal.lcd_green, pal)
                    .on_hover_text(s.tip_pl)
                    .clicked()
                {
                    self.config.show_playlist = !self.config.show_playlist;
                    if self.config.show_playlist && self.playing_idx.is_some() {
                        self.scroll_to_playing = true;
                    }
                    self.sync_window_height(ctx);
                    self.mark_config_dirty();
                }
                if led_toggle_pill(ui, "AI", self.config.show_prompt, pal.lcd_amber, pal)
                    .on_hover_text(s.tip_ai)
                    .clicked()
                {
                    self.config.show_prompt = !self.config.show_prompt;
                    if self.playing_idx.is_some() {
                        self.scroll_to_playing = true;
                    }
                    self.sync_window_height(ctx);
                    self.mark_config_dirty();
                }
                if led_toggle_pill(ui, "EQ", self.config.show_eq, pal.lcd_green, pal)
                    .on_hover_text(s.tip_eq)
                    .clicked()
                {
                    self.config.show_eq = !self.config.show_eq;
                    if self.playing_idx.is_some() {
                        self.scroll_to_playing = true;
                    }
                    self.sync_window_height(ctx);
                    self.mark_config_dirty();
                }
            });

            if let Some(new_theme) = switched_theme {
                self.config.theme = new_theme;
                opacity_changed = true;
            }
            if opacity_changed {
                self.pal().apply_to_ctx(ctx);
                self.mark_config_dirty();
            }
            if bar_resp.drag_started() {
                self.dragger.begin(ctx);
            }
            if bar_resp.double_clicked() {
                toggle_shade_req = true;
            }
            if toggle_shade_req {
                self.toggle_windowshade(ctx);
                return;
            }

            ui.add_space(6.0);

            let is_live_stream = self.audio.is_live_stream();
            let live_info = self.audio.live_info();
            let active_track = if is_live_stream {
                None
            } else {
                self.playing_idx
                    .or(self.inspected_idx)
                    .and_then(|i| self.tracks.get(i))
                    .cloned()
            };
            let pos = self.audio.position();
            let duration = active_track
                .as_ref()
                .map(|t| t.duration)
                .unwrap_or(Duration::ZERO);
            let state = self.audio.state();

            // 2. Compact Halved LCD Display (Digital Timer on top, Visualizer below) + Marquee + Cover Art
            ui.horizontal(|ui| {
                lcd_box(ui, Vec2::new(112.0, 84.0), pal, |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(3.0, 2.0);
                        if self.config.show_lcd_time {
                            let shown_secs = if let Some(preview) = self.seeking_preview {
                                Duration::from_secs_f32(preview)
                            } else {
                                pos
                            };
                            let time_str =
                                if self.config.show_remaining_time && duration > shown_secs {
                                    format!("-{}", format_duration(duration - shown_secs))
                                } else {
                                    format_duration(shown_secs)
                                };
                            ui.allocate_ui_with_layout(
                                Vec2::new(102.0, 20.0),
                                egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                                |ui| {
                                    let clock_resp = ui.add(
                                        egui::Label::new(
                                            RichText::new(time_str)
                                                .font(FontId::new(16.0, FontFamily::Monospace))
                                                .color(pal.lcd_green)
                                                .strong(),
                                        )
                                        .sense(Sense::click()),
                                    );
                                    if clock_resp.on_hover_text(s.tip_clock).clicked() {
                                        self.config.show_remaining_time =
                                            !self.config.show_remaining_time;
                                        self.mark_config_dirty();
                                    }
                                },
                            );
                        }

                        // Single-click cycles Spectrum/Oscilloscope/Off (debounced so double-click cleanly toggles timer)
                        let vis_h = if self.config.show_lcd_time { 50.0 } else { 74.0 };
                        let vis_resp = self.draw_visualizer(ui, Vec2::new(102.0, vis_h), s, pal);
                        let vis_resp = vis_resp.on_hover_text(s.tip_visualizer);
                        if vis_resp.double_clicked() {
                            self.vis_pending_click = None;
                            self.config.show_lcd_time = !self.config.show_lcd_time;
                            self.mark_config_dirty();
                        } else if vis_resp.clicked() {
                            self.vis_pending_click = Some(Instant::now());
                        } else if vis_resp.secondary_clicked() {
                            self.vis_pending_click = None;
                            self.cycle_visualizer_mode();
                        }
                    });
                });

                ui.add_space(4.0);

                let middle_w = (ui.available_width() - 94.0).max(200.0);
                ui.vertical(|ui| {
                    ui.set_width(middle_w);

                    let marquee_text = if let Some(info) = &live_info {
                        if info.buffering {
                            format!("{}   ***   {}", s.radio_buffering, info.station_name)
                        } else {
                            let mut parts = vec![info.station_name.clone()];
                            if let Some(np) = &info.now_playing {
                                parts.insert(0, np.clone());
                            }
                            if let Some(g) = &info.genre {
                                parts.push(g.clone());
                            }
                            parts.push("LIVE RADIO".to_string());
                            parts.join("   ***   ")
                        }
                    } else if let Some(t) = &active_track {
                        let mut parts = vec![format!(
                            "{} [{}]",
                            t.display_label(),
                            format_duration(t.duration)
                        )];
                        if let Some(provider) = &t.ai_provider {
                            if let Some(model) = &t.ai_model {
                                parts.push(format!("{provider} • {model}"));
                            } else {
                                parts.push(provider.clone());
                            }
                        }
                        if let Some(style) = &t.style_preview {
                            parts.push(style.clone());
                        }
                        parts.join("   ***   ")
                    } else if self.scanning {
                        format!(
                            "{} ({} {})",
                            s.scanning_prefix, self.scan_count, s.tracks_word
                        )
                    } else {
                        s.empty_marquee.to_string()
                    };
                    if draw_marquee_lcd(ui, &marquee_text, self.marquee_offset, middle_w, pal)
                        .clicked()
                    {
                        if is_live_stream {
                            self.playlist_mode = PlaylistViewMode::Radio;
                            self.scroll_to_playing_radio = true;
                        } else if let Some(idx) = self.playing_idx {
                            self.inspect_track(idx, ctx);
                            self.scroll_to_playing = true;
                        }
                    }

                    ui.add_space(4.0);

                    ui.horizontal(|ui| {
                        if let Some(info) = &live_info {
                            let kbps = info.bitrate_kbps;
                            let khz = info.sample_rate_hz / 1000;
                            let ch_lbl = if info.channels == 1 { "MONO" } else { "STEREO" };
                            lcd_badge(ui, &format!("{kbps:>3}"), "kbps", pal.lcd_green, pal);
                            lcd_badge(ui, &format!("{khz:>2}"), "kHz", pal.lcd_green, pal);
                            lcd_pill(ui, ch_lbl, pal.lcd_green, pal);
                            let live_col = if info.buffering {
                                pal.lcd_amber
                            } else {
                                pal.lcd_red
                            };
                            lcd_pill(
                                ui,
                                if info.buffering { "BUFF" } else { "LIVE" },
                                live_col,
                                pal,
                            );
                            if !info.codec_badge.is_empty() && info.codec_badge != "LIVE" {
                                lcd_pill(ui, &info.codec_badge, pal.lcd_cyan, pal);
                            }
                        } else {
                            let kbps = active_track.as_ref().map(|t| t.bitrate_kbps).unwrap_or(0);
                            let khz = active_track
                                .as_ref()
                                .map(|t| t.sample_rate_hz / 1000)
                                .unwrap_or(0);
                            let ch_lbl =
                                match active_track.as_ref().map(|t| t.channels).unwrap_or(2) {
                                    1 => "MONO",
                                    _ => "STEREO",
                                };
                            lcd_badge(ui, &format!("{kbps:>3}"), "kbps", pal.lcd_green, pal);
                            lcd_badge(ui, &format!("{khz:>2}"), "kHz", pal.lcd_green, pal);
                            lcd_pill(ui, ch_lbl, pal.lcd_green, pal);

                            if let Some(t) = &active_track {
                                lcd_pill(ui, &t.format_badge, pal.lcd_cyan, pal);
                                if let Some(provider) = &t.ai_provider {
                                    let short = if provider.to_ascii_lowercase().contains("suno") {
                                        "SUNO"
                                    } else {
                                        provider.as_str()
                                    };
                                    lcd_pill(ui, short, pal.lcd_amber, pal);
                                }
                            }
                        }

                        // Right-aligned compact DSP/Timer pills: ZZZ (Sleep), RG (ReplayGain), Speed, A-B Loop
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;

                            let (zzz_lbl, zzz_active) = match self.sleep_timer {
                                Some((SleepTimerMode::AfterMinutes(deadline), _)) => {
                                    let rem = deadline
                                        .saturating_duration_since(Instant::now())
                                        .as_secs();
                                    (format!("ZZZ {:02}:{:02}", rem / 60, rem % 60), true)
                                }
                                Some((SleepTimerMode::EndOfTrack, _)) => {
                                    ("ZZZ END".to_string(), true)
                                }
                                None => ("ZZZ".to_string(), false),
                            };
                            if led_toggle_pill(ui, &zzz_lbl, zzz_active, pal.lcd_amber, pal)
                                .on_hover_text(s.sleep_tip)
                                .clicked()
                            {
                                self.show_sleep_popup = !self.show_sleep_popup;
                                self.auto_fit_frames = 2;
                            }

                            if !is_live_stream {
                                let rg_tip = match active_track
                                    .as_ref()
                                    .and_then(|t| t.replay_gain_db)
                                {
                                    Some(db) => format!("{} ({db:+.1} dB)", s.rg_tip),
                                    None => s.rg_tip.to_string(),
                                };
                                if led_toggle_pill(
                                    ui,
                                    "RG",
                                    self.config.replay_gain_enabled,
                                    pal.lcd_green,
                                    pal,
                                )
                                .on_hover_text(rg_tip)
                                .clicked()
                                {
                                    self.config.replay_gain_enabled =
                                        !self.config.replay_gain_enabled;
                                    self.dsp
                                        .set_replay_gain_enabled(self.config.replay_gain_enabled);
                                    self.mark_config_dirty();
                                }

                                let speed_lbl = format!("{:.2}x", self.config.playback_speed)
                                    .replace(".00x", ".0x")
                                    .replace("50x", "5x");
                                let speed_active = (self.config.playback_speed - 1.0).abs() > 0.01;
                                let speed_resp = led_toggle_pill(
                                    ui,
                                    &speed_lbl,
                                    speed_active,
                                    pal.lcd_cyan,
                                    pal,
                                )
                                .on_hover_text(s.speed_tip);
                                if speed_resp.double_clicked() {
                                    self.config.playback_speed = 1.0;
                                    self.dsp.set_speed(1.0);
                                    self.mark_config_dirty();
                                } else if speed_resp.clicked() {
                                    const SPEEDS: &[f32] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
                                    let cur_idx = SPEEDS
                                        .iter()
                                        .position(|&sp| (sp - self.config.playback_speed).abs() < 0.02)
                                        .unwrap_or(2);
                                    let next_sp = SPEEDS[(cur_idx + 1) % SPEEDS.len()];
                                    self.config.playback_speed = next_sp;
                                    self.dsp.set_speed(next_sp);
                                    self.mark_config_dirty();
                                }

                                let (ab_lbl, ab_on, ab_col) = match (self.ab_loop_a, self.ab_loop_b)
                                {
                                    (Some(_), Some(_)) => ("A-B", true, pal.lcd_amber),
                                    (Some(_), None) => ("A-.", true, pal.lcd_cyan),
                                    _ => ("A-B", false, pal.lcd_cyan),
                                };
                                if led_toggle_pill(ui, ab_lbl, ab_on, ab_col, pal)
                                    .on_hover_text(s.ab_tip)
                                    .clicked()
                                {
                                    self.cycle_ab_loop();
                                }
                            }
                        });
                    });

                    ui.add_space(5.0);

                    ui.horizontal(|ui| {
                        let mute_lbl = if self.muted { "MUTE" } else { "VOL" };
                        if led_toggle_pill(ui, mute_lbl, self.muted, pal.lcd_red, pal)
                            .on_hover_text(s.tip_mute)
                            .clicked()
                        {
                            self.toggle_mute();
                        }
                        let vol_w = (middle_w * 0.30).max(76.0);
                        if winamp_volume_bar(ui, &mut self.config.volume, vol_w, pal) {
                            self.muted = false;
                            self.apply_effective_volume();
                            self.mark_config_dirty();
                        }
                        let vol_pct_txt = if self.muted {
                            "  0%".to_string()
                        } else {
                            format!("{:>3}%", (self.config.volume * 100.0).round() as i32)
                        };
                        ui.label(
                            RichText::new(vol_pct_txt)
                                .font(FontId::monospace(10.0))
                                .color(if self.muted { pal.lcd_red } else { pal.lcd_green }),
                        );

                        ui.add_space(6.0);

                        ui.label(
                            RichText::new("BAL")
                                .font(FontId::monospace(10.0))
                                .color(pal.text_muted),
                        );
                        let bal_w = (middle_w * 0.16).max(50.0);
                        if winamp_balance_bar(ui, &mut self.config.balance, bal_w, s, pal) {
                            self.dsp.set_balance(self.config.balance);
                            self.mark_config_dirty();
                        }

                        ui.add_space(6.0);

                        ui.label(
                            RichText::new("α")
                                .font(FontId::monospace(11.0))
                                .color(pal.lcd_cyan),
                        );
                        let op_w = (middle_w * 0.16).max(52.0);
                        if winamp_opacity_bar(ui, &mut self.config.opacity, op_w, pal) {
                            self.pal().apply_to_ctx(ctx);
                            self.mark_config_dirty();
                        }
                        ui.label(
                            RichText::new(format!(
                                "{:>3}%",
                                (self.config.opacity * 100.0).round() as i32
                            ))
                            .font(FontId::monospace(10.0))
                            .color(pal.lcd_cyan),
                        );
                    });
                });

                ui.add_space(4.0);

                let _ = lcd_box(ui, Vec2::new(84.0, 84.0), pal, |ui| {
                    if is_live_stream {
                        if let Some(tex) = &self.radio_cover_texture {
                            let img = egui::Image::new(tex)
                                .fit_to_exact_size(Vec2::new(78.0, 78.0))
                                .sense(Sense::click());
                            let resp = ui.add(img).on_hover_text(s.tip_cover);
                            let r = resp.rect;
                            let badge = Rect::from_min_max(
                                Pos2::new(r.right() - 32.0, r.bottom() - 13.0),
                                Pos2::new(r.right() - 1.0, r.bottom() - 1.0),
                            );
                            let p = ui.painter();
                            p.rect_filled(badge, 1.5, Color32::from_rgba_unmultiplied(8, 12, 16, 215));
                            p.text(
                                badge.center(),
                                egui::Align2::CENTER_CENTER,
                                "LIVE",
                                FontId::monospace(8.5),
                                pal.lcd_red,
                            );
                            if resp.clicked() {
                                self.config.show_prompt = !self.config.show_prompt;
                                self.sync_window_height(ctx);
                                self.mark_config_dirty();
                            }
                        } else {
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(78.0, 78.0), Sense::click());
                            let p = ui.painter();
                            let c = rect.center() + Vec2::new(0.0, -4.0);
                            let wave_col = if self.audio.is_buffering() {
                                pal.lcd_amber
                            } else {
                                pal.lcd_cyan
                            };
                            p.circle_stroke(c, 25.0, Stroke::new(1.3_f32, wave_col.gamma_multiply(0.45)));
                            p.circle_stroke(c, 16.0, Stroke::new(1.5_f32, wave_col.gamma_multiply(0.75)));
                            p.circle_filled(c, 5.5, pal.lcd_red);
                            p.text(
                                Pos2::new(rect.center().x, rect.bottom() - 10.0),
                                egui::Align2::CENTER_CENTER,
                                "ON AIR",
                                FontId::monospace(9.5),
                                pal.lcd_amber,
                            );
                            if resp.on_hover_text(s.tip_cover).clicked() {
                                self.config.show_prompt = !self.config.show_prompt;
                                self.sync_window_height(ctx);
                                self.mark_config_dirty();
                            }
                        }
                    } else if let Some(tex) = &self.cover_texture {
                        let img = egui::Image::new(tex)
                            .fit_to_exact_size(Vec2::new(78.0, 78.0))
                            .sense(Sense::click());
                        if ui.add(img).on_hover_text(s.tip_cover).clicked() {
                            self.config.show_prompt = !self.config.show_prompt;
                            self.sync_window_height(ctx);
                            self.mark_config_dirty();
                        }
                    } else {
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(78.0, 78.0), Sense::click());
                        let p = ui.painter();
                        p.circle_stroke(
                            rect.center(),
                            26.0,
                            Stroke::new(1.5_f32, pal.lcd_green_dim),
                        );
                        p.circle_stroke(
                            rect.center(),
                            17.0,
                            Stroke::new(1.0_f32, Color32::from_rgb(16, 52, 34)),
                        );
                        p.circle_filled(rect.center(), 7.0, Color32::from_rgb(20, 70, 42));
                        p.text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "♪",
                            FontId::proportional(14.0),
                            pal.lcd_green,
                        );
                        if resp.on_hover_text(s.tip_cover).clicked() {
                            self.config.show_prompt = !self.config.show_prompt;
                            self.sync_window_height(ctx);
                            self.mark_config_dirty();
                        }
                    }
                });
            });

            ui.add_space(6.0);

            // 3. Full-width Seek Bar (or Live Stream indicator)
            if is_live_stream {
                draw_live_stream_bar(ui, self.audio.is_buffering(), self.marquee_offset, pal);
            } else {
                let total_secs = duration.as_secs_f32().max(0.0);
                let cur_secs = self
                    .seeking_preview
                    .unwrap_or_else(|| pos.as_secs_f32().min(total_secs));
                if let Some((preview_secs, committed)) = winamp_seek_bar(
                    ui,
                    cur_secs,
                    total_secs,
                    (self.ab_loop_a, self.ab_loop_b),
                    pal,
                ) {
                    if committed {
                        self.seeking_preview = None;
                        if let Err(e) = self.audio.seek(Duration::from_secs_f32(preview_secs)) {
                            self.set_toast(e);
                        }
                    } else {
                        self.seeking_preview = Some(preview_secs);
                    }
                }
            }

            ui.add_space(6.0);

            // 4. Transport Buttons & Shuffle/Repeat
            ui.horizontal(|ui| {
                if bevel_button(ui, "|◀", 34.0, false, pal)
                    .on_hover_text(s.tip_prev)
                    .clicked()
                {
                    if self.is_radio_active() {
                        self.prev_radio_station();
                    } else {
                        self.prev_track(ctx);
                    }
                }
                if bevel_button(ui, "▶", 36.0, state == PlaybackState::Playing, pal)
                    .on_hover_text(s.tip_play)
                    .clicked()
                {
                    match state {
                        PlaybackState::Paused => {
                            if !is_live_stream
                                && self.config.favorites_only
                                && !self
                                    .playing_idx
                                    .map(|i| self.filtered_indices.contains(&i))
                                    .unwrap_or(false)
                            {
                                if let Some(&first) = self.filtered_indices.first() {
                                    self.play_track(first, ctx);
                                }
                            } else {
                                self.audio.resume();
                            }
                        }
                        PlaybackState::Playing => {
                            if is_live_stream {
                                if let Some(ridx) = self.playing_radio_idx {
                                    self.play_radio_station(ridx);
                                } else if let Some(st) = self.active_online_radio.clone() {
                                    let _ = self.audio.play_stream(&st);
                                }
                            } else {
                                let _ = self.audio.seek(Duration::ZERO);
                            }
                        }
                        PlaybackState::Stopped => {
                            self.toggle_play_pause(ctx);
                        }
                    }
                }
                if bevel_button(ui, "||", 34.0, state == PlaybackState::Paused, pal)
                    .on_hover_text(s.tip_pause)
                    .clicked()
                {
                    if state == PlaybackState::Playing {
                        self.pause_active_playback();
                    } else if state == PlaybackState::Paused {
                        self.audio.resume();
                    }
                }
                if bevel_button(ui, "■", 34.0, false, pal)
                    .on_hover_text(s.tip_stop)
                    .clicked()
                {
                    self.audio.stop();
                }
                if bevel_button(ui, "▶|", 34.0, false, pal)
                    .on_hover_text(s.tip_next)
                    .clicked()
                {
                    if self.is_radio_active() {
                        self.next_radio_station();
                    } else {
                        self.next_track(ctx, false);
                    }
                }

                ui.add_space(6.0);

                if bevel_button(ui, s.btn_folder, 80.0, false, pal)
                    .on_hover_text(s.tip_open_folder)
                    .clicked()
                {
                    self.open_folder_dialog();
                }

                ui.add_space(4.0);

                // Audio Output Device selector
                let mut selected_new_dev: Option<Option<String>> = None;
                let mut refresh_devs = false;
                let dev_label = match &self.config.output_device {
                    Some(name) => truncate_label(name, 16),
                    None => "Default".to_string(),
                };
                egui::ComboBox::from_id_salt("audio_output_device")
                    .selected_text(
                        RichText::new(format!("OUT: {dev_label}"))
                            .font(FontId::monospace(9.5))
                            .color(pal.lcd_cyan),
                    )
                    .width(142.0)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(self.config.output_device.is_none(), "System Default")
                            .clicked()
                        {
                            selected_new_dev = Some(None);
                        }
                        ui.separator();
                        for dev in &self.output_devices {
                            let is_sel = self.config.output_device.as_deref() == Some(dev.as_str());
                            if ui.selectable_label(is_sel, dev).clicked() {
                                selected_new_dev = Some(Some(dev.clone()));
                            }
                        }
                        ui.separator();
                        if ui.button("↻ Refresh devices").clicked() {
                            refresh_devs = true;
                        }
                    });
                if refresh_devs {
                    self.devices_rx = Some(spawn_device_list_fetch());
                }
                if let Some(dev_opt) = selected_new_dev {
                    self.switch_output_device(dev_opt, ctx);
                }

                let radio_mode_controls = self.playlist_mode == PlaylistViewMode::Radio;
                let fav_count = if radio_mode_controls {
                    self.radio_favorites_count()
                } else {
                    self.favorites_in_playlist_count()
                };
                let cur_radio_for_fav = if radio_mode_controls || is_live_stream {
                    self.inspected_or_playing_radio_station()
                } else {
                    None
                };
                let cur_idx = if radio_mode_controls || is_live_stream {
                    None
                } else {
                    self.playing_idx.or(self.inspected_idx)
                };
                let cur_is_fav = if radio_mode_controls || is_live_stream {
                    cur_radio_for_fav
                        .as_ref()
                        .map(|st| self.config.favorite_radios.contains(&st.url))
                        .unwrap_or(false)
                } else {
                    cur_idx
                        .and_then(|i| self.tracks.get(i))
                        .map(|t| self.config.favorites.contains(&t.path))
                        .unwrap_or(false)
                };

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (rep_lbl, rep_active, rep_col) = match self.config.repeat {
                        RepeatMode::Off => ("REP: OFF", false, pal.lcd_green),
                        RepeatMode::All => ("REP: ALL", true, pal.lcd_green),
                        RepeatMode::One => ("REP: 1", true, pal.lcd_amber),
                    };
                    if led_toggle_pill(ui, rep_lbl, rep_active, rep_col, pal)
                        .on_hover_text(s.tip_repeat)
                        .clicked()
                    {
                        self.config.repeat = match self.config.repeat {
                            RepeatMode::Off => RepeatMode::All,
                            RepeatMode::All => RepeatMode::One,
                            RepeatMode::One => RepeatMode::Off,
                        };
                        self.mark_config_dirty();
                    }
                    if led_toggle_pill(ui, "SHUFFLE", self.config.shuffle, pal.lcd_green, pal)
                        .on_hover_text(s.tip_shuffle)
                        .clicked()
                    {
                        self.config.shuffle = !self.config.shuffle;
                        self.mark_config_dirty();
                    }

                    // Favorites-only mode button right next to SHUFFLE (works for both Files and Radio!)
                    let fav_pill_lbl = format!("{} ({fav_count})", s.fav_label);
                    let fav_only_active = if radio_mode_controls {
                        self.config.radio_favorites_only
                    } else {
                        self.config.favorites_only
                    };
                    if star_toggle_pill(ui, &fav_pill_lbl, fav_only_active, pal)
                        .on_hover_text(s.tip_fav_only)
                        .clicked()
                    {
                        if radio_mode_controls {
                            self.toggle_radio_favorites_only_mode();
                        } else {
                            self.toggle_favorites_only_mode(ctx);
                        }
                    }

                    // Quick star button to favorite/unfavorite the current track or radio directly from the deck
                    if radio_mode_controls || is_live_stream {
                        if cur_radio_for_fav.is_some()
                            && star_icon_button(ui, cur_is_fav, pal)
                                .on_hover_text(s.tip_fav_star)
                                .clicked()
                        {
                            self.toggle_active_radio_favorite();
                        }
                    } else if let Some(idx) = cur_idx {
                        if star_icon_button(ui, cur_is_fav, pal)
                            .on_hover_text(s.tip_fav_star)
                            .clicked()
                        {
                            self.toggle_favorite(idx);
                        }
                    }
                });
            });
            // Optional inline Sleep Timer controls strip (toggled via ZZZ pill or Ctrl+Shift+T)
            if self.show_sleep_popup {
                ui.add_space(4.0);
                Frame::new()
                    .fill(pal.lcd_bg)
                    .stroke(Stroke::new(1.0_f32, pal.lcd_amber.gamma_multiply(0.7)))
                    .inner_margin(Margin::symmetric(6, 4))
                    .corner_radius(CornerRadius::same(2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            ui.label(
                                RichText::new("ZZZ:")
                                    .font(FontId::monospace(10.0))
                                    .color(pal.lcd_amber)
                                    .strong(),
                            );

                            let mut mins_val = self.config.sleep_timer_mins.clamp(5, 180);
                            ui.spacing_mut().slider_width = 112.0;
                            let slider_resp = ui.add(
                                egui::Slider::new(&mut mins_val, 5..=180)
                                    .step_by(5.0)
                                    .show_value(false),
                            );
                            if slider_resp.changed() {
                                self.config.sleep_timer_mins = mins_val;
                                self.mark_config_dirty();
                            }
                            ui.label(
                                RichText::new(format!("{mins_val:>3}m"))
                                    .font(FontId::monospace(10.0))
                                    .color(pal.lcd_green),
                            );

                            if bevel_button(ui, "SET", 34.0, false, pal).clicked() {
                                let mins = self.config.sleep_timer_mins.clamp(1, 720);
                                self.sleep_timer = Some((
                                    SleepTimerMode::AfterMinutes(
                                        Instant::now() + Duration::from_secs(u64::from(mins) * 60),
                                    ),
                                    self.sleep_action_pref,
                                ));
                                self.show_sleep_popup = false;
                            }

                            let eot_w = (s.sleep_end_of_track.chars().count() as f32 * 6.4 + 14.0)
                                .max(76.0);
                            if bevel_button(ui, s.sleep_end_of_track, eot_w, false, pal).clicked() {
                                self.sleep_timer =
                                    Some((SleepTimerMode::EndOfTrack, self.sleep_action_pref));
                                self.show_sleep_popup = false;
                            }

                            let stop_sel = self.sleep_action_pref == SleepTimerAction::StopPlayback;
                            let (act_lbl, act_col) = if stop_sel {
                                (s.sleep_action_stop, pal.lcd_green)
                            } else {
                                (s.sleep_action_close, pal.lcd_red)
                            };
                            if led_toggle_pill(ui, act_lbl, true, act_col, pal)
                                .on_hover_text(format!(
                                    "{} / {}",
                                    s.sleep_action_stop, s.sleep_action_close
                                ))
                                .clicked()
                            {
                                self.sleep_action_pref = if stop_sel {
                                    SleepTimerAction::CloseApp
                                } else {
                                    SleepTimerAction::StopPlayback
                                };
                                if let Some((mode, _)) = self.sleep_timer {
                                    self.sleep_timer = Some((mode, self.sleep_action_pref));
                                }
                            }

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if bevel_button(ui, "×", 20.0, false, pal).clicked() {
                                    self.show_sleep_popup = false;
                                }
                                if self.sleep_timer.is_some() {
                                    let cancel_w =
                                        (s.sleep_cancel.chars().count() as f32 * 6.4 + 16.0)
                                            .max(88.0);
                                    if bevel_button(ui, s.sleep_cancel, cancel_w, false, pal)
                                        .clicked()
                                    {
                                        self.cancel_sleep_timer();
                                        self.show_sleep_popup = false;
                                    }
                                }
                            });
                        });
                    });
            }

            // Optional inline Windows Default Audio Player & Explorer context menu strip
            if cfg!(target_os = "windows") && self.show_win_assoc_popup {
                ui.add_space(4.0);
                let (st_text, st_col) = match self.win_assoc_status {
                    RegistrationStatus::RegisteredCurrentExe => {
                        (s.win_assoc_status_ok, pal.lcd_green)
                    }
                    RegistrationStatus::RegisteredOtherPath => {
                        (s.win_assoc_status_moved, pal.lcd_amber)
                    }
                    RegistrationStatus::NotRegistered => (s.win_assoc_status_none, pal.text_muted),
                };
                Frame::new()
                    .fill(pal.lcd_bg)
                    .stroke(Stroke::new(1.0_f32, st_col.gamma_multiply(0.75)))
                    .inner_margin(Margin::symmetric(8, 6))
                    .corner_radius(CornerRadius::same(2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(s.win_assoc_title)
                                    .font(FontId::monospace(10.0))
                                    .color(pal.lcd_cyan)
                                    .strong(),
                            );
                            ui.label(
                                RichText::new(format!("•  {st_text}"))
                                    .font(FontId::monospace(9.5))
                                    .color(st_col),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if bevel_button(ui, "×", 20.0, false, pal).clicked() {
                                    self.show_win_assoc_popup = false;
                                    self.auto_fit_frames = 3;
                                }
                            });
                        });
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new(s.win_assoc_desc)
                                .font(FontId::proportional(10.5))
                                .color(pal.text_muted),
                        );
                        ui.add_space(5.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let reg_w = (s.win_assoc_btn_register.chars().count() as f32 * 6.5
                                + 18.0)
                                .max(170.0);
                            if bevel_button(ui, s.win_assoc_btn_register, reg_w, false, pal)
                                .clicked()
                            {
                                let labels = context_menu_labels_for(s);
                                match register_windows_integration(&labels) {
                                    Ok(()) => {
                                        self.win_assoc_status = registration_status();
                                        open_windows_default_apps();
                                        self.set_toast(s.win_assoc_toast_ok);
                                    }
                                    Err(err) => self.set_toast(err),
                                }
                            }
                            if self.win_assoc_status == RegistrationStatus::RegisteredCurrentExe {
                                let open_w = (s.win_assoc_btn_open_settings.chars().count() as f32
                                    * 6.5
                                    + 18.0)
                                    .max(150.0);
                                if bevel_button(
                                    ui,
                                    s.win_assoc_btn_open_settings,
                                    open_w,
                                    false,
                                    pal,
                                )
                                .clicked()
                                {
                                    open_windows_default_apps();
                                }
                            }
                            if self.win_assoc_status != RegistrationStatus::NotRegistered {
                                let rem_w = (s.win_assoc_btn_unregister.chars().count() as f32
                                    * 6.5
                                    + 18.0)
                                    .max(120.0);
                                if bevel_button(ui, s.win_assoc_btn_unregister, rem_w, false, pal)
                                    .clicked()
                                {
                                    match unregister_windows_integration() {
                                        Ok(()) => {
                                            self.win_assoc_status = registration_status();
                                            self.set_toast(s.win_assoc_toast_removed);
                                        }
                                        Err(err) => self.set_toast(err),
                                    }
                                }
                            }
                        });
                    });
            }
        });
    }

    fn cycle_visualizer_mode(&mut self) {
        self.config.visualizer_mode = match self.config.visualizer_mode {
            VisualizerMode::Spectrum => VisualizerMode::Oscilloscope,
            VisualizerMode::Oscilloscope => VisualizerMode::Off,
            VisualizerMode::Off => VisualizerMode::Spectrum,
        };
        self.mark_config_dirty();
    }

    fn draw_visualizer(
        &self,
        ui: &mut Ui,
        size: Vec2,
        s: &'static Strings,
        pal: ThemePalette,
    ) -> Response {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 2.0, pal.lcd_bg);

        match self.config.visualizer_mode {
            VisualizerMode::Spectrum => {
                let gap = if rect.width() < 120.0 { 1.0 } else { 2.0 };
                let bar_w = ((rect.width() - gap * (SPECTRUM_BARS as f32 + 1.0))
                    / SPECTRUM_BARS as f32)
                    .max(2.0);
                let segments = 14usize;
                let seg_h = (rect.height() - 4.0) / segments as f32;

                for i in 0..SPECTRUM_BARS {
                    let x0 = rect.left() + gap + i as f32 * (bar_w + gap);
                    let val = self.spectrum.bars[i].clamp(0.0, 1.0);
                    let lit_segs = (val * segments as f32).round() as usize;

                    for seg in 0..segments {
                        let y_bot = rect.bottom() - 2.0 - seg as f32 * seg_h;
                        let y_top = y_bot - (seg_h - 1.0).max(1.0);
                        let col = if seg < lit_segs {
                            let frac = seg as f32 / segments as f32;
                            if frac > 0.80 {
                                pal.spec_high
                            } else if frac > 0.56 {
                                pal.spec_mid
                            } else {
                                pal.spec_low
                            }
                        } else if pal.hardware_chrome {
                            pal.spec_unlit
                        } else {
                            continue;
                        };
                        p.rect_filled(
                            Rect::from_min_max(Pos2::new(x0, y_top), Pos2::new(x0 + bar_w, y_bot)),
                            0.0,
                            col,
                        );
                    }

                    let peak = self.spectrum.peaks[i].clamp(0.0, 1.0);
                    if peak > 0.03 {
                        let py = rect.bottom() - 2.0 - peak * (rect.height() - 5.0);
                        p.rect_filled(
                            Rect::from_min_max(
                                Pos2::new(x0, py - 1.5),
                                Pos2::new(x0 + bar_w, py + 0.5),
                            ),
                            0.0,
                            pal.spec_peak,
                        );
                    }
                }
            }
            VisualizerMode::Oscilloscope => {
                p.line_segment(
                    [
                        Pos2::new(rect.left(), rect.center().y),
                        Pos2::new(rect.right(), rect.center().y),
                    ],
                    Stroke::new(1.0_f32, pal.lcd_green_dim),
                );
                let n = self.spectrum.waveform.len();
                let mut pts = Vec::with_capacity(n);
                for (i, &sample) in self.spectrum.waveform.iter().enumerate() {
                    let x = rect.left() + (i as f32 / (n - 1) as f32) * rect.width();
                    let y = rect.center().y - sample * (rect.height() * 0.44);
                    pts.push(Pos2::new(x, y));
                }
                p.add(Shape::line(pts, Stroke::new(1.5_f32, pal.lcd_green)));
            }
            VisualizerMode::Off => {
                p.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    s.vis_off,
                    FontId::monospace(9.5),
                    pal.lcd_green_dim,
                );
            }
        }
        resp
    }

    fn draw_equalizer_panel(&mut self, ui: &mut Ui, pal: ThemePalette) {
        let s = self.tr();
        winamp_module_frame(ui, pal, |ui| {
            let is_custom_preset = self
                .config
                .custom_eq_presets
                .iter()
                .any(|p| p.name == self.config.eq_preset_name);
            draw_winamp_titlebar(ui, s.eq_title, false, pal, |ui| {
                if bevel_button(ui, s.btn_reset, 52.0, false, pal).clicked() {
                    self.config.eq_preset_name = "Flat".to_string();
                    self.config.eq_preamp_db = 0.0;
                    self.config.eq_bands_db = [0.0; 10];
                    self.dsp.set_all_bands(0.0, [0.0; 10]);
                    self.mark_config_dirty();
                }

                if is_custom_preset
                    && bevel_button(ui, "DEL", 32.0, false, pal)
                        .on_hover_text(s.eq_del_preset)
                        .clicked()
                {
                    let target = self.config.eq_preset_name.clone();
                    self.config.custom_eq_presets.retain(|p| p.name != target);
                    self.config.eq_preset_name = "Custom".to_string();
                    self.mark_config_dirty();
                }

                if bevel_button(ui, "SAVE", 38.0, self.eq_saving_preset, pal)
                    .on_hover_text(s.eq_save_preset)
                    .clicked()
                {
                    self.eq_saving_preset = !self.eq_saving_preset;
                    if self.eq_saving_preset && self.eq_new_preset_name.is_empty() {
                        if self.config.eq_preset_name != "Custom"
                            && self.config.eq_preset_name != "Flat"
                        {
                            self.eq_new_preset_name = self.config.eq_preset_name.clone();
                        }
                    }
                }

                let custom_list = self.config.custom_eq_presets.clone();
                egui::ComboBox::from_id_salt("eq_preset_combo")
                    .selected_text(
                        RichText::new(&self.config.eq_preset_name)
                            .font(FontId::monospace(10.5))
                            .color(pal.lcd_green),
                    )
                    .width(105.0)
                    .show_ui(ui, |ui| {
                        for preset in EQ_PRESETS {
                            if ui
                                .selectable_label(
                                    self.config.eq_preset_name == preset.name,
                                    preset.name,
                                )
                                .clicked()
                            {
                                self.config.eq_preset_name = preset.name.to_string();
                                self.config.eq_preamp_db = preset.preamp_db;
                                self.config.eq_bands_db = preset.bands_db;
                                self.config.eq_enabled = true;
                                self.dsp.set_eq_enabled(true);
                                self.dsp.set_all_bands(preset.preamp_db, preset.bands_db);
                                self.mark_config_dirty();
                            }
                        }
                        if !custom_list.is_empty() {
                            ui.separator();
                            for preset in &custom_list {
                                if ui
                                    .selectable_label(
                                        self.config.eq_preset_name == preset.name,
                                        format!("* {}", preset.name),
                                    )
                                    .clicked()
                                {
                                    self.config.eq_preset_name = preset.name.clone();
                                    self.config.eq_preamp_db = preset.preamp_db;
                                    self.config.eq_bands_db = preset.bands_db;
                                    self.config.eq_enabled = true;
                                    self.dsp.set_eq_enabled(true);
                                    self.dsp.set_all_bands(preset.preamp_db, preset.bands_db);
                                    self.mark_config_dirty();
                                }
                            }
                        }
                    });

                if led_toggle_pill(ui, "ON", self.config.eq_enabled, pal.lcd_green, pal).clicked() {
                    self.config.eq_enabled = !self.config.eq_enabled;
                    self.dsp.set_eq_enabled(self.config.eq_enabled);
                    self.mark_config_dirty();
                }
            });

            if self.eq_saving_preset {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let resp = ui.add_sized(
                        [180.0, 20.0],
                        egui::TextEdit::singleline(&mut self.eq_new_preset_name)
                            .hint_text(s.eq_preset_name_hint)
                            .font(FontId::monospace(10.5))
                            .text_color(pal.lcd_green),
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if (bevel_button(ui, s.tag_save, 54.0, false, pal).clicked() || enter)
                        && !self.eq_new_preset_name.trim().is_empty()
                    {
                        let name = self.eq_new_preset_name.trim().to_string();
                        let new_p = CustomEqPreset {
                            name: name.clone(),
                            preamp_db: self.config.eq_preamp_db,
                            bands_db: self.config.eq_bands_db,
                        };
                        if let Some(existing) = self
                            .config
                            .custom_eq_presets
                            .iter_mut()
                            .find(|p| p.name.eq_ignore_ascii_case(&name))
                        {
                            *existing = new_p;
                        } else {
                            self.config.custom_eq_presets.push(new_p);
                        }
                        self.config.eq_preset_name = name;
                        self.eq_new_preset_name.clear();
                        self.eq_saving_preset = false;
                        self.mark_config_dirty();
                    }
                    if bevel_button(ui, "×", 20.0, false, pal).clicked() {
                        self.eq_saving_preset = false;
                    }
                });
            }

            ui.add_space(6.0);

            ui.horizontal(|ui| {
                let total_w = ui.available_width();
                let curve_w = (total_w * 0.30).clamp(170.0, 240.0);
                lcd_box(ui, Vec2::new(curve_w, 96.0), pal, |ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(Vec2::new(curve_w - 10.0, 86.0), Sense::hover());
                    let p = ui.painter_at(rect);
                    p.line_segment(
                        [
                            Pos2::new(rect.left(), rect.center().y),
                            Pos2::new(rect.right(), rect.center().y),
                        ],
                        Stroke::new(1.0_f32, pal.lcd_green_dim),
                    );
                    p.line_segment(
                        [
                            Pos2::new(rect.left(), rect.top() + rect.height() * 0.25),
                            Pos2::new(rect.right(), rect.top() + rect.height() * 0.25),
                        ],
                        Stroke::new(0.5_f32, pal.lcd_green_dim.gamma_multiply(0.5)),
                    );
                    p.line_segment(
                        [
                            Pos2::new(rect.left(), rect.top() + rect.height() * 0.75),
                            Pos2::new(rect.right(), rect.top() + rect.height() * 0.75),
                        ],
                        Stroke::new(0.5_f32, pal.lcd_green_dim.gamma_multiply(0.5)),
                    );

                    let mut pts = Vec::with_capacity(EQ_BAND_COUNT);
                    for i in 0..EQ_BAND_COUNT {
                        let x = rect.left()
                            + 6.0
                            + (i as f32 / (EQ_BAND_COUNT - 1) as f32) * (rect.width() - 12.0);
                        let db = (self.config.eq_bands_db[i] + self.config.eq_preamp_db)
                            .clamp(-12.0, 12.0);
                        let y = rect.center().y - (db / 12.0) * (rect.height() * 0.42);
                        pts.push(Pos2::new(x, y));
                    }
                    let line_col = if self.config.eq_enabled {
                        pal.lcd_green
                    } else {
                        pal.lcd_green_dim
                    };
                    p.add(Shape::line(pts.clone(), Stroke::new(2.0_f32, line_col)));
                    for pt in pts {
                        p.circle_filled(pt, 2.5, pal.lcd_amber);
                    }
                    p.text(
                        Pos2::new(rect.left() + 3.0, rect.top() + 2.0),
                        egui::Align2::LEFT_TOP,
                        "+12dB",
                        FontId::monospace(8.5),
                        pal.lcd_green_dim,
                    );
                    p.text(
                        Pos2::new(rect.left() + 3.0, rect.bottom() - 2.0),
                        egui::Align2::LEFT_BOTTOM,
                        "-12dB",
                        FontId::monospace(8.5),
                        pal.lcd_green_dim,
                    );
                });

                ui.add_space(10.0);

                // Evenly distribute PRE + 10 band sliders across 100% of remaining EQ panel width
                let rem_w = (ui.available_width() - 20.0).max(310.0);
                let col_w = ((rem_w - 10.0 * 4.0) / 11.0).max(28.0);
                ui.spacing_mut().item_spacing.x = 4.0;

                if eq_vertical_slider(
                    ui,
                    "PRE",
                    &mut self.config.eq_preamp_db,
                    self.config.eq_enabled,
                    s.tip_eq_reset,
                    col_w,
                    pal,
                ) {
                    self.config.eq_preset_name = "Custom".to_string();
                    self.dsp.set_preamp_db(self.config.eq_preamp_db);
                    self.mark_config_dirty();
                }

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                for i in 0..EQ_BAND_COUNT {
                    if eq_vertical_slider(
                        ui,
                        EQ_LABELS[i],
                        &mut self.config.eq_bands_db[i],
                        self.config.eq_enabled,
                        s.tip_eq_reset,
                        col_w,
                        pal,
                    ) {
                        self.config.eq_preset_name = "Custom".to_string();
                        self.dsp.set_band_db(i, self.config.eq_bands_db[i]);
                        self.mark_config_dirty();
                    }
                }
            });
        });
    }

    fn draw_prompt_inspector_panel(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        pal: ThemePalette,
    ) {
        let s = self.tr();
        if self.is_radio_active() {
            if let Some(st) = self.inspected_or_playing_radio_station() {
                let live_info = self.audio.live_info();
                self.draw_radio_info_panel(ui, &st, live_info.as_ref(), pal);
                return;
            }
        }
        winamp_module_frame(ui, pal, |ui| {
            let source_url = self
                .inspected_details
                .as_ref()
                .and_then(|d| d.source_url.clone());

            let mut toggle_tag_edit = false;
            draw_winamp_titlebar(ui, s.ai_title, false, pal, |ui| {
                if let Some(url) = source_url {
                    if bevel_button(ui, "Suno ↗", 58.0, false, pal)
                        .on_hover_text(format!("{} {url}", s.open_in_browser))
                        .clicked()
                    {
                        let _ = open::that(&url);
                    }
                }
                if self.inspected_details.is_some()
                    && bevel_button(
                        ui,
                        s.tag_edit_btn,
                        76.0,
                        self.tag_editor.is_some(),
                        pal,
                    )
                    .on_hover_text("Alt+3")
                    .clicked()
                {
                    toggle_tag_edit = true;
                }
                if led_toggle_pill(
                    ui,
                    s.tab_tags,
                    self.prompt_tab == PromptTab::RawTags,
                    pal.lcd_cyan,
                    pal,
                )
                .clicked()
                {
                    self.prompt_tab = PromptTab::RawTags;
                }
                if led_toggle_pill(
                    ui,
                    s.tab_prompt,
                    self.prompt_tab == PromptTab::PromptStyle,
                    pal.lcd_amber,
                    pal,
                )
                .clicked()
                {
                    self.prompt_tab = PromptTab::PromptStyle;
                }
                if led_toggle_pill(
                    ui,
                    s.tab_lyrics,
                    self.prompt_tab == PromptTab::Lyrics,
                    pal.lcd_green,
                    pal,
                )
                .clicked()
                {
                    self.prompt_tab = PromptTab::Lyrics;
                }
            });

            if toggle_tag_edit {
                if self.tag_editor.is_some() {
                    self.tag_editor = None;
                } else {
                    self.open_inline_tag_editor(ctx);
                }
            }

            ui.add_space(6.0);

            let Some(details) = self.inspected_details.clone() else {
                ui.label(
                    RichText::new(s.no_track_selected)
                        .color(pal.text_muted)
                        .size(12.0),
                );
                return;
            };

            Frame::new()
                .fill(pal.lcd_bg)
                .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
                .inner_margin(Margin::same(8))
                .corner_radius(CornerRadius::same(2))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(&details.title)
                                    .color(pal.lcd_green)
                                    .font(FontId::monospace(13.0))
                                    .strong(),
                            );
                            let mut sub = Vec::new();
                            if !details.artist.is_empty() {
                                sub.push(details.artist.clone());
                            }
                            if !details.album.is_empty() {
                                sub.push(details.album.clone());
                            }
                            sub.push(format_duration(details.duration));
                            if details.bitrate_kbps > 0 {
                                sub.push(format!("{} kbps", details.bitrate_kbps));
                            }
                            ui.label(
                                RichText::new(sub.join("  •  "))
                                    .color(pal.text_muted)
                                    .font(FontId::monospace(10.5)),
                            );

                            ui.horizontal_wrapped(|ui| {
                                if let Some(prov) = &details.ai_provider {
                                    chip_badge(ui, &format!("AI: {prov}"), pal.lcd_amber);
                                }
                                if let Some(model) = &details.ai_model {
                                    chip_badge(ui, &format!("Model: {model}"), pal.lcd_cyan);
                                }
                                if let Some(created) = &details.ai_created_at {
                                    let short_date = created.split('T').next().unwrap_or(created);
                                    chip_badge(ui, &format!("Date: {short_date}"), pal.lcd_green);
                                }
                                if details.c2pa_present {
                                    chip_badge(ui, "C2PA OK", pal.lcd_green);
                                }
                                if let Some(sidecar) = &details.sidecar_path {
                                    let name = sidecar
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("sidecar");
                                    chip_badge(ui, &format!("Sidecar: {name}"), pal.lcd_amber);
                                }
                            });
                        });

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let copy_lbl = match self.prompt_tab {
                                PromptTab::Lyrics => s.btn_copy_lyrics,
                                _ => s.btn_copy_prompt,
                            };
                            if bevel_button(ui, copy_lbl, 96.0, false, pal).clicked() {
                                let payload = match self.prompt_tab {
                                    PromptTab::Lyrics => details
                                        .lyrics
                                        .clone()
                                        .unwrap_or_else(|| details.build_copyable_prompt()),
                                    _ => details.build_copyable_prompt(),
                                };
                                ui.ctx().copy_text(payload);
                                self.set_toast(s.toast_copied);
                            }
                            if self.prompt_tab == PromptTab::Lyrics {
                                let can_save_lrc = self
                                    .local_fetched_lrc
                                    .as_ref()
                                    .map(|(p, _)| p == &details.path)
                                    .unwrap_or(false);
                                if can_save_lrc
                                    && bevel_button(ui, s.lyrics_save_lrc, 76.0, true, pal)
                                        .clicked()
                                {
                                    self.save_fetched_lrc_for_inspected();
                                }
                                if details.synced_lyrics.is_empty() {
                                    let fetch_lbl = if self.local_lyrics_fetching {
                                        "..."
                                    } else {
                                        s.lyrics_fetch_btn
                                    };
                                    if bevel_button(
                                        ui,
                                        fetch_lbl,
                                        92.0,
                                        self.local_lyrics_fetching,
                                        pal,
                                    )
                                    .clicked()
                                    {
                                        self.start_local_lyrics_fetch(&details);
                                    }
                                }
                            }
                        });
                    });
                });

            ui.add_space(6.0);

            let ai_scroll_h = if self.config.show_playlist {
                185.0
            } else {
                (ui.available_height() - 16.0).max(140.0)
            };
            let is_playing_inspected = self.playing_idx.is_some()
                && self.playing_idx == self.inspected_idx
                && !self.audio.is_live_stream();
            let cur_pos_secs = if is_playing_inspected {
                Some(self.audio.position().as_secs_f32())
            } else {
                None
            };
            let mut seek_to_lyric: Option<f32> = None;
            let mut save_tags_req = false;
            let mut cancel_tags_req = false;

            egui::ScrollArea::vertical()
                .id_salt("prompt_inspector_scroll")
                .min_scrolled_height(ai_scroll_h)
                .max_height(ai_scroll_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    match self.prompt_tab {
                        PromptTab::PromptStyle => draw_prompt_style_tab(ui, &details, s, pal),
                        PromptTab::Lyrics => {
                            seek_to_lyric = draw_lyrics_tab(
                                ui,
                                &details,
                                cur_pos_secs,
                                &mut self.last_synced_lyric_idx,
                                s,
                                pal,
                            );
                        }
                        PromptTab::RawTags => {
                            if let Some(ed) = &mut self.tag_editor {
                                if ed.path == details.path {
                                    Frame::new()
                                        .fill(pal.lcd_bg)
                                        .stroke(Stroke::new(1.0_f32, pal.lcd_amber))
                                        .inner_margin(Margin::same(8))
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            egui::Grid::new("inline_tag_editor_grid")
                                                .num_columns(2)
                                                .spacing([8.0, 4.0])
                                                .show(ui, |ui| {
                                                    let field_w = (ui.available_width() - 90.0).max(180.0);
                                                    for (lbl, val) in [
                                                        (s.tag_field_title, &mut ed.title),
                                                        (s.tag_field_artist, &mut ed.artist),
                                                        (s.tag_field_album, &mut ed.album),
                                                        (s.tag_field_genre, &mut ed.genre),
                                                        (s.tag_field_year, &mut ed.year_str),
                                                        (s.tag_field_comment, &mut ed.comment),
                                                    ] {
                                                        ui.label(
                                                            RichText::new(lbl)
                                                                .font(FontId::monospace(10.5))
                                                                .color(pal.lcd_amber),
                                                        );
                                                        ui.add_sized(
                                                            [field_w, 20.0],
                                                            egui::TextEdit::singleline(val)
                                                                .font(FontId::monospace(11.0))
                                                                .text_color(pal.lcd_green),
                                                        );
                                                        ui.end_row();
                                                    }
                                                });
                                            ui.add_space(6.0);
                                            ui.horizontal(|ui| {
                                                if bevel_button(ui, s.tag_save, 68.0, true, pal)
                                                    .clicked()
                                                {
                                                    save_tags_req = true;
                                                }
                                                if bevel_button(ui, s.tag_cancel, 72.0, false, pal)
                                                    .clicked()
                                                {
                                                    cancel_tags_req = true;
                                                }
                                            });
                                        });
                                    ui.add_space(6.0);
                                }
                            }
                            draw_raw_tags_tab(ui, &details, s, pal);
                        }
                    }
                });

            if let Some(secs) = seek_to_lyric {
                let _ = self.audio.seek(Duration::from_secs_f32(secs));
            }
            if save_tags_req {
                self.save_inline_tag_editor(ctx);
            } else if cancel_tags_req {
                self.tag_editor = None;
            }
        });
    }

    fn draw_radio_info_panel(
        &mut self,
        ui: &mut Ui,
        station: &RadioStation,
        live_info: Option<&LiveStreamInfo>,
        pal: ThemePalette,
    ) {
        let s = self.tr();
        let homepage = live_info
            .and_then(|i| i.homepage.clone())
            .or_else(|| station.homepage.clone());
        winamp_module_frame(ui, pal, |ui| {
            let rec_active = self.audio.is_recording();
            let rec_lbl = if rec_active { "■ REC" } else { "● REC" };
            draw_winamp_titlebar(ui, s.radio_title, false, pal, |ui| {
                let is_online =
                    self.active_online_radio.is_some() || self.radio_source_tab == RadioSourceTab::Online;
                let (dir_lbl, dir_url) = if is_online {
                    ("RadioBrowser ↗", RADIO_BROWSER_HOME_URL)
                } else {
                    ("Directory ↗", RECOMMENDED_REPO_URL)
                };
                if bevel_button(ui, dir_lbl, if is_online { 98.0 } else { 82.0 }, false, pal)
                    .on_hover_text(dir_url)
                    .clicked()
                {
                    let _ = open::that(dir_url);
                }
                if let Some(hp) = &homepage {
                    if bevel_button(ui, "Site ↗", 54.0, false, pal)
                        .on_hover_text(format!("{} {hp}", s.open_in_browser))
                        .clicked()
                    {
                        let _ = open::that(hp);
                    }
                }
                if led_toggle_pill(
                    ui,
                    "ART",
                    self.config.radio_fetch_artwork,
                    pal.lcd_cyan,
                    pal,
                )
                .on_hover_text(s.radio_art_tip)
                .clicked()
                {
                    self.config.radio_fetch_artwork = !self.config.radio_fetch_artwork;
                    self.mark_config_dirty();
                    self.sync_active_recorder_settings();
                }
                if led_toggle_pill(ui, rec_lbl, rec_active, pal.lcd_red, pal)
                    .on_hover_text(s.rec_tip)
                    .clicked()
                {
                    self.toggle_radio_recording();
                }
            });

            ui.add_space(6.0);

            Frame::new()
                .fill(pal.lcd_bg)
                .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
                .inner_margin(Margin::same(8))
                .corner_radius(CornerRadius::same(2))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        if let Some(tex) = &self.radio_cover_texture {
                            Frame::new()
                                .fill(Color32::from_rgb(6, 10, 14))
                                .stroke(Stroke::new(1.0_f32, pal.bevel_light))
                                .inner_margin(Margin::same(1))
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Image::new(tex)
                                            .fit_to_exact_size(Vec2::new(72.0, 72.0)),
                                    );
                                });
                            ui.add_space(6.0);
                        }
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(&station.name)
                                    .color(pal.lcd_green)
                                    .font(FontId::monospace(13.0))
                                    .strong(),
                            );
                            if let Some(info) = live_info {
                                if info.buffering {
                                    ui.label(
                                        RichText::new(s.radio_buffering)
                                            .color(pal.lcd_amber)
                                            .font(FontId::monospace(11.0)),
                                    );
                                } else if let Some(np) = &info.now_playing {
                                    ui.label(
                                        RichText::new(format!("♫  {np}"))
                                            .color(pal.lcd_amber)
                                            .font(FontId::proportional(12.5))
                                            .strong(),
                                    );
                                }
                            }
                            ui.add_space(3.0);
                            ui.horizontal_wrapped(|ui| {
                                chip_badge(ui, &station.genre, pal.lcd_cyan);
                                if let Some(info) = live_info {
                                    if !info.codec_badge.is_empty() {
                                        chip_badge(ui, &info.codec_badge, pal.lcd_green);
                                    }
                                    if info.bitrate_kbps > 0 {
                                        chip_badge(
                                            ui,
                                            &format!("{} kbps", info.bitrate_kbps),
                                            pal.lcd_green,
                                        );
                                    }
                                    if info.sample_rate_hz > 0 {
                                        chip_badge(
                                            ui,
                                            &format!("{} Hz", info.sample_rate_hz),
                                            pal.lcd_amber,
                                        );
                                    }
                                }
                            });
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(&station.url)
                                    .color(pal.text_muted)
                                    .font(FontId::monospace(10.0)),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if bevel_button(ui, "COPY URL", 74.0, false, pal).clicked() {
                                ui.ctx().copy_text(station.url.clone());
                                self.set_toast(s.toast_copied);
                            }
                        });
                    });
                });

            // Sub-panel controls: Recently Played History & Online LRCLIB Lyrics
            ui.add_space(4.0);
            let mut fetch_lyrics_for: Option<String> = None;
            let mut clear_history = false;
            let current_np = live_info
                .and_then(|i| i.now_playing.clone())
                .filter(|t| !t.trim().is_empty());

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let hist_lbl = format!("{} ({})", s.radio_history_tab, self.radio_history.len());
                if led_toggle_pill(
                    ui,
                    &hist_lbl,
                    self.radio_info_sub_tab == RadioInfoSubTab::History,
                    pal.lcd_cyan,
                    pal,
                )
                .clicked()
                {
                    self.radio_info_sub_tab =
                        if self.radio_info_sub_tab == RadioInfoSubTab::History {
                            RadioInfoSubTab::None
                        } else {
                            RadioInfoSubTab::History
                        };
                }
                if led_toggle_pill(
                    ui,
                    s.tab_lyrics,
                    self.radio_info_sub_tab == RadioInfoSubTab::Lyrics,
                    pal.lcd_green,
                    pal,
                )
                .clicked()
                {
                    if self.radio_info_sub_tab == RadioInfoSubTab::Lyrics {
                        self.radio_info_sub_tab = RadioInfoSubTab::None;
                    } else {
                        self.radio_info_sub_tab = RadioInfoSubTab::Lyrics;
                        if let Some(np) = &current_np {
                            fetch_lyrics_for = Some(np.clone());
                        }
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.radio_info_sub_tab == RadioInfoSubTab::History
                        && !self.radio_history.is_empty()
                        && bevel_button(ui, s.btn_clear, 54.0, false, pal).clicked()
                    {
                        clear_history = true;
                    } else if self.radio_info_sub_tab == RadioInfoSubTab::Lyrics {
                        if let Some(Ok(Some(fetched))) = &self.radio_lyrics_result {
                            if let Some(text) = fetched.best_plain_text() {
                                if bevel_button(ui, s.btn_copy_lyrics, 92.0, false, pal).clicked() {
                                    ui.ctx().copy_text(text);
                                    self.set_toast(s.toast_copied);
                                }
                            }
                        }
                    }
                });
            });

            if self.radio_info_sub_tab == RadioInfoSubTab::History {
                ui.add_space(4.0);
                Frame::new()
                    .fill(pal.lcd_bg)
                    .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        if self.radio_history.is_empty() {
                            ui.label(
                                RichText::new(s.radio_history_empty)
                                    .font(FontId::monospace(10.5))
                                    .color(pal.text_muted),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("radio_history_scroll")
                                .max_height(112.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    let mut copied_title: Option<String> = None;
                                    for entry in &self.radio_history {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!("[{}]", entry.time_hm))
                                                    .font(FontId::monospace(9.5))
                                                    .color(pal.text_muted),
                                            );
                                            if bevel_button(ui, "LYR", 34.0, false, pal)
                                                .on_hover_text(s.lyrics_fetch_btn)
                                                .clicked()
                                            {
                                                fetch_lyrics_for = Some(entry.raw_title.clone());
                                            }
                                            let row_txt = format!(
                                                "{}  •  {}",
                                                entry.raw_title, entry.station_name
                                            );
                                            let lbl = ui
                                                .add(
                                                    egui::Label::new(
                                                        RichText::new(row_txt)
                                                            .font(FontId::monospace(10.5))
                                                            .color(pal.lcd_green),
                                                    )
                                                    .truncate()
                                                    .sense(Sense::click()),
                                                )
                                                .on_hover_text(s.radio_history_copy_tip);
                                            if lbl.clicked() {
                                                copied_title = Some(entry.raw_title.clone());
                                            }
                                        });
                                    }
                                    if let Some(t) = copied_title {
                                        ui.ctx().copy_text(t);
                                        self.set_toast(s.toast_copied);
                                    }
                                });
                        }
                    });
            } else if self.radio_info_sub_tab == RadioInfoSubTab::Lyrics {
                ui.add_space(4.0);
                Frame::new()
                    .fill(pal.lcd_bg)
                    .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        if let Some(q) = &self.radio_lyrics_query {
                            ui.label(
                                RichText::new(format!("♫  {q}"))
                                    .font(FontId::monospace(10.5))
                                    .color(pal.lcd_amber)
                                    .strong(),
                            );
                            ui.add_space(3.0);
                        }
                        if self.radio_lyrics_fetching {
                            ui.label(
                                RichText::new(s.lyrics_fetching)
                                    .font(FontId::monospace(10.5))
                                    .color(pal.lcd_cyan),
                            );
                        } else {
                            match &self.radio_lyrics_result {
                                Some(Ok(Some(fetched))) => {
                                    if let Some(text) = fetched.best_plain_text() {
                                        egui::ScrollArea::vertical()
                                            .id_salt("radio_live_lyrics_scroll")
                                            .max_height(132.0)
                                            .auto_shrink([false, true])
                                            .show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                for line in text.lines() {
                                                    let trimmed = line.trim();
                                                    if trimmed.is_empty() {
                                                        ui.add_space(5.0);
                                                    } else {
                                                        ui.label(
                                                            RichText::new(trimmed)
                                                                .font(FontId::proportional(12.0))
                                                                .color(pal.text_main),
                                                        );
                                                    }
                                                }
                                            });
                                    } else if fetched.instrumental {
                                        ui.label(
                                            RichText::new(s.lyrics_instrumental)
                                                .font(FontId::monospace(10.5))
                                                .color(pal.lcd_cyan),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new(s.lyrics_not_found)
                                                .font(FontId::monospace(10.5))
                                                .color(pal.text_muted),
                                        );
                                    }
                                }
                                Some(Ok(None)) => {
                                    ui.label(
                                        RichText::new(s.lyrics_not_found)
                                            .font(FontId::monospace(10.5))
                                            .color(pal.text_muted),
                                    );
                                }
                                Some(Err(e)) => {
                                    ui.label(
                                        RichText::new(e)
                                            .font(FontId::monospace(10.0))
                                            .color(pal.lcd_red),
                                    );
                                }
                                None => {
                                    ui.label(
                                        RichText::new(s.no_lyrics_found)
                                            .font(FontId::monospace(10.5))
                                            .color(pal.text_muted),
                                    );
                                }
                            }
                        }
                    });
            }

            if clear_history {
                self.radio_history.clear();
                self.radio_history_last_key = None;
            }
            if let Some(title_q) = fetch_lyrics_for {
                self.radio_info_sub_tab = RadioInfoSubTab::Lyrics;
                self.start_radio_lyrics_fetch(&title_q);
            }
        });
    }

    fn draw_playlist_panel(&mut self, ui: &mut Ui, ctx: &egui::Context, pal: ThemePalette) {
        if self.playlist_mode == PlaylistViewMode::Radio {
            self.draw_radio_panel(ui, pal);
            return;
        }
        let s = self.tr();
        winamp_module_frame(ui, pal, |ui| {
            let total_duration: Duration = self
                .filtered_indices
                .iter()
                .filter_map(|&i| self.tracks.get(i))
                .map(|t| t.duration)
                .sum();

            let mut misc_action: Option<u8> = None;
            draw_winamp_titlebar(
                ui,
                &format!(
                    "{}  [{} / {} {} • {}]",
                    s.pl_title,
                    self.filtered_indices.len(),
                    self.tracks.len(),
                    s.tracks_word,
                    format_long_duration(total_duration)
                ),
                false,
                pal,
                |ui| {
                    if bevel_button(ui, s.btn_clear, 54.0, false, pal).clicked() {
                        if !self.tracks.is_empty() {
                            self.push_playlist_undo();
                        }
                        self.audio.stop();
                        self.tracks.clear();
                        self.filtered_indices.clear();
                        self.playing_idx = None;
                        self.inspected_idx = None;
                        self.inspected_details = None;
                        self.cover_texture = None;
                        self.cover_path_loaded = None;
                        self.clear_selection();
                        self.selection_anchor = None;
                        self.play_queue.clear();
                    }
                    egui::ComboBox::from_id_salt("playlist_misc_menu")
                        .selected_text(
                            RichText::new("MISC")
                                .font(FontId::monospace(9.5))
                                .color(pal.lcd_amber),
                        )
                        .width(56.0)
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(false, s.pl_misc_randomize).clicked() {
                                misc_action = Some(1);
                            }
                            if ui.selectable_label(false, s.pl_misc_reverse).clicked() {
                                misc_action = Some(2);
                            }
                            ui.separator();
                            if ui.selectable_label(false, s.pl_misc_dedup).clicked() {
                                misc_action = Some(3);
                            }
                            if ui.selectable_label(false, s.pl_misc_missing).clicked() {
                                misc_action = Some(4);
                            }
                            ui.separator();
                            if ui.selectable_label(false, s.pl_misc_select_all).clicked() {
                                misc_action = Some(5);
                            }
                            if cfg!(target_os = "windows") {
                                ui.separator();
                                if ui.selectable_label(false, s.pl_misc_win_assoc).clicked() {
                                    misc_action = Some(6);
                                }
                            }
                        });
                    if bevel_button(ui, s.btn_save_m3u, 46.0, false, pal).clicked() {
                        self.save_m3u8_dialog();
                    }
                    if bevel_button(ui, s.btn_add_files, 58.0, false, pal).clicked() {
                        self.add_files_dialog();
                    }
                    if bevel_button(ui, s.btn_add_folder, 74.0, false, pal).clicked() {
                        self.open_folder_dialog();
                    }
                    if self.playing_idx.is_some()
                        && bevel_button(ui, "◎", 24.0, false, pal)
                            .on_hover_text("Center playing track")
                            .clicked()
                    {
                        self.scroll_to_playing = true;
                    }
                    if led_toggle_pill(ui, s.tab_radio, false, pal.lcd_cyan, pal).clicked() {
                        self.playlist_mode = PlaylistViewMode::Radio;
                        if self.playing_radio_idx.is_some() {
                            self.scroll_to_playing_radio = true;
                        }
                    }
                    let _ = led_toggle_pill(ui, s.tab_files, true, pal.lcd_green, pal);
                },
            );

            match misc_action {
                Some(1) => self.randomize_playlist(),
                Some(2) => self.reverse_playlist(),
                Some(3) => self.dedup_playlist(),
                Some(4) => self.remove_missing_playlist_files(),
                Some(5) => self.select_all_visible_tracks(),
                Some(6) => {
                    self.show_win_assoc_popup = true;
                    self.win_assoc_status = registration_status();
                    self.auto_fit_frames = 3;
                }
                _ => {}
            }

            ui.add_space(5.0);

            let mut play_first_filtered = false;
            let fav_count = self.favorites_in_playlist_count();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(s.search_label)
                        .font(FontId::monospace(10.5))
                        .color(pal.lcd_green),
                );
                let filter_w = (ui.available_width() - 175.0).max(120.0);
                let resp = ui.add_sized(
                    [filter_w, 22.0],
                    egui::TextEdit::singleline(&mut self.filter_query)
                        .hint_text(s.search_hint)
                        .font(FontId::monospace(11.5))
                        .text_color(pal.lcd_green),
                );
                if self.focus_search_next {
                    resp.request_focus();
                    self.focus_search_next = false;
                }
                if resp.changed() {
                    self.rebuild_filtered_indices();
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    play_first_filtered = true;
                }
                if !self.filter_query.is_empty()
                    && bevel_button(ui, "×", 22.0, false, pal).clicked()
                {
                    self.filter_query.clear();
                    self.rebuild_filtered_indices();
                    if self.playing_idx.is_some() {
                        self.scroll_to_playing = true;
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("playlist_sort_combo")
                        .selected_text(
                            RichText::new(self.sort_mode.label(s))
                                .font(FontId::monospace(10.5))
                                .color(pal.text_main),
                        )
                        .width(96.0)
                        .show_ui(ui, |ui| {
                            for mode in [
                                SortMode::FileName,
                                SortMode::Title,
                                SortMode::Duration,
                                SortMode::CreatedAt,
                                SortMode::Manual,
                            ] {
                                if ui
                                    .selectable_label(self.sort_mode == mode, mode.label(s))
                                    .clicked()
                                {
                                    self.sort_mode = mode;
                                    self.sort_tracks();
                                }
                            }
                        });
                    ui.label(
                        RichText::new(s.sort_label)
                            .font(FontId::monospace(10.0))
                            .color(pal.text_muted),
                    );
                });
            });

            if play_first_filtered {
                if let Some(&first_idx) = self.filtered_indices.first() {
                    self.play_track(first_idx, ctx);
                }
            }

            // Optional Selection-Loop (`Ctrl+Click` / `Shift+Click`) & Winamp Queue (`Q`) bar
            let sel_count = self.selected_indices_in_order().len();
            let q_count = self.play_queue.len();
            if sel_count > 0 || q_count > 0 {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    if sel_count > 0 {
                        let sel_lbl = format!("SEL ({sel_count})");
                        if led_toggle_pill(
                            ui,
                            &sel_lbl,
                            self.selection_loop_active,
                            pal.lcd_cyan,
                            pal,
                        )
                        .on_hover_text(s.sel_loop_tip)
                        .clicked()
                        {
                            self.selection_loop_active = !self.selection_loop_active;
                            if self.selection_loop_active
                                && self.audio.state() == PlaybackState::Playing
                                && !self.audio.is_live_stream()
                            {
                                let sel_indices = self.selected_indices_in_order();
                                let cur_in_sel = self
                                    .playing_idx
                                    .map(|i| sel_indices.contains(&i))
                                    .unwrap_or(false);
                                if !cur_in_sel {
                                    if let Some(&first) = sel_indices.first() {
                                        self.play_track(first, ctx);
                                    }
                                }
                            }
                        }
                        if bevel_button(ui, "×", 20.0, false, pal)
                            .on_hover_text("Esc")
                            .clicked()
                        {
                            self.clear_selection();
                        }
                    }
                    if q_count > 0 {
                        let q_lbl = format!("Q: {q_count} ×");
                        if led_toggle_pill(ui, &q_lbl, true, pal.lcd_amber, pal)
                            .on_hover_text(s.queue_tip)
                            .clicked()
                        {
                            self.play_queue.clear();
                            let msg = self.tr().queue_cleared;
                            self.set_toast(msg);
                        }
                    }
                });
            }

            ui.add_space(5.0);

            // Footer is pinned in its own TopBottomPanel::bottom, so the playlist
            // fills 100% of remaining height cleanly with zero gap or clipping!
            let available_h = (ui.available_height() - 16.0).max(70.0);
            if (available_h - self.last_playlist_height).abs() > 8.0 {
                self.last_playlist_height = available_h;
                if self.playing_idx.is_some() {
                    self.scroll_to_playing = true;
                }
            }
            let mut clicked_row: Option<(usize, usize)> = None;
            let mut double_clicked_play = None;
            let mut toggled_favorite = None;

            Frame::new()
                .fill(pal.lcd_bg)
                .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
                .inner_margin(Margin::same(4))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let row_h = 21.0;
                    let total_rows = self.filtered_indices.len();

                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt("playlist_scroll")
                        .min_scrolled_height(available_h)
                        .max_height(available_h)
                        .auto_shrink([false, false]);

                    if self.scroll_to_playing {
                        if let Some(playing_idx) = self.playing_idx {
                            if let Some(vis_row) = self
                                .filtered_indices
                                .iter()
                                .position(|&i| i == playing_idx)
                            {
                                let content_h = total_rows as f32 * row_h;
                                let max_scroll = (content_h - available_h).max(0.0);
                                let target_y = (vis_row as f32 * row_h
                                    - (available_h - row_h) * 0.45)
                                    .clamp(0.0, max_scroll);
                                scroll = scroll.vertical_scroll_offset(target_y);
                            }
                        }
                        self.scroll_to_playing = false;
                    }

                    scroll.show_rows(ui, row_h, total_rows, |ui, row_range| {
                        if total_rows == 0 {
                            ui.centered_and_justified(|ui| {
                                let msg = if self.scanning {
                                    s.pl_scanning
                                } else if self.tracks.is_empty() {
                                    s.pl_empty
                                } else if self.config.favorites_only && fav_count == 0 {
                                    s.pl_no_favorites
                                } else {
                                    s.pl_no_match
                                };
                                ui.label(
                                    RichText::new(msg)
                                        .font(FontId::monospace(11.5))
                                        .color(pal.lcd_green_dim),
                                );
                            });
                            return;
                        }

                        for vis_row in row_range {
                            let idx = self.filtered_indices[vis_row];
                            let track = &self.tracks[idx];
                            let is_playing = self.playing_idx == Some(idx);
                            let is_inspected = self.inspected_idx == Some(idx);
                            let is_selected = self.selected_paths.contains(&track.path);
                            let q_pos = self.queue_position(&track.path);
                            let is_fav = self.config.favorites.contains(&track.path);

                            let (rect, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), row_h),
                                Sense::click(),
                            );

                            let star_rect = Rect::from_min_max(
                                Pos2::new(rect.left() + 2.0, rect.top()),
                                Pos2::new(rect.left() + 20.0, rect.bottom()),
                            );
                            let star_hovered = resp
                                .hover_pos()
                                .map(|p| star_rect.contains(p))
                                .unwrap_or(false);
                            let clicked_star = resp.clicked()
                                && resp
                                    .interact_pointer_pos()
                                    .map(|p| star_rect.contains(p))
                                    .unwrap_or(false);

                            let bg = if is_playing {
                                pal.pl_active_bg
                            } else if is_selected {
                                Color32::from_rgba_unmultiplied(16, 70, 92, 185)
                            } else if is_inspected {
                                pal.pl_selected_bg
                            } else if resp.hovered() {
                                Color32::from_rgb(12, 26, 36)
                            } else {
                                Color32::TRANSPARENT
                            };
                            if bg != Color32::TRANSPARENT {
                                ui.painter().rect_filled(rect, 1.0, bg);
                            }
                            if is_selected {
                                let bar = Rect::from_min_max(
                                    rect.left_top(),
                                    Pos2::new(rect.left() + 2.5, rect.bottom()),
                                );
                                ui.painter().rect_filled(bar, 0.0, pal.lcd_cyan);
                            }

                            // Crisp vector 5-point favorite star (zero glyph/font issues!)
                            paint_star(
                                ui.painter(),
                                star_rect.center(),
                                5.5,
                                is_fav,
                                if is_fav {
                                    pal.lcd_amber
                                } else if star_hovered {
                                    pal.lcd_amber.gamma_multiply(0.75)
                                } else {
                                    pal.text_muted.gamma_multiply(0.45)
                                },
                            );

                            let text_col = if is_playing {
                                Color32::WHITE
                            } else if is_selected {
                                pal.lcd_cyan
                            } else if is_inspected {
                                Color32::from_rgb(165, 255, 200)
                            } else {
                                pal.lcd_green
                            };

                            let prefix = if is_playing { "▶ " } else { "" };
                            let left_text =
                                format!("{prefix}{:>3}. {}", vis_row + 1, track.display_label());

                            let dur_str = format_duration(track.duration);
                            let mut badge_str = String::new();
                            if let Some(qp) = q_pos {
                                badge_str.push_str(&format!("[{qp}] "));
                            }
                            match (&track.ai_model, track.has_prompt_or_lyrics) {
                                (Some(m), _) => badge_str.push_str(&format!("[{m}] ")),
                                (None, true) if track.ai_provider.is_some() => {
                                    badge_str.push_str("[AI] ");
                                }
                                _ => {}
                            }
                            if track.format_badge != "MP3" {
                                badge_str.push_str(&format!("[{}] ", track.format_badge));
                            }
                            if track.has_sidecar {
                                badge_str.push_str("[DOC] ");
                            }
                            let right_reserved =
                                54.0 + if badge_str.is_empty() { 0.0 } else { 150.0 };

                            let text_left_x = rect.left() + 22.0;
                            let clip_left = Rect::from_min_max(
                                Pos2::new(text_left_x, rect.top()),
                                Pos2::new(
                                    (rect.right() - right_reserved).max(text_left_x + 40.0),
                                    rect.bottom(),
                                ),
                            );
                            ui.painter().with_clip_rect(clip_left).text(
                                Pos2::new(text_left_x, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                left_text,
                                FontId::monospace(11.5),
                                text_col,
                            );

                            if !badge_str.is_empty() {
                                ui.painter().text(
                                    Pos2::new(rect.right() - 52.0, rect.center().y),
                                    egui::Align2::RIGHT_CENTER,
                                    badge_str,
                                    FontId::monospace(9.5),
                                    if q_pos.is_some() {
                                        pal.lcd_cyan
                                    } else {
                                        pal.lcd_amber
                                    },
                                );
                            }

                            ui.painter().text(
                                Pos2::new(rect.right() - 6.0, rect.center().y),
                                egui::Align2::RIGHT_CENTER,
                                dur_str,
                                FontId::monospace(11.5),
                                text_col,
                            );

                            if clicked_star {
                                toggled_favorite = Some(idx);
                            } else if resp.double_clicked() {
                                double_clicked_play = Some(idx);
                            } else if resp.clicked() {
                                clicked_row = Some((vis_row, idx));
                            }

                            if star_hovered {
                                resp.on_hover_text(s.tip_fav_star);
                            }
                        }
                    });
                });

            if let Some(idx) = toggled_favorite {
                self.toggle_favorite(idx);
            } else if let Some(idx) = double_clicked_play {
                if let Some(track) = self.tracks.get(idx) {
                    if self.selected_paths.contains(&track.path) && self.selected_paths.len() >= 2 {
                        self.selection_loop_active = true;
                    } else if self.selection_loop_active {
                        self.selection_loop_active = false;
                    }
                }
                self.play_track(idx, ctx);
            } else if let Some((vis_row, idx)) = clicked_row {
                let mods = ui.input(|i| i.modifiers);
                if mods.ctrl || mods.command {
                    // Standard Ctrl+Click: if starting a multi-selection after clicking a track,
                    // include the anchor track too so Click -> Ctrl+Click -> Ctrl+Click selects all 3!
                    if self.selected_paths.is_empty() {
                        if let Some(anchor_vis) = self.selection_anchor {
                            if anchor_vis != vis_row {
                                if let Some(&anchor_idx) = self.filtered_indices.get(anchor_vis) {
                                    if let Some(anchor_t) = self.tracks.get(anchor_idx) {
                                        self.selected_paths.insert(anchor_t.path.clone());
                                    }
                                }
                            }
                        }
                    }
                    if let Some(track) = self.tracks.get(idx) {
                        let p = track.path.clone();
                        if !self.selected_paths.remove(&p) {
                            self.selected_paths.insert(p);
                        }
                    }
                    self.selection_anchor = Some(vis_row);
                    self.selection_loop_active = self.selected_paths.len() >= 2;
                    self.inspect_track(idx, ctx);
                } else if mods.shift {
                    let anchor = self.selection_anchor.unwrap_or(vis_row);
                    let (lo, hi) = if anchor <= vis_row {
                        (anchor, vis_row)
                    } else {
                        (vis_row, anchor)
                    };
                    self.selected_paths.clear();
                    for r in lo..=hi {
                        if let Some(&t_idx) = self.filtered_indices.get(r) {
                            if let Some(t) = self.tracks.get(t_idx) {
                                self.selected_paths.insert(t.path.clone());
                            }
                        }
                    }
                    self.selection_loop_active = self.selected_paths.len() >= 2;
                    self.inspect_track(idx, ctx);
                } else {
                    self.clear_selection();
                    self.selection_anchor = Some(vis_row);
                    self.inspect_track(idx, ctx);
                }
            }
        });
    }

    fn draw_radio_panel(&mut self, ui: &mut Ui, pal: ThemePalette) {
        let s = self.tr();
        let is_online_tab = self.radio_source_tab == RadioSourceTab::Online;
        let title_str = if is_online_tab {
            if self.radio_online_searching {
                format!("{}  [{} ...]", s.radio_title, s.radio_src_online)
            } else {
                format!(
                    "{}  [{}: {} {}]",
                    s.radio_title,
                    s.radio_src_online,
                    self.radio_online_results.len(),
                    s.radio_stations_word
                )
            }
        } else {
            format!(
                "{}  [{} / {} {}]",
                s.radio_title,
                self.radio_filtered_indices.len(),
                self.radio_all.len(),
                s.radio_stations_word
            )
        };
        let mut trigger_online_search = false;
        winamp_module_frame(ui, pal, |ui| {
            draw_winamp_titlebar(ui, &title_str, false, pal, |ui| {
                if !is_online_tab {
                    let sync_lbl = if self.radio_syncing {
                        "..."
                    } else {
                        s.radio_btn_update
                    };
                    if bevel_button(ui, sync_lbl, 76.0, self.radio_syncing, pal)
                        .on_hover_text(s.radio_tip_update)
                        .clicked()
                    {
                        self.start_radio_sync();
                    }
                    if bevel_button(ui, s.radio_btn_add, 50.0, self.show_add_radio_bar, pal)
                        .on_hover_text(s.radio_add_hint)
                        .clicked()
                    {
                        self.show_add_radio_bar = !self.show_add_radio_bar;
                    }
                    if self.playing_radio_idx.is_some()
                        && bevel_button(ui, "◎", 24.0, false, pal)
                            .on_hover_text("Center active radio")
                            .clicked()
                    {
                        self.scroll_to_playing_radio = true;
                    }
                }
                if led_toggle_pill(
                    ui,
                    "PROXY",
                    self.config.radio_proxy_url.is_some() || self.show_proxy_bar,
                    if self.config.radio_proxy_url.is_some() {
                        pal.lcd_amber
                    } else {
                        pal.lcd_cyan
                    },
                    pal,
                )
                .on_hover_text(s.radio_proxy_tip)
                .clicked()
                {
                    self.show_proxy_bar = !self.show_proxy_bar;
                    if self.show_proxy_bar {
                        self.proxy_input = self.config.radio_proxy_url.clone().unwrap_or_default();
                    }
                }
                let _ = led_toggle_pill(ui, s.tab_radio, true, pal.lcd_cyan, pal);
                if led_toggle_pill(ui, s.tab_files, false, pal.lcd_green, pal).clicked() {
                    self.playlist_mode = PlaylistViewMode::Files;
                    if self.playing_idx.is_some() {
                        self.scroll_to_playing = true;
                    }
                }
            });

            ui.add_space(5.0);

            if is_online_tab {
                // Row 1: Source pills + full-width Query box + Clear + Search button
                ui.horizontal(|ui| {
                    if led_toggle_pill(ui, s.radio_src_curated, false, pal.lcd_green, pal).clicked()
                    {
                        self.radio_source_tab = RadioSourceTab::Curated;
                    }
                    let _ = led_toggle_pill(ui, s.radio_src_online, true, pal.lcd_amber, pal)
                        .on_hover_text(RADIO_BROWSER_HOME_URL);

                    let right_reserve = if self.radio_online_query.is_empty() {
                        78.0
                    } else {
                        108.0
                    };
                    let search_w = (ui.available_width() - right_reserve).max(120.0);
                    let resp = ui.add_sized(
                        [search_w, 22.0],
                        egui::TextEdit::singleline(&mut self.radio_online_query)
                            .hint_text(s.radio_online_search_hint)
                            .font(FontId::monospace(11.5))
                            .text_color(pal.lcd_green),
                    );
                    if self.focus_search_next {
                        resp.request_focus();
                        self.focus_search_next = false;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        trigger_online_search = true;
                    }
                    if !self.radio_online_query.is_empty()
                        && bevel_button(ui, "×", 22.0, false, pal).clicked()
                    {
                        self.radio_online_query.clear();
                        trigger_online_search = true;
                    }
                    let btn_lbl = if self.radio_online_searching {
                        "..."
                    } else {
                        s.radio_online_btn_search
                    };
                    if bevel_button(ui, btn_lbl, 68.0, self.radio_online_searching, pal).clicked() {
                        trigger_online_search = true;
                    }
                });

                // Row 2: Quality chips (ALL / HQ 192+ / FLAC) + Country + Sort order
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    if led_toggle_pill(
                        ui,
                        s.radio_online_quality_all,
                        self.radio_online_quality == RadioBrowserQuality::All,
                        pal.lcd_green,
                        pal,
                    )
                    .clicked()
                    {
                        self.radio_online_quality = RadioBrowserQuality::All;
                        trigger_online_search = true;
                    }
                    if led_toggle_pill(
                        ui,
                        "HQ 192+",
                        self.radio_online_quality == RadioBrowserQuality::Hq192,
                        pal.lcd_cyan,
                        pal,
                    )
                    .clicked()
                    {
                        self.radio_online_quality = RadioBrowserQuality::Hq192;
                        trigger_online_search = true;
                    }
                    if led_toggle_pill(
                        ui,
                        "FLAC",
                        self.radio_online_quality == RadioBrowserQuality::Flac,
                        pal.lcd_amber,
                        pal,
                    )
                    .clicked()
                    {
                        self.radio_online_quality = RadioBrowserQuality::Flac;
                        trigger_online_search = true;
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let order_lbl = match self.radio_online_order {
                            RadioBrowserOrder::Clicks => s.radio_online_order_clicks,
                            RadioBrowserOrder::Votes => s.radio_online_order_votes,
                            RadioBrowserOrder::Bitrate => s.radio_online_order_bitrate,
                        };
                        egui::ComboBox::from_id_salt("radio_online_order_combo")
                            .selected_text(
                                RichText::new(order_lbl)
                                    .font(FontId::monospace(10.0))
                                    .color(pal.lcd_amber),
                            )
                            .width(92.0)
                            .show_ui(ui, |ui| {
                                for &(ord, lbl) in &[
                                    (RadioBrowserOrder::Clicks, s.radio_online_order_clicks),
                                    (RadioBrowserOrder::Votes, s.radio_online_order_votes),
                                    (RadioBrowserOrder::Bitrate, s.radio_online_order_bitrate),
                                ] {
                                    if ui
                                        .selectable_label(self.radio_online_order == ord, lbl)
                                        .clicked()
                                    {
                                        self.radio_online_order = ord;
                                        trigger_online_search = true;
                                    }
                                }
                            });
                        ui.label(
                            RichText::new(s.sort_label)
                                .font(FontId::monospace(10.0))
                                .color(pal.text_muted),
                        );

                        ui.add_space(6.0);

                        let cur_cc_lbl = self
                            .radio_online_country
                            .as_deref()
                            .map(|cc| {
                                RADIO_BROWSER_COUNTRIES
                                    .iter()
                                    .find(|(code, _)| code.eq_ignore_ascii_case(cc))
                                    .map(|(_, label)| truncate_label(label, 15))
                                    .unwrap_or_else(|| cc.to_string())
                            })
                            .unwrap_or_else(|| truncate_label(s.radio_online_all_countries, 15));
                        egui::ComboBox::from_id_salt("radio_online_country_combo")
                            .selected_text(
                                RichText::new(cur_cc_lbl)
                                    .font(FontId::monospace(10.0))
                                    .color(pal.lcd_cyan),
                            )
                            .width(126.0)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        self.radio_online_country.is_none(),
                                        s.radio_online_all_countries,
                                    )
                                    .clicked()
                                {
                                    self.radio_online_country = None;
                                    trigger_online_search = true;
                                }
                                ui.separator();
                                for &(code, label) in RADIO_BROWSER_COUNTRIES {
                                    let is_sel = self
                                        .radio_online_country
                                        .as_deref()
                                        .map(|c| c.eq_ignore_ascii_case(code))
                                        .unwrap_or(false);
                                    if ui.selectable_label(is_sel, label).clicked() {
                                        self.radio_online_country = Some(code.to_string());
                                        trigger_online_search = true;
                                    }
                                }
                            });
                        ui.label(
                            RichText::new(s.radio_online_country_label)
                                .font(FontId::monospace(10.0))
                                .color(pal.text_muted),
                        );
                    });
                });
            } else {
                // Curated directory Source pills + Search + Genre filter row
                let mut play_first_filtered = false;
                let mut genre_changed = false;
                ui.horizontal(|ui| {
                    let _ = led_toggle_pill(ui, s.radio_src_curated, true, pal.lcd_green, pal);
                    if led_toggle_pill(ui, s.radio_src_online, false, pal.lcd_amber, pal)
                        .on_hover_text(RADIO_BROWSER_HOME_URL)
                        .clicked()
                    {
                        self.radio_source_tab = RadioSourceTab::Online;
                        if !self.radio_online_loaded_once && !self.radio_online_searching {
                            trigger_online_search = true;
                        }
                    }

                    let curated_reserve = if self.radio_filter_query.is_empty() {
                        234.0
                    } else {
                        264.0
                    };
                    let filter_w = (ui.available_width() - curated_reserve).max(110.0);
                    let resp = ui.add_sized(
                        [filter_w, 22.0],
                        egui::TextEdit::singleline(&mut self.radio_filter_query)
                            .hint_text(s.radio_search_hint)
                            .font(FontId::monospace(11.5))
                            .text_color(pal.lcd_green),
                    );
                    if self.focus_search_next {
                        resp.request_focus();
                        self.focus_search_next = false;
                    }
                    if resp.changed() {
                        self.rebuild_radio_filtered_indices();
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        play_first_filtered = true;
                    }
                    if !self.radio_filter_query.is_empty()
                        && bevel_button(ui, "×", 22.0, false, pal).clicked()
                    {
                        self.radio_filter_query.clear();
                        self.rebuild_radio_filtered_indices();
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let selected_lbl = self
                            .radio_selected_genre
                            .as_deref()
                            .map(|g| truncate_label(g, 19))
                            .unwrap_or_else(|| s.radio_all_genres.to_string());
                        egui::ComboBox::from_id_salt("radio_genre_combo")
                            .selected_text(
                                RichText::new(selected_lbl)
                                    .font(FontId::monospace(10.0))
                                    .color(pal.lcd_amber),
                            )
                            .width(146.0)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        self.radio_selected_genre.is_none(),
                                        s.radio_all_genres,
                                    )
                                    .clicked()
                                {
                                    self.radio_selected_genre = None;
                                    genre_changed = true;
                                }
                                ui.separator();
                                for g in &self.radio_genres {
                                    let is_sel =
                                        self.radio_selected_genre.as_deref() == Some(g.as_str());
                                    if ui.selectable_label(is_sel, g).clicked() {
                                        self.radio_selected_genre = Some(g.clone());
                                        genre_changed = true;
                                    }
                                }
                            });
                        ui.label(
                            RichText::new(s.radio_genre_label)
                                .font(FontId::monospace(10.0))
                                .color(pal.text_muted),
                        );
                    });
                });
                if genre_changed {
                    self.rebuild_radio_filtered_indices();
                }
                if play_first_filtered {
                    if let Some(&first_idx) = self.radio_filtered_indices.first() {
                        self.play_radio_station(first_idx);
                    }
                }
            }
            if trigger_online_search {
                self.start_radio_browser_search();
            }

            // Radio Recording control bar (REC toggle, By-Song / Single-File mode, Max Minutes, Folder)
            ui.add_space(4.0);
            let rec_status = self.audio.recording_status();
            let rec_active = rec_status.active;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let rec_lbl = if rec_active { "■ REC" } else { "● REC" };
                if led_toggle_pill(ui, rec_lbl, rec_active, pal.lcd_red, pal)
                    .on_hover_text(s.rec_tip)
                    .clicked()
                {
                    self.toggle_radio_recording();
                }

                let mode_lbl = match self.config.radio_record_mode {
                    RadioRecordMode::ByTrack => s.rec_mode_track,
                    RadioRecordMode::SingleFile => s.rec_mode_single,
                };
                if led_toggle_pill(
                    ui,
                    mode_lbl,
                    self.config.radio_record_mode == RadioRecordMode::ByTrack,
                    pal.lcd_amber,
                    pal,
                )
                .on_hover_text(s.rec_mode_tip)
                .clicked()
                {
                    self.config.radio_record_mode = match self.config.radio_record_mode {
                        RadioRecordMode::ByTrack => RadioRecordMode::SingleFile,
                        RadioRecordMode::SingleFile => RadioRecordMode::ByTrack,
                    };
                    self.mark_config_dirty();
                    self.sync_active_recorder_settings();
                }

                if self.config.radio_record_mode == RadioRecordMode::ByTrack {
                    let cur_url = self.active_radio_url().map(ToString::to_string);
                    let cur_station_name = self
                        .playing_radio_station()
                        .map(|st| st.name.clone());
                    let cur_split = self.config.effective_radio_split_mode(cur_url.as_deref());
                    let is_override = self.config.has_radio_split_override(cur_url.as_deref());
                    let split_lbl = match cur_split {
                        RadioSplitMode::Auto => "SPLIT: AUTO".to_string(),
                        RadioSplitMode::DelaySecs(0) => "SPLIT: 0s".to_string(),
                        RadioSplitMode::DelaySecs(secs) => format!("SPLIT: +{secs}s"),
                    };
                    let split_col = if is_override {
                        pal.lcd_amber
                    } else if cur_split == RadioSplitMode::Auto {
                        pal.lcd_green
                    } else {
                        pal.lcd_cyan
                    };
                    let split_tip = match &cur_station_name {
                        Some(st_name) => format!("{}\n({st_name})", s.rec_split_tip),
                        None => s.rec_split_tip.to_string(),
                    };
                    let mut new_split: Option<RadioSplitMode> = None;
                    egui::ComboBox::from_id_salt("radio_rec_split_mode")
                        .selected_text(
                            RichText::new(split_lbl)
                                .font(FontId::monospace(9.5))
                                .color(split_col),
                        )
                        .width(104.0)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(
                                    cur_split == RadioSplitMode::Auto,
                                    s.rec_split_auto,
                                )
                                .clicked()
                            {
                                new_split = Some(RadioSplitMode::Auto);
                            }
                            if ui
                                .selectable_label(
                                    cur_split == RadioSplitMode::DelaySecs(0),
                                    s.rec_split_immediate,
                                )
                                .clicked()
                            {
                                new_split = Some(RadioSplitMode::DelaySecs(0));
                            }
                            for &secs in &[3u16, 5, 8, 10, 12, 15, 20] {
                                if ui
                                    .selectable_label(
                                        cur_split == RadioSplitMode::DelaySecs(secs),
                                        format!("+{secs}s"),
                                    )
                                    .clicked()
                                {
                                    new_split = Some(RadioSplitMode::DelaySecs(secs));
                                }
                            }
                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("+s:")
                                        .font(FontId::monospace(9.5))
                                        .color(pal.text_muted),
                                );
                                let mut custom_secs = match cur_split {
                                    RadioSplitMode::DelaySecs(n) => n,
                                    RadioSplitMode::Auto => 5,
                                };
                                let dv = ui.add(
                                    egui::DragValue::new(&mut custom_secs)
                                        .range(0..=60)
                                        .speed(1),
                                );
                                if dv.changed() {
                                    new_split = Some(RadioSplitMode::DelaySecs(custom_secs));
                                }
                            });
                        })
                        .response
                        .on_hover_text(split_tip);
                    if let Some(chosen) = new_split {
                        self.config.set_radio_split_mode(cur_url.as_deref(), chosen);
                        self.mark_config_dirty();
                        self.sync_active_recorder_settings();
                    }
                } else if self.config.radio_record_mode == RadioRecordMode::SingleFile {
                    let max_lbl = if self.config.radio_record_max_mins == 0 {
                        format!("MAX: {}", s.rec_max_unlimited)
                    } else {
                        format!("MAX: {}m", self.config.radio_record_max_mins)
                    };
                    let mut mins_changed = false;
                    egui::ComboBox::from_id_salt("radio_rec_max_mins")
                        .selected_text(
                            RichText::new(max_lbl)
                                .font(FontId::monospace(9.5))
                                .color(pal.lcd_cyan),
                        )
                        .width(104.0)
                        .show_ui(ui, |ui| {
                            for &(mins, label) in &[
                                (0u32, s.rec_max_unlimited),
                                (15, "15 min"),
                                (30, "30 min"),
                                (45, "45 min"),
                                (60, "60 min (1h)"),
                                (90, "90 min"),
                                (120, "120 min (2h)"),
                                (180, "180 min (3h)"),
                            ] {
                                if ui
                                    .selectable_label(
                                        self.config.radio_record_max_mins == mins,
                                        label,
                                    )
                                    .clicked()
                                {
                                    self.config.radio_record_max_mins = mins;
                                    mins_changed = true;
                                }
                            }
                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("min:")
                                        .font(FontId::monospace(9.5))
                                        .color(pal.text_muted),
                                );
                                let dv = ui.add(
                                    egui::DragValue::new(&mut self.config.radio_record_max_mins)
                                        .range(0..=1440)
                                        .speed(1),
                                );
                                if dv.changed() {
                                    mins_changed = true;
                                }
                            });
                        })
                        .response
                        .on_hover_text(s.rec_max_tip);
                    if mins_changed {
                        self.mark_config_dirty();
                        self.sync_active_recorder_settings();
                    }
                }

                let dir_tip = match &self.config.radio_record_dir {
                    Some(p) => format!("{}\n{}", s.rec_dir_tip, p.display()),
                    None => s.rec_dir_tip.to_string(),
                };
                if bevel_button(ui, "DIR", 38.0, self.config.radio_record_dir.is_some(), pal)
                    .on_hover_text(dir_tip)
                    .clicked()
                {
                    self.pick_radio_record_dir();
                }

                if rec_active {
                    let fname = rec_status
                        .current_file_name
                        .as_deref()
                        .unwrap_or("...");
                    let elapsed_txt = rec_status
                        .file_started_at
                        .map(|t| format!("{} • ", format_duration(t.elapsed())))
                        .unwrap_or_default();
                    let size_txt = format_bytes_compact(rec_status.current_bytes);
                    let files_suffix = if rec_status.files_saved > 0 {
                        format!(" • {} file", rec_status.files_saved)
                    } else {
                        String::new()
                    };
                    let pending_suffix = if rec_status.pending_split_title.is_some() {
                        " • …"
                    } else {
                        ""
                    };
                    let rec_lbl_resp = ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "{fname} ({elapsed_txt}{size_txt}{files_suffix}{pending_suffix})"
                            ))
                            .font(FontId::monospace(9.5))
                            .color(pal.lcd_red),
                        )
                        .truncate(),
                    );
                    if let Some(next_t) = &rec_status.pending_split_title {
                        rec_lbl_resp.on_hover_text(format!("→ {next_t}"));
                    }
                } else if let Some(err) = &rec_status.last_error {
                    ui.add(
                        egui::Label::new(
                            RichText::new(err)
                                .font(FontId::monospace(9.5))
                                .color(pal.lcd_red),
                        )
                        .truncate(),
                    );
                } else if let Some(dir) = &self.config.radio_record_dir {
                    let short = dir
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| format!("→ {n}"))
                        .unwrap_or_else(|| dir.display().to_string());
                    ui.add(
                        egui::Label::new(
                            RichText::new(short)
                                .font(FontId::monospace(9.5))
                                .color(pal.text_muted),
                        )
                        .truncate(),
                    );
                }
            });

            // Optional inline HTTP/HTTPS Proxy bar (proxy-or-fail)
            if self.show_proxy_bar {
                ui.add_space(4.0);
                let mut apply_proxy = false;
                let mut clear_proxy = false;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("PROXY:")
                            .font(FontId::monospace(10.0))
                            .color(pal.lcd_amber),
                    );
                    let proxy_w = (ui.available_width() - 156.0).max(140.0);
                    let presp = ui.add_sized(
                        [proxy_w, 22.0],
                        egui::TextEdit::singleline(&mut self.proxy_input)
                            .hint_text(s.radio_proxy_hint)
                            .font(FontId::monospace(10.5))
                            .text_color(pal.lcd_cyan),
                    );
                    if presp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        apply_proxy = true;
                    }
                    if bevel_button(ui, "OK", 38.0, true, pal).clicked() {
                        apply_proxy = true;
                    }
                    if bevel_button(ui, s.btn_clear, 54.0, false, pal).clicked() {
                        clear_proxy = true;
                    }
                    if bevel_button(ui, "×", 22.0, false, pal).clicked() {
                        self.show_proxy_bar = false;
                    }
                });
                if clear_proxy {
                    self.proxy_input.clear();
                    self.config.radio_proxy_url = None;
                    set_radio_proxy(None);
                    self.mark_config_dirty();
                    self.show_proxy_bar = false;
                    let msg = s.radio_proxy_cleared;
                    self.set_toast(msg);
                } else if apply_proxy {
                    match validate_proxy_url(&self.proxy_input) {
                        Ok(Some(valid)) => {
                            self.config.radio_proxy_url = Some(valid.clone());
                            set_radio_proxy(Some(valid.clone()));
                            self.mark_config_dirty();
                            self.show_proxy_bar = false;
                            self.set_toast(format!("{} {valid}", s.radio_proxy_saved));
                        }
                        Ok(None) => {
                            self.config.radio_proxy_url = None;
                            set_radio_proxy(None);
                            self.mark_config_dirty();
                            self.show_proxy_bar = false;
                            let msg = s.radio_proxy_cleared;
                            self.set_toast(msg);
                        }
                        Err(err) => self.set_toast(err),
                    }
                }
            }

            // Optional inline Add / Import URL bar (Curated mode)
            if !is_online_tab && self.show_add_radio_bar {
                ui.add_space(4.0);
                let mut trigger_import = false;
                ui.horizontal(|ui| {
                    let name_w = 130.0;
                    ui.add_sized(
                        [name_w, 22.0],
                        egui::TextEdit::singleline(&mut self.add_radio_name)
                            .hint_text("Name (optional)")
                            .font(FontId::monospace(10.5))
                            .text_color(pal.text_main),
                    );
                    let url_w = (ui.available_width() - 84.0).max(140.0);
                    let uresp = ui.add_sized(
                        [url_w, 22.0],
                        egui::TextEdit::singleline(&mut self.add_radio_url)
                            .hint_text(s.radio_add_hint)
                            .font(FontId::monospace(10.5))
                            .text_color(pal.lcd_cyan),
                    );
                    if uresp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        trigger_import = true;
                    }
                    let add_lbl = if self.radio_importing { "..." } else { "ADD" };
                    if bevel_button(ui, add_lbl, 46.0, self.radio_importing, pal).clicked() {
                        trigger_import = true;
                    }
                    if bevel_button(ui, "×", 22.0, false, pal).clicked() {
                        self.show_add_radio_bar = false;
                    }
                });
                if trigger_import {
                    self.start_radio_import();
                }
                if !self.config.radio_subscriptions.is_empty() {
                    ui.add_space(3.0);
                    let mut remove_sub: Option<String> = None;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(s.radio_subs_label)
                                .font(FontId::monospace(9.5))
                                .color(pal.text_muted),
                        );
                        for sub_url in &self.config.radio_subscriptions {
                            let short = sub_url
                                .rsplit('/')
                                .next()
                                .filter(|p| !p.is_empty())
                                .unwrap_or(sub_url);
                            let chip_lbl = format!("{} ×", truncate_label(short, 24));
                            if bevel_button(ui, &chip_lbl, (chip_lbl.len() as f32 * 6.5 + 14.0).clamp(56.0, 180.0), false, pal)
                                .on_hover_text(sub_url)
                                .clicked()
                            {
                                remove_sub = Some(sub_url.clone());
                            }
                        }
                    });
                    if let Some(rm) = remove_sub {
                        self.push_radio_undo();
                        self.config.radio_subscriptions.retain(|u| u != &rm);
                        self.mark_config_dirty();
                        let msg = s.radio_sub_removed;
                        self.set_toast(msg);
                        self.start_radio_sync();
                    }
                }
            }

            ui.add_space(5.0);

            let available_h = (ui.available_height() - 16.0).max(70.0);

            if is_online_tab {
                let mut online_clicked_inspect = None;
                let mut online_double_clicked_play = None;
                let mut online_save_station: Option<(RadioBrowserStation, bool)> = None;
                let active_url = if self.audio.is_live_stream() {
                    self.active_radio_url().map(ToString::to_string)
                } else {
                    None
                };

                Frame::new()
                    .fill(pal.lcd_bg)
                    .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let row_h = 21.0;
                        let total_rows = self.radio_online_results.len();

                        let scroll = egui::ScrollArea::vertical()
                            .id_salt("radio_online_results_scroll")
                            .min_scrolled_height(available_h)
                            .max_height(available_h)
                            .auto_shrink([false, false]);

                        scroll.show_rows(ui, row_h, total_rows, |ui, row_range| {
                            if self.radio_online_searching && total_rows == 0 {
                                ui.centered_and_justified(|ui| {
                                    ui.label(
                                        RichText::new(s.radio_online_searching)
                                            .font(FontId::monospace(11.5))
                                            .color(pal.lcd_amber),
                                    );
                                });
                                return;
                            }
                            if total_rows == 0 {
                                ui.centered_and_justified(|ui| {
                                    let (msg, col) = if let Some(err) = &self.radio_online_error {
                                        (err.as_str(), pal.lcd_red)
                                    } else {
                                        (s.radio_online_empty, pal.lcd_green_dim)
                                    };
                                    ui.label(
                                        RichText::new(msg)
                                            .font(FontId::monospace(11.0))
                                            .color(col),
                                    );
                                });
                                return;
                            }

                            for vis_row in row_range {
                                let rb = &self.radio_online_results[vis_row];
                                let is_playing = active_url.as_deref() == Some(rb.url.as_str());
                                let is_inspected = self.radio_online_inspected_idx == Some(vis_row);
                                let is_fav = self.config.favorite_radios.contains(&rb.url);
                                let is_custom_saved =
                                    self.config.custom_radios.iter().any(|c| c.url == rb.url);
                                let is_saved =
                                    is_custom_saved || self.radio_all.iter().any(|st| st.url == rb.url);

                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), row_h),
                                    Sense::click(),
                                );

                                let star_rect = Rect::from_min_max(
                                    Pos2::new(rect.left() + 2.0, rect.top()),
                                    Pos2::new(rect.left() + 20.0, rect.bottom()),
                                );
                                let save_rect = Rect::from_min_max(
                                    Pos2::new(rect.right() - 22.0, rect.top()),
                                    Pos2::new(rect.right() - 2.0, rect.bottom()),
                                );
                                let star_hovered = resp
                                    .hover_pos()
                                    .map(|p| star_rect.contains(p))
                                    .unwrap_or(false);
                                let save_hovered = resp
                                    .hover_pos()
                                    .map(|p| save_rect.contains(p))
                                    .unwrap_or(false);
                                let clicked_star = resp.clicked()
                                    && resp
                                        .interact_pointer_pos()
                                        .map(|p| star_rect.contains(p))
                                        .unwrap_or(false);
                                let clicked_save = resp.clicked()
                                    && resp
                                        .interact_pointer_pos()
                                        .map(|p| save_rect.contains(p))
                                        .unwrap_or(false);

                                let bg = if is_playing {
                                    pal.pl_active_bg
                                } else if is_inspected {
                                    pal.pl_selected_bg
                                } else if resp.hovered() {
                                    Color32::from_rgb(12, 26, 36)
                                } else {
                                    Color32::TRANSPARENT
                                };
                                if bg != Color32::TRANSPARENT {
                                    ui.painter().rect_filled(rect, 1.0, bg);
                                }

                                paint_star(
                                    ui.painter(),
                                    star_rect.center(),
                                    5.5,
                                    is_fav,
                                    if is_fav {
                                        pal.lcd_amber
                                    } else if star_hovered {
                                        pal.lcd_amber.gamma_multiply(0.75)
                                    } else {
                                        pal.text_muted.gamma_multiply(0.45)
                                    },
                                );

                                let text_col = if is_playing {
                                    Color32::WHITE
                                } else if is_inspected {
                                    Color32::from_rgb(165, 255, 200)
                                } else {
                                    pal.lcd_green
                                };

                                let prefix = if is_playing { "▶ " } else { "" };
                                let left_text = format!("{prefix}{:>3}. {}", vis_row + 1, rb.name);
                                let q_badge = rb.quality_badge();
                                let meta_badge = match (rb.country_code.is_empty(), q_badge.is_empty()) {
                                    (false, false) => format!("[{}] [{q_badge}]", rb.country_code),
                                    (false, true) => format!("[{}]", rb.country_code),
                                    (true, false) => format!("[{q_badge}]"),
                                    (true, true) => String::new(),
                                };
                                let right_reserved = 158.0;

                                let text_left_x = rect.left() + 22.0;
                                let clip_left = Rect::from_min_max(
                                    Pos2::new(text_left_x, rect.top()),
                                    Pos2::new(
                                        (rect.right() - right_reserved).max(text_left_x + 40.0),
                                        rect.bottom(),
                                    ),
                                );
                                ui.painter().with_clip_rect(clip_left).text(
                                    Pos2::new(text_left_x, rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    left_text,
                                    FontId::monospace(11.5),
                                    text_col,
                                );

                                if !meta_badge.is_empty() {
                                    let badge_col = if rb.is_flac() {
                                        pal.lcd_amber
                                    } else if rb.bitrate >= 192 {
                                        pal.lcd_green
                                    } else {
                                        pal.lcd_cyan
                                    };
                                    ui.painter().text(
                                        Pos2::new(rect.right() - 26.0, rect.center().y),
                                        egui::Align2::RIGHT_CENTER,
                                        meta_badge,
                                        FontId::monospace(9.5),
                                        badge_col,
                                    );
                                }

                                let (save_glyph, save_col) = if is_custom_saved {
                                    if save_hovered {
                                        ("×", pal.lcd_red)
                                    } else {
                                        ("●", pal.lcd_green)
                                    }
                                } else if is_saved {
                                    ("●", pal.lcd_green.gamma_multiply(0.75))
                                } else if save_hovered {
                                    ("+", pal.lcd_amber)
                                } else {
                                    ("+", pal.lcd_cyan)
                                };
                                ui.painter().text(
                                    save_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    save_glyph,
                                    FontId::monospace(11.5),
                                    save_col,
                                );

                                if clicked_star {
                                    online_save_station = Some((rb.clone(), true));
                                } else if clicked_save {
                                    online_save_station = Some((rb.clone(), false));
                                } else if resp.double_clicked() {
                                    online_double_clicked_play = Some(vis_row);
                                } else if resp.clicked() {
                                    online_clicked_inspect = Some(vis_row);
                                }

                                if star_hovered {
                                    resp.on_hover_text(s.tip_fav_star);
                                } else if save_hovered {
                                    resp.on_hover_text(if is_custom_saved {
                                        s.radio_online_remove_tip
                                    } else if is_saved {
                                        s.radio_online_already_saved
                                    } else {
                                        s.radio_online_save_tip
                                    });
                                } else if !rb.tags.is_empty() {
                                    resp.on_hover_text(format!("{} — {}", rb.name, rb.tags));
                                }
                            }
                        });
                    });

                if let Some((rb, also_fav)) = online_save_station {
                    self.save_online_radio_station(&rb, also_fav);
                } else if let Some(idx) = online_double_clicked_play {
                    self.play_online_radio_station(idx);
                } else if let Some(idx) = online_clicked_inspect {
                    self.radio_online_inspected_idx = Some(idx);
                }
                return;
            }

            let mut clicked_inspect = None;
            let mut double_clicked_play = None;
            let mut toggled_favorite = None;
            let mut removed_custom_url: Option<String> = None;

            Frame::new()
                .fill(pal.lcd_bg)
                .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
                .inner_margin(Margin::same(4))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let row_h = 21.0;
                    let total_rows = self.radio_filtered_indices.len();

                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt("radio_playlist_scroll")
                        .min_scrolled_height(available_h)
                        .max_height(available_h)
                        .auto_shrink([false, false]);

                    if self.scroll_to_playing_radio {
                        if let Some(playing_idx) = self.playing_radio_idx {
                            if let Some(vis_row) = self
                                .radio_filtered_indices
                                .iter()
                                .position(|&i| i == playing_idx)
                            {
                                let content_h = total_rows as f32 * row_h;
                                let max_scroll = (content_h - available_h).max(0.0);
                                let target_y = (vis_row as f32 * row_h
                                    - (available_h - row_h) * 0.45)
                                    .clamp(0.0, max_scroll);
                                scroll = scroll.vertical_scroll_offset(target_y);
                            }
                        }
                        self.scroll_to_playing_radio = false;
                    }

                    scroll.show_rows(ui, row_h, total_rows, |ui, row_range| {
                        if total_rows == 0 {
                            ui.centered_and_justified(|ui| {
                                let msg = if self.config.radio_favorites_only {
                                    s.radio_no_favs
                                } else {
                                    s.pl_no_match
                                };
                                ui.label(
                                    RichText::new(msg)
                                        .font(FontId::monospace(11.5))
                                        .color(pal.lcd_green_dim),
                                );
                            });
                            return;
                        }

                        for vis_row in row_range {
                            let idx = self.radio_filtered_indices[vis_row];
                            let st = &self.radio_all[idx];
                            let is_playing =
                                self.audio.is_live_stream() && self.playing_radio_idx == Some(idx);
                            let is_inspected = self.inspected_radio_idx == Some(idx);
                            let is_fav = self.config.favorite_radios.contains(&st.url);

                            let (rect, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), row_h),
                                Sense::click(),
                            );

                            let star_rect = Rect::from_min_max(
                                Pos2::new(rect.left() + 2.0, rect.top()),
                                Pos2::new(rect.left() + 20.0, rect.bottom()),
                            );
                            let del_rect = Rect::from_min_max(
                                Pos2::new(rect.right() - 20.0, rect.top()),
                                Pos2::new(rect.right() - 2.0, rect.bottom()),
                            );
                            let star_hovered = resp
                                .hover_pos()
                                .map(|p| star_rect.contains(p))
                                .unwrap_or(false);
                            let clicked_star = resp.clicked()
                                && resp
                                    .interact_pointer_pos()
                                    .map(|p| star_rect.contains(p))
                                    .unwrap_or(false);
                            let clicked_del = st.custom
                                && resp.clicked()
                                && resp
                                    .interact_pointer_pos()
                                    .map(|p| del_rect.contains(p))
                                    .unwrap_or(false);

                            let bg = if is_playing {
                                pal.pl_active_bg
                            } else if is_inspected {
                                pal.pl_selected_bg
                            } else if resp.hovered() {
                                Color32::from_rgb(12, 26, 36)
                            } else {
                                Color32::TRANSPARENT
                            };
                            if bg != Color32::TRANSPARENT {
                                ui.painter().rect_filled(rect, 1.0, bg);
                            }

                            paint_star(
                                ui.painter(),
                                star_rect.center(),
                                5.5,
                                is_fav,
                                if is_fav {
                                    pal.lcd_amber
                                } else if star_hovered {
                                    pal.lcd_amber.gamma_multiply(0.75)
                                } else {
                                    pal.text_muted.gamma_multiply(0.45)
                                },
                            );

                            let text_col = if is_playing {
                                Color32::WHITE
                            } else if is_inspected {
                                Color32::from_rgb(165, 255, 200)
                            } else {
                                pal.lcd_green
                            };

                            let prefix = if is_playing { "▶ " } else { "" };
                            let left_text = format!("{prefix}{:>3}. {}", vis_row + 1, st.name);
                            let genre_short = truncate_label(&st.genre, 24);
                            let badge_text = if st.custom {
                                format!("[{genre_short}]")
                            } else {
                                format!("[{genre_short}]")
                            };
                            let right_reserved = 180.0;

                            let text_left_x = rect.left() + 22.0;
                            let clip_left = Rect::from_min_max(
                                Pos2::new(text_left_x, rect.top()),
                                Pos2::new(
                                    (rect.right() - right_reserved).max(text_left_x + 40.0),
                                    rect.bottom(),
                                ),
                            );
                            ui.painter().with_clip_rect(clip_left).text(
                                Pos2::new(text_left_x, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                left_text,
                                FontId::monospace(11.5),
                                text_col,
                            );

                            let badge_right = if st.custom {
                                rect.right() - 24.0
                            } else {
                                rect.right() - 6.0
                            };
                            ui.painter().text(
                                Pos2::new(badge_right, rect.center().y),
                                egui::Align2::RIGHT_CENTER,
                                badge_text,
                                FontId::monospace(9.5),
                                if st.custom { pal.lcd_amber } else { pal.lcd_cyan },
                            );

                            if st.custom {
                                ui.painter().text(
                                    del_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "×",
                                    FontId::monospace(11.0),
                                    pal.lcd_red,
                                );
                            }

                            if clicked_del {
                                removed_custom_url = Some(st.url.clone());
                            } else if clicked_star {
                                toggled_favorite = Some(idx);
                            } else if resp.double_clicked() {
                                double_clicked_play = Some(idx);
                            } else if resp.clicked() {
                                clicked_inspect = Some(idx);
                            }

                            if star_hovered {
                                resp.on_hover_text(s.tip_fav_star);
                            }
                        }
                    });
                });

            if let Some(url) = removed_custom_url {
                self.remove_custom_radio(&url);
            } else if let Some(idx) = toggled_favorite {
                self.toggle_radio_favorite(idx);
            } else if let Some(idx) = double_clicked_play {
                self.play_radio_station(idx);
            } else if let Some(idx) = clicked_inspect {
                self.inspected_radio_idx = Some(idx);
            }
        });
    }

    fn draw_status_footer(&self, ui: &mut Ui, pal: ThemePalette) {
        let s = self.tr();
        // Match effective 2-layer opacity (CentralPanel + module frame) so footer blends seamlessly
        let op = self.config.opacity.clamp(0.0, 1.0);
        let eff_a = ((1.0 - (1.0 - op) * (1.0 - op)) * 255.0).round() as u8;
        let footer_bg = Color32::from_rgba_unmultiplied(
            pal.chassis_bg.r(),
            pal.chassis_bg.g(),
            pal.chassis_bg.b(),
            eff_a,
        );
        egui::Panel::bottom("nanoamp_status_footer")
            .exact_size(22.0)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(footer_bg)
                    .stroke(Stroke::new(1.0_f32, pal.outer_border))
                    .inner_margin(Margin::symmetric(8, 3)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let left_max = (ui.available_width() - 330.0).max(150.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(left_max, 16.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            if let Some((msg, since)) = &self.status_toast {
                                if since.elapsed() < Duration::from_secs(4) {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(msg)
                                                .font(FontId::monospace(10.0))
                                                .color(pal.lcd_amber),
                                        )
                                        .truncate(),
                                    );
                                    return;
                                }
                            }
                            let rec_st = self.audio.recording_status();
                            if rec_st.active {
                                let fname = rec_st.current_file_name.as_deref().unwrap_or("...");
                                let sz = format_bytes_compact(rec_st.current_bytes);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("● REC  {fname} ({sz})"))
                                            .font(FontId::monospace(10.0))
                                            .color(pal.lcd_red),
                                    )
                                    .truncate(),
                                );
                            } else if let Some(err) = &self.audio.last_error {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(err)
                                            .font(FontId::monospace(10.0))
                                            .color(pal.lcd_red),
                                    )
                                    .truncate(),
                                );
                            } else if let Some(dir) = &self.active_folder {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!(
                                            "{} {}",
                                            s.folder_label,
                                            dir.display()
                                        ))
                                        .font(FontId::monospace(10.0))
                                        .color(pal.text_muted),
                                    )
                                    .truncate(),
                                );
                            }
                        },
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(10.0); // keep clear of bottom-right resize grip
                        ui.add(
                            egui::Label::new(
                                RichText::new(s.footer_hint)
                                    .font(FontId::monospace(9.5))
                                    .color(pal.text_muted),
                            )
                            .truncate(),
                        );
                    });
                });
            });
    }
}

impl eframe::App for NanoAmpApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) {
            self.save_resume_state();
            self.single_instance.shutdown();
            self.hotkeys.shutdown();
            self.tray.shutdown();
            self.audio.stop();
            self.config.save();
            self.config_dirty = false;
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            return;
        }

        // Single-instance IPC: handle files/folders opened from Windows Explorer or CLI
        for incoming in self.single_instance.poll() {
            let should_focus = incoming.paths.is_empty() || incoming.mode == OpenMode::Play;
            if should_focus {
                if self.hidden_to_tray {
                    self.restore_from_tray(ctx);
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
            }
            if !incoming.paths.is_empty() {
                self.open_external_paths(incoming.paths, incoming.mode, true);
            }
        }

        // Phase 2.1: Poll native Win32 Global Media Keys & Hotkeys
        for ev in self.hotkeys.poll() {
            match ev {
                GlobalKeyEvent::PlayPause => self.toggle_play_pause(ctx),
                GlobalKeyEvent::Next => {
                    if self.is_radio_active() {
                        self.next_radio_station();
                    } else {
                        self.next_track(ctx, false);
                    }
                }
                GlobalKeyEvent::Prev => {
                    if self.is_radio_active() {
                        self.prev_radio_station();
                    } else {
                        self.prev_track(ctx);
                    }
                }
                GlobalKeyEvent::Stop => self.audio.stop(),
            }
        }

        // Phase 2.2: Poll native Windows System Tray icon & context menu events
        while let Some(ev) = self.tray.try_recv() {
            match ev {
                TrayEvent::Restore => self.restore_from_tray(ctx),
                TrayEvent::PlayPause => self.toggle_play_pause(ctx),
                TrayEvent::Next => {
                    if self.is_radio_active() {
                        self.next_radio_station();
                    } else {
                        self.next_track(ctx, false);
                    }
                }
                TrayEvent::Prev => {
                    if self.is_radio_active() {
                        self.prev_radio_station();
                    } else {
                        self.prev_track(ctx);
                    }
                }
                TrayEvent::Stop => self.audio.stop(),
                TrayEvent::Exit => {
                    self.request_instant_close(ctx);
                    return;
                }
            }
        }
        if self.hidden_to_tray {
            self.update_tray_tooltip();
        }
        let pal = self.pal();
        if !self.applied_initial_window_level {
            self.applied_initial_window_level = true;
            pal.apply_to_ctx(ctx);
            if self.config.always_on_top {
                self.apply_always_on_top(ctx);
            }
            self.sync_window_height(ctx);
        }
        self.update_ui_scale(ctx);
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame_time).as_secs_f32();
        self.last_frame_time = now;

        // Fire debounced single-click on top-left visualizer if no double-click arrived
        if let Some(clicked_at) = self.vis_pending_click {
            if clicked_at.elapsed() >= Duration::from_millis(220) {
                self.vis_pending_click = None;
                self.cycle_visualizer_mode();
            } else {
                ctx.request_repaint_after(Duration::from_millis(30));
            }
        }

        self.poll_scanner(ctx);
        self.poll_radio_tasks();
        self.poll_radio_artwork(ctx);

        // Poll async audio device list refresh (never blocks UI on flaky Bluetooth/USB drivers)
        if let Some(rx) = &self.devices_rx {
            if let Ok(devs) = rx.try_recv() {
                self.output_devices = devs;
                self.devices_rx = None;
            }
        }

        // Non-blocking audio disconnect watchdog & automatic fallback to System Default
        if let Some(notice) = self.audio.poll_health() {
            self.config.output_device = None;
            self.devices_rx = Some(spawn_device_list_fetch());
            self.mark_config_dirty();
            self.set_toast(notice);
        }

        if self.audio.is_finished() {
            if let Some((SleepTimerMode::EndOfTrack, action)) = self.sleep_timer {
                self.sleep_timer = None;
                self.apply_effective_volume();
                match action {
                    SleepTimerAction::StopPlayback => self.audio.stop(),
                    SleepTimerAction::CloseApp => {
                        self.request_instant_close(ctx);
                        return;
                    }
                }
            } else {
                self.next_track(ctx, true);
            }
        }

        // Phase 1.4: Sleep Timer countdown & smooth final 10-second fade-out
        if let Some((SleepTimerMode::AfterMinutes(deadline), action)) = self.sleep_timer {
            let now_st = Instant::now();
            if now_st >= deadline {
                self.sleep_timer = None;
                self.apply_effective_volume();
                match action {
                    SleepTimerAction::StopPlayback => {
                        self.audio.stop();
                        self.set_toast("ZZZ — Stopped");
                    }
                    SleepTimerAction::CloseApp => {
                        self.request_instant_close(ctx);
                        return;
                    }
                }
            } else {
                let rem_secs = deadline.duration_since(now_st).as_secs_f32();
                if rem_secs <= 10.0 {
                    let fade = (rem_secs / 10.0).clamp(0.0, 1.0);
                    self.dsp.set_volume(self.effective_volume() * fade);
                }
            }
        }

        // Phase 1.6: A-B Section Loop enforcement
        if self.audio.state() == PlaybackState::Playing && !self.audio.is_live_stream() {
            if let (Some(a), Some(b)) = (self.ab_loop_a, self.ab_loop_b) {
                if b > a + 0.2 && self.audio.position().as_secs_f32() >= b {
                    let _ = self.audio.seek(Duration::from_secs_f32(a));
                }
            }
        }

        let is_playing = self.audio.state() == PlaybackState::Playing;
        self.spectrum.update(&self.audio.tap, is_playing, dt);
        if is_playing {
            self.marquee_offset += dt * 36.0;
        }

        let is_dragging = self.dragger.update(ctx);

        self.handle_shortcuts(ctx);
        self.handle_drag_and_drop(ctx, pal);
        if !is_dragging {
            handle_borderless_resize(ctx);
        }

        if !self.config.windowshade {
            self.draw_status_footer(ui, pal);
        }

        let mut measured_content_h = 0.0_f32;
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(pal.outer_bg)
                    .stroke(Stroke::new(1.0_f32, pal.outer_border))
                    .inner_margin(Margin::same(3)),
            )
            .show(ui, |ui| {
                let inner = ui.vertical(|ui| {
                    if self.config.windowshade {
                        self.draw_windowshade_bar(ui, ctx, pal);
                    } else {
                        self.draw_main_deck(ui, ctx, pal);

                        if self.config.show_eq {
                            ui.add_space(4.0);
                            self.draw_equalizer_panel(ui, pal);
                        }

                        if self.config.show_prompt {
                            ui.add_space(4.0);
                            self.draw_prompt_inspector_panel(ui, ctx, pal);
                        }

                        if self.config.show_playlist {
                            ui.add_space(4.0);
                            self.draw_playlist_panel(ui, ctx, pal);
                        }
                    }
                });
                measured_content_h = inner.response.rect.height();
            });

        // For fixed-height layouts (Main Deck only, Main Deck + EQ, Windowshade),
        // snap window height to the exact measured content height with zero wasted space!
        let is_fixed_layout =
            self.config.windowshade || (!self.config.show_prompt && !self.config.show_playlist);
        if self.auto_fit_frames > 0 && is_fixed_layout && measured_content_h > 20.0 {
            self.auto_fit_frames -= 1;
            let footer_h = if self.config.windowshade { 0.0 } else { 22.0 };
            let exact_h = (measured_content_h + 8.0 + footer_h).ceil();
            let screen = ctx.content_rect();
            if (screen.height() - exact_h).abs() > 1.5 {
                let w = self.current_window_width(ctx);
                request_window_size(ctx, Vec2::new(w, exact_h));
                ctx.request_repaint();
            }
        }

        paint_resize_grip(ctx, pal);

        // Optional built-in framebuffer screenshot mode (`--screenshot <out.png>`)
        if let Some(dest) = self.screenshot_out.clone() {
            if !self.screenshot_requested
                && !self.scanning
                && (!is_fixed_layout || self.auto_fit_frames == 0)
                && self.started_at.elapsed() >= Duration::from_millis(500)
            {
                self.screenshot_requested = true;
                self.screenshot_out = None;
                let ctx_clone = ctx.clone();
                ctx.request_screenshot(move |img| {
                    let _ = image::save_buffer(
                        &dest,
                        img.as_raw(),
                        img.width() as u32,
                        img.height() as u32,
                        image::ColorType::Rgba8,
                    );
                    ctx_clone.send_viewport_cmd(ViewportCommand::Close);
                    ctx_clone.request_repaint();
                });
            }
            ctx.request_repaint_after(Duration::from_millis(32));
        }

        if self.config_dirty && self.last_config_save.elapsed() > Duration::from_millis(600) {
            self.config.save();
            self.config_dirty = false;
            self.last_config_save = Instant::now();
        }

        let bars_settling = self.spectrum.peaks.iter().any(|&p| p > 0.005);
        if is_playing
            || self.scanning
            || self.radio_syncing
            || self.radio_importing
            || self.radio_online_searching
            || self.radio_cover_fetching
            || self.radio_lyrics_fetching
            || self.local_lyrics_fetching
            || self.audio.is_buffering()
            || bars_settling
        {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_resume_state();
        self.single_instance.shutdown();
        self.hotkeys.shutdown();
        self.tray.shutdown();
        self.audio.stop();
        self.config.save();
        self.config_dirty = false;
        // Exit cleanly and immediately once audio, active recording, tray icon, and config are flushed
        // so detached WASAPI/HTTP threads cannot delay process teardown.
        std::process::exit(0);
    }
}

// ============================================================================
// M3U / M3U8 Playlist Helpers
// ============================================================================

fn is_m3u_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8"))
        .unwrap_or(false)
}

fn parse_m3u_playlist(path: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let p = PathBuf::from(line);
        let resolved = if p.is_absolute() { p } else { base_dir.join(p) };
        out.push(resolved);
    }
    out
}

// ============================================================================
// Prompt / Lyrics / Raw Tags Tab Views
// ============================================================================

fn draw_prompt_style_tab(
    ui: &mut Ui,
    d: &TrackDetails,
    s: &'static Strings,
    pal: ThemePalette,
) {
    let mut anything = false;

    if let Some(prompt) = &d.explicit_prompt {
        anything = true;
        section_header(ui, s.sec_main_prompt, pal.lcd_amber);
        Frame::new()
            .fill(pal.lcd_bg)
            .stroke(Stroke::new(1.0_f32, pal.lcd_amber.gamma_multiply(0.35)))
            .inner_margin(Margin::same(7))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        RichText::new(prompt)
                            .color(Color32::from_rgb(255, 236, 178))
                            .font(FontId::proportional(12.5)),
                    )
                    .wrap(),
                );
            });
        ui.add_space(6.0);
    }

    if !d.style_tags.is_empty() {
        anything = true;
        section_header(ui, s.sec_style_tags, pal.lcd_amber);
        ui.horizontal_wrapped(|ui| {
            for tag in &d.style_tags {
                chip_badge(ui, tag, pal.lcd_amber);
            }
        });
        ui.add_space(6.0);
    }

    if !d.production_notes.is_empty() {
        anything = true;
        section_header(ui, s.sec_production, pal.lcd_cyan);
        ui.horizontal_wrapped(|ui| {
            for tag in &d.production_notes {
                chip_badge(ui, tag, pal.lcd_cyan);
            }
        });
        ui.add_space(6.0);
    }

    if !d.negative_tags.is_empty() {
        anything = true;
        section_header(ui, s.sec_negative_tags, pal.lcd_red);
        ui.horizontal_wrapped(|ui| {
            for tag in &d.negative_tags {
                chip_badge(ui, tag, pal.lcd_red);
            }
        });
        ui.add_space(6.0);
    }

    if !d.extra_prompt_meta.is_empty() {
        anything = true;
        section_header(ui, s.sec_extra_meta, pal.lcd_green);
        for (k, v) in &d.extra_prompt_meta {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("{k}:"))
                        .font(FontId::monospace(11.0))
                        .color(pal.lcd_green)
                        .strong(),
                );
                ui.label(RichText::new(v).color(pal.text_main).size(12.0));
            });
        }
        ui.add_space(6.0);
    }

    if !d.arrangement_directives.is_empty() {
        anything = true;
        section_header(ui, s.sec_directives, pal.lcd_green);
        Frame::new()
            .fill(pal.lcd_bg)
            .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                for dir in &d.arrangement_directives {
                    ui.add(
                        egui::Label::new(
                            RichText::new(dir)
                                .font(FontId::monospace(11.0))
                                .color(pal.lcd_amber),
                        )
                        .wrap(),
                    );
                }
            });
    }

    if !anything {
        ui.label(
            RichText::new(s.no_structured_prompt)
                .color(pal.text_muted)
                .size(12.0),
        );
    }
}

fn draw_lyrics_tab(
    ui: &mut Ui,
    d: &TrackDetails,
    active_pos_secs: Option<f32>,
    last_synced_idx: &mut Option<usize>,
    s: &'static Strings,
    pal: ThemePalette,
) -> Option<f32> {
    let mut seek_req = None;

    // Phase 1.8: Synchronized Karaoke Lyrics (.lrc / ID3v2 SYLT)
    if !d.synced_lyrics.is_empty() {
        let active_idx = active_pos_secs.and_then(|pos| {
            d.synced_lyrics
                .iter()
                .rposition(|line| pos >= line.time_secs)
        });
        let should_scroll = active_idx.is_some() && active_idx != *last_synced_idx;
        if active_idx.is_some() {
            *last_synced_idx = active_idx;
        }

        ui.label(
            RichText::new(s.lrc_synced_hint)
                .font(FontId::monospace(9.5))
                .color(pal.lcd_cyan),
        );
        ui.add_space(3.0);

        Frame::new()
            .fill(pal.lcd_bg)
            .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                for (i, line) in d.synced_lyrics.iter().enumerate() {
                    let is_cur = active_idx == Some(i);
                    let is_past = active_idx.map(|a| i < a).unwrap_or(false);
                    let ts = format_duration(Duration::from_secs_f32(line.time_secs));
                    let col = if is_cur {
                        pal.lcd_green
                    } else if is_past {
                        pal.text_muted
                    } else {
                        pal.text_main
                    };

                    let row_resp = ui
                        .horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("[{ts}]"))
                                    .font(FontId::monospace(10.0))
                                    .color(if is_cur { pal.lcd_amber } else { pal.text_muted }),
                            );
                            let txt = RichText::new(&line.text)
                                .font(FontId::proportional(if is_cur { 13.5 } else { 12.0 }))
                                .color(col);
                            let txt = if is_cur { txt.strong() } else { txt };
                            ui.add(egui::Label::new(txt).wrap().sense(Sense::click()))
                        })
                        .inner;

                    if is_cur {
                        let r = row_resp.rect.expand2(Vec2::new(4.0, 1.5));
                        ui.painter().rect_filled(
                            r,
                            2.0,
                            pal.lcd_green.gamma_multiply(0.10),
                        );
                        if should_scroll {
                            row_resp.scroll_to_me(Some(Align::Center));
                        }
                    }
                    if row_resp.clicked() && active_pos_secs.is_some() {
                        seek_req = Some(line.time_secs);
                    }
                }
            });
        return seek_req;
    }

    let Some(lyrics) = &d.lyrics else {
        ui.label(
            RichText::new(s.no_lyrics_found)
                .color(pal.text_muted)
                .size(12.0),
        );
        return None;
    };

    Frame::new()
        .fill(pal.lcd_bg)
        .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            for line in lyrics.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    ui.add_space(4.0);
                } else if trimmed.starts_with('[') && trimmed.ends_with(']') {
                    let lower = trimmed.to_ascii_lowercase();
                    let col = if lower.starts_with("[negative") {
                        pal.lcd_red
                    } else if lower.starts_with("[production") {
                        pal.lcd_cyan
                    } else {
                        pal.lcd_amber
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(trimmed)
                                .font(FontId::monospace(11.5))
                                .color(col)
                                .strong(),
                        )
                        .wrap(),
                    );
                } else if trimmed.starts_with('(') && trimmed.ends_with(')') {
                    ui.add(
                        egui::Label::new(
                            RichText::new(trimmed)
                                .font(FontId::proportional(12.0))
                                .color(Color32::from_rgb(124, 198, 180))
                                .italics(),
                        )
                        .wrap(),
                    );
                } else {
                    ui.add(
                        egui::Label::new(
                            RichText::new(trimmed)
                                .font(FontId::proportional(12.5))
                                .color(pal.text_main),
                        )
                        .wrap(),
                    );
                }
            }
        });
    None
}

fn draw_raw_tags_tab(ui: &mut Ui, d: &TrackDetails, s: &'static Strings, pal: ThemePalette) {
    section_header(ui, s.sec_raw_tags, pal.lcd_cyan);
    Frame::new()
        .fill(pal.lcd_bg)
        .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::Grid::new("raw_tags_grid")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("FILE")
                            .font(FontId::monospace(10.5))
                            .color(pal.lcd_cyan),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} ({:.2} MB)",
                            d.file_name,
                            d.file_size_bytes as f64 / (1024.0 * 1024.0)
                        ))
                        .font(FontId::monospace(10.5))
                        .color(pal.text_main),
                    );
                    ui.end_row();

                    for (k, v) in &d.raw_tags {
                        ui.label(
                            RichText::new(k)
                                .font(FontId::monospace(10.5))
                                .color(pal.lcd_amber)
                                .strong(),
                        );
                        let display_v = if v.chars().count() > 260 {
                            let cut: String = v.chars().take(260).collect();
                            format!("{cut}... [{} chars]", v.chars().count())
                        } else {
                            v.clone()
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(display_v)
                                    .font(FontId::monospace(10.5))
                                    .color(pal.text_main),
                            )
                            .wrap(),
                        );
                        ui.end_row();
                    }
                });
        });

    if !d.c2pa_fields.is_empty() {
        ui.add_space(8.0);
        section_header(ui, s.sec_c2pa, pal.lcd_green);
        Frame::new()
            .fill(pal.lcd_bg)
            .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                egui::Grid::new("c2pa_grid")
                    .num_columns(2)
                    .spacing([12.0, 4.0])
                    .striped(true)
                    .show(ui, |ui| {
                        for (k, v) in &d.c2pa_fields {
                            ui.label(
                                RichText::new(k)
                                    .font(FontId::monospace(10.0))
                                    .color(pal.lcd_green),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(v)
                                        .font(FontId::monospace(10.0))
                                        .color(pal.text_main),
                                )
                                .wrap(),
                            );
                            ui.end_row();
                        }
                    });
            });
    }

    if let (Some(path), Some(raw)) = (&d.sidecar_path, &d.sidecar_raw) {
        ui.add_space(8.0);
        section_header(
            ui,
            &format!("{} ({})", s.sec_sidecar, path.display()),
            pal.lcd_amber,
        );
        Frame::new()
            .fill(pal.lcd_bg)
            .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        RichText::new(raw)
                            .font(FontId::monospace(10.0))
                            .color(pal.text_main),
                    )
                    .wrap(),
                );
            });
    }
}

// ============================================================================
// Custom Winamp Retro Widgets & Painting Helpers
// ============================================================================

fn winamp_module_frame(ui: &mut Ui, pal: ThemePalette, add_contents: impl FnOnce(&mut Ui)) {
    let margin = if pal.hardware_chrome {
        Margin::symmetric(14, 7)
    } else {
        Margin::same(6)
    };
    let resp = Frame::new()
        .fill(pal.chassis_bg)
        .inner_margin(margin)
        .corner_radius(CornerRadius::same(if pal.hardware_chrome { 3 } else { 2 }))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui);
        });
    let r = resp.response.rect;
    let p = ui.painter();

    if pal.hardware_chrome {
        // Subtle machined top metallic specular sheen + recessed inner groove
        let alpha_scale = pal.chassis_bg.a() as f32 / 255.0;
        let hi_a = (46.0 * alpha_scale).round() as u8;
        let lo_a = (60.0 * alpha_scale).round() as u8;
        if hi_a > 2 {
            p.line_segment(
                [
                    Pos2::new(r.left() + 2.0, r.top() + 2.0),
                    Pos2::new(r.right() - 2.0, r.top() + 2.0),
                ],
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(185, 200, 225, hi_a)),
            );
            p.line_segment(
                [
                    Pos2::new(r.left() + 2.0, r.bottom() - 2.0),
                    Pos2::new(r.right() - 2.0, r.bottom() - 2.0),
                ],
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(4, 6, 10, lo_a)),
            );
        }
        paint_bevel(p, r, true, pal);
        // Industrial hex/phillips screws in the 4 rackmount corners (like social-preview!)
        let sx = 7.0;
        let sy = 9.0;
        paint_metal_screw(p, Pos2::new(r.left() + sx, r.top() + sy), pal);
        paint_metal_screw(p, Pos2::new(r.right() - sx, r.top() + sy), pal);
        if r.height() > 42.0 {
            paint_metal_screw(p, Pos2::new(r.left() + sx, r.bottom() - sy), pal);
            paint_metal_screw(p, Pos2::new(r.right() - sx, r.bottom() - sy), pal);
        }
    } else {
        paint_bevel(p, r, true, pal);
    }
}

/// Paints a crisp 3D recessed Phillips/slotted hardware screw head on metallic panels.
fn paint_metal_screw(p: &Painter, center: Pos2, pal: ThemePalette) {
    let a = pal.chassis_bg.a().max(90);
    // Outer dark recessed countersink ring
    p.circle_filled(center, 4.0, Color32::from_rgba_unmultiplied(11, 13, 20, a));
    // Metallic screw head
    p.circle_filled(center, 3.0, Color32::from_rgba_unmultiplied(78, 86, 104, a));
    // Specular highlight arc on top-left
    p.circle_stroke(
        center,
        3.0,
        Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(138, 150, 174, a)),
    );
    // Crisp Phillips cross slot
    let slot_col = Color32::from_rgba_unmultiplied(18, 22, 30, a);
    p.line_segment(
        [
            Pos2::new(center.x - 1.7, center.y),
            Pos2::new(center.x + 1.7, center.y),
        ],
        Stroke::new(1.0_f32, slot_col),
    );
    p.line_segment(
        [
            Pos2::new(center.x, center.y - 1.7),
            Pos2::new(center.x, center.y + 1.7),
        ],
        Stroke::new(1.0_f32, slot_col),
    );
}

fn paint_bevel(p: &Painter, r: Rect, raised: bool, pal: ThemePalette) {
    let (tl, br) = if raised {
        (pal.bevel_light, pal.bevel_dark)
    } else {
        (pal.bevel_dark, pal.bevel_light)
    };
    p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0_f32, tl));
    p.line_segment([r.left_top(), r.left_bottom()], Stroke::new(1.0_f32, tl));
    p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0_f32, br));
    p.line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0_f32, br));
}

fn draw_winamp_titlebar(
    ui: &mut Ui,
    title: &str,
    draggable: bool,
    pal: ThemePalette,
    right_controls: impl FnOnce(&mut Ui),
) -> Response {
    let bar_h = 22.0;
    let mut drag_resp: Option<Response> = None;
    let frame = Frame::new()
        .fill(pal.titlebar_bg)
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(bar_h - 4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let sense = if draggable {
                    Sense::click_and_drag()
                } else {
                    Sense::hover()
                };
                let title_resp = ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .font(FontId::monospace(10.5))
                            .color(pal.title_text)
                            .strong(),
                    )
                    .sense(sense),
                );

                // Place right controls first inside remaining width, then draw stripes in the exact leftover gap!
                let after_title_x = title_resp.rect.right() + 6.0;
                let right_inner = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    right_controls(ui);
                    // Remaining space between title and right controls becomes draggable stripe zone
                    let rem_w = (ui.available_width() - 4.0).max(0.0);
                    if rem_w > 6.0 {
                        let (stripe_rect, stripe_resp) =
                            ui.allocate_exact_size(Vec2::new(rem_w, 16.0), sense);
                        let p = ui.painter();
                        let x0 = stripe_rect.left().max(after_title_x);
                        let x1 = stripe_rect.right() - 4.0;
                        if x1 > x0 + 4.0 {
                            for offset in [-3.0, 0.0, 3.0] {
                                let y = stripe_rect.center().y + offset;
                                p.line_segment(
                                    [Pos2::new(x0, y), Pos2::new(x1, y)],
                                    Stroke::new(1.0_f32, pal.titlebar_stripe_hi),
                                );
                                p.line_segment(
                                    [Pos2::new(x0, y + 1.0), Pos2::new(x1, y + 1.0)],
                                    Stroke::new(1.0_f32, pal.titlebar_stripe_lo),
                                );
                            }
                        }
                        Some(stripe_resp)
                    } else {
                        None
                    }
                });

                drag_resp = Some(match right_inner.inner {
                    Some(sr) => title_resp.union(sr),
                    None => title_resp,
                });
            });
        });
    paint_bevel(ui.painter(), frame.response.rect, false, pal);
    drag_resp.unwrap_or(frame.response)
}

fn window_ctrl_button(ui: &mut Ui, symbol: &str, is_close: bool, pal: ThemePalette) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), Sense::click());
    let bg = if resp.hovered() {
        if is_close {
            Color32::from_rgb(175, 42, 42)
        } else {
            pal.btn_bg_hover
        }
    } else if resp.is_pointer_button_down_on() {
        pal.btn_bg_active
    } else {
        pal.btn_bg
    };
    let p = ui.painter();
    p.rect_filled(rect, 1.0, bg);
    paint_bevel(p, rect, !resp.is_pointer_button_down_on(), pal);
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        symbol,
        FontId::monospace(11.0),
        if resp.hovered() && is_close {
            Color32::WHITE
        } else {
            pal.text_main
        },
    );
    resp
}

fn handle_borderless_resize(ctx: &egui::Context) {
    if ctx.egui_is_using_pointer() {
        return;
    }
    let screen = ctx.content_rect();
    let edge = 5.0;
    let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
    let Some(pos) = pointer_pos else {
        return;
    };

    let left = pos.x - screen.left() <= edge;
    let right = screen.right() - pos.x <= edge;
    let top = pos.y - screen.top() <= edge;
    let bottom = screen.bottom() - pos.y <= edge;

    let dir = match (left, right, top, bottom) {
        (true, _, true, _) => Some((ResizeDirection::NorthWest, CursorIcon::ResizeNwSe)),
        (_, true, true, _) => Some((ResizeDirection::NorthEast, CursorIcon::ResizeNeSw)),
        (true, _, _, true) => Some((ResizeDirection::SouthWest, CursorIcon::ResizeNeSw)),
        (_, true, _, true) => Some((ResizeDirection::SouthEast, CursorIcon::ResizeNwSe)),
        (true, _, _, _) => Some((ResizeDirection::West, CursorIcon::ResizeHorizontal)),
        (_, true, _, _) => Some((ResizeDirection::East, CursorIcon::ResizeHorizontal)),
        (_, _, true, _) => Some((ResizeDirection::North, CursorIcon::ResizeVertical)),
        (_, _, _, true) => Some((ResizeDirection::South, CursorIcon::ResizeVertical)),
        _ => None,
    };

    if let Some((resize_dir, cursor)) = dir {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(resize_dir));
        }
    }
}

fn monitor_size(ctx: &egui::Context) -> Option<Vec2> {
    ctx.input(|i| i.viewport().monitor_size)
}

/// Resizes the window, never beyond the visible part of its monitor.
fn request_window_size(ctx: &egui::Context, size: Vec2) {
    let size = ui_scale::fit_to_monitor(size, monitor_size(ctx), ctx.zoom_factor());
    ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
}

fn paint_resize_grip(ctx: &egui::Context, pal: ThemePalette) {
    let screen = ctx.content_rect();
    let p = ctx.layer_painter(egui::LayerId::new(
        Order::Foreground,
        egui::Id::unique("resize_grip"),
    ));

    if pal.hardware_chrome {
        // Subtle machined corner brackets matching the social-preview metal frame
        let c = pal.bevel_light;
        let len = 14.0;
        let tl = screen.left_top() + Vec2::splat(1.0);
        let tr = screen.right_top() + Vec2::new(-1.0, 1.0);
        let bl = screen.left_bottom() + Vec2::new(1.0, -1.0);
        let br = screen.right_bottom() - Vec2::splat(1.0);
        let st = Stroke::new(2.0_f32, c);
        p.line_segment([tl, tl + Vec2::new(len, 0.0)], st);
        p.line_segment([tl, tl + Vec2::new(0.0, len)], st);
        p.line_segment([tr, tr + Vec2::new(-len, 0.0)], st);
        p.line_segment([tr, tr + Vec2::new(0.0, len)], st);
        p.line_segment([bl, bl + Vec2::new(len, 0.0)], st);
        p.line_segment([bl, bl + Vec2::new(0.0, -len)], st);
        p.line_segment([br, br + Vec2::new(-len, 0.0)], st);
        p.line_segment([br, br + Vec2::new(0.0, -len)], st);
    }

    let br = screen.right_bottom();
    for i in 0..3 {
        let off = 4.0 + i as f32 * 3.5;
        p.line_segment(
            [
                Pos2::new(br.x - off, br.y - 2.0),
                Pos2::new(br.x - 2.0, br.y - off),
            ],
            Stroke::new(1.0_f32, pal.bevel_light),
        );
    }
}

fn lcd_box(
    ui: &mut Ui,
    size: Vec2,
    pal: ThemePalette,
    add_contents: impl FnOnce(&mut Ui),
) -> Response {
    let resp = Frame::new()
        .fill(pal.lcd_bg)
        .inner_margin(Margin::same(4))
        .corner_radius(CornerRadius::same(if pal.hardware_chrome { 3 } else { 1 }))
        .show(ui, |ui| {
            ui.set_min_size(size - Vec2::splat(8.0));
            ui.set_max_size(size - Vec2::splat(8.0));
            add_contents(ui);
        });
    let r = resp.response.rect;
    paint_bevel(ui.painter(), r, false, pal);
    if pal.hardware_chrome {
        // Subtle dark-glass emerald bezel inner rim like the social-preview LCD screen
        ui.painter().rect_stroke(
            r.shrink(1.0),
            2.0,
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(36, 92, 78, 120)),
            egui::StrokeKind::Inside,
        );
    }
    resp.response
}

fn draw_marquee_lcd(
    ui: &mut Ui,
    text: &str,
    offset_px: f32,
    width: f32,
    pal: ThemePalette,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::click_and_drag());
    let p = ui.painter();
    p.rect_filled(rect, 1.0, pal.lcd_bg);
    paint_bevel(p, rect, false, pal);

    let font = FontId::monospace(11.5);
    let galley = p.layout_no_wrap(text.to_string(), font, pal.lcd_green);
    let text_w = galley.size().x;
    let inner = rect.shrink2(Vec2::new(6.0, 1.0));
    let cp = p.with_clip_rect(inner);

    if text_w <= inner.width() {
        cp.galley(
            Pos2::new(inner.left(), inner.center().y - galley.size().y * 0.5),
            galley,
            pal.lcd_green,
        );
    } else {
        let gap = 48.0;
        let cycle = text_w + gap;
        let shift = offset_px % cycle;
        let y = inner.center().y - galley.size().y * 0.5;
        cp.galley(Pos2::new(inner.left() - shift, y), galley.clone(), pal.lcd_green);
        cp.galley(Pos2::new(inner.left() - shift + cycle, y), galley, pal.lcd_green);
    }
    resp
}

fn lcd_badge(ui: &mut Ui, val: &str, unit: &str, col: Color32, pal: ThemePalette) {
    Frame::new()
        .fill(pal.lcd_bg)
        .stroke(Stroke::new(1.0_f32, pal.bevel_dark))
        .inner_margin(Margin::symmetric(4, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(val)
                    .font(FontId::monospace(10.5))
                    .color(col)
                    .strong(),
            );
        });
    ui.label(
        RichText::new(unit)
            .font(FontId::monospace(9.5))
            .color(pal.text_muted),
    );
}

fn lcd_pill(ui: &mut Ui, text: &str, col: Color32, pal: ThemePalette) {
    Frame::new()
        .fill(pal.lcd_bg)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(30, 38, 52)))
        .inner_margin(Margin::symmetric(5, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .font(FontId::monospace(9.5))
                    .color(col)
                    .strong(),
            );
        });
}

fn chip_badge(ui: &mut Ui, text: &str, col: Color32) {
    Frame::new()
        .fill(Color32::from_rgb(16, 20, 30))
        .stroke(Stroke::new(1.0_f32, col.gamma_multiply(0.45)))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).font(FontId::monospace(10.5)).color(col));
        });
}

fn section_header(ui: &mut Ui, title: &str, col: Color32) {
    ui.label(
        RichText::new(title)
            .font(FontId::monospace(10.0))
            .color(col)
            .strong(),
    );
    ui.add_space(2.0);
}

fn bevel_button(
    ui: &mut Ui,
    label: &str,
    width: f32,
    active: bool,
    pal: ThemePalette,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::click());
    let bg = if active {
        Color32::from_rgb(24, 52, 40)
    } else if resp.is_pointer_button_down_on() {
        pal.btn_bg_active
    } else if resp.hovered() {
        pal.btn_bg_hover
    } else {
        pal.btn_bg
    };
    let p = ui.painter();
    let rad = if pal.hardware_chrome { 2.0 } else { 1.0 };
    p.rect_filled(rect, rad, bg);
    paint_bevel(p, rect, !(active || resp.is_pointer_button_down_on()), pal);
    if pal.hardware_chrome && !resp.is_pointer_button_down_on() {
        p.line_segment(
            [
                Pos2::new(rect.left() + 2.0, rect.top() + 2.0),
                Pos2::new(rect.right() - 2.0, rect.top() + 2.0),
            ],
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(180, 195, 220, 32)),
        );
    }
    let txt_col = if active { pal.lcd_green } else { pal.text_main };
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::monospace(11.0),
        txt_col,
    );
    resp
}

fn led_toggle_pill(
    ui: &mut Ui,
    label: &str,
    on: bool,
    led_col: Color32,
    pal: ThemePalette,
) -> Response {
    let w = (label.chars().count() as f32 * 6.8 + 18.0).max(28.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 18.0), Sense::click());
    let p = ui.painter();
    let bg = if on {
        Color32::from_rgb(20, 32, 30)
    } else if resp.hovered() {
        pal.btn_bg_hover
    } else {
        pal.btn_bg
    };
    p.rect_filled(rect, 1.0, bg);
    paint_bevel(p, rect, !on, pal);

    let led_center = Pos2::new(rect.left() + 6.5, rect.center().y);
    let dot_col = if on {
        led_col
    } else {
        Color32::from_rgb(36, 42, 54)
    };
    p.circle_filled(led_center, 2.5, dot_col);

    p.text(
        Pos2::new(rect.left() + 13.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::monospace(9.5),
        if on { led_col } else { pal.text_muted },
    );
    resp
}

fn draw_live_stream_bar(ui: &mut Ui, buffering: bool, phase: f32, pal: ThemePalette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::hover());
    let p = ui.painter();

    let groove = Rect::from_min_max(
        Pos2::new(rect.left(), rect.center().y - 4.0),
        Pos2::new(rect.right(), rect.center().y + 4.0),
    );
    p.rect_filled(groove, 1.0, pal.lcd_bg);
    paint_bevel(p, groove, false, pal);

    let inner = groove.shrink(1.0);
    if buffering {
        // Animated Winamp buffering scanner pulse
        let seg_w = (inner.width() * 0.22).max(36.0);
        let travel = (inner.width() - seg_w).max(1.0);
        let t = ((phase * 0.015).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
        let x0 = inner.left() + travel * t;
        let pulse = Rect::from_min_max(
            Pos2::new(x0, inner.top()),
            Pos2::new(x0 + seg_w, inner.bottom()),
        );
        p.rect_filled(pulse, 0.0, pal.lcd_amber);
    } else {
        p.rect_filled(inner, 0.0, pal.lcd_cyan.gamma_multiply(0.45));
    }

    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        if buffering {
            "CONNECTING / BUFFERING..."
        } else {
            "● LIVE STREAM"
        },
        FontId::monospace(9.0),
        if buffering { pal.lcd_amber } else { pal.lcd_green },
    );
}

fn winamp_seek_bar(
    ui: &mut Ui,
    cur_secs: f32,
    total_secs: f32,
    ab_loop: (Option<f32>, Option<f32>),
    pal: ThemePalette,
) -> Option<(f32, bool)> {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::click_and_drag());
    let p = ui.painter();

    let groove = Rect::from_min_max(
        Pos2::new(rect.left(), rect.center().y - 4.0),
        Pos2::new(rect.right(), rect.center().y + 4.0),
    );
    p.rect_filled(groove, 1.0, pal.lcd_bg);
    paint_bevel(p, groove, false, pal);

    let frac = if total_secs > 0.01 {
        (cur_secs / total_secs).clamp(0.0, 1.0)
    } else {
        0.0
    };

    if frac > 0.0 {
        let fill = Rect::from_min_max(
            Pos2::new(groove.left() + 1.0, groove.top() + 1.0),
            Pos2::new(
                groove.left() + 1.0 + (groove.width() - 2.0) * frac,
                groove.bottom() - 1.0,
            ),
        );
        p.rect_filled(fill, 0.0, pal.seek_fill);
    }

    // Phase 1.6: A-B Loop markers & shaded span on seekbar
    if total_secs > 0.01 {
        let inner_w = (groove.width() - 2.0).max(1.0);
        if let (Some(a), Some(b)) = ab_loop {
            let fa = (a / total_secs).clamp(0.0, 1.0);
            let fb = (b / total_secs).clamp(0.0, 1.0);
            let xa = groove.left() + 1.0 + inner_w * fa;
            let xb = groove.left() + 1.0 + inner_w * fb;
            if xb > xa {
                let ab_rect = Rect::from_min_max(
                    Pos2::new(xa, groove.top() + 1.0),
                    Pos2::new(xb, groove.bottom() - 1.0),
                );
                p.rect_filled(ab_rect, 0.0, pal.lcd_amber.gamma_multiply(0.32));
            }
            p.line_segment(
                [Pos2::new(xa, rect.top()), Pos2::new(xa, rect.bottom())],
                Stroke::new(2.0_f32, pal.lcd_amber),
            );
            p.line_segment(
                [Pos2::new(xb, rect.top()), Pos2::new(xb, rect.bottom())],
                Stroke::new(2.0_f32, pal.lcd_amber),
            );
        } else if let Some(a) = ab_loop.0 {
            let fa = (a / total_secs).clamp(0.0, 1.0);
            let xa = groove.left() + 1.0 + inner_w * fa;
            p.line_segment(
                [Pos2::new(xa, rect.top()), Pos2::new(xa, rect.bottom())],
                Stroke::new(2.0_f32, pal.lcd_cyan),
            );
        }
    }

    let thumb_w = 22.0;
    let usable = (rect.width() - thumb_w).max(1.0);
    let tx = rect.left() + usable * frac;
    let thumb = Rect::from_min_max(
        Pos2::new(tx, rect.top() + 1.0),
        Pos2::new(tx + thumb_w, rect.bottom() - 1.0),
    );
    p.rect_filled(thumb, 1.0, pal.thumb_fill);
    paint_bevel(p, thumb, true, pal);
    p.line_segment(
        [
            Pos2::new(thumb.center().x, thumb.top() + 3.0),
            Pos2::new(thumb.center().x, thumb.bottom() - 3.0),
        ],
        Stroke::new(1.0_f32, pal.lcd_green),
    );

    if total_secs <= 0.01 {
        return None;
    }

    let pointer_secs = resp.interact_pointer_pos().map(|pos| {
        let f = ((pos.x - rect.left() - thumb_w * 0.5) / usable).clamp(0.0, 1.0);
        f * total_secs
    });

    if resp.drag_stopped() || resp.clicked() {
        pointer_secs.map(|s| (s, true))
    } else if resp.dragged() {
        pointer_secs.map(|s| (s, false))
    } else {
        None
    }
}

fn winamp_volume_bar(ui: &mut Ui, volume: &mut f32, width: f32, pal: ThemePalette) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 14.0), Sense::click_and_drag());
    let mut changed = false;
    if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let v = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
            if (*volume - v).abs() > 0.002 {
                *volume = v;
                changed = true;
            }
        }
    }

    let p = ui.painter();
    p.rect_filled(rect, 1.0, pal.lcd_bg);
    paint_bevel(p, rect, false, pal);

    let fill_col = if *volume > 0.85 {
        pal.spec_high
    } else if *volume > 0.60 {
        pal.spec_mid
    } else {
        pal.spec_low
    };
    let fill_w = (rect.width() - 2.0) * volume.clamp(0.0, 1.0);
    p.rect_filled(
        Rect::from_min_max(
            Pos2::new(rect.left() + 1.0, rect.top() + 2.0),
            Pos2::new(rect.left() + 1.0 + fill_w, rect.bottom() - 2.0),
        ),
        0.0,
        fill_col,
    );

    let kx = rect.left() + 4.0 + (rect.width() - 8.0) * volume.clamp(0.0, 1.0);
    let knob = Rect::from_center_size(Pos2::new(kx, rect.center().y), Vec2::new(8.0, 12.0));
    p.rect_filled(knob, 1.0, pal.thumb_fill);
    paint_bevel(p, knob, true, pal);

    changed
}

fn winamp_balance_bar(
    ui: &mut Ui,
    balance: &mut f32,
    width: f32,
    s: &'static Strings,
    pal: ThemePalette,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 14.0), Sense::click_and_drag());
    let mut changed = false;
    if resp.double_clicked() {
        *balance = 0.0;
        changed = true;
    } else if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let mut b =
                ((pos.x - rect.left()) / rect.width().max(1.0) * 2.0 - 1.0).clamp(-1.0, 1.0);
            if b.abs() < 0.08 {
                b = 0.0;
            }
            if (*balance - b).abs() > 0.005 {
                *balance = b;
                changed = true;
            }
        }
    }

    let p = ui.painter();
    p.rect_filled(rect, 1.0, pal.lcd_bg);
    paint_bevel(p, rect, false, pal);
    p.line_segment(
        [
            Pos2::new(rect.center().x, rect.top() + 2.0),
            Pos2::new(rect.center().x, rect.bottom() - 2.0),
        ],
        Stroke::new(1.0_f32, pal.lcd_green_dim),
    );

    let frac = (*balance + 1.0) * 0.5;
    let kx = rect.left() + 4.0 + (rect.width() - 8.0) * frac;
    let knob = Rect::from_center_size(Pos2::new(kx, rect.center().y), Vec2::new(8.0, 12.0));
    p.rect_filled(knob, 1.0, pal.thumb_fill);
    paint_bevel(p, knob, true, pal);

    resp.on_hover_text(format!(
        "{}: {} ({})",
        s.tip_balance_prefix,
        if balance.abs() < 0.05 {
            s.tip_balance_center.to_string()
        } else if *balance < 0.0 {
            format!("L {:.0}%", -*balance * 100.0)
        } else {
            format!("R {:.0}%", *balance * 100.0)
        },
        s.tip_balance_reset
    ));

    changed
}

fn winamp_opacity_bar(ui: &mut Ui, opacity: &mut f32, width: f32, pal: ThemePalette) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 14.0), Sense::click_and_drag());
    let mut changed = false;
    if resp.double_clicked() {
        *opacity = 1.0;
        changed = true;
    } else if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let val = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
            if (*opacity - val).abs() > 0.005 {
                *opacity = val;
                changed = true;
            }
        }
    }

    let p = ui.painter();
    p.rect_filled(rect, 1.0, pal.lcd_bg);
    paint_bevel(p, rect, false, pal);

    let frac = opacity.clamp(0.0, 1.0);
    let fill_w = (rect.width() - 2.0) * frac;
    p.rect_filled(
        Rect::from_min_max(
            Pos2::new(rect.left() + 1.0, rect.top() + 2.0),
            Pos2::new(rect.left() + 1.0 + fill_w, rect.bottom() - 2.0),
        ),
        0.0,
        pal.lcd_cyan,
    );

    let kx = rect.left() + 4.0 + (rect.width() - 8.0) * frac;
    let knob = Rect::from_center_size(Pos2::new(kx, rect.center().y), Vec2::new(8.0, 12.0));
    p.rect_filled(knob, 1.0, pal.thumb_fill);
    paint_bevel(p, knob, true, pal);

    resp.on_hover_text(format!(
        "Opacity: {:.0}% (double-click = 100%, Alt+↑/↓)",
        *opacity * 100.0
    ));

    changed
}

fn eq_vertical_slider(
    ui: &mut Ui,
    label: &str,
    db: &mut f32,
    enabled: bool,
    reset_tip: &str,
    col_w: f32,
    pal: ThemePalette,
) -> bool {
    let mut changed = false;
    ui.allocate_ui_with_layout(
        Vec2::new(col_w, 96.0),
        Layout::top_down(Align::Center),
        |ui| {
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(col_w.min(34.0), 76.0), Sense::click_and_drag());
            if resp.double_clicked() {
                *db = 0.0;
                changed = true;
            } else if resp.clicked() || resp.dragged() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let frac =
                        1.0 - ((pos.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
                    let mut new_db = (frac * 24.0 - 12.0).clamp(-12.0, 12.0);
                    if new_db.abs() < 0.4 {
                        new_db = 0.0;
                    }
                    if (*db - new_db).abs() > 0.05 {
                        *db = new_db;
                        changed = true;
                    }
                }
            }

            let p = ui.painter();
            let track = Rect::from_center_size(rect.center(), Vec2::new(8.0, rect.height()));
            p.rect_filled(track, 1.0, pal.lcd_bg);
            paint_bevel(p, track, false, pal);

            let norm = (*db + 12.0) / 24.0;
            let ky = rect.bottom() - norm * rect.height();
            let mid_y = rect.center().y;
            let fill_col = if !enabled {
                pal.lcd_green_dim
            } else if *db > 5.0 {
                pal.lcd_amber
            } else if *db < -5.0 {
                pal.lcd_cyan
            } else {
                pal.lcd_green
            };
            let y_top = ky.min(mid_y);
            let y_bot = ky.max(mid_y);
            p.rect_filled(
                Rect::from_min_max(
                    Pos2::new(track.left() + 2.0, y_top),
                    Pos2::new(track.right() - 2.0, y_bot),
                ),
                0.0,
                fill_col,
            );

            let knob = Rect::from_center_size(Pos2::new(rect.center().x, ky), Vec2::new(16.0, 8.0));
            p.rect_filled(knob, 1.0, pal.thumb_fill);
            paint_bevel(p, knob, true, pal);

            resp.on_hover_text(format!("{label} Hz: {:+.1} dB ({reset_tip})", *db));

            ui.label(
                RichText::new(label)
                    .font(FontId::monospace(9.0))
                    .color(pal.text_muted),
            );
        },
    );
    changed
}

fn decode_cover_texture(
    ctx: &egui::Context,
    bytes: &[u8],
    path: &Path,
) -> Option<TextureHandle> {
    decode_cover_texture_key(ctx, bytes, &format!("cover:{}", path.display()))
}

fn decode_cover_texture_key(
    ctx: &egui::Context,
    bytes: &[u8],
    texture_key: &str,
) -> Option<TextureHandle> {
    let img = image::load_from_memory(bytes).ok()?;
    let thumb = img.thumbnail(256, 256).to_rgba8();
    let size = [thumb.width() as usize, thumb.height() as usize];
    let color_image = ColorImage::from_rgba_unmultiplied(size, thumb.as_raw());
    Some(ctx.load_texture(texture_key.to_string(), color_image, TextureOptions::LINEAR))
}

fn star_toggle_pill(ui: &mut Ui, label: &str, on: bool, pal: ThemePalette) -> Response {
    let w = (label.chars().count() as f32 * 6.5 + 22.0).max(56.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 18.0), Sense::click());
    let p = ui.painter();
    let bg = if on {
        Color32::from_rgb(46, 36, 16)
    } else if resp.hovered() {
        pal.btn_bg_hover
    } else {
        pal.btn_bg
    };
    p.rect_filled(rect, 1.0, bg);
    paint_bevel(p, rect, !on, pal);

    let star_center = Pos2::new(rect.left() + 9.0, rect.center().y);
    paint_star(
        p,
        star_center,
        4.6,
        on,
        if on { pal.lcd_amber } else { pal.text_muted },
    );

    p.text(
        Pos2::new(rect.left() + 17.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::monospace(9.5),
        if on { pal.lcd_amber } else { pal.text_muted },
    );
    resp
}

fn star_icon_button(ui: &mut Ui, active: bool, pal: ThemePalette) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::click());
    let bg = if active {
        Color32::from_rgb(46, 36, 16)
    } else if resp.hovered() {
        pal.btn_bg_hover
    } else {
        pal.btn_bg
    };
    let p = ui.painter();
    let rad = if pal.hardware_chrome { 2.0 } else { 1.0 };
    p.rect_filled(rect, rad, bg);
    paint_bevel(p, rect, !(active || resp.is_pointer_button_down_on()), pal);
    paint_star(
        p,
        rect.center(),
        6.0,
        active,
        if active {
            pal.lcd_amber
        } else if resp.hovered() {
            pal.lcd_amber.gamma_multiply(0.8)
        } else {
            pal.text_muted
        },
    );
    resp
}

/// Paints a crisp 5-pointed star (filled when favorited, hollow outline when not).
fn paint_star(p: &Painter, center: Pos2, outer_r: f32, filled: bool, col: Color32) {
    let inner_r = outer_r * 0.44;
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let r = if i % 2 == 0 { outer_r } else { inner_r };
        pts.push(Pos2::new(
            center.x + r * angle.cos(),
            center.y + r * angle.sin(),
        ));
    }
    if filled {
        for i in 0..5 {
            let tip = pts[i * 2];
            let prev = pts[(i * 2 + 9) % 10];
            let next = pts[(i * 2 + 1) % 10];
            p.add(Shape::convex_polygon(
                vec![center, prev, tip, next],
                col,
                Stroke::NONE,
            ));
        }
    } else {
        p.add(Shape::closed_line(pts, Stroke::new(1.0_f32, col)));
    }
}

fn spawn_device_list_fetch() -> Receiver<Vec<String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(list_output_devices());
    });
    rx
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn collect_audio_files_recursive(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 32 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_audio_files_recursive(&p, out, depth + 1);
        } else if p.is_file() && is_supported_audio_file(&p) {
            out.push(p);
        }
    }
}

fn format_long_duration(d: Duration) -> String {
    let total = d.as_secs();
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}h {m:02}m {s:02}s")
    } else {
        format!("{m:02}:{s:02}")
    }
}

fn format_bytes_compact(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Moves every track whose path is in `targets` up (`delta < 0`) or down (`delta > 0`) by 1 slot.
fn playlist_move_items(
    tracks: &mut Vec<TrackSummary>,
    targets: &BTreeSet<PathBuf>,
    delta: isize,
) -> bool {
    if tracks.len() < 2 || targets.is_empty() || delta == 0 {
        return false;
    }
    let mut moved = false;
    if delta < 0 {
        for i in 1..tracks.len() {
            if targets.contains(&tracks[i].path) && !targets.contains(&tracks[i - 1].path) {
                tracks.swap(i - 1, i);
                moved = true;
            }
        }
    } else {
        for i in (0..tracks.len() - 1).rev() {
            if targets.contains(&tracks[i].path) && !targets.contains(&tracks[i + 1].path) {
                tracks.swap(i, i + 1);
                moved = true;
            }
        }
    }
    moved
}

/// Deduplicates tracks in-place by canonical/raw path, returning the number of removed duplicates.
fn playlist_dedup(tracks: &mut Vec<TrackSummary>) -> usize {
    let before = tracks.len();
    let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
    tracks.retain(|t| {
        let key = std::fs::canonicalize(&t.path).unwrap_or_else(|_| t.path.clone());
        seen.insert(key)
    });
    before.saturating_sub(tracks.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub_track(name: &str) -> TrackSummary {
        TrackSummary {
            path: PathBuf::from(name),
            file_name: name.to_string(),
            format_badge: "MP3".to_string(),
            title: name.to_string(),
            artist: String::new(),
            duration: Duration::from_secs(180),
            bitrate_kbps: 128,
            sample_rate_hz: 44100,
            channels: 2,
            ai_provider: None,
            ai_model: None,
            ai_created_at: None,
            style_preview: None,
            has_prompt_or_lyrics: false,
            has_sidecar: false,
            replay_gain_db: None,
            search_blob: name.to_lowercase(),
        }
    }

    #[test]
    fn playlist_move_and_dedup_preserve_order() {
        let mut list = vec![
            stub_track("a.mp3"),
            stub_track("b.mp3"),
            stub_track("c.mp3"),
            stub_track("b.mp3"),
        ];
        assert_eq!(playlist_dedup(&mut list), 1);
        assert_eq!(
            list.iter().map(|t| t.file_name.as_str()).collect::<Vec<_>>(),
            vec!["a.mp3", "b.mp3", "c.mp3"]
        );

        let sel: BTreeSet<PathBuf> = [PathBuf::from("b.mp3"), PathBuf::from("c.mp3")]
            .into_iter()
            .collect();
        assert!(playlist_move_items(&mut list, &sel, -1));
        assert_eq!(
            list.iter().map(|t| t.file_name.as_str()).collect::<Vec<_>>(),
            vec!["b.mp3", "c.mp3", "a.mp3"]
        );
        assert!(playlist_move_items(&mut list, &sel, 1));
        assert_eq!(
            list.iter().map(|t| t.file_name.as_str()).collect::<Vec<_>>(),
            vec!["a.mp3", "b.mp3", "c.mp3"]
        );
    }

    #[test]
    fn undo_history_caps_at_max_and_preserves_lifo_order() {
        let mut stack: Vec<UndoEntry> = Vec::new();
        for i in 0..(MAX_UNDO_HISTORY + 5) {
            push_bounded_history(
                &mut stack,
                UndoEntry::Radio {
                    custom_radios: vec![RadioStation {
                        name: format!("Station {i}"),
                        url: format!("https://s{i}.example/live.mp3"),
                        genre: "Test".to_string(),
                        homepage: None,
                        favicon: None,
                        custom: true,
                    }],
                    favorite_radios: BTreeSet::new(),
                    radio_subscriptions: Vec::new(),
                    radio_directory: Vec::new(),
                },
            );
        }
        assert_eq!(stack.len(), MAX_UNDO_HISTORY);
        let UndoEntry::Radio { custom_radios, .. } = stack.pop().unwrap() else {
            panic!("Expected Radio undo entry");
        };
        assert_eq!(
            custom_radios[0].name,
            format!("Station {}", MAX_UNDO_HISTORY + 4)
        );
    }
}
