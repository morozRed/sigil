use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use serde_yaml_ng::Value as Yaml;
use sigil_acp::{
    Activity, Ask, Attached, Event, Finished, Launch, Outcome, ReadGauge, StopReason, Transcript,
    Verdict,
};
use sigil_core::config::{PermissionPolicy, Tuning};
use sigil_core::{Config, Note, NoteKind, Parsed, Paths, Source, Store};
use tokio::sync::Notify;

/// What each adapter is sent, and how large catalogs are read.
#[path = "client_tests/adapters.rs"]
mod adapters;

struct Home {
    _dir: tempfile::TempDir,
    paths: Paths,
    cwd: PathBuf,
    outside: PathBuf,
}

fn home() -> Home {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().join("home"), &Config::default());
    paths.ensure().unwrap();
    let cwd = dir.path().join("cwd");
    let outside = dir.path().join("outside");
    std::fs::create_dir(&cwd).unwrap();
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(cwd.join("seed.txt"), "seed in the cwd").unwrap();
    std::fs::write(outside.join("secret.txt"), "outside secret").unwrap();
    Home {
        _dir: dir,
        paths,
        cwd,
        outside,
    }
}

fn fake(args: &[&str]) -> Launch {
    Launch {
        agent: "fake".parse().unwrap(),
        command: env!("CARGO_BIN_EXE_fake_agent").into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        env: BTreeMap::new(),
        policy: PermissionPolicy::NotesAndCwd,
    }
}

fn named(agent: &str, args: &[&str]) -> Launch {
    Launch {
        agent: agent.parse().unwrap(),
        ..fake(args)
    }
}

/// The `[configId, value]` of every `session/set_config_option` the agent heard.
fn switches(record: &Path) -> Vec<Value> {
    std::fs::read_to_string(record)
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|m| m["method"] == "session/set_config_option")
        .map(|m| json!([m["params"]["configId"], m["params"]["value"]]))
        .collect()
}

enum Stop {
    Never,
    OnFirstText,
}

fn question(home: &Home) -> Ask {
    Ask::new("ping", &home.cwd).unwrap()
}

fn ask(home: &Home, launch: &Launch, attach: Option<Attached>) -> (Finished, Vec<String>) {
    let mut question = question(home);
    if let Some(note) = attach {
        question = question.attach(note).unwrap();
    }
    run(home, launch, question, Stop::Never)
}

fn run(home: &Home, launch: &Launch, question: Ask, when: Stop) -> (Finished, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let first_text = Arc::new(Notify::new());
    let on_first_text = first_text.clone();
    let stop = async move {
        match when {
            Stop::Never => std::future::pending().await,
            Stop::OnFirstText => first_text.notified().await,
        }
    };
    let on_event = move |event: Event| {
        let line = match event {
            Event::Text(text) => {
                on_first_text.notify_one();
                format!("text {text}")
            }
            Event::Activity(entry) => format!("activity {entry:?}"),
        };
        sink.lock().unwrap().push(line);
    };
    let finished = sigil_acp::ask(&home.paths, launch, question, on_event, stop).unwrap();
    let seen = seen.lock().unwrap().clone();
    (finished, seen)
}

fn saved(finished: &Finished) -> Note {
    let path = finished.path.as_ref().expect("a saved transcript");
    let text = std::fs::read_to_string(path).unwrap();
    match sigil_core::frontmatter::parse(path, &text).unwrap() {
        Parsed::Note(note) => *note,
        other => panic!("the transcript is not a note: {other:?}"),
    }
}

fn extra<'a>(note: &'a Note, key: &str) -> Option<&'a str> {
    note.extra.get(Yaml::from(key)).and_then(Yaml::as_str)
}

fn recorded(path: &Path, method: &str) -> Value {
    let log = std::fs::read_to_string(path).unwrap();
    log.lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|message| message["method"] == method)
        .unwrap_or_else(|| panic!("the agent never got {method}"))
}

