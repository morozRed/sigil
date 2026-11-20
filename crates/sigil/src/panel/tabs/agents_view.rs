//! The Agents tab's list: one line per session, its headline and where it stands, and the picked
//! session opened to what it is doing. It draws the strings `agent_card` already built, so a key
//! frame formats nothing and reads no file.

use std::borrow::Cow;

use rune::{El, GrowthSpec, ScrollSpec, col};
use sigil::ui::tokens::{INK, INK_2, INK_3, ORANGE};
use sigil_agents::tracking::Status as Tracking;
use sigil_core::AgentTool;

use super::TabsState;
use super::agent_card::Status;
use crate::panel::Host;
use crate::panel::below::{empty_line, label};
use crate::panel::list_row::{LIST, Line, MAX_HEIGHT, PICK_PAD, ROW_HEIGHT};

pub fn body(state: &TabsState) -> El {
    let agents = &state.agents;
    let shown = col().child(label(if agents.label.is_empty() {
        "Agents"
    } else {
        &agents.label
    }));
    match (agents.rows.len(), agents.loaded) {
        (0, true) => shown.child(empty_line(empty_words(state))),
        (0, false) => shown,
        (count, _) => shown.child(list(count, agents.generation)),
    }
}

/// Why the list is empty, which depends on whether Settings has tracking on.
fn empty_words(state: &TabsState) -> &'static str {
    let Some(read) = state.settings.tracking.as_ref() else {
        return "No agents tracked yet.";
    };
    let on = [AgentTool::ClaudeCode, AgentTool::Codex]
        .into_iter()
        .any(|tool| *read.status(tool) == Tracking::Installed);
    if on {
        "Tracking is on. A Claude Code or Codex session shows here once it starts."
    } else {
        "Nothing is tracked. Turn on tracking in Settings."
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
        .max_h(MAX_HEIGHT)
        .ml(-PICK_PAD)
        .mr(-PICK_PAD)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(rows)
}

fn key(s: &Host, at: usize) -> Cow<'_, str> {
    Cow::Borrowed(&s.panel.tabs.agents.rows[at].key)
}

fn row_at(s: &Host, at: usize) -> El {
    let tabs = &s.panel.tabs;
    let line = &tabs.agents.rows[at];
    let card = &line.card;
    let (headline_ink, detail_ink) = match card.status {
        Status::Waiting => (INK, ORANGE),
        Status::Running => (INK, INK_2),
        Status::Done => (INK_2, INK_3),
    };
    Line::new(card.headline.clone(), headline_ink)
        .key("headline")
        .lead(card.tool, INK_3)
        .tail(Some(format!(" · {}", card.tail)), detail_ink)
        .detail(Some(card.more().to_owned()), detail_ink)
        .picked(tabs.picked.as_ref() == Some(&line.path))
        .el(&LIST)
}
