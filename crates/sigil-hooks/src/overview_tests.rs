use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use sigil_core::Config;

use super::*;

const WEEKDAYS: &str = "[mon, tue, wed, thu, fri]";

fn paths_in(dir: &Path) -> Paths {
    let paths = Paths::new(dir.to_owned(), &Config::default());
    paths.ensure().unwrap();
    paths
}

fn write_hook(paths: &Paths, id: &str, title: &str, trigger: &str, extra: &str) {
    fs::create_dir_all(paths.hooks()).unwrap();
    let yaml =
        format!("title: {title}\n{extra}{trigger}steps:\n  - save_note:\n      path: out.md\n");
    fs::write(paths.hooks().join(format!("{id}.yaml")), yaml).unwrap();
}

fn scheduled(paths: &Paths, id: &str, title: &str, weekdays: Option<&str>, at: &str) {
    let days = weekdays.map_or(String::new(), |d| format!("      weekdays: {d}\n"));
    let trigger = format!("trigger:\n  schedule:\n{days}      at: \"{at}\"\n");
    write_hook(paths, id, title, &trigger, "");
}

fn manual(paths: &Paths, id: &str, title: &str) {
    write_hook(paths, id, title, "trigger: manual\n", "");
}

fn zoned(text: &str) -> Zoned {
    text.parse().expect("a zoned time")
}

fn instant(text: &str) -> Timestamp {
    zoned(text).timestamp()
}

fn id(name: &str) -> HookId {
    name.parse().unwrap()
}

/// Writes one finished run that started at `started` and took `took`.
fn ran(paths: &Paths, hook: &str, started: &str, took: Duration, outcome: RunOutcome) -> RunRecord {
    let log = RunLog::new(paths);
    let started = instant(started);
    let mut record = log.start_manual(&id(hook), started).unwrap();
    record.finished = Some(started + SignedDuration::try_from(took).unwrap());
    record.outcome = outcome;
    log.finish(&record).unwrap();
    record
}

fn ok(paths: &Paths, hook: &str, started: &str) -> RunRecord {
    ran(
        paths,
        hook,
        started,
        Duration::from_secs(41),
        RunOutcome::Ok,
    )
}

fn load(paths: &Paths, now: &str) -> HookOverview {
    HookOverview::load(paths, &zoned(now))
}

fn ids(overview: &HookOverview) -> Vec<&str> {
    overview.rows.iter().map(|row| row.id().as_str()).collect()
}

fn dead_pid() -> u32 {
    let mut child = Command::new("true").spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    pid
}

#[test]
fn next_slot_skips_weekend() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    scheduled(
        &paths,
        "standup",
        "Morning standup",
        Some(WEEKDAYS),
        "08:30",
    );

    let friday_evening = zoned("2026-11-13T19:00[America/Chicago]");
    let overview = HookOverview::load(&paths, &friday_evening);

    let row = &overview.rows[0];
    assert_eq!(
        row.next,
        Some(Slot(instant("2026-11-16T08:30[America/Chicago]"))),
        "Saturday and Sunday have no slot, so the next run is Monday's"
    );
    assert_eq!(row.next_time(&friday_evening).as_deref(), Some("08:30"));
    assert_eq!(row.next_day(&friday_evening).as_deref(), Some("Monday"));
}

#[test]
fn next_slot_today_has_no_day_and_tomorrow_says_so() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    scheduled(&paths, "standup", "Morning standup", None, "08:30");

    let early = zoned("2026-11-13T07:00[America/Chicago]");
    let late = zoned("2026-11-13T09:00[America/Chicago]");
    let before = HookOverview::load(&paths, &early);
    let after = HookOverview::load(&paths, &late);

    assert_eq!(before.rows[0].next_day(&early), None);
    assert_eq!(after.rows[0].next_day(&late).as_deref(), Some("tomorrow"));
    assert_eq!(
        after.rows[0].next,
        Some(Slot(instant("2026-11-14T08:30[America/Chicago]")))
    );
}

#[test]
fn a_weekly_hook_a_week_out_is_next_week_not_today() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    scheduled(&paths, "review", "Weekly review", Some("[fri]"), "08:30");

    let now = zoned("2026-11-13T09:00[America/Chicago]");
    let row = &HookOverview::load(&paths, &now).rows[0];

    assert_eq!(row.next_day(&now).as_deref(), Some("next Friday"));
}

