pub mod dock;
pub mod floating_panel;
pub mod history;
pub mod pill;
pub mod pill_bayer;
pub mod settings;
pub mod titlebar;
pub mod transcript;
pub mod transcript_chrome;
pub mod transcript_motion;

use rune::{Cursor, Cx, Drag, El, HelpLook, Phase, Side, TextStyle, Tx, col, el};

use crate::app_state::{ActivePanel, KotoState};
use crate::theme::{ThemeTokens, srgb_hex};

fn app_help_look(t: &ThemeTokens) -> HelpLook {
    let fill = if t.dark {
        srgb_hex(0x18181D, 0.96)
    } else {
        srgb_hex(0xFAFAFC, 0.98)
    };
    HelpLook::system(t.dark)
        .fill(fill)
        .ink(t.text_primary)
        .ring(1.0, t.border_strong)
        .radius(7.0)
        .padding(8.0, 5.0)
        .font(TextStyle::new(11.5, 450.0).lh(15.0))
        .max_width(Some(280.0))
        .gap(6.0)
        .margin(6.0)
        .side(Side::Top)
        .delay(0.32)
        .skip_delay(0.25)
        .fade(0.12, 0.08, 0.96)
}

fn handle_canvas_drag(s: &mut KotoState, d: &mut Drag, tx: &mut Tx) {
    s.field.set_canvas_size(d.w, d.h);
    match d.phase {
        Phase::Down => {
            s.dragging_canvas = true;
            s.field.pointer_down_local(d.x, d.y);
        }
        Phase::Move => {
            s.dragging_canvas = true;
            s.field.pointer_move_local(d.x, d.y);
        }
        Phase::Up => {
            s.dragging_canvas = false;
            s.field.pointer_up_local();
        }
    }
    s.sync_uniforms();
    tx.live_only();
}

