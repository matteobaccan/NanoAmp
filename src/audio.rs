// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use crate::dsp::{AudioTap, GraphicEqBank, SharedDspParams};
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::source::SeekError;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
}

impl PlaybackState {
    fn to_u8(self) -> u8 {
        match self {
            PlaybackState::Stopped => 0,
            PlaybackState::Playing => 1,
            PlaybackState::Paused => 2,
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => PlaybackState::Playing,
            2 => PlaybackState::Paused,
            _ => PlaybackState::Stopped,
        }
    }
}

/// Wraps any rodio audio `Source` to apply our live 10-band Graphic EQ,
/// stereo balance, master volume, feed the FFT visualizer tap, and emit a
/// lock-free heartbeat so disconnected audio devices are detected immediately.
struct WinampDspSource<S>
where
    S: Source<Item = i16>,
{
    inner: S,
    params: Arc<SharedDspParams>,
    tap: Arc<AudioTap>,
    heartbeat: Arc<AtomicU64>,
    eq: GraphicEqBank,
    channels: usize,
    sample_rate: u32,
    channel_idx: usize,
    mono_accum: f32,
    tap_batch: [f32; 64],
    tap_count: usize,
}

impl<S> WinampDspSource<S>
where
    S: Source<Item = i16>,
{
    fn new(
        inner: S,
        params: Arc<SharedDspParams>,
        tap: Arc<AudioTap>,
        heartbeat: Arc<AtomicU64>,
    ) -> Self {
        let channels = inner.channels().max(1) as usize;
        let sample_rate = inner.sample_rate().max(8000);
        let mut eq = GraphicEqBank::new(sample_rate);
        eq.sync_from(&params);
        Self {
            inner,
            params,
            tap,
            heartbeat,
            eq,
            channels,
            sample_rate,
            channel_idx: 0,
            mono_accum: 0.0,
            tap_batch: [0.0; 64],
            tap_count: 0,
        }
    }
}

impl<S> Iterator for WinampDspSource<S>
where
    S: Source<Item = i16>,
{
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let raw = self.inner.next()?;
        let ch = self.channel_idx;
        if ch == 0 {
            self.eq.sync_from(&self.params);
        }

        let normalized = raw as f32 / 32768.0;
        let eq_out = self.eq.process_sample(normalized, ch);

        self.mono_accum += eq_out;
        self.channel_idx += 1;
        if self.channel_idx >= self.channels {
            self.channel_idx = 0;
            let mono = self.mono_accum / self.channels as f32;
            self.mono_accum = 0.0;
            self.tap_batch[self.tap_count] = mono;
            self.tap_count += 1;
            if self.tap_count >= self.tap_batch.len() {
                self.tap.push_batch(&self.tap_batch, self.sample_rate);
                self.heartbeat.fetch_add(1, Ordering::Relaxed);
                self.tap_count = 0;
            }
        }

        let vol = self.params.volume();
        let bal = self.params.balance();
        let pan_gain = if self.channels >= 2 {
            if ch == 0 {
                (1.0 - bal.max(0.0)).clamp(0.0, 1.0)
            } else if ch == 1 {
                (1.0 + bal.min(0.0)).clamp(0.0, 1.0)
            } else {
                1.0
            }
        } else {
            1.0
        };

        Some((eq_out * vol * pan_gain).clamp(-1.0, 1.0))
    }
}

impl<S> Source for WinampDspSource<S>
where
    S: Source<Item = i16>,
{
    fn current_frame_len(&self) -> Option<usize> {
        self.inner.current_frame_len()
    }

    fn channels(&self) -> u16 {
        self.inner.channels()
    }

    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let res = self.inner.try_seek(pos);
        if res.is_ok() {
            self.eq.reset();
            self.channel_idx = 0;
            self.mono_accum = 0.0;
            self.tap_count = 0;
        }
        res
    }
}

