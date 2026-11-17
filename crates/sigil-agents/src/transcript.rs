use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::ops::ControlFlow;
use std::path::Path;

use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tail {
    Message(String),
    Missing,
    NoText,
}

const FIRST: u64 = 64 * 1024;
const LIMIT: u64 = 4 * 1024 * 1024;

/// How a backward scan ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scan {
    /// The visitor broke off.
    Stopped,
    /// Every line up to the window limit was visited.
    Exhausted,
    Missing,
    Unreadable,
}

/// Visits the lines of a file newest first, over a window at the end that starts at 64 KiB and
/// grows fourfold up to `max_window` while the visitor goes on. A growing window visits its
/// newest lines again, so a visitor must treat a line the same each time. The first line of a
/// window that starts mid-file is cut, so it is skipped.
pub(crate) fn scan_back(
    path: &Path,
    max_window: u64,
    mut visit: impl FnMut(&str) -> ControlFlow<()>,
) -> Scan {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Scan::Missing,
        Err(_) => return Scan::Unreadable,
    };
    let Ok(len) = file.metadata().map(|m| m.len()) else {
        return Scan::Unreadable;
    };
    let mut window = FIRST.min(max_window);
    loop {
        let start = len.saturating_sub(window);
        let mut bytes = Vec::new();
        let read = file
            .seek(SeekFrom::Start(start))
            .and_then(|_| file.by_ref().take(window).read_to_end(&mut bytes));
        if read.is_err() {
            return Scan::Unreadable;
        }
        let text = String::from_utf8_lossy(&bytes);
        let mut lines = text.lines();
        if start > 0 {
            lines.next();
        }
        if lines.rev().any(|line| visit(line).is_break()) {
            return Scan::Stopped;
        }
        if start == 0 || window >= max_window {
            return Scan::Exhausted;
        }
        window = (window * 4).min(max_window);
    }
}

pub fn last_assistant_text(path: &Path) -> Tail {
    let mut found = None;
    let scan = scan_back(path, LIMIT, |line| match assistant_text(line) {
        Some(message) => {
            found = Some(message);
            ControlFlow::Break(())
        }
        None => ControlFlow::Continue(()),
    });
    match (found, scan) {
        (Some(message), _) => Tail::Message(message),
        (None, Scan::Missing) => Tail::Missing,
        (None, _) => Tail::NoText,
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
