use std::time::Instant;

use sigil_index::Index;

use super::*;
use crate::summary::fixtures::{capture, home};

fn config() -> Config {
    Config {
        summary: sigil_core::config::SummaryConfig {
            agent: Some("fake".parse().unwrap()),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Waits for the worker to publish, as the panel's poll would.
fn landed(summary: &mut TodaySummary) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !summary.take() {
        assert!(Instant::now() < deadline, "the worker never published");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn an_empty_notes_folder_publishes_ready_so_the_panel_stops_waiting() {
    let home = home();
    let mut summary = TodaySummary::default();
    summary.attach(home.paths.clone(), config());
    assert!(summary.published().is_none(), "nothing read yet");
    summary.request();
    landed(&mut summary);
    assert!(summary.published().is_some());
    assert!(
        !summary.ready(),
        "nothing open, so the tab opens on its list"
    );
    assert!(summary.published().unwrap().brief.is_empty());
    assert!(!summary.failed());
}

#[test]
fn a_press_without_a_summary_agent_does_nothing() {
    let home = home();
    let mut summary = TodaySummary::default();
    summary.attach(home.paths.clone(), Config::default());
    assert!(!summary.advance_now());
    assert!(!summary.rebuild_now());
    assert!(!summary.busy() && !summary.enabled());
}

#[test]
fn shutdown_does_not_wait_for_a_blocked_index_update() {
    let home = home();
    let paths = home.paths.clone();
    let dir = paths.state.join("summary");
    std::fs::create_dir_all(&dir).unwrap();
    let reduced = r#"{"format": 5, "updated": "2026-11-12T09:00:00Z", "reduced": [], "attempted": null,
        "next_thread": 1, "next_stream": 1, "focus": null, "plan": null, "streams": [], "threads": []}"#;
    std::fs::write(dir.join("state.json"), reduced).unwrap();
    drop(Index::open(&paths).unwrap());
    let mut writer = rusqlite::Connection::open(Index::file(&paths)).unwrap();
    let lock = writer
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    capture(
        &paths,
        1,
        "2026-11-12T10:00:00Z",
        "A new note needs an index write.",
    );

    let mut worker = Worker::spawn(paths.clone(), config()).unwrap();
    let thread = worker.thread.take().unwrap();
    worker.enqueue(None, RefreshMode::Throttled);
    worker
        .results
        .recv_timeout(Duration::from_secs(2))
        .expect("the worker publishes the saved state before reading the index");

    let (stopped, finished) = mpsc::channel();
    let shutting_down = std::thread::spawn(move || {
        drop(worker);
        stopped.send(()).unwrap();
    });
    let shutdown = finished.recv_timeout(Duration::from_secs(2));
    drop(lock);
    shutting_down.join().unwrap();
    thread.join().unwrap();
    shutdown.expect("worker shutdown waited for the index writer");
}

#[test]
fn a_swapped_config_keeps_the_worker_and_naming_no_agent_stops_it() {
    let home = home();
    let mut summary = TodaySummary::default();
    summary.set_config(config());
    assert!(!summary.enabled(), "nothing to spawn before attach");
    summary.attach(home.paths.clone(), Config::default());
    assert!(!summary.enabled(), "no agent named");

    summary.set_config(config());
    assert!(summary.enabled(), "naming an agent starts it");
    summary.request();
    landed(&mut summary);
    let mut slower = config();
    slower.summary.refresh_minutes = 99;
    summary.set_config(slower);
    assert!(summary.enabled());
    assert!(summary.published().is_some(), "what shows stays");
    let held = summary
        .worker
        .as_ref()
        .unwrap()
        .config
        .lock()
        .unwrap()
        .clone();
    assert_eq!(held.summary.refresh_minutes, 99);

    summary.set_config(Config::default());
    assert!(!summary.enabled());
    assert!(summary.published().is_none());
}

#[test]
fn a_closed_thread_shows_done_until_a_run_that_started_after_it_lands() {
    let home = home();
    let dir = home.paths.state.join("summary");
    std::fs::create_dir_all(&dir).unwrap();
    let saved = |updated: &str| {
        let state = format!(
            r#"{{"format": 5, "updated": "{updated}", "reduced": [], "attempted": null,
            "next_thread": 2, "next_stream": 1, "focus": null, "plan": null, "streams": [], "threads": [{{"id": 1,
            "title": "Parser docs", "status": "open", "next": null, "due": null,
            "cites": [{{"key": {{"path": "a.md"}}, "at": "{updated}", "author": "user"}}]}}]}}"#
        );
        std::fs::write(dir.join("state.json"), state).unwrap();
    };
    saved("2026-11-20T09:00:00Z");
    let mut summary = TodaySummary::default();
    summary.attach(home.paths.clone(), config());
    summary.request();
    landed(&mut summary);
    let parser = ThreadId::parse("t1").unwrap();
    summary.close_as(
        parser,
        CloseKind::Done,
        "2026-11-20T10:00:00Z".parse().unwrap(),
    );
    assert!(summary.closed(parser));
    assert_eq!(summary.close_kind(parser), Some(CloseKind::Done));

    saved("2026-11-20T09:30:00Z");
    summary.request();
    landed(&mut summary);
    assert!(summary.closed(parser), "that run started before the close");

    saved("2026-11-20T10:30:00Z");
    summary.request();
    landed(&mut summary);
    assert!(!summary.closed(parser), "a later run speaks for itself");
}

#[test]
fn waiting_requests_run_once_as_the_greatest_of_them() {
    use RefreshMode::{Advance, Rebuild, Throttled};
    for (first, second, runs) in [
        (Throttled, Advance, Advance),
        (Advance, Throttled, Advance),
        (Advance, Rebuild, Rebuild),
        (Rebuild, Throttled, Rebuild),
        (Throttled, Throttled, Throttled),
    ] {
        let mut pending = Pending::default();
        pending.push(None, first, if first == Throttled { 0 } else { 1 });
        pending.push(None, second, if second == Throttled { 0 } else { 2 });
        let req = pending.request.take().unwrap();
        assert_eq!(req.mode, runs);
        let expected_seq = if second != Throttled {
            2
        } else if first != Throttled {
            1
        } else {
            0
        };
        assert_eq!(req.manual_seq, expected_seq);
        assert!(pending.request.is_none());
    }
}

#[test]
fn manual_advance_clears_busy_and_wakes_when_done_even_with_no_new_notes() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let home = home();
    let mut summary = TodaySummary::default();
    let wakes = Arc::new(AtomicUsize::new(0));
    let seen = wakes.clone();
    summary.set_waker(Arc::new(move || {
        seen.fetch_add(1, Ordering::Relaxed);
    }));
    summary.attach(home.paths.clone(), config());
    summary.request();
    landed(&mut summary);
    let before_wakes = wakes.load(Ordering::Relaxed);

    summary.advance_now();
    let deadline = Instant::now() + Duration::from_secs(5);
    while summary.busy() || wakes.load(Ordering::Relaxed) == before_wakes {
        assert!(Instant::now() < deadline, "manual advance never settled");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!summary.busy());
    assert!(wakes.load(Ordering::Relaxed) > before_wakes);
}

