use std::path::Path;

use anyhow::Result;
use koto_audio::shared_ort_environment;
use parakeet_rs::{
    ExecutionConfig, ExecutionProvider, Nemotron, ParakeetEOU, ParakeetEOUHandle, ParakeetTDT,
    Transcriber,
};

#[cfg(target_os = "macos")]
use crate::models::koto_data_dir;
use crate::models::{DetectedModelKind, ExecutionMode, ModelId, detect_model_kind};

const EOU_CHUNK_SAMPLES: usize = 2560; // 160 ms @ 16 kHz
const EOU_WARMUP_SAMPLES: usize = 16_000; // 1 s silence prime for ParakeetEOU's MIN_BUFFER_SAMPLES gate

/// Unified speech recognition interface across cache-aware streaming (Parakeet EOU / Nemotron)
/// and utterance/VAD-segmented (Parakeet TDT / Ultra) models.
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

pub struct ParakeetEouEngine {
    handle: ParakeetEOUHandle,
    model: ParakeetEOU,
    backend_label: String,
    pending: Vec<f32>,
    transcript: String,
    warmed_up: bool,
    stream_invalid: bool,
}

impl ParakeetEouEngine {
    pub fn load(dir: &Path, exec_config: ExecutionConfig, backend_label: String) -> Result<Self> {
        let handle = ParakeetEOUHandle::from_pretrained(dir, Some(exec_config))
            .map_err(|e| anyhow::anyhow!("Parakeet EOU load error: {e}"))?;
        let model = ParakeetEOU::from_shared(&handle);
        Ok(Self {
            handle,
            model,
            backend_label,
            pending: Vec::with_capacity(EOU_CHUNK_SAMPLES * 2),
            transcript: String::new(),
            warmed_up: false,
            stream_invalid: false,
        })
    }

    fn ensure_warmed_up(&mut self) -> Result<()> {
        if self.warmed_up {
            return Ok(());
        }
        // `parakeet-rs` skips encoding until 16,000 samples are buffered and then slices only
        // the latest 25 frames, so priming with 1s of leading silence preserves the first words.
        let silence = vec![0.0_f32; EOU_WARMUP_SAMPLES];
        if let Err(e) = self.model.transcribe(&silence, false) {
            self.stream_invalid = true;
            return Err(anyhow::anyhow!("Parakeet EOU warmup error: {e}"));
        }
        self.warmed_up = true;
        Ok(())
    }

    fn process_pending_chunks(&mut self) -> Result<()> {
        if self.stream_invalid {
            anyhow::bail!("Parakeet EOU stream invalidated after earlier inference error");
        }
        let mut offset = 0usize;
        while self.pending.len() - offset >= EOU_CHUNK_SAMPLES {
            let chunk = &self.pending[offset..offset + EOU_CHUNK_SAMPLES];
            match self.model.transcribe(chunk, false) {
                Ok(delta) => {
                    let delta_clean = delta.replace("[EOU]", "");
                    if !delta_clean.is_empty() {
                        self.transcript.push_str(&delta_clean);
                    }
                    offset += EOU_CHUNK_SAMPLES;
                }
                Err(e) => {
                    self.stream_invalid = true;
                    self.pending.clear();
                    return Err(anyhow::anyhow!("Parakeet EOU chunk error: {e}"));
                }
            }
        }
        if offset > 0 {
            self.pending.drain(0..offset);
        }
        Ok(())
    }
}

impl SpeechEngine for ParakeetEouEngine {
    fn is_streaming(&self) -> bool {
        true
    }

    fn backend_label(&self) -> &str {
        &self.backend_label
    }

    fn feed_streaming_chunk(&mut self, samples_16k: &[f32]) -> Result<Option<String>> {
        if self.stream_invalid {
            anyhow::bail!("Parakeet EOU stream invalidated after earlier inference error");
        }
        if samples_16k.is_empty() {
            return Ok(None);
        }
        self.ensure_warmed_up()?;
        self.pending.extend_from_slice(samples_16k);
        self.process_pending_chunks()?;
        let cleaned = clean_transcript(&self.transcript);
        if cleaned.is_empty() {
            Ok(None)
        } else {
            Ok(Some(cleaned))
        }
    }

    fn finish_streaming_utterance(&mut self) -> Result<String> {
        if self.stream_invalid {
            self.reset();
            anyhow::bail!("Parakeet EOU stream invalidated after earlier inference error");
        }
        self.ensure_warmed_up()?;
        let rem = self.pending.len() % EOU_CHUNK_SAMPLES;
        let align_pad = if rem > 0 { EOU_CHUNK_SAMPLES - rem } else { 0 };
        let min_pad = align_pad + EOU_CHUNK_SAMPLES * 2;
        self.pending.resize(self.pending.len() + min_pad, 0.0);
        if let Err(e) = self.process_pending_chunks() {
            self.reset();
            return Err(e);
        }
        let final_text = clean_transcript(&self.transcript);
        self.reset();
        Ok(final_text)
    }

    fn transcribe_utterance(&mut self, samples_16k: &[f32]) -> Result<String> {
        if samples_16k.is_empty() {
            return Ok(String::new());
        }
        self.reset();
        let _ = self.feed_streaming_chunk(samples_16k)?;
        self.finish_streaming_utterance()
    }

    fn reset(&mut self) {
        self.pending.clear();
        self.transcript.clear();
        self.warmed_up = false;
        self.stream_invalid = false;
        self.model = ParakeetEOU::from_shared(&self.handle);
    }
}

pub struct NemotronEngine {
    model: Nemotron,
    backend_label: String,
    chunk_samples: usize,
    pending_tail_samples: usize,
    stream_invalid: bool,
}

