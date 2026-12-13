mod audio;
mod general;
mod model_cards;
mod models;
mod overlay;
mod safety;
mod safety_picker;
#[cfg(test)]
mod safety_tests;
mod widgets;

use rune::{Color, El, Icon, ScrollSpec, TextStyle, col, icon, row, text};

use crate::app_state::{KotoState, SettingsTab};
use crate::assets::{AUDIO_WAVE, MIC_01, PIP_ON, SHIELD_01, SLIDERS_HORIZONTAL};
use crate::theme::ThemeTokens;
use crate::ui::floating_panel::floating_card_overlay_with_modal;

fn nav_item(
    key: &'static str,
    tab: SettingsTab,
    svg_icon: &'static Icon,
    label: &'static str,
    active_tab: SettingsTab,
    theme: &ThemeTokens,
) -> El {
    let active = active_tab == tab;
    row()
        .key(key)
        .role("button")
        .label(label)
        .checked(active)
        .w_full()
        .px(11.0)
        .py(8.0)
        .radius(9.0)
        .fill(if active {
            theme.bg_surface
        } else {
            Color::TRANSPARENT
        })
        .hover(theme.bg_surface_hover)
        .press(theme.bg_surface)
        .center_y()
        .gap(10.0)
        .on_press(move |s: &mut KotoState| {
            s.select_settings_tab(tab);
        })
        .child(icon(svg_icon, 14.0).color(if active {
            theme.text_primary
        } else {
            theme.text_muted
        }))
        .child(
            text(label)
                .font(TextStyle::new(13.0, if active { 500.0 } else { 450.0 }))
                .color(if active {
                    theme.text_primary
                } else {
                    theme.text_muted
                }),
        )
}

/// Renders the floating Settings overlay card sized cleanly to the current viewport.
pub fn render(s: &KotoState, win_size: (f32, f32)) -> El {
    let t = &s.theme;
    let card_w = (win_size.0 - 64.0).clamp(540.0, 700.0);
    let card_h = (win_size.1 - 164.0).clamp(300.0, 440.0);
    let compact = card_w < 600.0;
    let nav_w = if compact { 142.0 } else { 172.0 };
    let body_gap = if compact { 16.0 } else { 22.0 };

    let sidebar = col()
        .key("settings-nav")
        .w(nav_w)
        .gap(4.0)
        .child(nav_item(
            "tab-general",
            SettingsTab::General,
            &SLIDERS_HORIZONTAL,
            "General",
            s.settings_tab,
            t,
        ))
        .child(nav_item(
            "tab-audio",
            SettingsTab::Audio,
            &MIC_01,
            "Audio",
            s.settings_tab,
            t,
        ))
        .child(nav_item(
            "tab-models",
            SettingsTab::Transcription,
            &AUDIO_WAVE,
            "Transcription",
            s.settings_tab,
            t,
        ))
        .child(nav_item(
            "tab-overlay",
            SettingsTab::Overlay,
            &PIP_ON,
            "Overlay",
            s.settings_tab,
            t,
        ))
        .child(nav_item(
            "tab-safety",
            SettingsTab::Safety,
            &SHIELD_01,
            "Safety",
            s.settings_tab,
            t,
        ));

    let content = match s.settings_tab {
        SettingsTab::General => general::render(s),
        SettingsTab::Audio => audio::render(s),
        SettingsTab::Transcription => models::render(s),
        SettingsTab::Overlay => overlay::render(s),
        SettingsTab::Safety => safety::render(s),
    };

    let content_scroll = col()
        .key("settings-content-scroll")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .scroll(ScrollSpec::default())
        .pr(4.0)
        .child(content.shrink_by(0.0));

    let body = row()
        .key("settings-body")
        .w_full()
        .min_h(0.0)
        .gap(body_gap)
        .child(sidebar)
        .child(content_scroll);

    let modal_overlay = s
        .safe_mode_override_confirm_open
        .then(|| safety_picker::render_override_confirm_modal(s));

    floating_card_overlay_with_modal(
        s,
        "settings-panel",
        "Settings",
        "close-settings",
        (card_w, card_h),
        body,
        modal_overlay,
    )
}
