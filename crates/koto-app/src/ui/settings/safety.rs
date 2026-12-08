use rune::{El, TextStyle, col, el, row, text};

use crate::app_state::KotoState;
use crate::ui::settings::widgets::{status_pill, surface_card};

/// Safety tab: Anti-Cheat Safe Mode and clipboard-safe text injection behavior.
pub fn render(s: &KotoState) -> El {
    let t = &s.theme;

    let safe_mode = surface_card(
        "safe-mode-card",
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
            )
            .child(status_pill("Protected", t.accent_green, t)),
    );

    let injection = surface_card(
        "injection-card",
        t,
        col()
            .gap(6.0)
            .child(
                text("Clipboard-Safe Paste & Focus Restore")
                    .font(TextStyle::new(13.5, 500.0))
                    .color(t.text_primary),
            )
            .child(
                text("Origin-window focus restoration, clipboard snapshot/restore, and custom protected-process exclusions will configure here.")
                    .w_full()
                    .wrap()
                    .font(TextStyle::new(12.0, 400.0))
                    .color(t.text_muted),
            ),
    );

    col()
        .key("settings-safety-tab")
        .w_full()
        .gap(14.0)
        .child(safe_mode)
        .child(injection)
}
