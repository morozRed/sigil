//! The Today Summary: where things stand across all notes, laid out as the summon mockup's
//! `.sections` grid, a label column with each section's rows beside it.

use rune::{El, ScrollSpec, Span, TextStyle, col, rich, row, text};
use sigil::ui::tokens::{FONT_FEATURES, INK, INK_2, INK_3, ORANGE};

use super::below::{empty_line, label};
use super::tabs::{TabsState, notes};
use crate::summary::view::{Block, Mark, Published, Row};

/// The design's `grid-template-columns: 104px 1fr` with a 12 pt gap.
const LABEL_WIDTH: f32 = 104.0;
const COLUMN_GAP: f32 = 12.0;
const SECTION_GAP: f32 = 12.0;
const ROW_GAP: f32 = 4.0;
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
        Some(published) if !published.sections.is_empty() => return shown.child(grid(published)),
        _ if summary.failed() => "The summary agent failed · Settings shows why",
        Some(_) => "Nothing open",
        // The first state is still building. The star turning says Sigil is at it.
        None => "Nothing yet",
    };
    shown.child(empty_line(words))
}

fn grid(published: &Published) -> El {
    col()
        .key("sections")
        .max_h(MAX_HEIGHT)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_edge_fade(EDGE_FADE)
        .gap(SECTION_GAP)
        .children(published.sections.iter().map(block))
}

fn block(block: &Block) -> El {
    let key = block.section.key();
    row()
        .gap(COLUMN_GAP)
        .items_start()
        .child(
            text(block.label.clone())
                .key(format!("summary-{key}"))
                .font(SECTION_TYPE)
                .color(INK_3.into())
                .w(LABEL_WIDTH),
        )
        .child(
            col().gap(ROW_GAP).grow(1.0).shrink().children(
                block
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(at, row)| line(key, at, row)),
            ),
        )
}

/// One row: the title bright, then its detail, wrapping under the title so all of it reads. A
/// finished plan item is faint throughout, and a waiting agent's words are orange.
fn line(key: &str, at: usize, item: &Row) -> El {
    let (title_ink, tail_ink) = match (item.dim, item.mark) {
        (true, _) => (INK_3, INK_3),
        (false, Mark::Waiting) => (INK, ORANGE),
        (false, _) => (INK, INK_2),
    };
    let tail = item.tail().unwrap_or_default();
    let words = format!("{}{tail}", item.title);
    let mut spans = vec![Span::new(0, item.title.len()).color(title_ink.into())];
    if !tail.is_empty() {
        spans.push(Span::new(item.title.len(), words.len()).color(tail_ink.into()));
    }
    let words = rich(words, spans)
        .key(format!("summary-{key}-{at}"))
        .font(ROW_TYPE)
        .color(INK_2.into())
        .wrap()
        .grow(1.0)
        .shrink();
    let mark = match item.mark {
        Mark::Number(n) => n.to_string(),
        Mark::Check => "✓".to_owned(),
        Mark::None | Mark::Waiting => return words,
    };
    row()
        .items_start()
        .child(text(mark).font(MARK_TYPE).color(INK_3.into()).w(MARK_WIDTH))
        .child(words)
}
