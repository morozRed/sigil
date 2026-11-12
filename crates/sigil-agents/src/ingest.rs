use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use jiff::Timestamp;
use sigil_core::{AgentTool, NoteId, Paths};

use crate::event::AgentEvent;
use crate::live::{LiveSession, LiveStore};
use crate::note;
use crate::transcript::{self, Tail};

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// The event left the state as it was, so nothing was written.
    Unchanged,
    Written {
        live: LiveSession,
        /// The live file was written, but the note failed for this reason.
        note_failed: Option<String>,
    },
}

/// Folds one hook payload into the session's live file, and keeps its note in step when the
/// session starts, finishes, or runs again after finishing.
pub fn ingest(
    paths: &Paths,
    tool: AgentTool,
    input: &[u8],
    now: Timestamp,
) -> Result<Outcome, String> {
    // Whole seconds, like a note's `created`, which a ULID's milliseconds truncate.
    let now = Timestamp::from_second(now.as_second()).unwrap_or(now);
    let event = AgentEvent::parse(tool, input, now).map_err(|dropped| dropped.to_string())?;
    let store = LiveStore::new(paths);
    let (mut live, note_due) = match store.get(tool, &event.session)? {
        Some(prev) => match prev.apply(&event) {
            None => return Ok(Outcome::Unchanged),
            Some(next) => {
                let due = prev.state.is_done() || next.state.is_done();
                (next, due)
            }
        },
        None => (
            LiveSession::start(&event, branch(&event.cwd), NoteId::generate()),
            true,
        ),
    };
    paths.ensure().map_err(|e| e.to_string())?;
    let mut note_failed = None;
    if note_due {
        let transcript = event.transcript.as_deref();
        let tail = live.state.is_done().then(|| match transcript {
            Some(path) => transcript::last_assistant_text(path),
            None => Tail::Missing,
        });
        match note::upsert(&paths.notes, &live, transcript, tail) {
            Ok(id) => live.note = id,
            Err(reason) => note_failed = Some(reason),
        }
    }
    store.put(&live)?;
    Ok(Outcome::Written { live, note_failed })
}

/// No hook payload carries the branch. A detached head or a folder outside git has none.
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

/// Appends one line to `state/logs/ingest.log` under `home`.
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
