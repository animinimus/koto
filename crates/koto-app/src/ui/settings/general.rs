use rune::{El, TextStyle, col, row, text};

use crate::app_state::KotoState;
use crate::ui::settings::widgets::{status_pill, surface_card};

/// General tab shell: startup, global hotkey, and appearance settings.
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
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(
                        text("Launch at Startup & System Tray")
                            .font(TextStyle::new(13.5, 500.0))
                            .color(t.text_primary),
                    )
                    .child(
                        text("Start Koto quietly in the background and keep dictation one shortcut away from the menu bar or notification area.")
                            .w_full()
                            .wrap()
                            .font(TextStyle::new(12.0, 400.0))
                            .color(t.text_muted),
                    ),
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
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(
                        text("Global Dictation Shortcut")
                            .font(TextStyle::new(13.5, 500.0))
                            .color(t.text_primary),
                    )
                    .child(
                        text("Configure push-to-talk or toggle-to-dictate hotkeys across any active window.")
                            .w_full()
                            .wrap()
                            .font(TextStyle::new(12.0, 400.0))
                            .color(t.text_muted),
                    ),
            )
            .child(status_pill("Upcoming", t.accent_primary, t)),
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
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(
                        text("Appearance")
                            .font(TextStyle::new(13.5, 500.0))
                            .color(t.text_primary),
                    )
                    .child(
                        text("Obsidian Dark Mode with Chladni 8×8 Bayer field; Light and System themes will toggle here.")
                            .w_full()
                            .wrap()
                            .font(TextStyle::new(12.0, 400.0))
                            .color(t.text_muted),
                    ),
            )
            .child(status_pill("Dark Mode", t.text_dim, t)),
    );

    col()
        .key("settings-general-tab")
        .w_full()
        .gap(14.0)
        .child(startup_card)
        .child(hotkey_card)
        .child(theme_card)
}
