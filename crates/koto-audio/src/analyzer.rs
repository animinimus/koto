use std::sync::Arc;

use rustfft::{Fft, FftPlanner, num_complex::Complex};

/// FFT window size used for real-time vocal spectral analysis.
pub const FFT_SIZE: usize = 1024;
/// Number of mono samples between spectral frames.
pub const HOP_SIZE: usize = 256;

const NOISE_FLOOR: f32 = 0.006;
const MIN_VOCAL_HZ: f32 = 80.0;
const MAX_VOCAL_HZ: f32 = 2400.0;
const CENTROID_MIN_HZ: f32 = 120.0;
const CENTROID_MAX_HZ: f32 = 1500.0;
const ONSET_COOLDOWN_SECS: f32 = 0.140;

const BAND_EDGES_HZ: [(f32, f32); 4] = [
    (80.0, 220.0),
    (220.0, 550.0),
    (550.0, 1400.0),
    (1400.0, 4000.0),
];

/// Real-time acoustic telemetry produced from live microphone frames.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AudioTelemetry {
    /// Scaled short-window RMS energy in `[0.0, 1.0]`.
    pub rms: f32,
    /// Fast-attack / slow-release speech envelope in `[0.0, 1.0]`.
    pub envelope: f32,
    /// Parabolic-interpolated dominant vocal frequency in Hz (`0.0` below noise floor).
    pub dominant_hz: f32,
    /// Normalized spectral centroid in `[0.0, 1.0]` across `120..1500 Hz`.
    pub centroid_norm: f32,
    /// Smoothed vocal band energies (`80-220`, `220-550`, `550-1400`, `1400-4000 Hz`).
    pub bands: [f32; 4],
    /// Monotonic counter incremented on vocal transients with refractory cooldown.
    pub onset_count: u64,
    /// Strength of the most recent onset transient in `[0.0, 1.0]`.
    pub onset_strength: f32,
}

/// Zero-allocation Hann-windowed STFT analyzer for live audio telemetry.
pub struct SpectralAnalyzer {
    sample_rate: u32,
    fft: Arc<dyn Fft<f32>>,
    hann_window: Vec<f32>,
    ring: Vec<f32>,
    ring_pos: usize,
    samples_since_hop: usize,
    fft_buf: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    magnitudes: Vec<f32>,
    envelope: f32,
    prev_envelope: f32,
    bands: [f32; 4],
    onset_count: u64,
    onset_strength: f32,
    cooldown_samples: usize,
    last_telemetry: AudioTelemetry,
}

impl SpectralAnalyzer {
    /// Creates a new analyzer configured for the stream's sample rate.
    pub fn new(sample_rate: u32) -> Self {
        let safe_rate = sample_rate.max(8_000);
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let scratch_len = fft.get_inplace_scratch_len();

        let hann_window = (0..FFT_SIZE)
            .map(|i| {
                let phase = 2.0 * std::f32::consts::PI * i as f32 / (FFT_SIZE - 1) as f32;
                0.5 * (1.0 - phase.cos())
            })
            .collect();

        Self {
            sample_rate: safe_rate,
            fft,
            hann_window,
            ring: vec![0.0; FFT_SIZE],
            ring_pos: 0,
            samples_since_hop: 0,
            fft_buf: vec![Complex::new(0.0, 0.0); FFT_SIZE],
            scratch: vec![Complex::new(0.0, 0.0); scratch_len],
            magnitudes: vec![0.0; FFT_SIZE / 2 + 1],
            envelope: 0.0,
            prev_envelope: 0.0,
            bands: [0.0; 4],
            onset_count: 0,
            onset_strength: 0.0,
            cooldown_samples: 0,
            last_telemetry: AudioTelemetry::default(),
        }
    }

    /// Pushes mono PCM samples in `[-1.0, 1.0]` and returns fresh telemetry whenever a hop completes.
    pub fn push_mono_samples(&mut self, samples: &[f32]) -> Option<AudioTelemetry> {
        let mut updated = None;
        for &sample in samples {
            self.ring[self.ring_pos] = sample;
            self.ring_pos = (self.ring_pos + 1) % FFT_SIZE;
            self.samples_since_hop += 1;

            if self.samples_since_hop >= HOP_SIZE {
                self.samples_since_hop = 0;
                updated = Some(self.analyze_frame());
            }
        }
        updated
    }

