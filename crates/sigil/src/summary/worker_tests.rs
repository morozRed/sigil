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
    assert!(summary.published().unwrap().sections.is_empty());
    assert!(!summary.failed());
}

/// The fake ACP agent as the summary agent, slow enough that a run can be seen in flight. Each
/// prompt it gets is a line of `record`.
fn slow_fake(record: &std::path::Path) -> Config {
    let reply =
        r#"{"threads": [{"id": "+1", "title": "Router race", "status": "open", "cite": ["n1"]}]}"#;
    Config::parse(&format!(
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--delay-ms\", \"400\", \"--record\", {:?}, \"--reply\", {}]\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
        record.display().to_string(),
        serde_json::to_string(reply).unwrap(),
    ))
    .unwrap()
}

fn prompts(record: &std::path::Path) -> usize {
    std::fs::read_to_string(record)
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains("session/prompt"))
        .count()
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn refresh_now_skips_the_throttle_is_busy_meanwhile_and_is_not_doubled() {
    let home = home();
    let record = home.paths.state.join("acp.jsonl");
    let mut summary = TodaySummary::default();
    summary.attach(home.paths.clone(), slow_fake(&record));
    assert!(!summary.busy());
    capture(
        &home.paths,
        1,
        "2026-11-12T09:00:00Z",
        "The router race is back.",
    );
    summary.request();
    wait_for("the first run asks", || summary.busy());
    wait_for("the first run ends", || !summary.busy());
    assert_eq!(prompts(&record), 1);

    capture(
        &home.paths,
        2,
        "2026-11-12T09:30:00Z",
        "Still on the router race.",
    );
    summary.request();
    std::thread::sleep(Duration::from_millis(300));
    assert!(!summary.busy());
    assert_eq!(
        prompts(&record),
        1,
        "a summon inside the throttle asks nothing"
    );

    summary.refresh_now();
    wait_for("the forced run asks", || summary.busy());
    summary.refresh_now();
    wait_for("the forced run ends", || !summary.busy());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        prompts(&record),
        2,
        "a press while it runs is not a second run"
    );
    landed(&mut summary);
}

#[test]
fn refresh_now_without_a_summary_agent_does_nothing() {
    let home = home();
    let mut summary = TodaySummary::default();
    summary.attach(home.paths.clone(), Config::default());
    summary.refresh_now();
    assert!(!summary.busy() && !summary.enabled());
}

#[test]
fn shutdown_does_not_wait_for_a_blocked_index_update() {
    let home = home();
    let paths = home.paths.clone();
    let dir = paths.state.join("summary");
    std::fs::create_dir_all(&dir).unwrap();
    let reduced = r#"{"format": 2, "updated": "2026-11-12T09:00:00Z", "reduced": [], "attempted": null,
        "next_thread": 1, "focus": null, "plan": null, "threads": []}"#;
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
    worker.requests.send(None).unwrap();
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
