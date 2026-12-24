use std::path::Path;

use anyhow::Result;
use parakeet_rs::{
    ExecutionConfig, Nemotron, ParakeetEOU, ParakeetEOUHandle, ParakeetTDT, Transcriber,
};

use super::{SpeechEngine, clean_transcript};

const EOU_CHUNK_SAMPLES: usize = 2560; // 160 ms @ 16 kHz
const EOU_WARMUP_SAMPLES: usize = 16_000; // 1 s silence prime for ParakeetEOU's MIN_BUFFER_SAMPLES gate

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
