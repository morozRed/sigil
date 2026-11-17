//! A key drawn as a small raised keycap: a lit top edge, a darker base and a soft drop shadow,
//! in the plate's greys. Keys that do something on a click also take a hover and press shade.

use rune::{Color, El, Shadow, TextStyle, row, text};

use super::tokens::{FONT_FEATURES, INK_2, INK_3, Rgb};

const CAP_TOP: Rgb = Rgb(0x313131);
const CAP_BASE: Rgb = Rgb(0x252525);
const CAP_EDGE: Rgb = Rgb(0x3c3c3c);
const TRAY: Rgb = Rgb(0x161616);
const TRAY_EDGE: Rgb = Rgb(0x2a2a2a);
pub const CAP_HEIGHT: f32 = 22.0;
const CAP_PAD: f32 = 6.0;
const CAP_RADIUS: f32 = 6.0;
const CAP_GAP: f32 = 7.0;
const CAP_TYPE: TextStyle = TextStyle::new(12.0, 500.0).lh(12.0).features(FONT_FEATURES);
const LABEL_TYPE: TextStyle = TextStyle::new(12.5, 400.0).features(FONT_FEATURES);

/// Draws `el` as a raised key: the lit top edge, the darker base and the drop shadow.
pub fn raised(el: El) -> El {
    el.fill(CAP_BASE.into())
        .gradient(CAP_TOP.into(), CAP_BASE.into())
        .border(1.0, CAP_EDGE.into())
        .box_shadow(Shadow {
            y: 1.0,
            blur: 0.0,
            color: Color::WHITE.alpha(0.06),
            inset: true,
            ..Shadow::default()
        })
        .shadow(1.0, 2.0, Color::BLACK.alpha(0.55))
}

/// The recess keys sit in: darker than the plate, with a shadow along its top inner edge.
pub fn tray(el: El) -> El {
    el.radius(9.0)
        .fill(TRAY.into())
        .border(1.0, TRAY_EDGE.into())
        .box_shadow(Shadow {
            y: 1.0,
            blur: 3.0,
            color: Color::BLACK.alpha(0.5),
            inset: true,
            ..Shadow::default()
        })
}

/// One raised key with `glyphs` on it, such as `↵`, `esc` or `⌘1–5`.
pub fn cap(glyphs: &str) -> El {
    raised(
        row()
            .h(CAP_HEIGHT)
            .min_w(CAP_HEIGHT)
            .px(CAP_PAD)
            .center_y()
            .justify_center()
            .radius(CAP_RADIUS),
    )
    .child(text(glyphs.to_owned()).font(CAP_TYPE).color(INK_2.into()))
}

/// A key and what it does, as the footer and the field row show them.
pub fn hint(glyphs: &str, does: &str) -> El {
    row()
        .gap(CAP_GAP)
        .center_y()
        .child(cap(glyphs))
        .child(text(does.to_owned()).font(LABEL_TYPE).color(INK_3.into()))
}

/// The shade a pressable hint takes under the pointer and while pressed.
pub fn pressable(hint: El) -> El {
    hint.px(4.0)
        .py(2.0)
        .radius(8.0)
        .hover(Color::WHITE.alpha(0.04))
        .press(Color::WHITE.alpha(0.08))
        .cursor(rune::Cursor::Pointer)
}

/// Splits words such as `↵ set · esc cancel` into prose and key hints. A part that starts with
/// a known key and a space is a hint. Anything else stays prose.
pub fn parts(words: &str) -> Vec<Part<'_>> {
    const KEYS: [&str; 6] = ["↵", "esc", "space", "␣", "⌘⌫", "↑↓"];
    words
        .split(" · ")
        .map(|part| {
            KEYS.iter()
                .find_map(|key| {
                    let rest = part.strip_prefix(key)?.strip_prefix(' ')?;
                    Some(Part::Key(key, rest))
                })
                .unwrap_or(Part::Words(part))
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    Words(&'a str),
    Key(&'a str, &'a str),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_keys_from_prose() {
        assert_eq!(
            parts("Sends your notes to claude's provider · ↵ confirm · esc cancel"),
            [
                Part::Words("Sends your notes to claude's provider"),
                Part::Key("↵", "confirm"),
                Part::Key("esc", "cancel"),
            ]
        );
        assert_eq!(parts("not a time"), [Part::Words("not a time")]);
    }
}