/// What the agent asked for, without `Killed`. That entry records only that the agent was slow to
/// exit after its input closed, more than `EXIT_GRACE`, which a loaded machine can cause for an
/// agent that behaved. Tests of reads, permissions and writes are not about it.
fn asked(finished: &Finished) -> Vec<&Activity> {
    let activity = &finished.session.activity;
    activity
        .iter()
        .filter(|a| **a != Activity::Killed)
        .collect()
}

/// The fake's session id is `fake-<pid>-<nanos>`.
fn fake_pid(finished: &Finished) -> i32 {
    let id = finished.session.session.as_str();
    id.split('-').nth(1).unwrap().parse().unwrap()
}

fn gone(pid: i32) -> bool {
    gone_within(pid, Duration::from_secs(2))
}

/// The agent leads its own process group, so its pid is also its group id.
fn group_gone(pid: i32) -> bool {
    gone_within(-pid, Duration::from_secs(2))
}

/// `kill(target, 0)` finds a process, or with a negative id every member of a group.
fn gone_within(target: i32, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    // SAFETY: signal 0 only checks that the process or group exists.
    while unsafe { libc::kill(target, 0) } == 0 {
        if Instant::now() > deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

/// Resolves once the agent has logged `session/prompt`, so a stop after it always lands on a
/// turn that is under way, however long a loaded machine took to spawn and handshake. It gives
/// up after a minute and lets the turn's own error fail the test.
async fn agent_got_prompt(record: &Path) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        let log = std::fs::read_to_string(record).unwrap_or_default();
        if log.contains("\"session/prompt\"") {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[test]
fn streams_chunks_in_order() {
    let home = home();
    let (finished, seen) = ask(&home, &fake(&["--updates", "300"]), None);

    let expected: Vec<String> = (0..300).map(|i| format!("{i} \n")).collect();
    let texts: Vec<&str> = seen
        .iter()
        .filter_map(|l| l.strip_prefix("text "))
        .collect();
    assert_eq!(texts, expected);
    assert_eq!(finished.session.reply, expected.concat());
    assert_eq!(
        finished.session.outcome,
        Some(Outcome::Stopped(StopReason::EndTurn))
    );

    let note = saved(&finished);
    assert_eq!(note.kind, NoteKind::AgentSession);
    assert_eq!(extra(&note, "stop_reason"), Some("end_turn"));
    assert!(note.body.contains("## Prompt\n\nping\n"));
    assert!(note.body.contains(expected.concat().trim_end()));
    let session = finished.session.session.as_str();
    assert!(matches!(&note.source, Source::Agent { agent, session: s }
        if agent.as_str() == "fake" && s.as_str() == session));
    let month = finished.session.started.strftime("%Y/%m").to_string();
    let want = home
        .paths
        .notes
        .join("agents")
        .join(month)
        .join(format!("{session}.md"));
    assert_eq!(finished.path, Some(want));
    assert_eq!(finished.session.final_message, finished.session.reply);
}

#[test]
fn agent_crash_mid_turn_saves_partial_transcript() {
    let home = home();
    let (finished, _) = ask(
        &home,
        &fake(&["--updates", "10", "--crash-after", "3"]),
        None,
    );

    let log = sigil_acp::agent_log(&home.paths, &"fake".parse().unwrap());
    let Some(Outcome::Failed(error)) = &finished.session.outcome else {
        panic!("{:?}", finished.session.outcome)
    };
    assert!(error.contains("exit status: 3"), "{error}");
    assert!(error.contains(&log.display().to_string()), "{error}");
    let note = saved(&finished);
    assert!(note.body.contains("0 \n1 \n2"), "{}", note.body);
    assert!(!note.body.contains("3 \n"));
    assert_eq!(extra(&note, "stop_reason"), None);
    assert_eq!(extra(&note, "error"), Some(error.as_str()));
    let text = std::fs::read_to_string(finished.path.as_ref().unwrap()).unwrap();
    assert!(
        !text.contains("crashing after"),
        "stderr leaked into the note"
    );
    let logged = std::fs::read_to_string(&log).unwrap();
    assert!(logged.contains("crashing after 3 updates"), "{logged}");
}

#[test]
fn an_existing_loose_log_is_tightened_and_appended_to() {
    use std::os::unix::fs::PermissionsExt;
    let home = home();
    let log = sigil_acp::agent_log(&home.paths, &"fake".parse().unwrap());
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    std::fs::write(&log, "an older run\n").unwrap();
    std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o644)).unwrap();

    ask(&home, &fake(&["--crash-after", "0"]), None);

    let mode = std::fs::metadata(&log).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600, "{mode:o}");
    let logged = std::fs::read_to_string(&log).unwrap();
    assert!(logged.starts_with("an older run\n== "), "{logged}");
    assert!(logged.contains("crashing after 0 updates"), "{logged}");
}

