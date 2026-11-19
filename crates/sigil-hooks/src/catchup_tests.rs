use std::cell::RefCell;
use std::path::Path;
use std::process::Command;

use sigil_core::Config;

use super::*;
use crate::hook::parse;

const MADRID: &str = "Europe/Madrid";

fn paths_in(dir: &Path) -> Paths {
    let paths = Paths::new(dir.to_owned(), &Config::default());
    paths.ensure().unwrap();
    paths
}

fn hook_with(missed: &str, at: &str) -> Hook {
    let yaml = format!(
        "title: Morning standup\ntrigger:\n  schedule:\n    at: \"{at}\"\n{missed}steps:\n  - save_note:\n      path: \"standup/{{{{date}}}}.md\"\n      template: \"slot {{{{date}}}} {{{{time}}}}\"\n"
    );
    parse("standup".parse().unwrap(), &yaml).expect("hook parses")
}

fn standup() -> Hook {
    hook_with("", "08:30")
}

fn failing() -> Hook {
    let yaml = "title: Morning standup\ntrigger:\n  schedule:\n    at: \"08:30\"\nsteps:\n  - save_note:\n      path: standup/x.md\n      template: \"{{nope}}\"\n";
    parse("standup".parse().unwrap(), yaml).expect("hook parses")
}

fn zoned(text: &str) -> Zoned {
    format!("{text}[{MADRID}]").parse().expect("a zoned time")
}

#[derive(Default)]
struct Posts(RefCell<Vec<(String, String, String)>>);

impl Notifier for Posts {
    fn post(&self, id: &str, title: &str, body: &str) -> Result<(), String> {
        self.0
            .borrow_mut()
            .push((id.to_owned(), title.to_owned(), body.to_owned()));
        Ok(())
    }
}

impl Posts {
    fn count(&self) -> usize {
        self.0.borrow().len()
    }
}

fn records(paths: &Paths) -> Vec<RunRecord> {
    RunLog::new(paths)
        .records(&"standup".parse().unwrap())
        .records
}

fn count(paths: &Paths, wanted: impl Fn(&RunOutcome) -> bool) -> usize {
    records(paths)
        .iter()
        .filter(|record| wanted(&record.outcome))
        .count()
}

fn notes(paths: &Paths) -> usize {
    std::fs::read_dir(paths.notes.join("standup")).map_or(0, |dir| dir.count())
}

fn ran(ticked: Ticked) -> Ran {
    match ticked {
        Ticked::Ran(ran) => ran,
        other => panic!("expected a run, got {other:?}"),
    }
}

#[test]
fn on_time_runs_slot() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let posts = Posts::default();

    let ran = ran(tick(&paths, &standup(), &zoned("2026-11-10T08:30:04"), &posts).unwrap());

    assert_eq!(ran.record.outcome, RunOutcome::Ok);
    assert_eq!(ran.record.fired_by, FiredBy::Launchd);
    assert_eq!(notes(&paths), 1);
    assert_eq!(posts.count(), 0, "a run that went well posts nothing");
}

#[test]
fn second_tick_same_slot_is_noop() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = standup();
    ran(tick(&paths, &hook, &zoned("2026-11-10T08:30:04"), &Silent).unwrap());

    for later in [
        "2026-11-10T08:30:30",
        "2026-11-10T09:05:00",
        "2026-11-10T23:59:00",
    ] {
        let again = tick(&paths, &hook, &zoned(later), &Silent).unwrap();
        assert!(matches!(again, Ticked::Idle), "{later}: {again:?}");
    }
    assert_eq!(records(&paths).len(), 1);
    assert_eq!(notes(&paths), 1);
}

#[test]
fn before_the_slot_nothing_is_owed_for_a_hook_that_ran_yesterday() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = standup();
    ran(tick(&paths, &hook, &zoned("2026-11-09T08:30:04"), &Silent).unwrap());

    let early = tick(&paths, &hook, &zoned("2026-11-10T08:29:59"), &Silent).unwrap();

    assert!(matches!(early, Ticked::Idle));
    assert_eq!(records(&paths).len(), 1);
}

