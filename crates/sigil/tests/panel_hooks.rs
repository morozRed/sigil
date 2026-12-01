use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::Value;
use sigil_core::{Config, HookId, Paths};
use sigil_hooks::{RunLog, RunOutcome};

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

fn hook(home: &Path, id: &str, title: &str, trigger: &str) {
    let folder = home.join("hooks");
    fs::create_dir_all(&folder).expect("hooks folder");
    let yaml = format!("title: {title}\n{trigger}steps:\n  - save_note:\n      path: out.md\n");
    fs::write(folder.join(format!("{id}.yaml")), yaml).expect("hook");
}

const STANDUP: &str =
    "trigger:\n  schedule:\n    weekdays: [mon, tue, wed, thu, fri]\n    at: \"08:30\"\n";
const CHANGELOG: &str = "trigger:\n  schedule:\n    at: \"18:00\"\n";

fn ran(home: &Path, id: &str, started: &str, outcome: RunOutcome) {
    let paths = Paths::new(home.to_owned(), &Config::default());
    let log = RunLog::new(&paths);
    let started = started.parse().expect("an instant");
    let mut record = log
        .start_manual(&id.parse::<HookId>().expect("id"), started)
        .expect("record");
    record.finished = Some(started + Duration::from_secs(41));
    record.outcome = outcome;
    log.finish(&record).expect("record");
}

fn tree(home: &Path, now: &str, zone: &str, mark: &str, out: &Path) -> Value {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lanes/hooks.json");
    let run = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_LOGIN_PATH", "off")
        .env("SIGIL_HOME", home)
        .env("SIGIL_NOW", now)
        .env("TZ", zone)
        .env_remove("SIGIL_PERF")
        .args(["panel", "--script"])
        .arg(script)
        .arg("--realtime")
        .arg("--tree")
        .arg(out)
        .args(["--at", &format!("mark:{mark}")])
        .output()
        .expect("sigil starts");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    serde_json::from_slice(&fs::read(out).expect("tree written")).expect("tree is JSON")
}

fn elements(tree: &Value) -> &Vec<Value> {
    tree["elements"].as_array().expect("elements")
}

/// The texts under the hook rows, in tree order, as `(key, text, color)`.
fn lines(tree: &Value) -> Vec<(String, String, String)> {
    elements(tree)
        .iter()
        .filter(|e| {
            e["path"]
                .as_str()
                .is_some_and(|p| p.contains("/list/rows/"))
        })
        .filter_map(|e| {
            let text = e["text"].as_str()?;
            let key = e["key"].as_str().unwrap_or("").to_owned();
            Some((key, text.to_owned(), e["color"].as_str()?.to_owned()))
        })
        .collect()
}

fn texts(tree: &Value) -> Vec<String> {
    lines(tree).into_iter().map(|(_, text, _)| text).collect()
}

const FRIDAY_EVENING: &str = "2026-11-13T19:00:00-06:00";

#[test]
fn the_hooks_tab_lists_next_runs_on_one_line_and_the_picked_hook_opens_to_its_last_result() {
    let dir = scratch("panel-hooks-design");
    let home = dir.join("home");
    hook(&home, "standup", "Standup", STANDUP);
    hook(&home, "changelog", "End-of-day changelog", CHANGELOG);
    ran(&home, "standup", "2026-11-13T14:30:00Z", RunOutcome::Ok);

    let tree = tree(
        &home,
        FRIDAY_EVENING,
        "America/Chicago",
        "hooks",
        &dir.join("t.json"),
    );

    assert_eq!(
        texts(&tree),
        [
            "18:00",
            "End-of-day changelog",
            " · tomorrow",
            "08:30",
            "Standup",
            " · Monday",
        ]
        .map(str::to_owned),
        "the changelog is next at 18:00 tomorrow, and the weekday standup skips the weekend"
    );
    assert_eq!(
        elements(&tree)
            .iter()
            .find(|e| e["key"] == "label")
            .map(|e| e["text"].clone()),
        Some(Value::from("Next runs"))
    );
    let picked = self::tree(
        &home,
        FRIDAY_EVENING,
        "America/Chicago",
        "picked",
        &dir.join("picked.json"),
    );
    let results: Vec<_> = lines(&picked)
        .into_iter()
        .filter(|(k, _, _)| k == "detail")
        .collect();
    assert_eq!(
        results,
        [(
            "detail".to_owned(),
            "ran 41 s, today 08:30".to_owned(),
            "#5f5f5fff".to_owned()
        )],
        "only the picked hook opens to its result, in INK_3"
    );
}

