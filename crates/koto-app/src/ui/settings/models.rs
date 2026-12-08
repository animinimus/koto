use rune::{El, TextStyle, col, el, row, text};

use crate::app_state::KotoState;
use crate::ui::settings::widgets::{status_pill, surface_card};

const MODEL_CATALOG_PREVIEW: [(&str, &str, &str); 3] = [
    (
        "Parakeet Ultra 0.6B (INT8)",
        "Flagship local engine · balanced speed & accuracy",
        "Primary",
    ),
    (
        "Parakeet Realtime 120M",
        "Low-latency streaming draft engine",
        "Fast",
    ),
    (
        "Parakeet TDT v3 (INT8)",
        "Multilingual & punctuation-ready ONNX option",
        "Optional",
    ),
];

/// Transcription tab shell: status overview and local ONNX catalog preview ahead of `koto-asr`.
pub fn render(s: &KotoState) -> El {
    let t = &s.theme;

    let status_banner = surface_card(
        "asr-status-banner",
        t,
        col()
            .gap(4.0)
            .child(
                row()
                    .center_y()
                    .gap(8.0)
                    .child(el().size(7.0, 7.0).radius(4.0).fill(t.text_dim))
                    .child(
                        text("Local speech engine not wired yet")
                            .font(TextStyle::new(13.5, 500.0))
                            .color(t.text_primary),
                    ),
            )
            .child(
                text("ONNX Runtime model downloads, backend selection (DirectML / CoreML / CPU), and Silero VAD chunking will connect here in the koto-asr milestone.")
                    .w_full()
                    .wrap()
                    .font(TextStyle::new(12.0, 400.0))
                    .color(t.text_muted),
            ),
    );

    let mut catalog = col().key("model-catalog-preview").w_full().gap(8.0);
    for (idx, (name, desc, tag)) in MODEL_CATALOG_PREVIEW.iter().enumerate() {
        let card = row()
            .key(format!("model-preview-{idx}"))
            .w_full()
            .px(13.0)
            .py(11.0)
            .radius(10.0)
            .fill(t.bg_surface)
            .border(1.0, t.border_subtle)
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(3.0)
                    .child(
                        text(*name)
                            .font(TextStyle::new(13.5, 500.0))
                            .color(t.text_primary),
                    )
                    .child(
                        text(*desc)
                            .w_full()
                            .wrap()
                            .font(TextStyle::new(12.0, 400.0))
                            .color(t.text_muted),
                    ),
            )
            .child(status_pill(
                tag,
                if idx == 0 {
                    t.accent_primary
                } else {
                    t.text_dim
                },
                t,
            ));
        catalog = catalog.child(card);
    }

    col()
        .key("settings-models-tab")
        .w_full()
        .gap(16.0)
        .child(status_banner)
        .child(
            text("Planned Local Models")
                .font(TextStyle::new(12.5, 500.0))
                .color(t.text_muted),
        )
        .child(catalog)
}
