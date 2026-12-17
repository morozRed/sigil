//! Recent captures span three active days. The arrows still browse individual days.
//!
//! Hovering a row fades its stream tag into `link · edit · open · del` actions without shifting
//! layout, `link` only for a note that holds a web address. A click picks and expands the note,
//! and a second click lets it go; a double-click or `edit` opens it in the top field. A search
//! draws its results with the same rows.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::PathBuf;

use jiff::Zoned;
use jiff::civil::Date;
use rune::{
    Color, Cursor, El, GrowthSpec, Latest, ScrollSpec, TextStyle, Tx, col, el, row, spacer, text,
};
use sigil::ui::tokens::{FONT_FEATURES, INK, INK_2, INK_3, ORANGE, SEG, SEG_ON};
use sigil_core::{NoteId, NoteKind, Paths};
use sigil_index::{Hit, Index, Query, Toward};

use super::TabsState;
use crate::panel::below::{empty_line, label, section_label};
use crate::panel::list_row::{LIST, MAX_HEIGHT, PICK_PAD, ROW_HEIGHT};
use crate::panel::{Host, connections::Connections};
use crate::summary::NoteKey;

/// What the list shows. Agent sessions have the Agents tab, so a day with only those is skipped.
pub const LISTED: [NoteKind; 2] = [NoteKind::Scrap, NoteKind::HookOutput];
/// Width of the right-hand slot where a note's stream tag cross-fades to its actions.
const RIGHT_WIDTH: f32 = 196.0;
/// The `‹` and `›` beside the day.
const DAY_BUTTON: f32 = 18.0;
const DAY_TYPE: TextStyle = TextStyle::new(15.0, 400.0).lh(16.0).features(FONT_FEATURES);
const TAG_TYPE: TextStyle = TextStyle::new(12.5, 400.0).lh(20.0).features(FONT_FEATURES);
const ACTION_TYPE: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0).features(FONT_FEATURES);

/// One line of the list, cut to what the row draws, so the view formats nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    pub id: Option<NoteId>,
    /// The path with its slashes swapped for another character, because a `/` in an element key
    /// reads as a key path.
    pub key: String,
    pub time: String,
    /// The note's text in full, which the picked row opens to.
    pub text: String,
}

