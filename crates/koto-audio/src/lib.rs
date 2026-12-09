mod analyzer;
mod capture;
mod resampler;
mod ring_buffer;
mod vad;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use cpal::Stream;

pub use analyzer::{AudioTelemetry, FFT_SIZE, HOP_SIZE, SpectralAnalyzer};
use capture::{
    default_input_device_id, enumerate_input_devices, open_input_device, resolve_device_label,
};
pub use resampler::{MonoResampler16k, TARGET_SAMPLE_RATE};
pub use ring_buffer::{AudioFrameRing, PreRollRingBuffer};
pub use vad::{
    SileroVad, VAD_FRAME_SAMPLES, VadConfig, VadEvent, VadSegmenter, shared_ort_environment,
};

/// Metadata for an available audio input device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// Current capture status of the microphone pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MicStatus {
    /// Actively capturing and buffering microphone audio for dictation + visualization.
    Listening {
        device_name: String,
        sample_rate: u32,
    },
    /// Capturing live spectral telemetry for the visualizer only (no audio recorded/buffered).
    Monitoring {
        device_name: String,
        sample_rate: u32,
    },
    /// Capture is paused by the user.
    Paused { device_name: String },
    /// No usable microphone or stream error occurred.
    Unavailable(String),
}

/// Combined audio status and spectral telemetry shared with the UI thread.
#[derive(Debug, Clone)]
pub struct AudioSnapshot {
    pub telemetry: AudioTelemetry,
    pub status: MicStatus,
    pub selected_device_id: Option<String>,
}

impl Default for AudioSnapshot {
    fn default() -> Self {
        Self {
            telemetry: AudioTelemetry::default(),
            status: MicStatus::Paused {
                device_name: "System Default".to_string(),
            },
            selected_device_id: None,
        }
    }
}

pub(crate) enum AudioCommand {
    Start,
    Pause,
    Cancel(u64),
    SetMonitoring(bool),
    SelectDevice(Option<String>),
    RecoverInvalidated(u64),
    Shutdown,
}

pub(crate) struct AudioShared {
    pub(crate) snapshot: Mutex<AudioSnapshot>,
    pub(crate) analyzer: Mutex<SpectralAnalyzer>,
    pub(crate) mono_scratch: Mutex<Vec<f32>>,
    pub(crate) frame_ring: AudioFrameRing,
    pub(crate) recording_epoch: AtomicU64,
    pub(crate) stream_gen: AtomicU64,
    pub(crate) stream_failed: AtomicBool,
}

pub(crate) fn is_recording_epoch_active(epoch: u64) -> bool {
    (epoch & 1) == 1
}

fn transition_recording_epoch(epoch: &AtomicU64, active: bool) -> u64 {
    let mut next = u64::from(active);
    let _ = epoch.try_update(Ordering::AcqRel, Ordering::Acquire, |cur| {
        if active && is_recording_epoch_active(cur) {
            next = cur;
            return None;
        }
        let next_gen = (cur & !1).wrapping_add(2);
        next = if active { next_gen | 1 } else { next_gen };
        Some(next)
    });
    next
}

/// Thread-safe controller for real-time microphone capture and FFT telemetry.
///
/// Owns `cpal::Stream` on a dedicated OS thread because `cpal::Stream` is `!Send`.
#[derive(Clone)]
pub struct AudioEngine {
    inner: Arc<AudioEngineInner>,
}