#[test]
fn missed_inside_window_catches_up_once() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = standup();

    let late = ran(tick(&paths, &hook, &zoned("2026-11-10T09:05:00"), &Silent).unwrap());

    assert_eq!(
        late.record.fired_by,
        FiredBy::CatchUp {
            missed_by: Duration::from_secs(35 * 60)
        }
    );
    assert_eq!(
        late.record.slot.unwrap().0,
        zoned("2026-11-10T08:30").timestamp()
    );
    let again = tick(&paths, &hook, &zoned("2026-11-10T09:06:00"), &Silent).unwrap();
    assert!(matches!(again, Ticked::Idle));
    assert_eq!(count(&paths, |outcome| *outcome == RunOutcome::Ok), 1);
}

#[test]
fn missed_outside_window_records_skip() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let posts = Posts::default();

    let ticked = tick(&paths, &standup(), &zoned("2026-11-10T22:30:00"), &posts).unwrap();

    let Ticked::Skipped(record) = ticked else {
        panic!("a 14 h late slot is skipped, got {ticked:?}");
    };
    let RunOutcome::SkippedStale(why) = &record.outcome else {
        panic!("{record:?}");
    };
    assert!(why.contains("14h late") && why.contains("12h"), "{why}");
    assert_eq!(notes(&paths), 0, "nothing ran");
    assert_eq!(posts.count(), 1);
    assert!(posts.0.borrow()[0].2.contains("14h late"));
}

#[test]
fn two_missed_slots_run_only_latest() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = hook_with("missed: {catch_up_within: 72h}\n", "08:30");
    ran(tick(&paths, &hook, &zoned("2026-11-09T08:30:02"), &Silent).unwrap());

    let late = ran(tick(&paths, &hook, &zoned("2026-11-11T10:00:00"), &Silent).unwrap());

    assert_eq!(
        late.record.slot.unwrap().0,
        zoned("2026-11-11T08:30").timestamp()
    );
    assert_eq!(count(&paths, |outcome| *outcome == RunOutcome::Ok), 2);
    let superseded: Vec<_> = records(&paths)
        .into_iter()
        .filter(|record| matches!(&record.outcome, RunOutcome::SkippedStale(why) if why.contains("superseded")))
        .collect();
    assert_eq!(superseded.len(), 1, "Tuesday is on the log as skipped");
    assert_eq!(
        superseded[0].slot.unwrap().0,
        zoned("2026-11-10T08:30").timestamp()
    );
}

