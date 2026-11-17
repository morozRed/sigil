//! The Agents tab's list: two lines per session, the headline over what it is doing. It draws the
//! strings `agent_card` already built, so a key frame formats nothing and reads no file.

use std::borrow::Cow;

use rune::{Color, El, GrowthSpec, ScrollSpec, TextStyle, col, row, text};
use sigil::ui::tokens::{FONT_FEATURES, INK, INK_2, INK_3, ORANGE, SEG};
use sigil_agents::tracking::Status as Tracking;
use sigil_core::AgentTool;

use super::TabsState;
use super::agent_card::Status;
use crate::panel::Host;
use crate::panel::below::{empty_line, label};

/// 7 pt above and below a 20 pt headline and an 18 pt detail line.
pub(super) const ROW_HEIGHT: f32 = 52.0;
const ROW_PAD: f32 = 7.0;
/// A longer list scrolls inside this many rows, so the panel stops growing.
pub(super) const MAX_ROWS: usize = 5;
/// The design's `.list li` grid, `56px 1fr` with a 12 pt gap.
const TOOL_WIDTH: f32 = 56.0;
const COLUMN_GAP: f32 = 12.0;
/// The pick's highlight reaches this far past the text, so the text keeps its 20 pt inset.
const PICK_PAD: f32 = 8.0;
const HEADLINE_TYPE: TextStyle = TextStyle::new(14.5, 400.0).lh(20.0).features(FONT_FEATURES);
const TOOL_TYPE: TextStyle = TextStyle::new(14.5, 400.0)
    .lh(20.0)
    .features("'cv11' 1, 'ss01' 1, 'tnum' 1");
const DETAIL_TYPE: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0).features(FONT_FEATURES);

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
        .h(count.min(MAX_ROWS) as f32 * ROW_HEIGHT)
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
    let fill = if tabs.picked.as_ref() == Some(&line.path) {
        SEG.into()
    } else {
        Color::TRANSPARENT
    };
    let (headline_ink, detail_ink) = match card.status {
        Status::Waiting => (INK, ORANGE),
        Status::Running => (INK, INK_2),
        Status::Done => (INK_2, INK_3),
    };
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
            text(card.tool)
                .font(TOOL_TYPE)
                .color(INK_3.into())
                .w(TOOL_WIDTH),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(card.headline.clone())
                        .key("headline")
                        .font(HEADLINE_TYPE)
                        .color(headline_ink.into())
                        .truncate(),
                )
                .child(
                    text(card.detail.clone())
                        .key("detail")
                        .font(DETAIL_TYPE)
                        .color(detail_ink.into())
                        .truncate(),
                ),
        )
}
