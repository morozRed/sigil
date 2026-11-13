//! One LaunchAgent per scheduled hook. launchd is only the alarm clock: each plist runs
//! `sigil hooks tick <id>` at the hook's times and once at load, and `tick` decides whether a slot
//! is owed. No Sigil process stays resident for schedules.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::{File, OpenOptions, Permissions, TryLockError};
use std::io::{self, ErrorKind, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use plist::{Dictionary, Value};
use sigil_core::writer::create_dir_durable;
use sigil_core::{HookId, Paths};

use crate::catchup::{arm, disarm};
use crate::hook::{Hooks, Trigger};
use crate::regular_file;
use crate::runlog::alive;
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

/// The longest file name macOS accepts, in bytes.
const NAME_MAX: usize = 255;

/// How long a sync waits for another sync's lock before it gives up.
pub const LOCK_WAIT: Duration = Duration::from_secs(5);

/// `<bundle id>.hook.<id>` for the default home, and `<bundle id>.hook.<8 hex>.<id>` when
/// `SIGIL_HOME` is set, the hex being a hash of the absolute home. Two homes that share a bundle
/// and an agents folder therefore never share a label. `sigil uninstall` removes every label that
/// starts `<bundle id>.hook.`.
pub fn label(bundle_id: &str, home: Option<&OsStr>, hook: &HookId) -> String {
    match home {
        None => format!("{bundle_id}.hook.{hook}"),
        Some(home) => format!("{bundle_id}.hook.{}.{hook}", path_hash(home)),
    }
}

/// FNV-1a over the absolute home, which stays the same from one build to the next.
fn path_hash(path: &OsStr) -> String {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let hash = path
        .as_os_str()
        .as_bytes()
        .iter()
        .fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
        });
    format!("{hash:08x}")
}

/// The home a plist carries: `Some(None)` for none, and `None` for a file that is not a plist.
fn home_of(bytes: &[u8]) -> Option<Option<String>> {
    let job = Value::from_reader(io::Cursor::new(bytes))
        .ok()?
        .into_dictionary()?;
    let env = job
        .get("EnvironmentVariables")
        .and_then(Value::as_dictionary);
    Some(
        env.and_then(|env| env.get("SIGIL_HOME"))
            .and_then(Value::as_string)
            .map(str::to_owned),
    )
}

/// The hook a label names in this home, by its shape.
fn hook_of(agents: &Agents, label: &str) -> Option<HookId> {
    let rest = label
        .strip_prefix(agents.bundle_id)?
        .strip_prefix(".hook.")?;
    let rest = match agents.sigil_home {
        None => rest,
        Some(home) => rest.strip_prefix(&format!("{}.", path_hash(home)))?,
    };
    rest.parse().ok()
}

/// Whether the plist at `path` belongs to this home. A default home's label can read as another
/// home's (an id may start with eight hex digits and a dot), so the home the plist carries decides
/// when the file can be read, and the label's shape when it cannot.
fn is_ours(agents: &Agents, label: &str, path: &Path) -> bool {
    if hook_of(agents, label).is_none() {
        return false;
    }
    let wanted = agents.sigil_home.map(|home| {
        std::path::absolute(home)
            .unwrap_or_else(|_| home.into())
            .to_string_lossy()
            .into_owned()
    });
    match regular_file::read(path).ok().as_deref().and_then(home_of) {
        Some(carried) => carried == wanted,
        None => true,
    }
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
    sync_within(paths, hooks, agents, launchd, now, LOCK_WAIT)
}

