use std::borrow::Cow;
use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result};
use ndarray::{Array1, Array2, Array3, Array4, ArrayD};
use ort::environment::Environment;
use ort::session::{Session, SessionInputValue};
use ort::value::TensorRef;
use tokenizers::Tokenizer;

use super::decode::{
    build_ort_session, collect_punctuation_token_ids, infer_encoder_mel_bins, kv_head_dim,
    select_next_token, split_audio_on_energy,
};
use super::mel::cohere_log_mel_with_bins;
use super::{SpeechEngine, clean_transcript};
use crate::models::{ExecutionMode, find_encoder_decoder_pair};

pub struct CohereNanoEngine {
    encoder: Session,
    decoder: Session,
    tokenizer: Tokenizer,
    backend_label: String,
    prompt_ids: Vec<i64>,
    eos_id: u32,
    num_layers: usize,
    num_kv_heads: usize,
    head_dim: usize,
    n_mels: usize,
    punct_tokens: HashSet<u32>,
}

struct CohereConfig {
    num_layers: usize,
    num_kv_heads: usize,
    head_dim: usize,
    eos_id: u32,
    decoder_start_id: Option<i64>,
    n_mels: usize,
}

impl CohereNanoEngine {
    pub fn load(
        dir: &Path,
        env: &Environment,
        mode: ExecutionMode,
        backend_label: String,
    ) -> Result<Self> {
        let (enc_path, dec_path) =
            find_encoder_decoder_pair(dir).context("Cohere encoder/decoder ONNX file missing")?;

        let encoder = build_ort_session(env, &enc_path, mode)?;
        let decoder = build_ort_session(env, &dec_path, mode)?;
        let tokenizer = Tokenizer::from_file(dir.join("tokenizer.json"))
            .map_err(|e| anyhow::anyhow!("Cohere tokenizer load failed: {e}"))?;

        let cfg = read_cohere_config(&dir.join("config.json"));
        let n_mels = infer_encoder_mel_bins(&encoder, 2, cfg.n_mels);
        let bos_id = cfg
            .decoder_start_id
            .or_else(|| tokenizer.token_to_id("▁").map(|id| id as i64))
            .unwrap_or(13764);

        let prompt = "<|startofcontext|><|startoftranscript|><|pnc|><|clean|><|unklang|>";
        let encoded = tokenizer
            .encode(prompt, false)
            .map_err(|e| anyhow::anyhow!("Cohere prompt encode failed: {e}"))?;
        let mut prompt_ids = Vec::with_capacity(encoded.get_ids().len() + 1);
        if encoded.get_ids().first().map(|&id| id as i64) != Some(bos_id) {
            prompt_ids.push(bos_id);
        }
        prompt_ids.extend(encoded.get_ids().iter().map(|&id| id as i64));

        let punct_tokens = collect_punctuation_token_ids(&tokenizer);

        Ok(Self {
            encoder,
            decoder,
            tokenizer,
            backend_label,
            prompt_ids,
            eos_id: cfg.eos_id,
            num_layers: cfg.num_layers,
            num_kv_heads: cfg.num_kv_heads,
            head_dim: cfg.head_dim,
            n_mels,
            punct_tokens,
        })
    }
}

fn read_cohere_config(path: &Path) -> CohereConfig {
    let fallback = CohereConfig {
        num_layers: 4,
        num_kv_heads: 4,
        head_dim: 128,
        eos_id: 3,
        decoder_start_id: None,
        n_mels: 128,
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return fallback;
    };
    let Ok(cfg) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return fallback;
    };
    let dec = cfg.get("decoder_config");
    let enc = cfg.get("encoder_config");
    CohereConfig {
        num_layers: dec
            .and_then(|d| d.get("num_hidden_layers"))
            .and_then(|v| v.as_u64())
            .unwrap_or(4) as usize,
        num_kv_heads: dec
            .and_then(|d| d.get("num_key_value_heads"))
            .and_then(|v| v.as_u64())
            .unwrap_or(4) as usize,
        head_dim: dec
            .and_then(|d| d.get("head_dim"))
            .and_then(|v| v.as_u64())
            .unwrap_or(128) as usize,
        eos_id: cfg
            .get("eos_token_id")
            .and_then(|v| v.as_u64())
            .unwrap_or(3) as u32,
        decoder_start_id: cfg.get("decoder_start_token_id").and_then(|v| v.as_i64()),
        n_mels: enc
            .and_then(|e| e.get("num_mel_bins"))
            .and_then(|v| v.as_u64())
            .unwrap_or(128) as usize,
    }
}

impl SpeechEngine for CohereNanoEngine {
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
        const MIN_WINDOW_SAMPLES: usize = 320_000; // 20 s
        const MAX_WINDOW_SAMPLES: usize = 480_000; // 30 s (safely under Cohere's 35 s cap)
        if samples_16k.len() < 320 {
            return Ok(String::new());
        }

