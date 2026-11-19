use std::process::{Command, Stdio};
use std::sync::{Arc, Barrier};
use std::time::Instant;

use sigil_core::Config;

use super::*;

fn log_in(dir: &Path) -> RunLog {
    RunLog::new(&Paths::new(dir.to_owned(), &Config::default()))
}

fn key() -> SlotKey {
    SlotKey {
        hook: "standup".parse().unwrap(),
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

fn latest_file(dir: &Path, hook: &str) -> PathBuf {
    dir.join("state/runs").join(hook).join(".latest")
}

fn dangling_pointer() -> String {
    format!("{} {}", RunId::generate(), RunId::generate())
}

fn newest_by_scan(log: &RunLog, hook: &HookId) -> Option<RunRecord> {
    let mut records = log.records(hook).records.into_iter().rev();
    records.find(|record| record.outcome != RunOutcome::SkippedDuplicate)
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
        record_files(home.path(), "standup"),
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
fn dead_pid_claim_is_not_taken_over_and_close_running_ends_it_once() {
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
    assert_eq!(log.running(&key().hook).unwrap().len(), 1);

    let Claim::SkippedDuplicate(held) = log.claim(&key(), FiredBy::Launchd, now()).unwrap() else {
        panic!("a dead run's slot is never claimed again: it may have done its work");
    };
    assert_eq!(held.run, crashed.run);

    let at = now();
    let closed = log
        .close_running(&crashed, "died".to_owned(), at)
        .unwrap()
        .expect("the record was still running");
    assert_eq!(closed.outcome, RunOutcome::Failed("died".to_owned()));
    assert_eq!(closed.finished, Some(at));
    assert!(log.running(&key().hook).unwrap().is_empty());
    assert!(
        log.close_running(&crashed, "again".to_owned(), now())
            .unwrap()
            .is_none(),
        "a second close finds the record already ended"
    );
    let on_disk = log.for_slot(&key()).unwrap().unwrap();
    assert_eq!(on_disk.outcome, RunOutcome::Failed("died".to_owned()));
}

#[test]
fn old_run_history_is_indexed_once_and_completed_slots_drop_out() {
    let home = tempfile::tempdir().unwrap();
    let log = log_in(home.path());
    let old = key();
    let dir = home.path().join("state/runs/standup");
    std::fs::create_dir_all(&dir).unwrap();
    let legacy = RunRecord::running(old.hook.clone(), Some(old.slot), FiredBy::Launchd, now());
    std::fs::write(dir.join(format!("{}.json", legacy.key())), legacy.json()).unwrap();

    assert_eq!(
        log.running(&old.hook).unwrap(),
        std::slice::from_ref(&legacy)
    );
    assert!(dir.join(".running/.ready").is_file());

    let current = SlotKey {
        hook: old.hook.clone(),
        slot: Slot(now()),
    };
    let Claim::Claimed(next) = log.claim(&current, FiredBy::Launchd, now()).unwrap() else {
        panic!("the next slot is unclaimed");
    };
    std::fs::write(dir.join(".running/dangling.json"), "").unwrap();
    assert_eq!(
        log.running(&old.hook).unwrap(),
        [legacy.clone(), next.clone()]
    );

    log.close_running(&legacy, "died".to_owned(), now())
        .unwrap();
    assert!(
        !dir.join(".running")
            .join(format!("{}.json", legacy.key()))
            .exists()
    );
    assert_eq!(log.running(&old.hook).unwrap(), [next]);
    assert_eq!(log.records(&old.hook).records.len(), 2);
}

#[test]
fn close_running_leaves_a_record_that_another_run_replaced() {
    let home = tempfile::tempdir().unwrap();
    let log = log_in(home.path());
    let Claim::Claimed(claimed) = log.claim(&key(), FiredBy::Launchd, now()).unwrap() else {
        panic!("first claim");
    };
    let mut stranger = claimed.clone();
    stranger.run = RunId::generate();

    let closed = log
        .close_running(&stranger, "no".to_owned(), now())
        .unwrap();

    assert!(closed.is_none());
    assert_eq!(log.for_slot(&key()).unwrap().unwrap().run, claimed.run);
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
        record_files(home.path(), "standup"),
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

    std::fs::remove_file(latest_file(home.path(), "standup")).unwrap();
    assert_eq!(
        log.latest(&hook),
        Some(manual),
        "without the latest file, the log is read"
    );
}

#[test]
fn a_fifo_pointer_is_replaced_and_a_fifo_record_is_reported() {
    let home = tempfile::tempdir().unwrap();
    let log = log_in(home.path());
    let hook = key().hook;
    let previous = log.start_manual(&hook, now()).unwrap();
    let pointer = latest_file(home.path(), "standup");
    let record = pointer.with_file_name("unreadable.json");
    std::fs::remove_file(&pointer).unwrap();
    for path in [&pointer, &record] {
        assert!(Command::new("mkfifo").arg(path).status().unwrap().success());
    }

    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let before = log.latest(&hook);
        let records = log.records(&hook);
        let current =
            log.start_manual(&hook, previous.started + jiff::SignedDuration::from_secs(1));
        let after = log.latest(&hook);
        send.send((previous, before, records, current, after))
            .unwrap();
    });
    let (previous, before, records, current, after) = receive
        .recv_timeout(Duration::from_secs(5))
        .expect("run-log reads must not block on a FIFO");
    assert_eq!(before.as_ref(), Some(&previous));
    assert_eq!(records.records, [previous]);
    assert_eq!(records.unreadable.len(), 1);
    assert_eq!(records.unreadable[0].0, record);
    assert!(records.unreadable[0].1.contains("not a regular file"));
    assert_eq!(after, Some(current.unwrap()));
    assert!(pointer.is_file());
}

const CHILD_HOME: &str = "SIGIL_RUNLOG_TEST_CHILD_HOME";

#[test]
#[ignore = "the child process that kill_mid_write_leaves_latest_newest kills"]
fn manual_starts_until_killed() {
    let Some(home) = std::env::var_os(CHILD_HOME) else {
        return;
    };
    let log = log_in(Path::new(&home));
    for _ in 0..1_000 {
        log.start_manual(&key().hook, now()).unwrap();
    }
}

#[test]
fn kill_mid_write_leaves_latest_newest() {
    let tries = 20;
    let hook = key().hook;
    let mut behind = Vec::new();
    for i in 0..tries {
        let home = tempfile::tempdir().unwrap();
        let log = log_in(home.path());
        log.start_manual(&hook, now()).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "runlog::tests::manual_starts_until_killed"])
            .args(["--ignored", "--quiet"])
            .env(CHILD_HOME, home.path())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while record_files(home.path(), "standup").len() < 2 + i % 3 {
            if Instant::now() > deadline || child.try_wait().unwrap().is_some() {
                let _ = child.kill();
                panic!("the child wrote no second record");
            }
        }
        child.kill().unwrap();
        child.wait().unwrap();
        if log.latest(&hook) != newest_by_scan(&log, &hook) {
            behind.push(i);
        }
    }
    assert!(
        behind.is_empty(),
        "{} of {tries} SIGKILLs left latest naming an older record, tries {behind:?}",
        behind.len()
    );
}

