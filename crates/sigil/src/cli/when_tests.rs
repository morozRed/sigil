use jiff::Zoned;

use super::when;

fn at(text: &str, day_end: bool) -> Result<String, String> {
    let now: Zoned = "2026-11-18T15:30:00-06:00[America/Chicago]"
        .parse()
        .unwrap();
    when(text, &now, day_end).map(|t| t.to_string())
}

#[test]
fn day_words_name_local_midnight() {
    assert_eq!(at("today", false).unwrap(), "2026-11-18T06:00:00Z");
    assert_eq!(at("today", true).unwrap(), "2026-11-19T06:00:00Z");
    assert_eq!(at(" yesterday ", false).unwrap(), "2026-11-17T06:00:00Z");
}

/// Chicago leaves daylight saving at 02:00 on 1 Nov 2026, so that day starts at -05:00 and
/// the next at -06:00.
#[test]
fn dates_follow_the_zone_across_a_clock_change() {
    assert_eq!(at("2026-11-01", false).unwrap(), "2026-11-01T05:00:00Z");
    assert_eq!(at("2026-11-01", true).unwrap(), "2026-11-02T06:00:00Z");
}

#[test]
fn spans_count_back_from_now_either_way() {
    assert_eq!(at("90m", false).unwrap(), "2026-11-18T20:00:00Z");
    assert_eq!(at("3h", false).unwrap(), "2026-11-18T18:30:00Z");
    assert_eq!(at("2d", true).unwrap(), "2026-11-16T21:30:00Z");
    assert_eq!(at("1w", false).unwrap(), "2026-11-11T21:30:00Z");
}

#[test]
fn rfc3339_times_pass_through() {
    let time = at("2026-11-18T10:00:00+01:00", false).unwrap();
    assert_eq!(time, "2026-11-18T09:00:00Z");
}

#[test]
fn anything_else_is_refused() {
    for bad in [
        "",
        "soon",
        "3y",
        "d",
        "-2d",
        "2026-13-01",
        "2026-11-18T10:00:00",
    ] {
        assert!(at(bad, false).is_err(), "{bad:?}");
    }
}
