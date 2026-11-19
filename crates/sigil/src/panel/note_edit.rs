//! Editing a saved note in the field. The note's text is `panel.value`, like a Settings value,
//! so the capture draft in `panel.edit` and its autosave are never touched. The shell reads the
//! note's body before the edit starts, and the background writer rewrites it after every commit
//! handed over before, so a save never races the commit that made the note.

use std::path::PathBuf;
use std::time::Instant;

use rune::Tx;
use sigil_core::{Edit, NoteKind, Parsed, Store};

use super::Host;
use super::editing::{Mode, Target};
use super::state::{Effect, Panel};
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
                    target: Target::Note { .. },
                    ..
                }
        )
    }

    /// ⌘E or Enter on a picked note: the note to edit, or with nothing picked the one saved last.
    pub(super) fn note_to_edit(&self, picked: Option<PathBuf>) -> Option<Effect> {
        picked
            .or_else(|| self.last_saved.clone())
            .map(Effect::EditNote)
    }

    /// The shell read the note's body, so the field now edits it, with the caret at its end.
    pub fn start_note_edit(&mut self, path: PathBuf, body: &str) {
        self.cancel_edit();
        self.start_editing(Target::Note { path }, body.trim_end().to_owned());
        self.value.set_caret(self.value.text.len());
    }

    /// Enter while editing a note hands the text to the writer and gives the field back to the
    /// capture draft at once, as a capture's Enter does, so the next keys never land in a note
    /// that is being saved. A note left with no text is refused, because the panel never
    /// deletes notes. The pick was for this edit, so ⌘E goes back to the note saved last.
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
        if self.mode == Mode::Capture && self.edit.text.is_empty() {
            self.start_note_edit(edit.path, &edit.body);
        }
        self.problem = Some(short_reason(reason));
    }
}

impl Host {
    /// Reads the note on the UI thread, which for one small Markdown file costs well under a
    /// millisecond. A note the panel does not edit opens in the default app instead, and a file
    /// that is gone drops its row.
    pub(super) fn edit_note(&mut self, path: PathBuf, tx: &mut Tx) {
        match Store::new(self.paths.clone()).read(&path) {
            Ok((_, Parsed::Note(note))) if note.kind != NoteKind::AgentSession => {
                self.panel.start_note_edit(path, &note.body)
            }
            Ok(_) => self.run([Effect::Open(path)], tx),
            Err(error) => {
                eprintln!("sigil panel: note not read for editing: {error}");
                self.panel.tabs.forget(&path);
                self.panel.tabs.refresh();
            }
        }
    }
}

#[cfg(test)]
#[path = "note_edit_tests.rs"]
mod tests;
