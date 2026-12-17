//! The star turns while Sigil works in the background: the summary agent reading new notes, or
//! a hook the user started. It turns a sixth at a time, and the star has six
//! arms, so every rest looks like the star at rest: starting and stopping never jumps. The panel
//! asks for a frame every `FRAME` only while the star turns, so the idle panel stays idle.
//!
//! Under Reduce Motion, the star does not rotate or ask for animation frames; instead it holds a
//! static filled state while work is running or briefly after a click.

use std::time::{Duration, Instant};

use rune::Easing;
use sigil::ui::tokens::EASE;

/// About 60 frames a second, so the turn reads smooth on a mark this small.
pub const FRAME: Duration = Duration::from_millis(16);

/// One sixth of a turn, then a rest before the next.
const STEP: f32 = 0.6;
const REST: f32 = 0.3;
const ARMS: f32 = 6.0;

/// How long a click holds static acknowledgement feedback under Reduce Motion when work finishes
/// immediately or nothing is new.
pub const STATIC_ACK: Duration = Duration::from_millis((STEP * 1000.0) as u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpinStep {
    pub redraw: bool,
    pub wake: Option<Duration>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Spin {
    /// When the star began turning. `None` while it rests.
    since: Option<Instant>,
    /// True once the landed frame of the current between-step rest beat has been drawn.
    at_rest: bool,
    /// Under Reduce Motion, holds static acknowledgement feedback until this time.
    static_until: Option<Instant>,
    /// Whether the star should draw statically filled (Reduce Motion busy or acknowledgement).
    static_filled: bool,
}

impl Spin {
    /// Immediately acknowledges a click: starts a sixth-turn when motion is enabled, or holds
    /// static filled feedback under Reduce Motion without scheduling animation frames.
    pub fn nudge(&mut self, now: Instant, animates: bool) -> Option<Duration> {
        if !animates {
            self.since = None;
            self.at_rest = false;
            self.static_until = Some(now + STATIC_ACK);
            self.static_filled = true;
            return Some(STATIC_ACK);
        }
        self.static_until = None;
        self.static_filled = false;
        match self.since {
            None => {
                self.since = Some(now);
                self.at_rest = false;
            }
            Some(since) if resting(elapsed(since, now)) => {
                self.since = Some(now);
                self.at_rest = false;
            }
            Some(_) => {}
        }
        Some(FRAME)
    }

    /// Called before each frame with whether work is going on and whether motion is enabled.
    /// A turning star that stops finishes its sixth first, then lands with `wake: None`.
    pub fn update(&mut self, busy: bool, animates: bool, now: Instant) -> SpinStep {
        if !animates {
            let was_spinning = self.since.take().is_some();
            self.at_rest = false;
            if self.static_until.is_some_and(|until| now >= until) {
                self.static_until = None;
            }
            let filled = busy || self.static_until.is_some();
            let changed = std::mem::replace(&mut self.static_filled, filled) != filled;
            let wake = self
                .static_until
                .map(|until| until.saturating_duration_since(now));
            return SpinStep {
                redraw: was_spinning || changed,
                wake,
            };
        }
        self.static_until = None;
        let cleared_static = std::mem::replace(&mut self.static_filled, false);
        match self.since {
            None if busy => {
                self.since = Some(now);
                self.at_rest = false;
                SpinStep {
                    redraw: true,
                    wake: Some(FRAME),
                }
            }
            None => SpinStep {
                redraw: cleared_static,
                wake: None,
            },
            Some(since) => {
                let el = elapsed(since, now);
                if resting(el) {
                    if !busy {
                        self.since = None;
                        self.at_rest = false;
                        return SpinStep {
                            redraw: true,
                            wake: None,
                        };
                    }
                    let redraw = !std::mem::replace(&mut self.at_rest, true) || cleared_static;
                    let remaining = (STEP + REST - el.rem_euclid(STEP + REST)).max(0.0);
                    return SpinStep {
                        redraw,
                        wake: Some(Duration::from_secs_f32(remaining)),
                    };
                }
                self.at_rest = false;
                SpinStep {
                    redraw: true,
                    wake: Some(FRAME),
                }
            }
        }
    }

    /// Stops all active motion and static feedback (for example, when the panel hides).
    pub fn stop(&mut self) -> bool {
        let was_active =
            self.since.take().is_some() | self.static_until.take().is_some() | self.static_filled;
        self.at_rest = false;
        self.static_filled = false;
        was_active
    }

    /// The turn to add to the star at `now`, in whole turns.
    pub fn turn(&self, now: Instant) -> f32 {
        self.since.map_or(0.0, |since| turn(elapsed(since, now)))
    }

    /// Static filled orange feedback under Reduce Motion while busy or acknowledging a click.
    pub fn static_filled(&self) -> bool {
        self.static_filled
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
