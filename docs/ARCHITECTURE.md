# NanoAmp Architecture

NanoAmp is designed around four core principles:

1. **Zero external dependencies**: Single standalone executable (`.exe` on Windows, single binary on macOS/Linux) with no FFmpeg, VLC, Electron, WebView2, or side DLLs required.
2. **Low resource footprint & CPU-friendly**: Runs smoothly on integrated graphics or OpenGL software renderers (`llvmpipe`/Mesa), with all audio decoding, EQ, FFT, and metadata parsing executing lightly on CPU.
3. **Lock-free real-time audio path**: UI adjustments (volume, balance, 10-band EQ) propagate via atomic variables so the audio thread never blocks on UI locks.
4. **Decoupled modules**: Audio DSP, metadata/C2PA extraction, configuration, and UI are completely independent Rust modules.

## Module Overview

```text
src/
├── main.rs        # Native entry point, CLI path & --screenshot handling, embedded window icon
├── config.rs      # Persistent & portable JSON configuration (volume, EQ, favorites, custom radios, UI toggles)
├── i18n.rs        # Zero-dependency compile-time UI localization (10 languages + OS locale auto-detection)
├── metadata.rs    # ID3v2/Lofty reader & tag editor, C2PA (GEOB/JUMBF/CBOR), Suno/AI prompt, ReplayGain & .lrc/SYLT parser
├── radio.rs       # Radio directory, RadioBrowser 50k+ API, iTunes/Deezer art + APIC, LRCLIB lyrics, Auto-Reconnect, Proxy, Ogg-FLAC & ±20s REC
├── dsp.rs         # Lock-free atomic DSP bridge (EQ, ReplayGain, Speed), 10-band RBJ biquad EQ, 1024-pt FFT analyzer
├── audio.rs       # Isolated background audio worker thread (rodio 0.23 native f32), soft fade, speed resampler, device switch & watchdog
├── os_keys.rs     # Zero-dependency Win32 Global Hotkeys & Media Keys (RegisterHotKey on hidden HWND_MESSAGE)
├── tray.rs        # Zero-dependency Win32 native System Tray icon, localized menu & red REC LED badge
├── win_drag.rs    # Multi-monitor mixed-DPI physical-pixel borderless dragger + 14 px magnetic edge snap & top/bottom dock (Win32)
└── ui/
    ├── theme.rs   # Theme palettes (NanoAmp hardware chrome & NanoAmp Classic Winamp 2.x) + opacity scaling
    └── mod.rs     # Borderless Winamp egui interface, Windowshade, LCD, EQ, AI Inspector, Playlist & Radio
```

## Audio & DSP Pipeline

```text
Local Audio File (MP3/FLAC/WAV/OGG/M4A/AAC)    OR    Live Internet Radio (HTTP/HTTPS/ICY/PLS/HLS/Ogg-FLAC)
  │                                                    │  ureq 3 + OS native TLS / rustls (+ optional HTTP/S Proxy) -> IcyStreamReader / HlsStreamReader
  ▼                                                    ▼  -> 512 KB BufferedStreamReader -> SymphoniaStreamSource -> Paced LiveRadioFeed (3 s PCM + Auto-Reconnect)
rodio::Decoder (Symphonia, native f32)          LiveRadioOutputSource (detachable f32 consumer)
  │  f32 interleaved samples                           │  f32 interleaved samples
  └──────────────────────────┬─────────────────────────┘
                             ▼
WinampDspSource (custom rodio::Source<Item = f32> wrapper)
  ├── Apply ~25 ms soft fade envelope + lock-free fractional speed resampler (0.5x–2.0x)
  ├── Check SharedDspParams atomic generation counter
  │     └── Recompute 10-band stereo RBJ peaking biquad coefficients only when changed
  ├── Apply ReplayGain + Preamp + 10-band Graphic EQ (60 Hz .. 16 kHz) + soft tanh limiter
  ├── Tap post-EQ mono mix into 64-sample batch -> try_lock ring buffer (1024 samples) + sample heartbeat
  ├── Apply Stereo Balance (L/R pan) & Master Volume
  ▼
Isolated Audio Worker Thread: rodio::Sink -> cpal (WASAPI / CoreAudio / ALSA / PulseAudio / PipeWire)
```

### 10-Band Graphic Equalizer
- Uses Direct Form II Transposed **Robert Bristow-Johnson (RBJ) Audio EQ Cookbook** peaking biquad filters at classic Winamp center frequencies: `60`, `170`, `310`, `600`, `1K`, `3K`, `6K`, `12K`, `14K`, `16K` Hz with musical `Q = 1.41`.
- Gain range: `-12.0 dB` to `+12.0 dB` per band + `-12.0 dB` to `+12.0 dB` Preamp.
- Soft `tanh` limiting above `0.92` amplitude prevents harsh digital clipping when heavily boosting bass or treble.
- Biquad filter delay lines (`z1`, `z2`) are reset automatically on seek to eliminate audio clicks.

### Real-Time Spectrum & Oscilloscope Visualizer
- The UI reads a 1024-sample mono snapshot from `AudioTap`, applies a **Hann window**, and computes an in-place 1024-point **radix-2 Cooley-Tukey FFT** in pure Rust (zero external FFT crate).
- Bins are grouped logarithmically from `45 Hz` to `16.5 kHz` into **20 Winamp-style segmented bars** with smooth gravity falloff and peak-hold caps.
- When paused or stopped, bars fall gently to zero and UI repaint cadence drops to `250 ms` (~0% CPU idle).

