use rune::{El, TextStyle, col, row, text};

use crate::app_state::KotoState;
use crate::ui::settings::widgets::{status_pill, surface_card};

/// Overlay tab: non-activating floating capture pill and Active Transcript layout.
pub fn render(s: &KotoState) -> El {
    let t = &s.theme;

    let overlay_row = surface_card(
        "overlay-preview-card",
        t,
        row()
            .w_full()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(
                        text("Non-Activating Floating Overlay")
                            .font(TextStyle::new(13.5, 500.0))
                            .color(t.text_primary),
                    )
                    .child(
                        text("Always-on-top capture pill + live Active Transcript that never steals focus from the app you are typing into.")
                            .w_full()
                            .wrap()
                            .font(TextStyle::new(12.0, 400.0))
                            .color(t.text_muted),
                    ),
            )
            .child(status_pill("Upcoming", t.accent_primary, t)),
    );

    let transcript_card = surface_card(
        "overlay-transcript-card",
        t,
        col()
            .gap(6.0)
            .child(
                text("Locked Sentences + Live Draft")
                    .font(TextStyle::new(13.5, 500.0))
                    .color(t.text_primary),
            )
            .child(
                text("Completed pauses lock in as primary text while the active phrase updates live, keeping long dictations fast and readable.")
                    .w_full()
                    .wrap()
                    .font(TextStyle::new(12.0, 400.0))
                    .color(t.text_muted),
            ),
    );

    col()
        .key("settings-overlay-tab")
        .w_full()
        .gap(14.0)
        .child(overlay_row)
        .child(transcript_card)
}