struct AudioEngineInner {
    shared: Arc<AudioShared>,
    cmd_tx: Sender<AudioCommand>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl AudioEngine {
    /// Spawns the background audio worker in either listening or paused state.
    pub fn new(start_listening: bool) -> Self {
        let shared = Arc::new(AudioShared {
            snapshot: Mutex::new(AudioSnapshot::default()),
            analyzer: Mutex::new(SpectralAnalyzer::new(48_000)),
            mono_scratch: Mutex::new(Vec::with_capacity(4096)),
            // ~4 seconds capacity at 48 kHz so ASR worker never misses frames under transient load.
            frame_ring: AudioFrameRing::new(48_000 * 4, 48_000),
            recording_epoch: AtomicU64::new(u64::from(start_listening)),
            stream_gen: AtomicU64::new(0),
            stream_failed: AtomicBool::new(false),
        });

        let (cmd_tx, cmd_rx) = mpsc::channel();
        let worker_shared = Arc::clone(&shared);
        let worker_cmd_tx = cmd_tx.clone();
        let worker = thread::Builder::new()
            .name("koto-audio".to_string())
            .spawn(move || run_audio_worker(worker_shared, worker_cmd_tx, cmd_rx, start_listening))
            .expect("failed to spawn koto-audio thread");

        if start_listening {
            let _ = cmd_tx.send(AudioCommand::Start);
        }

        Self {
            inner: Arc::new(AudioEngineInner {
                shared,
                cmd_tx,
                worker: Mutex::new(Some(worker)),
            }),
        }
    }

    /// Initializes the audio engine and immediately starts listening on the default mic.
    pub fn start_listening() -> Self {
        Self::new(true)
    }

    /// Initializes the audio engine paused until the user toggles listening on.
    pub fn start_paused() -> Self {
        Self::new(false)
    }

    /// Toggles active microphone recording/dictation without tearing down the background worker.
    pub fn set_listening(&self, listening: bool) {
        transition_recording_epoch(&self.inner.shared.recording_epoch, listening);
        let cmd = if listening {
            AudioCommand::Start
        } else {
            AudioCommand::Pause
        };
        let _ = self.inner.cmd_tx.send(cmd);
    }

    /// Toggles ambient visualizer monitoring without recording audio into the ASR ring buffer.
    pub fn set_monitoring(&self, monitoring: bool) {
        let _ = self
            .inner
            .cmd_tx
            .send(AudioCommand::SetMonitoring(monitoring));
    }

    /// Stops listening immediately and discards unread buffered audio so nothing leaks into a new session.
    pub fn cancel_and_discard(&self) {
        let cancel_epoch = transition_recording_epoch(&self.inner.shared.recording_epoch, false);
        self.inner
            .shared
            .frame_ring
            .clear_if_epoch(&self.inner.shared.recording_epoch, cancel_epoch);
        let _ = self.inner.cmd_tx.send(AudioCommand::Cancel(cancel_epoch));
    }

    /// Enumerates currently available input microphones (default device first).
    pub fn list_input_devices(&self) -> Vec<InputDeviceInfo> {
        enumerate_input_devices()
    }

    /// Switches the active microphone (`None` selects the OS default input device).
    pub fn select_input_device(&self, device_id: Option<String>) {
        let _ = self
            .inner
            .cmd_tx
            .send(AudioCommand::SelectDevice(device_id));
    }

    /// Returns a lock-light snapshot of the latest spectral telemetry and mic status.
    pub fn snapshot(&self) -> AudioSnapshot {
        self.inner
            .shared
            .snapshot
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// Drains newly captured mono audio frames into `dst` and returns their device sample rate.
    pub fn drain_raw_samples(&self, dst: &mut Vec<f32>) -> u32 {
        self.inner.shared.frame_ring.drain_into(dst)
    }
}

impl Drop for AudioEngineInner {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(AudioCommand::Shutdown);
        if let Ok(mut guard) = self.worker.lock()
            && let Some(handle) = guard.take()
        {
            let _ = handle.join();
        }
    }
}

struct WorkerState {
    active_stream: Option<Stream>,
    active_device_id: Option<String>,
    selected_device_id: Option<String>,
    last_device_name: String,
    last_sample_rate: u32,
    wants_listening: bool,
    wants_monitoring: bool,
    recover_attempted: bool,
    stream_gen: u64,
}

impl WorkerState {
    fn drop_active_stream(&mut self, shared: &AudioShared) {
        self.stream_gen = self.stream_gen.wrapping_add(1);
        shared.stream_gen.store(self.stream_gen, Ordering::Release);
        self.active_stream = None;
        self.active_device_id = None;
    }

