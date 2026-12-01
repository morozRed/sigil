//! Headless runs of removing a note from the panel and ⌘Z. Every run names `SIGIL_TRASH_DIR`, so
//! none of them reaches the real Trash.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use sigil_core::{Config, Note, Paths, Source, Store};

const NOW: &str = "2026-11-13T09:00:00Z";
const TRASHED: &str = "Moved to Trash · ⌘Z undo";

struct Home {
    _dir: tempfile::TempDir,
    home: PathBuf,
    trash: PathBuf,
    paths: Paths,
}

impl Home {
    fn new() -> Home {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let paths = Paths::new(home.clone(), &Config::default());
        paths.ensure().unwrap();
        Home {
            trash: dir.path().join("trash"),
            home,
            paths,
            _dir: dir,
        }
    }

    fn seed(&self, words: &str) -> PathBuf {
        let mut note = Note::new(words, Source::Cli);
        note.created = NOW.parse().unwrap();
        Store::new(self.paths.clone()).commit(&note).unwrap()
    }

    fn trashed(&self) -> Vec<PathBuf> {
        let entries = fs::read_dir(&self.trash).into_iter().flatten();
        entries.map(|entry| entry.unwrap().path()).collect()
    }

    /// Summons the panel, plays `events` from 1.5 s on, half a second apart so a whole script
    /// stays inside the undo, and returns the tree after the last.
    fn panel(&self, events: &[Value]) -> Value {
        let mut script = vec![json!({"t": 0.3, "type": "shortcut", "chord": "cmd+shift+space"})];
        for (at, event) in events.iter().enumerate() {
            let mut event = event.clone();
            event["t"] = json!(1.5 + at as f64 * 0.6);
            script.push(event);
        }
        let end = 1.5 + events.len() as f64 * 0.6;
        script.push(json!({"t": end, "type": "mark", "name": "end"}));
        let file = self.home.join("trash-lane.json");
        let tree = self.home.join("trash-tree.json");
        let displays = json!([{"id": 1, "frame": [0, 0, 1280, 800], "scale": 2, "primary": true}]);
        fs::write(
            &file,
            json!({"displays": displays, "events": script}).to_string(),
        )
        .unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_sigil"))
            .env("SIGIL_LOGIN_PATH", "off")
            .env("SIGIL_HOME", &self.home)
            .env("SIGIL_TRASH_DIR", &self.trash)
            .env("SIGIL_NOW", NOW)
            .env("TZ", "UTC")
            .env("SIGIL_REDUCE_MOTION", "1")
            .env_remove("SIGIL_PERF")
            .args(["panel", "--script"])
            .arg(&file)
            .args(["--realtime", "--tree"])
            .arg(&tree)
            .args(["--at", "mark:end"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&fs::read(tree).unwrap()).unwrap()
    }
}

fn text<'a>(tree: &'a Value, key: &str) -> Option<&'a str> {
    let elements = tree["elements"].as_array().expect("elements");
    elements.iter().find(|e| e["key"] == key)?["text"].as_str()
}

fn key(name: &str) -> Value {
    json!({"type": "key", "name": name})
}

fn cmd(name: &str) -> Value {
    json!({"type": "key", "name": name, "cmd": true})
}

fn cmd_shift(name: &str) -> Value {
    json!({"type": "key", "name": name, "cmd": true, "shift": true})
}

fn typed(words: &str) -> Value {
    json!({"type": "type", "text": words, "every": 0.01})
}

fn tap(key: &str) -> Value {
    json!({"type": "tap", "key": key})
}

#[test]
fn cmd_backspace_and_hover_del_move_note_to_trash_and_undo_restores_it() {
    let home = Home::new();
    let path = home.seed("remove me");
    let gone = home.panel(&[key("Down"), cmd("Backspace")]);
    assert_eq!(text(&gone, "toast"), Some(TRASHED));
    assert_eq!(text(&gone, "title"), None, "the note left the list");
    assert_eq!(text(&gone, "empty"), Some("Nothing captured today yet."));
    assert!(!path.exists());
    let trashed = home.trashed();
    assert_eq!(trashed.len(), 1);
    assert!(
        fs::read_to_string(&trashed[0])
            .unwrap()
            .ends_with("remove me")
    );

    let home = Home::new();
    let path = home.seed("bring me back");
    let words = fs::read(&path).unwrap();
    let back = home.panel(&[key("Down"), cmd("Backspace"), cmd("z")]);
    assert_eq!(text(&back, "toast"), Some("Restored"));
    assert_eq!(text(&back, "title"), Some("bring me back"));
    assert_eq!(fs::read(&path).unwrap(), words);
    assert!(home.trashed().is_empty());

    let home = Home::new();
    let path = home.seed("hover and delete");
    let clicked = home.panel(&[tap("action-del")]);
    assert_eq!(text(&clicked, "toast"), Some(TRASHED));
    assert!(!path.exists());
    assert_eq!(home.trashed().len(), 1);
    let field = clicked["elements"].as_array().unwrap();
    let field = field.iter().find(|e| e["key"] == "field").unwrap();
    assert_eq!(field["focused"], true);
}

#[test]
fn undo_only_runs_when_capture_field_is_empty() {
    let home = Home::new();
    let path = home.seed("stays in the trash");
    home.panel(&[key("Down"), cmd("Backspace"), typed("next line"), cmd("z")]);
    assert!(!path.exists());
    assert_eq!(home.trashed().len(), 1);

    // With text typed, ⌘⌫ is the editor's, even over a picked note.
    let home = Home::new();
    let path = home.seed("picked and kept");
    home.panel(&[key("Down"), typed("half a line"), cmd("Backspace")]);
    assert!(path.exists());
    assert!(home.trashed().is_empty());
}

#[test]
fn a_search_removes_its_picked_result_and_undo_lists_it_again() {
    let home = Home::new();
    let path = home.seed("a needle to remove");
    let gone = home.panel(&[cmd("f"), cmd("Backspace")]);
    assert_eq!(text(&gone, "toast"), Some(TRASHED));
    assert_eq!(text(&gone, "empty"), Some("No notes yet."));
    assert!(!path.exists());

    // With text typed in search, ⌘⌫ clears the box instead of deleting the note.
    let home = Home::new();
    let path = home.seed("a needle to keep");
    let cleared = home.panel(&[cmd("f"), typed("needle"), cmd("Backspace")]);
    assert!(path.exists(), "⌘⌫ cleared the typed query, not the note");
    assert_eq!(text(&cleared, "field"), Some(""));

    let back = home.panel(&[cmd("f"), typed("needle"), cmd_shift("Backspace"), cmd("z")]);
    assert_eq!(text(&back, "toast"), Some("Restored"));
    assert_eq!(text(&back, "title"), Some("a needle to keep"));
    assert!(path.exists());
}

fn files(root: &Path) -> usize {
    fs::read_dir(root).map_or(0, |entries| entries.count())
}

#[test]
fn the_undo_ends_after_five_seconds() {
    let home = Home::new();
    let path = home.seed("too late");
    let mut events = vec![key("Down"), cmd("Backspace")];
    events.extend((0..9).map(|_| key("Down")));
    events.push(cmd("z"));
    home.panel(&events);
    assert!(!path.exists());
    assert_eq!(files(&home.trash), 1);
}
