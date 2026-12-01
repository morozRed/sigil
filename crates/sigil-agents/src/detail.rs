//! What Sigil knows about a session beyond its state: the agent's name for it, what you last
//! asked, what it waits for and how its last turn ended. Ingest is the only writer; the panel
//! and the CLI read it. Every value is an [`Excerpt`], so no reader sees a multi-line, empty or
//! unbounded string.

use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize};

use crate::event::EventKind;

/// One trimmed line with no control characters, cut at a limit with a trailing `…`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Excerpt(String);

impl Excerpt {
    pub const MAX: usize = 160;
    pub const MAX_TITLE: usize = 120;

    /// `None` when nothing printable remains. Control characters, newlines among them, count
    /// as spaces, and every run of whitespace collapses to one space.
    pub fn new(text: &str) -> Option<Excerpt> {
        Excerpt::bounded(text, Excerpt::MAX)
    }

    pub fn title(text: &str) -> Option<Excerpt> {
        Excerpt::bounded(text, Excerpt::MAX_TITLE)
    }

    fn bounded(text: &str, max: usize) -> Option<Excerpt> {
        let flat: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let line = flat.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            return None;
        }
        if line.chars().count() <= max {
            return Some(Excerpt(line));
        }
        let mut cut: String = line.chars().take(max - 1).collect();
        cut.truncate(cut.trim_end().len());
        cut.push('…');
        Some(Excerpt(cut))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<Excerpt> for String {
    fn from(excerpt: Excerpt) -> String {
        excerpt.0
    }
}

impl TryFrom<String> for Excerpt {
    type Error = String;

    fn try_from(text: String) -> Result<Excerpt, String> {
        Excerpt::new(&text).ok_or_else(|| "an excerpt holds some text".into())
    }
}

/// A value an older or hand-edited file holds badly becomes `None`, so one field never makes a
/// live file unreadable.
fn lenient<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Excerpt>, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.and_then(|text| Excerpt::try_from(text).ok()))
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Detail {
    /// The agent's own name for the session. Kept when a later read fails.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<Excerpt>,
    /// What you last asked.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub prompt: Option<Excerpt>,
    /// What the open permission request wants, such as `Bash: cargo test -p sigil`.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub ask: Option<Excerpt>,
    /// How the last turn ended, from the agent's last message.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub reply: Option<Excerpt>,
    /// When the running turn began.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_started: Option<Timestamp>,
}

impl Detail {
    /// What an event changes. A field the payload lacks keeps its value. `was_done` is true
    /// when the session was between turns, or is new, so that a prompt starts a turn.
    pub fn after(&mut self, was_done: bool, kind: &EventKind, at: Timestamp) {
        match kind {
            EventKind::Prompted { prompt } => {
                if let Some(prompt) = prompt.as_deref().and_then(Excerpt::new) {
                    self.prompt = Some(prompt);
                }
                self.ask = None;
                if was_done {
                    self.turn_started = Some(at);
                }
            }
            EventKind::NeedsYou { ask } => {
                if let Some(ask) = ask.as_deref().and_then(Excerpt::new) {
                    self.ask = Some(ask);
                }
            }
            EventKind::Resumed => self.ask = None,
            EventKind::TurnDone { reply, .. } => {
                if let Some(reply) = reply.as_deref().and_then(Excerpt::new) {
                    self.reply = Some(reply);
                }
                self.ask = None;
            }
            EventKind::Ended { .. } => self.ask = None,
        }
    }
}

#[cfg(test)]
#[path = "detail_tests.rs"]
mod tests;
