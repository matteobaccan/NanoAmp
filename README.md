<p align="center">
  <img src="assets/social-preview.png" alt="NanoAmp — Winamp-Style MP3 Player in Rust" width="100%" />
</p>

<p align="center">
  <img src="assets/logo.png" alt="NanoAmp Logo" width="96" />
</p>

<h1 align="center">NanoAmp</h1>

<p align="center">
  <strong>Lightweight, zero-dependency, Winamp-style cross-platform audio &amp; Internet radio player in Rust</strong><br />
  with live <strong>Internet Radio streaming</strong> (470+ curated stations), real-time spectrum visualizer, 10-band graphic EQ, 10-language UI, and built-in <strong>AI Prompt &amp; C2PA Tag Inspector</strong> (Suno, Udio, Riffusion &amp; more).
</p>

<p align="center">
  <a href="https://matteobaccan.github.io/NanoAmp/"><img src="https://img.shields.io/badge/website-NanoAmp%20Pages-00EC68?style=flat-square" alt="Website" /></a>
  <a href="https://github.com/matteobaccan/NanoAmp/actions/workflows/ci.yml"><img src="https://github.com/matteobaccan/NanoAmp/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/matteobaccan/NanoAmp/releases"><img src="https://img.shields.io/badge/version-v0.2.0-00EC68?style=flat-square" alt="Version: v0.2.0" /></a>
  <a href="https://github.com/matteobaccan/NanoAmp/blob/main/LICENSE"><img src="https://img.shields.io/badge/license-MIT-00EC68?style=flat-square" alt="License: MIT" /></a>
  <img src="https://img.shields.io/badge/rust-1.100.1-FFC642?style=flat-square" alt="Rust 1.100.1" />
  <img src="https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-50DEFF?style=flat-square" alt="Cross-platform" />
  <img src="https://img.shields.io/badge/binary-Single%20Mono--EXE-00EC68?style=flat-square" alt="Single Mono-EXE" />
  <img src="https://img.shields.io/badge/i18n-10%20Languages-FFC642?style=flat-square" alt="10 Languages" />
</p>

---

## Why NanoAmp?

