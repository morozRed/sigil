//! The star turns while Sigil works in the background: the summary agent reading new notes, or
//! a hook the user started. It turns a sixth at a time, and the star has six
//! arms, so every rest looks like the star at rest: starting and stopping never jumps. The panel
//! asks for a frame every `FRAME` only while the star turns, so the idle panel stays idle.

use std::time::{Duration, Instant};

use rune::Easing;
use sigil::ui::tokens::EASE;

/// About 60 frames a second, so the turn reads smooth on a mark this small.
pub const FRAME: Duration = Duration::from_millis(16);

/// One sixth of a turn, then a rest before the next.
const STEP: f32 = 0.6;
const REST: f32 = 0.3;
const ARMS: f32 = 6.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Spin {
    /// When the star began turning. `None` while it rests.
    since: Option<Instant>,
}

impl Spin {
    /// Called before each frame with whether work is going on. A star that stops finishes its
    /// sixth first. True while the star turns and for the frame that lands it.
    pub fn update(&mut self, busy: bool, now: Instant) -> bool {
        match self.since {
            None if busy => {
                self.since = Some(now);
                true
            }
            None => false,
            Some(since) if !busy && resting(elapsed(since, now)) => {
                self.since = None;
                true
            }
            Some(_) => true,
        }
    }

    /// The turn to add to the star at `now`, in whole turns.
    pub fn turn(&self, now: Instant) -> f32 {
        self.since.map_or(0.0, |since| turn(elapsed(since, now)))
    }
}

fn elapsed(since: Instant, now: Instant) -> f32 {
    now.saturating_duration_since(since).as_secs_f32()
}

fn resting(elapsed: f32) -> bool {
    elapsed.rem_euclid(STEP + REST) >= STEP
}

fn turn(elapsed: f32) -> f32 {
    let period = STEP + REST;
    let done = (elapsed / period).floor();
    let into = Easing::CubicBezier(EASE).eval((elapsed.rem_euclid(period) / STEP).min(1.0));
    (done + into) / ARMS
}

#[cfg(test)]
#[path = "spin_tests.rs"]
mod tests;
