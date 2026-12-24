use rune::{Color, El, Shape, canvas, el};

use crate::dither::BAYER_8X8;
use crate::theme::ThemeTokens;

pub const WAVE_WIDTH: f32 = 130.0;
pub const WAVE_HEIGHT: f32 = 26.0;
const PITCH: f32 = 1.6;
const DOT_SIZE: f32 = 1.32;

/// Number of real-time amplitude columns spanning the pill width (`floor(130.0 / 1.6)`).
pub const HISTORY_LEN: usize = 81;

#[derive(Clone, Copy)]
struct IdleMote {
    x: f32,
    y: f32,
    speed: f32,
    phase: f32,
    radius: f32,
}

const IDLE_MOTES: [IdleMote; 7] = [
    IdleMote {
        x: -0.78,
        y: 0.18,
        speed: 0.9,
        phase: 0.4,
        radius: 0.24,
    },
    IdleMote {
        x: -0.52,
        y: -0.28,
        speed: 1.1,
        phase: 2.0,
        radius: 0.22,
    },
    IdleMote {
        x: -0.24,
        y: 0.30,
        speed: 0.7,
        phase: 3.9,
        radius: 0.26,
    },
    IdleMote {
        x: 0.04,
        y: -0.14,
        speed: 1.2,
        phase: 1.2,
        radius: 0.22,
    },
    IdleMote {
        x: 0.30,
        y: 0.22,
        speed: 0.8,
        phase: 3.1,
        radius: 0.25,
    },
    IdleMote {
        x: 0.56,
        y: -0.26,
        speed: 1.0,
        phase: 5.0,
        radius: 0.22,
    },
    IdleMote {
        x: 0.79,
        y: 0.10,
        speed: 0.9,
        phase: 2.7,
        radius: 0.21,
    },
];

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn mix_color(a: Color, b: Color, t: f32) -> Color {
    let u = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * u,
        g: a.g + (b.g - a.g) * u,
        b: a.b + (b.b - a.b) * u,
        a: a.a + (b.a - a.a) * u,
    }
}

fn sample_chladni_color(centroid: f32, t: &ThemeTokens) -> Color {
    let idx_f = centroid.clamp(0.0, 1.0) * (t.chladni_palette.len() - 1) as f32;
    let i0 = (idx_f.floor() as usize).min(t.chladni_palette.len() - 2);
    let frac = (idx_f - i0 as f32).clamp(0.0, 1.0);
    mix_color(t.chladni_palette[i0], t.chladni_palette[i0 + 1], frac)
}

