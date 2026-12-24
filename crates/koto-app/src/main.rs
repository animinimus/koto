#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_state;
mod assets;
mod chimes;
mod dictation;
mod dither;
mod paste;
mod settings_store;
mod theme;
mod tray;
mod ui;

use std::sync::Arc;
use std::time::Duration;

use rune::{
    App, AppSpec, GlobalShortcutEvent, Key, KeyEvent, Mods, ShortcutPhase, Titlebar, Tx, WakeKey,
    Waker,
};

use crate::app_state::{ActivePanel, KotoState, SettingsTab};
use crate::settings_store::{AppSettings, DictationMode};

const FIELD_WAKE: WakeKey = WakeKey::new(1);

fn setup(s: &mut KotoState, waker: Waker) {
    if !rune::is_headless() {
        s.init_preferences();
        s.start_audio(false);
        s.start_asr(waker);
    }
}

fn poll(s: &mut KotoState, t: f64, tx: &mut Tx) -> bool {
    let was_visible = s.window_visible;
    let visible = tx.window_visible();
    s.set_window_visible(visible);
    s.step_frame(t);
    s.poll_dictation_finalize(tx);
    tx.wake_after_key(FIELD_WAKE, Duration::from_millis(s.next_frame_delay_ms()));
    visible || was_visible
}

fn on_key(s: &mut KotoState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    match &ev.key {
        Key::Text(t) if t == " " => {
            if s.safe_mode_override_confirm_open {
                return false;
            }
            if tx
                .focused()
                .is_some_and(|k| k != "settings-panel" && k != "history-panel")
            {
                return false;
            }
            s.handle_space_key_down();
            true
        }
        Key::Escape if s.safe_mode_override_confirm_open => {
            s.cancel_safe_mode_override_confirm();
            true
        }
        Key::Escape if s.mic_dropdown_open => {
            s.mic_dropdown_open = false;
            true
        }
        Key::Escape if s.safe_running_picker_open => {
            s.safe_running_picker_open = false;
            true
        }
        Key::Escape if s.active_panel != ActivePanel::None => {
            s.close_panel();
            true
        }
        Key::Escape if s.shared.is_listening => {
            s.cancel_dictation();
            true
        }
        _ => false,
    }
}

fn on_key_up_capture(s: &mut KotoState, ev: &KeyEvent, _: &mut Tx) -> bool {
    if s.space_ptt_held
        && s.app_settings.dictation_mode == DictationMode::PushToTalk
        && matches!(&ev.key, Key::Text(t) if t == " ")
    {
        s.set_listening(false);
        return true;
    }
    false
}

fn on_window_focus(s: &mut KotoState, focused: bool, _: &mut Tx) {
    s.window_focused = focused;
    if !focused {
        s.release_space_push_to_talk_on_blur();
    }
}

fn on_window_visibility(s: &mut KotoState, visible: bool, _: &mut Tx) {
    s.set_window_visible(visible);
}

fn on_window_close(s: &mut KotoState, tx: &mut Tx) {
    s.window_focused = false;
    s.set_window_visible(false);
    s.release_space_push_to_talk_on_blur();
    s.sync_tray();
    if !s.app_settings.close_to_tray || s.tray.is_none() {
        tx.quit();
    }
}

