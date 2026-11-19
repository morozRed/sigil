use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use sigil_core::{Config, Note, Paths, Source, Store};

const NOW: &str = "2026-11-13T09:00:00Z";

fn summon() -> Value {
    json!({"t": 0.3, "type": "shortcut", "chord": "cmd+shift+space"})
}

fn panel(home: &Path, opening: Value, events: &[Value]) -> Value {
    let script = home.join("summary-lane.json");
    let tree = home.join("summary-tree.json");
    let ending = json!({"t": 2.5, "type": "mark", "name": "result"});
    let events = std::iter::once(&opening)
        .chain(events)
        .chain([&ending])
        .collect::<Vec<_>>();
    fs::write(
        &script,
        json!({
            "displays": [{"id": 1, "frame": [0, 0, 1280, 800], "scale": 2, "primary": true}],
            "events": events
        })
        .to_string(),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_LOGIN_PATH", "off")
        .env("SIGIL_HOME", home)
        .env("SIGIL_NOW", NOW)
        .env("TZ", "UTC")
        .env("SIGIL_REDUCE_MOTION", "1")
        .env_remove("SIGIL_PERF")
        .args(["panel", "--script"])
        .arg(script)
        .args(["--realtime", "--tree"])
        .arg(&tree)
        .args(["--at", "mark:result"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&fs::read(tree).unwrap()).unwrap()
}

fn text(tree: &Value, key: &str) -> Option<String> {
    tree["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|element| element["key"] == key)
        .and_then(|element| element["text"].as_str())
        .map(str::to_owned)
}

const REPLY: &str = r#"{"threads": [{"id": "+1", "title": "Router race fixed", "status": "done", "cite": ["n1"]}]}"#;

#[test]
fn today_is_opt_in_and_shows_the_sections_from_a_fake_reply() {
    let home = tempfile::tempdir().unwrap();
    let config = Config::default();
    let paths = Paths::new(home.path().into(), &config);
    paths.ensure().unwrap();
    let mut note = Note::new("The router race is fixed.", Source::Cli);
    note.created = NOW.parse().unwrap();
    Store::new(paths.clone()).commit(&note).unwrap();
    let agent = sigil_acp::fake_agent_path();
    let record = home.path().join("acp.jsonl");
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--record\", {:?}, \"--reply\", {}]\n",
        agent.display().to_string(),
        record.display().to_string(),
        serde_json::to_string(REPLY).unwrap()
    );
    fs::write(paths.config_file(), &yaml).unwrap();
    let off = panel(home.path(), summon(), &[]);
    assert!(text(&off, "summary-done-0").is_none());
    assert!(!record.exists(), "having a profile must not opt in");
    fs::write(
        paths.config_file(),
        format!("{yaml}summary:\n  agent: fake\n"),
    )
    .unwrap();
    let on = panel(home.path(), summon(), &[]);
    assert_eq!(text(&on, "summary-done").as_deref(), Some("Done recently"));
    assert_eq!(
        text(&on, "summary-done-0").as_deref(),
        Some("Router race fixed · today")
    );
    assert_eq!(
        text(&on, "label").as_deref(),
        Some("Where things stand · as of 09:00")
    );
    let transcript = fs::read(&record).unwrap();
    assert!(String::from_utf8_lossy(&transcript).contains("The router race is fixed."));
    let second = panel(home.path(), summon(), &[]);
    assert_eq!(
        text(&second, "summary-done-0").as_deref(),
        Some("Router race fixed · today")
    );
    assert_eq!(
        fs::read(record).unwrap(),
        transcript,
        "a summon with no new notes must not start another turn"
    );
}

#[test]
fn an_empty_notes_folder_says_nothing_is_open_instead_of_waiting() {
    let home = tempfile::tempdir().unwrap();
    let config = Config::default();
    let paths = Paths::new(home.path().into(), &config);
    paths.ensure().unwrap();
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
    );
    fs::write(paths.config_file(), &yaml).unwrap();
    let pick_summary = json!({"t": 1.0, "type": "tap", "key": "view-summary"});
    let tree = panel(home.path(), summon(), &[pick_summary]);
    assert_eq!(text(&tree, "empty").as_deref(), Some("Nothing open"));
}
