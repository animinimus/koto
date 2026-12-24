use super::{AcousticFieldState, AudioTelemetry, BAYER_8X8, DitherConfig};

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
        field.energy > 0.5,
        "expected active energy during speech, got {}",
        field.energy
    );

    let silence = AudioTelemetry {
        onset_count: 1,
        ..AudioTelemetry::default()
    };
    for _ in 0..240 {
        field.step(1.0 / 60.0, silence, &config);
    }
    assert!(
        field.energy < 0.02,
        "expected field to settle to calm stillness, got {}",
        field.energy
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
        peak > 0.15 && peak < 0.35,
        "expected calm outward surge in (0.15, 0.35), got {peak}"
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
        if trough < -0.15 {
            bounce = bounce.max(field.parting);
        }
    }
    assert!(
        trough < -0.14 && trough > -0.35,
        "expected calm inward puddle drift in (-0.35, -0.14) on close, got {trough}"
    );
    assert!(
        bounce > 0.01,
        "expected subtle puddle rebound > 0.01 after drift, got {bounce}"
    );
    assert!(
        field.parting.abs() < 0.02,
        "expected reclaim pulse to settle back to equilibrium, got {}",
        field.parting
    );
}

#[test]
fn pointer_click_radiates_symmetric_fluid_ripple_and_settles() {
    let mut field = AcousticFieldState::new();
    let config = DitherConfig::default();
    let silence = AudioTelemetry::default();
    field.set_canvas_size(960.0, 596.0);

    // Single click disturbs the fluid grid itself rather than spawning an analytical ripple ring.
    field.pointer_down_local(480.0, 286.0);
    assert!(field.ripples.is_empty());
    assert!(field.fluid.is_active());
    assert!(field.fluid.max_energy_near(0.0, 0.0, 0.08) > 0.05);

    field.pointer_up_local();
    for _ in 0..24 {
        field.step(1.0 / 60.0, silence, &config);
    }
    // Wavefront should propagate symmetrically outward along +x and -x.
    let east = field.fluid.max_energy_near(0.30, 0.0, 0.12);
    let west = field.fluid.max_energy_near(-0.30, 0.0, 0.12);
    assert!(east > 0.005, "expected outward +x ripple, got {east}");
    assert!(
        (east - west).abs() < 0.003,
        "expected isotropic circular propagation (east={east}, west={west})"
    );

    // Viscous damping + absorbing rim settle back to mirror calm.
    for _ in 0..300 {
        field.step(1.0 / 60.0, silence, &config);
    }
    assert!(
        !field.fluid.is_active(),
        "expected fluid wave grid to settle back to equilibrium"
    );
}

#[test]
fn zigzag_drag_leaves_independent_wakes_along_every_leg() {
    let mut field = AcousticFieldState::new();
    let config = DitherConfig::default();
    let silence = AudioTelemetry::default();
    field.set_canvas_size(960.0, 596.0);

    // Drag a sharp zigzag: start left -> bottom-right corner -> bottom-left corner -> top-right.
    let waypoints = [
        (360.0_f32, 220.0_f32),
        (520.0, 320.0),
        (380.0, 380.0),
        (580.0, 240.0),
    ];
    field.pointer_down_local(waypoints[0].0, waypoints[0].1);
    for pair in waypoints.windows(2) {
        for s in 1..=5 {
            let t = s as f32 / 5.0;
            let x = pair[0].0 + (pair[1].0 - pair[0].0) * t;
            let y = pair[0].1 + (pair[1].1 - pair[0].1) * t;
            field.step(1.0 / 60.0, silence, &config);
            field.pointer_move_local(x, y);
        }
    }
    field.pointer_up_local();

    assert!(
        field.ripples.is_empty(),
        "dragging must propagate waves through the fluid grid without analytical shock rings"
    );
    // Midpoint of leg 1 (~(440, 270)) and corner 1 (~(520, 320)) must retain real waves after turning.
    let (leg1_x, leg1_y) = field.local_to_plate(440.0, 270.0).unwrap();
    let (corner1_x, corner1_y) = field.local_to_plate(520.0, 320.0).unwrap();
    let (leg3_x, leg3_y) = field.local_to_plate(580.0, 240.0).unwrap();
    assert!(
        field.fluid.max_energy_near(leg1_x, leg1_y, 0.12) > 0.01,
        "expected leg 1 wake to remain intact after sharp zigzag turns"
    );
    assert!(
        field.fluid.max_energy_near(corner1_x, corner1_y, 0.12) > 0.01,
        "expected corner 1 vertex to retain its wake without pivoting away"
    );
    assert!(
        field.fluid.max_energy_near(leg3_x, leg3_y, 0.12) > 0.01,
        "expected final leg wake near cursor"
    );
}

#[test]
fn pointer_exit_and_reentry_does_not_bridge_across_plate() {
    let mut field = AcousticFieldState::new();
    let config = DitherConfig::default();
    let silence = AudioTelemetry::default();
    field.set_canvas_size(960.0, 596.0);

    // Drag off the left rim, jump across outside, then re-enter on the right side.
    field.pointer_down_local(270.0, 286.0);
    field.pointer_move_local(220.0, 286.0);
    field.pointer_move_local(40.0, 286.0); // off-plate
    field.pointer_move_local(720.0, 286.0); // opposite side inside plate
    field.pointer_up_local();
    field.step(1.0 / 60.0, silence, &config);

    // Plate center (0, 0) must remain calm since no path was dragged across it.
    assert!(
        field.fluid.max_energy_near(0.0, 0.0, 0.14) < 1e-4,
        "expected no wake bridge across center after off-plate jump"
    );
}