/// Monday's slot ran. The Mac sleeps from 23:00 Monday, for 12 hours or for 3 days.
#[test]
fn each_missed_policy_after_a_twelve_hour_and_a_three_day_sleep() {
    struct Case {
        missed: &'static str,
        wake: &'static str,
        runs: usize,
        skips: usize,
        posts: usize,
    }
    let cases = [
        // 12 h sleep, Tuesday's slot is 2 h 30 m late at wake.
        Case {
            missed: "",
            wake: "2026-11-10T11:00:00",
            runs: 2,
            skips: 0,
            posts: 0,
        },
        Case {
            missed: "missed: skip\n",
            wake: "2026-11-10T11:00:00",
            runs: 1,
            skips: 1,
            posts: 1,
        },
        Case {
            missed: "missed: {catch_up_within: 2h}\n",
            wake: "2026-11-10T11:00:00",
            runs: 1,
            skips: 1,
            posts: 1,
        },
        Case {
            missed: "missed: {catch_up_within: 72h}\n",
            wake: "2026-11-10T11:00:00",
            runs: 2,
            skips: 0,
            posts: 0,
        },
        // 3 day sleep, Thursday's slot is 14 h 30 m late and Tuesday's and Wednesday's are gone.
        Case {
            missed: "",
            wake: "2026-11-12T23:00:00",
            runs: 1,
            skips: 3,
            posts: 1,
        },
        Case {
            missed: "missed: skip\n",
            wake: "2026-11-12T23:00:00",
            runs: 1,
            skips: 3,
            posts: 1,
        },
        Case {
            missed: "missed: {catch_up_within: 72h}\n",
            wake: "2026-11-12T23:00:00",
            runs: 2,
            skips: 2,
            posts: 0,
        },
    ];
    for case in cases {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(home.path());
        let posts = Posts::default();
        let hook = hook_with(case.missed, "08:30");
        ran(tick(&paths, &hook, &zoned("2026-11-09T08:30:02"), &posts).unwrap());

        tick(&paths, &hook, &zoned(case.wake), &posts).unwrap();
        tick(&paths, &hook, &zoned(case.wake), &posts).unwrap();

        let runs = count(&paths, |outcome| *outcome == RunOutcome::Ok);
        let skips = count(&paths, |outcome| {
            matches!(outcome, RunOutcome::SkippedStale(_))
        });
        let name = format!("{:?} waking {}", case.missed, case.wake);
        assert_eq!(runs, case.runs, "runs, {name}");
        assert_eq!(skips, case.skips, "skips, {name}");
        assert_eq!(posts.count(), case.posts, "posts, {name}");
    }
}

#[test]
fn spring_forward_gap_slot_runs_once() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = hook_with("", "02:30");
    ran(tick(&paths, &hook, &zoned("2026-03-28T02:30:02"), &Silent).unwrap());
    let gap_slot = zoned("2026-03-29T03:30:00");
    assert_eq!(gap_slot.timestamp().to_string(), "2026-03-29T01:30:00Z");

    let before = tick(&paths, &hook, &zoned("2026-03-29T03:29:59"), &Silent).unwrap();
    let at = tick(&paths, &hook, &gap_slot, &Silent).unwrap();
    let after = tick(&paths, &hook, &zoned("2026-03-29T04:00:00"), &Silent).unwrap();
    let evening = tick(&paths, &hook, &zoned("2026-03-29T21:00:00"), &Silent).unwrap();

    assert!(matches!(before, Ticked::Idle), "{before:?}");
    let ran = ran(at);
    assert_eq!(ran.record.fired_by, FiredBy::Launchd);
    assert!(matches!(after, Ticked::Idle) && matches!(evening, Ticked::Idle));
    assert_eq!(count(&paths, |outcome| *outcome == RunOutcome::Ok), 2);
}

#[test]
fn spring_forward_gap_slot_caught_up_after_sleep_runs_once() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = hook_with("", "02:30");
    ran(tick(&paths, &hook, &zoned("2026-03-28T02:30:02"), &Silent).unwrap());

    let woke = ran(tick(&paths, &hook, &zoned("2026-03-29T08:00:00"), &Silent).unwrap());

    assert_eq!(
        woke.record.fired_by,
        FiredBy::CatchUp {
            missed_by: Duration::from_secs(4 * 3600 + 30 * 60)
        }
    );
    let again = tick(&paths, &hook, &zoned("2026-03-29T08:01:00"), &Silent).unwrap();
    assert!(matches!(again, Ticked::Idle));
}

#[test]
fn autumn_fold_slot_runs_once() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = hook_with("", "02:30");
    ran(tick(&paths, &hook, &zoned("2026-10-24T02:30:02"), &Silent).unwrap());
    let first: Zoned = "2026-10-25T02:30:00+02:00[Europe/Madrid]".parse().unwrap();
    let second: Zoned = "2026-10-25T02:30:00+01:00[Europe/Madrid]".parse().unwrap();
    assert_eq!(
        second
            .timestamp()
            .duration_since(first.timestamp())
            .as_secs(),
        3600
    );

    let first_pass = tick(&paths, &hook, &first, &Silent).unwrap();
    let second_pass = tick(&paths, &hook, &second, &Silent).unwrap();
    let later = tick(&paths, &hook, &zoned("2026-10-25T09:00:00"), &Silent).unwrap();

    let first_run = ran(first_pass);
    assert_eq!(first_run.record.fired_by, FiredBy::Launchd);
    assert!(matches!(second_pass, Ticked::Idle), "{second_pass:?}");
    assert!(matches!(later, Ticked::Idle));
    assert_eq!(count(&paths, |outcome| *outcome == RunOutcome::Ok), 2);
}

