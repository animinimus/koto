mod app_state;
mod assets;
mod dither;
mod theme;
mod ui;

use std::time::Duration;

use rune::{App, AppSpec, Key, KeyEvent, Mods, Titlebar, Tx, WakeKey, Waker};

use crate::app_state::{KotoState, SceneWindow};

const FIELD_WAKE: WakeKey = WakeKey::new(1);

fn setup(s: &mut KotoState, _waker: Waker) {
    if !rune::is_headless() {
        s.start_audio(true);
    }
}

fn poll(s: &mut KotoState, t: f64, tx: &mut Tx) -> bool {
    s.open_pending_scene_window(tx);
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
                s.pending_scene_window = Some(SceneWindow::Settings)
            }),
            ("history", |s: &mut KotoState| {
                s.pending_scene_window = Some(SceneWindow::History)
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
