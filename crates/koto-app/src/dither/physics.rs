use std::time::Instant;

use super::{
    AcousticFieldState, AudioTelemetry, CHLADNI_MODES, DitherConfig, MAX_SHADER_RIPPLES, Ripple,
    smoothstep,
};

impl AcousticFieldState {
    /// Initializes a calm acoustic plate at equilibrium.
    pub fn new() -> Self {
        Self {
            time: 0.0,
            last_tick: Instant::now(),
            energy: 0.0,
            aggression: 0.0,
            centroid: 0.25,
            n_cur: CHLADNI_MODES[0].0,
            m_cur: CHLADNI_MODES[0].1,
            s_cur: CHLADNI_MODES[0].2,
            n2_cur: CHLADNI_MODES[1].0,
            m2_cur: CHLADNI_MODES[1].1,
            s2_cur: CHLADNI_MODES[1].2,
            mode_blend: 0.0,
            last_onset_count: 0,
            ripples: Vec::with_capacity(MAX_SHADER_RIPPLES),
            pointer_plate: None,
            pointer_energy: 0.0,
            pointer_drop_cooldown: 0.0,
            parting: 0.0,
            parting_vel: 0.0,
            last_canvas_size: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn energy(&self) -> f32 {
        self.energy
    }

    /// Returns true while acoustic energy, active ripples, pointer drag, or parting transition require 60fps updates.
    pub fn is_animating(&self) -> bool {
        self.energy > 0.015
            || !self.ripples.is_empty()
            || self.pointer_energy > 0.015
            || self.parting.abs() > 0.003
            || self.parting_vel.abs() > 0.01
    }

    /// Fires a one-shot Z-emerge pulse: grains pull gently outward, rebound smoothly, and ripple out.
    pub fn trigger_emerge_pulse(&mut self) {
        self.last_tick = Instant::now();
        self.parting_vel = 11.5;
        let cent = self.centroid;
        self.spawn_ripple(0.0, 0.0, 0.50, cent);
    }

    /// Fires the Z-axis inverse puddle drop on window close: gentle inward plunge, rebound, and inward ripple.
    pub fn trigger_reclaim_pulse(&mut self) {
        self.last_tick = Instant::now();
        self.parting_vel = -10.5;
        let cent = self.centroid;
        self.spawn_inward_ripple(0.78, 0.48, cent);
    }

    /// Emits an immediate tactile center ripple (e.g. when toggling mic or preview mode).
    pub fn trigger_pulse(&mut self, strength: f32) {
        let cent = self.centroid;
        self.spawn_ripple(0.0, 0.0, strength.clamp(0.4, 1.2), cent);
    }

    /// Records the current canvas dimensions in logical points for accurate pointer-to-plate mapping.
    pub fn set_canvas_size(&mut self, width: f32, height: f32) {
        if width >= 32.0 && height >= 32.0 {
            self.last_canvas_size = Some((width, height));
        }
    }

    /// Updates interactive pointer displacement from canvas-local logical coordinates.
    pub fn set_pointer_local(&mut self, pos: Option<(f32, f32)>, emit_ripple: bool) {
        let Some((lx, ly)) = pos else {
            self.pointer_plate = None;
            return;
        };
        let (w, h) = self.last_canvas_size.unwrap_or((960.0, 596.0));
        let plate_rx = (w.min(h) * 0.63).clamp(240.0, 560.0);
        let plate_ry = plate_rx * 0.82;
        let cx = w * 0.5;
        let cy = h * 0.48;

        let ny_plate = (ly - cy) / plate_ry.max(1.0);
        let persp = (1.0 + ny_plate * 0.14).max(0.5);
        let plate_x = ((lx - cx) / plate_rx.max(1.0)) * persp;
        let plate_y = ny_plate * persp;

        if plate_x * plate_x + plate_y * plate_y <= 1.15 {
            self.pointer_plate = Some((plate_x, plate_y));
            self.pointer_energy = 1.0;
            if emit_ripple && self.pointer_drop_cooldown <= 0.0 {
                self.pointer_drop_cooldown = 0.085;
                self.spawn_ripple(plate_x, plate_y, 0.55, self.centroid);
            }
        }
    }

    /// Advances the ripple/Chladni simulation using live microphone telemetry.
    #[allow(dead_code)]
    pub fn update(&mut self, telemetry: AudioTelemetry, config: &DitherConfig) {
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_tick)
            .as_secs_f32()
            .clamp(0.001, 0.15);
        self.last_tick = now;
        self.step(dt, telemetry, config);
    }

    /// Deterministic fixed-step update used internally and by unit tests.
    pub fn step(&mut self, dt: f32, telemetry: AudioTelemetry, config: &DitherConfig) {
        self.time += dt;
        self.pointer_drop_cooldown = (self.pointer_drop_cooldown - dt).max(0.0);

        if self.pointer_plate.is_none() {
            self.pointer_energy = (self.pointer_energy - dt * 3.8).max(0.0);
        }

        let raw_e = telemetry.envelope.max(telemetry.rms * 0.9);
        let target_energy = (raw_e * config.sensitivity).clamp(0.0, 1.25);
        let target_centroid = telemetry.centroid_norm;
        let spawn_strength = if telemetry.onset_count != self.last_onset_count {
            self.last_onset_count = telemetry.onset_count;
            Some((telemetry.onset_strength.max(0.35) * config.sensitivity).clamp(0.3, 1.25))
        } else {
            None
        };

        let energy_rate = if target_energy > self.energy {
            (14.0 * dt).min(1.0)
        } else {
            (2.8 * dt).min(1.0)
        };
        self.energy += (target_energy - self.energy) * energy_rate;
        if target_energy < 1e-4 && self.energy < 1e-3 {
            self.energy = 0.0;
        }

        // Loudness / yelling escalation: calm during normal speech, surges above ~0.58 energy.
        let target_aggression = smoothstep(0.56, 0.98, target_energy);
        let aggr_rate = if target_aggression > self.aggression {
            (10.5 * dt).min(1.0)
        } else {
            (2.2 * dt).min(1.0)
        };
        self.aggression += (target_aggression - self.aggression) * aggr_rate;
        if target_aggression < 1e-4 && self.aggression < 1e-3 {
            self.aggression = 0.0;
        }

        if let Some(strength) = spawn_strength {
            self.spawn_ripple(0.0, 0.0, strength, target_centroid);
        }

        let cent_rate = (4.2 * dt).min(1.0);
        self.centroid += (target_centroid - self.centroid) * cent_rate;

        let idx_f = self.centroid.clamp(0.0, 1.0) * (CHLADNI_MODES.len() - 1) as f32;
        let i0 = (idx_f.floor() as usize).min(CHLADNI_MODES.len() - 2);
        let i1 = i0 + 1;
        let frac = (idx_f - i0 as f32).clamp(0.0, 1.0);

        let mode_rate = (3.8 * dt).min(1.0);
        self.n_cur += (CHLADNI_MODES[i0].0 - self.n_cur) * mode_rate;
        self.m_cur += (CHLADNI_MODES[i0].1 - self.m_cur) * mode_rate;
        self.s_cur += (CHLADNI_MODES[i0].2 - self.s_cur) * mode_rate;
        self.n2_cur += (CHLADNI_MODES[i1].0 - self.n2_cur) * mode_rate;
        self.m2_cur += (CHLADNI_MODES[i1].1 - self.m2_cur) * mode_rate;
        self.s2_cur += (CHLADNI_MODES[i1].2 - self.s2_cur) * mode_rate;
        self.mode_blend += (frac - self.mode_blend) * mode_rate;

        let speed = 0.44 + 0.22 * self.energy.min(1.0) + 0.34 * self.aggression;
        for ripple in &mut self.ripples {
            let dir_mult = if ripple.dir < 0.0 { -1.55 } else { 1.0 };
            ripple.radius += dt * speed * dir_mult;
            ripple.age += dt;
        }
        self.ripples.retain(|r| {
            r.age <= 2.3
                && if r.dir < 0.0 {
                    r.radius >= 0.0
                } else {
                    r.radius <= 1.42
                }
        });

        // Underdamped harmonic impulse around rest (0.0): single elastic snap/bounce on both emerge and reclaim.
        if self.parting.abs() > 1e-4 || self.parting_vel.abs() > 1e-4 {
            let sub_steps = ((dt / 0.008).ceil() as usize).clamp(1, 8);
            let sub_dt = dt / sub_steps as f32;
            let stiffness = 140.0_f32;
            let damping = 11.5_f32;
            for _ in 0..sub_steps {
                let accel = -self.parting * stiffness - self.parting_vel * damping;
                self.parting_vel += accel * sub_dt;
                self.parting += self.parting_vel * sub_dt;
            }
            if self.parting.abs() < 0.002 && self.parting_vel.abs() < 0.004 {
                self.parting = 0.0;
                self.parting_vel = 0.0;
            }
        }
    }

    fn spawn_ripple(&mut self, origin_x: f32, origin_y: f32, strength: f32, centroid: f32) {
        if self.ripples.len() >= MAX_SHADER_RIPPLES {
            self.ripples.remove(0);
        }
        self.ripples.push(Ripple {
            origin_x,
            origin_y,
            radius: 0.02,
            age: 0.0,
            strength,
            freq: 17.0 + centroid * 11.0,
            dir: 1.0,
        });
    }

    fn spawn_inward_ripple(&mut self, start_radius: f32, strength: f32, centroid: f32) {
        if self.ripples.len() >= MAX_SHADER_RIPPLES {
            self.ripples.remove(0);
        }
        self.ripples.push(Ripple {
            origin_x: 0.0,
            origin_y: 0.0,
            radius: start_radius,
            age: 0.0,
            strength,
            freq: 17.0 + centroid * 11.0,
            dir: -1.0,
        });
    }

    /// Packs current simulation + config values into 15 `vec4<f32>` uniform slots for the GPU shader.
    pub fn pack_uniforms(&self, config: &DitherConfig, dark: bool) -> [[f32; 4]; 15] {
        let ptr = self.pointer_plate.unwrap_or((0.0, 0.0));
        let mut slots = [[0.0_f32; 4]; 15];
        slots[0] = [self.time, self.energy, self.aggression, self.centroid];
        slots[1] = [self.n_cur, self.m_cur, self.s_cur, self.mode_blend];
        slots[2] = [self.n2_cur, self.m2_cur, self.s2_cur, self.pointer_energy];
        slots[3] = [
            ptr.0,
            ptr.1,
            self.parting,
            config.cell_pitch.clamp(3.0, 6.0),
        ];
        slots[4] = [
            config.ripple_strength,
            config.chladni_strength,
            if dark { 1.0 } else { 0.0 },
            self.ripples.len().min(MAX_SHADER_RIPPLES) as f32,
        ];
        for (i, rip) in self.ripples.iter().take(MAX_SHADER_RIPPLES).enumerate() {
            slots[5 + i * 2] = [rip.origin_x, rip.origin_y, rip.radius, rip.age];
            slots[6 + i * 2] = [rip.strength, rip.freq, rip.dir, 0.0];
        }
        slots
    }
}

#[cfg(test)]
mod tests {
    use super::super::BAYER_8X8;
    use super::*;

