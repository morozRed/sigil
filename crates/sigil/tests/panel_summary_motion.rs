use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use sigil_core::{Config, Paths};

const NOW: &str = "2026-11-13T09:00:00Z";
const REPLY: &str = r#"{"threads": [{"id": "+1", "title": "Router race fixed", "status": "done", "cite": ["n1"]}]}"#;

fn panel_motion_at(home: &Path, events: &[Value], mark: &str) -> Value {
    let script = home.join(format!("summary-motion-{mark}.json"));
    let tree = home.join(format!("summary-motion-{mark}-tree.json"));
    fs::write(
        &script,
        json!({
            "displays": [{"id": 1, "frame": [0, 0, 1280, 800], "scale": 2, "primary": true}],
            "events": events
        })
        .to_string(),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_LOGIN_PATH", "off")
        .env("SIGIL_HOME", home)
        .env("SIGIL_NOW", NOW)
        .env("TZ", "UTC")
        .env("SIGIL_REDUCE_MOTION", "0")
        .env_remove("SIGIL_PERF")
        .args(["panel", "--script"])
        .arg(&script)
        .args(["--realtime", "--tree"])
        .arg(&tree)
        .args(["--at", &format!("mark:{mark}")])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "mark {mark}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&fs::read(tree).unwrap()).unwrap()
}

fn rect(tree: &Value, key: &str) -> [f64; 4] {
    let el = tree["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|el| el["key"] == key)
        .unwrap_or_else(|| panic!("{key} is in the tree"));
    serde_json::from_value(el["rect"].clone()).unwrap()
}

fn count(tree: &Value, key: &str) -> usize {
    tree["elements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|el| el["key"] == key)
        .count()
}

#[test]
fn expanding_and_collapsing_stream_with_motion_avoids_mid_frame_overlaps() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--reply\", {}]\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
        serde_json::to_string(REPLY).unwrap(),
    );
    fs::write(paths.config_file(), yaml).unwrap();
    let state = json!({
        "format": 6, "updated": NOW, "reduced": [],
        "attempted": NOW, "next_thread": 4, "next_stream": 3,
        "focus": null, "plan": null,
        "streams": [
            {"id": 1, "name": "Release", "gist": "Review #482, then the flaky CI test"},
            {"id": 2, "name": "Field guide", "gist": "First proofs are with the illustrator"}
        ],
        "threads": [
            {"id": 1, "title": "Review requested on #482", "status": "open", "with": "you", "stream": 1,
             "next": null, "due": null,
             "cites": [{"key": {"path": "a.md"}, "at": "2026-11-13T08:00:00Z", "author": "user"}]},
            {"id": 2, "title": "Flaky CI test is blocking", "status": "open", "with": "you", "stream": 1,
             "next": null, "due": null,
             "cites": [{"key": {"path": "b.md"}, "at": "2026-11-13T08:05:00Z", "author": "user"}]},
            {"id": 3, "title": "Check proofs", "status": "open", "with": {"person": "Mara"}, "stream": 2,
             "next": null, "due": null,
             "cites": [{"key": {"path": "c.md"}, "at": "2026-11-13T08:10:00Z", "author": "user"}]}
        ]
    });
    fs::create_dir_all(home.path().join("state/summary")).unwrap();
    fs::write(
        home.path().join("state/summary/state.json"),
        state.to_string(),
    )
    .unwrap();

    let events = vec![
        json!({"t": 0.3, "type": "shortcut", "chord": "cmd+shift+space"}),
        json!({"t": 1.8, "type": "tap", "key": "stream-s1"}),
        json!({"t": 1.95, "type": "mark", "name": "open"}),
        json!({"t": 2.4, "type": "tap", "key": "stream-s1"}),
        json!({"t": 2.55, "type": "mark", "name": "close"}),
    ];

    let open = panel_motion_at(home.path(), &events[..3], "open");
    assert_eq!(count(&open, "stream-s1"), 1, "no duplicate stream header");
    assert_eq!(count(&open, "summary-gist-0"), 1, "no duplicate gist");
    assert_eq!(
        count(&open, "stream-group-s2"),
        1,
        "closed stream keeps stream-group wrapper"
    );
    let threads = rect(&open, "stream-threads-s1");
    let next_stream = rect(&open, "stream-group-s2");
    assert!(
        threads[1] + threads[3] <= next_stream[1] + 0.5,
        "children overlap following stream: {threads:?} vs {next_stream:?}"
    );
    let keys = ["key-toggle", "key-switch", "key-hide"].map(|k| rect(&open, k));
    assert!(
        keys[0][0] + keys[0][2] <= keys[1][0] + 0.5 && keys[1][0] + keys[1][2] <= keys[2][0] + 0.5,
        "footer keys overlap: {keys:?}"
    );

    let close = panel_motion_at(home.path(), &events, "close");
    assert_eq!(count(&close, "stream-s1"), 1, "no ghost header on collapse");
    assert_eq!(
        count(&close, "stream-threads-s1"),
        0,
        "collapsed threads clear without overlapping following stream"
    );
}
