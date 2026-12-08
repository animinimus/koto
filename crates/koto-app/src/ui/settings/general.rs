use rune::{El, TextStyle, col, row, text};

use crate::app_state::KotoState;
use crate::ui::settings::widgets::{pill_button, status_pill, surface_card};

/// General tab: startup, close-to-tray, global dictation shortcut, and theme appearance.
pub fn render(s: &KotoState) -> El {
    let t = &s.theme;

    let startup_card = surface_card(
        "general-startup-card",
        t,
        row()
            .w_full()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                text("Launch at Startup")
                    .font(TextStyle::new(13.5, 500.0))
                    .color(t.text_primary),
            )
            .child(status_pill("Upcoming", t.accent_primary, t)),
    );

    let close_to_tray_card = surface_card(
        "general-tray-card",
        t,
        row()
            .w_full()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                text("Close to System Tray")
                    .font(TextStyle::new(13.5, 500.0))
                    .color(t.text_primary),
            )
            .child(status_pill("Upcoming", t.accent_primary, t)),
    );

    let hotkey_card = surface_card(
        "general-hotkey-card",
        t,
        row()
            .w_full()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                text("Global Dictation Shortcut")
                    .font(TextStyle::new(13.5, 500.0))
                    .color(t.text_primary),
            )
            .child(status_pill("Left Ctrl + Alt + Space", t.text_dim, t)),
    );

    let theme_card = surface_card(
        "general-theme-card",
        t,
        row()
            .w_full()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                text("Appearance")
                    .font(TextStyle::new(13.5, 500.0))
                    .color(t.text_primary),
            )
            .child(
                row()
                    .center_y()
                    .gap(6.0)
                    .child(pill_button(
                        "theme-dark",
                        "Dark",
                        t.dark,
                        t,
                        |s: &mut KotoState| s.set_dark_mode(true),
                    ))
                    .child(pill_button(
                        "theme-light",
                        "Light",
                        !t.dark,
                        t,
                        |s: &mut KotoState| s.set_dark_mode(false),
                    )),
            ),
    );

    col()
        .key("settings-general-tab")
        .w_full()
        .gap(12.0)
        .child(startup_card)
        .child(close_to_tray_card)
        .child(hotkey_card)
        .child(theme_card)
}
