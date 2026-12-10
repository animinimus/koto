use std::borrow::Cow;
use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result};
use ndarray::{Array1, Array2, Array3, Array4, ArrayD, ArrayViewD};
use ort::environment::Environment;
use ort::session::{Session, SessionInputValue};
use ort::value::TensorRef;
use tokenizers::Tokenizer;

use super::decode::{
    argmax_last_step, build_ort_session, has_trailing_repetition_loop, kv_head_dim,
};
use super::mel::whisper_log_mel;
use super::{SpeechEngine, clean_transcript};
use crate::models::ExecutionMode;

const WHISPER_SOT_ID: i64 = 50258;
const WHISPER_TRANSCRIBE_ID: i64 = 50360;
const WHISPER_NO_TIMESTAMPS_ID: i64 = 50364;
const WHISPER_DEFAULT_EOS_ID: u32 = 50257;

pub struct WhisperTurboEngine {
    encoder: Session,
    decoder: Session,
    tokenizer: Tokenizer,
    backend_label: String,
    num_layers: usize,
    num_heads: usize,
    head_dim: usize,
    eos_id: u32,
    suppress_tokens: HashSet<usize>,
    begin_suppress_tokens: HashSet<usize>,
    lang_token_ids: Vec<usize>,
}

impl WhisperTurboEngine {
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
            .context("Whisper Turbo encoder ONNX file missing")?;
        let dec_path = ["decoder_model_merged_q4.onnx", "decoder_model_merged.onnx"]
            .iter()
            .map(|f| dir.join(f))
            .find(|p| p.is_file())
            .context("Whisper Turbo decoder ONNX file missing")?;

        let encoder = build_ort_session(env, &enc_path, mode)?;
        let decoder = build_ort_session(env, &dec_path, mode)?;
        let tokenizer = Tokenizer::from_file(dir.join("tokenizer.json"))
            .map_err(|e| anyhow::anyhow!("Whisper tokenizer load failed: {e}"))?;

        let (num_layers, num_heads, head_dim) = read_whisper_config(&dir.join("config.json"));
        let gen_spec = read_whisper_generation_config(&dir.join("generation_config.json"))?;

        Ok(Self {
            encoder,
            decoder,
            tokenizer,
            backend_label,
            num_layers,
            num_heads,
            head_dim,
            eos_id: gen_spec.eos_id,
            suppress_tokens: gen_spec.suppress_tokens,
            begin_suppress_tokens: gen_spec.begin_suppress_tokens,
            lang_token_ids: gen_spec.lang_token_ids,
        })
    }
}

fn read_whisper_config(path: &Path) -> (usize, usize, usize) {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return (4, 20, 64);
    };
    let Ok(cfg) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return (4, 20, 64);
    };
    let layers = cfg
        .get("decoder_layers")
        .and_then(|v| v.as_u64())
        .unwrap_or(4) as usize;
    let heads = cfg
        .get("decoder_attention_heads")
        .and_then(|v| v.as_u64())
        .unwrap_or(20) as usize;
    let d_model = cfg.get("d_model").and_then(|v| v.as_u64()).unwrap_or(1280) as usize;
    let head_dim = (d_model / heads.max(1)).max(1);
    (layers, heads, head_dim)
}

struct WhisperGenerationSpec {
    eos_id: u32,
    suppress_tokens: HashSet<usize>,
    begin_suppress_tokens: HashSet<usize>,
    lang_token_ids: Vec<usize>,
}

fn read_whisper_generation_config(path: &Path) -> Result<WhisperGenerationSpec> {
    let raw = std::fs::read_to_string(path).with_context(|| {
        format!(
            "missing Whisper generation_config.json at {}",
            path.display()
        )
    })?;
    let gen_cfg: serde_json::Value = serde_json::from_str(&raw)?;
    let eos_id = gen_cfg
        .get("eos_token_id")
        .and_then(|v| v.as_u64())
        .unwrap_or(WHISPER_DEFAULT_EOS_ID as u64) as u32;

    let mut suppress_tokens = HashSet::new();
    if let Some(arr) = gen_cfg.get("suppress_tokens").and_then(|v| v.as_array()) {
        for v in arr {
            if let Some(id) = v.as_u64() {
                suppress_tokens.insert(id as usize);
            }
        }
    }
    suppress_tokens.remove(&(eos_id as usize));

    let mut begin_suppress_tokens = suppress_tokens.clone();
    if let Some(arr) = gen_cfg
        .get("begin_suppress_tokens")
        .and_then(|v| v.as_array())
    {
        for v in arr {
            if let Some(id) = v.as_u64() {
                begin_suppress_tokens.insert(id as usize);
            }
        }
    }

    let mut lang_token_ids = Vec::new();
    if let Some(obj) = gen_cfg.get("lang_to_id").and_then(|v| v.as_object()) {
        for v in obj.values() {
            if let Some(id) = v.as_u64() {
                lang_token_ids.push(id as usize);
            }
        }
    }
    if lang_token_ids.is_empty() {
        lang_token_ids.push(50259);
    }

    Ok(WhisperGenerationSpec {
        eos_id,
        suppress_tokens,
        begin_suppress_tokens,
        lang_token_ids,
    })
}

