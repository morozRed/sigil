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
    panel_in_tz(home, "UTC", opening, events)
}

fn panel_in_tz(home: &Path, tz: &str, opening: Value, events: &[Value]) -> Value {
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
        .env("TZ", tz)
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
fn today_is_opt_in_and_shows_the_brief_from_a_fake_reply() {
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
    assert!(text(&off, "summary-landed-0").is_none());
    assert!(!record.exists(), "having a profile must not opt in");
    fs::write(
        paths.config_file(),
        format!("{yaml}summary:\n  agent: fake\n"),
    )
    .unwrap();
    let on = panel(home.path(), summon(), &[]);
    assert_eq!(text(&on, "summary-landed-label").as_deref(), Some("Landed"));
    assert_eq!(
        text(&on, "summary-landed-0").as_deref(),
        Some("Router race fixed")
    );
    assert_eq!(
        text(&on, "label").as_deref(),
        Some("Fri morning · 1 landed this week")
    );
    assert_eq!(text(&on, "as-of").as_deref(), Some("as of 09:00"));
    let transcript = fs::read(&record).unwrap();
    assert!(String::from_utf8_lossy(&transcript).contains("The router race is fixed."));
    let second = panel(home.path(), summon(), &[]);
    assert_eq!(
        text(&second, "summary-landed-0").as_deref(),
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

/// A saved v5 state with more standalone threads than fit, each with a long next step, so the
/// Summary has to cut lines and scroll.
fn seed_long_state(home: &Path) {
    let cite = |name: &str, at: &str| json!([{"key": {"path": format!("{name}.md")}, "at": at, "author": "user"}]);
    let mut threads: Vec<Value> = (1..=12)
        .map(|n| {
            json!({
                "id": n,
                "title": format!("Move export job {n} to the new storage bucket"),
                "status": "open",
                "with": "you",
                "stream": null,
                "next": "ask the platform team which bucket policy covers the archive and whether retention needs a ticket first",
                "due": null,
                "cites": cite(&format!("open-{n}"), "2026-11-12T10:00:00Z"),
            })
        })
        .collect();
    threads.push(json!({
        "id": 13, "title": "Draft the migration plan for the billing tables", "status": "doing",
        "with": "you", "stream": null, "next": null, "due": null,
        "cites": cite("plan", "2026-11-13T08:00:00Z"),
    }));
    threads.push(json!({
        "id": 14, "title": "Sent the contract redlines back to legal",
        "status": {"done": {"on": "2026-11-13", "by": "user"}},
        "with": "you", "stream": null, "next": null, "due": null,
        "cites": cite("done", "2026-11-13T07:00:00Z"),
    }));
    let state = json!({
        "format": 5, "updated": "2026-11-13T08:30:00Z", "reduced": [],
        "attempted": "2026-11-13T08:30:00Z", "next_thread": 15, "next_stream": 1,
        "focus": null, "plan": {"day": "2026-11-13", "items": [13]},
        "streams": [], "threads": threads,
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

    let first = rect(&tree, "summary-stream-0");
    assert_eq!(
        first[3], 22.0,
        "an unpicked line is one line tall: {first:?}"
    );
    assert!(
        text(&tree, "detail").is_none(),
        "nothing is picked, so no detail shows"
    );
    assert!(
        text(&tree, "summary-stream-12").is_some(),
        "every open row shows"
    );

    let foot = rect(&tree, "foot");
    let sections = rect(&tree, "sections");
    assert!(
        sections[1] + sections[3] <= foot[1],
        "the scrolling body ends above the footer: {sections:?}, {foot:?}"
    );
    assert!(
        rect(&tree, "summary-landed-0")[1] > sections[1] + sections[3],
        "before scrolling, the landed ribbon is below the fold"
    );

    let to_the_end = json!({"t": 1.5, "type": "wheel", "key": "sections", "dy": -4000});
    let scrolled = panel(home.path(), summon(), &[to_the_end]);
    let sections = rect(&scrolled, "sections");
    let landed = rect(&scrolled, "summary-landed-0");
    assert!(
        landed[1] >= sections[1] && landed[1] + landed[3] <= sections[1] + sections[3],
        "scrolled to the end, the landed ribbon shows whole: {landed:?} in {sections:?}"
    );
    assert!(landed[1] + landed[3] <= rect(&scrolled, "foot")[1]);
}

fn seed_summary_rows(home: &Path, count: usize, status: Value) {
    with_fake_agent(home, REPLY);
    let threads: Vec<_> = (1..=count)
        .map(|id| {
            json!({
                "id": id, "status": status,
                "title": format!("Project {id} · REVIEW THE MIGRATION PLAN AND CONFIRM OWNERSHIP OF THE NEW STORAGE BUCKETS WITH THE TEAM"),
                "cites": [{"key": {"path": format!("{id}.md")}, "at": "2026-10-01T08:00:00Z", "author": "user"}],
            })
        })
        .collect();
    let state = json!({
        "format": 6, "updated": NOW, "attempted": NOW, "reduced": [],
        "next_thread": count + 1, "next_stream": 1, "streams": [], "threads": threads,
    });
    let dir = home.join("state/summary");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), state.to_string()).unwrap();
}

#[test]
fn resting_rows_scroll_to_the_last_title_and_reveal_its_actions_on_click() {
    let home = tempfile::tempdir().unwrap();
    seed_summary_rows(home.path(), 12, json!("open"));
    let scroll = json!({"t": 1.0, "type": "wheel", "key": "summary-resting-0", "dy": -4000});
    let click = json!({"t": 1.8, "type": "tap", "key": "thread-t12"});
    let tree = panel(home.path(), summon(), &[scroll, click]);
    let [x, y, width, height] = rect(&tree, "sections");
    for i in 0..12 {
        let [left, _, w, _] = rect(&tree, &format!("summary-resting-{i}"));
        assert!(left >= x && left + w <= x + width, "row {i} overflows");
    }
    let title = rect(&tree, "summary-resting-11");
    let detail = rect(&tree, "resting-detail");
    assert!(
        title[1] >= y && detail[1] + detail[3] <= y + height,
        "the expanded row should be fully visible: {title:?}, {detail:?} in {y}..{}",
        y + height
    );
    assert!(
        title[3] > rect(&tree, "summary-resting-10")[3],
        "the picked title wraps"
    );
    assert_eq!(element(&tree, "field")["focused"], true);
}

#[test]
fn landed_titles_wrap_inside_the_scrollable_summary() {
    let home = tempfile::tempdir().unwrap();
    seed_summary_rows(
        home.path(),
        3,
        json!({"done": {"on": "2026-11-13", "by": "user"}}),
    );
    let tree = panel(home.path(), summon(), &[]);
    let landed = rect(&tree, "summary-landed-0");
    let label = rect(&tree, "summary-landed-label");
    assert!(
        landed[3] > label[3],
        "the list is cut to one line: {landed:?}"
    );
    assert_eq!(label[1], landed[1]);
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

    let detail_text = text(&tree, "detail").expect("detail shows");
    assert!(
        detail_text.starts_with("next: ask the platform team which bucket policy covers the…"),
        "{detail_text}"
    );
    assert_eq!(
        rect(&tree, "summary-stream-2")[3],
        22.0,
        "the line under it stays one line"
    );
    let (title, detail) = (rect(&tree, "summary-stream-1"), rect(&tree, "detail"));
    assert!(
        detail[1] >= title[1] + title[3],
        "the detail opens under the row: {detail:?} under {title:?}"
    );
}

#[test]
fn clicking_a_stream_expands_its_threads_and_keeps_the_field_focused() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
    );
    fs::write(paths.config_file(), &yaml).unwrap();
    let state = json!({
        "format": 5, "updated": "2026-11-13T08:30:00Z", "reduced": [],
        "attempted": "2026-11-13T08:30:00Z", "next_thread": 3, "next_stream": 2,
        "focus": null, "plan": null,
        "streams": [{"id": 1, "name": "Integrations", "gist": "CSV in review · mappers next"}],
        "threads": [
            {"id": 1, "title": "CSV import", "status": "open", "with": {"person": "Noor"}, "stream": 1,
             "next": null, "due": null, "cites": [{"key": {"path": "a.md"}, "at": "2026-11-13T08:00:00Z", "author": "user"}]},
            {"id": 2, "title": "Integration mappers", "status": "open", "with": "you", "stream": 1,
             "next": null, "due": null, "cites": [{"key": {"path": "b.md"}, "at": "2026-11-13T08:10:00Z", "author": "user"}]}
        ]
    });
    let dir = home.path().join("state/summary");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), state.to_string()).unwrap();

    let collapsed = panel(home.path(), summon(), &[]);
    assert_eq!(
        text(&collapsed, "summary-stream-0").as_deref(),
        Some("Integrations")
    );
    assert_eq!(
        text(&collapsed, "summary-meta-0").as_deref(),
        Some("Noor · you")
    );
    assert!(text(&collapsed, "summary-thread-0-0").is_none());

    let click_stream = json!({"t": 1.0, "type": "tap", "key": "stream-s1"});
    let expanded = panel(home.path(), summon(), &[click_stream]);
    assert_eq!(
        text(&expanded, "summary-thread-0-0").as_deref(),
        Some("Integration mappers")
    );
    assert_eq!(
        text(&expanded, "summary-thread-0-1").as_deref(),
        Some("CSV import")
    );
    assert_eq!(element(&expanded, "field")["focused"], true);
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
    assert_eq!(prompts(&record), 2, "with no new note a press asks nothing");
    let rebuild = json!({"t": 1.2, "type": "key", "name": "r", "cmd": true, "shift": true});
    panel(home.path(), summon(), &[rebuild]);
    assert_eq!(prompts(&record), 3, "cmd+shift+r rereads every note");
    capture("The router race is gone.");
    let refresh = json!({"t": 1.2, "type": "key", "name": "r", "cmd": true});
    panel(home.path(), summon(), &[refresh]);
    assert_eq!(
        prompts(&record),
        4,
        "cmd+r reads the new note inside the refresh interval"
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
fn the_star_keeps_focus_and_local_captures_visible_during_first_refresh() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let mut note = Note::new("The router race is back.", Source::Cli);
    note.created = NOW.parse().unwrap();
    Store::new(paths.clone()).commit(&note).unwrap();
    let off = panel(home.path(), summon(), &[]);
    let off_star = element(&off, "star");
    assert_eq!(off_star["role"], "button");
    assert_eq!(off_star["inert"], false);
    assert_eq!(
        off_star["label"], "Configure summary in Settings",
        "no summary agent still offers a button that opens Settings"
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
    assert_eq!(text(&tree, "continue-heading").as_deref(), Some("Continue"));
    assert_eq!(
        text(&tree, &format!("original-{}", note.id)).as_deref(),
        Some("The router race is back.")
    );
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
        text(&closed, "meta").as_deref(),
        Some("done"),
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

#[test]
fn parked_streams_fold_under_resting_and_a_blank_context_says_so() {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let yaml = format!(
        "agents:\n  - id: fake\n    command: {:?}\nsummary:\n  agent: fake\n",
        sigil_acp::fake_agent_path().display().to_string(),
    );
    fs::write(paths.config_file(), &yaml).unwrap();
    let cite = |name: &str| json!([{"key": {"path": name}, "at": "2026-11-13T08:00:00Z", "author": "user"}]);
    let state = json!({
        "format": 6, "updated": "2026-11-13T08:30:00Z", "reduced": [],
        "attempted": "2026-11-13T08:30:00Z", "next_thread": 3, "next_stream": 3,
        "focus": null, "plan": null,
        "streams": [{"id": 1, "name": "Integrations", "gist": null},
            {"id": 2, "name": "Old project", "gist": null, "status": "parked"}],
        "threads": [
            {"id": 1, "title": "CSV import", "status": "open", "stream": 1, "next": null, "due": null, "cites": cite("a.md")},
            {"id": 2, "title": "Legacy export", "status": "open", "stream": 2, "next": null, "due": null, "cites": cite("b.md")}
        ]
    });
    let dir = home.path().join("state/summary");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), state.to_string()).unwrap();

    let collapsed = panel(home.path(), summon(), &[]);
    assert_eq!(
        text(&collapsed, "summary-parked-names").as_deref(),
        Some("Old project ▸")
    );
    assert!(text(&collapsed, "summary-stream-1").is_none());
    assert!(text(&collapsed, "context-hint-text").is_some());

    let band = json!({"t": 1.0, "type": "tap", "key": "summary-parked"});
    let stream = json!({"t": 1.5, "type": "tap", "key": "stream-s2"});
    let open = panel(home.path(), summon(), &[band, stream]);
    assert_eq!(
        text(&open, "summary-stream-1").as_deref(),
        Some("Old project")
    );
    assert_eq!(
        text(&open, "summary-thread-1-0").as_deref(),
        Some("Legacy export")
    );
    assert_eq!(element(&open, "field")["focused"], true);

    fs::write(paths.context_file(), "- Role: engineer\n").unwrap();
    let filled = panel(home.path(), summon(), &[]);
    assert!(text(&filled, "context-hint-text").is_none());
}

