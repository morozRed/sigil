//! One LaunchAgent per scheduled hook. launchd is only the alarm clock: each plist runs
//! `sigil hooks tick <id>` at the hook's times and once at load, and `tick` decides whether a slot
//! is owed. No Sigil process stays resident for schedules.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::File;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use plist::{Dictionary, Value};
use sigil_core::writer::{Mode, write_atomic};
use sigil_core::{HookId, Paths};

use crate::catchup::{arm, disarm};
use crate::hook::{Hooks, Trigger};
use crate::schedule::{Schedule, WeekdaySet};

/// launchd, behind a trait so tests never touch the real one.
pub trait Launchctl {
    fn loaded(&self, label: &str) -> bool;
    fn bootstrap(&self, plist: &Path) -> Result<(), String>;
    fn bootout(&self, label: &str) -> Result<(), String>;
}

/// Where the jobs live and what they run.
pub struct Agents<'a> {
    pub dir: &'a Path,
    pub bundle_id: &'a str,
    pub executable: &'a Path,
    pub sigil_home: Option<&'a OsStr>,
}

/// `<bundle id>.hook.<id>`. `sigil uninstall` removes every label of this shape.
pub fn label(bundle_id: &str, hook: &HookId) -> String {
    format!("{bundle_id}.hook.{hook}")
}

fn hook_of(bundle_id: &str, label: &str) -> Option<HookId> {
    label
        .strip_prefix(bundle_id)?
        .strip_prefix(".hook.")?
        .parse()
        .ok()
}

/// A relative `sigil_home` is made absolute, because launchd resolves it against its own working
/// folder. launchd starts the job with an empty environment, so the home travels in the plist.
pub fn plist(
    label: &str,
    executable: &Path,
    hook: &HookId,
    schedule: &Schedule,
    sigil_home: Option<&OsStr>,
) -> Vec<u8> {
    let mut job = Dictionary::new();
    job.insert("Label".into(), label.into());
    let arguments = [
        executable.display().to_string(),
        "hooks".to_owned(),
        "tick".to_owned(),
        hook.to_string(),
    ];
    job.insert(
        "ProgramArguments".into(),
        Value::Array(arguments.into_iter().map(Value::from).collect()),
    );
    job.insert("StartCalendarInterval".into(), calendar(schedule));
    job.insert("RunAtLoad".into(), true.into());
    job.insert("LimitLoadToSessionType".into(), "Aqua".into());
    if let Some(home) = sigil_home {
        let home = std::path::absolute(home).unwrap_or_else(|_| home.into());
        let mut env = Dictionary::new();
        env.insert(
            "SIGIL_HOME".into(),
            home.to_string_lossy().into_owned().into(),
        );
        job.insert("EnvironmentVariables".into(), Value::Dictionary(env));
    }
    let mut out = Vec::new();
    Value::Dictionary(job)
        .to_writer_xml(&mut out)
        .expect("a plist writes to memory");
    out
}

/// Every day is one entry with no `Weekday`. Chosen days are one entry each, Monday as 1 and
/// Sunday as 7. launchd reads these in local time, so a DST change moves the job with the clock.
fn calendar(schedule: &Schedule) -> Value {
    let entry = |weekday: Option<i8>| {
        let mut entry = Dictionary::new();
        if let Some(day) = weekday {
            entry.insert("Weekday".into(), i64::from(day).into());
        }
        entry.insert("Hour".into(), i64::from(schedule.at.hour()).into());
        entry.insert("Minute".into(), i64::from(schedule.at.minute()).into());
        Value::Dictionary(entry)
    };
    if schedule.weekdays == WeekdaySet::all() {
        return entry(None);
    }
    let days = (1..=7).filter(|day| {
        let weekday = jiff::civil::Weekday::from_monday_one_offset(*day).expect("1 to 7");
        schedule.weekdays.contains(weekday)
    });
    Value::Array(days.map(|day| entry(Some(day))).collect())
}

/// What a sync did. A hook whose job could not be written or loaded is in `failed` and does not
/// stop the others.
#[derive(Debug, Default, PartialEq)]
pub struct SyncReport {
    pub written: Vec<String>,
    pub removed: Vec<String>,
    pub unchanged: Vec<String>,
    pub failed: Vec<(String, String)>,
}

impl SyncReport {
    pub fn is_clean(&self) -> bool {
        self.failed.is_empty()
    }
}

