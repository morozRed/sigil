use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::Path;

use serde::Deserialize;

/// What the end of a transcript says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tail {
    Message(String),
    Missing,
    /// No assistant text in a format Sigil knows, so the note keeps metadata only.
    Unparsed,
}

/// The tail is read from the end in growing windows, so a long transcript costs no more than
/// its last few messages. A final message further back than `LIMIT` is not found.
const FIRST: u64 = 64 * 1024;
const LIMIT: u64 = 4 * 1024 * 1024;

pub fn last_assistant_text(path: &Path) -> Tail {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Tail::Missing,
        Err(_) => return Tail::Unparsed,
    };
    let Ok(len) = file.metadata().map(|m| m.len()) else {
        return Tail::Unparsed;
    };
    let mut window = FIRST;
    loop {
        let start = len.saturating_sub(window);
        let mut bytes = Vec::new();
        let read = file
            .seek(SeekFrom::Start(start))
            .and_then(|_| file.by_ref().take(window).read_to_end(&mut bytes));
        if read.is_err() {
            return Tail::Unparsed;
        }
        let text = String::from_utf8_lossy(&bytes);
        let mut lines = text.lines();
        if start > 0 {
            lines.next();
        }
        if let Some(message) = lines.rev().find_map(assistant_text) {
            return Tail::Message(message);
        }
        if start == 0 || window >= LIMIT {
            return Tail::Unparsed;
        }
        window *= 4;
    }
}

/// Claude Code writes `{"type":"assistant","message":{"role":"assistant","content":[{"type":
/// "text",...}]}}`. Codex writes `{"type":"response_item","payload":{"type":"message","role":
/// "assistant","content":[{"type":"output_text",...}]}}`.
#[derive(Deserialize)]
struct Line {
    message: Option<Message>,
    payload: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    role: Option<String>,
    content: Option<Content>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Parts(Vec<Part>),
}

#[derive(Deserialize)]
struct Part {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

fn assistant_text(line: &str) -> Option<String> {
    if !line.contains("\"assistant\"") {
        return None;
    }
    let line: Line = serde_json::from_str(line).ok()?;
    let message = line.message.or(line.payload)?;
    if message.role.as_deref() != Some("assistant") {
        return None;
    }
    let text = match message.content? {
        Content::Text(text) => text,
        Content::Parts(parts) => parts
            .into_iter()
            .filter(|part| part.kind == "text" || part.kind == "output_text")
            .filter_map(|part| part.text)
            .collect::<Vec<_>>()
            .join("\n\n"),
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
#[path = "transcript_tests.rs"]
mod tests;
