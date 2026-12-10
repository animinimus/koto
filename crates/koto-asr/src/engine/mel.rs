use std::f64::consts::PI;

use ndarray::Array3;
use rustfft::{FftPlanner, num_complex::Complex};

fn hz_to_mel_slaney(freq: f64) -> f64 {
    const F_SP: f64 = 200.0 / 3.0;
    const MIN_LOG_HZ: f64 = 1000.0;
    const MIN_LOG_MEL: f64 = MIN_LOG_HZ / F_SP;
    let logstep = (6.4_f64).ln() / 27.0;
    if freq >= MIN_LOG_HZ {
        MIN_LOG_MEL + (freq / MIN_LOG_HZ).ln() / logstep
    } else {
        freq / F_SP
    }
}

fn mel_to_hz_slaney(mel: f64) -> f64 {
    const F_SP: f64 = 200.0 / 3.0;
    const MIN_LOG_HZ: f64 = 1000.0;
    const MIN_LOG_MEL: f64 = MIN_LOG_HZ / F_SP;
    let logstep = (6.4_f64).ln() / 27.0;
    if mel >= MIN_LOG_MEL {
        MIN_LOG_HZ * (logstep * (mel - MIN_LOG_MEL)).exp()
    } else {
        F_SP * mel
    }
}

fn slaney_mel_filterbank(n_fft: usize, n_mels: usize, sr: f64) -> Vec<f32> {
    let n_freqs = n_fft / 2 + 1;
    let mel_min = hz_to_mel_slaney(0.0);
    let mel_max = hz_to_mel_slaney(sr / 2.0);
    let mel_pts: Vec<f64> = (0..n_mels + 2)
        .map(|i| mel_min + (mel_max - mel_min) * (i as f64) / ((n_mels + 1) as f64))
        .collect();
    let hz_pts: Vec<f64> = mel_pts.into_iter().map(mel_to_hz_slaney).collect();
    let fft_freqs: Vec<f64> = (0..n_freqs)
        .map(|k| (k as f64) * sr / (n_fft as f64))
        .collect();

    let mut fb = vec![0.0_f32; n_mels * n_freqs];
    for m in 0..n_mels {
        let f_left = hz_pts[m];
        let f_center = hz_pts[m + 1];
        let f_right = hz_pts[m + 2];
        let enorm = 2.0 / (f_right - f_left);
        for (k, &f) in fft_freqs.iter().enumerate() {
            let lower = (f - f_left) / (f_center - f_left);
            let upper = (f_right - f) / (f_right - f_center);
            fb[m * n_freqs + k] = (lower.min(upper).max(0.0) * enorm) as f32;
        }
    }
    fb
}

/// Deterministic small noise floor (`1e-5`, matching Cohere's preprocessor) so silent spans don't spike CMVN variance.
fn add_cohere_dither(samples_16k: &[f32]) -> Vec<f32> {
    const DITHER_AMP: f32 = 1e-5;
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    samples_16k
        .iter()
        .map(|&s| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let u = ((state >> 40) as f32) / ((1u32 << 24) as f32) * 2.0 - 1.0;
            s + u * DITHER_AMP
        })
        .collect()
}

/// Computes Cohere log-mel features with shape `(1, frames, n_mels)`.
pub(crate) fn cohere_log_mel_with_bins(samples_16k: &[f32], n_mels: usize) -> Array3<f32> {
    const N_FFT: usize = 512;
    const WIN_LEN: usize = 400;
    const HOP_LEN: usize = 160;
    const PREEMPH: f32 = 0.97;
    const EPS: f32 = 1e-5;
    let log_zero_guard = 2.0_f32.powi(-24);

    if samples_16k.len() < HOP_LEN * 2 {
        return Array3::zeros((1, 0, n_mels));
    }

    let dithered = add_cohere_dither(samples_16k);
    let mut pre = Vec::with_capacity(dithered.len());
    pre.push(dithered[0]);
    for i in 1..dithered.len() {
        pre.push(dithered[i] - PREEMPH * dithered[i - 1]);
    }

    let pad = N_FFT / 2;
    let mut padded = vec![0.0_f32; dithered.len() + 2 * pad];
    padded[pad..pad + pre.len()].copy_from_slice(&pre);

    let n_frames = dithered.len() / HOP_LEN;
    let n_freqs = N_FFT / 2 + 1;
    let fb = slaney_mel_filterbank(N_FFT, n_mels, 16_000.0);

    // PyTorch `torch.hann_window(400, periodic=False)` centered inside `n_fft=512`.
    let mut win_512 = vec![0.0_f32; N_FFT];
    let left_pad = (N_FFT - WIN_LEN) / 2;
    for i in 0..WIN_LEN {
        let w = 0.5 * (1.0 - (2.0 * PI * (i as f64) / ((WIN_LEN - 1) as f64)).cos());
        win_512[left_pad + i] = w as f32;
    }

    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(N_FFT);
    let mut buf = vec![Complex::new(0.0_f32, 0.0_f32); N_FFT];
    let mut power = vec![0.0_f32; n_freqs];

    let mut feats = vec![0.0_f32; n_frames * n_mels];
    for t in 0..n_frames {
        let start = t * HOP_LEN;
        for i in 0..N_FFT {
            let s = padded.get(start + i).copied().unwrap_or(0.0);
            buf[i] = Complex::new(s * win_512[i], 0.0);
        }
        fft.process(&mut buf);
        for k in 0..n_freqs {
            power[k] = buf[k].norm_sqr();
        }
        for m in 0..n_mels {
            let row = &fb[m * n_freqs..(m + 1) * n_freqs];
            let acc: f32 = row.iter().zip(power.iter()).map(|(a, b)| a * b).sum();
            feats[t * n_mels + m] = (acc + log_zero_guard).ln();
        }
    }

    if n_frames > 1 {
        let tf = n_frames as f32;
        let tf_m1 = (n_frames - 1) as f32;
        for m in 0..n_mels {
            let mut sum = 0.0_f32;
            for t in 0..n_frames {
                sum += feats[t * n_mels + m];
            }
            let mean = sum / tf;
            let mut var_sum = 0.0_f32;
            for t in 0..n_frames {
                let d = feats[t * n_mels + m] - mean;
                var_sum += d * d;
            }
            let std = (var_sum / tf_m1).sqrt();
            let inv = 1.0 / (std + EPS);
            for t in 0..n_frames {
                feats[t * n_mels + m] = (feats[t * n_mels + m] - mean) * inv;
            }
        }
    }

    Array3::from_shape_vec((1, n_frames, n_mels), feats).expect("cohere mel shape matches buffer")
}

