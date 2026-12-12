//! ⌘F searches every note from the field. The words are `panel.value`, like a note edit, so the
//! capture draft in `panel.edit` is never touched. The tabs are left as they are and the results
//! take the body's place, so Esc brings back the tab and view that were showing.

use std::path::{Path, PathBuf};

use jiff::Zoned;
use rune::{Key, KeyEvent, Latest};
use sigil_core::{Parsed, Paths, Store};
use sigil_index::{Index, Query};

use super::editing::Mode;
use super::state::{Effect, Panel};
use super::tabs::Tab;
use super::tabs::notes::{LISTED, Row, first_url};

/// The most results one search lists.
const LIMIT: usize = 50;

#[derive(Default)]
pub struct SearchState {
    /// Best match first, or newest first while nothing is typed.
    pub rows: Vec<Row>,
    /// The picked result, apart from the Notes list's pick so that one survives the search.
    pub picked: Option<PathBuf>,
    /// An answer has landed since the search opened, so an empty `rows` means no match.
    pub loaded: bool,
    /// Counts the answers that landed, so the virtual list rebuilds its rows.
    pub generation: u64,
    aliases: Vec<(String, Row)>,
    asked: String,
    shown_for: String,
    latest: Latest<(String, Vec<Row>)>,
    paths: Option<Paths>,
}

impl SearchState {
    pub fn set_waker(&self, waker: rune::Waker) {
        self.latest.set_waker(waker);
    }

    pub fn attach(&mut self, paths: Paths) {
        self.paths = Some(paths);
    }

    /// Whether the latest query is still in flight, so Enter never acts on stale rows.
    pub fn pending(&self) -> bool {
        !self.loaded || self.asked != self.shown_for
    }

    /// Asks the index off the UI thread. A newer request supersedes this one.
    pub fn query(&mut self, words: &str) {
        let trimmed = words.trim().to_owned();
        self.asked = trimmed.clone();
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let terms = trimmed.to_lowercase();
        let aliases: Vec<_> = self
            .aliases
            .iter()
            .filter(|(title, _)| {
                !terms.is_empty() && terms.split_whitespace().all(|w| title.contains(w))
            })
            .take(LIMIT)
            .map(|(_, row)| row.clone())
            .collect();
        self.latest
            .request_opt((paths, trimmed), move |(paths, words)| {
                find(&paths, &words, &sigil_hooks::overview::clock())
                    .map(|mut rows| {
                        for mut alias in aliases {
                            if rows.len() == LIMIT {
                                break;
                            }
                            if !rows.iter().any(|r| r.path == alias.path)
                                && let Ok((_, note)) = Store::new(paths.clone()).read(&alias.path)
                                && note.id() == alias.id
                            {
                                if !note.body().trim().is_empty() {
                                    alias.text = note.body().trim().to_owned();
                                }
                                rows.push(alias);
                            }
                        }
                        (words, rows)
                    })
                    .inspect_err(|error| eprintln!("sigil panel: notes were not searched: {error}"))
                    .ok()
            });
    }

    pub fn take(&mut self) -> bool {
        let Some((words, rows)) = self.latest.take() else {
            return false;
        };
        self.apply_rows(rows, words);
        true
    }

    /// Lands an answer with its first row picked, so Enter acts on the best match.
    #[cfg(test)]
    pub fn show(&mut self, rows: Vec<Row>) {
        let asked = self.asked.clone();
        self.apply_rows(rows, asked);
    }

    fn apply_rows(&mut self, rows: Vec<Row>, for_words: String) {
        self.picked = rows.first().map(|row| row.path.clone());
        self.rows = rows;
        self.loaded = true;
        self.shown_for = for_words;
        self.generation += 1;
    }

    fn reset(&mut self) {
        self.rows.clear();
        self.picked = None;
        self.loaded = false;
        self.asked.clear();
        self.shown_for.clear();
        self.generation += 1;
    }

    pub fn picked_row(&self) -> Option<&Row> {
        let picked = self.picked.as_ref()?;
        self.rows.iter().find(|row| row.path == *picked)
    }

    /// A click picks a row, and a click on the picked row lets it go.
    pub fn toggle(&mut self, path: PathBuf) {
        self.picked = (self.picked.as_ref() != Some(&path)).then_some(path);
    }

    /// Drops the row of a note that turned out to be gone.
    pub fn forget(&mut self, path: &Path) {
        let before = self.rows.len();
        self.rows.retain(|row| row.path != path);
        if self.rows.len() != before {
            self.generation += 1;
        }
        if self.picked.as_deref() == Some(path) {
            self.picked = None;
        }
    }

    /// Moves the pick one row, wrapping at both ends, and returns the picked row's element key.
    fn step(&mut self, backwards: bool) -> Option<String> {
        let count = self.rows.len();
        if count == 0 {
            return None;
        }
        let at = self
            .picked
            .as_ref()
            .and_then(|picked| self.rows.iter().position(|row| row.path == *picked));
        let next = match (at, backwards) {
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(at), false) => (at + 1) % count,
            (Some(at), true) => (at + count - 1) % count,
        };
        self.picked = Some(self.rows[next].path.clone());
        Some(self.rows[next].key.clone())
    }
}

