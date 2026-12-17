//! The outlined sigil star, the design's `#badge .star` path drawn as a Rune shape.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::OnceLock;

use rune::{El, LineCap, Path, Shape, canvas};

use super::tokens::ORANGE;

pub const SIZE: f32 = 28.0;
/// Diameter of the circular hover-reveal clip centered on the star. The six rounded arm tips
/// reach `(13.0 - 1.40 + 2.30) * 28 / 26 ≈ 14.97 pt` from the centre, so a `32 pt` (`16 pt`
/// radius) circle clears the tips with anti-aliasing margin without clipping them.
pub const FILL_CLIP_SIZE: f32 = 32.0;
pub const FILL_CLIP_RADIUS: f32 = FILL_CLIP_SIZE / 2.0;
pub const FILL_CLIP_BLEED: f32 = (FILL_CLIP_SIZE - SIZE) / 2.0;
const STROKE: f32 = 1.3;
/// The design's SVG viewBox is 26 units wide and draws at 28 pt.
const SCALE: f32 = SIZE / 26.0;
/// The star's arms end in half circles of this radius, in viewBox units.
const ARM_RADIUS: f32 = 2.3;
/// The star's centre in viewBox units.
const CENTRE: f32 = 13.0;
/// Control point distance that makes a cubic follow a quarter circle.
const QUARTER: f32 = 0.552_284_8;

/// A stroke drawn on to `progress` (0 to 1) of its length, as the design's `stroke-dashoffset`
/// does, turned `turns` times counter-clockwise (the design turns it minus 360 degrees). The
/// turn is in the points and not in an element's `rotate`, so the element keeps its box and
/// Rune sees a star that draws, not a box that swings.
pub fn star(progress: f32, turns: f32) -> El {
    let whole = turns.fract() == 0.0;
    if whole {
        canvas(shape().drawn(progress)).size(SIZE, SIZE)
    } else {
        canvas(outline(turns).drawn(progress)).size(SIZE, SIZE)
    }
}

/// The star filled orange in its exact six-arm silhouette, turned `turns` times
/// counter-clockwise.
pub fn star_fill(turns: f32) -> El {
    let whole = turns.fract() == 0.0;
    if whole {
        canvas(filled_shape().clone()).size(SIZE, SIZE)
    } else {
        canvas(filled(turns)).size(SIZE, SIZE)
    }
}

/// The star at rest, turned a whole number of times.
pub fn shape() -> &'static Shape {
    static STAR: OnceLock<Shape> = OnceLock::new();
    STAR.get_or_init(|| outline(0.0))
}

/// The filled star at rest, turned a whole number of times.
pub fn filled_shape() -> &'static Shape {
    static FILLED: OnceLock<Shape> = OnceLock::new();
    FILLED.get_or_init(|| filled(0.0))
}

fn outline(turns: f32) -> Shape {
    Shape::new().stroke_path(&path(turns * TAU), STROKE, LineCap::Round, ORANGE.into())
}

fn filled(turns: f32) -> Shape {
    Shape::new().fill_path(&path(turns * TAU), ORANGE.into())
}

/// The six arms in the order the SVG path visits them: the inner corner, the arm's tip as a
/// half circle from one side to the other.
fn path(angle: f32) -> Path {
    const ARMS: [([f32; 2], [f32; 2], [f32; 2]); 6] = [
        ([10.70, 9.02], [10.70, 1.40], [15.30, 1.40]),
        ([15.30, 9.02], [21.90, 5.21], [24.20, 9.19]),
        ([17.60, 13.00], [24.20, 16.81], [21.90, 20.79]),
        ([15.30, 16.98], [15.30, 24.60], [10.70, 24.60]),
        ([10.70, 16.98], [4.10, 20.79], [1.80, 16.81]),
        ([8.40, 13.00], [1.80, 9.19], [4.10, 5.21]),
    ];
    let (sin, cos) = angle.sin_cos();
    let at = |p: [f32; 2]| {
        let (x, y) = (p[0] - CENTRE, p[1] - CENTRE);
        [
            (CENTRE + x * cos + y * sin) * SCALE,
            (CENTRE + y * cos - x * sin) * SCALE,
        ]
    };
    let mut path = Path::new().move_to(at(ARMS[0].0));
    for (i, (corner, from, to)) in ARMS.into_iter().enumerate() {
        if i > 0 {
            path = path.line_to(at(corner));
        }
        path = path.line_to(at(from));
        let centre = [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0];
        let start = (from[1] - centre[1]).atan2(from[0] - centre[0]);
        for quarter in 0..2 {
            let (a, b) = (
                start + quarter as f32 * FRAC_PI_2,
                start + (quarter + 1) as f32 * FRAC_PI_2,
            );
            let point = |t: f32| {
                [
                    centre[0] + ARM_RADIUS * t.cos(),
                    centre[1] + ARM_RADIUS * t.sin(),
                ]
            };
            let tangent = |t: f32, sign: f32| {
                let p = point(t);
                [
                    p[0] - sign * QUARTER * ARM_RADIUS * t.sin(),
                    p[1] + sign * QUARTER * ARM_RADIUS * t.cos(),
                ]
            };
            path = path.cubic_to(at(tangent(a, 1.0)), at(tangent(b, -1.0)), at(point(b)));
        }
    }
    path.close()
}

#[cfg(test)]
#[path = "badge_tests.rs"]
mod tests;