fn sync_within(
    paths: &Paths,
    hooks: &Hooks,
    agents: &Agents,
    launchd: Option<&dyn Launchctl>,
    now: Timestamp,
    wait: Duration,
) -> SyncReport {
    let mut report = SyncReport::default();
    let _lock = match take_lock(&lock_file(paths), wait) {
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
                let label = label(agents.bundle_id, agents.sigil_home, &hook.id);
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
        .filter(|error| !error.is_duplicate())
        .filter_map(|error| error.path.file_stem()?.to_str()?.parse().ok())
        .map(|id| label(agents.bundle_id, agents.sigil_home, &id))
        .collect();
    if hooks.errors.iter().any(|error| error.path == paths.hooks()) {
        report.failed.push((
            paths.hooks().display().to_string(),
            "the hooks folder cannot be read, so no job was changed".to_owned(),
        ));
        return report;
    }

    let pending_dir = pending_dir(paths, agents);
    for stray in leftovers(paths, agents, &pending_dir) {
        let _ = std::fs::remove_file(stray);
    }
    let pending = if launchd.is_some() {
        match pending_jobs(&pending_dir, agents) {
            Ok(pending) => pending,
            Err(why) => {
                report.failed.push((pending_dir.display().to_string(), why));
                return report;
            }
        }
    } else {
        BTreeSet::new()
    };
    let mut installed: BTreeMap<_, _> = existing(agents)
        .into_iter()
        .map(|(label, path)| (label, Some(path)))
        .collect();
    for label in &pending {
        installed.entry(label.clone()).or_insert(None);
    }
    for (label, plist) in installed {
        if wanted.contains_key(&label) || kept.contains(&label) {
            continue;
        }
        let result = if launchd.is_none() {
            mark_pending(&pending_dir, &label)
        } else {
            Ok(())
        }
        .and_then(|()| remove(launchd, &label, plist.as_deref()))
        .and_then(|()| clear_pending(&pending_dir, &label, pending.contains(&label)));
        match result {
            Ok(()) => {
                if let Some(id) = hook_of(agents, &label) {
                    disarm(paths, &id);
                }
                report.removed.push(label);
            }
            Err(why) => report.failed.push((label, why)),
        }
    }
    for (label, job) in &wanted {
        let needs_reload = pending.contains(label);
        let change = match launchd {
            Some(control) => JobChange::Live {
                control,
                needs_reload,
            },
            None => JobChange::PlistOnly,
        };
        let result = install(paths, agents, label, job, now, change)
            .and_then(|result| clear_pending(&pending_dir, label, needs_reload).map(|()| result));
        match result {
            Ok((changed, unarmed)) => {
                match changed {
                    true => report.written.push(label.clone()),
                    false => report.unchanged.push(label.clone()),
                }
                if let Some(why) = unarmed {
                    report.failed.push((label.clone(), why));
                }
            }
            Err(why) => report.failed.push((label.clone(), why)),
        }
    }
    report
}

/// Where a sync's lock lives under the state folder.
pub fn lock_file(paths: &Paths) -> PathBuf {
    paths.state.join("launchd.lock")
}

/// Held until the returned file drops. The lock is the kernel's, so a killed sync frees it. A
/// sync that waits longer than `wait` gives up, so a wedged holder never wedges the app.
fn take_lock(path: &Path, wait: Duration) -> Result<File, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    }
    let (file, _) = regular_file::open(
        path,
        File::options().create(true).truncate(false).write(true),
    )
    .map_err(|error| error.to_string())?;
    let deadline = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(TryLockError::WouldBlock) => {
                return Err(format!(
                    "another sync held the lock for {} s, so this one gave up",
                    wait.as_secs_f32()
                ));
            }
            Err(TryLockError::Error(error)) => return Err(error.to_string()),
        }
    }
}

/// How a small file is placed.
#[derive(Clone, Copy)]
pub(crate) enum Place {
    Replace,
    /// Fails with `AlreadyExists` when the file is there, and never shows a partial file.
    CreateNew,
}

/// Writes `bytes` to `path` through a temp file beside it, readable by everyone (mode 0644)
/// whatever the umask. The temp is `<temp>.<pid>-<n>.tmp`, so its name is as long as the caller's
/// prefix and no longer, however long the file's own name is. A temp that a killed writer left is
/// swept by [`leftovers`] once its pid is dead.
pub(crate) fn write_small(temp: &Path, path: &Path, bytes: &[u8], place: Place) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut name = temp
        .file_name()
        .expect("a temp prefix names a file")
        .to_owned();
    name.push(format!(".{}-{n}.tmp", std::process::id()));
    let temp = temp.with_file_name(name);
    let placed = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&temp)?;
        file.set_permissions(Permissions::from_mode(0o644))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        match place {
            Place::Replace => std::fs::rename(&temp, path),
            Place::CreateNew => std::fs::hard_link(&temp, path),
        }
    })();
    let _ = std::fs::remove_file(&temp);
    placed?;
    if let Some(dir) = path.parent() {
        let _ = File::open(dir).and_then(|dir| dir.sync_all());
    }
    Ok(())
}

/// Temp files that a killed [`write_small`], or the `write_atomic` an earlier build used, left
/// beside this bundle's hook plists or in the state folder's `launchd` folder. A temp whose
/// pid is alive belongs to a sync that is writing it now, so it stays.
fn leftovers(paths: &Paths, agents: &Agents, pending_dir: &Path) -> Vec<PathBuf> {
    let prefix = format!(".{}.hook.", agents.bundle_id);
    let mut found = strays(agents.dir, |name| name.starts_with(&prefix));
    found.extend(strays(&paths.state.join("launchd"), |name| {
        name.contains(".armed.")
    }));
    found.extend(strays(pending_dir, |name| name.starts_with(".pending.")));
    found
}

fn strays(dir: &Path, wanted: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with('.') && wanted(&name) && writer_is_dead(&name)
        })
        .map(|entry| entry.path())
        .collect()
}

