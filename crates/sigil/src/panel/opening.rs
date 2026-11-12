//! SG-08 replaces this file. The panel calls only what is public here.

use std::time::Instant;

use rune::El;

#[derive(Clone, Copy, Debug, Default)]
pub struct OpeningState;

/// What the plate looks like this frame. SG-08 puts its opacity, scale and size in it.
pub struct Pose;

impl Pose {
    pub fn apply(self, plate: El) -> El {
        plate
    }
}

/// Called once per summon. The opening begins at `now`.
pub fn start(_now: Instant) -> OpeningState {
    OpeningState
}

pub fn pose(_state: &OpeningState, _now: Instant) -> Pose {
    Pose
}

pub fn badge(_state: &OpeningState, _now: Instant) -> Option<El> {
    None
}

pub fn on_key(_state: &mut OpeningState, _now: Instant) {}
