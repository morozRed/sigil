use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sigil_core::writer::{Mode, create_dir_durable, write_atomic};
use sigil_core::{AgentTool, NoteId, Paths, SessionId};

use crate::detail::Detail;
use crate::event::{AgentEvent, EventKind};

/// A session that was running or waiting this long ago, with no event since, has most likely
/// been interrupted with Esc in Claude Code, which fires no hook.
pub const STALE_AFTER: SignedDuration = SignedDuration::from_hours(24);

pub const DONE_SHOWN_FOR: SignedDuration = SignedDuration::from_hours(24);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AgentState {
    Running,
    WaitingOnYou,
    Done { reason: DoneReason },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", from = "String")]
pub enum DoneReason {
    Stopped,
    Interrupted,
    Ended(String),
    Stale,
}

const ENDED: &str = "session_end:";

impl From<DoneReason> for String {
    fn from(reason: DoneReason) -> String {
        match reason {
            DoneReason::Stopped => "stopped".into(),
            DoneReason::Interrupted => "interrupted".into(),
            DoneReason::Stale => "stale".into(),
            DoneReason::Ended(why) => format!("{ENDED}{why}"),
        }
    }
}

impl From<String> for DoneReason {
    fn from(s: String) -> DoneReason {
        match s.as_str() {
            "stopped" => DoneReason::Stopped,
            "interrupted" => DoneReason::Interrupted,
            "stale" => DoneReason::Stale,
            _ => DoneReason::Ended(s.strip_prefix(ENDED).unwrap_or(&s).to_owned()),
        }
    }
}

impl AgentState {
    pub fn after(kind: &EventKind) -> AgentState {
        match kind {
            EventKind::Prompted { .. } | EventKind::Resumed => AgentState::Running,
            EventKind::NeedsYou { .. } => AgentState::WaitingOnYou,
            EventKind::TurnDone {
                interrupted: false, ..
            } => AgentState::Done {
                reason: DoneReason::Stopped,
            },
            EventKind::TurnDone {
                interrupted: true, ..
            } => AgentState::Done {
                reason: DoneReason::Interrupted,
            },
            EventKind::Ended { reason } => AgentState::Done {
                reason: DoneReason::Ended(reason.clone()),
            },
        }
    }

    pub fn is_done(&self) -> bool {
        matches!(self, AgentState::Done { .. })
    }
}

impl fmt::Display for AgentState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            AgentState::Running => "running",
            AgentState::WaitingOnYou => "waiting on you",
            AgentState::Done { .. } => "done",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiveSession {
    pub tool: AgentTool,
    pub session: SessionId,
    pub cwd: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(flatten)]
    pub state: AgentState,
    pub since: Timestamp,
    pub started: Timestamp,
    pub last_event: Timestamp,
    pub note: NoteId,
    /// Ingest is its only writer.
    #[serde(default, skip_serializing_if = "is_empty")]
    pub detail: Detail,
}

fn is_empty(detail: &Detail) -> bool {
    *detail == Detail::default()
}

impl LiveSession {
    pub fn start(event: &AgentEvent, branch: Option<String>, note: NoteId) -> LiveSession {
        let mut detail = Detail::default();
        detail.after(true, &event.kind, event.at);
        LiveSession {
            detail,
            tool: event.tool,
            session: event.session.clone(),
            cwd: event.cwd.clone(),
            branch,
            state: AgentState::after(&event.kind),
            since: event.at,
            started: event.at,
            last_event: event.at,
            note,
        }
    }

    /// `None` when the event leaves the state and the detail as they are, or is older than the
    /// last one, which happens when two hooks race and the earlier one takes the session's lock
    /// second. A change of detail alone, such as a prompt queued while running, keeps `since`.
    pub fn apply(&self, event: &AgentEvent) -> Option<LiveSession> {
        if event.at < self.last_event {
            return None;
        }
        let state = AgentState::after(&event.kind);
        let mut detail = self.detail.clone();
        detail.after(self.state.is_done(), &event.kind, event.at);
        if state == self.state && detail == self.detail {
            return None;
        }
        Some(LiveSession {
            since: if state == self.state {
                self.since
            } else {
                event.at
            },
            state,
            detail,
            last_event: event.at,
            ..self.clone()
        })
    }

    pub fn expire_stale(mut self, now: Timestamp) -> LiveSession {
        if !self.state.is_done() && now.duration_since(self.last_event) >= STALE_AFTER {
            self.state = AgentState::Done {
                reason: DoneReason::Stale,
            };
            self.since = self.last_event;
            self.detail.ask = None;
        }
        self
    }