fn idle_mote_lum(xn: f32, yn: f32, phase: f32) -> f32 {
    let mut m = 0.0_f32;
    for mote in IDLE_MOTES {
        let pulse = ((phase * mote.speed + mote.phase).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
        let life = pulse.powf(2.4);
        if life < 0.04 {
            continue;
        }
        let mx = mote.x + (phase * mote.speed * 0.6 + mote.phase).sin() * 0.07;
        let my = mote.y + (phase * mote.speed * 0.7 + mote.phase * 1.3).cos() * 0.22;
        let dx = (xn - mx) * 2.4;
        let dy = yn - my;
        let d2 = dx * dx + dy * dy;
        let lum = (-d2 / (mote.radius * mote.radius)).exp() * life * 0.76;
        m = m.max(lum);
    }
    m
}

/// Builds the dense 8×8 Ordered Bayer halftone waveform from real scrolling voice peaks.
///
/// New syllables enter from the right and scroll cleanly left across the full pill width so
/// every word draws a real peak and every pause drops into a true trough.
pub fn build_shape(
    t: &ThemeTokens,
    phase: f32,
    energy: f32,
    aggression: f32,
    centroid: f32,
    history: &[f32; HISTORY_LEN],
) -> Shape {
    let cols = (WAVE_WIDTH / PITCH).floor() as usize;
    let rows = (WAVE_HEIGHT / PITCH).floor() as usize;
    let ox = (WAVE_WIDTH - cols as f32 * PITCH) * 0.5;
    let oy = (WAVE_HEIGHT - rows as f32 * PITCH) * 0.5;

    let gate = |v: f32| ((v - 0.025) / 0.975).clamp(0.0, 1.0);
    let mut col_val = [0.0_f32; HISTORY_LEN];
    let mut col_rad = [0.0_f32; HISTORY_LEN];
    let mut col_edge = [0.0_f32; HISTORY_LEN];
    let mut col_xn = [0.0_f32; HISTORY_LEN];
    let mut peak_hist = 0.0_f32;

    let n_cols = cols.min(HISTORY_LEN);
    for gx in 0..n_cols {
        let u = gx as f32 / (n_cols.saturating_sub(1).max(1)) as f32;
        let xn = u * 2.0 - 1.0;
        // Fade gently only at the far edges so syllables read clearly across the full pill.
        let left_fade = smoothstep(0.0, 0.14, u);
        let right_fade = 1.0 - smoothstep(0.92, 1.0, u);
        let edge_env = left_fade * right_fade;

        let raw = gate(history[gx]);
        let val = raw.powf(0.88).clamp(0.0, 1.0);
        peak_hist = peak_hist.max(val);

        col_xn[gx] = xn;
        col_edge[gx] = edge_env;
        col_val[gx] = val;
        col_rad[gx] = (0.06 + val * 0.94) * edge_env;
    }

    let active = (gate(energy).powf(0.68)).max(peak_hist).clamp(0.0, 1.0);
    let aggr = aggression.clamp(0.0, 1.0) * smoothstep(0.18, 0.80, active);
    let mote_fade = 1.0 - smoothstep(0.05, 0.30, active);
    let p_col = sample_chladni_color(centroid, t);

    let half_rows = rows / 2;
    let mut shape = Shape::with_capacity(512).view_box(WAVE_WIDTH, WAVE_HEIGHT);
    for gy in 0..rows {
        let yn = ((gy as f32 + 0.5) / rows.max(1) as f32) * 2.0 - 1.0;
        let ay = yn.abs();
        // Mirror Bayer rows around the horizontal centerline so top and bottom halves share
        // identical thresholds (avoids row-7 vs row-0 bias hiding the lower half on quiet speech).
        let by = if gy < half_rows {
            (half_rows - 1) - gy
        } else {
            gy - half_rows
        };
        let bayer_row = &BAYER_8X8[by & 7];
        let py = oy + gy as f32 * PITCH;
        let center_glow_base = (-ay * ay * 28.0).exp() * 0.24;

        for gx in 0..n_cols {
            let xn = col_xn[gx];
            let edge_env = col_edge[gx];
            let val = col_val[gx];
            let radius = col_rad[gx];

            let fill = (1.0 - ay / radius.max(0.04)).clamp(0.0, 1.0).powf(0.55);
            let wave_lum = fill * (0.30 + val * 0.80) + center_glow_base * edge_env;

            let mote = if mote_fade > 0.02 {
                idle_mote_lum(xn, yn, phase) * mote_fade
            } else {
                0.0
            };

            let lum = wave_lum.max(mote).clamp(0.0, 1.0);
            let threshold = (bayer_row[gx & 7] as f32 + 0.5) / 64.0;
            if lum <= threshold {
                continue;
            }

            let core = mix_color(
                p_col,
                t.dither_highlight,
                (1.0 - ay * 1.25).clamp(0.0, 1.0) * 0.52,
            );
            let active_tint = mix_color(core, t.dither_yell, aggr * 0.82);
            let color = mix_color(
                t.dither_cool,
                active_tint,
                (val * 0.95 + active * 0.18).clamp(0.0, 1.0),
            )
            .alpha((0.34 + lum * 0.64).clamp(0.0, 0.98));

            let px = ox + gx as f32 * PITCH;
            shape = shape.rect([px, py, DOT_SIZE, DOT_SIZE], color);
        }
    }

    shape
}

/// Renders the dense 8×8 Ordered Bayer scrolling voice waveform via pixel-snapped `Shape::rect`s.
pub fn render(
    theme: &ThemeTokens,
    phase: f32,
    energy: f32,
    aggression: f32,
    centroid: f32,
    history: &[f32; HISTORY_LEN],
) -> El {
    let shape = build_shape(theme, phase, energy, aggression, centroid, history);
    el().key("pill-bayer-wave")
        .w(WAVE_WIDTH)
        .h(WAVE_HEIGHT)
        .child(canvas(shape).w(WAVE_WIDTH).h(WAVE_HEIGHT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolling_halftone_wave_distinguishes_silence_peaks_and_loud_speech() {
        let t = ThemeTokens::dark();
        let idle = build_shape(&t, 1.2, 0.0, 0.0, 0.25, &[0.0; HISTORY_LEN]);

        let mut syllables = [0.0_f32; HISTORY_LEN];
        for (i, slot) in syllables.iter_mut().enumerate() {
            if (10..20).contains(&i) || (45..58).contains(&i) {
                *slot = 0.72;
            }
        }
        let speech = build_shape(&t, 1.2, 0.50, 0.0, 0.35, &syllables);
        let loud = build_shape(&t, 1.2, 0.95, 0.85, 0.65, &[0.92; HISTORY_LEN]);

        assert!(!idle.is_empty(), "idle state should show glow and motes");
        assert!(
            speech.ops.len() > idle.ops.len(),
            "syllable peaks ({}) should light more dots than silence ({})",
            speech.ops.len(),
            idle.ops.len()
        );
        assert!(
            loud.ops.len() > speech.ops.len(),
            "full loud wave ({}) should light more dots than sparse syllables ({})",
            loud.ops.len(),
            speech.ops.len()
        );

        // Verify exact vertical symmetry when active (no one-sided Bayer row bias).
        let (mut top_dots, mut bot_dots) = (0usize, 0usize);
        for op in &speech.ops {
            if let rune::shape::Op::Rect { rect, .. } = op {
                let cy = rect[1] + rect[3] * 0.5;
                if cy < WAVE_HEIGHT * 0.5 {
                    top_dots += 1;
                } else {
                    bot_dots += 1;
                }
            }
        }
        assert_eq!(
            top_dots, bot_dots,
            "active wave must be vertically symmetric (top={top_dots}, bot={bot_dots})"
        );
    }
}
