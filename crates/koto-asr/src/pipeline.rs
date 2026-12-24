use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use koto_audio::{
    AudioEngine, MicStatus, MonoResampler16k, SileroVad, TARGET_SAMPLE_RATE, VadConfig, VadEvent,
    VadSegmenter,
};

use crate::engine::{LoadedEngine, load_engine};
use crate::models::{
    ModelId, is_model_installed, is_silero_vad_installed, model_dir_for, silero_vad_path,
};
use crate::worker::{EngineLoadState, SharedAsr, UtteranceRecord, WorkerCommand};

const MAX_COMMITTED_HISTORY: usize = 64;
const SOFT_SPLIT_UTTERANCE_SAMPLES: usize = TARGET_SAMPLE_RATE as usize * 24;
const MAX_UTTERANCE_SAMPLES: usize = TARGET_SAMPLE_RATE as usize * 30;
const MIN_INFERENCE_SAMPLES: usize = TARGET_SAMPLE_RATE as usize / 6;
const MIN_INFERENCE_PEAK: f32 = 0.003;
const NON_STREAMING_PREVIEW_MIN_SAMPLES: usize = 16_000;
const NON_STREAMING_PREVIEW_INTERVAL: Duration = Duration::from_millis(700);

struct UtteranceBuffer {
    pcm: Vec<f32>,
    started: Instant,
    last_non_stream_preview: Instant,
    next_utterance_id: u64,
    active_session_id: u64,
    stream_fed_from_start: bool,
}

impl UtteranceBuffer {
    fn new() -> Self {
        Self {
            pcm: Vec::with_capacity(16_000 * 10),
            started: Instant::now(),
            last_non_stream_preview: Instant::now(),
            next_utterance_id: 1,
            active_session_id: 0,
            stream_fed_from_start: false,
        }
    }

    fn reset_for_new_segment(&mut self, stream_fed_from_start: bool) {
        self.pcm.clear();
        self.started = Instant::now();
        self.last_non_stream_preview = Instant::now();
        self.stream_fed_from_start = stream_fed_from_start;
    }
}

