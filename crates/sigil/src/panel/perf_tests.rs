use super::*;

fn perf() -> (Perf, PathBuf) {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("sigil-perf-{}-{id}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&path);
    (Perf::writing_to(path.clone()), path)
}

fn lines(path: &PathBuf) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_first_drawn_frame_after_a_summon_is_measured_once() {
    let (perf, path) = perf();
    let t0 = Instant::now();
    perf.drawn(t0);
    perf.summoned(t0);
    perf.drawn(t0 + Duration::from_millis(4));
    perf.drawn(t0 + Duration::from_millis(20));
    assert_eq!(
        lines(&path),
        [r#"{"metric":"summon_to_drawn_ms","ms":4.000}"#]
    );
}

#[test]
fn a_key_is_measured_to_the_next_drawn_frame_with_its_time_since_the_summon() {
    let (perf, path) = perf();
    let t0 = Instant::now();
    perf.summoned(t0);
    perf.drawn(t0);
    perf.key(Some(t0 + Duration::from_millis(500)));
    perf.drawn(t0 + Duration::from_millis(506));
    assert_eq!(
        lines(&path).last().map(String::as_str),
        Some(r#"{"metric":"key_to_encode_ms","ms":6.000,"since_summon_ms":500.000}"#)
    );
}

#[test]
fn only_the_first_key_after_a_summon_reports_its_arrival() {
    let (perf, path) = perf();
    perf.summoned(Instant::now());
    perf.key(None);
    perf.key(None);
    let arrivals = lines(&path)
        .iter()
        .filter(|l| l.contains("first_key_arrival_ms"))
        .count();
    assert_eq!(arrivals, 1);
}

#[test]
fn a_draft_going_durable_is_reported() {
    let (perf, path) = perf();
    perf.draft_durable(Duration::from_millis(3));
    let written = lines(&path);
    assert_eq!(written.len(), 1);
    assert!(
        written[0].starts_with(r#"{"metric":"draft_durable_ms","ms":3.000,"after_last_key_ms":"#)
    );
}
