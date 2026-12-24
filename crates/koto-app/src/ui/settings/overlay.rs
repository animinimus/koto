use rune::{El, TextStyle, col, el, icon, row, text};

use crate::app_state::KotoState;
use crate::assets::{LOCK_01, LOCK_OPEN};
use crate::ui::settings::widgets::{info_badge, pill_button, surface_card, toggle_switch};

fn lock_segment(
    key: &'static str,
    label: &'static str,
    svg: &'static rune::Icon,
    active: bool,
    t: &crate::theme::ThemeTokens,
    on_press: fn(&mut KotoState),
) -> El {
    let (fill, border, fg) = if active {
        (t.accent_soft, t.accent_primary.alpha(0.65), t.text_primary)
    } else {
        (
            rune::Color::TRANSPARENT,
            rune::Color::TRANSPARENT,
            t.text_muted,
        )
    };

    el().key(key)
        .role("button")
        .label(label)
        .checked(active)
        .focusable(true)
        .h(24.0)
        .px(10.0)
        .radius(6.0)
        .fill(fill)
        .border(1.0, border)
        .hover(t.bg_surface_hover)
        .press(t.bg_surface)
        .center()
        .on_press(on_press)
        .child(
            row()
                .center_y()
                .gap(5.0)
                .child(icon(svg, 12.0).color(fg))
                .child(
                    text(label)
                        .font(TextStyle::new(12.0, if active { 500.0 } else { 450.0 }).lh(14.0))
                        .color(fg),
                ),
        )
}

/// Overlay tab: floating dictation pill and flat Live Active Transcript controls.
pub fn render(s: &KotoState) -> El {
    let t = &s.theme;

    let pill_card = surface_card(
        "overlay-preview-card",
        t,
        row()
            .w_full()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                row()
                    .center_y()
                    .gap(6.0)
                    .child(
                        text("Floating Dictation Pill")
                            .key("overlay-pill-label")
                            .font(TextStyle::new(13.5, 500.0).lh(18.0))
                            .color(t.text_primary),
                    )
                    .child(info_badge(
                        "overlay-pill-info",
                        "Always-on-top capture pill that never steals focus from the app you are typing into.",
                        t,
                    )),
            )
            .child(toggle_switch(
                "overlay-pill-toggle",
                "Floating Dictation Pill",
                s.app_settings.show_pill,
                t,
                |s: &mut KotoState| s.set_show_pill(!s.app_settings.show_pill),
            )),
    );

    let section_header = row()
        .key("overlay-transcript-header")
        .w_full()
        .pt(6.0)
        .center_y()
        .justify_between()
        .gap(12.0)
        .child(
            text("Live Active Transcript")
                .key("overlay-transcript-heading")
                .font(TextStyle::new(14.0, 600.0).lh(18.0))
                .color(t.text_primary),
        )
        .child(pill_button(
            "overlay-transcript-reset",
            "Reset Position",
            false,
            t,
            |s: &mut KotoState| s.reset_transcript_position(),
        ));

    let show_transcript_card = surface_card(
        "overlay-transcript-show-card",
        t,
        row()
            .w_full()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                row()
                    .center_y()
                    .gap(6.0)
                    .child(
                        text("Show Transcript")
                            .key("overlay-transcript-show-label")
                            .font(TextStyle::new(13.5, 500.0).lh(18.0))
                            .color(t.text_primary),
                    )
                    .child(info_badge(
                        "overlay-transcript-show-info",
                        "Floating frosted transcript window that scrolls as you dictate.",
                        t,
                    )),
            )
            .child(toggle_switch(
                "overlay-transcript-toggle",
                "Show Transcript",
                s.app_settings.show_transcript,
                t,
                |s: &mut KotoState| s.set_show_transcript(!s.app_settings.show_transcript),
            )),
    );

    let locked = s.app_settings.transcript_locked;
    let position_card = surface_card(
        "overlay-transcript-position-card",
        t,
        row()
            .w_full()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                row()
                    .center_y()
                    .gap(6.0)
                    .child(
                        text("Window Position")
                            .key("overlay-transcript-position-label")
                            .font(TextStyle::new(13.5, 500.0).lh(18.0))
                            .color(t.text_primary),
                    )
                    .child(info_badge(
                        "overlay-transcript-position-info",
                        "Locked lets clicks pass through. Unlocked lets you drag, scroll, and resize from the bottom-right corner.",
                        t,
                    )),
            )
            .child(
                row()
                    .padding(3.0)
                    .gap(2.0)
                    .radius(8.0)
                    .fill(t.bg_cutout)
                    .border(1.0, t.border_subtle)
                    .center_y()
                    .child(lock_segment(
                        "transcript-lock-btn",
                        "Locked",
                        &LOCK_01,
                        locked,
                        t,
                        |s: &mut KotoState| s.set_transcript_locked(true),
                    ))
                    .child(lock_segment(
                        "transcript-unlock-btn",
                        "Unlocked",
                        &LOCK_OPEN,
                        !locked,
                        t,
                        |s: &mut KotoState| s.set_transcript_locked(false),
                    )),
            ),
    );

    let step_btn = |key: &'static str, sym: &'static str, action: fn(&mut KotoState)| {
        el().key(key)
            .role("button")
            .label(sym)
            .size(26.0, 26.0)
            .radius(7.0)
            .center()
            .fill(t.bg_surface)
            .border(1.0, t.border_subtle)
            .hover(t.bg_surface_hover)
            .press(t.bg_surface)
            .on_press(action)
            .child(
                text(sym)
                    .font(TextStyle::new(13.5, 500.0).lh(14.0))
                    .color(t.text_primary),
            )
    };

    let linger_card = surface_card(
        "overlay-transcript-linger-card",
        t,
        row()
            .w_full()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                row()
                    .center_y()
                    .gap(6.0)
                    .child(
                        text("Linger Duration")
                            .key("overlay-transcript-linger-label")
                            .font(TextStyle::new(13.5, 500.0).lh(18.0))
                            .color(t.text_primary),
                    )
                    .child(info_badge(
                        "overlay-transcript-linger-info",
                        "How long the transcript stays visible after dictation stops before hiding.",
                        t,
                    )),
            )
            .child(
                row()
                    .center_y()
                    .gap(10.0)
                    .child(step_btn("linger-dec", "−", |s: &mut KotoState| {
                        s.adjust_transcript_linger(-1)
                    }))
                    .child(
                        el().w(36.0).center().child(
                            text(format!("{}s", s.app_settings.transcript_linger_secs))
                                .key("linger-value")
                                .font(TextStyle::new(12.0, 500.0).lh(14.0))
                                .color(t.text_muted),
                        ),
                    )
                    .child(step_btn("linger-inc", "+", |s: &mut KotoState| {
                        s.adjust_transcript_linger(1)
                    })),
            ),
    );

    col()
        .key("settings-overlay-tab")
        .w_full()
        .gap(12.0)
        .child(pill_card)
        .child(section_header)
        .child(show_transcript_card)
        .child(position_card)
        .child(linger_card)
}

