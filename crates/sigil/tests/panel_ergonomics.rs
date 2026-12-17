//! Headless runs of the Notes list, ⌘F, ⌘C, links and the Summary's row actions.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use sigil_core::{Config, Note, Paths, Source, Store};

const NOW: &str = "2026-11-13T09:00:00Z";
const LINKED: &str = "needle in the haystack\nsee https://example.com/needle.";

struct Run {
    tree: Value,
    stderr: String,
}

impl Run {
    fn element(&self, key: &str) -> Option<&Value> {
        elements(&self.tree).iter().find(|e| e["key"] == key)
    }

    fn text(&self, key: &str) -> Option<&str> {
        self.element(key)?["text"].as_str()
    }

    fn texts(&self) -> Vec<&str> {
        let all = elements(&self.tree).iter();
        all.filter_map(|e| e["text"].as_str()).collect()
    }
}

fn elements(tree: &Value) -> &Vec<Value> {
    tree["elements"].as_array().expect("elements")
}

/// Summons the panel, plays `events` from 1.5 s on, a second apart so no two taps read as a
/// double click, and returns the tree 0.7 s after the last, while a toast it raised still shows.
fn panel(home: &Path, events: &[Value]) -> Run {
    let mut script = vec![json!({"t": 0.3, "type": "shortcut", "chord": "cmd+shift+space"})];
    for (at, event) in events.iter().enumerate() {
        let mut event = event.clone();
        event["t"] = json!(1.5 + at as f64);
        script.push(event);
    }
    let end = 1.2 + events.len().max(1) as f64;
    script.push(json!({"t": end, "type": "mark", "name": "end"}));
    let file = home.join("ergonomics-lane.json");
    let tree = home.join("ergonomics-tree.json");
    let displays = json!([{"id": 1, "frame": [0, 0, 1280, 800], "scale": 2, "primary": true}]);
    fs::write(
        &file,
        json!({"displays": displays, "events": script}).to_string(),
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
        .arg(&file)
        .args(["--realtime", "--tree"])
        .arg(&tree)
        .args(["--at", "mark:end"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "{stderr}");
    Run {
        tree: serde_json::from_slice(&fs::read(tree).unwrap()).unwrap(),
        stderr,
    }
}

fn tap(key: &str) -> Value {
    json!({"type": "tap", "key": key})
}

fn key(name: &str) -> Value {
    json!({"type": "key", "name": name})
}

fn cmd(name: &str) -> Value {
    json!({"type": "key", "name": name, "cmd": true})
}

fn typed(text: &str) -> Value {
    json!({"type": "type", "text": text, "every": 0.01})
}

fn home() -> (tempfile::TempDir, Paths) {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    (home, paths)
}

fn seed(paths: &Paths, words: &str, created: &str) -> PathBuf {
    let mut note = Note::new(words, Source::Cli);
    note.created = created.parse().unwrap();
    Store::new(paths.clone()).commit(&note).unwrap()
}

/// The element key of a note's row.
fn row_key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\u{2215}")
}

#[test]
fn settings_has_no_tag_rules() {
    let (home, _) = home();
    let run = panel(home.path(), &[cmd("4")]);
    assert!(run.texts().contains(&"General"), "{:?}", run.texts());
    assert!(run.texts().contains(&"Open config.yaml"));
    assert!(!run.texts().contains(&"Tags"));
    assert!(!run.texts().contains(&"Add tag rule…"));
}

#[test]
fn the_keys_beside_the_day_step_it_and_leave_the_field_focused() {
    let (home, paths) = home();
    seed(&paths, "today's note", NOW);
    seed(&paths, "yesterday's note", "2026-11-12T09:00:00Z");

    let today = panel(home.path(), &[]);
    assert_eq!(today.text("label"), Some("Today"));
    assert_eq!(today.text("saved"), Some("2 notes · ⌘F search"));
    assert!(today.texts().contains(&"Yesterday"));
    assert!(today.texts().contains(&"yesterday's note"));
    assert_ne!(today.element("day-next").unwrap()["role"], "button");
    assert_eq!(today.element("day-prev").unwrap()["role"], "button");

    let earlier = panel(home.path(), &[tap("day-prev")]);
    assert_eq!(earlier.text("label"), Some("Yesterday"));
    assert_eq!(earlier.element("field").unwrap()["focused"], true);

    let back = panel(home.path(), &[tap("day-prev"), tap("day-next")]);
    assert_eq!(back.text("label"), Some("Today"));
}

#[test]
fn a_click_picks_a_note_and_a_second_click_lets_it_go() {
    let (home, paths) = home();
    let row = row_key(&seed(&paths, "first line\nsecond line", NOW));

    let picked = panel(home.path(), &[tap(&row)]);
    assert_eq!(picked.text("title"), Some("first line\nsecond line"));

    let released = panel(home.path(), &[tap(&row), tap(&row)]);
    assert_eq!(released.text("title"), Some("first line"));
    assert!(released.element("editing").is_none(), "no edit started");
}

#[test]
fn cmd_f_searches_saved_notes_and_escape_brings_the_draft_back() {
    let (home, paths) = home();
    seed(&paths, "an older needle", "2026-11-02T09:00:00Z");
    seed(&paths, "something else", NOW);
    let search = [typed("half a thought"), cmd("f"), typed("needle")];

    let found = panel(home.path(), &search);
    assert_eq!(found.text("field"), Some("needle"));
    assert_eq!(found.text("label"), Some("Results"));
    assert_eq!(found.text("title"), Some("an older needle"));
    assert!(found.texts().contains(&"2 Nov"), "{:?}", found.texts());
    assert!(!found.texts().contains(&"something else"));
    assert_eq!(found.text("saved"), Some("Searching all notes"));
    assert!(found.element("editing").is_some(), "the chip names it");

    // A fresh home, because the run above left its draft behind.
    let (home, paths) = self::home();
    seed(&paths, "an older needle", "2026-11-02T09:00:00Z");
    let mut back = search.to_vec();
    back.push(key("Escape"));
    let back = panel(home.path(), &back);
    assert_eq!(back.text("field"), Some("half a thought"));
    assert_eq!(back.text("label"), Some("Recent"));
    assert_eq!(back.text("title"), Some("an older needle"));
    assert!(back.element("editing").is_none());
    assert_eq!(back.text("saved"), Some("⇧↵ new line · Saved locally"));
}

#[test]
fn enter_in_a_search_edits_the_found_note() {
    let (home, paths) = home();
    seed(&paths, "an older needle", "2026-11-02T09:00:00Z");
    let run = panel(home.path(), &[cmd("f"), typed("needle"), key("Enter")]);
    assert_eq!(run.text("field"), Some("an older needle"));
    assert_eq!(run.text("label"), Some("Recent"), "the search closed");
}

#[test]
fn cmd_c_on_an_empty_field_copies_the_picked_note() {
    let (home, paths) = home();
    seed(&paths, "copy me", NOW);
    let nothing = panel(home.path(), &[cmd("c")]);
    assert!(nothing.element("toast").is_none(), "nothing picked");

    let copied = panel(home.path(), &[key("Down"), cmd("c")]);
    assert_eq!(copied.text("toast"), Some("Copied"));
}

#[test]
fn a_note_with_an_address_has_a_link_action_that_opens_it() {
    let (home, paths) = home();
    let row = row_key(&seed(&paths, LINKED, NOW));
    let clicked = panel(home.path(), &[tap("action-link")]);
    assert!(
        clicked
            .stderr
            .contains("not opening https://example.com/needle\n"),
        "{}",
        clicked.stderr
    );
    let chord = json!({"type": "key", "name": "o", "cmd": true, "shift": true});
    let keyed = panel(home.path(), &[tap(&row), chord]);
    assert!(
        keyed
            .stderr
            .contains("not opening https://example.com/needle\n"),
        "{}",
        keyed.stderr
    );
}

/// A summary agent that is never asked, over a saved state with one stream of two threads, one
/// thread on its own and one resting.
fn seed_summary(home: &Path, paths: &Paths) {
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
    );
    fs::write(paths.config_file(), yaml).unwrap();
    let thread = |id: u32, title: &str, stream: Option<u32>, at: &str| {
        json!({"id": id, "title": title, "status": "open", "with": "you", "stream": stream,
            "next": null, "due": null,
            "cites": [{"key": {"path": format!("{id}.md")}, "at": at, "author": "user"}]})
    };
    let recent = "2026-11-13T08:00:00Z";
    let state = json!({
        "format": 5, "updated": "2026-11-13T08:30:00Z", "reduced": [],
        "attempted": "2026-11-13T08:30:00Z", "next_thread": 5, "next_stream": 2,
        "focus": null, "plan": null,
        "streams": [{"id": 1, "name": "Integrations", "gist": "CSV in review"}],
        "threads": [
            thread(1, "CSV import", Some(1), recent),
            thread(2, "Integration mappers", Some(1), recent),
            thread(3, "Parser docs", None, recent),
            thread(4, "Old idea", None, "2026-10-01T08:00:00Z"),
        ]
    });
    let dir = home.join("state/summary");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), state.to_string()).unwrap();
}