    /// Resets transient/energy state cleanly when capture pauses.
    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.ring_pos = 0;
        self.samples_since_hop = 0;
        self.envelope = 0.0;
        self.prev_envelope = 0.0;
        self.bands = [0.0; 4];
        self.onset_strength = 0.0;
        self.cooldown_samples = 0;
        self.last_telemetry = AudioTelemetry {
            onset_count: self.onset_count,
            ..AudioTelemetry::default()
        };
    }

    /// Returns the most recently computed telemetry snapshot.
    pub fn last_telemetry(&self) -> AudioTelemetry {
        self.last_telemetry
    }

    fn analyze_frame(&mut self) -> AudioTelemetry {
        let mut sum_sq = 0.0_f32;
        for (i, window_val) in self.hann_window.iter().enumerate() {
            let sample = self.ring[(self.ring_pos + i) % FFT_SIZE];
            sum_sq += sample * sample;
            self.fft_buf[i] = Complex::new(sample * *window_val, 0.0);
        }

        let raw_rms = (sum_sq / FFT_SIZE as f32).sqrt();
        let clean_rms = (raw_rms - NOISE_FLOOR).max(0.0);
        let scaled_rms = if clean_rms <= 0.0 {
            0.0
        } else {
            let norm = (1.0 + clean_rms * 28.0).ln() / (1.0 + 28.0_f32 * 0.35).ln();
            norm.powf(0.85).clamp(0.0, 1.0)
        };

        let hop_dt = HOP_SIZE as f32 / self.sample_rate as f32;
        let envelope_alpha = if scaled_rms > self.envelope {
            1.0 - (-hop_dt / 0.018).exp()
        } else {
            1.0 - (-hop_dt / 0.160).exp()
        };
        self.envelope += (scaled_rms - self.envelope) * envelope_alpha;
        if scaled_rms == 0.0 && self.envelope < 1e-4 {
            self.envelope = 0.0;
        }

        self.fft
            .process_with_scratch(&mut self.fft_buf, &mut self.scratch);

        let inv_scale = 1.0 / (FFT_SIZE as f32 * 0.25);
        for (k, mag) in self.magnitudes.iter_mut().enumerate() {
            *mag = self.fft_buf[k].norm() * inv_scale;
        }

        let bin_hz = self.sample_rate as f32 / FFT_SIZE as f32;
        let max_bin = (FFT_SIZE / 2).saturating_sub(1);
        let min_vocal_bin = ((MIN_VOCAL_HZ / bin_hz).floor() as usize).clamp(1, max_bin);
        let max_vocal_bin = ((MAX_VOCAL_HZ / bin_hz).ceil() as usize).clamp(min_vocal_bin, max_bin);

        let mut peak_bin = min_vocal_bin;
        let mut peak_mag = 0.0_f32;
        for (offset, &mag) in self.magnitudes[min_vocal_bin..=max_vocal_bin]
            .iter()
            .enumerate()
        {
            if mag > peak_mag {
                peak_mag = mag;
                peak_bin = min_vocal_bin + offset;
            }
        }

        let dominant_hz = if clean_rms > 0.0 && peak_mag > 0.008 {
            let left = self.magnitudes[peak_bin.saturating_sub(1)];
            let center = self.magnitudes[peak_bin];
            let right = self.magnitudes[(peak_bin + 1).min(FFT_SIZE / 2)];
            let denom = left - 2.0 * center + right;
            let offset = if denom.abs() > 1e-9 {
                (0.5 * (left - right) / denom).clamp(-0.5, 0.5)
            } else {
                0.0
            };
            ((peak_bin as f32 + offset) * bin_hz).clamp(MIN_VOCAL_HZ, MAX_VOCAL_HZ)
        } else {
            0.0
        };

        let mut weighted_freq = 0.0_f32;
        let mut power_sum = 0.0_f32;
        for (offset, &mag) in self.magnitudes[min_vocal_bin..=max_vocal_bin]
            .iter()
            .enumerate()
        {
            let power = mag * mag;
            let freq = (min_vocal_bin + offset) as f32 * bin_hz;
            weighted_freq += freq * power;
            power_sum += power;
        }

        let centroid_norm = if clean_rms > 0.0 && power_sum > 1e-9 {
            let centroid_hz = weighted_freq / power_sum;
            let log_min = CENTROID_MIN_HZ.ln();
            let log_max = CENTROID_MAX_HZ.ln();
            ((centroid_hz.max(CENTROID_MIN_HZ).ln() - log_min) / (log_max - log_min))
                .clamp(0.0, 1.0)
        } else {
            0.0
        };

        let band_alpha = 1.0 - (-hop_dt / 0.045).exp();
        for (idx, &(low_hz, high_hz)) in BAND_EDGES_HZ.iter().enumerate() {
            let start = ((low_hz / bin_hz).floor() as usize).clamp(1, FFT_SIZE / 2);
            let end = ((high_hz / bin_hz).ceil() as usize).clamp(start, FFT_SIZE / 2);
            let mut band_peak = 0.0_f32;
            if clean_rms > 0.0 {
                for &mag in &self.magnitudes[start..=end] {
                    band_peak = band_peak.max(mag);
                }
            }
            let target = ((1.0 + band_peak * 12.0).ln() / (1.0 + 12.0_f32).ln()).clamp(0.0, 1.0);
            self.bands[idx] += (target - self.bands[idx]) * band_alpha;
            if target == 0.0 && self.bands[idx] < 1e-4 {
                self.bands[idx] = 0.0;
            }
        }

        self.cooldown_samples = self.cooldown_samples.saturating_sub(HOP_SIZE);
        let delta = scaled_rms - self.prev_envelope;
        if self.cooldown_samples == 0
            && scaled_rms > 0.04
            && (delta > 0.045 || scaled_rms > self.prev_envelope * 1.45 + 0.03)
        {
            self.onset_count += 1;
            self.onset_strength = (scaled_rms * 1.25).clamp(0.25, 1.0);
            self.cooldown_samples = (ONSET_COOLDOWN_SECS * self.sample_rate as f32) as usize;
        } else {
            self.onset_strength *= 0.85;
            if self.onset_strength < 1e-4 {
                self.onset_strength = 0.0;
            }
        }
        self.prev_envelope = self.prev_envelope * 0.65 + scaled_rms * 0.35;
        if scaled_rms == 0.0 && self.prev_envelope < 1e-4 {
            self.prev_envelope = 0.0;
        }

        let telemetry = AudioTelemetry {
            rms: scaled_rms,
            envelope: self.envelope,
            dominant_hz,
            centroid_norm,
            bands: self.bands,
            onset_count: self.onset_count,
            onset_strength: self.onset_strength,
        };
        self.last_telemetry = telemetry;
        telemetry
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_wave(freq_hz: f32, sample_rate: u32, len: usize, amplitude: f32) -> Vec<f32> {
        (0..len)
            .map(|i| {
                let t = i as f32 / sample_rate as f32;
                (2.0 * std::f32::consts::PI * freq_hz * t).sin() * amplitude
            })
            .collect()
    }

    #[test]
    fn silence_stays_zero() {
        let mut analyzer = SpectralAnalyzer::new(48_000);
        let silence = vec![0.0_f32; 2048];
        let telemetry = analyzer
            .push_mono_samples(&silence)
            .expect("should produce frame after 2048 samples");

        assert_eq!(telemetry.rms, 0.0);
        assert_eq!(telemetry.envelope, 0.0);
        assert_eq!(telemetry.dominant_hz, 0.0);
        assert_eq!(telemetry.onset_count, 0);
    }

    #[test]
    fn detects_low_vocal_tone_around_220_hz() {
        let mut analyzer = SpectralAnalyzer::new(48_000);
        let wave = sine_wave(220.0, 48_000, 4096, 0.25);
        let telemetry = analyzer
            .push_mono_samples(&wave)
            .expect("should emit telemetry");

        assert!(
            (telemetry.dominant_hz - 220.0).abs() <= 35.0,
            "expected ~220 Hz, got {}",
            telemetry.dominant_hz
        );
        let low_peak = telemetry.bands[0].max(telemetry.bands[1]);
        assert!(
            low_peak > telemetry.bands[2] && low_peak > telemetry.bands[3],
            "expected bands[0..2] to dominate at 220 Hz: {:?}",
            telemetry.bands
        );
    }

    #[test]
    fn detects_mid_tone_around_1000_hz_and_higher_centroid() {
        let mut low_analyzer = SpectralAnalyzer::new(48_000);
        let low_wave = sine_wave(220.0, 48_000, 4096, 0.25);
        let low = low_analyzer.push_mono_samples(&low_wave).unwrap();

        let mut high_analyzer = SpectralAnalyzer::new(48_000);
        let high_wave = sine_wave(1000.0, 48_000, 4096, 0.25);
        let high = high_analyzer.push_mono_samples(&high_wave).unwrap();

        assert!(
            (high.dominant_hz - 1000.0).abs() <= 50.0,
            "expected ~1000 Hz, got {}",
            high.dominant_hz
        );
        assert!(
            high.centroid_norm > low.centroid_norm,
            "expected higher centroid for 1000 Hz ({}) than 220 Hz ({})",
            high.centroid_norm,
            low.centroid_norm
        );
        assert!(
            high.bands[2] > high.bands[0] && high.bands[2] > high.bands[3],
            "expected bands[2] to dominate at 1000 Hz: {:?}",
            high.bands
        );
    }

    #[test]
    fn voice_burst_after_silence_triggers_onset() {
        let mut analyzer = SpectralAnalyzer::new(48_000);
        let silence = vec![0.0_f32; 2048];
        let quiet = analyzer.push_mono_samples(&silence).unwrap();
        assert_eq!(quiet.onset_count, 0);

        let burst = sine_wave(320.0, 48_000, 2048, 0.25);
        let active = analyzer.push_mono_samples(&burst).unwrap();
        assert!(
            active.onset_count >= 1,
            "expected onset_count >= 1 after burst, got {}",
            active.onset_count
        );
    }
}
