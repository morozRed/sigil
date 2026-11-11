//! The design's tokens, copied from `docs/design/summon.html`. `tokens_match_summon_html` fails
//! when the two drift apart.

use rune::{Color, CubicBezier};

/// A colour as the design writes it, `#rrggbb` in sRGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u32);

impl From<Rgb> for Color {
    fn from(Rgb(rgb): Rgb) -> Color {
        let channel = |shift: u32| rune::color::srgb_decode(((rgb >> shift) & 0xff) as f32 / 255.0);
        Color {
            r: channel(16),
            g: channel(8),
            b: channel(0),
            a: 1.0,
        }
    }
}

pub const PLATE: Rgb = Rgb(0x1b1b1b);
pub const PLATE_EDGE: Rgb = Rgb(0x3a3a3a);
pub const HAIR: Rgb = Rgb(0x2a2a2a);
pub const SEG: Rgb = Rgb(0x242424);
pub const SEG_ON: Rgb = Rgb(0x303030);
pub const INK: Rgb = Rgb(0xf2f2f2);
pub const INK_2: Rgb = Rgb(0x8e8e8e);
pub const INK_3: Rgb = Rgb(0x5f5f5f);
pub const ORANGE: Rgb = Rgb(0xff6a1f);

pub const EASE: CubicBezier = CubicBezier::new(0.2, 0.8, 0.2, 1.0);
pub const ROLL: CubicBezier = CubicBezier::new(0.55, 0.0, 0.15, 1.0);
/// Every design duration is multiplied by this: 1.4 normal, 7 in slow motion.
pub const K: f32 = 1.4;

pub const WIDTH: f32 = 720.0;
pub const FIELD_ROW: f32 = 48.0;
pub const TABS_ROW: f32 = 46.0;
pub const FOOT_ROW: f32 = 44.0;
pub const CORNER: f32 = 14.0;

pub const FIELD_INSET: f32 = 54.0;
pub const FIELD_GAP: f32 = 16.0;
pub const FIELD_SIZE: f32 = 17.0;
pub const FIELD_LINE: f32 = 24.0;
/// Letter spacing in em, as the design gives it; Rune tracks in points.
pub const FIELD_TRACKING_EM: f32 = -0.01;
pub const FONT_FEATURES: &str = "'cv11' 1, 'ss01' 1";

#[cfg(test)]
#[path = "tokens_tests.rs"]
mod tests;
