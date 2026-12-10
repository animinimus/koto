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
    build_ort_session, collect_punctuation_token_ids, infer_encoder_mel_bins, kv_head_dim,
    select_next_token, split_audio_on_energy,
};
use super::mel::whisper_log_mel_with_bins;
use super::{SpeechEngine, clean_transcript};
use crate::models::{ExecutionMode, find_encoder_decoder_pair};

const WHISPER_DEFAULT_SOT_ID: i64 = 50258;
const WHISPER_DEFAULT_TRANSCRIBE_ID: i64 = 50360;
const WHISPER_DEFAULT_NO_TIMESTAMPS_ID: i64 = 50364;
const WHISPER_DEFAULT_EOS_ID: u32 = 50257;

pub struct WhisperTurboEngine {
    encoder: Session,
    decoder: Session,
    tokenizer: Tokenizer,
    backend_label: String,
    num_layers: usize,
    num_heads: usize,
    head_dim: usize,
    n_mels: usize,
    sot_id: i64,
    transcribe_id: i64,
    no_timestamps_id: i64,
    eos_id: u32,
    suppress_tokens: HashSet<usize>,
    begin_suppress_tokens: HashSet<usize>,
    lang_token_ids: Vec<usize>,
    punct_tokens: HashSet<u32>,
}

struct WhisperConfig {
    num_layers: usize,
    num_heads: usize,
    head_dim: usize,
    n_mels: usize,
    eos_id: u32,
}

impl WhisperTurboEngine {
    pub fn load(
        dir: &Path,
        env: &Environment,
        mode: ExecutionMode,
        backend_label: String,
    ) -> Result<Self> {
        let (enc_path, dec_path) =
            find_encoder_decoder_pair(dir).context("Whisper encoder/decoder ONNX file missing")?;

        let encoder = build_ort_session(env, &enc_path, mode)?;
        let decoder = build_ort_session(env, &dec_path, mode)?;
        let tokenizer = Tokenizer::from_file(dir.join("tokenizer.json"))
            .map_err(|e| anyhow::anyhow!("Whisper tokenizer load failed: {e}"))?;

        let cfg = read_whisper_config(&dir.join("config.json"));
        let n_mels = infer_encoder_mel_bins(&encoder, 1, cfg.n_mels);
        let sot_id = tokenizer
            .token_to_id("<|startoftranscript|>")
            .map(|id| id as i64)
            .unwrap_or(WHISPER_DEFAULT_SOT_ID);
        let transcribe_id = tokenizer
            .token_to_id("<|transcribe|>")
            .map(|id| id as i64)
            .unwrap_or(WHISPER_DEFAULT_TRANSCRIBE_ID);
        let no_timestamps_id = tokenizer
            .token_to_id("<|notimestamps|>")
            .map(|id| id as i64)
            .unwrap_or(WHISPER_DEFAULT_NO_TIMESTAMPS_ID);
        let fallback_eos = tokenizer.token_to_id("<|endoftext|>").unwrap_or(cfg.eos_id);
        let fallback_langs = collect_whisper_lang_token_ids(&tokenizer, sot_id, transcribe_id);
        let gen_spec = read_whisper_generation_config(
            &dir.join("generation_config.json"),
            fallback_eos,
            fallback_langs,
        );
        let punct_tokens = collect_punctuation_token_ids(&tokenizer);

        Ok(Self {
            encoder,
            decoder,
            tokenizer,
            backend_label,
            num_layers: cfg.num_layers,
            num_heads: cfg.num_heads,
            head_dim: cfg.head_dim,
            n_mels,
            sot_id,
            transcribe_id,
            no_timestamps_id,
            eos_id: gen_spec.eos_id,
            suppress_tokens: gen_spec.suppress_tokens,
            begin_suppress_tokens: gen_spec.begin_suppress_tokens,
            lang_token_ids: gen_spec.lang_token_ids,
            punct_tokens,
        })
    }
}