#[test]
fn a_log_the_user_cannot_chmod_does_not_stop_the_agent() {
    // Root may chmod anything, so this log would not fail.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let home = home();
    let log = sigil_acp::agent_log(&home.paths, &"fake".parse().unwrap());
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink("/dev/null", &log).unwrap();

    let (finished, _) = ask(&home, &fake(&[]), None);

    assert_eq!(finished.session.reply, "pong");
}

#[test]
fn a_burst_of_agent_reads_runs_one_at_a_time_and_all_get_answers() {
    const BURST: usize = 24;
    let home = home();
    let seed = home.cwd.join("seed.txt");
    let gauge = Arc::new(ReadGauge::holding(Duration::from_millis(60)));
    let launch = fake(&[
        "--read",
        seed.to_str().unwrap(),
        "--read-burst",
        &BURST.to_string(),
    ]);
    let question = question(&home).read_gauge(gauge.clone());

    let (done, result) = std::sync::mpsc::channel();
    let paths = home.paths.clone();
    std::thread::spawn(move || {
        let stop = std::future::pending();
        let _ = done.send(sigil_acp::ask(&paths, &launch, question, |_| {}, stop));
    });
    let finished = result
        .recv_timeout(Duration::from_secs(20))
        .expect("the burst was never fully answered")
        .unwrap();

    assert!(
        finished
            .session
            .reply
            .contains(&format!("burst of {BURST}: {BURST} read, 0 denied")),
        "{}",
        finished.session.reply
    );
    assert_eq!(finished.session.activity.len(), BURST);
    assert_eq!(gauge.peak(), 1, "reads must run one at a time");
    assert_eq!(gauge.running(), 0);
}

#[test]
fn out_of_root_read_is_denied() {
    let home = home();
    let secret = home.outside.join("secret.txt");
    let (finished, seen) = ask(&home, &fake(&["--read", secret.to_str().unwrap()]), None);

    assert!(!finished.session.reply.contains("outside secret"));
    assert!(matches!(
        &asked(&finished)[..],
        [Activity::Read { path, verdict: Verdict::Deny(_) }] if *path == secret
    ));
    assert!(seen.iter().any(|l| l.starts_with("activity Read")));
    let note = saved(&finished);
    assert!(
        note.body
            .contains(&format!("Read `{}`: denied", secret.display()))
    );

    let seed = home.cwd.join("seed.txt");
    let (finished, _) = ask(&home, &fake(&["--read", seed.to_str().unwrap()]), None);
    assert!(finished.session.reply.contains("seed in the cwd"));
    assert!(matches!(
        &asked(&finished)[..],
        [Activity::Read {
            verdict: Verdict::Allow,
            ..
        }]
    ));
}

