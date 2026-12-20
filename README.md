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
- **Built-In Internet Radio Streaming (`RAD`)**: Stream **470+ curated stations across 16 genres** out of the box (sourced from the CC0 [deroverda/recommended-radio-streams](https://github.com/deroverda/recommended-radio-streams) directory) with one-click live GitHub sync (`↻ SYNC`), custom stream / `.m3u` / `.pls` URL import (`+ URL`), pure-Rust HTTP/HTTPS Icecast, SHOUTcast (`ICY 200 OK`), `.pls`, and HLS `.m3u8` decoding, live **ICY `StreamTitle`** now-playing metadata, dedicated radio favorites, and full 10-band EQ & spectrum visualizer support.
- **Built for MP3 Collections & AI-Generated Music**: Scans hundreds of MP3s in milliseconds and surfaces **prompts**, **style tags**, **production/FX notes**, **negative tags**, **highlighted lyrics**, **embedded cover art (`APIC`)**, **C2PA provenance (`GEOB` JUMBF/CBOR)** with exact AI model versions (e.g. `chirp-auk-turbo-t2`), direct `Suno ↗` links (`WOAS`), and sidecar `.json`/`.txt` files.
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
| **Audio Engine** | Pure-Rust `rodio` + `symphonia` on an isolated background worker thread supporting `MP3`, `FLAC`, `WAV`, `OGG`, `M4A`, `AAC`, `OPUS` with live **Audio Output Device selector (`OUT:`)**, automatic disconnect recovery to System Default, seeking, volume, stereo L/R balance, Shuffle, and Repeat (`Off` / `All` / `One`) |
| **Internet Radio (`RAD`)** | HTTP/HTTPS streamer (OS-native TLS on Windows/macOS, `rustls` + system roots on Linux) supporting Icecast, SHOUTcast (including `ICY 200 OK`), `.pls`, `.m3u`, and HLS `.m3u8`/`.ts` with live **ICY `StreamTitle`** now-playing display; ships with **470+ stations across 16 genres** from [recommended-radio-streams](https://github.com/deroverda/recommended-radio-streams) (CC0), one-click **`↻ SYNC`** from GitHub, genre filter, custom **`+ URL`** import, and dedicated radio **Favorites (`★`)** |
| **Frameless & Transparency** | Borderless Winamp chassis with smooth multi-monitor negative-X/mixed-DPI dragging, inline **Opacity slider (`α` `0%`–`100%`)**, and `Alt+↑/↓` transparency shortcuts |
| **LCD Visualizer** | Compact top-left LCD with a centered digital clock above and a real-time **20-band FFT Spectrum Analyzer** (falling peak caps) + **Oscilloscope** below (single-click cycles Spectrum / Oscilloscope / Off; double-click toggles the time row) |
| **10-Band Graphic EQ (`EQ`)** | Classic Winamp bands (`60 Hz` – `16 kHz`) + Preamp, lock-free RBJ biquad filters, soft `tanh` anti-clipping limiter, live frequency response curve, and 10 presets (`Flat`, `Rock`, `Pop`, `Dance`, `Synthwave`, `Bass Boost`, `Club`, `Vocal`, `Classical`, `Full Treble`) — active on both local files and live radio |
| **AI Prompt & Tag Inspector (`AI`)** | Three dedicated tabs (defaulting to **LYRICS**): **LYRICS** (color-coded `[prompt directives]` vs sung lyrics), **PROMPT** (explicit prompt, style, production, negative tags, arrangement cues, one-click copy), and **TAGS & C2PA** (every raw ID3v2/Vorbis/MP4 frame + decoded C2PA manifest + sidecar `.json`/`.txt`); automatically switches to a **Live Radio Station** card when streaming radio |
| **Themes** | Switch live between **NanoAmp** (brushed dark-metal hardware rackmount with corner screws, steel brackets, emerald-glass LCD bezel) and **NanoAmp Classic** (classic Winamp 2.x blue-grey bevels, golden titlebar stripes, pitch-black lime LCD, royal-blue active track bar) |
| **Playlist Editor (`PL`)** | Seamless **`FILES` / `RADIO`** switch, non-blocking background recursive folder scan (~365 ms for 240+ Suno MP3s with C2PA), drag & drop for folders/files/M3U playlists, **Favorites** star per track/station with **Favorites-Only** playback filter (`FAV` / `F`), instant Jump-to-File filter (`J`), sorting, and `.m3u8` export |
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
| `F` | Toggle **Favorite** star on current track or radio station |
| `S` | Toggle Shuffle |
| `R` | Cycle Repeat (`Off` → `All` → `One`) |
| `Ctrl + W` | Toggle **Windowshade** compact mini-bar |
| `Ctrl + A` | Toggle **Always on Top** |
| `Alt + G` | Toggle Graphic Equalizer (`EQ`) |
| `Alt + P` | Toggle AI Prompt & Tag Inspector (`AI`) |
| `Alt + E` | Toggle Playlist Editor (`PL`) |

---

## GitHub Social Preview Setup

A ready-to-upload **1280×640 PNG** social preview image is included at [`assets/social-preview.png`](assets/social-preview.png):
1. Open **Repository Settings → General → Social preview → Edit → Upload an image...**
2. Select `assets/social-preview.png`.

---

## Documentation

- [Architecture & Audio/DSP Pipeline](docs/ARCHITECTURE.md)
- [AI Prompt, Suno, C2PA & Sidecar Metadata Guide](docs/METADATA.md)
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