#[test]
fn autumn_fold_slept_through_both_passes_runs_once_late_from_the_first() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = hook_with("", "02:30");
    ran(tick(&paths, &hook, &zoned("2026-10-24T02:30:02"), &Silent).unwrap());

    let woke: Zoned = "2026-10-25T02:45:00+01:00[Europe/Madrid]".parse().unwrap();
    let late = ran(tick(&paths, &hook, &woke, &Silent).unwrap());

    assert_eq!(
        late.record.fired_by,
        FiredBy::CatchUp {
            missed_by: Duration::from_secs(75 * 60)
        }
    );
}

#[test]
fn a_run_killed_midway_is_reported_once_and_never_rerun() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = standup();
    let posts = Posts::default();
    let log = RunLog::new(&paths);
    let key = SlotKey {
        hook: hook.id.clone(),
        slot: Slot(zoned("2026-11-10T08:30").timestamp()),
    };
    let Claim::Claimed(claimed) = log
        .claim(
            &key,
            FiredBy::Launchd,
            zoned("2026-11-10T08:30:01").timestamp(),
        )
        .unwrap()
    else {
        panic!("the first claim wins");
    };
    let pid = kill_owner(&paths, claimed);

    let after = tick(&paths, &hook, &zoned("2026-11-10T08:31:00"), &posts).unwrap();

    let Ticked::Reported(record) = after else {
        panic!("a dead run is reported, got {after:?}");
    };
    let RunOutcome::Failed(why) = &record.outcome else {
        panic!("{record:?}");
    };
    assert_eq!(
        why,
        &format!("its run (pid {pid}) died before it finished; not rerun")
    );
    assert_eq!(notes(&paths), 0, "the slot is not run again");
    assert_eq!(records(&paths).len(), 1);
    assert_eq!(posts.count(), 1);
    assert!(posts.0.borrow()[0].2.contains("not rerun"));
    for later in ["2026-11-10T08:32:00", "2026-11-10T09:00:00"] {
        let again = tick(&paths, &hook, &zoned(later), &posts).unwrap();
        assert!(matches!(again, Ticked::Idle), "{again:?}");
    }
    assert_eq!(posts.count(), 1);
    assert_eq!(notes(&paths), 0);
}

#[test]
fn a_run_killed_after_its_step_does_not_save_the_note_twice() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = standup();
    let posts = Posts::default();
    let first = ran(tick(&paths, &hook, &zoned("2026-11-10T08:30:02"), &posts).unwrap());
    assert_eq!(notes(&paths), 1);
    kill_owner(&paths, first.record);

    let after = tick(&paths, &hook, &zoned("2026-11-10T08:40:00"), &posts).unwrap();
    let fired = fire(
        &paths,
        &hook,
        Slot(zoned("2026-11-10T08:30").timestamp()),
        &zoned("2026-11-10T08:41:00"),
        &posts,
    )
    .unwrap();

    assert!(matches!(after, Ticked::Reported(_)), "{after:?}");
    assert!(matches!(fired, Ticked::Idle), "{fired:?}");
    assert_eq!(notes(&paths), 1, "one execution for the slot");
    assert_eq!(posts.count(), 1);
}

