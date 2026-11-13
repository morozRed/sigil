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

fn month(notes: &Path, live: &LiveSession) -> PathBuf {
    notes
        .join("agents")
        .join(live.started.strftime("%Y/%m").to_string())
}

pub fn path(notes: &Path, live: &LiveSession) -> PathBuf {
    month(notes, live).join(format!("{}.md", live.session))
}

/// The provider-specific location also gives panel selections a stable identity when the note
/// is missing or has moved.
pub fn session_note_path(paths: &Paths, live: &LiveSession) -> PathBuf {
    month(&paths.notes, live)
        .join(live.tool.as_str())
        .join(format!("{}.md", live.session))
}

struct Existing {
    path: PathBuf,
    text: String,
    id: NoteId,
}

enum Lookup {
    Existing(Existing),
    Missing,
    ReusedId,
}

/// Checks a panel cache entry before reusing it, since a different note can take its old path.
pub fn session_note_matches(path: &Path, live: &LiveSession) -> bool {
    matches!(
        read_owned(path.to_path_buf(), live, Some(live.note)),
        Ok(Some(_))
    )
}

/// Finds the recorded note. The panel can defer the full walk after a recent miss.
pub fn find_session_note(
    paths: &Paths,
    live: &LiveSession,
    walk: bool,
) -> Result<Option<PathBuf>, String> {
    match locate(paths, live, Some(live.note), walk)? {
        Lookup::Existing(note) => Ok(Some(note.path)),
        Lookup::Missing | Lookup::ReusedId => Ok(None),
    }
}

pub fn upsert(
    paths: &Paths,
    live: &LiveSession,
    known: bool,
    transcript: Option<&Path>,
    tail: Option<Tail>,
) -> Result<NoteId, String> {
    let lookup = locate(paths, live, known.then_some(live.note), known)?;
    let (lookup, id) = match lookup {
        Lookup::ReusedId => (locate(paths, live, None, false)?, NoteId::generate()),
        other => (other, live.note),
    };
    let ended = live.state.is_done().then(|| live.since.to_string());
    let update = |path: &Path, base: &str| -> Result<String, String> {
        let mut text = set_ended(base, ended.as_deref())
            .ok_or_else(|| format!("{} has no frontmatter Sigil can edit", path.display()))?;
        if let Some(block) = tail
            .as_ref()
            .and_then(|tail| block(live.tool, transcript, tail))
        {
            text = set_block(&text, &block);
        }
        Ok(text)
    };
    if let Lookup::Existing(existing) = lookup {
        let text = update(&existing.path, &existing.text)?;
        if text != existing.text {
            write_note(paths, &existing.path, &text, Mode::Replace).map_err(|e| e.to_string())?;
        }
        return Ok(existing.id);
    }

    let own = path(&paths.notes, live);
    let text = update(&own, &fresh(live, id, transcript))?;
    for candidate in [own, session_note_path(paths, live)] {
        match write_note(paths, &candidate, &text, Mode::CreateNew) {
            Err(sigil_core::Error::Io { source, .. })
                if source.kind() == ErrorKind::AlreadyExists => {}
            written => return written.map(|()| id).map_err(|e| e.to_string()),
        }
    }
    Err(format!(
        "both note paths for {} are already taken",
        live.session
    ))
}

fn write_note(paths: &Paths, path: &Path, text: &str, mode: Mode) -> sigil_core::Result<()> {
    let dir = path.parent().expect("a note has a folder");
    create_dirs_synced(&paths.notes, dir)?;
    write_atomic(path, text.as_bytes(), mode)
}

