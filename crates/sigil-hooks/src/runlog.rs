use std::fmt;
use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use sigil_core::writer::{Mode, create_dir_durable, write_atomic};
use sigil_core::{AgentId, Error, HookId, NoteId, Paths, Result};
use ulid::Ulid;

use crate::hook::duration;
use crate::regular_file;
use crate::schedule::Slot;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct RunId(Ulid);

impl RunId {
    pub fn generate() -> RunId {
        RunId(Ulid::generate())
    }
}

impl fmt::Display for RunId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for RunId {
    type Err = String;

    fn from_str(s: &str) -> Result<RunId, String> {
        Ulid::from_string(s)
            .map(RunId)
            .map_err(|e| format!("{s:?} is not a run id: {e}"))
    }
}

impl TryFrom<String> for RunId {
    type Error = String;

    fn try_from(s: String) -> Result<RunId, String> {
        s.parse()
    }
}

impl From<RunId> for String {
    fn from(id: RunId) -> String {
        id.to_string()
    }
}

/// One scheduled run per slot, whoever fires it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotKey {
    pub hook: HookId,
    pub slot: Slot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FiredBy {
    Launchd,
    CatchUp {
        #[serde(with = "duration")]
        missed_by: Duration,
    },
    Manual,
}

impl fmt::Display for FiredBy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FiredBy::Launchd => f.write_str("launchd"),
            FiredBy::CatchUp { missed_by } => {
                let late = jiff::SignedDuration::try_from(*missed_by).unwrap_or_default();
                write!(f, "catch_up ({late:#} late)")
            }
            FiredBy::Manual => f.write_str("manual"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunOutcome {
    Running { pid: u32 },
    Ok,
    Failed(String),
    TimedOut,
    SkippedDuplicate,
    SkippedStale(String),
}

/// A run's file under `state/runs/<hook>/`. The file is replaced whole, so a reader sees the
/// run as it started or as it ended, never between.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRecord {
    pub run: RunId,
    pub hook: HookId,
    pub slot: Option<Slot>,
    pub fired_by: FiredBy,
    pub started: Timestamp,
    pub finished: Option<Timestamp>,
    pub outcome: RunOutcome,
    pub agent: Option<AgentId>,
    pub prompt_digest: Option<String>,
    pub output: Option<NoteId>,
}

impl RunRecord {
    fn running(hook: HookId, slot: Option<Slot>, fired_by: FiredBy, started: Timestamp) -> Self {
        RunRecord {
            run: RunId::generate(),
            hook,
            slot,
            fired_by,
            started,
            finished: None,
            outcome: RunOutcome::Running {
                pid: std::process::id(),
            },
            agent: None,
            prompt_digest: None,
            output: None,
        }
    }

    /// The record's file name without `.json`. The run that holds a slot is named by the slot,
    /// a duplicate that lost the slot by the slot and its run id, and a manual run by its run id.
    /// So a duplicate never replaces the record of the run that holds its slot.
    pub fn key(&self) -> String {
        match (self.slot, &self.outcome) {
            (None, _) => self.run.to_string(),
            (Some(slot), RunOutcome::SkippedDuplicate) => format!("{}-{}", slot.key(), self.run),
            (Some(slot), _) => slot.key(),
        }
    }

    /// A run whose process died before it wrote its end.
    pub fn is_abandoned(&self) -> bool {
        matches!(self.outcome, RunOutcome::Running { pid } if !alive(pid))
    }

    pub fn json(&self) -> String {
        serde_json::to_string(self).expect("plain data")
    }