#[test]
fn a_stuck_run_on_an_earlier_slot_is_closed_and_reported_once() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = standup();
    let posts = Posts::default();
    let log = RunLog::new(&paths);
    let monday = SlotKey {
        hook: hook.id.clone(),
        slot: Slot(zoned("2026-11-09T08:30").timestamp()),
    };
    log.claim(
        &monday,
        FiredBy::Launchd,
        zoned("2026-11-09T08:30:01").timestamp(),
    )
    .unwrap();

    let tuesday = tick(&paths, &hook, &zoned("2026-11-10T08:30:20"), &posts).unwrap();
    let wednesday = tick(&paths, &hook, &zoned("2026-11-11T08:30:20"), &posts).unwrap();

    assert_eq!(ran(tuesday).record.outcome, RunOutcome::Ok);
    assert_eq!(ran(wednesday).record.outcome, RunOutcome::Ok);
    let held = log.for_slot(&monday).unwrap().unwrap();
    assert!(
        matches!(&held.outcome, RunOutcome::Failed(why) if why.contains("never finished")),
        "{held:?}"
    );
    assert_eq!(posts.count(), 1, "reported once, not once per later tick");
    assert!(posts.0.borrow()[0].0.contains("20261109T073000Z"));
    assert_eq!(notes(&paths), 2);
}

#[test]
fn a_hook_with_no_records_records_the_slots_it_missed_since_it_was_armed() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = standup();
    arm(&paths, &hook.id, zoned("2026-11-09T06:00:00").timestamp()).unwrap();

    let woke = tick(&paths, &hook, &zoned("2026-11-11T08:30:05"), &Silent).unwrap();

    assert_eq!(ran(woke).record.outcome, RunOutcome::Ok);
    assert_eq!(
        count(&paths, |outcome| matches!(
            outcome,
            RunOutcome::SkippedStale(why) if why.contains("superseded")
        )),
        2,
        "Monday and Tuesday are recorded, not silently dropped"
    );
    assert_eq!(notes(&paths), 1);
}

#[test]
fn an_unarmed_hook_with_no_records_invents_no_skips() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());

    let woke = tick(&paths, &standup(), &zoned("2026-11-11T08:30:05"), &Silent).unwrap();

    assert_eq!(ran(woke).record.outcome, RunOutcome::Ok);
    assert_eq!(records(&paths).len(), 1);
}

#[test]
fn a_close_that_lost_the_race_to_a_finished_run_changes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = standup();
    let posts = Posts::default();
    let log = RunLog::new(&paths);
    let key = SlotKey {
        hook: hook.id.clone(),
        slot: Slot(zoned("2026-11-10T08:30").timestamp()),
    };
    let Claim::Claimed(claimed) = log
        .claim(
            &key,
            FiredBy::Launchd,
            zoned("2026-11-10T08:30:01").timestamp(),
        )
        .unwrap()
    else {
        panic!("the first claim wins");
    };
    let stale_read = claimed.clone();
    let mut finished = claimed;
    finished.outcome = RunOutcome::Ok;
    finished.finished = Some(zoned("2026-11-10T08:30:02").timestamp());
    log.finish(&finished).unwrap();

    let closed = close(
        &paths,
        &hook,
        stale_read,
        &zoned("2026-11-10T12:00:00"),
        &posts,
    )
    .unwrap();

    assert!(closed.is_none());
    assert_eq!(posts.count(), 0);
    assert_eq!(log.for_slot(&key).unwrap().unwrap().outcome, RunOutcome::Ok);
}

#[test]
fn a_run_ends_on_the_clock_it_started_on() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());

    let ran = ran(tick(&paths, &standup(), &zoned("2030-03-04T08:30:02"), &Silent).unwrap());

    let took = ran
        .record
        .started
        .duration_until(ran.record.finished.unwrap());
    assert!(
        !took.is_negative() && took < SignedDuration::from_secs(5),
        "a run under a fake clock took {took}"
    );
}

