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