#[test]
fn every_permission_request_is_rejected() {
    let home = home();
    let (finished, _) = ask(&home, &fake(&["--ask-permission"]), None);

    let answer = finished
        .session
        .reply
        .lines()
        .find_map(|line| line.strip_prefix("permission: "))
        .expect("the fake reports the answer it got");
    let answer: Value = serde_json::from_str(answer).unwrap();
    assert_eq!(
        answer["outcome"],
        json!({"outcome": "selected", "optionId": "reject"})
    );
    assert!(matches!(
        &asked(&finished)[..],
        [Activity::Permission { tool, verdict: Verdict::Deny(_) }] if tool == "Write made.txt"
    ));
    assert!(
        saved(&finished)
            .body
            .contains("Permission for `Write made.txt`: denied")
    );
}

#[test]
fn session_new_sends_read_only_meta() {
    let home = home();
    let record = home.cwd.join("wire.jsonl");
    let launch = named("claude", &["--record", record.to_str().unwrap()]);
    ask(&home, &launch, None);

    let new = recorded(&record, "session/new");
    assert_eq!(
        new["params"]["_meta"],
        json!({"claudeCode": {"options": {"tools": ["Read", "Glob", "Grep"], "settingSources": []}}})
    );
    let cwd = home.cwd.canonicalize().unwrap();
    assert_eq!(new["params"]["cwd"], json!(cwd));
    let init = recorded(&record, "initialize");
    assert_eq!(
        init["params"]["clientCapabilities"]["fs"],
        json!({"readTextFile": true, "writeTextFile": false})
    );
}

#[test]
fn a_run_picks_its_model_then_its_effort_after_session_new() {
    let home = home();
    let record = home.cwd.join("wire.jsonl");
    let tuning = Tuning {
        model: Some("deep".into()),
        effort: Some("high".into()),
    };
    let launch = named(
        "claude",
        &["--options", "--record", record.to_str().unwrap()],
    );
    let (finished, _) = run(&home, &launch, question(&home).tuning(tuning), Stop::Never);
    assert!(matches!(
        finished.session.outcome,
        Some(Outcome::Stopped(StopReason::EndTurn))
    ));
    let new = recorded(&record, "session/new");
    assert_eq!(
        new["params"]["_meta"],
        json!(sigil_acp::read_only_meta()),
        "no model in _meta"
    );
    assert_eq!(
        switches(&record),
        [json!(["model", "deep"]), json!(["effort", "high"])]
    );
}

#[test]
fn an_effort_the_model_does_not_take_fails_the_run_with_the_reason() {
    let home = home();
    let tuning = Tuning {
        model: Some("fast".into()),
        effort: Some("high".into()),
    };
    let launch = fake(&["--options"]);
    let error = sigil_acp::ask(
        &home.paths,
        &launch,
        question(&home).tuning(tuning),
        |_| {},
        std::future::pending(),
    )
    .err()
    .unwrap()
    .to_string();
    assert!(error.contains("no effort choice"), "{error}");
}

#[test]
fn discovery_reads_each_model_and_its_efforts_and_caches_them() {
    let home = home();
    let launch = fake(&["--options"]);
    let options =
        sigil_acp::discover(&home.paths, &launch, &home.cwd, std::future::pending()).unwrap();
    let models: Vec<(&str, Vec<&str>)> = options
        .models
        .iter()
        .map(|m| {
            (
                m.value.as_str(),
                m.efforts.iter().map(|e| e.value.as_str()).collect(),
            )
        })
        .collect();
    assert_eq!(
        models,
        [
            ("default", vec!["default", "low", "high"]),
            ("fast", vec![]),
            ("deep", vec!["default", "low", "high"]),
        ]
    );
    assert!(options.read.is_some());
    assert_eq!(
        sigil_acp::cached_options(&home.paths, &launch.agent),
        Some(options)
    );
}

#[test]
fn an_agent_without_options_offers_no_choice() {
    let home = home();
    let options =
        sigil_acp::discover(&home.paths, &fake(&[]), &home.cwd, std::future::pending()).unwrap();
    assert!(options.models.is_empty() && options.efforts.is_empty());
}

