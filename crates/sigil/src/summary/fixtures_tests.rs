//! Invented notes for the Summary's tests: a temporary home, captures, edits and sessions.

use std::fs::File;
use std::path::{Path, PathBuf};

use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use sigil_core::{Config, Note, NoteId, NoteKind, Paths, Source, frontmatter};

use super::reply::{Delta, NewNote, Seen, Standing};
use super::state::{Author, NoteKey, NoteRef, State};
use super::view::Published;

/// A capture known only by its file name, made at `at`.
pub fn note(name: &str, at: &str) -> NoteRef {
    NoteRef {
        key: NoteKey::Path(format!("{name}.md").into()),
        at: at.parse().unwrap(),
        author: Author::User,
    }
}

/// An agent session note known only by its file name, changed at `at`.
pub fn session_note(name: &str, at: &str) -> NoteRef {
    NoteRef {
        author: Author::Agent,
        ..note(name, at)
    }
}

/// `notes` as a batch shows them, each new at the time it was made.
pub fn new_notes(notes: &[NoteRef]) -> Vec<NewNote> {
    notes
        .iter()
        .map(|cite| NewNote {
            cite: cite.clone(),
            stamp: cite.at,
            parent_threads: None,
            closes: None,
        })
        .collect()
}

/// Applies `reply` as the agent's answer to a batch of `notes`, with every thread shown.
pub fn reduce(state: &mut State, reply: &str, notes: &[NoteRef]) {
    let through = notes.iter().map(|n| n.at).max().unwrap();
    let seen = Seen {
        streams: state
            .streams()
            .iter()
            .map(|stream| (stream.id, stream.name.as_str().to_owned()))
            .collect(),
        threads: state
            .threads()
            .iter()
            .map(|thread| (thread.id, Standing::of(thread)))
            .collect(),
        notes: new_notes(notes),
        zone: TimeZone::UTC,
        day: through.to_zoned(TimeZone::UTC).date(),
    };
    let delta = Delta::parse(reply, &seen).unwrap();
    assert!(delta.dropped.is_empty(), "{:?}", delta.dropped);
    state.apply(delta, through);
}

pub struct Home {
    _dir: tempfile::TempDir,
    pub paths: Paths,
}

pub fn home() -> Home {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().into(), &Config::default());
    paths.ensure().unwrap();
    Home { _dir: dir, paths }
}

pub fn zoned(text: &str) -> Zoned {
    format!("{text}[UTC]").parse().unwrap()
}

pub fn id(n: u32) -> NoteId {
    format!("01KA{n:022}").parse().unwrap()
}

/// Writes note `n` and sets its file's mtime to `at`, as if it had been written then.
fn write(paths: &Paths, n: u32, kind: NoteKind, created: &str, body: &str, at: &str) -> PathBuf {
    let mut note = Note::with_id(id(n), body, Source::Cli);
    note.kind = kind;
    note.created = created.parse().unwrap();
    let path = paths.inbox().join(format!("{}.md", id(n)));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, frontmatter::render(&note)).unwrap();
    touch(&path, at);
    path
}

pub fn capture(paths: &Paths, n: u32, created: &str, body: &str) -> PathBuf {
    write(paths, n, NoteKind::Scrap, created, body, created)
}

/// An agent session note, which counts by when its file last changed.
pub fn session(paths: &Paths, n: u32, modified: &str, body: &str) -> PathBuf {
    write(paths, n, NoteKind::AgentSession, modified, body, modified)
}

/// Rewrites a capture with a new body and an `edited` time, through the store the Notes tab uses.
pub fn edit(paths: &Paths, path: &Path, edited: &str, body: &str) {
    sigil_core::Store::new(paths.clone())
        .edit_body(path, body, edited.parse().unwrap())
        .unwrap();
    touch(path, edited);
}

pub fn touch(path: &Path, at: &str) {
    let at: Timestamp = at.parse().unwrap();
    let file = File::options().write(true).open(path).unwrap();
    file.set_modified(std::time::SystemTime::from(at)).unwrap();
}

/// What the Summary shows at `now` once `reply` answers one batch of `notes`.
pub fn published(reply: &str, notes: &[NoteRef], now: &str) -> Published {
    let mut state = State::default();
    reduce(&mut state, reply, notes);
    Published::of(&state, &zoned(now), &[])
}