## Internet Radio Streaming Pipeline
- **Directory, Subscriptions & RadioBrowser Online (`src/radio.rs`)**: Embeds a deflate-compressed CC0 snapshot (`assets/recommended-radio-streams.m3u`, ~14 KB compressed in binary) from `deroverda/recommended-radio-streams` for instant offline startup, refreshes all 16 per-genre `.m3u` playlists plus any user-subscribed external `.m3u`/`.pls` lists in parallel on `↻ SYNC` (`radio_directory.json`), and queries the 50,000+ community **RadioBrowser API** (`all.api.radio-browser.info/json/servers` mirror discovery, `hidebroken=true`, Country / `HQ 192+` / `FLAC` filters, zero API key).
- **Protocol, Proxy & Metadata Support**: Uses `ureq 3` with OS-native TLS (SChannel on Windows, Security.framework on macOS) and `rustls` with system root certificates on Linux, optional **HTTP/HTTPS Proxy** with *proxy-or-fail* enforcement (skipping direct raw-TCP SHOUTcast v1 fallback whenever a proxy is active), recursive `.pls` / `.m3u` resolution, pure-Rust HLS `.m3u8` 3-segment live-edge streaming with MPEG-TS (`.ts`) elementary-stream extraction, chained **Ogg-FLAC / Ogg-Vorbis** Vorbis Comment live updates on `ResetRequired`, and **Icecast `status-json.xsl` / AzuraCast `/api/nowplaying`** fallback polling for non-ICY streams.
- **Paced Buffering, Auto-Reconnect & Lossless Recording**: `BufferedStreamReader` prefetches into a **512 KB** compressed buffer while `LiveRadioFeed` prebuffers **1.0 s** of PCM and paces decoding at a **3.0 s** high-water mark while an output consumer is active (switching to a 5 s drop-oldest ring only when paused/detached so HTTP & `● REC` never stall), with transparent exponential-backoff **Auto-Reconnect** (`1s..10s`). When `● REC` is active, `RadioRecorder` tees raw post-ICY/post-TS audio bytes losslessly with frame-sync alignment, `- partial` station-switch marking, `SingleFile` rotation (`MAX:`), `ByTrack` smart splitting (`SPLIT: AUTO` bidirectional `±20 s` RMS silence & crossfade valley analysis or per-station `+Ns`), and automatic **ID3v2 + `APIC` cover art tagging** (`lofty`, backed by a 64-entry iTunes/Deezer RAM cache).
- **Online Lyrics (`LRCLIB`) & Static Web Player**: Queries open-source `lrclib.net` (zero API key, 32-entry RAM cache) for live radio lyrics and local `.lrc` downloads (`SAVE .LRC`). A standalone zero-dependency HTML5 + Web Audio 10-band EQ edition lives in `site/player.html` and deploys to GitHub Pages via `.github/workflows/pages.yml`.
- **Disconnect Resilience** (`src/audio.rs`): `OutputStream` and `Sink` live exclusively on an isolated background worker thread so a stalled or unplugged USB/Bluetooth/HDMI device can never freeze the GUI; a sample-heartbeat watchdog automatically falls back to `System Default` and resumes playback.

## Metadata Scanning Strategy
To keep large libraries (hundreds or thousands of MP3s) instant:
- Folder scanning runs on a dedicated background thread (`std::fs::read_dir` + `std::sync::mpsc`) streaming `TrackSummary` entries incrementally into the playlist.
- `TrackSummary` omits cover-art byte buffers and full raw tag tables so RAM stays tiny even for thousands of files.
- Full `TrackDetails` (cover art decoding, full lyrics, raw ID3v2/Lofty frame table, C2PA assertions, and sidecar `.json`/`.txt`) are loaded on demand when a track is clicked or played (< 2 ms per track).

## Portable Mono-EXE & Binary Size Optimization
NanoAmp is pinned to **Rust 1.100.1** (`rust-toolchain.toml`) and aggressively optimized for binary size (~6.6 MB standalone Windows mono-exe, ~3.0 MB release ZIP):
- `[profile.release]`: `opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`, `overflow-checks = false`.
- **Feature & crate pruning**: disables unused features (`default_fonts`, `accesskit`, `persistence`, `web_screen_reader`, `bmp`/`gif`/`webp`, unused audio codecs), strips `log`/`tracing` calls at compile time (`release_max_level_off`), and uses zero-dependency built-in implementations for 1024-pt FFT, RFC 8949 CBOR/C2PA decoding, recursive folder scanning, and OS config path resolution.
- **Subsetted & deflate-compressed embedded assets** (`build.rs`): compresses the bundled CC0 radio directory (`assets/recommended-radio-streams.m3u`) and subsetted UI fonts (`assets/fonts/Ubuntu-Light.ttf` + `Hack-Regular.ttf`, ~58 KB compressed covering all 10 UI languages) with raw deflate at build time and inflates them on startup.
- **Native static/dead-strip linking** (`.cargo/config.toml`): Windows links MSVC CRT statically (`+crt-static`, `/OPT:REF`, `/OPT:ICF`) so `nanoamp.exe` depends strictly on built-in Windows OS DLLs; Linux uses `-Wl,--gc-sections` / `-Wl,--as-needed` and macOS uses `-Wl,-dead_strip`.
- **Portable configuration** (`src/config.rs`):
  1. If `nanoamp.json` or `.portable` exists in the same folder as the `nanoamp` executable, configuration (`nanoamp.json`) and cached radio directory (`radio_directory.json`) are stored right next to the binary.
  2. Otherwise, files are stored cleanly in the standard OS user config directory (`%APPDATA%\nanoamp\NanoAmp\config\` on Windows, `~/.config/nanoamp/` on Linux, `~/Library/Application Support/com.nanoamp.NanoAmp/` on macOS).
