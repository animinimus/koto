use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedModelKind {
    ParakeetEou,
    Nemotron,
    ParakeetTdt,
    CohereNano,
    WhisperTurbo,
}

const ENCODER_DECODER_SUFFIXES: &[&str] = &["_q4", "_q4f16", "_int8", "_quantized", "_fp16", ""];
const ENCODER_DECODER_PREFIXES: &[&str] = &["", "onnx/"];

/// Resolves an `(encoder, decoder)` ONNX file pair inside a Cohere or Whisper directory,
/// preferring a matching quantization suffix first and falling back to independent resolution
/// for hybrid/mixed-precision exports.
pub(crate) fn find_encoder_decoder_pair(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    for prefix in ENCODER_DECODER_PREFIXES {
        for suffix in ENCODER_DECODER_SUFFIXES {
            let enc = dir.join(format!("{prefix}encoder_model{suffix}.onnx"));
            let dec = dir.join(format!("{prefix}decoder_model_merged{suffix}.onnx"));
            if enc.is_file() && dec.is_file() {
                return Some((enc, dec));
            }
        }
    }

    let find_first = |stem: &str| {
        ENCODER_DECODER_PREFIXES.iter().find_map(|prefix| {
            ENCODER_DECODER_SUFFIXES.iter().find_map(|suffix| {
                let candidate = dir.join(format!("{prefix}{stem}{suffix}.onnx"));
                candidate.is_file().then_some(candidate)
            })
        })
    };
    Some((
        find_first("encoder_model")?,
        find_first("decoder_model_merged")?,
    ))
}

