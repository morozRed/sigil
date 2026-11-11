use std::fmt;
use std::fs::File;
use std::io::{self, ErrorKind};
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

    /// The slot for a scheduled run, the run id for a manual one.
    pub fn key(&self) -> String {
        self.slot.map_or_else(|| self.run.to_string(), Slot::key)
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

fn alive(pid: u32) -> bool {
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
/// tick, a catch-up and a manual fire never write the same file.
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
        self.write(&record)?;
        Ok(record)
    }

    /// Claims the slot under the hook's lock. A slot whose record exists belongs to that record,
    /// unless the record is `running` and its process is dead, which this claim takes over.
    pub fn claim(&self, key: &SlotKey, fired_by: FiredBy, started: Timestamp) -> Result<Claim> {
        let _lock = self.lock(&key.hook)?;
        let path = self.dir(&key.hook).join(format!("{}.json", key.slot.key()));
        match read(&path) {
            Ok(held) if !held.is_abandoned() => return Ok(Claim::SkippedDuplicate(held)),
            Ok(_) => {}
            Err(ReadError::Missing) => {}
            Err(ReadError::Io(source)) => return Err(Error::Io { path, source }),
            Err(ReadError::Parse(reason)) => {
                let source = io::Error::new(ErrorKind::InvalidData, reason);
                return Err(Error::Io { path, source });
            }
        }
        let record = RunRecord::running(key.hook.clone(), Some(key.slot), fired_by, started);
        self.write(&record)?;
        Ok(Claim::Claimed(record))
    }

    /// Writes the run's end over its `running` record.
    pub fn finish(&self, record: &RunRecord) -> Result<()> {
        self.write(record)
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

    fn write(&self, record: &RunRecord) -> Result<()> {
        let dir = self.dir(&record.hook);
        create_dir_durable(&dir)?;
        let mut json = serde_json::to_vec_pretty(record).expect("plain data");
        json.push(b'\n');
        write_atomic(
            &dir.join(format!("{}.json", record.key())),
            &json,
            Mode::Replace,
        )
    }

    /// Held until the returned file drops. The kernel releases it when the process dies.
    fn lock(&self, hook: &HookId) -> Result<File> {
        create_dir_durable(&self.runs)?;
        let path = self.runs.join(format!("{hook}.lock"));
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|source| Error::Io {
                path: path.clone(),
                source,
            })?;
        file.lock().map_err(|source| Error::Io { path, source })?;
        Ok(file)
    }
}

enum ReadError {
    Missing,
    Io(io::Error),
    Parse(String),
}

fn read(path: &Path) -> Result<RunRecord, ReadError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(ReadError::Missing),
        Err(e) => return Err(ReadError::Io(e)),
    };
    serde_json::from_slice(&bytes).map_err(|e| ReadError::Parse(e.to_string()))
}

#[cfg(test)]
#[path = "runlog_tests.rs"]
mod tests;