/// Enumerates all available audio output devices on the current OS.
pub fn list_output_devices() -> Vec<String> {
    let host = rodio::cpal::default_host();
    let Ok(devices) = host.output_devices() else {
        return Vec::new();
    };
    let mut names: Vec<String> = devices.filter_map(|d| d.name().ok()).collect();
    names.sort();
    names.dedup();
    names
}

fn open_output_stream(
    device_name: Option<&str>,
) -> Result<(OutputStream, OutputStreamHandle), String> {
    if let Some(wanted) = device_name {
        let host = rodio::cpal::default_host();
        if let Ok(devices) = host.output_devices() {
            for dev in devices {
                if dev.name().ok().as_deref() == Some(wanted) {
                    return OutputStream::try_from_device(&dev)
                        .map_err(|e| format!("Cannot open device '{wanted}': {e}"));
                }
            }
        }
    }
    OutputStream::try_default().map_err(|e| format!("Audio device unavailable: {e}"))
}

enum AudioCmd {
    Play {
        path: PathBuf,
        start_pos: Duration,
        start_paused: bool,
    },
    Pause,
    Resume,
    Stop,
    Seek(Duration),
    Shutdown,
}

struct WorkerShared {
    state: AtomicU8,
    pos_ms: AtomicU64,
    finished: AtomicBool,
    heartbeat: Arc<AtomicU64>,
    last_error: Mutex<Option<String>>,
}

impl WorkerShared {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: AtomicU8::new(PlaybackState::Stopped.to_u8()),
            pos_ms: AtomicU64::new(0),
            finished: AtomicBool::new(false),
            heartbeat: Arc::new(AtomicU64::new(0)),
            last_error: Mutex::new(None),
        })
    }

    fn set_error(&self, err: Option<String>) {
        if let Ok(mut guard) = self.last_error.lock() {
            *guard = err;
        }
    }
}

