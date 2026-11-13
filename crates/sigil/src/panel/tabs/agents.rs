//! The Agents tab: the Claude Code and Codex sessions SG-07 tracks, waiting ones first. The live
//! files are read and every line formatted off the UI thread, so the view only draws strings that
//! are already built and a key frame never pays for a session.

use std::borrow::Cow;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rune::{Color, El, GrowthSpec, Latest, ScrollSpec, col, row, text};
use sigil::ui::tokens::{INK, INK_3, ORANGE, SEG};
use sigil_agents::{AgentState, LiveSession, LiveStore, Loaded, Timestamp};
use sigil_core::{AgentTool, Paths};

use super::TabsState;
use super::today::{COLUMN_GAP, MAX_ROWS, PICK_PAD, ROW_HEIGHT, ROW_TYPE, TIME_TYPE, TIME_WIDTH};
use crate::panel::Host;
use crate::panel::below::{empty_line, label};

/// How often the open tab rereads the live files, so the elapsed minutes advance.
pub const REFRESH: Duration = Duration::from_secs(1);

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
    /// The session's note, which Enter opens. It is also the row's identity for the pick.
    pub path: PathBuf,
    /// The session's identity with slashes swapped out, because a `/` in an element key reads as
    /// a key path.
    pub key: String,
    pub tool: &'static str,
    pub status: Status,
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
        self.latest.request_opt(paths, |paths| {
            let now = Timestamp::now();
            match LiveStore::new(&paths).recent(now) {
                Ok(loaded) => Some(snapshot(loaded, &paths, now)),
                Err(error) => {
                    eprintln!("sigil panel: agent sessions were not read: {error}");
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
    pub fn on_due(&mut self, now: Instant, watching: bool) -> Option<Duration> {
        if !watching {
            self.tick = None;
            return None;
        }
        if self.tick.is_some_and(|due| now < due) {
            return None;
        }
        self.tick = Some(now + REFRESH);
        self.request();
        Some(REFRESH)
    }

    #[cfg(test)]
    pub fn show(&mut self, fresh: Snapshot) {
        self.rows = fresh.rows;
        self.label = fresh.label;
        self.loaded = true;
        self.generation += 1;
    }
}

fn snapshot(loaded: Loaded, paths: &Paths, now: Timestamp) -> Snapshot {
    let mut rows: Vec<Row> = loaded
        .sessions
        .iter()
        .map(|live| Row::new(live, paths, now))
        .collect();
    rows.sort_by_key(|row| row.status);
    Snapshot {
        label: label_for(&rows),
        rows,
        damaged: loaded.damaged.iter().map(ToString::to_string).collect(),
    }
}

impl Row {
    fn new(live: &LiveSession, paths: &Paths, now: Timestamp) -> Row {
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
            path: note_path(paths, live),
            key: format!("{}-{}", live.tool.as_str(), live.session).replace('/', "\u{2215}"),
            tool: tool_name(live.tool),
            status,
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

/// Where `sigil ingest` keeps the session's note, per the agent hooks contract. A note the user
/// moved is not found here, and Enter on it says so on stderr instead of opening anything.
fn note_path(paths: &Paths, live: &LiveSession) -> PathBuf {
    paths
        .notes
        .join("agents")
        .join(live.started.strftime("%Y/%m").to_string())
        .join(format!("{}.md", live.session))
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
        (0, true) => shown.child(empty_line("No agents tracked yet.")),
        (0, false) => shown,
        (count, _) => shown.child(list(count, agents.generation)),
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
