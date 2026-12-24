use std::sync::Arc;

use rune::{
    Align, Color, ConfiguredOverlay, Cx, DisplayTarget, El, KeyPolicy, MaterialParams,
    OverlayInput, OverlayLevel, OverlayOptions, OverlayPlacement, OverlaySpec, ScreenEdge,
    SystemMaterial, TextStyle, col, el, icon, row, text,
};

use crate::assets::CANCEL_01;
use crate::theme::{ThemeTokens, srgb_hex};
use crate::ui::pill_bayer;

pub const PILL_WIDTH: f32 = 232.0;
pub const PILL_HEIGHT: f32 = 42.0;
pub const PILL_EDGE_MARGIN: f32 = 8.0;
/// Transparent padding around the pill so frosted hover tooltips never clip against the overlay edge.
pub const OVERLAY_SIDE_PAD: f32 = 74.0;
pub const OVERLAY_TOP_PAD: f32 = 42.0;
pub const OVERLAY_WIDTH: f32 = PILL_WIDTH + OVERLAY_SIDE_PAD * 2.0;
pub const OVERLAY_HEIGHT: f32 = PILL_HEIGHT + OVERLAY_TOP_PAD;

/// Callbacks dispatched back to `KotoState` when the user clicks the non-activating pill.
#[derive(Clone)]
pub struct PillActions {
    pub on_end: Arc<dyn Fn() + Send + Sync>,
    pub on_cancel: Arc<dyn Fn() + Send + Sync>,
}

/// Live UI state rendered inside the standalone non-activating floating dictation pill.
pub struct PillOverlayState {
    pub theme: ThemeTokens,
    pub auto_paste: bool,
    pub elapsed_secs: u64,
    pub energy: f32,
    pub aggression: f32,
    pub centroid: f32,
    pub phase: f32,
    pub history: [f32; pill_bayer::HISTORY_LEN],
    pub last_sample_phase: f32,
    pub pill_hovered: bool,
    pub cancel_hovered: bool,
    pub end_hovered: bool,
    pub actions: Option<PillActions>,
}

