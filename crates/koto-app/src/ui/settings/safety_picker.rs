use rune::{Color, El, ScrollSpec, TextStyle, col, el, icon, row, text};

use crate::app_state::KotoState;
use crate::assets::ARROW_DOWN_01;
use crate::settings_store::process_names_match;
use crate::ui::settings::widgets::pill_button;

/// Button aligned with the process text input that toggles the live running-process picker.
pub fn render_running_picker_button(s: &KotoState) -> El {
    let t = &s.theme;
    let open = s.safe_running_picker_open;

    row()
        .key("safe-running-picker-trigger")
        .role("button")
        .label("Pick running process")
        .checked(open)
        .focusable(true)
        .px(10.0)
        .radius(8.0)
        .fill(if open { t.accent_soft } else { t.bg_surface })
        .border(
            1.0,
            if open {
                t.accent_primary
            } else {
                t.border_subtle
            },
        )
        .hover(t.bg_surface_hover)
        .press(t.bg_surface)
        .center()
        .gap(6.0)
        .on_press(KotoState::toggle_running_process_picker)
        .child(
            text("Running")
                .font(TextStyle::new(12.0, if open { 500.0 } else { 450.0 }))
                .color(if open { t.text_primary } else { t.text_muted }),
        )
        .child(icon(&ARROW_DOWN_01, 13.0).color(if open { t.text_primary } else { t.text_muted }))
}

/// Scrollable picker listing currently running executables (filtered by any text typed in the input).
pub fn render_running_picker_dropdown(s: &KotoState) -> El {
    let t = &s.theme;
    let filter = s.safe_process_input.text.trim().to_ascii_lowercase();

    let header = row()
        .w_full()
        .px(4.0)
        .pb(2.0)
        .center_y()
        .justify_between()
        .child(
            text(if filter.is_empty() {
                "Running Processes".to_string()
            } else {
                format!("Running matching \"{filter}\"")
            })
            .font(TextStyle::new(11.5, 500.0))
            .color(t.text_muted),
        )
        .child(
            el().key("safe-running-refresh")
                .role("button")
                .label("Refresh running processes")
                .px(7.0)
                .py(2.0)
                .radius(6.0)
                .hover(t.bg_surface_hover)
                .press(t.bg_surface)
                .on_press(KotoState::refresh_running_processes)
                .child(
                    text("Refresh")
                        .font(TextStyle::new(11.5, 450.0))
                        .color(t.text_muted),
                ),
        );

    let mut list = col()
        .w_full()
        .max_h(168.0)
        .scroll(ScrollSpec::default())
        .gap(4.0);

    let mut match_count = 0usize;
    for proc_name in &s.running_processes {
        if !filter.is_empty() && !proc_name.to_ascii_lowercase().contains(&filter) {
            continue;
        }
        let idx = match_count;
        match_count += 1;

        let added = s.app_settings.protected_processes.iter().any(|existing| {
            process_names_match(proc_name, existing) || process_names_match(existing, proc_name)
        });
        let name_for_click = proc_name.clone();

        let mut item = row()
            .key(format!("safe-running-option-{idx}"))
            .role("button")
            .label(format!("Toggle {proc_name}"))
            .checked(added)
            .w_full()
            .px(10.0)
            .py(7.0)
            .radius(8.0)
            .fill(if added { t.accent_soft } else { t.bg_surface })
            .border(
                1.0,
                if added {
                    t.accent_primary
                } else {
                    t.border_subtle
                },
            )
            .hover(t.bg_surface_hover)
            .press(t.bg_surface)
            .center_y()
            .justify_between()
            .gap(8.0)
            .on_press(move |s: &mut KotoState| s.pick_running_process(name_for_click.clone()))
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .center_y()
                    .gap(8.0)
                    .child(el().size(6.0, 6.0).radius(3.0).fill(if added {
                        t.accent_green
                    } else {
                        t.text_dim
                    }))
                    .child(
                        text(proc_name)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate()
                            .font(TextStyle::new(12.5, 450.0))
                            .color(if added { t.text_primary } else { t.text_muted }),
                    ),
            );

        if added {
            item = item.child(
                text("Added")
                    .font(TextStyle::new(11.0, 500.0))
                    .color(t.accent_green),
            );
        }

        list = list.child(item);
    }

    if match_count == 0 {
        list = list.child(
            text(if filter.is_empty() {
                "No running processes found."
            } else {
                "No running processes match your filter."
            })
            .key("safe-running-empty")
            .px(6.0)
            .py(8.0)
            .font(TextStyle::new(12.0, 400.0))
            .color(t.text_dim),
        );
    }

    col()
        .key("safe-running-picker-list")
        .w_full()
        .radius(10.0)
        .fill(t.bg_canvas)
        .border(1.0, t.border_strong)
        .padding(8.0)
        .gap(6.0)
        .on_escape(|s: &mut KotoState, _| s.safe_running_picker_open = false)
        .child(header)
        .child(list)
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
