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
