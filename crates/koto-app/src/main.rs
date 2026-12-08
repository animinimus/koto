mod app_state;
mod assets;
mod dither;
mod theme;
mod ui;

use std::time::Duration;

use rune::{App, AppSpec, Key, KeyEvent, Mods, Titlebar, Tx, WakeKey, Waker};

use crate::app_state::{ActivePanel, KotoState, SettingsTab};

const FIELD_WAKE: WakeKey = WakeKey::new(1);

fn setup(s: &mut KotoState, waker: Waker) {
    if !rune::is_headless() {
        s.start_audio(true);
        s.start_asr(waker);
    }
}

fn poll(s: &mut KotoState, t: f64, tx: &mut Tx) -> bool {
    s.step_frame(t);
    tx.wake_after_key(FIELD_WAKE, Duration::from_millis(s.next_frame_delay_ms()));
    true
}

fn on_key(s: &mut KotoState, ev: &KeyEvent, _: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    match &ev.key {
        Key::Text(t) if t == " " => {
            s.toggle_listening();
            true
        }
        Key::Escape if s.mic_dropdown_open => {
            s.mic_dropdown_open = false;
            true
        }
        Key::Escape if s.active_panel != ActivePanel::None => {
            s.close_panel();
            true
        }
        _ => false,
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
            ("history", |s: &mut KotoState| {
                s.active_panel = ActivePanel::History
            }),
        ],
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("Koto", (960.0, 640.0), KotoState::new, ui::view)
    };

    App::new(spec)
        .titlebar(titlebar)
        .srgb_blend(true)
        .prewarm_effects(true)
        .run();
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
}
