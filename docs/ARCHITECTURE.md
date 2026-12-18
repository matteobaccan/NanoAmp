# NanoAmp Architecture

NanoAmp is designed around four core principles:

1. **Zero external dependencies**: Single standalone executable (`.exe` on Windows, single binary on macOS/Linux) with no FFmpeg, VLC, Electron, WebView2, or side DLLs required.
2. **Low resource footprint & CPU-friendly**: Runs smoothly on integrated graphics or OpenGL software renderers (`llvmpipe`/Mesa), with all audio decoding, EQ, FFT, and metadata parsing executing lightly on CPU.
3. **Lock-free real-time audio path**: UI adjustments (volume, balance, 10-band EQ) propagate via atomic variables so the audio thread never blocks on UI locks.
4. **Decoupled modules**: Audio DSP, metadata/C2PA extraction, configuration, and UI are completely independent Rust modules.

## Module Overview

```text
src/
├── main.rs        # Native entry point, CLI path handling, embedded window icon
├── config.rs      # Persistent & portable JSON configuration (volume, EQ, language, UI toggles)
├── i18n.rs        # Zero-dependency compile-time UI localization (10 languages)
├── metadata.rs    # ID3v2, Lofty, C2PA (GEOB/JUMBF/CBOR), Suno/AI prompt & sidecar parser
├── dsp.rs         # Lock-free atomic DSP bridge, 10-band RBJ biquad EQ, 1024-pt FFT analyzer
├── audio.rs       # Cross-platform playback engine (rodio + symphonia + WinampDspSource)
└── ui/
    └── mod.rs     # Winamp 2.x Classic dark-metallic egui interface, Windowshade, LCD & drawers
```

## Audio & DSP Pipeline

```text
Audio File (MP3 / FLAC / WAV / OGG / M4A / AAC / OPUS)
  │
  ▼
rodio::Decoder (Symphonia pure-Rust decoder, supports seek)
  │  i16 interleaved samples
  ▼
WinampDspSource (custom rodio::Source wrapper)
  ├── Convert i16 -> f32
  ├── Check SharedDspParams atomic generation counter
  │     └── Recompute 10-band stereo RBJ peaking biquad coefficients only when changed
  ├── Apply Preamp + 10-band Graphic EQ (60 Hz .. 16 kHz) + soft tanh limiter
  ├── Tap post-EQ mono mix into 64-sample batch -> try_lock ring buffer (1024 samples)
  ├── Apply Stereo Balance (L/R pan) & Master Volume
  ▼
rodio::Sink -> cpal (WASAPI / CoreAudio / ALSA / PulseAudio / PipeWire)
```

### 10-Band Graphic Equalizer
- Uses Direct Form II Transposed **Robert Bristow-Johnson (RBJ) Audio EQ Cookbook** peaking biquad filters at classic Winamp center frequencies: `60`, `170`, `310`, `600`, `1K`, `3K`, `6K`, `12K`, `14K`, `16K` Hz with musical `Q = 1.41`.
- Gain range: `-12.0 dB` to `+12.0 dB` per band + `-12.0 dB` to `+12.0 dB` Preamp.
- Soft `tanh` limiting above `0.92` amplitude prevents harsh digital clipping when heavily boosting bass or treble.
- Biquad filter delay lines (`z1`, `z2`) are reset automatically on seek to eliminate audio clicks.

### Real-Time Spectrum & Oscilloscope Visualizer
- The UI reads a 1024-sample mono snapshot from `AudioTap`, applies a **Hann window**, and computes a forward FFT via `rustfft`.
- Bins are grouped logarithmically from `45 Hz` to `16.5 kHz` into **20 Winamp-style segmented bars** with smooth gravity falloff and peak-hold caps.
- When paused or stopped, bars fall gently to zero and UI repaint cadence drops to `250 ms` (~0% CPU idle).

## Metadata Scanning Strategy
To keep large libraries (hundreds or thousands of MP3s) instant:
- Folder scanning runs on a dedicated background thread (`walkdir` + `std::sync::mpsc`) streaming `TrackSummary` entries incrementally into the playlist.
- `TrackSummary` omits cover-art byte buffers and full raw tag tables so RAM stays tiny even for thousands of files.
- Full `TrackDetails` (cover art decoding, full lyrics, raw ID3v2/Lofty frame table, C2PA assertions, and sidecar `.json`/`.txt`) are loaded on demand when a track is clicked or played (< 2 ms per track).

## Portable Mono-EXE & Binary Size Optimization
NanoAmp is pinned to **Rust 1.100.1** (`rust-toolchain.toml`) and aggressively optimized for binary size:
- `[profile.release]`: `opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`, `overflow-checks = false`.
- **Feature pruning**: disables unused features (`accesskit`, `persistence`, `web_screen_reader`, `bmp`/`gif`, unused audio codecs) while keeping full `MP3/FLAC/WAV/OGG/AAC/M4A` playback and embedded fonts.
- **Windows static standalone linking** (`.cargo/config.toml`): links the MSVC C runtime statically (`+crt-static`) with `/OPT:REF` and `/OPT:ICF` (identical COMDAT folding), so `nanoamp.exe` depends strictly on built-in Windows OS DLLs.
- **Portable configuration** (`src/config.rs`):
  1. If `nanoamp.json` or `.portable` exists in the same folder as the `nanoamp` executable, configuration is read from and written to `<exe_dir>/nanoamp.json`.
  2. Otherwise, configuration is stored cleanly in the standard OS user config directory (`%APPDATA%\nanoamp\NanoAmp\config.json` on Windows, `~/.config/nanoamp/config.json` on Linux, `~/Library/Application Support/com.nanoamp.NanoAmp/config.json` on macOS).
