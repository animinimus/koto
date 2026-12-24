use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// Fixed-capacity circular buffer holding the most recent `capacity` 16 kHz mono samples
/// so speech onset never clips the first syllable.
pub struct PreRollRingBuffer {
    buf: Vec<f32>,
    write_pos: usize,
    filled: usize,
}

impl PreRollRingBuffer {
    /// Creates a pre-roll buffer sized for `duration_ms` at `sample_rate` Hz (e.g. 350 ms @ 16 kHz = 5600 samples).
    pub fn for_duration_ms(sample_rate: u32, duration_ms: u32) -> Self {
        let cap = ((sample_rate as u64 * duration_ms as u64) / 1000).max(1) as usize;
        Self::with_capacity(cap)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            buf: vec![0.0; cap],
            write_pos: 0,
            filled: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.buf.len()
    }

    pub fn len(&self) -> usize {
        self.filled
    }

    pub fn is_empty(&self) -> bool {
        self.filled == 0
    }

    /// Pushes mono samples, overwriting the oldest samples when full.
    pub fn push_slice(&mut self, samples: &[f32]) {
        let cap = self.buf.len();
        if samples.is_empty() {
            return;
        }
        if samples.len() >= cap {
            let tail = &samples[samples.len() - cap..];
            self.buf.copy_from_slice(tail);
            self.write_pos = 0;
            self.filled = cap;
            return;
        }

        let first = (cap - self.write_pos).min(samples.len());
        self.buf[self.write_pos..self.write_pos + first].copy_from_slice(&samples[..first]);
        let rem = samples.len() - first;
        if rem > 0 {
            self.buf[..rem].copy_from_slice(&samples[first..]);
        }
        self.write_pos = (self.write_pos + samples.len()) % cap;
        self.filled = (self.filled + samples.len()).min(cap);
    }

    /// Copies the buffered samples in chronological order into `out` and clears the buffer.
    pub fn drain_into(&mut self, out: &mut Vec<f32>) {
        out.clear();
        if self.filled == 0 {
            return;
        }
        let cap = self.buf.len();
        let start = if self.filled < cap { 0 } else { self.write_pos };
        let first = (cap - start).min(self.filled);
        out.extend_from_slice(&self.buf[start..start + first]);
        let rem = self.filled - first;
        if rem > 0 {
            out.extend_from_slice(&self.buf[..rem]);
        }
        self.clear();
    }

    pub fn clear(&mut self) {
        self.write_pos = 0;
        self.filled = 0;
    }
}

struct AudioRingInner {
    buf: Vec<f32>,
    read_pos: usize,
    write_pos: usize,
    len: usize,
    sample_rate: u32,
}

/// Thread-safe, pre-allocated ring buffer bridging the real-time `cpal` audio callback
/// (non-blocking, zero heap allocations) to the ASR consumer thread.
pub struct AudioFrameRing {
    inner: Mutex<AudioRingInner>,
}

impl AudioFrameRing {
    pub fn new(capacity_samples: usize, initial_sample_rate: u32) -> Self {
        let cap = capacity_samples.max(4096);
        Self {
            inner: Mutex::new(AudioRingInner {
                buf: vec![0.0; cap],
                read_pos: 0,
                write_pos: 0,
                len: 0,
                sample_rate: initial_sample_rate,
            }),
        }
    }

    /// Updates the stream sample rate and clears buffered audio only if the rate changed.
    pub fn reset_with_sample_rate(&self, sample_rate: u32) {
        if let Ok(mut guard) = self.inner.lock()
            && guard.sample_rate != sample_rate
        {
            guard.read_pos = 0;
            guard.write_pos = 0;
            guard.len = 0;
            guard.sample_rate = sample_rate;
        }
    }

