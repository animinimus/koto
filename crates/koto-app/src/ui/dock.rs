use rune::{Color, El, TextStyle, Tx, col, el, icon, row, text};

use crate::app_state::{ActivePanel, KotoState};
use crate::assets::{CLOCK_01, MIC_01, MIC_OFF_01, SETTINGS_02};
use crate::theme::ThemeTokens;

fn dock_icon_button(
    key: &'static str,
    label: &'static str,
    svg_icon: &'static rune::Icon,
    active: bool,
    theme: &ThemeTokens,
    action: fn(&mut KotoState, &mut Tx),
) -> El {
    let icon_color = if active {
        theme.accent_primary
    } else {
        theme.text_muted
    };

    el().key(key)
        .role("button")
        .label(label)
        .checked(active)
        .focusable(true)
        .size(34.0, 34.0)
        .radius(9.0)
        .center()
        .fill(if active {
            theme.accent_soft
        } else {
            Color::TRANSPARENT
        })
        .hover(theme.bg_surface_hover)
        .press(theme.bg_surface)
        .on_press_tx(action)
        .child(icon(svg_icon, 16.0).color(icon_color))
}

/// Centered bottom frosted-glass dock (`History`, `Mic`, `Settings`) using Rune GPU backdrop blur.
pub fn render(s: &KotoState) -> El {
    let theme = &s.theme;
    let mic_active = s.shared.is_listening && !s.shared.mic_unavailable;
    let mic_icon = if mic_active { &MIC_01 } else { &MIC_OFF_01 };

    let hint_text = if s.shared.mic_unavailable {
        "No microphone detected".to_string()
    } else if !s.shared.is_listening {
        s.app_settings.hotkey_hint()
    } else {
        String::new()
    };

    let top_highlight = el()
        .key("dock-highlight")
        .pin(Some(10.0), Some(0.0), Some(10.0), None)
        .h(1.0)
        .fill(theme.glass_highlight);

    let capsule = row()
        .key("bottom-dock-capsule")
        .px(10.0)
        .py(6.0)
        .radius(14.0)
        .backdrop_blur(16.0)
        .fill(theme.bg_blurred_glass)
        .border(1.0, theme.border_strong)
        .shadow(6.0, 22.0, Color::BLACK.alpha(0.36))
        .center_y()
        .gap(12.0)
        .child(top_highlight)
        .child(dock_icon_button(
            "dock-history",
            "History",
            &CLOCK_01,
            s.active_panel == ActivePanel::History,
            theme,
            |s, _| s.toggle_history(),
        ))
        .child(dock_icon_button(
            "dock-mic",
            if mic_active {
                "Pause listening"
            } else {
                "Start listening"
            },
            mic_icon,
            mic_active,
            theme,
            |s, _| s.toggle_listening(),
        ))
        .child(dock_icon_button(
            "dock-settings",
            "Settings",
            &SETTINGS_02,
            s.active_panel == ActivePanel::Settings,
            theme,
            |s, _| s.toggle_settings(),
        ));

    let hint = el().key("dock-hint-slot").h(16.0).center().child(
        text(hint_text)
            .key("dock-hint")
            .font(TextStyle::new(11.5, 450.0))
            .color(theme.text_dim),
    );

    col()
        .key("bottom-dock")
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .pb(18.0)
        .center()
        .gap(8.0)
        .child(capsule)
        .child(hint)
}
