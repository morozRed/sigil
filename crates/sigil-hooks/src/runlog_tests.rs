use std::sync::{Arc, Barrier};

use sigil_core::Config;

use super::*;

fn log_in(dir: &Path) -> RunLog {
    RunLog::new(&Paths::new(dir.to_owned(), &Config::default()))
}

fn key() -> SlotKey {
    SlotKey {
        hook: "brief".parse().unwrap(),
        slot: Slot("2026-11-09T13:30:00Z".parse().unwrap()),
    }
}

fn record_files(dir: &Path, hook: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.join("state/runs").join(hook))
        .expect("the hook's run folder")
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort();
    names
}

fn now() -> Timestamp {
    Timestamp::now()
}

#[test]
fn same_slot_twice_is_skipped_duplicate() {
    let home = tempfile::tempdir().unwrap();
    let log = log_in(home.path());
    let Claim::Claimed(mut first) = log.claim(&key(), FiredBy::Launchd, now()).unwrap() else {
        panic!("the first claim takes the slot");
    };
    first.outcome = RunOutcome::Ok;
    first.finished = Some(now());
    log.finish(&first).unwrap();

    let late = FiredBy::CatchUp {
        missed_by: Duration::from_secs(60),
    };
    assert_eq!(
        log.claim(&key(), late, now()).unwrap(),
        Claim::SkippedDuplicate(first.clone()),
    );
    assert_eq!(
        record_files(home.path(), "brief"),
        ["20261109T133000Z.json"]
    );
    assert_eq!(log.records(&key().hook).records, [first]);
}

#[test]
fn concurrent_claims_of_one_slot_run_once() {
    let home = tempfile::tempdir().unwrap();
    let claimants = 16;
    let start = Arc::new(Barrier::new(claimants));
    let threads: Vec<_> = (0..claimants)
        .map(|_| {
            let (log, start) = (log_in(home.path()), Arc::clone(&start));
            std::thread::spawn(move || {
                start.wait();
                log.claim(&key(), FiredBy::Launchd, now()).unwrap()
            })
        })
        .collect();
    let claims: Vec<Claim> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    let won: Vec<&RunRecord> = claims
        .iter()
        .filter_map(|claim| match claim {
            Claim::Claimed(record) => Some(record),
            Claim::SkippedDuplicate(_) => None,
        })
        .collect();
    assert_eq!(won.len(), 1, "exactly one claimant runs the slot");
    for claim in &claims {
        if let Claim::SkippedDuplicate(held) = claim {
            assert_eq!(
                held.run, won[0].run,
                "every other claimant sees the winner's record"
            );
        }
    }
    assert_eq!(log_in(home.path()).records(&key().hook).records.len(), 1);
}

#[test]
fn dead_pid_claim_is_reclaimed() {
    let home = tempfile::tempdir().unwrap();
    let mut child = std::process::Command::new("true").spawn().unwrap();
    let dead = child.id();
    child.wait().unwrap();

    let log = log_in(home.path());
    let Claim::Claimed(mut crashed) = log.claim(&key(), FiredBy::Launchd, now()).unwrap() else {
        panic!("first claim");
    };
    crashed.outcome = RunOutcome::Running { pid: dead };
    log.finish(&crashed).unwrap();
    assert!(log.records(&key().hook).records[0].is_abandoned());

    let Claim::Claimed(taken) = log.claim(&key(), FiredBy::Launchd, now()).unwrap() else {
        panic!("a running record whose process is dead is stale and reclaimed");
    };
    assert_ne!(taken.run, crashed.run);
    assert_eq!(
        taken.outcome,
        RunOutcome::Running {
            pid: std::process::id()
        }
    );
    assert_eq!(log.records(&key().hook).records, [taken]);
}

#[test]
fn leftover_temp_file_is_ignored() {
    let home = tempfile::tempdir().unwrap();
    let log = log_in(home.path());
    let hook: HookId = "daily-note".parse().unwrap();
    let mut whole = log.start_manual(&hook, now()).unwrap();
    whole.outcome = RunOutcome::Ok;
    log.finish(&whole).unwrap();

    let dir = home.path().join("state/runs/daily-note");
    let half = &whole.json()[..20];
    std::fs::write(
        dir.join(format!(".{}.json.4242-0.tmp", RunId::generate())),
        half,
    )
    .unwrap();

    let read = log.records(&hook);
    assert_eq!(read.records, [whole]);
    assert!(read.unreadable.is_empty(), "{:?}", read.unreadable);
    assert_eq!(log.hooks(), [hook]);
}
