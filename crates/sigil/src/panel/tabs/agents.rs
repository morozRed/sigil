//! The Agents tab: the Claude Code and Codex sessions SG-07 tracks, waiting ones first. The live
//! files are read and every line formatted off the UI thread, so the view only draws strings that
//! are already built and a key frame never pays for a session.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::Latest;
use sigil_agents::{
    LiveSession, LiveStore, Loaded, Timestamp, find_session_note, session_note_matches,
    session_note_path,
};
use sigil_core::{NoteId, Paths};

use super::agent_card::{self, Card};
use crate::summary::Line;

/// How often the open tab rereads the live files, so the elapsed minutes advance.
pub const REFRESH: Duration = Duration::from_secs(1);

/// How long a session whose note is on no path stays unsearched, so one that never got a note
/// costs a walk of `notes/` once in this long and not once a read.
const MISS_RETRY: Duration = Duration::from_secs(30);

/// One session, cut to what the row draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// A stable row identity, even if the session note is missing or moved.
    pub path: PathBuf,
    pub target: Option<PathBuf>,
    /// The session's identity with slashes swapped out, because a `/` in an element key reads as
    /// a key path.
    pub key: String,
    /// Every word the row draws.
    pub card: Card,
}

/// Everything one read of the live folder produced.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub label: String,
    /// The Summary view's lines, worded on the worker with the rows.
    pub summary: Vec<Line>,
    pub rows: Vec<Row>,
    /// Live files that did not parse, for the log.
    pub damaged: Vec<String>,
}

#[derive(Default)]
pub struct Agents {
    pub rows: Vec<Row>,
    pub label: String,
    pub summary: Vec<Line>,
    /// A read has landed since the process started, so an empty `rows` means no sessions.
    pub loaded: bool,
    /// Counts the lists that changed, so the virtual list rebuilds rows whose keys did not.
    pub generation: u64,
    /// Counts the reads that landed, changed or not.
    pub reads: u64,
    latest: Latest<Snapshot>,
    reader: Arc<Reader>,
    paths: Option<Paths>,
    /// The next reread while the tab shows. `None` while it does not.
    tick: Option<Instant>,
    reported: Vec<String>,
}

impl Agents {
    pub fn set_waker(&self, waker: rune::Waker) {
        self.latest.set_waker(waker);
    }

    pub fn attach(&mut self, paths: Paths) {
        self.paths = Some(paths);
    }

    /// Reads the live folder off the UI thread. A newer request supersedes this one, and a read
    /// that fails keeps the list on screen.
    pub fn request(&self) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let reader = Arc::clone(&self.reader);
        self.latest.request_opt(paths, move |paths| {
            let now = Timestamp::now();
            match LiveStore::new(&paths).recent(now) {
                Ok(loaded) => {
                    reader.read_ok();
                    Some(snapshot(loaded, &paths, now, &reader))
                }
                Err(error) => {
                    reader.read_failed(&error.to_string());
                    None
                }
            }
        });
    }

    /// Lands the newest read. True when the list on screen changed, so a read that found the
    /// same sessions in the same words costs the view nothing.
    pub fn take(&mut self) -> bool {
        let Some(fresh) = self.latest.take() else {
            return false;
        };
        if fresh.damaged != self.reported {
            for file in &fresh.damaged {
                eprintln!("sigil panel: agent session file skipped: {file}");
            }
            self.reported = fresh.damaged;
        }
        let first = !self.loaded;
        self.loaded = true;
        self.reads += 1;
        if fresh.rows == self.rows && fresh.label == self.label && fresh.summary == self.summary {
            return first;
        }
        self.rows = fresh.rows;
        self.label = fresh.label;
        self.summary = fresh.summary;
        self.generation += 1;
        true
    }

    /// Runs on every poll. Rereads once a `REFRESH` while the tab shows on a shown panel, and
    /// returns how long the caller must wake the panel for the next one. Nothing is scheduled
    /// for a hidden panel or another tab.
    pub fn refresh_due(&mut self, now: Instant, watching: bool) -> Option<Duration> {
        if !watching {
            self.tick = None;
            return None;
        }
        if self.tick.is_some_and(|due| now < due) {
            return None;
        }
        self.tick = Some(now + REFRESH);
        Some(REFRESH)
    }

    #[cfg(test)]
    pub fn logging_to(sink: Box<dyn Fn(&str) + Send + Sync>) -> Agents {
        Agents {
            reader: Arc::new(Reader::new(sink)),
            ..Agents::default()
        }
    }

    #[cfg(test)]
    pub fn show(&mut self, fresh: Snapshot) {
        self.rows = fresh.rows;
        self.label = fresh.label;
        self.summary = fresh.summary;
        self.loaded = true;
        self.generation += 1;
    }
}

