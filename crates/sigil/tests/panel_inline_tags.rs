//! A `#tag` typed into the capture field, from the hint to the saved note.

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

/// Runs one headless panel on a fresh `home` and returns the tree at `mark`.
fn panel(home: &Path, mark: &str) -> Value {
    let _ = fs::remove_dir_all(home);
    fs::create_dir_all(home).unwrap();
    let script = home.join("tags-lane.json");
    let tree = home.join("tags-tree.json");
    let events = json!({
        "displays": [{"id": 1, "frame": [0, 0, 1280, 800], "scale": 2, "primary": true}],
        "events": [
            {"t": 0.3, "type": "shortcut", "chord": "cmd+shift+space"},
            {"t": 1.0, "type": "type", "text": "need to profile the list #Perf"},
            {"t": 4.0, "type": "mark", "name": "typed"},
            {"t": 4.2, "type": "key", "name": "Enter"},
            {"t": 5.0, "type": "mark", "name": "saved"},
        ]
    });
    fs::write(&script, events.to_string()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_LOGIN_PATH", "off")
        .env("SIGIL_HOME", home)
        .env("SIGIL_REDUCE_MOTION", "1")
        .env_remove("SIGIL_PERF")
        .args(["panel", "--script"])
        .arg(&script)
        .args(["--realtime", "--tree"])
        .arg(&tree)
        .args(["--at", &format!("mark:{mark}")])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&fs::read(tree).unwrap()).unwrap()
}

fn notes(dir: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            notes(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "md") {
            out.push(fs::read_to_string(&path).unwrap());
        }
    }
}

#[test]
fn an_inline_tag_shows_in_the_hint_and_is_stamped_on_the_note() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("panel-inline-tag");
    let typed = panel(&dir.join("typed"), "typed");
    let hint = typed["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|element| element["key"] == "hint")
        .unwrap();
    assert_eq!(hint["text"], "↵ save as todo #perf");

    let home = dir.join("saved");
    panel(&home, "saved");
    let mut saved = Vec::new();
    notes(&home.join("notes"), &mut saved);
    assert_eq!(saved.len(), 1);
    assert!(saved[0].contains("\ntags:\n- perf\n"), "{}", saved[0]);
    assert!(saved[0].contains("need to profile the list #Perf"));
}
