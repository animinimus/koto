use rune::{El, TextStyle, col, row, text};

use crate::app_state::KotoState;
use crate::settings_store::DictationMode;
use crate::ui::settings::widgets::{
    SegmentOption, StatusTone, segmented_pair, status_pill, surface_card, toggle_switch,
};

/// General tab: startup, tray behavior, dictation mode, shortcut, and theme appearance.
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
                    .font(TextStyle::new(13.5, 500.0).lh(18.0))
                    .color(t.text_primary),
            )
            .child(status_pill("Upcoming", StatusTone::Neutral, t)),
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
                    .font(TextStyle::new(13.5, 500.0).lh(18.0))
                    .color(t.text_primary),
            )
            .child(toggle_switch(
                "tray-close-toggle",
                "Close to System Tray",
                s.app_settings.close_to_tray,
                t,
                |s: &mut KotoState| s.set_close_to_tray(!s.app_settings.close_to_tray),
            )),
    );

    let start_in_tray_card = surface_card(
        "general-start-tray-card",
        t,
        row()
            .w_full()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                text("Start in System Tray")
                    .font(TextStyle::new(13.5, 500.0).lh(18.0))
                    .color(t.text_primary),
            )
            .child(toggle_switch(
                "tray-start-toggle",
                "Start in System Tray",
                s.app_settings.start_in_tray,
                t,
                |s: &mut KotoState| s.set_start_in_tray(!s.app_settings.start_in_tray),
            )),
    );

    let dictation_mode_card = surface_card(
        "general-mode-card",
        t,
        row()
            .w_full()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                text("Dictation Mode")
                    .font(TextStyle::new(13.5, 500.0).lh(18.0))
                    .color(t.text_primary),
            )
            .child(segmented_pair(
                SegmentOption {
                    key: "mode-toggle",
                    label: "Toggle",
                    active: s.app_settings.dictation_mode == DictationMode::Toggle,
                    amber: false,
                    on_press: |s: &mut KotoState| s.set_dictation_mode(DictationMode::Toggle),
                },
                SegmentOption {
                    key: "mode-ptt",
                    label: "Push-to-Talk",
                    active: s.app_settings.dictation_mode == DictationMode::PushToTalk,
                    amber: false,
                    on_press: |s: &mut KotoState| s.set_dictation_mode(DictationMode::PushToTalk),
                },
                t,
            )),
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
                    .font(TextStyle::new(13.5, 500.0).lh(18.0))
                    .color(t.text_primary),
            )
            .child(status_pill(
                s.app_settings.hotkey_display(),
                StatusTone::Neutral,
                t,
            )),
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
                    .font(TextStyle::new(13.5, 500.0).lh(18.0))
                    .color(t.text_primary),
            )
            .child(segmented_pair(
                SegmentOption {
                    key: "theme-dark",
                    label: "Dark",
                    active: t.dark,
                    amber: false,
                    on_press: |s: &mut KotoState| s.set_dark_mode(true),
                },
                SegmentOption {
                    key: "theme-light",
                    label: "Light",
                    active: !t.dark,
                    amber: false,
                    on_press: |s: &mut KotoState| s.set_dark_mode(false),
                },
                t,
            )),
    );

    col()
        .key("settings-general-tab")
        .w_full()
        .gap(12.0)
        .child(startup_card)
        .child(close_to_tray_card)
        .child(start_in_tray_card)
        .child(dictation_mode_card)
        .child(hotkey_card)
        .child(theme_card)
}
