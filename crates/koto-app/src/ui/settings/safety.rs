use rune::{Color, El, TextStyle, col, el, icon, row, text, text_input};

use crate::app_state::KotoState;
use crate::assets::CANCEL_01;
use crate::settings_store::process_names_match;
use crate::theme::ThemeTokens;
use crate::ui::settings::widgets::{pill_button, status_pill, surface_card};

fn toggle_chip(
    key: &'static str,
    label: &'static str,
    active: bool,
    amber: bool,
    theme: &ThemeTokens,
    on_press: impl Fn(&mut KotoState) + 'static,
) -> El {
    let fill = if active && amber {
        theme.accent_amber_soft
    } else if active {
        theme.accent_soft
    } else {
        theme.bg_canvas
    };
    let border = if active && amber {
        theme.accent_amber
    } else if active {
        theme.accent_primary
    } else {
        theme.border_subtle
    };
    let text_color = if active && amber {
        theme.accent_amber
    } else if active {
        theme.text_primary
    } else {
        theme.text_muted
    };

    el().key(key)
        .role("button")
        .label(label)
        .checked(active)
        .focusable(true)
        .px(10.0)
        .py(5.0)
        .radius(7.0)
        .fill(fill)
        .border(1.0, border)
        .hover(theme.bg_surface_hover)
        .press(theme.bg_surface)
        .center()
        .on_press(on_press)
        .child(
            text(label)
                .font(TextStyle::new(12.0, if active { 500.0 } else { 450.0 }))
                .color(text_color),
        )
}

fn process_chip(idx: usize, proc_name: &str, is_running: bool, theme: &ThemeTokens) -> El {
    let remove_btn = el()
        .key(format!("safe-process-remove-{idx}"))
        .role("button")
        .label(format!("Remove {proc_name}"))
        .size(16.0, 16.0)
        .radius(4.0)
        .center()
        .hover(theme.bg_surface_hover)
        .press(theme.bg_surface)
        .on_press(move |s: &mut KotoState| s.remove_protected_process(idx))
        .child(icon(&CANCEL_01, 10.0).color(if is_running {
            theme.accent_amber
        } else {
            theme.text_dim
        }));

    let mut chip = row()
        .key(format!("safe-process-item-{idx}"))
        .shrink_by(0.0)
        .center_y()
        .gap(6.0)
        .pl(9.0)
        .pr(6.0)
        .py(4.5)
        .radius(7.0)
        .fill(if is_running {
            theme.accent_amber_soft
        } else {
            theme.bg_surface
        })
        .border(
            1.0,
            if is_running {
                theme.accent_amber.alpha(0.65)
            } else {
                theme.border_subtle
            },
        );

    if is_running {
        chip = chip.child(el().size(6.0, 6.0).radius(3.0).fill(theme.accent_amber));
    }

    chip.child(
        text(proc_name)
            .font(TextStyle::new(12.0, 450.0))
            .color(if is_running {
                theme.accent_amber
            } else {
                theme.text_primary
            }),
    )
    .child(remove_btn)
}

