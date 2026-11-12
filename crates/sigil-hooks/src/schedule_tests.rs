use jiff::civil::Weekday::*;
use jiff::{SignedDuration, Timestamp};

use super::*;

fn new_york() -> TimeZone {
    TimeZone::get("America/New_York").expect("tzdb has New York")
}

fn at(zoned: &str) -> Timestamp {
    zoned
        .parse::<jiff::Zoned>()
        .map(|zoned| zoned.timestamp())
        .or_else(|_| zoned.parse())
        .expect("a zoned time or an instant")
}

fn daily(time: &str) -> Schedule {
    Schedule {
        weekdays: WeekdaySet::all(),
        at: time.parse().expect("a time"),
    }
}

/// The slots a tick every 15 minutes would see, each tick asking for the slots since the last.
fn ticked(schedule: &Schedule, from: Timestamp, to: Timestamp, tz: &TimeZone) -> Vec<Slot> {
    let step = SignedDuration::from_mins(15);
    let mut slots = Vec::new();
    let mut last = from;
    while last < to {
        let next = last + step;
        slots.extend(schedule.slots_between(last, next, tz));
        last = next;
    }
    slots
}

#[test]
fn weekdays_skip_weekend() {
    let tz = new_york();
    let schedule = Schedule {
        weekdays: WeekdaySet::of([Monday, Tuesday, Wednesday, Thursday, Friday]),
        at: "08:30".parse().unwrap(),
    };
    let from = at("2026-11-06T09:00[America/New_York]");
    let to = at("2026-11-10T09:00[America/New_York]");
    assert_eq!(
        schedule.slots_between(from, to, &tz),
        [
            Slot(at("2026-11-09T08:30[America/New_York]")),
            Slot(at("2026-11-10T08:30[America/New_York]")),
        ],
        "Saturday the 7th and Sunday the 8th have no slot",
    );
    assert_eq!(
        schedule.latest_due(at("2026-11-08T12:00[America/New_York]"), &tz),
        Some(Slot(at("2026-11-06T08:30[America/New_York]"))),
        "on Sunday the latest due slot is Friday's",
    );
}

#[test]
fn dst_spring_forward_slot_runs_once() {
    let tz = new_york();
    let schedule = daily("02:30");
    let slots = ticked(
        &schedule,
        at("2026-03-08T00:00[America/New_York]"),
        at("2026-03-08T06:00[America/New_York]"),
        &tz,
    );
    assert_eq!(
        slots,
        [Slot(at("2026-03-08T07:30:00Z"))],
        "02:30 does not exist on 8 March, so its one slot is 03:30 EDT",
    );
    assert_eq!(
        schedule.latest_due(at("2026-03-08T05:00[America/New_York]"), &tz),
        Some(slots[0]),
    );
}

#[test]
fn dst_fall_back_slot_runs_once() {
    let tz = new_york();
    let schedule = daily("01:30");
    let slots = ticked(
        &schedule,
        at("2026-11-01T00:00[America/New_York]"),
        at("2026-11-01T04:00[America/New_York]"),
        &tz,
    );
    assert_eq!(
        slots,
        [Slot(at("2026-11-01T05:30:00Z"))],
        "01:30 happens twice on 1 November, and only the first, in EDT, is a slot",
    );
    assert_eq!(
        schedule.latest_due(at("2026-11-01T01:45-05:00[America/New_York]"), &tz),
        Some(slots[0]),
        "in the repeated hour the due slot is still the first 01:30",
    );
}

#[test]
fn weekdays_read_short_and_long_names() {
    let schedule: Schedule =
        serde_yaml_ng::from_str("at: '08:30'\nweekdays: [mon, friday]\n").expect("parses");
    assert_eq!(schedule.weekdays, WeekdaySet::of([Monday, Friday]));
    let empty = serde_yaml_ng::from_str::<Schedule>("at: '08:30'\nweekdays: []\n");
    assert!(empty.is_err(), "an empty list would never run");
}
