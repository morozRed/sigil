use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

const LINE: &str = "want to benchmark virtual_rows tomorrow";

#[test]
fn escape_keeps_the_latest_draft_after_a_failed_commit() {
    retry_draft_after_write_failure(true);
}

#[test]
fn escape_keeps_the_latest_draft_after_a_failed_autosave() {
    retry_draft_after_write_failure(false);
}

fn retry_draft_after_write_failure(submit: bool) {
    let dir = scratch(if submit {
        "retry-commit"
    } else {
        "retry-autosave"
    });
    let home = dir.join("home");
    let state = home.join("state");
    fs::create_dir_all(&state).expect("state folder");
    let draft = state.join("draft.md");
    fs::write(
        &draft,
        "---\nid: 01ARZ3NDEKTSV4RRFFQ69G5FAV\nrevision: 1\n---\nprior text",
    )
    .expect("saved draft");

    let summon = serde_json::json!({"t": 0.3, "type": "shortcut", "chord": "cmd+shift+space"});
    let display =
        serde_json::json!({"id": 1, "frame": [0, 0, 1280, 800], "scale": 2, "primary": true});
    let mut events = vec![
        summon.clone(),
        serde_json::json!({"t": 0.5, "type": "mark", "name": "block-write"}),
        serde_json::json!({"t": 1.0, "type": "type", "text": "X"}),
    ];
    if submit {
        events.push(serde_json::json!({"t": 1.02, "type": "key", "name": "Enter"}));
    }
    events.extend([
        serde_json::json!({"t": 2.0, "type": "mark", "name": "allow-write"}),
        serde_json::json!({"t": 2.5, "type": "key", "name": "Escape"}),
        serde_json::json!({"t": 3.0, "type": "mark", "name": "dismissed"}),
    ]);
    let script = dir.join("fail.json");
    fs::write(
        &script,
        serde_json::json!({"displays": [display.clone()], "events": events}).to_string(),
    )
    .expect("failure script");
    let mut panel = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_LOGIN_PATH", "off")
        .env("SIGIL_HOME", &home)
        .env_remove("SIGIL_PERF")
        .args(["panel", "--script"])
        .arg(&script)
        .args(["--realtime", "--tree"])
        .arg(dir.join("dismissed.json"))
        .args(["--at", "mark:dismissed"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("panel starts");
    let permissions = |mode| fs::set_permissions(&state, fs::Permissions::from_mode(mode));
    for line in BufReader::new(panel.stdout.take().expect("stdout")).lines() {
        let line = line.expect("panel output");
        if line.starts_with("rune-mark block-write ") {
            permissions(0o555).expect("block state writes");
        } else if line.starts_with("rune-mark allow-write ") {
            permissions(0o755).expect("allow state writes");
        }
    }
    permissions(0o755).expect("restore state permissions");
    let output = panel.wait_with_output().expect("panel exits");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let failure = if submit {
        "note not saved"
    } else {
        "draft not saved"
    };
    assert!(
        stderr.contains(failure) && stderr.contains("Permission denied"),
        "{stderr}"
    );

    let restart = dir.join("restart.json");
    let events = [
        summon,
        serde_json::json!({"t": 1.0, "type": "mark", "name": "restored"}),
    ];
    fs::write(
        &restart,
        serde_json::json!({"displays": [display], "events": events}).to_string(),
    )
    .expect("restart script");
    let restored = tree(&restart, &home, "restored", &dir.join("restored.json"));
    assert_eq!(text_of(&restored, "field").as_deref(), Some("prior textX"));
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

fn tree(script: &Path, home: &Path, mark: &str, out: &Path) -> Value {
    tree_with(script, home, mark, out, &[], &[])
}

/// The tree at `mark` with the opening skipped, so the window already has its settled height.
fn settled_tree(script: &Path, home: &Path, mark: &str, out: &Path) -> Value {
    tree_with(
        script,
        home,
        mark,
        out,
        &[("SIGIL_REDUCE_MOTION", "1")],
        &[],
    )
}

/// The tree at `mark` with the script held to the wall clock, so an answer from a background
/// read lands before the mark however busy the machine is.
fn live_tree(script: &Path, home: &Path, mark: &str, out: &Path) -> Value {
    tree_with(script, home, mark, out, &[], &["--realtime"])
}

fn tree_with(
    script: &Path,
    home: &Path,
    mark: &str,
    out: &Path,
    env: &[(&str, &str)],
    flags: &[&str],
) -> Value {
    let status = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_LOGIN_PATH", "off")
        .env("SIGIL_HOME", home)
        .env("SIGIL_REDUCE_MOTION", "0")
        .envs(env.iter().copied())
        .env_remove("SIGIL_PERF")
        .args(["panel", "--script"])
        .arg(script)
        .args(flags)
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
    assert_eq!(text_of(&typed, "hint").as_deref(), Some("↵ save as todo"));
    assert_eq!(text_of(&typed, "toast"), None);
    assert_eq!(typed["viewport"], serde_json::json!([720.0, 258.0]));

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
            .is_some_and(|p| p.ends_with("plate/field-row/tail/toast")),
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
    assert!(!saved_notes[0].contains("\ntags:"), "{}", saved_notes[0]);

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
fn the_field_starts_54_pt_inside_the_plate_after_the_star() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lanes/capture.json");
    let dir = scratch("panel-tree-gap");
    let typed = tree(&script, &dir.join("home"), "typed", &dir.join("typed.json"));
    let (plate, field) = (rect_of(&typed, "plate"), rect_of(&typed, "field"));
    let star = rect_of(&typed, "star");
    assert_eq!(
        field[0] - plate[0],
        54.0,
        "plate {plate:?}, field {field:?}"
    );
    assert_eq!(
        (star[0] - plate[0], star[1] - plate[1], star[2], star[3]),
        (14.0, 10.0, 28.0, 28.0),
        "the settled star sits in the field's inset: star {star:?}, plate {plate:?}"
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
        command.env("SIGIL_LOGIN_PATH", "off");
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

/// Notes dated today at fixed local times, newest last in the name, so Today lists them in
/// the reverse order whatever the hour the test runs at.
fn seed_today(home: &Path, count: usize) {
    let date = |format: &str| {
        let out = Command::new("date")
            .arg(format!("+{format}"))
            .output()
            .expect("date");
        String::from_utf8(out.stdout)
            .expect("utf8")
            .trim()
            .to_owned()
    };
    let (day, zone) = (date("%Y-%m-%d"), date("%z"));
    let offset = format!("{}:{}", &zone[..3], &zone[3..]);
    let folder = home.join("notes/inbox").join(date("%Y")).join(date("%m"));
    fs::create_dir_all(&folder).expect("folder");
    for n in 1..=count {
        let minutes = 9 * 60 + n * 7;
        let created = format!("{day}T{:02}:{:02}:00{offset}", minutes / 60, minutes % 60);
        fs::write(
            folder.join(format!("{n:04}-note.md")),
            format!(
                "---\nschema: 1\nid: 01M78Y0QEGVXSKR6J0SGGD{n:04}\ncreated: {created}\nkind: scrap\nsource: cli\n---\nnote number {n} about the router race\n"
            ),
        )
        .expect("note");
    }
}

fn elements(tree: &Value) -> &Vec<Value> {
    tree["elements"].as_array().expect("elements")
}

fn selected_tabs(node: &Value, out: &mut Vec<String>) {
    let key = node["key"].as_str().unwrap_or_default();
    let selected = node["states"]
        .as_array()
        .is_some_and(|s| s.iter().any(|s| s == "selected"));
    if key.starts_with("tab-") && selected {
        out.push(key.to_owned());
    }
    for child in node["children"].as_array().into_iter().flatten() {
        selected_tabs(child, out);
    }
}

fn selected(tree: &Value) -> Vec<String> {
    let mut out = Vec::new();
    selected_tabs(&tree["accessibility"], &mut out);
    out
}

fn list_rows(tree: &Value) -> Vec<&Value> {
    elements(tree)
        .iter()
        .filter(|e| {
            let path = e["path"].as_str().unwrap_or_default();
            path.split_once("/list/rows/")
                .is_some_and(|(_, row)| !row.is_empty() && !row.contains('/'))
        })
        .collect()
}

fn tab_numbers(tree: &Value) -> Vec<String> {
    elements(tree)
        .iter()
        .filter(|e| e["key"] == "tab-number" && e["opacity"].as_f64().unwrap_or(1.0) > 0.5)
        .map(|e| e["text"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn the_tabs_and_todays_notes_show_under_the_field() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lanes/tabs.json");
    let dir = scratch("panel-tree-tabs");
    let home = dir.join("home");
    seed_today(&home, 12);
    let at = |mark: &str| tree(&script, &home, mark, &dir.join(format!("{mark}.json")));
    let settled = |mark: &str| {
        settled_tree(
            &script,
            &home,
            mark,
            &dir.join(format!("{mark}-settled.json")),
        )
    };

    let today = settled("today");
    assert_eq!(selected(&today), ["tab-notes"]);
    assert_eq!(text_of(&today, "label").as_deref(), Some("Today"));
    let rows = list_rows(&today);
    assert!(!rows.is_empty() && rows.len() <= 12, "{}", rows.len());
    let first_time = elements(&today)
        .iter()
        .find(|e| {
            e["path"].as_str().is_some_and(|p| {
                p.starts_with(rows[0]["path"].as_str().unwrap()) && p.ends_with("/#0")
            })
        })
        .expect("the first row's time");
    assert_eq!(first_time["text"], "10:24", "the newest note is first");
    assert_eq!(rect_of(&today, "tabs")[3], 46.0);
    assert_eq!(rect_of(&today, "foot")[3], 44.0);
    assert_eq!(
        text_of(&today, "saved").as_deref(),
        Some("12 notes · ⌘F search")
    );
    assert_eq!(today["viewport"], serde_json::json!([720.0, 482.0]));
    assert!(tab_numbers(&today).is_empty());

    assert!(
        tab_numbers(&at("held-early")).is_empty(),
        "50 ms is too short"
    );
    assert_eq!(tab_numbers(&at("held")), ["⌘1", "⌘2", "⌘3", "⌘4"]);
    assert!(tab_numbers(&at("released")).is_empty());

    let agents = at("cmd2");
    assert_eq!(selected(&agents), ["tab-agents"]);
    // The words say whether tracking is on, which the machine's agent settings decide.
    let empty = text_of(&agents, "empty").unwrap_or_default();
    assert!(
        [
            "No agents tracked yet.",
            "Nothing is tracked. Turn on tracking in Settings.",
            "Tracking is on. A Claude Code or Codex session shows here once it starts.",
        ]
        .contains(&empty.as_str()),
        "{empty}"
    );

    let cycle = |mark: &str| selected(&at(mark));
    assert_eq!(cycle("tab1"), ["tab-agents"]);
    assert_eq!(cycle("tab2"), ["tab-hooks"]);
    assert_eq!(cycle("tab3"), ["tab-settings"]);
    assert_eq!(cycle("tab4"), ["tab-notes"]);
    assert_eq!(cycle("shift-tab"), ["tab-settings"]);

    let picked = at("picked");
    let highlighted: Vec<usize> = list_rows(&picked)
        .iter()
        .enumerate()
        .filter(|(_, row)| row["fill"] != "#00000000")
        .map(|(at, _)| at)
        .collect();
    assert_eq!(highlighted, [1], "two Downs pick the second row");

    let wrapped = at("wrapped");
    let viewport = rect_of(&wrapped, "list");
    let last = list_rows(&wrapped)
        .into_iter()
        .find(|row| row["fill"] != "#00000000")
        .expect("a row is picked after wrapping");
    assert!(last["path"].as_str().unwrap().ends_with("0001-note.md"));
    let top = last["rect"][1].as_f64().unwrap();
    let height = last["rect"][3].as_f64().unwrap();
    assert!(top >= viewport[1] && top + height <= viewport[1] + viewport[3]);
}

#[test]
fn an_empty_day_says_so() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lanes/tabs.json");
    let dir = scratch("panel-tree-tabs-empty");
    let today = tree(&script, &dir.join("home"), "today", &dir.join("today.json"));
    assert_eq!(
        text_of(&today, "empty").as_deref(),
        Some("Nothing captured today yet.")
    );
    assert!(list_rows(&today).is_empty());
}

/// Two invented notes `days_ago` days before today, at 09:00 and 11:00 local time.
fn seed_day(home: &Path, days_ago: i64, words: &str) -> jiff::civil::Date {
    let day = jiff::Zoned::now().date() - jiff::Span::new().days(days_ago);
    let folder = home.join("notes/inbox/seeded");
    fs::create_dir_all(&folder).expect("folder");
    for (n, hour) in [(1, 9), (2, 11)] {
        let created = day
            .at(hour, 0, 0, 0)
            .to_zoned(jiff::tz::TimeZone::system())
            .expect("a local time");
        fs::write(
            folder.join(format!("{day}-{n}.md")),
            format!(
                "---\nschema: 1\nid: 01M78Y0QEGVXSKR6J0SG{days_ago:02}{n:04}\ncreated: {created}\nkind: scrap\nsource: cli\n---\n{words} {n}\n",
                created = created.timestamp().strftime("%Y-%m-%dT%H:%M:%SZ"),
            ),
        )
        .expect("note");
    }
    day
}

/// The element keyed `key` inside `row`.
fn row_part<'a>(tree: &'a Value, row: &Value, key: &str) -> Option<&'a Value> {
    let inside = format!("{}/", row["path"].as_str()?);
    elements(tree)
        .iter()
        .find(|e| e["key"] == key && e["path"].as_str().is_some_and(|p| p.starts_with(&inside)))
}

/// The rows on screen, leaving out the previous day's rows while they fade out.
fn row_texts(tree: &Value) -> Vec<String> {
    list_rows(tree)
        .iter()
        .filter(|row| row["opacity"].as_f64().unwrap_or(1.0) > 0.5)
        .filter_map(|row| Some(row_part(tree, row, "title")?["text"].as_str()?.to_owned()))
        .collect()
}

fn seed_note(home: &Path, hour: i8, n: u32, body: &str) {
    let folder = home.join("notes/inbox/seeded");
    fs::create_dir_all(&folder).expect("folder");
    let day = jiff::Zoned::now().date().at(hour, 0, 0, 0);
    let created = day.to_zoned(jiff::tz::TimeZone::system()).expect("a time");
    let created = created.timestamp().strftime("%Y-%m-%dT%H:%M:%SZ");
    let id = format!("01M78Y0QEGVXSKR6J0SG77{n:04}");
    let note = format!(
        "---\nschema: 1\nid: {id}\ncreated: {created}\nkind: scrap\nsource: cli\n---\n{body}\n"
    );
    fs::write(folder.join(format!("{n:04}-note.md")), note).expect("note");
}

const LONG_LINE: &str = "went through the whole import pipeline with the new parser and every stage still copies the buffer twice before it reaches the writer";
const LONG_NOTE: &str = "retro on the sync rewrite, batching halved the write time but the retry path still counts a failed chunk twice\nask the storage owners about the quota alert\nwrite the empty-batch test first";

#[test]
fn a_long_note_is_one_line_until_picked_and_then_opens_in_full() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lanes/tabs.json");
    let dir = scratch("panel-tree-notes-one-line");
    let home = dir.join("home");
    seed_note(&home, 11, 1, LONG_LINE);
    seed_note(&home, 10, 2, LONG_NOTE);
    let height = |row: &&Value| row["rect"][3].as_f64().unwrap();

    let today = tree(&script, &home, "today", &dir.join("today.json"));
    let heights: Vec<f64> = list_rows(&today).iter().map(height).collect();
    assert_eq!(heights, [34.0, 34.0], "an unpicked row is one line tall");
    let first = LONG_NOTE.lines().next().unwrap();
    assert_eq!(
        row_texts(&today),
        [LONG_LINE, first],
        "a note shows its first line"
    );

    let picked = tree(&script, &home, "picked", &dir.join("picked.json"));
    let rows = list_rows(&picked);
    assert_eq!(height(&rows[0]), 34.0, "the long line above stays one line");
    assert_eq!(rows[1]["fill"], "#242424ff", "two Downs pick the second");
    let opened = row_part(&picked, rows[1], "title").unwrap();
    assert_eq!(opened["text"], LONG_NOTE, "the picked note opens in full");
    assert!(height(&rows[1]) >= 94.0, "its lines wrap under the time");
}

#[test]
fn left_and_right_step_the_notes_list_through_days_with_notes() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lanes/notes_days.json");
    let dir = scratch("panel-tree-notes-days");
    let home = dir.join("home");
    seed_day(&home, 0, "planned the release");
    seed_day(&home, 1, "reviewed the parser");
    let earlier = seed_day(&home, 3, "drafted the changelog");
    let today = jiff::Zoned::now().date();
    let earlier_header = if earlier.year() == today.year() {
        earlier.strftime("%a %-d %b").to_string()
    } else {
        earlier.strftime("%a %-d %b %Y").to_string()
    };
    let at = |mark: &str| live_tree(&script, &home, mark, &dir.join(format!("{mark}.json")));
    let shows = |mark: &str| {
        let tree = at(mark);
        (
            text_of(&tree, "label").unwrap_or_default(),
            row_texts(&tree),
        )
    };
    let day = |header: &str, words: &str| {
        (
            header.to_owned(),
            vec![format!("{words} 2"), format!("{words} 1")],
        )
    };

    let first = at("today");
    assert_eq!(text_of(&first, "label").as_deref(), Some("Today"));
    assert!(
        elements(&first).iter().any(|e| e["text"] == "day"),
        "the footer names the arrows"
    );
    assert_eq!(shows("still-today"), day("Today", "planned the release"));
    assert_eq!(shows("yesterday"), day("Yesterday", "reviewed the parser"));
    assert_eq!(
        shows("earlier"),
        day(&earlier_header, "drafted the changelog")
    );
    assert_eq!(shows("first-day").0, earlier_header);
    assert_eq!(shows("back"), day("Today", "planned the release"));
    assert_eq!(shows("resummoned").0, "Today", "a summon starts on today");
}

#[test]
fn a_note_is_edited_in_place_and_a_capture_takes_a_second_line() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lanes/notes_edit.json");
    let dir = scratch("panel-tree-notes-edit");
    let created = jiff::Zoned::now()
        .date()
        .at(9, 0, 0, 0)
        .to_zoned(jiff::tz::TimeZone::system())
        .expect("a local time")
        .timestamp();
    let head = format!(
        "schema: 1\nid: 01M78Y0QEGVXSKR6J0SGED0001\ncreated: {created}\nkind: scrap\nsource: cli\n# kept as written\nmood: calm\n"
    );
    let at = |mark: &str| {
        let home = dir.join(format!("home-{mark}"));
        let folder = home.join("notes/inbox/seeded");
        fs::create_dir_all(&folder).expect("folder");
        let seeded = folder.join("fixed.md");
        fs::write(&seeded, format!("---\n{head}---\nfixed the parser\n")).expect("note");
        let tree = live_tree(&script, &home, mark, &dir.join(format!("{mark}.json")));
        (tree, home, seeded)
    };

    let (editing, _, _) = at("editing");
    assert_eq!(
        text_of(&editing, "field").as_deref(),
        Some("fixed the parser")
    );
    assert!(
        text_of(&editing, "editing").is_some(),
        "the chip names the note edit"
    );

    let (edited, _, seeded) = at("edited");
    assert_eq!(text_of(&edited, "field").as_deref(), Some(""));
    let text = fs::read_to_string(&seeded).expect("the note");
    let (front, body) = text
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("---\n"))
        .expect("frontmatter");
    assert_eq!(body, "fixed the parser and its tests\n");
    let edited_line = front
        .strip_prefix(head.as_str())
        .expect("every line before stays as written");
    assert!(
        edited_line.starts_with("edited: ") && edited_line.ends_with("Z\n"),
        "{edited_line}"
    );

    let (one_line, _, _) = at("editing");
    let (two_lines, _, _) = at("two-lines");
    assert_eq!(
        text_of(&two_lines, "field").as_deref(),
        Some("line one\nline two")
    );
    let (r1, r2) = (
        rect_of(&one_line, "field-row"),
        rect_of(&two_lines, "field-row"),
    );
    let (f1, f2) = (rect_of(&one_line, "foot"), rect_of(&two_lines, "foot"));
    let (v1, v2) = (
        one_line["viewport"][1].as_f64(),
        two_lines["viewport"][1].as_f64(),
    );
    assert_eq!(
        (r2[3], v2, f2[1], f2[1] + f2[3]),
        (r1[3] + 24.0, v1, f1[1], v2.unwrap())
    );

    let (_, home, _) = at("captured");
    assert!(
        notes(&home)
            .iter()
            .any(|note| note.ends_with("---\nline one\nline two")),
        "{:?}",
        notes(&home)
    );

    let (editing_last, _, _) = at("editing-last");
    assert_eq!(
        text_of(&editing_last, "field").as_deref(),
        Some("line one\nline two"),
        "⌘E edits the note saved last"
    );
    let (cancelled, _, _) = at("cancelled");
    assert_eq!(text_of(&cancelled, "field").as_deref(), Some(""));
    assert!(
        opacity_of(&cancelled, "editing") < 0.5,
        "the chip fades out"
    );
}