fn older_run_finishes_after_damage(pointer: &str) {
    let home = tempfile::tempdir().unwrap();
    let log = log_in(home.path());
    let hook = key().hook;
    let ten: Timestamp = "2026-11-09T10:00:00Z".parse().unwrap();
    let mut older = log.start_manual(&hook, ten).unwrap();
    let mut newer = log
        .start_manual(&hook, ten + jiff::SignedDuration::from_hours(1))
        .unwrap();
    newer.outcome = RunOutcome::Ok;
    log.finish(&newer).unwrap();

    std::fs::write(latest_file(home.path(), "standup"), pointer).unwrap();
    assert_eq!(
        log.latest(&hook).as_ref(),
        Some(&newer),
        "falls back to the log"
    );
    older.outcome = RunOutcome::Ok;
    log.finish(&older).unwrap();
    assert_eq!(
        log.latest(&hook),
        Some(newer),
        "finishing the older run does not make it the latest"
    );
}

#[test]
fn damaged_pointer_is_not_pinned_to_an_older_run() {
    older_run_finishes_after_damage("../../etc/x\0garbage");
}

#[test]
fn dangling_pointer_is_not_pinned_to_an_older_run() {
    older_run_finishes_after_damage(&dangling_pointer());
}

#[test]
fn pointer_to_a_slot_its_run_has_not_reached_is_not_trusted() {
    let home = tempfile::tempdir().unwrap();
    let log = log_in(home.path());
    let hook = key().hook;
    let Claim::Claimed(slot_run) = log.claim(&key(), FiredBy::Launchd, now()).unwrap() else {
        panic!("the slot is free");
    };
    let mut manual = log.start_manual(&hook, now()).unwrap();
    manual.outcome = RunOutcome::Ok;
    log.finish(&manual).unwrap();

    let reclaimer = RunId::generate();
    let pointer = format!("{} {reclaimer}", slot_run.key());
    std::fs::write(latest_file(home.path(), "standup"), pointer).unwrap();
    assert_eq!(
        log.latest(&hook),
        Some(manual),
        "the slot's file still holds the older run, so the log is read"
    );
}

#[test]
fn hook_ids_ending_in_latest_or_lock_keep_their_own_runs() {
    for order in [
        ["foo", "foo.latest", "foo.lock"],
        ["foo.latest", "foo.lock", "foo"],
    ] {
        let home = tempfile::tempdir().unwrap();
        let log = log_in(home.path());
        let mut runs = Vec::new();
        for id in order {
            let hook: HookId = id.parse().unwrap();
            let mut run = log
                .start_manual(&hook, now())
                .unwrap_or_else(|e| panic!("{order:?}: hook {id} starts: {e}"));
            run.outcome = RunOutcome::Ok;
            log.finish(&run)
                .unwrap_or_else(|e| panic!("{order:?}: hook {id} finishes: {e}"));
            runs.push(run);
        }
        for run in runs {
            let records = log.records(&run.hook).records;
            assert_eq!(records, std::slice::from_ref(&run), "{order:?}");
            assert_eq!(log.latest(&run.hook), Some(run), "{order:?}");
        }
        let ids: Vec<String> = log.hooks().iter().map(ToString::to_string).collect();
        assert_eq!(ids, ["foo", "foo.latest", "foo.lock"], "{order:?}");
    }
}

#[test]
#[ignore = "perf probe; run with --ignored --nocapture and no rustc running"]
fn latest_and_for_slot_at_ten_thousand_records() {
    let home = tempfile::tempdir().unwrap();
    let log = log_in(home.path());
    let hook = key().hook;
    let dir = home.path().join("state/runs/standup");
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
    assert_eq!(record_files(home.path(), "standup").len(), 10_000);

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
