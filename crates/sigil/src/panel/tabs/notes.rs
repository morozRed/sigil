//! The Notes list: the notes captured on one local day, newest first. ← and → step to the
//! nearest day before or after that has notes, and each summon starts on today.

use std::path::PathBuf;

use std::borrow::Cow;

use jiff::Zoned;
use jiff::civil::Date;
use rune::{El, GrowthSpec, Latest, ScrollSpec, col};
use sigil::ui::tokens::{INK, INK_3};
use sigil_core::{NoteKind, Paths, frontmatter};
use sigil_index::{Hit, Index, Query, Toward};

use super::TabsState;
use crate::panel::Host;
use crate::panel::below::{empty_line, label};
use crate::panel::list_row::{LIST, Line, MAX_HEIGHT, PICK_PAD, ROW_HEIGHT};

/// What the list shows. Agent sessions have the Agents tab, so a day with only those is skipped.
const LISTED: [NoteKind; 2] = [NoteKind::Scrap, NoteKind::HookOutput];

/// One line of the list, cut to what the row draws, so the view formats nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    /// The path with its slashes swapped for another character, because a `/` in an element key
    /// reads as a key path.
    pub key: String,
    pub time: String,
    /// The note's text in full, which the picked row opens to.
    pub text: String,
}

impl Row {
    /// Reads the note's text off its file, on the list's worker. A file that cannot be read
    /// shows the line the index kept.
    fn new(hit: Hit) -> Row {
        let local = hit.local_created();
        let body = std::fs::read_to_string(&hit.path)
            .ok()
            .and_then(|text| frontmatter::parse(&hit.path, &text).ok())
            .map(|parsed| parsed.body().trim().to_owned())
            .filter(|body| !body.is_empty());
        Row {
            key: hit.path.to_string_lossy().replace('/', "\u{2215}"),
            time: format!("{:02}:{:02}", local.hour(), local.minute()),
            text: body.unwrap_or_else(|| hit.first_line.trim().to_owned()),
            path: hit.path,
        }
    }

    /// The first line with text on it, which the row shows on one line.
    pub fn first_line(&self) -> &str {
        self.text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or_default()
    }
}

/// A day's list as the index answered it.
pub struct Day {
    /// A moment on the day, in the Mac's time zone.
    pub on: Zoned,
    pub today: bool,
    /// "Today", "Yesterday", or the date, as "Mon 17 Nov".
    pub header: String,
    pub rows: Vec<Row>,
    /// The newest note the list could show on any day, which ⌘E edits after a restart.
    pub newest: Option<PathBuf>,
}

#[derive(Default)]
pub struct Notes {
    pub rows: Vec<Row>,
    /// A list has landed since the process started, so an empty `rows` means no notes.
    pub loaded: bool,
    /// Counts the lists that landed, so the virtual list rebuilds rows whose keys did not change.
    pub generation: u64,
    pub header: String,
    /// The newest note the list could show on any day, as the last answer found it.
    pub newest: Option<PathBuf>,
    /// The day the rows are from, or `None` for today.
    shown: Option<Zoned>,
    /// Whether the rows are today's, so → has nowhere to go.
    on_today: bool,
    /// Arrow presses the index has not answered yet, later days positive.
    steps: i32,
    latest: Latest<Day>,
    paths: Option<Paths>,
}

impl Notes {
    pub fn set_waker(&self, waker: rune::Waker) {
        self.latest.set_waker(waker);
    }

    pub fn attach(&mut self, paths: Paths) {
        self.paths = Some(paths);
    }

    /// A summon shows today, whatever day the list was on.
    pub fn back_to_today(&mut self) {
        self.shown = None;
        self.steps = 0;
    }

    /// ← and →: one more step toward the nearest earlier or later day with notes. Whether there
    /// is a step to take, because → stops at today.
    pub fn step(&mut self, toward: Toward) -> bool {
        let today_settled = (self.shown.is_none() || self.on_today) && self.steps >= 0;
        if toward == Toward::Later && today_settled {
            return false;
        }
        self.steps += match toward {
            Toward::Earlier => -1,
            Toward::Later => 1,
        };
        self.request();
        true
    }

