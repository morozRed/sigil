use jiff::Timestamp;
use sigil_core::AgentTool;

use super::{AgentEvent, Dropped, EventKind};

const CLAUDE: &str = include_str!("../fixtures/a4-claude-code.jsonl");
const CODEX: &str = include_str!("../fixtures/a4-codex.jsonl");

fn parse_all(tool: AgentTool, log: &str) -> Vec<(String, Result<EventKind, Dropped>)> {
    log.lines()
        .map(|line| {
            let name = serde_json::from_str::<serde_json::Value>(line).expect("A4 logged JSON")
                ["hook_event_name"]
                .as_str()
                .expect("every hook names its event")
                .to_owned();
            let parsed = AgentEvent::parse(tool, line.as_bytes(), Timestamp::UNIX_EPOCH);
            (name, parsed.map(|event| event.kind))
        })
        .collect()
}

#[test]
fn maps_the_a4_event_table() {
    let ended = |reason: &str| EventKind::Ended {
        reason: reason.into(),
    };
    let stopped = EventKind::TurnDone { interrupted: false };
    let expected = [
        ("UserPromptSubmit", EventKind::Prompted),
        ("PermissionRequest", EventKind::NeedsYou),
        ("PostToolUse", EventKind::Resumed),
        ("Stop", stopped.clone()),
    ];
    for (tool, log, end) in [
        (AgentTool::ClaudeCode, CLAUDE, ended("prompt_input_exit")),
        (AgentTool::Codex, CODEX, ended("other")),
    ] {
        let parsed = parse_all(tool, log);
        for (name, kind) in expected
            .iter()
            .cloned()
            .chain([("SessionEnd", end.clone())])
        {
            let seen: Vec<_> = parsed.iter().filter(|(n, _)| n == name).collect();
            assert!(!seen.is_empty(), "A4 recorded {name} for {tool:?}");
            for (_, got) in seen {
                assert_eq!(got.as_ref(), Ok(&kind), "{tool:?} {name}");
            }
        }
    }

    let failure = r#"{"hook_event_name":"PostToolUseFailure","session_id":"s","cwd":"/tmp"}"#;
    assert_eq!(
        AgentEvent::parse(
            AgentTool::ClaudeCode,
            failure.as_bytes(),
            Timestamp::UNIX_EPOCH
        )
        .map(|e| e.kind),
        Ok(EventKind::Resumed),
        "from the docs; A4 did not observe it"
    );
    assert_eq!(
        AgentEvent::parse(AgentTool::Codex, failure.as_bytes(), Timestamp::UNIX_EPOCH)
            .map(|e| e.kind),
        Err(Dropped::Unregistered("PostToolUseFailure".into())),
        "only Claude Code registers it"
    );
}

#[test]
fn codex_interrupt_is_done_interrupted() {
    let interrupts: Vec<_> = parse_all(AgentTool::Codex, CODEX)
        .into_iter()
        .filter(|(name, _)| name == "Interrupt")
        .collect();
    assert_eq!(interrupts.len(), 2, "A4 pressed Esc twice in Codex");
    for (_, kind) in interrupts {
        assert_eq!(kind, Ok(EventKind::TurnDone { interrupted: true }));
    }

    let line = CODEX
        .lines()
        .find(|line| line.contains("\"Interrupt\""))
        .expect("an Interrupt");
    let event = AgentEvent::parse(AgentTool::Codex, line.as_bytes(), Timestamp::UNIX_EPOCH)
        .expect("parses");
    assert_eq!(
        event.session.as_str(),
        "01a1cabf-c5bd-7e40-9f51-e7e450df30c2"
    );
    assert_eq!(event.cwd.to_str(), Some("/private/tmp/sigil-a4/codex-proj"));
    assert!(
        event
            .transcript
            .is_some_and(|t| t.to_string_lossy().ends_with(".jsonl"))
    );
}

#[test]
fn notification_and_session_start_are_dropped() {
    for (tool, log) in [(AgentTool::ClaudeCode, CLAUDE), (AgentTool::Codex, CODEX)] {
        for (name, kind) in parse_all(tool, log) {
            if name == "Notification" || name == "SessionStart" {
                assert_eq!(kind, Err(Dropped::Unregistered(name.clone())), "{tool:?}");
            }
        }
    }
    let names: Vec<_> = parse_all(AgentTool::ClaudeCode, CLAUDE)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert!(names.contains(&"Notification".to_owned()));
    assert!(names.contains(&"SessionStart".to_owned()));
}

#[test]
fn garbage_and_bad_session_ids_are_malformed() {
    for input in [
        &b"not json"[..],
        br#"{"hook_event_name":"Stop","cwd":"/tmp"}"#,
        br#"{"hook_event_name":"Stop","session_id":"../x","cwd":"/tmp"}"#,
    ] {
        assert!(
            matches!(
                AgentEvent::parse(AgentTool::ClaudeCode, input, Timestamp::UNIX_EPOCH),
                Err(Dropped::Malformed(_))
            ),
            "{}",
            String::from_utf8_lossy(input)
        );
    }
}
