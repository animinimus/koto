use std::path::Path;
use std::sync::OnceLock;

use anyhow::Result;
use ndarray::{Array1, Array2, Array3};
use ort::environment::Environment;
use ort::session::Session;
use ort::value::TensorRef;

use crate::resampler::TARGET_SAMPLE_RATE;
use crate::ring_buffer::PreRollRingBuffer;

static SHARED_ORT_ENV: OnceLock<std::result::Result<Environment, String>> = OnceLock::new();

/// Returns the single process-wide ONNX Runtime [`Environment`], initializing it once.
pub fn shared_ort_environment() -> Result<Environment> {
    let res = SHARED_ORT_ENV.get_or_init(|| {
        ort::init()
            .with_name("koto")
            .build()
            .map_err(|e| format!("{e}"))
    });
    match res {
        Ok(env) => Ok(env.clone()),
        Err(msg) => anyhow::bail!("Failed to initialize ONNX Runtime: {msg}"),
    }
}

/// Silero VAD v5 frame size at 16 kHz (32 ms).
pub const VAD_FRAME_SAMPLES: usize = 512;
const SILERO_CONTEXT_SAMPLES: usize = 64;
const DEFAULT_PRE_ROLL_MS: u32 = 350;
/// Maximum trailing silence frames (~160 ms) kept after speech ends so CMVN isn't skewed by dead air.
const MAX_TRAILING_SILENCE_FRAMES: usize = 5;

/// Events emitted by [`VadSegmenter`] as 16 kHz mono audio flows through it.
#[derive(Debug, Clone, PartialEq)]
pub enum VadEvent {
    /// Speech started; includes the buffered 350 ms pre-roll audio followed by the trigger frame.
    SpeechStart { audio: Vec<f32> },
    /// Continuation audio while speech remains active.
    SpeechAudio(Vec<f32>),
    /// Speech ended after the silence hangover period elapsed.
    SpeechEnd,
}

#[derive(Debug, Clone, Copy)]
pub struct VadConfig {
    /// Probability threshold (`0.0..1.0`) above which a 32 ms frame counts as speech.
    pub speech_threshold: f32,
    /// Consecutive speech frames required to trigger `SpeechStart` (prevents transient clicks).
    pub min_speech_frames: usize,
    /// Consecutive non-speech frames before emitting `SpeechEnd` (~28 * 32 ms = ~896 ms).
    pub hangover_silence_frames: usize,
    /// Fallback RMS energy threshold when Silero VAD ONNX has not been loaded yet.
    pub fallback_rms_threshold: f32,
}

impl Default for VadConfig {
    fn default() -> Self {
        Self {
            speech_threshold: 0.45,
            min_speech_frames: 2,
            hangover_silence_frames: 28,
            fallback_rms_threshold: 0.012,
        }
    }
}

/// ONNX wrapper for Silero VAD v5 (`silero_vad.onnx`), supporting both the stock multi-rate
/// graph (`input`, `sr`, `state`) and 16 kHz-only exports (`input: [1, 576]`, `state: [2, 1, 128]`).
pub struct SileroVad {
    session: Session,
    has_sr_input: bool,
    expects_context_in_input: bool,
    state: Array3<f32>,
    context: [f32; SILERO_CONTEXT_SAMPLES],
}

impl SileroVad {
    pub fn load(model_path: &Path) -> Result<Self> {
        let env = shared_ort_environment()?;
        Self::load_with_env(model_path, &env)
    }

    pub fn load_with_env(model_path: &Path, env: &Environment) -> Result<Self> {
        let session = Session::builder(env)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_intra_threads(1)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_inter_threads(1)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .commit_from_file(model_path)
            .map_err(|e| {
                anyhow::anyhow!("failed to load Silero VAD at {}: {e}", model_path.display())
            })?;

        let mut has_sr_input = false;
        let mut expects_context_in_input = false;
        for input in session.inputs() {
            if input.name() == "sr" {
                has_sr_input = true;
            }
            if input.name() == "input"
                && let Some(shape) = input.dtype().tensor_shape()
                && shape.last().copied()
                    == Some((VAD_FRAME_SAMPLES + SILERO_CONTEXT_SAMPLES) as i64)
            {
                expects_context_in_input = true;
            }
        }

        Ok(Self {
            session,
            has_sr_input,
            expects_context_in_input,
            state: Array3::zeros((2, 1, 128)),
            context: [0.0; SILERO_CONTEXT_SAMPLES],
        })
    }

