use super::*;

fn at(start: Instant, seconds: f32) -> Instant {
    start + Duration::from_secs_f32(seconds)
}

#[test]
fn a_rested_star_asks_for_nothing() {
    let mut spin = Spin::default();
    let now = Instant::now();
    assert!(!spin.update(false, now));
    assert_eq!(spin.turn(now), 0.0);
}

#[test]
fn work_turns_the_star_a_sixth_at_a_time() {
    let start = Instant::now();
    let mut spin = Spin::default();
    assert!(spin.update(true, start));
    assert_eq!(spin.turn(start), 0.0);
    let midway = spin.turn(at(start, STEP / 2.0));
    assert!(midway > 0.0 && midway < 1.0 / ARMS, "{midway}");
    let rest = spin.turn(at(start, STEP + REST / 2.0));
    assert!((rest - 1.0 / ARMS).abs() < 1e-4, "{rest}");
    let second = spin.turn(at(start, 2.0 * (STEP + REST) - REST / 2.0));
    assert!((second - 2.0 / ARMS).abs() < 1e-4, "{second}");
}

#[test]
fn a_star_that_stops_finishes_its_sixth_first() {
    let start = Instant::now();
    let mut spin = Spin::default();
    spin.update(true, start);
    let mid = at(start, STEP / 2.0);
    assert!(spin.update(false, mid), "keeps turning to the next rest");
    assert!(spin.turn(mid) > 0.0);
    let landed = at(start, STEP + REST / 2.0);
    assert!(spin.update(false, landed), "draws the landed frame");
    assert_eq!(spin.turn(landed), 0.0, "at rest it is the star unturned");
    assert!(!spin.update(false, at(start, 5.0)));
}