#[test]
fn next_runs_follow_the_zone_of_now() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    scheduled(
        &paths,
        "standup",
        "Morning standup",
        Some(WEEKDAYS),
        "08:30",
    );
    let friday: Timestamp = "2026-11-13T10:00:00Z".parse().unwrap();

    let tokyo = friday.to_zoned(TimeZone::get("Asia/Tokyo").unwrap());
    let chicago = friday.to_zoned(TimeZone::get("America/Chicago").unwrap());
    let in_tokyo = &HookOverview::load(&paths, &tokyo).rows[0];
    let in_chicago = &HookOverview::load(&paths, &chicago).rows[0];

    assert_eq!(
        in_tokyo.next,
        Some(Slot(instant("2026-11-16T08:30[Asia/Tokyo]"))),
        "it is Friday 19:00 in Tokyo, so the next run is Monday"
    );
    assert_eq!(in_tokyo.next_day(&tokyo).as_deref(), Some("Monday"));
    assert_eq!(
        in_chicago.next,
        Some(Slot(instant("2026-11-13T08:30[America/Chicago]"))),
        "it is Friday 04:00 in Chicago, so the next run is this morning"
    );
    assert_eq!(in_chicago.next_day(&chicago), None);
    assert_eq!(in_tokyo.next_time(&tokyo).as_deref(), Some("08:30"));
}

#[test]
fn scheduled_hooks_list_by_next_slot_then_manual_hooks_by_id() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    scheduled(&paths, "a-changelog", "End-of-day changelog", None, "18:00");
    scheduled(&paths, "z-standup", "Morning standup", None, "08:30");
    manual(&paths, "b-manual", "By hand");
    manual(&paths, "a-manual", "By hand too");

    let overview = load(&paths, "2026-11-13T07:00[America/Chicago]");

    assert_eq!(
        ids(&overview),
        ["z-standup", "a-changelog", "a-manual", "b-manual"]
    );
    assert!(overview.rows[0].scheduled() && !overview.rows[2].scheduled());
    assert_eq!(overview.rows[2].next, None);
}

#[test]
fn disabled_hook_is_hidden() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    scheduled(&paths, "standup", "Morning standup", None, "08:30");
    write_hook(
        &paths,
        "off",
        "Switched off",
        "trigger:\n  schedule:\n    at: \"09:00\"\n",
        "enabled: false\n",
    );

    let overview = load(&paths, "2026-11-13T07:00[America/Chicago]");

    assert_eq!(ids(&overview), ["standup"]);
    assert!(overview.errors.is_empty());
}

#[test]
fn last_record_is_newest_by_started() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    manual(&paths, "daily", "Daily");
    ok(&paths, "daily", "2026-11-12T08:00[America/Chicago]");
    let newest = ok(&paths, "daily", "2026-11-13T08:00[America/Chicago]");
    ok(&paths, "daily", "2026-11-11T08:00[America/Chicago]");
    let now = "2026-11-13T09:00[America/Chicago]";

    let pointed = load(&paths, now);
    assert_eq!(pointed.rows[0].last.as_ref(), Some(&newest));

    fs::remove_file(paths.state.join("runs/daily/.latest")).unwrap();
    let scanned = load(&paths, now);
    assert_eq!(
        scanned.rows[0].last.as_ref(),
        Some(&newest),
        "without the pointer the log's newest by start still wins"
    );
}

#[test]
fn a_duplicate_skip_is_never_the_last_result() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    scheduled(&paths, "daily", "Daily", None, "08:30");
    let log = RunLog::new(&paths);
    let key = crate::runlog::SlotKey {
        hook: id("daily"),
        slot: Slot(instant("2026-11-13T08:30[America/Chicago]")),
    };
    let started = instant("2026-11-13T08:30[America/Chicago]");
    let crate::runlog::Claim::Claimed(mut real) = log
        .claim(&key, crate::runlog::FiredBy::Launchd, started)
        .unwrap()
    else {
        panic!("the first claim takes the slot");
    };
    real.outcome = RunOutcome::Ok;
    real.finished = Some(started + SignedDuration::from_secs(41));
    log.finish(&real).unwrap();
    let mut duplicate = real.clone();
    duplicate.run = crate::runlog::RunId::generate();
    duplicate.started = started + SignedDuration::from_secs(5);
    duplicate.outcome = RunOutcome::SkippedDuplicate;
    log.finish(&duplicate).unwrap();

    let overview = load(&paths, "2026-11-13T09:00[America/Chicago]");

    assert_eq!(overview.rows[0].last.as_ref(), Some(&real));
}