fn bodies(paths: &Paths) -> String {
    fn walk(dir: &Path, out: &mut String) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "md") {
                out.push_str(&fs::read_to_string(&path).unwrap());
            }
        }
    }
    let mut out = String::new();
    walk(&paths.notes, &mut out);
    out
}

#[test]
fn a_stream_shows_a_chevron_and_a_row_can_be_dropped() {
    let (home, paths) = home();
    seed_summary(home.path(), &paths);

    let closed = panel(home.path(), &[]);
    assert_eq!(closed.text("summary-stream-0"), Some("Integrations"));
    assert_eq!(closed.text("summary-chevron-0"), Some("▸"));
    assert_eq!(closed.text("summary-count-0"), Some("· 2"));
    assert!(closed.element("summary-chevron-1").is_none(), "standalone");

    let open = panel(home.path(), &[tap("stream-s1")]);
    assert_eq!(open.text("summary-chevron-0"), Some("▾"));
    assert_eq!(open.text("summary-count-0"), Some("· 2"));

    let dropped = panel(home.path(), &[tap("action-drop")]);
    assert_eq!(dropped.text("meta"), Some("dropped"));
    assert_eq!(dropped.element("field").unwrap()["focused"], true);
    assert!(bodies(&paths).contains("Dropped: Parser docs"));
}

