//! End-to-end checks that `field-row/tail` (hints, toasts, and notes) stays inside the panel's
//! right edge (`WIDTH - 20 = 700 pt`) during width transitions and under long user-supplied text.

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use sigil_core::{Config, Paths};

const NOW: &str = "2026-12-17T14:08:00Z";
const RIGHT_EDGE: f64 = 700.0;
const EPS: f64 = 0.5;
const REPLY: &str = r#"{"threads": [{"id": "+1", "title": "Router race fixed", "status": "done", "cite": ["n1"]}]}"#;

fn run_panel(home: &Path, events: &[Value], mark: &str) -> Value {
    let script = home.join(format!("tail-{mark}.json"));
    let tree = home.join(format!("tail-{mark}-tree.json"));
    fs::write(
        &script,
        json!({
            "displays": [{"id": 1, "frame": [0, 0, 1280, 800], "scale": 2, "primary": true}],
            "events": events,
        })
        .to_string(),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_LOGIN_PATH", "off")
        .env("SIGIL_HOME", home)
        .env("SIGIL_NOW", NOW)
        .env("SIGIL_REDUCE_MOTION", "1")
        .env("TZ", "UTC")
        .env_remove("SIGIL_PERF")
        .args(["panel", "--script"])
        .arg(&script)
        .args(["--realtime", "--tree"])
        .arg(&tree)
        .args([
            "--at",
            &format!("mark:{mark}"),
            "--scale",
            "2",
            "--size",
            "720x398",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&fs::read(tree).unwrap()).unwrap()
}

fn assert_tail_within_bounds(tree: &Value, context: &str) {
    let elements = tree["elements"].as_array().expect("elements");
    let mut saw_tail = false;
    for el in elements {
        let path = el["path"].as_str().unwrap_or("");
        if path.contains("field-row/tail") {
            saw_tail = true;
            let rect: [f64; 4] = serde_json::from_value(el["rect"].clone()).unwrap();
            let right = rect[0] + rect[2];
            assert!(
                right <= RIGHT_EDGE + EPS,
                "{context}: {path} overflowed right edge ({:.2} + {:.2} = {:.2} > {RIGHT_EDGE})",
                rect[0],
                rect[2],
                right,
            );
            assert!(
                rect[3] <= 24.5,
                "{context}: {path} wrapped past one line: {rect:?}"
            );
        }
    }
    assert!(saw_tail, "{context}: expected field-row/tail in tree");
}

fn rect_of(tree: &Value, key: &str) -> [f64; 4] {
    let el = tree["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["key"] == key)
        .unwrap_or_else(|| panic!("missing element {key}"));
    serde_json::from_value(el["rect"].clone()).unwrap()
}

#[test]
fn star_refresh_toast_stays_inside_right_edge_130ms_after_click() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let record = home.path().join("acp.jsonl");
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--delay-ms\", \"200\", \"--record\", {:?}, \"--reply\", {}]\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
        record.display().to_string(),
        serde_json::to_string(REPLY).unwrap(),
    );
    fs::write(paths.config_file(), &yaml).unwrap();

    // Click the star at 1.00s..1.07s and snapshot 130ms after release (1.20s), while `tail` is
    // mid-transition from `"↵ save"` to `"Refreshing summary"`.
    let events = vec![
        json!({"t": 0.3, "type": "shortcut", "chord": "cmd+shift+space"}),
        json!({"t": 1.0, "type": "down", "x": 28, "y": 24}),
        json!({"t": 1.07, "type": "up", "x": 28, "y": 24}),
        json!({"t": 1.2, "type": "mark", "name": "turn"}),
    ];
    let tree = run_panel(home.path(), &events, "turn");

    assert_tail_within_bounds(&tree, "star refresh 130ms after click");
    let toast = tree["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["key"] == "toast")
        .expect("toast visible at 130ms");
    assert_eq!(toast["text"], "Refreshing summary");
    let rect: [f64; 4] = serde_json::from_value(toast["rect"].clone()).unwrap();
    assert!(
        (rect[0] + rect[2] - RIGHT_EDGE).abs() <= EPS,
        "toast should stop at 700pt: {rect:?}"
    );
}

#[test]
fn many_inline_tags_truncate_hint_and_keep_room_for_field() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();

    let events = vec![
        json!({"t": 0.3, "type": "shortcut", "chord": "cmd+shift+space"}),
        json!({
            "t": 0.8,
            "type": "type",
            "text": "need to check #alpha #beta #gamma #delta #epsilon #zeta #eta #theta #iota #kappa"
        }),
        json!({"t": 1.5, "type": "mark", "name": "tagged"}),
    ];
    let tree = run_panel(home.path(), &events, "tagged");

    assert_tail_within_bounds(&tree, "long inline-tag hint");
    let field = rect_of(&tree, "field-grow");
    let tail = rect_of(&tree, "tail");
    assert!(
        field[2] >= 300.0,
        "capture field keeps room beside a truncated hint: field={field:?}, tail={tail:?}"
    );
}

#[test]
fn long_hook_title_toast_truncates_inside_right_edge_and_leaves_field_room() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let title = "Weekly architecture digest for platform reliability and infrastructure teams across all active repositories";
    let hook = format!(
        "title: {title}\ntrigger:\n  schedule:\n    at: \"08:30\"\nsteps:\n  - save_note:\n      path: out.md\n"
    );
    fs::write(paths.hooks().join("digest.yaml"), hook).unwrap();

    // Switch to Hooks (`cmd+3`) in List view, pick the first hook (`Down`), press `cmd+r` to run
    // it, and snapshot 130ms later while the toast is mid-transition.
    let events = vec![
        json!({"t": 0.3, "type": "shortcut", "chord": "cmd+shift+space"}),
        json!({"t": 0.8, "type": "key", "name": "3", "cmd": true}),
        json!({"t": 1.1, "type": "tap", "key": "view-list"}),
        json!({"t": 1.3, "type": "key", "name": "Down"}),
        json!({"t": 1.5, "type": "key", "name": "r", "cmd": true}),
        json!({"t": 1.63, "type": "mark", "name": "running"}),
    ];
    let tree = run_panel(home.path(), &events, "running");

    assert_tail_within_bounds(&tree, "long hook title toast 130ms after cmd+r");
    let toast = tree["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["key"] == "toast")
        .expect("running toast visible");
    assert!(
        toast["text"]
            .as_str()
            .is_some_and(|t| t.starts_with("Running Weekly")),
        "expected hook toast: {toast}"
    );
    let field = rect_of(&tree, "field-grow");
    let tail = rect_of(&tree, "tail");
    assert!(
        field[2] >= 300.0,
        "capture field keeps room beside long hook toast: field={field:?}, tail={tail:?}"
    );
}
