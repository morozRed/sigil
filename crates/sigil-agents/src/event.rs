use std::fmt;
use std::path::PathBuf;

use jiff::Timestamp;
use serde::Deserialize;
use sigil_core::{AgentTool, SessionId};

/// Claude Code fires `SessionStart` at launch while the session sits idle, so it maps to no kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventKind {
    Prompted {
        prompt: Option<String>,
    },
    NeedsYou {
        /// The tool and what it wants to do, such as `Bash: cargo test`.
        ask: Option<String>,
    },
    /// The only event after you approve a permission, so it also ends a wait.
    Resumed,
    TurnDone {
        interrupted: bool,
        /// The agent's last message, when the hook carries it.
        reply: Option<String>,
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
    // Values, not strings, so a field of an unexpected type costs the detail and not the event.
    #[serde(default)]
    prompt: Option<serde_json::Value>,
    #[serde(default)]
    tool_name: Option<serde_json::Value>,
    #[serde(default)]
    tool_input: Option<serde_json::Value>,
    #[serde(default)]
    last_assistant_message: Option<serde_json::Value>,
}

fn text(value: Option<serde_json::Value>) -> Option<String> {
    match value? {
        serde_json::Value::String(text) => Some(text),
        _ => None,
    }
}

/// The input fields that say what a tool call is about, most telling first.
const ASK_KEYS: [&str; 6] = ["command", "file_path", "path", "url", "pattern", "query"];

fn ask(name: Option<String>, input: Option<&serde_json::Value>) -> Option<String> {
    let name = name.filter(|name| !name.trim().is_empty())?;
    let about = input.and_then(|input| {
        let field = |key: &str| input.get(key)?.as_str().map(str::to_owned);
        ASK_KEYS.iter().find_map(|key| field(key)).or_else(|| {
            let first = input.get("questions")?.as_array()?.first()?;
            Some(first.get("question")?.as_str()?.to_owned())
        })
    });
    Some(match about {
        Some(about) => format!("{name}: {about}"),
        None => name,
    })
}

impl AgentEvent {
    pub fn parse(tool: AgentTool, input: &[u8], at: Timestamp) -> Result<AgentEvent, Dropped> {
        let mut payload: Payload =
            serde_json::from_slice(input).map_err(|e| Dropped::Malformed(e.to_string()))?;
        let kind = kind(tool, &mut payload)
            .ok_or_else(|| Dropped::Unregistered(std::mem::take(&mut payload.hook_event_name)))?;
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

fn kind(tool: AgentTool, payload: &mut Payload) -> Option<EventKind> {
    use AgentTool::{ClaudeCode, Codex};
    Some(match (tool, payload.hook_event_name.as_str()) {
        (_, "UserPromptSubmit") => EventKind::Prompted {
            prompt: text(payload.prompt.take()),
        },
        (_, "PermissionRequest") => EventKind::NeedsYou {
            ask: ask(text(payload.tool_name.take()), payload.tool_input.as_ref()),
        },
        (_, "PostToolUse") | (ClaudeCode, "PostToolUseFailure") => EventKind::Resumed,
        (_, "Stop") => EventKind::TurnDone {
            interrupted: false,
            reply: text(payload.last_assistant_message.take()),
        },
        (Codex, "Interrupt") => EventKind::TurnDone {
            interrupted: true,
            reply: None,
        },
        (_, "SessionEnd") => EventKind::Ended {
            reason: payload
                .reason
                .take()
                .filter(|r| !r.is_empty())
                .unwrap_or_else(|| "other".into()),
        },
        _ => return None,
    })
}

#[cfg(test)]
#[path = "event_tests.rs"]
mod tests;
