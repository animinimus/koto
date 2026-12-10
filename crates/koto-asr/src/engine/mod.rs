mod cohere;
mod decode;
mod mel;
mod parakeet;
mod whisper;

use std::path::Path;

use anyhow::Result;
use koto_audio::shared_ort_environment;
use parakeet_rs::{ExecutionConfig, ExecutionProvider};

pub use cohere::CohereNanoEngine;
pub use parakeet::{NemotronEngine, ParakeetEouEngine, ParakeetTdtEngine};
pub use whisper::WhisperTurboEngine;

#[cfg(target_os = "macos")]
use crate::models::koto_data_dir;
use crate::models::{DetectedModelKind, ExecutionMode, ModelId, detect_model_kind};

/// Unified speech recognition interface across cache-aware streaming (Parakeet EOU / Nemotron)
/// and utterance/VAD-segmented (Cohere Nano / Parakeet Ultra / Redux / Whisper Turbo) models.
pub trait SpeechEngine: Send {
    fn is_streaming(&self) -> bool;
    fn backend_label(&self) -> &str;

    /// Feeds 16 kHz mono audio during active speech. Streaming models return
    /// updated cumulative interim text; non-streaming models buffer until commit.
    fn feed_streaming_chunk(&mut self, samples_16k: &[f32]) -> Result<Option<String>>;

    /// Flushes any trailing audio at `SpeechEnd`, returns the final utterance text,
    /// and resets internal streaming state for the next utterance.
    fn finish_streaming_utterance(&mut self) -> Result<String>;

    /// Transcribes a complete 16 kHz mono utterance segment (for non-streaming engines
    /// or as a clean recovery fallback when streaming inference fails).
    fn transcribe_utterance(&mut self, samples_16k: &[f32]) -> Result<String>;

    /// Resets transient utterance state without unloading weights.
    fn reset(&mut self);
}

pub struct LoadedEngine {
    pub model_id: ModelId,
    pub model_label: String,
    pub engine: Box<dyn SpeechEngine>,
}

fn cpu_parakeet_config(env: &ort::environment::Environment) -> ExecutionConfig {
    ExecutionConfig::new()
        .with_environment(env.clone())
        .with_execution_provider(ExecutionProvider::Cpu)
        .with_intra_threads(4)
        .with_inter_threads(1)
}

fn build_parakeet_attempts(
    mode: ExecutionMode,
    prefers_cpu: bool,
    cpu_only: bool,
    env: &ort::environment::Environment,
) -> Vec<(ExecutionConfig, ExecutionMode, &'static str)> {
    if mode == ExecutionMode::Cpu || cpu_only {
        return vec![(cpu_parakeet_config(env), ExecutionMode::Cpu, "CPU")];
    }
    if prefers_cpu {
        return vec![(cpu_parakeet_config(env), ExecutionMode::Cpu, "CPU (Auto)")];
    }

    #[cfg(target_os = "windows")]
    {
        let dml_cfg = ExecutionConfig::new()
            .with_environment(env.clone())
            .with_execution_provider(ExecutionProvider::Cpu)
            .with_intra_threads(4)
            .with_inter_threads(1)
            .with_custom_configure(|builder| {
                // Fail strictly if DirectML registration fails so our loop falls back to CPU
                // instead of misreporting CPU execution as DirectML.
                Ok(builder.with_execution_providers([
                    ort::ep::DirectML::default().build().error_on_failure(),
                    ort::ep::CPU::default().build().error_on_failure(),
                ])?)
            });
        vec![
            (dml_cfg, ExecutionMode::AutoDirectMl, "DirectML"),
            (
                cpu_parakeet_config(env),
                ExecutionMode::Cpu,
                "CPU (Fallback)",
            ),
        ]
    }
    #[cfg(target_os = "macos")]
    {
        let cache_dir = koto_data_dir().join("coreml-cache");
        let coreml_cfg = ExecutionConfig::new()
            .with_environment(env.clone())
            .with_execution_provider(ExecutionProvider::Cpu)
            .with_intra_threads(4)
            .with_inter_threads(1)
            .with_custom_configure(move |builder| {
                use ort::ep::coreml::{ComputeUnits, CoreML};
                let coreml = CoreML::default()
                    .with_compute_units(ComputeUnits::CPUAndGPU)
                    .with_model_cache_dir(cache_dir.to_string_lossy());
                Ok(builder.with_execution_providers([
                    coreml.build().error_on_failure(),
                    ort::ep::CPU::default().build().error_on_failure(),
                ])?)
            });
        vec![
            (coreml_cfg, ExecutionMode::AutoDirectMl, "CoreML"),
            (
                cpu_parakeet_config(env),
                ExecutionMode::Cpu,
                "CPU (Fallback)",
            ),
        ]
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        vec![(cpu_parakeet_config(env), ExecutionMode::Cpu, "CPU")]
    }
}