/// Spawns an isolated OS audio worker thread that exclusively owns `OutputStream`
/// and `Sink`. Because the GUI thread never touches WASAPI/CoreAudio/ALSA directly,
/// a disconnected Bluetooth/USB/HDMI audio device can never freeze the UI!
fn spawn_audio_worker(
    dsp: Arc<SharedDspParams>,
    tap: Arc<AudioTap>,
    device_name: Option<String>,
) -> (Sender<AudioCmd>, Arc<WorkerShared>) {
    let (tx, rx): (Sender<AudioCmd>, Receiver<AudioCmd>) = mpsc::channel();
    let shared = WorkerShared::new();
    let shared_bg = Arc::clone(&shared);

    std::thread::spawn(move || {
        let mut stream_opt: Option<OutputStream> = None;
        let mut handle_opt: Option<OutputStreamHandle> = None;
        let mut sink_opt: Option<Sink> = None;

        match open_output_stream(device_name.as_deref()) {
            Ok((stream, handle)) => {
                stream_opt = Some(stream);
                handle_opt = Some(handle);
            }
            Err(e) => {
                shared_bg.set_error(Some(e));
            }
        }

        loop {
            match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(AudioCmd::Play {
                    path,
                    start_pos,
                    start_paused,
                }) => {
                    if handle_opt.is_none() {
                        match open_output_stream(device_name.as_deref()) {
                            Ok((stream, handle)) => {
                                stream_opt = Some(stream);
                                handle_opt = Some(handle);
                            }
                            Err(e) => {
                                shared_bg.set_error(Some(e));
                                shared_bg
                                    .state
                                    .store(PlaybackState::Stopped.to_u8(), Ordering::Release);
                                continue;
                            }
                        }
                    }

                    // Stop any previous sink cleanly
                    if let Some(old) = sink_opt.take() {
                        old.stop();
                    }
                    tap.clear();
                    shared_bg.finished.store(false, Ordering::Release);

                    let file = match File::open(&path) {
                        Ok(f) => f,
                        Err(e) => {
                            shared_bg.set_error(Some(format!("Cannot open file: {e}")));
                            shared_bg
                                .state
                                .store(PlaybackState::Stopped.to_u8(), Ordering::Release);
                            continue;
                        }
                    };
                    let decoder = match Decoder::new(BufReader::new(file)) {
                        Ok(d) => d,
                        Err(e) => {
                            shared_bg.set_error(Some(format!("Audio decode failed: {e}")));
                            shared_bg
                                .state
                                .store(PlaybackState::Stopped.to_u8(), Ordering::Release);
                            continue;
                        }
                    };

                    let Some(handle) = handle_opt.as_ref() else {
                        continue;
                    };
                    let sink = match Sink::try_new(handle) {
                        Ok(s) => s,
                        Err(e) => {
                            shared_bg.set_error(Some(format!("Audio sink error: {e}")));
                            shared_bg
                                .state
                                .store(PlaybackState::Stopped.to_u8(), Ordering::Release);
                            continue;
                        }
                    };

                    let source = WinampDspSource::new(
                        decoder,
                        Arc::clone(&dsp),
                        Arc::clone(&tap),
                        Arc::clone(&shared_bg.heartbeat),
                    );
                    sink.append(source);
                    if start_pos > Duration::ZERO {
                        let _ = sink.try_seek(start_pos);
                    }
                    if start_paused {
                        sink.pause();
                        shared_bg
                            .state
                            .store(PlaybackState::Paused.to_u8(), Ordering::Release);
                    } else {
                        sink.play();
                        shared_bg
                            .state
                            .store(PlaybackState::Playing.to_u8(), Ordering::Release);
                    }
                    shared_bg
                        .pos_ms
                        .store(start_pos.as_millis() as u64, Ordering::Release);
                    shared_bg.set_error(None);
                    sink_opt = Some(sink);
                }
                Ok(AudioCmd::Pause) => {
                    if let Some(sink) = &sink_opt {
                        sink.pause();
                        shared_bg
                            .state
                            .store(PlaybackState::Paused.to_u8(), Ordering::Release);
                    }
                }
                Ok(AudioCmd::Resume) => {
                    if let Some(sink) = &sink_opt {
                        sink.play();
                        shared_bg
                            .state
                            .store(PlaybackState::Playing.to_u8(), Ordering::Release);
                    }
                }
                Ok(AudioCmd::Stop) => {
                    if let Some(sink) = sink_opt.take() {
                        sink.stop();
                    }
                    tap.clear();
                    shared_bg.pos_ms.store(0, Ordering::Release);
                    shared_bg.finished.store(false, Ordering::Release);
                    shared_bg
                        .state
                        .store(PlaybackState::Stopped.to_u8(), Ordering::Release);
                }
                Ok(AudioCmd::Seek(pos)) => {
                    if let Some(sink) = &sink_opt {
                        if let Err(e) = sink.try_seek(pos) {
                            shared_bg.set_error(Some(format!("Seek failed: {e}")));
                        } else {
                            shared_bg
                                .pos_ms
                                .store(pos.as_millis() as u64, Ordering::Release);
                        }
                    }
                }
                Ok(AudioCmd::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if let Some(sink) = sink_opt.take() {
                        sink.stop();
                    }
                    drop(handle_opt.take());
                    drop(stream_opt.take());
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }

            // Periodic playback position & end-of-track check (runs off UI thread)
            if let Some(sink) = &sink_opt {
                let st = PlaybackState::from_u8(shared_bg.state.load(Ordering::Acquire));
                if st == PlaybackState::Playing {
                    if sink.empty() {
                        shared_bg.finished.store(true, Ordering::Release);
                        shared_bg
                            .state
                            .store(PlaybackState::Stopped.to_u8(), Ordering::Release);
                    } else {
                        shared_bg
                            .pos_ms
                            .store(sink.get_pos().as_millis() as u64, Ordering::Relaxed);
                    }
                }
            }
        }
    });

    (tx, shared)
}