- **True Single Mono-EXE, Zero External Dependencies**: One standalone native binary. Copy `nanoamp.exe` (or the macOS/Linux binary) anywhere — even onto a USB drive — and run it immediately. No FFmpeg, no VLC, no Electron/WebView2, no runtime DLLs, and no registry writes.
- **CPU-Friendly & Unobtrusive**: All audio decoding, 10-band EQ, FFT analysis, and metadata/C2PA parsing run lightly on CPU (~0% CPU when idle thanks to adaptive frame pacing). The `egui`/`eframe` interface requires **no dedicated GPU** and works cleanly on integrated graphics or OpenGL software renderers (`llvmpipe`/Mesa).
- **Classic Winamp 2.x Spirit & Dual Themes**: Frameless borderless Winamp chassis (smooth multi-monitor dragging, edge/corner resize, double-click for **Windowshade** mini-bar `Ctrl+W`), live theme switcher (**NanoAmp** brushed dark-metal hardware chrome & **NanoAmp Classic** Winamp 2.x gold-stripe tribute), glowing LCD clock & visualizer, scrolling marquee, **Always on Top (`Ctrl+A`)**, **Jump to File (`J`)**, auto-scroll keeping the active track visible in the playlist, `.m3u`/`.m3u8` playlists, and collapsible `EQ` / `AI` / `PL` / `RAD` drawers.
- **Built-In Internet Radio Streaming (`RAD`) & Lossless Recording (`● REC`)**: Stream **470+ curated stations across 16 genres** out of the box (sourced from the CC0 [deroverda/recommended-radio-streams](https://github.com/deroverda/recommended-radio-streams) directory) with one-click live GitHub sync (`↻ SYNC`), custom stream / `.m3u` / `.pls` URL import (`+ URL`), pure-Rust HTTP/HTTPS Icecast, SHOUTcast (`ICY 200 OK`), `.pls`, and HLS `.m3u8` decoding, live **ICY `StreamTitle`** now-playing metadata, dedicated radio favorites, full 10-band EQ & spectrum visualizer support, and **lossless stream recording (`● REC`)** with bidirectional **±20 s (40 s) `SPLIT: AUTO`** silence/crossfade detection (handling both early and late radio titles), per-station `+Ns` delay, continuous single-file rotation (`MAX:`), automatic **ID3v2 tagging**, and a **decoupled `LiveRadioFeed`** so switching output devices never interrupts recording.
- **Built for MP3 Collections & AI-Generated Music**: Scans hundreds of MP3s in milliseconds and surfaces **prompts**, **style tags**, **production/FX notes**, **negative tags**, **highlighted & `.lrc`/`SYLT` synchronized karaoke lyrics** (click-to-seek), **inline ID3/Tag editing (`Alt+3`)**, **embedded cover art (`APIC`)**, **C2PA provenance (`GEOB` JUMBF/CBOR)** with exact AI model versions (e.g. `chirp-auk-turbo-t2`), direct `Suno ↗` links (`WOAS`), and sidecar `.json`/`.txt` files.
- **10 Built-In Languages with OS Auto-Detection**: Automatically matches your OS language on first launch and switches instantly at runtime with zero external locale files — **English, Italiano, Español, Français, Deutsch, Português, Nederlands, Polski, Türkçe, Русский**.

---

## Screenshots

<table>
  <tr>
    <td align="center" width="50%">
      <strong>NanoAmp Theme</strong><br />
      <img src="assets/screenshots/nanoamp-theme.png" alt="NanoAmp Theme — Main Deck, 10-Band EQ, Lyrics & Playlist" width="100%" />
    </td>
    <td align="center" width="50%">
      <strong>NanoAmp Classic Theme (Winamp 2.x Tribute)</strong><br />
      <img src="assets/screenshots/nanoamp-classic.png" alt="NanoAmp Classic Theme — Winamp 2.x Style" width="100%" />
    </td>
  </tr>
</table>

<p align="center">
  <strong>Windowshade Compact Mini-Bar (<code>Ctrl+W</code> or double-click titlebar)</strong><br />
  <img src="assets/screenshots/nanoamp-windowshade.png" alt="NanoAmp Windowshade Compact Mode" width="85%" />
</p>

---

## Feature Overview

| Area | Highlights |
|---|---|
| **Audio Engine & DSP** | Pure-Rust `rodio` + `symphonia` on an isolated background worker thread supporting `MP3`, `FLAC`, `WAV`, `OGG`, `M4A`, `AAC`, `OPUS` with live **Audio Output Device selector (`OUT:`)**, automatic disconnect recovery to System Default, clickless **25 ms soft fade**, **ReplayGain (`RG`)**, **Playback Speed (`0.5x – 2.0x`)**, **A-B Section Loop**, **Sleep Timer (`ZZZ`)** with 10 s fade-out, **Resume on startup**, seeking, volume, stereo balance, Shuffle, and Repeat (`Off` / `All` / `One`) |
| **Internet Radio (`RAD`) & Recorder (`● REC`)** | Decoupled `LiveRadioFeed` HTTP/HTTPS streamer (OS-native TLS on Windows/macOS, `rustls` + system roots on Linux) supporting Icecast, SHOUTcast (`ICY 200 OK`), `.pls`, `.m3u`, and HLS `.m3u8`/`.ts` with live **ICY `StreamTitle`**; **470+ stations across 16 genres** ([recommended-radio-streams](https://github.com/deroverda/recommended-radio-streams), CC0), **`↻ SYNC`**, **`+ URL`** import, radio **Favorites (`★`)**, and **lossless `● REC` recorder** (`SONG` mode with bidirectional **±20 s / 40 s `SPLIT: AUTO`** + per-station `+Ns` delay, `SINGLE` mode with `MAX:` rotation, automatic ID3v2 tags, uninterrupted across `OUT:` device changes) |
| **Frameless, Tray & Transparency** | Borderless Winamp chassis with smooth multi-monitor negative-X/mixed-DPI dragging, inline **Opacity slider (`α` `0%`–`100%`)**, `Alt+↑/↓` transparency shortcuts, and native **Windows System Tray (`T`)** with live tooltip, localized right-click controls, and a glowing **red `REC` LED dot** when recording |
| **LCD Visualizer** | Compact top-left LCD with a centered digital clock above and a real-time **20-band FFT Spectrum Analyzer** (falling peak caps) + **Oscilloscope** below (single-click cycles Spectrum / Oscilloscope / Off; double-click toggles the time row) |
| **10-Band Graphic EQ (`EQ`)** | Classic Winamp bands (`60 Hz` – `16 kHz`) + Preamp, lock-free RBJ biquad filters, soft `tanh` anti-clipping limiter, live frequency response curve, 10 built-in presets, plus **Custom EQ Presets (`SAVE` / `DEL`)** — active on both local files and live radio |
| **AI Prompt, Synced Lyrics & Tag Editor (`AI`)** | Three dedicated tabs (defaulting to **LYRICS**): **LYRICS** (color-coded `[prompt directives]` + **`.lrc` & ID3v2 `SYLT` synced karaoke lyrics** with click-to-seek), **PROMPT** (explicit prompt, style, production, negative tags, arrangement cues, one-click copy), and **TAGS & C2PA** (raw ID3v2/Vorbis/MP4 frames, decoded C2PA manifest, sidecar `.json`/`.txt`, and inline **`Alt+3` Tag Editor**); switches to a **Live Radio Station** card when streaming radio |
| **Themes** | Switch live between **NanoAmp** (brushed dark-metal hardware rackmount with corner screws, steel brackets, emerald-glass LCD bezel) and **NanoAmp Classic** (classic Winamp 2.x blue-grey bevels, golden titlebar stripes, pitch-black lime LCD, royal-blue active track bar) |
| **Playlist Editor (`PL`)** | Seamless **`FILES` / `RADIO`** switch, background recursive folder scan, drag & drop, **Favorites (`★`)** & **Favorites-Only** rotation, **`Ctrl+Click` / `Shift+Click` Multi-Selection Loop (`SEL`)**, Winamp **Playback Queue (`Q` / `Shift+Q`)**, **`MISC` ops** (Randomize, Reverse, Dedup, Remove missing, Select All `Ctrl+Shift+A`, `Delete`, `Ctrl+↑/↓` manual reorder), instant Jump-to-File filter (`J`), sorting, and `.m3u8` export |
| **Classic Winamp Ergonomics** | **Windowshade** single-row mini mode (`Ctrl+W`), **Always on Top** (`Ctrl+A`), and classic `Z/X/C/V/B` transport shortcuts |
| **Portable Mode** | Place an empty `.portable` file (or `nanoamp.json`) next to the executable to store all settings alongside the binary without touching user profile folders |

---

## Quick Start

### Build the Standalone Release Binary

```bash
git clone https://github.com/matteobaccan/NanoAmp.git
cd NanoAmp
cargo build --release
```

The standalone mono-executable is generated at:
- **Windows**: `target\release\nanoamp.exe` (statically linked MSVC CRT via `.cargo/config.toml` + stripped symbols)
- **macOS / Linux**: `target/release/nanoamp`

### Run from CLI or Drag & Drop

```bash
# Launch normally (automatically reopens your last folder)
./nanoamp

# Open a specific music folder or M3U/M3U8 playlist directly
./nanoamp "D:\youtube\mp3\mp3"
```

You can also drag and drop any folder, audio file, or `.m3u`/`.m3u8` playlist directly onto the NanoAmp window.

---

## Keyboard Shortcuts (Classic Winamp Bindings)

| Shortcut | Action |
|---|---|
| `Space` / `C` | Play / Pause |
| `X` | Play (or restart current track) |
| `V` | Stop |
| `Z` / `B` | Previous / Next track (or radio station in Radio mode) |
| `←` / `→` | Seek ±5 seconds |
| `↑` / `↓` | Volume ±5% |
| `Alt + ↑` / `Alt + ↓` | Window transparency / opacity (`0%` – `100%`) |
| `J` | **Jump to File** (opens Playlist & focuses instant filter) |
| `Q` / `Shift + Q` | Enqueue/dequeue track(s) in Winamp **Playback Queue** / clear queue |
| `Ctrl+Click` / `Shift+Click` | Multi-select tracks in Playlist to loop playback strictly within selection (`Esc` clears) |
| `F` | Toggle **Favorite** star on current track or radio station |
| `S` | Toggle Shuffle |
| `R` | Cycle Repeat (`Off` → `All` → `One`) |
| `Ctrl + W` | Toggle **Windowshade** compact mini-bar |
| `Ctrl + A` | Toggle **Always on Top** |
| `Alt + G` | Toggle Graphic Equalizer (`EQ`) |
| `Alt + P` | Toggle AI Prompt & Tag Inspector (`AI`) |
| `Alt + E` | Toggle Playlist Editor (`PL`) |
| `Alt + 3` | Open inline ID3 / Metadata Tag Editor |
| `Delete` | Remove selected/inspected track(s) from Playlist (never deletes from disk) |
| `Ctrl + ↑` / `Ctrl + ↓` | Move selected track(s) up/down in Playlist (manual order) |
| `Ctrl + Shift + A` | Select all visible tracks in Playlist |
| `[` / `]` / `\` | Set **A-B Loop** start (`A`), end (`B`), or clear (`\`) |
| `Ctrl + Shift + T` | Toggle **Sleep Timer (`ZZZ`)** strip |

---

## GitHub Social Preview Setup

A ready-to-upload **1280×640 PNG** social preview image is included at [`assets/social-preview.png`](assets/social-preview.png):
1. Open **Repository Settings → General → Social preview → Edit → Upload an image...**
2. Select `assets/social-preview.png`.

---

## Documentation

- [Architecture & Audio/DSP Pipeline](docs/ARCHITECTURE.md)
- [AI Prompt, Suno, C2PA & Sidecar Metadata Guide](docs/METADATA.md)
- [Roadmap & Technical Specifications](docs/ROADMAP.md)
- [Contributing Guide](CONTRIBUTING.md)
- [Changelog](CHANGELOG.md)
- [MIT License](LICENSE)

---

## Internet Radio Directory & Attribution

NanoAmp bundles a snapshot of the public-domain (CC0) [**recommended-radio-streams**](https://github.com/deroverda/recommended-radio-streams) directory (`assets/recommended-radio-streams.m3u`) covering 16 genres (Ambient/Lo-Fi, Electronic, Jazz & Blues, Rock/Indie, Classical, Funk/Soul/Hip-Hop, Video Game/Chiptune, World & Regional, and more).

- Click **`RAD`** in the titlebar (or **`RADIO`** in the Playlist header) to switch to Internet Radio mode.
- Click **`↻ SYNC`** at any time to fetch the latest per-genre `.m3u` playlists directly from GitHub and cache them locally (`radio_directory.json`).
- Click **`+ URL`** to add any direct stream URL (`http://` / `https://`) or import a remote `.m3u` / `.pls` playlist.

---

## License

Released under the **MIT License**. See [LICENSE](LICENSE) for full details.