#[test]
fn a_picked_resting_chip_opens_under_the_ribbon_with_its_actions() {
    let (home, paths) = home();
    seed_summary(home.path(), &paths);
    let picked = panel(home.path(), &[tap("thread-t4")]);
    assert!(picked.element("resting-detail").is_some());
    assert!(picked.text("detail").is_some_and(|d| d.contains("1 note")));
    assert_eq!(picked.element("field").unwrap()["focused"], true);
}

#[test]
fn continue_preserves_a_draft_and_the_next_capture_is_independent() {
    let (home, paths) = home();
    let original = seed(&paths, "Why does the river bend?", "2026-11-11T12:00:00Z");
    let store = Store::new(paths.clone());
    let parent = store.read(&original).unwrap().1.id().unwrap();
    let run = panel(
        home.path(),
        &[
            typed("independent draft"),
            tap(&row_key(&original)),
            cmd("Enter"),
            tap("continue"),
            typed("It follows softer rock"),
            key("Enter"),
        ],
    );
    assert_eq!(
        run.text("field"),
        Some("independent draft"),
        "{:?}",
        run.texts()
    );
    let (index, _) = sigil_index::Index::rebuild(&paths).unwrap();
    let captures = index.captures(jiff::Timestamp::MAX).unwrap();
    assert_eq!(captures.len(), 2, "{:?}", run.texts());
    assert_eq!(captures[0].parent, Some(parent));
    assert_eq!(captures[0].title, "It follows softer rock");
    drop(index);
    let saved = panel(home.path(), &[key("Enter")]);
    assert_eq!(saved.text("field").unwrap_or(""), "");
    let (index, _) = sigil_index::Index::rebuild(&paths).unwrap();
    let captures = index.captures(jiff::Timestamp::MAX).unwrap();
    assert_eq!(captures.len(), 3);
    assert_eq!(captures[0].title, "independent draft");
    assert_eq!(captures[0].parent, None);
}

