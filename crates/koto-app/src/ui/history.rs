use rune::{El, ScrollSpec, TextStyle, Tx, col, el, icon, row, text};

use crate::app_state::KotoState;
use crate::assets::CLOCK_01;
use crate::ui::floating_panel::floating_card_overlay;
use crate::ui::pill::format_duration;

/// Renders the floating History overlay card sized cleanly to the current viewport.
pub fn render(s: &KotoState, win_size: (f32, f32)) -> El {
    let t = &s.theme;
    let card_w = (win_size.0 - 80.0).clamp(420.0, 620.0);
    let card_h = (win_size.1 - 180.0).clamp(260.0, 400.0);

    let body = if s.dictation.recent_entries.is_empty() {
        col()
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
                text("Completed dictations from this session appear here.")
                    .key("history-empty-subtitle")
                    .w_full()
                    .wrap()
                    .font(TextStyle::new(12.5, 400.0))
                    .color(t.text_muted),
            )
    } else {
        let mut list = col().key("history-list").w_full().gap(10.0);
        for (idx, entry) in s.dictation.recent_entries.iter().enumerate() {
            let meta = if entry.model_label.is_empty() {
                format_duration(entry.duration_secs)
            } else {
                format!(
                    "{} · {}",
                    format_duration(entry.duration_secs),
                    entry.model_label
                )
            };
            let copy_text = entry.text.clone();
            let card = col()
                .key(format!("history-entry-{idx}"))
                .w_full()
                .px(14.0)
                .py(12.0)
                .radius(12.0)
                .fill(t.bg_surface)
                .border(1.0, t.border_subtle)
                .gap(8.0)
                .child(
                    text(&entry.text)
                        .w_full()
                        .wrap()
                        .font(TextStyle::new(13.0, 450.0))
                        .color(t.text_primary),
                )
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .justify_between()
                        .child(
                            text(meta)
                                .font(TextStyle::new(11.0, 450.0))
                                .color(t.text_dim),
                        )
                        .child(
                            el().key(format!("history-copy-{idx}"))
                                .role("button")
                                .label("Copy transcript")
                                .focusable(true)
                                .px(9.0)
                                .py(4.0)
                                .radius(999.0)
                                .fill(t.bg_surface)
                                .border(1.0, t.border_subtle)
                                .hover(t.bg_surface_hover)
                                .on_press_tx(move |_: &mut KotoState, tx: &mut Tx| {
                                    tx.copy(copy_text.clone())
                                })
                                .child(
                                    text("Copy")
                                        .font(TextStyle::new(11.0, 500.0))
                                        .color(t.text_muted),
                                ),
                        ),
                );
            list = list.child(card);
        }

        col()
            .key("history-body")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .child(list.shrink_by(0.0))
    };

    floating_card_overlay(
        s,
        "history-panel",
        "History",
        "close-history",
        (card_w, card_h),
        body,
    )
}
