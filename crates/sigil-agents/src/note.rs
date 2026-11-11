//! The `agent_session` note for one session. Sigil writes the whole note once, then changes it
//! by text: the `ended` line of the frontmatter and the block between its own markers in the
//! body. Everything else, the user's edits included, keeps its exact bytes (plan risk 22).

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde_yaml_ng::{Mapping, Value};
use sigil_core::frontmatter::{self, Parsed};
use sigil_core::writer::{Mode, create_dirs_synced, write_atomic};
use sigil_core::{AgentTool, Note, NoteId, NoteKind, Source};

use crate::live::LiveSession;
use crate::transcript::Tail;

const OPEN: &str = "<!-- sigil:last-message -->";
const CLOSE: &str = "<!-- /sigil:last-message -->";

pub fn path(notes: &Path, live: &LiveSession) -> PathBuf {
    notes
        .join("agents")
        .join(live.started.strftime("%Y/%m").to_string())
        .join(format!("{}.md", live.session))
}

/// Makes the note match the session and returns its id, which is the id already on disk when
/// the note exists. `tail` is `Some` on a done event.
pub fn upsert(
    notes: &Path,
    live: &LiveSession,
    transcript: Option<&Path>,
    tail: Option<Tail>,
) -> Result<NoteId, String> {
    let path = path(notes, live);
    let (old, id) = match std::fs::read_to_string(&path) {
        Ok(text) => {
            let id = existing_id(&path, &text)?;
            (Some(text), id)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => (None, live.note),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let base = old.clone().unwrap_or_else(|| fresh(live, transcript));
    let ended = live.state.is_done().then(|| live.since.to_string());
    let mut text = set_key(&base, "ended", ended.as_deref())
        .ok_or_else(|| format!("{} has no frontmatter Sigil can edit", path.display()))?;
    if let Some(block) = tail.and_then(|tail| block(live.tool, transcript, tail)) {
        text = set_block(&text, &block);
    }
    if old.as_deref() != Some(text.as_str()) {
        let dir = path.parent().expect("a note has a folder");
        create_dirs_synced(notes, dir).map_err(|e| e.to_string())?;
        write_atomic(&path, text.as_bytes(), Mode::Replace).map_err(|e| e.to_string())?;
    }
    Ok(id)
}

fn existing_id(path: &Path, text: &str) -> Result<NoteId, String> {
    match frontmatter::parse(path, text).map_err(|e| e.to_string())? {
        Parsed::Note(note) => Ok(note.id),
        other => Err(other
            .warning(path)
            .unwrap_or_else(|| format!("{} is not a note", path.display()))),
    }
}

fn fresh(live: &LiveSession, transcript: Option<&Path>) -> String {
    let mut note = Note::with_id(
        live.note,
        "",
        Source::Ingest {
            tool: live.tool,
            session: live.session.clone(),
        },
    );
    note.kind = NoteKind::AgentSession;
    let mut extra = Mapping::new();
    let mut put = |key: &str, value: String| extra.insert(key.into(), Value::String(value));
    put("cwd", live.cwd.display().to_string());
    if let Some(branch) = &live.branch {
        put("branch", branch.clone());
    }
    put("started", live.started.to_string());
    if let Some(transcript) = transcript {
        put("transcript", transcript.display().to_string());
    }
    note.extra = extra;
    frontmatter::render(&note)
}

/// Replaces the frontmatter line that starts with `key:`, or adds one before the closing
/// `---`, or removes it when `value` is `None`. `None` when the text has no frontmatter.
fn set_key(text: &str, key: &str, value: Option<&str>) -> Option<String> {
    let yaml_start = "---\n".len();
    let rest = text.strip_prefix("---\n")?;
    let mut lines: Vec<&str> = Vec::new();
    let mut close = None;
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end_matches(['\n', '\r']) == "---" {
            close = Some(yaml_start + at);
            break;
        }
        lines.push(line);
        at += line.len();
    }
    let close = close?;
    let prefix = format!("{key}:");
    let found = lines.iter().position(|line| line.starts_with(&prefix));
    let rendered = value.map(|value| {
        let mut map = Mapping::new();
        map.insert(key.into(), Value::String(value.to_owned()));
        serde_yaml_ng::to_string(&map).expect("a mapping serializes")
    });
    let mut yaml = lines;
    match (found, rendered.as_deref()) {
        (Some(i), Some(line)) => yaml[i] = line,
        (Some(i), None) => {
            yaml.remove(i);
        }
        (None, Some(line)) => yaml.push(line),
        (None, None) => {}
    }
    Some(format!("---\n{}{}", yaml.concat(), &text[close..]))
}

fn block(tool: AgentTool, transcript: Option<&Path>, tail: Tail) -> Option<String> {
    let inner = match tail {
        Tail::Message(message) => {
            let quoted: String = message
                .lines()
                .map(|line| match line {
                    "" => ">\n".to_owned(),
                    line => format!("> {line}\n"),
                })
                .collect();
            let name = match tool {
                AgentTool::ClaudeCode => "Claude Code",
                AgentTool::Codex => "Codex",
            };
            format!("Last message from {name}, copied from its transcript:\n\n{quoted}")
        }
        Tail::Missing => match transcript {
            Some(path) => format!("The transcript was missing at `{}`.\n", path.display()),
            None => "The agent named no transcript, so it was missing.\n".to_owned(),
        },
        Tail::Unparsed => return None,
    };
    Some(format!("{OPEN}\n{inner}{CLOSE}\n"))
}

/// Replaces Sigil's block, markers included, or appends one when the user removed it.
fn set_block(text: &str, block: &str) -> String {
    let span = line_at(text, OPEN, 0)
        .and_then(|open| Some((open, line_at(text, CLOSE, open)?)))
        .map(|(open, close)| (open, close + CLOSE.len()));
    match span {
        Some((open, end)) => {
            let after = text[end..].strip_prefix('\n').unwrap_or(&text[end..]);
            format!("{}{block}{after}", &text[..open])
        }
        None if text.is_empty() || text.ends_with("---\n") => format!("{text}{block}"),
        None if text.ends_with('\n') => format!("{text}\n{block}"),
        None => format!("{text}\n\n{block}"),
    }
}

/// The byte offset of the first whole line equal to `line` at or after `from`, a line start.
fn line_at(text: &str, line: &str, from: usize) -> Option<usize> {
    let mut at = from;
    for candidate in text[from..].split_inclusive('\n') {
        if candidate.trim_end_matches(['\n', '\r']) == line {
            return Some(at);
        }
        at += candidate.len();
    }
    None
}
