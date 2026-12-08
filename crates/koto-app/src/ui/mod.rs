pub mod dock;
pub mod history;
pub mod settings;
pub mod titlebar;
mod window_shell;

use rune::{Cursor, Cx, Drag, El, Phase, Tx, col, el};

use crate::app_state::KotoState;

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

    let workspace = col()
        .key("koto-workspace")
        .w_full()
        .grow(1.0)
        .child(dither_field)
        .child(interactive_stage)
        .child(dock::render(s));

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
    use crate::app_state::SettingsTab;
    use koto_audio::InputDeviceInfo;
    use rune::{Env, Runtime};

    #[test]
    fn main_ui_mounts_dock_and_toggles_secondary_windows_and_mic() {
        let mut rt = Runtime::new(KotoState::new(), view, (960.0, 640.0), Env::new(true, 1.0));
        rt.frame(0.0);

        assert!(rt.find("koto-wordmark").is_some());
        assert!(rt.find("dither-field").is_some());
        assert!(rt.find("dock-history").is_some());
        assert!(rt.find("dock-mic").is_some());
        assert!(rt.find("dock-settings").is_some());
        assert!(!rt.state.shared.is_listening);
        assert!(!rt.state.is_settings_open());
        assert!(!rt.state.is_history_open());

        let (mx, my) = rt.find("dock-mic").unwrap();
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.shared.is_listening);

        let (sx, sy) = rt.find("dock-settings").unwrap();
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.is_settings_open());

        let (sx2, sy2) = rt.find("dock-settings").unwrap();
        rt.pointer_down(sx2, sy2);
        rt.pointer_up(sx2, sy2);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.is_settings_open());

        let (hx, hy) = rt.find("dock-history").unwrap();
        rt.pointer_down(hx, hy);
        rt.pointer_up(hx, hy);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.is_history_open());
    }

    #[test]
    fn settings_window_switches_tabs_and_adjusts_audio_controls() {
        let mut state = KotoState::new();
        state.input_devices = vec![
            InputDeviceInfo {
                id: "dev-1".to_string(),
                name: "Studio Mic".to_string(),
                is_default: true,
            },
            InputDeviceInfo {
                id: "dev-2".to_string(),
                name: "Headset Mic".to_string(),
                is_default: false,
            },
        ];
        let mut rt = Runtime::new(state, settings::view, (760.0, 520.0), Env::new(true, 1.0));
        rt.frame(0.0);

        assert!(rt.find("settings-audio-tab").is_some());
        assert!(rt.find("mic-dropdown-trigger").is_some());

        let initial_sens = rt.state.shared.config.sensitivity;
        let (inc_x, inc_y) = rt.find("sens-inc").unwrap();
        rt.pointer_down(inc_x, inc_y);
        rt.pointer_up(inc_x, inc_y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.shared.config.sensitivity > initial_sens);

        let (dd_x, dd_y) = rt.find("mic-dropdown-trigger").unwrap();
        rt.pointer_down(dd_x, dd_y);
        rt.pointer_up(dd_x, dd_y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.mic_dropdown_open);
        assert!(rt.find("mic-device-1").is_some());

        let (d_x, d_y) = rt.find("mic-device-1").unwrap();
        rt.pointer_down(d_x, d_y);
        rt.pointer_up(d_x, d_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.audio_snap.selected_device_id.as_deref(),
            Some("dev-2")
        );
        assert!(!rt.state.mic_dropdown_open);

        let (m_x, m_y) = rt.find("tab-models").unwrap();
        rt.pointer_down(m_x, m_y);
        rt.pointer_up(m_x, m_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.settings_tab, SettingsTab::Models);
        assert!(rt.find("settings-models-tab").is_some());

        let (o_x, o_y) = rt.find("tab-overlay").unwrap();
        rt.pointer_down(o_x, o_y);
        rt.pointer_up(o_x, o_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.settings_tab, SettingsTab::OverlaySafety);
        assert!(rt.find("settings-overlay-tab").is_some());
    }

    #[test]
    fn history_window_renders_empty_state() {
        let mut rt = Runtime::new(
            KotoState::new(),
            history::view,
            (680.0, 480.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.find("history-window").is_some());
        assert!(rt.find("history-empty-title").is_some());
        assert!(rt.find("close-history").is_some());
    }
}
