use std::path::PathBuf;

use jiff::{SignedDuration, Timestamp};
use sigil_core::{AgentTool, Config, NoteId, Paths, SessionId};
use tempfile::TempDir;

use super::{AgentState, DoneReason, LiveSession, LiveStore, table};
use crate::event::{AgentEvent, EventKind};
use crate::ingest::{Outcome, ingest};

pub(crate) struct Home {
    _dir: TempDir,
    pub paths: Paths,
}

pub(crate) fn home() -> Home {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = Paths::new(dir.path().join("sigil"), &Config::default());
    Home { _dir: dir, paths }
}

pub(crate) fn t(secs: i64) -> Timestamp {
    Timestamp::from_second(1_793_000_000 + secs).expect("a time")
}

pub(crate) fn payload(name: &str, session: &str, cwd: &str) -> String {
    serde_json::json!({
        "hook_event_name": name,
        "session_id": session,
        "cwd": cwd,
        "transcript_path": format!("{cwd}/no-such-transcript.jsonl"),
        "reason": "other",
    })
    .to_string()
}

fn event(kind: EventKind, at: Timestamp) -> AgentEvent {
    AgentEvent {
        tool: AgentTool::ClaudeCode,
        session: "s1".parse().expect("a session id"),
        cwd: PathBuf::from("/Users/you/sources/rune"),
        transcript: None,
        kind,
        at,
    }
}

fn state(home: &Home, tool: AgentTool, session: &str) -> AgentState {
    let session: SessionId = session.parse().expect("a session id");
    LiveStore::new(&home.paths)
        .get(tool, &session)
        .expect("readable")
        .expect("a live file")
        .state
}

fn files(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut dirs = vec![dir.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found
}

#[test]
fn prompt_wait_resume_stop_walks_states() {
    let home = home();
    let stopped = AgentState::Done {
        reason: DoneReason::Stopped,
    };
    let expected = [
        ("UserPromptSubmit", AgentState::Running),
        ("PermissionRequest", AgentState::WaitingOnYou),
        ("PostToolUse", AgentState::Running),
        ("Stop", stopped),
    ];
    let first_turn = include_str!("../fixtures/a4-claude-code.jsonl")
        .lines()
        .filter(|line| !line.contains("\"Notification\"") && !line.contains("\"SessionStart\""))
        .take(4);
    for (n, (line, (name, want))) in first_turn.zip(expected).enumerate() {
        assert!(line.contains(name), "A4's first turn runs in table order");
        let outcome = ingest(
            &home.paths,
            AgentTool::ClaudeCode,
            line.as_bytes(),
            t(n as i64),
        )
        .expect("ingests");
        let Outcome::Written { live, .. } = outcome else {
            panic!("{name} changes the state");
        };
        assert_eq!(live.state, want, "after {name}");
        assert_eq!(live.since, t(n as i64), "since resets on {name}");
        assert_eq!(live.started, t(0));
    }
}

#[test]
fn waiting_then_resumed_is_running_again() {
    let waiting = LiveSession::start(
        &event(EventKind::NeedsYou { ask: None }, t(0)),
        None,
        NoteId::generate(),
    );
    assert_eq!(waiting.state, AgentState::WaitingOnYou);
    let resumed = waiting
        .apply(&event(EventKind::Resumed, t(5)))
        .expect("resuming changes the state");
    assert_eq!(resumed.state, AgentState::Running);
    assert_eq!(resumed.since, t(5));
    assert_eq!(resumed.started, t(0));
    assert_eq!(resumed.apply(&event(EventKind::Resumed, t(9))), None);

    let done = resumed
        .apply(&event(
            EventKind::TurnDone {
                interrupted: false,
                reply: None,
            },
            t(10),
        ))
        .expect("stop changes the state");
    let again = done
        .apply(&event(EventKind::Prompted { prompt: None }, t(20)))
        .expect("a prompt after done runs again");
    assert_eq!(again.state, AgentState::Running);
}

#[test]
fn first_event_of_any_kind_creates_the_session() {
    let cases = [
        ("UserPromptSubmit", AgentState::Running),
        ("PermissionRequest", AgentState::WaitingOnYou),
        ("PostToolUse", AgentState::Running),
        (
            "Stop",
            AgentState::Done {
                reason: DoneReason::Stopped,
            },
        ),
        (
            "SessionEnd",
            AgentState::Done {
                reason: DoneReason::Ended("other".into()),
            },
        ),
    ];
    for (name, want) in cases {
        let home = home();
        let input = payload(name, "fresh", "/nowhere");
        let outcome =
            ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), t(3)).expect("ingests");
        let Outcome::Written { live, .. } = outcome else {
            panic!("{name} creates the session");
        };
        assert_eq!(live.state, want, "{name}");
        assert_eq!((live.started, live.since), (t(3), t(3)));
        assert_eq!(state(&home, AgentTool::ClaudeCode, "fresh"), want);
    }
}

