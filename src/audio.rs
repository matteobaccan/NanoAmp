// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use crate::dsp::{AudioTap, GraphicEqBank, SharedDspParams};
use crate::radio::{
    LiveRadioFeed, LiveStreamInfo, RadioRecordSettings, RadioRecordStatus, RadioRecorder,
    RadioStation,
};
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

const FADE_CMD_OUT: u8 = 0;
const FADE_CMD_IN: u8 = 1;
const FADE_CMD_RESET_IN: u8 = 2;

/// Wraps any rodio audio `Source` to apply our live 10-band Graphic EQ,
/// ReplayGain, clickless 25 ms soft fade, fractional playback speed (`0.5x..=2.0x`),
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
    fade_cmd: Arc<AtomicU8>,
    source_frames_pos: Arc<AtomicU64>,
    is_live_stream: bool,
    eq: GraphicEqBank,
    channels: usize,
    sample_rate: u32,
    channel_idx: usize,
    mono_accum: f32,
    tap_batch: [f32; 64],
    tap_count: usize,
    // Soft fade (~25 ms linear envelope)
    fade_gain: f32,
    fade_step: f32,
    // Fractional linear-interpolation resampler for playback speed != 1.0x
    prev_frame: [f32; 8],
    curr_frame: [f32; 8],
    out_frame: [f32; 8],
    resample_phase: f64,
    has_frames: bool,
    frames_consumed_local: u64,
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
        fade_cmd: Arc<AtomicU8>,
        source_frames_pos: Arc<AtomicU64>,
        is_live_stream: bool,
    ) -> Self {
        let channels = (inner.channels().max(1) as usize).min(8);
        let sample_rate = inner.sample_rate().max(8000);
        let mut eq = GraphicEqBank::new(sample_rate);
        eq.sync_from(&params);
        let fade_frames = (sample_rate as f32 * 0.025).max(1.0);
        Self {
            inner,
            params,
            tap,
            heartbeat,
            fade_cmd,
            source_frames_pos,
            is_live_stream,
            eq,
            channels,
            sample_rate,
            channel_idx: 0,
            mono_accum: 0.0,
            tap_batch: [0.0; 64],
            tap_count: 0,
            fade_gain: 0.0,
            fade_step: 1.0 / fade_frames,
            prev_frame: [0.0; 8],
            curr_frame: [0.0; 8],
            out_frame: [0.0; 8],
            resample_phase: 0.0,
            has_frames: false,
            frames_consumed_local: 0,
        }
    }

    #[inline]
    fn read_inner_frame(&mut self, dst: &mut [f32; 8]) -> bool {
        for slot in dst.iter_mut().take(self.channels) {
            let Some(raw) = self.inner.next() else {
                return false;
            };
            *slot = raw as f32 / 32768.0;
        }
        self.frames_consumed_local += 1;
        true
    }

    /// Produces the next output frame into `self.out_frame` at `self.sample_rate`,
    /// applying fractional speed resampling for local files when `speed != 1.0`.
    #[inline]
    fn produce_next_frame(&mut self) -> bool {
        let speed = if self.is_live_stream {
            1.0
        } else {
            self.params.speed()
        };

        if (speed - 1.0).abs() < 0.001 && !self.has_frames {
            let mut tmp = [0.0f32; 8];
            if !self.read_inner_frame(&mut tmp) {
                return false;
            }
            self.out_frame = tmp;
            return true;
        }

        if !self.has_frames {
            let mut first = [0.0f32; 8];
            if !self.read_inner_frame(&mut first) {
                return false;
            }
            let mut second = first;
            let _ = self.read_inner_frame(&mut second);
            self.prev_frame = first;
            self.curr_frame = second;
            self.resample_phase = 0.0;
            self.has_frames = true;
            self.out_frame = first;
            return true;
        }

        self.resample_phase += f64::from(speed);
        while self.resample_phase >= 1.0 {
            self.prev_frame = self.curr_frame;
            let mut next_f = [0.0f32; 8];
            if !self.read_inner_frame(&mut next_f) {
                return false;
            }
            self.curr_frame = next_f;
            self.resample_phase -= 1.0;
        }

        let frac = self.resample_phase as f32;
        for c in 0..self.channels {
            self.out_frame[c] =
                self.prev_frame[c] + (self.curr_frame[c] - self.prev_frame[c]) * frac;
        }
        true
    }
}

