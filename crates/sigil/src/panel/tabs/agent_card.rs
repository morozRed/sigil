//! What the Agents tab says about one session, and the Summary it adds up to. Everything here is
//! pure: a [`Card`] is built from a live session and a clock on the read worker, so the view only
//! draws strings and the tab compares cards to know whether a read changed anything.
//!
//! Every duration is whole minutes, so two reads a few seconds apart build equal cards and the
//! list is not redrawn for them.

use sigil_agents::{AgentState, DoneReason, LiveSession, Timestamp};
use sigil_core::AgentTool;

use crate::summary::{Line, Tone};

/// In the order the list shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    Waiting,
    Running,
    Done,
}

/// One session, worded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    /// `claude` or `codex`, the short name the left column shows.
    pub tool: &'static str,
    pub status: Status,
    /// The session's title, else `project/branch`.
    pub headline: String,
    /// Where it stands, what it is doing or last said, and where: "needs you · Bash: cargo test
    /// · rune/router".
    pub detail: String,
    /// The first part of `detail`, where it stands, which the list's line ends with.
    pub tail: String,
    /// How long it has been in this state, in whole minutes.
    pub time: String,
    /// The line this session adds to the Summary.
    pub line: Line,
}

/// The longest prompt the Summary quotes, in characters.
const QUOTE_LIMIT: usize = 28;
/// A waiting agent's ask gets more room than a prompt, since it is what the user must answer.
const ASK_LIMIT: usize = 48;
/// What Claude Code's question tool puts before the question itself.
const QUESTION_TOOL: &str = "AskUserQuestion: ";

impl Card {
    /// The rest of `detail` after where it stands, which a picked row opens to.
    pub fn more(&self) -> &str {
        self.detail[self.tail.len()..].trim_start_matches(" · ")
    }

    pub fn new(live: &LiveSession, now: Timestamp) -> Card {
        let place = place(live);
        let span = |since| now.duration_since(since).as_secs();
        let detail = &live.detail;
        let ask = detail.ask.as_ref().map(|text| text.as_str());
        let prompt = detail.prompt.as_ref().map(|text| text.as_str());
        let reply = detail.reply.as_ref().map(|text| text.as_str());
        let titled = detail.title.is_some();
        let headline = detail
            .title
            .as_ref()
            .map_or_else(|| place.clone(), |title| title.as_str().to_owned());
        // A headline that is already the place does not say it again in the detail.
        let place_if_titled = titled.then(|| place.clone());
        let (status, time, parts, line) = match &live.state {
            AgentState::WaitingOnYou => {
                let time = elapsed(span(live.since));
                let mut parts = vec!["needs you".to_owned()];
                parts.extend(ask.map(|ask| asked(ask, usize::MAX)));
                parts.extend(place_if_titled);
                // The time comes before the ask, so a line cut short loses the ask's end only.
                let said =
                    ask.map_or_else(String::new, |ask| format!(" · {}", asked(ask, ASK_LIMIT)));
                let line = Line::new([
                    (headline.clone(), Tone::Highlight),
                    (" needs you".to_owned(), Tone::Waiting),
                    (format!(" · {time}"), Tone::Plain),
                    (said, Tone::Waiting),
                ]);
                (Status::Waiting, time, parts, line)
            }
            AgentState::Running => {
                let time = elapsed(span(detail.turn_started.unwrap_or(live.since)));
                let mut parts = vec![format!("running {time}")];
                parts.extend(prompt.map(|prompt| format!("“{prompt}”")));
                parts.extend(place_if_titled);
                let on = prompt.map_or_else(String::new, |prompt| {
                    format!(" on “{}”", clipped(prompt, QUOTE_LIMIT))
                });
                let line = Line::new([
                    (headline.clone(), Tone::Highlight),
                    (format!(" has run {time}{on}"), Tone::Plain),
                ]);
                (Status::Running, time, parts, line)
            }
            AgentState::Done { reason } => {
                let time = elapsed(span(live.since));
                let when = ago(span(live.since));
                let mut parts = vec![format!("{} {when}", reason_words(reason))];
                match reply {
                    Some(reply) => parts.push(format!("last reply: “{reply}”")),
                    None => parts.extend(place_if_titled),
                }
                let line = Line::new([
                    (headline.clone(), Tone::Highlight),
                    (format!(" {} {when}", done_words(reason)), Tone::Plain),
                ]);
                (Status::Done, time, parts, line)
            }
        };
        Card {
            tool: tool_name(live.tool),
            status,
            headline,
            tail: parts[0].clone(),
            detail: parts.join(" · "),
            time,
            line,
        }
    }
}