    pub fn reset(&mut self) {
        self.state.fill(0.0);
        self.context.fill(0.0);
    }

    /// Evaluates one 512-sample (32 ms) 16 kHz mono frame and returns speech probability `0.0..1.0`.
    pub fn speech_probability(&mut self, frame: &[f32]) -> Result<f32> {
        anyhow::ensure!(
            frame.len() == VAD_FRAME_SAMPLES,
            "Silero VAD expects {VAD_FRAME_SAMPLES} samples, got {}",
            frame.len()
        );

        let prob = if self.expects_context_in_input || !self.has_sr_input {
            let mut combined = Vec::with_capacity(SILERO_CONTEXT_SAMPLES + VAD_FRAME_SAMPLES);
            combined.extend_from_slice(&self.context);
            combined.extend_from_slice(frame);
            let input =
                Array2::from_shape_vec((1, SILERO_CONTEXT_SAMPLES + VAD_FRAME_SAMPLES), combined)?;

            if self.has_sr_input {
                let sr = Array1::from_vec(vec![TARGET_SAMPLE_RATE as i64]);
                let outputs = self.session.run(ort::inputs![
                    "input" => TensorRef::from_array_view(&input)?,
                    "sr" => TensorRef::from_array_view(&sr)?,
                    "state" => TensorRef::from_array_view(&self.state)?,
                ])?;
                extract_vad_outputs(outputs, &mut self.state)?
            } else {
                let outputs = self.session.run(ort::inputs![
                    "input" => TensorRef::from_array_view(&input)?,
                    "state" => TensorRef::from_array_view(&self.state)?,
                ])?;
                extract_vad_outputs(outputs, &mut self.state)?
            }
        } else {
            let mut combined = Vec::with_capacity(SILERO_CONTEXT_SAMPLES + VAD_FRAME_SAMPLES);
            combined.extend_from_slice(&self.context);
            combined.extend_from_slice(frame);
            let input =
                Array2::from_shape_vec((1, SILERO_CONTEXT_SAMPLES + VAD_FRAME_SAMPLES), combined)?;
            let sr = Array1::from_vec(vec![TARGET_SAMPLE_RATE as i64]);
            let outputs = self.session.run(ort::inputs![
                "input" => TensorRef::from_array_view(&input)?,
                "sr" => TensorRef::from_array_view(&sr)?,
                "state" => TensorRef::from_array_view(&self.state)?,
            ])?;
            extract_vad_outputs(outputs, &mut self.state)?
        };

        self.context
            .copy_from_slice(&frame[VAD_FRAME_SAMPLES - SILERO_CONTEXT_SAMPLES..]);
        Ok(prob)
    }
}

fn extract_vad_outputs(
    outputs: ort::session::SessionOutputs<'_>,
    state: &mut Array3<f32>,
) -> Result<f32> {
    let (_, prob_data) = outputs[0].try_extract_tensor::<f32>()?;
    let prob = prob_data.first().copied().unwrap_or(0.0).clamp(0.0, 1.0);

    if outputs.len() > 1 {
        let (state_shape, state_data) = outputs[1].try_extract_tensor::<f32>()?;
        if state_shape.len() == 3 && state_data.len() == 2 * 128 {
            *state = Array3::from_shape_vec(
                (
                    state_shape[0] as usize,
                    state_shape[1] as usize,
                    state_shape[2] as usize,
                ),
                state_data.to_vec(),
            )?;
        }
    }
    Ok(prob)
}

/// Stateful VAD segmenter combining a 350 ms pre-roll ring buffer with 32 ms Silero VAD frames.
pub struct VadSegmenter {
    config: VadConfig,
    vad: Option<SileroVad>,
    pre_roll: PreRollRingBuffer,
    pending_frame: Vec<f32>,
    hangover_tail: Vec<f32>,
    in_speech: bool,
    speech_streak: usize,
    silence_streak: usize,
    last_prob: f32,
}

