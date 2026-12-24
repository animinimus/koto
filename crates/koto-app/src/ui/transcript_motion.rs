use rune::{Color, El, Shape, canvas};

use crate::dither::BAYER_8X8;
use crate::theme::ThemeTokens;

/// Duration of each word's calm blur-to-crisp + subtle Bayer grain reveal (seconds).
pub const WORD_REVEAL_SECS: f32 = 0.64;
/// Peak Gaussian blur sigma applied on frame 0 (~8.5px visual blur radius).
pub const WORD_START_BLUR_SIGMA: f32 = 4.2;
/// Gentle upward glide distance in logical points.
pub const WORD_RISE_POINTS: f32 = 6.0;
/// Subtle monochrome Bayer grain intensity matching the approved prototype (`28%`).
pub const WORD_GRAIN_INTENSITY: f32 = 0.28;

/// Tracks a single word token and when it first appeared so only fresh words animate.
#[derive(Debug, Clone, PartialEq)]
pub struct TimedWord {
    pub text: String,
    pub appeared_at: f32,
    pub seed: u32,
}

/// Instantaneous visual state for one revealing word.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WordAnim {
    pub opacity: f32,
    pub blur_sigma: f32,
    pub offset_y: f32,
    pub grain_alpha: f32,
    pub progress: f32,
    pub settled: bool,
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

#[inline]
fn ease_out_quint(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv * inv * inv
}

/// Computes opacity, Gaussian blur sigma, vertical rise offset, and faint Bayer grain alpha.
pub fn word_anim(age_secs: f32) -> WordAnim {
    let p = (age_secs / WORD_REVEAL_SECS).clamp(0.0, 1.0);
    if p >= 1.0 {
        return WordAnim {
            opacity: 1.0,
            blur_sigma: 0.0,
            offset_y: 0.0,
            grain_alpha: 0.0,
            progress: 1.0,
            settled: true,
        };
    }

    let rise = ease_out_quint(smoothstep(0.0, 0.94, p));
    let opacity = smoothstep(0.0, 0.56, p);
    let blur_curve = 1.0 - ease_out_cubic(smoothstep(0.0, 0.96, p));
    let blur_sigma = blur_curve.powf(0.85) * WORD_START_BLUR_SIGMA;

    let grain_env = ((p / 0.76).clamp(0.0, 1.0) * std::f32::consts::PI).sin();
    let grain_alpha = grain_env * (0.14 + WORD_GRAIN_INTENSITY * 0.76);

    WordAnim {
        opacity,
        blur_sigma,
        offset_y: (1.0 - rise) * WORD_RISE_POINTS,
        grain_alpha,
        progress: p,
        settled: false,
    }
}

/// Reconciles a live word list against the previous snapshot, keeping timestamps of matching prefixes.
pub fn reconcile_words(prev: &mut Vec<TimedWord>, incoming: &str, now: f32, next_seed: &mut u32) {
    let tokens: Vec<&str> = incoming.split_whitespace().collect();
    let mut keep = 0usize;
    while keep < prev.len() && keep < tokens.len() && prev[keep].text == tokens[keep] {
        keep += 1;
    }
    prev.truncate(keep);
    for tok in &tokens[keep..] {
        *next_seed = next_seed.wrapping_add(1);
        prev.push(TimedWord {
            text: (*tok).to_string(),
            appeared_at: now,
            seed: *next_seed,
        });
    }
}

/// Renders a whisper-subtle monochrome 8×8 Ordered Bayer grain trace behind a waking word.
pub fn word_grain_layer(anim: WordAnim, seed: u32, word_len: usize, t: &ThemeTokens) -> El {
    let grain_alpha = anim.grain_alpha;
    let progress = anim.progress;
    let base_rgb = if t.dark {
        Color {
            r: 0.90,
            g: 0.91,
            b: 0.94,
            a: 1.0,
        }
    } else {
        Color {
            r: 0.06,
            g: 0.07,
            b: 0.10,
            a: 1.0,
        }
    };

    let w = (word_len.max(1) as f32 * 8.4 + 4.0).clamp(16.0, 120.0);
    let h = 23.0_f32;
    let mut shape = Shape::with_capacity(48).view_box(w, h);
    if grain_alpha >= 0.015 {
        let step = 2.8;
        let dot = 1.15;
        let cols = (w / step).floor() as usize;
        let rows = (h / step).floor() as usize;
        let keep_ratio = 0.25 + WORD_GRAIN_INTENSITY * 0.75;
        let settle = ease_out_cubic(progress);
        let scatter = (1.0 - settle) * 5.0;

        for ry in 0..rows {
            let bayer_row = &BAYER_8X8[ry & 7];
            for rx in 0..cols {
                let b_raw = bayer_row[(rx + (seed as usize & 7)) & 7];
                let b = (b_raw as f32 + 0.5) / 64.0;
                if b > keep_ratio {
                    continue;
                }
                let nx = ((rx as f32 + 0.5) / cols.max(1) as f32) - 0.5;
                let ny = ((ry as f32 + 0.5) / rows.max(1) as f32) - 0.5;
                let falloff = (1.0 - (nx * 1.9).hypot(ny * 2.1)).clamp(0.0, 1.0);
                if falloff < 0.15 {
                    continue;
                }
                let x = (rx as f32 * step).round();
                let y = (ry as f32 * step + scatter * (0.45 + b * 0.65)).round();
                let a = (grain_alpha * falloff * 0.65).clamp(0.0, 0.42);
                if a < 0.02 {
                    continue;
                }
                shape = shape.rect([x, y, dot, dot], base_rgb.alpha(a));
            }
        }
    }

    canvas(shape)
        .w_full()
        .h_full()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_anim_transitions_from_soft_blur_and_offset_to_crisp_rest() {
        let start = word_anim(0.0);
        assert!(start.blur_sigma > 3.5);
        assert!(start.offset_y > 5.0);
        assert!(!start.settled);

        let mid = word_anim(WORD_REVEAL_SECS * 0.35);
        assert!(mid.opacity > 0.5);
        assert!(mid.blur_sigma > 0.5 && mid.blur_sigma < start.blur_sigma);
        assert!(mid.grain_alpha > 0.05);

        let done = word_anim(WORD_REVEAL_SECS);
        assert_eq!(done.opacity, 1.0);
        assert_eq!(done.blur_sigma, 0.0);
        assert_eq!(done.offset_y, 0.0);
        assert_eq!(done.grain_alpha, 0.0);
        assert!(done.settled);
    }

    #[test]
    fn reconcile_words_preserves_existing_prefix_timestamps() {
        let mut words = Vec::new();
        let mut seed = 0;
        reconcile_words(&mut words, "hello world", 1.0, &mut seed);
        assert_eq!(words.len(), 2);
        let first_t = words[0].appeared_at;

        reconcile_words(&mut words, "hello world again", 2.0, &mut seed);
        assert_eq!(words.len(), 3);
        assert_eq!(words[0].appeared_at, first_t);
        assert_eq!(words[2].appeared_at, 2.0);
    }
}
