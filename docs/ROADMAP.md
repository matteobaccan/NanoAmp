# NanoAmp Roadmap & Technical Specifications

This document is the **single source of truth** for implemented features (post-`v0.2.0`) and planned Winamp-inspired milestones in **NanoAmp**. It is written so any developer or AI coding agent on any machine or account can pick up work cleanly using only this repository.

---

## Status Overview

| Phase | Scope | Status | Target Binary Budget |
|---|---|---|---|
| **Phase 0** | Radio `● REC` (`AUTO ±20s` split / `+Ns` / rotation / ID3v2 / decoupled `LiveRadioFeed`), `Ctrl+Click`/`Shift+Click` selection loop, Winamp `Q` queue, instant close | **Shipped (`v0.2.0`)** | `6.44 MB` (combined with Phase 1 + 2.2) |
| **Phase 1** | Advanced playlist ops, custom EQ presets, `Alt+3` tag editor, Sleep Timer, Resume on startup, A-B loop, Soft Fade + ReplayGain + Speed, `.lrc`/`SYLT` synced lyrics | **Shipped (`v0.2.0`)** | Included in `6.44 MB` (0 new crates) |
| **Phase 2** | **2.1** Global Hotkeys / Media Keys (Win32 native — **Shipped `v0.3.0`**) • **2.2** Minimize to System Tray + red REC LED badge (Win32 native — **Shipped `v0.2.0`**) | **Shipped (`v0.3.0`)** | `6.57 MB` (with Radio Pro + Web Player, 0 new crates) |
| **Phase 3** | Dual-deck Crossfade, Expanded Visualizer + Stereo VU Meter, Media Library & Play History | **Planned** | `+120–200 KB` (0 new crates) |
| **Phase 4** | Classic Winamp `.wsz` Skin Loader, Retro Tracker formats (`.mod`/`.xm`/`.s3m`/`.it`) | **Planned** | `+200–400 KB` |

---

## Global Architectural Constraints (Apply to ALL Phases)

1. **Mono-EXE / Zero External Runtime Dependencies**:
   - Never add external DLLs, FFmpeg, VLC, OpenSSL, WebView2, or Electron.
   - Windows binary must keep `+crt-static` and depend strictly on built-in Windows OS DLLs (`dumpbin /DEPENDENTS`).
2. **Rust Toolchain**:
   - Must compile cleanly with **0 warnings** on pinned Rust **`1.101.0`** (`rust-toolchain.toml`) across Windows, Linux, and macOS (`.github/workflows/ci.yml`).
3. **10-Language Localization & Subsetted Font Safety**:
   - Every user-visible string MUST be added to all **10 languages** (`EN, IT, ES, FR, DE, PT, NL, PL, TR, RU`) in `src/i18n.rs`.
   - Embedded fonts (`assets/fonts/Ubuntu-Light.ttf` and `Hack-Regular.ttf`) are subsetted to:
     `U+0020-007E, U+00A0-017F, U+03B1, U+0400-045F, U+0490-0491, U+2010-2027, U+2030, U+20AC, U+2122, U+2190-21FF, U+25A0-25FF, U+2600-266F`.
   - **Never** introduce emojis (`📁`, `⏸`, `⏏`, `✓`, `★`) or out-of-range symbols (`∞` `U+221E`) in UI strings — use safe glyphs (`●`, `■`, `▶`, `◀`, `▲`, `→`, `↗`, `↻`, `◎`, `×`, `•`, `♪`, `♫`) or custom vector painting (`paint_star`), or re-subset `assets/fonts/*.ttf` if a new codepoint is truly required.
4. **Audio Thread Isolation & Lock-Free DSP**:
   - Never create, touch, or drop `rodio::OutputStream` or `Sink` on the GUI thread.
   - Never take blocking mutexes per sample on the audio callback path (`WinampDspSource` uses atomics in `SharedDspParams` + `try_lock` on `AudioTap`).
5. **Backward-Compatible `config.json`**:
   - `AppConfig` uses `#[serde(default)]`. Any new config field MUST have a safe default in `AppConfig::default()` so older `config.json` files load without errors.
