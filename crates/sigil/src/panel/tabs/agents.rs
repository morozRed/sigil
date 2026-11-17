//! The Agents tab: the Claude Code and Codex sessions SG-07 tracks, waiting ones first. The live
//! files are read and every line formatted off the UI thread, so the view only draws strings that
//! are already built and a key frame never pays for a session.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::{Color, El, GrowthSpec, Latest, ScrollSpec, col, row, text};
use sigil::ui::tokens::{INK, INK_3, ORANGE, SEG};
use sigil_agents::{
    AgentState, LiveSession, LiveStore, Loaded, Timestamp, find_session_note, session_note_matches,
    session_note_path,
};
use sigil_core::{AgentTool, NoteId, Paths};

use super::TabsState;
use super::today::{COLUMN_GAP, MAX_ROWS, PICK_PAD, ROW_HEIGHT, ROW_TYPE, TIME_TYPE, TIME_WIDTH};
use crate::panel::Host;
use crate::panel::below::{empty_line, label};
use crate::summary::{Line, templates};

/// How often the open tab rereads the live files, so the elapsed minutes advance.
pub const REFRESH: Duration = Duration::from_secs(1);

/// How long a session whose note is on no path stays unsearched, so one that never got a note
/// costs a walk of `notes/` once in this long and not once a read.
const MISS_RETRY: Duration = Duration::from_secs(30);

/// In the order the list shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    Waiting,
    Running,
    Done,
}

/// One session, cut to what the row draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// A stable row identity, even if the session note is missing or moved.
    pub path: PathBuf,
    pub target: Option<PathBuf>,
    /// The session's identity with slashes swapped out, because a `/` in an element key reads as
    /// a key path.
    pub key: String,
    pub tool: &'static str,
    pub status: Status,
    pub project: String,
    pub text: String,
}

/// Everything one read of the live folder produced.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub label: String,
    pub rows: Vec<Row>,
    /// Live files that did not parse, for the log.
    pub damaged: Vec<String>,
}

#[derive(Default)]
pub struct Agents {
    pub rows: Vec<Row>,
    pub label: String,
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
    pub fn summary(&self) -> Vec<Line> {
        use templates::AgentState;
        templates::agents(self.rows.iter().map(|row| {
            let tool = if row.tool == "claude" {
                "claude-code"
            } else {
                row.tool
            };
            let state = match row.status {
                Status::Waiting => AgentState::Waiting,
                Status::Running => AgentState::Running(&row.project),
                Status::Done => AgentState::Done,
            };
            (tool, state)
        }))
    }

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
        if fresh.rows == self.rows && fresh.label == self.label {
            return first;
        }
        self.rows = fresh.rows;
        self.label = fresh.label;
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
}

fn snapshot(loaded: Loaded, paths: &Paths, now: Timestamp, reader: &Reader) -> Snapshot {
    let mut rows: Vec<Row> = loaded
        .sessions
        .iter()
        .map(|live| Row::new(live, paths, now, reader))
        .collect();
    rows.sort_by_key(|row| row.status);
    Snapshot {
        label: label_for(&rows),
        rows,
        damaged: loaded.damaged.iter().map(ToString::to_string).collect(),
    }
}

impl Row {
    fn new(live: &LiveSession, paths: &Paths, now: Timestamp, reader: &Reader) -> Row {
        let span = now.duration_since(live.since).as_secs();
        let place = place(live);
        let (status, text) = match live.state {
            AgentState::WaitingOnYou => (Status::Waiting, format!("waiting on you · {place}")),
            AgentState::Running => (
                Status::Running,
                format!("running · {place} · {}", elapsed(span)),
            ),
            AgentState::Done { .. } => (Status::Done, format!("done · {}", ago(span))),
        };
        Row {
            target: reader.target(paths, live),
            path: session_note_path(paths, live),
            key: format!("{}-{}", live.tool.as_str(), live.session).replace('/', "\u{2215}"),
            tool: tool_name(live.tool),
            status,
            project: place,
            text,
        }
    }
}

/// The folder and, when git told SG-07, the branch, as `rune/router`.
fn place(live: &LiveSession) -> String {
    match &live.branch {
        Some(branch) => format!("{}/{branch}", live.project()),
        None => live.project(),
    }
}

