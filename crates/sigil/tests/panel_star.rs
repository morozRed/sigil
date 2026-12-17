use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use sigil_core::{Config, Note, Paths, Source, Store};

const NOW: &str = "2026-11-13T09:00:00Z";
const REPLY: &str = r#"{"threads": [{"id": "+1", "title": "Router race fixed", "status": "done", "cite": ["n1"]}]}"#;

fn summon() -> Value {
    json!({"t": 0.3, "type": "shortcut", "chord": "cmd+shift+space"})
}

fn run_panel(home: &Path, reduce_motion: bool, events: &[Value], mark_at: f64) -> Value {
    let script = home.join("star-lane.json");
    let tree = home.join("star-tree.json");
    let opening = summon();
    let ending = json!({"t": mark_at, "type": "mark", "name": "result"});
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
        .env("SIGIL_REDUCE_MOTION", if reduce_motion { "1" } else { "0" })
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

fn element<'a>(tree: &'a Value, key: &str) -> Option<&'a Value> {
    tree["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["key"] == key)
}

fn text(tree: &Value, key: &str) -> Option<String> {
    element(tree, key)
        .and_then(|e| e["text"].as_str())
        .map(str::to_owned)
}

fn prompts(record: &Path) -> Vec<String> {
    fs::read_to_string(record)
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains("session/prompt"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn pointer_tap_on_star_coordinates_runs_summary_and_keeps_focus_with_motion_on() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let store = Store::new(paths.clone());
    let mut first = Note::new("First thought.", Source::Cli);
    first.created = NOW.parse().unwrap();
    store.commit(&first).unwrap();

    // Seed a current valid cached state so automatic refresh on summon is throttled
    // and the already-reduced note stays out of the next prompt.
    let summary_dir = paths.state.join("summary");
    fs::create_dir_all(&summary_dir).unwrap();
    let cached = json!({
        "format": 6,
        "updated": NOW,
        "attempted": NOW,
        "next_thread": 1,
        "next_stream": 1,
        "reduced": [{"key": {"id": first.id.to_string()}, "stamp": NOW}],
        "streams": [],
        "threads": []
    });
    fs::write(summary_dir.join("state.json"), cached.to_string()).unwrap();

    // Add a new note inside refresh_minutes; click the star by raw (x, y) coordinates with motion on.
    let mut second = Note::new("Second thought inside throttle.", Source::Cli);
    second.created = NOW.parse().unwrap();
    store.commit(&second).unwrap();

    let record = home.path().join("acp.jsonl");
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--record\", {:?}, \"--reply\", {}]\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
        record.display().to_string(),
        serde_json::to_string(REPLY).unwrap()
    );
    fs::write(paths.config_file(), &yaml).unwrap();

    // Wait past summon (0.3s) + worst-case arrival STALL_LIMIT (1.0s) + FULL_AT (~1.09s) -> ~2.4s,
    // so the star has settled at [14, 10, 28, 28] and is no longer inert even under load.
    let tap = json!({"t": 2.6, "type": "tap", "x": 28, "y": 24});
    let tree = run_panel(home.path(), false, &[tap], 5.0);
    let sent = prompts(&record);
    assert_eq!(
        sent.len(),
        1,
        "pointer tap on star coordinates triggered immediate summary refresh"
    );
    assert!(
        sent[0].contains("Second thought inside throttle."),
        "summary prompt must include the new note: {}",
        sent[0]
    );
    assert!(
        !sent[0].contains("First thought."),
        "seeded cached state must keep the already-reduced note out of the prompt: {}",
        sent[0]
    );
    let star = element(&tree, "star").expect("star in tree");
    assert_eq!(star["role"], "button");
    assert_eq!(star["inert"], false);
    assert_eq!(element(&tree, "field").unwrap()["focused"], true);
    assert!(element(&tree, "star-fill").is_some());
    assert!(element(&tree, "star-outline").is_some());
}

#[test]
fn reduce_motion_click_shows_static_feedback_and_clears_when_idle() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let record = home.path().join("acp.jsonl");
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--record\", {:?}, \"--reply\", {}]\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
        record.display().to_string(),
        serde_json::to_string(REPLY).unwrap()
    );
    fs::write(paths.config_file(), &yaml).unwrap();

    // Leave after release so hover alone cannot satisfy the click feedback assertion.
    let events = [
        json!({"t": 1.0, "type": "tap", "x": 28, "y": 24}),
        json!({"t": 1.12, "type": "move", "x": 90, "y": 24}),
    ];
    let active = run_panel(home.path(), true, &events, 1.25);
    assert_eq!(
        text(&active, "toast").as_deref(),
        Some("Refreshing summary")
    );
    assert_eq!(element(&active, "field").unwrap()["focused"], true);
    assert_eq!(
        element(&active, "star-fill-clip").unwrap()["rect"],
        json!([12.0, 8.0, 32.0, 32.0]),
        "static filled orange mark shows under Reduce Motion"
    );

    // After the static acknowledgement and toast expire, the mark returns to outline and toast clears.
    let settled = run_panel(home.path(), true, &events, 2.6);
    assert_eq!(
        element(&settled, "star-fill-clip").unwrap()["rect"],
        json!([28.0, 24.0, 0.0, 0.0])
    );
    assert!(text(&settled, "toast").is_none());
    assert_eq!(element(&settled, "field").unwrap()["focused"], true);
}

#[test]
fn unconfigured_summary_star_click_guides_to_settings_without_bypassing_consent() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let record = home.path().join("acp.jsonl");
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--record\", {:?}, \"--reply\", {}]\n",
        sigil_acp::fake_agent_path().display().to_string(),
        record.display().to_string(),
        serde_json::to_string(REPLY).unwrap()
    );
    fs::write(paths.config_file(), &yaml).unwrap();

    let tap = json!({"t": 1.0, "type": "tap", "x": 28, "y": 24});
    let tree = run_panel(home.path(), true, &[tap], 1.3);
    assert_eq!(
        text(&tree, "toast").as_deref(),
        Some("Choose a summary agent")
    );
    assert!(
        element(&tree, "setting-summary.agent").is_some(),
        "Settings tab opened with the Summary agent row"
    );
    assert_eq!(element(&tree, "field").unwrap()["focused"], true);
    assert!(!record.exists(), "must never run an agent without consent");
    assert_eq!(
        fs::read_to_string(paths.config_file()).unwrap(),
        yaml,
        "config.yaml must not be modified without explicit confirmation"
    );
}