#[test]
fn note_is_sent_as_an_embedded_resource() {
    let home = home();
    let note = Note::new("only this note says heliotrope", Source::Cli);
    let path = Store::new(home.paths.clone()).commit(&note).unwrap();
    let record = home.cwd.join("wire.jsonl");
    let attach = Attached {
        id: Some(note.id),
        path: path.clone(),
    };
    let (finished, _) = ask(
        &home,
        &fake(&["--record", record.to_str().unwrap()]),
        Some(attach),
    );

    let prompt = recorded(&record, "session/prompt");
    let resource = &prompt["params"]["prompt"][1]["resource"];
    assert!(resource["text"].as_str().unwrap().contains("heliotrope"));
    assert_eq!(resource["uri"], json!(format!("file://{}", path.display())));
    assert_eq!(
        extra(&saved(&finished), "attached"),
        Some(&*note.id.to_string())
    );
}

#[test]
fn stop_cancels_the_turn_and_saves_it_cancelled() {
    let home = home();
    let launch = fake(&["--updates", "2000", "--delay-ms", "5"]);
    let (finished, _) = run(&home, &launch, question(&home), Stop::OnFirstText);

    assert_eq!(
        finished.session.outcome,
        Some(Outcome::Stopped(StopReason::Cancelled))
    );
    assert!(finished.session.activity.contains(&Activity::CancelSent));
    let chunks = finished.session.reply.lines().count();
    assert!(chunks > 0 && chunks < 2000, "{chunks} chunks");
    assert_eq!(extra(&saved(&finished), "stop_reason"), Some("cancelled"));
}

#[test]
fn a_missing_agent_saves_nothing() {
    let home = home();
    let mut launch = fake(&[]);
    launch.command = home.cwd.join("seed.txt");
    let error = sigil_acp::ask(
        &home.paths,
        &launch,
        question(&home),
        |_| {},
        std::future::pending(),
    )
    .unwrap_err();
    assert!(matches!(error, sigil_acp::Error::Command { .. }), "{error}");
    assert!(!home.paths.notes.join("agents").exists());
}

#[test]
fn a_cancel_the_agent_ignores_records_the_kill() {
    let home = home();
    let launch = fake(&["--updates", "3", "--delay-ms", "5000"]);
    let (finished, seen) = run(&home, &launch, question(&home), Stop::OnFirstText);

    assert_eq!(
        finished.session.outcome,
        Some(Outcome::Stopped(StopReason::Cancelled))
    );
    assert_eq!(
        finished.session.activity,
        [Activity::CancelSent, Activity::Killed]
    );
    assert!(seen.iter().any(|line| line == "activity Killed"));
    assert!(saved(&finished).body.contains("- Killed:"));
    assert!(gone(fake_pid(&finished)));
}

/// Wakes every 5 ms until `done` is set and logs how late each wake was. A late wake is the
/// machine holding this whole process off the CPU, which lengthens any wall-clock span the
/// product cannot shorten.
fn watch_stalls(done: Arc<AtomicBool>) -> std::thread::JoinHandle<Vec<(Instant, Duration)>> {
    const STEP: Duration = Duration::from_millis(5);
    std::thread::spawn(move || {
        let mut late = Vec::new();
        while !done.load(Ordering::Relaxed) {
            let before = Instant::now();
            std::thread::sleep(STEP);
            late.push((Instant::now(), before.elapsed().saturating_sub(STEP)));
        }
        late
    })
}

/// `CANCEL_GRACE`, `EXIT_GRACE` and `TERM_GRACE` in `client.rs` add up to this, SG-06's bound
/// for an agent that ignores both the cancel and SIGTERM.
const STOP_TO_GONE: Duration = Duration::from_secs(2);

