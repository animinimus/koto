use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use koto_audio::AudioEngine;

use crate::download::{DownloadManager, DownloadStatus};
use crate::models::{AsrSettings, ExecutionMode, ModelId, is_silero_vad_installed};
use crate::pipeline::run_asr_worker;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UtteranceRecord {
    pub id: u64,
    pub session_id: u64,
    pub text: String,
    pub model_label: String,
    pub duration_ms: u64,
    pub created_epoch_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineLoadState {
    NoModelDownloaded,
    ModelNotLoaded,
    Loading(String),
    Ready {
        model_label: String,
        backend_label: String,
        is_streaming: bool,
    },
    Error(String),
}

#[derive(Debug, Clone)]
pub struct TranscriptSnapshot {
    pub interim_text: String,
    /// Session ID that produced `interim_text` (`0` when empty or unassigned).
    pub interim_session_id: u64,
    pub committed: Vec<UtteranceRecord>,
    pub is_speaking: bool,
    pub vad_probability: f32,
    pub engine_state: EngineLoadState,
    pub vad_ready: bool,
    /// Monotonically increasing sequence number acknowledged after each session flush completes.
    pub flush_ack_seq: u64,
}

impl Default for TranscriptSnapshot {
    fn default() -> Self {
        Self {
            interim_text: String::new(),
            interim_session_id: 0,
            committed: Vec::new(),
            is_speaking: false,
            vad_probability: 0.0,
            engine_state: EngineLoadState::NoModelDownloaded,
            vad_ready: false,
            flush_ack_seq: 0,
        }
    }
}

pub(crate) enum WorkerCommand {
    ReloadEngine,
    ReloadVad,
    BeginSession(u64),
    FinishSession(u64),
    ClearTranscript,
    Shutdown,
}

pub(crate) struct SettingsState {
    pub(crate) settings: AsrSettings,
    pub(crate) selection_rev: u64,
}

pub(crate) struct SharedAsr {
    settings: Mutex<SettingsState>,
    transcript: Mutex<TranscriptSnapshot>,
    notify_cb: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl SharedAsr {
    pub(crate) fn new(initial_settings: AsrSettings) -> Self {
        Self {
            settings: Mutex::new(SettingsState {
                settings: initial_settings,
                selection_rev: 0,
            }),
            transcript: Mutex::new(TranscriptSnapshot::default()),
            notify_cb: Mutex::new(None),
        }
    }

    pub(crate) fn notify(&self) {
        let cb = self
            .notify_cb
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(Arc::clone));
        if let Some(cb) = cb {
            cb();
        }
    }

    pub(crate) fn settings(&self) -> AsrSettings {
        self.settings
            .lock()
            .map(|g| g.settings.clone())
            .unwrap_or_default()
    }

    pub(crate) fn selection_revision(&self) -> u64 {
        self.settings.lock().map(|g| g.selection_rev).unwrap_or(0)
    }

    pub(crate) fn activate_downloaded_model_if_unmodified(
        &self,
        done_id: ModelId,
        expected_rev: u64,
        persist: bool,
    ) -> bool {
        if let Ok(mut state) = self.settings.lock()
            && state.selection_rev == expected_rev
        {
            state.settings.active_model = done_id;
            if persist {
                let _ = state.settings.save();
            }
            return true;
        }
        false
    }

    pub(crate) fn update_transcript(&self, f: impl FnOnce(&mut TranscriptSnapshot)) {
        if let Ok(mut guard) = self.transcript.lock() {
            f(&mut guard);
        }
        self.notify();
    }
}

/// Thread-safe controller managing model settings, downloads, VAD, and live transcription.
#[derive(Clone)]
pub struct AsrController {
    inner: Arc<AsrControllerInner>,
}

struct AsrControllerInner {
    shared: Arc<SharedAsr>,
    downloader: DownloadManager,
    cmd_tx: Sender<WorkerCommand>,
    next_flush_seq: AtomicU64,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl AsrController {
    pub fn start(audio: AudioEngine) -> Self {
        let shared = Arc::new(SharedAsr::new(AsrSettings::load()));
        let downloader = DownloadManager::new();
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let worker_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("koto-asr".to_string())
            .spawn(move || run_asr_worker(audio, worker_shared, cmd_rx))
            .expect("failed to spawn koto-asr worker thread");

        let _ = cmd_tx.send(WorkerCommand::ReloadVad);
        let _ = cmd_tx.send(WorkerCommand::ReloadEngine);

        Self {
            inner: Arc::new(AsrControllerInner {
                shared,
                downloader,
                cmd_tx,
                next_flush_seq: AtomicU64::new(0),
                worker: Mutex::new(Some(worker)),
            }),
        }
    }

    /// Registers an optional UI wake callback invoked when transcript or model state changes.
    pub fn set_notify_callback(&self, cb: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut g) = self.inner.shared.notify_cb.lock() {
            *g = Some(Arc::new(cb));
        }
    }

    pub fn settings(&self) -> AsrSettings {
        self.inner.shared.settings()
    }

    pub fn transcript_snapshot(&self) -> TranscriptSnapshot {
        self.inner
            .shared
            .transcript
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn download_status(&self) -> DownloadStatus {
        self.inner.downloader.status()
    }

    pub fn select_model(&self, model_id: ModelId) {
        self.update_settings(true, |s| s.active_model = model_id);
        let _ = self.inner.cmd_tx.send(WorkerCommand::ReloadEngine);
    }

    pub fn set_execution_mode(&self, mode: ExecutionMode) {
        self.update_settings(false, |s| s.execution_mode = mode);
        let _ = self.inner.cmd_tx.send(WorkerCommand::ReloadEngine);
    }

    pub fn set_live_preview(&self, enabled: bool) {
        self.update_settings(false, |s| s.live_preview = enabled);
    }

    pub fn set_custom_model_dir(&self, dir: Option<String>) {
        let has_dir = dir.as_deref().is_some_and(|s| !s.trim().is_empty());
        self.update_settings(has_dir, |s| {
            s.custom_model_dir = dir;
            if s.custom_model_dir.is_some() {
                s.active_model = ModelId::CustomLocal;
            }
        });
        let _ = self.inner.cmd_tx.send(WorkerCommand::ReloadEngine);
    }

    pub fn download_model(&self, model_id: ModelId) {
        let cmd_tx = self.inner.cmd_tx.clone();
        let shared = Arc::clone(&self.inner.shared);
        let start_rev = shared.selection_revision();
        self.inner.downloader.start_download(model_id, move |res| {
            if is_silero_vad_installed() {
                let _ = cmd_tx.send(WorkerCommand::ReloadVad);
            }
            if let Ok(done_id) = res
                && shared.activate_downloaded_model_if_unmodified(done_id, start_rev, true)
            {
                let _ = cmd_tx.send(WorkerCommand::ReloadEngine);
            }
            shared.notify();
        });
    }

    pub fn cancel_download(&self) {
        self.inner.downloader.cancel_active();
        self.inner.shared.notify();
    }

    pub fn delete_installed_model(&self, model_id: ModelId) -> Result<(), String> {
        let was_active = self.settings().active_model == model_id;
        crate::models::delete_model(model_id)
            .map_err(|e| format!("Failed to delete {}: {e:#}", model_id.descriptor().title))?;
        if was_active {
            if let Ok(mut state) = self.inner.shared.settings.lock() {
                state.selection_rev = state.selection_rev.wrapping_add(1);
            }
            let _ = self.inner.cmd_tx.send(WorkerCommand::ReloadEngine);
        }
        self.inner.shared.notify();
        Ok(())
    }

    /// Allocates a new monotonic dictation session ID and notifies the worker.
    pub fn begin_session(&self) -> u64 {
        let seq = self.inner.next_flush_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.inner.cmd_tx.send(WorkerCommand::BeginSession(seq));
        seq
    }

    /// Requests the worker to flush any pending speech and acknowledge the given session ID.
    pub fn finish_session(&self, session_id: u64) {
        let _ = self
            .inner
            .cmd_tx
            .send(WorkerCommand::FinishSession(session_id));
    }

    pub fn clear_transcript(&self) {
        let _ = self.inner.cmd_tx.send(WorkerCommand::ClearTranscript);
    }

    fn update_settings(&self, bumps_selection: bool, f: impl FnOnce(&mut AsrSettings)) {
        if let Ok(mut g) = self.inner.shared.settings.lock() {
            f(&mut g.settings);
            if bumps_selection {
                g.selection_rev = g.selection_rev.wrapping_add(1);
            }
            let _ = g.settings.save();
        }
        self.inner.shared.notify();
    }
}

impl Drop for AsrControllerInner {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(WorkerCommand::Shutdown);
        if let Ok(mut g) = self.worker.lock()
            && let Some(handle) = g.take()
        {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reentrant_notify_callback_does_not_deadlock() {
        let shared = Arc::new(SharedAsr::new(AsrSettings::default()));
        let shared_clone = Arc::clone(&shared);
        let called = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let called_clone = Arc::clone(&called);

        let cb: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if let Ok(mut g) = shared_clone.notify_cb.lock() {
                *g = None;
            }
            called_clone.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        if let Ok(mut g) = shared.notify_cb.lock() {
            *g = Some(cb);
        }

        shared.notify();
        assert!(called.load(std::sync::atomic::Ordering::SeqCst));
        assert!(shared.notify_cb.lock().unwrap().is_none());
    }

    #[test]
    fn download_completion_preserves_newer_model_selection() {
        let shared = SharedAsr::new(AsrSettings::default());
        let rev_at_start = shared.selection_revision();

        // User switches to another model while download is running.
        {
            let mut state = shared.settings.lock().unwrap();
            state.settings.active_model = ModelId::ParakeetUltraInt8;
            state.selection_rev += 1;
        }

        let applied = shared.activate_downloaded_model_if_unmodified(
            ModelId::ParakeetRedux,
            rev_at_start,
            false,
        );
        assert!(!applied);
        assert_eq!(shared.settings().active_model, ModelId::ParakeetUltraInt8);

        let rev_now = shared.selection_revision();
        let applied_now =
            shared.activate_downloaded_model_if_unmodified(ModelId::ParakeetRedux, rev_now, false);
        assert!(applied_now);
        assert_eq!(shared.settings().active_model, ModelId::ParakeetRedux);
    }
}
