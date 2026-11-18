//! What the Today summary's agent reads: today in full, and the week before it as background, so
//! the agent can tie a capture to the coding session doing that work and to what came before.
//!
//! Today holds each capture with its time, and each agent session note touched today as its
//! headline (title, tool, project, branch) and the start of the agent's last message. The
//! background holds one short line for each capture and session note of the last seven days.
//! The live session states close the bundle.

use sigil_agents::LiveStore;
use sigil_core::{NoteKind, Paths, frontmatter};
use sigil_hooks::overview::Zoned;
use sigil_index::{Hit, Index};

use super::today::read;

/// Days before today that the background covers.
pub const BACKGROUND_DAYS: i64 = 7;
const MAX_TODAY: usize = 32_000;
const MAX_BACKGROUND: usize = 12_000;
const MAX_STATES: usize = 4_000;
const MAX_NOTE: usize = 6_000;
/// How much of an agent's last message today's section keeps.
const MAX_EXCERPT: usize = 600;
/// How long one background line may be.
const MAX_BACKGROUND_LINE: usize = 200;

const LAST_MESSAGE: &str = "<!-- sigil:last-message -->";
const LAST_MESSAGE_END: &str = "<!-- /sigil:last-message -->";

pub struct Context {
    pub digest: String,
    today: Vec<Hit>,
    background: Vec<Hit>,
    states: String,
    now: Zoned,
}

impl Context {
    pub fn is_empty(&self) -> bool {
        self.today.is_empty() && self.states.is_empty()
    }

    pub fn prompt(&self, template: &str) -> String {
        let mut today = String::new();
        for hit in &self.today {
            if let Some(record) = self.record(hit, true) {
                push_record(&mut today, &record, MAX_TODAY);
            }
        }
        // Newest first while the budget lasts, then put back in order.
        let mut kept = Vec::new();
        let mut used = 0;
        for hit in self.background.iter().rev() {
            let Some(record) = self.record(hit, false) else {
                continue;
            };
            used += record.len() + 3;
            if used > MAX_BACKGROUND {
                break;
            }
            kept.push(record);
        }
        let mut background = String::new();
        for record in kept.iter().rev() {
            push_record(&mut background, record, usize::MAX);
        }
        format!(
            "{template}\n\n# Today, oldest first\n{today}\n# The {BACKGROUND_DAYS} days before, oldest first\n{background}\n# Coding agents now\n{}",
            self.states
        )
    }

    /// One note as the agent reads it, or `None` for a note that cannot be read.
    fn record(&self, hit: &Hit, full: bool) -> Option<String> {
        let text = read(&hit.path, MAX_NOTE).ok()?;
        let parsed = frontmatter::parse(&hit.path, &text).ok();
        let body = parsed.as_ref().map_or(text.as_str(), |note| note.body());
        let zone = self.now.time_zone().clone();
        let (at, what) = match hit.kind {
            NoteKind::AgentSession => (hit.modified, session(body, full)),
            _ => (hit.created, one_line(body)),
        };
        let local = at.to_zoned(zone);
        let when = if full {
            format!("{:02}:{:02}", local.hour(), local.minute())
        } else {
            local.strftime("%a %-d %b %H:%M").to_string()
        };
        let label = match hit.kind {
            NoteKind::AgentSession => "agent session",
            _ => "captured",
        };
        let record = format!("{when} {label}: {what}");
        Some(if full {
            record
        } else {
            cut(&record, MAX_BACKGROUND_LINE)
        })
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

pub fn context(paths: &Paths, now: &Zoned, agent: &str, prompt: &str) -> Result<Context, String> {
    let fail = |error: jiff::Error| error.to_string();
    let today_start = now.start_of_day().map_err(fail)?;
    let end = now.end_of_day().map_err(fail)?.timestamp();
    let week_start = today_start
        .checked_sub(jiff::Span::new().days(BACKGROUND_DAYS))
        .map_err(fail)?
        .timestamp();
    let today_start = today_start.timestamp();
    let found = Index::open_or_rebuild(paths, |index| index.since(week_start))
        .map_err(|error| error.to_string())?;
    let mut hash = blake3::Hasher::new();
    // Bumped when the Summary keeps its lines differently, so a cache written the old way is
    // asked for again. 2: lines up to 240 characters, no longer cut at 120.
    hash_field(&mut hash, b"summary-lines-2");
    hash_field(&mut hash, agent.as_bytes());
    hash_field(&mut hash, prompt.as_bytes());

    // A session note is today's when it changed today, even if the session began earlier.
    let mut today = Vec::new();
    let mut background = Vec::new();
    for hit in found.value.into_iter().rev() {
        let at = match hit.kind {
            NoteKind::Scrap => hit.created,
            NoteKind::AgentSession => hit.modified,
            _ => continue,
        };
        if at > end {
            continue;
        }
        hash_note(&mut hash, &hit);
        if at >= today_start {
            today.push(hit);
        } else {
            background.push(hit);
        }
    }
    let at = |hit: &Hit| match hit.kind {
        NoteKind::AgentSession => hit.modified,
        _ => hit.created,
    };
    today.sort_by_key(at);
    background.sort_by_key(at);

    let mut states = String::new();
    let loaded = LiveStore::new(paths).load(now.timestamp())?;
    for live in loaded
        .sessions
        .into_iter()
        .filter(|live| live.last_event >= today_start && live.last_event <= end)
    {
        let entry = format!(
            "{} in {} is {}",
            live.tool.as_str(),
            live.project(),
            live.state
        );
        hash_field(&mut hash, live.session.as_str().as_bytes());
        hash_field(&mut hash, entry.as_bytes());
        hash_field(&mut hash, &live.last_event.as_nanosecond().to_le_bytes());
        push_record(&mut states, &entry, MAX_STATES);
    }

    Ok(Context {
        digest: hash.finalize().to_hex().to_string(),
        today,
        background,
        states,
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

fn push_record(out: &mut String, text: &str, limit: usize) {
    let remaining = limit.saturating_sub(out.len());
    let text = text.trim();
    if remaining > 3 && !text.is_empty() {
        let end = text.floor_char_boundary(text.len().min(remaining - 3));
        out.push_str("- ");
        out.push_str(&text[..end]);
        out.push('\n');
    }
}

#[cfg(test)]
#[path = "context_tests.rs"]
mod tests;
