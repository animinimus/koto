use std::collections::HashSet;
use std::path::Path;

use anyhow::Result;
use ndarray::ArrayViewD;
use ort::environment::Environment;
use ort::session::Session;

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

pub(crate) fn argmax_last_step(
    logits_view: ArrayViewD<'_, f32>,
    suppress: Option<&HashSet<usize>>,
) -> usize {
    let shape = logits_view.shape();
    let seq_len = shape[1];
    let vocab = shape[2];
    let Some(slice) = logits_view.as_slice() else {
        return 0;
    };
    let offset = (seq_len - 1) * vocab;
    let row = &slice[offset..offset + vocab];
    let mut best_id = 0usize;
    let mut best_val = f32::NEG_INFINITY;
    for (idx, &v) in row.iter().enumerate() {
        if let Some(sup) = suppress
            && sup.contains(&idx)
        {
            continue;
        }
        if v > best_val {
            best_val = v;
            best_id = idx;
        }
    }
    best_id
}

/// Detects greedy decoder repetition loops (single token or alternating bigram repeated >= 6 times).
pub(crate) fn has_trailing_repetition_loop(tokens: &[u32]) -> bool {
    let n = tokens.len();
    if n >= 6 && tokens[n - 6..].iter().all(|&t| t == tokens[n - 1]) {
        return true;
    }
    if n >= 12 {
        let a = tokens[n - 2];
        let b = tokens[n - 1];
        if tokens[n - 12..]
            .as_chunks::<2>()
            .0
            .iter()
            .all(|&[first, second]| first == a && second == b)
        {
            return true;
        }
    }
    false
}
