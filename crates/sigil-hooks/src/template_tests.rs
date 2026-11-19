use super::*;

#[test]
fn yesterday_spans_local_midnight() {
    let now: Zoned = "2026-11-04T08:30[Europe/Madrid]".parse().unwrap();
    let (start, end) = window(&now).unwrap();
    assert_eq!(start.to_string(), "2026-11-02T23:00:00Z");
    assert_eq!(end.to_string(), "2026-11-03T23:00:00Z");
}

#[test]
fn monday_standup_covers_friday_to_sunday_across_dst() {
    let now: Zoned = "2026-11-02T08:30[America/New_York]".parse().unwrap();
    let (start, end) = window(&now).unwrap();
    assert_eq!(start.to_string(), "2026-10-30T04:00:00Z");
    assert_eq!(end.to_string(), "2026-11-02T05:00:00Z");
}
