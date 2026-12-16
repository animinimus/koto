use rune::{El, TextStyle, col, el, icon, row, text, text_input};

use crate::app_state::KotoState;
use crate::assets::CANCEL_01;
use crate::settings_store::process_names_match;
use crate::theme::ThemeTokens;
use crate::ui::settings::safety_picker::render_running_picker_dropdown;
use crate::ui::settings::widgets::{
    SegmentOption, StatusTone, pill_button, segmented_pair, status_pill, surface_card,
};

fn add_process_button(theme: &ThemeTokens) -> El {
    el().key("safe-process-add")
        .role("button")
        .label("Add")
        .focusable(true)
        .px(12.0)
        .radius(8.0)
        .fill(theme.bg_surface)
        .border(1.0, theme.border_subtle)
        .hover(theme.bg_surface_hover)
        .press(theme.bg_surface)
        .center()
        .on_press(|s: &mut KotoState| s.add_protected_process())
        .child(
            text("Add")
                .font(TextStyle::new(12.0, 500.0))
                .color(theme.text_primary),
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

    let (chip_label, chip_tone) = if blocked_by_process {
        ("Active", StatusTone::Amber)
    } else if s.safe_mode_session_override {
        ("Session Override", StatusTone::Amber)
    } else if s.app_settings.auto_paste {
        ("Ready", StatusTone::Green)
    } else {
        ("Paused", StatusTone::Neutral)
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
                        .child(status_pill(chip_label, chip_tone, t)),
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
            .child(segmented_pair(
                SegmentOption {
                    key: "safe-autopaste-on",
                    label: "On",
                    active: effective_on,
                    amber: s.safe_mode_session_override,
                    on_press: |s: &mut KotoState| s.request_auto_paste_on(),
                },
                SegmentOption {
                    key: "safe-autopaste-off",
                    label: "Off",
                    active: !effective_on,
                    amber: blocked_by_process,
                    on_press: |s: &mut KotoState| s.set_auto_paste_off(),
                },
                t,
            )),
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
        .items_stretch()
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
                .border(
                    1.0,
                    if s.safe_running_picker_open {
                        t.accent_primary
                    } else {
                        t.border_subtle
                    },
                )
                .color(t.text_primary)
                .placeholder("Type or pick a running process…", t.text_dim)
                .caret(t.accent_primary, t.accent_soft)
                .on_edit(|s: &mut KotoState| &mut s.safe_process_input)
                .on_input_change(|s: &mut KotoState, _| {
                    s.safe_process_error = None;
                    s.safe_picker_suppressed = false;
                    s.open_running_process_picker();
                })
                .on_any_press(|s: &mut KotoState, _, _, _| {
                    s.safe_picker_suppressed = false;
                    s.open_running_process_picker();
                })
                .on_submit(|s: &mut KotoState, _| s.add_protected_process()),
        )
        .child(add_process_button(t));

    let mut combobox = col()
        .key("safe-process-combobox")
        .w_full()
        .gap(8.0)
        .on_focus_within_change(|s: &mut KotoState, within, _| {
            if within {
                if !s.safe_picker_suppressed {
                    s.open_running_process_picker();
                }
                s.safe_picker_suppressed = false;
            } else {
                s.safe_running_picker_open = false;
            }
        })
        .child(add_row);

    if s.safe_running_picker_open {
        combobox = combobox.child(render_running_picker_dropdown(s));
    }

    let mut process_section = col()
        .key("safe-process-section")
        .w_full()
        .gap(10.0)
        .child(proc_header)
        .child(combobox);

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
