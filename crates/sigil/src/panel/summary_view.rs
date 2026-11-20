//! The Today Summary: where things stand across all notes, laid out as the summon mockup's
//! `.sections` grid, a label column with each section's rows beside it.

use rune::{El, GrowthSpec, ScrollSpec, TextStyle, col, row, text};
use sigil::ui::tokens::{FONT_FEATURES, INK, INK_2, INK_3, ORANGE, Rgb};

use super::below::{empty_line, label};
use super::list_row::{self, Line, Look, PICK_PAD};
use super::tabs::{TabsState, line_key};
use crate::summary::view::{Block, Mark, Published, Row, Section};

/// The design's `grid-template-columns: 104px 1fr` with a 12 pt gap.
const LABEL_WIDTH: f32 = 104.0;
const COLUMN_GAP: f32 = 12.0;
const SECTION_GAP: f32 = 12.0;
/// Half the 4 pt between rows sits above a line and half below, inside its pick.
const ROW_PAD: f32 = 2.0;
/// Rows scrolled under the viewport's edge fade out over this much, so a cut row reads as more
/// to scroll to rather than as covered by the footer.
const EDGE_FADE: f32 = 32.0;
const SECTION_TYPE: TextStyle = TextStyle::new(13.5, 400.0).lh(22.0).features(FONT_FEATURES);
/// A Summary line in 15 pt, its plan number or tick in a 20 pt column of tabular figures, the
/// design's `.n`, so the titles line up.
const LOOK: Look = Look {
    text: TextStyle::new(15.0, 400.0).lh(22.0).features(FONT_FEATURES),
    lead: TextStyle::new(15.0, 400.0)
        .lh(22.0)
        .features("'cv11' 1, 'ss01' 1, 'tnum' 1"),
    lead_width: 20.0,
    gap: 0.0,
    pad: ROW_PAD,
};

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
        .max_h(list_row::MAX_HEIGHT)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_edge_fade(EDGE_FADE)
        .scroll_margin(EDGE_FADE)
        .ml(-PICK_PAD)
        .mr(-PICK_PAD)
        .px(PICK_PAD)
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
                .key(format!("rows-{key}"))
                .growth(GrowthSpec::default())
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .ml(-PICK_PAD)
                .mr(-PICK_PAD)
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
struct Inks {
    title: Rgb,
    tail: Rgb,
    words: Option<String>,
}

impl Inks {
    fn of(state: &TabsState, section: Section, item: &Row) -> Inks {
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
            false => item.after_title(),
        };
        Inks { title, tail, words }
    }
}

/// One line: the title bright and its tail after it, on one line. A finished plan item is faint
/// throughout, a waiting agent's words are orange, and a thread only agents mention is quieter.
/// A thread's line can be picked, which opens it to its next step, and one the user closed reads
/// done until a run confirms it.
fn line(state: &TabsState, section: Section, at: usize, item: &Row) -> El {
    let inks = Inks::of(state, section, item);
    let mark = match item.mark {
        Mark::Number(n) => Some(n.to_string()),
        Mark::Check => Some("✓".to_owned()),
        Mark::None | Mark::Waiting => None,
    };
    let picked = item.thread.is_some() && item.thread == state.picked_line();
    let mut line = Line::new(item.title.clone(), inks.title)
        .key(format!("summary-{}-{at}", section.key()))
        .tail(inks.words, inks.tail)
        .detail(item.detail.clone(), INK_2)
        .picked(picked);
    if let Some(mark) = mark {
        line = line.lead(mark, INK_3);
    }
    let line = line.el(&LOOK);
    match item.thread {
        Some(thread) => line.key(line_key(thread)),
        None => line,
    }
}
