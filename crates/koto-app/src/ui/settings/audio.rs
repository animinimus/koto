use koto_audio::MicStatus;
use rune::{El, ScrollSpec, TextStyle, col, el, icon, row, text};

use crate::app_state::KotoState;
use crate::assets::ARROW_DOWN_01;
use crate::ui::settings::widgets::{device_option, pill_button, stepper_row, surface_card};

/// Audio tab: live input meter, input device selector, and field sensitivity tuning.
pub fn render(s: &KotoState) -> El {
    let t = &s.theme;
    let snap = &s.audio_snap;
    let status_line = match &snap.status {
        MicStatus::Listening { device_name, .. } => device_name.clone(),
        MicStatus::Monitoring { device_name, .. } => {
            format!(
                "{device_name} · Ready (press {})",
                s.app_settings.hotkey_display()
            )
        }
        MicStatus::Paused { device_name } => {
            format!(
                "{device_name} · Paused (press {})",
                s.app_settings.hotkey_display()
            )
        }
        MicStatus::Unavailable(reason) => reason.clone(),
    };
    let device_label = match &snap.status {
        MicStatus::Listening { device_name, .. }
        | MicStatus::Monitoring { device_name, .. }
        | MicStatus::Paused { device_name } => device_name.clone(),
        MicStatus::Unavailable(_) => "No active microphone".to_string(),
    };

    let meter_frac = snap.telemetry.envelope.clamp(0.0, 1.0);
    let pitch_label = if snap.telemetry.dominant_hz > 1.0 {
        format!("{:.0} Hz", snap.telemetry.dominant_hz)
    } else {
        "Quiet".to_string()
    };

    let default_name = s
        .input_devices
        .iter()
        .find(|d| d.is_default)
        .map(|d| d.name.clone());

    let selected_label = match snap.selected_device_id.as_deref() {
        None => match &default_name {
            Some(name) => format!("System Default · {name}"),
            None => "System Default".to_string(),
        },
        Some(wanted_id) => s
            .input_devices
            .iter()
            .find(|d| d.id == wanted_id)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| device_label.clone()),
    };

    let meter_section = col()
        .key("audio-meter-section")
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(
                    text("Live Input Level")
                        .font(TextStyle::new(13.5, 450.0))
                        .color(t.text_primary),
                )
                .child(
                    text(pitch_label)
                        .key("audio-pitch-label")
                        .font(TextStyle::new(12.0, 450.0))
                        .color(t.text_muted),
                ),
        )
        .child(
            el().key("audio-meter-track")
                .w_full()
                .h(6.0)
                .radius(3.0)
                .fill(t.bg_surface)
                .child(
                    el().key("audio-meter-fill")
                        .h_full()
                        .w_frac(meter_frac)
                        .radius(3.0)
                        .fill(t.accent_primary),
                ),
        )
        .child(
            text(status_line)
                .key("audio-status-line")
                .w_full()
                .truncate()
                .font(TextStyle::new(12.0, 400.0))
                .color(t.text_muted),
        );

    let mut device_section = col()
        .key("audio-device-section")
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(
                    text("Input Device")
                        .font(TextStyle::new(13.5, 450.0))
                        .color(t.text_primary),
                )
                .child(
                    el().key("mic-refresh-btn")
                        .role("button")
                        .label("Refresh input devices")
                        .px(8.0)
                        .py(3.0)
                        .radius(6.0)
                        .hover(t.bg_surface_hover)
                        .press(t.bg_surface)
                        .on_press(|s: &mut KotoState| s.refresh_input_devices())
                        .child(
                            text("Refresh")
                                .font(TextStyle::new(12.0, 450.0))
                                .color(t.text_muted),
                        ),
                ),
        )
        .child(
            row()
                .key("mic-dropdown-trigger")
                .role("button")
                .label("Select input device")
                .w_full()
                .px(12.0)
                .py(9.0)
                .radius(9.0)
                .fill(t.bg_surface)
                .border(
                    1.0,
                    if s.mic_dropdown_open {
                        t.accent_primary
                    } else {
                        t.border_subtle
                    },
                )
                .hover(t.bg_surface_hover)
                .press(t.bg_surface)
                .center_y()
                .justify_between()
                .gap(10.0)
                .on_press(|s: &mut KotoState| s.toggle_mic_dropdown())
                .child(
                    text(selected_label)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate()
                        .font(TextStyle::new(13.5, 450.0))
                        .color(t.text_primary),
                )
                .child(icon(&ARROW_DOWN_01, 14.0).color(t.text_muted)),
        );

    if s.mic_dropdown_open {
        let mut device_list = col()
            .key("mic-dropdown-list")
            .w_full()
            .max_h(196.0)
            .scroll(ScrollSpec::default())
            .radius(10.0)
            .fill(t.bg_canvas)
            .border(1.0, t.border_strong)
            .padding(6.0)
            .gap(4.0)
            .on_escape(|s: &mut KotoState, _| s.mic_dropdown_open = false)
            .child(device_option(
                "mic-system-default".to_string(),
                "System Default".to_string(),
                default_name,
                snap.selected_device_id.is_none(),
                None,
                t,
            ));

        for (idx, dev) in s.input_devices.iter().enumerate() {
            let selected = snap.selected_device_id.as_deref() == Some(dev.id.as_str());
            let badge = if dev.is_default {
                Some("Default".to_string())
            } else {
                None
            };
            device_list = device_list.child(device_option(
                format!("mic-device-{idx}"),
                dev.name.clone(),
                badge,
                selected,
                Some(dev.id.clone()),
                t,
            ));
        }
        device_section = device_section.child(device_list);
    }

    let chimes_row = surface_card(
        "audio-chimes-card",
        t,
        row()
            .w_full()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                text("Dictation Chimes")
                    .font(TextStyle::new(13.5, 500.0))
                    .color(t.text_primary),
            )
            .child(
                row()
                    .center_y()
                    .gap(6.0)
                    .child(pill_button(
                        "chime-start-toggle",
                        "Start",
                        s.app_settings.start_chime,
                        t,
                        |s: &mut KotoState| s.toggle_start_chime(),
                    ))
                    .child(pill_button(
                        "chime-stop-toggle",
                        "Stop",
                        s.app_settings.stop_chime,
                        t,
                        |s: &mut KotoState| s.toggle_stop_chime(),
                    )),
            ),
    );

    let sensitivity_row = stepper_row(
        "sens",
        "Input Sensitivity",
        format!("{:.2}×", s.shared.config.sensitivity),
        t,
        |s| {
            s.update_dither_config(|cfg| {
                cfg.sensitivity = (cfg.sensitivity - 0.15).max(0.50);
            });
        },
        |s| {
            s.update_dither_config(|cfg| {
                cfg.sensitivity = (cfg.sensitivity + 0.15).min(2.50);
            });
        },
    );

    col()
        .key("settings-audio-tab")
        .w_full()
        .gap(18.0)
        .child(meter_section)
        .child(sensitivity_row)
        .child(device_section)
        .child(chimes_row)
}