impl Row {
    /// Builds a row from the index's cached hit and body without reopening the Markdown file.
    pub fn new(hit: Hit, body: String) -> Row {
        let local = hit.local_created();
        let trimmed = body.trim();
        let text = if trimmed.is_empty() {
            hit.first_line.trim().to_owned()
        } else {
            trimmed.to_owned()
        };
        Row {
            key: hit.path.to_string_lossy().replace('/', "\u{2215}"),
            time: format!("{:02}:{:02}", local.hour(), local.minute()),
            text,
            id: hit.id,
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

    fn note_key(&self, notes_root: Option<&std::path::Path>) -> NoteKey {
        match self.id {
            Some(id) => NoteKey::Id(id),
            None => NoteKey::Path(
                notes_root
                    .and_then(|root| self.path.strip_prefix(root).ok())
                    .unwrap_or(&self.path)
                    .to_path_buf(),
            ),
        }
    }
}

/// A day's list as the index answered it.
pub struct Day {
    headings: BTreeMap<usize, String>,
    /// A moment on the day, in the Mac's time zone.
    pub on: Zoned,
    pub today: bool,
    /// "Today", "Yesterday", or the date, as "Mon 17 Nov".
    pub header: String,
    pub rows: Vec<Row>,
    /// The newest note the list could show on any day, which ⌘E edits after a restart.
    pub newest: Option<PathBuf>,
}

type Snapshot = (
    Vec<sigil_index::Capture>,
    BTreeMap<NoteKey, usize>,
    Connections,
);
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
    headings: BTreeMap<usize, String>,
    pub captures_changed: bool,
    pub captures: Vec<sigil_index::Capture>,
    pub by_key: BTreeMap<NoteKey, usize>,
    bodies: Latest<BTreeMap<NoteId, String>>,
    pub originals: BTreeMap<NoteId, String>,
    pub connections: Connections,
    latest: Latest<(Day, Option<Snapshot>)>,
    refresh_pending: std::cell::Cell<bool>,
    paths: Option<Paths>,
}

impl Notes {
    pub fn set_waker(&self, waker: rune::Waker) {
        self.bodies.set_waker(waker.clone());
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

    /// Whether the list shows today, past which there is no later day.
    pub fn is_on_today(&self) -> bool {
        self.shown.is_none() || self.on_today
    }

    /// Jumps straight to `day` (for Summary's `notes` action) and requests that day's notes.
    pub fn jump_to_day(&mut self, day: Zoned) {
        self.shown = Some(day);
        self.on_today = false;
        self.steps = 0;
        self.request();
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
        self.read(false);
        true
    }

    /// Reads the index off the UI thread, after it catches up with `notes/`.
    pub fn request(&self) {
        self.read(true)
    }
    fn read(&self, refresh: bool) {
        // A day step can supersede an in-flight write refresh. Carry that request
        // through until the new captures have actually landed.
        let refresh = refresh || !self.loaded || self.refresh_pending.get();
        self.refresh_pending.set(refresh);
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let (from, steps) = (self.shown.clone(), self.steps);
        self.latest.request_opt(paths, move |paths| {
            let read = Index::open_or_rebuild(&paths, |index| {
                let now = sigil_hooks::overview::clock();
                let day = list(index, from.as_ref(), steps, &now)?;
                if !refresh {
                    return Ok((day, None));
                }
                let captures = index.captures(now.timestamp())?;
                let by_key = captures
                    .iter()
                    .enumerate()
                    .map(|(i, c)| (capture_key(&paths, c), i))
                    .collect();
                let connections = Connections::build(&captures);
                Ok((day, Some((captures, by_key, connections))))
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

    pub fn request_originals(&self, ids: Vec<NoteId>) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let files: Vec<_> = ids
            .into_iter()
            .filter_map(|id| Some((id, self.capture(&NoteKey::Id(id))?.path.clone())))
            .collect();
        self.bodies.request_opt(files, move |files| {
            let store = sigil_core::Store::new(paths);
            Some(
                files
                    .into_iter()
                    .filter_map(|(id, path)| {
                        let (_, note) = store.read(&path).ok()?;
                        (note.id() == Some(id)).then(|| (id, note.body().trim().to_owned()))
                    })
                    .collect(),
            )
        });
    }
    pub fn take_originals(&mut self) -> bool {
        if let Some(bodies) = self.bodies.take() {
            self.originals = bodies;
            true
        } else {
            false
        }
    }

    pub fn take(&mut self) -> bool {
        let Some((day, snapshot)) = self.latest.take() else {
            return false;
        };
        self.captures_changed = snapshot.is_some();
        if let Some((captures, by_key, connections)) = snapshot {
            self.refresh_pending.set(false);
            self.connections = connections;
            self.captures = captures;
            self.by_key = by_key;
        }
        self.show(day);
        true
    }

    pub fn capture(&self, key: &NoteKey) -> Option<&sigil_index::Capture> {
        self.captures.get(*self.by_key.get(key)?)
    }

    pub fn show(&mut self, day: Day) {
        self.headings = day.headings;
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

fn capture_key(paths: &Paths, c: &sigil_index::Capture) -> NoteKey {
    c.id.map(NoteKey::Id).unwrap_or_else(|| {
        NoteKey::Path(
            c.path
                .strip_prefix(&paths.notes)
                .unwrap_or(&c.path)
                .to_owned(),
        )
    })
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
            Some(_) | None if toward == Toward::Later => {
                on = now.clone();
                break;
            }
            Some(_) | None => break,
        }
    }
    if on.date() > now.date() {
        on = now.clone();
    }
    let mut rows: Vec<_> = index
        .day_with_body(&on, &LISTED)?
        .into_iter()
        .map(|(hit, body)| Row::new(hit, body))
        .collect();
    let mut headings = BTreeMap::new();
    let mut heading = header(on.date(), now.date());
    if on.date() == now.date() {
        let mut cursor = on.clone();
        let mut days = usize::from(!rows.is_empty());
        while days < 3 {
            let Some(day) = index.day_beside(&cursor, Toward::Earlier, &LISTED)? else {
                break;
            };
            let label = header(day.date(), now.date());
            if rows.is_empty() {
                heading = "Recent".to_owned();
            }
            headings.insert(rows.len(), label);
            rows.extend(
                index
                    .day_with_body(&day, &LISTED)?
                    .into_iter()
                    .map(|(hit, body)| Row::new(hit, body)),
            );
            cursor = day;
            days += 1;
        }
    }
    let newest = index.search(&Query {
        kinds: LISTED.to_vec(),
        limit: 1,
        ..Query::default()
    })?;
    Ok(Day {
        newest: newest.into_iter().next().map(|hit| hit.path),
        today: on.date() == now.date(),
        header: heading,
        headings,
        on,
        rows,
    })
}

/// The first `http://` or `https://` address in `text`, without the punctuation that closes
/// the sentence or brackets around it.
pub fn first_url(text: &str) -> Option<&str> {
    text.split_whitespace().find_map(|word| {
        let (at, scheme) = ["http://", "https://"]
            .into_iter()
            .filter_map(|scheme| word.find(scheme).map(|at| (at, scheme)))
            .min()?;
        let mut url = &word[at..];
        while let Some(last) = url.chars().next_back() {
            // A `)` that closes one inside the address, as Wikipedia's do, is part of it.
            let closes_own = last == ')' && url.matches('(').count() >= url.matches(')').count();
            if closes_own || !".,:;!?)]}>'\"`".contains(last) {
                break;
            }
            url = &url[..url.len() - last.len_utf8()];
        }
        (url.len() > scheme.len()).then_some(url)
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
    let shown = col().child(day_header(notes));
    match (notes.rows.len(), notes.loaded) {
        (0, true) if notes.on_today => shown.child(empty_line("Nothing captured today yet.")),
        (0, true) => shown.child(empty_line("Nothing captured that day.")),
        (0, false) => shown,
        (count, _) => shown.child(rows(count, notes.generation)),
    }
}

/// The day's name between the keys that step to the days beside it.
fn day_header(notes: &Notes) -> El {
    row()
        .gap(4.0)
        .items_start()
        .child(label(&notes.header))
        .child(day_button("day-prev", "‹", Toward::Earlier, true).ml(6.0))
        .child(day_button(
            "day-next",
            "›",
            Toward::Later,
            !notes.is_on_today(),
        ))
}

/// Without a later day, `›` is drawn faint and takes no click.
fn day_button(key: &'static str, glyph: &'static str, toward: Toward, live: bool) -> El {
    let ink = Color::from(INK_3);
    let button = row()
        .key(key)
        .w(DAY_BUTTON)
        .h(16.0)
        .center_y()
        .justify_center()
        .radius(5.0)
        .child(
            text(glyph)
                .font(DAY_TYPE)
                .color(if live { INK_2.into() } else { ink.alpha(0.35) }),
        );
    if !live {
        return button;
    }
    button
        .role("button")
        .focusable(false)
        .preserve_focus_on_press(true)
        .hover(Color::WHITE.alpha(0.06))
        .cursor(Cursor::Pointer)
        .on_press(move |host: &mut Host, tx: &mut Tx| {
            let effects = host.panel.step_notes_day(toward);
            host.run(effects, tx);
            tx.focus("field", false);
        })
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

fn row_at(s: &Host, at: usize) -> El {
    let line = &s.panel.tabs.notes.rows[at];
    let note = note_row(s, line, s.panel.tabs.picked.as_ref() == Some(&line.path));
    match s.panel.tabs.notes.headings.get(&at) {
        Some(day) => col()
            .child(
                section_label(&format!("day-{at}"), day)
                    .ml(PICK_PAD)
                    .mb(5.)
                    .mt(3.),
            )
            .child(note),
        None => note,
    }
}

/// One line, the note's first, and the picked note opened to all of its text. Hovering cross-fades
/// the right-hand stream tag into quiet actions without shifting layout.
pub fn note_row(s: &Host, line: &Row, picked: bool) -> El {
    let tabs = &s.panel.tabs;
    let editing = s.panel.editing_note_path() == Some(line.path.as_path());
    let picked = editing || picked;
    let fill = if editing {
        SEG_ON.into()
    } else if picked {
        SEG.into()
    } else {
        Color::TRANSPARENT
    };
    let words = if picked {
        text(line.text.clone())
            .key("title")
            .font(LIST.text)
            .color(INK.into())
            .wrap_anywhere()
            .max_lines(11)
    } else {
        text(line.first_line().to_owned())
            .key("title")
            .font(LIST.text)
            .color(INK.into())
            .truncate()
            .shrink()
    };
    let notes_root = tabs.notes.paths.as_ref().map(|p| p.notes.as_path());
    let stream_tag = tabs
        .today_summary
        .stream_for(&line.note_key(notes_root))
        .map(str::to_owned);
    let url = first_url(&line.text).map(str::to_owned);
    let right_slot = right_meta_or_actions(&line.path, editing, stream_tag, url);

    let click_path = line.path.clone();
    let double_path = line.path.clone();
    row()
        .w_full()
        .px(PICK_PAD)
        .py(LIST.pad)
        .gap(LIST.gap)
        .items_start()
        .radius(7.0)
        .fill(fill)
        .hover_group()
        .hover(if picked {
            Color::from(SEG_ON)
        } else {
            Color::WHITE.alpha(0.025)
        })
        .cursor(Cursor::Pointer)
        .focusable(false)
        .preserve_focus_on_press(true)
        .on_press(move |host: &mut Host, tx: &mut Tx| {
            let effects = host.panel.press_note_row(click_path.clone());
            host.run(effects, tx);
            tx.focus("field", false);
        })
        .on_double_press(move |host: &mut Host, tx: &mut Tx| {
            let effects = host.panel.edit_note_row(double_path.clone());
            host.run(effects, tx);
            tx.focus("field", false);
        })
        .child(
            text(line.time.clone())
                .font(LIST.lead)
                .color(INK_3.into())
                .w(LIST.lead_width)
                .truncate()
                .shrink_by(0.0),
        )
        .child(col().grow(1.0).shrink().min_w(0.0).child(words))
        .child(right_slot)
}

fn right_meta_or_actions(
    path: &std::path::Path,
    editing: bool,
    stream_tag: Option<String>,
    url: Option<String>,
) -> El {
    let meta = if editing {
        Some(("editing".to_owned(), ORANGE))
    } else {
        stream_tag.map(|name| (name, INK_3))
    };
    let meta_layer = row()
        .absolute(0.0, 0.0)
        .w(RIGHT_WIDTH)
        .h(20.0)
        .center_y()
        .group_opacity(1.0, 0.0)
        .child(spacer())
        .children(meta.map(|(words, ink)| {
            text(words)
                .key("stream-tag")
                .font(TAG_TYPE)
                .color(ink.into())
                .truncate()
        }));

    let edit_path = path.to_path_buf();
    let open_path = path.to_path_buf();
    let del_path = path.to_path_buf();
    let link = url.map(|url| {
        let path = path.to_path_buf();
        hover_action("link", move |host: &mut Host, tx: &mut Tx| {
            let effects = host.panel.link_note_row(path.clone(), url.clone());
            host.run(effects, tx);
            tx.focus("field", false);
        })
    });
    let actions_layer = row()
        .absolute(0.0, 0.0)
        .w(RIGHT_WIDTH)
        .h(20.0)
        .center_y()
        .gap(4.0)
        .group_opacity(0.0, 1.0)
        .child(spacer())
        .children(link)
        .child(hover_action("edit", move |host: &mut Host, tx: &mut Tx| {
            let effects = host.panel.edit_note_row(edit_path.clone());
            host.run(effects, tx);
            tx.focus("field", false);
        }))
        .child(hover_action("open", move |host: &mut Host, tx: &mut Tx| {
            let effects = host.panel.open_note_row(open_path.clone());
            host.run(effects, tx);
            tx.focus("field", false);
        }))
        .child(hover_action("del", move |host: &mut Host, tx: &mut Tx| {
            let effects = host.panel.trash_note_row(del_path.clone());
            host.run(effects, tx);
            tx.focus("field", false);
        }));

    el().w(RIGHT_WIDTH)
        .h(20.0)
        .child(meta_layer)
        .child(actions_layer)
}

fn hover_action(label: &'static str, press: impl Fn(&mut Host, &mut Tx) + 'static) -> El {
    row()
        .key(format!("action-{label}"))
        .role("button")
        .focusable(false)
        .preserve_focus_on_press(true)
        .px(6.0)
        .py(1.0)
        .radius(5.0)
        .hover(Color::WHITE.alpha(0.05))
        .cursor(Cursor::Pointer)
        .on_press(press)
        .child(text(label).font(ACTION_TYPE).color(INK_2.into()))
}

#[cfg(test)]
#[path = "notes_tests.rs"]
mod tests;

#[cfg(test)]
impl Day {
    /// Today's list, as other tests land it.
    pub fn today(rows: Vec<Row>) -> Day {
        Day {
            headings: BTreeMap::new(),
            on: Zoned::now(),
            today: true,
            newest: rows.first().map(|row: &Row| row.path.clone()),
            header: "Today".to_owned(),
            rows,
        }
    }
}
