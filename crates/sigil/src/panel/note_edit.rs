//! Editing a saved note in the field. The note's text is `panel.value`, like a Settings value,
//! so the capture draft in `panel.edit` and its autosave are never touched. The shell reads the
//! note's body before the edit starts, and the background writer rewrites it after every commit
//! handed over before, so a save never races the commit that made the note. An open edit ends
//! only with Enter or Esc. Keys that would leave it are held, and a hidden panel keeps it for the
//! next summon, so unsaved text is never dropped.

use std::path::PathBuf;
use std::time::Instant;

use rune::{Key, KeyEvent, Tx};
use sigil_core::{Edit, NoteKind, Parsed, Store};

use super::Host;
use super::editing::{Mode, Target};
use super::state::{Effect, Panel};
use super::tabs::Tab;
use super::tabs::settings::short_reason;
use super::toast::{self, Toast};

impl Panel {
    /// Whether the field holds note text, which may run over several lines, rather than a
    /// Settings value, which is one.
    pub fn multi_line(&self) -> bool {
        matches!(
            self.mode,
            Mode::Capture
                | Mode::Editing {
                    target: Target::Note { .. } | Target::FollowUp { .. },
                    ..
                }
        )
    }

    pub(super) fn editing_note(&self) -> bool {
        self.editing_note_path().is_some()
            || matches!(
                self.mode,
                Mode::Editing {
                    target: Target::FollowUp { .. },
                    ..
                }
            )
    }

    /// The path of the note currently open in the edit field, if any.
    pub fn editing_note_path(&self) -> Option<&std::path::Path> {
        match &self.mode {
            Mode::Editing {
                target: Target::Note { path },
                ..
            } => Some(path.as_path()),
            _ => None,
        }
    }

    /// Single click on a note row, in the Notes list or a search: picks and expands it, and a
    /// click on the picked row lets it go. Held while a note edit is open.
    pub fn press_note_row(&mut self, path: PathBuf) -> Vec<Effect> {
        if self.holds_note() {
            return Vec::new();
        }
        if self.mode == Mode::Searching {
            self.search.toggle(path);
            return Vec::new();
        }
        if self.mode != Mode::Capture {
            self.cancel_edit();
        }
        self.tabs.picked = (self.tabs.picked.as_ref() != Some(&path)).then_some(path);
        Vec::new()
    }

    /// Double click or clicking the hover `edit` button on a Notes list row.
    pub fn edit_note_row(&mut self, path: PathBuf) -> Vec<Effect> {
        if self.holds_note() {
            return Vec::new();
        }
        // A search stays up until the note's text is read, which then takes the field.
        if self.mode == Mode::Searching {
            self.search.picked = Some(path.clone());
        } else {
            if self.mode != Mode::Capture {
                self.cancel_edit();
            }
            self.tabs.picked = Some(path.clone());
        }
        vec![Effect::EditNote(path)]
    }

    /// Clicking the hover `open` button (or ⌘-clicking) on a Notes list row.
    pub fn open_note_row(&mut self, path: PathBuf) -> Vec<Effect> {
        if self.holds_note() {
            return Vec::new();
        }
        self.pick_note_row(path.clone());
        vec![Effect::Open(path)]
    }

    /// Clicking the hover `link` button on a note row whose text holds a web address.
    pub fn link_note_row(&mut self, path: PathBuf, url: String) -> Vec<Effect> {
        if self.holds_note() {
            return Vec::new();
        }
        self.pick_note_row(path);
        vec![Effect::OpenUrl(url)]
    }

    fn pick_note_row(&mut self, path: PathBuf) {
        if self.mode == Mode::Searching {
            self.search.picked = Some(path);
        } else {
            self.tabs.picked = Some(path);
        }
    }

