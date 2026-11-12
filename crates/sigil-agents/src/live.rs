use std::fmt;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sigil_core::writer::{Mode, create_dir_durable, write_atomic};
use sigil_core::{AgentTool, NoteId, Paths, SessionId};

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
            EventKind::Prompted | EventKind::Resumed => AgentState::Running,
            EventKind::NeedsYou => AgentState::WaitingOnYou,
            EventKind::TurnDone { interrupted: false } => AgentState::Done {
                reason: DoneReason::Stopped,
            },
            EventKind::TurnDone { interrupted: true } => AgentState::Done {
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
}

impl LiveSession {
    pub fn start(event: &AgentEvent, branch: Option<String>, note: NoteId) -> LiveSession {
        LiveSession {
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

    pub fn apply(&self, event: &AgentEvent) -> Option<LiveSession> {
        let state = AgentState::after(&event.kind);
        (state != self.state).then(|| LiveSession {
            state,
            since: event.at,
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
}

impl LiveStore {
    pub fn new(paths: &Paths) -> LiveStore {
        LiveStore {
            dir: paths.state.join("agents"),
        }
    }

    pub fn path(&self, tool: AgentTool, session: &SessionId) -> PathBuf {
        self.dir.join(format!("{}-{session}.json", tool.as_str()))
    }

    pub fn get(&self, tool: AgentTool, session: &SessionId) -> Result<Option<LiveSession>, String> {
        let path = self.path(tool, session);
        match std::fs::read(&path) {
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

    pub fn load(&self, now: Timestamp) -> Result<Vec<LiveSession>, String> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("{}: {e}", self.dir.display())),
        };
        let mut sessions: Vec<LiveSession> = entries
            .filter_map(|entry| live_file(&entry.ok()?.path()))
            .map(|live| live.expire_stale(now))
            .collect();
        sessions.sort_by_key(|live| std::cmp::Reverse(live.last_event));
        Ok(sessions)
    }

    pub fn recent(&self, now: Timestamp) -> Result<Vec<LiveSession>, String> {
        let mut sessions = self.load(now)?;
        sessions.retain(|live| {
            !live.state.is_done() || now.duration_since(live.since) < DONE_SHOWN_FOR
        });
        Ok(sessions)
    }
}

fn live_file(path: &Path) -> Option<LiveSession> {
    let name = path.file_name()?.to_str()?;
    if name.starts_with('.') || !name.ends_with(".json") {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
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
