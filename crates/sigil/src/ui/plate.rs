use rune::TextStyle;

use super::tokens::{FIELD_LINE, FIELD_SIZE, FIELD_TRACKING_EM, FONT_FEATURES};

/// What the empty capture field asks, one per summon. The first summon after launch asks the
/// first, so a scripted run always sees the same words.
pub const PROMPTS: [&str; 6] = [
    "What just happened?",
    "What are you on now?",
    "What got done?",
    "What's next?",
    "Anything blocking you?",
    "What's first tomorrow?",
];
pub const PLACEHOLDER: &str = PROMPTS[0];
const TOMORROW: usize = 5;
/// From this local hour on, the day is ending, so "What's first tomorrow?" comes up more.
const EVENING: i8 = 17;
const EVENING_WEIGHT: u64 = 4;

/// The prompt that follows `last` on a summon at local `hour`, chosen by `roll`, any random
/// number. It is never `last` again.
pub fn next_prompt(last: usize, hour: i8, roll: u64) -> usize {
    let weight = |at: usize| {
        if at == TOMORROW && hour >= EVENING {
            EVENING_WEIGHT
        } else {
            1
        }
    };
    let others = || (0..PROMPTS.len()).filter(move |&at| at != last);
    let mut left = roll % others().map(weight).sum::<u64>();
    for at in others() {
        if left < weight(at) {
            return at;
        }
        left -= weight(at);
    }
    unreachable!("`left` is below the sum of the weights")
}

/// No family, because Rune's default sans is its bundled Inter.
pub const FIELD_TYPE: TextStyle = TextStyle::new(FIELD_SIZE, 400.0)
    .lh(FIELD_LINE)
    .tracking(FIELD_SIZE * FIELD_TRACKING_EM)
    .features(FONT_FEATURES);

#[cfg(test)]
#[path = "plate_tests.rs"]
mod tests;
