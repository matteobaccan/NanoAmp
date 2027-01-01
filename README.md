<p align="center">
  <img src="assets/social-preview.png" alt="NanoAmp — Winamp-Style MP3 Player in Rust" width="100%" />
</p>

<p align="center">
  <img src="assets/logo.png" alt="NanoAmp Logo" width="96" />
</p>

<h1 align="center">NanoAmp</h1>

<p align="center">
  <strong>Lightweight, zero-dependency, Winamp-style cross-platform audio &amp; Internet radio player in Rust</strong><br />
  with <strong>470+ curated &amp; 50,000+ RadioBrowser online stations</strong>, live cover art &amp; lossless <strong>● REC</strong> (with <code>APIC</code> &amp; ID3v2 tags), <strong>LRCLIB lyrics</strong>, <strong>Global Media Keys</strong>, 10-band EQ, 10-language UI, <strong>AI Prompt &amp; C2PA Inspector</strong>, and a <a href="https://matteobaccan.github.io/NanoAmp/player.html"><strong>Browser Web Player</strong></a>.
</p>

<p align="center">
  <a href="https://matteobaccan.github.io/NanoAmp/"><img src="https://img.shields.io/badge/website-NanoAmp%20Pages-00EC68?style=flat-square" alt="Website" /></a>
  <a href="https://github.com/matteobaccan/NanoAmp/actions/workflows/ci.yml"><img src="https://github.com/matteobaccan/NanoAmp/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/matteobaccan/NanoAmp/releases"><img src="https://img.shields.io/badge/version-v0.4.0-00EC68?style=flat-square" alt="Version: v0.3.0" /></a>
  <a href="https://github.com/matteobaccan/NanoAmp/blob/main/LICENSE"><img src="https://img.shields.io/badge/license-MIT-00EC68?style=flat-square" alt="License: MIT" /></a>
  <img src="https://img.shields.io/badge/rust-1.101.0-FFC642?style=flat-square" alt="Rust 1.101.0" />
  <img src="https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-50DEFF?style=flat-square" alt="Cross-platform" />
  <img src="https://img.shields.io/badge/binary-Single%20Mono--EXE-00EC68?style=flat-square" alt="Single Mono-EXE" />
  <img src="https://img.shields.io/badge/i18n-10%20Languages-FFC642?style=flat-square" alt="10 Languages" />
</p>

---

## Why NanoAmp?

