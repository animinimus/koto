use rune::{Env, Key, KeyEvent, Mods, Runtime};

use crate::app_state::{ActivePanel, KotoState, SettingsTab};
use crate::settings_store::default_protected_processes;
use crate::ui::view;

fn open_safety_runtime(detected: Option<&str>) -> Runtime<KotoState> {
    let mut state = KotoState::new();
    state.active_panel = ActivePanel::Settings;
    state.settings_tab = SettingsTab::Safety;
    state.detected_protected_process = detected.map(str::to_string);
    let mut rt = Runtime::new(state, view, (960.0, 640.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn click_key(rt: &mut Runtime<KotoState>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("expected element key `{key}` to be present"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

#[test]
fn safety_tab_hides_notice_by_default_and_toggles_auto_paste() {
    let mut rt = open_safety_runtime(None);

    assert!(rt.find("safe-mode-active-notice").is_none());
    assert!(rt.find("safe-mode-heading").is_some());
    assert!(rt.find("safe-mode-status-chip").is_some());
    assert!(rt.find("safe-mode-autopaste-card").is_some());
    assert!(rt.find("safe-process-list").is_some());
    assert!(rt.find("safe-process-reset").is_none());
    assert!(rt.state.effective_auto_paste());

    click_key(&mut rt, "safe-autopaste-off");
    assert!(!rt.state.app_settings.auto_paste);
    assert!(!rt.state.effective_auto_paste());
    assert!(rt.find("safe-override-modal").is_none());

    click_key(&mut rt, "safe-autopaste-on");
    assert!(rt.state.app_settings.auto_paste);
    assert!(rt.state.effective_auto_paste());
    assert!(rt.find("safe-override-modal").is_none());
}

#[test]
fn detected_process_shows_notice_and_requires_session_override_confirmation() {
    let mut rt = open_safety_runtime(Some("vgc.exe"));

    assert!(rt.find("safe-mode-active-notice").is_some());
    assert!(!rt.state.effective_auto_paste());
    assert_eq!(rt.state.blocked_process_for_paste(), Some("vgc.exe"));

    click_key(&mut rt, "safe-autopaste-on");
    assert!(rt.state.safe_mode_override_confirm_open);
    assert!(rt.find("safe-override-modal").is_some());
    assert!(!rt.state.effective_auto_paste());

    // Escape closes only the confirmation dialog, keeping Settings open.
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(2.0 / 60.0);
    assert!(!rt.state.safe_mode_override_confirm_open);
    assert_eq!(rt.state.active_panel, ActivePanel::Settings);
    assert!(!rt.state.effective_auto_paste());

    // Confirming enables Auto-Paste for this session only.
    click_key(&mut rt, "safe-autopaste-on");
    assert!(rt.find("safe-override-modal").is_some());
    click_key(&mut rt, "safe-override-confirm");
    assert!(!rt.state.safe_mode_override_confirm_open);
    assert!(rt.state.safe_mode_session_override);
    assert!(rt.state.effective_auto_paste());
    assert_eq!(rt.state.blocked_process_for_paste(), None);
    assert!(rt.find("safe-mode-active-notice").is_none());

    // Turning Auto-Paste back off clears the session override.
    click_key(&mut rt, "safe-autopaste-off");
    assert!(!rt.state.safe_mode_session_override);
    assert!(!rt.state.effective_auto_paste());

    // Confirming override while saved auto_paste was false keeps saved auto_paste false.
    assert!(!rt.state.app_settings.auto_paste);
    click_key(&mut rt, "safe-autopaste-on");
    assert!(rt.find("safe-override-modal").is_some());
    click_key(&mut rt, "safe-override-confirm");
    assert!(rt.state.safe_mode_session_override);
    assert!(rt.state.effective_auto_paste());
    assert!(!rt.state.app_settings.auto_paste);

    // Re-clicking On while session override is active must not persist auto_paste = true.
    click_key(&mut rt, "safe-autopaste-on");
    assert!(rt.state.safe_mode_session_override);
    assert!(!rt.state.app_settings.auto_paste);
}

#[test]
fn process_list_supports_add_with_spaces_duplicate_guard_remove_and_reset() {
    let mut rt = open_safety_runtime(None);
    let initial_len = rt.state.app_settings.protected_processes.len();

    click_key(&mut rt, "safe-process-input");
    for ch in "Path Of Exile 2.exe".chars() {
        rt.key(KeyEvent {
            key: Key::Text(ch.to_string()),
            mods: Mods::default(),
        });
    }
    rt.frame(2.0 / 60.0);
    assert!(
        !rt.state.shared.is_listening,
        "typing spaces inside process input must not trigger dictation"
    );

    click_key(&mut rt, "safe-process-add");
    assert_eq!(
        rt.state.app_settings.protected_processes.len(),
        initial_len + 1
    );
    assert_eq!(
        rt.state
            .app_settings
            .protected_processes
            .last()
            .map(String::as_str),
        Some("Path Of Exile 2.exe")
    );
    assert!(rt.state.safe_process_input.text.is_empty());
    assert!(rt.find("safe-process-reset").is_some());

    // Duplicate check rejects case-insensitive re-add.
    rt.state.safe_process_input = rune::TextEdit::new("path of exile 2.exe");
    click_key(&mut rt, "safe-process-add");
    assert_eq!(
        rt.state.app_settings.protected_processes.len(),
        initial_len + 1
    );
    assert!(rt.find("safe-process-error").is_some());

    // Remove first default entry, then restore defaults.
    click_key(&mut rt, "safe-process-remove-0");
    assert_eq!(rt.state.app_settings.protected_processes.len(), initial_len);

    click_key(&mut rt, "safe-process-reset");
    assert_eq!(
        rt.state.app_settings.protected_processes,
        default_protected_processes()
    );
    assert!(rt.find("safe-process-reset").is_none());
}

#[test]
fn add_row_controls_match_input_height_and_running_picker_toggles_processes() {
    let mut state = KotoState::new();
    state.active_panel = ActivePanel::Settings;
    state.settings_tab = SettingsTab::Safety;
    state.running_processes = vec![
        "chrome.exe".to_string(),
        "Discord.exe".to_string(),
        "PathOfExileSteam.exe".to_string(),
    ];
    let mut rt = Runtime::new(state, view, (960.0, 640.0), Env::new(true, 1.0));
    rt.frame(0.0);

    let height_of = |rt: &Runtime<KotoState>, key: &str| -> f32 {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing element {key}"))
            .rect[3]
    };

    let input_h = height_of(&rt, "safe-process-input");
    let picker_h = height_of(&rt, "safe-running-picker-trigger");
    let add_h = height_of(&rt, "safe-process-add");
    assert!(
        (input_h - add_h).abs() < 0.5 && (input_h - picker_h).abs() < 0.5,
        "expected equal control heights: input={input_h}, picker={picker_h}, add={add_h}"
    );

    // Open Running picker and click an item to add it.
    click_key(&mut rt, "safe-running-picker-trigger");
    assert!(rt.state.safe_running_picker_open);
    assert!(rt.find("safe-running-picker-list").is_some());

    // Filter live by typing into the input.
    click_key(&mut rt, "safe-process-input");
    for ch in "zzz".chars() {
        rt.key(KeyEvent {
            key: Key::Text(ch.to_string()),
            mods: Mods::default(),
        });
    }
    rt.frame(2.0 / 60.0);
    assert!(rt.find("safe-running-option-0").is_none());
    assert!(rt.find("safe-running-empty").is_some());

    for _ in 0..3 {
        rt.key(KeyEvent {
            key: Key::Backspace,
            mods: Mods::default(),
        });
    }
    for ch in "exile".chars() {
        rt.key(KeyEvent {
            key: Key::Text(ch.to_string()),
            mods: Mods::default(),
        });
    }
    rt.frame(3.0 / 60.0);
    assert!(rt.find("safe-running-option-0").is_some());
    assert!(rt.find("safe-running-option-1").is_none());

    click_key(&mut rt, "safe-running-option-0");
    assert!(
        rt.state
            .app_settings
            .protected_processes
            .iter()
            .any(|p| p == "PathOfExileSteam.exe")
    );

    // Clicking an already-added item toggles it back off.
    click_key(&mut rt, "safe-running-option-0");
    assert!(
        !rt.state
            .app_settings
            .protected_processes
            .iter()
            .any(|p| p == "PathOfExileSteam.exe")
    );

    // Escape closes the picker dropdown cleanly.
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(4.0 / 60.0);
    assert!(!rt.state.safe_running_picker_open);
    assert!(rt.find("safe-running-picker-list").is_none());
}