impl Default for PillOverlayState {
    fn default() -> Self {
        Self {
            theme: ThemeTokens::dark(),
            auto_paste: true,
            elapsed_secs: 0,
            energy: 0.0,
            aggression: 0.0,
            centroid: 0.25,
            phase: 0.0,
            history: [0.0; pill_bayer::HISTORY_LEN],
            last_sample_phase: 0.0,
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

    pub fn reset_wave(&mut self, phase: f32) {
        self.history = [0.0; pill_bayer::HISTORY_LEN];
        self.last_sample_phase = phase;
    }

    /// Scrolls the real-time voice amplitude history left (~2.1s window across 81 columns).
    /// Zero synthetic oscillation — every peak and pause reflects actual microphone dynamics.
    pub fn push_wave_sample(&mut self, phase: f32, peak: f32) {
        const SAMPLE_INTERVAL_SECS: f32 = 0.026;
        let sample = peak.clamp(0.0, 1.0);
        if phase < self.last_sample_phase {
            self.last_sample_phase = phase;
        }
        if phase - self.last_sample_phase >= SAMPLE_INTERVAL_SECS {
            self.last_sample_phase = phase;
            self.history.rotate_left(1);
            self.history[pill_bayer::HISTORY_LEN - 1] = sample;
        } else {
            // Fast attack / crisp release inside the active bucket so peaks and troughs stay vivid.
            let tail = &mut self.history[pill_bayer::HISTORY_LEN - 1];
            let weight = if sample > *tail { 0.72 } else { 0.58 };
            *tail += (sample - *tail) * weight;
        }
    }

    fn active_tooltip(&self) -> Option<&'static str> {
        if self.cancel_hovered {
            Some("Cancel dictation")
        } else if self.end_hovered {
            Some(end_button_tooltip(self.auto_paste))
        } else {
            None
        }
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

/// Tooltip label shown when hovering the "Click to end" button, reflecting effective paste behavior.
pub fn end_button_tooltip(auto_paste: bool) -> &'static str {
    if auto_paste {
        "Click to end dictation and auto-paste"
    } else {
        "Click to end dictation and copy to clipboard"
    }
}

fn glass_params(
    t: &ThemeTokens,
    tint_opacity_dark: f32,
    tint_opacity_light: f32,
) -> (Color, MaterialParams) {
    let tint_rgb = if t.dark {
        srgb_hex(0x121318, 1.0)
    } else {
        srgb_hex(0xFAFAFC, 1.0)
    };
    let params = MaterialParams::new()
        .tint(tint_rgb)
        .tint_opacity(if t.dark {
            tint_opacity_dark
        } else {
            tint_opacity_light
        })
        .luminosity_opacity(if t.dark { 0.68 } else { 0.78 })
        .saturation(1.4);
    (tint_rgb, params)
}

fn frosted_tooltip(label: &'static str, t: &ThemeTokens) -> El {
    let (tint_rgb, material_params) = glass_params(t, 0.58, 0.64);
    let fill = tint_rgb.alpha(if t.dark { 0.52 } else { 0.62 });
    let highlight = el()
        .pin(Some(10.0), Some(0.0), Some(10.0), None)
        .h(1.0)
        .fill(t.glass_highlight);

    el().key("pill-tooltip")
        .role("tooltip")
        .px(11.0)
        .py(5.0)
        .radius(8.0)
        .fill(fill)
        .system_material_with(SystemMaterial::Popover, material_params)
        .border(1.0, t.border_strong)
        .shadow(4.0, 14.0, Color::BLACK.alpha(0.32))
        .child(highlight)
        .child(
            text(label)
                .key("pill-tooltip-text")
                .font(TextStyle::new(11.5, 500.0))
                .color(t.text_primary),
        )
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
    let (tint_rgb, material_params) = glass_params(t, 0.45, 0.54);
    let pill_tint = tint_rgb.alpha(if t.dark { 0.34 } else { 0.42 });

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
            .pl(16.0)
            .pr(16.0)
            .center_y()
            .gap(12.0)
            .child(timer_with_dot(t, s.phase, timer_str))
            .child(pill_bayer::render(
                t,
                s.phase,
                s.energy,
                s.aggression,
                s.centroid,
                &s.history,
            ))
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
            .child(
                icon(&CANCEL_01, 12.0)
                    .key("pill-cancel-icon")
                    .color(cancel_fg),
            );

        let end_pill = el()
            .key("pill-end-btn")
            .hit()
            .role("button")
            .label(end_button_tooltip(s.auto_paste))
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

        // `px(4.0)` inside the pill's 1px border yields 5px inset matching `(42 - 32) / 2 = 5px`.
        row()
            .key("pill-hover-row")
            .w_full()
            .h_full()
            .px(4.0)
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

    let mut root = col()
        .key("pill-overlay-root")
        .w(OVERLAY_WIDTH)
        .h(OVERLAY_HEIGHT)
        .center()
        .justify_end()
        .gap(7.0);

    if let Some(tip) = s.active_tooltip() {
        root = root.child(frosted_tooltip(tip, t));
    }

    root.child(pill)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn pill_renders_rest_and_concentric_hover_actions_with_centered_x_and_frosted_tooltips() {
        let ended = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::new(AtomicBool::new(false));
        let ended_flag = Arc::clone(&ended);
        let cancelled_flag = Arc::clone(&cancelled);

        let state = PillOverlayState {
            elapsed_secs: 14,
            energy: 0.72,
            auto_paste: true,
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
        assert!(rt.find("pill-tooltip").is_none());

        // Hovering the pill reveals the concentric X circle and Click-to-end pill.
        let (px, py) = rt.find("pill-body").unwrap();
        rt.pointer_move(px, py);
        rt.frame(1.0 / 60.0);
        assert!(rt.find("pill-hover-row").is_some());
        assert!(rt.find("pill-cancel-btn").is_some());
        assert!(rt.find("pill-end-btn").is_some());

        // Verify the X icon sits centered inside `pill-cancel-btn` on both axes.
        let (bcx, bcy) = rt.find("pill-cancel-btn").unwrap();
        let (icx, icy) = rt.find("pill-cancel-icon").unwrap();
        assert!(
            (bcx - icx).abs() <= 0.01,
            "X icon off-center horizontally: btn={bcx}, icon={icx}"
        );
        assert!(
            (bcy - icy).abs() <= 0.01,
            "X icon off-center vertically: btn={bcy}, icon={icy}"
        );

        // Hovering cancel shows the frosted tooltip with "Cancel dictation".
        rt.pointer_move(bcx, bcy);
        rt.frame(1.0 / 60.0);
        let cancel_tip = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("pill-tooltip-text"))
            .and_then(|e| e.text);
        assert_eq!(cancel_tip.as_deref(), Some("Cancel dictation"));

        // Hovering Click-to-end shows state-dependent frosted tooltip text.
        let (ex, ey) = rt.find("pill-end-btn").unwrap();
        rt.pointer_move(ex, ey);
        rt.frame(1.0 / 60.0);
        let end_tip_paste = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("pill-tooltip-text"))
            .and_then(|e| e.text);
        assert_eq!(
            end_tip_paste.as_deref(),
            Some("Click to end dictation and auto-paste")
        );

        rt.update(|s, _| s.auto_paste = false);
        rt.frame(1.0 / 60.0);
        let end_tip_copy = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("pill-tooltip-text"))
            .and_then(|e| e.text);
        assert_eq!(
            end_tip_copy.as_deref(),
            Some("Click to end dictation and copy to clipboard")
        );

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
