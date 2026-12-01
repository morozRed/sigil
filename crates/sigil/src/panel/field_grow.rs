//! Multiline field height animation (`F9iC8` — Push list): grows smoothly up to 5 lines
//! (`120 pt`) on a cubic-bezier curve without overshoot, then scrolls, while shrinking the
//! `below-clip` viewport above the pinned footer by the exact same amount so total panel height
//! stays constant.

use std::time::{Duration, Instant};

use rune::{CubicBezier, Easing, Tx};
use sigil::ui::tokens::FIELD_LINE;

use super::editing::Mode;
use super::state::Panel;

pub const MAX_LINES: usize = 5;
pub const MAX_HEIGHT: f32 = FIELD_LINE * MAX_LINES as f32;
pub const GROW_SECS: f32 = 0.22;
pub const SHRINK_SECS: f32 = 0.16;

const CURVE: CubicBezier = CubicBezier::new(0.16, 1.0, 0.3, 1.0);
const EPSILON: f32 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldGrow {
    from: f32,
    target: f32,
    started: Option<Instant>,
    duration: f32,
    content_h: f32,
    below_natural_h: f32,
}

impl Default for FieldGrow {
    fn default() -> Self {
        Self {
            from: FIELD_LINE,
            target: FIELD_LINE,
            started: None,
            duration: GROW_SECS,
            content_h: FIELD_LINE,
            below_natural_h: 0.0,
        }
    }
}

fn clamp_height(height: f32) -> f32 {
    if height.is_finite() {
        height.clamp(FIELD_LINE, MAX_HEIGHT)
    } else {
        FIELD_LINE
    }
}

impl FieldGrow {
    pub fn new(_now: Instant) -> Self {
        Self::default()
    }

    pub fn set_target(&mut self, target: f32, now: Instant, animate: bool) {
        let target = clamp_height(target);
        if !animate {
            self.snap(target);
            return;
        }
        if (target - self.target).abs() < EPSILON {
            return;
        }
        let current = self.height(now);
        if (target - current).abs() < EPSILON {
            self.snap(target);
            return;
        }
        self.from = current;
        self.target = target;
        self.duration = if target >= current {
            GROW_SECS
        } else {
            SHRINK_SECS
        };
        self.started = Some(now);
    }

    pub fn snap(&mut self, target: f32) {
        let target = clamp_height(target);
        self.from = target;
        self.target = target;
        self.started = None;
    }

    /// Uses explicit `\n` count as an immediate floor while typing, and resets back to
    /// `FIELD_LINE` when the field is empty or in a single-line mode.
    pub fn sync_text(&mut self, text: &str, multi_line: bool, now: Instant, animate: bool) {
        if !multi_line {
            self.content_h = FIELD_LINE;
            self.snap(FIELD_LINE);
            return;
        }
        if text.is_empty() {
            self.content_h = FIELD_LINE;
            self.set_target(FIELD_LINE, now, animate);
            return;
        }
        let lines = text.split('\n').count().max(1);
        let floor = (lines as f32 * FIELD_LINE).max(FIELD_LINE);
        let clamped = clamp_height(floor);
        if !animate {
            self.content_h = floor;
            self.snap(clamped);
            return;
        }
        self.content_h = self.content_h.max(floor);
        if clamped > self.target {
            self.set_target(clamped, now, animate);
        }
    }

    /// Updates from `field`'s real wrapped `on_layout` height so soft-wrapped lines grow and
    /// shrink smoothly too.
    pub fn observe_field(&mut self, height: f32, multi_line: bool, now: Instant, animate: bool) {
        if !multi_line {
            self.content_h = FIELD_LINE;
            self.snap(FIELD_LINE);
            return;
        }
        if !height.is_finite() {
            return;
        }
        let h = height.max(FIELD_LINE);
        self.content_h = h;
        self.set_target(clamp_height(h), now, animate);
    }

    pub fn observe_below(&mut self, height: f32) {
        if height.is_finite() && height >= 0.0 {
            self.below_natural_h = height;
        }
    }

    pub fn natural_below_h(&self) -> f32 {
        self.below_natural_h
    }

    pub fn height(&self, now: Instant) -> f32 {
        let Some(started) = self.started else {
            return self.target;
        };
        let elapsed = now.saturating_duration_since(started).as_secs_f32();
        if self.duration <= 0.0 || elapsed >= self.duration {
            return self.target;
        }
        let t = (elapsed / self.duration).clamp(0.0, 1.0);
        let eased = Easing::CubicBezier(CURVE).eval(t);
        self.from + (self.target - self.from) * eased
    }

    pub fn extra(&self, now: Instant) -> f32 {
        (self.height(now) - FIELD_LINE).max(0.0)
    }

    pub fn lifted(&self, now: Instant) -> bool {
        self.extra(now) > 0.5
    }

    pub fn overflows(&self) -> bool {
        self.content_h > MAX_HEIGHT + 0.1
    }

    pub fn animating(&self, now: Instant) -> bool {
        self.started.is_some_and(|started| {
            now.saturating_duration_since(started).as_secs_f32() < self.duration
        })
    }

    pub fn tick(&mut self, now: Instant, tx: &mut Tx) -> bool {
        let Some(started) = self.started else {
            return false;
        };
        let elapsed = now.saturating_duration_since(started).as_secs_f32();
        if self.duration <= 0.0 || elapsed >= self.duration {
            self.started = None;
            self.from = self.target;
            tx.animated();
            return true;
        }
        tx.animated();
        tx.wake_after(Duration::ZERO);
        true
    }
}

impl Panel {
    pub(super) fn sync_field_grow(&mut self, now: Instant, animate: bool) {
        let multi = self.multi_line();
        let text = match self.mode {
            Mode::Capture => &self.edit.text,
            _ => &self.value.text,
        };
        self.field_grow.sync_text(text, multi, now, animate);
    }
}

#[cfg(test)]
#[path = "field_grow_tests.rs"]
mod tests;