fn read_config_json(dir: &Path) -> Option<serde_json::Value> {
    let raw = fs::read_to_string(dir.join("config.json")).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Detects which supported ONNX speech architecture is present inside `dir`.
pub fn detect_model_kind(dir: &Path) -> Option<DetectedModelKind> {
    if !dir.is_dir() {
        return None;
    }

    let has_stream_pair =
        dir.join("encoder.onnx").is_file() && dir.join("decoder_joint.onnx").is_file();
    if has_stream_pair && dir.join("tokenizer.json").is_file() {
        return Some(DetectedModelKind::ParakeetEou);
    }
    if has_stream_pair && dir.join("tokenizer.model").is_file() {
        return Some(DetectedModelKind::Nemotron);
    }

    let has_vocab = dir.join("vocab.txt").is_file();
    let has_tdt_encoder = dir.join("encoder-model.onnx").is_file()
        || dir.join("encoder-model.int8.onnx").is_file()
        || dir.join("encoder.onnx").is_file();
    let has_tdt_decoder = dir.join("decoder_joint-model.onnx").is_file()
        || dir.join("decoder_joint-model.int8.onnx").is_file()
        || dir.join("decoder_joint.onnx").is_file()
        || dir.join("decoder-model.onnx").is_file();
    if has_vocab && has_tdt_encoder && has_tdt_decoder {
        return Some(DetectedModelKind::ParakeetTdt);
    }

    if find_encoder_decoder_pair(dir).is_some() && dir.join("tokenizer.json").is_file() {
        let cfg = read_config_json(dir);
        let model_type = cfg
            .as_ref()
            .and_then(|v| v.get("model_type"))
            .and_then(|v| v.as_str());
        match model_type {
            Some(t) if t.starts_with("cohere_asr") => return Some(DetectedModelKind::CohereNano),
            Some("whisper") => return Some(DetectedModelKind::WhisperTurbo),
            _ => {}
        }
        if dir.join("generation_config.json").is_file() {
            return Some(DetectedModelKind::WhisperTurbo);
        }
        if cfg
            .as_ref()
            .and_then(|v| v.get("decoder_start_token_id"))
            .is_some()
            || (dir.join("encoder_model_q4.onnx_data").is_file()
                && dir.join("decoder_model_merged_q4.onnx_data").is_file())
        {
            return Some(DetectedModelKind::CohereNano);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_model_kind_recognizes_all_layouts() {
        let base = std::env::temp_dir().join(format!("koto_asr_test_{}", std::process::id()));
        let eou = base.join("eou");
        let nemo = base.join("nemo");
        let tdt = base.join("tdt");
        let cohere = base.join("cohere");
        let whisper = base.join("whisper");
        let custom_whisper = base.join("custom_whisper_int8");
        for d in [&eou, &nemo, &tdt, &cohere, &whisper, &custom_whisper] {
            fs::create_dir_all(d).unwrap();
        }

        fs::write(eou.join("encoder.onnx"), b"x").unwrap();
        fs::write(eou.join("decoder_joint.onnx"), b"x").unwrap();
        fs::write(eou.join("tokenizer.json"), b"x").unwrap();
        assert_eq!(
            detect_model_kind(&eou),
            Some(DetectedModelKind::ParakeetEou)
        );

        fs::write(nemo.join("encoder.onnx"), b"x").unwrap();
        fs::write(nemo.join("decoder_joint.onnx"), b"x").unwrap();
        fs::write(nemo.join("tokenizer.model"), b"x").unwrap();
        assert_eq!(detect_model_kind(&nemo), Some(DetectedModelKind::Nemotron));

        fs::write(tdt.join("encoder-model.int8.onnx"), b"x").unwrap();
        fs::write(tdt.join("decoder_joint-model.int8.onnx"), b"x").unwrap();
        fs::write(tdt.join("vocab.txt"), b"x").unwrap();
        assert_eq!(
            detect_model_kind(&tdt),
            Some(DetectedModelKind::ParakeetTdt)
        );

        fs::write(cohere.join("encoder_model_q4.onnx"), b"x").unwrap();
        fs::write(cohere.join("encoder_model_q4.onnx_data"), b"x").unwrap();
        fs::write(cohere.join("decoder_model_merged_q4.onnx"), b"x").unwrap();
        fs::write(cohere.join("decoder_model_merged_q4.onnx_data"), b"x").unwrap();
        fs::write(cohere.join("tokenizer.json"), b"x").unwrap();
        fs::write(
            cohere.join("config.json"),
            br#"{"model_type":"cohere_asr_v2"}"#,
        )
        .unwrap();
        assert_eq!(
            detect_model_kind(&cohere),
            Some(DetectedModelKind::CohereNano)
        );

        fs::write(whisper.join("encoder_model_q4.onnx"), b"x").unwrap();
        fs::write(whisper.join("decoder_model_merged_q4.onnx"), b"x").unwrap();
        fs::write(whisper.join("tokenizer.json"), b"x").unwrap();
        fs::write(whisper.join("generation_config.json"), b"{}").unwrap();
        fs::write(whisper.join("config.json"), br#"{"model_type":"whisper"}"#).unwrap();
        assert_eq!(
            detect_model_kind(&whisper),
            Some(DetectedModelKind::WhisperTurbo)
        );

        fs::write(custom_whisper.join("encoder_model_int8.onnx"), b"x").unwrap();
        fs::write(custom_whisper.join("decoder_model_merged_int8.onnx"), b"x").unwrap();
        fs::write(custom_whisper.join("tokenizer.json"), b"x").unwrap();
        fs::write(
            custom_whisper.join("config.json"),
            br#"{"model_type":"whisper","num_mel_bins":80}"#,
        )
        .unwrap();
        assert_eq!(
            detect_model_kind(&custom_whisper),
            Some(DetectedModelKind::WhisperTurbo)
        );

        let mixed_whisper = base.join("mixed_whisper");
        fs::create_dir_all(&mixed_whisper).unwrap();
        fs::write(mixed_whisper.join("encoder_model.onnx"), b"x").unwrap();
        fs::write(mixed_whisper.join("decoder_model_merged_q4.onnx"), b"x").unwrap();
        fs::write(mixed_whisper.join("tokenizer.json"), b"x").unwrap();
        fs::write(
            mixed_whisper.join("config.json"),
            br#"{"model_type":"whisper"}"#,
        )
        .unwrap();
        assert_eq!(
            detect_model_kind(&mixed_whisper),
            Some(DetectedModelKind::WhisperTurbo)
        );

        let _ = fs::remove_dir_all(&base);
    }
}