/// The folder and, when git told SG-07, the branch, as `rune/router`.
fn place(live: &LiveSession) -> String {
    match &live.branch {
        Some(branch) => format!("{}/{branch}", live.project()),
        None => live.project(),
    }
}

fn tool_name(tool: AgentTool) -> &'static str {
    match tool {
        AgentTool::ClaudeCode => "claude",
        AgentTool::Codex => "codex",
    }
}

/// Said after the headline, before the time.
fn reason_words(reason: &DoneReason) -> &'static str {
    match reason {
        DoneReason::Stopped => "finished turn",
        DoneReason::Interrupted => "interrupted",
        DoneReason::Stale => "no recent events",
        DoneReason::Ended(_) => "ended",
    }
}

/// Said in the Summary, where the headline is the subject.
fn done_words(reason: &DoneReason) -> &'static str {
    match reason {
        DoneReason::Stopped => "finished",
        DoneReason::Interrupted => "was interrupted",
        DoneReason::Stale => "has had no events",
        DoneReason::Ended(_) => "ended",
    }
}

/// What a waiting agent asks: a question as a quote without its tool's name, any other ask (a
/// permission, such as `Bash: cargo test`) as it is, each clipped to `limit` characters.
fn asked(ask: &str, limit: usize) -> String {
    match ask.strip_prefix(QUESTION_TOOL) {
        Some(question) => format!("“{}”", clipped(question, limit)),
        None => clipped(ask, limit),
    }
}

fn clipped(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let cut: String = text.chars().take(limit).collect();
    // Back to the last whole word, unless that would leave almost nothing.
    let cut = match cut.rfind(' ') {
        Some(space) if space * 2 > cut.len() => &cut[..space],
        _ => &cut,
    };
    format!("{}…", cut.trim_end())
}

/// The list's heading: what needs you and what runs, else how many finished.
pub fn label(cards: &[Card]) -> String {
    if cards.is_empty() {
        return "Agents".to_owned();
    }
    let count = |status| cards.iter().filter(|card| card.status == status).count();
    let (waiting, running) = (count(Status::Waiting), count(Status::Running));
    let mut parts = Vec::new();
    if waiting > 0 {
        parts.push(format!("{waiting} waiting on you"));
    }
    if running > 0 {
        let noun = if running == 1 { "agent" } else { "agents" };
        parts.push(format!("{running} {noun} running"));
    }
    if parts.is_empty() {
        return format!("{} finished recently", cards.len());
    }
    parts.join(" · ")
}

/// Up to three lines: sessions that need you, then the running ones, then those that finished.
/// `cards` arrive in that order already. Never empty while a session is recent.
pub fn summary(cards: &[Card]) -> Vec<Line> {
    cards.iter().take(3).map(|card| card.line.clone()).collect()
}

/// `<1m`, `12m`, `2h` or `2h 5m`, and whole days past the first.
pub fn elapsed(secs: i64) -> String {
    let secs = secs.max(0);
    let (hours, minutes) = (secs / 3600, secs % 3600 / 60);
    match secs {
        0..60 => "<1m".to_owned(),
        60..3600 => format!("{minutes}m"),
        3600..86400 if minutes == 0 => format!("{hours}h"),
        3600..86400 => format!("{hours}h {minutes}m"),
        _ => format!("{}d", secs / 86400),
    }
}

pub fn ago(secs: i64) -> String {
    match elapsed(secs).as_str() {
        "<1m" => "just now".to_owned(),
        past => format!("{past} ago"),
    }
}

#[cfg(test)]
#[path = "agent_card_tests.rs"]
mod tests;
