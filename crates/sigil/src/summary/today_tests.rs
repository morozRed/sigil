use std::cell::RefCell;

use sigil_core::{Note, Source, Store};
use sigil_index::Index;

use super::*;

fn refresh(
    paths: &Paths,
    config: &Config,
    now: &Zoned,
    publish: &impl Fn(Vec<Line>),
    ask: impl FnOnce(String, Duration) -> Result<String, String>,
) -> Result<(), String> {
    super::refresh(
        paths,
        config,
        now,
        &|published: Published| publish(published.lines),
        || false,
        |prompt, timeout| Some(ask(prompt, timeout)),
    )
}

fn setup() -> (tempfile::TempDir, Paths, Config, Zoned) {
    let home = tempfile::tempdir().unwrap();
    let config = Config {
        summary: sigil_core::config::SummaryConfig {
            agent: Some("fake".parse().unwrap()),
            ..Default::default()
        },
        ..Default::default()
    };
    let paths = Paths::new(home.path().into(), &config);
    paths.ensure().unwrap();
    let now = "2026-11-13T09:00:00+00:00[UTC]".parse().unwrap();
    (home, paths, config, now)
}

fn note(paths: &Paths, now: &Zoned, body: &str) {
    let mut note = Note::new(body, Source::Cli);
    note.created = now.timestamp();
    Store::new(paths.clone()).commit(&note).unwrap();
}

#[test]
fn a_cache_hit_skips_the_agent_and_changes_respect_the_refresh_interval() {
    let (_home, paths, config, now) = setup();
    note(&paths, &now, "The original note.");
    let lines = RefCell::new(Vec::new());
    let publish = |next| {
        lines.replace(next);
    };

    refresh(&paths, &config, &now, &publish, |prompt, timeout| {
        assert!(prompt.contains("The original note."));
        assert_eq!(timeout, Duration::from_secs(60));
        Ok("The router race is fixed.".into())
    })
    .unwrap();
    assert_eq!(*lines.borrow(), [Line::plain("The router race is fixed.")]);
    refresh(&paths, &config, &now, &publish, |_, _| panic!("cache hit")).unwrap();
    note(&paths, &now, "The second note.");
    refresh(&paths, &config, &now, &publish, |_, _| {
        panic!("inside the throttle")
    })
    .unwrap();
    assert_eq!(*lines.borrow(), [Line::plain("The router race is fixed.")]);

    let later = "2026-11-13T09:11:00+00:00[UTC]".parse().unwrap();
    refresh(&paths, &config, &later, &publish, |prompt, _| {
        assert!(prompt.contains("The second note."));
        assert_eq!(*lines.borrow(), [Line::plain("The router race is fixed.")]);
        Ok("The index is rebuilt.".into())
    })
    .unwrap();
    assert_eq!(*lines.borrow(), [Line::plain("The index is rebuilt.")]);
}

#[test]
fn no_profile_and_failed_refresh_leave_the_list_available() {
    let (_home, paths, mut config, now) = setup();
    note(&paths, &now, "Do not send this without opt-in.");
    let agent = config.summary.agent.take();
    refresh(&paths, &config, &now, &|_| {}, |_, _| {
        panic!("summary is disabled")
    })
    .unwrap();
    assert!(!paths.state.join("summary").exists());
    config.summary.agent = agent;
    let answer = refresh(&paths, &config, &now, &|_| {}, |_, _| {
        Err("provider failed".into())
    });
    assert_eq!(answer.unwrap_err(), "provider failed");
    refresh(
        &paths,
        &config,
        &now,
        &|lines| assert!(lines.is_empty()),
        |_, _| panic!("failure is throttled"),
    )
    .unwrap();
}

#[test]
fn changing_profiles_hides_the_old_summary_while_the_attempt_is_throttled() {
    let (_home, paths, mut config, now) = setup();
    note(&paths, &now, "An outcome for the first provider.");
    refresh(&paths, &config, &now, &|_| {}, |_, _| {
        Ok("The first summary.".into())
    })
    .unwrap();

    config.summary.agent = Some("other".parse().unwrap());
    let publish = |lines: Vec<Line>| {
        assert!(!lines.iter().any(|line| line.text == "The first summary."));
    };
    refresh(&paths, &config, &now, &publish, |_, _| {
        panic!("changing profiles does not bypass the interval")
    })
    .unwrap();
    let later = "2026-11-13T09:10:00+00:00[UTC]".parse().unwrap();
    let results = RefCell::new(Vec::new());
    refresh(
        &paths,
        &config,
        &later,
        &|lines| {
            publish(lines.clone());
            results.replace(lines);
        },
        |_, _| Ok("The other summary.".into()),
    )
    .unwrap();
    assert_eq!(*results.borrow(), [Line::plain("The other summary.")]);
}

#[test]
fn shutdown_does_not_wait_for_a_blocked_index_update() {
    let (_home, paths, config, _) = setup();
    drop(Index::open(&paths).unwrap());
    let mut writer = rusqlite::Connection::open(Index::file(&paths)).unwrap();
    let lock = writer
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let now = Zoned::now();
    note(&paths, &now, "A new note needs an index write.");

    let mut worker = Worker::spawn(paths.clone(), config).unwrap();
    let thread = worker.thread.take().unwrap();
    worker.requests.send(None).unwrap();
    worker
        .results
        .recv_timeout(Duration::from_secs(2))
        .expect("the worker publishes the cache before reading the index");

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
    assert!(!paths.state.join("summary").exists());
}

