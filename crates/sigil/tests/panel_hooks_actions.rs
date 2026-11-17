//! The Hooks tab's actions, driven through the built binary and Rune's headless runner. Needs a
//! GPU like the other `panel_*` tests, so it runs on the macOS lane.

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

/// A scheduled hook with comments on most lines, so a rewrite that lost one would show.
const TIDY: &str = "\
# Tidy up the inbox
title: Tidy up # shown in the Hooks tab
trigger:
  schedule: # every day
    at: \"08:30\" # local time
steps:
  - save_note:
      path: out.md
";

/// Runs the Hooks actions lane and takes the element tree at `mark`. `HOME` is the scratch
/// folder, so the schedule sync the toggle starts never reaches the real LaunchAgents.
fn tree(home: &Path, mark: &str, out: &Path) -> Value {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lanes/hooks_actions.json");
    let run = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_LOGIN_PATH", "off")
        .env("SIGIL_HOME", home.join("sigil"))
        .env("HOME", home)
        .env("SIGIL_NOW", "2026-11-13T19:00:00-06:00")
        .env("TZ", "America/Chicago")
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

/// The texts under the hook rows, in tree order.
fn texts(tree: &Value) -> Vec<String> {
    tree["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .filter(|e| {
            e["path"]
                .as_str()
                .is_some_and(|p| p.contains("/list/rows/"))
        })
        .filter_map(|e| e["text"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn space_on_the_picked_hook_turns_it_off_in_the_file_and_the_row_says_off() {
    let dir = scratch("panel-hooks-toggle");
    let home = dir.join("home");
    let hooks = home.join("sigil/hooks");
    fs::create_dir_all(&hooks).unwrap();
    fs::write(hooks.join("tidy.yaml"), TIDY).unwrap();

    let tree = tree(&home, "toggled", &dir.join("t.json"));

    let text = fs::read_to_string(hooks.join("tidy.yaml")).expect("the hook file");
    assert!(text.contains("enabled: false"), "{text}");
    for line in TIDY.lines() {
        assert!(text.lines().any(|l| l == line), "lost {line:?} in\n{text}");
    }
    let shown = texts(&tree);
    assert!(shown.contains(&"Off".to_owned()), "{shown:?}");
    assert!(shown.contains(&"Tidy up".to_owned()), "{shown:?}");
    assert!(!shown.contains(&"08:30".to_owned()), "{shown:?}");
}