fn pick_best_lang_token(logits: ArrayViewD<'_, f32>, lang_token_ids: &[usize]) -> i64 {
    let shape = logits.shape();
    let seq_len = shape[1];
    let vocab = shape[2];
    let Some(slice) = logits.as_slice() else {
        return 50259;
    };
    let row = &slice[(seq_len - 1) * vocab..seq_len * vocab];
    let mut best_id = lang_token_ids[0];
    let mut best_val = f32::NEG_INFINITY;
    for &id in lang_token_ids {
        if let Some(&v) = row.get(id)
            && v > best_val
        {
            best_val = v;
            best_id = id;
        }
    }
    best_id as i64
}

impl SpeechEngine for WhisperTurboEngine {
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
        const WINDOW_SAMPLES: usize = 480_000;
        if samples_16k.len() < 320 {
            return Ok(String::new());
        }

        let mut parts = Vec::new();
        for chunk in samples_16k.chunks(WINDOW_SAMPLES) {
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

impl WhisperTurboEngine {
    fn transcribe_window(&mut self, samples_16k: &[f32]) -> Result<String> {
        let mel = whisper_log_mel(samples_16k);
        let enc_out = self.encoder.run(ort::inputs![
            "input_features" => TensorRef::from_array_view(&mel)?,
        ])?;
        let enc_hidden: Array3<f32> = enc_out["last_hidden_state"]
            .try_extract_array::<f32>()?
            .to_owned()
            .into_dimensionality()
            .context("unexpected Whisper encoder output rank")?;

        let mut kv: Vec<ArrayD<f32>> = Vec::with_capacity(self.num_layers * 4);
        for l in 0..self.num_layers {
            let (dec_h, dec_d) = kv_head_dim(
                &self.decoder,
                &format!("past_key_values.{l}.decoder.key"),
                self.num_heads,
                self.head_dim,
            );
            let (enc_h, enc_d) = kv_head_dim(
                &self.decoder,
                &format!("past_key_values.{l}.encoder.key"),
                self.num_heads,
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
        let has_enc_hidden = self
            .decoder
            .inputs()
            .iter()
            .any(|i| i.name() == "encoder_hidden_states");

        let max_steps = (samples_16k.len() / 16_000 * 8).clamp(32, 256);
        let mut generated: Vec<u32> = Vec::new();
        let mut next_input_id = WHISPER_SOT_ID;

        for step in 0..max_steps {
            let current_ids = Array2::from_shape_vec((1, 1), vec![next_input_id])?;
            let use_cache_arr = Array1::from_vec(vec![step > 0]);
            let mut inputs: Vec<(Cow<'_, str>, SessionInputValue<'_>)> = Vec::new();
            inputs.push((
                Cow::Borrowed("input_ids"),
                TensorRef::from_array_view(&current_ids)?.into(),
            ));
            if has_enc_hidden {
                inputs.push((
                    Cow::Borrowed("encoder_hidden_states"),
                    TensorRef::from_array_view(&enc_hidden)?.into(),
                ));
            }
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

            match step {
                0 => {
                    next_input_id = pick_best_lang_token(logits, &self.lang_token_ids);
                }
                1 => {
                    next_input_id = WHISPER_TRANSCRIBE_ID;
                }
                2 => {
                    next_input_id = WHISPER_NO_TIMESTAMPS_ID;
                }
                _ => {
                    let suppress = if step == 3 {
                        &self.begin_suppress_tokens
                    } else {
                        &self.suppress_tokens
                    };
                    let next_tok = argmax_last_step(logits, Some(suppress)) as u32;
                    if next_tok == self.eos_id {
                        break;
                    }
                    generated.push(next_tok);
                    if has_trailing_repetition_loop(&generated) {
                        break;
                    }
                    next_input_id = next_tok as i64;
                }
            }
        }

        let decoded = self
            .tokenizer
            .decode(&generated, true)
            .map_err(|e| anyhow::anyhow!("Whisper decode failed: {e}"))?;
        Ok(clean_transcript(&decoded))
    }
}
