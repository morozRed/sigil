use super::*;

fn at(start: Instant, seconds: f32) -> Instant {
    start + Duration::from_secs_f32(seconds)
}

#[test]
fn a_rested_star_asks_for_nothing() {
    let mut spin = Spin::default();
    let now = Instant::now();
    assert_eq!(
        spin.update(false, true, now),
        SpinStep {
            redraw: false,
            wake: None
        }
    );
    assert_eq!(spin.turn(now), 0.0);
    assert!(!spin.static_filled());
}

#[test]
fn work_turns_the_star_a_sixth_at_a_time() {
    let start = Instant::now();
    let mut spin = Spin::default();
    assert_eq!(
        spin.update(true, true, start),
        SpinStep {
            redraw: true,
            wake: Some(FRAME)
        }
    );
    assert_eq!(spin.turn(start), 0.0);
    let midway = spin.turn(at(start, STEP / 2.0));
    assert!(midway > 0.0 && midway < 1.0 / ARMS, "{midway}");
    let rest = spin.turn(at(start, STEP + REST / 2.0));
    assert!((rest - 1.0 / ARMS).abs() < 1e-4, "{rest}");
    let second = spin.turn(at(start, 2.0 * (STEP + REST) - REST / 2.0));
    assert!((second - 2.0 / ARMS).abs() < 1e-4, "{second}");
}

#[test]
fn a_star_that_stops_finishes_its_sixth_first_and_stops_waking() {
    let start = Instant::now();
    let mut spin = Spin::default();
    spin.update(true, true, start);
    let mid = at(start, STEP / 2.0);
    assert_eq!(
        spin.update(false, true, mid),
        SpinStep {
            redraw: true,
            wake: Some(FRAME)
        },
        "keeps turning to the next rest"
    );
    assert!(spin.turn(mid) > 0.0);
    let landed = at(start, STEP + REST / 2.0);
    assert_eq!(
        spin.update(false, true, landed),
        SpinStep {
            redraw: true,
            wake: None
        },
        "draws the landed frame and asks for no more wakes"
    );
    assert_eq!(spin.turn(landed), 0.0, "at rest it is the star unturned");
    assert_eq!(
        spin.update(false, true, at(start, 5.0)),
        SpinStep {
            redraw: false,
            wake: None
        }
    );
}

#[test]
fn nudge_acknowledges_with_one_step_even_when_never_busy() {
    let start = Instant::now();
    let mut spin = Spin::default();
    assert_eq!(spin.nudge(start, true), Some(FRAME));
    let mid = at(start, STEP / 2.0);
    let step = spin.update(false, true, mid);
    assert_eq!(
        step,
        SpinStep {
            redraw: true,
            wake: Some(FRAME)
        }
    );
    assert!(spin.turn(mid) > 0.0 && spin.turn(mid) < 1.0 / ARMS);
    let landed = at(start, STEP + 0.01);
    assert_eq!(
        spin.update(false, true, landed),
        SpinStep {
            redraw: true,
            wake: None
        }
    );
    assert_eq!(spin.turn(landed), 0.0);
}

#[test]
fn nudge_continues_seamlessly_while_busy() {
    let start = Instant::now();
    let mut spin = Spin::default();
    assert_eq!(spin.nudge(start, true), Some(FRAME));
    let rest = at(start, STEP + REST / 2.0);
    let entered_rest = spin.update(true, true, rest);
    assert!(entered_rest.redraw, "draws the landed rest frame once");
    assert!(
        entered_rest.wake.is_some_and(|w| w > FRAME),
        "waits for the rest beat instead of polling every frame: {:?}",
        entered_rest.wake
    );
    let still_resting = spin.update(true, true, at(start, STEP + REST * 0.75));
    assert!(
        !still_resting.redraw,
        "does not redraw while stationary during the rest beat"
    );
    let second_mid = at(start, STEP + REST + STEP / 2.0);
    assert_eq!(
        spin.update(true, true, second_mid),
        SpinStep {
            redraw: true,
            wake: Some(FRAME)
        }
    );
    assert!(spin.turn(second_mid) > 1.0 / ARMS);
}

#[test]
fn reduce_motion_uses_static_feedback_with_no_rotation_or_frame_polling() {
    let start = Instant::now();
    let mut spin = Spin::default();
    assert_eq!(spin.nudge(start, false), Some(STATIC_ACK));
    assert_eq!(spin.turn(at(start, STEP / 2.0)), 0.0);
    assert!(spin.static_filled());

    // Mid-acknowledgement: stays filled, schedules only the remaining one-shot wake.
    let mid = at(start, STEP / 2.0);
    let step = spin.update(false, false, mid);
    assert!(!step.redraw);
    assert!(step.wake.is_some_and(|w| w > FRAME));
    assert!(spin.static_filled());

    // Once acknowledgement expires while idle, clears with no further wakeups.
    let after = at(start, STEP + 0.01);
    assert_eq!(
        spin.update(false, false, after),
        SpinStep {
            redraw: true,
            wake: None
        }
    );
    assert!(!spin.static_filled());

    // While busy under Reduce Motion, stays statically filled with no wake polling.
    assert_eq!(
        spin.update(true, false, at(start, 2.0)),
        SpinStep {
            redraw: true,
            wake: None
        }
    );
    assert!(spin.static_filled());
    assert_eq!(spin.turn(at(start, 2.3)), 0.0);
    assert_eq!(
        spin.update(true, false, at(start, 2.3)),
        SpinStep {
            redraw: false,
            wake: None
        }
    );
    assert_eq!(
        spin.update(false, false, at(start, 3.0)),
        SpinStep {
            redraw: true,
            wake: None
        }
    );
    assert!(!spin.static_filled());
}

#[test]
fn stop_clears_spin_and_static_feedback() {
    let start = Instant::now();
    let mut spin = Spin::default();
    spin.nudge(start, true);
    assert!(spin.stop());
    assert_eq!(spin.turn(at(start, 0.2)), 0.0);
    assert!(!spin.stop());

    spin.nudge(start, false);
    assert!(spin.static_filled());
    assert!(spin.stop());
    assert!(!spin.static_filled());
}
