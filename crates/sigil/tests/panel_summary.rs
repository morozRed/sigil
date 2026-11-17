use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use sigil_core::{Config, Note, NoteKind, Paths, Source, Store, frontmatter};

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

#[test]
fn today_is_opt_in_and_reuses_the_real_fake_agent_summary() {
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
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--record\", {:?}]\n",
        agent.display().to_string(),
        record.display().to_string()
    );
    fs::write(paths.config_file(), &yaml).unwrap();
    let off = panel(home.path(), summon(), &[]);
    assert!(text(&off, "summary-line-0").is_none());
    assert!(!record.exists(), "having a profile must not opt in");
    fs::write(
        paths.config_file(),
        format!("{yaml}summary:\n  agent: fake\n"),
    )
    .unwrap();
    let list = panel(
        home.path(),
        json!({"t":0.3,"open_url":"sigil://brief"}),
        &[
            json!({"t":0.7,"type":"tap","key":"view-list"}),
            json!({"t":1.0,"type":"key","name":"1","cmd":true}),
        ],
    );
    assert_eq!(text(&list, "label").as_deref(), Some("Today so far"));
    assert!(!record.exists(), "choosing List skips the configured agent");
    let on = panel(home.path(), summon(), &[]);
    assert_eq!(text(&on, "summary-line-0").as_deref(), Some("pong"));
    let transcript = fs::read(&record).unwrap();
    assert!(String::from_utf8_lossy(&transcript).contains("The router race is fixed."));
    let second = panel(home.path(), summon(), &[]);
    assert_eq!(text(&second, "summary-line-0").as_deref(), Some("pong"));
    assert_eq!(
        fs::read(record).unwrap(),
        transcript,
        "cached summon must not start another turn"
    );
}

#[test]
fn the_brief_summary_toggles_back_to_its_list_and_the_choice_survives_hide() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let mut brief = Note::new(
        "## Shipped\nFixed it.\n\n## Waiting\nReview.\n\n## Next\nCheck again.\n",
        Source::Hook("brief".parse().unwrap()),
    );
    brief.kind = NoteKind::Brief;
    brief.extra.insert(
        "summary".into(),
        serde_yaml_ng::to_value([
            "The router race is **fixed.**",
            "One review is waiting on you.",
        ])
        .unwrap(),
    );
    fs::create_dir(paths.notes.join("briefs")).unwrap();
    fs::write(
        paths.notes.join("briefs/2026-11-13.md"),
        frontmatter::render(&brief),
    )
    .unwrap();
    let summary = panel(home.path(), summon(), &[]);
    assert_eq!(
        text(&summary, "summary-line-0").as_deref(),
        Some("The router race is fixed.")
    );
    let list = panel(
        home.path(),
        summon(),
        &[
            json!({"t":0.7,"open_url":"sigil://brief"}),
            json!({"t":1.0,"type":"tap","key":"view-list"}),
            json!({"t":1.4,"type":"key","name":"Escape"}),
            json!({"t":1.8,"open_url":"sigil://brief"}),
        ],
    );
    assert!(text(&list, "summary-line-0").is_none());
    assert_eq!(text(&list, "label").as_deref(), Some("Morning brief"));
    assert!(
        list["elements"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["text"] == "Fixed it.")
    );
}