#[test]
fn a_hung_agent_is_killed_when_stop_fires() {
    let home = home();
    let record = home.cwd.join("record.log");
    let launch = fake(&["--hang", "--record", record.to_str().unwrap()]);
    let question = question(&home).transcript(Transcript::Skip);
    let done_watching = Arc::new(AtomicBool::new(false));
    let watcher = watch_stalls(done_watching.clone());
    let stopped_at = Arc::new(Mutex::new(None));
    let stamp = stopped_at.clone();
    let stop = async move {
        agent_got_prompt(&record).await;
        *stamp.lock().unwrap() = Some(Instant::now());
    };
    let (done, result) = std::sync::mpsc::channel();
    let paths = home.paths.clone();
    std::thread::spawn(move || {
        let _ = done.send(sigil_acp::ask(&paths, &launch, question, |_| {}, stop));
    });
    let finished = result
        .recv_timeout(Duration::from_secs(60))
        .expect("the turn never ended, so the hung agent was not killed")
        .unwrap();

    assert!(group_gone(fake_pid(&finished)));
    let stopped_at = stopped_at.lock().unwrap().expect("stop fired");
    let stop_to_gone = stopped_at.elapsed();
    done_watching.store(true, Ordering::Relaxed);
    let stalled = (watcher.join().unwrap())
        .into_iter()
        .filter(|(woke, _)| *woke > stopped_at)
        .map(|(_, late)| late)
        .max()
        .unwrap_or_default();
    assert!(
        stop_to_gone < STOP_TO_GONE + stalled,
        "{stop_to_gone:?} after the stop, with the machine holding this process off the CPU for {stalled:?}"
    );
    assert_eq!(
        finished.session.outcome,
        Some(Outcome::Stopped(StopReason::Cancelled))
    );
    assert!(finished.session.activity.contains(&Activity::Killed));
}

#[test]
fn sigterm_sighup_and_sigquit_stop_the_turn_like_ctrl_c() {
    let home = home();
    for signal in [libc::SIGTERM, libc::SIGHUP, libc::SIGQUIT] {
        let record = home.cwd.join(format!("record-{signal}.log"));
        let launch = fake(&["--hang", "--record", record.to_str().unwrap()]);
        let raise = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(60);
            while Instant::now() < deadline
                && !std::fs::read_to_string(&record)
                    .unwrap_or_default()
                    .contains("\"session/prompt\"")
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            // SAFETY: `interrupted` has a handler in place for this signal by now.
            unsafe { libc::kill(libc::getpid(), signal) };
        });
        let finished = sigil_acp::ask(
            &home.paths,
            &launch,
            question(&home),
            |_| {},
            sigil_acp::interrupted(),
        )
        .unwrap();
        raise.join().unwrap();

        assert_eq!(
            finished.session.outcome,
            Some(Outcome::Stopped(StopReason::Cancelled)),
            "signal {signal}"
        );
        assert!(finished.session.activity.contains(&Activity::Killed));
        assert!(gone(fake_pid(&finished)), "signal {signal}");
        assert_eq!(extra(&saved(&finished), "stop_reason"), Some("cancelled"));
    }
}

#[test]
fn check_gives_up_on_a_silent_agent_and_kills_its_group() {
    let home = home();
    for interrupt in [false, true] {
        let pid_file = home.cwd.join(format!("pid-{interrupt}"));
        let script = format!("/bin/sleep 600 & echo $! > {}; wait", pid_file.display());
        let mut launch = fake(&[]);
        launch.command = "/bin/sh".into();
        launch.args = vec!["-c".into(), script];
        let started = Instant::now();
        let (timeout, stop) = match interrupt {
            true => (Duration::from_secs(60), Duration::from_secs(1)),
            false => (Duration::from_secs(1), Duration::from_secs(60)),
        };
        let stop = async move { tokio::time::sleep(stop).await };
        let error = sigil_acp::check(&home.paths, &launch, timeout, stop)
            .unwrap_err()
            .to_string();

        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        let want = match interrupt {
            true => "interrupted",
            false => "no answer to initialize",
        };
        assert!(error.contains(want), "{error}");
        let pid = std::fs::read_to_string(&pid_file).unwrap();
        assert!(
            gone(pid.trim().parse().unwrap()),
            "the agent's child outlived the check"
        );
    }
}