#[test]
fn failed_last_run_is_flagged() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    manual(&paths, "daily", "Daily");
    manual(&paths, "slow", "Slow");
    manual(&paths, "fine", "Fine");
    manual(&paths, "mended", "Mended");
    manual(&paths, "gone", "Gone");
    let at = "2026-11-13T08:30[America/Chicago]";
    let took = Duration::from_secs(5);
    ran(
        &paths,
        "daily",
        at,
        took,
        RunOutcome::Failed("unknown variable {{nope}}\nmore".into()),
    );
    ran(
        &paths,
        "slow",
        at,
        Duration::from_secs(600),
        RunOutcome::TimedOut,
    );
    ok(&paths, "fine", at);
    ran(
        &paths,
        "mended",
        "2026-11-12T08:30[America/Chicago]",
        took,
        RunOutcome::Failed("broke".into()),
    );
    ok(&paths, "mended", at);
    ran(
        &paths,
        "gone",
        at,
        took,
        RunOutcome::Running { pid: dead_pid() },
    );
    let now = zoned("2026-11-13T09:00[America/Chicago]");

    let overview = HookOverview::load(&paths, &now);
    let row = |name: &str| {
        overview
            .rows
            .iter()
            .find(|r| r.id().as_str() == name)
            .unwrap()
    };

    assert!(row("daily").last_failed());
    assert_eq!(
        row("daily").last_text(&now),
        "failed today 08:30, unknown variable {{nope}}",
        "the first line of the reason"
    );
    assert!(row("slow").last_failed());
    assert_eq!(
        row("slow").last_text(&now),
        "timed out after 10 min, today 08:30"
    );
    assert!(!row("fine").last_failed());
    assert!(
        !row("mended").last_failed(),
        "a newer good run clears the flag"
    );
    assert!(
        row("gone").last_failed(),
        "a run whose process died did not finish"
    );
    assert_eq!(
        row("gone").last_text(&now),
        "stopped before it finished, today 08:30"
    );
}

#[test]
fn a_failure_with_no_reason_ends_without_a_separator() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let at = "2026-11-13T08:30[America/Chicago]";
    for (name, why) in [("blank", ""), ("spaces", "  \n  "), ("given", "it broke")] {
        manual(&paths, name, name);
        ran(
            &paths,
            name,
            at,
            Duration::from_secs(5),
            RunOutcome::Failed(why.into()),
        );
    }
    let now = zoned("2026-11-13T09:00[America/Chicago]");

    let overview = HookOverview::load(&paths, &now);
    let text = |name: &str| {
        let row = overview.rows.iter().find(|r| r.id().as_str() == name);
        row.unwrap().last_text(&now)
    };

    assert_eq!(text("blank"), "failed today 08:30");
    assert_eq!(text("spaces"), "failed today 08:30");
    assert_eq!(text("given"), "failed today 08:30, it broke");
}

#[test]
fn a_live_run_and_a_skip_are_not_failures() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    manual(&paths, "live", "Live");
    manual(&paths, "late", "Late");
    let at = "2026-11-13T08:30[America/Chicago]";
    ran(
        &paths,
        "live",
        at,
        Duration::ZERO,
        RunOutcome::Running {
            pid: std::process::id(),
        },
    );
    ran(
        &paths,
        "late",
        at,
        Duration::ZERO,
        RunOutcome::SkippedStale("14 h late".into()),
    );
    let now = zoned("2026-11-13T09:00[America/Chicago]");

    let overview = HookOverview::load(&paths, &now);

    assert!(overview.rows.iter().all(|row| !row.last_failed()));
    assert_eq!(
        overview.rows[1].last_text(&now),
        "running since today 08:30"
    );
    assert_eq!(
        overview.rows[0].last_text(&now),
        "skipped today 08:30, 14 h late"
    );
}

