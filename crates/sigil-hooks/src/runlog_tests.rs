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

fn duplicate_of(key: &SlotKey, started: Timestamp) -> RunRecord {
    RunRecord {
        run: RunId::generate(),
        hook: key.hook.clone(),
        slot: Some(key.slot),
        fired_by: FiredBy::Launchd,
        started,
        finished: Some(started),
        outcome: RunOutcome::SkippedDuplicate,
        agent: None,
        prompt_digest: None,
        output: None,
    }
}

#[test]
fn duplicate_record_keeps_the_winner() {
    let home = tempfile::tempdir().unwrap();
    let log = log_in(home.path());
    let Claim::Claimed(mut winner) = log.claim(&key(), FiredBy::Launchd, now()).unwrap() else {
        panic!("the first claim takes the slot");
    };
    let Claim::SkippedDuplicate(_) = log.claim(&key(), FiredBy::Launchd, now()).unwrap() else {
        panic!("the second claim loses");
    };
    let duplicate = duplicate_of(&key(), now());
    log.finish(&duplicate).unwrap();
    winner.outcome = RunOutcome::Ok;
    winner.finished = Some(now());
    log.finish(&winner).unwrap();

    assert_eq!(log.for_slot(&key()).unwrap(), Some(winner.clone()));
    assert_eq!(
        record_files(home.path(), "brief"),
        [
            format!("20261109T133000Z-{}.json", duplicate.run),
            "20261109T133000Z.json".to_owned(),
        ]
    );
    assert_eq!(
        log.records(&key().hook).records,
        [winner.clone(), duplicate]
    );
    assert_eq!(
        log.latest(&key().hook),
        Some(winner),
        "a duplicate is not the last run"
    );
    let other = SlotKey {
        slot: Slot("2026-11-10T13:30:00Z".parse().unwrap()),
        ..key()
    };
    assert_eq!(log.for_slot(&other).unwrap(), None);
}

#[test]
fn latest_is_newest_by_started() {
    let home = tempfile::tempdir().unwrap();
    let log = log_in(home.path());
    let hook = key().hook;
    assert_eq!(log.latest(&hook), None);

    let mut manual = log.start_manual(&hook, now()).unwrap();
    assert_eq!(
        log.latest(&hook).as_ref(),
        Some(&manual),
        "a running run is the latest"
    );
    let earlier = now() - jiff::SignedDuration::from_hours(1);
    let Claim::Claimed(mut late_write) = log.claim(&key(), FiredBy::Launchd, earlier).unwrap()
    else {
        panic!("the slot is free");
    };
    manual.outcome = RunOutcome::Failed("boom".to_owned());
    log.finish(&manual).unwrap();
    late_write.outcome = RunOutcome::Ok;
    log.finish(&late_write).unwrap();
    assert_eq!(
        log.latest(&hook).as_ref(),
        Some(&manual),
        "the run that started last, not the one written last"
    );

    std::fs::remove_file(home.path().join("state/runs/brief.latest")).unwrap();
    assert_eq!(
        log.latest(&hook),
        Some(manual),
        "without the latest file, the log is read"
    );
}

#[test]
#[ignore = "perf probe; run with --ignored --nocapture and no rustc running"]
fn latest_and_for_slot_at_ten_thousand_records() {
    let home = tempfile::tempdir().unwrap();
    let log = log_in(home.path());
    let hook = key().hook;
    let dir = home.path().join("state/runs/brief");
    std::fs::create_dir_all(&dir).unwrap();
    let base: Timestamp = "2025-01-01T08:30:00Z".parse().unwrap();
    let mut slots = Vec::new();
    for i in 0..9_999_i64 {
        let started = base + jiff::SignedDuration::from_hours(i);
        let slot = (i % 2 == 0).then_some(Slot(started));
        let mut record = duplicate_of(&key(), started);
        record.slot = slot;
        record.fired_by = FiredBy::Manual;
        record.outcome = RunOutcome::Ok;
        slots.extend(slot);
        std::fs::write(dir.join(format!("{}.json", record.key())), record.json()).unwrap();
    }
    let mut last = log.start_manual(&hook, now()).unwrap();
    last.outcome = RunOutcome::Ok;
    log.finish(&last).unwrap();
    assert_eq!(record_files(home.path(), "brief").len(), 10_000);

    let time = |f: &dyn Fn()| {
        let mut ms: Vec<f64> = (0..1_000)
            .map(|_| {
                let start = std::time::Instant::now();
                f();
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        ms.sort_by(f64::total_cmp);
        (ms[500], ms[950])
    };
    let latest = time(&|| assert_eq!(log.latest(&hook).unwrap().run, last.run));
    let middle = SlotKey {
        hook: hook.clone(),
        slot: slots[slots.len() / 2],
    };
    let for_slot = time(&|| assert!(log.for_slot(&middle).unwrap().is_some()));
    let start = std::time::Instant::now();
    assert_eq!(log.records(&hook).records.len(), 10_000);
    let scan = start.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "10,000 records, 1,000 calls each, ms: latest p50 {:.3} p95 {:.3}, for_slot p50 {:.3} p95 {:.3}, one records() scan {scan:.1}",
        latest.0, latest.1, for_slot.0, for_slot.1
    );
    assert!(latest.1 < 20.0, "SG-13 loads its overview in 20 ms p95");
    assert!(
        for_slot.1 < 50.0,
        "SG-14 ticks with nothing due in 50 ms p95"
    );
}
