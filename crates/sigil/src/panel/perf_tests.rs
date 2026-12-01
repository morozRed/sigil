use super::*;

fn perf() -> (Perf, PathBuf) {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("sigil-perf-{}-{id}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&path);
    (Perf::writing_to(path.clone()), path)
}

fn at(t: Instant) -> Drawn {
    Drawn {
        at: t,
        started: None,
        update_ms: None,
        encode_ms: None,
        refresh_hz: None,
    }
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
    perf.drawn(at(t0));
    perf.summoned(t0);
    perf.drawn(at(t0 + Duration::from_millis(4)));
    perf.drawn(at(t0 + Duration::from_millis(20)));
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
    perf.drawn(at(t0));
    perf.key(Some(t0 + Duration::from_millis(500)));
    perf.drawn(at(t0 + Duration::from_millis(506)));
    assert_eq!(
        lines(&path).last().map(String::as_str),
        Some(r#"{"metric":"key_to_encode_ms","ms":6.000,"since_summon_ms":500.000}"#)
    );
}

fn key_frame_lines(path: &PathBuf) -> Vec<String> {
    lines(path)
        .into_iter()
        .filter(|l| l.contains(r#""metric":"key_frame""#))
        .collect()
}

fn measured(t0: Instant, refresh_hz: Option<f64>) -> Drawn {
    Drawn {
        started: Some(t0 + Duration::from_millis(504)),
        update_ms: Some(0.25),
        encode_ms: Some(0.5),
        refresh_hz,
        ..at(t0 + Duration::from_millis(505))
    }
}

#[test]
fn a_key_frame_writes_its_update_encode_sum_refresh_and_the_keys_wait_for_the_frame_start() {
    let (perf, path) = perf();
    let t0 = Instant::now();
    perf.summoned(t0);
    perf.key(Some(t0 + Duration::from_millis(500)));
    perf.drawn(measured(t0, Some(120.0)));
    assert_eq!(
        key_frame_lines(&path),
        [
            r#"{"metric":"key_frame","update_ms":0.250,"encode_ms":0.500,"work_ms":0.750,"refresh_hz":120.000,"key_wait_ms":4.000,"keys":1}"#
        ]
    );
    assert!(lines(&path).iter().any(|l| l.contains("key_to_encode_ms")));
}

#[test]
fn a_frame_with_several_keys_writes_one_line_and_waits_from_the_oldest() {
    let (perf, path) = perf();
    let t0 = Instant::now();
    perf.summoned(t0);
    perf.key(Some(t0 + Duration::from_millis(502)));
    perf.key(Some(t0 + Duration::from_millis(500)));
    perf.drawn(measured(t0, Some(120.0)));
    let written = key_frame_lines(&path);
    assert_eq!(written.len(), 1);
    assert!(
        written[0].ends_with(r#""key_wait_ms":4.000,"keys":2}"#),
        "{written:?}"
    );
}

#[test]
fn a_frame_without_a_key_writes_no_key_frame_line() {
    let (perf, path) = perf();
    let t0 = Instant::now();
    perf.summoned(t0);
    perf.drawn(measured(t0, Some(120.0)));
    perf.drawn(measured(t0, Some(120.0)));
    assert_eq!(key_frame_lines(&path), Vec::<String>::new());
}

#[test]
fn a_key_without_an_input_time_still_makes_a_key_frame_with_a_null_wait() {
    let (perf, path) = perf();
    let t0 = Instant::now();
    perf.summoned(t0);
    perf.key(None);
    perf.drawn(measured(t0, Some(120.0)));
    assert_eq!(
        key_frame_lines(&path),
        [
            r#"{"metric":"key_frame","update_ms":0.250,"encode_ms":0.500,"work_ms":0.750,"refresh_hz":120.000,"key_wait_ms":null,"keys":1}"#
        ]
    );
    assert!(!lines(&path).iter().any(|l| l.contains("key_to_encode_ms")));
}

#[test]
fn a_missing_refresh_rate_is_null_and_not_a_guess() {
    let (perf, path) = perf();
    let t0 = Instant::now();
    perf.summoned(t0);
    perf.key(Some(t0 + Duration::from_millis(500)));
    perf.drawn(measured(t0, None));
    let written = key_frame_lines(&path);
    assert_eq!(written.len(), 1);
    assert!(written[0].contains(r#""refresh_hz":null,"#), "{written:?}");
}

#[test]
fn a_frame_report_without_timings_writes_nulls_for_them() {
    let (perf, path) = perf();
    let t0 = Instant::now();
    perf.summoned(t0);
    perf.key(Some(t0 + Duration::from_millis(500)));
    perf.drawn(at(t0 + Duration::from_millis(505)));
    assert_eq!(
        key_frame_lines(&path),
        [
            r#"{"metric":"key_frame","update_ms":null,"encode_ms":null,"work_ms":null,"refresh_hz":null,"key_wait_ms":null,"keys":1}"#
        ]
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

#[test]
fn a_perf_file_that_cannot_be_opened_is_dropped_and_the_panel_keeps_going() {
    let dir = std::env::temp_dir().join(format!("sigil-perf-dir-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let perf = Perf::writing_to(dir.clone());
    perf.summoned(Instant::now());
    perf.key(None);
    perf.draft_durable(Duration::from_millis(3));
    perf.draft_durable(Duration::from_millis(3));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_read_only_perf_file_is_dropped_and_the_panel_keeps_going() {
    use std::os::unix::fs::PermissionsExt;
    let (perf, path) = perf();
    std::fs::write(&path, "").expect("file");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).expect("mode");
    if std::fs::OpenOptions::new().append(true).open(&path).is_ok() {
        return;
    }
    perf.draft_durable(Duration::from_millis(3));
    perf.draft_durable(Duration::from_millis(3));
    assert_eq!(lines(&path), Vec::<String>::new());
    let _ = std::fs::remove_file(&path);
}

#[derive(Clone, Default)]
struct Calls(Arc<Mutex<Vec<Vec<u8>>>>);

struct Recorder {
    calls: Calls,
    fail_after: Option<usize>,
}

impl Write for Recorder {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut calls = self.calls.0.lock().expect("calls");
        calls.push(buf.to_vec());
        if self.fail_after.is_some_and(|n| calls.len() > n) {
            return Err(std::io::Error::other("disk full"));
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn recording(fail_after: Option<usize>) -> (Perf, Calls) {
    let calls = Calls::default();
    let sink = Sink::Open(Box::new(Recorder {
        calls: calls.clone(),
        fail_after,
    }));
    (Perf::with_sink(sink), calls)
}

#[test]
fn each_line_reaches_the_file_in_one_write_with_its_newline() {
    let (perf, calls) = recording(None);
    perf.draft_durable(Duration::from_millis(3));
    perf.draft_durable(Duration::from_millis(4));
    let calls = calls.0.lock().expect("calls");
    assert_eq!(calls.len(), 2);
    for call in calls.iter() {
        let text = String::from_utf8_lossy(call);
        assert!(
            text.ends_with("}\n") && text.matches('\n').count() == 1,
            "{text:?}"
        );
    }
}

#[test]
fn a_failed_write_drops_perf_for_the_session() {
    let (perf, calls) = recording(Some(1));
    perf.draft_durable(Duration::from_millis(1));
    perf.draft_durable(Duration::from_millis(2));
    perf.draft_durable(Duration::from_millis(3));
    perf.draft_durable(Duration::from_millis(4));
    assert_eq!(calls.0.lock().expect("calls").len(), 2);
}
