use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, Sample, SampleFormat, Stream, StreamConfig};

use crate::{
    AudioCommand, AudioShared, InputDeviceInfo, SpectralAnalyzer, is_recording_epoch_active,
    set_stream_unavailable,
};

pub(crate) fn enumerate_input_devices() -> Vec<InputDeviceInfo> {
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

pub(crate) fn default_input_device_id() -> Option<String> {
    cpal::default_host()
        .default_input_device()
        .and_then(|dev| dev.id().ok())
        .map(|id| id.to_string())
}

pub(crate) fn resolve_device_label(device_id: Option<&str>) -> String {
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

pub(crate) fn open_input_device(
    shared: &Arc<AudioShared>,
    cmd_tx: &Sender<AudioCommand>,
    device_id: Option<&str>,
    stream_gen: u64,
) -> Result<(Stream, String, u32, Option<String>), String> {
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

    let resolved_device_id = device.id().ok().map(|id| id.to_string());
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
    shared.stream_failed.store(false, Ordering::Release);

    let err_shared = Arc::clone(shared);
    let err_tx = cmd_tx.clone();
    let err_fn = move |err: cpal::Error| match err.kind() {
        // Transient buffer glitches or auto-reroutes keep the stream alive; do not mark mic dead.
        ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => {}
        _ => {
            if err_shared.stream_gen.load(Ordering::Acquire) != stream_gen {
                return;
            }
            set_stream_unavailable(&err_shared, format!("Microphone stream error: {err}"));
            let _ = err_tx.send(AudioCommand::RecoverInvalidated(stream_gen));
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

    Ok((stream, device_name, sample_rate, resolved_device_id))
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
    let entry_epoch = shared.recording_epoch.load(Ordering::Acquire);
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

    // Only buffer raw PCM when recording was active at callback entry and remains in the same epoch.
    if is_recording_epoch_active(entry_epoch) {
        shared
            .frame_ring
            .try_push_for_epoch(&scratch, &shared.recording_epoch, entry_epoch);
    }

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AudioFrameRing, AudioSnapshot, SpectralAnalyzer};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU64};

    fn test_shared(recording_active: bool) -> AudioShared {
        AudioShared {
            snapshot: Mutex::new(AudioSnapshot::default()),
            analyzer: Mutex::new(SpectralAnalyzer::new(48_000)),
            mono_scratch: Mutex::new(Vec::with_capacity(2048)),
            frame_ring: AudioFrameRing::new(48_000, 48_000),
            recording_epoch: AtomicU64::new(u64::from(recording_active)),
            stream_gen: AtomicU64::new(0),
            stream_failed: AtomicBool::new(false),
        }
    }

    #[test]
    fn ambient_monitoring_updates_telemetry_without_recording_pcm() {
        let shared = test_shared(false);
        let wave: Vec<f32> = (0..2048)
            .map(|i| (2.0 * std::f32::consts::PI * 320.0 * (i as f32 / 48_000.0)).sin() * 0.25)
            .collect();

        process_interleaved(&wave, 1, &shared);

        let mut drained = Vec::new();
        shared.frame_ring.drain_into(&mut drained);
        assert!(
            drained.is_empty(),
            "monitoring mode must not buffer audio samples for ASR"
        );

        let snap = shared.snapshot.lock().unwrap();
        assert!(
            snap.telemetry.envelope > 0.05,
            "monitoring mode must still drive live spectral telemetry, got {}",
            snap.telemetry.envelope
        );
        drop(snap);

        shared.recording_epoch.store(3, Ordering::Release);
        process_interleaved(&wave, 1, &shared);
        shared.frame_ring.drain_into(&mut drained);
        assert_eq!(drained.len(), 2048);
    }
}