/// What the read worker keeps between reads. The worker is a thread the tab does not own, so
/// this is shared, and no lock is held across a walk of `notes/`.
struct Reader {
    /// Where a session's note was last found, by note id.
    found: Mutex<HashMap<NoteId, Found>>,
    /// The failure that was last logged, until a read succeeds.
    logged: Mutex<Option<String>>,
    log: Box<dyn Fn(&str) + Send + Sync>,
}

#[derive(Clone)]
enum Found {
    At(PathBuf),
    Missing(Instant),
}

impl Default for Reader {
    fn default() -> Reader {
        Reader::new(Box::new(|line| eprintln!("{line}")))
    }
}

impl Reader {
    fn new(log: Box<dyn Fn(&str) + Send + Sync>) -> Reader {
        Reader {
            found: Mutex::default(),
            logged: Mutex::default(),
            log,
        }
    }

    /// A folder that stays unreadable fails every second, so a failure is logged once, and again
    /// only if a read succeeded in between.
    fn read_failed(&self, error: &str) {
        let line = format!("sigil panel: agent sessions were not read: {error}");
        let mut logged = self.logged.lock().unwrap();
        if logged.as_deref() != Some(line.as_str()) {
            (self.log)(&line);
            *logged = Some(line);
        }
    }

    fn read_ok(&self) {
        *self.logged.lock().unwrap() = None;
    }

    fn target(&self, paths: &Paths, live: &LiveSession) -> Option<PathBuf> {
        let cached = self.found.lock().unwrap().get(&live.note).cloned();
        if let Some(Found::At(path)) = &cached
            && session_note_matches(path, live)
        {
            return Some(path.clone());
        }
        let walk = !matches!(cached, Some(Found::Missing(since)) if since.elapsed() < MISS_RETRY);
        let target = find_session_note(paths, live, walk).ok().flatten();
        if target.is_none() && !walk {
            return None;
        }
        let found = match &target {
            Some(path) => Found::At(path.clone()),
            None => Found::Missing(Instant::now()),
        };
        self.found.lock().unwrap().insert(live.note, found);
        target
    }
    fn prune(&self, live: &[LiveSession]) {
        let mut found = self.found.lock().unwrap();
        found.retain(|id, _| live.iter().any(|session| session.note == *id));
    }
}

fn snapshot(loaded: Loaded, paths: &Paths, now: Timestamp, reader: &Reader) -> Snapshot {
    reader.prune(&loaded.sessions);
    let mut rows: Vec<Row> = loaded
        .sessions
        .iter()
        .map(|live| Row::new(live, paths, now, reader))
        .collect();
    rows.sort_by_key(|row| row.card.status);
    let cards: Vec<Card> = rows.iter().map(|row| row.card.clone()).collect();
    Snapshot {
        label: agent_card::label(&cards),
        summary: agent_card::summary(&cards),
        rows,
        damaged: loaded.damaged.iter().map(ToString::to_string).collect(),
    }
}

impl Row {
    fn new(live: &LiveSession, paths: &Paths, now: Timestamp, reader: &Reader) -> Row {
        Row {
            target: reader.target(paths, live),
            path: session_note_path(paths, live),
            key: format!("{}-{}", live.tool.as_str(), live.session).replace('/', "\u{2215}"),
            card: Card::new(live, now),
        }
    }
}

#[cfg(test)]
#[path = "agents_tests.rs"]
mod tests;
