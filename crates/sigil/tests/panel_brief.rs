use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use sigil_core::{Config, Note, NoteKind, Paths, Source, frontmatter};

const NOW: &str = "2026-11-13T09:00:00Z";

fn at(home: &Path, events: &[Value], mark: &str) -> Value {
    let script = home.join("script.json");
    let tree = home.join("tree.json");
    fs::write(
        &script,
        json!({
            "displays": [{"id":1,"frame":[0,0,1280,800],"scale":2,"primary":true}],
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
        .arg("--tree")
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
fn a_new_brief_opens_once_and_the_link_opens_it_again() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let paths = Paths::new(home.into(), &Config::default());
    paths.ensure().unwrap();
    let mut brief = Note::new(
        "## Shipped\nFixed the router race.\n\n## Waiting\nReview the index change.\n\n## Next\nRun the fixture.\n",
        Source::Hook("brief".parse().unwrap()),
    );
    brief.kind = NoteKind::Brief;
    let folder = paths.notes.join("briefs");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("2026-11-13.md"), frontmatter::render(&brief)).unwrap();

    let summon = json!({"t":0.3,"type":"shortcut","chord":"cmd+shift+space"});
    let mark = json!({"t":2.0,"type":"mark","name":"visible"});
    let first = at(home, &[summon.clone(), mark.clone()], "visible");
    assert!(contains(&first, "Fixed the router race."));
    assert_eq!(
        fs::read_to_string(paths.state.join("brief-read.yaml"))
            .unwrap()
            .trim(),
        brief.id.to_string()
    );
    let second = at(home, &[summon, mark.clone()], "visible");
    assert!(contains(&second, "Today so far"));
    let linked = at(
        home,
        &[json!({"t":0.3,"open_url":"sigil://brief"}), mark.clone()],
        "visible",
    );
    assert!(contains(&linked, "Fixed the router race."));
    let after_link = at(
        home,
        &[
            json!({"t":0.3,"open_url":"sigil://brief"}),
            json!({"t":0.8,"type":"key","name":"Escape"}),
            json!({"t":1.2,"type":"shortcut","chord":"cmd+shift+space"}),
            mark,
        ],
        "visible",
    );
    assert!(contains(&after_link, "Today so far"));
}

#[test]
fn a_long_brief_fits_the_panel_and_scrolls_to_the_last_section() {
    let temp = tempfile::tempdir().unwrap();
    let paths = Paths::new(temp.path().into(), &Config::default());
    paths.ensure().unwrap();
    let text = "Reviewed the capture path and recorded an item for follow-up. ".repeat(40);
    let mut brief = Note::new(
        format!("## Shipped\n{text}\n## Waiting\n{text}\n## Next\nRun the native checks."),
        Source::Hook("brief".parse().unwrap()),
    );
    brief.kind = NoteKind::Brief;
    let folder = paths.notes.join("briefs");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("2026-11-13.md"), frontmatter::render(&brief)).unwrap();

    let link = json!({"t":0.3,"open_url":"sigil://brief"});
    let mark = json!({"t":2.5,"type":"mark","name":"visible"});
    let start = at(temp.path(), &[link.clone(), mark.clone()], "visible");
    let height = start["viewport"][1].as_f64().unwrap();
    assert!(height <= 500.0, "the panel grew to {height} pt");
    let next_y = |tree: &Value| {
        tree["elements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["text"] == "Run the native checks.")
            .unwrap()["rect"][1]
            .as_f64()
            .unwrap()
    };
    assert!(next_y(&start) > height);
    let end = at(
        temp.path(),
        &[
            link,
            json!({"t":1.8,"type":"scroll","x":200,"y":200,"dy":-2000,"dur":0.3}),
            mark,
        ],
        "visible",
    );
    assert!((140.0..height).contains(&next_y(&end)));
}

fn contains(tree: &Value, text: &str) -> bool {
    tree["elements"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["text"] == text)
}
