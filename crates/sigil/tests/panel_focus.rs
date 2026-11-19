use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn seed(folder: &Path, name: &str, days_ago: i64, words: &str) -> PathBuf {
    let created = (jiff::Zoned::now().date() - jiff::Span::new().days(days_ago))
        .at(9, 0, 0, 0)
        .to_zoned(jiff::tz::TimeZone::system())
        .expect("a local time")
        .timestamp();
    let path = folder.join(name);
    fs::write(
        &path,
        format!(
            "---\nschema: 1\nid: 01M78Y0QEGVXSKR6J0SGED{days_ago:04}\ncreated: {created}\nkind: scrap\nsource: cli\n---\n{words}\n"
        ),
    )
    .expect("note");
    path
}

/// The tree at `mark` of the click lane, run on a fresh home with a note today and one
/// yesterday, and yesterday's note's path.
fn at(dir: &Path, mark: &str) -> (Value, PathBuf) {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lanes/notes_click.json");
    let home = dir.join(format!("home-{mark}"));
    let folder = home.join("notes/inbox/seeded");
    fs::create_dir_all(&folder).expect("folder");
    seed(&folder, "today.md", 0, "planned the release");
    let yesterday = seed(&folder, "yesterday.md", 1, "fixed the parser");
    let out = dir.join(format!("{mark}.json"));
    let status = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_LOGIN_PATH", "off")
        .env("SIGIL_HOME", &home)
        .env_remove("SIGIL_PERF")
        .env_remove("SIGIL_REDUCE_MOTION")
        .args(["panel", "--script"])
        .arg(script)
        .args(["--realtime", "--tree"])
        .arg(&out)
        .args(["--at", &format!("mark:{mark}")])
        .output()
        .expect("sigil starts");
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    let tree = serde_json::from_slice(&fs::read(out).expect("tree written")).expect("JSON");
    (tree, yesterday)
}

fn element<'a>(tree: &'a Value, key: &str) -> &'a Value {
    tree["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .find(|e| e["key"] == key)
        .unwrap_or_else(|| panic!("no {key}"))
}

fn text<'a>(tree: &'a Value, key: &str) -> &'a str {
    element(tree, key)["text"].as_str().unwrap_or_default()
}

#[test]
fn clicks_on_the_panel_leave_the_keyboard_with_the_field() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("panel-focus");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch folder");

    let (yesterday, _) = at(&dir, "yesterday");
    assert_eq!(
        element(&yesterday, "field")["focused"],
        true,
        "a click on the day keeps the field focused"
    );
    assert_eq!(text(&yesterday, "label"), "Yesterday");

    let (editing, _) = at(&dir, "editing");
    assert_eq!(text(&editing, "field"), "fixed the parser");

    let (edited, note) = at(&dir, "edited");
    assert_eq!(text(&edited, "field"), "");
    let saved = fs::read_to_string(note).expect("the note");
    let (front, body) = saved
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("---\n"))
        .expect("frontmatter");
    assert_eq!(body, "fixed the parser and its tests\n");
    assert!(
        front.lines().any(|line| line.starts_with("edited: ")),
        "{front}"
    );

    let (typed, _) = at(&dir, "typed");
    assert_eq!(
        text(&typed, "field"),
        "next line",
        "typing after a tab click lands in the field"
    );
}
