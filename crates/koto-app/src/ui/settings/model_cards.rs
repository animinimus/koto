use koto_asr::{
    DownloadStatus, ModelId, format_bytes, installed_size_bytes, is_model_installed, model_dir_for,
};
use rune::{El, TextStyle, col, el, icon, row, text};

use crate::app_state::KotoState;
use crate::assets::{DELETE_02, DOWNLOAD_01};
use crate::theme::ThemeTokens;
use crate::ui::settings::widgets::pill_button;

/// Renders a single local ONNX model catalog card with install status, progress, and actions.
pub fn render_model_card(
    model_id: ModelId,
    is_selected: bool,
    dl_status: &DownloadStatus,
    any_downloading: bool,
    delete_error: Option<&str>,
    theme: &ThemeTokens,
) -> El {
    let desc = model_id.descriptor();
    let installed = is_model_installed(model_id, None);
    let size_label = if installed {
        model_dir_for(model_id, None)
            .map(|d| format_bytes(installed_size_bytes(&d)))
            .unwrap_or_else(|| desc.size_hint.to_string())
    } else {
        desc.size_hint.to_string()
    };

    let downloading_this = match dl_status {
        DownloadStatus::Running { model_id: m, .. } if *m == model_id => Some(dl_status),
        _ => None,
    };
    let failed_this = match dl_status {
        DownloadStatus::Failed { model_id: m, error } if *m == model_id => Some(error.as_str()),
        _ => None,
    };

    let id_slug = desc.id.dir_name();
    let active_highlight = is_selected && installed;

    let info_col = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .center_y()
                .gap(8.0)
                .child(
                    text(desc.title)
                        .min_w(0.0)
                        .truncate()
                        .font(TextStyle::new(13.5, 500.0))
                        .color(theme.text_primary),
                )
                .child(
                    el().px(6.0)
                        .py(2.0)
                        .radius(5.0)
                        .fill(theme.bg_canvas)
                        .child(
                            text(desc.badge)
                                .font(TextStyle::new(11.0, 450.0))
                                .color(theme.text_muted),
                        ),
                ),
        )
        .child(
            text(desc.subtitle)
                .w_full()
                .wrap()
                .font(TextStyle::new(12.0, 400.0))
                .color(theme.text_muted),
        )
        .child(
            text(format!("{} · {}", desc.languages, size_label))
                .font(TextStyle::new(11.5, 450.0))
                .color(theme.text_dim),
        );

    let actions = render_model_actions(
        model_id,
        id_slug,
        installed,
        is_selected,
        downloading_this.is_some(),
        any_downloading,
        theme,
    );

    let mut card = col()
        .key(format!("model-card-{id_slug}"))
        .w_full()
        .px(13.0)
        .py(11.0)
        .radius(10.0)
        .fill(if active_highlight {
            theme.accent_soft
        } else {
            theme.bg_surface
        })
        .border(
            1.0,
            if active_highlight {
                theme.accent_primary
            } else {
                theme.border_subtle
            },
        )
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .gap(10.0)
                .child(info_col)
                .child(actions),
        );

    if let Some(DownloadStatus::Running {
        current_file,
        file_index,
        total_files,
        total_bytes,
        ..
    }) = downloading_this
    {
        let frac = dl_status.fraction().unwrap_or(0.0);
        let progress_label = if *total_bytes > 0 {
            let pct = (frac * 100.0).round() as u32;
            format!("Downloading {current_file} ({file_index}/{total_files}) · {pct}%")
        } else {
            format!("Downloading {current_file}…")
        };

        card = card.child(
            col()
                .key(format!("dl-progress-{id_slug}"))
                .w_full()
                .gap(4.0)
                .child(
                    el().w_full()
                        .h(4.0)
                        .radius(2.0)
                        .fill(theme.bg_canvas)
                        .child(
                            el().h_full()
                                .w_frac(frac)
                                .radius(2.0)
                                .fill(theme.accent_primary),
                        ),
                )
                .child(
                    text(progress_label)
                        .w_full()
                        .truncate()
                        .font(TextStyle::new(11.5, 450.0))
                        .color(theme.text_muted),
                ),
        );
    }

    if let Some(err) = failed_this {
        card = card.child(
            text(format!("Download failed: {err}"))
                .w_full()
                .wrap()
                .font(TextStyle::new(11.5, 450.0))
                .color(theme.dither_yell),
        );
    }

    if let Some(err) = delete_error {
        card = card.child(
            text(err)
                .key(format!("del-error-{id_slug}"))
                .w_full()
                .wrap()
                .font(TextStyle::new(11.5, 450.0))
                .color(theme.dither_yell),
        );
    }

    card
}

fn render_model_actions(
    model_id: ModelId,
    id_slug: &'static str,
    installed: bool,
    is_selected: bool,
    is_downloading_this: bool,
    any_downloading: bool,
    theme: &ThemeTokens,
) -> El {
    if is_downloading_this {
        return pill_button(
            format!("cancel-{id_slug}"),
            "Cancel",
            false,
            theme,
            |s: &mut KotoState| s.cancel_asr_download(),
        );
    }

    if installed {
        let use_btn = pill_button(
            format!("use-{id_slug}"),
            if is_selected { "Active" } else { "Use" },
            is_selected,
            theme,
            move |s: &mut KotoState| s.select_asr_model(model_id),
        );
        let del_btn = el()
            .key(format!("del-{id_slug}"))
            .role("button")
            .label(format!("Delete {}", model_id.descriptor().title))
            .size(28.0, 28.0)
            .radius(7.0)
            .center()
            .fill(theme.bg_canvas)
            .border(1.0, theme.border_subtle)
            .hover(theme.close_hover_bg)
            .press(theme.bg_surface)
            .on_press(move |s: &mut KotoState| s.delete_asr_model(model_id))
            .child(icon(&DELETE_02, 13.0).color(theme.text_muted));

        return row().center_y().gap(6.0).child(use_btn).child(del_btn);
    }

    let fg = if any_downloading {
        theme.text_dim
    } else {
        theme.text_primary
    };
    let mut dl_btn = row()
        .key(format!("dl-{id_slug}"))
        .role("button")
        .label(format!("Download {}", model_id.descriptor().title))
        .px(10.0)
        .py(6.0)
        .radius(7.0)
        .fill(theme.bg_canvas)
        .border(
            1.0,
            if any_downloading {
                theme.border_subtle
            } else {
                theme.border_strong
            },
        )
        .center_y()
        .gap(6.0)
        .child(icon(&DOWNLOAD_01, 13.0).color(fg))
        .child(text("Download").font(TextStyle::new(12.0, 450.0)).color(fg));

    if !any_downloading {
        dl_btn = dl_btn
            .hover(theme.bg_surface_hover)
            .press(theme.bg_surface)
            .on_press(move |s: &mut KotoState| s.download_asr_model(model_id));
    }

    dl_btn
}
