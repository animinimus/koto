use rune::{Color, El, TextStyle, Tx, col, el, row, text};

use crate::app_state::KotoState;
use crate::theme::ThemeTokens;

/// Shared horizontal stepper row (`−` / value / `+`) for numeric settings.
pub fn stepper_row(
    id_prefix: &'static str,
    label: &'static str,
    value_text: String,
    theme: &ThemeTokens,
    on_dec: fn(&mut KotoState),
    on_inc: fn(&mut KotoState),
) -> El {
    let btn = |key: String, sym: &'static str, action: fn(&mut KotoState)| {
        el().key(key)
            .role("button")
            .label(sym)
            .size(26.0, 26.0)
            .radius(7.0)
            .center()
            .fill(theme.bg_surface)
            .border(1.0, theme.border_subtle)
            .hover(theme.bg_surface_hover)
            .press(theme.bg_surface)
            .on_press(action)
            .child(
                text(sym)
                    .font(TextStyle::new(13.5, 500.0))
                    .color(theme.text_primary),
            )
    };

    row()
        .key(format!("{id_prefix}-row"))
        .w_full()
        .py(4.0)
        .center_y()
        .justify_between()
        .child(
            text(label)
                .font(TextStyle::new(13.5, 450.0))
                .color(theme.text_primary),
        )
        .child(
            row()
                .center_y()
                .gap(10.0)
                .child(btn(format!("{id_prefix}-dec"), "−", on_dec))
                .child(
                    el().w(52.0).center().child(
                        text(value_text)
                            .key(format!("{id_prefix}-value"))
                            .font(TextStyle::new(12.0, 500.0))
                            .color(theme.text_muted),
                    ),
                )
                .child(btn(format!("{id_prefix}-inc"), "+", on_inc)),
        )
}

/// Selectable microphone device row inside the Input Device dropdown list.
pub fn device_option(
    key: String,
    title: String,
    badge: Option<String>,
    selected: bool,
    device_id: Option<String>,
    theme: &ThemeTokens,
) -> El {
    let dot_color = if selected {
        theme.accent_primary
    } else {
        theme.text_dim
    };
    let text_color = if selected {
        theme.text_primary
    } else {
        theme.text_muted
    };

    let mut content = row()
        .grow(1.0)
        .min_w(0.0)
        .center_y()
        .gap(8.0)
        .child(el().size(7.0, 7.0).radius(4.0).fill(dot_color))
        .child(
            text(title)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .font(TextStyle::new(13.0, 450.0))
                .color(text_color),
        );

    if let Some(badge_text) = badge {
        content = content.child(
            text(badge_text)
                .font(TextStyle::new(11.5, 450.0))
                .color(theme.text_dim),
        );
    }

    row()
        .key(key)
        .role("button")
        .checked(selected)
        .w_full()
        .px(12.0)
        .py(8.0)
        .radius(9.0)
        .fill(if selected {
            theme.accent_soft
        } else {
            theme.bg_surface
        })
        .border(
            1.0,
            if selected {
                theme.accent_primary
            } else {
                theme.border_subtle
            },
        )
        .hover(theme.bg_surface_hover)
        .press(theme.bg_surface)
        .center_y()
        .justify_between()
        .gap(10.0)
        .on_press(move |s: &mut KotoState| s.select_input_device(device_id.clone()))
        .child(content)
}

/// Subtle surface card container for status banners or grouped settings options.
pub fn surface_card(key: &'static str, theme: &ThemeTokens, child: El) -> El {
    col()
        .key(key)
        .w_full()
        .px(13.0)
        .py(11.0)
        .radius(10.0)
        .fill(theme.bg_surface)
        .border(1.0, theme.border_subtle)
        .child(child)
}

/// Compact muted pill label (no numeric counts).
pub fn status_pill(label: impl Into<String>, color: Color, theme: &ThemeTokens) -> El {
    row()
        .px(9.0)
        .py(4.0)
        .radius(7.0)
        .fill(theme.bg_surface)
        .border(1.0, theme.border_subtle)
        .center_y()
        .gap(6.0)
        .child(el().size(6.0, 6.0).radius(3.0).fill(color))
        .child(
            text(label)
                .font(TextStyle::new(11.5, 500.0))
                .color(theme.text_muted),
        )
}

fn styled_chip(key: impl Into<String>, label: &str, active: bool, theme: &ThemeTokens) -> El {
    el().key(key.into())
        .role("button")
        .label(label)
        .checked(active)
        .focusable(true)
        .px(10.0)
        .py(5.0)
        .radius(7.0)
        .fill(if active {
            theme.accent_soft
        } else {
            theme.bg_canvas
        })
        .border(
            1.0,
            if active {
                theme.accent_primary
            } else {
                theme.border_subtle
            },
        )
        .hover(theme.bg_surface_hover)
        .press(theme.bg_surface)
        .center()
        .child(
            text(label)
                .font(TextStyle::new(12.0, if active { 500.0 } else { 450.0 }))
                .color(if active {
                    theme.text_primary
                } else {
                    theme.text_muted
                }),
        )
}

/// Compact pill toggle / action button using a direct state callback.
pub fn pill_button(
    key: impl Into<String>,
    label: &str,
    active: bool,
    theme: &ThemeTokens,
    on_press: impl Fn(&mut KotoState) + 'static,
) -> El {
    styled_chip(key, label, active, theme).on_press(on_press)
}

/// Compact pill action button using a `Tx`-aware callback (clipboard, file dialogs).
pub fn pill_button_tx(
    key: impl Into<String>,
    label: &str,
    active: bool,
    theme: &ThemeTokens,
    on_press: impl Fn(&mut KotoState, &mut Tx) + 'static,
) -> El {
    styled_chip(key, label, active, theme).on_press_tx(on_press)
}