fn reload_engine_for_settings(shared: &SharedAsr, engine: &mut Option<LoadedEngine>) {
    *engine = None;
    let settings = shared.settings();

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
            t.interim_session_id = 0;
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

fn finalize_utterance_text(
    engine: Option<&mut LoadedEngine>,
    pcm: &[f32],
    stream_fed_from_start: bool,
) -> String {
    let Some(loaded) = engine else {
        return String::new();
    };
    if loaded.engine.is_streaming() && stream_fed_from_start {
        if let Ok(text) = loaded.engine.finish_streaming_utterance() {
            return text;
        }
        loaded.engine.reset();
    }
    let peak = pcm.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
    if pcm.len() < MIN_INFERENCE_SAMPLES || peak < MIN_INFERENCE_PEAK {
        loaded.engine.reset();
        return String::new();
    }
    let text = loaded.engine.transcribe_utterance(pcm).unwrap_or_default();
    loaded.engine.reset();
    text
}

fn chunk_is_low_energy(chunk: &[f32]) -> bool {
    if chunk.is_empty() {
        return true;
    }
    let sum_sq: f32 = chunk.iter().map(|&s| s * s).sum();
    (sum_sq / chunk.len() as f32).sqrt() < 0.012
}

fn commit_utterance(
    shared: &SharedAsr,
    engine: &mut Option<LoadedEngine>,
    utterance: &mut UtteranceBuffer,
    vad_prob: f32,
    still_speaking: bool,
) {
    let duration_ms = ((utterance.pcm.len() as u64) * 1000) / (TARGET_SAMPLE_RATE as u64);
    let final_text = finalize_utterance_text(
        engine.as_mut(),
        &utterance.pcm,
        utterance.stream_fed_from_start,
    );
    let model_label = engine
        .as_ref()
        .map(|e| e.model_label.clone())
        .unwrap_or_default();
    let elapsed_ms = utterance.started.elapsed().as_millis() as u64;

    shared.update_transcript(|t| {
        t.is_speaking = still_speaking;
        t.interim_text.clear();
        t.interim_session_id = 0;
        t.vad_probability = vad_prob;
        if !final_text.is_empty() {
            t.committed.push(UtteranceRecord {
                id: utterance.next_utterance_id,
                session_id: utterance.active_session_id,
                text: final_text,
                model_label,
                duration_ms: duration_ms.max(elapsed_ms),
                created_epoch_ms: now_epoch_ms(),
            });
            utterance.next_utterance_id += 1;
            if t.committed.len() > MAX_COMMITTED_HISTORY {
                let excess = t.committed.len() - MAX_COMMITTED_HISTORY;
                t.committed.drain(0..excess);
            }
        }
    });

    utterance.pcm.clear();
    utterance.stream_fed_from_start = false;
}

pub(crate) fn run_asr_worker(
    audio: AudioEngine,
    shared: Arc<SharedAsr>,
    cmd_rx: Receiver<WorkerCommand>,
) {
    let mut resampler = MonoResampler16k::new(48_000).expect("resampler init");
    let mut vad = VadSegmenter::new(VadConfig::default(), None);
    let mut engine: Option<LoadedEngine> = None;
    let mut pending_reload = false;
    let mut was_listening = false;

    let mut raw_scratch = Vec::with_capacity(4096);
    let mut pcm_16k = Vec::with_capacity(4096);
    let mut vad_events = Vec::with_capacity(8);
    let mut utterance = UtteranceBuffer::new();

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
                    if vad.is_speaking() {
                        pending_reload = true;
                    } else {
                        pending_reload = false;
                        reload_engine_for_settings(&shared, &mut engine);
                    }
                }
                WorkerCommand::BeginSession(seq) => {
                    utterance.active_session_id = seq;
                }
                WorkerCommand::FinishSession(seq) => {
                    let live_preview = shared.settings().live_preview;
                    let sample_rate = audio.drain_raw_samples(&mut raw_scratch);
                    if !raw_scratch.is_empty() {
                        if resampler.input_rate() != sample_rate {
                            let _ = resampler.set_input_rate(sample_rate);
                        }
                        pcm_16k.clear();
                        if resampler.push_into(&raw_scratch, &mut pcm_16k).is_ok()
                            && !pcm_16k.is_empty()
                        {
                            vad.push_samples(&pcm_16k, &mut vad_events);
                        }
                    }
                    if vad.is_speaking() {
                        vad.flush_end(&mut vad_events);
                    }
                    process_vad_events(
                        &shared,
                        &mut engine,
                        &mut vad,
                        &mut utterance,
                        &mut vad_events,
                        &mut pending_reload,
                        live_preview,
                    );
                    resampler.reset();
                    vad.reset();
                    utterance.reset_for_new_segment(false);
                    raw_scratch.clear();
                    pcm_16k.clear();
                    was_listening = false;
                    shared.update_transcript(|t| {
                        t.is_speaking = false;
                        t.flush_ack_seq = t.flush_ack_seq.max(seq);
                    });
                }
                WorkerCommand::ClearTranscript => {
                    resampler.reset();
                    utterance.reset_for_new_segment(false);
                    vad.reset();
                    raw_scratch.clear();
                    pcm_16k.clear();
                    was_listening = false;
                    if let Some(loaded) = engine.as_mut() {
                        loaded.engine.reset();
                    }
                    if pending_reload {
                        pending_reload = false;
                        reload_engine_for_settings(&shared, &mut engine);
                    }
                    shared.update_transcript(|t| {
                        t.interim_text.clear();
                        t.interim_session_id = 0;
                        t.is_speaking = false;
                    });
                }
            }
        }

        let mic_listening = matches!(audio.snapshot().status, MicStatus::Listening { .. });

        if !mic_listening {
            if vad.is_speaking() {
                vad.flush_end(&mut vad_events);
            }
        } else {
            was_listening = true;
            let sample_rate = audio.drain_raw_samples(&mut raw_scratch);
            if !raw_scratch.is_empty() {
                if resampler.input_rate() != sample_rate {
                    let _ = resampler.set_input_rate(sample_rate);
                }
                pcm_16k.clear();
                if resampler.push_into(&raw_scratch, &mut pcm_16k).is_ok() && !pcm_16k.is_empty() {
                    vad.push_samples(&pcm_16k, &mut vad_events);
                }
            }
        }

        let live_preview = shared.settings().live_preview;

        process_vad_events(
            &shared,
            &mut engine,
            &mut vad,
            &mut utterance,
            &mut vad_events,
            &mut pending_reload,
            live_preview,
        );

        if !mic_listening && was_listening {
            resampler.reset();
            vad.reset();
            utterance.reset_for_new_segment(false);
            raw_scratch.clear();
            pcm_16k.clear();
            was_listening = false;
        }

        thread::sleep(Duration::from_millis(24));
    }
}

