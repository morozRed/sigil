use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use sigil_core::{Config, Note, Paths, Source, Store};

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

const REPLY: &str = r#"{"threads": [{"id": "+1", "title": "Router race fixed", "status": "done", "cite": ["n1"]}]}"#;

#[test]
fn today_is_opt_in_and_shows_the_sections_from_a_fake_reply() {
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
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--record\", {:?}, \"--reply\", {}]\n",
        agent.display().to_string(),
        record.display().to_string(),
        serde_json::to_string(REPLY).unwrap()
    );
    fs::write(paths.config_file(), &yaml).unwrap();
    let off = panel(home.path(), summon(), &[]);
    assert!(text(&off, "summary-done-0").is_none());
    assert!(!record.exists(), "having a profile must not opt in");
    fs::write(
        paths.config_file(),
        format!("{yaml}summary:\n  agent: fake\n"),
    )
    .unwrap();
    let on = panel(home.path(), summon(), &[]);
    assert_eq!(text(&on, "summary-done").as_deref(), Some("Done recently"));
    assert_eq!(
        text(&on, "summary-done-0").as_deref(),
        Some("Router race fixed")
    );
    assert_eq!(text(&on, "tail").as_deref(), Some(" · today"));
    assert_eq!(
        text(&on, "label").as_deref(),
        Some("Where things stand · as of 09:00")
    );
    let transcript = fs::read(&record).unwrap();
    assert!(String::from_utf8_lossy(&transcript).contains("The router race is fixed."));
    let second = panel(home.path(), summon(), &[]);
    assert_eq!(
        text(&second, "summary-done-0").as_deref(),
        Some("Router race fixed")
    );
    assert_eq!(
        fs::read(record).unwrap(),
        transcript,
        "a summon with no new notes must not start another turn"
    );
}

fn rect(tree: &Value, key: &str) -> [f64; 4] {
    let element = tree["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|element| element["key"] == key)
        .unwrap_or_else(|| panic!("{key} is in the tree"));
    serde_json::from_value(element["rect"].clone()).unwrap()
}

/// A saved state with more open threads than fit, each with a long next step saved before the
/// cap, so the Summary has to cut lines and scroll. Every thread is invented. The notes folder is empty, so a summon
/// shows the state without asking the agent.
fn seed_long_state(home: &Path) {
    let cite = |name: &str, at: &str| json!([{"key": {"path": format!("{name}.md")}, "at": at, "author": "user"}]);
    let mut threads: Vec<Value> = (1..=12)
        .map(|n| {
            json!({
                "id": n,
                "title": format!("Move export job {n} to the new storage bucket"),
                "status": "open",
                "next": "ask the platform team which bucket policy covers the archive and whether retention needs a ticket first",
                "due": null,
                "cites": cite(&format!("open-{n}"), "2026-11-12T10:00:00Z"),
            })
        })
        .collect();
    threads.push(json!({
        "id": 13, "title": "Draft the migration plan for the billing tables", "status": "doing",
        "next": null, "due": null, "cites": cite("plan", "2026-11-13T08:00:00Z"),
    }));
    threads.push(json!({
        "id": 14, "title": "Sent the contract redlines back to legal",
        "status": {"done": {"on": "2026-11-13", "by": "user"}}, "next": null, "due": null,
        "cites": cite("done", "2026-11-13T07:00:00Z"),
    }));
    let state = json!({
        "format": 3, "updated": "2026-11-13T08:30:00Z", "reduced": [],
        "attempted": "2026-11-13T08:30:00Z", "next_thread": 15, "focus": null,
        "plan": {"day": "2026-11-13", "items": [13]}, "threads": threads,
    });
    let dir = home.join("state/summary");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), state.to_string()).unwrap();
}

