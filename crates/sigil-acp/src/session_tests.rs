use std::path::PathBuf;

use jiff::Timestamp;
use serde_yaml_ng::Value;
use sigil_core::{Config, NoteId, NoteKind, Parsed, Paths, Store};

use super::{Activity, AgentSession, Outcome, StopReason};

fn session(store: &Store) -> AgentSession {
    let started: Timestamp = "2026-11-11T09:30:00Z".parse().unwrap();
    AgentSession {
        session: "sess-1".parse().unwrap(),
        agent: "claude".parse().unwrap(),
        cwd: store.paths().home.clone(),
        started,
        ended: Some(started),
        outcome: Some(Outcome::Stopped(StopReason::EndTurn)),
        transcript: NoteId::generate(),
        prompt: "what is in this note".into(),
        attached: None,
        reply: "It says hello.".into(),
        final_message: "It says hello.".into(),
        activity: Vec::new(),
    }
}

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().to_owned(), &Config::default());
    (dir, Store::new(paths))
}

#[test]
fn the_transcript_reads_back_as_an_agent_session_note() {
    let (_dir, store) = store();
    let turn = session(&store);
    let path = turn.write(store.paths()).unwrap();

    let want: PathBuf = store.paths().notes.join("agents/2026/11/sess-1.md");
    assert_eq!(path, want);
    let Parsed::Note(note) = store.read(&path).unwrap().1 else {
        panic!("not a note")
    };
    assert_eq!(note.id, turn.transcript);
    assert_eq!(note.kind, NoteKind::AgentSession);
    assert_eq!(note.source.to_string(), "agent:claude:sess-1");
    assert_eq!(
        note.extra.get(Value::from("stop_reason")),
        Some(&Value::from("end_turn"))
    );
    assert!(note.body.contains("what is in this note"));
    assert!(note.body.contains("It says hello."));
}

#[test]
fn a_second_turn_with_the_same_session_id_keeps_the_first() {
    let (_dir, store) = store();
    let first = session(&store);
    let mut second = session(&store);
    second.reply = "Second reply.".into();
    let first_path = first.write(store.paths()).unwrap();
    let second_path = second.write(store.paths()).unwrap();

    assert_ne!(first_path, second_path);
    let first_text = std::fs::read_to_string(first_path).unwrap();
    assert!(first_text.contains("It says hello."));
    assert!(
        std::fs::read_to_string(second_path)
            .unwrap()
            .contains("Second reply.")
    );
}

#[test]
fn a_transcript_write_failure_is_reported() {
    let (_dir, store) = store();
    let turn = session(&store);
    let month = store.paths().notes.join("agents/2026/11");
    std::fs::create_dir_all(month.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink("/dev/null", month).unwrap();

    assert!(turn.write(store.paths()).is_err());
}

#[test]
fn tool_updates_merge_into_one_entry() {
    let (_dir, store) = store();
    let mut turn = session(&store);
    turn.tool(
        "t1".into(),
        Some("Read seed.txt".into()),
        Some("pending".into()),
    );
    turn.tool("t1".into(), None, Some("completed".into()));
    turn.tool("t2".into(), None, None);
    assert_eq!(
        turn.activity,
        [
            Activity::Tool {
                id: "t1".into(),
                title: "Read seed.txt".into(),
                status: Some("completed".into()),
            },
            Activity::Tool {
                id: "t2".into(),
                title: "t2".into(),
                status: None,
            },
        ]
    );
}

#[test]
fn a_failed_turn_records_the_error_not_a_stop_reason() {
    let (_dir, store) = store();
    let mut turn = session(&store);
    turn.outcome = Some(Outcome::Failed("agent exited with status 3".into()));
    let note = turn.note();
    assert_eq!(note.extra.get(Value::from("stop_reason")), None);
    assert_eq!(
        note.extra.get(Value::from("error")),
        Some(&Value::from("agent exited with status 3"))
    );
}
