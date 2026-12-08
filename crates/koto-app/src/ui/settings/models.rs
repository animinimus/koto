use koto_asr::{DownloadStatus, EngineLoadState, ExecutionMode, ModelId, is_model_installed};
use rune::{El, FileDialogOptions, TextStyle, Tx, col, el, row, text};

use crate::app_state::KotoState;
use crate::ui::settings::model_cards::render_model_card;
use crate::ui::settings::widgets::{pill_button, pill_button_tx, surface_card};

/// Transcription tab: engine/VAD status, live preview, hardware execution, local ONNX models, and custom folder.
pub fn render(s: &KotoState) -> El {
    let t = &s.theme;
    let settings = &s.asr_settings;
    let snap = &s.asr_snap;
    let dl_status = &s.asr_download;
    let any_downloading = matches!(dl_status, DownloadStatus::Running { .. });

    let (status_color, status_text) = match &snap.engine_state {
        EngineLoadState::Ready {
            model_label,
            backend_label,
            is_streaming,
        } => {
            let mode = if *is_streaming {
                "Live stream"
            } else {
                "Utterance"
            };
            (
                t.accent_green,
                format!("{model_label} · {backend_label} · {mode}"),
            )
        }
        EngineLoadState::Loading(name) => (
            t.accent_primary,
            format!("Loading {name} into ONNX Runtime…"),
        ),
        EngineLoadState::NoModelDownloaded => (
            t.text_dim,
            "No model installed yet · Download a model below to start transcribing".to_string(),
        ),
        EngineLoadState::ModelNotLoaded => (
            t.text_dim,
            "Select an installed model or set a local folder path".to_string(),
        ),
        EngineLoadState::Error(err) => (t.dither_yell, format!("Engine error: {err}")),
    };

    let vad_label = if snap.vad_ready {
        "Silero VAD ready"
    } else {
        "Silero VAD downloads automatically with your first model"
    };

    let status_banner = surface_card(
        "asr-status-banner",
        t,
        col()
            .gap(4.0)
            .child(
                row()
                    .w_full()
                    .min_w(0.0)
                    .center_y()
                    .gap(8.0)
                    .child(el().size(7.0, 7.0).radius(4.0).fill(status_color))
                    .child(
                        text(status_text)
                            .key("asr-engine-status-text")
                            .grow(1.0)
                            .min_w(0.0)
                            .wrap()
                            .font(TextStyle::new(13.5, 500.0))
                            .color(t.text_primary),
                    ),
            )
            .child(
                text(vad_label)
                    .key("asr-vad-status-text")
                    .w_full()
                    .wrap()
                    .font(TextStyle::new(12.0, 400.0))
                    .color(t.text_muted),
            ),
    );

    let live_preview_row = row()
        .key("asr-live-preview-row")
        .w_full()
        .center_y()
        .justify_between()
        .gap(12.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Live Preview")
                        .font(TextStyle::new(13.5, 500.0))
                        .color(t.text_primary),
                )
                .child(
                    text("Stream interim words in real time while speaking.")
                        .w_full()
                        .wrap()
                        .font(TextStyle::new(12.0, 400.0))
                        .color(t.text_muted),
                ),
        )
        .child(pill_button(
            "toggle-live-preview",
            if settings.live_preview { "On" } else { "Off" },
            settings.live_preview,
            t,
            |s: &mut KotoState| s.set_asr_live_preview(!s.asr_settings.live_preview),
        ));

    let exec_mode_row = row()
        .key("asr-exec-mode-row")
        .w_full()
        .center_y()
        .justify_between()
        .gap(12.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Hardware Execution")
                        .font(TextStyle::new(13.5, 500.0))
                        .color(t.text_primary),
                )
                .child(
                    text(ExecutionMode::AutoDirectMl.description())
                        .w_full()
                        .wrap()
                        .font(TextStyle::new(12.0, 400.0))
                        .color(t.text_muted),
                ),
        )
        .child(
            row()
                .center_y()
                .gap(6.0)
                .child(pill_button(
                    "exec-auto-dml",
                    ExecutionMode::AutoDirectMl.label(),
                    settings.execution_mode == ExecutionMode::AutoDirectMl,
                    t,
                    |s: &mut KotoState| s.set_asr_execution_mode(ExecutionMode::AutoDirectMl),
                ))
                .child(pill_button(
                    "exec-cpu",
                    ExecutionMode::Cpu.label(),
                    settings.execution_mode == ExecutionMode::Cpu,
                    t,
                    |s: &mut KotoState| s.set_asr_execution_mode(ExecutionMode::Cpu),
                )),
        );

    let mut catalog = col().key("model-catalog").w_full().gap(8.0);
    for model_id in ModelId::ALL_CATALOG {
        let delete_err = s
            .asr_delete_error
            .as_ref()
            .and_then(|(id, msg)| (*id == model_id).then_some(msg.as_str()));
        catalog = catalog.child(render_model_card(
            model_id,
            settings.active_model == model_id,
            dl_status,
            any_downloading,
            delete_err,
            t,
        ));
    }

    let custom_card = render_custom_folder_card(s);

    col()
        .key("settings-models-tab")
        .w_full()
        .gap(16.0)
        .child(status_banner)
        .child(live_preview_row)
        .child(exec_mode_row)
        .child(
            col()
                .w_full()
                .gap(8.0)
                .child(
                    text("Local Speech Models")
                        .font(TextStyle::new(12.5, 500.0))
                        .color(t.text_muted),
                )
                .child(catalog),
        )
        .child(custom_card)
}