        let mut parts = Vec::new();
        for chunk in split_audio_on_energy(samples_16k, MIN_WINDOW_SAMPLES, MAX_WINDOW_SAMPLES) {
            if chunk.len() < 320 {
                continue;
            }
            let text = self.transcribe_window(chunk)?;
            if !text.is_empty() {
                parts.push(text);
            }
        }
        Ok(parts.join(" "))
    }

    fn reset(&mut self) {}
}

impl CohereNanoEngine {
    fn transcribe_window(&mut self, samples_16k: &[f32]) -> Result<String> {
        let mel = cohere_log_mel_with_bins(samples_16k, self.n_mels);
        if mel.shape()[1] < 2 {
            return Ok(String::new());
        }

        let enc_out = self.encoder.run(ort::inputs![
            "input_features" => TensorRef::from_array_view(&mel)?,
        ])?;
        let enc_hidden: Array3<f32> = enc_out["last_hidden_state"]
            .try_extract_array::<f32>()?
            .to_owned()
            .into_dimensionality()
            .context("unexpected Cohere encoder output rank")?;

        let mut kv: Vec<ArrayD<f32>> = Vec::with_capacity(self.num_layers * 4);
        for l in 0..self.num_layers {
            let (dec_h, dec_d) = kv_head_dim(
                &self.decoder,
                &format!("past_key_values.{l}.decoder.key"),
                self.num_kv_heads,
                self.head_dim,
            );
            let (enc_h, enc_d) = kv_head_dim(
                &self.decoder,
                &format!("past_key_values.{l}.encoder.key"),
                8,
                self.head_dim,
            );
            kv.push(Array4::<f32>::zeros((1, dec_h, 0, dec_d)).into_dyn());
            kv.push(Array4::<f32>::zeros((1, dec_h, 0, dec_d)).into_dyn());
            kv.push(Array4::<f32>::zeros((1, enc_h, 0, enc_d)).into_dyn());
            kv.push(Array4::<f32>::zeros((1, enc_h, 0, enc_d)).into_dyn());
        }

        let has_use_cache_branch = self
            .decoder
            .inputs()
            .iter()
            .any(|i| i.name() == "use_cache_branch");

        let max_steps = (samples_16k.len() * 8 / 16_000).clamp(32, 448);
        let mut generated: Vec<u32> = Vec::new();
        let mut current_ids =
            Array2::from_shape_vec((1, self.prompt_ids.len()), self.prompt_ids.clone())?;

        for step in 0..max_steps {
            let use_cache_arr = Array1::from_vec(vec![step > 0]);
            let mut inputs: Vec<(Cow<'_, str>, SessionInputValue<'_>)> =
                Vec::with_capacity(3 + self.num_layers * 4);
            inputs.push((
                Cow::Borrowed("input_ids"),
                TensorRef::from_array_view(&current_ids)?.into(),
            ));
            inputs.push((
                Cow::Borrowed("encoder_hidden_states"),
                TensorRef::from_array_view(&enc_hidden)?.into(),
            ));
            if has_use_cache_branch {
                inputs.push((
                    Cow::Borrowed("use_cache_branch"),
                    TensorRef::from_array_view(&use_cache_arr)?.into(),
                ));
            }
            for l in 0..self.num_layers {
                let base = l * 4;
                inputs.push((
                    Cow::Owned(format!("past_key_values.{l}.decoder.key")),
                    TensorRef::from_array_view(&kv[base])?.into(),
                ));
                inputs.push((
                    Cow::Owned(format!("past_key_values.{l}.decoder.value")),
                    TensorRef::from_array_view(&kv[base + 1])?.into(),
                ));
                inputs.push((
                    Cow::Owned(format!("past_key_values.{l}.encoder.key")),
                    TensorRef::from_array_view(&kv[base + 2])?.into(),
                ));
                inputs.push((
                    Cow::Owned(format!("past_key_values.{l}.encoder.value")),
                    TensorRef::from_array_view(&kv[base + 3])?.into(),
                ));
            }

            let outputs = self.decoder.run(inputs)?;
            let logits = outputs["logits"].try_extract_array::<f32>()?;
            let next_id =
                select_next_token(logits, &generated, None, Some(&self.punct_tokens)) as u32;
            if next_id == self.eos_id {
                break;
            }
            generated.push(next_id);

            for l in 0..self.num_layers {
                let base = l * 4;
                kv[base] = outputs[format!("present.{l}.decoder.key").as_str()]
                    .try_extract_array::<f32>()?
                    .to_owned();
                kv[base + 1] = outputs[format!("present.{l}.decoder.value").as_str()]
                    .try_extract_array::<f32>()?
                    .to_owned();
                if step == 0 {
                    kv[base + 2] = outputs[format!("present.{l}.encoder.key").as_str()]
                        .try_extract_array::<f32>()?
                        .to_owned();
                    kv[base + 3] = outputs[format!("present.{l}.encoder.value").as_str()]
                        .try_extract_array::<f32>()?
                        .to_owned();
                }
            }
            current_ids = Array2::from_shape_vec((1, 1), vec![next_id as i64])?;
        }

        let decoded = self
            .tokenizer
            .decode(&generated, true)
            .map_err(|e| anyhow::anyhow!("Cohere decode failed: {e}"))?;
        Ok(clean_transcript(&decoded))
    }
}
