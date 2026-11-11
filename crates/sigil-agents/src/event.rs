use std::fmt;
use std::path::PathBuf;

use jiff::Timestamp;
use serde::Deserialize;
use sigil_core::{AgentTool, SessionId};

/// What a hook event says about the session. `SessionStart` has no kind, because Claude Code
/// fires it at launch while the session sits idle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventKind {
    Prompted,
    NeedsYou,
    /// The only event after you approve a permission, so it also ends a wait.
    Resumed,
    TurnDone {
        interrupted: bool,
    },
    Ended {
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentEvent {
    pub tool: AgentTool,
    pub session: SessionId,
    pub cwd: PathBuf,
    pub transcript: Option<PathBuf>,
    pub kind: EventKind,
    pub at: Timestamp,
}

/// Why an event is logged and dropped.
#[derive(Debug, PartialEq, Eq)]
pub enum Dropped {
    Malformed(String),
    Unregistered(String),
}

impl fmt::Display for Dropped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Dropped::Malformed(reason) => {
                write!(f, "dropped a payload that does not parse: {reason}")
            }
            Dropped::Unregistered(name) => write!(f, "dropped {name}, which Sigil does not track"),
        }
    }
}

#[derive(Deserialize)]
struct Payload {
    hook_event_name: String,
    session_id: SessionId,
    cwd: PathBuf,
    #[serde(default)]
    transcript_path: Option<PathBuf>,
    #[serde(default)]
    reason: Option<String>,
}

impl AgentEvent {
    pub fn parse(tool: AgentTool, input: &[u8], at: Timestamp) -> Result<AgentEvent, Dropped> {
        let payload: Payload =
            serde_json::from_slice(input).map_err(|e| Dropped::Malformed(e.to_string()))?;
        let kind = kind(tool, &payload.hook_event_name, payload.reason)
            .ok_or(Dropped::Unregistered(payload.hook_event_name))?;
        Ok(AgentEvent {
            tool,
            session: payload.session_id,
            cwd: payload.cwd,
            transcript: payload
                .transcript_path
                .filter(|p| !p.as_os_str().is_empty()),
            kind,
            at,
        })
    }
}

/// Appendix E's hook event table, from spike A4.
fn kind(tool: AgentTool, name: &str, reason: Option<String>) -> Option<EventKind> {
    use AgentTool::{ClaudeCode, Codex};
    Some(match (tool, name) {
        (_, "UserPromptSubmit") => EventKind::Prompted,
        (_, "PermissionRequest") => EventKind::NeedsYou,
        (_, "PostToolUse") | (ClaudeCode, "PostToolUseFailure") => EventKind::Resumed,
        (_, "Stop") => EventKind::TurnDone { interrupted: false },
        (Codex, "Interrupt") => EventKind::TurnDone { interrupted: true },
        (_, "SessionEnd") => EventKind::Ended {
            reason: reason
                .filter(|r| !r.is_empty())
                .unwrap_or_else(|| "other".into()),
        },
        _ => return None,
    })
}

#[cfg(test)]
#[path = "event_tests.rs"]
mod tests;
