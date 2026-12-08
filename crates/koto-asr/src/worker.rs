use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use koto_audio::{
    AudioEngine, MicStatus, MonoResampler16k, SileroVad, TARGET_SAMPLE_RATE, VadConfig, VadEvent,
    VadSegmenter,
};

use crate::download::{DownloadManager, DownloadStatus};
use crate::engine::{LoadedEngine, load_engine};
use crate::models::{
    AsrSettings, ExecutionMode, ModelId, is_model_installed, is_silero_vad_installed,
    model_dir_for, silero_vad_path,
};

const MAX_COMMITTED_HISTORY: usize = 64;
const NON_STREAMING_PREVIEW_MIN_SAMPLES: usize = 16_000;
const NON_STREAMING_PREVIEW_INTERVAL: Duration = Duration::from_millis(700);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UtteranceRecord {
    pub id: u64,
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
    pub committed: Vec<UtteranceRecord>,
    pub is_speaking: bool,
    pub vad_probability: f32,
    pub engine_state: EngineLoadState,
    pub vad_ready: bool,
}

impl Default for TranscriptSnapshot {
    fn default() -> Self {
        Self {
            interim_text: String::new(),
            committed: Vec::new(),
            is_speaking: false,
            vad_probability: 0.0,
            engine_state: EngineLoadState::NoModelDownloaded,
            vad_ready: false,
        }
    }
}

enum WorkerCommand {
    ReloadEngine,
    ReloadVad,
    ClearTranscript,
    Shutdown,
}

struct SharedAsr {
    settings: Mutex<AsrSettings>,
    transcript: Mutex<TranscriptSnapshot>,
    notify_cb: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

impl SharedAsr {
    fn notify(&self) {
        if let Ok(guard) = self.notify_cb.lock()
            && let Some(cb) = guard.as_ref()
        {
            cb();
        }
    }

    fn update_transcript(&self, f: impl FnOnce(&mut TranscriptSnapshot)) {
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
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl AsrController {
    pub fn start(audio: AudioEngine) -> Self {
        let initial_settings = AsrSettings::load();
        let shared = Arc::new(SharedAsr {
            settings: Mutex::new(initial_settings),
            transcript: Mutex::new(TranscriptSnapshot::default()),
            notify_cb: Mutex::new(None),
        });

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
                worker: Mutex::new(Some(worker)),
            }),
        }
    }