/// Rewrites the record's pid to one whose process has exited, as if its run had been killed.
fn kill_owner(paths: &Paths, record: RunRecord) -> u32 {
    let mut child = Command::new("true").spawn().unwrap();
    let dead = child.id();
    child.wait().unwrap();
    let mut json: serde_json::Value = serde_json::from_str(&record.json()).unwrap();
    json["outcome"] = serde_json::json!({ "running": { "pid": dead } });
    let file = paths
        .state
        .join("runs/standup")
        .join(format!("{}.json", record.key()));
    std::fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
    dead
}

#[test]
fn a_live_run_is_left_alone_and_a_recycled_pid_is_reported() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = standup();
    let posts = Posts::default();
    let log = RunLog::new(&paths);
    let key = SlotKey {
        hook: hook.id.clone(),
        slot: Slot(zoned("2026-11-10T08:30").timestamp()),
    };
    log.claim(
        &key,
        FiredBy::Launchd,
        zoned("2026-11-10T08:30:01").timestamp(),
    )
    .unwrap();

    let busy = tick(&paths, &hook, &zoned("2026-11-10T08:35:00"), &posts).unwrap();
    assert!(matches!(busy, Ticked::Idle), "{busy:?}");
    assert_eq!(posts.count(), 0);

    let stuck = tick(&paths, &hook, &zoned("2026-11-10T12:00:00"), &posts).unwrap();

    let Ticked::Reported(record) = stuck else {
        panic!("a run alive 3.5 h after it started is reported, got {stuck:?}");
    };
    assert!(matches!(&record.outcome, RunOutcome::Failed(why) if why.contains("never finished")));
    assert_eq!(posts.count(), 1);
    let after = tick(&paths, &hook, &zoned("2026-11-10T12:05:00"), &posts).unwrap();
    assert!(matches!(after, Ticked::Idle));
    assert_eq!(posts.count(), 1);
}

fn agent_standup(timeout: &str) -> Hook {
    let yaml = format!(
        "title: Morning standup\ntrigger:\n  schedule:\n    at: \"08:30\"\nsteps:\n  - run_agent: {{agent: claude, prompt: standup.md, timeout: {timeout}}}\n"
    );
    parse("standup".parse().unwrap(), &yaml).expect("hook parses")
}

fn claim_for(paths: &Paths, hook: &Hook) {
    let key = SlotKey {
        hook: hook.id.clone(),
        slot: Slot(zoned("2026-11-10T08:30").timestamp()),
    };
    RunLog::new(paths)
        .claim(
            &key,
            FiredBy::Launchd,
            zoned("2026-11-10T08:30:00").timestamp(),
        )
        .unwrap();
}

#[test]
fn a_live_pid_without_an_agent_step_is_stuck_after_an_hour() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = standup();
    claim_for(&paths, &hook);

    let inside = tick(&paths, &hook, &zoned("2026-11-10T09:20:00"), &Silent).unwrap();
    assert!(matches!(inside, Ticked::Idle), "{inside:?}");
    let past = tick(&paths, &hook, &zoned("2026-11-10T09:40:00"), &Silent).unwrap();

    assert!(matches!(past, Ticked::Reported(_)), "{past:?}");
    assert_eq!(stuck_after(&hook), MIN_STUCK);
}

#[test]
fn a_live_pid_is_stuck_after_twice_the_combined_agent_timeouts() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let mut hook = agent_standup("2h");
    hook.steps.extend(agent_standup("1h").steps);
    claim_for(&paths, &hook);

    let within = tick(&paths, &hook, &zoned("2026-11-10T13:30:00"), &Silent).unwrap();
    assert!(
        matches!(within, Ticked::Idle),
        "5 h into a 6 h limit: {within:?}"
    );
    let past = tick(&paths, &hook, &zoned("2026-11-10T15:00:00"), &Silent).unwrap();

    assert!(matches!(past, Ticked::Reported(_)), "{past:?}");
    assert_eq!(stuck_after(&hook), Duration::from_secs(6 * 60 * 60));
}

