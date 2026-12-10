use std::collections::HashSet;
use std::path::Path;

use anyhow::Result;
use ndarray::ArrayViewD;
use ort::environment::Environment;
use ort::session::Session;
use tokenizers::Tokenizer;

use crate::models::ExecutionMode;

#[cfg(target_os = "macos")]
use crate::models::koto_data_dir;

/// Builds a standalone ORT session honoring the requested [`ExecutionMode`].
pub(crate) fn build_ort_session(
    env: &Environment,
    model_path: &Path,
    mode: ExecutionMode,
) -> Result<Session> {
    let builder = Session::builder(env)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .with_intra_threads(4)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .with_inter_threads(1)
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    let mut builder = match mode {
        ExecutionMode::AutoDirectMl => {
            #[cfg(target_os = "windows")]
            {
                builder
                    .with_execution_providers([
                        ort::ep::DirectML::default().build().error_on_failure(),
                        ort::ep::CPU::default().build().error_on_failure(),
                    ])
                    .map_err(|e| anyhow::anyhow!("{e}"))?
            }
            #[cfg(target_os = "macos")]
            {
                use ort::ep::coreml::{ComputeUnits, CoreML};
                let cache_dir = koto_data_dir().join("coreml-cache");
                let coreml = CoreML::default()
                    .with_compute_units(ComputeUnits::CPUAndGPU)
                    .with_model_cache_dir(cache_dir.to_string_lossy());
                builder
                    .with_execution_providers([
                        coreml.build().error_on_failure(),
                        ort::ep::CPU::default().build().error_on_failure(),
                    ])
                    .map_err(|e| anyhow::anyhow!("{e}"))?
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            {
                builder
                    .with_execution_providers([ort::ep::CPU::default().build().error_on_failure()])
                    .map_err(|e| anyhow::anyhow!("{e}"))?
            }
        }
        ExecutionMode::Cpu => builder
            .with_execution_providers([ort::ep::CPU::default().build().error_on_failure()])
            .map_err(|e| anyhow::anyhow!("{e}"))?,
    };

    builder
        .commit_from_file(model_path)
        .map_err(|e| anyhow::anyhow!("ORT session load failed for {}: {e}", model_path.display()))
}

pub(crate) fn kv_head_dim(
    session: &Session,
    input_name: &str,
    default_heads: usize,
    default_dim: usize,
) -> (usize, usize) {
    if let Some(info) = session.inputs().iter().find(|i| i.name() == input_name)
        && let Some(shape) = info.dtype().tensor_shape()
        && shape.len() == 4
    {
        let heads = usize::try_from(shape[1])
            .ok()
            .filter(|&v| v > 0)
            .unwrap_or(default_heads);
        let dim = usize::try_from(shape[3])
            .ok()
            .filter(|&v| v > 0)
            .unwrap_or(default_dim);
        return (heads, dim);
    }
    (default_heads, default_dim)
}

/// Reads input mel bin dimension `(1, frames, n_mels)` or `(1, n_mels, frames)` from encoder metadata,
/// bounded to sane acoustic filterbank widths `(40..=256)`.
pub(crate) fn infer_encoder_mel_bins(session: &Session, mel_axis: usize, fallback: usize) -> usize {
    if let Some(info) = session
        .inputs()
        .iter()
        .find(|i| i.name() == "input_features")
        && let Some(shape) = info.dtype().tensor_shape()
        && let Some(&dim) = shape.get(mel_axis)
        && let Ok(bins) = usize::try_from(dim)
        && (40..=256).contains(&bins)
    {
        return bins;
    }
    fallback.clamp(40, 256)
}

/// Precomputes token IDs whose decoded text contains only non-alphanumeric punctuation/whitespace
/// so consecutive duplicates (e.g. `,,` or `--`) can be blocked during greedy decoding.
pub(crate) fn collect_punctuation_token_ids(tokenizer: &Tokenizer) -> HashSet<u32> {
    let vocab_size = tokenizer.get_vocab_size(false);
    let mut set = HashSet::new();
    for id in 0..vocab_size {
        let Ok(piece) = tokenizer.decode(&[id as u32], true) else {
            continue;
        };
        let trimmed = piece.trim();
        // Exclude incomplete ByteLevel UTF-8 fragments that decode to U+FFFD replacement chars.
        if !trimmed.is_empty()
            && !trimmed.contains('\u{FFFD}')
            && !trimmed.chars().any(char::is_alphanumeric)
        {
            set.insert(id as u32);
        }
    }
    set
}

/// Returns true if appending `candidate` to `generated` would form a forbidden repetition loop:
/// - consecutive identical punctuation-only token (`,,`, `--`)
/// - 3+ identical consecutive tokens (`x x x`)
/// - 3+ cycles of a 2-token alternation (`a b a b a`)
/// - any repeated 4-gram across the generated sequence (`no_repeat_ngram_size = 4`)
pub(crate) fn is_repetition_blocked(
    generated: &[u32],
    candidate: u32,
    punct_tokens: Option<&HashSet<u32>>,
) -> bool {
    let n = generated.len();
    if n == 0 {
        return false;
    }
    if generated[n - 1] == candidate && punct_tokens.is_some_and(|p| p.contains(&candidate)) {
        return true;
    }
    if n >= 2 && generated[n - 1] == candidate && generated[n - 2] == candidate {
        return true;
    }
    if n >= 4
        && generated[n - 2] == candidate
        && generated[n - 4] == candidate
        && generated[n - 1] == generated[n - 3]
    {
        return true;
    }
    if n >= 3 {
        let suffix = &generated[n - 3..];
        for i in 0..=(n - 3) {
            if &generated[i..i + 3] == suffix && i + 3 < n && generated[i + 3] == candidate {
                return true;
            }
        }
    }
    false
}

/// Selects the highest-logit token at the final step while enforcing suppression masks and
/// decode-time anti-repetition constraints so the decoder pivots to its next-best hypothesis
/// (or EOS) rather than getting trapped in greedy loops.
pub(crate) fn select_next_token(
    logits_view: ArrayViewD<'_, f32>,
    generated: &[u32],
    suppress: Option<&HashSet<usize>>,
    punct_tokens: Option<&HashSet<u32>>,
) -> usize {
    let shape = logits_view.shape();
    let seq_len = shape[1];
    let vocab = shape[2];
    let Some(slice) = logits_view.as_slice() else {
        return 0;
    };
    let offset = (seq_len - 1) * vocab;
    let row = &slice[offset..offset + vocab];

    let mut best_id = None;
    let mut best_val = f32::NEG_INFINITY;
    let mut fallback_id = 0usize;
    let mut fallback_val = f32::NEG_INFINITY;

    for (idx, &v) in row.iter().enumerate() {
        if suppress.is_some_and(|sup| sup.contains(&idx)) {
            continue;
        }
        if v > fallback_val {
            fallback_val = v;
            fallback_id = idx;
        }
        if v > best_val && !is_repetition_blocked(generated, idx as u32, punct_tokens) {
            best_val = v;
            best_id = Some(idx);
        }
    }
    best_id.unwrap_or(fallback_id)
}

/// Splits long 16 kHz audio along low-energy boundaries between `min_window` and `max_window`
/// so encoder-decoder models stay within their attention window without cutting mid-syllable.
pub(crate) fn split_audio_on_energy(
    samples_16k: &[f32],
    min_window: usize,
    max_window: usize,
) -> Vec<&[f32]> {
    const SEARCH_STEP: usize = 1600; // 100 ms RMS scan step

    if samples_16k.len() <= max_window || max_window == 0 {
        return vec![samples_16k];
    }

    let min_win = min_window.min(max_window);
    let mut slices = Vec::new();
    let mut start = 0usize;

    while start < samples_16k.len() {
        let remaining = samples_16k.len() - start;
        if remaining <= max_window {
            slices.push(&samples_16k[start..]);
            break;
        }

        let low = start + min_win;
        let high = start + max_window;
        let mut best_split = high;
        let mut best_energy = f32::INFINITY;

        let mut pos = high.saturating_sub(SEARCH_STEP);
        while pos >= low {
            let end = (pos + SEARCH_STEP).min(samples_16k.len());
            let win = &samples_16k[pos..end];
            let mean_sq = win.iter().map(|&s| s * s).sum::<f32>() / (win.len().max(1) as f32);
            if mean_sq < best_energy {
                best_energy = mean_sq;
                best_split = pos + win.len() / 2;
            }
            if pos < SEARCH_STEP {
                break;
            }
            pos -= SEARCH_STEP;
        }

        let split = best_split.max(start + 1).min(samples_16k.len());
        slices.push(&samples_16k[start..split]);
        start = split;
    }

    slices
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use ndarray::Array3;

    use super::{select_next_token, split_audio_on_energy};

    #[test]
    fn select_next_token_pivots_away_from_repetition_loops() {
        // Vocab of 5 tokens: token 2 is punctuation and logits prefer token 2, then 4, then 3.
        let mut logits = Array3::<f32>::from_elem((1, 1, 5), -10.0);
        logits[[0, 0, 2]] = 9.0;
        logits[[0, 0, 4]] = 5.0;
        logits[[0, 0, 3]] = 1.0;

        let punct = HashSet::from([2u32]);
        // Consecutive punctuation blocked -> selects next-best token 4.
        assert_eq!(
            select_next_token(logits.view().into_dyn(), &[10, 2], None, Some(&punct)),
            4
        );

        // 4-gram repeat blocked -> selects next-best non-blocked token.
        let history = vec![10, 11, 12, 4, 99, 10, 11, 12];
        assert_eq!(
            select_next_token(logits.view().into_dyn(), &history, None, Some(&punct)),
            2
        );

        // Period-2 alternation [1, 4, 1, 4] blocks repeating 1 -> selects 2 or 4.
        logits[[0, 0, 1]] = 12.0;
        let alt_history = vec![1, 4, 1, 4];
        assert_eq!(
            select_next_token(logits.view().into_dyn(), &alt_history, None, None),
            2
        );
    }

    #[test]
    fn split_audio_on_energy_prefers_quiet_gap_within_window() {
        let mut pcm = vec![0.4_f32; 60_000];
        // Insert a silent gap around sample 24_000 (inside min=20_000..max=32_000).
        for s in &mut pcm[23_200..24_800] {
            *s = 0.0;
        }
        let chunks = split_audio_on_energy(&pcm, 20_000, 32_000);
        assert!(chunks.len() >= 2);
        assert!(
            (23_200..=24_800).contains(&chunks[0].len()),
            "expected split inside quiet gap, got {}",
            chunks[0].len()
        );
        let total: usize = chunks.iter().map(|c| c.len()).sum();
        assert_eq!(total, pcm.len());
    }
}
