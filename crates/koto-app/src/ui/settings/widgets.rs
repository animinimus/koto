use rune::{Color, El, TextStyle, Tx, col, el, icon, row, text};

use crate::app_state::KotoState;
use crate::assets::INFORMATION_CIRCLE;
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
        .min_h(48.0)
        .px(13.0)
        .py(9.0)
        .radius(10.0)
        .justify_center()
        .fill(theme.bg_surface)
        .border(1.0, theme.border_subtle)
        .child(child)
}

/// Semantic tone for dotless status pills whose state is conveyed by container color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum StatusTone {
    Neutral,
    Accent,
    Green,
    Amber,
}

/// Compact dotless status pill whose container color conveys state.
pub fn status_pill(label: impl Into<String>, tone: StatusTone, theme: &ThemeTokens) -> El {
    let (fill, border, fg) = match tone {
        StatusTone::Neutral => (theme.bg_cutout, theme.border_subtle, theme.text_muted),
        StatusTone::Accent => (
            theme.accent_soft,
            theme.accent_primary.alpha(0.55),
            theme.accent_primary,
        ),
        StatusTone::Green => (
            theme.accent_green_soft,
            theme.accent_green.alpha(0.55),
            theme.accent_green,
        ),
        StatusTone::Amber => (
            theme.accent_amber_soft,
            theme.accent_amber.alpha(0.55),
            theme.accent_amber,
        ),
    };

    row()
        .h(24.0)
        .px(10.0)
        .radius(7.0)
        .fill(fill)
        .border(1.0, border)
        .center()
        .child(
            text(label)
                .font(TextStyle::new(11.5, 500.0).lh(14.0))
                .color(fg),
        )
}

/// Capsule toggle switch with a white thumb for boolean settings.
pub fn toggle_switch(
    key: impl Into<String>,
    label: &'static str,
    active: bool,
    theme: &ThemeTokens,
    on_press: impl Fn(&mut KotoState) + 'static,
) -> El {
    let track_fill = if active {
        theme.switch_on_track
    } else {
        theme.switch_off_track
    };
    let track_border = if active {
        theme.accent_primary.alpha(0.65)
    } else {
        theme.border_strong
    };
    let thumb = el()
        .size(16.0, 16.0)
        .radius(8.0)
        .fill(theme.switch_thumb)
        .shadow(1.0, 3.0, Color::BLACK.alpha(0.25));

    let mut track = row()
        .key(key.into())
        .role("switch")
        .label(label)
        .checked(active)
        .focusable(true)
        .size(38.0, 22.0)
        .padding(2.0)
        .radius(11.0)
        .fill(track_fill)
        .border(1.0, track_border)
        .center_y()
        .on_press(on_press);

    if active {
        track = track.justify_end();
    }

    track.child(thumb)
}

/// One option inside [`segmented_pair`].
pub struct SegmentOption<F: Fn(&mut KotoState) + 'static> {
    pub key: &'static str,
    pub label: &'static str,
    pub active: bool,
    pub amber: bool,
    pub on_press: F,
}

/// Negative-space cutout segmented control holding two mutually exclusive choices.
pub fn segmented_pair<F1, F2>(
    left: SegmentOption<F1>,
    right: SegmentOption<F2>,
    theme: &ThemeTokens,
) -> El
where
    F1: Fn(&mut KotoState) + 'static,
    F2: Fn(&mut KotoState) + 'static,
{
    fn segment<F: Fn(&mut KotoState) + 'static>(opt: SegmentOption<F>, theme: &ThemeTokens) -> El {
        let (fill, border, fg) = if opt.active && opt.amber {
            (
                theme.accent_amber_soft,
                theme.accent_amber,
                theme.accent_amber,
            )
        } else if opt.active {
            (
                theme.accent_soft,
                theme.accent_primary.alpha(0.65),
                theme.text_primary,
            )
        } else {
            (Color::TRANSPARENT, Color::TRANSPARENT, theme.text_muted)
        };

        el().key(opt.key)
            .role("button")
            .label(opt.label)
            .checked(opt.active)
            .focusable(true)
            .h(24.0)
            .px(10.0)
            .radius(6.0)
            .fill(fill)
            .border(1.0, border)
            .hover(theme.bg_surface_hover)
            .press(theme.bg_surface)
            .center()
            .on_press(opt.on_press)
            .child(
                text(opt.label)
                    .font(TextStyle::new(12.0, if opt.active { 500.0 } else { 450.0 }).lh(14.0))
                    .color(fg),
            )
    }

    row()
        .padding(3.0)
        .gap(2.0)
        .radius(8.0)
        .fill(theme.bg_cutout)
        .border(1.0, theme.border_subtle)
        .center_y()
        .child(segment(left, theme))
        .child(segment(right, theme))
}

/// Compact hover-only info icon (`ⓘ`) showing a tooltip when a setting name needs context.
pub fn info_badge(key: &'static str, tooltip: &'static str, theme: &ThemeTokens) -> El {
    el().key(key)
        .size(20.0, 20.0)
        .radius(10.0)
        .center()
        .hover(theme.bg_surface_hover)
        .help(tooltip)
        .help_above()
        .help_delay(0.18)
        .child(
            icon(&INFORMATION_CIRCLE, 16.0)
                .key(format!("{key}-icon"))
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