#[test]
fn a_failed_slot_posts_once_and_retries_never_post_again() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = failing();
    let posts = Posts::default();
    let slot = Slot(zoned("2026-11-10T08:30").timestamp());

    let first = ran(tick(&paths, &hook, &zoned("2026-11-10T08:30:03"), &posts).unwrap());
    assert!(matches!(first.record.outcome, RunOutcome::Failed(_)));
    assert_eq!(posts.count(), 1);
    assert!(posts.0.borrow()[0].2.contains("nope"));

    for retry in ["2026-11-10T08:31:00", "2026-11-10T09:00:00"] {
        tick(&paths, &hook, &zoned(retry), &posts).unwrap();
    }
    fire(&paths, &hook, slot, &zoned("2026-11-10T09:30:00"), &posts).unwrap();
    assert_eq!(posts.count(), 1);
}

#[test]
fn a_dead_run_whose_slot_was_already_announced_does_not_post_again() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = failing();
    let posts = Posts::default();
    let log = RunLog::new(&paths);
    let key = SlotKey {
        hook: hook.id.clone(),
        slot: Slot(zoned("2026-11-10T08:30").timestamp()),
    };
    notify_once(
        &paths,
        &key,
        &posts,
        "Morning standup failed",
        "an earlier attempt",
    );
    let Claim::Claimed(claimed) = log
        .claim(
            &key,
            FiredBy::Launchd,
            zoned("2026-11-10T08:30:01").timestamp(),
        )
        .unwrap()
    else {
        panic!("the first claim wins");
    };
    kill_owner(&paths, claimed);

    let after = tick(&paths, &hook, &zoned("2026-11-10T08:40:00"), &posts).unwrap();

    assert!(matches!(after, Ticked::Reported(_)), "{after:?}");
    assert_eq!(posts.count(), 1, "the earlier attempt's post stands");
}

struct Terminal(RefCell<usize>);

impl Notifier for Terminal {
    fn can_post(&self) -> bool {
        false
    }

    fn post(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
        *self.0.borrow_mut() += 1;
        Ok(())
    }
}

fn markers(paths: &Paths) -> usize {
    std::fs::read_dir(paths.state.join("runs/standup")).map_or(0, |dir| {
        dir.flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".notified-")
            })
            .count()
    })
}

#[test]
fn a_terminal_that_cannot_post_leaves_the_slots_notice_unspent() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let terminal = Terminal(RefCell::default());
    let hook = failing();
    let slot = Slot(zoned("2026-11-10T08:30").timestamp());
    let key = SlotKey {
        hook: hook.id.clone(),
        slot,
    };

    tick(&paths, &hook, &zoned("2026-11-10T08:30:03"), &terminal).unwrap();

    assert_eq!(*terminal.0.borrow(), 0);
    assert_eq!(
        markers(&paths),
        0,
        "no marker without a poster that can post"
    );
    let posts = Posts::default();
    notify_once(&paths, &key, &posts, "Morning standup failed", "why");
    assert_eq!(posts.count(), 1);
}

#[test]
fn a_post_the_system_refuses_gives_its_notice_back() {
    struct Refuses;
    impl Notifier for Refuses {
        fn post(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
            Err("the system did not take the notification".to_owned())
        }
    }
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let key = SlotKey {
        hook: "standup".parse().unwrap(),
        slot: Slot(zoned("2026-11-10T08:30").timestamp()),
    };

    notify_once(&paths, &key, &Refuses, "Morning standup failed", "why");

    assert_eq!(markers(&paths), 0);
    let posts = Posts::default();
    notify_once(&paths, &key, &posts, "Morning standup failed", "why");
    assert_eq!(posts.count(), 1);
}

#[test]
fn a_post_that_cannot_be_recorded_is_not_made() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let posts = Posts::default();
    let key = SlotKey {
        hook: "standup".parse().unwrap(),
        slot: Slot(zoned("2026-11-10T08:30").timestamp()),
    };
    let dir = paths.state.join("runs/standup");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();

    notify_once(&paths, &key, &posts, "Morning standup failed", "why");

    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(posts.count(), 0, "a post with no marker could repeat");
    notify_once(&paths, &key, &posts, "Morning standup failed", "why");
    assert_eq!(posts.count(), 1);
}