6. **Mandatory Source Header & Git Rules**:
   - Every `.rs` file starts with the 4-line NanoAmp MIT header (see `AGENTS.md`).
   - Commit author: `Matteo Baccan <matteo.baccan@gmail.com>`. Never `git push` unless explicitly requested.

---

## Master Keyboard Shortcut Map (Avoid Collisions!)

Before assigning a new shortcut, check this table:

| Shortcut | Owner / Action | Status |
|---|---|---|
| `Space` / `C` | Play / Pause | Active |
| `X` | Play / Restart | Active |
| `V` | Stop | Active |
| `Z` / `B` | Previous / Next track (or radio station) | Active |
| `←` / `→` | Seek ±5s | Active |
| `↑` / `↓` | Volume ±5% | Active |
| `Alt+↑` / `Alt+↓` | Window opacity ±5% | **Active (DO NOT reuse for playlist move!)** |
| `J` | Jump to File (open PL + focus search) | Active |
| `F` | Toggle Favorite star (`★`) | Active |
| `S` | Toggle Shuffle | Active |
| `R` | Cycle Repeat (`Off` → `All` → `One`) | Active |
| `Q` | Enqueue / dequeue track (or multi-selection) in Winamp Queue | Active (Phase 0) |
| `Shift+Q` | Clear Winamp Queue | Active (Phase 0) |
| `Esc` | Clear playlist multi-selection (`SEL`) | Active (Phase 0) |
| `Ctrl+W` | Toggle Windowshade mini-bar | Active |
| `Ctrl+A` | Toggle Always on Top | **Active (DO NOT reuse for Select All!)** |
| `Ctrl +` / `Ctrl -` / `Ctrl 0` | UI scale up / down / reset | Active |
| `Alt+G` / `Alt+P` / `Alt+E` | Toggle `EQ` / `AI` / `PL` panels | Active |
| `Delete` | Remove selected/inspected track(s) from playlist (not disk) | Active (Phase 1.1) |
| `Ctrl+↑` / `Ctrl+↓` | Move selected track(s) up/down in playlist | Active (Phase 1.1) |
| `Ctrl+Shift+A` | Select all visible tracks in playlist | Active (Phase 1.1) |
| `Alt+3` | Open inline ID3 / Tag Editor | Active (Phase 1.3) |
| `[` / `]` / `\` | Set A-B Loop start (`A`), end (`B`), clear (`\`) | Active (Phase 1.6) |
| `Ctrl+Shift+T` | Toggle Sleep Timer popup | Active (Phase 1.4) |

---

## Phase 0 — Implemented Specifications (Current Branch)

All Phase 0 items are implemented in code, covered by **20/20 offline unit tests** (0 warnings), and verified in `target/release/nanoamp.exe` (`6.34 MB`).

### 0.1 Live Internet Radio Stream Recorder (`● REC`) & Smart Track-Split Timing
- **Config (`src/config.rs`)**:
  - `RadioRecordMode` enum: `ByTrack` (default) | `SingleFile`.
  - `RadioSplitMode` enum: `Auto` (default — smart silence / energy-dip detection) | `DelaySecs(u16)` (fixed audio-time delay `0..=60s`).
  - `AppConfig` fields: `radio_record_dir: Option<PathBuf>`, `radio_record_mode: RadioRecordMode`, `radio_record_max_mins: u32` (`0` = unlimited), `radio_split_mode: RadioSplitMode`, `radio_split_overrides: BTreeMap<String, RadioSplitMode>` (per-station delay memory keyed by station URL).
- **Engine (`src/radio.rs`)**:
  - `RadioRecorder` tees clean post-ICY / post-MPEG-TS audio bytes inside `BufferedStreamReader::spawn(...)` with zero re-encoding.
  - **ByTrack mode**: saves `<Radio Name> - <Title>.<ext>` and splits automatically on `ICY StreamTitle` changes (falling back to `<Radio Name> - YYYYMMDD_HHMMSS.<ext>` when a station sends no title or uses OGG/FLAC).
  - **Smart Auto-Split (`RadioSplitMode::Auto`)**: handles radio stations that emit `StreamTitle` early (2–15 s before the audio transitions) by buffering incoming compressed bytes in RAM (up to 18 s / 1 MB) and incrementally decoding MP3/ADTS frames with Symphonia to measure RMS energy:
    - Splits on an exact frame boundary inside the first silence gap (`≥ 220 ms`, adaptive absolute + relative threshold, keeping ~80 ms quiet lead-in for the new song).
    - On crossfaded stations with no full silence, picks the lowest-energy ~300 ms RMS valley across the search window.
    - Flushes buffered audio cleanly on stop/station switch so zero bytes are lost, and coalesces brief (`< 2.5 s`) metadata flickers.
  - **Manual Audio-Time Delay (`RadioSplitMode::DelaySecs(n)`)**: parses exact MP3 & ADTS AAC frame header durations (`parse_next_audio_frame` / `estimate_chunk_duration_ms`, immune to network bursts) and delays the split by `n` seconds of actual audio on a clean frame boundary.
  - **SingleFile mode**: saves `<Radio Name> - YYYYMMDD_HHMMSS.<ext>`; when `radio_record_max_mins > 0`, automatically rotates to a new timestamped file upon reaching `max_mins` (for MP3/AAC streams).
  - **Frame alignment & hygiene**: `find_audio_frame_sync()` aligns every newly opened MP3/AAC file to a valid MPEG/ADTS sync header; slivers `< 4 KB` are deleted on close; `unique_output_path()` prevents overwriting (` (2)`, ` (3)`...); `format_local_timestamp()` uses zero-dep Win32 `GetLocalTime` on Windows and Howard Hinnant `civil_from_days` on Unix.
  - **Automatic ID3v2 Tagging**: `tag_recorded_mp3()` writes `Title`, `Artist` (split on `" - "`), `Album` (station name), `Genre` (station genre), `Year`, and `Comment = "Recorded with NanoAmp"` via `lofty`. Runs asynchronously on background thread during live splits and synchronously on `stop()` so exit never drops tags.
- **Audio Bridge (`src/audio.rs`)**:
  - `AudioEngine` owns `Arc<Mutex<RadioRecorder>>` and passes it into `AudioCmd::PlayStream`.
  - Methods: `start_recording`, `update_recording_settings`, `stop_recording`, `is_recording`, `recording_status`.
  - Automatically stops/flushes recording on `AudioEngine::stop()`, `play_file_at()`, and `Drop`.
- **UI (`src/ui/mod.rs`, `src/i18n.rs`)**:
  - Compact REC toolbar in `draw_radio_panel`: `● REC` / `■ REC` pill, `SONG`/`SINGLE` mode pill, `SPLIT: AUTO` / `+Ns` ComboBox (`Auto (silence)`, `0s`, `+3s`, `+5s`, `+8s`, `+10s`, `+12s`, `+15s`, `+20s` + custom `DragValue 0..=60`, saved per station and highlighted amber when overridden) when in `ByTrack` mode, `MAX:` duration ComboBox (`No limit`, `15m`, `30m`, `45m`, `60m`, `90m`, `120m`, `180m` + custom `DragValue 0..=1440`) when in `SingleFile` mode, `DIR` folder picker button, and live status readout (`filename (mm:ss • size • N file)` with `• …` pending-split indicator).
  - Quick `● REC` toggle in `draw_radio_info_panel` titlebar and live `● REC` indicator in `draw_status_footer`.
- **Unit tests (`src/radio.rs`, `src/config.rs`)**: `recorder_sanitizes_filenames_and_splits_artist_title`, `recorder_finds_mp3_and_aac_frame_sync`, `recorder_splits_by_track_and_writes_id3_tags`, `recorder_parses_frame_durations_and_delays_early_track_split`, `auto_split_picks_silence_and_energy_valley_frame_boundaries`, `per_station_radio_split_mode_overrides`.

### 0.2 Playlist Multi-Selection Loop (`Ctrl+Click` / `Shift+Click`)
- **State (`src/ui/mod.rs`)**: `selected_paths: BTreeSet<PathBuf>`, `selection_anchor: Option<usize>`, `selection_loop_active: bool`.
- **Behavior**:
  - Plain click: clears selection, sets `selection_anchor`, inspects track.
  - `Ctrl+Click` (or `Cmd+Click`): includes `selection_anchor` if starting a new multi-selection, toggles clicked track in `selected_paths`, auto-enables `selection_loop_active` when `>= 2` tracks are selected.
  - `Shift+Click`: selects contiguous range from `selection_anchor` to clicked row in `filtered_indices`.
  - Active selection renders cyan row highlight + left cyan bar + `SEL (N)` toggle pill + `×` clear button (`Esc` also clears).
  - `active_playback_pool()` restricts `next_track` / `prev_track` / `SHUFFLE` / `REP` to selected tracks and wraps continuously in loop.
  - `save_m3u8_dialog()` exports only selected tracks when `selected_paths` is non-empty.

### 0.3 Winamp-Style Playback Queue (`Q` / `Shift+Q`)
- **State (`src/ui/mod.rs`)**: `play_queue: VecDeque<PathBuf>`.
- **Behavior**:
  - `Q`: in Files mode, enqueues/dequeues current multi-selection (if non-empty) or currently inspected/playing track.
  - `Shift+Q` (or clicking `Q: N ×` pill): clears queue with toast.
  - Queued rows display `[1]`, `[2]`, `[3]` badges in cyan.
  - `next_track()` (unless `automatic && RepeatMode::One`) pops and plays from `play_queue` first before resuming normal pool order.

### 0.4 Instant Window & Process Close
- `request_instant_close()` in `src/ui/mod.rs` immediately stops audio (flushing/tagging any active REC synchronously), saves `config.json`, hides the window (`ViewportCommand::Visible(false)`), sends `ViewportCommand::Close`, and calls `ctx.request_repaint()`.
- `close_requested()` handles `Alt+F4` / OS close identically; `on_exit()` flushes and calls `std::process::exit(0)` so detached WASAPI/HTTP threads cannot delay shutdown.

---

## Phase 1 — Core Ergonomics, DSP & Synced Lyrics

> **Goal**: Deliver all high-value daily Winamp ergonomics with **zero new crate dependencies** (`~+40–80 KB` binary delta).

### 1.1 Advanced Playlist Operations
- **Module**: `src/ui/mod.rs`, `src/i18n.rs`.
- **Features**:
  - `Delete` key: removes `selected_paths` (if non-empty) or `inspected_idx` from `self.tracks` (playlist only, never touches disk). Updates `playing_idx`, `inspected_idx`, `filtered_indices`, and `play_queue` safely.
  - `Ctrl+↑` / `Ctrl+↓`: moves selected track(s) (or `inspected_idx`) up/down by 1 position in `self.tracks` (switches sort mode to a new `SortMode::Manual` so manual order is preserved).
  - `Ctrl+Shift+A`: selects all tracks in `filtered_indices`.
  - Compact `MISC` dropdown button in Playlist titlebar:
    - **Randomize list** (Fisher-Yates shuffle on `self.tracks`, sets `SortMode::Manual`).
    - **Reverse list** (`self.tracks.reverse()`, sets `SortMode::Manual`).
    - **Remove duplicates** (deduplicate by canonicalized/raw `PathBuf`).
    - **Remove missing files** (retain only `t.path.exists()`).
- **Acceptance**: Unit test for dedup/reverse/move index preservation; `playing_idx` remains pointing at the playing track after every operation.

### 1.2 Custom EQ Presets
- **Config (`src/config.rs`)**:
  - Add `#[derive(Debug, Clone, Serialize, Deserialize)] pub struct CustomEqPreset { pub name: String, pub preamp_db: f32, pub bands_db: [f32; 10] }`.
  - Add `pub custom_eq_presets: Vec<CustomEqPreset>` to `AppConfig` (default empty).
