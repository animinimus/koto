use rune::{El, TextStyle, col, el, row, text};

use crate::app_state::KotoState;
use crate::ui::settings::widgets::{status_pill, surface_card};

/// Overlay & Safety tab shell: non-activating pill preview and Anti-Cheat Safe Mode overview.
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

    let safe_mode = surface_card(
        "safe-mode-card",
        t,
        col()
            .gap(6.0)
            .child(
                row()
                    .center_y()
                    .gap(8.0)
                    .child(el().size(7.0, 7.0).radius(4.0).fill(t.accent_green))
                    .child(
                        text("Anti-Cheat Safe Mode")
                            .font(TextStyle::new(13.5, 500.0))
                            .color(t.text_primary),
                    ),
            )
            .child(
                text("Automatically switches dictation output to Clipboard-Only with zero synthetic keystrokes whenever protected game or anti-cheat processes are active.")
                    .w_full()
                    .wrap()
                    .font(TextStyle::new(12.0, 400.0))
                    .color(t.text_muted),
            ),
    );

    let injection = surface_card(
        "injection-card",
        t,
        col()
            .gap(6.0)
            .child(
                text("Hotkeys & Clipboard-Safe Paste")
                    .font(TextStyle::new(13.5, 500.0))
                    .color(t.text_primary),
            )
            .child(
                text("Global push-to-talk / toggle shortcuts, origin-window focus restoration, and clipboard snapshot/restore will configure here.")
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
        .child(safe_mode)
        .child(injection)
}