#[test]
fn advance_now_asks_inside_the_throttle_and_context_blank_follows_context_md() {
    let home = home();
    let dir = home.paths.state.join("summary");
    std::fs::create_dir_all(&dir).unwrap();
    let mut summary = TodaySummary::default();
    summary.attach(home.paths.clone(), config());
    assert!(!summary.context_blank(), "not looked yet");
    summary.request();
    landed(&mut summary);
    assert!(summary.context_blank(), "no context.md");

    std::fs::write(home.paths.context_file(), super::super::CONTEXT_STARTER).unwrap();
    assert!(super::super::context_blank(&home.paths), "the starter");
    std::fs::write(home.paths.context_file(), " \n\n").unwrap();
    assert!(super::super::context_blank(&home.paths), "whitespace");
    std::fs::write(home.paths.context_file(), "- Role: engineer\n").unwrap();
    summary.advance_now();
    let deadline = Instant::now() + Duration::from_secs(5);
    while summary.context_blank() {
        assert!(Instant::now() < deadline, "the worker never looked again");
        summary.take();
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn rebuild_now_declines_while_busy_and_accepts_when_idle() {
    let home = home();
    capture(
        &home.paths,
        1,
        "2026-11-12T10:00:00Z",
        "Check rebuild acceptance while busy.",
    );
    let reply = r#"{"threads": [{"id": "+1", "title": "Rebuild check", "status": "open", "cite": ["n1"]}]}"#;
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--delay-ms\", \"300\", \"--reply\", {}]\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
        serde_json::to_string(reply).unwrap()
    );
    let config = Config::parse(&yaml).unwrap();
    let mut summary = TodaySummary::default();
    summary.attach(home.paths.clone(), config);

    assert!(summary.rebuild_now(), "idle worker accepts rebuild");
    assert!(summary.busy());
    assert!(
        !summary.rebuild_now(),
        "busy worker declines a second rebuild"
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    while summary.busy() {
        assert!(Instant::now() < deadline, "first rebuild never finished");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        summary.rebuild_now(),
        "worker accepts rebuild again once idle"
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while summary.busy() {
        assert!(Instant::now() < deadline, "second rebuild never finished");
        std::thread::sleep(Duration::from_millis(20));
    }
}
