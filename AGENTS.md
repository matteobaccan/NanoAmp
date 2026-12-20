# AGENTS.md — NanoAmp Project Guide

This document captures the architecture, design constraints, coding conventions, and solved pitfalls of **NanoAmp** so any developer or AI coding agent can pick up work seamlessly on any machine.

---

## 1. Project Identity & Core Constraints

- **Project**: **NanoAmp** — Lightweight, cross-platform, Winamp-style audio & Internet radio player written in pure Rust.
- **Repository**: `https://github.com/matteobaccan/NanoAmp`
- **Website (GitHub Pages)**: `https://matteobaccan.github.io/NanoAmp/` (deployed from `site/` via `.github/workflows/pages.yml`)
- **License**: **MIT**
- **Rust Toolchain**: Pinned to **`1.100.1`** in `rust-toolchain.toml`, `Cargo.toml`, and GitHub Actions workflows.
- **Zero External Runtime Dependencies (`Mono-EXE`)**:
  - Single standalone executable with no FFmpeg, VLC, Electron, WebView2, OpenSSL, or external DLLs.
  - Windows release links MSVC CRT statically (`+crt-static`, `/OPT:REF`, `/OPT:ICF` in `.cargo/config.toml`).
  - Release profile uses `opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`, `overflow-checks = false`.
- **CPU-Friendly / No Dedicated GPU Required**:
  - Uses `eframe` with `glow` (no `wgpu`), adaptive idle repaint cadence (`250 ms` idle, `16 ms` playing/scanning), and runs smoothly on integrated graphics or software OpenGL (`llvmpipe`/Mesa).
- **Documentation Language**: All repository documentation (`README.md`, `docs/*`, `CHANGELOG.md`, `CONTRIBUTING.md`, `AGENTS.md`, code comments) is written in **English**.
- **UI Localization**: **10 built-in compile-time languages** (`EN, IT, ES, FR, DE, PT, NL, PL, TR, RU`) in `src/i18n.rs`, with zero-dependency OS locale auto-detection (`Language::detect_system()`) on first launch and zero external translation files.

---

## 2. Mandatory File Headers & Git Rules

- **Source file header**: Every `.rs` file under `src/` (and `build.rs`) MUST begin with:
  ```rust
  // NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
  // Repository: https://github.com/matteobaccan/NanoAmp
  // Author: by Matteo Baccan
  // License: MIT (see LICENSE file for details)
  ```
- **Git author**: Always commit with `Matteo Baccan <matteo.baccan@gmail.com>`.
- **Push discipline**: Never `git push` unless explicitly requested by the user.
- **Renovate**: `renovate.json` groups `egui` and `eframe`. Keep `egui` re-exported through `eframe::egui` (do not add a duplicate `egui` dependency in `Cargo.toml`) so versions never drift apart.

---

## 3. Repository Layout

```text
├── Cargo.toml / Cargo.lock / rust-toolchain.toml / .cargo/config.toml
├── build.rs                      # Deflate-compresses bundled radio M3U + subsetted fonts; embeds assets/nanoamp.ico on Windows via rc.exe
├── renovate.json                 # Renovate config (groups egui + eframe)
├── src/
│   ├── main.rs                   # Entry point, CLI path & --screenshot <out.png>, embedded icon, viewport sizing
│   ├── config.rs                 # Persistent & portable JSON config (nanoamp.json/.portable or OS config dir)
│   ├── i18n.rs                   # 10-language static UI strings, OS locale auto-detection + completeness unit tests
│   ├── metadata.rs               # Lofty ID3v2/FLAC/WAV/OGG/M4A, built-in C2PA (GEOB/JUMBF/CBOR), Suno/Udio & sidecar parser
│   ├── radio.rs                  # CC0 radio directory, GitHub sync, HTTP/HTTPS/ICY/PLS/HLS streamer & Symphonia source
│   ├── dsp.rs                    # Lock-free atomic DSP bridge, 10-band RBJ biquad EQ, tanh limiter, pure-Rust 1024-pt radix-2 FFT
│   ├── audio.rs                  # Isolated background audio worker thread, device switch & disconnect watchdog
│   ├── win_drag.rs               # Multi-monitor mixed-DPI physical-pixel borderless window dragger (Win32)
│   └── ui/
│       ├── theme.rs              # Theme palettes (NanoAmp hardware chrome & NanoAmp Classic) + 0%–100% opacity
│       └── mod.rs                # Borderless Winamp UI: Deck, LCD, EQ, AI/Radio Inspector, Playlist, Radio, Windowshade
├── assets/
│   ├── fonts/                    # Subsetted Ubuntu-Light.ttf & Hack-Regular.ttf + UFL.txt / Hack-Regular.txt (deflated by build.rs)
│   ├── logo.png / icon-64.png / nanoamp.ico / nanoamp.rc
│   ├── social-preview.png        # 1280x640 PNG (MUST stay < 1 MB for GitHub Social Preview!)
│   ├── recommended-radio-streams.m3u  # Bundled CC0 snapshot (470+ stations, 16 genres)
│   └── screenshots/              # Real OpenGL captures used by README.md & site/
├── site/                         # Zero-dependency static website deployed to GitHub Pages
│   ├── index.html / styles.css / script.js
├── docs/
│   ├── ARCHITECTURE.md
│   └── METADATA.md
└── .github/workflows/
    ├── ci.yml                    # Build & test on Windows, Ubuntu, macOS
    ├── release.yml               # 6-platform release (Win x64/arm64 .zip, Linux x64/arm64 .tar.gz, macOS arm64/x64 .tar.gz)
    └── pages.yml                 # Assembles _site/ (site/ + assets/) and deploys to GitHub Pages
```

