pub mod dock;
pub mod titlebar;

use rune::{Color, Cursor, Cx, Drag, El, Phase, TextStyle, Tx, col, el, icon, row, text};

use crate::app_state::{ActivePanel, KotoState};
use crate::assets::CANCEL_01;

fn panel_overlay(s: &KotoState) -> Option<El> {
    let (key, title, subtitle) = match s.active_panel {
        ActivePanel::None => return None,
        ActivePanel::History => (
            "history-panel",
            "History",
            "Completed dictations will appear here once SQLite history is wired.",
        ),
        ActivePanel::Settings => (
            "settings-panel",
            "Settings",
            "Audio, transcription models, hotkeys, and safe mode tabs will land here next.",
        ),
    };

    let t = &s.theme;
    let close_btn = el()
        .key("panel-close")
        .role("button")
        .label("Close")
        .size(28.0, 28.0)
        .radius(8.0)
        .center()
        .hover(t.bg_surface_hover)
        .press(t.bg_surface)
        .on_press(|s: &mut KotoState| s.close_panel())
        .child(icon(&CANCEL_01, 14.0).color(t.text_muted));

    let header = row()
        .key("panel-header")
        .w_full()
        .center_y()
        .justify_between()
        .child(
            text(title)
                .key("panel-title")
                .font(TextStyle::new(15.0, 600.0))
                .color(t.text_primary),
        )
        .child(close_btn);

    let card = col()
        .key(key)
        .role("dialog")
        .label(title)
        .modal(true, KotoState::close_panel)
        .w(440.0)
        .padding(22.0)
        .gap(12.0)
        .radius(16.0)
        .backdrop_blur(22.0)
        .fill(t.bg_glass_elevated)
        .border(1.0, t.border_strong)
        .shadow(10.0, 32.0, Color::BLACK.alpha(0.45))
        .child(header)
        .child(
            text(subtitle)
                .key("panel-placeholder")
                .w_full()
                .wrap()
                .font(TextStyle::new(13.0, 400.0))
                .color(t.text_muted),
        );

    Some(
        el().key("panel-scrim")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .fill(Color::BLACK.alpha(0.24))
            .on_background_press(|s: &mut KotoState| s.close_panel())
            .child(card),
    )
}

fn handle_canvas_drag(s: &mut KotoState, d: &mut Drag, tx: &mut Tx) {
    s.field.set_canvas_size(d.w, d.h);
    match d.phase {
        Phase::Down | Phase::Move => {
            s.dragging_canvas = true;
            s.field.set_pointer_local(Some((d.x, d.y)), true);
        }
        Phase::Up => {
            s.dragging_canvas = false;
            s.field.set_pointer_local(None, false);
        }
    }
    s.sync_uniforms();
    tx.live_only();
}

/// Root view for Koto's main window: frameless titlebar, Chladni Bayer field, and bottom dock.
pub fn view(s: &KotoState, cx: &mut Cx<KotoState>) -> El {
    cx.press_cursor(Cursor::Pointer);
    let t = &s.theme;

    let dither_field = el()
        .key("dither-field")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .shader(s.uniforms.element_shader());

    let interactive_stage = el()
        .key("interactive-dither-stage")
        .w_full()
        .grow(1.0)
        .on_drag(handle_canvas_drag);

    let mut workspace = col()
        .key("koto-workspace")
        .w_full()
        .grow(1.0)
        .child(dither_field)
        .child(interactive_stage)
        .child(dock::render(s));

    if let Some(panel) = panel_overlay(s) {
        workspace = workspace.child(panel);
    }

    col()
        .key("koto-root")
        .w_full()
        .h_full()
        .fill(t.bg_canvas)
        .child(titlebar::render(cx.chrome_insets(), t))
        .child(workspace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    #[test]
    fn main_ui_mounts_dock_and_toggles_panels_and_mic() {
        let mut rt = Runtime::new(KotoState::new(), view, (960.0, 640.0), Env::new(true, 1.0));
        rt.frame(0.0);

        assert!(rt.find("koto-wordmark").is_some());
        assert!(rt.find("dither-field").is_some());
        assert!(rt.find("dock-history").is_some());
        assert!(rt.find("dock-mic").is_some());
        assert!(rt.find("dock-settings").is_some());
        assert!(!rt.state.shared.is_listening);

        let (mx, my) = rt.find("dock-mic").unwrap();
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.shared.is_listening);

        let (sx, sy) = rt.find("dock-settings").unwrap();
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.active_panel, ActivePanel::Settings);
        assert!(rt.find("settings-panel").is_some());

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.active_panel, ActivePanel::None);
        assert!(rt.find("settings-panel").is_none());
    }
}
