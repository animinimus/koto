use std::sync::Arc;

use rune::{
    Align, Color, ConfiguredOverlay, Cx, DisplayTarget, El, KeyPolicy, MaterialParams,
    OverlayInput, OverlayLevel, OverlayOptions, OverlayPlacement, OverlaySpec, ScreenEdge,
    SystemMaterial, TextStyle, col, el, icon, row, text,
};

use crate::assets::CANCEL_01;
use crate::dither::BAYER_8X8;
use crate::theme::{ThemeTokens, srgb_hex};

pub const PILL_WIDTH: f32 = 232.0;
pub const PILL_HEIGHT: f32 = 42.0;
pub const PILL_EDGE_MARGIN: f32 = 8.0;
pub const OVERLAY_WIDTH: f32 = PILL_WIDTH;
pub const OVERLAY_HEIGHT: f32 = PILL_HEIGHT;

/// Callbacks dispatched back to `KotoState` when the user clicks the non-activating pill.
#[derive(Clone)]
pub struct PillActions {
    pub on_end: Arc<dyn Fn() + Send + Sync>,
    pub on_cancel: Arc<dyn Fn() + Send + Sync>,
}

/// Live UI state rendered inside the standalone non-activating floating dictation pill.
pub struct PillOverlayState {
    pub theme: ThemeTokens,
    pub elapsed_secs: u64,
    pub energy: f32,
    pub aggression: f32,
    pub centroid: f32,
    pub phase: f32,
    pub bands: [f32; 4],
    pub pill_hovered: bool,
    pub cancel_hovered: bool,
    pub end_hovered: bool,
    pub actions: Option<PillActions>,
}

impl Default for PillOverlayState {
    fn default() -> Self {
        Self {
            theme: ThemeTokens::dark(),
            elapsed_secs: 0,
            energy: 0.0,
            aggression: 0.0,
            centroid: 0.25,
            phase: 0.0,
            bands: [0.0; 4],
            pill_hovered: false,
            cancel_hovered: false,
            end_hovered: false,
            actions: None,
        }
    }
}

impl PillOverlayState {
    pub fn with_actions(actions: PillActions) -> Self {
        Self {
            actions: Some(actions),
            ..Self::default()
        }
    }

    pub fn is_any_hovered(&self) -> bool {
        self.pill_hovered || self.cancel_hovered || self.end_hovered
    }

    pub fn reset_hover(&mut self) {
        self.pill_hovered = false;
        self.cancel_hovered = false;
        self.end_hovered = false;
    }

    fn trigger_end(&mut self) {
        if let Some(actions) = &self.actions {
            (actions.on_end)();
        }
    }

    fn trigger_cancel(&mut self) {
        if let Some(actions) = &self.actions {
            (actions.on_cancel)();
        }
    }
}

/// Builds the non-activating always-on-top Rune overlay spec anchored centered above the taskbar.
pub fn configured_overlay() -> ConfiguredOverlay<PillOverlayState> {
    let options = OverlayOptions {
        placement: Some(OverlayPlacement::Edge {
            edge: ScreenEdge::Bottom,
            margin: PILL_EDGE_MARGIN,
            align: Align::Center,
            inset: 0.0,
        }),
        display: DisplayTarget::Primary,
        level: OverlayLevel::AboveOverlays,
        keys: KeyPolicy::None,
        input: OverlayInput::Regions,
        prewarm: true,
        ..Default::default()
    };

    OverlaySpec::new("koto-dictation-pill", (OVERLAY_WIDTH, OVERLAY_HEIGHT), view)
        .options(options)
        .srgb_blend(true)
}

pub fn format_duration(secs: u64) -> String {
    let mins = secs / 60;
    let rem = secs % 60;
    format!("{mins}:{rem:02}")
}

fn mix_color(a: Color, b: Color, t: f32) -> Color {
    let u = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * u,
        g: a.g + (b.g - a.g) * u,
        b: a.b + (b.b - a.b) * u,
        a: a.a + (b.a - a.a) * u,
    }
}

