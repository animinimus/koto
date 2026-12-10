use std::collections::VecDeque;
use std::time::Instant;

use super::{
    AcousticFieldState, AudioTelemetry, CHLADNI_MODES, DitherConfig, MAX_SHADER_RIPPLES,
    MAX_WAKE_NODES, Ripple, SHADER_UNIFORM_SLOTS, WakeNode, smoothstep,
};

const WAKE_MAX_AGE_SECS: f32 = 2.75;
const WAKE_SEGMENT_STEP: f32 = 0.13;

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
            wake: VecDeque::with_capacity(MAX_WAKE_NODES),
            pending_wake_break: false,
            held_wake_anchor: None,
            pointer_plate: None,
            pointer_energy: 0.0,
            parting: 0.0,
            parting_vel: 0.0,
            last_canvas_size: None,
        }
    }

    /// Returns true while acoustic energy, active ripples, wake, pointer drag, or parting require 60fps updates.
    pub fn is_animating(&self) -> bool {
        self.energy > 0.015
            || !self.ripples.is_empty()
            || self.wake.iter().any(|node| node.strength > 0.01)
            || self.pointer_energy > 0.015
            || self.parting.abs() > 0.003
            || self.parting_vel.abs() > 0.01
    }

    /// Fires a one-shot Z-emerge pulse: grains breathe gently outward, settle smoothly, and ripple out.
    pub fn trigger_emerge_pulse(&mut self) {
        self.last_tick = Instant::now();
        self.parting_vel = 3.2;
        let cent = self.centroid;
        self.spawn_ripple(0.0, 0.0, 0.32, cent);
    }

    /// Fires the Z-axis inverse puddle drop on window close: calm inward drift, soft rebound, and inward ripple.
    pub fn trigger_reclaim_pulse(&mut self) {
        self.last_tick = Instant::now();
        self.parting_vel = -3.0;
        let cent = self.centroid;
        self.spawn_inward_ripple(0.78, 0.30, cent);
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

    fn local_to_plate(&self, lx: f32, ly: f32) -> Option<(f32, f32)> {
        let (w, h) = self.last_canvas_size.unwrap_or((960.0, 596.0));
        let plate_rx = (w.min(h) * 0.63).clamp(240.0, 560.0);
        let plate_ry = plate_rx * 0.82;
        let cx = w * 0.5;
        let cy = h * 0.48;

        let ny_plate = (ly - cy) / plate_ry.max(1.0);
        let persp = (1.0 + ny_plate * 0.14).max(0.5);
        let plate_x = ((lx - cx) / plate_rx.max(1.0)) * persp;
        let plate_y = ny_plate * persp;

        (plate_x * plate_x + plate_y * plate_y <= 1.15).then_some((plate_x, plate_y))
    }

    /// Handles pointer press on the canvas: emits one circular click ripple and anchors a wake stroke.
    pub fn pointer_down_local(&mut self, lx: f32, ly: f32) {
        self.pending_wake_break = true;
        let Some((plate_x, plate_y)) = self.local_to_plate(lx, ly) else {
            self.pointer_plate = None;
            self.held_wake_anchor = None;
            return;
        };
        self.pending_wake_break = false;
        self.pointer_plate = Some((plate_x, plate_y));
        self.held_wake_anchor = Some((plate_x, plate_y));
        self.pointer_energy = 1.0;
        self.spawn_ripple(plate_x, plate_y, 0.52, self.centroid);
        self.push_wake_node(WakeNode {
            x: plate_x,
            y: plate_y,
            age: 0.0,
            strength: 0.0,
            connected: false,
        });
    }

    /// Handles pointer drag movement: carves a continuous boat-wake trail without spawning circular ripples.
    pub fn pointer_move_local(&mut self, lx: f32, ly: f32) {
        let Some((plate_x, plate_y)) = self.local_to_plate(lx, ly) else {
            self.pointer_plate = None;
            self.held_wake_anchor = None;
            self.pending_wake_break = true;
            return;
        };
        self.pointer_plate = Some((plate_x, plate_y));
        self.pointer_energy = 1.0;

        if self.pending_wake_break || self.wake.is_empty() {
            self.pending_wake_break = false;
            if let Some((ax, ay)) = self.held_wake_anchor {
                let dist = (plate_x - ax).hypot(plate_y - ay);
                if dist >= 0.006 {
                    let move_str = (0.55 + dist * 4.5).clamp(0.55, 1.0);
                    self.push_wake_node(WakeNode {
                        x: ax,
                        y: ay,
                        age: 0.0,
                        strength: 0.72,
                        connected: false,
                    });
                    self.push_wake_node(WakeNode {
                        x: plate_x,
                        y: plate_y,
                        age: 0.0,
                        strength: move_str,
                        connected: true,
                    });
                    self.held_wake_anchor = Some((plate_x, plate_y));
                }
            } else {
                self.held_wake_anchor = Some((plate_x, plate_y));
                self.push_wake_node(WakeNode {
                    x: plate_x,
                    y: plate_y,
                    age: 0.0,
                    strength: 0.0,
                    connected: false,
                });
            }
            return;
        }
        let Some(&head) = self.wake.front() else {
            return;
        };

        let dist_head = (plate_x - head.x).hypot(plate_y - head.y);
        if !head.connected && head.strength == 0.0 {
            if dist_head >= 0.006 {
                if let Some(anchor) = self.wake.front_mut() {
                    anchor.age = 0.0;
                    anchor.strength = 0.72;
                }
                let move_str = (0.55 + dist_head * 4.5).clamp(0.55, 1.0);
                self.push_wake_node(WakeNode {
                    x: plate_x,
                    y: plate_y,
                    age: 0.0,
                    strength: move_str,
                    connected: true,
                });
                self.held_wake_anchor = Some((plate_x, plate_y));
            }
            return;
        }

        let anchor = self.wake.get(1).copied();
        let dist_anchor = anchor.map_or(f32::MAX, |a| (plate_x - a.x).hypot(plate_y - a.y));

        if dist_anchor >= WAKE_SEGMENT_STEP {
            let move_str = (0.55 + dist_head * 5.0).clamp(0.55, 1.0);
            self.push_wake_node(WakeNode {
                x: plate_x,
                y: plate_y,
                age: 0.0,
                strength: move_str,
                connected: true,
            });
            self.held_wake_anchor = Some((plate_x, plate_y));
        } else if dist_head >= 0.002
            && let Some(front) = self.wake.front_mut()
        {
            let target_str = (0.55 + dist_head * 6.0).clamp(0.55, 1.0);
            front.x = plate_x;
            front.y = plate_y;
            front.age = 0.0;
            front.strength = (front.strength * 0.4 + target_str * 0.6).clamp(0.55, 1.0);
            self.held_wake_anchor = Some((plate_x, plate_y));
        }
    }

    /// Ends pointer drag while allowing existing wake waves to propagate and dissipate naturally.
    pub fn pointer_up_local(&mut self) {
        self.pointer_plate = None;
        self.held_wake_anchor = None;
        self.pending_wake_break = false;
    }

    fn push_wake_node(&mut self, node: WakeNode) {
        if self.wake.len() >= MAX_WAKE_NODES {
            self.evict_wake_node_for_capacity();
        }
        self.wake.push_front(node);
    }

    fn evict_wake_node_for_capacity(&mut self) {
        // Retire an older disconnected stroke first so an active drag keeps its full span.
        let has_older_stroke = self
            .wake
            .iter()
            .take(self.wake.len().saturating_sub(1))
            .any(|n| !n.connected);
        if has_older_stroke || self.wake.len() < 3 {
            self.wake.pop_back();
            return;
        }

        // Collapse the least-curved interior connected node so long diagonal drags stay intact
        // from start to cursor within the fixed shader uniform budget.
        let mut best_idx = self.wake.len() - 1;
        let mut best_err = f32::INFINITY;
        for i in 1..(self.wake.len() - 1) {
            if !self.wake[i - 1].connected || !self.wake[i].connected {
                continue;
            }
            let prev = self.wake[i - 1];
            let cur = self.wake[i];
            let next = self.wake[i + 1];
            let chord_x = next.x - prev.x;
            let chord_y = next.y - prev.y;
            let chord_len = chord_x.hypot(chord_y).max(1e-4);
            let area2 = ((cur.x - prev.x) * chord_y - (cur.y - prev.y) * chord_x).abs();
            let perp_err = area2 / chord_len;
            if perp_err < best_err {
                best_err = perp_err;
                best_idx = i;
            }
        }
        self.wake.remove(best_idx);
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

        if self.pointer_plate.is_none() {
            self.pointer_energy = (self.pointer_energy - dt * 3.8).max(0.0);
        }

        for node in &mut self.wake {
            node.age += dt;
        }
        while self
            .wake
            .back()
            .is_some_and(|node| node.age > WAKE_MAX_AGE_SECS)
        {
            self.wake.pop_back();
        }
        if self.wake.len() == 1
            && let Some(only) = self.wake.front()
            && !only.connected
            && only.strength == 0.0
            && only.age > 0.2
        {
            self.wake.clear();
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
            let stiffness = 46.0_f32;
            let damping = 7.6_f32;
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

    /// Packs current simulation + config values into 16 `vec4<f32>` uniform slots for the GPU shader.
    pub fn pack_uniforms(
        &self,
        config: &DitherConfig,
        dark: bool,
    ) -> [[f32; 4]; SHADER_UNIFORM_SLOTS] {
        let ptr = self.pointer_plate.unwrap_or((0.0, 0.0));
        let mut slots = [[0.0_f32; 4]; SHADER_UNIFORM_SLOTS];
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
        for (i, node) in self.wake.iter().take(MAX_WAKE_NODES).enumerate() {
            let packed_strength = if node.connected {
                node.strength
            } else {
                -node.strength
            };
            slots[11 + i] = [node.x, node.y, node.age, packed_strength];
        }
        slots
    }
}
