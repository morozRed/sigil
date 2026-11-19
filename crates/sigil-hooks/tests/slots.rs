//! Real processes, because a thread shares the claim's `flock` file description and a process
//! does not. Each child is this test binary, started on one of the `worker_*` tests below.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jiff::Zoned;
use sigil_core::{Config, Paths};
use sigil_hooks::catchup::{Silent, Ticked, tick};
use sigil_hooks::hook::{Hook, parse};
use sigil_hooks::{Claim, FiredBy, RunLog, RunOutcome, Slot, SlotKey};

const HOME: &str = "SIGIL_SLOTS_HOME";
const NOW: &str = "SIGIL_SLOTS_NOW";
const START_AT_MS: &str = "SIGIL_SLOTS_START_AT_MS";

fn hook() -> Hook {
    let yaml = "title: Standup\ntrigger:\n  schedule:\n    at: \"08:30\"\nsteps:\n  - save_note:\n      path: standup/{{date}}.md\n      template: \"slot {{time}}\"\n";
    parse("standup".parse().unwrap(), yaml).unwrap()
}

fn paths(home: &Path) -> Paths {
    let paths = Paths::new(home.to_owned(), &Config::default());
    paths.ensure().unwrap();
    paths
}

fn zoned(text: &str) -> Zoned {
    format!("{text}[Europe/Madrid]").parse().unwrap()
}

fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis()
}

fn worker(name: &str, home: &Path, now: &str, start_at_ms: u128) -> std::process::Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env(HOME, home)
        .env(NOW, now)
        .env(START_AT_MS, start_at_ms.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the test binary starts")
}

fn words(child: std::process::Child) -> Vec<String> {
    let out = child.wait_with_output().unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.split_once("worker: "))
        .map(|(_, said)| said.to_owned())
        .collect()
}

fn wait_until(start_at_ms: u128) {
    while unix_ms() < start_at_ms {
        std::hint::spin_loop();
    }
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// A child. Waits for the shared start time so all of them reach the claim together.
#[test]
fn worker_tick() {
    let (Some(home), Some(now), Some(start)) = (env(HOME), env(NOW), env(START_AT_MS)) else {
        return;
    };
    wait_until(start.parse().unwrap());
    let paths = paths(Path::new(&home));
    let said = match tick(&paths, &hook(), &zoned(&now), &Silent) {
        Ok(Ticked::Ran(ran)) => format!("ran {:?}", ran.record.outcome),
        Ok(Ticked::Idle) => "idle".to_owned(),
        Ok(Ticked::Duplicate(_)) => "duplicate".to_owned(),
        Ok(other) => format!("{other:?}"),
        Err(error) => format!("error {error}"),
    };
    println!("worker: {said}");
}

/// A child that claims the slot and then hangs, as a run does that is about to be killed.
#[test]
fn worker_claim_and_hang() {
    let (Some(home), Some(now)) = (env(HOME), env(NOW)) else {
        return;
    };
    let paths = paths(Path::new(&home));
    let key = SlotKey {
        hook: "standup".parse().unwrap(),
        slot: Slot(zoned("2026-11-10T08:30").timestamp()),
    };
    let claim = RunLog::new(&paths).claim(&key, FiredBy::Launchd, zoned(&now).timestamp());
    assert!(matches!(claim, Ok(Claim::Claimed(_))));
    println!("worker: claimed");
    std::thread::sleep(Duration::from_secs(120));
}

fn ok_records(paths: &Paths) -> usize {
    let log = RunLog::new(paths);
    let all = log.records(&"standup".parse().unwrap()).records;
    all.iter()
        .filter(|record| record.outcome == RunOutcome::Ok)
        .count()
}

fn notes(paths: &Paths) -> usize {
    std::fs::read_dir(paths.notes.join("standup")).map_or(0, |dir| dir.count())
}

#[test]
fn processes_racing_for_one_slot_run_it_once() {
    for round in 0..6 {
        let home = tempfile::tempdir().unwrap();
        let paths = paths(home.path());
        let start = unix_ms() + 400;
        let children: Vec<_> = (0..8)
            .map(|i| {
                // Half are launchd on time, half are a catch-up after wake, one slot between them.
                let now = if i % 2 == 0 {
                    "2026-11-10T08:30:01"
                } else {
                    "2026-11-10T09:05:00"
                };
                worker("worker_tick", home.path(), now, start)
            })
            .collect();

        let said: Vec<String> = children.into_iter().flat_map(words).collect();

        assert_eq!(
            said.len(),
            8,
            "round {round}: every worker answered: {said:?}"
        );
        let ran = said.iter().filter(|word| word.starts_with("ran")).count();
        assert_eq!(ran, 1, "round {round}: {said:?}");
        assert!(
            said.iter()
                .all(|word| word.starts_with("ran") || word == "idle" || word == "duplicate"),
            "round {round}: {said:?}"
        );
        assert_eq!(ok_records(&paths), 1, "round {round}");
        assert_eq!(notes(&paths), 1, "round {round}");
    }
}

#[test]
fn a_run_killed_while_it_holds_the_slot_is_reported_by_the_next_tick_and_never_rerun() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths(home.path());
    let mut child = worker(
        "worker_claim_and_hang",
        home.path(),
        "2026-11-10T08:30:01",
        0,
    );
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    while !line.contains("worker: claimed") {
        line.clear();
        assert_ne!(
            out.read_line(&mut line).unwrap(),
            0,
            "the worker exited before it claimed"
        );
    }
    let held = RunLog::new(&paths)
        .for_slot(&SlotKey {
            hook: "standup".parse().unwrap(),
            slot: Slot(zoned("2026-11-10T08:30").timestamp()),
        })
        .unwrap()
        .expect("the claim is on disk");
    assert!(matches!(held.outcome, RunOutcome::Running { .. }));

    let during = tick(&paths, &hook(), &zoned("2026-11-10T08:31:00"), &Silent).unwrap();
    assert!(
        matches!(during, Ticked::Idle),
        "a live run is not taken over: {during:?}"
    );

    child.kill().unwrap();
    child.wait().unwrap();
    let after = tick(&paths, &hook(), &zoned("2026-11-10T08:32:00"), &Silent).unwrap();

    let Ticked::Reported(record) = after else {
        panic!("the dead run is reported, got {after:?}");
    };
    assert!(
        matches!(&record.outcome, RunOutcome::Failed(why) if why.contains("died before it finished; not rerun")),
        "{record:?}"
    );
    assert_eq!(ok_records(&paths), 0);
    assert_eq!(notes(&paths), 0, "the slot did not run a second time");
    let again = tick(&paths, &hook(), &zoned("2026-11-10T08:33:00"), &Silent).unwrap();
    assert!(matches!(again, Ticked::Idle));
}
