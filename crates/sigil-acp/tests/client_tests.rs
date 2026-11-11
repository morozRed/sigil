use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use serde_yaml_ng::Value as Yaml;
use sigil_acp::{Activity, Ask, Attached, Event, Finished, Launch, Outcome, StopReason, Verdict};
use sigil_core::config::PermissionPolicy;
use sigil_core::{Config, Note, NoteKind, Parsed, Paths, Source, Store};
use tokio::sync::Notify;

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

fn ask(home: &Home, launch: &Launch, attach: Option<Attached>) -> (Finished, Vec<String>) {
    run(home, launch, attach, false)
}

fn run(
    home: &Home,
    launch: &Launch,
    attach: Option<Attached>,
    cancel_on_first_text: bool,
) -> (Finished, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let first_text = Arc::new(Notify::new());
    let on_first_text = first_text.clone();
    let stop = async move {
        match cancel_on_first_text {
            true => first_text.notified().await,
            false => std::future::pending().await,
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
    let question = Ask {
        prompt: "ping".into(),
        cwd: home.cwd.clone(),
        attach,
    };
    let finished = sigil_acp::ask(&home.paths, launch, question, on_event, stop).unwrap();
    let seen = seen.lock().unwrap().clone();
    (finished, seen)
}

fn saved(finished: &Finished) -> Note {
    let text = std::fs::read_to_string(&finished.path).unwrap();
    match sigil_core::frontmatter::parse(&finished.path, &text).unwrap() {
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
    assert_eq!(finished.path, want);
}

#[test]
fn agent_crash_mid_turn_saves_partial_transcript() {
    let home = home();
    let (finished, _) = ask(
        &home,
        &fake(&["--updates", "10", "--crash-after", "3"]),
        None,
    );

    assert!(
        matches!(&finished.session.outcome,
            Some(Outcome::Failed(error)) if error.contains("crashing after 3 updates")),
        "{:?}",
        finished.session.outcome
    );
    let note = saved(&finished);
    assert!(note.body.contains("0 \n1 \n2"), "{}", note.body);
    assert!(!note.body.contains("3 \n"));
    assert_eq!(extra(&note, "stop_reason"), None);
    assert!(extra(&note, "error").is_some());
}

#[test]
fn out_of_root_read_is_denied() {
    let home = home();
    let secret = home.outside.join("secret.txt");
    let (finished, seen) = ask(&home, &fake(&["--read", secret.to_str().unwrap()]), None);

    assert!(!finished.session.reply.contains("outside secret"));
    assert!(matches!(
        &finished.session.activity[..],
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
        &finished.session.activity[..],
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
        &finished.session.activity[..],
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
    ask(&home, &fake(&["--record", record.to_str().unwrap()]), None);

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
    let (finished, _) = run(&home, &launch, None, true);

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
    let question = Ask {
        prompt: "ping".into(),
        cwd: home.cwd.clone(),
        attach: None,
    };
    let error = sigil_acp::ask(
        &home.paths,
        &launch,
        question,
        |_| {},
        std::future::pending(),
    )
    .unwrap_err();
    assert!(matches!(error, sigil_acp::Error::Command { .. }), "{error}");
    assert!(!home.paths.notes.join("agents").exists());
}
