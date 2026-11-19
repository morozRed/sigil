//! What the Today summary's agent reads: today in full, the user's last captures before today,
//! and the week before as background, so the agent can tie a capture to the coding session doing
//! that work and to what came before.
//!
//! Today holds each capture with its time, and each agent session note touched today as its
//! headline (title, tool, project, branch) and the start of the agent's last message. The last
//! notes are every capture from the most recent earlier day with one, kept apart from the
//! background so a plan written last night reads as today's plan. The background holds each
//! other capture and session headline of the last seven days. Captures are never cut: when the
//! whole exceeds the budget, the oldest records of a section are left out.

use sigil_core::{NoteKind, Paths, frontmatter};
use sigil_hooks::overview::Zoned;
use sigil_index::{Hit, Index};

use super::today::read;

/// Days before today that the background covers.
pub const BACKGROUND_DAYS: i64 = 7;
/// A real week of 29 captures and 58 session notes came to an 8 KB prompt, so this holds a week
/// several times busier.
const MAX_CONTEXT: usize = 64_000;
const MAX_NOTE: usize = 6_000;
/// How much of an agent's last message today's section keeps.
const MAX_EXCERPT: usize = 600;

const LAST_MESSAGE: &str = "<!-- sigil:last-message -->";
const LAST_MESSAGE_END: &str = "<!-- /sigil:last-message -->";

pub struct Context {
    pub digest: String,
    today: Vec<Hit>,
    last: Vec<Hit>,
    background: Vec<Hit>,
    now: Zoned,
}

impl Context {
    pub fn is_empty(&self) -> bool {
        self.today.is_empty() && self.last.is_empty()
    }

    pub fn prompt(&self, template: &str) -> String {
        let mut left = MAX_CONTEXT;
        let mut section = |hits: &[Hit], today: bool| {
            let mut kept = Vec::new();
            for hit in hits.iter().rev() {
                let Some(record) = self.record(hit, today) else {
                    continue;
                };
                let Some(rest) = left.checked_sub(record.len() + 3) else {
                    break;
                };
                left = rest;
                kept.push(format!("- {record}\n"));
            }
            kept.into_iter().rev().collect::<String>()
        };
        let today = section(&self.today, true);
        let last = section(&self.last, false);
        let background = section(&self.background, false);
        format!(
            "{template}\n\n# Today, oldest first\n{today}\n# Last notes before today, oldest first\n{last}\n# Earlier in the {BACKGROUND_DAYS} days before, oldest first\n{background}"
        )
    }

    /// One note as the agent reads it, or `None` for a note that cannot be read. With `today`,
    /// the time has no day and a session note keeps the start of the agent's last message.
    fn record(&self, hit: &Hit, today: bool) -> Option<String> {
        let text = read(&hit.path, MAX_NOTE).ok()?;
        let parsed = frontmatter::parse(&hit.path, &text).ok();
        let body = parsed.as_ref().map_or(text.as_str(), |note| note.body());
        let (what, label) = match hit.kind {
            NoteKind::AgentSession => (session(body, today), "agent session"),
            _ => (one_line(body), "captured"),
        };
        let local = at(hit).to_zoned(self.now.time_zone().clone());
        let when = if today {
            format!("{:02}:{:02}", local.hour(), local.minute())
        } else {
            local.strftime("%a %-d %b %H:%M").to_string()
        };
        Some(format!("{when} {label}: {what}").trim().to_owned())
    }
}

/// When a note counts: a capture when it was made, a session note when it last changed.
fn at(hit: &Hit) -> jiff::Timestamp {
    match hit.kind {
        NoteKind::AgentSession => hit.modified,
        _ => hit.created,
    }
}

/// A session note's headline, the line Sigil writes first (`title · tool in project (branch)`),
/// and with `full` the start of the agent's last message.
fn session(body: &str, full: bool) -> String {
    let headline = body
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("<!--"))
        .unwrap_or_default();
    if !full {
        return headline.to_owned();
    }
    match last_message(body) {
        Some(last) => format!("{headline}. Last said: {}", cut(&last, MAX_EXCERPT)),
        None => headline.to_owned(),
    }
}

/// The text between the last-message markers on one line, without the quote marks and the
/// `Last message from …:` line.
fn last_message(body: &str) -> Option<String> {
    let start = body.find(LAST_MESSAGE)? + LAST_MESSAGE.len();
    let end = body[start..].find(LAST_MESSAGE_END)? + start;
    let words: Vec<&str> = body[start..end]
        .lines()
        .map(|line| line.trim().trim_start_matches('>').trim())
        .filter(|line| !line.is_empty() && !line.starts_with("Last message from"))
        .collect();
    (!words.is_empty()).then(|| one_line(&words.join(" ")))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` cut to `limit` bytes at a character boundary, ending in "…" when cut.
fn cut(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    format!("{}…", &text[..text.floor_char_boundary(limit)])
}

/// The records as of `now`: a note made after it is left out, so an earlier `now` replays the
/// Summary as it stood then.
pub fn context(paths: &Paths, now: &Zoned, agent: &str, prompt: &str) -> Result<Context, String> {
    let fail = |error: jiff::Error| error.to_string();
    let today_start = now.start_of_day().map_err(fail)?;
    let week_start = today_start
        .checked_sub(jiff::Span::new().days(BACKGROUND_DAYS))
        .map_err(fail)?
        .timestamp();
    let today_start = today_start.timestamp();
    let found = Index::open_or_rebuild(paths, |index| index.since(week_start))
        .map_err(|error| error.to_string())?;
    let mut hash = blake3::Hasher::new();
    hash_field(&mut hash, agent.as_bytes());
    hash_field(&mut hash, prompt.as_bytes());

    // A session note is today's when it changed today, even if the session began earlier.
    let mut today = Vec::new();
    let mut earlier = Vec::new();
    for hit in found.value.into_iter().rev() {
        if !matches!(hit.kind, NoteKind::Scrap | NoteKind::AgentSession)
            || at(&hit) > now.timestamp()
        {
            continue;
        }
        hash_note(&mut hash, &hit);
        if at(&hit) >= today_start {
            today.push(hit);
        } else {
            earlier.push(hit);
        }
    }
    today.sort_by_key(at);
    earlier.sort_by_key(at);
    let day = |hit: &Hit| at(hit).to_zoned(now.time_zone().clone()).date();
    let last_day = earlier
        .iter()
        .rev()
        .find(|hit| hit.kind == NoteKind::Scrap)
        .map(day);
    let (last, background) = earlier
        .into_iter()
        .partition(|hit| hit.kind == NoteKind::Scrap && Some(day(hit)) == last_day);

    Ok(Context {
        digest: hash.finalize().to_hex().to_string(),
        today,
        last,
        background,
        now: now.clone(),
    })
}

fn hash_note(hash: &mut blake3::Hasher, hit: &Hit) {
    if let Some(id) = hit.id {
        hash_field(hash, id.to_string().as_bytes());
    } else {
        hash_field(hash, hit.path.as_os_str().as_encoded_bytes());
    }
    hash_field(hash, &hit.modified.as_nanosecond().to_le_bytes());
}

fn hash_field(hash: &mut blake3::Hasher, bytes: &[u8]) {
    hash.update(&bytes.len().to_le_bytes());
    hash.update(bytes);
}

#[cfg(test)]
#[path = "context_tests.rs"]
mod tests;
