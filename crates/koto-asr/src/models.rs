use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Supported local speech recognition model slots (all catalog options are < 1 GB).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ModelId {
    #[default]
    CohereNanoQ4,
    #[serde(alias = "parakeet-tdt-v3-int8")]
    ParakeetUltraInt8,
    WhisperTurboQ4,
    ParakeetRedux,
    ParakeetRealtime120m,
    CustomLocal,
}

impl ModelId {
    pub const ALL_CATALOG: [ModelId; 5] = [
        ModelId::CohereNanoQ4,
        ModelId::ParakeetUltraInt8,
        ModelId::WhisperTurboQ4,
        ModelId::ParakeetRedux,
        ModelId::ParakeetRealtime120m,
    ];

    pub fn dir_name(self) -> &'static str {
        match self {
            ModelId::CohereNanoQ4 => "cohere-transcribe-2.0-nano-q4",
            ModelId::ParakeetUltraInt8 => "parakeet-ultra-0.6b-int8",
            ModelId::WhisperTurboQ4 => "whisper-large-v3-turbo-q4",
            ModelId::ParakeetRedux => "parakeet-redux-onnx",
            ModelId::ParakeetRealtime120m => "realtime_eou_120m-v1-onnx",
            ModelId::CustomLocal => "custom-local",
        }
    }

    pub fn descriptor(self) -> ModelDescriptor {
        match self {
            ModelId::CohereNanoQ4 => ModelDescriptor {
                id: self,
                title: "Cohere Transcribe 2 Nano (Q4)",
                badge: "Default · Clean Mode",
                subtitle: "Auto-cleans filler words with fast CPU speed across 14 global languages.",
                languages: "14 Global (EN, EU, CJK, VI, AR)",
                size_hint: "~520 MB",
                is_streaming: false,
                prefers_cpu_in_auto: true,
                hf_repo: "onnx-community/cohere-transcribe-2.0-nano-ONNX",
                hf_subdir: "",
                include_only: Some(&[
                    "onnx/encoder_model_q4.onnx",
                    "onnx/encoder_model_q4.onnx_data",
                    "onnx/decoder_model_merged_q4.onnx",
                    "onnx/decoder_model_merged_q4.onnx_data",
                    "tokenizer.json",
                    "config.json",
                ]),
            },
            ModelId::ParakeetUltraInt8 => ModelDescriptor {
                id: self,
                title: "Parakeet Ultra 0.6B (INT8)",
                badge: "25 EU · High Accuracy",
                subtitle: "Post-trained TDT tuned for accents, noisy mics, and European speech.",
                languages: "25 European",
                size_hint: "~892 MB",
                is_streaming: false,
                prefers_cpu_in_auto: false,
                hf_repo: "wothers/parakeet-tdt-0.6b-ultra-onnx-int8",
                hf_subdir: "",
                include_only: Some(&[
                    "encoder-model.int8.onnx",
                    "decoder_joint-model.int8.onnx",
                    "vocab.txt",
                ]),
            },
            ModelId::WhisperTurboQ4 => ModelDescriptor {
                id: self,
                title: "Whisper Large-v3-Turbo (Q4)",
                badge: "99+ Langs",
                subtitle: "Broadest global fallback (best on systems with GPU acceleration).",
                languages: "99+ Global",
                size_hint: "~726 MB",
                is_streaming: false,
                prefers_cpu_in_auto: false,
                hf_repo: "onnx-community/whisper-large-v3-turbo",
                hf_subdir: "",
                include_only: Some(&[
                    "onnx/encoder_model_q4.onnx",
                    "onnx/decoder_model_merged_q4.onnx",
                    "tokenizer.json",
                    "generation_config.json",
                    "config.json",
                ]),
            },
            ModelId::ParakeetRedux => ModelDescriptor {
                id: self,
                title: "Parakeet Redux (1.58-bit)",
                badge: "Low-End · CPU",
                subtitle: "Compact ternary TDT model for CPU-only laptops across 25 EU languages.",
                languages: "25 European",
                size_hint: "~397 MB",
                is_streaming: false,
                prefers_cpu_in_auto: true,
                hf_repo: "eschmidbauer/parakeet-redux-onnx",
                hf_subdir: "",
                include_only: Some(&[
                    "encoder-model.onnx",
                    "decoder_joint-model.onnx",
                    "vocab.txt",
                    "config.json",
                ]),
            },
            ModelId::ParakeetRealtime120m => ModelDescriptor {
                id: self,
                title: "Parakeet Realtime 120M",
                badge: "Live Stream",
                subtitle: "Fast cache-aware English live streaming under 500 MB with low latency.",
                languages: "English",
                size_hint: "~460 MB",
                is_streaming: true,
                prefers_cpu_in_auto: true,
                hf_repo: "altunenes/parakeet-rs",
                hf_subdir: "realtime_eou_120m-v1-onnx",
                include_only: None,
            },
            ModelId::CustomLocal => ModelDescriptor {
                id: self,
                title: "Custom Local ONNX",
                badge: "Local Folder",
                subtitle: "Load your own Parakeet, Nemotron, Cohere, or Whisper ONNX directory.",
                languages: "Model-defined",
                size_hint: "Local",
                is_streaming: false,
                prefers_cpu_in_auto: false,
                hf_repo: "",
                hf_subdir: "",
                include_only: None,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ModelDescriptor {
    pub id: ModelId,
    pub title: &'static str,
    pub badge: &'static str,
    pub subtitle: &'static str,
    pub languages: &'static str,
    pub size_hint: &'static str,
    pub is_streaming: bool,
    pub prefers_cpu_in_auto: bool,
    pub hf_repo: &'static str,
    pub hf_subdir: &'static str,
    pub include_only: Option<&'static [&'static str]>,
}

/// Hardware acceleration preference for ONNX Runtime execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ExecutionMode {
    #[default]
    AutoDirectMl,
    Cpu,
}

impl ExecutionMode {
    pub fn label(self) -> &'static str {
        match self {
            ExecutionMode::AutoDirectMl => "Auto (Recommended)",
            ExecutionMode::Cpu => "CPU Only",
        }
    }
}

