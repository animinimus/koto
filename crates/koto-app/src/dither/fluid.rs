use rune::Pixels;

pub(super) const FLUID_GRID_SIZE: usize = 96;
pub(super) const FLUID_EXTENT: f32 = 1.08;

const WAVE_SPEED: f32 = 0.84;
const BASE_DAMPING: f32 = 1.05;
const SPONGE_START_R: f32 = 0.86;
const SPONGE_MAX_DAMPING: f32 = 14.0;
const SUBSTEP_MAX_DT: f32 = 0.008;
const SLOPE_PACK_GAIN: f32 = 2.15;
const CALM_EPSILON: f32 = 0.0012;

/// 2D damped shallow-water wave-equation grid uploaded as an RGBA8 slope/energy field for the shader.
pub(super) struct FluidWaveGrid {
    height: Vec<f32>,
    vel: Vec<f32>,
    next_height: Vec<f32>,
    damping: Vec<f32>,
    spare_rgba: Vec<u8>,
    pixels: Pixels,
    active: bool,
    dirty: bool,
}

impl std::fmt::Debug for FluidWaveGrid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FluidWaveGrid")
            .field("active", &self.active)
            .field("dirty", &self.dirty)
            .finish()
    }
}

impl FluidWaveGrid {
    pub fn new() -> Self {
        let count = FLUID_GRID_SIZE * FLUID_GRID_SIZE;
        let mut damping = vec![BASE_DAMPING; count];
        let inv_n = 1.0 / FLUID_GRID_SIZE as f32;
        for gy in 0..FLUID_GRID_SIZE {
            let py = ((gy as f32 + 0.5) * inv_n - 0.5) * (2.0 * FLUID_EXTENT);
            for gx in 0..FLUID_GRID_SIZE {
                let px = ((gx as f32 + 0.5) * inv_n - 0.5) * (2.0 * FLUID_EXTENT);
                let r = px.hypot(py);
                if r > SPONGE_START_R {
                    let t =
                        ((r - SPONGE_START_R) / (FLUID_EXTENT - SPONGE_START_R)).clamp(0.0, 1.0);
                    damping[gy * FLUID_GRID_SIZE + gx] =
                        BASE_DAMPING + t * t * (SPONGE_MAX_DAMPING - BASE_DAMPING);
                }
            }
        }

        let pixels = Pixels::new();
        let mut grid = Self {
            height: vec![0.0; count],
            vel: vec![0.0; count],
            next_height: vec![0.0; count],
            damping,
            spare_rgba: Vec::with_capacity(count * 4),
            pixels,
            active: false,
            dirty: true,
        };
        grid.sync_pixels();
        grid
    }

    pub fn pixels(&self) -> &Pixels {
        &self.pixels
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Drops a crisp radial droplet splash into the fluid on initial pointer press.
    pub fn disturb_click(&mut self, plate_x: f32, plate_y: f32) {
        self.inject_ricker(plate_x, plate_y, -5.2, 0.062, 0.016);
    }

    /// Sweeps a continuous wake disturbance from `(ax, ay)` to `(bx, by)` in normalized plate coordinates.
    pub fn sweep_path(&mut self, ax: f32, ay: f32, bx: f32, by: f32) {
        let dx = bx - ax;
        let dy = by - ay;
        let dist = dx.hypot(dy);
        if dist < 1e-4 {
            return;
        }

        const STEP_SIZE: f32 = 0.012;
        let steps = ((dist / STEP_SIZE).ceil() as usize).clamp(1, 40);
        let step_dist = dist / steps as f32;
        // Scale per-stamp impulse cleanly so drags carry the same punchy wave intensity as clicks.
        let impulse = -((1.15 + dist * 9.5).clamp(1.15, 3.60)) * (step_dist / STEP_SIZE).min(1.0);

        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            self.inject_ricker(ax + dx * t, ay + dy * t, impulse, 0.056, 0.010);
        }
    }

    /// Injects a balanced zero-net-volume Ricker wavelet into `vel` so waves radiate cleanly outward.
    fn inject_ricker(
        &mut self,
        plate_x: f32,
        plate_y: f32,
        strength: f32,
        radius: f32,
        height_scale: f32,
    ) {
        let n = FLUID_GRID_SIZE;
        let cell_size = (2.0 * FLUID_EXTENT) / n as f32;
        let cx_f = (plate_x / (2.0 * FLUID_EXTENT) + 0.5) * n as f32 - 0.5;
        let cy_f = (plate_y / (2.0 * FLUID_EXTENT) + 0.5) * n as f32 - 0.5;
        let reach = (radius * 2.2 / cell_size).ceil() as isize;
        let inv_r2 = 1.0 / (radius * radius);

        let x0 = (cx_f.floor() as isize - reach).clamp(1, n as isize - 2) as usize;
        let x1 = (cx_f.ceil() as isize + reach).clamp(1, n as isize - 2) as usize;
        let y0 = (cy_f.floor() as isize - reach).clamp(1, n as isize - 2) as usize;
        let y1 = (cy_f.ceil() as isize + reach).clamp(1, n as isize - 2) as usize;

        for gy in y0..=y1 {
            let py = ((gy as f32 + 0.5) / n as f32 - 0.5) * (2.0 * FLUID_EXTENT);
            let dy = py - plate_y;
            for gx in x0..=x1 {
                let px = ((gx as f32 + 0.5) / n as f32 - 0.5) * (2.0 * FLUID_EXTENT);
                let dx = px - plate_x;
                let d2 = dx * dx + dy * dy;
                let u = d2 * inv_r2;
                if u > 4.8 {
                    continue;
                }
                let kernel = (1.0 - u) * (-u).exp();
                let idx = gy * n + gx;
                self.vel[idx] = (self.vel[idx] + strength * kernel).clamp(-10.0, 10.0);
                self.height[idx] =
                    (self.height[idx] + strength * height_scale * kernel).clamp(-2.0, 2.0);
            }
        }
        self.active = true;
        self.dirty = true;
    }