fn read_whisper_config(path: &Path) -> WhisperConfig {
    let fallback = WhisperConfig {
        num_layers: 4,
        num_heads: 20,
        head_dim: 64,
        n_mels: 128,
        eos_id: WHISPER_DEFAULT_EOS_ID,
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return fallback;
    };
    let Ok(cfg) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return fallback;
    };
    let num_layers = cfg
        .get("decoder_layers")
        .and_then(|v| v.as_u64())
        .unwrap_or(4) as usize;
    let num_heads = cfg
        .get("decoder_attention_heads")
        .and_then(|v| v.as_u64())
        .unwrap_or(20) as usize;
    let d_model = cfg.get("d_model").and_then(|v| v.as_u64()).unwrap_or(1280) as usize;
    let head_dim = (d_model / num_heads.max(1)).max(1);
    let n_mels = cfg
        .get("num_mel_bins")
        .and_then(|v| v.as_u64())
        .unwrap_or(128) as usize;
    let eos_id = cfg
        .get("eos_token_id")
        .and_then(|v| v.as_u64())
        .unwrap_or(WHISPER_DEFAULT_EOS_ID as u64) as u32;
    WhisperConfig {
        num_layers,
        num_heads,
        head_dim,
        n_mels,
        eos_id,
    }
}

fn collect_whisper_lang_token_ids(
    tokenizer: &Tokenizer,
    sot_id: i64,
    transcribe_id: i64,
) -> Vec<usize> {
    let start = (sot_id + 1).max(0) as usize;
    let end = transcribe_id
        .min(sot_id + 150)
        .min(tokenizer.get_vocab_size(true) as i64)
        .max(start as i64) as usize;
    let mut langs = Vec::new();
    for id in start..end {
        let Some(tok) = tokenizer.id_to_token(id as u32) else {
            continue;
        };
        if let Some(inner) = tok.strip_prefix("<|").and_then(|s| s.strip_suffix("|>"))
            && (2..=3).contains(&inner.len())
            && inner.bytes().all(|b| b.is_ascii_lowercase())
        {
            langs.push(id);
        }
    }
    langs
}

struct WhisperGenerationSpec {
    eos_id: u32,
    suppress_tokens: HashSet<usize>,
    begin_suppress_tokens: HashSet<usize>,
    lang_token_ids: Vec<usize>,
}

fn read_whisper_generation_config(
    path: &Path,
    fallback_eos: u32,
    default_langs: Vec<usize>,
) -> WhisperGenerationSpec {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return WhisperGenerationSpec {
            eos_id: fallback_eos,
            suppress_tokens: HashSet::new(),
            begin_suppress_tokens: HashSet::new(),
            lang_token_ids: default_langs,
        };
    };
    let Ok(gen_cfg) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return WhisperGenerationSpec {
            eos_id: fallback_eos,
            suppress_tokens: HashSet::new(),
            begin_suppress_tokens: HashSet::new(),
            lang_token_ids: default_langs,
        };
    };
    let eos_id = gen_cfg
        .get("eos_token_id")
        .and_then(|v| v.as_u64())
        .unwrap_or(fallback_eos as u64) as u32;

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
        lang_token_ids = default_langs;
    }

    WhisperGenerationSpec {
        eos_id,
        suppress_tokens,
        begin_suppress_tokens,
        lang_token_ids,
    }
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
        const MIN_WINDOW_SAMPLES: usize = 320_000; // 20 s
        const MAX_WINDOW_SAMPLES: usize = 480_000; // 30 s Whisper receptive window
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

impl WhisperTurboEngine {
    fn transcribe_window(&mut self, samples_16k: &[f32]) -> Result<String> {
        let mel = whisper_log_mel_with_bins(samples_16k, self.n_mels);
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

        let max_steps = (samples_16k.len() * 8 / 16_000).clamp(32, 448);
        let mut generated: Vec<u32> = Vec::new();
        let mut next_input_id = self.sot_id;

        let has_langs = !self.lang_token_ids.is_empty();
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

            let first_text_step = if has_langs { 3 } else { 2 };
            match step {
                0 if has_langs => {
                    next_input_id = pick_best_lang_token(logits, &self.lang_token_ids);
                }
                0 => {
                    next_input_id = self.transcribe_id;
                }
                1 if has_langs => {
                    next_input_id = self.transcribe_id;
                }
                1 => {
                    next_input_id = self.no_timestamps_id;
                }
                2 if has_langs => {
                    next_input_id = self.no_timestamps_id;
                }
                _ => {
                    let suppress = if step == first_text_step {
                        &self.begin_suppress_tokens
                    } else {
                        &self.suppress_tokens
                    };
                    let next_tok = select_next_token(
                        logits,
                        &generated,
                        Some(suppress),
                        Some(&self.punct_tokens),
                    ) as u32;
                    if next_tok == self.eos_id {
                        break;
                    }
                    generated.push(next_tok);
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