fn tool_name(tool: AgentTool) -> &'static str {
    match tool {
        AgentTool::ClaudeCode => "claude",
        AgentTool::Codex => "codex",
    }
}

fn label_for(rows: &[Row]) -> String {
    if rows.is_empty() {
        return "Agents".to_owned();
    }
    let count = |status| rows.iter().filter(|row| row.status == status).count();
    let (waiting, running) = (count(Status::Waiting), count(Status::Running));
    let mut parts = Vec::new();
    if waiting > 0 {
        parts.push(format!("{waiting} waiting on you"));
    }
    if running > 0 {
        let noun = if running == 1 { "agent" } else { "agents" };
        parts.push(format!("{running} {noun} running"));
    }
    if parts.is_empty() {
        return "No agents running".to_owned();
    }
    parts.join(" · ")
}

/// `<1m`, `12m`, `2h` or `2h 5m`, and whole days past the first.
pub fn elapsed(secs: i64) -> String {
    let secs = secs.max(0);
    let (hours, minutes) = (secs / 3600, secs % 3600 / 60);
    match secs {
        0..60 => "<1m".to_owned(),
        60..3600 => format!("{minutes}m"),
        3600..86400 if minutes == 0 => format!("{hours}h"),
        3600..86400 => format!("{hours}h {minutes}m"),
        _ => format!("{}d", secs / 86400),
    }
}

fn ago(secs: i64) -> String {
    match elapsed(secs).as_str() {
        "<1m" => "just now".to_owned(),
        past => format!("{past} ago"),
    }
}

pub fn body(state: &TabsState) -> El {
    let agents = &state.agents;
    let shown = col().child(label(if agents.label.is_empty() {
        "Agents"
    } else {
        &agents.label
    }));
    match (agents.rows.len(), agents.loaded) {
        (0, true) => shown.child(empty_line(empty_words(state))),
        (0, false) => shown,
        (count, _) => shown.child(list(count, agents.generation)),
    }
}

/// Why the list is empty, which depends on whether Settings has tracking on.
fn empty_words(state: &TabsState) -> &'static str {
    use sigil_agents::tracking::Status;
    let Some(read) = state.settings.tracking.as_ref() else {
        return "No agents tracked yet.";
    };
    let on = [AgentTool::ClaudeCode, AgentTool::Codex]
        .into_iter()
        .any(|tool| *read.status(tool) == Status::Installed);
    if on {
        "Tracking is on. A Claude Code or Codex session shows here once it starts."
    } else {
        "Nothing is tracked. Turn on tracking in Settings."
    }
}

fn list(count: usize, generation: u64) -> El {
    let rows = col()
        .key("rows")
        .growth(GrowthSpec::default())
        .virtual_rows_version(generation)
        .virtual_rows(count, ROW_HEIGHT, key, row_at);
    col()
        .key("list")
        .h(count.min(MAX_ROWS) as f32 * ROW_HEIGHT)
        .ml(-PICK_PAD)
        .mr(-PICK_PAD)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(rows)
}

fn key(s: &Host, at: usize) -> Cow<'_, str> {
    Cow::Borrowed(&s.panel.tabs.agents.rows[at].key)
}

fn row_at(s: &Host, at: usize) -> El {
    let tabs = &s.panel.tabs;
    let line = &tabs.agents.rows[at];
    let fill = if tabs.picked.as_ref() == Some(&line.path) {
        SEG.into()
    } else {
        Color::TRANSPARENT
    };
    let ink = match line.status {
        Status::Waiting => ORANGE,
        Status::Running => INK,
        Status::Done => INK_3,
    };
    row()
        .w_full()
        .h(ROW_HEIGHT)
        .px(PICK_PAD)
        .gap(COLUMN_GAP)
        .center_y()
        .radius(7.0)
        .fill(fill)
        .child(
            text(line.tool)
                .font(TIME_TYPE)
                .color(INK_3.into())
                .w(TIME_WIDTH),
        )
        .child(
            text(line.text.clone())
                .font(ROW_TYPE)
                .color(ink.into())
                .truncate()
                .grow(1.0),
        )
}

#[cfg(test)]
#[path = "agents_tests.rs"]
mod tests;
