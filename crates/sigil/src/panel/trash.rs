//! Removing a note from the Notes list or a search, and ⌘Z to put it back. The note goes to the
//! macOS Trash through the background writer, after every commit and edit handed over before, so
//! none of them can write it back.

use std::mem;
use std::path::{Path, PathBuf};
use std::time::Instant;

use rune::{Key, KeyEvent};

use super::Host;
use super::editing::Mode;
use super::state::{Effect, Panel};
use super::tabs::settings::short_reason;
use super::toast::{self, Toast};
use crate::app::trash::{trash_note, validate_removable_note};

/// The note removed last, while ⌘Z can still put it back.
#[derive(Clone, Debug, PartialEq)]
pub struct TrashedUndo {
    pub from: PathBuf,
    pub trashed_to: PathBuf,
    pub until: Instant,
    /// The search's words at the removal. While they stand, ⌘Z is still about the note.
    pub searched: Option<String>,
}

impl Panel {
    /// ⌘⌫ or the hover `del` on a note row. Held while a note edit is open.
    pub fn trash_note_row(&mut self, path: PathBuf) -> Vec<Effect> {
        if self.holds_note() {
            return Vec::new();
        }
        vec![Effect::TrashNote(path)]
    }

    /// ⌘Z with nothing typed puts the removed note back, and so does ⌘Z in a search whose words
    /// have not changed since, because a search removes a result with its words still typed.
    /// With other text in the field, or nothing to put back, the key stays the editor's undo.
    pub(super) fn undo_trash_key(&mut self, event: &KeyEvent) -> Option<Vec<Effect>> {
        let mods = event.mods;
        let cmd_alone = mods.cmd && !(mods.shift || mods.alt || mods.ctrl);
        let untouched = match self.mode {
            Mode::Capture => self.edit.text.is_empty(),
            Mode::Searching => {
                let undo = self.last_trash.as_ref();
                self.value.text.is_empty()
                    || undo.and_then(|undo| undo.searched.as_ref()) == Some(&self.value.text)
            }
            _ => false,
        };
        if !(cmd_alone && untouched && matches!(event.key, Key::Command('z'))) {
            return None;
        }
        let undo = self.last_trash.take()?;
        self.problem = None;
        self.toast = None;
        Some(vec![Effect::RestoreTrash {
            from: undo.trashed_to,
            to: undo.from,
        }])
    }

    pub fn on_trashed(&mut self, now: Instant, from: PathBuf, trashed_to: PathBuf) -> Vec<Effect> {
        self.forget_note(&from);
        if self.last_saved.as_ref() == Some(&from) {
            self.last_saved = None;
        }
        self.last_trash = Some(TrashedUndo {
            from,
            trashed_to,
            until: now + toast::UNDO_FOR,
            searched: (self.mode == Mode::Searching).then(|| self.value.text.clone()),
        });
        self.toast = Some(Toast::trashed(now));
        self.reread_notes();
        vec![Effect::Wake(toast::UNDO_FOR)]
    }

    pub fn on_restored(&mut self, now: Instant) -> Vec<Effect> {
        self.toast = Some(Toast::restored(now));
        self.reread_notes();
        vec![Effect::Wake(toast::SHOWN_FOR)]
    }

    pub fn on_trash_failed(&mut self, path: &Path, reason: &str) {
        eprintln!("sigil panel: {}: {reason}", path.display());
        self.problem = Some(short_reason(reason));
    }

    /// Ends the undo once its time is up, and says when to look again until then.
    pub fn on_undo_due(&mut self, now: Instant) -> Vec<Effect> {
        match mem::take(&mut self.last_trash) {
            Some(undo) if undo.until > now => {
                let wait = undo.until - now;
                self.last_trash = Some(undo);
                vec![Effect::Wake(wait)]
            }
            _ => Vec::new(),
        }
    }

    fn reread_notes(&mut self) {
        self.tabs.notes.request();
        if self.mode == Mode::Searching {
            self.search.query(&self.value.text);
        }
    }
}

impl Host {
    /// Refuses on the UI thread, which for one small file costs well under a millisecond, and
    /// leaves the move to the writer. The writer gets the row's own path, so undo puts the note
    /// back under the name the lists know.
    pub(super) fn trash_note(&mut self, path: PathBuf) {
        match validate_removable_note(&self.paths, &path) {
            Ok(_) => self.store.trash(path, trash_note),
            Err(reason) => {
                self.panel.on_trash_failed(&path, &reason);
                if !path.exists() {
                    self.panel.forget_note(&path);
                    self.panel.tabs.refresh();
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "trash_tests.rs"]
mod tests;
