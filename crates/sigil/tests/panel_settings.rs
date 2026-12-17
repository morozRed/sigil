use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

const CONFIG: &str =
    "# my settings\nhotkey: cmd+shift+space # summon\n\nsummary:\n  refresh_minutes: 10 # keep\n";

fn tree(home: &Path, mark: &str, out: &Path) -> Value {
    run_lane(home, "settings", mark, out)
}

/// Runs a lane and takes the element tree at `mark`. `HOME` is the scratch folder, so the
/// tracking rows read no real agent settings.
fn run_lane(home: &Path, lane: &str, mark: &str, out: &Path) -> Value {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("scripts/lanes/{lane}.json"));
    let run = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_LOGIN_PATH", "off")
        .env("SIGIL_HOME", home)
        .env("HOME", home)
        .env_remove("CLAUDE_CONFIG_DIR")
        .env("TZ", "UTC")
        .env_remove("SIGIL_PERF")
        .args(["panel", "--script"])
        .arg(script)
        .arg("--realtime")
        .arg("--tree")
        .arg(out)
        .args(["--at", &format!("mark:{mark}")])
        .output()
        .expect("sigil starts");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    serde_json::from_slice(&fs::read(out).expect("tree written")).expect("tree is JSON")
}

fn elements(tree: &Value) -> &Vec<Value> {
    tree["elements"].as_array().expect("elements")
}

/// The text of the element keyed `key` inside the settings row `row`.
fn cell(tree: &Value, row: &str, key: &str) -> Option<String> {
    elements(tree)
        .iter()
        .find(|e| {
            e["key"] == key
                && e["path"]
                    .as_str()
                    .is_some_and(|p| p.contains(&format!("/list/rows/{row}/")))
        })
        .and_then(|e| e["text"].as_str().map(str::to_owned))
}

#[test]
fn the_settings_tab_lists_the_sections_and_values() {
    let dir = scratch("panel-settings-list");
    let home = dir.join("home");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("config.yaml"), CONFIG).unwrap();

    let tree = tree(&home, "settings", &dir.join("t.json"));

    assert_eq!(
        cell(&tree, "setting-hotkey", "right").as_deref(),
        Some("cmd+shift+space")
    );
    assert_eq!(
        cell(&tree, "setting-summary.refresh_minutes", "left").as_deref(),
        Some("Summary refresh")
    );
    assert_eq!(
        cell(&tree, "setting-summary.refresh_minutes", "right").as_deref(),
        Some("10 min")
    );
    assert!(
        elements(&tree).iter().any(|e| e["key"] == "tab-settings"),
        "the fourth tab is there"
    );
    assert!(
        !elements(&tree).iter().any(|e| e["key"] == "view"),
        "the Settings tab has no Summary and List control"
    );
}

#[test]
fn enter_on_summary_refresh_edits_it_in_the_file_and_keeps_its_comments() {
    let dir = scratch("panel-settings-edit");
    let home = dir.join("home");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("config.yaml"), CONFIG).unwrap();

    let tree = tree(&home, "saved", &dir.join("t.json"));

    assert_eq!(
        cell(&tree, "setting-summary.refresh_minutes", "right").as_deref(),
        Some("45 min"),
        "the row shows the value that landed"
    );
    let text = fs::read_to_string(home.join("config.yaml")).expect("config.yaml");
    assert_eq!(
        text,
        CONFIG.replace("refresh_minutes: 10", "refresh_minutes: 45"),
        "one value changed and every comment is still there"
    );
    assert!(text.contains("refresh_minutes: 45"));
}

#[test]
fn typing_in_the_agent_list_filters_it_and_escape_brings_it_back() {
    let dir = scratch("panel-settings-filter");
    let home = dir.join("home");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("config.yaml"), CONFIG).unwrap();
    let agents = |tree: &Value| -> Vec<String> {
        (0..8)
            .filter_map(|at| cell(tree, &format!("choice-{at}"), "left"))
            .collect()
    };

    let filtered = run_lane(&home, "choosing", "filtered", &dir.join("filtered.json"));
    assert_eq!(agents(&filtered), ["Gemini CLI"]);

    let cleared = run_lane(&home, "choosing", "cleared", &dir.join("cleared.json"));
    assert!(agents(&cleared).len() >= 5, "{:?}", agents(&cleared));
}

fn cell_rect(tree: &Value, row: &str, key: &str) -> [f64; 4] {
    let el = elements(tree)
        .iter()
        .find(|e| {
            e["key"] == key
                && e["path"]
                    .as_str()
                    .is_some_and(|p| p.contains(&format!("/list/rows/{row}/")))
        })
        .unwrap_or_else(|| panic!("{row}/{key} is in the tree"));
    serde_json::from_value(el["rect"].clone()).unwrap()
}