#[test]
fn long_lines_stay_one_line_and_the_last_section_scrolls_clear_of_the_footer() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
    );
    fs::write(paths.config_file(), &yaml).unwrap();
    seed_long_state(home.path());
    let tree = panel(home.path(), summon(), &[]);

    let open = rect(&tree, "summary-open-0");
    assert_eq!(open[3], 22.0, "an unpicked line is one line tall: {open:?}");
    assert!(
        text(&tree, "detail").is_none(),
        "nothing is picked, so no next step shows"
    );
    assert_eq!(
        rect(&tree, "summary-plan-0")[0],
        open[0],
        "a plan of one item has no number column"
    );
    assert!(
        text(&tree, "summary-open-11").is_some(),
        "every open thread shows"
    );

    let foot = rect(&tree, "foot");
    let sections = rect(&tree, "sections");
    assert!(
        sections[1] + sections[3] <= foot[1],
        "the scrolling body ends above the footer: {sections:?}, {foot:?}"
    );
    assert!(
        rect(&tree, "summary-done-0")[1] > sections[1] + sections[3],
        "before scrolling, the last section is below the fold"
    );

    let to_the_end = json!({"t": 1.5, "type": "wheel", "key": "sections", "dy": -4000});
    let scrolled = panel(home.path(), summon(), &[to_the_end]);
    let sections = rect(&scrolled, "sections");
    let done = rect(&scrolled, "summary-done-0");
    assert!(
        done[1] >= sections[1] && done[1] + done[3] <= sections[1] + sections[3],
        "scrolled to the end, the last section shows whole: {done:?} in {sections:?}"
    );
    assert!(done[1] + done[3] <= rect(&scrolled, "foot")[1]);
}

#[test]
fn a_picked_thread_opens_to_its_short_next_step() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
    );
    fs::write(paths.config_file(), &yaml).unwrap();
    seed_long_state(home.path());
    let down = |t: f64| json!({"t": t, "type": "key", "name": "Down"});
    let tree = panel(home.path(), summon(), &[down(1.0), down(1.1)]);

    assert_eq!(
        text(&tree, "detail").as_deref(),
        Some("next: ask the platform team which bucket policy covers the…"),
        "the second Down picks the first open thread, whose next step is cut at a word"
    );
    assert_eq!(
        rect(&tree, "summary-open-1")[3],
        22.0,
        "the line under it stays one line"
    );
    let (title, detail) = (rect(&tree, "summary-open-0"), rect(&tree, "detail"));
    assert_eq!(title[3], 22.0, "the picked title fits on its line");
    assert!(
        detail[1] >= title[1] + title[3],
        "the next step opens under the title: {detail:?} under {title:?}"
    );
}

fn prompts(record: &Path) -> usize {
    fs::read_to_string(record)
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains("session/prompt"))
        .count()
}

#[test]
fn a_press_on_the_star_runs_the_summary_inside_the_refresh_interval_once() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let store = Store::new(paths.clone());
    let capture = |words: &str| {
        let mut note = Note::new(words, Source::Cli);
        note.created = NOW.parse().unwrap();
        store.commit(&note).unwrap();
    };
    capture("The router race is back.");
    let record = home.path().join("acp.jsonl");
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--delay-ms\", \"600\", \"--record\", {:?}, \"--reply\", {}]\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
        record.display().to_string(),
        serde_json::to_string(REPLY).unwrap()
    );
    fs::write(paths.config_file(), &yaml).unwrap();
    panel(home.path(), summon(), &[]);
    assert_eq!(prompts(&record), 1, "the first summon reads the note");

    capture("Still on the router race.");
    panel(home.path(), summon(), &[]);
    assert_eq!(
        prompts(&record),
        1,
        "a summon inside summary.refresh_minutes asks nothing"
    );

    let press = |t: f64| json!({"t": t, "type": "tap", "key": "star"});
    panel(home.path(), summon(), &[press(1.2), press(1.4)]);
    assert_eq!(
        prompts(&record),
        2,
        "a press runs it now, and a second press while it runs adds nothing"
    );

    panel(home.path(), summon(), &[press(1.2)]);
    assert_eq!(
        prompts(&record),
        3,
        "with no new note a press still rereads every note, so the star always spins"
    );
}

