use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::models::{
    ModelId, is_silero_vad_installed, model_dir_for, silero_vad_dir, silero_vad_path,
};

const SILERO_VAD_URL: &str = "https://raw.githubusercontent.com/snakers4/silero-vad/master/src/silero_vad/data/silero_vad.onnx";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadStatus {
    Idle,
    Running {
        model_id: ModelId,
        current_file: String,
        file_index: usize,
        total_files: usize,
        bytes_downloaded: u64,
        total_bytes: u64,
    },
    Completed(ModelId),
    Failed {
        model_id: ModelId,
        error: String,
    },
    Cancelled(ModelId),
}

impl DownloadStatus {
    pub fn fraction(&self) -> Option<f32> {
        match self {
            DownloadStatus::Running {
                bytes_downloaded,
                total_bytes,
                ..
            } if *total_bytes > 0 => {
                Some((*bytes_downloaded as f32 / *total_bytes as f32).clamp(0.0, 1.0))
            }
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize)]
struct HfTreeEntry {
    #[serde(rename = "type")]
    kind: String,
    path: String,
    #[serde(default)]
    size: u64,
}

struct DownloadJob {
    url: String,
    dest: PathBuf,
    display_name: String,
    expected_bytes: u64,
}

/// Manages one background model download at a time with byte-level progress and cancellation.
#[derive(Clone)]
pub struct DownloadManager {
    status: Arc<Mutex<DownloadStatus>>,
    cancel_flag: Arc<Mutex<Option<Arc<AtomicBool>>>>,
}

impl Default for DownloadManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DownloadManager {
    pub fn new() -> Self {
        Self {
            status: Arc::new(Mutex::new(DownloadStatus::Idle)),
            cancel_flag: Arc::new(Mutex::new(None)),
        }
    }

    pub fn status(&self) -> DownloadStatus {
        self.status
            .lock()
            .map(|g| g.clone())
            .unwrap_or(DownloadStatus::Idle)
    }

    pub fn is_downloading(&self, model_id: ModelId) -> bool {
        matches!(
            self.status(),
            DownloadStatus::Running { model_id: active, .. } if active == model_id
        )
    }

    pub fn cancel_active(&self) {
        if let Ok(guard) = self.cancel_flag.lock()
            && let Some(flag) = guard.as_ref()
        {
            flag.store(true, Ordering::Relaxed);
        }
    }

    /// Starts downloading `model_id` (plus Silero VAD if missing) on a background OS thread.
    pub fn start_download(
        &self,
        model_id: ModelId,
        on_finished: impl Fn(Result<ModelId, String>) + Send + 'static,
    ) {
        if model_id == ModelId::CustomLocal {
            return;
        }
        if matches!(self.status(), DownloadStatus::Running { .. }) {
            return;
        }

        let cancel = Arc::new(AtomicBool::new(false));
        if let Ok(mut g) = self.cancel_flag.lock() {
            *g = Some(Arc::clone(&cancel));
        }

        let status_arc = Arc::clone(&self.status);
        set_status(
            &status_arc,
            DownloadStatus::Running {
                model_id,
                current_file: "Fetching model manifest...".to_string(),
                file_index: 0,
                total_files: 1,
                bytes_downloaded: 0,
                total_bytes: 0,
            },
        );

        thread::Builder::new()
            .name("koto-model-dl".to_string())
            .spawn(move || {
                let res = run_download_jobs(model_id, &status_arc, &cancel);
                match res {
                    Ok(()) => {
                        set_status(&status_arc, DownloadStatus::Completed(model_id));
                        on_finished(Ok(model_id));
                    }
                    Err(err) if cancel.load(Ordering::Relaxed) => {
                        set_status(&status_arc, DownloadStatus::Cancelled(model_id));
                        on_finished(Err(err.to_string()));
                    }
                    Err(err) => {
                        let msg = format!("{err:#}");
                        set_status(
                            &status_arc,
                            DownloadStatus::Failed {
                                model_id,
                                error: msg.clone(),
                            },
                        );
                        on_finished(Err(msg));
                    }
                }
            })
            .ok();
    }
}

fn set_status(arc: &Mutex<DownloadStatus>, next: DownloadStatus) {
    if let Ok(mut g) = arc.lock() {
        *g = next;
    }
}

fn build_http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .build()
        .into()
}