    /// Reads the index off the UI thread, after it catches up with `notes/`. A newer request
    /// supersedes this one, so only the answer to the latest steps lands. A failed read keeps
    /// the list on screen.
    pub fn request(&self) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let (from, steps) = (self.shown.clone(), self.steps);
        self.latest.request_opt(paths, move |paths| {
            let read = Index::open_or_rebuild(&paths, |index| {
                list(index, from.as_ref(), steps, &Zoned::now())
            });
            match read {
                Ok(fresh) => Some(fresh.value),
                Err(error) => {
                    eprintln!("sigil panel: the day's notes were not read: {error}");
                    None
                }
            }
        });
    }

    pub fn take(&mut self) -> bool {
        let Some(day) = self.latest.take() else {
            return false;
        };
        self.show(day);
        true
    }

    pub fn show(&mut self, day: Day) {
        self.on_today = day.today;
        self.shown = (!day.today).then_some(day.on);
        self.steps = 0;
        self.header = day.header;
        self.rows = day.rows;
        self.newest = day.newest;
        self.loaded = true;
        self.generation += 1;
    }
}

/// The day `steps` days with notes away from `from`, or from today when it is `None`, and its
/// notes. A step past today lands on today.
fn list(index: &Index, from: Option<&Zoned>, steps: i32, now: &Zoned) -> sigil_index::Result<Day> {
    let toward = if steps < 0 {
        Toward::Earlier
    } else {
        Toward::Later
    };
    let mut on = from.unwrap_or(now).clone();
    for _ in 0..steps.unsigned_abs() {
        match index.day_beside(&on, toward, &LISTED)? {
            Some(next) if next.date() < now.date() => on = next,
            Some(_) | None if toward == Toward::Later => on = now.clone(),
            Some(_) | None => break,
        }
    }
    if on.date() > now.date() {
        on = now.clone();
    }
    let rows = index.day(&on, &LISTED)?.into_iter().map(Row::new).collect();
    let newest = index.search(&Query {
        kinds: LISTED.to_vec(),
        limit: 1,
        ..Query::default()
    })?;
    Ok(Day {
        newest: newest.into_iter().next().map(|hit| hit.path),
        today: on.date() == now.date(),
        header: header(on.date(), now.date()),
        on,
        rows,
    })
}

/// Names `day` as seen on `today`. A day from another year says its year.
pub fn header(day: Date, today: Date) -> String {
    if day == today {
        return "Today".to_owned();
    }
    if today.yesterday().is_ok_and(|yesterday| yesterday == day) {
        return "Yesterday".to_owned();
    }
    if day.year() == today.year() {
        day.strftime("%a %-d %b").to_string()
    } else {
        day.strftime("%a %-d %b %Y").to_string()
    }
}

pub fn body(state: &TabsState) -> El {
    let notes = &state.notes;
    let shown = col().child(label(&notes.header));
    match (notes.rows.len(), notes.loaded) {
        (0, true) if notes.on_today => shown.child(empty_line("Nothing captured today yet.")),
        (0, true) => shown.child(empty_line("Nothing captured that day.")),
        (0, false) => shown,
        (count, _) => shown.child(rows(count, notes.generation)),
    }
}

fn rows(count: usize, generation: u64) -> El {
    let rows = col()
        .key("rows")
        .growth(GrowthSpec::default())
        .virtual_rows_version(generation)
        .virtual_rows(count, ROW_HEIGHT, key, row_at);
    col()
        .key("list")
        .max_h(MAX_HEIGHT)
        .ml(-PICK_PAD)
        .mr(-PICK_PAD)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(rows)
}

fn key(s: &Host, at: usize) -> Cow<'_, str> {
    Cow::Borrowed(&s.panel.tabs.notes.rows[at].key)
}

/// One line, the note's first, and the picked note opened to all of its text.
fn row_at(s: &Host, at: usize) -> El {
    let tabs = &s.panel.tabs;
    let line = &tabs.notes.rows[at];
    let picked = tabs.picked.as_ref() == Some(&line.path);
    let words = if picked {
        line.text.clone()
    } else {
        line.first_line().to_owned()
    };
    Line::new(words, INK)
        .lead(line.time.clone(), INK_3)
        .picked(picked)
        .el(&LIST)
}

#[cfg(test)]
#[path = "notes_tests.rs"]
mod tests;

#[cfg(test)]
impl Day {
    /// Today's list, as other tests land it.
    pub fn today(rows: Vec<Row>) -> Day {
        Day {
            on: Zoned::now(),
            today: true,
            newest: rows.first().map(|row: &Row| row.path.clone()),
            header: "Today".to_owned(),
            rows,
        }
    }
}
