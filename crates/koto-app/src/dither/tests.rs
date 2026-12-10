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
fn pointer_click_emits_single_ripple_and_drag_builds_continuous_wake() {
    let mut field = AcousticFieldState::new();
    let config = DitherConfig::default();
    let silence = AudioTelemetry::default();
    field.set_canvas_size(960.0, 596.0);

    // Single click spawns one ripple.
    field.pointer_down_local(480.0, 290.0);
    assert_eq!(field.ripples.len(), 1);
    assert_eq!(field.wake.len(), 1);
    assert_eq!(field.wake[0].strength, 0.0);

    // Dragging across the plate grows a connected wake trail without spawning extra circular ripples.
    for step_idx in 1..=10 {
        field.step(1.0 / 60.0, silence, &config);
        field.pointer_move_local(480.0 + step_idx as f32 * 24.0, 290.0);
    }
    assert_eq!(
        field.ripples.len(),
        1,
        "dragging must not spawn additional circular ripples"
    );
    assert!(
        field.wake.len() >= 3,
        "expected connected wake trail nodes, got {}",
        field.wake.len()
    );
    assert!(field.wake[0].connected);
    assert!(field.wake.iter().all(|n| n.strength > 0.0));

    field.pointer_up_local();
    assert!(field.is_animating());

    // Starting a second stroke immediately marks a segment break so strokes never teleport-connect.
    field.pointer_down_local(300.0, 260.0);
    field.pointer_move_local(325.0, 260.0);
    assert!(field.wake[0].connected);
    assert!(
        !field.wake[1].connected,
        "expected stroke break node between separate strokes"
    );

    for _ in 0..180 {
        field.step(1.0 / 60.0, silence, &config);
    }
    assert!(
        field.wake.is_empty(),
        "expected wake to dissipate naturally"
    );
}

#[test]
fn diagonal_drag_preserves_full_stroke_span() {
    let mut field = AcousticFieldState::new();
    let config = DitherConfig::default();
    let silence = AudioTelemetry::default();
    field.set_canvas_size(960.0, 596.0);

    field.pointer_down_local(220.0, 120.0);
    for step_idx in 1..=20 {
        field.step(1.0 / 60.0, silence, &config);
        let t = step_idx as f32 / 20.0;
        field.pointer_move_local(220.0 + t * 520.0, 120.0 + t * 340.0);
    }
    let head = field.wake.front().copied().expect("head wake node");
    let tail = field.wake.back().copied().expect("tail wake node");
    let span = (head.x - tail.x).hypot(head.y - tail.y);
    assert!(
        span > 1.2,
        "expected diagonal drag to keep full start-to-cursor span (> 1.2), got {span}"
    );
    assert!(!tail.connected);
    assert!(head.connected);
}

#[test]
fn press_outside_plate_preserves_stroke_break_and_slow_hold_keeps_anchor() {
    let mut field = AcousticFieldState::new();
    let config = DitherConfig::default();
    let silence = AudioTelemetry::default();
    field.set_canvas_size(960.0, 596.0);

    // First gesture inside the plate.
    field.pointer_down_local(480.0, 290.0);
    field.pointer_move_local(650.0, 290.0);
    field.pointer_up_local();
    assert!(field.wake.front().is_some_and(|n| n.connected));

    // Second press starts outside the plate and drags onto the plate before old wake expires.
    field.pointer_down_local(60.0, 290.0);
    field.pointer_move_local(400.0, 290.0);
    field.pointer_move_local(430.0, 290.0);
    assert!(field.wake[0].connected);
    assert!(
        !field.wake[1].connected,
        "expected disconnected anchor at first plate entry after outside press"
    );
    field.pointer_up_local();

    for _ in 0..180 {
        field.step(1.0 / 60.0, silence, &config);
    }
    assert!(field.wake.is_empty());

    // Holding pointer still past WAKE_MAX_AGE_SECS (>2.75s) before moving should preserve the wake.
    field.pointer_down_local(480.0, 290.0);
    for _ in 0..180 {
        field.step(1.0 / 60.0, silence, &config);
    }
    assert!(field.wake.is_empty());
    field.pointer_move_local(520.0, 290.0);
    field.pointer_up_local();
    field.step(1.0 / 60.0, silence, &config);
    assert_eq!(field.wake.len(), 2);
    assert!(field.wake[0].connected);
    assert!(!field.wake[1].connected);

    for _ in 0..180 {
        field.step(1.0 / 60.0, silence, &config);
    }
    assert!(field.wake.is_empty());

    // Pressing, dragging, holding past WAKE_MAX_AGE_SECS so the old wake expires, then moving again
    // should still anchor at the last held position and produce a 2-node wake segment.
    field.pointer_down_local(480.0, 290.0);
    field.pointer_move_local(520.0, 290.0);
    for _ in 0..180 {
        field.step(1.0 / 60.0, silence, &config);
    }
    assert!(field.wake.is_empty());
    field.pointer_move_local(700.0, 290.0);
    field.pointer_up_local();
    field.step(1.0 / 60.0, silence, &config);
    assert_eq!(field.wake.len(), 2);
    assert!(field.wake[0].connected);
    assert!(field.wake[1].strength > 0.0);
}