/// Persisted ASR configuration saved in the user's local Koto data directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AsrSettings {
    pub active_model: ModelId,
    pub execution_mode: ExecutionMode,
    pub live_preview: bool,
    pub custom_model_dir: Option<String>,
}

impl Default for AsrSettings {
    fn default() -> Self {
        Self {
            active_model: ModelId::CohereNanoQ4,
            execution_mode: ExecutionMode::AutoDirectMl,
            live_preview: true,
            custom_model_dir: None,
        }
    }
}

impl AsrSettings {
    pub fn load() -> Self {
        let path = settings_file_path();
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        Self::from_persisted_json(&raw, &models_root_dir())
    }

    fn from_persisted_json(raw: &str, models_root: &Path) -> Self {
        let legacy_tdt_dir = models_root.join("parakeet-tdt-0.6b-v3-int8");
        let parsed_raw = serde_json::from_str::<serde_json::Value>(raw).ok();
        let mut settings: Self = serde_json::from_str(raw).unwrap_or_default();
        if parsed_raw
            .as_ref()
            .and_then(|v| v.get("active_model"))
            .and_then(|v| v.as_str())
            == Some("parakeet-tdt-v3-int8")
            && settings.custom_model_dir.is_none()
            && detect_model_kind(&legacy_tdt_dir).is_some()
        {
            settings.active_model = ModelId::CustomLocal;
            settings.custom_model_dir = Some(legacy_tdt_dir.to_string_lossy().into_owned());
        }
        settings
    }

    pub fn save(&self) -> Result<()> {
        let path = settings_file_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let body = serde_json::to_string_pretty(self)?;
        fs::write(path, body)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedModelKind {
    ParakeetEou,
    Nemotron,
    ParakeetTdt,
    CohereNano,
    WhisperTurbo,
}

pub fn koto_data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Koto")
}

pub fn settings_file_path() -> PathBuf {
    koto_data_dir().join("asr_settings.json")
}

pub fn models_root_dir() -> PathBuf {
    koto_data_dir().join("models")
}

pub fn silero_vad_dir() -> PathBuf {
    models_root_dir().join("silero-vad")
}

pub fn silero_vad_path() -> PathBuf {
    silero_vad_dir().join("silero_vad.onnx")
}

pub fn is_silero_vad_installed() -> bool {
    silero_vad_path().is_file()
}

pub fn model_dir_for(id: ModelId, custom_dir: Option<&str>) -> Option<PathBuf> {
    match id {
        ModelId::CustomLocal => custom_dir
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from),
        _ => Some(models_root_dir().join(id.dir_name())),
    }
}