/// A temp ends `.<pid>-<n>.tmp`. A name that does not read that way is a leftover too.
fn writer_is_dead(name: &str) -> bool {
    let tag = name
        .strip_suffix(".tmp")
        .and_then(|name| name.rsplit_once('.'));
    let pid = tag
        .and_then(|(_, tag)| tag.split_once('-'))
        .and_then(|(pid, _)| pid.parse::<u32>().ok());
    name.ends_with(".tmp") && pid.is_none_or(|pid| !alive(pid))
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
            let path = entry.path();
            is_ours(agents, label, &path).then(|| (label.to_owned(), path))
        })
        .collect();
    found.sort();
    found
}

fn pending_dir(paths: &Paths, agents: &Agents) -> PathBuf {
    let dir = agents
        .dir
        .canonicalize()
        .unwrap_or_else(|_| agents.dir.to_path_buf());
    paths
        .state
        .join("launchd-pending")
        .join(path_hash(dir.as_os_str()))
}

fn pending_jobs(dir: &Path, agents: &Agents) -> Result<BTreeSet<String>, String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(error) => return Err(error.to_string()),
    };
    let mut jobs = BTreeSet::new();
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        if let Ok(label) = entry.file_name().into_string()
            && hook_of(agents, &label).is_some()
            && entry
                .file_type()
                .map_err(|error| error.to_string())?
                .is_file()
        {
            jobs.insert(label);
        }
    }
    Ok(jobs)
}

/// Record a no-load change before touching its plist. The label stays discoverable if the
/// plist is deleted, and the next live sync can reconcile jobs already loaded by launchd.
fn mark_pending(dir: &Path, label: &str) -> Result<(), String> {
    create_dir_durable(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let path = dir.join(label);
    write_small(&dir.join(".pending"), &path, b"", Place::CreateNew)
        .or_else(|error| {
            if error.kind() == ErrorKind::AlreadyExists {
                Ok(())
            } else {
                Err(error)
            }
        })
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn clear_pending(dir: &Path, label: &str, pending: bool) -> Result<(), String> {
    if !pending {
        return Ok(());
    }
    let path = dir.join(label);
    std::fs::remove_file(&path).map_err(|error| format!("{}: {error}", path.display()))
}

fn remove(
    launchd: Option<&dyn Launchctl>,
    label: &str,
    plist: Option<&Path>,
) -> Result<(), String> {
    if let Some(launchd) = launchd.filter(|launchd| launchd.loaded(label)) {
        launchd.bootout(label)?;
    }
    let Some(plist) = plist else {
        return Ok(());
    };
    match std::fs::remove_file(plist) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(format!("{}: {error}", plist.display()))
        }
        _ => Ok(()),
    }
}

/// Whether the plist was written or replaced, and why the hook could not be armed, when it could
/// not. A hook that is not armed still gets its job, and is loaded: with no arming time every due
/// slot is owed.
fn install(
    paths: &Paths,
    agents: &Agents,
    label: &str,
    job: &(HookId, Vec<u8>),
    now: Timestamp,
    change: JobChange<'_>,
) -> Result<(bool, Option<String>), String> {
    let (id, bytes) = job;
    let file = format!("{label}.plist");
    if file.len() > NAME_MAX {
        return Err(format!(
            "its job file name would be {} bytes, too long for a file name ({NAME_MAX}); shorten the hook id",
            file.len()
        ));
    }
    let path = agents.dir.join(file);
    let changed = regular_file::read(&path).ok().as_deref() != Some(bytes);
    let bootstrap = match change {
        JobChange::Live {
            control,
            needs_reload,
        } => {
            let loaded = control.loaded(label);
            let reload = loaded && (changed || needs_reload);
            if reload {
                control.bootout(label)?;
            }
            (!loaded || reload).then_some(control)
        }
        JobChange::PlistOnly => None,
    };
    if changed {
        std::fs::create_dir_all(agents.dir)
            .map_err(|error| format!("{}: {error}", agents.dir.display()))?;
        if matches!(change, JobChange::PlistOnly) {
            mark_pending(&pending_dir(paths, agents), label)?;
        }
        let temp = agents.dir.join(format!(".{}.hook", agents.bundle_id));
        write_small(&temp, &path, bytes, Place::Replace)
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    let unarmed = arm(paths, id, now).err().map(|error| {
        format!("its arming time was not recorded, so every due slot stays owed: {error}")
    });
    if let Some(control) = bootstrap {
        control.bootstrap(&path)?;
    }
    Ok((changed, unarmed))
}

#[derive(Clone, Copy)]
enum JobChange<'a> {
    Live {
        control: &'a dyn Launchctl,
        needs_reload: bool,
    },
    PlistOnly,
}

#[cfg(test)]
#[path = "launchd_tests.rs"]
mod tests;