/// Finds an element with `key` whose rect lies vertically inside `container`.
fn rect_within(tree: &Value, key: &str, container: [f64; 4]) -> [f64; 4] {
    tree["elements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|el| el["key"] == key)
        .map(|el| serde_json::from_value::<[f64; 4]>(el["rect"].clone()).unwrap())
        .find(|r| r[1] >= container[1] - 0.5 && r[1] + r[3] <= container[1] + container[3] + 0.5)
        .unwrap_or_else(|| panic!("{key} inside {container:?}"))
}

#[test]
fn expanded_stream_uses_rail_local_times_compact_step_and_first_line_alignment() {
    let home = tempfile::tempdir().unwrap();
    with_fake_agent(home.path(), REPLY);
    let state = json!({
        "format": 6, "updated": "2026-11-13T08:30:00Z", "reduced": [],
        "attempted": "2026-11-13T08:30:00Z", "next_thread": 5, "next_stream": 2,
        "focus": null, "plan": null,
        "streams": [
            {"id": 1, "name": "Release", "gist": "Review #482, then the flaky CI test"}
        ],
        "threads": [
            {
                "id": 1, "title": "Review requested on #482, retry policy",
                "status": "open", "with": "you", "stream": 1,
                "next": "verify backoff cap before merge", "due": null,
                "cites": [{"key": {"path": "a.md"}, "at": "2026-11-13T08:03:00Z", "author": "user"}]
            },
            {
                "id": 2, "title": "Flaky CI test is blocking the release",
                "status": "open", "with": "you", "stream": 1,
                "next": null, "due": null,
                "cites": [{"key": {"path": "b.md"}, "at": "2026-11-13T08:03:00Z", "author": "user"}]
            },
            {
                "id": 3,
                "title": "Investigate why macOS and Linux release runners time out when parallel cache restoration hits superlongidentifierwithoutanybreakshereatall",
                "status": "open", "with": "you", "stream": 1,
                "next": null, "due": null,
                "cites": [{"key": {"path": "c.md"}, "at": "2026-11-13T07:45:00Z", "author": "user"}]
            },
            {
                "id": 4, "title": "Agent-only changelog sweep",
                "status": "open", "with": "agent", "stream": 1,
                "next": null, "due": null,
                "cites": [{"key": {"path": "d.md"}, "at": "2026-11-13T07:30:00Z", "author": "agent"}]
            }
        ]
    });
    let dir = home.path().join("state/summary");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), state.to_string()).unwrap();

    // Europe/Berlin in November is CET (UTC+1): 08:03Z -> 09:03, 07:45Z -> 08:45.
    let click_stream = json!({"t": 1.0, "type": "tap", "key": "stream-s1"});
    let open = panel_in_tz(
        home.path(),
        "Europe/Berlin",
        summon(),
        std::slice::from_ref(&click_stream),
    );

    assert_eq!(text(&open, "summary-chevron-0").as_deref(), Some("▾"));
    assert_eq!(text(&open, "summary-count-0").as_deref(), Some("· 4"));
    assert_eq!(
        text(&open, "summary-gist-0").as_deref(),
        Some("Review #482, then the flaky CI test")
    );
    assert_eq!(
        text(&open, "summary-thread-time-0-0").as_deref(),
        Some("09:03")
    );
    assert_eq!(
        text(&open, "summary-thread-time-0-1").as_deref(),
        Some("09:03")
    );
    assert_eq!(
        text(&open, "summary-thread-time-0-2").as_deref(),
        Some("08:45")
    );
    assert!(
        text(&open, "summary-thread-time-0-3").is_none(),
        "agent-only thread with missing latest_capture_at omits time text"
    );

    let sections = rect(&open, "sections");
    let header = rect(&open, "stream-s1");
    let threads = rect(&open, "stream-threads-s1");
    assert!(
        (threads[0] - (header[0] + 10.0)).abs() <= 0.5,
        "rail sits ~10pt from header left: header={header:?}, threads={threads:?}"
    );
    assert!(
        (threads[1] - (header[1] + header[3])).abs() <= 0.5,
        "rail starts flush below header: header={header:?}, threads={threads:?}"
    );
    assert!(
        threads[0] + threads[2] <= header[0] + header[2] + 0.5,
        "rail container must not overflow header right edge: header={header:?}, threads={threads:?}"
    );

    let time0 = rect(&open, "summary-thread-time-0-0");
    let title0 = rect(&open, "summary-thread-0-0");
    let row0 = rect(&open, "thread-t1");
    let row1 = rect(&open, "thread-t2");
    assert!(
        (time0[0] - (threads[0] + 14.0)).abs() <= 0.5,
        "time has 14pt inset from rail: threads={threads:?}, time0={time0:?}"
    );
    assert!(
        (time0[2] - 40.0).abs() <= 0.5,
        "time column is 40pt wide: time0={time0:?}"
    );
    assert!(
        (title0[0] - (time0[0] + time0[2] + 12.0)).abs() <= 0.5,
        "12pt gap between time and title: time0={time0:?}, title0={title0:?}"
    );
    let step = row1[1] - row0[1];
    assert!(
        (step - 25.0).abs() <= 1.5,
        "compact ~25pt row step between single-line child rows: row0={row0:?}, row1={row1:?}, step={step}"
    );

    // Long wrapping title aligns time and meta to its first line and stays within sections.
    let row_long = rect(&open, "thread-t3");
    let time_long = rect(&open, "summary-thread-time-0-2");
    let title_long = rect(&open, "summary-thread-0-2");
    let meta_long = rect_within(&open, "meta", row_long);
    assert!(
        title_long[3] > title0[3],
        "long nested title wraps: title0={title0:?}, title_long={title_long:?}"
    );
    assert!(
        title_long[0] + title_long[2] <= sections[0] + sections[2] + 0.5,
        "wrapped nested title stays inside sections: {title_long:?} in {sections:?}"
    );
    assert!(
        (time_long[1] - title_long[1]).abs() <= 0.5,
        "time aligns to first line of wrapped title: time={time_long:?}, title={title_long:?}"
    );
    assert!(
        (meta_long[1] - title_long[1]).abs() <= 1.5,
        "meta aligns to first line of wrapped title: meta={meta_long:?}, title={title_long:?}"
    );

    // Missing latest_capture_at keeps the title aligned with sibling titles.
    let title_missing = rect(&open, "summary-thread-0-3");
    assert!(
        (title_missing[0] - title0[0]).abs() <= 0.5,
        "missing-time row aligns title with timed siblings: title0={title0:?}, missing={title_missing:?}"
    );

    // Picking a child keeps the open header expanded (chevron + count) and aligns detail under title.
    let click_child = json!({"t": 1.6, "type": "tap", "key": "thread-t1"});
    let child_picked = panel_in_tz(
        home.path(),
        "Europe/Berlin",
        summon(),
        &[click_stream, click_child],
    );
    assert_eq!(
        text(&child_picked, "summary-chevron-0").as_deref(),
        Some("▾")
    );
    assert_eq!(
        text(&child_picked, "summary-count-0").as_deref(),
        Some("· 4")
    );
    let picked_title = rect(&child_picked, "summary-thread-0-0");
    let detail = rect(&child_picked, "detail");
    assert!(
        detail[1] >= picked_title[1] + picked_title[3] - 0.5,
        "detail sits under child title: detail={detail:?}, title={picked_title:?}"
    );
    assert!(
        (detail[0] - picked_title[0]).abs() <= 0.5,
        "detail aligns under child title: detail={detail:?}, title={picked_title:?}"
    );
    assert_eq!(element(&child_picked, "field")["focused"], true);
}