impl VadSegmenter {
    pub fn new(config: VadConfig, vad: Option<SileroVad>) -> Self {
        Self {
            config,
            vad,
            pre_roll: PreRollRingBuffer::for_duration_ms(TARGET_SAMPLE_RATE, DEFAULT_PRE_ROLL_MS),
            pending_frame: Vec::with_capacity(VAD_FRAME_SAMPLES * 2),
            hangover_tail: Vec::with_capacity(VAD_FRAME_SAMPLES * 8),
            in_speech: false,
            speech_streak: 0,
            silence_streak: 0,
            last_prob: 0.0,
        }
    }

    pub fn set_silero(&mut self, vad: Option<SileroVad>) {
        self.vad = vad;
    }

    pub fn has_silero(&self) -> bool {
        self.vad.is_some()
    }

    pub fn is_speaking(&self) -> bool {
        self.in_speech
    }

    pub fn last_probability(&self) -> f32 {
        self.last_prob
    }

    pub fn reset(&mut self) {
        self.pre_roll.clear();
        self.pending_frame.clear();
        self.hangover_tail.clear();
        self.in_speech = false;
        self.speech_streak = 0;
        self.silence_streak = 0;
        self.last_prob = 0.0;
        if let Some(vad) = &mut self.vad {
            vad.reset();
        }
    }

    fn emit_capped_hangover_tail(&mut self, events: &mut Vec<VadEvent>) {
        if self.hangover_tail.is_empty() {
            return;
        }
        let max_tail_samples = MAX_TRAILING_SILENCE_FRAMES * VAD_FRAME_SAMPLES;
        let keep = self.hangover_tail.len().min(max_tail_samples);
        events.push(VadEvent::SpeechAudio(self.hangover_tail[..keep].to_vec()));
        self.hangover_tail.clear();
    }

    /// Forces an open speech segment to close (e.g. when the user pauses the microphone).
    pub fn flush_end(&mut self, events: &mut Vec<VadEvent>) {
        if self.in_speech {
            self.emit_capped_hangover_tail(events);
            self.in_speech = false;
            self.speech_streak = 0;
            self.silence_streak = 0;
            events.push(VadEvent::SpeechEnd);
        }
        self.pre_roll.clear();
        self.pending_frame.clear();
        self.hangover_tail.clear();
    }

    /// Feeds 16 kHz mono audio and appends any speech transition events to `events`.
    pub fn push_samples(&mut self, samples_16k: &[f32], events: &mut Vec<VadEvent>) {
        if samples_16k.is_empty() {
            return;
        }
        self.pending_frame.extend_from_slice(samples_16k);

        let mut offset = 0usize;
        let mut frame = [0.0_f32; VAD_FRAME_SAMPLES];
        while self.pending_frame.len() - offset >= VAD_FRAME_SAMPLES {
            frame.copy_from_slice(&self.pending_frame[offset..offset + VAD_FRAME_SAMPLES]);
            let prob = self.eval_frame(&frame);
            self.last_prob = prob;
            let is_speech_frame = prob >= self.config.speech_threshold;

            if !self.in_speech {
                self.pre_roll.push_slice(&frame);
                if is_speech_frame {
                    self.speech_streak += 1;
                    if self.speech_streak >= self.config.min_speech_frames {
                        self.in_speech = true;
                        self.silence_streak = 0;
                        let mut audio = Vec::new();
                        self.pre_roll.drain_into(&mut audio);
                        events.push(VadEvent::SpeechStart { audio });
                    }
                } else {
                    self.speech_streak = 0;
                }
            } else {
                if is_speech_frame {
                    if !self.hangover_tail.is_empty() {
                        events.push(VadEvent::SpeechAudio(std::mem::take(
                            &mut self.hangover_tail,
                        )));
                    }
                    events.push(VadEvent::SpeechAudio(frame.to_vec()));
                    self.silence_streak = 0;
                } else {
                    self.hangover_tail.extend_from_slice(&frame);
                    self.silence_streak += 1;
                    if self.silence_streak >= self.config.hangover_silence_frames {
                        self.emit_capped_hangover_tail(events);
                        self.in_speech = false;
                        self.speech_streak = 0;
                        self.silence_streak = 0;
                        events.push(VadEvent::SpeechEnd);
                    }
                }
            }
            offset += VAD_FRAME_SAMPLES;
        }

        if offset > 0 {
            self.pending_frame.drain(0..offset);
        }
    }

