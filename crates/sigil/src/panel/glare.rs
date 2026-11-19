//! A band of light that sweeps across a line while it waits on something, such as "Reading your
//! notes…". The panel polls a frame every `FRAME` only while such a line is on screen, so the
//! idle panel stays idle.

use std::time::Duration;

use rune::{Color, Span};

use sigil::ui::tokens::{INK, INK_3};

/// About 30 frames a second. Each character's colour blends, so the band moves smoothly.
pub const FRAME: Duration = Duration::from_millis(33);

/// One sweep, then a rest before the next.
const SWEEP: f32 = 1.4;
const REST: f32 = 0.6;
/// Half the band's width, in characters.
const HALF_BAND: f32 = 4.0;

/// One span per character the band lights, by byte range. The rest keep the element's colour.
pub fn spans(words: &str, seconds: f32) -> Vec<Span> {
    let count = words.chars().count() as f32;
    let at = seconds.rem_euclid(SWEEP + REST) / SWEEP;
    if at > 1.0 {
        return Vec::new();
    }
    // The band enters fully off the left edge and leaves fully off the right.
    let centre = -HALF_BAND + at * (count + 2.0 * HALF_BAND);
    let (dim, lit) = (Color::from(INK_3), Color::from(INK));
    words
        .char_indices()
        .enumerate()
        .filter_map(|(index, (start, ch))| {
            let light = falloff((index as f32 + 0.5 - centre).abs() / HALF_BAND);
            (light > 0.0)
                .then(|| Span::new(start, start + ch.len_utf8()).color(mix(dim, lit, light)))
        })
        .collect()
}

/// 1 at the band's centre, easing to 0 at its edge.
fn falloff(distance: f32) -> f32 {
    let x = (1.0 - distance).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn mix(from: Color, to: Color, by: f32) -> Color {
    let lerp = |a: f32, b: f32| a + (b - a) * by;
    Color {
        r: lerp(from.r, to.r),
        g: lerp(from.g, to.g),
        b: lerp(from.b, to.b),
        a: lerp(from.a, to.a),
    }
}

#[cfg(test)]
#[path = "glare_tests.rs"]
mod tests;