#[test]
fn end_without_start_still_writes() {
    let home = home();
    let input = payload("SessionEnd", "late", "/nowhere");
    let outcome = ingest(&home.paths, AgentTool::Codex, input.as_bytes(), t(0)).expect("ingests");
    let Outcome::Written { live, note_failed } = outcome else {
        panic!("an end with no start still writes");
    };
    assert_eq!(note_failed, None);
    let note = crate::note::path(&home.paths.notes, &live);
    let text = std::fs::read_to_string(&note).expect("the note exists");
    assert!(text.contains("kind: agent_session"), "{text}");
    assert!(text.contains(&format!("ended: {}", t(0))), "{text}");
    assert!(text.contains("The transcript was missing"), "{text}");
}

#[test]
fn replayed_event_is_idempotent() {
    let home = home();
    let tool = AgentTool::ClaudeCode;
    let prompt = payload("UserPromptSubmit", "s1", "/nowhere");
    let stop = payload("Stop", "s1", "/nowhere");
    let feed = |input: &str, at| ingest(&home.paths, tool, input.as_bytes(), at).expect("ingests");

    assert!(matches!(feed(&prompt, t(0)), Outcome::Written { .. }));
    assert_eq!(feed(&prompt, t(1)), Outcome::Unchanged);
    assert!(matches!(feed(&stop, t(2)), Outcome::Written { .. }));
    let after_stop = files(&home.paths.home)
        .into_iter()
        .map(|path| (std::fs::read(&path).expect("readable"), path))
        .collect::<Vec<_>>();
    assert_eq!(feed(&stop, t(3)), Outcome::Unchanged);

    let notes = files(&home.paths.notes.join("agents"));
    let lives = files(&home.paths.state.join("agents"));
    assert_eq!((notes.len(), lives.len()), (1, 1), "{notes:?} {lives:?}");
    for (bytes, path) in after_stop {
        assert_eq!(
            std::fs::read(&path).expect("still there"),
            bytes,
            "{} unchanged by the replay",
            path.display()
        );
    }
}

#[test]
fn silent_24h_session_reads_done_stale() {
    let home = home();
    let store = LiveStore::new(&home.paths);
    let mut sessions = Vec::new();
    for (id, kind) in [
        ("running", EventKind::Prompted { prompt: None }),
        ("waiting", EventKind::NeedsYou { ask: None }),
        (
            "stopped",
            EventKind::TurnDone {
                interrupted: false,
                reply: None,
            },
        ),
    ] {
        let mut live = LiveSession::start(&event(kind, t(0)), None, NoteId::generate());
        live.session = id.parse().expect("a session id");
        store.put(&live).expect("writes");
        sessions.push(live);
    }
    let read = |now| {
        let mut states: Vec<_> = store
            .load(now)
            .expect("loads")
            .sessions
            .into_iter()
            .map(|live| (live.session.to_string(), live.state))
            .collect();
        states.sort_by(|a, b| a.0.cmp(&b.0));
        states
    };
    let day = SignedDuration::from_hours(24);
    let just_before = t(0) + day - SignedDuration::from_secs(1);
    let stopped = AgentState::Done {
        reason: DoneReason::Stopped,
    };
    let stale = AgentState::Done {
        reason: DoneReason::Stale,
    };
    assert_eq!(
        read(just_before),
        [
            ("running".into(), AgentState::Running),
            ("stopped".into(), stopped.clone()),
            ("waiting".into(), AgentState::WaitingOnYou),
        ]
    );
    assert_eq!(
        read(t(0) + day),
        [
            ("running".into(), stale.clone()),
            ("stopped".into(), stopped),
            ("waiting".into(), stale),
        ]
    );
}