    /// One line of `sigil hooks log`: local start time, hook, who fired it, duration, outcome
    /// and output note.
    pub fn row(&self) -> String {
        let started = self.started.to_zoned(TimeZone::system());
        let took = match self.finished {
            Some(finished) => format!("{} ms", self.started.duration_until(finished).as_millis()),
            None => "-".to_owned(),
        };
        let outcome = match &self.outcome {
            RunOutcome::Running { pid } if self.is_abandoned() => {
                format!("abandoned (pid {pid} died)")
            }
            RunOutcome::Running { pid } => format!("running (pid {pid})"),
            RunOutcome::Ok => "ok".to_owned(),
            RunOutcome::Failed(why) => format!("failed: {why}"),
            RunOutcome::TimedOut => "timed out".to_owned(),
            RunOutcome::SkippedDuplicate => "skipped, a duplicate".to_owned(),
            RunOutcome::SkippedStale(why) => format!("skipped: {why}"),
        };
        let output = self
            .output
            .map_or_else(String::new, |id| format!("  note {id}"));
        format!(
            "{}  {}  fired_by: {}  {took}  {outcome}{output}",
            started.strftime("%Y-%m-%d %H:%M:%S"),
            self.hook,
            self.fired_by,
        )
    }
}

pub(crate) fn alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 only checks that the process exists and may be signalled.
    unsafe {
        libc::kill(pid, 0) == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
}

#[derive(Debug, PartialEq)]
pub enum Claim {
    /// The slot is this run's. Its record is on disk as `running`.
    Claimed(RunRecord),
    /// Another claimant holds the slot, and this is its record.
    SkippedDuplicate(RunRecord),
}

/// The run records under `state/runs/`, one file per run and one folder per hook, so a launchd
/// tick, a catch-up and a manual fire never write the same file. Inside each folder, writers take
/// `.lock`, and `.latest` names the newest record, so reading it costs the same at any log size.
/// A hook id never starts with a dot, so neither file can be another hook's folder.
#[derive(Clone, Debug)]
pub struct RunLog {
    runs: PathBuf,
}

/// The records read back, oldest first, and the files that did not parse.
#[derive(Debug, Default)]
pub struct Records {
    pub records: Vec<RunRecord>,
    pub unreadable: Vec<(PathBuf, String)>,
}

impl RunLog {
    pub fn new(paths: &Paths) -> RunLog {
        RunLog {
            runs: paths.state.join("runs"),
        }
    }

    pub fn start_manual(&self, hook: &HookId, started: Timestamp) -> Result<RunRecord> {
        let record = RunRecord::running(hook.clone(), None, FiredBy::Manual, started);
        self.write(&record, &self.lock(hook)?)?;
        Ok(record)
    }

    /// Claims the slot under the hook's lock. A slot whose record exists belongs to that record,
    /// whatever its state. A `running` record whose process died is never taken over, because the
    /// run may have done its work before it died, and running a slot twice is worse than
    /// reporting one that died. [`RunLog::close_running`] ends such a record.
    pub fn claim(&self, key: &SlotKey, fired_by: FiredBy, started: Timestamp) -> Result<Claim> {
        let lock = self.lock(&key.hook)?;
        if let Some(held) = self.for_slot(key)? {
            return Ok(Claim::SkippedDuplicate(held));
        }
        let record = RunRecord::running(key.hook.clone(), Some(key.slot), fired_by, started);
        self.write(&record, &lock)?;
        Ok(Claim::Claimed(record))
    }

    /// Ends a slot's `running` record as failed, under the hook's lock and only if the record on
    /// disk is still that run and still `running`. `None` when another process closed it, or the
    /// run finished, between the caller's read and this lock.
    pub fn close_running(
        &self,
        held: &RunRecord,
        why: String,
        now: Timestamp,
    ) -> Result<Option<RunRecord>> {
        let Some(slot) = held.slot else {
            return Ok(None);
        };
        let key = SlotKey {
            hook: held.hook.clone(),
            slot,
        };
        let lock = self.lock(&key.hook)?;
        let Some(mut current) = self.for_slot(&key)? else {
            return Ok(None);
        };
        if current.run != held.run || !matches!(current.outcome, RunOutcome::Running { .. }) {
            return Ok(None);
        }
        current.outcome = RunOutcome::Failed(why);
        current.finished = Some(now);
        self.write(&current, &lock)?;
        Ok(Some(current))
    }

