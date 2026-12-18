# Changelog

All notable changes to **NanoAmp** will be documented in this file.

## [0.1.0] - 2026-12-18

### Added
- Classic **Winamp 2.x** dark-metallic cross-platform GUI built with pure Rust (`egui` / `eframe`).
- Single standalone zero-dependency **mono-exe** build (static MSVC CRT + stripped release symbols on Windows) with optional portable mode (`nanoamp.json` / `.portable`).
- Cross-platform audio engine (`rodio` + `symphonia`) supporting `MP3`, `FLAC`, `WAV`, `OGG`, `M4A`, `AAC`, `OPUS` with seeking, volume, stereo balance, shuffle, and repeat (`Off` / `All` / `One`).
- Lock-free **10-band Graphic Equalizer** (`60 Hz` – `16 kHz` + Preamp, live frequency curve graph, 10 built-in presets, soft limiter).
- Real-time **FFT Spectrum Analyzer** (20 segmented Winamp bars with falling peak caps) and **Oscilloscope** mode.
- **AI Prompt, Lyrics & Tag Inspector**:
  - Smart extraction of `Style`, `Production`, `Negative tags`, and arrangement cues from `USLT` / `TXXX` / `COMM`.
  - Pure-Rust **C2PA** (`GEOB` JUMBF/CBOR) provenance parser extracting provider, exact Suno model version (e.g. `chirp-auk-turbo-t2`), creation timestamp, and song ID.
  - Clickable `Suno ↗` link from `WOAS` (with automatic NUL-byte sanitization).
  - Embedded `APIC` cover art thumbnail & full raw ID3v2/Vorbis/MP4 tag viewer.
  - Automatic sidecar `.json` / `.txt` prompt detection.
- High-performance **Playlist Editor** with background recursive folder scanning, drag & drop, instant multi-field search (including prompt/style/model), and sorting.
- Frameless borderless Winamp chassis (draggable titlebar, edge/corner resize, `_`/`×` window controls) with two switchable themes: **NanoAmp** and **NanoAmp Classic** (Winamp 2.x tribute).
- Native embedded Windows executable icon (`assets/nanoamp.ico` via `build.rs` + `rc.exe`) and runtime cross-platform window icon.
- Lyrics-first default inspector view and automatic playlist centering to keep the currently playing track visible on screen.
- Classic Winamp ergonomics: **Windowshade** single-row mini mode (`Ctrl+W`), **Always on Top** (`Ctrl+A`), **Jump to File** (`J`), `.m3u`/`.m3u8` playlist import/export, and classic `Z/X/C/V/B` shortcuts.
- Zero-dependency **10-language UI** (`EN`, `IT`, `ES`, `FR`, `DE`, `PT`, `NL`, `PL`, `TR`, `RU`) switchable live at runtime.
- Project logo, embedded app icon, GitHub social preview artwork (`1280x640`), MIT license, and complete English documentation.