#[test]
fn last_result_reads_like_the_design() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    manual(&paths, "daily", "Daily");
    let now = zoned("2026-11-13T09:00[America/Chicago]");
    assert_eq!(
        load(&paths, "2026-11-13T09:00[America/Chicago]").rows[0].last_text(&now),
        "not run yet"
    );

    let text = |started: &str| {
        fs::remove_dir_all(paths.state.join("runs")).ok();
        ok(&paths, "daily", started);
        HookOverview::load(&paths, &now).rows[0].last_text(&now)
    };
    assert_eq!(
        text("2026-11-13T08:30[America/Chicago]"),
        "ran 41 s, today 08:30"
    );
    assert_eq!(
        text("2026-11-12T23:10[America/Chicago]"),
        "ran 41 s, yesterday 23:10"
    );
    assert_eq!(
        text("2026-11-09T08:30[America/Chicago]"),
        "ran 41 s, Mon 08:30"
    );
    assert_eq!(
        text("2026-10-30T08:30[America/Chicago]"),
        "ran 41 s, 30 Oct 08:30"
    );
}

#[test]
fn durations_read_in_the_unit_that_fits() {
    let secs = SignedDuration::from_secs;
    assert_eq!(took(SignedDuration::from_millis(85)), "85 ms");
    assert_eq!(took(SignedDuration::from_millis(999)), "999 ms");
    assert_eq!(took(SignedDuration::from_millis(1400)), "1 s");
    assert_eq!(took(secs(41)), "41 s");
    assert_eq!(took(secs(60)), "1 min");
    assert_eq!(took(secs(125)), "2 min 5 s");
    assert_eq!(took(secs(3600)), "1 h");
    assert_eq!(took(secs(3900)), "1 h 5 min");
    assert_eq!(
        took(secs(-5)),
        "0 ms",
        "a clock that ran backwards shows no negative time"
    );
}

#[test]
fn a_bad_hook_file_is_listed_and_hides_no_good_hook() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    scheduled(&paths, "good", "Good", None, "08:30");
    fs::write(
        paths.hooks().join("bad.yaml"),
        "title: Bad\ntrigger: [oops\n",
    )
    .unwrap();

    let overview = load(&paths, "2026-11-13T07:00[America/Chicago]");

    assert_eq!(ids(&overview), ["good"]);
    assert_eq!(overview.errors.len(), 1);
    assert_eq!(overview.errors[0].path, paths.hooks().join("bad.yaml"));
}

#[test]
fn a_row_knows_its_file() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    manual(&paths, "daily", "Daily");
    let written = paths.hooks().join("daily.yaml");
    let renamed = paths.hooks().join("daily.YAML");
    fs::rename(written, &renamed).unwrap();

    let overview = load(&paths, "2026-11-13T07:00[America/Chicago]");

    assert_eq!(overview.rows[0].path, renamed);
}

#[test]
fn no_hooks_folder_is_no_hooks() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());

    let overview = load(&paths, "2026-11-13T07:00[America/Chicago]");

    assert!(overview.rows.is_empty() && overview.errors.is_empty());
}

#[test]
fn a_file_where_the_hooks_folder_belongs_is_one_error() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    fs::remove_dir_all(paths.hooks()).unwrap();
    fs::write(paths.hooks(), "not a folder").unwrap();

    let overview = load(&paths, "2026-11-13T07:00[America/Chicago]");

    assert!(overview.rows.is_empty());
    assert_eq!(overview.errors.len(), 1);
}

#[test]
fn a_run_folder_that_cannot_be_read_is_a_hook_that_never_ran() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    manual(&paths, "daily", "Daily");
    ok(&paths, "daily", "2026-11-13T08:30[America/Chicago]");
    manual(&paths, "other", "Other");
    let runs = paths.state.join("runs/daily");
    fs::set_permissions(&runs, std::os::unix::fs::PermissionsExt::from_mode(0o000)).unwrap();

    let overview = load(&paths, "2026-11-13T09:00[America/Chicago]");

    fs::set_permissions(&runs, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    assert_eq!(ids(&overview), ["daily", "other"], "every hook still lists");
    assert!(overview.rows[0].last.is_none());
}

#[test]
fn a_file_where_a_run_folder_belongs_is_a_hook_that_never_ran() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    manual(&paths, "daily", "Daily");
    fs::create_dir_all(paths.state.join("runs")).unwrap();
    fs::write(paths.state.join("runs/daily"), "not a folder").unwrap();

    let overview = load(&paths, "2026-11-13T09:00[America/Chicago]");

    assert_eq!(ids(&overview), ["daily"]);
    assert!(overview.rows[0].last.is_none());
}