#[test]
fn history_crosses_days_and_cancel_returns_to_the_capture() {
    let (home, paths) = home();
    let original = seed(&paths, "Why does the river bend?", "2026-11-11T12:00:00Z");
    let store = Store::new(paths.clone());
    let parent = store.read(&original).unwrap().1.id().unwrap();
    let mut next = Note::new("It follows softer rock", Source::Panel);
    next.created = NOW.parse().unwrap();
    next.extra
        .insert("continues".into(), parent.to_string().into());
    store.commit(&next).unwrap();
    let run = panel(
        home.path(),
        &[
            key("Down"),
            cmd("Enter"),
            key("Up"),
            key("Enter"),
            typed("reconsider"),
            key("Escape"),
        ],
    );
    assert_eq!(run.text("field").unwrap_or(""), "");
    assert!(
        run.texts().contains(&"Why does the river bend?"),
        "{:?}",
        run.texts()
    );
    assert!(run.texts().contains(&"It follows softer rock"));
    assert!(run.element("continue").is_some());
}

#[test]
fn unlink_and_undo_work_without_an_agent() {
    let (home, paths) = home();
    let store = Store::new(paths.clone());
    let path = seed(&paths, "Earlier idea", "2026-11-10T09:00:00Z");
    let mut note = Note::new("Latest idea", Source::Panel);
    let id = store.read(&path).unwrap().1.id().unwrap();
    note.created = NOW.parse().unwrap();
    note.extra.insert("continues".into(), id.to_string().into());
    store.commit(&note).unwrap();
    let run = panel(
        home.path(),
        &[key("Down"), cmd("Enter"), tap("separate"), tap("separate")],
    );
    assert!(
        run.texts().contains(&"Earlier idea"),
        "{:?} {}",
        run.texts(),
        run.stderr
    );
    assert!(run.texts().contains(&"Link restored"), "{:?}", run.texts());
    let (index, _) = sigil_index::Index::rebuild(&paths).unwrap();
    assert_eq!(
        index.captures(jiff::Timestamp::MAX).unwrap()[0].parent,
        Some(id)
    );
}

#[test]
fn summary_is_readable_without_an_agent_or_a_filing_step() {
    let (home, paths) = home();
    let parent = seed(&paths, "Why does the river bend?", "2026-11-02T12:00:00Z");
    let store = Store::new(paths.clone());
    let mut next = Note::new("It follows softer rock", Source::Panel);
    next.created = NOW.parse().unwrap();
    next.extra.insert(
        "continues".into(),
        store
            .read(&parent)
            .unwrap()
            .1
            .id()
            .unwrap()
            .to_string()
            .into(),
    );
    store.commit(&next).unwrap();
    seed(&paths, "How do birds navigate?", "2026-11-12T08:00:00Z");
    seed(
        &paths,
        "Idea: a field guide in the margins",
        "2026-10-12T08:00:00Z",
    );
    let view = panel(home.path(), &[tap("view-summary"), key("Down")]);
    assert_eq!(
        view.text("continue-heading"),
        Some("Continue"),
        "{:?}",
        view.texts()
    );
    assert_eq!(view.text("questions-heading"), Some("Open questions"));
    assert_eq!(view.text("resurface-heading"), Some("Worth revisiting"));
    assert!(view.texts().contains(&"It follows softer rock"));
    assert!(view.texts().contains(&"How do birds navigate?"));
    assert!(view.element("key-done").is_none());
    assert!(view.element("projects").is_none());
    let reading = panel(
        home.path(),
        &[tap("view-summary"), key("Down"), key("Enter")],
    );
    assert!(
        reading.texts().contains(&"Why does the river bend?"),
        "{:?}",
        reading.texts()
    );
    assert!(reading.element("continue").is_some());
}

fn rect(el: &Value) -> [f64; 4] {
    serde_json::from_value(el["rect"].clone()).unwrap()
}

