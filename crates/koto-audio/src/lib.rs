mod analyzer;
mod resampler;
mod ring_buffer;
mod vad;

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, Sample, SampleFormat, Stream, StreamConfig};

pub use analyzer::{AudioTelemetry, FFT_SIZE, HOP_SIZE, SpectralAnalyzer};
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
    /// Actively capturing and analyzing microphone audio.
    Listening {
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

enum AudioCommand {
    Start,
    Pause,
    Cancel,
    SelectDevice(Option<String>),
    Shutdown,
}

struct AudioShared {
    snapshot: Mutex<AudioSnapshot>,
    analyzer: Mutex<SpectralAnalyzer>,
    mono_scratch: Mutex<Vec<f32>>,
    frame_ring: AudioFrameRing,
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
        });

        let (cmd_tx, cmd_rx) = mpsc::channel();
        let worker_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("koto-audio".to_string())
            .spawn(move || run_audio_worker(worker_shared, cmd_rx, start_listening))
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

    /// Toggles active microphone capture without tearing down the background worker.
    pub fn set_listening(&self, listening: bool) {
        let cmd = if listening {
            AudioCommand::Start
        } else {
            AudioCommand::Pause
        };
        let _ = self.inner.cmd_tx.send(cmd);
    }

    /// Stops listening immediately and discards unread buffered audio so nothing leaks into a new session.
    pub fn cancel_and_discard(&self) {
        self.inner.shared.frame_ring.clear();
        let _ = self.inner.cmd_tx.send(AudioCommand::Cancel);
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

fn run_audio_worker(
    shared: Arc<AudioShared>,
    cmd_rx: mpsc::Receiver<AudioCommand>,
    initial_listening: bool,
) {
    let mut active_stream: Option<Stream> = None;
    let mut selected_device_id: Option<String> = None;
    let mut last_device_name = "System Default".to_string();
    let mut wants_listening = initial_listening;

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            AudioCommand::Start => {
                wants_listening = true;
                if active_stream.is_some() {
                    continue;
                }
                start_stream(
                    &shared,
                    selected_device_id.as_deref(),
                    &mut active_stream,
                    &mut last_device_name,
                );
            }
            AudioCommand::Pause => {
                wants_listening = false;
                active_stream = None;
                reset_paused_snapshot(&shared, &last_device_name);
            }
            AudioCommand::Cancel => {
                wants_listening = false;
                active_stream = None;
                shared.frame_ring.clear();
                reset_paused_snapshot(&shared, &last_device_name);
            }
            AudioCommand::SelectDevice(device_id) => {
                selected_device_id = device_id;
                if let Ok(mut snap) = shared.snapshot.lock() {
                    snap.selected_device_id = selected_device_id.clone();
                }

                // Tear down the existing stream before opening the new device.
                active_stream = None;
                if wants_listening {
                    start_stream(
                        &shared,
                        selected_device_id.as_deref(),
                        &mut active_stream,
                        &mut last_device_name,
                    );
                } else {
                    last_device_name = resolve_device_label(selected_device_id.as_deref());
                    reset_paused_snapshot(&shared, &last_device_name);
                }
            }
            AudioCommand::Shutdown => {
                drop(active_stream.take());
                break;
            }
        }
    }
}

fn start_stream(
    shared: &Arc<AudioShared>,
    device_id: Option<&str>,
    active_stream: &mut Option<Stream>,
    last_device_name: &mut String,
) {
    match open_input_device(shared, device_id) {
        Ok((stream, device_name, sample_rate)) => {
            *last_device_name = device_name.clone();
            set_status(
                shared,
                MicStatus::Listening {
                    device_name,
                    sample_rate,
                },
            );
            *active_stream = Some(stream);
        }
        Err(err) => {
            *active_stream = None;
            set_status(shared, MicStatus::Unavailable(err));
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

fn set_status(shared: &AudioShared, status: MicStatus) {
    if let Ok(mut snap) = shared.snapshot.lock() {
        snap.status = status;
    }
}

fn enumerate_input_devices() -> Vec<InputDeviceInfo> {
    let host = cpal::default_host();
    let default_id = host
        .default_input_device()
        .and_then(|dev| dev.id().ok())
        .map(|id| id.to_string());

    let Ok(devices) = host.input_devices() else {
        return Vec::new();
    };

    let mut list: Vec<InputDeviceInfo> = devices
        .filter_map(|dev| {
            let id = dev.id().ok()?.to_string();
            let name = dev
                .description()
                .map(|desc| desc.name().to_string())
                .unwrap_or_else(|_| "Input Microphone".to_string());
            let is_default = default_id.as_deref() == Some(id.as_str());
            Some(InputDeviceInfo {
                id,
                name,
                is_default,
            })
        })
        .collect();

    list.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.cmp(&b.name))
    });
    list
}

