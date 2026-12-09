mod physics;
pub mod shader;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::time::Instant;

pub use koto_audio::AudioTelemetry;

/// Canonical 8×8 Ordered Bayer threshold matrix (`0..63`).
pub const BAYER_8X8: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

pub(super) const CHLADNI_MODES: [(f32, f32, f32); 5] = [
    (2.0, 3.0, -1.0),
    (3.0, 5.0, 1.0),
    (2.0, 5.0, -1.0),
    (4.0, 7.0, 1.0),
    (5.0, 8.0, -1.0),
];

/// Maximum simultaneous ripples packed into element shader uniform slots.
pub const MAX_SHADER_RIPPLES: usize = 3;

/// Maximum pointer wake trail nodes packed into element shader uniform slots.
pub const MAX_WAKE_NODES: usize = 5;

/// Total `vec4<f32>` uniform slots pushed to the dither field shader.
pub const SHADER_UNIFORM_SLOTS: usize = 16;

/// Interactive visual tuning parameters exposed in Settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DitherConfig {
    pub sensitivity: f32,
    pub ripple_strength: f32,
    pub chladni_strength: f32,
    pub cell_pitch: f32,
}

impl Default for DitherConfig {
    fn default() -> Self {
        Self {
            sensitivity: 1.25,
            ripple_strength: 1.0,
            chladni_strength: 1.0,
            cell_pitch: 4.0,
        }
    }
}

/// Shared synchronization state across Koto's surfaces.
#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct SharedVisualState {
    pub config: DitherConfig,
    pub is_listening: bool,
    pub mic_unavailable: bool,
    pub overlay_open: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Ripple {
    pub(super) origin_x: f32,
    pub(super) origin_y: f32,
    pub(super) radius: f32,
    pub(super) age: f32,
    pub(super) strength: f32,
    pub(super) freq: f32,
    pub(super) dir: f32,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct WakeNode {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) age: f32,
    pub(super) strength: f32,
    /// True when this node connects to the next older node in the wake trail.
    pub(super) connected: bool,
}

/// Real-time acoustic physics state driving 3D water ripples and Chladni standing-wave patterns.
#[derive(Debug)]
pub struct AcousticFieldState {
    pub(super) time: f32,
    pub(super) last_tick: Instant,
    pub(super) energy: f32,
    pub(super) aggression: f32,
    pub(super) centroid: f32,
    pub(super) n_cur: f32,
    pub(super) m_cur: f32,
    pub(super) s_cur: f32,
    pub(super) n2_cur: f32,
    pub(super) m2_cur: f32,
    pub(super) s2_cur: f32,
    pub(super) mode_blend: f32,
    pub(super) last_onset_count: u64,
    pub(super) ripples: Vec<Ripple>,
    pub(super) wake: VecDeque<WakeNode>,
    pub(super) pending_wake_break: bool,
    pub(super) held_wake_anchor: Option<(f32, f32)>,
    pub(super) pointer_plate: Option<(f32, f32)>,
    pub(super) pointer_energy: f32,
    pub(super) parting: f32,
    pub(super) parting_vel: f32,
    pub(super) last_canvas_size: Option<(f32, f32)>,
}

impl AcousticFieldState {
    /// Returns smoothed acoustic telemetry `(energy, aggression, centroid, time)` for mini-waves.
    pub fn mini_wave_params(&self) -> (f32, f32, f32, f32) {
        (self.energy, self.aggression, self.centroid, self.time)
    }
}

impl Default for AcousticFieldState {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
pub(super) fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
