use sigil_agents::{AgentState, LiveStore, Timestamp};
use sigil_core::Paths;

mod context;
mod reply;
mod state;
pub mod templates;
pub mod today;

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

/// One line for each coding agent waiting on the user as of `now`, read from the live session
/// states. The Summary's agent never writes these, so it cannot name an agent that is not there.
pub fn waiting(paths: &Paths, now: Timestamp) -> Result<Vec<Line>, String> {
    let loaded = LiveStore::new(paths).load(now)?;
    Ok(loaded
        .sessions
        .iter()
        .filter(|live| live.state == AgentState::WaitingOnYou && live.last_event <= now)
        .map(|live| {
            Line::new([
                (
                    format!("{} in {}", live.tool.as_str(), live.project()),
                    Tone::Highlight,
                ),
                (" is waiting on you.".to_owned(), Tone::Waiting),
            ])
        })
        .collect())
}
