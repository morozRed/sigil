//! The Today Summary: where things stand across all notes, laid out as the summon mockup's
//! `.sections` grid, a label column with each section's rows beside it.

use rune::{Color, El, ScrollSpec, Span, TextStyle, col, rich, row, text};
use sigil::ui::tokens::{FONT_FEATURES, INK, INK_2, INK_3, ORANGE, Rgb, SEG};

use super::below::{empty_line, label};
use super::tabs::{TabsState, line_key, notes};
use crate::summary::view::{Block, Mark, Published, Row, Section};

/// The design's `grid-template-columns: 104px 1fr` with a 12 pt gap.
const LABEL_WIDTH: f32 = 104.0;
const COLUMN_GAP: f32 = 12.0;
const SECTION_GAP: f32 = 12.0;
/// Half the 4 pt between rows sits above a line and half below, inside its pick.
const ROW_PAD: f32 = 2.0;
/// The plan's numbers and ticks sit in this column, so the titles line up.
const MARK_WIDTH: f32 = 20.0;
/// As tall as the Notes list, so the panel stops growing and the rest scrolls.
const MAX_HEIGHT: f32 = notes::MAX_ROWS as f32 * notes::ROW_HEIGHT;
/// Rows scrolled under the viewport's edge fade out over this much, so a cut row reads as more
/// to scroll to rather than as covered by the footer.
const EDGE_FADE: f32 = 32.0;
const SECTION_TYPE: TextStyle = TextStyle::new(13.5, 400.0).lh(22.0).features(FONT_FEATURES);
const ROW_TYPE: TextStyle = TextStyle::new(15.0, 400.0).lh(22.0).features(FONT_FEATURES);
/// The design's `.n`: tabular figures, so the plan's numbers sit in one column.
const MARK_TYPE: TextStyle = TextStyle::new(15.0, 400.0)
    .lh(22.0)
    .features("'cv11' 1, 'ss01' 1, 'tnum' 1");

pub fn body(state: &TabsState) -> El {
    let summary = &state.today_summary;
    let published = summary.published();
    let title = match published.and_then(|published| published.as_of.as_deref()) {
        Some(at) => format!("Where things stand · as of {at}"),
        None => "Where things stand".to_owned(),
    };
    let shown = col().key("summary").child(label(&title));
    let words = match published {
        _ if !summary.enabled() => "Pick a Summary agent in Settings to keep track of your notes",
        Some(published) if !published.sections.is_empty() => {
            return shown.child(grid(state, published));
        }
        _ if summary.failed() => "The summary agent failed · Settings shows why",
        Some(_) => "Nothing open",
        // The first state is still building. The star turning says Sigil is at it.
        None => "Nothing yet",
    };
    shown.child(empty_line(words))
}

/// The viewport reaches past the text by the pick's pad, so a picked line's fill is not
/// clipped, and a line ↑ or ↓ reveals stops clear of the fade.
fn grid(state: &TabsState, published: &Published) -> El {
    col()
        .key("sections")
        .max_h(MAX_HEIGHT)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_edge_fade(EDGE_FADE)
        .scroll_margin(EDGE_FADE)
        .ml(-notes::PICK_PAD)
        .mr(-notes::PICK_PAD)
        .px(notes::PICK_PAD)
        .gap(SECTION_GAP)
        .children(published.sections.iter().map(|b| block(state, b)))
}

fn block(state: &TabsState, block: &Block) -> El {
    let key = block.section.key();
    row()
        .gap(COLUMN_GAP)
        .items_start()
        .child(
            text(block.label.clone())
                .key(format!("summary-{key}"))
                .font(SECTION_TYPE)
                .color(INK_3.into())
                .w(LABEL_WIDTH)
                .pt(ROW_PAD),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .ml(-notes::PICK_PAD)
                .mr(-notes::PICK_PAD)
                .children(
                    block
                        .rows
                        .iter()
                        .enumerate()
                        .map(|(at, row)| line(state, block.section, at, row)),
                ),
        )
}

/// How a line reads: the title's ink, the tail's ink, and the words after the title.
struct Look {
    title: Rgb,
    tail: Rgb,
    words: Option<String>,
}

impl Look {
    fn of(state: &TabsState, section: Section, item: &Row) -> Look {
        let closed = item
            .thread
            .is_some_and(|thread| state.today_summary.closed(thread));
        let (title, tail) = match (closed || item.dim, section, item.mark) {
            (true, ..) => (INK_3, INK_3),
            (false, _, Mark::Waiting) => (INK, ORANGE),
            // The agents' account, quieter than what the user wrote.
            (false, Section::Agents, _) => (INK_2, INK_3),
            (false, ..) => (INK, INK_2),
        };
        let words = match closed {
            true => Some(" · done".to_owned()),
            false => item.tail(),
        };
        Look { title, tail, words }
    }
}

/// One row: the title bright, then its detail, wrapping under the title so all of it reads. A
/// finished plan item is faint throughout, a waiting agent's words are orange, and a thread
/// only agents mention is quieter. A thread's line can be picked, and one the user closed
/// reads done until a run confirms it.
fn line(state: &TabsState, section: Section, at: usize, item: &Row) -> El {
    let look = Look::of(state, section, item);
    let tail = look.words.unwrap_or_default();
    let words = format!("{}{tail}", item.title);
    let mut spans = vec![Span::new(0, item.title.len()).color(look.title.into())];
    if !tail.is_empty() {
        spans.push(Span::new(item.title.len(), words.len()).color(look.tail.into()));
    }
    let words = rich(words, spans)
        .key(format!("summary-{}-{at}", section.key()))
        .font(ROW_TYPE)
        .color(INK_2.into())
        .wrap()
        .grow(1.0)
        .shrink();
    let mark = match item.mark {
        Mark::Number(n) => Some(n.to_string()),
        Mark::Check => Some("✓".to_owned()),
        Mark::None | Mark::Waiting => None,
    };
    let picked = item.thread.is_some() && item.thread == state.picked_line();
    let line = row()
        .items_start()
        .px(notes::PICK_PAD)
        .py(ROW_PAD)
        .radius(7.0)
        .fill(if picked {
            SEG.into()
        } else {
            Color::TRANSPARENT
        })
        .children(mark.map(|mark| text(mark).font(MARK_TYPE).color(INK_3.into()).w(MARK_WIDTH)))
        .child(words);
    match item.thread {
        Some(thread) => line.key(line_key(thread)),
        None => line,
    }
}