#[cfg(test)]
mod tests {
    use crate::app_state::{ActivePanel, KotoState, SettingsTab};
    use crate::ui::view;
    use rune::{Env, Runtime};

    #[test]
    fn overlay_tab_toggles_pill_and_transcript_controls_with_aligned_badges() {
        let mut state = KotoState::new();
        state.active_panel = ActivePanel::Settings;
        state.settings_tab = SettingsTab::Overlay;

        let mut rt = Runtime::new(state, view, (960.0, 640.0), Env::new(true, 1.0));
        rt.frame(0.0);

        // Toggle Floating Dictation Pill off and back on.
        assert!(rt.state.app_settings.show_pill);
        let (tx, ty) = rt.find("overlay-pill-toggle").unwrap();
        rt.pointer_down(tx, ty);
        rt.pointer_up(tx, ty);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.app_settings.show_pill);

        let (tx, ty) = rt.find("overlay-pill-toggle").unwrap();
        rt.pointer_down(tx, ty);
        rt.pointer_up(tx, ty);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.app_settings.show_pill);

        // Verify the info glyph is centered and vertically aligned with label and toggle.
        let (bx, by) = rt.find("overlay-pill-info").unwrap();
        let (ix, iy) = rt.find("overlay-pill-info-icon").unwrap();
        let (_, ly) = rt.find("overlay-pill-label").unwrap();
        let (_, card_y) = rt.find("overlay-preview-card").unwrap();
        assert!((bx - ix).abs() <= 0.01);
        assert!((by - iy).abs() <= 0.01);
        assert!(
            (by - ly).abs() <= 0.5 && (ty - ly).abs() <= 0.5 && (card_y - ly).abs() <= 0.5,
            "overlay card elements misaligned vertically"
        );

        // Live Active Transcript flat controls work cleanly.
        assert!(rt.state.app_settings.show_transcript);
        let (sx, sy) = rt.find("overlay-transcript-toggle").unwrap();
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.app_settings.show_transcript);

        // Switch Window Position to Unlocked and back to Locked.
        let (ux, uy) = rt.find("transcript-unlock-btn").unwrap();
        rt.pointer_down(ux, uy);
        rt.pointer_up(ux, uy);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.app_settings.transcript_locked);

        let (lx, ly_btn) = rt.find("transcript-lock-btn").unwrap();
        rt.pointer_down(lx, ly_btn);
        rt.pointer_up(lx, ly_btn);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.app_settings.transcript_locked);

        // Stepper adjusts linger duration.
        assert_eq!(rt.state.app_settings.transcript_linger_secs, 3);
        let (inc_x, inc_y) = rt.find("linger-inc").unwrap();
        rt.pointer_down(inc_x, inc_y);
        rt.pointer_up(inc_x, inc_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.app_settings.transcript_linger_secs, 4);

        let (dec_x, dec_y) = rt.find("linger-dec").unwrap();
        rt.pointer_down(dec_x, dec_y);
        rt.pointer_up(dec_x, dec_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.app_settings.transcript_linger_secs, 3);

        let badge = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("overlay-pill-info"))
            .unwrap();
        assert!(badge.help.is_some());
    }
}
