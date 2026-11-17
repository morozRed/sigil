//! The Hooks tab: one row per hook with its next run (or Off) and its last result, then a row
//! for each hook file that did not load, then the action rows. What a key does with a row lives
//! in `hook_rows` and `panel::hook_actions`.
//!
//! Reading the hooks folder and the run records, and every string a row shows, happen in the
//! `Latest` job, so the view only lays out finished text and a keystroke never reads a file.

use std::collections::BTreeSet;
use std::path::PathBuf;

use rune::{Color, El, Latest, ScrollSpec, TextStyle, Tx, col, row, text};
use sigil::ui::tokens::{FONT_FEATURES, INK, INK_2, INK_3, ORANGE, SEG};
use sigil_core::Paths;
use sigil_hooks::edit::{self, Field};
use sigil_hooks::hook as files;
use sigil_hooks::overview::{self, HookOverview, HookRow, Zoned};
use sigil_hooks::{Action, Hooks, LoadError, RunLog};

use super::TabsState;
use super::hook_rows::{Item, RowKind};
use crate::panel::Host;
use crate::panel::below::{empty_line, label};
use crate::summary::{Line, templates};

/// 7 pt above and below a 20 pt title and an 18 pt result line.
pub(super) const ROW_HEIGHT: f32 = 52.0;
const ROW_PAD: f32 = 7.0;
/// A longer list scrolls inside this height, so the panel stops growing.
const MAX_HEIGHT: f32 = 5.0 * ROW_HEIGHT;
/// The design's `.list li` grid, `56px 1fr` with a 12 pt gap.
const TIME_WIDTH: f32 = 56.0;
const COLUMN_GAP: f32 = 12.0;
const DAY_GAP: f32 = 8.0;
/// The pick's highlight reaches this far past the text, so the text keeps its 20 pt inset.
const PICK_PAD: f32 = 8.0;
/// An expanded hook's field and the action rows after the list.
pub(super) const FIELD_HEIGHT: f32 = 32.0;
pub(super) const ACTION_HEIGHT: f32 = 36.0;
const ROW_TYPE: TextStyle = TextStyle::new(14.5, 400.0).lh(20.0).features(FONT_FEATURES);
const TIME_TYPE: TextStyle = TextStyle::new(14.5, 400.0)
    .lh(20.0)
    .features("'cv11' 1, 'ss01' 1, 'tnum' 1");
const RESULT_TYPE: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0).features(FONT_FEATURES);

/// One row, cut to what it draws.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// The hook's file, which Enter opens.
    pub path: PathBuf,
    /// The path with its slashes swapped for another character, because a `/` in an element key
    /// reads as a key path.
    pub key: String,
    /// `08:30`, `manual`, `Off` for a disabled hook, or `error` for a file that did not load.
    pub time: String,
    pub title: String,
    /// Beside the title when the next run is not today: `tomorrow`, `Monday`.
    pub day: Option<String>,
    /// The last result, or what is wrong with the file.
    pub result: String,
    /// Draws `result` in orange.
    pub failed: bool,
    /// The hook's id, which `sigil hooks run` takes. `None` for a file that did not load, which
    /// has nothing to run or edit.
    pub id: Option<String>,
    /// The hook is disabled, so the row draws dim.
    pub off: bool,
    /// The agent of the hook's first `run_agent` step, which turning the hook on sends notes to.
    pub agent: Option<String>,
    /// What the hook lets a person edit, with the values now.
    pub fields: Vec<(Field, String)>,
}

impl Row {
    fn hook(hook: &HookRow, now: &Zoned) -> Row {
        let off = !hook.hook.enabled;
        let time = match (off, hook.scheduled(), hook.next_time(now)) {
            (true, _, _) => "Off".to_owned(),
            (_, false, _) => "manual".to_owned(),
            (_, true, Some(time)) => time,
            (_, true, None) => "none".to_owned(),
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
            day: if off { None } else { hook.next_day(now) },
            result: hook.last_text(now),
            failed: hook.last_failed(),
            id: Some(hook.id().to_string()),
            off,
            agent: hook.hook.steps.iter().find_map(|step| match step {
                Action::RunAgent { agent, .. } => Some(agent.to_string()),
                _ => None,
            }),
            fields: edit::fields(&hook.hook),
        }
    }

    fn broken(error: &LoadError) -> Row {
        let name = error.path.file_name().unwrap_or(error.path.as_os_str());
        Row {
            key: key_of(&error.path),
            path: error.path.clone(),
            time: "error".to_owned(),
            title: name.to_string_lossy().into_owned(),
            result: error
                .reason
                .lines()
                .next()
                .unwrap_or_default()
                .trim()
                .to_owned(),
            failed: true,
            ..Row::default()
        }
    }