/// Loads the requested ONNX speech model directory using the shared process-wide ORT environment,
/// routing each model to its benchmarked optimal backend (DirectML/CoreML or CPU) when in Auto mode.
pub fn load_engine(
    model_id: ModelId,
    model_dir: &Path,
    mode: ExecutionMode,
) -> Result<LoadedEngine> {
    let kind = detect_model_kind(model_dir).ok_or_else(|| {
        anyhow::anyhow!(
            "Model directory '{}' is missing required ONNX or tokenizer/vocab files",
            model_dir.display()
        )
    })?;

    let env = shared_ort_environment()?;
    let desc = model_id.descriptor();
    let model_label = if model_id == ModelId::CustomLocal {
        model_dir
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .map(|name| format!("Custom · {name}"))
            .unwrap_or_else(|| desc.title.to_string())
    } else {
        desc.title.to_string()
    };

    let cpu_only = model_id == ModelId::ParakeetRedux;
    let prefers_cpu = desc.prefers_cpu_in_auto;
    let mut last_err = None;

    for (cfg, ort_mode, ep_label) in build_parakeet_attempts(mode, prefers_cpu, cpu_only, &env) {
        let loaded: Result<Box<dyn SpeechEngine>> = match kind {
            DetectedModelKind::ParakeetEou => {
                ParakeetEouEngine::load(model_dir, cfg, ep_label.to_string())
                    .map(|e| Box::new(e) as Box<dyn SpeechEngine>)
            }
            DetectedModelKind::Nemotron => {
                NemotronEngine::load(model_dir, cfg, ep_label.to_string())
                    .map(|e| Box::new(e) as Box<dyn SpeechEngine>)
            }
            DetectedModelKind::ParakeetTdt => {
                ParakeetTdtEngine::load(model_dir, cfg, ep_label.to_string())
                    .map(|e| Box::new(e) as Box<dyn SpeechEngine>)
            }
            DetectedModelKind::CohereNano => {
                CohereNanoEngine::load(model_dir, &env, ort_mode, ep_label.to_string())
                    .map(|e| Box::new(e) as Box<dyn SpeechEngine>)
            }
            DetectedModelKind::WhisperTurbo => {
                WhisperTurboEngine::load(model_dir, &env, ort_mode, ep_label.to_string())
                    .map(|e| Box::new(e) as Box<dyn SpeechEngine>)
            }
        };

        match loaded {
            Ok(engine) => {
                return Ok(LoadedEngine {
                    model_id,
                    model_label,
                    engine,
                });
            }
            Err(err) => {
                last_err = Some(err);
            }
        }
    }

    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("Failed to load speech engine")))
}

pub(crate) fn clean_transcript(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::clean_transcript;

    #[test]
    fn clean_transcript_collapses_extra_whitespace() {
        assert_eq!(clean_transcript("  hello   world \n "), "hello world");
        assert_eq!(clean_transcript("   "), "");
    }
}