impl<S> Iterator for WinampDspSource<S>
where
    S: Source<Item = i16>,
{
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let ch = self.channel_idx;
        if ch == 0 {
            if !self.produce_next_frame() {
                return None;
            }
            self.eq.sync_from(&self.params);

            // Advance clickless ~25 ms soft fade envelope once per audio frame
            let cmd = self.fade_cmd.load(Ordering::Relaxed);
            if cmd == FADE_CMD_RESET_IN {
                self.fade_gain = 0.0;
                self.fade_cmd.store(FADE_CMD_IN, Ordering::Relaxed);
            }
            if cmd == FADE_CMD_OUT {
                self.fade_gain = (self.fade_gain - self.fade_step).max(0.0);
            } else if self.fade_gain < 1.0 {
                self.fade_gain = (self.fade_gain + self.fade_step).min(1.0);
            }
        }

        let normalized = self.out_frame[ch];
        let rg = if self.is_live_stream {
            1.0
        } else {
            self.params.effective_replay_gain_linear()
        };
        let gained = normalized * rg;
        let eq_out = self.eq.process_sample(gained, ch);
        let limited = if !self.params.eq_enabled() && eq_out.abs() > 0.92 {
            eq_out.tanh()
        } else {
            eq_out
        };

        self.mono_accum += limited;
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
                self.source_frames_pos
                    .store(self.frames_consumed_local, Ordering::Relaxed);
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

        Some((limited * vol * pan_gain * self.fade_gain).clamp(-1.0, 1.0))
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
        self.channels as u16
    }

    fn sample_rate(&self) -> u32 {
        self.sample_rate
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
            self.fade_gain = 0.0;
            self.has_frames = false;
            self.resample_phase = 0.0;
            let frame_pos = (pos.as_secs_f64() * f64::from(self.sample_rate)).round() as u64;
            self.frames_consumed_local = frame_pos;
            self.source_frames_pos.store(frame_pos, Ordering::Relaxed);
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
    AttachFeed {
        feed: Arc<LiveRadioFeed>,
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
    buffering: AtomicBool,
    is_stream: AtomicBool,
    heartbeat: Arc<AtomicU64>,
    last_error: Mutex<Option<String>>,
}

impl WorkerShared {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: AtomicU8::new(PlaybackState::Stopped.to_u8()),
            pos_ms: AtomicU64::new(0),
            finished: AtomicBool::new(false),
            buffering: AtomicBool::new(false),
            is_stream: AtomicBool::new(false),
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
        let mut current_consumer_stop: Option<Arc<AtomicBool>> = None;
        let mut current_fade_cmd: Option<Arc<AtomicU8>> = None;
        let mut current_frames_pos: Option<Arc<AtomicU64>> = None;
        let mut current_sample_rate: u32 = 44100;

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

                    // Stop any previous sink or consumer cleanly
                    if let Some(flag) = current_consumer_stop.take() {
                        flag.store(true, Ordering::Release);
                    }
                    if let Some(old) = sink_opt.take() {
                        old.stop();
                    }
                    tap.clear();
                    shared_bg.finished.store(false, Ordering::Release);
                    shared_bg.buffering.store(false, Ordering::Release);
                    shared_bg.is_stream.store(false, Ordering::Release);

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

                    let sr = decoder.sample_rate().max(8000);
                    let fade_cmd = Arc::new(AtomicU8::new(FADE_CMD_RESET_IN));
                    let start_frames =
                        (start_pos.as_secs_f64() * f64::from(sr)).round() as u64;
                    let frames_pos = Arc::new(AtomicU64::new(start_frames));
                    let source = WinampDspSource::new(
                        decoder,
                        Arc::clone(&dsp),
                        Arc::clone(&tap),
                        Arc::clone(&shared_bg.heartbeat),
                        Arc::clone(&fade_cmd),
                        Arc::clone(&frames_pos),
                        false,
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
                    current_fade_cmd = Some(fade_cmd);
                    current_frames_pos = Some(frames_pos);
                    current_sample_rate = sr;
                    sink_opt = Some(sink);
                }
                Ok(AudioCmd::AttachFeed { feed, start_paused }) => {
                    if feed.is_stopped() {
                        continue;
                    }
                    if let Some(flag) = current_consumer_stop.take() {
                        flag.store(true, Ordering::Release);
                    }
                    if let Some(old) = sink_opt.take() {
                        old.stop();
                    }
                    tap.clear();
                    shared_bg.finished.store(false, Ordering::Release);
                    shared_bg.is_stream.store(true, Ordering::Release);
                    shared_bg.buffering.store(true, Ordering::Release);

                    let consumer_stop = Arc::new(AtomicBool::new(false));
                    current_consumer_stop = Some(Arc::clone(&consumer_stop));

                    if handle_opt.is_none() {
                        match open_output_stream(device_name.as_deref()) {
                            Ok((stream, handle)) => {
                                stream_opt = Some(stream);
                                handle_opt = Some(handle);
                            }
                            Err(e) => {
                                shared_bg.set_error(Some(e));
                                shared_bg.buffering.store(false, Ordering::Release);
                                shared_bg
                                    .state
                                    .store(PlaybackState::Stopped.to_u8(), Ordering::Release);
                                continue;
                            }
                        }
                    }

                    let stream_src = match feed.attach_output(Arc::clone(&consumer_stop)) {
                        Ok(s) => s,
                        Err(e) => {
                            if !feed.is_stopped() && !consumer_stop.load(Ordering::Acquire) {
                                shared_bg.set_error(Some(e));
                                shared_bg.buffering.store(false, Ordering::Release);
                                shared_bg
                                    .state
                                    .store(PlaybackState::Stopped.to_u8(), Ordering::Release);
                            }
                            continue;
                        }
                    };

                    if feed.is_stopped() || consumer_stop.load(Ordering::Acquire) {
                        continue;
                    }

                    let Some(handle) = handle_opt.as_ref() else {
                        shared_bg.buffering.store(false, Ordering::Release);
                        continue;
                    };
                    let sink = match Sink::try_new(handle) {
                        Ok(s) => s,
                        Err(e) => {
                            shared_bg.set_error(Some(format!("Audio sink error: {e}")));
                            shared_bg.buffering.store(false, Ordering::Release);
                            shared_bg
                                .state
                                .store(PlaybackState::Stopped.to_u8(), Ordering::Release);
                            continue;
                        }
                    };

                    let sr = stream_src.sample_rate().max(8000);
                    let fade_cmd = Arc::new(AtomicU8::new(FADE_CMD_RESET_IN));
                    let frames_pos = Arc::new(AtomicU64::new(0));
                    let source = WinampDspSource::new(
                        stream_src,
                        Arc::clone(&dsp),
                        Arc::clone(&tap),
                        Arc::clone(&shared_bg.heartbeat),
                        Arc::clone(&fade_cmd),
                        Arc::clone(&frames_pos),
                        true,
                    );
                    sink.append(source);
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
                    shared_bg.buffering.store(false, Ordering::Release);
                    shared_bg.set_error(None);
                    current_fade_cmd = Some(fade_cmd);
                    current_frames_pos = Some(frames_pos);
                    current_sample_rate = sr;
                    sink_opt = Some(sink);
                }
                Ok(AudioCmd::Pause) => {
                    if let Some(sink) = &sink_opt {
                        if let Some(fc) = &current_fade_cmd {
                            fc.store(FADE_CMD_OUT, Ordering::Relaxed);
                            std::thread::sleep(Duration::from_millis(28));
                        }
                        sink.pause();
                        shared_bg
                            .state
                            .store(PlaybackState::Paused.to_u8(), Ordering::Release);
                    }
                }
                Ok(AudioCmd::Resume) => {
                    if let Some(sink) = &sink_opt {
                        if let Some(fc) = &current_fade_cmd {
                            fc.store(FADE_CMD_RESET_IN, Ordering::Relaxed);
                        }
                        sink.play();
                        shared_bg
                            .state
                            .store(PlaybackState::Playing.to_u8(), Ordering::Release);
                    }
                }
                Ok(AudioCmd::Stop) => {
                    if let Some(flag) = current_consumer_stop.take() {
                        flag.store(true, Ordering::Release);
                    }
                    if let Some(fc) = current_fade_cmd.take() {
                        fc.store(FADE_CMD_OUT, Ordering::Relaxed);
                        std::thread::sleep(Duration::from_millis(26));
                    }
                    current_frames_pos = None;
                    if let Some(sink) = sink_opt.take() {
                        sink.stop();
                    }
                    tap.clear();
                    shared_bg.pos_ms.store(0, Ordering::Release);
                    shared_bg.finished.store(false, Ordering::Release);
                    shared_bg.buffering.store(false, Ordering::Release);
                    shared_bg
                        .state
                        .store(PlaybackState::Stopped.to_u8(), Ordering::Release);
                }
                Ok(AudioCmd::Seek(pos)) => {
                    if let Some(sink) = &sink_opt {
                        if let Err(e) = sink.try_seek(pos) {
                            shared_bg.set_error(Some(format!("Seek failed: {e}")));
                        } else {
                            let ms = pos.as_millis() as u64;
                            shared_bg.pos_ms.store(ms, Ordering::Release);
                            if let Some(fp) = &current_frames_pos {
                                let frame_pos = (pos.as_secs_f64()
                                    * f64::from(current_sample_rate.max(8000)))
                                .round() as u64;
                                fp.store(frame_pos, Ordering::Relaxed);
                            }
                        }
                    }
                }
                Ok(AudioCmd::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if let Some(flag) = current_consumer_stop.take() {
                        flag.store(true, Ordering::Release);
                    }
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
                        sink_opt = None;
                        if shared_bg.is_stream.load(Ordering::Acquire) {
                            shared_bg.set_error(Some("Radio stream ended".to_string()));
                        } else {
                            shared_bg.finished.store(true, Ordering::Release);
                        }
                        shared_bg.buffering.store(false, Ordering::Release);
                        shared_bg
                            .state
                            .store(PlaybackState::Stopped.to_u8(), Ordering::Release);
                    } else if let Some(fp) = &current_frames_pos {
                        let frames = fp.load(Ordering::Relaxed);
                        let ms = (frames * 1000) / u64::from(current_sample_rate.max(8000));
                        shared_bg.pos_ms.store(ms, Ordering::Relaxed);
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
    current_stream_station: Option<RadioStation>,
    active_radio_feed: Option<Arc<LiveRadioFeed>>,
    live_info: Option<Arc<Mutex<LiveStreamInfo>>>,
    recorder: Arc<Mutex<RadioRecorder>>,
    was_buffering: bool,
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
            current_stream_station: None,
            active_radio_feed: None,
            live_info: None,
            recorder: Arc::new(Mutex::new(RadioRecorder::new())),
            was_buffering: false,
            last_heartbeat: 0,
            last_heartbeat_at: now,
            play_started_at: now,
            recovery_attempted: false,
            last_error: None,
        }
    }

    fn cancel_active_stream(&mut self) {
        if let Some(feed) = self.active_radio_feed.take() {
            feed.stop();
        }
    }

    fn respawn_worker(&mut self, device_name: Option<String>) {
        // Signal old output worker to shut down asynchronously and immediately detach it —
        // even if WASAPI blocks tearing down a disconnected device, the UI never freezes!
        // Note: `active_radio_feed` (HTTP stream + RadioRecorder) is intentionally NOT touched
        // here so output device switches never interrupt or split an active recording.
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
        self.was_buffering = false;
        self.last_heartbeat = 0;
        self.last_heartbeat_at = Instant::now();
        self.play_started_at = Instant::now();
    }

    fn attach_active_feed(&mut self, feed: Arc<LiveRadioFeed>, start_paused: bool) {
        self.was_buffering = true;
        self.last_heartbeat = self.shared.heartbeat.load(Ordering::Relaxed);
        self.last_heartbeat_at = Instant::now();
        self.play_started_at = Instant::now();
        let cmd = AudioCmd::AttachFeed {
            feed: Arc::clone(&feed),
            start_paused,
        };
        if self.tx.send(cmd).is_err() {
            let dev = self.selected_device.clone();
            self.respawn_worker(dev);
            let _ = self.tx.send(AudioCmd::AttachFeed { feed, start_paused });
        }
        self.shared.is_stream.store(true, Ordering::Release);
        self.shared.buffering.store(true, Ordering::Release);
        self.shared.finished.store(false, Ordering::Release);
        self.shared.state.store(
            if start_paused {
                PlaybackState::Paused.to_u8()
            } else {
                PlaybackState::Playing.to_u8()
            },
            Ordering::Release,
        );
    }

    pub fn set_output_device(&mut self, device_name: Option<String>) -> Result<(), String> {
        let was_stream = self.is_live_stream();
        let prev_state = self.state();
        self.recovery_attempted = false;
        self.respawn_worker(device_name);
        if was_stream && prev_state != PlaybackState::Stopped {
            if let Some(feed) = self.active_radio_feed.clone() {
                if !feed.is_stopped() {
                    self.attach_active_feed(feed, prev_state == PlaybackState::Paused);
                }
            }
        }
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
        self.cancel_active_stream();
        self.stop_recording();
        self.current_stream_station = None;
        self.live_info = None;
        self.was_buffering = false;
        self.current_path = Some(path.to_path_buf());
        self.recovery_attempted = false;
        self.last_heartbeat = self.shared.heartbeat.load(Ordering::Relaxed);
        self.last_heartbeat_at = Instant::now();
        self.play_started_at = Instant::now();
        let cmd = AudioCmd::Play {
            path: path.to_path_buf(),
            start_pos,
            start_paused,
        };
        if self.tx.send(cmd).is_err() {
            let dev = self.selected_device.clone();
            self.respawn_worker(dev);
            let _ = self.tx.send(AudioCmd::Play {
                path: path.to_path_buf(),
                start_pos,
                start_paused,
            });
        }
        // Set optimistic UI state AFTER enqueuing Play so the worker cannot observe
        // Playing against an old empty sink before receiving the Play command.
        self.shared.is_stream.store(false, Ordering::Release);
        self.shared.buffering.store(false, Ordering::Release);
        self.shared.finished.store(false, Ordering::Release);
        self.shared
            .pos_ms
            .store(start_pos.as_millis() as u64, Ordering::Release);
        self.shared.state.store(
            if start_paused {
                PlaybackState::Paused.to_u8()
            } else {
                PlaybackState::Playing.to_u8()
            },
            Ordering::Release,
        );
        self.last_error = None;
        Ok(())
    }

    pub fn play_stream(&mut self, station: &RadioStation) -> Result<(), String> {
        self.cancel_active_stream();
        self.current_path = None;
        self.current_stream_station = Some(station.clone());
        self.recovery_attempted = false;

        let info = Arc::new(Mutex::new(LiveStreamInfo {
            station_name: station.name.clone(),
            now_playing: None,
            genre: Some(station.genre.clone()),
            bitrate_kbps: 0,
            sample_rate_hz: 0,
            channels: 2,
            codec_badge: "LIVE".to_string(),
            homepage: station.homepage.clone(),
            buffering: true,
        }));
        let feed = LiveRadioFeed::spawn(
            station.url.clone(),
            Arc::clone(&info),
            Arc::clone(&self.recorder),
        );
        self.live_info = Some(info);
        self.active_radio_feed = Some(Arc::clone(&feed));
        self.shared.pos_ms.store(0, Ordering::Release);
        self.attach_active_feed(feed, false);
        self.last_error = None;
        Ok(())
    }

    pub fn is_live_stream(&self) -> bool {
        self.shared.is_stream.load(Ordering::Acquire)
    }

    pub fn is_buffering(&self) -> bool {
        self.shared.buffering.load(Ordering::Acquire)
    }

    pub fn live_info(&self) -> Option<LiveStreamInfo> {
        self.live_info
            .as_ref()
            .and_then(|arc| arc.lock().ok().map(|g| g.clone()))
    }

    pub fn start_recording(&self, settings: RadioRecordSettings) {
        if let Ok(mut rec) = self.recorder.lock() {
            rec.start(settings);
        }
    }

    pub fn update_recording_settings(&self, settings: RadioRecordSettings) {
        if let Ok(mut rec) = self.recorder.lock() {
            rec.update_settings(settings);
        }
    }

    pub fn stop_recording(&self) {
        if let Ok(mut rec) = self.recorder.lock() {
            rec.stop();
        }
    }

    pub fn is_recording(&self) -> bool {
        self.recorder
            .lock()
            .map(|r| r.is_enabled())
            .unwrap_or(false)
    }

    pub fn recording_status(&self) -> RadioRecordStatus {
        self.recorder
            .lock()
            .map(|r| r.status())
            .unwrap_or_default()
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
        self.cancel_active_stream();
        self.stop_recording();
        self.shared
            .state
            .store(PlaybackState::Stopped.to_u8(), Ordering::Release);
        self.shared.finished.store(false, Ordering::Release);
        self.shared.buffering.store(false, Ordering::Release);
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

        // Never trip the hardware-disconnect watchdog while an Internet radio stream is connecting/buffering!
        if self.shared.buffering.load(Ordering::Acquire) {
            self.was_buffering = true;
            self.last_heartbeat_at = Instant::now();
            self.play_started_at = Instant::now();
            return None;
        }
        if self.was_buffering {
            self.was_buffering = false;
            self.last_heartbeat = self.shared.heartbeat.load(Ordering::Relaxed);
            self.last_heartbeat_at = Instant::now();
            self.play_started_at = Instant::now();
            return None;
        }

        let hb = self.shared.heartbeat.load(Ordering::Relaxed);
        if hb != self.last_heartbeat {
            self.last_heartbeat = hb;
            self.last_heartbeat_at = Instant::now();
            self.recovery_attempted = false;
            return None;
        }

        // If playing for >1.4s with zero audio samples pulled (or >4s for a live radio stream),
        // the output device died/disconnected!
        let stall_limit = if self.is_live_stream() { 4000 } else { 1400 };
        let stalled_ms = self.last_heartbeat_at.elapsed().as_millis();
        let since_start_ms = self.play_started_at.elapsed().as_millis();
        if stalled_ms > stall_limit && since_start_ms > stall_limit {
            let resume_pos = self.position();
            if !self.recovery_attempted {
                self.recovery_attempted = true;
                if let Some(feed) = self.active_radio_feed.clone() {
                    if !feed.is_stopped() {
                        // Re-attach the SAME live radio feed on System Default without touching REC!
                        self.respawn_worker(None);
                        self.attach_active_feed(feed, false);
                        self.recovery_attempted = true;
                    } else if let Some(station) = self.current_stream_station.clone() {
                        self.respawn_worker(None);
                        let _ = self.play_stream(&station);
                        self.recovery_attempted = true;
                    }
                } else if let Some(station) = self.current_stream_station.clone() {
                    self.respawn_worker(None);
                    let _ = self.play_stream(&station);
                    self.recovery_attempted = true;
                } else {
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
        self.cancel_active_stream();
        self.stop_recording();
        let _ = self.tx.send(AudioCmd::Shutdown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ConstSource {
        remaining: usize,
        sample_rate: u32,
        channels: u16,
        val: i16,
    }

    impl Iterator for ConstSource {
        type Item = i16;
        fn next(&mut self) -> Option<Self::Item> {
            if self.remaining == 0 {
                return None;
            }
            self.remaining -= 1;
            Some(self.val)
        }
    }

    impl Source for ConstSource {
        fn current_frame_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> u16 {
            self.channels
        }
        fn sample_rate(&self) -> u32 {
            self.sample_rate
        }
        fn total_duration(&self) -> Option<Duration> {
            None
        }
    }

    #[test]
    fn dsp_source_applies_soft_fade_replaygain_and_speed() {
        let params = SharedDspParams::new(1.0, 0.0, false, 0.0, [0.0; 10]);
        params.set_replay_gain_enabled(true);
        params.set_replay_gain_db(-6.0206); // ~0.5x linear gain
        let tap = AudioTap::new();
        let hb = Arc::new(AtomicU64::new(0));
        let fade_cmd = Arc::new(AtomicU8::new(FADE_CMD_RESET_IN));
        let frames_pos = Arc::new(AtomicU64::new(0));

        // 4000 mono frames at 40 kHz = 100 ms; 25 ms fade-in = 1000 frames
        let src = ConstSource {
            remaining: 4000,
            sample_rate: 40_000,
            channels: 1,
            val: 16384, // 0.5 normalized
        };
        let mut dsp_src = WinampDspSource::new(
            src,
            Arc::clone(&params),
            Arc::clone(&tap),
            Arc::clone(&hb),
            Arc::clone(&fade_cmd),
            Arc::clone(&frames_pos),
            false,
        );
        let out: Vec<f32> = (&mut dsp_src).collect();
        assert_eq!(out.len(), 4000);
        // First sample must be near zero (clickless fade-in)
        assert!(out[0] < 0.01, "Expected soft fade-in start, got {}", out[0]);
        // After 25 ms (frame 1500), should stabilize at 0.5 * 0.5 = 0.25
        assert!(
            (out[1500] - 0.25).abs() < 0.01,
            "Expected ReplayGain -6dB steady output ~0.25, got {}",
            out[1500]
        );

        // Speed 2.0x should produce ~half as many output frames (~2000)
        params.set_speed(2.0);
        let src2 = ConstSource {
            remaining: 4000,
            sample_rate: 40_000,
            channels: 1,
            val: 8192,
        };
        let dsp_fast = WinampDspSource::new(
            src2,
            Arc::clone(&params),
            tap,
            hb,
            fade_cmd,
            frames_pos,
            false,
        );
        let fast_count = dsp_fast.count();
        assert!(
            (1995..=2005).contains(&fast_count),
            "Expected ~2000 output frames at 2.0x speed, got {fast_count}"
        );
    }
}
