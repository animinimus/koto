use rune::{Color, El, Key, Mods, TextStyle, Transition, col, el, icon, row, text};

use crate::app_state::KotoState;
use crate::assets::CANCEL_01;

/// Shared floating frosted-glass card + scrim rendered inside Koto's main window.
pub fn floating_card_overlay(
    s: &KotoState,
    card_key: &'static str,
    title: &'static str,
    close_key: &'static str,
    size: (f32, f32),
    body: El,
) -> El {
    floating_card_overlay_with_modal(s, card_key, title, close_key, size, body, None)
}

/// Floating frosted-glass card + scrim with an optional inner modal overlay that blurs card contents.
pub fn floating_card_overlay_with_modal(
    s: &KotoState,
    card_key: &'static str,
    title: &'static str,
    close_key: &'static str,
    size: (f32, f32),
    body: El,
    modal_overlay: Option<El>,
) -> El {
    let t = &s.theme;
    let has_modal = modal_overlay.is_some();

    let top_highlight = el()
        .key(format!("{card_key}-highlight"))
        .pin(Some(18.0), Some(0.0), Some(18.0), None)
        .h(1.0)
        .fill(t.glass_highlight);

    let close_btn = el()
        .key(close_key)
        .role("button")
        .label("Close")
        .size(28.0, 28.0)
        .radius(8.0)
        .center()
        .hover(t.bg_surface_hover)
        .press(t.bg_surface)
        .on_press(KotoState::close_panel)
        .child(icon(&CANCEL_01, 14.0).color(t.text_muted));

    let header = row()
        .key(format!("{card_key}-header"))
        .w_full()
        .center_y()
        .justify_between()
        .child(
            text(title)
                .key(format!("{card_key}-title"))
                .font(TextStyle::new(16.0, 600.0))
                .color(t.text_primary),
        )
        .child(close_btn);

    let mut content_layer = col()
        .key(format!("{card_key}-inner"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(14.0)
        .child(header)
        .child(body.grow(1.0).min_h(0.0));

    if has_modal {
        content_layer = content_layer.blur(6.0);
    }

    let mut card = col()
        .key(card_key)
        .role("dialog")
        .label(title)
        .modal(true, KotoState::close_panel)
        .on_key_preview(move |s: &mut KotoState, ev, tx| {
            if ev.mods == Mods::default()
                && matches!(&ev.key, Key::Text(t) if t == " ")
                && !s.safe_mode_override_confirm_open
                && tx.focused().is_none_or(|k| k == card_key)
            {
                s.handle_space_key_down();
                true
            } else {
                false
            }
        })
        .transition(Transition::none())
        .size(size.0, size.1)
        .padding(22.0)
        .radius(16.0)
        .backdrop_blur(24.0)
        .fill(t.bg_glass_elevated)
        .border(1.0, t.border_strong)
        .shadow(12.0, 36.0, Color::BLACK.alpha(0.46))
        .child(top_highlight)
        .child(content_layer);

    if let Some(overlay) = modal_overlay {
        card = card.child(overlay);
    }

    el().key("panel-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .pb(72.0)
        .center()
        .transition(Transition::none())
        .instant_entrances()
        .fill(Color::BLACK.alpha(0.20))
        .on_background_press(KotoState::close_panel)
        .child(card)
}
