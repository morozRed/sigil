//! `sigil summary` reduces the notes into a running state, `--rebuild` replays them all, `--at`
//! replays up to a past time in memory, and `--context-only` prints the prompt.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const REPLY: &str = r#"{"threads": [
  {"id": "+1", "title": "Call the bank", "status": "done", "cite": ["n2"]},
  {"id": "+2", "title": "Ship the relay", "status": "open", "cite": ["n1"]}
], "plan": {"day": "2026-11-13", "items": ["+1", "+2"]}}"#;

fn home(name: &str) -> PathBuf {
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&home);
    let inbox = home.join("notes/inbox");
    std::fs::create_dir_all(&inbox).unwrap();
    let notes = [
        (
            "01KA0000000000000000000001",
            "2026-11-12T22:27:00Z",
            "For tomorrow: call the bank, then ship the relay.",
        ),
        (
            "01KA0000000000000000000002",
            "2026-11-13T08:30:00Z",
            "Called the bank.",
        ),
        (
            "01KA0000000000000000000003",
            "2026-11-13T10:00:00Z",
            "Shipped the relay.",
        ),
    ];
    for (id, created, body) in notes {
        let text = format!(
            "---\nschema: 1\nid: {id}\ncreated: {created}\nkind: scrap\nsource: cli\n---\n{body}\n"
        );
        std::fs::write(inbox.join(format!("{id}.md")), text).unwrap();
    }
    home
}

/// Names the fake ACP agent, which answers every prompt with `REPLY`, as the summary agent.
fn with_agent(home: &Path) {
    let config = format!(
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--reply\", {}]\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
        serde_json::to_string(REPLY).unwrap()
    );
    std::fs::write(home.join("config.yaml"), config).unwrap();
}

fn summary(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_HOME", home)
        .env("SIGIL_LOGIN_PATH", "off")
        .env("SIGIL_NOW", "2026-11-13T12:00:00Z")
        .env("TZ", "UTC")
        .arg("summary")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("sigil runs")
}

fn stdout(out: &Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn context_only_prints_refs_threads_and_notes_and_writes_nothing() {
    let home = home("cli-summary-context");
    let prompt = stdout(&summary(
        &home,
        &["--at", "2026-11-13 09:00", "--context-only"],
    ));
    let (head, notes) = prompt.split_once("# New notes, oldest first.").unwrap();
    assert!(head.contains("# Threads you track"), "{prompt}");
    assert!(head.contains("None yet.\n"), "{prompt}");
    assert!(
        head.contains("# Clock\nFri 13 Nov 2026 09:00, local."),
        "{prompt}"
    );
    assert!(
        notes.contains(
            "[n1] Thu 12 Nov 22:27 captured: For tomorrow: call the bank, then ship the relay.\n"
        ),
        "{prompt}"
    );
    assert!(notes.contains("[n2] Fri 13 Nov 08:30 captured: Called the bank.\n"));
    assert!(!prompt.contains("Shipped the relay."));

    let now = stdout(&summary(&home, &["--context-only"]));
    assert!(now.contains("[n3] Fri 13 Nov 10:00 captured: Shipped the relay.\n"));
    assert!(!home.join("state/summary").exists());
}

#[test]
fn rebuild_prints_the_sections_and_a_second_rebuild_matches() {
    let home = home("cli-summary-rebuild");
    with_agent(&home);
    let expected = "Fri afternoon · 1 landed this week\n\nShip the relay · you\n\nLanded: Call the bank · today\n";
    assert_eq!(stdout(&summary(&home, &["--rebuild"])), expected);
    let state = home.join("state/summary/state.json");
    let first = std::fs::read_to_string(&state).unwrap();
    assert_eq!(stdout(&summary(&home, &["--rebuild"])), expected);
    assert_eq!(std::fs::read_to_string(&state).unwrap(), first);
    assert!(!home.join("state/summary/rebuild.json").exists());
    assert_eq!(
        stdout(&summary(&home, &[])),
        expected,
        "nothing new, so nothing changes"
    );
}

#[test]
fn at_replays_a_past_time_and_writes_nothing() {
    let home = home("cli-summary-at");
    with_agent(&home);
    let text = stdout(&summary(&home, &["--at", "2026-11-13 09:00"]));
    assert!(text.contains("Ship the relay · you\n"), "{text}");
    assert!(text.contains("Landed: Call the bank · today\n"), "{text}");
    assert!(!home.join("state/summary").exists());
}

#[test]
fn rebuild_and_at_together_are_refused() {
    let home = home("cli-summary-both");
    with_agent(&home);
    let out = summary(&home, &["--rebuild", "--at", "2026-11-13 09:00"]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(!home.join("state/summary").exists());
}

#[test]
fn asking_needs_a_summary_agent_and_a_bad_time_is_refused() {
    let home = home("cli-summary-refused");
    let out = summary(&home, &["--at", "2026-11-13 09:00"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("summary.agent"));
    let out = summary(&home, &["--at", "yesterday-ish", "--context-only"]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
}

#[test]
fn a_prompt_left_in_today_md_is_named_as_moved() {
    let home = home("cli-summary-moved-prompt");
    let prompts = home.join("prompts");
    std::fs::create_dir_all(&prompts).unwrap();
    std::fs::write(prompts.join("today.md"), "Track the threads tersely.\n").unwrap();
    let out = summary(&home, &["--context-only"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("today.md is no longer read") && stderr.contains("summary.md"),
        "{stderr}"
    );
    std::fs::rename(prompts.join("today.md"), prompts.join("summary.md")).unwrap();
    let out = summary(&home, &["--context-only"]);
    assert!(!String::from_utf8_lossy(&out.stderr).contains("no longer read"));
    assert!(stdout(&out).starts_with("Track the threads tersely."));
}
