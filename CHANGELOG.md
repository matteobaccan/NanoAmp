# Changelog

All notable changes to **NanoAmp** will be documented in this file.

## [0.4.0] - 2026-12-31

### Added
- **UI scale** (`75%`, `85%`, `100%`, `125%`, `150%`): titlebar selector plus `Ctrl +` / `Ctrl -` / `Ctrl 0`, persisted as `ui_scale` in `config.json`. The window now resizes together with its content.
- **Open from the command line and Explorer**: files and folders passed to `nanoamp` start playing (`--enqueue` adds them instead) and are forwarded to the running instance.
- **Windows integration** (`DEF`, `--register` / `--unregister`): per-user default player and context menu registration.
- **Mute** (`M`) and **Undo / Redo** (`Ctrl+Z` / `Ctrl+Y`) for playlist and radio edits.

### Changed
- The `AI` panel is closed by default on new installations, so the first window is `760x462` instead of `760x778`. Saved configurations keep their panels.

### Fixed
- The window no longer opens or grows larger than its monitor, e.g. on `1366x768` laptops (#20).

## [0.3.0] - 2026-12-22

### Added
- **Global Media Keys & Hotkeys (`src/os_keys.rs` — Phase 2.1, Zero Dependencies)**:
  - Native Win32 `RegisterHotKey` integration on a dedicated hidden message-only window (`HWND_MESSAGE`) supporting hardware media keys (`Play/Pause`, `Next`, `Previous`, `Stop`) plus global combos (`Ctrl+Alt+Space`, `Ctrl+Alt+Right`, `Ctrl+Alt+Left`, `Ctrl+Alt+Down`) even when NanoAmp is unfocused or minimized to the System Tray.
  - Titlebar **`K`** LED toggle pill (`global_hotkeys_enabled`, persisted in `config.json`) with clean synchronous `UnregisterHotKey` teardown on exit.
- **Live Radio Cover Art & Automatic `APIC` Embedding (`src/radio.rs`, `src/ui/mod.rs`)**:
  - Zero-API-key async artwork lookup (**iTunes Search API 600×600 → Deezer Public API → RadioBrowser station favicon**) with a 64-entry RAM cache and JPEG/PNG header validation.
  - Displays live cover art in both the Main Deck `78×78` LCD box (with `LIVE` badge) and the Live Radio Card (`72×72`), controlled by the **`ART`** toggle pill (`radio_fetch_artwork`).
  - Automatically embeds fetched cover art as ID3v2 **`APIC` (`CoverFront`)** inside MP3 tracks recorded via `● REC` (using cached bytes synchronously on shutdown so instant exit remains < 10 ms).
- **Radio Recently Played History & Online LRCLIB Lyrics (`src/radio.rs`, `src/ui/mod.rs`)**:
  - Session **Recently Played** history (`HISTORY (N)`) in the Live Radio Card tracking the last 30 played tracks with timestamps, click-to-copy title, and instant `LYR` lookup.
  - Zero-API-key **LRCLIB** (`lrclib.net`) lyrics integration for both live radio streams (auto-updating on song change) and local audio files (**`FETCH LYRICS`** activates synced karaoke immediately + **`SAVE .LRC`** writes `<song>.lrc` next to the audio file).
- **Stream Resilience, `Ogg-FLAC` Chained Metadata, Non-ICY Fallbacks & HTTP/HTTPS Proxy**:
  - Transparent **Auto-Reconnect** with exponential backoff (`1s → 2s → 4s → 6s → 8s → 10s`) inside `LiveRadioFeed`, preserving playback and active `● REC` recordings across transient drops.
  - **Chained `Ogg-FLAC` / `Ogg-Vorbis` live metadata**: reads new Vorbis Comments (`ARTIST`/`TITLE`) and re-initializes the Symphonia decoder on `ResetRequired` transitions.
  - Lightweight **Icecast `status-json.xsl` & AzuraCast `/api/nowplaying`** fallback polling for streams without inline ICY tags.
  - Persistent **HTTP/HTTPS Proxy** configuration (`PROXY` bar in `RAD` panel) with **proxy-or-fail** enforcement (disables raw TCP SHOUTcast v1 fallback when a proxy is active).
- **Magnetic Screen-Edge Snap, Windowshade Dock & Subscribable `.m3u` Radio Lists**:
  - `14 px` taskbar-aware magnetic edge snapping across multi-monitor setups (`src/win_drag.rs`, hold `Shift` to bypass) plus 1-click **`↑` / `↓`** top/bottom dock buttons in Windowshade (`Ctrl+W`).
  - Remote `.m3u`/`.m3u8`/`.pls` playlists imported via `+ URL` are automatically subscribed (`radio_subscriptions`) and refreshed on `↻ SYNC`, with removable chips inside the `+ URL` bar.
- **NanoAmp Web Player (`site/player.html`)**:
  - Zero-dependency static HTML5 + Web Audio API browser edition deployed on GitHub Pages featuring a real 10-band biquad EQ, 20-band FFT spectrum/oscilloscope, local drag-and-drop audio playback, and Curated + RadioBrowser HTTPS streaming with automatic CORS fallback.
- Full **10-language localization** across all new UI controls and tooltips (`EN, IT, ES, FR, DE, PT, NL, PL, TR, RU`) and **32 offline unit tests**.

## [0.2.1] - 2026-12-22

### Added
- **RadioBrowser Online Search (`ONLINE` tab in `RAD` panel)**:
  - Search **50,000+ community Internet radio stations** directly from [radio-browser.info](https://www.radio-browser.info/) with zero API key and zero new dependencies.
  - Automatic mirror discovery (`all.api.radio-browser.info/json/servers`) with fallback hosts, `hidebroken=true` dead-stream filtering, and optional `#tag` search.
  - Quick filters for **Country** (`All countries`, `IT`, `US`, `GB`, `DE`, `FR`, `ES`, etc.), **Audio Quality** (`ALL` / `HQ 192+` / `FLAC` lossless), and **Sort Order** (`Popular`, `Votes`, `Bitrate`).
  - Double-click any result to stream & record (`● REC`) immediately; click **`+` / `●` / `×`** to toggle saving/removing a station in your local Radio list, or **`★`** (`F`) to save and favorite it.
  - Fully localized across all **10 built-in UI languages**.
- **`● REC` Station-Switch Partial Tagging**: switching radio stations while recording cleanly marks outgoing and incoming incomplete tracks with ` - partial`.

### Fixed
- **Live Radio & HLS Buffering / Audio Continuity (`src/radio.rs`)**:
  - Added real-time decoder backpressure to `LiveRadioFeed` (`1.0 s` initial PCM prebuffer, `3.0 s` active-playback high-water mark, `512 KB` compressed prefetch buffer) so bursts and HLS segments are no longer prematurely drained and discarded, eliminating 1–4 s playback pauses and audio glitches after ~3 seconds while keeping HTTP & `● REC` non-blocking when paused or switching output devices.
  - Improved `HlsStreamReader` live-edge buffering (3 segments on tune-in, immediate `.m3u8` polling when the queue empties, and single retry on transient CDN glitches) and smooth ~0.5 s underrun rebuffering with watchdog `buffering` signaling.

### Changed
- Upgraded audio and HTTP crates to **`rodio 0.23`** (native `f32` playback pipeline) and **`ureq 3.x`**, and updated GitHub Actions workflows.

## [0.2.0] - 2026-12-21

### Added
- **Lossless Live Internet Radio Recorder (`● REC`) & Decoupled Radio Feed (`LiveRadioFeed`)**:
  - Records live MP3/AAC/OGG/FLAC radio streams directly to a persistent output folder (`DIR`) with zero re-encoding and MP3/ADTS frame-sync alignment.
  - **By-Song mode (`SONG` / `ByTrack`)**: saves `<Radio> - <Title>.<ext>` with **`SPLIT: AUTO` (±20 s / 40 s bidirectional rolling window)** — retains 20 seconds of continuously decoded audio frames *before* each ICY `StreamTitle` change and collects 20 seconds *after*, selecting the optimal silence gap (including quiet-intro trough detection) or crossfade energy valley whether the radio announces track titles early or late. Also supports per-station **`+Ns`** audio-time delay (`0..60s`).
  - **Single-File mode (`SINGLE` / `SingleFile`)**: saves `<Radio> - YYYYMMDD_HHMMSS.<ext>` with optional automatic file rotation (`MAX:` minutes).
  - **Automatic ID3v2 tagging**: writes `Title`, `Artist`, `Album`, `Genre`, `Year`, and `Comment` on recorded MP3s via `lofty`.
  - **Decoupled Output Device Switching (`LiveRadioFeed`)**: HTTP streaming, `RadioRecorder`, and Symphonia decoding run independently of the OS audio output sink, so switching `OUT:` devices or recovering from Bluetooth/USB disconnects never reconnects the stream or splits/resets an active recording.
- **Native Windows System Tray (`src/tray.rs`)**:
  - Zero-dependency Win32 `Shell_NotifyIconW` tray integration with a titlebar `T` toggle so `_` minimizes NanoAmp to the notification area.
  - Displays a live track/radio tooltip, localized right-click context menu (*Restore*, *Play / Pause*, *Previous*, *Next*, *Stop*, *Exit*), and a high-contrast **red LED `REC` dot** overlaid on the tray icon whenever radio recording is active, with synchronous `NIM_DELETE` teardown on exit.
- **Playlist Multi-Selection Loop (`SEL`), Winamp Queue (`Q`) & Advanced Playlist Ops (`MISC`)**:
  - `Ctrl+Click` / `Shift+Click` multi-selection loop restricting playback, shuffle, repeat, and `.m3u8` export strictly to the selection (`Esc` clears).
  - FIFO playback queue (`Q` / `Shift+Q`) with `[1]`, `[2]`, `[3]` badges and `Q: N ×` clear pill.
  - `Delete` (remove from playlist), `Ctrl+↑` / `Ctrl+↓` (manual reorder with `SortMode::Manual`), `Ctrl+Shift+A` (select all visible), and `MISC` menu (*Randomize*, *Reverse*, *Remove duplicates*, *Remove missing files*).
- **Custom EQ Presets**: `SAVE` and `DEL` custom presets in the 10-band Graphic Equalizer, persisted in `config.json`.
- **Inline ID3 / Metadata Tag Editor (`Alt+3`)**: edit `Title`, `Artist`, `Album`, `Genre`, `Year`, and `Comment` directly in the `TAGS & C2PA` tab with automatic Windows file-lock handling when editing the active playing track.
- **Sleep Timer (`ZZZ` / `Ctrl+Shift+T`)**: `15m / 30m / 45m / 60m`, custom minutes, or *End of track* with smooth final 10-second fade-out and selectable *Stop playback* or *Close NanoAmp* action.
- **Resume Playback on Startup**: remembers the last played track & exact position (restored paused) or last radio station across restarts.
- **A-B Section Loop (`[` / `]` / `\`)**: repeat any track segment with visual markers and shaded highlight directly on the seekbar.
- **Soft Fade, ReplayGain (`RG`) & Playback Speed (`0.5x – 2.0x`)**: clickless ~25 ms linear fade envelope on start/seek/pause/resume/stop, `REPLAYGAIN_TRACK_GAIN` / `REPLAYGAIN_ALBUM_GAIN` normalization before the soft `tanh` limiter, and a lock-free fractional resampler with accurate track position tracking.
- **Synchronized Karaoke Lyrics (`.lrc` & ID3v2 `SYLT`)**: highlights the active lyric line in real time, auto-scrolls smoothly, and lets you click any line to seek directly to that timestamp.
- **Instant Window & Process Close**: clicking `×` or pressing `Alt+F4` synchronously flushes/tags any active recording, removes the tray icon, saves resume state & config, hides the window immediately, and exits cleanly.
- **Automatic OS language detection** (`Language::detect_system()` in `src/i18n.rs`): automatically selects the matching UI language among the 10 built-in languages on first launch across Windows (`GetUserDefaultUILanguage`), Linux/Unix (`LC_ALL`, `LC_MESSAGES`, `LANG`, `LANGUAGE`), and macOS (`AppleLanguages`), with zero external dependencies while preserving manual user overrides in `config.json`.
- **Subsetted & deflate-compressed embedded UI fonts** (`assets/fonts/Ubuntu-Light.ttf` and `Hack-Regular.ttf` with licenses `UFL.txt` and `Hack-Regular.txt`), compressed at build time in `build.rs` (**58.3 KB** total in binary vs. 658.8 KB raw) with 100% glyph coverage across all 10 UI languages and bundled radio metadata.

### Changed & Optimized
- **30.6% smaller standalone release binary**: Windows `nanoamp.exe` reduced from **8.84 MB → 6.13 MB** (release ZIP **~4.09 MB → ~2.78 MB**) and repository `assets/` reduced by **75.8%** (**2.56 MB → 0.62 MB**) with zero external runtime dependencies preserved.
- Switched Internet Radio HTTPS transport to **OS-native TLS** (`native-tls` via SChannel on Windows and Security.framework on macOS) and `rustls` with system root certificates (`native-certs`) on Linux.
- Removed 5 external crates in favor of lightweight built-in / consolidated implementations: in-place pure-Rust 1024-point radix-2 Cooley-Tukey FFT (`rustfft` removed), unified ID3v2 inspection via `lofty` (`id3` removed), minimal RFC 8949 CBOR decoder for C2PA (`ciborium` removed), standard-library recursive directory walker (`walkdir` removed), and native OS config path resolution (`directories` removed).
- Compressed the bundled CC0 radio directory (`assets/recommended-radio-streams.m3u`) with build-time raw deflate (`build.rs`), stripped `log`/`tracing` calls in release builds (`release_max_level_off`), added Unix linker dead-strip flags (`-Wl,--gc-sections`, `-Wl,--as-needed`, `-Wl,-dead_strip`) in `.cargo/config.toml`, and optimized all PNG and multi-frame `.ico` assets.
- Streamlined the compact top-left LCD timer row by removing the redundant play-state arrow glyph and centering the digital clock cleanly above the visualizer.
- Dynamic `User-Agent` header in `src/radio.rs` bound to `CARGO_PKG_VERSION`.

## [0.1.0] - 2026-12-18

### Added
- Classic **Winamp 2.x** dark-metallic cross-platform GUI built with pure Rust (`egui` / `eframe`).
- Single standalone zero-dependency **mono-exe** build (static MSVC CRT + stripped release symbols on Windows) with optional portable mode (`nanoamp.json` / `.portable`).
- Cross-platform audio engine (`rodio` + `symphonia`) on an isolated background worker thread supporting `MP3`, `FLAC`, `WAV`, `OGG`, `M4A`, `AAC`, `OPUS` with live **Audio Output Device selector (`OUT:`)**, sample-heartbeat disconnect watchdog with automatic System Default fallback, seeking, volume, stereo balance, shuffle, and repeat (`Off` / `All` / `One`, with amber LED distinction on `REP: 1`).
- Pure-Rust **Internet Radio Streaming (`RAD`)**:
  - Zero-dependency HTTP/HTTPS (`ureq` + `rustls`) & `symphonia` live decoder supporting Icecast, SHOUTcast (including legacy `ICY 200 OK`), `MP3`, `AAC/ADTS`, `OGG/Vorbis`, `FLAC`, `.pls`/`.m3u` playlists, and HLS `.m3u8`/`.ts` streams.
  - Inline **ICY metadata** demuxer displaying live `StreamTitle` now-playing info in the Winamp marquee, live bitrate/codec badges, and a dedicated Radio Station card in the Inspector panel.
  - Preloaded with **470+ curated stations across 16 genres** from [deroverda/recommended-radio-streams](https://github.com/deroverda/recommended-radio-streams) (CC0), one-click live GitHub sync (`↻ SYNC`) with local cache (`radio_directory.json`), genre filter, `+ URL` custom stream/playlist import, and dedicated radio favorites (`★`).
- Lock-free **10-band Graphic Equalizer** (`60 Hz` – `16 kHz` + Preamp, live frequency curve graph, 10 built-in presets, soft limiter) active on both local files and live radio streams.
- Real-time **FFT Spectrum Analyzer** (20 segmented Winamp bars with falling peak caps) and **Oscilloscope** mode in a compact top-left LCD (single-click cycles visualizer mode, double-click toggles the play-arrow/time row).
- **AI Prompt, Lyrics & Tag Inspector**:
  - Smart extraction of `Style`, `Production`, `Negative tags`, and arrangement cues from `USLT` / `TXXX` / `COMM`.
  - Pure-Rust **C2PA** (`GEOB` JUMBF/CBOR) provenance parser extracting provider, exact Suno model version (e.g. `chirp-auk-turbo-t2`), creation timestamp, and song ID.
  - Clickable `Suno ↗` link from `WOAS` (with automatic NUL-byte sanitization).
  - Embedded `APIC` cover art thumbnail & full raw ID3v2/Vorbis/MP4 tag viewer.
  - Automatic sidecar `.json` / `.txt` prompt detection.
- High-performance **Playlist Editor** (`FILES` / `RADIO` mode switch) with background recursive folder scanning, drag & drop, per-row **Favorites (`★`)** with **Favorites-Only** playback rotation (`☆ FAV` / `F`), instant multi-field search (including prompt/style/model), and sorting.
- Frameless borderless Winamp chassis with smooth multi-monitor Win32 dragging across negative-X/mixed-DPI screens, `0%`–`100%` opacity slider (`α`), exact measured window height fitting, and two switchable themes: **NanoAmp** (brushed dark-metal hardware style with corner screws and steel brackets) and **NanoAmp Classic** (Winamp 2.x tribute).
- Native embedded Windows executable icon (`assets/nanoamp.ico` via `build.rs` + `rc.exe`) and runtime cross-platform window icon.
- Lyrics-first default inspector view and automatic playlist centering to keep the currently playing track visible on screen.
- Classic Winamp ergonomics: **Windowshade** single-row mini mode (`Ctrl+W`), **Always on Top** (`Ctrl+A`), **Jump to File** (`J`), `.m3u`/`.m3u8` playlist import/export, and classic `Z/X/C/V/B` shortcuts.
- Zero-dependency **10-language UI** (`EN`, `IT`, `ES`, `FR`, `DE`, `PT`, `NL`, `PL`, `TR`, `RU`) switchable live at runtime.
- Project logo, embedded app icon, GitHub social preview artwork (`1280x640`), MIT license, and complete English documentation.
