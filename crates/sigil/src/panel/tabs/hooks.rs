//! The Hooks tab: one row per enabled hook with its next run and its last result, then a row
//! for each hook file that did not load.
//!
//! Reading the hooks folder and the run records, and every string a row shows, happen in the
//! `Latest` job, so the view only lays out finished text and a keystroke never reads a file.

use std::borrow::Cow;
use std::path::PathBuf;

use rune::{Color, El, GrowthSpec, Latest, ScrollSpec, TextStyle, col, row, text};
use sigil::ui::tokens::{FONT_FEATURES, INK, INK_3, ORANGE, SEG};
use sigil_core::Paths;
use sigil_hooks::LoadError;
use sigil_hooks::overview::{self, HookOverview, HookRow, Zoned};

use super::TabsState;
use crate::panel::Host;
use crate::panel::below::{empty_line, label};
use crate::summary::{Line, templates};

/// 7 pt above and below a 20 pt title and an 18 pt result line.
const ROW_HEIGHT: f32 = 52.0;
const ROW_PAD: f32 = 7.0;
/// A longer list scrolls inside this many rows, so the panel stops growing.
const MAX_ROWS: usize = 5;
/// The design's `.list li` grid, `56px 1fr` with a 12 pt gap.
const TIME_WIDTH: f32 = 56.0;
const COLUMN_GAP: f32 = 12.0;
const DAY_GAP: f32 = 8.0;
/// The pick's highlight reaches this far past the text, so the text keeps its 20 pt inset.
const PICK_PAD: f32 = 8.0;
const ROW_TYPE: TextStyle = TextStyle::new(14.5, 400.0).lh(20.0).features(FONT_FEATURES);
const TIME_TYPE: TextStyle = TextStyle::new(14.5, 400.0)
    .lh(20.0)
    .features("'cv11' 1, 'ss01' 1, 'tnum' 1");
const RESULT_TYPE: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0).features(FONT_FEATURES);

/// One row, cut to what it draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The hook's file, which Enter opens.
    pub path: PathBuf,
    /// The path with its slashes swapped for another character, because a `/` in an element key
    /// reads as a key path.
    pub key: String,
    /// `08:30`, `manual`, or `error` for a file that did not load.
    pub time: String,
    pub title: String,
    /// Beside the title when the next run is not today: `tomorrow`, `Monday`.
    pub day: Option<String>,
    /// The last result, or what is wrong with the file.
    pub result: String,
    /// Draws `result` in orange.
    pub failed: bool,
}

impl Row {
    fn hook(hook: &HookRow, now: &Zoned) -> Row {
        let time = match (hook.scheduled(), hook.next_time(now)) {
            (false, _) => "manual".to_owned(),
            (true, Some(time)) => time,
            (true, None) => "none".to_owned(),
        };
        let title = hook.hook.title.trim();
        Row {
            key: key_of(&hook.path),
            path: hook.path.clone(),
            time,
            title: if title.is_empty() {
                hook.id().to_string()
            } else {
                title.to_owned()
            },
            day: hook.next_day(now),
            result: hook.last_text(now),
            failed: hook.last_failed(),
        }
    }

    fn broken(error: &LoadError) -> Row {
        let name = error.path.file_name().unwrap_or(error.path.as_os_str());
        Row {
            key: key_of(&error.path),
            path: error.path.clone(),
            time: "error".to_owned(),
            title: name.to_string_lossy().into_owned(),
            day: None,
            result: error
                .reason
                .lines()
                .next()
                .unwrap_or_default()
                .trim()
                .to_owned(),
            failed: true,
        }
    }
}

fn key_of(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('/', "\u{2215}")
}

/// The rows as the overview lists them, then the files that did not load.
fn rows_of(overview: &HookOverview, now: &Zoned) -> Vec<Row> {
    let hooks = overview.rows.iter().map(|hook| Row::hook(hook, now));
    hooks
        .chain(overview.errors.iter().map(Row::broken))
        .collect()
}

#[derive(Default)]
pub struct HookList {
    pub rows: Vec<Row>,
    /// A list has landed since the process started, so an empty `rows` means no hooks.
    pub loaded: bool,
    /// Counts the lists that changed the rows, so the virtual list rebuilds rows whose keys did
    /// not change.
    pub generation: u64,
    latest: Latest<Vec<Row>>,
    paths: Option<Paths>,
}

impl HookList {
    pub fn summary(&self) -> Vec<Line> {
        templates::hooks(self.rows.iter().filter_map(|row| {
            row.time.contains(':').then_some((
                row.title.as_str(),
                row.time.as_str(),
                row.day.as_deref(),
            ))
        }))
    }

    pub fn set_waker(&self, waker: rune::Waker) {
        self.latest.set_waker(waker);
    }

    pub fn attach(&mut self, paths: Paths) {
        self.paths = Some(paths);
    }

    /// Reads the hooks and their last runs off the UI thread. A newer request supersedes this
    /// one. Nothing here can fail the panel, because the overview reports a file it cannot read
    /// as an error row or as a hook that never ran.
    pub fn request(&self) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        self.latest.request(paths, |paths| {
            let now = overview::clock();
            rows_of(&HookOverview::load(&paths, &now), &now)
        });
    }

    /// Takes the newest list. Whether the view changed, which it did not when the answer is the
    /// list already shown.
    pub fn take(&mut self) -> bool {
        match self.latest.take() {
            Some(rows) => self.show(rows),
            None => false,
        }
    }

    pub fn show(&mut self, rows: Vec<Row>) -> bool {
        if self.loaded && rows == self.rows {
            return false;
        }
        self.rows = rows;
        self.loaded = true;
        self.generation += 1;
        true
    }
}

pub fn body(state: &TabsState) -> El {
    let hooks = &state.hooks;
    let shown = col().child(label("Next runs"));
    match (hooks.rows.len(), hooks.loaded) {
        (0, true) => shown.child(empty_line("No hooks yet.")),
        (0, false) => shown,
        (count, _) => shown.child(list(count, hooks.generation)),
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
    Cow::Borrowed(&s.panel.tabs.hooks.rows[at].key)
}

fn row_at(s: &Host, at: usize) -> El {
    let tabs = &s.panel.tabs;
    let line = &tabs.hooks.rows[at];
    let fill = if tabs.picked.as_ref() == Some(&line.path) {
        SEG.into()
    } else {
        Color::TRANSPARENT
    };
    let title = row()
        .child(
            text(line.title.clone())
                .font(ROW_TYPE)
                .color(INK.into())
                .truncate(),
        )
        .children(line.day.as_ref().map(|day| {
            text(day.clone())
                .key("day")
                .font(ROW_TYPE)
                .color(INK_3.into())
                .ml(DAY_GAP)
        }));
    let result_color: Color = if line.failed { ORANGE } else { INK_3 }.into();
    row()
        .w_full()
        .h(ROW_HEIGHT)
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
            col().grow(1.0).child(title).child(
                text(line.result.clone())
                    .key("result")
                    .font(RESULT_TYPE)
                    .color(result_color)
                    .truncate(),
            ),
        )
}

#[cfg(test)]
#[path = "hooks_tests.rs"]
mod tests;
