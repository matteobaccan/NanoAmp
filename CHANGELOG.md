# Changelog

All notable changes to **NanoAmp** will be documented in this file.

## [0.2.0] - 2026-12-20

### Added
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