    pub fn project(&self) -> String {
        self.cwd.file_name().map_or_else(
            || self.cwd.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    }
}

#[derive(Clone, Debug)]
pub struct LiveStore {
    dir: PathBuf,
    locks: PathBuf,
}

#[derive(Debug, Default, PartialEq)]
pub struct Loaded {
    pub sessions: Vec<LiveSession>,
    pub damaged: Vec<Damaged>,
}

/// A `.json` file in the live folder that does not read as a session.
#[derive(Clone, Debug, PartialEq)]
pub struct Damaged {
    pub path: PathBuf,
    pub reason: String,
}

impl fmt::Display for Damaged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.reason)
    }
}

impl LiveStore {
    pub fn new(paths: &Paths) -> LiveStore {
        LiveStore {
            dir: paths.state.join("agents"),
            locks: paths.state.join("agent-locks"),
        }
    }

    /// Holds the session's lock until the file is dropped. The kernel drops it when a process
    /// dies, so a crash never leaves the session locked.
    pub fn lock(&self, tool: AgentTool, session: &SessionId) -> Result<File, String> {
        std::fs::create_dir_all(&self.locks)
            .map_err(|e| format!("{}: {e}", self.locks.display()))?;
        let path = self.locks.join(format!("{}-{session}.lock", tool.as_str()));
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        file.lock()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(file)
    }

    pub fn path(&self, tool: AgentTool, session: &SessionId) -> PathBuf {
        self.dir.join(format!("{}-{session}.json", tool.as_str()))
    }

    pub fn get(&self, tool: AgentTool, session: &SessionId) -> Result<Option<LiveSession>, String> {
        let path = self.path(tool, session);
        match read_live(&path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn put(&self, live: &LiveSession) -> Result<(), String> {
        create_dir_durable(&self.dir).map_err(|e| e.to_string())?;
        let json = serde_json::to_vec_pretty(live).expect("plain data");
        write_atomic(&self.path(live.tool, &live.session), &json, Mode::Replace)
            .map_err(|e| e.to_string())
    }

    pub fn load(&self, now: Timestamp) -> Result<Loaded, String> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Loaded::default()),
            Err(e) => return Err(format!("{}: {e}", self.dir.display())),
        };
        let mut loaded = Loaded::default();
        for entry in entries {
            match entry.ok().and_then(|entry| live_file(entry.path())) {
                Some(Ok(live)) => loaded.sessions.push(live.expire_stale(now)),
                Some(Err(damaged)) => loaded.damaged.push(damaged),
                None => {}
            }
        }
        loaded
            .sessions
            .sort_by_key(|live| std::cmp::Reverse(live.last_event));
        loaded.damaged.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(loaded)
    }

    pub fn recent(&self, now: Timestamp) -> Result<Loaded, String> {
        let mut loaded = self.load(now)?;
        loaded.sessions.retain(|live| {
            !live.state.is_done() || now.duration_since(live.since) < DONE_SHOWN_FOR
        });
        Ok(loaded)
    }
}

/// `None` for a file that is not a live file, or that a rename took away after the listing.
fn live_file(path: PathBuf) -> Option<Result<LiveSession, Damaged>> {
    let name = path.file_name()?.to_str()?;
    if name.starts_with('.') || !name.ends_with(".json") {
        return None;
    }
    let parsed = match read_live(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
        Err(e) if e.kind() == ErrorKind::NotFound => return None,
        Err(e) => Err(e.to_string()),
    };
    Some(parsed.map_err(|reason| Damaged { path, reason }))
}

fn read_live(path: &Path) -> io::Result<Vec<u8>> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(ErrorKind::InvalidData, "not a regular file"));
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub fn table(sessions: &[LiveSession], now: Timestamp) -> String {
    let rows: Vec<[String; 4]> = sessions
        .iter()
        .map(|live| {
            [
                live.tool.as_str().to_owned(),
                live.state.to_string(),
                live.project(),
                elapsed(now.duration_since(live.since)),
            ]
        })
        .collect();
    let width = |col: usize| rows.iter().map(|row| row[col].chars().count()).max();
    let widths = [width(0), width(1), width(2)].map(Option::unwrap_or_default);
    rows.iter()
        .map(|[tool, state, project, elapsed]| {
            format!(
                "{tool:<w0$}  {state:<w1$}  {project:<w2$}  {elapsed}\n",
                w0 = widths[0],
                w1 = widths[1],
                w2 = widths[2]
            )
        })
        .collect()
}

pub fn json(sessions: &[LiveSession]) -> String {
    serde_json::to_string_pretty(sessions).expect("plain data") + "\n"
}

fn elapsed(span: SignedDuration) -> String {
    let secs = span.as_secs().max(0);
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m", secs / 60),
        3600..86400 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86400),
    }
}

#[cfg(test)]
#[path = "live_tests.rs"]
pub(crate) mod tests;