    /// The file is `brief.yaml`, loaded or not, so the brief needs no setting up.
    pub fn is_brief(&self) -> bool {
        self.path.file_stem().is_some_and(|stem| stem == "brief")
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

/// Every hook: the enabled ones as the overview orders them, then the disabled ones by id, then
/// the files that did not load. The overview leaves disabled hooks out, so they are read again
/// here.
pub fn load_rows(paths: &Paths, now: &Zoned) -> Vec<Row> {
    let mut rows = rows_of(&HookOverview::load(paths, now), now);
    let runs = RunLog::new(paths);
    let dir = paths.hooks();
    let off = Hooks::load(&dir)
        .hooks
        .into_iter()
        .filter(|hook| !hook.enabled)
        .map(|hook| {
            let path = files::file_for_id(&dir, &hook.id)
                .unwrap_or_else(|_| dir.join(format!("{}.yaml", hook.id)));
            let last = runs.latest(&hook.id);
            Row::hook(
                &HookRow {
                    hook,
                    path,
                    next: None,
                    last,
                },
                now,
            )
        });
    let at = rows
        .iter()
        .position(|row| row.id.is_none())
        .unwrap_or(rows.len());
    rows.splice(at..at, off);
    rows
}

#[derive(Default)]
pub struct HookList {
    pub rows: Vec<Row>,
    /// A list has landed since the process started, so an empty `rows` means no hooks.
    pub loaded: bool,
    /// Counts the lists that changed the rows.
    pub generation: u64,
    /// The picked item's id, see `hook_rows`. The pick is the item, not a path, because a
    /// field of an expanded hook and the action rows have no file of their own.
    pub picked: Option<String>,
    /// The key of the one hook shown with its fields.
    pub expanded: Option<String>,
    /// Hooks started from the panel that have not finished, by id.
    pub running: BTreeSet<String>,
    /// A hook just created, which picks and expands itself when the list that holds it lands.
    pub select_after: Option<PathBuf>,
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
            load_rows(&paths, &now)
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
    if !hooks.loaded {
        return shown;
    }
    let shown = if hooks.rows.is_empty() {
        shown.child(empty_line("No hooks yet.").mb(10.0))
    } else {
        shown
    };
    shown.child(list(state, &hooks.items()))
}

fn list(state: &TabsState, items: &[Item]) -> El {
    let hooks = &state.hooks;
    let height: f32 = items.iter().map(|item| item.height()).sum();
    let line = |item: &Item| {
        let picked = hooks.picked.as_deref() == Some(item.id.as_str());
        let line = match (&item.kind, item.hook) {
            (RowKind::Hook, Some(at)) => hook_line(&hooks.rows[at], picked),
            (RowKind::Field(field), Some(at)) => {
                let value = hooks.rows[at]
                    .fields
                    .iter()
                    .find(|(f, _)| f == field)
                    .map_or("", |(_, value)| value.as_str());
                small_line(&item.id, field.title(), value, picked, true)
            }
            (RowKind::SetupBrief, _) => {
                small_line(&item.id, "Set up morning brief", "", picked, false)
            }
            _ => small_line(&item.id, "New hook…", "", picked, false),
        };
        clickable(line, item.id.clone())
    };
    let (own, actions): (Vec<&Item>, Vec<&Item>) =
        items.iter().partition(|item| item.hook.is_some());
    col()
        .key("list")
        .h(height.min(MAX_HEIGHT))
        .ml(-PICK_PAD)
        .mr(-PICK_PAD)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(col().key("rows").children(own.into_iter().map(line)))
        .child(col().key("actions").children(actions.into_iter().map(line)))
}

/// A click picks the row and acts on it, then hands focus back to the field.
pub fn clickable(line: El, id: String) -> El {
    line.role("button")
        .focusable(false)
        .hover(Color::WHITE.alpha(0.035))
        .cursor(rune::Cursor::Pointer)
        .on_press_tx(move |s: &mut Host, tx: &mut Tx| {
            let effects = s.panel.press_hook_item(&id);
            s.run(effects, tx);
            tx.focus("field", false);
        })
}

fn fill(picked: bool) -> Color {
    if picked {
        SEG.into()
    } else {
        Color::TRANSPARENT
    }
}

/// An expanded hook's field, indented under its title, or an action row. Both draw in the dim
/// inks, and their right end holds the value.
fn small_line(id: &str, left: &str, right: &str, picked: bool, indented: bool) -> El {
    let height = if indented {
        FIELD_HEIGHT
    } else {
        ACTION_HEIGHT
    };
    let inset = if indented {
        PICK_PAD + TIME_WIDTH + COLUMN_GAP
    } else {
        PICK_PAD
    };
    let ink = if indented { INK_3 } else { INK_2 };
    let mut line = row()
        .key(id.to_owned())
        .w_full()
        .h(height)
        .pl(inset)
        .pr(PICK_PAD)
        .gap(COLUMN_GAP)
        .center_y()
        .radius(7.0)
        .fill(fill(picked))
        .child(
            text(left.to_owned())
                .key("left")
                .font(ROW_TYPE)
                .color(ink.into())
                .truncate()
                .grow(1.0),
        );
    if !right.is_empty() {
        line = line.child(
            text(right.to_owned())
                .key("right")
                .font(ROW_TYPE)
                .color(INK_3.into())
                .truncate(),
        );
    }
    line
}

fn hook_line(line: &Row, picked: bool) -> El {
    let title_ink = if line.off { INK_2 } else { INK };
    let title = row()
        .child(
            text(line.title.clone())
                .font(ROW_TYPE)
                .color(title_ink.into())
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
        .key(line.key.clone())
        .w_full()
        .h(ROW_HEIGHT)
        .px(PICK_PAD)
        .py(ROW_PAD)
        .gap(COLUMN_GAP)
        .items_start()
        .radius(7.0)
        .fill(fill(picked))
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