    fn sync_stream(&mut self, shared: &Arc<AudioShared>, cmd_tx: &Sender<AudioCommand>) {
        if !(self.wants_listening || self.wants_monitoring) {
            self.drop_active_stream(shared);
            reset_paused_snapshot(shared, &self.last_device_name);
            return;
        }

        if self.active_stream.is_some() && shared.stream_failed.load(Ordering::Acquire) {
            self.drop_active_stream(shared);
        }

        if self.active_stream.is_none() {
            self.stream_gen = self.stream_gen.wrapping_add(1);
            let next_gen = self.stream_gen;
            shared.stream_gen.store(next_gen, Ordering::Release);
            match open_input_device(shared, cmd_tx, self.selected_device_id.as_deref(), next_gen) {
                Ok((stream, device_name, sample_rate, resolved_id)) => {
                    self.last_device_name = device_name;
                    self.last_sample_rate = sample_rate;
                    self.active_device_id = resolved_id;
                    self.active_stream = Some(stream);
                }
                Err(err) => {
                    self.active_stream = None;
                    self.active_device_id = None;
                    set_status(shared, MicStatus::Unavailable(err));
                    return;
                }
            }
        }

        let status = if self.wants_listening {
            MicStatus::Listening {
                device_name: self.last_device_name.clone(),
                sample_rate: self.last_sample_rate,
            }
        } else {
            MicStatus::Monitoring {
                device_name: self.last_device_name.clone(),
                sample_rate: self.last_sample_rate,
            }
        };
        if let Ok(mut snap) = shared.snapshot.lock()
            && !shared.stream_failed.load(Ordering::Acquire)
        {
            snap.status = status;
        }
    }
}

fn run_audio_worker(
    shared: Arc<AudioShared>,
    cmd_tx: Sender<AudioCommand>,
    cmd_rx: mpsc::Receiver<AudioCommand>,
    initial_listening: bool,
) {
    let mut state = WorkerState {
        active_stream: None,
        active_device_id: None,
        selected_device_id: None,
        last_device_name: "System Default".to_string(),
        last_sample_rate: 48_000,
        wants_listening: initial_listening,
        wants_monitoring: false,
        recover_attempted: false,
        stream_gen: 0,
    };

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            AudioCommand::Start => {
                state.wants_listening = true;
                state.recover_attempted = false;
                if state.selected_device_id.is_none()
                    && state.active_stream.is_some()
                    && default_input_device_id() != state.active_device_id
                {
                    state.drop_active_stream(&shared);
                }
                state.sync_stream(&shared, &cmd_tx);
            }
            AudioCommand::Pause => {
                state.wants_listening = false;
                state.sync_stream(&shared, &cmd_tx);
            }
            AudioCommand::Cancel(cancel_epoch) => {
                state.wants_listening = false;
                state.sync_stream(&shared, &cmd_tx);
                shared
                    .frame_ring
                    .clear_if_epoch(&shared.recording_epoch, cancel_epoch);
            }
            AudioCommand::SetMonitoring(monitoring) => {
                state.wants_monitoring = monitoring;
                state.recover_attempted = false;
                state.sync_stream(&shared, &cmd_tx);
            }
            AudioCommand::SelectDevice(device_id) => {
                state.selected_device_id = device_id;
                state.recover_attempted = false;
                if let Ok(mut snap) = shared.snapshot.lock() {
                    snap.selected_device_id = state.selected_device_id.clone();
                }
                state.drop_active_stream(&shared);
                shared.frame_ring.clear();
                state.last_device_name = resolve_device_label(state.selected_device_id.as_deref());
                state.sync_stream(&shared, &cmd_tx);
            }
            AudioCommand::RecoverInvalidated(failed_gen) => {
                if failed_gen == state.stream_gen
                    && !state.recover_attempted
                    && (state.wants_listening || state.wants_monitoring)
                {
                    state.recover_attempted = true;
                    state.drop_active_stream(&shared);
                    state.sync_stream(&shared, &cmd_tx);
                }
            }
            AudioCommand::Shutdown => {
                drop(state.active_stream.take());
                break;
            }
        }
    }
}

fn reset_paused_snapshot(shared: &AudioShared, device_name: &str) {
    if let Ok(mut analyzer) = shared.analyzer.lock() {
        analyzer.reset();
    }
    if let Ok(mut snap) = shared.snapshot.lock() {
        snap.telemetry = AudioTelemetry {
            onset_count: snap.telemetry.onset_count,
            ..AudioTelemetry::default()
        };
        snap.status = MicStatus::Paused {
            device_name: device_name.to_string(),
        };
    }
}

pub(crate) fn set_stream_unavailable(shared: &AudioShared, reason: String) {
    if let Ok(mut snap) = shared.snapshot.lock() {
        shared.stream_failed.store(true, Ordering::Release);
        snap.status = MicStatus::Unavailable(reason);
    } else {
        shared.stream_failed.store(true, Ordering::Release);
    }
}

pub(crate) fn set_status(shared: &AudioShared, status: MicStatus) {
    if let Ok(mut snap) = shared.snapshot.lock() {
        snap.status = status;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_epoch_transitions_isolate_sessions_and_cancel() {
        let epoch = AtomicU64::new(0);
        assert!(!is_recording_epoch_active(epoch.load(Ordering::Acquire)));

        let start1 = transition_recording_epoch(&epoch, true);
        assert!(is_recording_epoch_active(start1));
        assert_eq!(transition_recording_epoch(&epoch, true), start1);

        let cancel1 = transition_recording_epoch(&epoch, false);
        assert!(!is_recording_epoch_active(cancel1));
        assert_ne!(cancel1, start1);

        let start2 = transition_recording_epoch(&epoch, true);
        assert!(is_recording_epoch_active(start2));
        assert_ne!(start2, start1);
    }

    #[test]
    fn set_stream_unavailable_prevents_status_overwrite() {
        let shared = AudioShared {
            snapshot: Mutex::new(AudioSnapshot::default()),
            analyzer: Mutex::new(SpectralAnalyzer::new(48_000)),
            mono_scratch: Mutex::new(Vec::new()),
            frame_ring: AudioFrameRing::new(4096, 48_000),
            recording_epoch: AtomicU64::new(0),
            stream_gen: AtomicU64::new(0),
            stream_failed: AtomicBool::new(false),
        };
        set_stream_unavailable(&shared, "stream error".into());
        assert!(shared.stream_failed.load(Ordering::Acquire));

        if let Ok(mut snap) = shared.snapshot.lock()
            && !shared.stream_failed.load(Ordering::Acquire)
        {
            snap.status = MicStatus::Monitoring {
                device_name: "Mic".into(),
                sample_rate: 48_000,
            };
        }
        let snap = shared.snapshot.lock().unwrap();
        assert!(matches!(snap.status, MicStatus::Unavailable(_)));
    }
}