- **True Single Mono-EXE, Zero External Dependencies**: One standalone native binary. Copy `nanoamp.exe` (or the macOS/Linux binary) anywhere — even onto a USB drive — and run it immediately. No FFmpeg, no VLC, no Electron/WebView2, no runtime DLLs, and no registry writes.
- **CPU-Friendly & Unobtrusive**: All audio decoding, 10-band EQ, FFT analysis, and metadata/C2PA parsing run lightly on CPU (~0% CPU when idle thanks to adaptive frame pacing). The `egui`/`eframe` interface requires **no dedicated GPU** and works cleanly on integrated graphics or OpenGL software renderers (`llvmpipe`/Mesa).
- **Classic Winamp 2.x Spirit, Magnetic Snap & Global Media Keys**: Frameless borderless Winamp chassis with smooth multi-monitor dragging, **14 px magnetic screen-edge snap** (hold `Shift` to bypass), **Windowshade** mini-bar (`Ctrl+W`) with 1-click **Top/Bottom Dock (`↑`/`↓`)**, live theme switcher (**NanoAmp** brushed dark-metal hardware chrome & **NanoAmp Classic** Winamp 2.x tribute), native Windows **System Tray (`T`)** with red `REC` LED badge, and native Win32 **Global Media Keys & Hotkeys (`K`)** (`Play/Pause`, `Next`, `Prev`, `Stop` + `Ctrl+Alt+Space/Left/Right/Down`).
- **Built-In Internet Radio Pro (`RAD`) & Lossless Recording (`● REC`)**: Stream **470+ curated CC0 stations** ([deroverda/recommended-radio-streams](https://github.com/deroverda/recommended-radio-streams)) offline-ready with `↻ SYNC` and **subscribable external `.m3u`/`.pls` playlists**, OR search **50,000+ stations online via RadioBrowser (`ONLINE`)** with Country, **`HQ 192+`**, and **`FLAC` lossless** filters. Features real-time paced buffering, transparent **Auto-Reconnect**, **chained `Ogg-FLAC`/`Ogg-Vorbis` live metadata**, **Icecast/AzuraCast fallback metadata**, **HTTP/HTTPS Proxy** (*proxy-or-fail*), **Live Cover Art** (iTunes/Deezer/favicon), **Recently Played history**, **LRCLIB lyrics**, and **lossless `● REC`** (`±20 s` bidirectional `SPLIT: AUTO`, per-station `+Ns` delay, `MAX:` rotation, `- partial` switch marking, and automatic **ID3v2 + `APIC` cover tagging** on a decoupled `LiveRadioFeed`).
- **Built for MP3 Collections & AI-Generated Music**: Scans hundreds of MP3s in milliseconds and surfaces **prompts**, **style tags**, **production/FX notes**, **negative tags**, **highlighted & `.lrc`/`SYLT` synchronized karaoke lyrics** (click-to-seek + **LRCLIB `FETCH LYRICS` & `SAVE .LRC`**), **inline ID3/Tag editing (`Alt+3`)**, **embedded cover art (`APIC`)**, **C2PA provenance (`GEOB` JUMBF/CBOR)** with exact AI model versions (e.g. `chirp-auk-turbo-t2`), direct `Suno ↗` links (`WOAS`), and sidecar `.json`/`.txt` files.
- **Try It in Your Browser**: Includes a zero-dependency static [**NanoAmp Web Player**](https://matteobaccan.github.io/NanoAmp/player.html) (HTML5 + Web Audio 10-band EQ, 20-band FFT visualizer, drag-and-drop local playback, and Curated + RadioBrowser HTTPS radio) hosted on GitHub Pages.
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
| **Internet Radio (`RAD`) & Recorder (`● REC`)** | Decoupled `LiveRadioFeed` HTTP/HTTPS streamer (OS-native TLS on Windows/macOS, `rustls` + system roots on Linux) with **real-time backpressure buffering (512 KB + 3 s PCM)**, **Auto-Reconnect**, Icecast, SHOUTcast (`ICY 200 OK`), `.pls`, `.m3u`, HLS `.m3u8`/`.ts`, **chained `Ogg-FLAC`/`Ogg-Vorbis` metadata**, **Icecast/AzuraCast JSON fallback**, and **HTTP/HTTPS Proxy (*proxy-or-fail*)**; **470+ curated CC0 stations** + **subscribable `.m3u` lists** + **50,000+ RadioBrowser `ONLINE` search (`Country` / `HQ 192+` / `FLAC`)**; **Live Cover Art (`ART`)**, **Recently Played history**, **LRCLIB lyrics**, and **lossless `● REC`** (`±20 s` `SPLIT: AUTO`, per-station `+Ns`, `MAX:` rotation, `- partial` marking, automatic **ID3v2 + `APIC` cover embedding**) |
| **Frameless, Tray, Snap & Media Keys** | Borderless Winamp chassis with smooth multi-monitor dragging, **14 px magnetic screen-edge snap** (hold `Shift` to bypass), Windowshade **Top/Bottom Dock (`↑`/`↓`)**, inline **Opacity slider (`α` `0%`–`100%`)**, native **Windows System Tray (`T`)** with red `REC` LED dot, and native Win32 **Global Media Keys & Hotkeys (`K`)** |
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
| `M` | **Mute / Unmute** audio (also clickable `VOL` / `MUTE` pill on the deck) |
| `Alt + ↑` / `Alt + ↓` | Window transparency / opacity (`0%` – `100%`) |
| `J` | **Jump to File** (opens Playlist & focuses instant filter) |
| `Q` / `Shift + Q` | Enqueue/dequeue track(s) in Winamp **Playback Queue** / clear queue |
| `Ctrl+Click` / `Shift+Click` | Multi-select tracks in Playlist to loop playback strictly within selection (`Esc` clears) |
| `F` | Toggle **Favorite** star on current track or radio station |
| `S` | Toggle Shuffle |
| `R` | Cycle Repeat (`Off` → `All` → `One`) |
| `Ctrl + W` | Toggle **Windowshade** compact mini-bar |
| `Ctrl + A` | Toggle **Always on Top** |
| `Ctrl + +` / `Ctrl + -` / `Ctrl + 0` | **UI scale** up / down / reset (`75%` – `150%`, also in the titlebar) |
| `Alt + G` | Toggle Graphic Equalizer (`EQ`) |
| `Alt + P` | Toggle AI Prompt & Tag Inspector (`AI`) |
| `Alt + E` | Toggle Playlist Editor (`PL`) |
| `Alt + 3` | Open inline ID3 / Metadata Tag Editor |
| `Delete` | Remove selected/inspected track(s) from Playlist (never deletes from disk) |
| `Ctrl + Z` / `Ctrl + Y` | **Undo / Redo** (up to 30 steps) for Playlist & Radio edits (add, save, remove, favorite, reorder, clear) |
| `Ctrl + ↑` / `Ctrl + ↓` | Move selected track(s) up/down in Playlist (manual order) |
| `Ctrl + Shift + A` | Select all visible tracks in Playlist |
| `[` / `]` / `\` | Set **A-B Loop** start (`A`), end (`B`), or clear (`\`) |
| `Ctrl + Shift + T` | Toggle **Sleep Timer (`ZZZ`)** strip |
| `Media Keys` / `Ctrl+Alt+Space/←/→/↓` | **Global Hotkeys (`K`, Windows)** — Play/Pause, Prev, Next, Stop even in background or System Tray |
| `Shift + Drag` | Temporarily bypass **Magnetic Screen-Edge Snap** while dragging |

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
- Switch between **`CURATED`** (470+ CC0 stations + your saved/subscribed lists) and **`ONLINE`** (**50,000+ RadioBrowser stations** with Country, `HQ 192+`, and `FLAC` filters — click `+` / `●` to toggle saving locally, or `★` to save & favorite).
- Click **`↻ SYNC`** at any time to refresh all 16 per-genre CC0 playlists plus any subscribed external `.m3u`/`.pls` lists (`radio_directory.json`).
- Click **`+ URL`** to add a direct stream URL or subscribe to a remote `.m3u` / `.m3u8` / `.pls` playlist, or **`PROXY`** to configure an HTTP/HTTPS proxy (*proxy-or-fail*).

---

## License

Released under the **MIT License**. See [LICENSE](LICENSE) for full details.