#[test]
fn a_swapped_config_keeps_the_worker_and_the_lines_and_naming_no_agent_stops_it() {
    let (_home, paths, config, _) = setup();
    let mut summary = TodaySummary::default();
    summary.set_config(config.clone());
    assert!(!summary.enabled(), "nothing to spawn before attach");
    summary.attach(paths, Config::default());
    assert!(!summary.enabled(), "no agent named");

    summary.set_config(config.clone());
    assert!(summary.enabled(), "naming an agent starts it");
    summary.lines = vec![Line::plain("kept")];
    let mut slower = config.clone();
    slower.summary.refresh_minutes = 99;
    summary.set_config(slower);
    assert!(summary.enabled());
    assert_eq!(summary.lines, [Line::plain("kept")]);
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
    assert!(summary.lines.is_empty());
}

#[test]
fn a_failed_summary_run_is_flagged_so_the_panel_can_say_why_it_is_empty() {
    let (_home, paths, mut config, _) = setup();
    note(&paths, &Zoned::now(), "A note to sum up.");
    config.agents.push(sigil_core::config::AgentProfile {
        id: "fake".parse().unwrap(),
        command: sigil_acp::fake_agent_path().to_path_buf(),
        args: vec!["--crash-after".into(), "0".into()],
        env: Default::default(),
        policy: Default::default(),
    });
    let mut summary = TodaySummary::default();
    summary.attach(paths, config);
    assert!(!summary.failed);
    summary.request();
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while !summary.failed {
        assert!(
            std::time::Instant::now() < deadline,
            "the failure never showed"
        );
        summary.take();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(summary.lines.is_empty());
}

#[test]
fn a_long_reply_is_cut_to_three_lines_that_keep_the_waiting_one() {
    let long = format!(
        "In sigil, the **glare** landed {}",
        "and then more words ".repeat(12)
    );
    let reply =
        format!("{long}\nSecond line.\nThird line.\nclaude-code needs one answer from you.");
    let lines = parse_lines(reply).unwrap();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].starts_with("In sigil, the **glare** landed"));
    assert!(lines[0].ends_with('…') && lines[0].chars().count() <= MAX_LINE);
    assert!(!lines[0].ends_with(" …"));
    assert_eq!(lines[1], "Second line.");
    assert_eq!(lines[2], "claude-code needs one answer from you.");
}

#[test]
fn a_cut_through_bold_drops_the_unpaired_markers() {
    let reply = format!("Fixed it, and **{} the end**.", "word ".repeat(60));
    let lines = parse_lines(reply).unwrap();
    assert!(!lines[0].contains("**"), "{}", lines[0]);
    assert!(lines[0].chars().count() <= MAX_LINE);
}

#[test]
fn a_sentence_a_little_over_the_asked_length_is_kept_whole() {
    let line = "Still open: you need to send the extension to Michael at Siemens, and you planned \
                to watch the release of the new reporting improvements.";
    assert!(line.chars().count() > 120);
    assert_eq!(parse_lines(line.to_owned()).unwrap(), [line]);
}

#[test]
fn an_empty_reply_is_still_rejected() {
    assert!(parse_lines("  \n\n".into()).is_err());
}

#[test]
fn the_summary_says_when_the_agent_wrote_it() {
    let (_home, paths, config, now) = setup();
    note(&paths, &now, "A note.");
    let seen = RefCell::new(Vec::new());
    let publish = |next: Published| seen.borrow_mut().push(next);
    let ask = |_: String, _: Duration| Some(Ok("Done.".to_owned()));
    super::refresh(&paths, &config, &now, &publish, || false, ask).unwrap();
    let last = seen.borrow().last().map(|p| p.generated.clone());
    assert_eq!(last, Some(Some("09:00".to_owned())));
    assert_eq!(
        seen.borrow()[0].generated,
        None,
        "nothing was generated before"
    );

    seen.borrow_mut().clear();
    super::refresh(&paths, &config, &now, &publish, || false, |_, _| None).unwrap();
    assert_eq!(
        seen.borrow()[0].generated.as_deref(),
        Some("09:00"),
        "the cache keeps it"
    );
}

#[test]
fn backticks_in_a_reply_are_dropped() {
    let line = Line::styled("Confirm adding `--kind` **first**.");
    assert_eq!(line.text, "Confirm adding --kind first.");
}

#[test]
fn a_cache_from_an_older_format_is_asked_for_again_inside_the_interval() {
    let (_home, paths, config, now) = setup();
    note(&paths, &now, "Send the extension to Michael.");
    let path = paths
        .state
        .join("summary")
        .join(format!("today-{}.yaml", now.date()));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let attempted = now.timestamp();
    std::fs::write(
        &path,
        format!("agent: fake\ndigest: old\nlines:\n- Cut short…\nattempted: {attempted}\ngenerated: {attempted}\n"),
    )
    .unwrap();
    let shown = RefCell::new(Vec::new());
    let publish = |lines: Vec<Line>| shown.borrow_mut().push(lines);
    let asked = RefCell::new(false);
    refresh(&paths, &config, &now, &publish, |_, _| {
        *asked.borrow_mut() = true;
        Ok("Send the extension to Michael.".into())
    })
    .unwrap();
    assert!(
        *asked.borrow(),
        "the old cache does not hold back a new summary"
    );
    assert!(
        shown
            .borrow()
            .iter()
            .flatten()
            .all(|line| line.text != "Cut short…"),
        "its lines never show"
    );
}