    /// Advances the 2D damped wave solver using an isotropic 9-point Laplacian stencil.
    pub fn step(&mut self, dt: f32) {
        if !self.active || dt <= 0.0 {
            return;
        }

        let n = FLUID_GRID_SIZE;
        let dx = (2.0 * FLUID_EXTENT) / n as f32;
        let substeps = ((dt / SUBSTEP_MAX_DT).ceil() as usize).clamp(1, 8);
        let sub_dt = dt / substeps as f32;
        let c2_inv_dx2 = (WAVE_SPEED * WAVE_SPEED) / (dx * dx);

        let mut max_activity = 0.0_f32;
        for substep in 0..substeps {
            let track_max = substep + 1 == substeps;
            max_activity = 0.0;

            for gy in 1..(n - 1) {
                let row = gy * n;
                let up = row - n;
                let dn = row + n;
                for gx in 1..(n - 1) {
                    let idx = row + gx;
                    let card = self.height[idx - 1]
                        + self.height[idx + 1]
                        + self.height[up + gx]
                        + self.height[dn + gx];
                    let diag = self.height[up + gx - 1]
                        + self.height[up + gx + 1]
                        + self.height[dn + gx - 1]
                        + self.height[dn + gx + 1];
                    let lap = (card * 4.0 + diag - 20.0 * self.height[idx]) * (1.0 / 6.0);
                    let accel = c2_inv_dx2 * lap;
                    let decay = (-self.damping[idx] * sub_dt).exp();
                    let v = ((self.vel[idx] + accel * sub_dt) * decay).clamp(-10.0, 10.0);
                    let h = (self.height[idx] + v * sub_dt).clamp(-2.0, 2.0);
                    self.vel[idx] = v;
                    self.next_height[idx] = h;
                    if track_max {
                        max_activity = max_activity.max(h.abs()).max(v.abs() * 0.10);
                    }
                }
            }
            std::mem::swap(&mut self.height, &mut self.next_height);
        }

        if max_activity < CALM_EPSILON {
            self.height.fill(0.0);
            self.vel.fill(0.0);
            self.next_height.fill(0.0);
            self.active = false;
        }
        self.dirty = true;
    }

    /// Encodes `(dh/dx, dh/dy, glow, 255)` into the live RGBA8 texture when dirty.
    pub fn sync_pixels(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;

        let n = FLUID_GRID_SIZE;
        let need = n * n * 4;
        let mut buf = std::mem::take(&mut self.spare_rgba);
        buf.resize(need, 0);

        if !self.active {
            for px in buf.as_chunks_mut::<4>().0 {
                px[0] = 128;
                px[1] = 128;
                px[2] = 0;
                px[3] = 255;
            }
        } else {
            for gy in 0..n {
                let ym = gy.saturating_sub(1);
                let yp = (gy + 1).min(n - 1);
                for gx in 0..n {
                    let xm = gx.saturating_sub(1);
                    let xp = (gx + 1).min(n - 1);
                    let idx = gy * n + gx;
                    let dhx = ((self.height[gy * n + xp] - self.height[gy * n + xm])
                        * SLOPE_PACK_GAIN)
                        .clamp(-1.0, 1.0);
                    let dhy = ((self.height[yp * n + gx] - self.height[ym * n + gx])
                        * SLOPE_PACK_GAIN)
                        .clamp(-1.0, 1.0);
                    let glow = (self.height[idx].abs() * 2.25 + self.vel[idx].abs() * 0.14)
                        .clamp(0.0, 1.0);

                    let off = idx * 4;
                    buf[off] = (128.0 + dhx * 127.0).round().clamp(0.0, 255.0) as u8;
                    buf[off + 1] = (128.0 + dhy * 127.0).round().clamp(0.0, 255.0) as u8;
                    buf[off + 2] = (glow * 255.0).round().clamp(0.0, 255.0) as u8;
                    buf[off + 3] = 255;
                }
            }
        }

        let prev = self.pixels.replace(n as u32, n as u32, buf);
        if prev.capacity() >= need {
            self.spare_rgba = prev;
        }
    }

    #[cfg(test)]
    pub(super) fn max_energy_near(&self, plate_x: f32, plate_y: f32, radius: f32) -> f32 {
        let n = FLUID_GRID_SIZE;
        let r2 = radius * radius;
        let mut peak = 0.0_f32;
        for gy in 0..n {
            let py = ((gy as f32 + 0.5) / n as f32 - 0.5) * (2.0 * FLUID_EXTENT);
            let dy = py - plate_y;
            for gx in 0..n {
                let px = ((gx as f32 + 0.5) / n as f32 - 0.5) * (2.0 * FLUID_EXTENT);
                let dx = px - plate_x;
                if dx * dx + dy * dy <= r2 {
                    let idx = gy * n + gx;
                    peak = peak
                        .max(self.height[idx].abs())
                        .max(self.vel[idx].abs() * 0.1);
                }
            }
        }
        peak
    }
}