---

## 4. Product & UI Behavior Rules

- **Frameless & Transparent**: Borderless window (`.with_decorations(false)`, `.with_transparent(true)`), `0%–100%` opacity slider (`α` + `Alt+↑/↓`), smooth multi-monitor dragging (including negative-X left screens and mixed DPI via `src/win_drag.rs`).
- **Two Built-in Themes**:
  - **NanoAmp** (default): Brushed dark-metal hardware style matching `assets/social-preview.png` (4 Phillips corner screws per module, steel corner brackets, emerald-glass LCD bezel, dim unlit LED spectrum matrix).
  - **NanoAmp Classic**: Classic Winamp 2.x blue-grey bevels, golden titlebar stripes, pitch-black lime LCD, royal-blue active track highlight.
- **Compact Top-Left LCD (`112×84`)**:
  - Top row: centered digital clock (click clock to toggle elapsed/remaining).
  - Bottom area: 20-band FFT spectrum / oscilloscope visualizer.
  - **Single-click** (220 ms debounced) on visualizer cycles `Spectrum → Oscilloscope → Off`.
  - **Double-click** on visualizer toggles showing/hiding the top digital time row.
- **Fixed Footer & Exact Height Fitting**:
  - Status footer lives in `egui::Panel::bottom("nanoamp_status_footer").exact_size(22.0)` with 2-layer-matched opacity so it blends seamlessly with the chassis at any transparency.
  - Windowshade and fixed-height layouts (Main-only, Main+EQ) use `auto_fit_frames` measured content height snapping and preload `AppConfig::initial_window_height()` in `main()`.
- **AI Prompt, Lyrics & Tag Inspector (`AI`)**:
  - Defaults to the **LYRICS** tab (not Prompt).
  - Full-width layout; extracts `[Style]`, `[Production]`, `[Negative tags]`, directives, raw tags, C2PA provenance (`GEOB` JUMBF/CBOR), embedded `APIC` cover art, `WOAS` Suno URLs (stripping trailing `\0`), and sidecar `.json`/`.txt`.
  - Automatically displays a **Live Radio Station** card (now playing, genre, codec/bitrate, site link, `COPY URL`) when streaming radio.
- **Playlist (`PL`) & Favorites (`★`)**:
  - Keeps the playing track automatically centered/visible (`scroll_to_playing`).
  - Vector-drawn 5-point stars (`paint_star`) on every row and on the main deck (`F` shortcut).
  - `☆ FAV (N)` toggle right next to `SHUFFLE` filters and rotates continuously among favorites (for both local tracks and radio stations).
  - `REP: 1` lights up **amber** (distinct from green `REP: ALL`) so single-track repeat is unmistakable.
- **Internet Radio (`RAD`)**:
  - Sourced from the CC0 repo `https://github.com/deroverda/recommended-radio-streams` (470+ stations, 16 genres bundled in `assets/recommended-radio-streams.m3u`, updatable live via `↻ SYNC` into `radio_directory.json`).
  - Supports HTTP/HTTPS (`ureq` + OS-native `native-tls` on Windows/macOS, `rustls` + `native-certs` on Linux), vintage SHOUTcast v1 (`ICY 200 OK` raw TCP fallback), inline ICY `StreamTitle` demuxing, `.pls`, `.m3u`, and HLS `.m3u8` (including MPEG-TS `.ts` audio extraction) decoded via `symphonia` straight into `WinampDspSource`.
  - Users can add single stream URLs or import remote `.m3u`/`.pls`/text lists via `+ URL`.