- **UI (`src/ui/mod.rs`)**:
  - In EQ preset `ComboBox`, render built-in `EQ_PRESETS`, then a separator, then `config.custom_eq_presets`.
  - Add compact `SAVE` button (inline small text input for preset name; overwrites if same name) and `DEL` button (visible when active preset is custom).
- **Acceptance**: Saving, reloading `AppConfig`, applying, and deleting custom presets persists across restarts.

### 1.3 Inline ID3 / Tag Editor (`Alt+3`)
- **Modules**: `src/metadata.rs`, `src/ui/mod.rs`, `src/i18n.rs`.
- **Metadata API (`src/metadata.rs`)**:
  - `pub struct EditableTags { pub title: String, pub artist: String, pub album: String, pub genre: String, pub year: Option<u32>, pub comment: String }`.
  - `pub fn write_track_tags(path: &Path, tags: &EditableTags) -> Result<(), String>` using `lofty::probe::Probe::open(path)?.read()?` -> update primary tag (or create `TagType::Id3v2` / `VorbisComments` / `Mp4Ilst` matching file type) -> `save_to_path(path, WriteOptions::default())`.
- **Windows File Lock Handling**:
  - If the edited track is currently open by `AudioEngine` (`self.playing_idx == Some(edit_idx)`), record `resume_pos = self.audio.position()` and `was_playing = state == Playing`, call `self.audio.stop()`, wait briefly (`~60 ms`) for the worker to drop `File`, write tags, then reopen at `resume_pos` (or show a clear toast on error).