#[cfg(test)]
pub(crate) fn cohere_log_mel(samples_16k: &[f32]) -> Array3<f32> {
    cohere_log_mel_with_bins(samples_16k, 128)
}

/// Computes Whisper log-mel features with shape `(1, n_mels, 3000)` (`n_mels` is 80 for v1/v2 or 128 for v3/Turbo).
pub(crate) fn whisper_log_mel_with_bins(samples_16k: &[f32], n_mels: usize) -> Array3<f32> {
    const N_FFT: usize = 400;
    const HOP_LEN: usize = 160;
    const N_SAMPLES: usize = 480_000;
    const N_FRAMES: usize = 3000;

    let mut audio = vec![0.0_f32; N_SAMPLES];
    let copy_len = samples_16k.len().min(N_SAMPLES);
    audio[..copy_len].copy_from_slice(&samples_16k[..copy_len]);

    let pad = N_FFT / 2;
    let mut padded = vec![0.0_f32; N_SAMPLES + 2 * pad];
    for (i, slot) in padded.iter_mut().enumerate().take(pad) {
        let src = (pad - i).min(audio.len().saturating_sub(1));
        *slot = audio[src];
    }
    padded[pad..pad + N_SAMPLES].copy_from_slice(&audio);

    let win: Vec<f32> = (0..N_FFT)
        .map(|i| (0.5 * (1.0 - (2.0 * PI * (i as f64) / (N_FFT as f64)).cos())) as f32)
        .collect();

    let n_freqs = N_FFT / 2 + 1;
    let fb = slaney_mel_filterbank(N_FFT, n_mels, 16_000.0);

    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(N_FFT);
    let mut buf = vec![Complex::new(0.0_f32, 0.0_f32); N_FFT];
    let mut power = vec![0.0_f32; n_freqs];

    let mut out = vec![0.0_f32; n_mels * N_FRAMES];
    let mut global_max = f32::NEG_INFINITY;

    for t in 0..N_FRAMES {
        let start = t * HOP_LEN;
        for i in 0..N_FFT {
            let s = padded.get(start + i).copied().unwrap_or(0.0);
            buf[i] = Complex::new(s * win[i], 0.0);
        }
        fft.process(&mut buf);
        for k in 0..n_freqs {
            power[k] = buf[k].norm_sqr();
        }
        for m in 0..n_mels {
            let row = &fb[m * n_freqs..(m + 1) * n_freqs];
            let acc: f32 = row.iter().zip(power.iter()).map(|(a, b)| a * b).sum();
            let log10_val = acc.max(1e-10).log10();
            if log10_val > global_max {
                global_max = log10_val;
            }
            out[m * N_FRAMES + t] = log10_val;
        }
    }

    let floor_val = global_max - 8.0;
    for v in &mut out {
        *v = ((*v).max(floor_val) + 4.0) / 4.0;
    }

    Array3::from_shape_vec((1, n_mels, N_FRAMES), out).expect("whisper mel shape matches buffer")
}

#[cfg(test)]
pub(crate) fn whisper_log_mel(samples_16k: &[f32]) -> Array3<f32> {
    whisper_log_mel_with_bins(samples_16k, 128)
}

#[cfg(test)]
mod tests {
    use super::{cohere_log_mel, whisper_log_mel, whisper_log_mel_with_bins};

    #[test]
    fn mel_extractors_produce_expected_finite_shapes() {
        let pcm = vec![0.05_f32; 16_000];
        let cohere = cohere_log_mel(&pcm);
        assert_eq!(cohere.shape(), &[1, 100, 128]);
        assert!(cohere.iter().all(|v| v.is_finite()));

        let whisper_128 = whisper_log_mel(&pcm);
        assert_eq!(whisper_128.shape(), &[1, 128, 3000]);
        assert!(whisper_128.iter().all(|v| v.is_finite()));

        let whisper_80 = whisper_log_mel_with_bins(&pcm, 80);
        assert_eq!(whisper_80.shape(), &[1, 80, 3000]);
        assert!(whisper_80.iter().all(|v| v.is_finite()));

        let silence = vec![0.0_f32; 16_000];
        let silent_cohere = cohere_log_mel(&silence);
        assert!(silent_cohere.iter().all(|v| v.is_finite()));
    }
}
