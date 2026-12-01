//! Where each agent keeps the name you see in its own UI, and nothing else. Every failure is
//! `None`: ingest stays silent and a title never costs a session its note.
//!
//! - Claude Code appends `{"type":"custom-title","customTitle":…,"sessionId":…}` to the
//!   transcript about once a turn, and `{"type":"ai-title","aiTitle":…}` in headless runs. A
//!   fork starts with its parent's lines, so only lines with this session's id count.
//! - Codex appends `{"id","thread_name","updated_at"}` to `$CODEX_HOME/session_index.jsonl`.
//!   The last line for an id wins.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sigil_core::{AgentTool, SessionId};

use crate::detail::Excerpt;
use crate::transcript::scan_back;

const CLAUDE_WINDOW: u64 = 256 * 1024;
const CODEX_WINDOW: u64 = 1024 * 1024;

pub(crate) fn read(
    tool: AgentTool,
    session: &SessionId,
    transcript: Option<&Path>,
) -> Option<Excerpt> {
    match tool {
        AgentTool::ClaudeCode => claude(transcript?, session),
        AgentTool::Codex => codex(&codex_index(transcript?)?, session),
    }
}

#[derive(Deserialize)]
struct ClaudeLine {
    #[serde(rename = "type")]
    kind: String,
    #[serde(rename = "sessionId")]
    session: Option<String>,
    #[serde(rename = "customTitle")]
    custom: Option<String>,
    #[serde(rename = "aiTitle")]
    ai: Option<String>,
}

/// Claude Code names a side chat "Side chat" and then "btw: …", which say nothing of the work.
fn placeholder(title: &str) -> bool {
    let title = title.trim();
    title == "Side chat" || title.starts_with("btw:")
}

fn claude(path: &Path, session: &SessionId) -> Option<Excerpt> {
    let mut custom = None;
    let mut ai = None;
    scan_back(path, CLAUDE_WINDOW, |line| {
        if !line.contains("-title\"") {
            return ControlFlow::Continue(());
        }
        let Ok(line) = serde_json::from_str::<ClaudeLine>(line) else {
            return ControlFlow::Continue(());
        };
        if line.session.as_deref() != Some(session.as_str()) {
            return ControlFlow::Continue(());
        }
        let usable = |title: Option<String>| {
            title
                .filter(|title| !placeholder(title))
                .and_then(|title| Excerpt::title(&title))
        };
        match line.kind.as_str() {
            "custom-title" => {
                custom = usable(line.custom);
                if custom.is_some() {
                    return ControlFlow::Break(());
                }
            }
            "ai-title" if ai.is_none() => ai = usable(line.ai),
            _ => {}
        }
        ControlFlow::Continue(())
    });
    custom.or(ai)
}

#[derive(Deserialize)]
struct CodexLine {
    id: String,
    thread_name: Option<String>,
}

fn codex(index: &Path, session: &SessionId) -> Option<Excerpt> {
    let mut found = None;
    scan_back(index, CODEX_WINDOW, |line| {
        if !line.contains(session.as_str()) {
            return ControlFlow::Continue(());
        }
        match serde_json::from_str::<CodexLine>(line) {
            Ok(line) if line.id == session.as_str() => {
                found = line.thread_name.as_deref().and_then(Excerpt::title);
                ControlFlow::Break(())
            }
            _ => ControlFlow::Continue(()),
        }
    });
    found
}

/// `$CODEX_HOME/session_index.jsonl`, with `$CODEX_HOME` read off a rollout path of the form
/// `$CODEX_HOME/sessions/YYYY/MM/DD/rollout-*.jsonl`. Any other path names no home.
fn codex_index(rollout: &Path) -> Option<PathBuf> {
    let name = rollout.file_name()?.to_str()?;
    if !(name.starts_with("rollout-") && name.ends_with(".jsonl")) {
        return None;
    }
    let mut dirs = rollout.ancestors().skip(1);
    let digits = |dir: Option<&Path>, len: usize| {
        let part = dir?.file_name()?.to_str()?;
        (part.len() == len && part.bytes().all(|b| b.is_ascii_digit())).then_some(())
    };
    digits(dirs.next(), 2)?;
    digits(dirs.next(), 2)?;
    digits(dirs.next(), 4)?;
    let sessions = dirs.next()?;
    (sessions.file_name()? == "sessions").then_some(())?;
    Some(sessions.parent()?.join("session_index.jsonl"))
}

#[cfg(test)]
#[path = "title_tests.rs"]
mod tests;