/// The notes that hold every word, or the newest ones when there are none. The index keeps only
/// a snippet for a search, so each hit's text is read from its file.
fn find(paths: &Paths, words: &str, now: &Zoned) -> sigil_index::Result<Vec<Row>> {
    let query = Query {
        terms: words.to_owned(),
        kinds: LISTED.to_vec(),
        limit: LIMIT,
        ..Query::default()
    };
    let hits = Index::open_or_rebuild(paths, |index| index.search(&query))?.value;
    let store = Store::new(paths.clone());
    Ok(hits
        .into_iter()
        .map(|hit| {
            let body = match store.read(&hit.path) {
                Ok((_, Parsed::Note(note))) => note.body,
                _ => hit.snippet.clone(),
            };
            let local = hit.local_created();
            let mut row = Row::new(hit, body);
            // Results span days, so an older note shows its date where today's shows its time.
            if local.date() != now.date() {
                row.time = local.strftime("%-d %b").to_string();
            }
            row
        })
        .collect())
}

impl Panel {
    /// Closes an open search, as a click on the tabs does.
    pub fn leave_search(&mut self) {
        if self.mode == Mode::Searching {
            self.cancel_edit();
        }
    }

    pub(super) fn start_search(&mut self) {
        self.cancel_edit();
        self.mode = Mode::Searching;
        self.value.focused = true;
        self.search.reset();
        self.search.aliases.clear();
        if let Some(published) = self.tabs.today_summary.published() {
            let brief = &published.brief;
            for thread in brief
                .streams
                .iter()
                .chain(&brief.parked)
                .flat_map(|s| s.threads.iter().chain(&s.standalone))
                .chain(&brief.resting)
            {
                let Some(c) = thread
                    .latest_capture
                    .as_ref()
                    .and_then(|k| self.tabs.notes.capture(k))
                else {
                    continue;
                };
                let now = sigil_hooks::overview::clock();
                let local = c.created.to_zoned(now.time_zone().clone());
                self.search.aliases.push((
                    thread.title.to_lowercase(),
                    Row {
                        id: c.id,
                        path: c.path.clone(),
                        text: c.title.clone(),
                        time: local
                            .strftime(if local.date() == now.date() {
                                "%H:%M"
                            } else {
                                "%-d %b"
                            })
                            .to_string(),
                        key: c.path.to_string_lossy().replace('/', "∕"),
                    },
                ));
            }
        }
        self.search.query("");
    }

    /// Whether an answer landed that the open search shows.
    pub(super) fn take_search(&mut self) -> bool {
        self.search.take() && self.mode == Mode::Searching
    }

    /// A note that turned out to be gone leaves every list.
    pub(super) fn forget_note(&mut self, path: &Path) {
        self.tabs.forget(path);
        self.search.forget(path);
    }

    /// Enter edits the picked result, or the first one when none is picked. While the latest query
    /// has not landed yet, Enter does nothing so it never edits a stale result.
    pub(super) fn edit_search_pick(&mut self) -> Vec<Effect> {
        if self.search.pending() {
            return Vec::new();
        }
        let row = self
            .search
            .picked_row()
            .or_else(|| self.search.rows.first());
        row.map(|row| Effect::EditNote(row.path.clone()))
            .into_iter()
            .collect()
    }

    /// A key the field heard while searching. `None` leaves it to the field's editor, or, once a
    /// tab key has closed the search, to the tabs.
    pub(super) fn searching_key(&mut self, event: &KeyEvent) -> Option<Vec<Effect>> {
        let mods = event.mods;
        let bare = !(mods.shift || mods.cmd || mods.alt || mods.ctrl);
        let cmd = mods.cmd && !(mods.alt || mods.ctrl);
        let cmd_alone = cmd && !mods.shift;
        self.problem = None;
        match event.key {
            Key::Up | Key::Down if bare => {
                let key = self.search.step(matches!(event.key, Key::Up));
                Some(key.map(Effect::RevealRow).into_iter().collect())
            }
            Key::Enter if bare => Some(self.edit_search_pick()),
            Key::Command('e') if cmd_alone => Some(self.edit_search_pick()),
            Key::Command('o') if cmd_alone => {
                let path = self.search.picked_row().map(|row| row.path.clone());
                Some(path.map(Effect::Open).into_iter().collect())
            }
            Key::Command('o') if cmd => {
                let url = self
                    .search
                    .picked_row()
                    .and_then(|row| first_url(&row.text));
                Some(
                    url.map(|url| Effect::OpenUrl(url.to_owned()))
                        .into_iter()
                        .collect(),
                )
            }
            // With words in the search box, ⌘⌫ edits them and ⌘⇧⌫ removes the picked result; with
            // an empty box, ⌘⌫ removes the picked result too.
            Key::Backspace
                if !self.search.pending()
                    && ((cmd && mods.shift) || (cmd_alone && self.value.text.is_empty())) =>
            {
                let path = self.search.picked_row().map(|row| row.path.clone());
                path.map(|path| self.trash_note_row(path))
            }
            Key::Command('f') if cmd_alone => {
                self.value.set_selection(0, self.value.text.len());
                Some(Vec::new())
            }
            Key::Tab if !(mods.cmd || mods.alt || mods.ctrl) => {
                self.cancel_edit();
                None
            }
            Key::Command(c)
                if cmd_alone && (c == ',' || Tab::ALL.iter().any(|tab| tab.digit() == c)) =>
            {
                self.cancel_edit();
                None
            }
            _ => self.copy_key(event),
        }
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