#[test]
fn table_prints_the_plan_example() {
    let mut live = LiveSession::start(
        &event(EventKind::Prompted { prompt: None }, t(0)),
        None,
        NoteId::generate(),
    );
    assert_eq!(
        table(std::slice::from_ref(&live), t(4 * 60 + 10)),
        "claude-code  running  rune  4m\n"
    );
    live.state = AgentState::WaitingOnYou;
    let mut codex = live.clone();
    codex.tool = AgentTool::Codex;
    codex.cwd = PathBuf::from("/tmp/x");
    assert_eq!(
        table(&[live, codex], t(2 * 3600)),
        "claude-code  waiting on you  rune  2h\ncodex        waiting on you  x     2h\n"
    );
}

#[test]
fn a_stale_session_takes_new_events_and_shows_again() {
    let home = home();
    let store = LiveStore::new(&home.paths);
    let feed = |name, at| {
        let input = payload(name, "s1", "/nowhere");
        ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), at).expect("ingests")
    };
    feed("UserPromptSubmit", t(0));
    let later = t(0) + SignedDuration::from_hours(25);
    assert!(store.recent(later).expect("loads").sessions.is_empty());

    let Outcome::Written { live, .. } = feed("UserPromptSubmit", later) else {
        panic!("a prompt on a stale session records it");
    };
    assert_eq!(live.state, AgentState::Running);
    assert_eq!((live.since, live.last_event), (later, later));
    let next = later + SignedDuration::from_secs(1);
    assert_eq!(feed("PostToolUse", next), Outcome::Unchanged);

    let shown = store.recent(next).expect("loads").sessions;
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0].state, AgentState::Running);
    assert_eq!(shown[0].last_event, later);
}

#[test]
fn codex_interrupt_ends_interrupted() {
    let home = home();
    let codex = include_str!("../fixtures/a4-codex.jsonl");
    let interrupt = codex
        .lines()
        .position(|line| line.contains("\"Interrupt\""))
        .expect("A4 pressed Esc in Codex");
    let mut session = None;
    for (n, line) in codex.lines().take(interrupt + 1).enumerate() {
        if let Ok(Outcome::Written { live, .. }) =
            ingest(&home.paths, AgentTool::Codex, line.as_bytes(), t(n as i64))
        {
            session = Some(live.session);
        }
    }
    let session = session
        .expect("A4's Codex run reached the store")
        .to_string();
    let interrupted = AgentState::Done {
        reason: DoneReason::Interrupted,
    };
    assert_eq!(state(&home, AgentTool::Codex, &session), interrupted);
    let loaded = LiveStore::new(&home.paths).load(t(99)).expect("loads");
    assert_eq!(loaded.sessions[0].state, interrupted);
}

#[test]
fn an_older_event_does_not_overwrite_a_later_one() {
    let home = home();
    let feed = |name, at| {
        let input = payload(name, "s1", "/nowhere");
        ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), at).expect("ingests")
    };
    feed("UserPromptSubmit", t(0));
    feed("PermissionRequest", t(5));
    assert_eq!(feed("PostToolUse", t(4)), Outcome::Unchanged);
    assert_eq!(
        state(&home, AgentTool::ClaudeCode, "s1"),
        AgentState::WaitingOnYou
    );
    assert!(matches!(feed("PostToolUse", t(5)), Outcome::Written { .. }));
}