    /// Registers an optional UI wake callback invoked when transcript or model state changes.
    pub fn set_notify_callback(&self, cb: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut g) = self.inner.shared.notify_cb.lock() {
            *g = Some(Box::new(cb));
        }
    }

    pub fn settings(&self) -> AsrSettings {
        self.inner
            .shared
            .settings
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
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
        self.update_settings(|s| s.active_model = model_id);
        let _ = self.inner.cmd_tx.send(WorkerCommand::ReloadEngine);
    }

    pub fn set_execution_mode(&self, mode: ExecutionMode) {
        self.update_settings(|s| s.execution_mode = mode);
        let _ = self.inner.cmd_tx.send(WorkerCommand::ReloadEngine);
    }

    pub fn set_live_preview(&self, enabled: bool) {
        self.update_settings(|s| s.live_preview = enabled);
    }

    pub fn set_custom_model_dir(&self, dir: Option<String>) {
        self.update_settings(|s| {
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
        self.inner.downloader.start_download(model_id, move |res| {
            if let Ok(done_id) = res {
                let _ = cmd_tx.send(WorkerCommand::ReloadVad);
                if let Ok(mut s) = shared.settings.lock() {
                    s.active_model = done_id;
                    let _ = s.save();
                }
                let _ = cmd_tx.send(WorkerCommand::ReloadEngine);
            }
            shared.notify();
        });
    }

    pub fn cancel_download(&self) {
        self.inner.downloader.cancel_active();
        self.inner.shared.notify();
    }

    pub fn delete_installed_model(&self, model_id: ModelId) {
        let was_active = self.settings().active_model == model_id;
        let _ = crate::models::delete_model(model_id);
        if was_active {
            let _ = self.inner.cmd_tx.send(WorkerCommand::ReloadEngine);
        }
        self.inner.shared.notify();
    }

    pub fn clear_transcript(&self) {
        let _ = self.inner.cmd_tx.send(WorkerCommand::ClearTranscript);
    }

    fn update_settings(&self, f: impl FnOnce(&mut AsrSettings)) {
        if let Ok(mut g) = self.inner.shared.settings.lock() {
            f(&mut g);
            let _ = g.save();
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

fn reload_engine_for_settings(shared: &SharedAsr, engine: &mut Option<LoadedEngine>) {
    *engine = None;
    let settings = shared
        .settings
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    let installed = is_model_installed(settings.active_model, settings.custom_model_dir.as_deref());
    if !installed {
        let any_catalog_installed = ModelId::ALL_CATALOG
            .iter()
            .any(|&id| is_model_installed(id, None));
        let next_state = if any_catalog_installed || settings.active_model == ModelId::CustomLocal {
            EngineLoadState::ModelNotLoaded
        } else {
            EngineLoadState::NoModelDownloaded
        };
        shared.update_transcript(|t| {
            t.engine_state = next_state;
            t.interim_text.clear();
        });
        return;
    }

    let title = settings.active_model.descriptor().title.to_string();
    shared.update_transcript(|t| {
        t.engine_state = EngineLoadState::Loading(title);
    });

    let Some(path) = model_dir_for(settings.active_model, settings.custom_model_dir.as_deref())
    else {
        shared.update_transcript(|t| {
            t.engine_state = EngineLoadState::ModelNotLoaded;
        });
        return;
    };

    match load_engine(settings.active_model, &path, settings.execution_mode) {
        Ok(loaded) => {
            let state = EngineLoadState::Ready {
                model_label: loaded.model_label.clone(),
                backend_label: loaded.engine.backend_label().to_string(),
                is_streaming: loaded.engine.is_streaming(),
            };
            *engine = Some(loaded);
            shared.update_transcript(|t| t.engine_state = state);
        }
        Err(err) => {
            shared.update_transcript(|t| {
                t.engine_state = EngineLoadState::Error(format!("{err:#}"));
            });
        }
    }
}

fn run_asr_worker(
    audio: AudioEngine,
    shared: Arc<SharedAsr>,
    cmd_rx: mpsc::Receiver<WorkerCommand>,
) {
    let mut resampler = MonoResampler16k::new(48_000).expect("resampler init");
    let mut vad = VadSegmenter::new(VadConfig::default(), None);
    let mut engine: Option<LoadedEngine> = None;

    let mut raw_scratch = Vec::with_capacity(4096);
    let mut pcm_16k = Vec::with_capacity(4096);
    let mut vad_events = Vec::with_capacity(8);
    let mut utterance_pcm: Vec<f32> = Vec::with_capacity(16_000 * 10);
    let mut utterance_started = Instant::now();
    let mut last_non_stream_preview = Instant::now();
    let mut next_utterance_id = 1u64;

    loop {
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                WorkerCommand::Shutdown => return,
                WorkerCommand::ReloadVad => {
                    let loaded_vad = if is_silero_vad_installed() {
                        SileroVad::load(&silero_vad_path()).ok()
                    } else {
                        None
                    };
                    let vad_ready = loaded_vad.is_some();
                    vad.set_silero(loaded_vad);
                    shared.update_transcript(|t| t.vad_ready = vad_ready);
                }
                WorkerCommand::ReloadEngine => {
                    reload_engine_for_settings(&shared, &mut engine);
                }
                WorkerCommand::ClearTranscript => {
                    utterance_pcm.clear();
                    vad.reset();
                    if let Some(loaded) = engine.as_mut() {
                        loaded.engine.reset();
                    }
                    shared.update_transcript(|t| {
                        t.interim_text.clear();
                        t.committed.clear();
                        t.is_speaking = false;
                    });
                }
            }
        }

        let mic_listening = matches!(audio.snapshot().status, MicStatus::Listening { .. });
        let sample_rate = audio.drain_raw_samples(&mut raw_scratch);

        if !mic_listening {
            if vad.is_speaking() {
                vad.flush_end(&mut vad_events);
            }
        } else if !raw_scratch.is_empty() {
            if resampler.input_rate() != sample_rate {
                let _ = resampler.set_input_rate(sample_rate);
            }
            pcm_16k.clear();
            if resampler.push_into(&raw_scratch, &mut pcm_16k).is_ok() && !pcm_16k.is_empty() {
                vad.push_samples(&pcm_16k, &mut vad_events);
            }
        }

        let live_preview = shared
            .settings
            .lock()
            .map(|s| s.live_preview)
            .unwrap_or(true);

        for ev in vad_events.drain(..) {
            match ev {
                VadEvent::SpeechStart { audio: pre_roll } => {
                    utterance_pcm.clear();
                    utterance_pcm.extend_from_slice(&pre_roll);
                    utterance_started = Instant::now();
                    last_non_stream_preview = Instant::now();

                    let mut interim = None;
                    if let Some(loaded) = engine.as_mut() {
                        loaded.engine.reset();
                        if loaded.engine.is_streaming()
                            && live_preview
                            && let Ok(Some(text)) = loaded.engine.feed_streaming_chunk(&pre_roll)
                        {
                            interim = Some(text);
                        }
                    }

                    shared.update_transcript(|t| {
                        t.is_speaking = true;
                        if let Some(text) = interim {
                            t.interim_text = text;
                        }
                        t.vad_probability = vad.last_probability();
                    });
                }
                VadEvent::SpeechAudio(chunk) => {
                    utterance_pcm.extend_from_slice(&chunk);
                    if let Some(loaded) = engine.as_mut() {
                        if loaded.engine.is_streaming() {
                            if live_preview
                                && let Ok(Some(interim)) =
                                    loaded.engine.feed_streaming_chunk(&chunk)
                            {
                                shared.update_transcript(|t| {
                                    t.interim_text = interim;
                                    t.vad_probability = vad.last_probability();
                                });
                            }
                        } else if live_preview
                            && utterance_pcm.len() >= NON_STREAMING_PREVIEW_MIN_SAMPLES
                            && last_non_stream_preview.elapsed() >= NON_STREAMING_PREVIEW_INTERVAL
                        {
                            if let Ok(preview) = loaded.engine.transcribe_utterance(&utterance_pcm)
                                && !preview.is_empty()
                            {
                                shared.update_transcript(|t| {
                                    t.interim_text = preview;
                                    t.vad_probability = vad.last_probability();
                                });
                            }
                            last_non_stream_preview = Instant::now();
                        }
                    }
                }
                VadEvent::SpeechEnd => {
                    let duration_ms =
                        ((utterance_pcm.len() as u64) * 1000) / (TARGET_SAMPLE_RATE as u64);
                    let final_text = if let Some(loaded) = engine.as_mut() {
                        if loaded.engine.is_streaming() && live_preview {
                            loaded
                                .engine
                                .finish_streaming_utterance()
                                .unwrap_or_default()
                        } else {
                            loaded
                                .engine
                                .transcribe_utterance(&utterance_pcm)
                                .unwrap_or_default()
                        }
                    } else {
                        String::new()
                    };

                    utterance_pcm.clear();
                    let model_label = engine
                        .as_ref()
                        .map(|e| e.model_label.clone())
                        .unwrap_or_default();

                    shared.update_transcript(|t| {
                        t.is_speaking = false;
                        t.interim_text.clear();
                        t.vad_probability = vad.last_probability();
                        if !final_text.is_empty() {
                            t.committed.push(UtteranceRecord {
                                id: next_utterance_id,
                                text: final_text,
                                model_label,
                                duration_ms: duration_ms
                                    .max(utterance_started.elapsed().as_millis() as u64),
                                created_epoch_ms: now_epoch_ms(),
                            });
                            next_utterance_id += 1;
                            if t.committed.len() > MAX_COMMITTED_HISTORY {
                                let excess = t.committed.len() - MAX_COMMITTED_HISTORY;
                                t.committed.drain(0..excess);
                            }
                        }
                    });
                }
            }
        }

        thread::sleep(Duration::from_millis(24));
    }
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
