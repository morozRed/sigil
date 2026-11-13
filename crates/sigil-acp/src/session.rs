use std::fmt::Write as _;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde_yaml_ng::{Mapping, Value};
use sigil_core::writer::{Mode, create_dirs_synced, write_atomic};
use sigil_core::{AgentId, Note, NoteId, NoteKind, Paths, SessionId, Source, frontmatter};

use crate::policy::Verdict;

/// The ACP stop reasons, kept apart from the wire type so the crate's public surface does not
/// change when the protocol crate does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StopReason {
    EndTurn,
    MaxTokens,
    MaxTurnRequests,
    Refusal,
    Cancelled,
    /// A stop reason ACP v1 does not define, kept as the agent sent it.
    Unknown(String),
}

impl StopReason {
    pub fn parse(wire: &str) -> StopReason {
        match wire {
            "end_turn" => StopReason::EndTurn,
            "max_tokens" => StopReason::MaxTokens,
            "max_turn_requests" => StopReason::MaxTurnRequests,
            "refusal" => StopReason::Refusal,
            "cancelled" => StopReason::Cancelled,
            other => StopReason::Unknown(other.to_owned()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            StopReason::EndTurn => "end_turn",
            StopReason::MaxTokens => "max_tokens",
            StopReason::MaxTurnRequests => "max_turn_requests",
            StopReason::Refusal => "refusal",
            StopReason::Cancelled => "cancelled",
            StopReason::Unknown(_) => "unknown",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Stopped(StopReason),
    /// The turn ended without a stop reason, because the agent died or broke the protocol.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activity {
    Tool {
        id: String,
        title: String,
        status: Option<String>,
    },
    Read {
        path: PathBuf,
        verdict: Verdict,
    },
    Write {
        path: PathBuf,
    },
    Permission {
        tool: String,
        verdict: Verdict,
    },
    CancelSent,
    /// The agent did not exit within 0.5 s of Sigil closing its input, so Sigil
    /// killed its process group.
    Killed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attached {
    pub id: Option<NoteId>,
    pub path: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentSession {
    pub session: SessionId,
    pub agent: AgentId,
    pub cwd: PathBuf,
    pub started: Timestamp,
    pub ended: Option<Timestamp>,
    pub outcome: Option<Outcome>,
    pub transcript: NoteId,
    pub prompt: String,
    pub attached: Option<Attached>,
    /// Every text chunk of the turn, the narration between tool calls included.
    pub reply: String,
    /// The text after the turn's last tool call: the agent's answer without its narration.
    pub final_message: String,
    pub activity: Vec<Activity>,
}

impl AgentSession {
    pub fn text(&mut self, text: &str) {
        self.reply.push_str(text);
        self.final_message.push_str(text);
    }

    /// Records a tool call or its update. A call not seen before starts a new final message.
    pub fn tool(&mut self, id: String, title: Option<String>, status: Option<String>) -> bool {
        let known = self.activity.iter_mut().find_map(|entry| match entry {
            Activity::Tool {
                id: known,
                title,
                status,
            } if *known == id => Some((title, status)),
            _ => None,
        });
        match known {
            Some((known_title, known_status)) => {
                if let Some(title) = title {
                    *known_title = title;
                }
                if status.is_some() {
                    *known_status = status;
                }
                false
            }
            None => {
                self.activity.push(Activity::Tool {
                    title: title.unwrap_or_else(|| id.clone()),
                    id,
                    status,
                });
                self.final_message.clear();
                true
            }
        }
    }

    pub fn note(&self) -> Note {
        let source = Source::Agent {
            agent: self.agent.clone(),
            session: self.session.clone(),
        };
        let mut note = Note::with_id(self.transcript, self.body(), source);
        note.kind = NoteKind::AgentSession;
        note.created = self.started;
        let mut extra = Mapping::new();
        let mut put = |key: &str, value: String| {
            extra.insert(Value::from(key), Value::from(value));
        };
        if let Some(ended) = self.ended {
            put("ended", ended.to_string());
        }
        match &self.outcome {
            Some(Outcome::Stopped(reason)) => {
                put("stop_reason", reason.as_str().into());
                if let StopReason::Unknown(raw) = reason {
                    put("stop_reason_raw", raw.clone());
                }
            }
            Some(Outcome::Failed(error)) => put("error", error.clone()),
            None => {}
        }
        if let Some(id) = self.attached.as_ref().and_then(|a| a.id) {
            put("attached", id.to_string());
        }
        note.extra = extra;
        note.set_agent_location(&self.cwd, None);
        note
    }

    fn body(&self) -> String {
        let mut body = format!("## Prompt\n\n{}\n", self.prompt.trim_end());
        if let Some(attached) = &self.attached {
            let _ = writeln!(body, "\nAttached `{}`.", attached.path.display());
        }
        let _ = write!(body, "\n## Reply\n\n{}\n", self.reply.trim_end());
        if !self.activity.is_empty() {
            body.push_str("\n## Activity\n\n");
            for entry in &self.activity {
                let _ = writeln!(body, "- {}", describe(entry));
            }
        }
        body
    }

    /// `notes/agents/YYYY/MM/<session>.md`, by the UTC month the turn started, as the inbox is.
    pub fn write(&self, paths: &Paths) -> sigil_core::Result<PathBuf> {
        self.write_under(&paths.notes, &paths.notes.join("agents"))
    }

    /// `<folder>/YYYY/MM/<session>.md`, syncing each new folder up to `root`.
    pub fn write_under(&self, root: &Path, folder: &Path) -> sigil_core::Result<PathBuf> {
        let dir = folder.join(self.started.strftime("%Y/%m").to_string());
        create_dirs_synced(root, &dir)?;
        let text = frontmatter::render(&self.note());
        let mut path = dir.join(format!("{}.md", self.session));
        match write_atomic(&path, text.as_bytes(), Mode::CreateNew) {
            Err(sigil_core::Error::Io { source, .. })
                if source.kind() == ErrorKind::AlreadyExists =>
            {
                path = dir.join(format!("{}-{}.md", self.session, self.transcript));
                write_atomic(&path, text.as_bytes(), Mode::CreateNew)?;
            }
            written => written?,
        }
        Ok(path)
    }
}

pub fn describe(entry: &Activity) -> String {
    let verdict = |verdict: &Verdict| match verdict {
        Verdict::Allow => "allowed".to_owned(),
        Verdict::Deny(why) => format!("denied, {why}"),
    };
    match entry {
        Activity::Tool { title, status, .. } => match status {
            Some(status) => format!("Tool `{title}`, {status}"),
            None => format!("Tool `{title}`"),
        },
        Activity::Read { path, verdict: v } => format!("Read `{}`: {}", path.display(), verdict(v)),
        Activity::Write { path } => format!(
            "Write `{}`: denied, Sigil offers agents no file writes",
            path.display()
        ),
        Activity::Permission { tool, verdict: v } => {
            format!("Permission for `{tool}`: {}", verdict(v))
        }
        Activity::CancelSent => "Cancel sent".into(),
        Activity::Killed => {
            "Killed: the agent did not exit when Sigil closed its input, so Sigil killed it".into()
        }
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