/// Non-blocking, disconnect-resilient audio engine facade owned by the GUI thread.
pub struct AudioEngine {
    tx: Sender<AudioCmd>,
    shared: Arc<WorkerShared>,
    pub dsp: Arc<SharedDspParams>,
    pub tap: Arc<AudioTap>,
    selected_device: Option<String>,
    current_path: Option<PathBuf>,
    last_heartbeat: u64,
    last_heartbeat_at: Instant,
    play_started_at: Instant,
    recovery_attempted: bool,
    pub last_error: Option<String>,
}

impl AudioEngine {
    pub fn new(dsp: Arc<SharedDspParams>, device_name: Option<String>) -> Self {
        let tap = AudioTap::new();
        let (tx, shared) = spawn_audio_worker(
            Arc::clone(&dsp),
            Arc::clone(&tap),
            device_name.clone(),
        );
        let now = Instant::now();
        Self {
            tx,
            shared,
            dsp,
            tap,
            selected_device: device_name,
            current_path: None,
            last_heartbeat: 0,
            last_heartbeat_at: now,
            play_started_at: now,
            recovery_attempted: false,
            last_error: None,
        }
    }

    fn respawn_worker(&mut self, device_name: Option<String>) {
        // Signal old worker to shut down asynchronously and immediately detach it —
        // even if WASAPI blocks tearing down a disconnected device, the UI never freezes!
        let _ = self.tx.send(AudioCmd::Shutdown);
        self.tap.clear();
        let (tx, shared) = spawn_audio_worker(
            Arc::clone(&self.dsp),
            Arc::clone(&self.tap),
            device_name.clone(),
        );
        self.tx = tx;
        self.shared = shared;
        self.selected_device = device_name;
        self.last_heartbeat = 0;
        self.last_heartbeat_at = Instant::now();
        self.play_started_at = Instant::now();
    }

    pub fn set_output_device(&mut self, device_name: Option<String>) -> Result<(), String> {
        self.recovery_attempted = false;
        self.respawn_worker(device_name);
        self.last_error = None;
        Ok(())
    }

    pub fn state(&self) -> PlaybackState {
        PlaybackState::from_u8(self.shared.state.load(Ordering::Acquire))
    }

    pub fn play_file(&mut self, path: &Path) -> Result<(), String> {
        self.play_file_at(path, Duration::ZERO, false)
    }

    pub fn play_file_at(
        &mut self,
        path: &Path,
        start_pos: Duration,
        start_paused: bool,
    ) -> Result<(), String> {
        self.current_path = Some(path.to_path_buf());
        self.recovery_attempted = false;
        self.last_heartbeat = self.shared.heartbeat.load(Ordering::Relaxed);
        self.last_heartbeat_at = Instant::now();
        self.play_started_at = Instant::now();
        self.shared.finished.store(false, Ordering::Release);
        self.shared.pos_ms.store(start_pos.as_millis() as u64, Ordering::Release);
        self.shared.state.store(
            if start_paused {
                PlaybackState::Paused.to_u8()
            } else {
                PlaybackState::Playing.to_u8()
            },
            Ordering::Release,
        );

        let cmd = AudioCmd::Play {
            path: path.to_path_buf(),
            start_pos,
            start_paused,
        };
        if self.tx.send(cmd).is_err() {
            // Worker died unexpectedly — respawn transparently
            let dev = self.selected_device.clone();
            self.respawn_worker(dev);
            let _ = self.tx.send(AudioCmd::Play {
                path: path.to_path_buf(),
                start_pos,
                start_paused,
            });
        }
        self.last_error = None;
        Ok(())
    }

    pub fn pause(&mut self) {
        if self.state() == PlaybackState::Playing {
            self.shared
                .state
                .store(PlaybackState::Paused.to_u8(), Ordering::Release);
            let _ = self.tx.send(AudioCmd::Pause);
        }
    }