fn resolve_device_label(device_id: Option<&str>) -> String {
    let host = cpal::default_host();
    let target = match device_id {
        Some(wanted_id) => host.input_devices().ok().and_then(|mut devs| {
            devs.find(|d| d.id().ok().is_some_and(|id| id.to_string() == wanted_id))
        }),
        None => host.default_input_device(),
    };

    target
        .and_then(|dev| dev.description().ok().map(|d| d.name().to_string()))
        .unwrap_or_else(|| "System Default".to_string())
}

fn open_input_device(
    shared: &Arc<AudioShared>,
    device_id: Option<&str>,
) -> Result<(Stream, String, u32), String> {
    let host = cpal::default_host();
    let device = match device_id {
        Some(wanted_id) => host
            .input_devices()
            .map_err(|e| format!("Failed to list microphones: {e}"))?
            .find(|dev| dev.id().ok().is_some_and(|id| id.to_string() == wanted_id))
            .ok_or_else(|| "Selected microphone is no longer connected".to_string())?,
        None => host
            .default_input_device()
            .ok_or_else(|| "No input microphone detected".to_string())?,
    };

    let device_name = device
        .description()
        .map(|desc| desc.name().to_string())
        .unwrap_or_else(|_| "Default Microphone".to_string());

    let supported_config = device
        .default_input_config()
        .map_err(|e| format!("Failed to read microphone config: {e}"))?;

    let sample_rate = supported_config.sample_rate();
    let channels = supported_config.channels().max(1) as usize;
    let sample_format = supported_config.sample_format();
    let config: StreamConfig = supported_config.into();

    if let Ok(mut analyzer) = shared.analyzer.lock() {
        *analyzer = SpectralAnalyzer::new(sample_rate);
    }
    shared.frame_ring.reset_with_sample_rate(sample_rate);

    let err_shared = Arc::clone(shared);
    let err_fn = move |err: cpal::Error| match err.kind() {
        // Transient buffer glitches or auto-reroutes keep the stream alive; do not mark mic dead.
        ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => {}
        _ => {
            set_status(
                &err_shared,
                MicStatus::Unavailable(format!("Microphone stream error: {err}")),
            );
        }
    };

    let stream = match sample_format {
        SampleFormat::F32 => {
            build_typed_stream::<f32>(&device, config, channels, Arc::clone(shared), err_fn)?
        }
        SampleFormat::I16 => {
            build_typed_stream::<i16>(&device, config, channels, Arc::clone(shared), err_fn)?
        }
        SampleFormat::I32 => {
            build_typed_stream::<i32>(&device, config, channels, Arc::clone(shared), err_fn)?
        }
        SampleFormat::I8 => {
            build_typed_stream::<i8>(&device, config, channels, Arc::clone(shared), err_fn)?
        }
        SampleFormat::U16 => {
            build_typed_stream::<u16>(&device, config, channels, Arc::clone(shared), err_fn)?
        }
        other => {
            return Err(format!("Unsupported microphone sample format: {other:?}"));
        }
    };

    stream
        .play()
        .map_err(|e| format!("Failed to start microphone stream: {e}"))?;

    Ok((stream, device_name, sample_rate))
}

fn build_typed_stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    channels: usize,
    shared: Arc<AudioShared>,
    err_fn: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<Stream, String>
where
    T: Sample + cpal::SizedSample,
    f32: FromSample<T>,
{
    device
        .build_input_stream(
            config,
            move |data: &[T], _| process_interleaved(data, channels, &shared),
            err_fn,
            None,
        )
        .map_err(|e| format!("Failed to open microphone input stream: {e}"))
}

fn process_interleaved<T>(data: &[T], channels: usize, shared: &AudioShared)
where
    T: Sample,
    f32: FromSample<T>,
{
    let Ok(mut scratch) = shared.mono_scratch.try_lock() else {
        return;
    };
    scratch.clear();

    if channels <= 1 {
        scratch.extend(data.iter().map(|&s| f32::from_sample(s)));
    } else {
        let inv = 1.0 / channels as f32;
        for frame in data.chunks_exact(channels) {
            let mut sum = 0.0_f32;
            for &sample in frame {
                sum += f32::from_sample(sample);
            }
            scratch.push(sum * inv);
        }
    }

    shared.frame_ring.try_push_from_callback(&scratch);

    let telemetry = if let Ok(mut analyzer) = shared.analyzer.try_lock() {
        analyzer.push_mono_samples(&scratch)
    } else {
        None
    };

    if let Some(telemetry) = telemetry
        && let Ok(mut snap) = shared.snapshot.try_lock()
    {
        snap.telemetry = telemetry;
    }
}
