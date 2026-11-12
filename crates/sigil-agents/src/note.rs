//! Edits an existing note by text, never by re-rendering, because `serde_yaml_ng` drops
//! comments and rewrites scalars such as `1.10` to `1.1`.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde_yaml_ng::{Mapping, Value};
use sigil_core::frontmatter::{self, Parsed};
use sigil_core::writer::{Mode, create_dirs_synced, write_atomic};
use sigil_core::{AgentTool, Note, NoteId, NoteKind, Paths, Source, Store};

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

/// `known` says an earlier event of this session already wrote `live.note`, so a note missing
/// from its own path may have been moved.
pub fn upsert(
    paths: &Paths,
    live: &LiveSession,
    known: bool,
    transcript: Option<&Path>,
    tail: Option<Tail>,
) -> Result<NoteId, String> {
    let notes = &paths.notes;
    let (path, old) = locate(paths, live, known)?;
    let (old, id) = match old {
        Some(text) => {
            let id = existing_id(&path, &text)?;
            (Some(text), id)
        }
        None => (None, live.note),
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

/// Walks `notes/` only for a known session, because a new session's id is on no note yet and
/// the walk reads every note.
fn locate(
    paths: &Paths,
    live: &LiveSession,
    known: bool,
) -> Result<(PathBuf, Option<String>), String> {
    let own = path(&paths.notes, live);
    let read = |path: &Path| {
        std::fs::read_to_string(path).map_err(|e| (e.kind(), format!("{}: {e}", path.display())))
    };
    match read(&own) {
        Ok(text) => return Ok((own, Some(text))),
        Err((ErrorKind::NotFound, _)) if known => {}
        Err((ErrorKind::NotFound, _)) => return Ok((own, None)),
        Err((_, reason)) => return Err(reason),
    }
    match Store::new(paths.clone()).find(live.note) {
        Ok(moved) => {
            let text = read(&moved).map_err(|(_, reason)| reason)?;
            Ok((moved, Some(text)))
        }
        Err(sigil_core::Error::NotFound { .. }) => Ok((own, None)),
        Err(e) => Err(e.to_string()),
    }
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
    let branch = live
        .branch
        .as_ref()
        .map(|branch| format!(" ({branch})"))
        .unwrap_or_default();
    let header = format!(
        "{} session in {}{branch}\n",
        live.tool.as_str(),
        live.project()
    );
    let mut note = Note::with_id(
        live.note,
        header,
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
        Tail::NoText => return None,
    };
    Some(format!("{OPEN}\n{inner}{CLOSE}\n"))
}

fn set_block(text: &str, block: &str) -> String {
    match managed_span(text) {
        Some((open, end)) => {
            let after = text[end..].strip_prefix('\n').unwrap_or(&text[end..]);
            format!("{}{block}{after}", &text[..open])
        }
        None if text.is_empty() || text.ends_with("---\n") => format!("{text}{block}"),
        None if text.ends_with('\n') => format!("{text}\n{block}"),
        None => format!("{text}\n\n{block}"),
    }
}

/// The first opening marker that a closing marker follows with no other opening marker between them.
/// An opening marker left without its closing one is user territory, so it never anchors a span.
fn managed_span(text: &str) -> Option<(usize, usize)> {
    let mut open = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        match line.trim_end_matches(['\n', '\r']) {
            OPEN => open = Some(at),
            CLOSE if open.is_some() => return Some((open?, at + CLOSE.len())),
            _ => {}
        }
        at += line.len();
    }
    None
}