    pub fn resume(&mut self) {
        if self.state() == PlaybackState::Paused {
            self.last_heartbeat = self.shared.heartbeat.load(Ordering::Relaxed);
            self.last_heartbeat_at = Instant::now();
            self.play_started_at = Instant::now();
            self.shared
                .state
                .store(PlaybackState::Playing.to_u8(), Ordering::Release);
            let _ = self.tx.send(AudioCmd::Resume);
        }
    }

    pub fn stop(&mut self) {
        self.shared
            .state
            .store(PlaybackState::Stopped.to_u8(), Ordering::Release);
        self.shared.finished.store(false, Ordering::Release);
        self.shared.pos_ms.store(0, Ordering::Release);
        self.tap.clear();
        let _ = self.tx.send(AudioCmd::Stop);
    }

    pub fn seek(&mut self, pos: Duration) -> Result<(), String> {
        self.shared
            .pos_ms
            .store(pos.as_millis() as u64, Ordering::Release);
        self.last_heartbeat_at = Instant::now();
        let _ = self.tx.send(AudioCmd::Seek(pos));
        Ok(())
    }

    pub fn position(&self) -> Duration {
        Duration::from_millis(self.shared.pos_ms.load(Ordering::Relaxed))
    }

    /// Returns true if a playing track has reached its natural end.
    pub fn is_finished(&self) -> bool {
        self.shared.finished.swap(false, Ordering::AcqRel)
    }

    /// Polls worker health every frame. Detects audio device disconnects (e.g. unplugged
    /// USB DAC / Bluetooth headset / HDMI sleep) via the sample heartbeat watchdog and
    /// automatically switches to System Default & resumes playback without freezing the UI!
    pub fn poll_health(&mut self) -> Option<String> {
        if let Ok(mut guard) = self.shared.last_error.try_lock() {
            if let Some(err) = guard.take() {
                self.last_error = Some(err);
            }
        }

        if self.state() != PlaybackState::Playing {
            return None;
        }

        let hb = self.shared.heartbeat.load(Ordering::Relaxed);
        if hb != self.last_heartbeat {
            self.last_heartbeat = hb;
            self.last_heartbeat_at = Instant::now();
            self.recovery_attempted = false;
            return None;
        }

        // If playing for >1.4s with zero audio samples pulled, the output device died/disconnected!
        let stalled_ms = self.last_heartbeat_at.elapsed().as_millis();
        let since_start_ms = self.play_started_at.elapsed().as_millis();
        if stalled_ms > 1400 && since_start_ms > 1400 {
            let resume_pos = self.position();
            if !self.recovery_attempted {
                self.recovery_attempted = true;
                self.respawn_worker(None); // Fall back cleanly to current OS System Default
                if let Some(path) = self.current_path.clone() {
                    let _ = self.tx.send(AudioCmd::Play {
                        path,
                        start_pos: resume_pos,
                        start_paused: false,
                    });
                    self.shared
                        .state
                        .store(PlaybackState::Playing.to_u8(), Ordering::Release);
                    self.shared
                        .pos_ms
                        .store(resume_pos.as_millis() as u64, Ordering::Release);
                    self.last_heartbeat_at = Instant::now();
                    self.play_started_at = Instant::now();
                }
                return Some("Audio device disconnected — switched to System Default".to_string());
            } else {
                // Recovery also stalled (no audio output device available at all): stop gracefully!
                self.respawn_worker(None);
                self.shared
                    .state
                    .store(PlaybackState::Stopped.to_u8(), Ordering::Release);
                let msg = "Audio device disconnected — playback stopped".to_string();
                self.last_error = Some(msg.clone());
                return Some(msg);
            }
        }

        None
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        // Non-blocking shutdown so closing NanoAmp never hangs on a dead audio device
        let _ = self.tx.send(AudioCmd::Shutdown);
    }
}