#[test]
fn load_names_damaged_files_and_keeps_the_good_ones() {
    let home = home();
    let store = LiveStore::new(&home.paths);
    let good = LiveSession::start(
        &event(EventKind::Prompted { prompt: None }, t(0)),
        None,
        NoteId::generate(),
    );
    store.put(&good).expect("writes");
    let dir = home.paths.state.join("agents");
    let bad = dir.join("claude-code-broken.json");
    std::fs::write(&bad, "{ not json").expect("writes");
    std::fs::write(dir.join("notes.txt"), "not a live file").expect("writes");

    let loaded = store.load(t(1)).expect("loads");
    assert_eq!(loaded.sessions, [good]);
    let damaged: Vec<_> = loaded.damaged.iter().map(|d| &d.path).collect();
    assert_eq!(damaged, [&bad]);
    let named = loaded.damaged[0].to_string();
    assert!(named.contains("claude-code-broken.json"), "{named}");
    assert_eq!(store.recent(t(1)).expect("loads").damaged.len(), 1);
}

#[test]
fn a_fifo_is_reported_without_blocking_session_reads() {
    use std::os::unix::ffi::OsStrExt;
    use std::sync::mpsc;
    use std::time::Duration;

    let home = home();
    let store = LiveStore::new(&home.paths);
    let good = LiveSession::start(
        &event(EventKind::Prompted { prompt: None }, t(0)),
        None,
        NoteId::generate(),
    );
    store.put(&good).expect("writes");
    let tool = AgentTool::ClaudeCode;
    let session = "fifo".parse().unwrap();
    let path = store.path(tool, &session);
    let name = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: the name is null-terminated and stays alive for the call.
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);

    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let loaded = store.load(t(1));
        let one = store.get(tool, &session);
        send.send((loaded, one)).ok();
    });
    let (loaded, one) = receive
        .recv_timeout(Duration::from_secs(2))
        .expect("session reads blocked on a FIFO");
    let loaded = loaded.unwrap();
    assert_eq!(loaded.sessions, [good]);
    assert_eq!(loaded.damaged[0].path, path);
    assert!(loaded.damaged[0].reason.contains("not a regular file"));
    assert!(one.unwrap_err().contains("not a regular file"));
}

#[test]
fn a_post_tool_use_while_running_changes_nothing() {
    let prompted = EventKind::Prompted {
        prompt: Some("fix it".into()),
    };
    let running = LiveSession::start(&event(prompted, t(0)), None, NoteId::generate());
    assert_eq!(running.apply(&event(EventKind::Resumed, t(5))), None);
}

#[test]
fn a_queued_prompt_changes_the_detail_and_keeps_the_turn() {
    let prompt = |text: &str| EventKind::Prompted {
        prompt: Some(text.into()),
    };
    let running = LiveSession::start(&event(prompt("first"), t(0)), None, NoteId::generate());
    let queued = running
        .apply(&event(prompt("second"), t(5)))
        .expect("a new prompt is a change");
    assert_eq!(queued.state, AgentState::Running);
    assert_eq!(queued.since, t(0), "the state did not move");
    assert_eq!(queued.last_event, t(5));
    assert_eq!(queued.detail.turn_started, Some(t(0)));
    assert_eq!(
        queued.detail.prompt.as_ref().map(|p| p.as_str()),
        Some("second")
    );
    assert_eq!(
        queued.apply(&event(prompt("second"), t(6))),
        None,
        "the same prompt again is not a change"
    );
}

#[test]
fn live_json_from_before_the_detail_existed_still_loads() {
    let old = r#"{
        "tool": "claude-code",
        "session": "s1",
        "cwd": "/Users/you/sources/rune",
        "branch": "router",
        "state": "running",
        "since": "2026-11-11T14:00:00Z",
        "started": "2026-11-11T13:00:00Z",
        "last_event": "2026-11-11T14:00:00Z",
        "note": "01HZX3JQ4M0000000000000000"
    }"#;
    let live: LiveSession = serde_json::from_str(old).expect("an old file loads");
    assert_eq!(live.detail, crate::detail::Detail::default());
    let again = serde_json::to_string(&live).expect("serialises");
    assert!(
        !again.contains("detail"),
        "an empty detail writes nothing: {again}"
    );
}