fn element<'a>(tree: &'a Value, key: &str) -> &'a Value {
    tree["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|element| element["key"] == key)
        .unwrap_or_else(|| panic!("{key} is in the tree"))
}

#[test]
fn the_star_is_a_refresh_button_that_leaves_the_field_focused_and_the_first_run_says_nothing_yet() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let mut note = Note::new("The router race is back.", Source::Cli);
    note.created = NOW.parse().unwrap();
    Store::new(paths.clone()).commit(&note).unwrap();
    let off = panel(home.path(), summon(), &[]);
    assert_eq!(
        element(&off, "star")["inert"],
        true,
        "no summary agent, no button"
    );

    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--delay-ms\", \"10000\", \"--reply\", {}]\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
        serde_json::to_string(REPLY).unwrap()
    );
    fs::write(paths.config_file(), &yaml).unwrap();
    let pick_summary = json!({"t": 1.0, "type": "tap", "key": "view-summary"});
    let press = json!({"t": 1.5, "type": "tap", "key": "star"});
    let tree = panel(home.path(), summon(), &[pick_summary, press]);
    let star = element(&tree, "star");
    assert_eq!(star["role"], "button");
    assert_eq!(star["inert"], false);
    assert_eq!(element(&tree, "field")["focused"], true);
    assert_eq!(text(&tree, "empty").as_deref(), Some("Nothing yet"));
}

#[test]
fn an_empty_notes_folder_says_nothing_is_open_instead_of_waiting() {
    let home = tempfile::tempdir().unwrap();
    let config = Config::default();
    let paths = Paths::new(home.path().into(), &config);
    paths.ensure().unwrap();
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
    );
    fs::write(paths.config_file(), &yaml).unwrap();
    let pick_summary = json!({"t": 1.0, "type": "tap", "key": "view-summary"});
    let tree = panel(home.path(), summon(), &[pick_summary]);
    assert_eq!(text(&tree, "empty").as_deref(), Some("Nothing open"));
}

/// A home whose summary agent is the fake one, answering every batch with `reply`.
fn with_fake_agent(home: &Path, reply: &str) {
    let paths = Paths::new(home.into(), &Config::default());
    paths.ensure().unwrap();
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\n    args: [\"--reply\", {}]\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
        serde_json::to_string(reply).unwrap()
    );
    fs::write(paths.config_file(), yaml).unwrap();
}

/// Every note body under the notes folder.
fn bodies(home: &Path) -> Vec<String> {
    fn walk(dir: &Path, out: &mut Vec<String>) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "md") {
                let text = fs::read_to_string(&path).unwrap();
                out.push(text.rsplit("---\n").next().unwrap().trim().to_owned());
            }
        }
    }
    let mut out = Vec::new();
    walk(&home.join("notes"), &mut out);
    out
}

/// The tree at `mark` of a lane in `scripts/lanes`.
fn run_lane(home: &Path, lane: &str, mark: &str) -> Value {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("scripts/lanes/{lane}.json"));
    let tree = home.join(format!("{lane}-{mark}.json"));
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

#[test]
fn a_picked_thread_closes_with_cmd_d_into_a_done_capture() {
    let home = tempfile::tempdir().unwrap();
    with_fake_agent(
        home.path(),
        r#"{"threads": [{"id": "+1", "title": "Parser docs", "status": "open", "cite": ["n1"]}]}"#,
    );
    let mut note = Note::new("Parser docs need a section on errors.", Source::Cli);
    note.created = NOW.parse().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    Store::new(paths).commit(&note).unwrap();
    let closed = run_lane(home.path(), "summary_close", "closed");
    assert_eq!(
        text(&closed, "summary-open-0").as_deref(),
        Some("Parser docs · done"),
        "done at once"
    );
    assert_eq!(element(&closed, "field")["focused"], true);
    element(&closed, "key-done");
    assert!(
        bodies(home.path()).contains(&"Done: Parser docs".to_owned()),
        "{:?}",
        bodies(home.path())
    );
}
