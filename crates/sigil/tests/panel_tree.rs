use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

const LINE: &str = "want to benchmark virtual_rows tomorrow";

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

fn tree(script: &Path, home: &Path, mark: &str, out: &Path) -> Value {
    let status = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_HOME", home)
        .env_remove("SIGIL_PERF")
        .args(["panel", "--script"])
        .arg(script)
        .arg("--tree")
        .arg(out)
        .args(["--at", &format!("mark:{mark}")])
        .output()
        .expect("sigil starts");
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    serde_json::from_slice(&fs::read(out).expect("tree written")).expect("tree is JSON")
}

fn text_of(tree: &Value, key: &str) -> Option<String> {
    tree["elements"]
        .as_array()?
        .iter()
        .find(|e| e["key"] == key)
        .map(|e| e["text"].as_str().unwrap_or_default().to_owned())
}

fn notes(home: &Path) -> Vec<String> {
    fn walk(dir: &Path, out: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "md") {
                out.push(fs::read_to_string(path).expect("note"));
            }
        }
    }
    let mut out = Vec::new();
    walk(&home.join("notes/inbox"), &mut out);
    out
}

#[test]
fn typing_enter_and_the_toast_show_in_the_field_row() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lanes/capture.json");
    let dir = scratch("panel-tree-capture");
    let at = |mark: &str| {
        let home = dir.join(format!("home-{mark}"));
        let tree = tree(&script, &home, mark, &dir.join(format!("{mark}.json")));
        (tree, home)
    };

    let (typed, _) = at("typed");
    assert_eq!(text_of(&typed, "field").as_deref(), Some(LINE));
    assert_eq!(
        text_of(&typed, "hint").as_deref(),
        Some("↵ save as todo #perf")
    );
    assert_eq!(text_of(&typed, "toast"), None);
    assert_eq!(typed["viewport"], serde_json::json!([720.0, 48.0]));

    let (saved, home) = at("saved");
    assert_eq!(text_of(&saved, "field").as_deref(), Some(""));
    let toast = saved["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .find(|e| e["key"] == "toast")
        .expect("the toast is in the tree");
    assert_eq!(toast["text"], "Saved locally");
    assert!(
        toast["path"]
            .as_str()
            .is_some_and(|p| p.starts_with("plate/field-row/")),
        "the toast is inside the plate's field row: {toast}"
    );
    let saved_notes = notes(&home);
    assert_eq!(saved_notes.len(), 1, "one note was committed");
    assert!(saved_notes[0].contains(LINE));
    assert!(
        saved_notes[0].contains("\nintent: todo\n"),
        "{}",
        saved_notes[0]
    );
    assert!(
        saved_notes[0].contains("\ntags:\n- perf\n"),
        "{}",
        saved_notes[0]
    );

    let (gone, _) = at("toast-gone");
    assert_eq!(text_of(&gone, "toast"), None);
    assert_eq!(text_of(&gone, "hint").as_deref(), Some("↵ save"));
}

fn rect_of(tree: &Value, key: &str) -> Vec<f64> {
    let element = tree["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .find(|e| e["key"] == key)
        .unwrap_or_else(|| panic!("{key} is in the tree"));
    serde_json::from_value(element["rect"].clone()).expect("rect")
}

#[test]
fn the_field_starts_20_pt_inside_the_plate_while_there_is_no_badge() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lanes/capture.json");
    let dir = scratch("panel-tree-gap");
    let typed = tree(&script, &dir.join("home"), "typed", &dir.join("typed.json"));
    let (plate, field) = (rect_of(&typed, "plate"), rect_of(&typed, "field"));
    assert_eq!(
        field[0] - plate[0],
        20.0,
        "plate {plate:?}, field {field:?}"
    );
    assert!(
        typed["elements"]
            .as_array()
            .expect("elements")
            .iter()
            .all(|e| e["key"] != "inset"),
        "no slot is reserved for a badge that is None"
    );
}

#[test]
fn the_first_summon_shows_the_saved_draft() {
    let dir = scratch("panel-tree-draft");
    let home = dir.join("home");
    fs::create_dir_all(home.join("state")).expect("state folder");
    fs::write(
        home.join("state/draft.md"),
        "---\nid: 01M78QETXRF4BV8RB9XAWW5J9B\nrevision: 7\n---\nhalf a thought",
    )
    .expect("draft");
    let script = dir.join("summon.json");
    fs::write(
        &script,
        r#"{"events": [
            {"t": 0.3, "type": "shortcut", "chord": "cmd+shift+space"},
            {"t": 0.8, "type": "mark", "name": "summoned"},
            {"t": 1.0, "type": "mark", "name": "end"}
        ]}"#,
    )
    .expect("script");
    let tree = tree(&script, &home, "summoned", &dir.join("tree.json"));
    assert_eq!(text_of(&tree, "field").as_deref(), Some("half a thought"));
}

#[test]
fn a_second_panel_on_one_home_exits_and_the_first_keeps_its_note() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lanes/capture.json");
    let dir = scratch("panel-tree-lock");
    let home = dir.join("home");
    let sigil = |home: &Path| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sigil"));
        command.env("SIGIL_HOME", home).env_remove("SIGIL_PERF");
        command
    };

    let mut first = sigil(&home)
        .args(["panel", "--script"])
        .arg(&script)
        .arg("--tree")
        .arg(dir.join("first.json"))
        .arg("--realtime")
        .stdout(Stdio::piped())
        .spawn()
        .expect("first panel starts");
    let mut out = BufReader::new(first.stdout.take().expect("stdout"));
    let mut line = String::new();
    while !line.starts_with("rune-mark typed") {
        line.clear();
        assert_ne!(
            out.read_line(&mut line).expect("stdout"),
            0,
            "first panel ended early"
        );
    }

    let second = sigil(&home)
        .args(["panel", "--script"])
        .arg(&script)
        .arg("--tree")
        .arg(dir.join("second.json"))
        .output()
        .expect("second panel starts");
    let stderr = String::from_utf8_lossy(&second.stderr);
    assert!(!second.status.success(), "the second panel ran");
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(stderr.contains(&home.display().to_string()), "{stderr}");

    let add = sigil(&home)
        .args(["add", "from the cli"])
        .output()
        .expect("add");
    assert!(
        add.status.success(),
        "{}",
        String::from_utf8_lossy(&add.stderr)
    );

    assert!(first.wait().expect("first panel ends").success());
    let all = notes(&home);
    assert_eq!(
        all.iter().filter(|n| n.contains(LINE)).count(),
        1,
        "{all:?}"
    );
    assert_eq!(all.iter().filter(|n| n.contains("from the cli")).count(), 1);
}
