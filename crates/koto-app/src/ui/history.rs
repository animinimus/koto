use rune::{El, TextStyle, col, icon, text};

use crate::app_state::KotoState;
use crate::assets::CLOCK_01;
use crate::ui::floating_panel::floating_card_overlay;

/// Renders the floating History overlay card sized cleanly to the current viewport.
pub fn render(s: &KotoState, win_size: (f32, f32)) -> El {
    let t = &s.theme;
    let card_w = (win_size.0 - 80.0).clamp(420.0, 620.0);
    let card_h = (win_size.1 - 180.0).clamp(260.0, 400.0);

    let body = col()
        .key("history-body")
        .w_full()
        .center()
        .gap(10.0)
        .child(icon(&CLOCK_01, 24.0).color(t.text_dim))
        .child(
            text("No dictations yet")
                .key("history-empty-title")
                .font(TextStyle::new(14.5, 500.0))
                .color(t.text_primary),
        )
        .child(
            text("Completed dictations will appear here once local SQLite history is wired.")
                .key("history-empty-subtitle")
                .w_full()
                .wrap()
                .font(TextStyle::new(12.5, 400.0))
                .color(t.text_muted),
        );

    floating_card_overlay(
        s,
        "history-panel",
        "History",
        "close-history",
        (card_w, card_h),
        body,
    )
}