    /// Drops any unread buffered audio without altering the configured sample rate.
    pub fn clear(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.read_pos = 0;
            guard.write_pos = 0;
            guard.len = 0;
        }
    }

    /// Drops unread buffered audio only when `epoch` still matches `expected_epoch`.
    pub fn clear_if_epoch(&self, epoch: &AtomicU64, expected_epoch: u64) {
        if let Ok(mut guard) = self.inner.lock()
            && epoch.load(Ordering::Acquire) == expected_epoch
        {
            guard.read_pos = 0;
            guard.write_pos = 0;
            guard.len = 0;
        }
    }

    /// Non-blocking, allocation-free write for the `cpal` audio callback.
    /// Re-checks that `epoch` still matches `expected_epoch` under the ring lock so
    /// ambient or canceled callbacks cannot leak samples into a different recording epoch.
    pub fn try_push_for_epoch(&self, samples: &[f32], epoch: &AtomicU64, expected_epoch: u64) {
        if samples.is_empty() {
            return;
        }
        let Ok(mut g) = self.inner.try_lock() else {
            return;
        };
        if epoch.load(Ordering::Acquire) != expected_epoch {
            return;
        }
        Self::push_locked(&mut g, samples);
    }

    /// Non-blocking, allocation-free write for the `cpal` audio callback.
    /// Drops oldest samples if the consumer falls behind.
    pub fn try_push_from_callback(&self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let Ok(mut g) = self.inner.try_lock() else {
            return;
        };
        Self::push_locked(&mut g, samples);
    }

    fn push_locked(g: &mut AudioRingInner, samples: &[f32]) {
        let cap = g.buf.len();
        if samples.len() >= cap {
            let tail = &samples[samples.len() - cap..];
            g.buf.copy_from_slice(tail);
            g.read_pos = 0;
            g.write_pos = 0;
            g.len = cap;
            return;
        }

        let overflow = (g.len + samples.len()).saturating_sub(cap);
        if overflow > 0 {
            g.read_pos = (g.read_pos + overflow) % cap;
            g.len -= overflow;
        }

        let wp = g.write_pos;
        let first = (cap - wp).min(samples.len());
        g.buf[wp..wp + first].copy_from_slice(&samples[..first]);
        let rem = samples.len() - first;
        if rem > 0 {
            g.buf[..rem].copy_from_slice(&samples[first..]);
        }
        g.write_pos = (wp + samples.len()) % cap;
        g.len += samples.len();
    }

    /// Drains all available mono samples into `out` and returns their sample rate.
    pub fn drain_into(&self, out: &mut Vec<f32>) -> u32 {
        out.clear();
        let Ok(mut g) = self.inner.lock() else {
            return 16_000;
        };
        let sr = g.sample_rate;
        if g.len == 0 {
            return sr;
        }
        let cap = g.buf.len();
        let rp = g.read_pos;
        let first = (cap - rp).min(g.len);
        out.extend_from_slice(&g.buf[rp..rp + first]);
        let rem = g.len - first;
        if rem > 0 {
            out.extend_from_slice(&g.buf[..rem]);
        }
        g.read_pos = g.write_pos;
        g.len = 0;
        sr
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_roll_keeps_latest_samples_in_order() {
        let mut ring = PreRollRingBuffer::with_capacity(5);
        ring.push_slice(&[1.0, 2.0, 3.0]);
        ring.push_slice(&[4.0, 5.0, 6.0, 7.0]);
        assert_eq!(ring.len(), 5);

        let mut out = Vec::new();
        ring.drain_into(&mut out);
        assert_eq!(out, vec![3.0, 4.0, 5.0, 6.0, 7.0]);
        assert!(ring.is_empty());
    }

    #[test]
    fn frame_ring_bridges_and_overwrites_safely() {
        let ring = AudioFrameRing::new(4096, 48_000);
        let input: Vec<f32> = (0..5000).map(|i| i as f32).collect();
        ring.try_push_from_callback(&input);

        let mut out = Vec::new();
        let sr = ring.drain_into(&mut out);
        assert_eq!(sr, 48_000);
        assert_eq!(out.len(), 4096);
        assert_eq!(out[0], 904.0);
        assert_eq!(out[4095], 4999.0);
    }

    #[test]
    fn reset_with_same_sample_rate_preserves_unread_tail() {
        let ring = AudioFrameRing::new(4096, 48_000);
        ring.try_push_from_callback(&[1.0, 2.0, 3.0]);
        ring.reset_with_sample_rate(48_000);

        let mut out = Vec::new();
        assert_eq!(ring.drain_into(&mut out), 48_000);
        assert_eq!(out, vec![1.0, 2.0, 3.0]);

        ring.try_push_from_callback(&[4.0, 5.0]);
        ring.reset_with_sample_rate(16_000);
        assert_eq!(ring.drain_into(&mut out), 16_000);
        assert!(out.is_empty());
    }

    #[test]
    fn try_push_for_epoch_rejects_mismatched_epoch() {
        let ring = AudioFrameRing::new(4096, 48_000);
        let epoch = AtomicU64::new(3);
        ring.try_push_for_epoch(&[1.0, 2.0], &epoch, 1);

        let mut out = Vec::new();
        ring.drain_into(&mut out);
        assert!(out.is_empty());

        ring.try_push_for_epoch(&[3.0, 4.0], &epoch, 3);
        ring.drain_into(&mut out);
        assert_eq!(out, vec![3.0, 4.0]);
    }

    #[test]
    fn clear_if_epoch_preserves_newer_epoch_audio() {
        let ring = AudioFrameRing::new(4096, 48_000);
        let epoch = AtomicU64::new(3);
        ring.try_push_for_epoch(&[1.0, 2.0], &epoch, 3);

        // Stale cancel epoch must not drop samples from a newer active recording.
        ring.clear_if_epoch(&epoch, 2);
        let mut out = Vec::new();
        ring.drain_into(&mut out);
        assert_eq!(out, vec![1.0, 2.0]);

        ring.try_push_for_epoch(&[5.0, 6.0], &epoch, 3);
        epoch.store(4, Ordering::Release);
        ring.clear_if_epoch(&epoch, 4);
        ring.drain_into(&mut out);
        assert!(out.is_empty());
    }
}
