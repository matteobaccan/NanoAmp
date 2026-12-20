// NanoAmp - Lightweight Winamp-Style Cross-Platform Audio Player
// Repository: https://github.com/matteobaccan/NanoAmp
// Author: by Matteo Baccan
// License: MIT (see LICENSE file for details)

use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub const EQ_BAND_COUNT: usize = 10;
pub const EQ_FREQS: [f32; EQ_BAND_COUNT] = [
    60.0, 170.0, 310.0, 600.0, 1000.0, 3000.0, 6000.0, 12000.0, 14000.0, 16000.0,
];
pub const EQ_LABELS: [&str; EQ_BAND_COUNT] = [
    "60", "170", "310", "600", "1K", "3K", "6K", "12K", "14K", "16K",
];

pub struct EqPreset {
    pub name: &'static str,
    pub preamp_db: f32,
    pub bands_db: [f32; EQ_BAND_COUNT],
}

pub const EQ_PRESETS: &[EqPreset] = &[
    EqPreset {
        name: "Flat",
        preamp_db: 0.0,
        bands_db: [0.0; 10],
    },
    EqPreset {
        name: "Rock",
        preamp_db: -1.0,
        bands_db: [4.5, 3.0, -3.0, -4.5, -2.0, 2.5, 5.0, 6.0, 6.0, 6.0],
    },
    EqPreset {
        name: "Pop",
        preamp_db: -0.5,
        bands_db: [-1.0, 2.5, 4.0, 4.5, 3.0, -0.5, -1.5, -1.5, -1.0, -1.0],
    },
    EqPreset {
        name: "Dance",
        preamp_db: -1.5,
        bands_db: [5.5, 4.0, 1.5, 0.0, 0.0, -3.0, -4.0, -4.0, 0.0, 0.0],
    },
    EqPreset {
        name: "Synthwave",
        preamp_db: -1.0,
        bands_db: [5.0, 3.5, 1.0, -1.5, 0.5, 2.5, 4.5, 5.5, 4.5, 3.0],
    },
    EqPreset {
        name: "Bass Boost",
        preamp_db: -2.0,
        bands_db: [7.5, 6.0, 4.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    EqPreset {
        name: "Club",
        preamp_db: -1.0,
        bands_db: [0.0, 0.0, 2.5, 3.5, 3.5, 3.5, 2.0, 0.0, 0.0, 0.0],
    },
    EqPreset {
        name: "Vocal",
        preamp_db: -0.5,
        bands_db: [-2.5, -2.0, -1.0, 1.5, 4.5, 5.0, 3.5, 1.0, -1.0, -2.0],
    },
    EqPreset {
        name: "Classical",
        preamp_db: 0.0,
        bands_db: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -4.0, -4.0, -4.0, -5.5],
    },
    EqPreset {
        name: "Full Treble",
        preamp_db: -1.5,
        bands_db: [-5.5, -5.5, -5.5, -2.5, 1.5, 6.0, 8.5, 8.5, 8.5, 9.0],
    },
];

/// Lock-free atomic DSP parameter bridge between UI and Audio threads.
pub struct SharedDspParams {
    volume_bits: AtomicU32,
    balance_bits: AtomicU32,
    eq_enabled: AtomicBool,
    preamp_bits: AtomicU32,
    band_bits: [AtomicU32; EQ_BAND_COUNT],
    replay_gain_enabled: AtomicBool,
    replay_gain_db_bits: AtomicU32,
    speed_bits: AtomicU32,
    generation: AtomicU64,
}

impl SharedDspParams {
    pub fn new(
        volume: f32,
        balance: f32,
        eq_enabled: bool,
        preamp_db: f32,
        bands_db: [f32; 10],
    ) -> Arc<Self> {
        Arc::new(Self {
            volume_bits: AtomicU32::new(volume.clamp(0.0, 1.0).to_bits()),
            balance_bits: AtomicU32::new(balance.clamp(-1.0, 1.0).to_bits()),
            eq_enabled: AtomicBool::new(eq_enabled),
            preamp_bits: AtomicU32::new(preamp_db.clamp(-12.0, 12.0).to_bits()),
            band_bits: std::array::from_fn(|i| {
                AtomicU32::new(bands_db[i].clamp(-12.0, 12.0).to_bits())
            }),
            replay_gain_enabled: AtomicBool::new(false),
            replay_gain_db_bits: AtomicU32::new(0.0_f32.to_bits()),
            speed_bits: AtomicU32::new(1.0_f32.to_bits()),
            generation: AtomicU64::new(1),
        })
    }

    pub fn set_volume(&self, v: f32) {
        self.volume_bits
            .store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    pub fn set_balance(&self, b: f32) {
        self.balance_bits
            .store(b.clamp(-1.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn balance(&self) -> f32 {
        f32::from_bits(self.balance_bits.load(Ordering::Relaxed))
    }

    pub fn set_eq_enabled(&self, enabled: bool) {
        self.eq_enabled.store(enabled, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub fn eq_enabled(&self) -> bool {
        self.eq_enabled.load(Ordering::Relaxed)
    }

    pub fn set_preamp_db(&self, db: f32) {
        self.preamp_bits
            .store(db.clamp(-12.0, 12.0).to_bits(), Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub fn preamp_db(&self) -> f32 {
        f32::from_bits(self.preamp_bits.load(Ordering::Relaxed))
    }

    pub fn set_band_db(&self, band: usize, db: f32) {
        if band < EQ_BAND_COUNT {
            self.band_bits[band].store(db.clamp(-12.0, 12.0).to_bits(), Ordering::Relaxed);
            self.generation.fetch_add(1, Ordering::Release);
        }
    }

    pub fn set_all_bands(&self, preamp_db: f32, bands: [f32; EQ_BAND_COUNT]) {
        self.preamp_bits
            .store(preamp_db.clamp(-12.0, 12.0).to_bits(), Ordering::Relaxed);
        for (i, db) in bands.iter().enumerate() {
            self.band_bits[i].store(db.clamp(-12.0, 12.0).to_bits(), Ordering::Relaxed);
        }
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub fn band_db(&self, band: usize) -> f32 {
        f32::from_bits(self.band_bits[band].load(Ordering::Relaxed))
    }

    pub fn set_replay_gain_enabled(&self, enabled: bool) {
        self.replay_gain_enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn set_replay_gain_db(&self, db: f32) {
        self.replay_gain_db_bits
            .store(db.clamp(-24.0, 24.0).to_bits(), Ordering::Relaxed);
    }

    pub fn replay_gain_db(&self) -> f32 {
        f32::from_bits(self.replay_gain_db_bits.load(Ordering::Relaxed))
    }

    #[inline]
    pub fn effective_replay_gain_linear(&self) -> f32 {
        if !self.replay_gain_enabled.load(Ordering::Relaxed) {
            return 1.0;
        }
        let db = self.replay_gain_db();
        if db.abs() < 0.01 {
            1.0
        } else {
            10.0_f32.powf(db / 20.0)
        }
    }

    pub fn set_speed(&self, speed: f32) {
        self.speed_bits
            .store(speed.clamp(0.5, 2.0).to_bits(), Ordering::Relaxed);
    }

    #[inline]
    pub fn speed(&self) -> f32 {
        f32::from_bits(self.speed_bits.load(Ordering::Relaxed)).clamp(0.5, 2.0)
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
}

/// Direct Form II Transposed Biquad peaking EQ filter (RBJ Audio EQ Cookbook).
#[derive(Debug, Clone, Copy)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Default for Biquad {
    fn default() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }
}

impl Biquad {
    pub fn set_peaking(&mut self, sample_rate: f32, freq_hz: f32, q: f32, gain_db: f32) {
        // Clamp center frequency safely below Nyquist
        let nyquist = sample_rate * 0.48;
        let fc = freq_hz.clamp(20.0, nyquist.max(40.0));

        if gain_db.abs() < 0.05 {
            self.b0 = 1.0;
            self.b1 = 0.0;
            self.b2 = 0.0;
            self.a1 = 0.0;
            self.a2 = 0.0;
            return;
        }

        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * fc / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q);

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;

        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

/// 10-band stereo Graphic Equalizer bank.
pub struct GraphicEqBank {
    bands: [[Biquad; 2]; EQ_BAND_COUNT],
    preamp_linear: f32,
    enabled: bool,
    sample_rate: f32,
    last_gen: u64,
}

impl GraphicEqBank {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            bands: [[Biquad::default(); 2]; EQ_BAND_COUNT],
            preamp_linear: 1.0,
            enabled: false,
            sample_rate: sample_rate.max(8000) as f32,
            last_gen: 0,
        }
    }

    pub fn sync_from(&mut self, params: &SharedDspParams) {
        let gen = params.generation();
        if gen == self.last_gen {
            return;
        }
        self.last_gen = gen;
        self.enabled = params.eq_enabled();
        let preamp_db = params.preamp_db();
        self.preamp_linear = 10.0_f32.powf(preamp_db / 20.0);

        for (i, &freq) in EQ_FREQS.iter().enumerate() {
            let db = params.band_db(i);
            // Q ~ 1.41 gives classic musical 1-octave Winamp graphic EQ overlap
            self.bands[i][0].set_peaking(self.sample_rate, freq, 1.41, db);
            self.bands[i][1].set_peaking(self.sample_rate, freq, 1.41, db);
        }
    }

    #[inline]
    pub fn process_sample(&mut self, sample: f32, channel: usize) -> f32 {
        if !self.enabled {
            return sample;
        }
        let ch = channel.min(1);
        let mut s = sample * self.preamp_linear;
        for band in &mut self.bands {
            s = band[ch].process(s);
        }
        // Soft limiter to prevent harsh digital clipping at high EQ boost
        if s.abs() > 0.92 {
            s.tanh()
        } else {
            s
        }
    }

    pub fn reset(&mut self) {
        for pair in &mut self.bands {
            pair[0].reset();
            pair[1].reset();
        }
    }
}

/// Ring buffer tapped by the audio thread for the real-time FFT spectrum & oscilloscope.
pub const FFT_SIZE: usize = 1024;
pub const SPECTRUM_BARS: usize = 20;

pub struct AudioTap {
    ring: Mutex<TapInner>,
}

struct TapInner {
    samples: [f32; FFT_SIZE],
    write_pos: usize,
    sample_rate: u32,
}

impl AudioTap {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            ring: Mutex::new(TapInner {
                samples: [0.0; FFT_SIZE],
                write_pos: 0,
                sample_rate: 44100,
            }),
        })
    }

    pub fn push_batch(&self, batch: &[f32], sample_rate: u32) {
        if let Ok(mut guard) = self.ring.try_lock() {
            guard.sample_rate = sample_rate;
            for &s in batch {
                let idx = guard.write_pos;
                guard.samples[idx] = s;
                guard.write_pos = (idx + 1) % FFT_SIZE;
            }
        }
    }

    pub fn snapshot(&self, out: &mut [f32; FFT_SIZE]) -> u32 {
        if let Ok(guard) = self.ring.lock() {
            let pos = guard.write_pos;
            let tail = FFT_SIZE - pos;
            out[..tail].copy_from_slice(&guard.samples[pos..]);
            out[tail..].copy_from_slice(&guard.samples[..pos]);
            guard.sample_rate
        } else {
            44100
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.ring.lock() {
            guard.samples.fill(0.0);
            guard.write_pos = 0;
        }
    }
}

/// In-place forward radix-2 Cooley-Tukey FFT for power-of-two `FFT_SIZE`.
fn fft_radix2_inplace(
    re: &mut [f32; FFT_SIZE],
    im: &mut [f32; FFT_SIZE],
    tw_re: &[f32; FFT_SIZE / 2],
    tw_im: &[f32; FFT_SIZE / 2],
) {
    // Bit-reversal permutation
    let mut j = 0usize;
    for i in 1..FFT_SIZE {
        let mut bit = FFT_SIZE >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    // Iterative Cooley-Tukey butterfly stages
    let mut len = 2usize;
    while len <= FFT_SIZE {
        let half = len >> 1;
        let step = FFT_SIZE / len;
        let mut start = 0usize;
        while start < FFT_SIZE {
            for k in 0..half {
                let tw = k * step;
                let wr = tw_re[tw];
                let wi = tw_im[tw];
                let i1 = start + k;
                let i2 = i1 + half;
                let tr = re[i2] * wr - im[i2] * wi;
                let ti = re[i2] * wi + im[i2] * wr;
                re[i2] = re[i1] - tr;
                im[i2] = im[i1] - ti;
                re[i1] += tr;
                im[i1] += ti;
            }
            start += len;
        }
        len <<= 1;
    }
}

/// Real-time Winamp-style 20-band spectrum + falling peaks + oscilloscope state.
pub struct SpectrumAnalyzer {
    window: [f32; FFT_SIZE],
    tw_re: [f32; FFT_SIZE / 2],
    tw_im: [f32; FFT_SIZE / 2],
    fft_re: [f32; FFT_SIZE],
    fft_im: [f32; FFT_SIZE],
    raw_samples: [f32; FFT_SIZE],
    pub bars: [f32; SPECTRUM_BARS],
    pub peaks: [f32; SPECTRUM_BARS],
    peak_hold: [f32; SPECTRUM_BARS],
    pub waveform: [f32; 96],
}

impl SpectrumAnalyzer {
    pub fn new() -> Self {
        let mut window = [0.0f32; FFT_SIZE];
        for (i, w) in window.iter_mut().enumerate() {
            *w = 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos());
        }
        let mut tw_re = [0.0f32; FFT_SIZE / 2];
        let mut tw_im = [0.0f32; FFT_SIZE / 2];
        for k in 0..(FFT_SIZE / 2) {
            let angle = -2.0 * PI * k as f32 / FFT_SIZE as f32;
            tw_re[k] = angle.cos();
            tw_im[k] = angle.sin();
        }
        Self {
            window,
            tw_re,
            tw_im,
            fft_re: [0.0; FFT_SIZE],
            fft_im: [0.0; FFT_SIZE],
            raw_samples: [0.0; FFT_SIZE],
            bars: [0.0; SPECTRUM_BARS],
            peaks: [0.0; SPECTRUM_BARS],
            peak_hold: [0.0; SPECTRUM_BARS],
            waveform: [0.0; 96],
        }
    }

    pub fn update(&mut self, tap: &AudioTap, is_active: bool, dt: f32) {
        let dt = dt.clamp(0.004, 0.1);
        if !is_active {
            // Classic Winamp smooth gravity fall when paused/stopped
            for i in 0..SPECTRUM_BARS {
                self.bars[i] = (self.bars[i] - dt * 2.8).max(0.0);
                self.peaks[i] = (self.peaks[i] - dt * 1.1).max(self.bars[i]);
            }
            for w in &mut self.waveform {
                *w *= (1.0 - dt * 12.0).max(0.0);
            }
            return;
        }

        let sample_rate = tap.snapshot(&mut self.raw_samples).max(8000) as f32;

        // Downsample recent samples for oscilloscope
        let stride = 4usize;
        let start = FFT_SIZE.saturating_sub(self.waveform.len() * stride);
        for (i, dst) in self.waveform.iter_mut().enumerate() {
            *dst = self.raw_samples[start + i * stride].clamp(-1.0, 1.0);
        }

        // Apply Hann window and run in-place radix-2 FFT
        for i in 0..FFT_SIZE {
            self.fft_re[i] = self.raw_samples[i] * self.window[i];
            self.fft_im[i] = 0.0;
        }
        fft_radix2_inplace(
            &mut self.fft_re,
            &mut self.fft_im,
            &self.tw_re,
            &self.tw_im,
        );

        // Map bins logarithmically from 45 Hz to 16 kHz across 20 classic Winamp bars
        let min_freq = 45.0_f32;
        let max_freq = (sample_rate * 0.46).min(16500.0);
        let log_min = min_freq.ln();
        let log_max = max_freq.ln();
        let bin_hz = sample_rate / FFT_SIZE as f32;

        for b in 0..SPECTRUM_BARS {
            let t0 = b as f32 / SPECTRUM_BARS as f32;
            let t1 = (b + 1) as f32 / SPECTRUM_BARS as f32;
            let f0 = (log_min + (log_max - log_min) * t0).exp();
            let f1 = (log_min + (log_max - log_min) * t1).exp();

            let k0 = ((f0 / bin_hz).floor() as usize).clamp(1, FFT_SIZE / 2 - 1);
            let k1 = ((f1 / bin_hz).ceil() as usize).clamp(k0 + 1, FFT_SIZE / 2);

            let mut max_mag = 0.0_f32;
            for k in k0..k1 {
                let mag = self.fft_re[k].hypot(self.fft_im[k]) / (FFT_SIZE as f32 * 0.25);
                if mag > max_mag {
                    max_mag = mag;
                }
            }

            // Slight perceptual treble tilt so hi-hats/synths dance nicely
            let tilt = 1.0 + (b as f32 / SPECTRUM_BARS as f32) * 0.85;
            let db = 20.0 * (max_mag * tilt + 1e-6).log10();
            let normalized = ((db + 54.0) / 50.0).clamp(0.0, 1.0);

            if normalized >= self.bars[b] {
                self.bars[b] = self.bars[b] * 0.25 + normalized * 0.75;
            } else {
                self.bars[b] = (self.bars[b] - dt * 2.6).max(normalized);
            }

            if self.bars[b] >= self.peaks[b] {
                self.peaks[b] = self.bars[b];
                self.peak_hold[b] = 0.28; // brief classic peak hang time
            } else if self.peak_hold[b] > 0.0 {
                self.peak_hold[b] -= dt;
            } else {
                self.peaks[b] = (self.peaks[b] - dt * 0.95).max(self.bars[b]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_eq_preserves_signal() {
        let params = SharedDspParams::new(1.0, 0.0, true, 0.0, [0.0; 10]);
        let mut eq = GraphicEqBank::new(44100);
        eq.sync_from(&params);

        let y = eq.process_sample(0.5, 0);
        assert!((y - 0.5).abs() < 1e-4);
    }

    #[test]
    fn bass_boost_amplifies_low_frequency() {
        let mut bands = [0.0; 10];
        bands[0] = 10.0; // +10 dB at 60 Hz
        let params = SharedDspParams::new(1.0, 0.0, true, 0.0, bands);
        let mut eq = GraphicEqBank::new(44100);
        eq.sync_from(&params);

        let mut max_out = 0.0_f32;
        for n in 0..4410 {
            let x = 0.2 * (2.0 * PI * 60.0 * n as f32 / 44100.0).sin();
            let y = eq.process_sample(x, 0);
            if n > 1000 {
                max_out = max_out.max(y.abs());
            }
        }
        assert!(max_out > 0.45, "Expected boosted 60Hz output, got {max_out}");
    }

    #[test]
    fn radix2_fft_detects_sine_peak_bin() {
        let mut analyzer = SpectrumAnalyzer::new();
        let target_bin = 23usize; // ~990.5 Hz at 44.1 kHz
        for i in 0..FFT_SIZE {
            let phase = 2.0 * PI * target_bin as f32 * i as f32 / FFT_SIZE as f32;
            analyzer.fft_re[i] = phase.sin();
            analyzer.fft_im[i] = 0.0;
        }
        fft_radix2_inplace(
            &mut analyzer.fft_re,
            &mut analyzer.fft_im,
            &analyzer.tw_re,
            &analyzer.tw_im,
        );
        let mut peak_bin = 0usize;
        let mut peak_mag = 0.0f32;
        for k in 1..(FFT_SIZE / 2) {
            let m = analyzer.fft_re[k].hypot(analyzer.fft_im[k]);
            if m > peak_mag {
                peak_mag = m;
                peak_bin = k;
            }
        }
        assert_eq!(peak_bin, target_bin);
        assert!((peak_mag - (FFT_SIZE as f32 / 2.0)).abs() < 1e-2);
    }
}
