use anyhow::Result;
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Async, FixedAsync, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

pub const TARGET_SAMPLE_RATE: u32 = 16_000;
const CHUNK_FRAMES: usize = 512;

/// Converts arbitrary mono input sample rates (e.g. 44.1 kHz, 48 kHz, 96 kHz)
/// to 16 kHz mono `f32` using `rubato`'s anti-aliased windowed-sinc resampler.
pub struct MonoResampler16k {
    input_rate: u32,
    resampler: Option<Async<f32>>,
    pending_in: Vec<f32>,
    out_scratch: Vec<f32>,
}

impl MonoResampler16k {
    pub fn new(input_rate: u32) -> Result<Self> {
        let mut instance = Self {
            input_rate,
            resampler: None,
            pending_in: Vec::with_capacity(CHUNK_FRAMES * 4),
            out_scratch: Vec::new(),
        };
        instance.rebuild_resampler(input_rate)?;
        Ok(instance)
    }

    pub fn input_rate(&self) -> u32 {
        self.input_rate
    }

    /// Reconfigures the resampler if the active microphone's sample rate changed.
    pub fn set_input_rate(&mut self, input_rate: u32) -> Result<()> {
        if input_rate == self.input_rate {
            return Ok(());
        }
        self.pending_in.clear();
        self.rebuild_resampler(input_rate)
    }

    pub fn reset(&mut self) {
        self.pending_in.clear();
        if let Some(resampler) = &mut self.resampler {
            resampler.reset();
        }
    }

    /// Pushes mono samples at `self.input_rate` and appends resampled 16 kHz samples to `out`.
    pub fn push_into(&mut self, samples: &[f32], out: &mut Vec<f32>) -> Result<()> {
        if samples.is_empty() {
            return Ok(());
        }
        if self.resampler.is_none() {
            out.extend_from_slice(samples);
            return Ok(());
        }

        self.pending_in.extend_from_slice(samples);
        let Some(resampler) = &mut self.resampler else {
            return Ok(());
        };

        let mut consumed = 0usize;
        loop {
            let needed = resampler.input_frames_next();
            if self.pending_in.len() - consumed < needed {
                break;
            }
            let out_max = resampler.output_frames_max();
            if self.out_scratch.len() < out_max {
                self.out_scratch.resize(out_max, 0.0);
            }

            let in_slice = &self.pending_in[consumed..consumed + needed];
            let in_adapter = InterleavedSlice::new(in_slice, 1, needed)?;
            let mut out_adapter = InterleavedSlice::new_mut(&mut self.out_scratch, 1, out_max)?;

            let (in_used, out_written) =
                resampler.process_into_buffer(&in_adapter, &mut out_adapter, None)?;
            out.extend_from_slice(&self.out_scratch[..out_written]);
            consumed += in_used;
        }

        if consumed > 0 {
            self.pending_in.drain(0..consumed);
        }
        Ok(())
    }

    fn rebuild_resampler(&mut self, input_rate: u32) -> Result<()> {
        self.input_rate = input_rate;
        if input_rate == TARGET_SAMPLE_RATE || input_rate == 0 {
            self.resampler = None;
            self.out_scratch.clear();
            return Ok(());
        }

        let ratio = TARGET_SAMPLE_RATE as f64 / input_rate as f64;
        let params = SincInterpolationParameters {
            sinc_len: 128,
            f_cutoff: None,
            oversampling_factor: 128,
            interpolation: SincInterpolationType::Cubic,
            window: WindowFunction::BlackmanHarris2,
        };
        let resampler =
            Async::<f32>::new_sinc(ratio, 1.1, &params, CHUNK_FRAMES, 1, FixedAsync::Input)?;
        self.out_scratch.resize(resampler.output_frames_max(), 0.0);
        self.resampler = Some(resampler);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passthrough_at_16khz() {
        let mut resampler = MonoResampler16k::new(16_000).unwrap();
        let input = vec![0.25_f32; 320];
        let mut out = Vec::new();
        resampler.push_into(&input, &mut out).unwrap();
        assert_eq!(out, input);
    }

    #[test]
    fn downsamples_48khz_to_16khz_ratio() {
        let mut resampler = MonoResampler16k::new(48_000).unwrap();
        let input: Vec<f32> = (0..4800)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut out = Vec::new();
        resampler.push_into(&input, &mut out).unwrap();
        // Expect roughly 1600 samples for 100ms of 48kHz audio (minus resampler startup buffering)
        assert!(
            (1400..=1650).contains(&out.len()),
            "unexpected 16kHz output length: {}",
            out.len()
        );
    }
}
