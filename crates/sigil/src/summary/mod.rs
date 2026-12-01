use std::path::PathBuf;
use std::time::Duration;

use sigil_agents::{AgentState, LiveStore, Timestamp};
use sigil_core::{AgentId, Config, Paths};
use sigil_index::{Index, Query};

#[cfg(test)]
#[path = "fixtures_tests.rs"]
pub(crate) mod fixtures;
#[cfg(test)]
#[path = "format6_tests.rs"]
mod format6;
mod input;
pub mod json;
#[cfg(test)]
#[path = "noise_tests.rs"]
mod noise;
mod reply;
pub mod run;
mod state;
mod streams;
pub mod templates;
#[cfg(test)]
#[path = "trust_tests.rs"]
mod trust;
pub mod view;
pub mod worker;

pub use input::moved_prompt;
pub use state::{NoteKey, StreamId, ThreadId};
pub use streams::{matching_notes, note_key};

/// How a capture that closes a thread starts. ⌘D in the Summary writes one, so the notes stay
/// the source of truth, and the next run closes the live thread of that title.
const DONE: &str = "Done: ";
/// How a capture that drops a thread starts. ⌘⌫ in the Summary writes one.
const DROPPED: &str = "Dropped: ";

/// What a new `context.md` starts with, for the user to fill in.
pub const CONTEXT_STARTER: &str = "# About me\n\n- Role:\n- Team:\n- Projects & streams:\n";

/// `context.md` tells the agent nothing yet: it is missing, blank or still the starter.
fn context_blank(paths: &Paths) -> bool {
    input::context(paths)
        .is_ok_and(|context| context.is_none_or(|text| text == CONTEXT_STARTER.trim()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseKind {
    Done,
    Dropped,
}

pub fn done_note(title: &str) -> String {
    format!("{DONE}{title}")
}

pub fn drop_note(title: &str) -> String {
    format!("{DROPPED}{title}")
}

/// The kind and title a "Done: <title>" or "Dropped: <title>" capture closes.
pub(crate) fn closes(text: &str) -> Option<(CloseKind, &str)> {
    let (kind, rest) = if let Some(rest) = text.strip_prefix(DONE) {
        (CloseKind::Done, rest)
    } else {
        let rest = text.strip_prefix(DROPPED)?;
        (CloseKind::Dropped, rest)
    };
    let title = rest.trim();
    (!title.is_empty()).then_some((kind, title))
}

/// Resolves a cited note's stable key back to its file on disk, so Summary actions can open or
/// edit the source capture directly.
pub fn resolve_note_path(paths: &Paths, key: &NoteKey) -> Option<PathBuf> {
    match key {
        NoteKey::Path(rel) => {
            let path = paths.notes.join(rel);
            path.is_file().then_some(path)
        }
        NoteKey::Id(id) => {
            let target = *id;
            Index::open_or_rebuild(paths, |index| {
                let hits = index.search(&Query {
                    limit: 5_000,
                    ..Query::default()
                })?;
                Ok(hits
                    .into_iter()
                    .find(|hit| hit.id == Some(target))
                    .map(|hit| hit.path))
            })
            .ok()
            .and_then(|fresh| fresh.value)
            .filter(|path| path.is_file())
        }
    }
}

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
