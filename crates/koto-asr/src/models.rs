use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Supported local speech recognition model slots (all catalog options are < 1 GB).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ModelId {
    #[default]
    ParakeetRealtime120m,
    ParakeetTdtV3Int8,
    ParakeetUltraInt8,
    CustomLocal,
}

impl ModelId {
    pub const ALL_CATALOG: [ModelId; 3] = [
        ModelId::ParakeetRealtime120m,
        ModelId::ParakeetTdtV3Int8,
        ModelId::ParakeetUltraInt8,
    ];

    pub fn dir_name(self) -> &'static str {
        match self {
            ModelId::ParakeetRealtime120m => "realtime_eou_120m-v1-onnx",
            ModelId::ParakeetTdtV3Int8 => "parakeet-tdt-0.6b-v3-int8",
            ModelId::ParakeetUltraInt8 => "parakeet-ultra-0.6b-int8",
            ModelId::CustomLocal => "custom-local",
        }
    }

    pub fn descriptor(self) -> ModelDescriptor {
        match self {
            ModelId::ParakeetRealtime120m => ModelDescriptor {
                id: self,
                title: "Parakeet Realtime 120M",
                badge: "Recommended · Live",
                subtitle: "Fast cache-aware live streaming under 500 MB with low latency.",
                languages: "English",
                size_hint: "~490 MB",
                is_streaming: true,
                hf_repo: "altunenes/parakeet-rs",
                hf_subdir: "realtime_eou_120m-v1-onnx",
                include_only: None,
            },
            ModelId::ParakeetTdtV3Int8 => ModelDescriptor {
                id: self,
                title: "Parakeet TDT 0.6B v3 (INT8)",
                badge: "25 Langs · Punctuated",
                subtitle: "Quantized FastConformer-TDT with native punctuation & capitalization.",
                languages: "25 European",
                size_hint: "~650 MB",
                is_streaming: false,
                hf_repo: "istupakov/parakeet-tdt-0.6b-v3-onnx",
                hf_subdir: "",
                include_only: Some(&[
                    "encoder-model.int8.onnx",
                    "decoder_joint-model.int8.onnx",
                    "vocab.txt",
                    "config.json",
                ]),
            },
            ModelId::ParakeetUltraInt8 => ModelDescriptor {
                id: self,
                title: "Parakeet Ultra 0.6B (INT8)",
                badge: "High Accuracy",
                subtitle: "Post-trained TDT v3 tuned for accents, noise, and long-form speech.",
                languages: "25 European",
                size_hint: "~890 MB",
                is_streaming: false,
                hf_repo: "wothers/parakeet-tdt-0.6b-ultra-onnx-int8",
                hf_subdir: "",
                include_only: Some(&[
                    "encoder-model.int8.onnx",
                    "decoder_joint-model.int8.onnx",
                    "vocab.txt",
                    "config.json",
                ]),
            },
            ModelId::CustomLocal => ModelDescriptor {
                id: self,
                title: "Custom Local ONNX",
                badge: "Local Folder",
                subtitle: "Load your own Parakeet EOU, Nemotron, or Parakeet TDT directory.",
                languages: "Model-defined",
                size_hint: "Local",
                is_streaming: false,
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
            ExecutionMode::AutoDirectMl => {
                #[cfg(target_os = "macos")]
                {
                    "Auto (CoreML)"
                }
                #[cfg(not(target_os = "macos"))]
                {
                    "Auto (DirectML)"
                }
            }
            ExecutionMode::Cpu => "CPU",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            ExecutionMode::AutoDirectMl => {
                #[cfg(target_os = "macos")]
                {
                    "CoreML accelerates ONNX on Apple Silicon with automatic CPU fallback."
                }
                #[cfg(not(target_os = "macos"))]
                {
                    "DirectML accelerates ONNX on Windows GPUs with automatic CPU fallback."
                }
            }
            ExecutionMode::Cpu => "Runs ONNX Runtime strictly on CPU threads.",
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
            active_model: ModelId::ParakeetRealtime120m,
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
        serde_json::from_str(&raw).unwrap_or_default()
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

/// Detects whether a directory contains a valid Parakeet EOU, Nemotron, or Parakeet TDT ONNX bundle.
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
    let has_encoder = dir.join("encoder-model.onnx").is_file()
        || dir.join("encoder-model.int8.onnx").is_file()
        || dir.join("encoder.onnx").is_file();
    let has_decoder = dir.join("decoder_joint-model.onnx").is_file()
        || dir.join("decoder_joint-model.int8.onnx").is_file()
        || dir.join("decoder_joint.onnx").is_file()
        || dir.join("decoder-model.onnx").is_file();
    if has_vocab && has_encoder && has_decoder {
        return Some(DetectedModelKind::ParakeetTdt);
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
    fn detect_model_kind_recognizes_all_layouts() {
        let base = std::env::temp_dir().join(format!("koto_asr_test_{}", std::process::id()));
        let eou = base.join("eou");
        let nemo = base.join("nemo");
        let tdt = base.join("tdt");
        let tdt_alt = base.join("tdt_alt");
        fs::create_dir_all(&eou).unwrap();
        fs::create_dir_all(&nemo).unwrap();
        fs::create_dir_all(&tdt).unwrap();
        fs::create_dir_all(&tdt_alt).unwrap();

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

        fs::write(tdt_alt.join("encoder-model.int8.onnx"), b"x").unwrap();
        fs::write(tdt_alt.join("decoder-model.onnx"), b"x").unwrap();
        fs::write(tdt_alt.join("vocab.txt"), b"x").unwrap();
        assert_eq!(
            detect_model_kind(&tdt_alt),
            Some(DetectedModelKind::ParakeetTdt)
        );

        let _ = fs::remove_dir_all(&base);
    }
}