    fn eval_frame(&mut self, frame: &[f32]) -> f32 {
        if let Some(vad) = &mut self.vad
            && let Ok(prob) = vad.speech_probability(frame)
        {
            return prob;
        }
        let sum_sq: f32 = frame.iter().map(|&s| s * s).sum();
        let rms = (sum_sq / frame.len().max(1) as f32).sqrt();
        if rms >= self.config.fallback_rms_threshold {
            0.85
        } else {
            0.05
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segmenter_emits_pre_roll_start_and_hangover_end() {
        let cfg = VadConfig {
            min_speech_frames: 2,
            hangover_silence_frames: 3,
            fallback_rms_threshold: 0.05,
            ..Default::default()
        };
        let mut seg = VadSegmenter::new(cfg, None);
        let mut events = Vec::new();

        // 2 frames silence, 2 frames loud speech, 3 frames silence
        let quiet = vec![0.0_f32; VAD_FRAME_SAMPLES * 2];
        let loud = vec![0.25_f32; VAD_FRAME_SAMPLES * 2];
        let tail_quiet = vec![0.0_f32; VAD_FRAME_SAMPLES * 3];

        seg.push_samples(&quiet, &mut events);
        assert!(events.is_empty());

        seg.push_samples(&loud, &mut events);
        assert_eq!(events.len(), 1);
        match &events[0] {
            VadEvent::SpeechStart { audio } => {
                // Includes both quiet pre-roll frames + both loud frames = 4 frames
                assert_eq!(audio.len(), VAD_FRAME_SAMPLES * 4);
            }
            other => panic!("expected SpeechStart, got {other:?}"),
        }

        events.clear();
        seg.push_samples(&tail_quiet, &mut events);
        assert!(matches!(events.last(), Some(VadEvent::SpeechEnd)));
        assert!(!seg.is_speaking());
    }

    #[test]
    fn shared_ort_environment_is_reusable() {
        let env_a = shared_ort_environment().expect("first init");
        let env_b = shared_ort_environment().expect("second reuse");
        let _ = (env_a, env_b);
    }

    #[test]
    fn segmenter_caps_trailing_hangover_silence_and_preserves_mid_pause() {
        let cfg = VadConfig {
            min_speech_frames: 2,
            hangover_silence_frames: 10,
            fallback_rms_threshold: 0.05,
            ..Default::default()
        };
        let mut seg = VadSegmenter::new(cfg, None);
        let mut events = Vec::new();

        // Start speech, pause briefly (4 frames < 10), then resume speech -> all 4 pause frames preserved.
        seg.push_samples(&vec![0.25_f32; VAD_FRAME_SAMPLES * 2], &mut events);
        events.clear();
        seg.push_samples(&vec![0.0_f32; VAD_FRAME_SAMPLES * 4], &mut events);
        assert!(
            events.is_empty(),
            "hangover frames should buffer until resume or end"
        );
        seg.push_samples(&vec![0.25_f32; VAD_FRAME_SAMPLES], &mut events);
        let audio_samples: usize = events
            .iter()
            .filter_map(|e| match e {
                VadEvent::SpeechAudio(s) => Some(s.len()),
                _ => None,
            })
            .sum();
        assert_eq!(audio_samples, VAD_FRAME_SAMPLES * 5);

        // Long silence (10 frames) triggers SpeechEnd but caps emitted tail at MAX_TRAILING_SILENCE_FRAMES (5).
        events.clear();
        seg.push_samples(&vec![0.0_f32; VAD_FRAME_SAMPLES * 10], &mut events);
        let tail_samples: usize = events
            .iter()
            .filter_map(|e| match e {
                VadEvent::SpeechAudio(s) => Some(s.len()),
                _ => None,
            })
            .sum();
        assert_eq!(
            tail_samples,
            VAD_FRAME_SAMPLES * MAX_TRAILING_SILENCE_FRAMES
        );
        assert!(matches!(events.last(), Some(VadEvent::SpeechEnd)));
    }
}
