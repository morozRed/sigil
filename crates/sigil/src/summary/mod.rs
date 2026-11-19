use std::time::Duration;

use sigil_agents::{AgentState, LiveStore, Timestamp};
use sigil_core::{AgentId, Config, Paths};

mod context;
#[cfg(test)]
#[path = "fixtures_tests.rs"]
mod fixtures;
mod input;
mod reply;
pub mod run;
mod state;
pub mod templates;
pub mod today;
pub mod view;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Highlight,
    Waiting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub spans: Vec<(std::ops::Range<usize>, Tone)>,
}

impl Line {
    pub fn new(parts: impl IntoIterator<Item = (impl AsRef<str>, Tone)>) -> Self {
        let mut text = String::new();
        let mut spans = Vec::new();
        for (part, tone) in parts {
            let start = text.len();
            text.push_str(part.as_ref());
            if tone != Tone::Plain && start != text.len() {
                spans.push((start..text.len(), tone));
            }
        }
        Self { text, spans }
    }

    /// A Summary line from the agent: `**bold**` marks the highlight, and code backticks are
    /// dropped, since the line has no code style.
    pub fn styled(line: &str) -> Self {
        let line = &line.replace('`', "");
        if !line.matches("**").count().is_multiple_of(2) {
            return Self::plain(line);
        }
        Self::new(line.split("**").enumerate().map(|(index, part)| {
            (
                part,
                if index.is_multiple_of(2) {
                    Tone::Plain
                } else {
                    Tone::Highlight
                },
            )
        }))
    }

    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            spans: Vec::new(),
        }
    }
}

/// Each coding agent waiting on the user as of `now`, as "tool in project", read from the live
/// session states. The Summary's agent never writes these, so it cannot name an agent that is
/// not there.
pub fn waiting(paths: &Paths, now: Timestamp) -> Result<Vec<String>, String> {
    let loaded = LiveStore::new(paths).load(now)?;
    Ok(loaded
        .sessions
        .iter()
        .filter(|live| live.state == AgentState::WaitingOnYou && live.last_event <= now)
        .map(|live| format!("{} in {}", live.tool.as_str(), live.project()))
        .collect())
}

/// One unattended, read-only turn of the summary agent in the notes folder.
pub fn ask_agent(
    paths: &Paths,
    config: &Config,
    agent: &AgentId,
    prompt: String,
    stop: impl Future<Output = ()>,
) -> Result<String, String> {
    let run = sigil_acp::Unattended {
        agent,
        prompt,
        cwd: &paths.notes,
        timeout: Duration::from_secs(u64::from(config.summary.timeout_seconds).max(1)),
        tuning: config.summary.tuning(),
    };
    sigil_acp::ask_unattended_until(paths, config, run, stop).map_err(|error| error.to_string())
}