    /// The hook's slot records that are still `running`, oldest first.
    pub fn running(&self, hook: &HookId) -> Result<Vec<RunRecord>> {
        let root = self.dir(hook);
        let active = root.join(".running");
        let ready = active.join(".ready");
        let ready = || {
            ready.try_exists().map_err(|source| Error::Io {
                path: ready.clone(),
                source,
            })
        };
        if !ready()? {
            if !root.try_exists().map_err(|source| Error::Io {
                path: root.clone(),
                source,
            })? {
                return Ok(Vec::new());
            }
            let _lock = self.lock(hook)?;
            if !ready()? {
                create_dir_durable(&active)?;
                for record in self
                    .records(hook)
                    .records
                    .into_iter()
                    .filter(is_running_slot)
                {
                    self.point_at_running(&active, &record)?;
                }
                write_atomic(&active.join(".ready"), b"", Mode::CreateNew)?;
            }
        }

        let mut records: Vec<_> = std::fs::read_dir(&active)
            .map_err(|source| Error::Io {
                path: active.clone(),
                source,
            })?
            .filter_map(std::result::Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
            .filter_map(|entry| read(&root.join(entry.file_name())).ok())
            .filter(is_running_slot)
            .collect();
        records.sort_by_key(|record| (record.started, record.run));
        Ok(records)
    }

    /// Writes the run's end over its `running` record. A `skipped_duplicate` record gets a file
    /// of its own beside the slot's.
    pub fn finish(&self, record: &RunRecord) -> Result<()> {
        let lock = self.lock(&record.hook)?;
        self.write(record, &lock)
    }

    /// The record that holds the slot: the run that claimed it, or the skip that recorded it as
    /// missed. One file read.
    pub fn for_slot(&self, key: &SlotKey) -> Result<Option<RunRecord>> {
        let path = self.dir(&key.hook).join(format!("{}.json", key.slot.key()));
        match read(&path) {
            Ok(record) => Ok(Some(record)),
            Err(ReadError::Missing) => Ok(None),
            Err(ReadError::Io(source)) => Err(Error::Io { path, source }),
            Err(ReadError::Parse(reason)) => {
                let source = io::Error::new(ErrorKind::InvalidData, reason);
                Err(Error::Io { path, source })
            }
        }
    }

    /// The newest record by start that is not a `skipped_duplicate`, read through the hook's
    /// `.latest` file. Only when that file is missing or names a run its record file does not
    /// hold does this read the whole log.
    pub fn latest(&self, hook: &HookId) -> Option<RunRecord> {
        self.pointed(hook).or_else(|| self.newest(hook))
    }

    /// The newest scheduled slot recorded for `hook`. Uses `.latest` in O(1) when the latest run
    /// was scheduled, and falls back to scanning the log only when the latest run was manual.
    pub fn latest_slot(&self, hook: &HookId) -> Option<Slot> {
        let latest = self.latest(hook)?;
        if latest.slot.is_some() {
            return latest.slot;
        }
        self.records(hook)
            .records
            .into_iter()
            .filter(|record| record.outcome != RunOutcome::SkippedDuplicate)
            .filter_map(|record| record.slot)
            .max()
    }

    fn newest(&self, hook: &HookId) -> Option<RunRecord> {
        let mut records = self.records(hook).records.into_iter().rev();
        records.find(|record| record.outcome != RunOutcome::SkippedDuplicate)
    }

    pub fn records(&self, hook: &HookId) -> Records {
        let mut found = Records::default();
        let dir = self.dir(hook);
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return found,
            Err(e) => {
                found.unreadable.push((dir, e.to_string()));
                return found;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let temp = entry.file_name().to_string_lossy().starts_with('.');
            if temp || path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            match read(&path) {
                Ok(record) => found.records.push(record),
                Err(ReadError::Missing) => {}
                Err(ReadError::Io(e)) => found.unreadable.push((path, e.to_string())),
                Err(ReadError::Parse(reason)) => found.unreadable.push((path, reason)),
            }
        }
        found
            .records
            .sort_by_key(|record| (record.started, record.run));
        found
    }

    /// The hooks that have a run folder, including hooks whose file is gone.
    pub fn hooks(&self) -> Vec<HookId> {
        let Ok(entries) = std::fs::read_dir(&self.runs) else {
            return Vec::new();
        };
        let mut hooks: Vec<HookId> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .collect();
        hooks.sort();
        hooks
    }

    fn dir(&self, hook: &HookId) -> PathBuf {
        self.runs.join(hook.as_str())
    }

    fn latest_file(&self, hook: &HookId) -> PathBuf {
        self.dir(hook).join(".latest")
    }

    /// `.latest` holds `<key> <run>`, and is trusted only while `<key>.json` holds that run.
    fn pointed(&self, hook: &HookId) -> Option<RunRecord> {
        let (mut file, _) =
            regular_file::open(&self.latest_file(hook), File::options().read(true)).ok()?;
        let mut text = String::new();
        file.read_to_string(&mut text).ok()?;
        let (key, run) = text.trim_end().split_once(' ')?;
        let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
        if key.is_empty() || !key.bytes().all(plain) {
            return None;
        }
        let run: RunId = run.parse().ok()?;
        let record = read(&self.dir(hook).join(format!("{key}.json"))).ok()?;
        (record.run == run).then_some(record)
    }

    /// Takes the hook's lock as `_held`, because moving `.latest` reads it before replacing it.
    /// `.latest` moves before the record lands, so a crash between the two leaves it naming a run
    /// that its file does not hold, and `latest` reads the log. An untrusted `.latest` is
    /// replaced by the newer of this record and the log's newest.
    fn write(&self, record: &RunRecord, _held: &File) -> Result<()> {
        let dir = self.dir(&record.hook);
        let active = dir.join(".running");
        if is_running_slot(record) {
            self.point_at_running(&active, record)?;
        }
        if record.outcome != RunOutcome::SkippedDuplicate {
            let pointed = self.pointed(&record.hook);
            let known = pointed.clone().or_else(|| self.newest(&record.hook));
            let newest = match &known {
                Some(known) if (known.started, known.run) > (record.started, record.run) => known,
                _ => record,
            };
            if pointed.is_none_or(|pointed| pointed.run != newest.run) {
                let pointer = format!("{} {}\n", newest.key(), newest.run);
                write_atomic(
                    &self.latest_file(&record.hook),
                    pointer.as_bytes(),
                    Mode::Replace,
                )?;
            }
        }
        let mut json = serde_json::to_vec_pretty(record).expect("plain data");
        json.push(b'\n');
        let file = format!("{}.json", record.key());
        write_atomic(&dir.join(&file), &json, Mode::Replace)?;
        if record.slot.is_some() && !is_running_slot(record) {
            let _ = std::fs::remove_file(active.join(file));
        }
        Ok(())
    }

    /// The pointer lands before the record. A reader can ignore a dangling pointer, while
    /// a crashed writer cannot leave an undiscoverable running slot.
    fn point_at_running(&self, active: &Path, record: &RunRecord) -> Result<()> {
        create_dir_durable(active)?;
        let pointer = active.join(format!("{}.json", record.key()));
        match write_atomic(&pointer, b"", Mode::CreateNew) {
            Err(Error::Io { source, .. }) if source.kind() == ErrorKind::AlreadyExists => Ok(()),
            written => written,
        }
    }

    /// Held until the returned file drops. The kernel releases it when the process dies.
    fn lock(&self, hook: &HookId) -> Result<File> {
        let dir = self.dir(hook);
        create_dir_durable(&dir)?;
        let path = dir.join(".lock");
        let (file, _) = regular_file::open(
            &path,
            File::options().create(true).truncate(false).write(true),
        )
        .map_err(|source| Error::Io {
            path: path.clone(),
            source,
        })?;
        file.lock().map_err(|source| Error::Io { path, source })?;
        Ok(file)
    }
}

fn is_running_slot(record: &RunRecord) -> bool {
    record.slot.is_some() && matches!(record.outcome, RunOutcome::Running { .. })
}

enum ReadError {
    Missing,
    Io(io::Error),
    Parse(String),
}

fn read(path: &Path) -> Result<RunRecord, ReadError> {
    let bytes = match regular_file::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(ReadError::Missing),
        Err(e) => return Err(ReadError::Io(e)),
    };
    serde_json::from_slice(&bytes).map_err(|e| ReadError::Parse(e.to_string()))
}

#[cfg(test)]
#[path = "runlog_tests.rs"]
mod tests;
