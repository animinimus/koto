use rune::{ChromeInsets, El, Family, TextStyle, Tx, el, icon, row, text};

use crate::app_state::KotoState;
use crate::assets::{CANCEL_01, MINUS_SIGN, SQUARE};
use crate::theme::ThemeTokens;

fn caption_button(
    key: &'static str,
    label: &'static str,
    svg_icon: &'static rune::Icon,
    icon_size: f32,
    hover_bg: rune::Color,
    theme: &ThemeTokens,
    action: fn(&mut KotoState, &mut Tx),
) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .size(28.0, 28.0)
        .radius(8.0)
        .center()
        .no_window_drag()
        .hover(hover_bg)
        .press(theme.bg_surface)
        .on_press_tx(action)
        .child(icon(svg_icon, icon_size).color(theme.text_muted))
}

/// Custom frameless titlebar: `Koto` wordmark on the left, drag strip, and `−`, `□`, `×`.
pub fn render(insets: ChromeInsets, theme: &ThemeTokens) -> El {
    let leading_pad = if insets.leading > 0.0 {
        insets.leading + 8.0
    } else {
        4.0
    };

    let wordmark_style = TextStyle::new(15.0, 600.0)
        .family(Family::Named("Yapari, Yapari Variable, Inter"))
        .tracking(0.8);

    let left = row()
        .key("titlebar-drag")
        .grow(1.0)
        .h_full()
        .center_y()
        .pl(leading_pad)
        .window_drag()
        .child(
            text("Koto")
                .key("koto-wordmark")
                .font(wordmark_style)
                .color(theme.text_primary),
        );

    let mut bar = row()
        .key("titlebar")
        .w_full()
        .h(44.0)
        .px(14.0)
        .pt(4.0)
        .center_y()
        .justify_between()
        .child(left);

    if insets.trailing <= 0.0 {
        let controls = row()
            .key("window-controls")
            .center_y()
            .gap(4.0)
            .child(caption_button(
                "win-min",
                "Minimize",
                &MINUS_SIGN,
                13.0,
                theme.bg_surface_hover,
                theme,
                |_, tx| tx.minimize(),
            ))
            .child(caption_button(
                "win-max",
                "Maximize",
                &SQUARE,
                12.0,
                theme.bg_surface_hover,
                theme,
                |_, tx| tx.toggle_maximized(),
            ))
            .child(caption_button(
                "win-close",
                "Close",
                &CANCEL_01,
                13.0,
                theme.close_hover_bg,
                theme,
                |_, tx| tx.quit(),
            ));
        bar = bar.child(controls);
    } else {
        bar = bar.pr(insets.trailing);
    }

    bar
}
