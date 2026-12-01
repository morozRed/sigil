use std::time::{Duration, Instant};

use rune::Tx;
use sigil::ui::tokens::{FIELD_LINE, FIELD_ROW, FOOT_ROW};

use super::*;

fn at(t0: Instant, secs: f32) -> Instant {
    t0 + Duration::from_secs_f32(secs)
}

#[test]
fn grow_curve_is_220ms_with_zero_overshoot() {
    let t0 = Instant::now();
    let mut fg = FieldGrow::new(t0);
    assert_eq!(fg.height(t0), FIELD_LINE);
    assert!(!fg.animating(t0));

    fg.set_target(FIELD_LINE * 3.0, t0, true);
    assert!(fg.animating(t0));
    assert_eq!(fg.height(t0), FIELD_LINE);

    let mut prev = fg.height(t0);
    for step in 1..=22 {
        let t = at(t0, step as f32 * 0.01);
        let h = fg.height(t);
        assert!(h >= prev, "monotonic grow at step {step}: {prev} -> {h}");
        assert!(
            h <= FIELD_LINE * 3.0 + 1e-4,
            "zero overshoot at step {step}: {h}"
        );
        prev = h;
    }

    assert!((fg.height(at(t0, 0.22)) - FIELD_LINE * 3.0).abs() < 1e-4);
    assert!(!fg.animating(at(t0, 0.22)));
    assert_eq!(fg.height(at(t0, 0.5)), FIELD_LINE * 3.0);
}

#[test]
fn shrink_curve_is_160ms_with_zero_overshoot() {
    let t0 = Instant::now();
    let mut fg = FieldGrow::default();
    fg.snap(FIELD_LINE * 2.0);
    assert_eq!(fg.height(t0), 48.0);

    fg.set_target(FIELD_LINE, t0, true);
    assert!(fg.animating(t0));

    let mut prev = fg.height(t0);
    for step in 1..=16 {
        let t = at(t0, step as f32 * 0.01);
        let h = fg.height(t);
        assert!(h <= prev, "monotonic shrink at step {step}: {prev} -> {h}");
        assert!(h >= FIELD_LINE - 1e-4, "zero overshoot at step {step}: {h}");
        prev = h;
    }

    assert!((fg.height(at(t0, 0.16)) - FIELD_LINE).abs() < 1e-4);
    assert!(!fg.animating(at(t0, 0.16)));
}

#[test]
fn retarget_mid_flight_is_interruptible_from_current_height() {
    let t0 = Instant::now();
    let mut fg = FieldGrow::new(t0);
    fg.set_target(72.0, t0, true);

    let mid = at(t0, 0.11);
    let mid_h = fg.height(mid);
    assert!(mid_h > 24.0 && mid_h < 72.0);

    // Duplicate target does not restart the in-flight animation.
    fg.set_target(72.0, mid, true);
    assert_eq!(fg.height(mid), mid_h);
    assert!(!fg.animating(at(t0, 0.22)));

    // Retargeting mid-flight to shrink starts from current animated height over 160 ms.
    fg.set_target(24.0, mid, true);
    assert!((fg.height(mid) - mid_h).abs() < 1e-4);
    assert!(fg.animating(at(mid, 0.15)));
    assert!(!fg.animating(at(mid, 0.16)));
    assert_eq!(fg.height(at(mid, 0.16)), 24.0);

    // Retargeting mid-flight to grow further starts from current animated height over 220 ms.
    fg.set_target(96.0, at(mid, 0.20), true);
    let t1 = at(mid, 0.28);
    let h1 = fg.height(t1);
    assert!(h1 > 24.0 && h1 < 96.0);
    fg.set_target(120.0, t1, true);
    assert!((fg.height(t1) - h1).abs() < 1e-4);
    assert!(!fg.animating(at(t1, 0.22)));
    assert_eq!(fg.height(at(t1, 0.22)), 120.0);
}

#[test]
fn five_line_cap_and_overflows() {
    let t0 = Instant::now();
    let mut fg = FieldGrow::new(t0);

    fg.observe_field(MAX_HEIGHT, true, t0, false);
    assert_eq!(fg.height(t0), 120.0);
    assert!(!fg.overflows());

    fg.observe_field(144.0, true, t0, false);
    assert_eq!(fg.height(t0), 120.0);
    assert!(fg.overflows());

    fg.observe_field(96.0, true, t0, false);
    assert_eq!(fg.height(t0), 96.0);
    assert!(!fg.overflows());

    fg.sync_text("1\n2\n3\n4\n5\n6", true, t0, false);
    assert_eq!(fg.height(t0), 120.0);
    assert!(fg.overflows());

    // Single-line modes stay at FIELD_LINE and never overflow.
    fg.sync_text("1\n2\n3", false, t0, true);
    assert_eq!(fg.height(t0), FIELD_LINE);
    assert!(!fg.overflows());
    assert!(!fg.animating(t0));
}

#[test]
fn reduced_motion_snaps_without_animating() {
    let t0 = Instant::now();
    let mut fg = FieldGrow::new(t0);
    fg.sync_text("line 1\nline 2\nline 3", true, t0, false);
    assert_eq!(fg.height(t0), 72.0);
    assert!(!fg.animating(t0));

    fg.sync_text("", true, t0, false);
    assert_eq!(fg.height(t0), 24.0);
    assert!(!fg.animating(t0));
}

#[test]
fn constant_total_height_math_and_lifted_threshold() {
    let t0 = Instant::now();
    let mut fg = FieldGrow::new(t0);
    let natural_below = 166.0;
    fg.observe_below(natural_below);
    assert_eq!(fg.natural_below_h(), natural_below);

    let baseline = FIELD_ROW + natural_below + FOOT_ROW;
    assert_eq!(baseline, 258.0);
    assert!(!fg.lifted(t0));

    fg.set_target(MAX_HEIGHT, t0, true);
    for step in 0..=22 {
        let t = at(t0, step as f32 * 0.01);
        let extra = fg.extra(t);
        let field_row_h = FIELD_ROW + extra;
        let below_clip_h = (fg.natural_below_h() - extra).max(0.0);
        let total = field_row_h + below_clip_h + FOOT_ROW;
        assert!(
            (total - baseline).abs() < 1e-4,
            "step {step}: total {total} != {baseline}"
        );
        assert_eq!(fg.lifted(t), extra > 0.5);
    }
}

#[test]
fn tick_wakes_while_animating_and_stops_when_settled() {
    let t0 = Instant::now();
    let mut fg = FieldGrow::new(t0);
    let mut tx = Tx::default();
    assert!(!fg.tick(t0, &mut tx));

    fg.set_target(48.0, t0, true);
    let mut tx = Tx::default();
    assert!(fg.tick(at(t0, 0.1), &mut tx));
    assert!(fg.animating(at(t0, 0.1)));

    let mut tx = Tx::default();
    assert!(fg.tick(at(t0, 0.22), &mut tx));
    assert!(!fg.animating(at(t0, 0.22)));

    let mut tx = Tx::default();
    assert!(!fg.tick(at(t0, 0.25), &mut tx));
}