---

## 5. Known Technical Pitfalls & Conventions

- **`eframe` / `egui 0.38` API notes**:
  - Implement `eframe::App::ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame)` (not `update`).
  - Use `egui::Panel::bottom(...)` / `egui::CentralPanel::default().show(ui, ...)`, `ctx.content_rect()`, `ctx.egui_wants_keyboard_input()`, `ctx.egui_is_using_pointer()`, `egui::Id::unique(...)`, `DroppedFile::path()`, and `ctx.request_screenshot(callback)`.
  - Default `egui 0.38` fonts do **not** include emoji/media glyphs like `⏸` (`U+23F8`), `⏏` (`U+23CF`), `✓` (`U+2713`), or `★` (`U+2605`). Use safe glyphs (`||`, `▲`, `▶`, `◀`, `■`, `C2PA OK`) or custom vector painting (`paint_star`) to avoid `□` boxes.
  - Apply theme visuals to **both** `egui::Theme::Dark` and `egui::Theme::Light` and call `ctx.set_theme(egui::Theme::Dark)` so `ComboBox` popups render with correct colors on frame 0.
- **Audio Thread Isolation (`src/audio.rs`)**:
  - Never create, touch, or drop `rodio::OutputStream` or `Sink` on the GUI thread. All WASAPI/CoreAudio/ALSA interaction runs on the isolated background audio worker so a disconnected Bluetooth/USB/HDMI device can never freeze the UI.
  - `poll_health()` monitors the sample heartbeat (`WinampDspSource`) and automatically falls back to `System Default` on stall, while skipping stall checks during radio `buffering`.
  - Always clear `sink_opt = None` on track end and store optimistic `PlaybackState::Playing` *after* enqueuing `AudioCmd::Play` to avoid end-of-track race conditions.
- **Built-in Screenshots (`--screenshot <out.png>`)**:
  - Always use `nanoamp.exe --screenshot <path.png>` (OpenGL framebuffer capture) rather than OS GDI screen grabs (which fail on layered transparent windows).
- **Social Preview Image**:
  - `assets/social-preview.png` must remain `1280×640` and strictly **under 1 MB** (GitHub rejects ≥ 1 MB).
- **GitHub Pages Site (`site/`)**:
  - Keep `minmax(0, ...)` on CSS Grid columns and `min-width: 0; overflow: hidden;` on flex/marquee wrappers so scrolling text never expands past the viewport.
  - Bump query strings (`styles.css?v=N`, `script.js?v=N`) when shipping urgent CSS/JS fixes to bypass GitHub Pages' 10-minute cache.

---

## 6. Build, Test & Release Commands

```bash
# Unit tests (14 offline tests: DSP/FFT, metadata/C2PA/CBOR/Suno, i18n/OS locale, radio parsers)
cargo test

# Live Internet radio smoke test (requires network: GitHub sync + live HTTPS MP3 + .pls)
cargo test -- --ignored live_radio_stream_smoke_test --nocapture

# Size-optimized standalone release binary
cargo build --release

# Built-in framebuffer screenshot capture
./target/release/nanoamp --screenshot out.png
```

### Portable Mode & Local Data (Not Committed to Git)
- User config & favorites live in `%APPDATA%\nanoamp\NanoAmp\config\config.json` (Windows), `~/.config/nanoamp/config.json` (Linux), or `~/Library/Application Support/com.nanoamp.NanoAmp/config.json` (macOS).
- Placing an empty `.portable` file (or `nanoamp.json`) beside the binary switches both config and `radio_directory.json` to portable mode in the executable's folder.

### Pending / Optional Follow-Ups (as of v0.2.0)
- Standalone Windows release binary is now **6.13 MB** (~2.78 MB ZIP) with subsetted deflate-compressed fonts (`assets/fonts/`), `native-tls` on Windows/macOS, and `release_max_level_off` log stripping.
- Open Renovate PRs:
  - **PR #6** (`rfd` `0.15 → 0.18`): all CI checks green, ready to merge.
  - **PR #5** (`lofty` `0.22 → 0.26`): requires a small update in `src/metadata.rs` (`&item.key()` and replacement for removed `ItemKey::Unknown`).
- Release workflow (`release.yml`) targets 6 platforms (Windows x64/arm64 `.zip`, Linux x64/arm64 `.tar.gz`, macOS arm64/x64 `.tar.gz`), ready for tagging `v0.2.0`.
