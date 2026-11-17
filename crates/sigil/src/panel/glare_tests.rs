use super::*;

const WORDS: &str = "Summing up the day…";

fn lit(seconds: f32) -> Vec<usize> {
    spans(WORDS, seconds)
        .iter()
        .map(|span| span.start as usize)
        .collect()
}

#[test]
fn the_band_moves_left_to_right_across_a_sweep() {
    let early = lit(0.3 * SWEEP);
    let late = lit(0.7 * SWEEP);
    assert!(!early.is_empty() && !late.is_empty());
    assert!(early[0] < late[0], "{early:?} then {late:?}");
}

#[test]
fn the_rest_between_sweeps_lights_nothing() {
    assert!(spans(WORDS, SWEEP + REST / 2.0).is_empty());
    assert!(
        spans(WORDS, 0.0).is_empty(),
        "the band starts off the left edge"
    );
}

#[test]
fn spans_cover_whole_characters_in_order() {
    for step in 0..40 {
        let found = spans(WORDS, step as f32 * (SWEEP + REST) / 40.0);
        for pair in found.windows(2) {
            assert!(pair[0].end <= pair[1].start);
        }
        for span in &found {
            assert!(WORDS.is_char_boundary(span.start as usize));
            assert!(WORDS.is_char_boundary(span.end as usize));
        }
    }
}

#[test]
fn the_centre_is_brighter_than_the_edges() {
    let found = spans(WORDS, 0.5 * SWEEP);
    let red = |span: &Span| span.color.unwrap().r;
    let peak = found.iter().map(red).fold(0.0, f32::max);
    assert!(peak > red(&found[0]) && peak > red(found.last().unwrap()));
    assert!(peak <= Color::from(INK).r);
}
