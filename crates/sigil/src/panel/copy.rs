//! ⌘C with nothing typed copies the picked note, thread or stream with enough around it to paste
//! elsewhere. With text in the field, ⌘C stays the field's own copy.

use rune::{Key, KeyEvent};

use super::editing::Mode;
use super::state::{Effect, Panel};
use super::tabs::notes::Row;
use super::tabs::{Tab, View};
use crate::summary::view::{Brief, SummaryPick};
use crate::summary::{StreamId, ThreadId};

impl Panel {
    /// `None` leaves ⌘C to the system, as when nothing is picked.
    pub(super) fn copy_key(&mut self, event: &KeyEvent) -> Option<Vec<Effect>> {
        let mods = event.mods;
        let cmd_alone = mods.cmd && !(mods.shift || mods.alt || mods.ctrl);
        if !(cmd_alone && matches!(event.key, Key::Command('c'))) {
            return None;
        }
        let words = match self.mode {
            Mode::Capture if self.edit.text.is_empty() => self.picked_context(),
            Mode::Searching if self.value.text.is_empty() => {
                self.search.picked_row().map(note_context)
            }
            _ => None,
        }?;
        Some(vec![Effect::Copy(words)])
    }

    /// What is picked on the Notes tab, in its list or its Summary.
    fn picked_context(&self) -> Option<String> {
        let tabs = &self.tabs;
        if tabs.tab != Tab::Today {
            return None;
        }
        if tabs.effective_view() == View::List {
            let picked = tabs.picked.as_ref()?;
            let row = tabs.notes.rows.iter().find(|row| row.path == *picked)?;
            return Some(note_context(row));
        }
        let brief = || tabs.today_summary.published().map(|p| &p.brief);
        match tabs.picked_summary_item()? {
            SummaryPick::Thought(id) => tabs.original(id).map(|c| c.title.clone()),
            SummaryPick::Projects => None,
            SummaryPick::Thread(id) => thread_context(brief()?, id),
            SummaryPick::Stream(id) => stream_context(brief()?, id),
        }
    }
}

fn note_context(row: &Row) -> String {
    format!("{}\n\n(sigil note: {})", row.text, row.path.display())
}

/// The title, the detail, and the stream for a thread inside one. A thread on its own and a
/// resting one have no stream to name.
fn thread_context(brief: &Brief, id: ThreadId) -> Option<String> {
    let nested = brief.streams.iter().find_map(|stream| {
        let thread = stream.threads.iter().find(|thread| thread.id == id)?;
        (stream.stream.is_some()).then_some((thread, Some(stream.name.as_str())))
    });
    let (thread, stream) = nested.or_else(|| {
        brief
            .streams
            .iter()
            .filter_map(|stream| stream.standalone.as_ref())
            .chain(&brief.resting)
            .find(|thread| thread.id == id)
            .map(|thread| (thread, None))
    })?;
    let mut words = thread.title.clone();
    if !thread.detail.is_empty() {
        words.push('\n');
        words.push_str(&thread.detail);
    }
    if let Some(stream) = stream {
        words.push_str(&format!("\n(stream: {stream})"));
    }
    Some(words)
}

fn stream_context(brief: &Brief, id: StreamId) -> Option<String> {
    let stream = brief
        .streams
        .iter()
        .find(|stream| stream.stream == Some(id))?;
    let mut words = stream.name.clone();
    for thread in &stream.threads {
        words.push_str(&format!("\n- {}", thread.title));
    }
    Some(words)
}

#[cfg(test)]
#[path = "copy_tests.rs"]
mod tests;
