use std::f32::consts::PI;

use rune::{AudioClip, AudioClipPlayer};

const CHIME_SAMPLE_RATE: u32 = 48_000;
const CHIME_DURATION_MS: usize = 210;

/// Synthesizes a glassy, non-fatiguing acoustic marimba/bell tone into `buf`.
fn mix_bell_tone(
    buf: &mut [f32],
    start_ms: f32,
    duration_ms: f32,
    freq_hz: f32,
    amplitude: f32,
    decay_tau_s: f32,
) {
    let sr = CHIME_SAMPLE_RATE as f32;
    let start_idx = ((start_ms / 1000.0) * sr).round() as usize;
    let total_len = ((duration_ms / 1000.0) * sr).round() as usize;
    let end_idx = (start_idx + total_len).min(buf.len());
    if end_idx <= start_idx {
        return;
    }

    let attack_s = 0.006_f32;
    let fade_out_s = 0.016_f32;
    let tone_dur_s = (end_idx - start_idx) as f32 / sr;

    for (offset, slot) in buf[start_idx..end_idx].iter_mut().enumerate() {
        let t = offset as f32 / sr;
        let attack = if t < attack_s {
            0.5 - 0.5 * (PI * t / attack_s).cos()
        } else {
            1.0
        };
        let tail_rem = (tone_dur_s - t).max(0.0);
        let release = if tail_rem < fade_out_s {
            0.5 - 0.5 * (PI * tail_rem / fade_out_s).cos()
        } else {
            1.0
        };

        let env_fund = (-t / decay_tau_s).exp();
        let env_2nd = (-t / (decay_tau_s * 0.55)).exp();
        let env_3rd = (-t / (decay_tau_s * 0.30)).exp();

        let phase = 2.0 * PI * freq_hz * t;
        let wave = 0.78 * phase.sin() * env_fund
            + 0.16 * (2.0 * phase).sin() * env_2nd
            + 0.06 * (3.0 * phase).sin() * env_3rd;

        *slot = (*slot + amplitude * attack * release * wave).clamp(-0.95, 0.95);
    }
}

/// Generates the ascending D5 -> A5 dictation-start chime.
pub fn synthesize_start_chime() -> Vec<f32> {
    let total_samples = (CHIME_SAMPLE_RATE as usize * CHIME_DURATION_MS) / 1000;
    let mut buf = vec![0.0_f32; total_samples];
    mix_bell_tone(&mut buf, 0.0, 130.0, 587.33, 0.19, 0.048);
    mix_bell_tone(&mut buf, 58.0, 152.0, 880.00, 0.22, 0.060);
    buf
}

/// Generates the gentle descending F#5 -> D5 dictation-stop chime.
pub fn synthesize_stop_chime() -> Vec<f32> {
    let total_samples = (CHIME_SAMPLE_RATE as usize * CHIME_DURATION_MS) / 1000;
    let mut buf = vec![0.0_f32; total_samples];
    mix_bell_tone(&mut buf, 0.0, 125.0, 739.99, 0.17, 0.045);
    mix_bell_tone(&mut buf, 58.0, 152.0, 587.33, 0.19, 0.062);
    buf
}

/// Pre-synthesized start and stop dictation feedback players backed by Rune `AudioClipPlayer`.
pub struct ChimeBank {
    start: Option<AudioClipPlayer>,
    stop: Option<AudioClipPlayer>,
}

impl ChimeBank {
    pub fn open() -> Self {
        let open_clip = |samples: Vec<f32>| -> Option<AudioClipPlayer> {
            let clip = AudioClip::from_pcm_f32(CHIME_SAMPLE_RATE, 1, samples).ok()?;
            AudioClipPlayer::open(clip).ok()
        };
        Self {
            start: open_clip(synthesize_start_chime()),
            stop: open_clip(synthesize_stop_chime()),
        }
    }

    pub fn play_start(&self) {
        if let Some(player) = &self.start {
            player.stop();
            player.play();
        }
    }

    pub fn play_stop(&self) {
        if let Some(player) = &self.stop {
            player.stop();
            player.play();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chimes_stay_bounded_and_build_valid_clips() {
        for samples in [synthesize_start_chime(), synthesize_stop_chime()] {
            assert!(!samples.is_empty());
            assert!(samples.iter().all(|s| s.is_finite() && s.abs() <= 0.95));
            assert!(samples[0].abs() < 1e-6);
            assert!(samples.last().unwrap().abs() < 1e-4);
            let clip = AudioClip::from_pcm_f32(CHIME_SAMPLE_RATE, 1, samples).unwrap();
            let player = AudioClipPlayer::open_silent(clip).unwrap();
            player.play();
            player.stop();
        }
    }
}
