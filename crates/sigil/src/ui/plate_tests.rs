use super::{PROMPTS, next_prompt};

fn tomorrow() -> usize {
    PROMPTS
        .iter()
        .position(|p| *p == "What's first tomorrow?")
        .expect("the prompt is listed")
}

/// How often each prompt follows `last` over every roll in one full cycle of the weights.
fn counts(last: usize, hour: i8) -> Vec<usize> {
    let mut counts = vec![0; PROMPTS.len()];
    for roll in 0..1000 {
        counts[next_prompt(last, hour, roll)] += 1;
    }
    counts
}

#[test]
fn a_prompt_never_follows_itself() {
    for last in 0..PROMPTS.len() {
        for hour in [9, 18] {
            assert_eq!(counts(last, hour)[last], 0, "{last} at {hour}:00");
        }
    }
}

#[test]
fn every_other_prompt_comes_up() {
    let morning = counts(0, 9);
    assert!(morning[1..].iter().all(|&n| n > 0), "{morning:?}");
}

#[test]
fn the_evening_asks_about_tomorrow_more() {
    let (morning, evening) = (counts(0, 16), counts(0, 17));
    let tomorrow = tomorrow();
    assert_eq!(morning[tomorrow], morning[1], "an even share before 17:00");
    assert!(
        evening[tomorrow] > 2 * evening[1],
        "weighted up from 17:00: {evening:?}"
    );
    assert_eq!(counts(tomorrow, 20)[tomorrow], 0, "but still never twice");
}
