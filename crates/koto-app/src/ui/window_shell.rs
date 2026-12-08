use rune::{
    ColorScheme, Cx, El, Key, KeyEvent, Mods, SharedWindowSpec, SystemMaterial, TextStyle,
    Titlebar, Tx, WindowBackdrop, WindowOptions, WindowsWindowOptions, col, el, icon, row, text,
};

use crate::app_state::KotoState;
use crate::assets::CANCEL_01;
use crate::theme::ThemeTokens;

pub struct SecondaryWindowConfig {
    pub key: &'static str,
    pub title: &'static str,
    pub size: (f32, f32),
    pub min_size: (f32, f32),
    pub dark: bool,
    pub view: fn(&KotoState, &mut Cx<KotoState>) -> El,
    pub on_focus: fn(&mut KotoState, bool, &mut Tx),
    pub on_close: fn(&mut KotoState, &mut Tx),
    pub on_key: fn(&mut KotoState, &KeyEvent, &mut Tx) -> bool,
}

/// Builds a centered, Acrylic/vibrancy-backed secondary `SharedWindowSpec`.
pub fn build_shared_window(cfg: SecondaryWindowConfig) -> SharedWindowSpec<KotoState> {
    let options = WindowOptions {
        transparent: true,
        ..Default::default()
    }
    .windows(WindowsWindowOptions::default().skip_taskbar(true));

    SharedWindowSpec::new(cfg.key, cfg.title, cfg.size, cfg.view)
        .min_size(cfg.min_size)
        .centered()
        .configured_options(options)
        .titlebar(Titlebar::new(50.0).controls(false))
        .color_scheme(if cfg.dark {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        })
        .window_backdrop(WindowBackdrop::Acrylic)
        .srgb_blend(true)
        .on_focus(cfg.on_focus)
        .on_close(cfg.on_close)
        .on_key(cfg.on_key)
}

/// Default `Escape` handler for secondary windows.
pub fn close_on_escape(ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods == Mods::default() && matches!(ev.key, Key::Escape) {
        tx.close_window();
        true
    } else {
        false
    }
}

/// Shared glassy window chrome: behind-window Acrylic/vibrancy, specular top edge, draggable header, and close button.
pub fn glassy_window_frame(
    root_key: &'static str,
    title: &'static str,
    close_key: &'static str,
    focused: bool,
    theme: &ThemeTokens,
    cx: &Cx<KotoState>,
    body: El,
) -> El {
    let surface_fill = if cx.window_backdrop().is_active() {
        if focused {
            theme.bg_window_glass
        } else {
            theme.bg_window_unfocused
        }
    } else if cfg!(target_os = "macos") {
        theme.bg_window_glass
    } else {
        theme.bg_window_fallback
    };

    let top_highlight = el()
        .key(format!("{root_key}-highlight"))
        .pin(Some(18.0), Some(0.0), Some(18.0), None)
        .h(1.0)
        .fill(theme.glass_highlight);

    let close_btn = el()
        .key(close_key)
        .role("button")
        .label("Close")
        .size(30.0, 30.0)
        .radius(8.0)
        .center()
        .no_window_drag()
        .hover(theme.bg_surface_hover)
        .press(theme.bg_surface)
        .on_press_tx(|_: &mut KotoState, tx| tx.close_window())
        .child(icon(&CANCEL_01, 14.0).color(theme.text_muted));

    let header = row()
        .key(format!("{root_key}-header"))
        .w_full()
        .h(52.0)
        .px(24.0)
        .pt(4.0)
        .center_y()
        .justify_between()
        .child(
            row()
                .key(format!("{root_key}-drag"))
                .grow(1.0)
                .h_full()
                .center_y()
                .window_drag()
                .child(
                    text(title)
                        .key(format!("{root_key}-title"))
                        .font(TextStyle::new(17.0, 600.0))
                        .color(theme.text_primary),
                ),
        )
        .child(close_btn);

    col()
        .key(root_key)
        .w_full()
        .h_full()
        .radius(8.0)
        .system_material(SystemMaterial::Popover)
        .fill(surface_fill)
        .border(1.0, theme.border_subtle)
        .child(top_highlight)
        .child(header)
        .child(body.grow(1.0).min_h(0.0))
}
