const PI: f32 = 3.14159265;

fn bayer8x8(gx: u32, gy: u32) -> f32 {
    let row = gy & 7u;
    let col = gx & 7u;
    let idx = (row * 8u) + col;
    let table = array<f32, 64>(
        0.0, 32.0, 8.0, 40.0, 2.0, 34.0, 10.0, 42.0,
        48.0, 16.0, 56.0, 24.0, 50.0, 18.0, 58.0, 26.0,
        12.0, 44.0, 4.0, 36.0, 14.0, 46.0, 6.0, 38.0,
        60.0, 28.0, 52.0, 20.0, 62.0, 30.0, 54.0, 22.0,
        3.0, 35.0, 11.0, 43.0, 1.0, 33.0, 9.0, 41.0,
        51.0, 19.0, 59.0, 27.0, 49.0, 17.0, 57.0, 25.0,
        15.0, 47.0, 7.0, 39.0, 13.0, 45.0, 5.0, 37.0,
        63.0, 31.0, 55.0, 23.0, 61.0, 29.0, 53.0, 21.0
    );
    return (table[idx] + 0.5) / 64.0;
}

fn srgb_hex(r: f32, g: f32, b: f32) -> vec3<f32> {
    return vec3<f32>(r / 255.0, g / 255.0, b / 255.0);
}

fn sample_chladni_palette(centroid: f32, dark: bool) -> vec3<f32> {
    var p0 = srgb_hex(136.0, 146.0, 207.0); // #8892CF
    var p1 = srgb_hex(106.0, 184.0, 204.0); // #6AB8CC
    var p2 = srgb_hex(112.0, 207.0, 164.0); // #70CFA4
    var p3 = srgb_hex(201.0, 180.0, 126.0); // #C9B47E
    var p4 = srgb_hex(220.0, 132.0, 146.0); // #DC8492
    if (!dark) {
        p0 = srgb_hex(83.0, 95.0, 168.0);
        p1 = srgb_hex(53.0, 141.0, 163.0);
        p2 = srgb_hex(56.0, 158.0, 116.0);
        p3 = srgb_hex(166.0, 138.0, 75.0);
        p4 = srgb_hex(186.0, 87.0, 104.0);
    }
    let t = clamp(centroid, 0.0, 1.0) * 4.0;
    let i0 = min(u32(floor(t)), 3u);
    let f = clamp(t - f32(i0), 0.0, 1.0);
    if (i0 == 0u) { return mix(p0, p1, f); }
    if (i0 == 1u) { return mix(p1, p2, f); }
    if (i0 == 2u) { return mix(p2, p3, f); }
    return mix(p3, p4, f);
}

fn wake_has_segments() -> bool {
    return abs(u_rune.params[11].w) > 0.001
        || abs(u_rune.params[12].w) > 0.001
        || abs(u_rune.params[13].w) > 0.001
        || abs(u_rune.params[14].w) > 0.001;
}