impl NemotronEngine {
    pub fn load(dir: &Path, exec_config: ExecutionConfig, backend_label: String) -> Result<Self> {
        let model = Nemotron::from_pretrained(dir, Some(exec_config))
            .map_err(|e| anyhow::anyhow!("Nemotron load error: {e}"))?;
        let chunk_samples = model.chunk_samples().max(1600);
        Ok(Self {
            model,
            backend_label,
            chunk_samples,
            pending_tail_samples: 0,
            stream_invalid: false,
        })
    }
}

impl SpeechEngine for NemotronEngine {
    fn is_streaming(&self) -> bool {
        true
    }

    fn backend_label(&self) -> &str {
        &self.backend_label
    }

    fn feed_streaming_chunk(&mut self, samples_16k: &[f32]) -> Result<Option<String>> {
        if self.stream_invalid {
            anyhow::bail!("Nemotron stream invalidated after earlier inference error");
        }
        if samples_16k.is_empty() {
            return Ok(None);
        }
        self.pending_tail_samples =
            (self.pending_tail_samples + samples_16k.len()) % self.chunk_samples;
        if let Err(e) = self.model.transcribe_chunk(samples_16k) {
            self.stream_invalid = true;
            return Err(anyhow::anyhow!("Nemotron chunk error: {e}"));
        }
        let transcript = clean_transcript(&self.model.get_transcript());
        if transcript.is_empty() {
            Ok(None)
        } else {
            Ok(Some(transcript))
        }
    }

    fn finish_streaming_utterance(&mut self) -> Result<String> {
        if self.stream_invalid {
            self.reset();
            anyhow::bail!("Nemotron stream invalidated after earlier inference error");
        }
        let pad = if self.pending_tail_samples > 0 {
            self.chunk_samples - self.pending_tail_samples + 1600
        } else {
            1600
        };
        let silence = vec![0.0_f32; pad.min(self.chunk_samples * 2)];
        if let Err(e) = self.model.transcribe_chunk(&silence) {
            self.reset();
            return Err(anyhow::anyhow!("Nemotron finalization error: {e}"));
        }
        let final_text = clean_transcript(&self.model.get_transcript());
        self.reset();
        Ok(final_text)
    }

    fn transcribe_utterance(&mut self, samples_16k: &[f32]) -> Result<String> {
        if samples_16k.is_empty() {
            return Ok(String::new());
        }
        self.reset();
        let text = self
            .model
            .transcribe_audio(samples_16k)
            .map_err(|e| anyhow::anyhow!("Nemotron utterance error: {e}"))?;
        Ok(clean_transcript(&text))
    }

    fn reset(&mut self) {
        self.model.reset();
        self.pending_tail_samples = 0;
        self.stream_invalid = false;
    }
}

pub struct ParakeetTdtEngine {
    model: ParakeetTDT,
    backend_label: String,
}

impl ParakeetTdtEngine {
    pub fn load(dir: &Path, exec_config: ExecutionConfig, backend_label: String) -> Result<Self> {
        let model = ParakeetTDT::from_pretrained(dir, Some(exec_config))
            .map_err(|e| anyhow::anyhow!("Parakeet TDT load error: {e}"))?;
        Ok(Self {
            model,
            backend_label,
        })
    }
}

impl SpeechEngine for ParakeetTdtEngine {
    fn is_streaming(&self) -> bool {
        false
    }

    fn backend_label(&self) -> &str {
        &self.backend_label
    }

    fn feed_streaming_chunk(&mut self, _samples_16k: &[f32]) -> Result<Option<String>> {
        Ok(None)
    }

    fn finish_streaming_utterance(&mut self) -> Result<String> {
        Ok(String::new())
    }

    fn transcribe_utterance(&mut self, samples_16k: &[f32]) -> Result<String> {
        if samples_16k.is_empty() {
            return Ok(String::new());
        }
        let result = self
            .model
            .transcribe_samples(samples_16k.to_vec(), 16_000, 1, None)
            .map_err(|e| anyhow::anyhow!("Parakeet TDT inference error: {e}"))?;
        Ok(clean_transcript(&result.text))
    }

    fn reset(&mut self) {}
}

pub struct LoadedEngine {
    pub model_id: ModelId,
    pub model_label: String,
    pub engine: Box<dyn SpeechEngine>,
}

fn build_execution_attempts(
    mode: ExecutionMode,
    env: &ort::environment::Environment,
) -> Vec<(ExecutionConfig, &'static str)> {
    let cpu_config = |label: &'static str| {
        let cfg = ExecutionConfig::new()
            .with_environment(env.clone())
            .with_execution_provider(ExecutionProvider::Cpu)
            .with_intra_threads(4)
            .with_inter_threads(1);
        (cfg, label)
    };

    match mode {
        ExecutionMode::AutoDirectMl => {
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
                vec![(dml_cfg, "DirectML"), cpu_config("CPU (Fallback)")]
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
                vec![(coreml_cfg, "CoreML"), cpu_config("CPU (Fallback)")]
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            {
                vec![cpu_config("CPU")]
            }
        }
        ExecutionMode::Cpu => vec![cpu_config("CPU")],
    }
}

/// Loads the requested ONNX speech model directory using the shared process-wide ORT environment,
/// trying hardware acceleration (DirectML on Windows, CoreML on macOS) before falling back to CPU.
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
    let model_label = if model_id == ModelId::CustomLocal {
        model_dir
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .map(|name| format!("Custom · {name}"))
            .unwrap_or_else(|| model_id.descriptor().title.to_string())
    } else {
        model_id.descriptor().title.to_string()
    };

    let mut last_err = None;
    for (cfg, ep_label) in build_execution_attempts(mode, &env) {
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