/// Makes the jobs match `hooks/*.yaml`. Running it again changes nothing. A job whose plist
/// changed, such as one whose bundle moved, is booted out and bootstrapped again, so launchd
/// never holds a job that points at the old path.
///
/// A hook file that does not parse keeps its job, because the file may be half edited, and an
/// unreadable hooks folder changes nothing, because it would read as every hook deleted.
///
/// Syncs are serialised by a lock in the state folder, so the app's sync and `sigil hooks sync`
/// never interleave a plist write with a bootout. Temp files that a killed write left beside the
/// plists are swept.
pub fn sync(
    paths: &Paths,
    hooks: &Hooks,
    agents: &Agents,
    launchd: Option<&dyn Launchctl>,
    now: Timestamp,
) -> SyncReport {
    let mut report = SyncReport::default();
    let _lock = match take_lock(&lock_file(paths)) {
        Ok(lock) => lock,
        Err(why) => {
            report
                .failed
                .push((lock_file(paths).display().to_string(), why));
            return report;
        }
    };
    let wanted: BTreeMap<String, (HookId, Vec<u8>)> = hooks
        .hooks
        .iter()
        .filter(|hook| hook.enabled)
        .filter_map(|hook| match &hook.trigger {
            Trigger::Schedule(schedule) => {
                let label = label(agents.bundle_id, &hook.id);
                let bytes = plist(
                    &label,
                    agents.executable,
                    &hook.id,
                    schedule,
                    agents.sigil_home,
                );
                Some((label, (hook.id.clone(), bytes)))
            }
            Trigger::Manual => None,
        })
        .collect();
    let kept: BTreeSet<String> = hooks
        .errors
        .iter()
        .filter_map(|error| error.path.file_stem()?.to_str()?.parse().ok())
        .map(|id| label(agents.bundle_id, &id))
        .collect();
    if hooks.errors.iter().any(|error| error.path == paths.hooks()) {
        report.failed.push((
            paths.hooks().display().to_string(),
            "the hooks folder cannot be read, so no job was changed".to_owned(),
        ));
        return report;
    }

    for stray in leftovers(agents) {
        let _ = std::fs::remove_file(stray);
    }
    for (label, plist) in existing(agents) {
        if wanted.contains_key(&label) || kept.contains(&label) {
            continue;
        }
        match remove(launchd, &label, &plist) {
            Ok(()) => {
                if let Some(id) = hook_of(agents.bundle_id, &label) {
                    disarm(paths, &id);
                }
                report.removed.push(label);
            }
            Err(why) => report.failed.push((label, why)),
        }
    }
    for (label, (id, bytes)) in &wanted {
        match install(paths, agents, launchd, label, id, bytes, now) {
            Ok(true) => report.written.push(label.clone()),
            Ok(false) => report.unchanged.push(label.clone()),
            Err(why) => report.failed.push((label.clone(), why)),
        }
    }
    report
}

/// Where a sync's lock lives under the state folder.
pub fn lock_file(paths: &Paths) -> PathBuf {
    paths.state.join("launchd.lock")
}

/// Held until the returned file drops. The lock is the kernel's, so a killed sync frees it.
fn take_lock(path: &Path) -> Result<File, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    }
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    file.lock()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(file)
}

/// Temp files that a killed `write_atomic` left beside this bundle's hook plists.
fn leftovers(agents: &Agents) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(agents.dir) else {
        return Vec::new();
    };
    let prefix = format!(".{}.hook.", agents.bundle_id);
    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with(&prefix) && name.ends_with(".tmp")
        })
        .map(|entry| entry.path())
        .collect()
}

/// The plists in the agents folder that belong to this bundle's hooks.
fn existing(agents: &Agents) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(agents.dir) else {
        return Vec::new();
    };
    let mut found: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let label = name.strip_suffix(".plist")?;
            hook_of(agents.bundle_id, label)?;
            Some((label.to_owned(), entry.path()))
        })
        .collect();
    found.sort();
    found
}

fn remove(launchd: Option<&dyn Launchctl>, label: &str, plist: &Path) -> Result<(), String> {
    if let Some(launchd) = launchd.filter(|launchd| launchd.loaded(label)) {
        launchd.bootout(label)?;
    }
    match std::fs::remove_file(plist) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(format!("{}: {error}", plist.display()))
        }
        _ => Ok(()),
    }
}

/// True when the plist was written or replaced.
fn install(
    paths: &Paths,
    agents: &Agents,
    launchd: Option<&dyn Launchctl>,
    label: &str,
    id: &HookId,
    bytes: &[u8],
    now: Timestamp,
) -> Result<bool, String> {
    let path = agents.dir.join(format!("{label}.plist"));
    let changed = std::fs::read(&path).ok().as_deref() != Some(bytes);
    if changed {
        std::fs::create_dir_all(agents.dir)
            .map_err(|error| format!("{}: {error}", agents.dir.display()))?;
        write_atomic(&path, bytes, Mode::Replace).map_err(|error| error.to_string())?;
    }
    arm(paths, id, now).map_err(|error| error.to_string())?;
    if let Some(launchd) = launchd {
        let mut loaded = launchd.loaded(label);
        if loaded && changed {
            launchd.bootout(label)?;
            loaded = false;
        }
        if !loaded {
            launchd.bootstrap(&path)?;
        }
    }
    Ok(changed)
}

#[cfg(test)]
#[path = "launchd_tests.rs"]
mod tests;