// Returns vec4(delta_to_closest.x, delta_to_closest.y, seg_age, seg_strength) for the closest wake segment.
fn sample_wake(plate_pos: vec2<f32>) -> vec4<f32> {
    var best_d2 = 1e6;
    var best_delta = vec2<f32>(0.0);
    var best_age = 0.0;
    var best_str = 0.0;

    for (var i = 0u; i < 4u; i = i + 1u) {
        let a = u_rune.params[11u + i];
        let b = u_rune.params[12u + i];
        if (a.w <= 0.001 || abs(b.w) <= 0.001) {
            continue;
        }
        let ab = b.xy - a.xy;
        let ab_len_sq = dot(ab, ab);
        if (ab_len_sq < 0.00001) {
            continue;
        }
        let t = clamp(dot(plate_pos - a.xy, ab) / ab_len_sq, 0.0, 1.0);
        let closest = a.xy + ab * t;
        let delta = plate_pos - closest;
        let d2 = dot(delta, delta);
        if (d2 < best_d2) {
            best_d2 = d2;
            best_delta = delta;
            best_age = mix(a.z, b.z, t);
            best_str = mix(abs(a.w), abs(b.w), t);
        }
    }
    return vec4<f32>(best_delta.x, best_delta.y, best_age, best_str);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let w = u_rune.size.x;
    let h = u_rune.size.y;
    if (w < 32.0 || h < 32.0) {
        return vec4<f32>(0.0);
    }

    let u0 = u_rune.params[0];
    let u1 = u_rune.params[1];
    let u2 = u_rune.params[2];
    let u3 = u_rune.params[3];
    let u4 = u_rune.params[4];

    let sim_time = u0.x;
    let energy = clamp(u0.y, 0.0, 1.15);
    let aggr = clamp(u0.z, 0.0, 1.0);
    let centroid = u0.w;

    let n_cur = u1.x;
    let m_cur = u1.y;
    let s_cur = u1.z;
    let mode_blend = u1.w;

    let n2_cur = u2.x;
    let m2_cur = u2.y;
    let s2_cur = u2.z;
    let pointer_energy = u2.w;

    let ptr_x = u3.x;
    let ptr_y = u3.y;
    let part_disp = u3.z;
    let pitch = clamp(u3.w, 3.0, 6.0);

    let ripple_strength = u4.x;
    let chladni_strength = u4.y;
    let dark = u4.z > 0.5;
    let ripple_count = min(u32(round(u4.w)), 3u);

    let dot_size = max(pitch * 0.56, 2.0);
    let plate_rx = clamp(min(w, h) * 0.63, 240.0, 560.0);
    let plate_ry = plate_rx * 0.82;
    let cx = w * 0.5;
    let cy = h * 0.48;

    let cols = floor((plate_rx * 2.0) / pitch);
    let rows = floor((plate_ry * 2.0) / pitch);
    if (cols < 1.0 || rows < 1.0) {
        return vec4<f32>(0.0);
    }

    let start_x = cx - cols * pitch * 0.5;
    let start_y = cy - rows * pitch * 0.5;
    var p = in.uv * u_rune.size;

    // Inverse Z-emerge / reclaim radial displacement so dots pull smoothly from center.
    if (abs(part_disp) > 0.001) {
        let ny_raw = (p.y - cy) / plate_ry;
        let persp_raw = 1.0 + ny_raw * 0.14;
        let px_raw = ((p.x - cx) / plate_rx) * persp_raw;
        let py_raw = ny_raw * persp_raw;
        let r_raw = sqrt(px_raw * px_raw + py_raw * py_raw);
        let push_raw = part_disp * 0.36 * exp(-r_raw * r_raw / 0.22);
        var push = push_raw;
        if (push_raw < 0.0) {
            push = push_raw * smoothstep(0.0, 0.30, r_raw);
        }
        if (r_raw > 0.0001) {
            let inv_r = 1.0 / r_raw;
            p.x -= px_raw * inv_r * push * plate_rx;
            p.y -= py_raw * inv_r * push * plate_ry;
        }
    }

    // Subtle lateral field displacement along an active pointer boat-wake trail.
    let has_wake = wake_has_segments();
    if (has_wake) {
        let ny_w = (p.y - cy) / plate_ry;
        let persp_w = 1.0 + ny_w * 0.14;
        let px_w = ((p.x - cx) / plate_rx) * persp_w;
        let py_w = ny_w * persp_w;
        let wake_raw = sample_wake(vec2<f32>(px_w, py_w));
        if (wake_raw.w > 0.001) {
            let w_delta = wake_raw.xy;
            let w_d2 = dot(w_delta, w_delta);
            if (w_d2 < 0.25) {
                let w_age = wake_raw.z;
                let w_decay = exp(-w_age * 1.12) * (1.0 - smoothstep(1.95, 2.75, w_age));
                let w_push = exp(-w_d2 / (0.012 + w_age * 0.036)) * wake_raw.w * w_decay * 0.28;
                p.x -= w_delta.x * w_push * plate_rx;
                p.y -= w_delta.y * w_push * plate_ry;
            }
        }
    }

    let gx_f = floor((p.x - start_x) / pitch);
    let gy_f = floor((p.y - start_y) / pitch);
    if (gx_f < 0.0 || gy_f < 0.0 || gx_f >= cols || gy_f >= rows) {
        return vec4<f32>(0.0);
    }

    let cell_origin_x = start_x + gx_f * pitch;
    let cell_origin_y = start_y + gy_f * pitch;
    let local_x = p.x - cell_origin_x;
    let local_y = p.y - cell_origin_y;
    if (local_x < 0.0 || local_y < 0.0 || local_x > dot_size || local_y > dot_size) {
        return vec4<f32>(0.0);
    }

    let ny_plate = (cell_origin_y - cy) / plate_ry;
    let persp = 1.0 + ny_plate * 0.14;
    let plate_x = ((cell_origin_x - cx) / plate_rx) * persp;
    let plate_y = ny_plate * persp;
    let r_sq = plate_x * plate_x + plate_y * plate_y;
    if (r_sq >= 1.0) {
        return vec4<f32>(0.0);
    }
    let r = sqrt(r_sq);

    var dhx = 0.0;
    var dhy = 0.0;

    // Calm idle surface-tension breathing + high-frequency tremor on loud speech
    let idle_phase = r * 7.8 - sim_time * 1.05;
    let idle_env = exp(-r_sq * 1.7);
    var dh_radial = -0.22 * sin(idle_phase) * idle_env;
    if (aggr > 0.03) {
        let flutter_phase = r * 22.0 - sim_time * 13.0;
        dh_radial += sin(flutter_phase) * aggr * 0.32 * idle_env;
    }
    if (r > 0.0001) {
        let inv_r = 1.0 / r;
        dhx += dh_radial * plate_x * inv_r;
        dhy += dh_radial * plate_y * inv_r;
    }

    // Expanding / reclaiming 3D water ripples
    if (ripple_strength > 0.001 && ripple_count > 0u) {
        let r_gain = ripple_strength * 0.32;
        for (var i = 0u; i < ripple_count; i = i + 1u) {
            let ra = u_rune.params[5u + i * 2u];
            let rb = u_rune.params[6u + i * 2u];
            let rx = plate_x - ra.x;
            let ry = plate_y - ra.y;
            let d_origin = sqrt(rx * rx + ry * ry);
            let dist = d_origin - ra.z;
            if (abs(dist) > 0.36) {
                continue;
            }
            var center_taper = 1.0;
            if (rb.z < 0.0) {
                center_taper = smoothstep(0.0, 0.20, ra.z);
            }
            let decay = exp(-ra.w * 1.35) * center_taper;
            let gauss = exp(-dist * dist / 0.020);
            let phase = dist * rb.z * rb.y;
            let dh_dr = -gauss
                * (rb.y * rb.z * sin(phase) + (dist / 0.010) * cos(phase))
                * rb.x
                * decay
                * r_gain;
            if (d_origin > 0.0001) {
                let inv_d = 1.0 / d_origin;
                dhx += dh_dr * rx * inv_d;
                dhy += dh_dr * ry * inv_d;
            }
        }
    }

    // Interactive pointer bow swell + trailing Kelvin-style water wake
    var pointer_glow = 0.0;
    var wake_amp = 0.0;
    if (pointer_energy > 0.01) {
        let dx = plate_x - ptr_x;
        let dy = plate_y - ptr_y;
        let d2 = dx * dx + dy * dy;
        if (d2 < 0.20) {
            let swell = exp(-d2 / 0.020) * pointer_energy;
            dhx += -dx * (swell / 0.012) * 0.14;
            dhy += -dy * (swell / 0.012) * 0.14;
            pointer_glow = swell * 0.40;
        }
    }
    if (has_wake) {
        let wake_sample = sample_wake(vec2<f32>(plate_x, plate_y));
        if (wake_sample.w > 0.001) {
            let w_delta = wake_sample.xy;
            let w_d2 = dot(w_delta, w_delta);
            let w_d = sqrt(w_d2);
            let w_age = wake_sample.z;
            let wake_front = 0.022 + w_age * 0.52;
            let dist_arm = w_d - wake_front;
            if (abs(dist_arm) <= 0.42 || w_d2 < 0.20) {
                let w_decay = exp(-w_age * 1.12) * (1.0 - smoothstep(1.95, 2.75, w_age));
                let amp = wake_sample.w * w_decay;
                if (amp > 0.01) {
                    let arm_gauss = exp(-dist_arm * dist_arm / 0.015);
                    let arm_phase = dist_arm * 22.0;
                    let dh_arm = -arm_gauss
                        * (22.0 * sin(arm_phase) + (dist_arm / 0.0075) * cos(arm_phase))
                        * 0.20
                        * amp;

                    let channel = exp(-w_d2 / (0.009 + w_age * 0.042));
                    let dh_chan = channel * sin(w_d * 20.0 - w_age * 8.5) * 0.18 * amp;

                    if (w_d > 0.0001) {
                        let inv_wd = 1.0 / w_d;
                        let dh_total = dh_arm + dh_chan;
                        dhx += dh_total * w_delta.x * inv_wd;
                        dhy += dh_total * w_delta.y * inv_wd;
                    }
                    let wake_glow = (arm_gauss * 0.58 + channel * 0.28) * amp * 0.50;
                    pointer_glow = max(pointer_glow, wake_glow);
                    wake_amp = amp;
                }
            }
        }
    }

    // Chladni standing waves with analytic gradient
    var nodal = 0.0;
    if (energy > 0.01 && chladni_strength > 0.001) {
        let n1 = n_cur * PI;
        let m1 = m_cur * PI;
        let n2 = n2_cur * PI;
        let m2 = m2_cur * PI;

        let cx_n1 = cos(n1 * plate_x);
        let sx_n1 = sin(n1 * plate_x);
        let cx_m1 = cos(m1 * plate_x);
        let sx_m1 = sin(m1 * plate_x);
        let cy_n1 = cos(n1 * plate_y);
        let sy_n1 = sin(n1 * plate_y);
        let cy_m1 = cos(m1 * plate_y);
        let sy_m1 = sin(m1 * plate_y);

        let cx_n2 = cos(n2 * plate_x);
        let sx_n2 = sin(n2 * plate_x);
        let cx_m2 = cos(m2 * plate_x);
        let sx_m2 = sin(m2 * plate_x);
        let cy_n2 = cos(n2 * plate_y);
        let sy_n2 = sin(n2 * plate_y);
        let cy_m2 = cos(m2 * plate_y);
        let sy_m2 = sin(m2 * plate_y);

        let c1 = cx_n1 * cy_m1 + s_cur * cx_m1 * cy_n1;
        let c2 = cx_n2 * cy_m2 + s2_cur * cx_m2 * cy_n2;
        let c = mix(c1, c2, mode_blend);

        let dc1_dx = -n1 * sx_n1 * cy_m1 - s_cur * m1 * sx_m1 * cy_n1;
        let dc1_dy = -m1 * cx_n1 * sy_m1 - s_cur * n1 * cx_m1 * sy_n1;
        let dc2_dx = -n2 * sx_n2 * cy_m2 - s2_cur * m2 * sx_m2 * cy_n2;
        let dc2_dy = -m2 * cx_n2 * sy_m2 - s2_cur * n2 * cx_m2 * sy_n2;
        let dc_dx = mix(dc1_dx, dc2_dx, mode_blend);
        let dc_dy = mix(dc1_dy, dc2_dy, mode_blend);

        let sharpness = 5.2 + aggr * 4.4;
        let ridge = exp(-c * c * sharpness);
        let c_gain = energy * chladni_strength * 0.07;
        let d_ridge_dc = -(sharpness * 2.0) * c * ridge * energy * chladni_strength * 0.14;
        dhx += (d_ridge_dc + c_gain) * dc_dx;
        dhy += (d_ridge_dc + c_gain) * dc_dy;
        nodal = ridge;
    }

    let nx = -dhx * 1.15;
    let ny = -dhy * 1.15;
    let inv_len = 1.0 / sqrt(nx * nx + ny * ny + 1.0);
    let nvec = vec3<f32>(nx * inv_len, ny * inv_len, inv_len);

    let light_dir = vec3<f32>(-0.43, -0.58, 0.69);
    let half_vec = vec3<f32>(-0.23, -0.31, 0.92);
    let diffuse = max(dot(nvec, light_dir), 0.0);
    let slope_lit = max(diffuse - 0.56, 0.0) * (1.35 + aggr * 0.45);
    let spec = pow(max(dot(nvec, half_vec), 0.0), 12.0);

    let idle_breathe = 0.085 + 0.028 * sin(sim_time * 0.95);
    let fade = 1.0 - smoothstep(0.54, 1.0, r);
    let base_ambient = idle_breathe * (1.0 - r * 0.45);
    let chladni_glow = nodal * energy * chladni_strength * (0.44 + aggr * 0.22);
    let ripple_glow = slope_lit * (0.24 + energy * 0.58 + aggr * 0.22 + max(pointer_energy, wake_amp) * 0.38)
        + spec * (0.14 + energy * 0.42 + aggr * 0.20 + wake_amp * 0.18);

    let lum = clamp((base_ambient + chladni_glow + ripple_glow + pointer_glow) * fade, 0.0, 1.0);
    let threshold = bayer8x8(u32(gx_f), u32(gy_f));
    if (lum <= threshold) {
        return vec4<f32>(0.0);
    }

    var dither_cool = srgb_hex(124.0, 134.0, 155.0);
    var dither_highlight = srgb_hex(232.0, 237.0, 247.0);
    var dither_yell = srgb_hex(232.0, 101.0, 82.0);
    if (!dark) {
        dither_cool = srgb_hex(91.0, 102.0, 124.0);
        dither_highlight = srgb_hex(30.0, 38.0, 54.0);
        dither_yell = srgb_hex(214.0, 79.0, 61.0);
    }

    let pattern_color = sample_chladni_palette(centroid, dark);
    let pattern_tint = clamp((nodal * 0.85 + slope_lit * 0.35) * min(energy, 1.0), 0.0, 1.0);
    let base_silver = mix(dither_cool, dither_highlight, clamp(lum + pointer_glow * 0.5, 0.0, 1.0));
    let with_pattern = mix(base_silver, pattern_color, pattern_tint * 0.72);
    let yell_mix = clamp(aggr * (0.45 + 0.55 * min(nodal + spec, 1.0)), 0.0, 0.92);
    let final_rgb = mix(with_pattern, dither_yell, yell_mix);
    let alpha = clamp((0.22 + lum * 0.54 + aggr * 0.10) * fade, 0.0, 0.86);

    return rune_from_srgb(vec4<f32>(final_rgb, alpha));
}
