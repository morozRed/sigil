use std::fs;
use std::path::Path;
use std::time::Instant;

use jiff::{SignedDuration, Timestamp, Zoned};
use sigil_core::{Config, HookId, Paths};
use sigil_hooks::overview::HookOverview;
use sigil_hooks::{FiredBy, RunId, RunLog, RunOutcome, RunRecord};

const HOOKS: usize = 50;
const RECORDS: usize = 200;

fn seed(paths: &Paths) {
    fs::create_dir_all(paths.hooks()).expect("hooks folder");
    let log = RunLog::new(paths);
    let now = Timestamp::now();
    for n in 0..HOOKS {
        let id: HookId = format!("hook-{n:02}").parse().expect("an id");
        let yaml = format!(
            "title: Hook {n}\ntrigger:\n  schedule:\n    weekdays: [mon, tue, wed, thu, fri]\n    at: \"{:02}:30\"\nsteps:\n  - save_note:\n      path: out/{n}.md\n",
            n % 24
        );
        fs::write(paths.hooks().join(format!("{id}.yaml")), yaml).expect("hook");
        let folder = paths.state.join("runs").join(id.as_str());
        fs::create_dir_all(&folder).expect("run folder");
        for back in 1..RECORDS {
            let started = now - SignedDuration::from_hours(back as i64);
            let record = RunRecord {
                run: RunId::generate(),
                hook: id.clone(),
                slot: None,
                fired_by: FiredBy::Manual,
                started,
                finished: Some(started + SignedDuration::from_secs(41)),
                outcome: RunOutcome::Ok,
                agent: None,
                prompt_digest: None,
                output: None,
            };
            fs::write(folder.join(format!("{}.json", record.run)), record.json()).expect("record");
        }
        let mut newest = log.start_manual(&id, now).expect("newest record");
        newest.finished = Some(now + SignedDuration::from_secs(41));
        newest.outcome = RunOutcome::Ok;
        log.finish(&newest).expect("newest record");
    }
}

fn measure(label: &str, paths: &Paths, budget_ms: f64) {
    let zoned = Zoned::now();
    for _ in 0..5 {
        assert_eq!(HookOverview::load(paths, &zoned).rows.len(), HOOKS);
    }
    let mut ms: Vec<f64> = (0..100)
        .map(|_| {
            let start = Instant::now();
            let overview = HookOverview::load(paths, &zoned);
            let took = start.elapsed();
            assert_eq!(overview.rows.len(), HOOKS);
            assert!(overview.rows.iter().all(|row| row.last.is_some()));
            took.as_secs_f64() * 1000.0
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    let at = |q: f64| ms[((ms.len() - 1) as f64 * q).round() as usize];
    println!(
        "{label}: p50 {:.3} ms, p95 {:.3} ms, max {:.3} ms (budget p95 {budget_ms} ms)",
        at(0.5),
        at(0.95),
        at(1.0)
    );
}

fn drop_pointers(runs: &Path) {
    for entry in fs::read_dir(runs).expect("runs").flatten() {
        let _ = fs::remove_file(entry.path().join(".latest"));
    }
}

fn main() {
    let home = tempfile::tempdir().expect("tempdir");
    let paths = Paths::new(home.path().to_owned(), &Config::default());
    paths.ensure().expect("home");
    seed(&paths);
    let total = HOOKS * RECORDS;
    measure(
        &format!("HookOverview::load, {HOOKS} hooks, {total} records, .latest present"),
        &paths,
        20.0,
    );
    drop_pointers(&paths.state.join("runs"));
    measure(
        &format!("HookOverview::load, {HOOKS} hooks, {total} records, no .latest (full scan)"),
        &paths,
        20.0,
    );
}
