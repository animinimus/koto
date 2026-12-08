mod audio;
mod models;
mod overlay_safety;
mod widgets;

use rune::{
    Color, Cx, El, Icon, ScrollSpec, SharedWindowSpec, TextStyle, col, el, icon, row, text,
};

use crate::app_state::{KotoState, SettingsTab};
use crate::assets::{AUDIO_WAVE, MIC_01, PIP_ON};
use crate::theme::ThemeTokens;
use crate::ui::window_shell::{
    SecondaryWindowConfig, build_shared_window, close_on_escape, glassy_window_frame,
};

pub const SETTINGS_WINDOW_KEY: &str = "settings";
pub const SETTINGS_WIDTH: f32 = 760.0;
pub const SETTINGS_HEIGHT: f32 = 520.0;

pub fn window_spec(dark: bool) -> SharedWindowSpec<KotoState> {
    build_shared_window(SecondaryWindowConfig {
        key: SETTINGS_WINDOW_KEY,
        title: "Settings",
        size: (SETTINGS_WIDTH, SETTINGS_HEIGHT),
        min_size: (580.0, 420.0),
        dark,
        view,
        on_focus: |s, focused, _| s.settings_focused = focused,
        on_close: |s, _| s.on_settings_closed(),
        on_key: |s, ev, tx| {
            if s.mic_dropdown_open
                && ev.mods == rune::Mods::default()
                && matches!(ev.key, rune::Key::Escape)
            {
                s.mic_dropdown_open = false;
                true
            } else {
                close_on_escape(ev, tx)
            }
        },
    })
}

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
        .px(12.0)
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
            s.settings_tab = tab;
            s.mic_dropdown_open = false;
        })
        .child(icon(svg_icon, 14.0).color(if active {
            theme.text_primary
        } else {
            theme.text_muted
        }))
        .child(
            text(label)
                .font(TextStyle::new(13.5, if active { 500.0 } else { 450.0 }))
                .color(if active {
                    theme.text_primary
                } else {
                    theme.text_muted
                }),
        )
}

pub fn view(s: &KotoState, cx: &mut Cx<KotoState>) -> El {
    let t = &s.theme;
    let (win_w, _) = cx.window_size();
    let compact = win_w < 620.0;
    let pad = if compact { 18.0 } else { 24.0 };
    let nav_w = if compact { 148.0 } else { 184.0 };
    let body_gap = if compact { 18.0 } else { 26.0 };

    let sidebar = col()
        .key("settings-nav")
        .w(nav_w)
        .gap(4.0)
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
            SettingsTab::Models,
            &AUDIO_WAVE,
            "Transcription",
            s.settings_tab,
            t,
        ))
        .child(nav_item(
            "tab-overlay",
            SettingsTab::OverlaySafety,
            &PIP_ON,
            "Overlay & Safety",
            s.settings_tab,
            t,
        ));

    let content = match s.settings_tab {
        SettingsTab::Audio => audio::render(s),
        SettingsTab::Models => models::render(s),
        SettingsTab::OverlaySafety => overlay_safety::render(s),
    };

    let content_scroll = el()
        .key("settings-content-scroll")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .scroll(ScrollSpec::default())
        .pr(4.0)
        .child(content);

    let body = row()
        .key("settings-body")
        .w_full()
        .min_h(0.0)
        .px(pad)
        .pb(pad)
        .pt(6.0)
        .gap(body_gap)
        .child(sidebar)
        .child(content_scroll);

    glassy_window_frame(
        "settings-window",
        "Settings",
        "close-settings",
        s.settings_focused,
        t,
        cx,
        body,
    )
}