    #[test]
    fn bayer_matrix_contains_all_64_thresholds() {
        let mut seen = [false; 64];
        for row in BAYER_8X8 {
            for val in row {
                let idx = val as usize;
                assert!(idx < 64, "out-of-range bayer value {val}");
                assert!(!seen[idx], "duplicate bayer value {val}");
                seen[idx] = true;
            }
        }
        assert!(seen.iter().all(|&present| present));
    }

    #[test]
    fn acoustic_field_settles_to_idle_after_speech_stops() {
        let mut field = AcousticFieldState::new();
        let config = DitherConfig::default();

        let speaking = AudioTelemetry {
            rms: 0.65,
            envelope: 0.72,
            dominant_hz: 440.0,
            centroid_norm: 0.5,
            bands: [0.4, 0.6, 0.4, 0.2],
            onset_count: 1,
            onset_strength: 0.8,
        };
        for _ in 0..30 {
            field.step(1.0 / 60.0, speaking, &config);
        }
        assert!(
            field.energy() > 0.5,
            "expected active energy during speech, got {}",
            field.energy()
        );

        let silence = AudioTelemetry {
            onset_count: 1,
            ..AudioTelemetry::default()
        };
        for _ in 0..240 {
            field.step(1.0 / 60.0, silence, &config);
        }
        assert!(
            field.energy() < 0.02,
            "expected field to settle to calm stillness, got {}",
            field.energy()
        );
    }