fn recording_dot(t: &ThemeTokens, phase: f32) -> El {
    let pulse = ((phase * 2.6).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
    let base_red = if t.dark {
        srgb_hex(0xF05252, 1.0)
    } else {
        srgb_hex(0xDC3535, 1.0)
    };
    let dot_color = base_red.alpha(0.76 + 0.24 * pulse);
    let halo_color = base_red.alpha(if t.dark {
        0.12 + 0.22 * pulse
    } else {
        0.10 + 0.18 * pulse
    });
    let halo_size = 11.5 + 3.5 * pulse;

    el().w(15.0).h(15.0).center().child(
        el().w(halo_size)
            .h(halo_size)
            .radius(999.0)
            .center()
            .fill(halo_color)
            .child(el().w(7.5).h(7.5).radius(999.0).fill(dot_color)),
    )
}

fn sample_chladni_color(centroid: f32, t: &ThemeTokens) -> Color {
    let idx_f = centroid.clamp(0.0, 1.0) * (t.chladni_palette.len() - 1) as f32;
    let i0 = (idx_f.floor() as usize).min(t.chladni_palette.len() - 2);
    let frac = (idx_f - i0 as f32).clamp(0.0, 1.0);
    mix_color(t.chladni_palette[i0], t.chladni_palette[i0 + 1], frac)
}

/// Renders an 8×8 Ordered Bayer waveform: flat when silent, multi-band voice-reactive on speech.
fn bayer_mini_wave(s: &PillOverlayState) -> El {
    let t = &s.theme;
    let w = 130.0_f32;
    let h = 24.0_f32;
    let pitch = 2.5_f32;
    let dot_size = 1.9_f32;
    let cols = (w / pitch).floor() as usize;
    let rows = (h / pitch).floor() as usize;

    let gate = |v: f32| ((v - 0.03) / 0.97).clamp(0.0, 1.0);
    let b0 = gate(s.bands[0]).powf(0.72);
    let b1 = gate(s.bands[1]).powf(0.68);
    let b2 = gate(s.bands[2]).powf(0.68);
    let b3 = gate(s.bands[3]).powf(0.72);
    let active = gate(s.energy)
        .powf(0.65)
        .max(b0 * 0.45 + b1 * 0.70 + b2 * 0.70 + b3 * 0.45)
        .clamp(0.0, 1.0);
    let aggr = s.aggression.clamp(0.0, 1.0) * active;
    let pattern_color = sample_chladni_color(s.centroid, t);

    let mut container = el().key("pill-bayer-wave").w(w).h(h);
    for gy in 0..rows {
        let y_norm = ((gy as f32 + 0.5) / rows.max(1) as f32) * 2.0 - 1.0;
        let bayer_row = &BAYER_8X8[gy & 7];

        for gx in 0..cols {
            let x_norm = ((gx as f32 + 0.5) / cols.max(1) as f32) * 2.0 - 1.0;
            let abs_x = x_norm.abs();
            let env = (1.0 - x_norm.powi(4)).max(0.0);

            // Map spatial zones to vocal FFT bands + symmetric standing harmonic modulation.
            let local_band = if abs_x < 0.25 {
                b1 * 0.70 + b0 * 0.40
            } else if abs_x < 0.55 {
                b2 * 0.75 + b1 * 0.35
            } else if abs_x < 0.80 {
                b0 * 0.55 + b2 * 0.45
            } else {
                b3 * 0.85 + b2 * 0.25
            };
            let local_drive = (active * 0.45 + local_band * 0.80).clamp(0.0, 1.0) * env;

            let m0 = (x_norm * 3.2).cos() * (s.phase * 7.0).sin() * b0;
            let m1 = (x_norm * 6.8).sin() * (s.phase * 10.5).cos() * b1;
            let m2 = (x_norm * 11.4).cos() * (s.phase * 14.0).sin() * b2;
            let m3 = (x_norm * 16.5).sin() * (s.phase * 18.0).cos() * b3;
            let wave = (m0 * 0.52 + m1 * 0.46 + m2 * 0.38 + m3 * 0.28) * env;

            let dist = (y_norm - wave).abs();
            let sharpness = 15.0 - 11.8 * local_drive;
            let band = (-dist * dist * sharpness).exp();
            let lum = (band * (0.28 + 0.72 * env) * (0.36 + 0.64 * local_drive)).clamp(0.0, 1.0);

            let threshold = (bayer_row[gx & 7] as f32 + 0.5) / 64.0;
            if lum <= threshold {
                continue;
            }

            let active_tint = mix_color(t.dither_highlight, pattern_color, 0.72);
            let peak_tint = mix_color(active_tint, t.dither_yell, aggr * 0.68);
            let mut dot_color = mix_color(
                t.dither_cool,
                peak_tint,
                (local_drive * 0.94).clamp(0.0, 1.0),
            );
            dot_color.a = (0.42 + lum * 0.50).clamp(0.0, 0.92);

            let px_x = gx as f32 * pitch;
            let px_y = gy as f32 * pitch;
            container = container.child(
                el().pin(Some(px_x), Some(px_y), None, None)
                    .w(dot_size)
                    .h(dot_size)
                    .fill(dot_color),
            );
        }
    }

    container
}

fn timer_with_dot(t: &ThemeTokens, phase: f32, timer_str: String) -> El {
    row()
        .w(54.0)
        .center_y()
        .gap(5.0)
        .child(recording_dot(t, phase))
        .child(
            el().w(34.0).center_y().child(
                text(timer_str)
                    .key("pill-timer")
                    .font(TextStyle {
                        features: "'tnum' 1",
                        ..TextStyle::new(12.5, 500.0)
                    })
                    .color(t.text_primary),
            ),
        )
}

pub fn view(s: &PillOverlayState, _: &mut Cx<PillOverlayState>) -> El {
    let t = &s.theme;
    let timer_str = format_duration(s.elapsed_secs);

    let tint_rgb = if t.dark {
        srgb_hex(0x121318, 1.0)
    } else {
        srgb_hex(0xFAFAFC, 1.0)
    };
    let pill_tint = tint_rgb.alpha(if t.dark { 0.34 } else { 0.42 });
    let material_params = MaterialParams::new()
        .tint(tint_rgb)
        .tint_opacity(if t.dark { 0.45 } else { 0.54 })
        .luminosity_opacity(if t.dark { 0.62 } else { 0.72 })
        .saturation(1.4);

    let highlight = el()
        .pin(Some(18.0), Some(0.0), Some(18.0), None)
        .h(1.0)
        .fill(t.glass_highlight);

    let hovered = s.is_any_hovered();

    let inner = if !hovered {
        row()
            .key("pill-rest-row")
            .w_full()
            .h_full()
            .pl(17.0)
            .pr(18.0)
            .center_y()
            .gap(12.0)
            .child(timer_with_dot(t, s.phase, timer_str))
            .child(bayer_mini_wave(s))
    } else {
        let cancel_bg = if s.cancel_hovered {
            if t.dark {
                srgb_hex(0xE85A52, 0.22)
            } else {
                srgb_hex(0xDC3535, 0.14)
            }
        } else {
            t.bg_surface
        };
        let cancel_border = if s.cancel_hovered {
            if t.dark {
                srgb_hex(0xF0716A, 0.50)
            } else {
                srgb_hex(0xDC3535, 0.35)
            }
        } else {
            t.border_subtle
        };
        let cancel_fg = if s.cancel_hovered {
            if t.dark {
                srgb_hex(0xFF8B85, 1.0)
            } else {
                srgb_hex(0xC82828, 1.0)
            }
        } else {
            t.text_muted
        };

        let end_bg = if s.end_hovered {
            t.bg_surface_hover
        } else {
            t.bg_surface
        };
        let end_border = if s.end_hovered {
            t.border_strong
        } else {
            t.border_subtle
        };
        let end_fg = if s.end_hovered {
            t.text_primary
        } else {
            t.text_muted
        };

        let cancel_circle = el()
            .key("pill-cancel-btn")
            .hit()
            .role("button")
            .label("Cancel dictation")
            .w(32.0)
            .h(32.0)
            .radius(999.0)
            .center()
            .fill(cancel_bg)
            .border(1.0, cancel_border)
            .on_hover_change(|s: &mut PillOverlayState, over, _| s.cancel_hovered = over)
            .on_press(|s: &mut PillOverlayState| s.trigger_cancel())
            .child(icon(&CANCEL_01, 13.0).color(cancel_fg));

        let end_pill = el()
            .key("pill-end-btn")
            .hit()
            .role("button")
            .label("End dictation")
            .grow(1.0)
            .min_w(0.0)
            .h(32.0)
            .radius(999.0)
            .center()
            .fill(end_bg)
            .border(1.0, end_border)
            .on_hover_change(|s: &mut PillOverlayState, over, _| s.end_hovered = over)
            .on_press(|s: &mut PillOverlayState| s.trigger_end())
            .child(
                text("Click to end")
                    .font(TextStyle::new(12.0, 500.0))
                    .color(end_fg),
            );

        row()
            .key("pill-hover-row")
            .w_full()
            .h_full()
            .px(5.0)
            .center_y()
            .gap(7.0)
            .child(cancel_circle)
            .child(timer_with_dot(t, s.phase, timer_str))
            .child(end_pill)
    };

    let pill = el()
        .key("pill-body")
        .hit()
        .w(PILL_WIDTH)
        .h(PILL_HEIGHT)
        .radius(999.0)
        .fill(pill_tint)
        .system_material_with(SystemMaterial::Popover, material_params)
        .border(1.0, t.border_strong)
        .on_hover_change(|s: &mut PillOverlayState, over, _| s.pill_hovered = over)
        .child(highlight)
        .child(inner);

    col()
        .key("pill-overlay-root")
        .w(OVERLAY_WIDTH)
        .h(OVERLAY_HEIGHT)
        .child(pill)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn pill_renders_rest_and_concentric_hover_actions() {
        let ended = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::new(AtomicBool::new(false));
        let ended_flag = Arc::clone(&ended);
        let cancelled_flag = Arc::clone(&cancelled);

        let state = PillOverlayState {
            elapsed_secs: 14,
            energy: 0.72,
            actions: Some(PillActions {
                on_end: Arc::new(move || ended_flag.store(true, Ordering::SeqCst)),
                on_cancel: Arc::new(move || cancelled_flag.store(true, Ordering::SeqCst)),
            }),
            ..PillOverlayState::default()
        };

        let mut rt = Runtime::new(
            state,
            view,
            (OVERLAY_WIDTH, OVERLAY_HEIGHT),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);

        assert!(rt.find("pill-rest-row").is_some());
        assert!(rt.find("pill-bayer-wave").is_some());
        assert!(rt.find("pill-timer").is_some());
        assert!(rt.find("pill-cancel-btn").is_none());

        // Hovering the pill reveals the concentric X circle and Click-to-end pill.
        let (px, py) = rt.find("pill-body").unwrap();
        rt.pointer_move(px, py);
        rt.frame(1.0 / 60.0);
        assert!(rt.find("pill-hover-row").is_some());
        assert!(rt.find("pill-cancel-btn").is_some());
        assert!(rt.find("pill-end-btn").is_some());

        let (ex, ey) = rt.find("pill-end-btn").unwrap();
        rt.pointer_down(ex, ey);
        rt.pointer_up(ex, ey);
        rt.frame(1.0 / 60.0);
        assert!(ended.load(Ordering::SeqCst));

        // Re-hover and click the left concentric X cancel circle.
        rt.pointer_move(px, py);
        rt.frame(1.0 / 60.0);
        let (cx, cy) = rt.find("pill-cancel-btn").unwrap();
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(1.0 / 60.0);
        assert!(cancelled.load(Ordering::SeqCst));
    }
}