fn process_vad_events(
    shared: &Arc<SharedAsr>,
    engine: &mut Option<LoadedEngine>,
    vad: &mut VadSegmenter,
    utterance: &mut UtteranceBuffer,
    vad_events: &mut Vec<VadEvent>,
    pending_reload: &mut bool,
    live_preview: bool,
) {
    for ev in vad_events.drain(..) {
        match ev {
            VadEvent::SpeechStart { audio: pre_roll } => {
                let can_stream =
                    live_preview && engine.as_ref().is_some_and(|e| e.engine.is_streaming());
                utterance.reset_for_new_segment(can_stream);
                utterance.pcm.extend_from_slice(&pre_roll);

                let mut interim = None;
                if let Some(loaded) = engine.as_mut() {
                    loaded.engine.reset();
                    if utterance.stream_fed_from_start {
                        match loaded.engine.feed_streaming_chunk(&pre_roll) {
                            Ok(text) => interim = text,
                            Err(_) => utterance.stream_fed_from_start = false,
                        }
                    }
                }

                shared.update_transcript(|t| {
                    t.is_speaking = true;
                    if let Some(text) = interim {
                        t.interim_text = text;
                        t.interim_session_id = utterance.active_session_id;
                    }
                    t.vad_probability = vad.last_probability();
                });
            }
            VadEvent::SpeechAudio(chunk) => {
                utterance.pcm.extend_from_slice(&chunk);
                if let Some(loaded) = engine.as_mut() {
                    if loaded.engine.is_streaming() {
                        if utterance.stream_fed_from_start {
                            if live_preview {
                                match loaded.engine.feed_streaming_chunk(&chunk) {
                                    Ok(Some(interim)) => {
                                        shared.update_transcript(|t| {
                                            t.interim_text = interim;
                                            t.interim_session_id = utterance.active_session_id;
                                            t.vad_probability = vad.last_probability();
                                        });
                                    }
                                    Ok(None) => {}
                                    Err(_) => utterance.stream_fed_from_start = false,
                                }
                            } else {
                                // Live Preview was turned off mid-utterance; fall back to full
                                // `utterance.pcm` at `SpeechEnd` so the final text stays complete.
                                utterance.stream_fed_from_start = false;
                            }
                        }
                    } else if live_preview
                        && utterance.pcm.len() >= NON_STREAMING_PREVIEW_MIN_SAMPLES
                        && utterance.last_non_stream_preview.elapsed()
                            >= NON_STREAMING_PREVIEW_INTERVAL
                    {
                        if let Ok(preview) = loaded.engine.transcribe_utterance(&utterance.pcm)
                            && !preview.is_empty()
                        {
                            shared.update_transcript(|t| {
                                t.interim_text = preview;
                                t.interim_session_id = utterance.active_session_id;
                                t.vad_probability = vad.last_probability();
                            });
                        }
                        utterance.last_non_stream_preview = Instant::now();
                    }
                }

                // Bound utterance memory and preview cost, preferring a low-energy pause boundary
                // after 24s before enforcing the 30s hard ceiling so words aren't cut mid-syllable.
                let soft_split = utterance.pcm.len() >= SOFT_SPLIT_UTTERANCE_SAMPLES
                    && chunk_is_low_energy(&chunk);
                if soft_split || utterance.pcm.len() >= MAX_UTTERANCE_SAMPLES {
                    commit_utterance(shared, engine, utterance, vad.last_probability(), true);
                    if *pending_reload {
                        *pending_reload = false;
                        reload_engine_for_settings(shared, engine);
                    }
                    let can_stream =
                        live_preview && engine.as_ref().is_some_and(|e| e.engine.is_streaming());
                    utterance.reset_for_new_segment(can_stream);
                }
            }
            VadEvent::SpeechEnd => {
                commit_utterance(shared, engine, utterance, vad.last_probability(), false);
                if *pending_reload {
                    *pending_reload = false;
                    reload_engine_for_settings(shared, engine);
                }
            }
        }
    }
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