#[test]
fn a_failing_poster_does_not_fail_the_run() {
    struct Broken;
    impl Notifier for Broken {
        fn post(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
            Err("not in an app bundle".to_owned())
        }
    }
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());

    let ticked = tick(&paths, &failing(), &zoned("2026-11-10T08:30:03"), &Broken).unwrap();

    let ran = ran(ticked);
    assert!(matches!(ran.record.outcome, RunOutcome::Failed(_)));
}

#[test]
fn a_hook_created_after_its_slot_does_not_owe_that_slot() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = hook_with("missed: skip\n", "08:30");
    let posts = Posts::default();
    arm(&paths, &hook.id, zoned("2026-11-10T10:00:00").timestamp()).unwrap();
    arm(&paths, &hook.id, zoned("2026-11-10T18:00:00").timestamp()).unwrap();

    let same_day = tick(&paths, &hook, &zoned("2026-11-10T10:05:00"), &posts).unwrap();
    assert!(matches!(same_day, Ticked::Idle));
    assert_eq!(
        posts.count(),
        0,
        "no missed notice for a slot that predates the hook"
    );

    ran(tick(&paths, &hook, &zoned("2026-11-11T08:30:02"), &posts).unwrap());
    disarm(&paths, &hook.id);
    assert_eq!(armed(&paths, &hook.id), None);
}

#[test]
fn disabled_and_manual_hooks_owe_nothing() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let mut disabled = standup();
    disabled.enabled = false;
    let mut manual = standup();
    manual.trigger = Trigger::Manual;

    for hook in [disabled, manual] {
        let ticked = tick(&paths, &hook, &zoned("2026-11-10T09:00:00"), &Silent).unwrap();
        assert!(matches!(ticked, Ticked::Idle));
    }
    assert!(records(&paths).is_empty());
}

#[test]
fn a_corrupt_slot_record_is_an_error_naming_the_file_and_runs_nothing() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let slot = Slot(zoned("2026-11-10T08:30").timestamp());
    let dir = paths.state.join("runs/standup");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{}.json", slot.key())), "{not json").unwrap();

    let error = tick(&paths, &standup(), &zoned("2026-11-10T08:30:03"), &Silent).unwrap_err();

    assert!(error.to_string().contains(&slot.key()), "{error}");
    assert_eq!(notes(&paths), 0);
}

#[test]
fn fire_forces_a_slot_the_schedule_does_not_have_and_only_once() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let hook = standup();
    let slot = Slot(zoned("2026-11-10T13:37").timestamp());

    let first = fire(&paths, &hook, slot, &zoned("2026-11-10T13:37:02"), &Silent).unwrap();
    let again = fire(&paths, &hook, slot, &zoned("2026-11-10T13:40:00"), &Silent).unwrap();

    assert_eq!(ran(first).record.fired_by, FiredBy::Launchd);
    assert!(matches!(again, Ticked::Idle));
    assert_eq!(notes(&paths), 1);
}

#[test]
fn an_instant_reads_with_an_offset_a_zone_or_as_local_time() {
    let expected = "2026-11-10T08:05:00Z".parse::<Timestamp>().unwrap();
    for text in [
        "2026-11-10T09:05:00+01:00",
        "2026-11-10T08:05:00Z",
        "2026-11-10T09:05:00+01:00[Europe/Madrid]",
    ] {
        assert_eq!(instant(text).unwrap().timestamp(), expected, "{text}");
    }
    assert!(instant("2026-11-10T09:05").is_ok());
    assert!(instant("tomorrow").unwrap_err().contains("not a time"));
    assert_eq!(
        instant("2026-11-10T09:05:00+01:00[Europe/Madrid]")
            .unwrap()
            .time_zone()
            .iana_name(),
        Some("Europe/Madrid")
    );
}
