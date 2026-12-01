//! `sigil hooks tick`, `fire` and `sync` as the binary runs them. Every run gets a temp
//! `SIGIL_HOME` and a temp `HOME`, a fake clock in `SIGIL_NOW`, and never reaches launchd.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};

use serde_json::Value;

const FIXTURE: &str = include_str!("../../sigil-hooks/tests/fixtures/daily-note.yaml");

struct Home(tempfile::TempDir);

impl Home {
    fn new(hook_yaml: &str) -> Home {
        let home = Home(tempfile::tempdir().unwrap());
        std::fs::create_dir_all(home.path().join("sigil/hooks")).unwrap();
        std::fs::write(home.path().join("sigil/hooks/daily-note.yaml"), hook_yaml).unwrap();
        home
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn command(&self, now: &str, tz: &str, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sigil"));
        command
            .env("SIGIL_HOME", self.path().join("sigil"))
            .env("HOME", self.path())
            .env("SIGIL_NOW", now)
            .env("TZ", tz)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn run(&self, now: &str, tz: &str, args: &[&str]) -> Output {
        self.command(now, tz, args).output().expect("sigil runs")
    }

    fn spawn(&self, now: &str, tz: &str, args: &[&str]) -> Child {
        self.command(now, tz, args).spawn().expect("sigil starts")
    }

    fn records(&self) -> Vec<Value> {
        let out = self.run(
            "2030-01-01T00:00:00Z",
            "UTC",
            &["hooks", "log", "daily-note", "--json"],
        );
        assert!(out.status.success(), "{}", text(&out.stderr));
        text(&out.stdout)
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn notes(&self) -> Vec<String> {
        let dir = self.path().join("sigil/notes/daily");
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|dir| {
                dir.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn outcome(record: &Value) -> String {
    match &record["outcome"] {
        Value::String(name) => name.clone(),
        Value::Object(map) => map.keys().next().unwrap().clone(),
        other => panic!("{other}"),
    }
}

fn count(records: &[Value], wanted: &str) -> usize {
    records
        .iter()
        .filter(|record| outcome(record) == wanted)
        .count()
}

const MADRID: &str = "Europe/Madrid";

#[test]
fn racing_ticks_for_one_slot_run_it_once() {
    let home = Home::new(FIXTURE);
    let children: Vec<Child> = (0..6)
        .map(|i| {
            let now = if i % 2 == 0 {
                "2026-11-10T08:30:02+01:00"
            } else {
                "2026-11-10T09:05:00+01:00"
            };
            home.spawn(now, MADRID, &["hooks", "tick", "daily-note"])
        })
        .collect();

    for child in children {
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
    }

    let records = home.records();
    assert_eq!(count(&records, "ok"), 1, "{records:#?}");
    assert_eq!(count(&records, "running"), 0);
    assert_eq!(home.notes(), ["2026-11-10.md"]);
}

#[test]
fn a_slot_missed_in_sleep_runs_at_wake_as_catch_up_with_how_late() {
    let home = Home::new(FIXTURE);

    let out = home.run(
        "2026-11-10T09:05:00+01:00",
        MADRID,
        &["hooks", "tick", "daily-note"],
    );

    assert!(out.status.success(), "{}", text(&out.stderr));
    let records = home.records();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["fired_by"]["catch_up"]["missed_by"], "35m");
    assert_eq!(records[0]["slot"], "2026-11-10T07:30:00Z");
    let log = home.run(
        "2030-01-01T00:00:00Z",
        MADRID,
        &["hooks", "log", "daily-note"],
    );
    assert!(
        text(&log.stdout).contains("fired_by: catch_up (35m late)"),
        "{}",
        text(&log.stdout)
    );
    let again = home.run(
        "2026-11-10T09:06:00+01:00",
        MADRID,
        &["hooks", "tick", "daily-note"],
    );
    assert!(text(&again.stdout).contains("nothing due"));
    assert_eq!(home.records().len(), 1);
}

#[test]
fn a_slot_past_the_window_is_logged_as_skipped_and_nothing_runs() {
    let home = Home::new(FIXTURE);

    let out = home.run(
        "2026-11-10T22:30:00+01:00",
        MADRID,
        &["hooks", "tick", "daily-note"],
    );

    assert!(out.status.success(), "{}", text(&out.stderr));
    let records = home.records();
    assert_eq!(count(&records, "skipped_stale"), 1, "{records:#?}");
    let why = records[0]["outcome"]["skipped_stale"].as_str().unwrap();
    assert!(why.contains("14h late") && why.contains("12h"), "{why}");
    assert!(home.notes().is_empty());
}

#[test]
fn the_slot_follows_08_30_in_the_zone_the_process_runs_in() {
    for (tz, slot) in [
        ("America/New_York", "2026-11-10T13:30:00Z"),
        ("Asia/Tokyo", "2026-11-09T23:30:00Z"),
    ] {
        let home = Home::new(FIXTURE);

        let out = home.run("2026-11-10T14:00:00Z", tz, &["hooks", "tick", "daily-note"]);

        assert!(out.status.success(), "{tz}: {}", text(&out.stderr));
        let records = home.records();
        assert_eq!(records.len(), 1, "{tz}");
        assert_eq!(records[0]["slot"], slot, "{tz}");
    }
}

#[test]
fn spring_forward_and_autumn_fold_slots_run_once_through_the_binary() {
    let two_thirty = FIXTURE.replace("08:30", "02:30");
    let tick = |home: &Home, now: &str| {
        let out = home.run(now, MADRID, &["hooks", "tick", "daily-note"]);
        assert!(out.status.success(), "{now}: {}", text(&out.stderr));
    };

    let spring = Home::new(&two_thirty);
    tick(&spring, "2026-03-28T02:30:01+01:00");
    for now in [
        "2026-03-29T03:29:59+02:00",
        "2026-03-29T03:30:00+02:00",
        "2026-03-29T04:00:00+02:00",
        "2026-03-29T23:00:00+02:00",
    ] {
        tick(&spring, now);
    }
    assert_eq!(count(&spring.records(), "ok"), 2);

    let autumn = Home::new(&two_thirty);
    tick(&autumn, "2026-10-24T02:30:01+02:00");
    for now in [
        "2026-10-25T02:30:00+02:00",
        "2026-10-25T02:30:00+01:00",
        "2026-10-25T09:00:00+01:00",
    ] {
        tick(&autumn, now);
    }
    assert_eq!(count(&autumn.records(), "ok"), 2);
}

#[test]
fn fire_runs_a_named_slot_once_and_tick_leaves_it_alone() {
    let home = Home::new(FIXTURE);
    let fire = |now: &str| {
        home.run(
            now,
            MADRID,
            &["hooks", "fire", "daily-note", "--slot", "2026-11-10T08:30"],
        )
    };

    let first = fire("2026-11-10T08:30:03+01:00");
    let second = fire("2026-11-10T08:31:00+01:00");
    let tick = home.run(
        "2026-11-10T08:32:00+01:00",
        MADRID,
        &["hooks", "tick", "daily-note"],
    );

    assert!(first.status.success() && second.status.success() && tick.status.success());
    assert_eq!(count(&home.records(), "ok"), 1);
    assert_eq!(home.notes(), ["2026-11-10.md"]);
}

#[test]
fn a_scheduled_hook_with_an_uppercase_extension_can_tick() {
    let home = Home::new(FIXTURE);
    let hooks = home.path().join("sigil/hooks");
    std::fs::rename(hooks.join("daily-note.yaml"), hooks.join("daily-note.YAML")).unwrap();

    let out = home.run(
        "2026-11-10T08:30:03+01:00",
        MADRID,
        &["hooks", "tick", "daily-note"],
    );

    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(home.notes(), ["2026-11-10.md"]);
}

#[test]
fn a_bad_clock_a_bad_slot_and_an_unknown_hook_run_nothing() {
    let home = Home::new(FIXTURE);

    let clock = home.run("tomorrow", MADRID, &["hooks", "tick", "daily-note"]);
    let slot = home.run(
        "2026-11-10T09:00:00+01:00",
        MADRID,
        &["hooks", "fire", "daily-note", "--slot", "soon"],
    );
    let unknown = home.run(
        "2026-11-10T09:00:00+01:00",
        MADRID,
        &["hooks", "tick", "nope"],
    );
    let escape = home.run(
        "2026-11-10T09:00:00+01:00",
        MADRID,
        &["hooks", "tick", "../config"],
    );

    assert_eq!(clock.status.code(), Some(2));
    assert!(
        text(&clock.stderr).contains("SIGIL_NOW"),
        "{}",
        text(&clock.stderr)
    );
    assert_eq!(slot.status.code(), Some(2));
    assert_eq!(unknown.status.code(), Some(2));
    assert_eq!(escape.status.code(), Some(2));
    assert!(home.records().is_empty() && home.notes().is_empty());
}

#[test]
fn a_corrupt_slot_record_fails_the_tick_and_names_the_file() {
    let home = Home::new(FIXTURE);
    let dir = home.path().join("sigil/state/runs/daily-note");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("20261110T073000Z.json"), "{not json").unwrap();

    let out = home.run(
        "2026-11-10T08:30:02+01:00",
        MADRID,
        &["hooks", "tick", "daily-note"],
    );

    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("20261110T073000Z.json"),
        "{}",
        text(&out.stderr)
    );
    assert!(home.notes().is_empty());
}

fn bundle(home: &Home, id: &str) -> PathBuf {
    let app = home.path().join("Sigil Lane.app");
    std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    let mut info = plist::Dictionary::new();
    info.insert("CFBundleIdentifier".into(), id.into());
    plist::Value::Dictionary(info)
        .to_file_xml(app.join("Contents/Info.plist"))
        .unwrap();
    app
}

#[test]
fn sync_writes_one_plist_per_scheduled_hook_and_converges() {
    let home = Home::new(FIXTURE);
    std::fs::write(
        home.path().join("sigil/hooks/by-hand.yaml"),
        "title: By hand\ntrigger: manual\nsteps:\n  - notify: {title: hi}\n",
    )
    .unwrap();
    let app = bundle(&home, "io.github.morozred.sigil-lane");
    let agents = home.path().join("agents");
    let sync = || {
        home.run(
            "2026-11-10T10:00:00Z",
            MADRID,
            &[
                "hooks",
                "sync",
                "--no-load",
                "--app",
                app.to_str().unwrap(),
                "--agents-dir",
                agents.to_str().unwrap(),
            ],
        )
    };
    let hooks_dir = home.path().join("sigil/hooks");

    let first = sync();
    let second = sync();

    assert!(first.status.success(), "{}", text(&first.stderr));
    let plist = std::fs::read_dir(&agents)
        .unwrap()
        .flatten()
        .next()
        .expect("one job was written")
        .path();
    let label = plist.file_stem().unwrap().to_str().unwrap().to_owned();
    let scope = label
        .strip_prefix("io.github.morozred.sigil-lane.hook.")
        .and_then(|rest| rest.strip_suffix(".daily-note"))
        .unwrap_or_else(|| panic!("a label scoped by the home: {label}"));
    assert!(scope.len() == 8 && scope.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert!(text(&first.stdout).contains(&format!("wrote {label}")));
    assert!(
        text(&second.stdout).contains("1 unchanged") && !text(&second.stdout).contains("wrote")
    );
    let job = plist::Value::from_file(&plist).unwrap();
    let job = job.as_dictionary().unwrap();
    let args: Vec<&str> = job["ProgramArguments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_string().unwrap())
        .collect();
    assert!(
        args[0].ends_with("Sigil Lane.app/Contents/MacOS/sigil"),
        "{args:?}"
    );
    assert_eq!(args[1..], ["hooks", "tick", "daily-note"]);
    assert_eq!(std::fs::read_dir(&agents).unwrap().flatten().count(), 1);

    std::fs::remove_file(hooks_dir.join("daily-note.yaml")).unwrap();
    let third = sync();
    assert!(text(&third.stdout).contains(&format!("removed {label}")));
    assert_eq!(std::fs::read_dir(&agents).unwrap().flatten().count(), 0);
}

#[test]
fn the_panel_runs_hooks_sync_when_it_is_ready() {
    let home = Home::new(FIXTURE);
    let script = home.path().join("idle.json");
    std::fs::write(
        &script,
        r#"{"events": [{"t": 0.5, "type": "mark", "name": "end"}]}"#,
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_HOME", home.path().join("sigil"))
        .env("HOME", home.path())
        .env_remove("SIGIL_PERF")
        .args(["panel", "--script"])
        .arg(&script)
        .arg("--realtime")
        .stdin(Stdio::null())
        .output()
        .expect("sigil starts");

    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("hooks: ")
            && text(&out.stderr).contains("not inside an app bundle"),
        "the child `hooks sync` says it cannot sync outside a bundle: {}",
        text(&out.stderr)
    );
    assert!(
        !home.path().join("Library").exists(),
        "nothing reached LaunchAgents"
    );
}

#[test]
fn hooks_run_respects_sigil_now() {
    let home = Home::new(FIXTURE);
    let out = home.run(
        "2026-11-10T09:15:00+01:00",
        MADRID,
        &["hooks", "run", "daily-note"],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(home.notes(), ["2026-11-10.md"]);

    let bad = home.run("tomorrow", MADRID, &["hooks", "run", "daily-note"]);
    assert_eq!(bad.status.code(), Some(2));
    assert!(
        text(&bad.stderr).contains("SIGIL_NOW"),
        "{}",
        text(&bad.stderr)
    );
}