fn on_global_dictation_shortcut(s: &mut KotoState, ev: GlobalShortcutEvent, _: &mut Tx) {
    match s.app_settings.dictation_mode {
        DictationMode::Toggle => {
            if ev.phase == ShortcutPhase::Pressed {
                s.toggle_listening();
            }
        }
        DictationMode::PushToTalk => match ev.phase {
            ShortcutPhase::Pressed => s.set_listening(true),
            ShortcutPhase::Released => s.set_listening(false),
        },
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    let titlebar = Titlebar::new(44.0);
    #[cfg(not(target_os = "macos"))]
    let titlebar = Titlebar::new(44.0).controls(false);

    let spec = AppSpec {
        min_size: Some((720.0, 500.0)),
        scenes: &[
            ("listening", |s: &mut KotoState| {
                s.shared.is_listening = true
            }),
            ("settings", |s: &mut KotoState| {
                s.active_panel = ActivePanel::Settings
            }),
            ("transcription", |s: &mut KotoState| {
                s.active_panel = ActivePanel::Settings;
                s.settings_tab = SettingsTab::Transcription;
            }),
            ("safety", |s: &mut KotoState| {
                s.active_panel = ActivePanel::Settings;
                s.settings_tab = SettingsTab::Safety;
            }),
            ("history", |s: &mut KotoState| {
                s.active_panel = ActivePanel::History
            }),
        ],
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("Koto", (960.0, 640.0), KotoState::new, ui::view)
    };

    let initial_settings = AppSettings::load();
    let initial_hotkey = initial_settings.validated_hotkey();
    let has_scene = std::env::args().any(|arg| arg == "--scene");

    let mut app = App::new(spec)
        .titlebar(titlebar)
        .keep_running()
        .srgb_blend(true)
        .prewarm_effects(true)
        .on_key_up_capture(on_key_up_capture)
        .on_focus(on_window_focus)
        .on_visibility(on_window_visibility)
        .on_close(on_window_close)
        .global_shortcut_hold(&initial_hotkey, on_global_dictation_shortcut);

    let app_handle = app.handle();
    let end_handle = app_handle.clone();
    let cancel_handle = app_handle.clone();
    let pill_overlay = app.overlay(
        ui::pill::configured_overlay(),
        ui::pill::PillOverlayState::with_actions(ui::pill::PillActions {
            on_end: Arc::new(move || {
                end_handle.update(|s, _| s.set_listening(false));
            }),
            on_cancel: Arc::new(move || {
                cancel_handle.update(|s, _| s.cancel_dictation());
            }),
        }),
    );

    let move_handle = app_handle.clone();
    let resize_handle = app_handle.clone();
    let transcript_overlay = app.overlay(
        ui::transcript::configured_overlay(
            initial_settings.transcript_locked,
            initial_settings.transcript_pos,
            initial_settings.transcript_size,
        ),
        ui::transcript::TranscriptOverlayState::with_actions(
            initial_settings.transcript_locked,
            initial_settings.transcript_size,
            initial_settings.transcript_pos,
            ui::transcript::TranscriptActions {
                on_move: Arc::new(move |pos| {
                    move_handle.update(move |s, _| s.on_transcript_moved(pos));
                }),
                on_resize: Arc::new(move |pos, size, commit| {
                    resize_handle.update(move |s, _| s.on_transcript_resized(pos, size, commit));
                }),
            },
        ),
    );

    let tray = if !rune::is_headless() {
        tray::TrayController::spawn(app_handle, initial_settings.hotkey_display())
    } else {
        None
    };

    if tray.is_some() && initial_settings.start_in_tray && !has_scene && !rune::is_headless() {
        app = app.windowless();
    }

    let tray_for_state = tray.clone();

    app.init(move || {
        let mut state = KotoState::new();
        state.attach_pill_overlay(pill_overlay);
        state.attach_transcript_overlay(transcript_overlay);
        if let Some(tray) = tray_for_state {
            state.attach_tray(tray);
        }
        state
    })
    .run();

    if let Some(tray) = tray {
        tray.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    #[test]
    fn space_toggles_listening_while_settings_panel_is_open() {
        let mut state = KotoState::new();
        state.active_panel = ActivePanel::Settings;
        let mut rt = Runtime::new(state, ui::view, (960.0, 640.0), Env::new(true, 1.0));
        rt.on_key = Some(on_key);
        rt.frame(0.0);

        assert!(!rt.state.shared.is_listening);
        rt.key(KeyEvent {
            key: Key::Text(" ".into()),
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.shared.is_listening);
    }

    #[test]
    fn push_to_talk_holds_and_releases_listening_on_space() {
        let spec = AppSpec {
            on_key: Some(on_key),
            ..AppSpec::new("Koto", (960.0, 640.0), KotoState::new, ui::view)
        };
        let mut rt = App::new(spec)
            .on_key_up_capture(on_key_up_capture)
            .on_focus(on_window_focus)
            .headless_runtime((960.0, 640.0), Env::new(true, 1.0));
        rt.window_focus(true);
        rt.update(|s, _| s.set_dictation_mode(DictationMode::PushToTalk));
        rt.frame(0.0);

        assert!(!rt.state.shared.is_listening);
        rt.key(KeyEvent {
            key: Key::Text(" ".into()),
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.shared.is_listening);

        let consumed = rt.key_up(KeyEvent {
            key: Key::Text(" ".into()),
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(consumed);
        assert!(!rt.state.shared.is_listening);

        // Losing window focus while holding Space in PushToTalk must also release listening.
        rt.key(KeyEvent {
            key: Key::Text(" ".into()),
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.shared.is_listening);

        rt.window_focus(false);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.shared.is_listening);
    }

    #[test]
    fn escape_cancels_active_listening_without_queueing_finalize() {
        let mut rt = Runtime::new(
            KotoState::new(),
            ui::view,
            (960.0, 640.0),
            Env::new(true, 1.0),
        );
        rt.on_key = Some(on_key);
        rt.frame(0.0);

        rt.key(KeyEvent {
            key: Key::Text(" ".into()),
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.shared.is_listening);

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(2.0 / 60.0);
        assert!(!rt.state.shared.is_listening);
        assert!(!rt.state.dictation.has_pending());
    }

    #[test]
    fn close_button_hides_to_tray_when_enabled_and_quits_when_disabled() {
        let spec = AppSpec::new("Koto", (960.0, 640.0), KotoState::new, ui::view);
        let mut rt_tray = App::new(spec)
            .keep_running()
            .on_close(on_window_close)
            .headless_runtime((960.0, 640.0), Env::new(true, 1.0));
        rt_tray.window_focus(true);
        rt_tray.update(|s, _| {
            s.attach_tray(tray::TrayController::dummy_for_test());
            s.set_window_visible(true);
            s.set_close_to_tray(true);
        });
        rt_tray.frame(0.0);
        let (cx, cy) = rt_tray.find("win-close").unwrap();
        rt_tray.pointer_down(cx, cy);
        rt_tray.pointer_up(cx, cy);
        rt_tray.frame(1.0 / 60.0);
        assert_eq!(rt_tray.shell_request, Some(rune::Shell::Close));

        assert_eq!(rt_tray.request_close(), rune::CloseResponse::Close);
        assert!(rt_tray.window_closed());
        assert!(!rt_tray.quitted());
        assert_ne!(rt_tray.shell_request, Some(rune::Shell::Quit));
        assert!(!rt_tray.state.window_focused);
        assert!(!rt_tray.state.window_visible);

        // Without a native tray, close must quit even if close_to_tray is enabled.
        let spec_no_tray = AppSpec::new("Koto", (960.0, 640.0), KotoState::new, ui::view);
        let mut rt_no_tray = App::new(spec_no_tray)
            .keep_running()
            .on_close(on_window_close)
            .headless_runtime((960.0, 640.0), Env::new(true, 1.0));
        rt_no_tray.update(|s, _| s.set_close_to_tray(true));
        rt_no_tray.frame(0.0);
        assert_eq!(rt_no_tray.request_close(), rune::CloseResponse::Close);
        assert_eq!(rt_no_tray.shell_request, Some(rune::Shell::Quit));

        let spec_quit = AppSpec::new("Koto", (960.0, 640.0), KotoState::new, ui::view);
        let mut rt_quit = App::new(spec_quit)
            .keep_running()
            .on_close(on_window_close)
            .headless_runtime((960.0, 640.0), Env::new(true, 1.0));
        rt_quit.update(|s, _| {
            s.attach_tray(tray::TrayController::dummy_for_test());
            s.set_close_to_tray(false);
        });
        rt_quit.frame(0.0);
        let (qx, qy) = rt_quit.find("win-close").unwrap();
        rt_quit.pointer_down(qx, qy);
        rt_quit.pointer_up(qx, qy);
        rt_quit.frame(1.0 / 60.0);
        assert_eq!(rt_quit.shell_request, Some(rune::Shell::Close));

        assert_eq!(rt_quit.request_close(), rune::CloseResponse::Close);
        assert_eq!(rt_quit.shell_request, Some(rune::Shell::Quit));
    }
}
