# Contributing to NanoAmp

Thank you for your interest in contributing to **NanoAmp**!

## Development Prerequisites
- **Rust 1.100.1** (pinned automatically via `rust-toolchain.toml`)
- **Windows**: Visual Studio Build Tools with the C++ workload (MSVC linker + Windows SDK)
- **macOS**: Xcode Command Line Tools
- **Linux**: Standard C compiler + ALSA/OpenGL dev libraries (`libasound2-dev`, `libgtk-3-dev` for native file dialogs via `rfd`)

## Local Build & Testing

```bash
# Run unit tests (DSP biquad EQ, Suno/ID3/sidecar parser)
cargo test

# Run in debug mode with a test folder
cargo run -- "/path/to/your/mp3s"

# Build the optimized standalone release executable
cargo build --release
```

### Real-Folder Smoke Test
You can benchmark and test metadata/C2PA extraction against a real folder of MP3s using the ignored smoke test:

```bash
NANOAMP_TEST_DIR="D:\path\to\mp3s" cargo test real_folder_smoke_test -- --ignored --nocapture
```

## Guidelines
- Keep NanoAmp **pure Rust**, **lightweight**, and **zero external runtime dependencies** (avoid introducing Node/WebView/FFmpeg/C-library requirements).
- Keep the audio thread (`src/audio.rs`, `src/dsp.rs`) **lock-free** — never allocate or take blocking mutexes per sample.
- Add unit tests for new metadata parsers (e.g., new AI music platforms or sidecar formats) in `src/metadata.rs`.
- Format code with `cargo fmt` and ensure `cargo test` passes with zero warnings before opening a pull request.

## License
By contributing, you agree that your contributions will be licensed under the [MIT License](LICENSE).