fn opening_at(dir: &Path, mark: &str) -> Value {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lanes/opening.json");
    let out = dir.join(format!("{mark}.json"));
    let status = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_LOGIN_PATH", "off")
        .env("SIGIL_HOME", dir.join("home"))
        .env_remove("SIGIL_PERF")
        .env("SIGIL_REDUCE_MOTION", "0")
        .args(["panel", "--fps", "120", "--script"])
        .arg(script)
        .arg("--tree")
        .arg(&out)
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

fn opacity_of(tree: &Value, key: &str) -> f64 {
    let element = tree["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .find(|e| e["key"] == key)
        .unwrap_or_else(|| panic!("{key} is in the tree"));
    element["opacity"].as_f64().expect("opacity")
}

#[test]
fn a_scripted_opening_starts_with_the_star_alone_and_its_window_follows_the_plate() {
    let dir = scratch("panel-tree-opening");
    let early = opening_at(&dir, "t200");
    assert!(
        opacity_of(&early, "star") > 0.99,
        "the star is drawn 200 ms after the summon"
    );
    assert!(
        opacity_of(&early, "shell") < 0.02,
        "the plate waits for stage 2: {}",
        opacity_of(&early, "shell")
    );
    for mark in ["t495", "t600", "t900", "t1200", "t1600"] {
        let tree = opening_at(&dir, mark);
        let shell = rect_of(&tree, "shell");
        let field = rect_of(&tree, "field");
        let viewport = tree["viewport"][1].as_f64().expect("viewport height");
        assert_eq!(
            shell[1], 0.0,
            "{mark}: the plate stays at y = 0 throughout the opening"
        );
        assert_eq!(
            (field[1], field[3]),
            (12.0, 24.0),
            "{mark}: the field stays vertically stationary"
        );
        match mark {
            "t1200" => {
                assert!(
                    shell[3] > 60.0 && shell[3] < 250.0,
                    "{mark}: stage 4 animates the plate downward: {}",
                    shell[3]
                );
                assert!(
                    viewport > 60.0 && viewport < 250.0,
                    "{mark}: stage 4 animates the window downward: {viewport}"
                );
            }
            "t1600" => {
                assert_eq!(
                    (shell[3], viewport),
                    (258.0, 258.0),
                    "{mark}: the settled window is the plate's height"
                );
            }
            _ => {
                assert_eq!(
                    (shell[3], viewport),
                    (48.0, 48.0),
                    "{mark}: the field row expands only horizontally before stage 4"
                );
            }
        }
    }
}

/// Esc and a second summon leave the opening at its first pose, a field row tall, over a window
/// that was last as tall as the rows under the field. The window drops to the field row at once.
/// On Rune's layout spring it collapsed over the next 300 ms, a resize on every frame under the
/// order-in.
#[test]
fn a_second_summon_shrinks_the_window_at_once_and_not_on_a_spring() {
    check_resummon(1.601, 414.0);
    check_resummon(2.5, 48.0);
}

fn check_resummon(summon_at: f64, before: f64) {
    let dir = scratch("panel-tree-resummon");
    let home = dir.join("home");
    seed_today(&home, 6);
    let script = dir.join("resummon.json");

    let chord = serde_json::json!({"t": summon_at, "type": "shortcut", "chord": "cmd+shift+space"});
    let mark = |name: &str, after: f64| serde_json::json!({"t": summon_at + after, "type": "mark", "name": name});
    fs::write(
        &script,
        serde_json::json!({
            "displays": [{"id": 1, "frame": [0, 0, 1280, 800], "scale": 2, "primary": true}],
            "events": [
                {"t": 0.1, "type": "shortcut", "chord": "cmd+shift+space"},
                {"t": 0.6, "type": "type", "text": "abc", "every": 0.0},
                {"t": 1.5, "type": "mark", "name":"open"},
                {"t": 1.6, "type": "key", "name": "Escape"},
                chord,
                mark("summoned", 0.0),
                mark("first", 0.009),
                mark("later", 0.067),
            ],
        })
        .to_string(),
    )
    .expect("script");
    let height = |name: &str| {
        let out = dir.join(format!("{name}.json"));
        tree(&script, &home, name, &out)["viewport"][1]
            .as_f64()
            .expect("viewport height")
    };
    assert_eq!(height("open"), 414.0);
    assert_eq!(height("summoned"), before, "height at {summon_at}");
    for name in ["first", "later"] {
        assert_eq!(height(name), 48.0, "{name}: the window is a field row tall");
    }
}

fn at_minutes_ago(minutes: i64) -> sigil_agents::Timestamp {
    let now = sigil_agents::Timestamp::now().as_second();
    sigil_agents::Timestamp::from_second(now - minutes * 60).expect("a time")
}

fn seed_agent(home: &Path, tool: &str, session: &str, state: Value, minutes_ago: i64) {
    let now = sigil_agents::Timestamp::now().as_second();
    let at = |secs: i64| sigil_agents::Timestamp::from_second(now - secs).expect("a time");
    let mut live = serde_json::json!({
        "tool": tool,
        "session": session,
        "cwd": "/Users/you/sources/rune",
        "branch": "router",
        "since": at(minutes_ago * 60),
        "started": at(minutes_ago * 60 + 600),
        "last_event": at(minutes_ago * 60),
        "note": "01M78Y0QEGVXSKR6J0SGGD0001",
    });
    live.as_object_mut()
        .expect("object")
        .extend(state.as_object().expect("state").clone());
    let dir = home.join("state/agents");
    fs::create_dir_all(&dir).expect("folder");
    fs::write(dir.join(format!("{tool}-{session}.json")), live.to_string()).expect("live file");
}

/// Each row's tool, headline and the tail after it, the tail's colour, and the row's height.
fn agent_lines(tree: &Value) -> Vec<(String, String, String, String, f64)> {
    list_rows(tree)
        .iter()
        .map(|row| {
            let part = |key: &str| {
                let e = row_part(tree, row, key).expect("row part");
                (
                    e["text"].as_str().unwrap_or_default().to_owned(),
                    e["color"].as_str().unwrap_or_default().to_owned(),
                )
            };
            let path = format!("{}/#0", row["path"].as_str().expect("path"));
            let tool = elements(tree)
                .iter()
                .find(|e| e["path"] == path.as_str())
                .and_then(|e| e["text"].as_str())
                .expect("the tool column")
                .to_owned();
            let (headline, _) = part("headline");
            let (tail, color) = part("tail");
            let height = row["rect"][3].as_f64().expect("height");
            (tool, headline, tail, color, height)
        })
        .collect()
}

#[test]
fn the_agents_tab_lists_the_live_sessions_in_state_order() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lanes/tabs.json");
    let dir = scratch("panel-tree-agents");
    let home = dir.join("home");
    seed_agent(
        &home,
        "claude-code",
        "docs",
        serde_json::json!({
            "state": "running",
            "detail": {"prompt": "make the summary say more", "turn_started": at_minutes_ago(12)},
        }),
        1,
    );
    seed_agent(
        &home,
        "codex",
        "router",
        serde_json::json!({
            "state": "waiting_on_you",
            "detail": {"title": "Fix router race", "ask": "Bash: cargo test"},
        }),
        2,
    );
    seed_agent(
        &home,
        "claude-code",
        "old",
        serde_json::json!({
            "state": "done",
            "reason": "stopped",
            "detail": {"reply": "Found two slow queries"},
        }),
        3,
    );
    let shown = tree(&script, &home, "cmd2", &dir.join("cmd2.json"));
    assert_eq!(selected(&shown), ["tab-agents"]);
    assert_eq!(
        text_of(&shown, "label").as_deref(),
        Some("1 waiting on you · 1 agent running")
    );
    let lines = agent_lines(&shown);
    let texts: Vec<(&str, &str, &str)> = lines
        .iter()
        .map(|(a, b, c, _, _)| (a.as_str(), b.as_str(), c.as_str()))
        .collect();
    assert_eq!(
        texts,
        [
            ("codex", "Fix router race", " · needs you"),
            ("claude", "rune/router", " · running 12m"),
            ("claude", "rune/router", " · finished turn 3m ago"),
        ],
        "each session is one line: its headline and where it stands"
    );
    let colors: Vec<&str> = lines.iter().map(|(_, _, _, c, _)| c.as_str()).collect();
    assert_eq!(colors, ["#ff6a1fff", "#8e8e8eff", "#5f5f5fff"]);
    let heights: Vec<f64> = lines.iter().map(|(.., h)| *h).collect();
    assert_eq!(heights, [34.0, 34.0, 34.0]);
}