    /// ⌘E or Enter on a picked note: the note to edit, or with nothing picked the one saved
    /// last. After a restart nothing was saved in this process, so the newest note the Notes
    /// list can show stands in. An edit already open is never replaced.
    pub(super) fn note_to_edit(&self, picked: Option<PathBuf>) -> Option<Effect> {
        if self.mode != Mode::Capture {
            return None;
        }
        picked
            .or_else(|| self.last_saved.clone())
            .or_else(|| self.tabs.notes.newest.clone())
            .map(Effect::EditNote)
    }

    /// Whether an open note edit holds the panel against leaving it, saying how to end it.
    pub(super) fn holds_note(&mut self) -> bool {
        if !self.editing_note() {
            return false;
        }
        self.problem = Some("↵ save or esc cancel first".to_owned());
        true
    }

    /// The shell read the note's body, so the field now edits it, with the caret at its end.
    pub fn start_note_edit(&mut self, path: PathBuf, body: &str) {
        self.cancel_edit();
        self.start_editing(Target::Note { path }, body.trim_end().to_owned());
        self.value.set_caret(self.value.text.len());
    }

    /// Enter while editing a note hands the text to the writer and gives the field back to the
    /// capture draft at once, as a capture's Enter does, so the next keys never land in a note
    /// that is being saved. A note left with no text is refused, because an edit never
    /// deletes a note. The pick was for this edit, so ⌘E goes back to the note saved last.
    pub(super) fn submit_note(&mut self, path: PathBuf) -> Vec<Effect> {
        let body = self.value.text.trim_end().to_owned();
        if body.trim().is_empty() {
            self.problem = Some("A note needs some text · esc cancel".to_owned());
            return Vec::new();
        }
        self.cancel_edit();
        if self.tabs.picked.as_ref() == Some(&path) {
            self.tabs.picked = None;
        }
        vec![Effect::SaveNote { path, body }]
    }

    pub fn on_note_saved(&mut self, now: Instant) -> Vec<Effect> {
        self.toast = Some(Toast::saved(now));
        vec![Effect::Wake(toast::SHOWN_FOR)]
    }

    /// The writer refused the edit. Its text comes back into the field for another try, unless
    /// the field already holds something else, as a failed capture does.
    pub fn on_note_failed(&mut self, edit: Edit, reason: &str) {
        if matches!(self.mode, Mode::Capture | Mode::Searching) && self.edit.text.is_empty() {
            self.start_note_edit(edit.path, &edit.body);
        }
        self.problem = Some(short_reason(reason));
    }
}

/// The keys that switch the tab or start another edit: Tab, ⌘1 to ⌘4, ⌘, and ⌘E.
pub(super) fn leaves_note(event: &KeyEvent) -> bool {
    let mods = event.mods;
    match event.key {
        Key::Tab => !(mods.cmd || mods.alt || mods.ctrl),
        Key::Command(c) => {
            mods.cmd
                && !(mods.shift || mods.alt || mods.ctrl)
                && (c == ',' || c == 'e' || Tab::ALL.iter().any(|tab| tab.digit() == c))
        }
        _ => false,
    }
}

impl Host {
    /// Reads the note on the UI thread, which for one small Markdown file costs well under a
    /// millisecond. A note the panel does not edit opens in the default app instead, and a file
    /// that is gone drops its row.
    pub(super) fn edit_note(&mut self, path: PathBuf, tx: &mut Tx) {
        match Store::new(self.paths.clone()).read(&path) {
            Ok((_, Parsed::Note(note))) if note.kind != NoteKind::AgentSession => {
                self.panel.start_note_edit(path, &note.body);
                self.panel
                    .sync_field_grow(self.now(tx), super::opening::animates());
            }
            Ok(_) => self.run([Effect::Open(path)], tx),
            Err(error) => {
                eprintln!("sigil panel: note not read for editing: {error}");
                self.panel.forget_note(&path);
                self.panel.tabs.refresh();
            }
        }
    }
}

#[cfg(test)]
#[path = "note_edit_tests.rs"]
mod tests;