    #[test]
    fn loud_speech_escalates_aggression_then_cools() {
        let mut field = AcousticFieldState::new();
        let config = DitherConfig::default();

        let loud = AudioTelemetry {
            rms: 0.92,
            envelope: 0.95,
            dominant_hz: 620.0,
            centroid_norm: 0.75,
            bands: [0.3, 0.7, 0.9, 0.5],
            onset_count: 1,
            onset_strength: 1.0,
        };
        for _ in 0..25 {
            field.step(1.0 / 60.0, loud, &config);
        }
        assert!(
            field.aggression > 0.5,
            "expected aggression > 0.5 during loud speech, got {}",
            field.aggression
        );

        let silence = AudioTelemetry {
            onset_count: 1,
            ..AudioTelemetry::default()
        };
        for _ in 0..240 {
            field.step(1.0 / 60.0, silence, &config);
        }
        assert!(
            field.aggression < 0.02,
            "expected aggression to settle back to zero, got {}",
            field.aggression
        );
    }

    #[test]
    fn emerge_and_reclaim_pulses_are_inverses_and_leave_no_gap() {
        let mut field = AcousticFieldState::new();
        let config = DitherConfig::default();
        let silence = AudioTelemetry::default();

        field.trigger_emerge_pulse();
        assert!(
            field.ripples.iter().any(|r| r.dir > 0.0),
            "expected outward ripple when emerging"
        );
        let mut peak = 0.0_f32;
        for _ in 0..90 {
            field.step(1.0 / 60.0, silence, &config);
            peak = peak.max(field.parting);
        }
        assert!(
            peak > 0.30 && peak < 0.65,
            "expected gentle outward surge in (0.30, 0.65), got {peak}"
        );
        assert!(
            field.parting.abs() < 0.01,
            "expected emerge burst to finish end-to-end with zero remaining gap, got {}",
            field.parting
        );

        field.ripples.clear();
        field.trigger_reclaim_pulse();
        assert!(
            field.ripples.iter().any(|r| r.dir < 0.0),
            "expected opposite inward ripple when reclaiming"
        );
        let mut trough = 0.0_f32;
        let mut bounce = 0.0_f32;
        for _ in 0..90 {
            field.step(1.0 / 60.0, silence, &config);
            trough = trough.min(field.parting);
            if trough < -0.25 {
                bounce = bounce.max(field.parting);
            }
        }
        assert!(
            trough < -0.28 && trough > -0.60,
            "expected gentle inward puddle plunge in (-0.60, -0.28) on close, got {trough}"
        );
        assert!(
            bounce > 0.02,
            "expected subtle rubber-band puddle bounce-back > 0.02 after plunge, got {bounce}"
        );
        assert!(
            field.parting.abs() < 0.02,
            "expected reclaim pulse to settle back to equilibrium, got {}",
            field.parting
        );
    }
}