#[test]
fn project_summary_long_strings_wrap_and_actions_fit_without_clipping() {
    let home = tempfile::tempdir().unwrap();
    with_fake_agent(home.path(), REPLY);
    let state = json!({
        "format": 6, "updated": "2026-11-13T08:30:00Z", "reduced": [],
        "attempted": "2026-11-13T08:30:00Z", "next_thread": 4, "next_stream": 3,
        "focus": null, "plan": null,
        "streams": [
            {
                "id": 1,
                "name": "Platform Infrastructure and Release Pipeline Hardening",
                "gist": "Audit https://example.com/very/long/unbroken/pipeline/path/for/release-verification before tagging"
            },
            {
                "id": 2,
                "name": "Agent Background",
                "gist": "Automated sweeps"
            }
        ],
        "threads": [
            {
                "id": 1, "title": "Verify signing step",
                "status": "open", "with": "you", "stream": 1,
                "next": null, "due": "2026-11-13",
                "cites": [{"key": {"path": "a.md"}, "at": "2026-11-13T08:00:00Z", "author": "user"}]
            },
            {
                "id": 2,
                "title": "REVIEW STORAGE MIGRATION AND BUCKET POLICY https://example.com/archive/retention-policy-2026-11",
                "status": "open", "with": "you", "stream": null,
                "next": "confirm retention window with storage owners", "due": "2026-11-14",
                "cites": [{"key": {"path": "b.md"}, "at": "2026-11-13T08:15:00Z", "author": "user"}]
            },
            {
                "id": 3, "title": "Agent-only sweep",
                "status": "open", "with": "agent", "stream": 2,
                "next": null, "due": null,
                "cites": [{"key": {"path": "c.md"}, "at": "2026-11-13T08:20:00Z", "author": "agent"}]
            }
        ]
    });
    let dir = home.path().join("state/summary");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), state.to_string()).unwrap();

    // Expand stream 1 and verify long header strings wrap cleanly inside sections,
    // and all four thread actions fit without clipping or overlap.
    let click_s1 = json!({"t": 1.0, "type": "tap", "key": "stream-s1"});
    let s1_open = panel(home.path(), summon(), &[click_s1]);
    let sections = rect(&s1_open, "sections");
    let hdr_name = rect(&s1_open, "summary-stream-0");
    let hdr_gist = rect(&s1_open, "summary-gist-0");
    assert!(
        hdr_name[3] > 22.0 && hdr_gist[3] > 22.0,
        "expanded stream header wraps long name and gist: name={hdr_name:?}, gist={hdr_gist:?}"
    );
    assert!(
        hdr_name[0] >= sections[0] && hdr_gist[0] + hdr_gist[2] <= sections[0] + sections[2] + 0.5,
        "header text stays inside sections: name={hdr_name:?}, gist={hdr_gist:?} in {sections:?}"
    );

    let child_row = rect(&s1_open, "thread-t1");
    let actions = ["action-edit", "action-done", "action-drop", "action-notes"]
        .map(|k| rect_within(&s1_open, k, child_row));
    for (idx, a) in actions.iter().enumerate() {
        assert!(a[2] > 10.0 && a[3] > 10.0, "action {idx} has size: {a:?}");
        assert!(
            a[0] >= child_row[0] && a[0] + a[2] <= child_row[0] + child_row[2] + 0.5,
            "action {idx} fits inside row: {a:?} in {child_row:?}"
        );
    }
    for pair in actions.windows(2) {
        assert!(
            pair[0][0] + pair[0][2] <= pair[1][0] + 0.5,
            "actions must not overlap: {:?} vs {:?}",
            pair[0],
            pair[1]
        );
    }

    // Pick standalone thread and verify its long title wraps instead of clipping at 172pt,
    // and its actions also fit without clipping.
    let click_standalone = json!({"t": 1.0, "type": "tap", "key": "thread-t2"});
    let picked = panel(home.path(), summon(), &[click_standalone]);
    let sections = rect(&picked, "sections");
    let standalone_row = rect(&picked, "thread-t2");
    let standalone_title = rect(&picked, "summary-stream-1");
    let standalone_detail = rect(&picked, "detail");
    assert!(
        standalone_title[3] > 22.0,
        "selected standalone title wraps instead of clipping: {standalone_title:?}"
    );
    assert!(
        standalone_title[0] + standalone_title[2] <= sections[0] + sections[2] + 0.5
            && standalone_detail[0] + standalone_detail[2] <= sections[0] + sections[2] + 0.5,
        "selected standalone stays inside sections: title={standalone_title:?}, detail={standalone_detail:?}, sections={sections:?}"
    );
    let standalone_actions = ["action-edit", "action-done", "action-drop", "action-notes"]
        .map(|k| rect_within(&picked, k, standalone_row));
    for pair in standalone_actions.windows(2) {
        assert!(
            pair[0][0] + pair[0][2] <= pair[1][0] + 0.5,
            "standalone actions must not overlap: {:?} vs {:?}",
            pair[0],
            pair[1]
        );
    }
    assert!(
        standalone_actions[3][0] + standalone_actions[3][2]
            <= standalone_row[0] + standalone_row[2] + 0.5,
        "standalone notes action fits inside row: {:?} in {standalone_row:?}",
        standalone_actions[3]
    );

    // Expanding an all-agent-only stream (no latest_capture_at on any thread) omits the time gutter cleanly.
    let click_s2 = json!({"t": 1.0, "type": "tap", "key": "stream-s2"});
    let s2_open = panel(home.path(), summon(), &[click_s2]);
    assert!(text(&s2_open, "summary-thread-time-2-0").is_none());
    let s2_threads = rect(&s2_open, "stream-threads-s2");
    let s2_title = rect(&s2_open, "summary-thread-2-0");
    assert!(
        (s2_title[0] - (s2_threads[0] + 14.0)).abs() <= 0.5,
        "all-missing-time stream omits empty time gutter: threads={s2_threads:?}, title={s2_title:?}"
    );
}
