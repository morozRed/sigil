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
    let stopped = EventKind::TurnDone {
        interrupted: false,
        reply: None,
    };
    let expected = [
        ("UserPromptSubmit", EventKind::Prompted { prompt: None }),
        ("PermissionRequest", EventKind::NeedsYou { ask: None }),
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
                let got = got.as_ref().expect("registered");
                // The payload detail is checked in its own test; here only the kind.
                assert_eq!(
                    std::mem::discriminant(got),
                    std::mem::discriminant(&kind),
                    "{tool:?} {name}"
                );
                if matches!(kind, EventKind::Ended { .. } | EventKind::TurnDone { .. }) {
                    assert_eq!(
                        matches!(
                            got,
                            EventKind::TurnDone {
                                interrupted: true,
                                ..
                            }
                        ),
                        matches!(
                            kind,
                            EventKind::TurnDone {
                                interrupted: true,
                                ..
                            }
                        )
                    );
                }
                if let (EventKind::Ended { .. }, EventKind::Ended { .. }) = (got, &kind) {
                    assert_eq!(got, &kind, "{tool:?} {name}");
                }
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
        assert_eq!(
            kind,
            Ok(EventKind::TurnDone {
                interrupted: true,
                reply: None
            })
        );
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

fn kinds(tool: AgentTool, log: &str, name: &str) -> Vec<EventKind> {
    parse_all(tool, log)
        .into_iter()
        .filter(|(n, _)| n == name)
        .map(|(_, kind)| kind.expect("registered"))
        .collect()
}

#[test]
fn the_a4_payloads_carry_the_detail_in_both_tools() {
    assert_eq!(
        kinds(AgentTool::ClaudeCode, CLAUDE, "UserPromptSubmit")[0],
        EventKind::Prompted {
            prompt: Some(
                "Use the Write tool to create hello.txt containing the word hi. Nothing else."
                    .into()
            )
        }
    );
    let asks: Vec<_> = kinds(AgentTool::ClaudeCode, CLAUDE, "PermissionRequest")
        .into_iter()
        .map(|kind| match kind {
            EventKind::NeedsYou { ask } => ask.expect("an ask"),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        asks[0],
        "Write: /private/tmp/sigil-a4/claude-proj/hello.txt"
    );
    assert!(
        asks.contains(&"AskUserQuestion: Tea or coffee?".to_owned()),
        "{asks:?}"
    );
    assert_eq!(
        kinds(AgentTool::Codex, CODEX, "PermissionRequest")[0],
        EventKind::NeedsYou {
            ask: Some("Bash: printf hi > hello.txt".into())
        }
    );
    for (tool, log, want) in [
        (
            AgentTool::ClaudeCode,
            CLAUDE,
            "I created `/private/tmp/sigil-a4/claude-proj/hello.txt` containing `hi`.",
        ),
        (
            AgentTool::Codex,
            CODEX,
            "Created `hello.txt` containing exactly `hi`.",
        ),
    ] {
        assert_eq!(
            kinds(tool, log, "Stop")[0],
            EventKind::TurnDone {
                interrupted: false,
                reply: Some(want.into())
            }
        );
    }
}

#[test]
fn a_detail_field_of_an_unexpected_type_costs_the_detail_and_not_the_event() {
    let input = r#"{"hook_event_name":"PermissionRequest","session_id":"s","cwd":"/tmp","tool_name":7,"tool_input":"x"}"#;
    let event = AgentEvent::parse(
        AgentTool::ClaudeCode,
        input.as_bytes(),
        Timestamp::UNIX_EPOCH,
    )
    .expect("still an event");
    assert_eq!(event.kind, EventKind::NeedsYou { ask: None });
}