fn row_rect(tree: &Value, row: &str) -> [f64; 4] {
    let el = elements(tree)
        .iter()
        .find(|e| {
            e["key"] == row
                && e["path"]
                    .as_str()
                    .is_some_and(|p| p.ends_with(&format!("/list/rows/{row}")))
        })
        .unwrap_or_else(|| panic!("{row} is in the tree"));
    serde_json::from_value(el["rect"].clone()).unwrap()
}

#[test]
fn long_setting_values_keep_their_label_intact_and_wrap_when_picked() {
    let dir = scratch("panel-settings-long-value");
    let home = dir.join("home");
    let long_dir = home.join(
        "Documents/work/client-projects/2026/sigil-personal-knowledge-base/deeply/nested/notes/directory",
    );
    fs::create_dir_all(&long_dir).unwrap();
    fs::write(
        home.join("config.yaml"),
        format!("notes_dir: {}\n", long_dir.display()),
    )
    .unwrap();

    let run = |events: serde_json::Value, name: &str| -> Value {
        let script = dir.join(format!("{name}-lane.json"));
        let out = dir.join(format!("{name}-tree.json"));
        fs::write(
            &script,
            serde_json::json!({
                "displays": [{"id": 1, "frame": [0, 0, 1280, 800], "scale": 2, "primary": true}],
                "events": events,
            })
            .to_string(),
        )
        .unwrap();
        let res = Command::new(env!("CARGO_BIN_EXE_sigil"))
            .env("SIGIL_LOGIN_PATH", "off")
            .env("SIGIL_HOME", &home)
            .env("HOME", &home)
            .env_remove("CLAUDE_CONFIG_DIR")
            .env("TZ", "UTC")
            .env("SIGIL_REDUCE_MOTION", "1")
            .env_remove("SIGIL_PERF")
            .args(["panel", "--script"])
            .arg(&script)
            .args(["--realtime", "--tree"])
            .arg(&out)
            .args(["--at", "mark:end"])
            .output()
            .expect("sigil starts");
        assert!(
            res.status.success(),
            "{}",
            String::from_utf8_lossy(&res.stderr)
        );
        serde_json::from_slice(&fs::read(&out).unwrap()).unwrap()
    };

    let unpicked = run(
        serde_json::json!([
            {"t": 0.3, "type": "shortcut", "chord": "cmd+shift+space"},
            {"t": 1.2, "type": "key", "name": "4", "cmd": true},
            {"t": 1.8, "type": "mark", "name": "end"}
        ]),
        "unpicked",
    );
    let row = row_rect(&unpicked, "setting-notes_dir");
    let left = cell_rect(&unpicked, "setting-notes_dir", "left");
    let right = cell_rect(&unpicked, "setting-notes_dir", "right");
    let chevron = cell_rect(&unpicked, "setting-notes_dir", "chevron");
    assert_eq!(row[3], 36.0, "unpicked row stays compact: {row:?}");
    assert!(left[2] > 70.0, "setting label is not crushed: {left:?}");
    assert!(
        left[0] + left[2] < right[0],
        "left/right gap: {left:?} vs {right:?}"
    );
    assert!(
        right[0] + right[2] < chevron[0] && chevron[0] + chevron[2] <= row[0] + row[2],
        "right stays clear of chevron: {right:?} vs {chevron:?} in {row:?}"
    );

    let picked = run(
        serde_json::json!([
            {"t": 0.3, "type": "shortcut", "chord": "cmd+shift+space"},
            {"t": 1.2, "type": "key", "name": "4", "cmd": true},
            {"t": 1.6, "type": "key", "name": "Down"},
            {"t": 2.2, "type": "mark", "name": "end"}
        ]),
        "picked",
    );
    let p_row = row_rect(&picked, "setting-notes_dir");
    let p_left = cell_rect(&picked, "setting-notes_dir", "left");
    let p_right = cell_rect(&picked, "setting-notes_dir", "right");
    let p_chevron = cell_rect(&picked, "setting-notes_dir", "chevron");
    assert!(
        p_right[3] > 20.0 && p_row[3] > 36.0,
        "picked path wraps: {p_right:?} in {p_row:?}"
    );
    assert!(
        p_left[2] > 70.0,
        "label stays intact when picked: {p_left:?}"
    );
    assert!(p_left[0] + p_left[2] < p_right[0]);
    assert!(p_right[0] + p_right[2] < p_chevron[0]);
}