- **UI (`src/ui/mod.rs`)**:
  - `Alt+3` shortcut + `EDIT TAGS` button in `AI` panel `TAGS & C2PA` tab toggles an inline editable form (Title, Artist, Album, Genre, Year, Comment + `SAVE` / `CANCEL`).
  - On save: re-read `TrackSummary` + `TrackDetails` and update `self.tracks[idx]` and `self.inspected_details` immediately.
- **Acceptance**: Unit test writes & reads back tags on a temp WAV/MP3/FLAC file.

### 1.4 Sleep Timer
- **Config / State**:
  - Transient runtime state on `NanoAmpApp` (not persisted across restarts, except last chosen minutes `sleep_timer_mins: u32` in `AppConfig` default `30`):
    - `enum SleepTimerMode { AfterMinutes(Instant), EndOfTrack }`
    - `enum SleepTimerAction { StopPlayback, CloseApp }`
    - `sleep_timer: Option<(SleepTimerMode, SleepTimerAction)>`
- **DSP Fade**:
  - During the final 10 seconds of `AfterMinutes`, smoothly ramp effective volume from `config.volume` down to `0.0` via `self.dsp.set_volume(...)`; restore `config.volume` right after stopping playback (so next play isn't muted!).
- **UI**:
  - Compact `ZZZ` pill in Main Deck or Status Footer (opens popup: `15m / 30m / 45m / 60m / Custom / End of track` + action `Stop` vs `Close NanoAmp` + `Cancel`).
  - While active, pill glows amber with live countdown (`ZZZ 14:32`).

### 1.5 Resume Playback on Startup
- **Config (`src/config.rs`)**:
  - `pub resume_on_startup: bool` (default `true` — or toggleable in UI).
  - `pub last_track_path: Option<PathBuf>`
  - `pub last_track_pos_secs: f32`
  - `pub last_radio_url: Option<String>`
- **Behavior**:
  - On `on_exit()` / `request_instant_close()`: save `last_track_path` + `last_track_pos_secs` (if playing/paused local file) or `last_radio_url` (if streaming radio).
  - On startup (when no CLI paths were passed): once folder scan finishes and locates `last_track_path`, inspect and optionally seek/load it paused (or auto-resume if `was_playing` was saved, avoiding surprise loud audio if preferred — recommend restoring **paused at exact position** by default, or configurable).

### 1.6 A-B Section Loop
- **State (`src/ui/mod.rs`)**:
  - `ab_loop_a: Option<f32>`, `ab_loop_b: Option<f32>` (seconds; cleared automatically on track change or radio switch).
- **Behavior**:
  - Shortcuts `[` sets `A = current_pos`, `]` sets `B = current_pos` (swapping if `B < A`), `\` clears A-B loop. Also a compact `A-B` pill near the seekbar (cycles `Set A → Set B → Clear`).
  - Each UI frame while playing: if `Some(a)` and `Some(b)` with `b > a + 0.2` and `pos >= b`, call `self.audio.seek(Duration::from_secs_f32(a))`.
  - Render cyan/amber vertical markers and shaded segment between `A` and `B` directly on `winamp_seek_bar`.

### 1.7 Soft Fade (Play/Pause/Stop), ReplayGain & Playback Speed (`0.5x – 2.0x`)
- **DSP (`src/dsp.rs`, `src/audio.rs`)**:
  - **Soft Fade**: add atomic target gain / smooth `~25 ms` linear fade-in/fade-out envelope in `WinampDspSource` on start, pause, resume, and stop to eliminate audible clicks.
  - **ReplayGain**:
    - Parse `REPLAYGAIN_TRACK_GAIN` (and `REPLAYGAIN_ALBUM_GAIN` fallback) in `src/metadata.rs` (ID3v2 `TXXX`, Vorbis comments, MP4 freeform) into `TrackSummary.replay_gain_db: Option<f32>`.
    - Add `pub replay_gain_enabled: bool` to `AppConfig` (default `false`) and atomic `replay_gain_bits: AtomicU32` in `SharedDspParams`.
    - Apply `10^(db/20)` gain before soft `tanh` limiter when enabled.
  - **Playback Speed (`0.5x – 2.0x`)**:
    - Add atomic `speed_bits: AtomicU32` in `SharedDspParams` (default `1.0`, clamped `0.5..=2.0`, ignored during live radio streams!).
    - Implement lightweight linear-interpolation fractional resampler inside `WinampDspSource` (handles arbitrary stereo/mono channel counts cleanly with zero extra crates, resets on seek).
    - Compact `1.0x` pill on Main Deck (click/scroll/popup: `0.5x, 0.75x, 1.0x, 1.25x, 1.5x, 2.0x`, double-click resets to `1.0x`).
- **Acceptance**: Unit tests for ReplayGain dB parsing (`"-6.5 dB"` → `-6.5`), speed resampling sample count, and soft-fade clicklessness.

### 1.8 Synchronized Karaoke Lyrics (`.lrc` & ID3v2 `SYLT`)
- **Metadata (`src/metadata.rs`)**:
  - `pub struct SyncedLyricLine { pub time_secs: f32, pub text: String }`.
  - Add `pub synced_lyrics: Vec<SyncedLyricLine>` to `TrackDetails`.
  - Parse sidecar `<song>.lrc` (supporting `[mm:ss.xx]`, `[mm:ss.xxx]`, and multi-timestamp lines `[00:12.00][01:05.00]Chorus`) and ID3v2 `SYLT` frames via `lofty`.
- **UI (`src/ui/mod.rs`)**:
  - In `LYRICS` tab: if `!details.synced_lyrics.is_empty()` and the inspected track is the active playing track, highlight the current line (`pos >= line.time_secs`), auto-scroll smoothly to keep it centered, and allow **clicking any lyric line to seek** directly to `line.time_secs`.
- **Acceptance**: Unit test for `.lrc` parser (multi-timestamp lines, sorting, offset tags `[offset:+500]`).

---

## Phase 2 — Native OS Integration (Zero External Runtime Dependencies)

> **Goal**: Background desktop control and taskbar hygiene using native Win32 APIs (zero external tray/hotkey crates on Windows; clean stubs/adapters on macOS/Linux).

### 2.1 Global Hotkeys & Media Keys
- **Module**: New `src/os_keys.rs` (with `#[cfg(target_os = "windows")]` implementation + cross-platform trait/channel).
- **Windows Implementation**:
  - Spawn a dedicated lightweight thread with a hidden message-only window (`HWND_MESSAGE`) calling `RegisterHotKey` for `VK_MEDIA_PLAY_PAUSE`, `VK_MEDIA_NEXT_TRACK`, `VK_MEDIA_PREV_TRACK`, `VK_MEDIA_STOP`, plus optional configurable global combos (`Ctrl+Alt+Space`, `Ctrl+Alt+Right`, `Ctrl+Alt+Left`).
  - Push `GlobalKeyEvent` enum values into an `mpsc::Sender` polled every frame in `NanoAmpApp::ui`.
- **Config (`src/config.rs`)**: `pub global_hotkeys_enabled: bool` (default `true`).
- **Cleanup**: `UnregisterHotKey` + `PostQuitMessage` on shutdown.

### 2.2 Minimize to System Tray
- **Module**: New `src/tray.rs` (`#[cfg(target_os = "windows")]` using Win32 `Shell_NotifyIconW`, `CreatePopupMenu`, `TrackPopupMenu`, `LoadImageW` / embedded icon resource ID `1` from `assets/nanoamp.rc`).
- **Behavior**:
  - Config toggle `minimize_to_tray: bool` (default `false`; toggleable from titlebar or tray menu).
  - Clicking `_` (Minimize) when `minimize_to_tray` is `true` hides the window (`ViewportCommand::Visible(false)`) and displays the NanoAmp icon in the Windows notification area with live tooltip (`NanoAmp — <Current Track / Radio>`).
  - Left-click / double-click on tray icon restores (`ViewportCommand::Visible(true)` + `ViewportCommand::Focus`).
  - Right-click context menu (localized via `src/i18n.rs`): `Restore`, `Play / Pause`, `Next`, `Previous`, `Stop`, separator, `Exit`.
  - Always calls `Shell_NotifyIconW(NIM_DELETE, ...)` on exit so no ghost tray icon remains.

---

## Phase 3 — Winamp 5 Experience

### 3.1 Real Crossfade Between Tracks
- **Modules**: `src/audio.rs`, `src/config.rs`, `src/ui/mod.rs`.
- **Config**: `pub crossfade_secs: f32` (default `0.0` = off, range `0.0..=8.0`).
- **Architecture (`src/audio.rs`)**:
  - Replace single-source playback with a lightweight `CrossfadeMixerSource` (`rodio::Source<Item = i16>`) holding `primary: Box<dyn Source<Item = i16> + Send>` and `incoming: Option<(Box<dyn Source<Item = i16> + Send>, usize, usize)>` (outgoing fades out while incoming fades in over `fade_samples` using equal-power `cos`/`sin` curves).
  - Resample sample-rate mismatch if `primary.sample_rate() != incoming.sample_rate()`.
  - Trigger automatically when `remaining <= crossfade_secs` (via `AudioCmd::CrossfadeTo { path, fade_secs }`) for local tracks (disabled on live radio and on `RepeatMode::One`).

### 3.2 Expanded Visualizer & Analog Stereo VU Meter
- **DSP (`src/dsp.rs`)**:
  - Extend `AudioTap` with separate post-EQ **Left & Right peak/RMS levels** (`peak_l`, `peak_r` atomics updated lock-free per 64-sample batch) and a stereo ring buffer for Lissajous oscilloscope mode.
- **UI (`src/ui/mod.rs`)**:
  - Add a collapsible `VIS` drawer (or expand button on the compact LCD) showing:
    1. **Dual Analog VU Meters (L / R)** with dB scale (`-20` to `+3 dB`), damped needle physics, and peak LED.
    2. **Large 40-band Winamp Spectrum** with peak-hold caps and mirror/fire palette option.
    3. **Stereo Oscilloscope / Lissajous X-Y phase scope**.
  - Drawn 100% with `egui::Painter` (no dedicated GPU required).

### 3.3 Media Library & Play History
- **Persistence (`src/library.rs`)**:
  - Separate file `library_stats.json` next to `config.json` (portable-aware via `AppConfig::storage_dir()`) storing:
    - `play_counts: BTreeMap<PathBuf, u32>`
    - `last_played: BTreeMap<PathBuf, u64>` (Unix timestamp)
    - `recent_paths: VecDeque<PathBuf>` (capped at 100)
  - Increments play count once a track has played for `>= 20s` (or `>= 50%` of duration).
- **UI (`src/ui/mod.rs`)**:
  - Add a 3rd tab `LIB` alongside `FILES` and `RADIO` in the Playlist header.
  - Top half: compact 3-column filter browser (`Artists` | `Albums` | `Genres`) + quick views (`Most Played`, `Recently Played`, `AI Models`).
  - Bottom half: filtered track list reusing the existing virtualized playlist row renderer.

---

## Phase 4 — Legendary Winamp Extras

### 4.1 Classic Winamp 2.x `.wsz` Skin Loader
- **Module**: New `src/skin.rs`.
- **Zero-Dependency Parsing**:
  - `.wsz` files are standard ZIP archives (`Store` or `Deflate`): write a ~120-line pure-Rust ZIP central-directory reader reusing `flate2` (already in `Cargo.toml`!).
  - Write a ~150-line pure-Rust BMP decoder (24-bit RGB, 32-bit RGBA, 8-bit indexed palette — covers >99% of Winamp `.wsz` bitmaps) without enabling the heavy `bmp` feature of `image` (or compare binary delta).
  - Extract & slice sprites into `egui::TextureHandle`s:
    - `MAIN.BMP` (275×116 chassis background), `TITLEBAR.BMP`, `CBUTTONS.BMP` (transport buttons), `NUMBERS.BMP` (LCD digits), `SHUFREP.BMP`, `POSBAR.BMP`, `VOLUME.BMP`, `BALANCE.BMP`, `EQMAIN.BMP`, `PLEDIT.BMP`.
    - Parse `PLEDIT.TXT` (`Normal`, `Current`, `NormalBG`, `SelectedBG`) and `VISCOLOR.TXT` (24-color spectrum gradient) into a dynamic `ThemePalette`!
- **Config**: `pub custom_skin_path: Option<PathBuf>` in `AppConfig` + `Theme::ClassicSkin` variant (or `LOAD .WSZ` option in Theme selector).
- **Fallback**: Any missing bitmap gracefully falls back to `Theme::NanoAmpClassic` vector chrome.

### 4.2 Retro Tracker Formats (`.mod`, `.xm`, `.s3m`, `.it`)
- **Module**: New `src/tracker.rs`.
- **Constraint**: Evaluate pure-Rust decoder options (e.g., compact MOD/XM synth or minimal crate) and verify release binary growth stays **under `+250 KB`**.
- **Integration**:
  - Add `.mod`, `.xm`, `.s3m`, `.it` to `is_supported_audio_file()` in `src/metadata.rs` (extracting song title, channel count, and estimated duration).
  - Implement `TrackerSource: rodio::Source<Item = i16>` routed through `WinampDspSource` in `src/audio.rs` so full 10-band EQ, spectrum visualizer, and volume/balance work identically on tracker music.

---

## Multi-PC / Multi-Account Agent Handoff Checklist

When picking up this repository on a new PC or account:

1. Read `AGENTS.md` first, then this file (`docs/ROADMAP.md`).
2. Run `git status` and `git log -n 5` to confirm which Phase/sub-item was last committed.
3. Verify toolchain & baseline before editing:
   ```bash
   cargo test
   ```
4. Implement **one sub-phase or cohesive phase at a time**, updating:
   - Code + unit tests (0 warnings)
   - All **10 languages** in `src/i18n.rs` (verify every non-ASCII glyph exists in `assets/fonts/`)
   - Status table in `docs/ROADMAP.md`
   - `CHANGELOG.md` and `AGENTS.md` if architecture/shortcuts/tests changed
5. Verify release build size and Windows DLL imports (when on Windows):
   ```bash
   cargo test
   cargo build --release
   ```
6. Commit with `Matteo Baccan <matteo.baccan@gmail.com>`. Only `git push` when explicitly requested by the user.
