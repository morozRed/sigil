//! The Today list: the notes captured since local midnight, newest first.

use std::path::PathBuf;

use std::borrow::Cow;

use rune::{Color, El, GrowthSpec, Latest, ScrollSpec, TextStyle, col, row, text};
use sigil::ui::tokens::{FONT_FEATURES, INK, INK_3, SEG};
use sigil_core::{NoteKind, Paths};
use sigil_index::{Hit, Index};

use super::TabsState;
use crate::panel::Host;
use crate::panel::below::{empty_line, label};

/// 7 pt above and below a 20 pt line, as the design's `.list li`.
pub(super) const ROW_HEIGHT: f32 = 34.0;
const ROW_PAD: f32 = 7.0;
/// A long capture wraps to this many lines before it ends in "…".
const ROW_WRAP: usize = 3;
/// A longer list scrolls inside the height of this many one-line rows, so the panel stops
/// growing.
pub(super) const MAX_ROWS: usize = 8;
/// The design's `.list li` grid, `56px 1fr` with a 12 pt gap.
pub(super) const TIME_WIDTH: f32 = 56.0;
pub(super) const COLUMN_GAP: f32 = 12.0;
/// The pick's highlight reaches this far past the text, so the text keeps its 20 pt inset.
pub(super) const PICK_PAD: f32 = 8.0;
pub(super) const ROW_TYPE: TextStyle = TextStyle::new(14.5, 400.0).lh(20.0).features(FONT_FEATURES);
pub(super) const TIME_TYPE: TextStyle = TextStyle::new(14.5, 400.0)
    .lh(20.0)
    .features("'cv11' 1, 'ss01' 1, 'tnum' 1");

/// One line of the list, cut to what the row draws, so the view formats nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    /// The path with its slashes swapped for another character, because a `/` in an element key
    /// reads as a key path.
    pub key: String,
    pub time: String,
    pub text: String,
}

impl Row {
    fn new(hit: Hit) -> Row {
        let local = hit.local_created();
        Row {
            key: hit.path.to_string_lossy().replace('/', "\u{2215}"),
            time: format!("{:02}:{:02}", local.hour(), local.minute()),
            text: hit.first_line.trim().to_owned(),
            path: hit.path,
        }
    }
}

#[derive(Default)]
pub struct Today {
    pub rows: Vec<Row>,
    /// A list has landed since the process started, so an empty `rows` means no notes.
    pub loaded: bool,
    /// Counts the lists that landed, so the virtual list rebuilds rows whose keys did not change.
    pub generation: u64,
    latest: Latest<Vec<Row>>,
    paths: Option<Paths>,
}

impl Today {
    pub fn set_waker(&self, waker: rune::Waker) {
        self.latest.set_waker(waker);
    }

    pub fn attach(&mut self, paths: Paths) {
        self.paths = Some(paths);
    }

    /// Reads the index off the UI thread, after it catches up with `notes/`. A newer request
    /// supersedes this one. A failed read keeps the list on screen.
    pub fn request(&self) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        self.latest.request_opt(paths, |paths| {
            let read = Index::open_or_rebuild(&paths, |index| index.today());
            match read {
                // Agent sessions have the Agents tab; the list is what the user captured.
                Ok(fresh) => Some(
                    fresh
                        .value
                        .into_iter()
                        .filter(|hit| hit.kind != NoteKind::AgentSession)
                        .map(Row::new)
                        .collect(),
                ),
                Err(error) => {
                    eprintln!("sigil panel: today's notes were not read: {error}");
                    None
                }
            }
        });
    }

    pub fn take(&mut self) -> bool {
        let Some(rows) = self.latest.take() else {
            return false;
        };
        self.show(rows);
        true
    }

    pub fn show(&mut self, rows: Vec<Row>) {
        self.rows = rows;
        self.loaded = true;
        self.generation += 1;
    }
}

pub fn body(state: &TabsState) -> El {
    let today = &state.today;
    let shown = col().child(label("Today so far"));
    match (today.rows.len(), today.loaded) {
        (0, true) => shown.child(empty_line("Nothing captured today yet.")),
        (0, false) => shown,
        (count, _) => shown.child(list(count, today.generation)),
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
        .max_h(MAX_ROWS as f32 * ROW_HEIGHT)
        .ml(-PICK_PAD)
        .mr(-PICK_PAD)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(rows)
}

fn key(s: &Host, at: usize) -> Cow<'_, str> {
    Cow::Borrowed(&s.panel.tabs.today.rows[at].key)
}

fn row_at(s: &Host, at: usize) -> El {
    let tabs = &s.panel.tabs;
    let line = &tabs.today.rows[at];
    let fill = if tabs.picked.as_ref() == Some(&line.path) {
        SEG.into()
    } else {
        Color::TRANSPARENT
    };
    // A wrapped capture grows its row; the time stays beside its first line.
    row()
        .w_full()
        .min_h(ROW_HEIGHT)
        .px(PICK_PAD)
        .py(ROW_PAD)
        .gap(COLUMN_GAP)
        .items_start()
        .radius(7.0)
        .fill(fill)
        .child(
            text(line.time.clone())
                .font(TIME_TYPE)
                .color(INK_3.into())
                .w(TIME_WIDTH),
        )
        .child(
            text(line.text.clone())
                .font(ROW_TYPE)
                .color(INK.into())
                .max_lines(ROW_WRAP)
                .grow(1.0),
        )
}
