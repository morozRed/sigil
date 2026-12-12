use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_yaml_ng::{Mapping, Value};

use crate::error::{Error, Result};
use crate::note::{CaptureContext, Draft, Intent, Note, NoteId, NoteKind, SCHEMA, Source, Tag};

#[derive(Debug, PartialEq)]
pub enum Parsed {
    Note(Box<Note>),
    Newer {
        schema: u32,
        frontmatter: Mapping,
        body: String,
    },
    Bare {
        body: String,
    },
}

impl Parsed {
    pub fn body(&self) -> &str {
        match self {
            Parsed::Note(note) => &note.body,
            Parsed::Newer { body, .. } | Parsed::Bare { body } => body,
        }
    }

    pub fn id(&self) -> Option<NoteId> {
        match self {
            Parsed::Note(note) => Some(note.id),
            Parsed::Newer { frontmatter, .. } => frontmatter.get("id")?.as_str()?.parse().ok(),
            Parsed::Bare { .. } => None,
        }
    }

    pub fn warning(&self, path: &Path) -> Option<String> {
        match self {
            Parsed::Note(_) => None,
            Parsed::Newer { schema, .. } => Some(format!(
                "{} has frontmatter schema {schema}, newer than this Sigil's {SCHEMA}, so Sigil reads it but never rewrites it",
                path.display()
            )),
            Parsed::Bare { .. } => Some(format!(
                "{} has no frontmatter, so it reads as plain Markdown",
                path.display()
            )),
        }
    }
}

const KNOWN: [&str; 8] = [
    "schema", "id", "created", "kind", "intent", "source", "tags", "context",
];

#[derive(Serialize, Deserialize)]
struct Head {
    schema: u32,
    id: NoteId,
    created: Timestamp,
    kind: NoteKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    intent: Option<Intent>,
    source: Source,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<Tag>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context: Option<CaptureContext>,
}

pub fn render(note: &Note) -> String {
    let head = Head {
        schema: SCHEMA,
        id: note.id,
        created: note.created,
        kind: note.kind,
        intent: note.intent,
        source: note.source.clone(),
        tags: note.tags.clone(),
        context: note.context.clone(),
    };
    let Value::Mapping(mut map) = serde_yaml_ng::to_value(head).expect("plain data") else {
        unreachable!("a struct serializes to a mapping")
    };
    for (key, value) in &note.extra {
        if !map.contains_key(key) {
            map.insert(key.clone(), value.clone());
        }
    }
    join(&map, &note.body)
}

pub fn parse(path: &Path, text: &str) -> Result<Parsed> {
    let bad = |reason: String| Error::Note {
        path: path.to_owned(),
        reason,
    };
    let Some((yaml, body)) = split(text).map_err(bad)? else {
        return Ok(Parsed::Bare {
            body: text.to_owned(),
        });
    };
    let map = mapping(yaml).map_err(bad)?;
    let schema = match map.get("schema") {
        None => SCHEMA,
        Some(value) => serde_yaml_ng::from_value::<u32>(value.clone())
            .ok()
            .filter(|&schema| schema > 0)
            .ok_or_else(|| bad(format!("schema {value:?} is not a positive integer")))?,
    };
    if schema > SCHEMA {
        return Ok(Parsed::Newer {
            schema,
            frontmatter: map,
            body: body.to_owned(),
        });
    }
    let (mut known, mut extra) = (Mapping::new(), Mapping::new());
    for (key, value) in map {
        let into = match key.as_str() {
            Some(name) if KNOWN.contains(&name) => &mut known,
            _ => &mut extra,
        };
        into.insert(key, value);
    }
    known.insert("schema".into(), schema.into());
    let head: Head =
        serde_yaml_ng::from_value(Value::Mapping(known)).map_err(|e| bad(e.to_string()))?;
    Ok(Parsed::Note(Box::new(Note {
        id: head.id,
        kind: head.kind,
        intent: head.intent,
        created: head.created,
        tags: head.tags,
        source: head.source,
        context: head.context,
        extra,
        body: body.to_owned(),
    })))
}

#[derive(Serialize, Deserialize)]
struct DraftHead {
    id: NoteId,
    #[serde(default)]
    revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<NoteId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    continues: Option<NoteId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context: Option<CaptureContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    intent: Option<Intent>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<Tag>,
}

/// A live draft has no `note`. A pending commit names the note id it chose.
pub(crate) fn render_draft(draft: &Draft, note: Option<NoteId>) -> String {
    let head = DraftHead {
        id: draft.id,
        revision: draft.revision,
        continues: draft.continues,
        note,
        context: draft.context.clone(),
        intent: draft.intent,
        tags: draft.tags.clone(),
    };
    let Value::Mapping(map) = serde_yaml_ng::to_value(head).expect("plain data") else {
        unreachable!("a struct serializes to a mapping")
    };
    join(&map, &draft.text)
}

pub(crate) fn parse_draft(path: &Path, text: &str) -> Result<(Draft, Option<NoteId>)> {
    let bad = |reason: String| Error::Note {
        path: path.to_owned(),
        reason,
    };
    let (yaml, body) = split(text)
        .map_err(bad)?
        .ok_or_else(|| bad("a draft starts with frontmatter".into()))?;
    let head: DraftHead = serde_yaml_ng::from_value(Value::Mapping(mapping(yaml).map_err(bad)?))
        .map_err(|e| bad(e.to_string()))?;
    let draft = Draft {
        id: head.id,
        revision: head.revision,
        continues: head.continues,
        text: body.to_owned(),
        context: head.context,
        intent: head.intent,
        tags: head.tags,
    };
    Ok((draft, head.note))
}

fn join(head: &Mapping, body: &str) -> String {
    let yaml = serde_yaml_ng::to_string(head).expect("a mapping serializes");
    format!("---\n{yaml}---\n{body}")
}

fn mapping(yaml: &str) -> Result<Mapping, String> {
    if yaml.trim().is_empty() {
        return Ok(Mapping::new());
    }
    serde_yaml_ng::from_str(yaml).map_err(|e| format!("frontmatter is not a YAML mapping: {e}"))
}

/// The first `---` line after the opening one closes the frontmatter. Sigil's YAML never holds
/// such a line, since block strings are indented, so everything after it is body, `---` or not.
pub fn split(text: &str) -> Result<Option<(&str, &str)>, String> {
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return Ok(None);
    };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end_matches(['\n', '\r']) == "---" {
            return Ok(Some((&rest[..at], &rest[at + line.len()..])));
        }
        at += line.len();
    }
    Err("the frontmatter opened with `---` never closes".into())
}

#[cfg(test)]
#[path = "frontmatter_tests.rs"]
mod tests;