fn locate(
    paths: &Paths,
    live: &LiveSession,
    id: Option<NoteId>,
    walk: bool,
) -> Result<Lookup, String> {
    let mut uneditable = None;
    for candidate in [path(&paths.notes, live), session_note_path(paths, live)] {
        match read_owned(candidate, live, id) {
            Ok(Some(note)) => return Ok(Lookup::Existing(note)),
            Ok(None) => {}
            Err(reason) => {
                uneditable.get_or_insert(reason);
            }
        }
    }
    if walk && let Some(id) = id {
        match Store::new(paths.clone()).find(id) {
            Ok(moved) => {
                return Ok(match read_owned(moved, live, Some(id))? {
                    Some(note) => Lookup::Existing(note),
                    None => Lookup::ReusedId,
                });
            }
            Err(sigil_core::Error::NotFound { .. }) => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    uneditable.map_or(Ok(Lookup::Missing), Err)
}

fn read_owned(
    path: PathBuf,
    live: &LiveSession,
    id: Option<NoteId>,
) -> Result<Option<Existing>, String> {
    let error = |error: std::io::Error| format!("{}: {error}", path.display());
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if !meta.is_file() => return Ok(None),
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(error(e)),
    }
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(error(e)),
    };
    let parsed = frontmatter::parse(&path, &text).map_err(|e| e.to_string())?;
    let Parsed::Note(note) = parsed else {
        return Err(parsed
            .warning(&path)
            .unwrap_or_else(|| format!("{} is not a note", path.display())));
    };
    let owned = matches!(&note.source, Source::Ingest { tool, session }
        if *tool == live.tool && *session == live.session);
    Ok(
        (owned && id.is_none_or(|id| note.id == id)).then_some(Existing {
            path,
            text,
            id: note.id,
        }),
    )
}

fn fresh(live: &LiveSession, id: NoteId, transcript: Option<&Path>) -> String {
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
        id,
        header,
        Source::Ingest {
            tool: live.tool,
            session: live.session.clone(),
        },
    );
    note.kind = NoteKind::AgentSession;
    let mut extra = Mapping::new();
    let mut put = |key: &str, value: String| extra.insert(key.into(), Value::String(value));
    put("started", live.started.to_string());
    if let Some(transcript) = transcript {
        put("transcript", transcript.display().to_string());
    }
    note.extra = extra;
    note.set_agent_location(&live.cwd, live.branch.as_deref());
    frontmatter::render(&note)
}

fn set_ended(text: &str, value: Option<&str>) -> Option<String> {
    let (yaml, _) = frontmatter::split(text).ok()??;
    let newline = if text.starts_with("---\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let start = 3 + newline.len();
    let mut expected: Mapping = serde_yaml_ng::from_str(yaml).ok()?;
    if expected.get("ended").and_then(Value::as_str) == value
        && (value.is_some() || !expected.contains_key("ended"))
    {
        return Some(text.to_owned());
    }

    let indent = |line: &str| line.len() - line.trim_start_matches(' ').len();
    let mut lines: Vec<_> = yaml.split_inclusive('\n').collect();
    let top = lines
        .iter()
        .find(|line| {
            let line = line.trim();
            !line.is_empty() && !line.starts_with('#')
        })
        .map_or(0, |line| indent(line));
    let found = lines.iter().position(|line| {
        indent(line) == top
            && line
                .split_once(':')
                .is_some_and(|(key, _)| matches!(key.trim(), "ended" | "'ended'" | "\"ended\""))
    });
    let rendered = value.map(|value| format!("{}ended: {value}{newline}", " ".repeat(top)));
    match (found, rendered.as_deref()) {
        (Some(i), Some(line)) => lines[i] = line,
        (Some(i), None) => {
            lines.remove(i);
        }
        (None, Some(line)) => lines.push(line),
        (None, None) => {}
    }
    if let Some(value) = value {
        expected.insert("ended".into(), value.into());
    } else {
        expected.remove("ended");
    }
    let edited = lines.concat();
    let actual: Mapping = serde_yaml_ng::from_str(&edited).ok()?;
    // Unusual YAML layouts can make a local text edit ambiguous. Preserve the file unless
    // the edited frontmatter parses and changes only the field Sigil manages.
    (actual == expected)
        .then(|| format!("{}{edited}{}", &text[..start], &text[start + yaml.len()..]))
}

fn block(tool: AgentTool, transcript: Option<&Path>, tail: &Tail) -> Option<String> {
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
    let newline = if text.starts_with("---\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let block = block.replace('\n', newline);
    match managed_span(text) {
        Some((open, end)) => format!("{}{block}{}", &text[..open], &text[end..]),
        None if text.ends_with(&format!("---{newline}")) => format!("{text}{block}"),
        None if text.ends_with('\n') => format!("{text}{newline}{block}"),
        None => format!("{text}{newline}{newline}{block}"),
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
            CLOSE if open.is_some() => return Some((open?, at + line.len())),
            _ => {}
        }
        at += line.len();
    }
    None
}
