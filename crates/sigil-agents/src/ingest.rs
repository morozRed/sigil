use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use jiff::Timestamp;
use sigil_core::{AgentTool, NoteId, Paths};

use crate::detail::Excerpt;
use crate::event::{AgentEvent, EventKind};
use crate::live::{LiveSession, LiveStore};
use crate::note;
use crate::title;
use crate::transcript::{self, Tail};

// One outcome is returned per hook, so boxing the session would only break callers' patterns.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Unchanged,
    Written {
        live: LiveSession,
        note_failed: Option<String>,
    },
}

pub fn ingest(
    paths: &Paths,
    tool: AgentTool,
    input: &[u8],
    now: Timestamp,
) -> Result<Outcome, String> {
    let now = Timestamp::from_second(now.as_second()).unwrap_or(now);
    let event = AgentEvent::parse(tool, input, now).map_err(|dropped| dropped.to_string())?;
    let store = LiveStore::new(paths);
    let _lock = store.lock(tool, &event.session)?;
    let (mut live, note_due, known) = match store.get(tool, &event.session)? {
        Some(prev) => {
            let prev = prev.expire_stale(event.at);
            match prev.apply(&event) {
                None => return Ok(Outcome::Unchanged),
                Some(next) => {
                    let due = prev.state.is_done() || next.state.is_done();
                    (next, due, true)
                }
            }
        }
        None => (
            LiveSession::start(&event, branch(&event.cwd), NoteId::generate()),
            true,
            false,
        ),
    };
    // Past the `Unchanged` return, so the hot path reads no file for a title.
    let previous_title = live.detail.title.clone();
    let title = title::read(tool, &event.session, event.transcript.as_deref())
        .filter(|title| Some(title) != previous_title.as_ref());
    let note_due = note_due || title.is_some();
    if title.is_some() {
        live.detail.title = title;
    }
    paths.ensure().map_err(|e| e.to_string())?;
    let mut note_failed = None;
    if note_due {
        let transcript = event.transcript.as_deref();
        let tail = live.state.is_done().then(|| match &event.kind {
            EventKind::TurnDone {
                reply: Some(reply), ..
            } if !reply.trim().is_empty() => Tail::Message(reply.trim().to_owned()),
            _ => match transcript {
                Some(path) => transcript::last_assistant_text(path),
                None => Tail::Missing,
            },
        });
        if let (Some(Tail::Message(message)), EventKind::TurnDone { reply, .. }) =
            (&tail, &event.kind)
            && reply.as_deref().and_then(Excerpt::new).is_none()
        {
            live.detail.reply = Excerpt::new(message).or(live.detail.reply.take());
        }
        match note::upsert(paths, &live, known, transcript, tail) {
            Ok(id) => live.note = id,
            Err(reason) => {
                // The title is recorded once a note carries it, so the next event tries again.
                live.detail.title = previous_title;
                note_failed = Some(reason);
            }
        }
    }
    store.put(&live)?;
    Ok(Outcome::Written { live, note_failed })
}

fn branch(cwd: &Path) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(["branch", "--show-current"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let name = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !name.is_empty()).then_some(name)
}

pub fn log(home: &Path, tool: &str, message: &str) -> std::io::Result<()> {
    let dir = home.join("state").join("logs");
    fs::create_dir_all(&dir)?;
    let line = format!(
        "{} {tool} {}\n",
        Timestamp::now(),
        message.replace('\n', " ")
    );
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("ingest.log"))?
        .write_all(line.as_bytes())
}

#[cfg(test)]
#[path = "ingest_tests.rs"]
mod tests;