fn render_custom_folder_card(s: &KotoState) -> El {
    let t = &s.theme;
    let settings = &s.asr_settings;
    let custom_installed =
        is_model_installed(ModelId::CustomLocal, settings.custom_model_dir.as_deref());
    let custom_active = settings.active_model == ModelId::CustomLocal;

    let mut actions = row()
        .center_y()
        .gap(6.0)
        .child(pill_button_tx(
            "custom-browse-path",
            "Browse",
            false,
            t,
            |_: &mut KotoState, tx: &mut Tx| {
                let opts = FileDialogOptions {
                    title: "Select Local ONNX Model Folder".into(),
                    ..Default::default()
                };
                tx.open_folder(opts, |s: &mut KotoState, res, _| {
                    if let Ok(Some(path)) = res {
                        s.set_custom_model_dir(Some(path.to_string_lossy().into_owned()));
                    }
                });
            },
        ))
        .child(pill_button_tx(
            "custom-paste-path",
            "Paste Path",
            false,
            t,
            |_: &mut KotoState, tx: &mut Tx| {
                tx.read_clipboard(|s: &mut KotoState, content, _| {
                    let pasted = content.text().trim();
                    if !pasted.is_empty() {
                        s.set_custom_model_dir(Some(pasted.to_string()));
                    }
                });
            },
        ));

    if custom_installed {
        actions = actions.child(pill_button(
            "custom-use-path",
            if custom_active { "Active" } else { "Use" },
            custom_active,
            t,
            |s: &mut KotoState| s.select_asr_model(ModelId::CustomLocal),
        ));
    }

    if settings.custom_model_dir.is_some() {
        actions = actions.child(pill_button(
            "custom-clear-path",
            "Clear",
            false,
            t,
            |s: &mut KotoState| s.clear_custom_model_dir(),
        ));
    }

    let path_label = match &settings.custom_model_dir {
        Some(path) if !path.trim().is_empty() => path.clone(),
        _ => "No custom folder set (browse or paste a Parakeet EOU, Nemotron, or Parakeet TDT folder path)".to_string(),
    };

    let mut body = col()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .gap(8.0)
                .child(
                    text("Custom Local ONNX Folder")
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate()
                        .font(TextStyle::new(13.5, 500.0))
                        .color(t.text_primary),
                )
                .child(actions),
        )
        .child(
            text(path_label)
                .key("custom-model-path-text")
                .w_full()
                .wrap()
                .font(TextStyle::new(12.0, 400.0))
                .color(if custom_installed {
                    t.text_muted
                } else {
                    t.text_dim
                }),
        );

    if settings.custom_model_dir.is_some() && !custom_installed {
        body = body.child(
            text("Folder is missing required ONNX + tokenizer/vocab files.")
                .font(TextStyle::new(11.5, 450.0))
                .color(t.dither_yell),
        );
    }

    col()
        .key("custom-local-card")
        .w_full()
        .px(13.0)
        .py(11.0)
        .radius(10.0)
        .fill(if custom_active && custom_installed {
            t.accent_soft
        } else {
            t.bg_surface
        })
        .border(
            1.0,
            if custom_active && custom_installed {
                t.accent_primary
            } else {
                t.border_subtle
            },
        )
        .child(body)
}