#[test]
fn local_summary_fits_open_questions_without_clipping_and_wraps_picked_unbroken_titles() {
    let (home, paths) = home();
    let store = Store::new(paths.clone());
    let first = seed(
        &paths,
        "Why does the reporting query scan six months of data?",
        "2026-11-01T10:00:00Z",
    );
    let mut mid = Note::new("Added an index on created_at", Source::Panel);
    mid.created = "2026-11-11T10:00:00Z".parse().unwrap();
    mid.extra.insert(
        "continues".into(),
        store
            .read(&first)
            .unwrap()
            .1
            .id()
            .unwrap()
            .to_string()
            .into(),
    );
    let mid_path = store.commit(&mid).unwrap();
    let mut latest = Note::new("The new query can be tested now.", Source::Panel);
    latest.created = "2026-11-12T10:00:00Z".parse().unwrap();
    latest.extra.insert(
        "continues".into(),
        store
            .read(&mid_path)
            .unwrap()
            .1
            .id()
            .unwrap()
            .to_string()
            .into(),
    );
    store.commit(&latest).unwrap();
    seed(
        &paths,
        "The field guide reads better with sketches in the margins.",
        "2026-11-11T09:00:00Z",
    );
    seed(
        &paths,
        "Idea: start the guide with the first bird I heard this spring.",
        "2026-10-20T09:00:00Z",
    );
    seed(
        &paths,
        "How do starlings agree on a direction?",
        "2026-11-09T09:00:00Z",
    );
    let last_path = seed(
        &paths,
        "Could the smallest prototype work offline?",
        "2026-11-08T09:00:00Z",
    );
    let last_id = store.read(&last_path).unwrap().1.id().unwrap();

    let summary = panel(home.path(), &[tap("view-summary")]);
    let sections = rect(summary.element("sections").unwrap());
    let last_line = rect(summary.element(&format!("original-{last_id}")).unwrap());
    assert!(
        last_line[1] >= sections[1] && last_line[1] + last_line[3] <= sections[1] + sections[3],
        "final Open questions line must fit inside sections without clipping: {last_line:?} in {sections:?}"
    );

    let (home, paths) = self::home();
    let store = Store::new(paths.clone());
    let unbroken = "https://example.com/very/long/unbroken/path/without/any/spaces/at/all/to/check/clipping/behavior/in/sigil/panel/reading_view.rs";
    let note_path = seed(&paths, unbroken, "2026-11-12T10:00:00Z");
    let note_id = store.read(&note_path).unwrap().1.id().unwrap();
    let key_name = format!("original-{note_id}");

    let collapsed = panel(home.path(), &[tap("view-summary")]);
    let collapsed_line = rect(collapsed.element(&key_name).unwrap());
    assert_eq!(collapsed_line[3], 23.0, "unpicked row stays one line");

    let picked = panel(home.path(), &[tap("view-summary"), key("Down")]);
    let picked_line = rect(picked.element(&key_name).unwrap());
    let date = rect(
        elements(&picked.tree)
            .iter()
            .find(|e| e["text"] == "Yesterday")
            .unwrap(),
    );
    assert!(
        picked_line[3] > 23.0,
        "picked unbroken title wraps: {picked_line:?}"
    );
    assert!(
        picked_line[0] + picked_line[2] <= date[0],
        "wrapped title stays clear of date: {picked_line:?} vs {date:?}"
    );
}

#[test]
fn notes_list_and_history_wrap_unbroken_paths_without_colliding_with_actions() {
    let (home, paths) = home();
    let unbroken = "https://example.com/very/long/unbroken/path/without/any/spaces/at/all/to/check/clipping/behavior/in/sigil/panel/notes_view.rs";
    seed(&paths, unbroken, NOW);

    let collapsed = panel(home.path(), &[]);
    let collapsed_title = rect(collapsed.element("title").unwrap());
    let action = rect(collapsed.element("action-link").unwrap());
    assert_eq!(collapsed_title[3], 20.0, "unpicked row stays one line");
    assert!(
        collapsed_title[0] + collapsed_title[2] < action[0],
        "unpicked title stays clear of trailing actions: {collapsed_title:?} vs {action:?}"
    );

    let picked = panel(home.path(), &[key("Down")]);
    let picked_title = rect(picked.element("title").unwrap());
    let picked_action = rect(picked.element("action-link").unwrap());
    assert!(
        picked_title[3] > 20.0,
        "picked unbroken URL wraps inside its column: {picked_title:?}"
    );
    assert!(
        picked_title[0] + picked_title[2] <= picked_action[0],
        "wrapped note stays clear of trailing actions: {picked_title:?} vs {picked_action:?}"
    );

    let history = panel(home.path(), &[key("Down"), cmd("Enter")]);
    let list = rect(history.element("list").unwrap());
    let body = rect(
        elements(&history.tree)
            .iter()
            .find(|e| e["text"] == unbroken)
            .unwrap(),
    );
    assert!(body[3] > 22.0, "history wraps unbroken text: {body:?}");
    assert!(
        body[0] + body[2] <= list[0] + list[2],
        "history text stays inside list: {body:?} in {list:?}"
    );
}