#[test]
fn a_fifo_read_is_refused_without_stalling_the_turn() {
    let home = home();
    let fifo = home.cwd.join("pipe.md");
    let c_path = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    // SAFETY: a valid NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
    let (tx, rx) = std::sync::mpsc::channel();
    let launch = fake(&["--read", fifo.to_str().unwrap()]);
    std::thread::spawn(move || {
        let (finished, _) = ask(&home, &launch, None);
        let _ = tx.send(finished);
    });

    let finished = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the turn ends although the agent read a FIFO");
    assert!(matches!(
        &asked(&finished)[..],
        [Activity::Read { verdict: Verdict::Deny(why), .. }] if why.contains("not a regular file")
    ));
    assert_eq!(
        finished.session.outcome,
        Some(Outcome::Stopped(StopReason::EndTurn))
    );
}

#[test]
fn an_unknown_stop_reason_is_kept_raw() {
    let home = home();
    let (finished, _) = ask(&home, &fake(&["--stop-reason", "paused"]), None);

    assert_eq!(
        finished.session.outcome,
        Some(Outcome::Stopped(StopReason::Unknown("paused".into())))
    );
    let note = saved(&finished);
    assert_eq!(extra(&note, "stop_reason"), Some("unknown"));
    assert_eq!(extra(&note, "stop_reason_raw"), Some("paused"));
}

#[test]
fn refusals_before_the_session_starts_are_recorded() {
    let home = home();
    let secret = home.outside.join("secret.txt");
    let launch = fake(&[
        "--early",
        "--ask-permission",
        "--read",
        secret.to_str().unwrap(),
    ]);
    let (finished, seen) = ask(&home, &launch, None);

    assert!(
        matches!(
            &asked(&finished)[..],
            [
                Activity::Read {
                    verdict: Verdict::Deny(_),
                    ..
                },
                Activity::Permission {
                    verdict: Verdict::Deny(_),
                    ..
                },
            ]
        ),
        "{:?}",
        asked(&finished)
    );
    let live = seen
        .iter()
        .filter(|l| l.starts_with("activity") && *l != "activity Killed");
    assert_eq!(live.count(), 2);
    let body = saved(&finished).body;
    assert!(body.contains(&format!("Read `{}`: denied", secret.display())));
    assert!(body.contains("Permission for `Write made.txt`: denied"));
}

#[test]
fn the_transcript_can_go_to_state_or_nowhere() {
    let home = home();
    let launch = fake(&[]);
    let to_state = question(&home).transcript(Transcript::State);
    let (finished, _) = run(&home, &launch, to_state, Stop::Never);

    let path = finished.path.clone().unwrap();
    assert!(
        path.starts_with(home.paths.state.join("transcripts")),
        "{}",
        path.display()
    );
    assert_eq!(saved(&finished).kind, NoteKind::AgentSession);

    let skip = question(&home).transcript(Transcript::Skip);
    let (finished, _) = run(&home, &launch, skip, Stop::Never);
    assert_eq!(finished.path, None);
    assert_eq!(finished.session.final_message, "pong");
    assert!(!home.paths.notes.join("agents").exists());
}

#[test]
fn the_final_message_leaves_out_the_narration() {
    let home = home();
    let (finished, _) = ask(&home, &fake(&["--narrate"]), None);

    assert_eq!(finished.session.reply, "Let me look.\npong");
    assert_eq!(finished.session.final_message, "pong");
}

#[test]
fn fake_agent_path_finds_a_working_fake() {
    let home = home();
    let mut launch = fake(&[]);
    launch.command = sigil_acp::fake_agent_path().to_owned();
    let (finished, _) = ask(&home, &launch, None);
    assert_eq!(finished.session.reply, "pong");
}

