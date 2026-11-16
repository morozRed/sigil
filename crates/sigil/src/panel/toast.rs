use std::time::{Duration, Instant};

use rune::{El, Spring, SpringPair, TextStyle, Transition};

use sigil::ui::tokens::{INK_2, K};

pub const SAVED: &str = "Saved locally";

/// What the toast says when a Settings write lands.
pub const SETTING_SAVED: &str = "Saved";

/// The design's `later(750)` between the toast appearing and going, times `K`.
pub const SHOWN_FOR: Duration = Duration::from_millis((750.0 * K) as u64);

/// The design's `transition: opacity 150ms * var(--k)`.
const FADE_SECONDS: f32 = 0.15 * K;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Toast {
    pub until: Instant,
    pub words: &'static str,
}

impl Toast {
    pub fn saved(now: Instant) -> Toast {
        Toast {
            until: now + SHOWN_FOR,
            words: SAVED,
        }
    }

    /// A Settings write landed, which is not a note saved locally.
    pub fn setting(now: Instant) -> Toast {
        Toast {
            until: now + SHOWN_FOR,
            words: SETTING_SAVED,
        }
    }
}

/// The toast takes the hint's place at the right end of the field row. It mounts and unmounts
/// with the state, and Rune fades an element in and out on its transition.
pub fn text(toast: &Option<Toast>) -> Option<El> {
    let fade = Spring::new(FADE_SECONDS, 0.0);
    toast.map(|toast| {
        rune::text(toast.words)
            .key("toast")
            .font(TextStyle::new(12.5, 400.0))
            .color(INK_2.into())
            .transition(Transition {
                springs: SpringPair::new(fade, fade),
                ..Transition::opacity()
            })
    })
}
