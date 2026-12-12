//! The draft-commit checker. It plays a panel against the public store and writer API, kills,
//! fails or holds the writer at every disk call in turn, restarts, and checks the invariants:
//!
//! - I1. Text the user typed is never lost.
//! - I2. Text from a commit that returned success never comes back as a draft.
//! - I3. One logical submission makes at most one note file.
//! - I4. A success is reported only after the note and every folder it made are durable.
//! - I5. The note's `created` and file-name stamp are commit time.
//!
//! Run it with `cargo test -p sigil-core crash_tests -- --nocapture`.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use jiff::{SignedDuration, Timestamp};
use ulid::Ulid;

use crate::fault::{Disk, Entry, Fault};
use crate::{Commit, Config, Draft, NoteId, Parsed, Paths, Store, StoreHandle, Written};

#[derive(Clone, Copy, Debug)]
enum Step {
    /// The field now reads this text and the panel autosaves it.
    Type(&'static str),
    /// The field now reads this text, before the autosave fires.
    Key(&'static str),
    /// Commit the field's draft and clear the field. An empty field commits nothing.
    Enter,
    /// The last Enter is delivered a second time.
    Again,
    /// The last autosave fires again late, with the draft as it was when it was scheduled.
    Stale,
    /// The run's autosave number `n` fires again late.
    Late(usize),
}

use Step::*;

struct Scenario {
    steps: &'static [Step],
    /// Issued all at once while the writer is held inside `steps[at]`.
    race: Option<(usize, &'static [Step])>,
}

#[test]
fn type_enter_and_retry() {
    check(Scenario {
        steps: &[Type("a1"), Type("a1 a2"), Enter, Enter],
        race: None,
    });
}

#[test]
fn append_to_a_failed_commit_then_enter() {
    check(Scenario {
        steps: &[Type("b1"), Enter, Type("b1 b2"), Enter],
        race: None,
    });
}

#[test]
fn the_same_enter_twice() {
    check(Scenario {
        steps: &[Type("c1"), Enter, Again],
        race: None,
    });
}

#[test]
fn the_same_enter_twice_in_one_batch() {
    check(Scenario {
        steps: &[Type("d1")],
        race: Some((0, &[Enter, Again])),
    });
}

#[test]
fn a_late_autosave_while_the_commit_runs() {
    check(Scenario {
        steps: &[Type("e1"), Enter],
        race: Some((1, &[Stale])),
    });
}

#[test]
fn a_late_autosave_beside_the_next_commit() {
    check(Scenario {
        steps: &[Type("f1"), Enter],
        race: Some((1, &[Stale, Key("f2"), Enter])),
    });
}

#[test]
fn an_autosave_beside_its_own_commit() {
    check(Scenario {
        steps: &[Type("g1")],
        race: Some((0, &[Type("g1 g2"), Enter])),
    });
}

#[test]
fn a_late_autosave_older_than_the_commit() {
    check(Scenario {
        steps: &[Type("h1"), Key("h1 h2"), Enter],
        race: Some((2, &[Stale])),
    });
}

#[derive(Clone, Debug)]
struct Plan {
    hold: Option<usize>,
    faults: Vec<(usize, Fault)>,
}

impl Plan {
    fn all(&self) -> Vec<(usize, Fault)> {
        let hold = self.hold.map(|h| (h, Fault::Hold));
        hold.into_iter()
            .chain(self.faults.iter().copied())
            .collect()
    }
}

struct Panel {
    live: Draft,
    live_no: usize,
    drafts: usize,
    submitted: Option<Draft>,
    autosaves: Vec<Draft>,
    /// Each text's draft and its place in typing order.
    owner: HashMap<String, (usize, usize)>,
    entered: HashMap<String, Timestamp>,
}

impl Panel {
    fn new() -> Panel {
        Panel {
            live: started_two_days_ago(),
            live_no: 0,
            drafts: 1,
            submitted: None,
            autosaves: Vec::new(),
            owner: HashMap::new(),
            entered: HashMap::new(),
        }
    }

    fn act(&mut self, step: Step, handle: &StoreHandle) {
        match step {
            Type(text) | Key(text) => {
                self.live.text = text.into();
                self.live.revision += 1;
                let typed = self.owner.len();
                self.owner.insert(text.into(), (self.live_no, typed));
                if let Type(_) = step {
                    handle.save_draft(self.live.clone());
                    self.autosaves.push(self.live.clone());
                }
            }
            Enter if self.live.text.is_empty() => {}
            Enter => {
                self.entered
                    .entry(self.live.text.clone())
                    .or_insert_with(Timestamp::now);
                handle.commit(self.live.clone());
                self.submitted = Some(self.live.clone());
                self.live = started_two_days_ago();
                self.live_no = self.drafts;
                self.drafts += 1;
            }
            Again => {
                if let Some(draft) = &self.submitted {
                    handle.commit(draft.clone());
                }
            }
            Stale => {
                if let Some(draft) = self.autosaves.last() {
                    handle.save_draft(draft.clone());
                }
            }
            Late(n) => handle.save_draft(self.autosaves[n].clone()),
        }
    }

    /// A failed commit goes back in the field, which the panel cleared at Enter.
    fn read(&mut self, reports: &[Report]) {
        for report in reports {
            if let Report::Failed(draft) = report {
                self.live_no = self.owner[&draft.text].0;
                self.live = (**draft).clone();
            }
        }
    }
}

/// A draft that started long before its commit, so a note stamped with its start fails I5.
fn started_two_days_ago() -> Draft {
    let mut draft = Draft::new("");
    let then = Timestamp::now() - SignedDuration::from_hours(48);
    draft.id = NoteId::from_ulid(Ulid::from_parts(
        then.as_millisecond() as u64,
        Ulid::generate().random(),
    ))
    .expect("in range");
    draft
}

#[derive(Clone, Debug)]
enum Report {
    Committed(String),
    Failed(Box<Draft>),
}

struct Run {
    ops: usize,
    log: Vec<Entry>,
    /// The log index where each step's processing ended.
    ends: Vec<usize>,
    violations: Vec<(&'static str, String)>,
}

fn run(scenario: &Scenario, plan: &Plan) -> Run {
    let home = tempfile::tempdir().expect("tempdir");
    let paths = Paths::new(home.path().to_owned(), &Config::default());
    paths.ensure().expect("ensure");
    let disk = Disk::attach(home.path(), plan.all());
    let violations = Arc::new(Mutex::new(Vec::new()));
    let reports = Arc::new(Mutex::new(Vec::new()));
    let committed = Arc::new(Mutex::new(Vec::<String>::new()));
    let save_failed = Arc::new(Mutex::new(false));
    let store = Store::new(paths.clone());
    let spawn = |store: &Store| {
        spawn(
            store,
            &disk,
            &reports,
            &violations,
            &committed,
            &save_failed,
        )
    };

    let handle = spawn(&store);
    let mut panel = Panel::new();
    let mut ends = Vec::new();
    for (i, &step) in scenario.steps.iter().enumerate() {
        if disk.dead() {
            break;
        }
        panel.act(step, &handle);
        if let Some((_, race)) = scenario.race.filter(|(at, _)| *at == i) {
            // Without a hold this run only measures where step `i` ends, for `plans`.
            if plan.hold.is_none() {
                handle.flush();
                ends.push(disk.ops());
            } else if !disk.wait_held() {
                break;
            }
            for &step in race {
                panel.act(step, &handle);
            }
            disk.release();
        }
        handle.flush();
        ends.push(disk.ops());
        let batch = std::mem::take(&mut *reports.lock().expect("reports"));
        panel.read(&batch);
    }
    drop(handle);
    let ops = disk.ops();
    // With no crash and no failed save, every autosave the store took must survive, including
    // one it dropped without writing.
    let strict = !disk.dead() && !*save_failed.lock().expect("save_failed");

    disk.restart();
    let restored = match store.load_draft() {
        Ok(draft) => draft,
        Err(error) => {
            violations
                .lock()
                .expect("violations")
                .push(("I1", format!("load_draft failed: {error}")));
            None
        }
    };
    let committed_before = committed.lock().expect("committed").clone();
    if let Some(draft) = &restored {
        if !panel.owner.contains_key(&draft.text) {
            violations.lock().expect("v").push((
                "I1",
                format!("restored a draft no one typed: {:?}", draft.text),
            ));
        } else if committed_before.contains(&draft.text) {
            violations.lock().expect("v").push((
                "I2",
                format!(
                    "{:?} was reported committed and came back as a draft",
                    draft.text
                ),
            ));
        }
        panel
            .entered
            .entry(draft.text.clone())
            .or_insert_with(Timestamp::now);
        let handle = spawn(&store);
        handle.commit(draft.clone());
        handle.flush();
        drop(handle);
        if !reports
            .lock()
            .expect("reports")
            .iter()
            .any(|r| matches!(r, Report::Committed(t) if *t == draft.text))
        {
            violations.lock().expect("v").push((
                "I1",
                format!("the restored draft {:?} did not commit", draft.text),
            ));
        }
    }
    let log = disk.log();
    disk.detach();

    let mut violations = Arc::try_unwrap(violations)
        .expect("writers are gone")
        .into_inner()
        .expect("violations");
    check_notes(&store, &panel, &log, strict, &mut violations);
    Run {
        ops,
        log,
        ends,
        violations,
    }
}

fn spawn(
    store: &Store,
    disk: &Arc<Disk>,
    reports: &Arc<Mutex<Vec<Report>>>,
    violations: &Arc<Mutex<Vec<(&'static str, String)>>>,
    committed: &Arc<Mutex<Vec<String>>>,
    save_failed: &Arc<Mutex<bool>>,
) -> StoreHandle {
    let (disk, reports, violations, committed, save_failed) = (
        Arc::clone(disk),
        Arc::clone(reports),
        Arc::clone(violations),
        Arc::clone(committed),
        Arc::clone(save_failed),
    );
    let store_for_reads = store.clone();
    StoreHandle::spawn(store.clone(), move |written| {
        if disk.dead() {
            return;
        }
        let report = match written {
            Written::Committed { path, .. } => {
                if let Some(problem) = durable(&disk.log(), &path) {
                    violations.lock().expect("v").push(("I4", problem));
                }
                let body = store_for_reads
                    .read(&path)
                    .map(|(_, p)| p.body().to_owned())
                    .unwrap_or_default();
                committed.lock().expect("committed").push(body.clone());
                Report::Committed(body)
            }
            Written::CommitFailed { commit, .. } => match *commit {
                Commit::Draft(draft) => Report::Failed(Box::new(draft)),
                Commit::Note(_) => return,
            },
            Written::DraftFailed { .. } | Written::ClearFailed(_) => {
                *save_failed.lock().expect("save_failed") = true;
                return;
            }
            _ => return,
        };
        reports.lock().expect("reports").push(report);
    })
    .expect("spawn")
}

/// I4: the last rename that put the note at `path` is followed by a folder fsync that worked,
/// and every folder on its path that was made is followed by an fsync of its parent that worked.
fn durable(log: &[Entry], path: &Path) -> Option<String> {
    let synced_after = |at: usize, dir: &Path| {
        log[at..]
            .iter()
            .any(|e| e.ok && e.op == "fsync" && e.path == dir)
    };
    for (at, made) in log.iter().enumerate() {
        if made.ok && made.op == "mkdir" && path.starts_with(&made.path) {
            let parent = made.path.parent().expect("a made folder has a parent");
            if !synced_after(at, parent) {
                return Some(format!(
                    "Committed {} under {}, made at log #{at} with no fsync of its parent after",
                    path.file_name().expect("name").to_string_lossy(),
                    made.path.file_name().expect("name").to_string_lossy()
                ));
            }
        }
    }
    let Some(placed) = log
        .iter()
        .rposition(|e| e.ok && e.op.starts_with("rename") && e.path == path)
    else {
        return Some(format!(
            "Committed {} names a file never renamed into place",
            path.display()
        ));
    };
    if synced_after(placed, path.parent().expect("a folder")) {
        return None;
    }
    Some(format!(
        "Committed {} with no folder fsync after its rename (log #{placed})",
        path.file_name().expect("name").to_string_lossy()
    ))
}

fn body(text: &str) -> &str {
    let rest = text.strip_prefix("---\n").unwrap_or(text);
    match rest.find("\n---\n") {
        Some(at) => &rest[at + 5..],
        None => rest,
    }
}

fn check_notes(
    store: &Store,
    panel: &Panel,
    log: &[Entry],
    strict: bool,
    violations: &mut Vec<(&'static str, String)>,
) {
    let mut notes: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for path in markdown_files(&store.paths().notes) {
        let Ok((_, Parsed::Note(note))) = store.read(&path) else {
            violations.push(("I1", format!("{} does not parse", path.display())));
            continue;
        };
        let name = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        let stamp = note.created.strftime("%Y%m%dT%H%M%SZ").to_string();
        if !name.starts_with(&stamp) || note.created != note.id.created() {
            violations.push((
                "I5",
                format!("{name} is not stamped at its created time {}", note.created),
            ));
        }
        match panel.entered.get(&note.body) {
            Some(&entered) if note.created < floor_second(entered) => violations.push((
                "I5",
                format!(
                    "{:?} was created {} before its Enter at {entered}",
                    note.body, note.created
                ),
            )),
            Some(_) => {}
            None => violations.push((
                "I3",
                format!("{name} holds {:?}, which no Enter sent", note.body),
            )),
        }
        notes.entry(note.body.clone()).or_default().push(path);
    }
    for (text, paths) in &notes {
        if paths.len() > 1 {
            violations.push(("I3", format!("{text:?} is in {} notes", paths.len())));
        }
    }

    // Typing order decides which text is newest, not the order writes reached the disk, so a
    // stale autosave that overwrites newer text on disk still counts as a loss.
    let on_disk = log
        .iter()
        .filter(|e| e.ok)
        .filter_map(|e| e.text.as_deref())
        .map(body);
    let taken = panel
        .autosaves
        .iter()
        .filter(|_| strict)
        .map(|d| d.text.as_str());
    let mut newest: BTreeMap<usize, (usize, &str)> = BTreeMap::new();
    for text in on_disk.chain(taken) {
        if let Some(&(no, typed)) = panel.owner.get(text) {
            let slot = newest.entry(no).or_insert((typed, text));
            if typed >= slot.0 {
                *slot = (typed, text);
            }
        }
    }
    for (no, (_, text)) in newest {
        if !notes.contains_key(text) {
            violations.push((
                "I1",
                format!(
                    "draft {no}'s newest saved text {text:?} is in no note and was not restored"
                ),
            ));
        }
    }
}

/// A note's stamp is whole seconds.
fn floor_second(at: Timestamp) -> Timestamp {
    Timestamp::from_second(at.as_second()).expect("in range")
}

fn markdown_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "md") {
                out.push(path);
            }
        }
    }
    out
}

/// Every plan for one scenario: each hold point inside the raced step, then for each, a crash
/// before and after every call, a failure of every call, and a failure followed by a crash at
/// every later call.
fn plans(scenario: &Scenario) -> Vec<Plan> {
    let sequential = run(
        scenario,
        &Plan {
            hold: None,
            faults: vec![],
        },
    );
    let holds: Vec<Option<usize>> = match scenario.race {
        None => vec![None],
        Some((at, _)) => {
            let start = if at == 0 { 0 } else { sequential.ends[at - 1] };
            (start..sequential.ends[at]).map(Some).collect()
        }
    };
    let mut out = Vec::new();
    for hold in holds {
        let plan = |faults| Plan { hold, faults };
        let first = hold.unwrap_or(0);
        let ops = run(scenario, &plan(vec![])).ops;
        out.push(plan(vec![]));
        for c in first..ops {
            out.push(plan(vec![(c, Fault::CrashBefore)]));
            out.push(plan(vec![(c, Fault::CrashAfter)]));
        }
        for f in first..ops {
            let failed = run(scenario, &plan(vec![(f, Fault::Fail)])).ops;
            out.push(plan(vec![(f, Fault::Fail)]));
            for c in f + 1..failed {
                out.push(plan(vec![(f, Fault::Fail), (c, Fault::CrashBefore)]));
            }
        }
    }
    out
}

fn describe(plan: &Plan, log: &[Entry]) -> String {
    let at = |i: usize| match log.get(i) {
        Some(e) => {
            let tail: Vec<_> = e.path.components().rev().take(2).collect();
            let tail: Vec<_> = tail
                .iter()
                .rev()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect();
            format!("#{i} {} {}", e.op, tail.join("/"))
        }
        None => format!("#{i}"),
    };
    let mut parts: Vec<String> = plan
        .hold
        .map(|h| format!("race at {}", at(h)))
        .into_iter()
        .collect();
    for &(i, fault) in &plan.faults {
        parts.push(format!("{fault:?} {}", at(i)));
    }
    if parts.is_empty() {
        "no faults".into()
    } else {
        parts.join(", ")
    }
}

fn check(scenario: Scenario) {
    let scenario = &scenario;
    let plans = plans(scenario);
    let mut found: BTreeMap<&'static str, (usize, String)> = BTreeMap::new();
    for plan in &plans {
        let outcome = run(scenario, plan);
        for (invariant, what) in outcome.violations {
            let slot = found.entry(invariant).or_insert((0, String::new()));
            if slot.0 == 0 {
                slot.1 = format!("{what} [{}]", describe(plan, &outcome.log));
            }
            slot.0 += 1;
        }
    }
    let name = std::thread::current().name().unwrap_or("?").to_owned();
    let mut out = format!("{name}: {} runs", plans.len());
    if found.is_empty() {
        println!("{out}, all invariants hold");
        return;
    }
    for (invariant, (count, example)) in &found {
        let _ = write!(
            out,
            "\n  {invariant} broken in {count} runs, e.g. {example}"
        );
    }
    println!("{out}");
    panic!("{out}");
}

#[test]
fn a_late_autosave_after_the_next_enter() {
    check(Scenario {
        steps: &[Type("x1"), Enter, Key("x2"), Enter, Stale],
        race: None,
    });
}

#[test]
fn the_next_drafts_autosave_while_a_commit_runs() {
    check(Scenario {
        steps: &[Type("y1"), Enter],
        race: Some((1, &[Type("y2")])),
    });
}

#[test]
fn a_retry_after_the_next_drafts_autosave() {
    check(Scenario {
        steps: &[Type("z1"), Enter, Enter],
        race: Some((1, &[Type("z2")])),
    });
}

#[test]
fn r1_a_late_autosave_after_the_next_draft_commits() {
    check(Scenario {
        steps: &[Type("r1"), Enter, Type("r2"), Enter, Late(0)],
        race: None,
    });
}

#[test]
fn r2_a_retry_beside_the_next_drafts_autosave() {
    check(Scenario {
        steps: &[Type("s1"), Enter],
        race: Some((1, &[Type("s2"), Again])),
    });
}

#[test]
fn r3_an_unsaved_draft_whose_commit_fails_beside_the_next_autosave() {
    check(Scenario {
        steps: &[Key("t1"), Enter],
        race: Some((1, &[Type("t2")])),
    });
}

#[test]
fn r4_a_retry_after_a_new_folder_failed_to_sync() {
    check(Scenario {
        steps: &[Type("u1"), Enter, Enter],
        race: None,
    });
}

#[test]
fn codex1_an_edit_after_a_commit_whose_last_state_sync_failed() {
    check(Scenario {
        steps: &[Type("c1"), Enter, Type("c1 c2")],
        race: None,
    });
}

#[test]
fn codex4_a_stale_autosave_queued_behind_a_newer_one() {
    check(Scenario {
        steps: &[Type("k1")],
        race: Some((0, &[Type("k1 k2"), Late(0)])),
    });
}

#[test]
fn codex3_a_repeat_enter_after_the_next_drafts_autosave() {
    check(Scenario {
        steps: &[Type("v1"), Enter, Type("v2"), Again],
        race: None,
    });
}

#[test]
fn r1_a_late_autosave_while_the_next_draft_is_typed() {
    check(Scenario {
        steps: &[Type("w1"), Enter, Type("w2"), Late(0)],
        race: None,
    });
}