/// Safety tab: dynamic process-block notice, Safe Mode Auto-Paste toggle, and managed process list.
pub fn render(s: &KotoState) -> El {
    let t = &s.theme;
    let blocked_by_process = s.is_auto_paste_blocked_by_process();
    let effective_on = s.effective_auto_paste();

    let mut root = col().key("settings-safety-tab").w_full().gap(16.0);

    if let Some(proc_name) = s.detected_protected_process.as_deref()
        && !s.safe_mode_session_override
    {
        let notice = row()
            .key("safe-mode-active-notice")
            .w_full()
            .px(12.0)
            .py(9.0)
            .radius(9.0)
            .fill(t.accent_amber_soft)
            .border(1.0, t.accent_amber.alpha(0.60))
            .center_y()
            .gap(8.0)
            .child(el().size(7.0, 7.0).radius(4.0).fill(t.accent_amber))
            .child(
                text(format!(
                    "Auto-pasting is disabled because {proc_name} is running."
                ))
                .grow(1.0)
                .min_w(0.0)
                .wrap()
                .font(TextStyle::new(12.5, 500.0))
                .color(t.accent_amber),
            );
        root = root.child(notice);
    }

    let (chip_label, chip_color) = if blocked_by_process {
        ("Active", t.accent_amber)
    } else if s.safe_mode_session_override && s.detected_protected_process.is_some() {
        ("Session Override", t.accent_amber)
    } else if s.app_settings.auto_paste {
        ("Ready", t.accent_green)
    } else {
        ("Paused", t.text_dim)
    };

    let header = col()
        .key("safe-mode-header")
        .w_full()
        .gap(5.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(10.0)
                .child(
                    text("Safe Mode")
                        .key("safe-mode-heading")
                        .font(TextStyle::new(19.0, 600.0))
                        .color(t.text_primary),
                )
                .child(
                    el().key("safe-mode-status-chip")
                        .child(status_pill(chip_label, chip_color, t)),
                ),
        )
        .child(
            text("Switches dictation output to Clipboard-Only whenever any listed process is running.")
                .w_full()
                .wrap()
                .font(TextStyle::new(12.0, 400.0))
                .color(t.text_muted),
        );

    let auto_paste_card = surface_card(
        "safe-mode-autopaste-card",
        t,
        row()
            .w_full()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                text("Auto-Paste")
                    .font(TextStyle::new(13.5, 500.0))
                    .color(t.text_primary),
            )
            .child(
                row()
                    .center_y()
                    .gap(6.0)
                    .child(toggle_chip(
                        "safe-autopaste-on",
                        "On",
                        effective_on,
                        s.safe_mode_session_override && s.detected_protected_process.is_some(),
                        t,
                        |s: &mut KotoState| s.request_auto_paste_on(),
                    ))
                    .child(toggle_chip(
                        "safe-autopaste-off",
                        "Off",
                        !effective_on,
                        blocked_by_process,
                        t,
                        |s: &mut KotoState| s.set_auto_paste_off(),
                    )),
            ),
    );

    let mut proc_header = row().w_full().center_y().justify_between().gap(8.0).child(
        text("Protected Processes")
            .font(TextStyle::new(13.5, 500.0))
            .color(t.text_primary),
    );

    if !s.has_default_protected_processes() {
        proc_header = proc_header.child(pill_button(
            "safe-process-reset",
            "Restore Defaults",
            false,
            t,
            |s: &mut KotoState| s.reset_protected_processes_to_default(),
        ));
    }

    let add_row = row()
        .key("safe-process-add-row")
        .w_full()
        .center_y()
        .gap(8.0)
        .child(
            text_input(&s.safe_process_input, TextStyle::new(12.5, 450.0))
                .key("safe-process-input")
                .label("Process name")
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .px(11.0)
                .py(7.0)
                .radius(8.0)
                .fill(t.bg_surface)
                .border(1.0, t.border_subtle)
                .color(t.text_primary)
                .placeholder("Add process (e.g. PathOfExileSteam.exe)", t.text_dim)
                .caret(t.accent_primary, t.accent_soft)
                .on_edit(|s: &mut KotoState| &mut s.safe_process_input)
                .on_input_change(|s: &mut KotoState, _| s.safe_process_error = None)
                .on_submit(|s: &mut KotoState, _| s.add_protected_process()),
        )
        .child(pill_button(
            "safe-process-add",
            "Add",
            false,
            t,
            |s: &mut KotoState| s.add_protected_process(),
        ));

    let mut process_section = col()
        .key("safe-process-section")
        .w_full()
        .gap(10.0)
        .child(proc_header)
        .child(add_row);

    if let Some(err) = &s.safe_process_error {
        process_section = process_section.child(
            text(err)
                .key("safe-process-error")
                .w_full()
                .wrap()
                .font(TextStyle::new(11.5, 450.0))
                .color(t.accent_amber),
        );
    }

    if s.app_settings.protected_processes.is_empty() {
        process_section = process_section.child(
            text("No processes listed. Add a process name above or restore defaults.")
                .key("safe-process-empty")
                .w_full()
                .wrap()
                .font(TextStyle::new(12.0, 400.0))
                .color(t.text_dim),
        );
    } else {
        let mut chips = row().key("safe-process-list").w_full().flex_wrap().gap(6.0);
        for (idx, proc_name) in s.app_settings.protected_processes.iter().enumerate() {
            let is_running = s
                .detected_protected_process
                .as_deref()
                .is_some_and(|running| process_names_match(running, proc_name));
            chips = chips.child(process_chip(idx, proc_name, is_running, t));
        }
        process_section = process_section.child(chips);
    }

    root.child(header)
        .child(auto_paste_card)
        .child(process_section)
}

/// Renders the confirmation dialog overlaid on top of the blurred Settings panel.
pub fn render_override_confirm_modal(s: &KotoState) -> El {
    let t = &s.theme;
    let proc_name = s
        .detected_protected_process
        .as_deref()
        .unwrap_or("A protected process");

    let confirm_btn = el()
        .key("safe-override-confirm")
        .role("button")
        .label("Yes, Turn On")
        .focusable(true)
        .px(12.0)
        .py(6.0)
        .radius(8.0)
        .fill(t.accent_amber_soft)
        .border(1.0, t.accent_amber)
        .hover(t.bg_surface_hover)
        .press(t.bg_surface)
        .on_press(KotoState::confirm_safe_mode_override)
        .child(
            text("Yes, Turn On")
                .font(TextStyle::new(12.5, 500.0))
                .color(t.accent_amber),
        );

    let cancel_btn = pill_button(
        "safe-override-cancel",
        "Cancel",
        false,
        t,
        KotoState::cancel_safe_mode_override_confirm,
    );

    let dialog = col()
        .key("safe-override-modal")
        .role("alertdialog")
        .label("Turn on Auto-Paste?")
        .modal(true, KotoState::cancel_safe_mode_override_confirm)
        .w(376.0)
        .max_w(376.0)
        .padding(20.0)
        .gap(12.0)
        .radius(14.0)
        .backdrop_blur(18.0)
        .fill(t.bg_glass_elevated)
        .border(1.0, t.accent_amber.alpha(0.65))
        .shadow(8.0, 28.0, Color::BLACK.alpha(0.45))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(el().size(8.0, 8.0).radius(4.0).fill(t.accent_amber))
                .child(
                    text("Turn on Auto-Paste?")
                        .font(TextStyle::new(15.0, 600.0))
                        .color(t.text_primary),
                ),
        )
        .child(
            text(format!(
                "{proc_name} is running right now. Turning Auto-Paste on while this process is active may trigger warnings or get your account banned.\n\nAre you sure you accept the risks? This override only lasts for the current session."
            ))
            .w_full()
            .wrap()
            .font(TextStyle::new(12.5, 400.0))
            .color(t.text_muted),
        )
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(cancel_btn)
                .child(confirm_btn),
        );

    el().key("safe-override-modal-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(16.0)
        .fill(Color::BLACK.alpha(if t.dark { 0.36 } else { 0.22 }))
        .center()
        .child(dialog)
}