#[test]
fn a_corrupt_newest_record_shows_the_run_before_it() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    manual(&paths, "daily", "Daily");
    let before = ok(&paths, "daily", "2026-11-12T08:30[America/Chicago]");
    let newest = ok(&paths, "daily", "2026-11-13T08:30[America/Chicago]");
    fs::write(
        paths.state.join(format!("runs/daily/{}.json", newest.run)),
        "{\"run\": ",
    )
    .unwrap();

    let overview = load(&paths, "2026-11-13T09:00[America/Chicago]");

    assert_eq!(overview.rows[0].last.as_ref(), Some(&before));
}

#[test]
fn a_pointer_a_killed_run_left_behind_does_not_hide_the_last_result() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    manual(&paths, "daily", "Daily");
    let before = ok(&paths, "daily", "2026-11-12T08:30[America/Chicago]");
    let dangling = format!("20261113T143000Z {}\n", crate::runlog::RunId::generate());
    fs::write(paths.state.join("runs/daily/.latest"), dangling).unwrap();

    let overview = load(&paths, "2026-11-13T09:00[America/Chicago]");

    assert_eq!(overview.rows[0].last.as_ref(), Some(&before));
}

#[test]
fn a_leftover_temp_file_is_not_a_record() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    manual(&paths, "daily", "Daily");
    let only = ok(&paths, "daily", "2026-11-12T08:30[America/Chicago]");
    fs::write(paths.state.join("runs/daily/.01XYZ.json.tmp"), "{").unwrap();
    fs::remove_file(paths.state.join("runs/daily/.latest")).unwrap();

    let overview = load(&paths, "2026-11-13T09:00[America/Chicago]");

    assert_eq!(overview.rows[0].last.as_ref(), Some(&only));
}

#[test]
fn a_reader_never_sees_the_last_result_go_backwards_while_runs_land() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    manual(&paths, "daily", "Daily");
    let writer = {
        let paths = paths.clone();
        std::thread::spawn(move || {
            for minute in 0..40 {
                let at = format!("2026-11-13T08:{minute:02}[America/Chicago]");
                ok(&paths, "daily", &at);
            }
        })
    };
    let now = zoned("2026-11-13T09:00[America/Chicago]");
    let mut seen: Option<Timestamp> = None;
    while !writer.is_finished() {
        let last = HookOverview::load(&paths, &now).rows[0]
            .last
            .as_ref()
            .map(|r| r.started);
        assert!(
            last >= seen,
            "the last result went from {seen:?} back to {last:?}"
        );
        seen = seen.max(last);
    }
    writer.join().unwrap();
    let last = HookOverview::load(&paths, &now).rows[0]
        .last
        .as_ref()
        .map(|r| r.started);
    assert_eq!(last, Some(instant("2026-11-13T08:39[America/Chicago]")));
}

#[test]
fn sigil_now_reads_an_instant_or_a_local_time() {
    let tz = || TimeZone::get("Asia/Tokyo").unwrap();
    let offset = parse_now("2026-11-13T19:00:00-06:00", tz()).unwrap();
    assert_eq!(
        offset.timestamp(),
        instant("2026-11-13T19:00[America/Chicago]")
    );
    assert_eq!(offset.time_zone().iana_name(), Some("Asia/Tokyo"));

    let local = parse_now("2026-11-13T19:00", tz()).unwrap();
    assert_eq!(local.strftime("%F %H:%M").to_string(), "2026-11-13 19:00");
    assert_eq!(local.time_zone().iana_name(), Some("Asia/Tokyo"));

    let day = parse_now("2026-11-13", tz()).unwrap();
    assert_eq!(day.strftime("%H:%M").to_string(), "00:00");
}

#[test]
fn sigil_now_that_is_not_a_time_is_an_error_not_a_panic() {
    let tz = TimeZone::get("America/Chicago").unwrap();
    assert!(parse_now("friday", tz.clone()).is_err());
    assert!(parse_now("", tz.clone()).is_err());
    let gap = parse_now("2026-03-08T02:30", tz).unwrap();
    assert_eq!(
        gap.strftime("%H:%M").to_string(),
        "03:30",
        "a time a DST gap skips moves forward, as a schedule's does"
    );
}

#[test]
fn future_timestamps_do_not_format_as_today() {
    let now = zoned("2026-11-10T09:00[Europe/Madrid]");
    let tomorrow = instant("2026-11-11T08:30[Europe/Madrid]");
    assert_eq!(when(tomorrow, &now), "11 Nov 08:30");
}