fn read_model_type(dir: &Path) -> Option<String> {
    let raw = fs::read_to_string(dir.join("config.json")).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    val.get("model_type")
        .and_then(|v| v.as_str())
        .map(str::to_string)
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

    let has_enc_dec_onnx = (dir.join("encoder_model_q4.onnx").is_file()
        || dir.join("encoder_model.onnx").is_file())
        && (dir.join("decoder_model_merged_q4.onnx").is_file()
            || dir.join("decoder_model_merged.onnx").is_file())
        && dir.join("tokenizer.json").is_file();
    if has_enc_dec_onnx {
        match read_model_type(dir).as_deref() {
            Some("cohere_asr_v2") => return Some(DetectedModelKind::CohereNano),
            Some("whisper") if dir.join("generation_config.json").is_file() => {
                return Some(DetectedModelKind::WhisperTurbo);
            }
            _ => {}
        }
        if dir.join("generation_config.json").is_file() {
            return Some(DetectedModelKind::WhisperTurbo);
        }
        if dir.join("encoder_model_q4.onnx_data").is_file()
            && dir.join("decoder_model_merged_q4.onnx_data").is_file()
        {
            return Some(DetectedModelKind::CohereNano);
        }
    }

    None
}

pub fn is_model_installed(id: ModelId, custom_dir: Option<&str>) -> bool {
    model_dir_for(id, custom_dir)
        .as_deref()
        .and_then(detect_model_kind)
        .is_some()
}

pub fn installed_size_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

pub fn format_bytes(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = MB * 1024.0;
    if bytes as f64 >= GB {
        format!("{:.2} GB", bytes as f64 / GB)
    } else if bytes as f64 >= MB {
        format!("{:.0} MB", bytes as f64 / MB)
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub fn delete_model(id: ModelId) -> Result<()> {
    if id == ModelId::CustomLocal {
        return Ok(());
    }
    if let Some(dir) = model_dir_for(id, None)
        && dir.exists()
    {
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_json() {
        let s = AsrSettings {
            active_model: ModelId::ParakeetUltraInt8,
            execution_mode: ExecutionMode::Cpu,
            live_preview: false,
            custom_model_dir: Some("C:\\models\\custom".to_string()),
        };
        let json = serde_json::to_string(&s).unwrap();
        let parsed: AsrSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, s);
    }

    #[test]
    fn legacy_tdt_v3_setting_preserves_preferences_and_migrates_installed_dir() {
        let base = std::env::temp_dir().join(format!("koto_asr_mig_{}", std::process::id()));
        let legacy_dir = base.join("parakeet-tdt-0.6b-v3-int8");
        fs::create_dir_all(&legacy_dir).unwrap();

        let raw = r#"{
            "active_model": "parakeet-tdt-v3-int8",
            "execution_mode": "cpu",
            "live_preview": false
        }"#;
        let parsed_missing = AsrSettings::from_persisted_json(raw, &base);
        assert_eq!(parsed_missing.active_model, ModelId::ParakeetUltraInt8);
        assert_eq!(parsed_missing.execution_mode, ExecutionMode::Cpu);
        assert!(!parsed_missing.live_preview);

        fs::write(legacy_dir.join("encoder-model.int8.onnx"), b"x").unwrap();
        fs::write(legacy_dir.join("decoder_joint-model.int8.onnx"), b"x").unwrap();
        fs::write(legacy_dir.join("vocab.txt"), b"x").unwrap();
        let parsed_installed = AsrSettings::from_persisted_json(raw, &base);
        assert_eq!(parsed_installed.active_model, ModelId::CustomLocal);
        assert_eq!(
            parsed_installed.custom_model_dir.as_deref(),
            Some(legacy_dir.to_string_lossy().as_ref())
        );
        assert_eq!(parsed_installed.execution_mode, ExecutionMode::Cpu);
        assert!(!parsed_installed.live_preview);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn detect_model_kind_recognizes_all_layouts() {
        let base = std::env::temp_dir().join(format!("koto_asr_test_{}", std::process::id()));
        let eou = base.join("eou");
        let nemo = base.join("nemo");
        let tdt = base.join("tdt");
        let cohere = base.join("cohere");
        let whisper = base.join("whisper");
        for d in [&eou, &nemo, &tdt, &cohere, &whisper] {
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

        let _ = fs::remove_dir_all(&base);
    }
}