/// Root view for Koto's main window: frameless titlebar, Chladni Bayer field, bottom dock, and floating panels.
pub fn view(s: &KotoState, cx: &mut Cx<KotoState>) -> El {
    cx.press_cursor(Cursor::Pointer);
    cx.web_focus();
    let t = &s.theme;
    cx.help_look(app_help_look(t));
    let win_size = cx.window_size();

    let dither_field = el()
        .key("dither-field")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .pixels(s.field.pixels())
        .shader(s.uniforms.element_shader());

    let interactive_stage = el()
        .key("interactive-dither-stage")
        .w_full()
        .grow(1.0)
        .on_drag(handle_canvas_drag);

    let mut backdrop = col()
        .key("workspace-backdrop")
        .w_full()
        .grow(1.0)
        .child(dither_field)
        .child(interactive_stage)
        .child(dock::render(s));

    if s.active_panel != ActivePanel::None {
        backdrop = backdrop.blur(5.0);
    }

    let mut workspace = col()
        .key("koto-workspace")
        .w_full()
        .grow(1.0)
        .child(backdrop);

    match s.active_panel {
        ActivePanel::None => {}
        ActivePanel::History => workspace = workspace.child(history::render(s, win_size)),
        ActivePanel::Settings => workspace = workspace.child(settings::render(s, win_size)),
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
    use crate::app_state::SettingsTab;
    use crate::settings_store::DictationMode;
    use koto_audio::InputDeviceInfo;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    #[test]
    fn main_ui_mounts_dock_and_toggles_floating_panels_and_mic() {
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

        let (hx, hy) = rt.find("dock-history").unwrap();
        rt.pointer_down(hx, hy);
        rt.pointer_up(hx, hy);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.active_panel, ActivePanel::History);
        assert!(rt.find("history-panel").is_some());
        assert!(rt.find("history-empty-title").is_some());
    }

    #[test]
    fn floating_settings_switches_tabs_and_adjusts_audio_and_asr_controls() {
        let mut state = KotoState::new();
        state.active_panel = ActivePanel::Settings;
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
        let mut rt = Runtime::new(state, view, (960.0, 640.0), Env::new(true, 1.0));
        rt.frame(0.0);

        assert_eq!(rt.state.settings_tab, SettingsTab::General);
        assert!(rt.find("settings-general-tab").is_some());
        assert!(rt.find("general-tray-card").is_some());
        assert!(rt.find("general-start-tray-card").is_some());

        assert!(rt.state.app_settings.close_to_tray);
        let (tc_x, tc_y) = rt.find("tray-close-toggle").unwrap();
        rt.pointer_down(tc_x, tc_y);
        rt.pointer_up(tc_x, tc_y);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.app_settings.close_to_tray);

        let (tc_x, tc_y) = rt.find("tray-close-toggle").unwrap();
        rt.pointer_down(tc_x, tc_y);
        rt.pointer_up(tc_x, tc_y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.app_settings.close_to_tray);

        assert!(!rt.state.app_settings.start_in_tray);
        let (ts_x, ts_y) = rt.find("tray-start-toggle").unwrap();
        rt.pointer_down(ts_x, ts_y);
        rt.pointer_up(ts_x, ts_y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.app_settings.start_in_tray);

        let (ts_x, ts_y) = rt.find("tray-start-toggle").unwrap();
        rt.pointer_down(ts_x, ts_y);
        rt.pointer_up(ts_x, ts_y);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.app_settings.start_in_tray);

        let (ptt_x, ptt_y) = rt.find("mode-ptt").unwrap();
        rt.pointer_down(ptt_x, ptt_y);
        rt.pointer_up(ptt_x, ptt_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.app_settings.dictation_mode,
            DictationMode::PushToTalk
        );

        let (tog_x, tog_y) = rt.find("mode-toggle").unwrap();
        rt.pointer_down(tog_x, tog_y);
        rt.pointer_up(tog_x, tog_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.app_settings.dictation_mode, DictationMode::Toggle);

        let (lt_x, lt_y) = rt.find("theme-light").unwrap();
        rt.pointer_down(lt_x, lt_y);
        rt.pointer_up(lt_x, lt_y);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.theme.dark);

        let (dk_x, dk_y) = rt.find("theme-dark").unwrap();
        rt.pointer_down(dk_x, dk_y);
        rt.pointer_up(dk_x, dk_y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.theme.dark);

        let (a_x, a_y) = rt.find("tab-audio").unwrap();
        rt.pointer_down(a_x, a_y);
        rt.pointer_up(a_x, a_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.settings_tab, SettingsTab::Audio);
        assert!(rt.find("settings-audio-tab").is_some());
        assert!(rt.find("mic-dropdown-trigger").is_some());
        assert!(rt.find("audio-chimes-card").is_some());

        assert!(rt.state.app_settings.start_chime);
        let (cs_x, cs_y) = rt.find("chime-start-toggle").unwrap();
        rt.pointer_down(cs_x, cs_y);
        rt.pointer_up(cs_x, cs_y);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.app_settings.start_chime);

        assert!(rt.state.app_settings.stop_chime);
        let (ce_x, ce_y) = rt.find("chime-stop-toggle").unwrap();
        rt.pointer_down(ce_x, ce_y);
        rt.pointer_up(ce_x, ce_y);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.app_settings.stop_chime);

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
        assert_eq!(rt.state.settings_tab, SettingsTab::Transcription);
        assert!(rt.find("settings-models-tab").is_some());
        assert!(rt.find("asr-status-banner").is_some());
        assert!(rt.find("custom-local-card").is_some());

        assert!(rt.state.asr_settings.live_preview);
        let (lp_x, lp_y) = rt.find("toggle-live-preview").unwrap();
        rt.pointer_down(lp_x, lp_y);
        rt.pointer_up(lp_x, lp_y);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.asr_settings.live_preview);

        let (cpu_x, cpu_y) = rt.find("exec-cpu").unwrap();
        rt.pointer_down(cpu_x, cpu_y);
        rt.pointer_up(cpu_x, cpu_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.asr_settings.execution_mode,
            koto_asr::ExecutionMode::Cpu
        );

        let (o_x, o_y) = rt.find("tab-overlay").unwrap();
        rt.pointer_down(o_x, o_y);
        rt.pointer_up(o_x, o_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.settings_tab, SettingsTab::Overlay);
        assert!(rt.find("settings-overlay-tab").is_some());

        let (s_x, s_y) = rt.find("tab-safety").unwrap();
        rt.pointer_down(s_x, s_y);
        rt.pointer_up(s_x, s_y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.settings_tab, SettingsTab::Safety);
        assert!(rt.find("settings-safety-tab").is_some());

        rt.state.asr_delete_error = Some((
            koto_asr::ModelId::ParakeetRealtime120m,
            "Delete failed".to_string(),
        ));
        let (m_x, m_y) = rt.find("tab-models").unwrap();
        rt.pointer_down(m_x, m_y);
        rt.pointer_up(m_x, m_y);
        rt.frame(1.0 / 60.0);
        assert!(rt.find("del-error-realtime_eou_120m-v1-onnx").is_some());

        let (sx, sy) = rt.find("settings-content-scroll").unwrap();
        let (_, custom_y_before) = rt.find("custom-local-card").unwrap();
        rt.wheel(sx, sy, -300.0);
        for step in 2..=12 {
            rt.frame(step as f64 / 60.0);
        }
        let (_, custom_y_after) = rt.find("custom-local-card").unwrap();
        assert!(
            custom_y_after < custom_y_before,
            "expected Transcription scroll to move custom-local-card upward: before={custom_y_before}, after={custom_y_after}"
        );
    }

    #[test]
    fn history_panel_shows_recorded_dictations() {
        let mut state = KotoState::new();
        state.active_panel = ActivePanel::History;
        state
            .dictation
            .recent_entries
            .push(crate::dictation::DictationEntry {
                text: "Dictated sentence from pill session.".to_string(),
                duration_secs: 14,
                model_label: "Parakeet Ultra".to_string(),
            });

        let mut rt = Runtime::new(state, view, (960.0, 640.0), Env::new(true, 1.0));
        rt.frame(0.0);

        assert!(rt.find("history-list").is_some());
        assert!(rt.find("history-entry-0").is_some());
        assert!(rt.find("history-copy-0").is_some());

        // Focusing a button inside the modal (via Tab) should let Space activate it rather than
        // toggling dictation listening.
        let mut copy_focused = false;
        for step in 0..8 {
            rt.key(KeyEvent {
                key: Key::Tab,
                mods: Mods::default(),
            });
            rt.frame((step + 1) as f64 / 60.0);
            if rt
                .elements()
                .into_iter()
                .find(|e| e.focused)
                .and_then(|e| e.key)
                .as_deref()
                == Some("history-copy-0")
            {
                copy_focused = true;
                break;
            }
        }
        assert!(copy_focused, "history-copy-0 must be reachable via Tab");
        rt.key(KeyEvent {
            key: Key::Text(" ".into()),
            mods: Mods::default(),
        });
        rt.frame(10.0 / 60.0);
        assert!(!rt.state.shared.is_listening);
    }

    #[test]
    fn dock_shows_cancel_control_while_listening_and_displays_status_notice() {
        let mut state = KotoState::new();
        state.dictation.last_status_notice =
            Some("Clipboard Only — protected game or anti-cheat active".to_string());
        let mut rt = Runtime::new(state, view, (960.0, 640.0), Env::new(true, 1.0));
        rt.frame(0.0);

        assert!(rt.find("dock-cancel").is_none());
        let (_, hint_cy) = rt.find("dock-hint").unwrap();
        let hint_bottom_margin = 640.0 - (hint_cy + 8.0);
        assert!(
            hint_bottom_margin >= pill::PILL_HEIGHT + pill::PILL_EDGE_MARGIN + 3.5,
            "expected dock to clear floating pill overlay, got margin {hint_bottom_margin}"
        );
        let hint_text = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("dock-hint"))
            .and_then(|e| e.text);
        assert_eq!(
            hint_text.as_deref(),
            Some("Clipboard Only — protected game or anti-cheat active")
        );

        let (mx, my) = rt.find("dock-mic").unwrap();
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.shared.is_listening);
        assert!(rt.find("dock-cancel").is_some());

        let (cx, cy) = rt.find("dock-cancel").unwrap();
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(2.0 / 60.0);
        assert!(!rt.state.shared.is_listening);
        assert!(rt.find("dock-cancel").is_none());
    }
}
