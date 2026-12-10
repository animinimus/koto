use std::borrow::Cow;
use std::path::Path;

use anyhow::{Context, Result};
use ndarray::{Array2, Array3, Array4, ArrayD};
use ort::environment::Environment;
use ort::session::{Session, SessionInputValue};
use ort::value::TensorRef;
use tokenizers::Tokenizer;

use super::decode::{
    argmax_last_step, build_ort_session, has_trailing_repetition_loop, kv_head_dim,
};
use super::mel::cohere_log_mel;
use super::{SpeechEngine, clean_transcript};
use crate::models::ExecutionMode;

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
}

impl CohereNanoEngine {
    pub fn load(
        dir: &Path,
        env: &Environment,
        mode: ExecutionMode,
        backend_label: String,
    ) -> Result<Self> {
        let enc_path = ["encoder_model_q4.onnx", "encoder_model.onnx"]
            .iter()
            .map(|f| dir.join(f))
            .find(|p| p.is_file())
            .context("Cohere Nano encoder ONNX file missing")?;
        let dec_path = ["decoder_model_merged_q4.onnx", "decoder_model_merged.onnx"]
            .iter()
            .map(|f| dir.join(f))
            .find(|p| p.is_file())
            .context("Cohere Nano decoder ONNX file missing")?;

        let encoder = build_ort_session(env, &enc_path, mode)?;
        let decoder = build_ort_session(env, &dec_path, mode)?;
        let tokenizer = Tokenizer::from_file(dir.join("tokenizer.json"))
            .map_err(|e| anyhow::anyhow!("Cohere tokenizer load failed: {e}"))?;

        let (num_layers, num_kv_heads, head_dim, eos_id) =
            read_cohere_config(&dir.join("config.json"));
        let prompt = "<|startofcontext|><|startoftranscript|><|pnc|><|clean|><|unklang|>";
        let encoded = tokenizer
            .encode(prompt, false)
            .map_err(|e| anyhow::anyhow!("Cohere prompt encode failed: {e}"))?;
        let prompt_ids: Vec<i64> = encoded.get_ids().iter().map(|&id| id as i64).collect();

        Ok(Self {
            encoder,
            decoder,
            tokenizer,
            backend_label,
            prompt_ids,
            eos_id,
            num_layers,
            num_kv_heads,
            head_dim,
        })
    }
}

fn read_cohere_config(path: &Path) -> (usize, usize, usize, u32) {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return (4, 4, 128, 3);
    };
    let Ok(cfg) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return (4, 4, 128, 3);
    };
    let dec = cfg.get("decoder_config");
    let layers = dec
        .and_then(|d| d.get("num_hidden_layers"))
        .and_then(|v| v.as_u64())
        .unwrap_or(4) as usize;
    let kv_heads = dec
        .and_then(|d| d.get("num_key_value_heads"))
        .and_then(|v| v.as_u64())
        .unwrap_or(4) as usize;
    let head_dim = dec
        .and_then(|d| d.get("head_dim"))
        .and_then(|v| v.as_u64())
        .unwrap_or(128) as usize;
    let eos = cfg
        .get("eos_token_id")
        .and_then(|v| v.as_u64())
        .unwrap_or(3) as u32;
    (layers, kv_heads, head_dim, eos)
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
        let mel = cohere_log_mel(samples_16k);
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

        let max_steps = (samples_16k.len() / 16_000 * 8).clamp(32, 256);
        let mut generated: Vec<u32> = Vec::new();
        let mut current_ids =
            Array2::from_shape_vec((1, self.prompt_ids.len()), self.prompt_ids.clone())?;

        for _ in 0..max_steps {
            let mut inputs: Vec<(Cow<'_, str>, SessionInputValue<'_>)> =
                Vec::with_capacity(2 + self.num_layers * 4);
            inputs.push((
                Cow::Borrowed("input_ids"),
                TensorRef::from_array_view(&current_ids)?.into(),
            ));
            inputs.push((
                Cow::Borrowed("encoder_hidden_states"),
                TensorRef::from_array_view(&enc_hidden)?.into(),
            ));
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
            let next_id = argmax_last_step(logits, None) as u32;
            if next_id == self.eos_id {
                break;
            }
            generated.push(next_id);
            if has_trailing_repetition_loop(&generated) {
                break;
            }

            for l in 0..self.num_layers {
                let base = l * 4;
                kv[base] = outputs[format!("present.{l}.decoder.key").as_str()]
                    .try_extract_array::<f32>()?
                    .to_owned();
                kv[base + 1] = outputs[format!("present.{l}.decoder.value").as_str()]
                    .try_extract_array::<f32>()?
                    .to_owned();
                kv[base + 2] = outputs[format!("present.{l}.encoder.key").as_str()]
                    .try_extract_array::<f32>()?
                    .to_owned();
                kv[base + 3] = outputs[format!("present.{l}.encoder.value").as_str()]
                    .try_extract_array::<f32>()?
                    .to_owned();
            }
            current_ids = Array2::from_shape_vec((1, 1), vec![next_id as i64])?;
        }

        let decoded = self
            .tokenizer
            .decode(&generated, true)
            .map_err(|e| anyhow::anyhow!("Cohere decode failed: {e}"))?;
        Ok(clean_transcript(&decoded))
    }

    fn reset(&mut self) {}
}
