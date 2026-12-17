//! One row of a panel list, the same in every tab: a lead column, then the title on one line with
//! a short tail beside it. A long title ends in "…" and the tail stays, so nothing unpicked wraps.
//! The picked row opens: its title whole, then its detail wrapped under it. Rows sit in growth
//! stacks, so the row's height carries the opening motion.

use rune::{Color, El, Span, TextStyle, col, rich, row, text};
use sigil::ui::tokens::{FONT_FEATURES, Rgb, SEG};

/// The pick's highlight reaches this far past the text, so the text keeps its 20 pt inset.
pub const PICK_PAD: f32 = 8.0;
/// 7 pt above and below a 20 pt line, as the design's `.list li`.
pub const ROW_HEIGHT: f32 = 34.0;
/// A longer list scrolls inside the height of this many rows, so the panel stops growing.
pub const MAX_ROWS: usize = 8;
pub const MAX_HEIGHT: f32 = MAX_ROWS as f32 * ROW_HEIGHT;
/// A picked row opens to at most this many lines, which the list's height holds. ⌘O opens the
/// rest.
const OPEN_LINES: usize = 11;
const DETAIL_GAP: f32 = 2.0;
const RADIUS: f32 = 7.0;
const DETAIL_TYPE: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0).features(FONT_FEATURES);

/// The type and spacing one list's rows share.
pub struct Look {
    pub text: TextStyle,
    pub lead: TextStyle,
    pub lead_width: f32,
    pub gap: f32,
    /// Above and below the line, inside the pick's fill.
    pub pad: f32,
}

/// The Notes, Agents and Hooks lists: the design's `56px 1fr` grid with a 12 pt gap.
pub const LIST: Look = Look {
    text: TextStyle::new(14.5, 400.0).lh(20.0).features(FONT_FEATURES),
    lead: TextStyle::new(14.5, 400.0)
        .lh(20.0)
        .features("'cv11' 1, 'ss01' 1, 'tnum' 1"),
    lead_width: 56.0,
    gap: 12.0,
    pad: 7.0,
};

pub struct Line {
    title: String,
    ink: Rgb,
    key: String,
    lead: Option<(String, Rgb)>,
    tail: Option<(String, Rgb)>,
    detail: Option<(String, Rgb)>,
    picked: bool,
}

impl Line {
    pub fn new(title: impl Into<String>, ink: Rgb) -> Line {
        Line {
            title: title.into(),
            ink,
            key: "title".to_owned(),
            lead: None,
            tail: None,
            detail: None,
            picked: false,
        }
    }

    /// The title's element key, for a list whose tests find a line by it.
    pub fn key(mut self, key: impl Into<String>) -> Line {
        self.key = key.into();
        self
    }

    pub fn lead(mut self, lead: impl Into<String>, ink: Rgb) -> Line {
        self.lead = Some((lead.into(), ink));
        self
    }

    /// Words that follow the title on its line, with their own separator: " · today".
    pub fn tail(mut self, tail: Option<String>, ink: Rgb) -> Line {
        self.tail = tail.filter(|tail| !tail.is_empty()).map(|tail| (tail, ink));
        self
    }

    pub fn detail(mut self, detail: Option<String>, ink: Rgb) -> Line {
        self.detail = detail
            .filter(|detail| !detail.is_empty())
            .map(|detail| (detail, ink));
        self
    }

    pub fn picked(mut self, picked: bool) -> Line {
        self.picked = picked;
        self
    }

    pub fn el(self, look: &Look) -> El {
        let fill = if self.picked {
            SEG.into()
        } else {
            Color::TRANSPARENT
        };
        let words =
            match self.picked {
                true => self.whole(look),
                false => row()
                    .w_full()
                    .min_w(0.0)
                    .child(
                        text(self.title)
                            .key(self.key)
                            .font(look.text)
                            .color(self.ink.into())
                            .truncate()
                            .shrink(),
                    )
                    .children(self.tail.map(|(tail, ink)| {
                        text(tail).key("tail").font(look.text).color(ink.into())
                    })),
            };
        let detail = self.detail.filter(|_| self.picked).map(|(detail, ink)| {
            text(detail)
                .key("detail")
                .font(DETAIL_TYPE)
                .color(ink.into())
                .wrap_anywhere()
                .max_lines(OPEN_LINES)
                .mt(DETAIL_GAP)
        });
        row()
            .w_full()
            .px(PICK_PAD)
            .py(look.pad)
            .gap(look.gap)
            .items_start()
            .radius(RADIUS)
            .fill(fill)
            .children(self.lead.map(|(lead, ink)| {
                text(lead)
                    .font(look.lead)
                    .color(ink.into())
                    .w(look.lead_width)
                    .truncate()
                    .shrink_by(0.0)
            }))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .child(words)
                    .children(detail),
            )
    }

    /// The picked row's title and tail as one text that wraps, so all of the title reads.
    fn whole(&self, look: &Look) -> El {
        let tail = self.tail.as_ref();
        let words = format!(
            "{}{}",
            self.title,
            tail.map_or("", |(tail, _)| tail.as_str())
        );
        let mut spans = vec![Span::new(0, self.title.len()).color(self.ink.into())];
        if let Some((_, ink)) = tail {
            spans.push(Span::new(self.title.len(), words.len()).color((*ink).into()));
        }
        rich(words, spans)
            .key(self.key.clone())
            .font(look.text)
            .color(self.ink.into())
            .wrap_anywhere()
            .max_lines(OPEN_LINES)
    }
}
