use rune::{El, TextStyle, col, row, text};

use crate::app_state::KotoState;
use crate::ui::settings::widgets::{StatusTone, info_badge, status_pill, surface_card};

/// Overlay tab: floating capture pill and Live Active Transcript options.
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
                row()
                    .center_y()
                    .gap(6.0)
                    .child(
                        text("Floating Dictation Pill")
                            .font(TextStyle::new(13.5, 500.0))
                            .color(t.text_primary),
                    )
                    .child(info_badge(
                        "overlay-pill-info",
                        "Always-on-top capture pill that never steals focus from the app you are typing into.",
                        t,
                    )),
            )
            .child(status_pill("Upcoming", StatusTone::Neutral, t)),
    );

    let transcript_card = surface_card(
        "overlay-transcript-card",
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
                        text("Live Active Transcript")
                            .font(TextStyle::new(13.5, 500.0))
                            .color(t.text_primary),
                    )
                    .child(info_badge(
                        "overlay-transcript-info",
                        "Completed pauses lock in as primary text while the active phrase updates live.",
                        t,
                    )),
            )
            .child(status_pill("Upcoming", StatusTone::Neutral, t)),
    );

    col()
        .key("settings-overlay-tab")
        .w_full()
        .gap(12.0)
        .child(overlay_row)
        .child(transcript_card)
}