fn collect_jobs(agent: &ureq::Agent, model_id: ModelId) -> Result<Vec<DownloadJob>> {
    let desc = model_id.descriptor();
    let dest_dir =
        model_dir_for(model_id, None).context("cannot resolve destination directory for model")?;
    fs::create_dir_all(&dest_dir)?;

    let mut jobs = Vec::new();
    if !is_silero_vad_installed() {
        fs::create_dir_all(silero_vad_dir())?;
        jobs.push(DownloadJob {
            url: SILERO_VAD_URL.to_string(),
            dest: silero_vad_path(),
            display_name: "silero_vad.onnx".to_string(),
            expected_bytes: 2_300_000,
        });
    }

    let needs_recursive = desc
        .include_only
        .is_some_and(|list| list.iter().any(|p| p.contains('/')));
    let api_url = if desc.hf_subdir.is_empty() {
        if needs_recursive {
            format!(
                "https://huggingface.co/api/models/{}/tree/main?recursive=true",
                desc.hf_repo
            )
        } else {
            format!(
                "https://huggingface.co/api/models/{}/tree/main",
                desc.hf_repo
            )
        }
    } else {
        format!(
            "https://huggingface.co/api/models/{}/tree/main/{}",
            desc.hf_repo, desc.hf_subdir
        )
    };

    let body = agent
        .get(&api_url)
        .header("User-Agent", "Koto/0.1")
        .call()
        .with_context(|| format!("failed to query HuggingFace manifest at {api_url}"))?
        .body_mut()
        .read_to_string()?;

    let entries: Vec<HfTreeEntry> =
        serde_json::from_str(&body).context("failed to parse HuggingFace tree response")?;

    for entry in entries {
        if entry.kind != "file" {
            continue;
        }
        let file_name = Path::new(&entry.path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&entry.path)
            .to_string();

        let keep = match desc.include_only {
            Some(allow_list) if needs_recursive => allow_list.contains(&entry.path.as_str()),
            Some(allow_list) => allow_list.contains(&file_name.as_str()),
            None => is_runtime_asset(&file_name),
        };
        if !keep {
            continue;
        }

        let url = format!(
            "https://huggingface.co/{}/resolve/main/{}",
            desc.hf_repo, entry.path
        );
        jobs.push(DownloadJob {
            url,
            dest: dest_dir.join(&file_name),
            display_name: file_name,
            expected_bytes: entry.size,
        });
    }

    anyhow::ensure!(
        !jobs.is_empty(),
        "no downloadable ONNX files found in {}",
        desc.hf_repo
    );
    Ok(jobs)
}

fn is_runtime_asset(file_name: &str) -> bool {
    file_name.ends_with(".onnx")
        || file_name.ends_with(".onnx.data")
        || file_name.ends_with(".onnx_data")
        || file_name == "tokenizer.model"
        || file_name == "tokenizer.json"
        || file_name == "vocab.txt"
        || file_name == "config.json"
        || file_name == "generation_config.json"
        || file_name == "preprocessor_config.json"
}

fn part_file_path(dest: &Path) -> PathBuf {
    let mut os = dest.as_os_str().to_os_string();
    os.push(".part");
    PathBuf::from(os)
}

fn run_download_jobs(
    model_id: ModelId,
    status_arc: &Mutex<DownloadStatus>,
    cancel: &AtomicBool,
) -> Result<()> {
    let agent = build_http_agent();
    let jobs = collect_jobs(&agent, model_id)?;
    let total_files = jobs.len();
    let total_bytes: u64 = jobs.iter().map(|j| j.expected_bytes).sum();
    let mut completed_bytes = 0u64;

    for (idx, job) in jobs.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            anyhow::bail!("download cancelled");
        }
        if job.dest.is_file()
            && job.expected_bytes > 0
            && fs::metadata(&job.dest).map(|m| m.len()).unwrap_or(0) == job.expected_bytes
        {
            completed_bytes += job.expected_bytes;
            continue;
        }

        let part_path = part_file_path(&job.dest);
        let transfer_res = download_to_part(
            &agent,
            &job,
            &part_path,
            idx,
            total_files,
            completed_bytes,
            total_bytes,
            model_id,
            status_arc,
            cancel,
        );
        match transfer_res {
            Ok(file_bytes) => {
                completed_bytes += file_bytes.max(job.expected_bytes);
            }
            Err(err) => {
                let _ = fs::remove_file(&part_path);
                return Err(err);
            }
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn download_to_part(
    agent: &ureq::Agent,
    job: &DownloadJob,
    part_path: &Path,
    idx: usize,
    total_files: usize,
    completed_bytes: u64,
    total_bytes: u64,
    model_id: ModelId,
    status_arc: &Mutex<DownloadStatus>,
    cancel: &AtomicBool,
) -> Result<u64> {
    let resp = agent
        .get(&job.url)
        .header("User-Agent", "Koto/0.1")
        .call()
        .with_context(|| format!("failed to download {}", job.display_name))?;

    let content_len = resp
        .headers()
        .get("Content-Length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(job.expected_bytes);

    let mut reader = resp.into_body().into_reader();
    let mut out = File::create(part_path)?;
    let mut buf = [0u8; 64 * 1024];
    let mut file_bytes = 0u64;

    loop {
        if cancel.load(Ordering::Relaxed) {
            anyhow::bail!("download cancelled");
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        file_bytes += n as u64;
        set_status(
            status_arc,
            DownloadStatus::Running {
                model_id,
                current_file: job.display_name.clone(),
                file_index: idx + 1,
                total_files,
                bytes_downloaded: completed_bytes + file_bytes,
                total_bytes: total_bytes.max(completed_bytes + content_len),
            },
        );
    }
    out.flush()?;
    drop(out);

    if job.dest.exists() {
        let _ = fs::remove_file(&job.dest);
    }
    fs::rename(part_path, &job.dest)?;
    Ok(file_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_status_fraction_clamps_and_checks_assets() {
        let running = DownloadStatus::Running {
            model_id: ModelId::ParakeetRealtime120m,
            current_file: "encoder.onnx".to_string(),
            file_index: 1,
            total_files: 2,
            bytes_downloaded: 50,
            total_bytes: 100,
        };
        assert_eq!(running.fraction(), Some(0.5));
        assert_eq!(DownloadStatus::Idle.fraction(), None);
        assert!(is_runtime_asset("encoder-model.int8.onnx"));
        assert!(is_runtime_asset("encoder.onnx.data"));
        assert!(is_runtime_asset("encoder_model_q4.onnx_data"));
        assert!(is_runtime_asset("generation_config.json"));
        assert!(!is_runtime_asset("README.md"));
        assert_eq!(
            part_file_path(Path::new("encoder.onnx")),
            PathBuf::from("encoder.onnx.part")
        );
    }
}