#[test]
fn ask_checks_its_cwd_and_note_before_any_agent_starts() {
    let home = home();
    let missing = home.cwd.join("missing");
    assert!(matches!(
        Ask::new("ping", &missing),
        Err(sigil_acp::Error::Cwd { path, .. }) if path == missing
    ));
    let note = Attached {
        id: None,
        path: home.cwd.join("gone.md"),
    };
    assert!(matches!(
        question(&home).attach(note),
        Err(sigil_acp::Error::Store(_))
    ));
}

/// What `status` says about the agent this launch runs, as a config naming it.
fn status_of(home: &Home, launch: &Launch) -> sigil_acp::AgentStatus {
    let config = Config {
        agents: vec![sigil_core::config::AgentProfile {
            id: launch.agent.clone(),
            command: launch.command.clone(),
            args: launch.args.clone(),
            env: BTreeMap::new(),
            policy: launch.policy,
        }],
        ..Config::default()
    };
    sigil_acp::status(&home.paths, &config, &launch.agent)
}

#[test]
fn a_finished_turn_is_recorded_as_working_and_a_crash_as_failed() {
    let home = home();
    let launch = fake(&[]);
    assert_eq!(status_of(&home, &launch), sigil_acp::AgentStatus::Untried);

    ask(&home, &launch, None);
    assert!(matches!(
        status_of(&home, &launch),
        sigil_acp::AgentStatus::Worked { .. }
    ));
    assert!(home.paths.state.join("acp/fake.json").is_file());

    let crashing = fake(&["--updates", "10", "--crash-after", "3"]);
    ask(&home, &crashing, None);
    match status_of(&home, &crashing) {
        sigil_acp::AgentStatus::Failed { reason, .. } => {
            assert!(reason.contains("exit status: 3"), "{reason}");
            assert!(!reason.contains('\n'));
        }
        other => panic!("{other:?}"),
    }
    // The record belongs to the profile that crashed, so the earlier profile reads as untried.
    assert_eq!(status_of(&home, &launch), sigil_acp::AgentStatus::Untried);
}

#[test]
fn a_cancelled_turn_says_nothing_about_whether_the_agent_works() {
    let home = home();
    let launch = fake(&["--updates", "2000", "--delay-ms", "5"]);
    run(&home, &launch, question(&home), Stop::OnFirstText);
    assert_eq!(status_of(&home, &launch), sigil_acp::AgentStatus::Untried);

    // Cancelling before the session even starts must not mark the agent failed either.
    let mut slow = fake(&[]);
    slow.command = "/bin/sh".into();
    slow.args = vec!["-c".into(), "sleep 600".into()];
    let stop = async { tokio::time::sleep(Duration::from_millis(100)).await };
    sigil_acp::ask(&home.paths, &slow, question(&home), |_| {}, stop).unwrap_err();
    assert_eq!(status_of(&home, &slow), sigil_acp::AgentStatus::Untried);
}

#[test]
fn a_timed_out_check_is_recorded_and_an_interrupted_one_is_not() {
    let home = home();
    let mut launch = fake(&[]);
    launch.command = "/bin/sh".into();
    launch.args = vec!["-c".into(), "sleep 600".into()];

    let stop = async { tokio::time::sleep(Duration::from_millis(300)).await };
    sigil_acp::check(&home.paths, &launch, Duration::from_secs(60), stop).unwrap_err();
    assert_eq!(status_of(&home, &launch), sigil_acp::AgentStatus::Untried);

    let stop = std::future::pending();
    sigil_acp::check(&home.paths, &launch, Duration::from_millis(300), stop).unwrap_err();
    match status_of(&home, &launch) {
        sigil_acp::AgentStatus::Failed { reason, .. } => {
            assert!(reason.contains("no answer to initialize"), "{reason}")
        }
        other => panic!("{other:?}"),
    }
}