#[test]
fn a_failed_run_and_a_bad_file_show_in_orange() {
    let dir = scratch("panel-hooks-failed");
    let home = dir.join("home");
    hook(&home, "standup", "Standup", STANDUP);
    ran(
        &home,
        "standup",
        "2026-11-13T14:30:00Z",
        RunOutcome::Failed("unknown variable {{nope}}".into()),
    );
    fs::write(
        home.join("hooks/broken.yaml"),
        "title: Bad\ntrigger: [oops\n",
    )
    .unwrap();

    let tree = tree(
        &home,
        FRIDAY_EVENING,
        "America/Chicago",
        "hooks",
        &dir.join("t.json"),
    );

    let tails: Vec<_> = lines(&tree)
        .into_iter()
        .filter(|(k, _, _)| k == "tail" || k == "detail")
        .collect();
    assert_eq!(
        tails,
        [(
            "tail".to_owned(),
            " · Monday · failed".to_owned(),
            "#ff6a1fff".to_owned()
        )],
        "a failed run says so on its line, and nothing is open"
    );
    assert!(
        texts(&tree).contains(&"broken.yaml".to_owned()),
        "the row names the bad file"
    );
    let result = |mark: &str| {
        let out = dir.join(format!("{mark}.json"));
        let tree = self::tree(&home, FRIDAY_EVENING, "America/Chicago", mark, &out);
        lines(&tree)
            .into_iter()
            .find(|(k, _, _)| k == "detail")
            .expect("the picked row opens")
    };
    let (_, failed, ink) = result("first");
    assert_eq!(failed, "failed today 08:30, unknown variable {{nope}}");
    assert_eq!(ink, "#ff6a1fff");
    let (_, broken, ink) = result("picked");
    assert!(broken.contains("line 2"), "{broken}");
    assert_eq!(ink, "#ff6a1fff");
}

#[test]
fn next_runs_follow_the_local_time_zone() {
    let dir = scratch("panel-hooks-zone");
    let home = dir.join("home");
    hook(&home, "standup", "Standup", STANDUP);
    let instant = "2026-11-13T10:00:00Z";
    let next = |zone: &str| {
        let out = dir.join(format!("{}.json", zone.replace('/', "-")));
        texts(&tree(&home, instant, zone, "hooks", &out))
    };

    assert_eq!(
        next("Asia/Tokyo"),
        ["08:30", "Standup", " · Monday"].map(str::to_owned),
        "Friday 19:00 in Tokyo"
    );
    assert_eq!(
        next("America/Chicago"),
        ["08:30", "Standup"].map(str::to_owned),
        "Friday 04:00 in Chicago, so this morning"
    );
}

#[test]
fn two_downs_pick_the_second_hook() {
    let dir = scratch("panel-hooks-pick");
    let home = dir.join("home");
    hook(&home, "standup", "Standup", STANDUP);
    hook(&home, "changelog", "End-of-day changelog", CHANGELOG);

    let tree = tree(
        &home,
        FRIDAY_EVENING,
        "America/Chicago",
        "picked",
        &dir.join("t.json"),
    );

    let rows: Vec<&Value> = elements(&tree)
        .iter()
        .filter(|e| {
            let path = e["path"].as_str().unwrap_or_default();
            path.split_once("/list/rows/")
                .is_some_and(|(_, row)| !row.is_empty() && !row.contains('/'))
        })
        .collect();
    let highlighted: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row["fill"] != "#00000000")
        .map(|(at, _)| at)
        .collect();
    assert_eq!(highlighted, [1], "two Downs pick the second row");
}
