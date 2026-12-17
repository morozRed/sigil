use std::borrow::Cow;
use std::time::{Duration, Instant};

use rune::{El, Spring, SpringPair, TextStyle, Transition};

use sigil::ui::tokens::{INK_2, K};

pub const SAVED: &str = "Saved locally";

/// What the toast says when a Settings write lands.
pub const SETTING_SAVED: &str = "Saved";

/// The design's `later(750)` between the toast appearing and going, times `K`.
pub const SHOWN_FOR: Duration = Duration::from_millis((750.0 * K) as u64);

pub const TRASHED: &str = "Moved to Trash · ⌘Z undo";

/// How long a removed note can be put back with ⌘Z, and how long the toast says so.
pub const UNDO_FOR: Duration = Duration::from_secs(5);

/// The design's `transition: opacity 150ms * var(--k)`.
const FADE_SECONDS: f32 = 0.15 * K;

/// Cap the toast so a long user-supplied hook or agent name truncates and leaves room for the
/// capture field.
const MAX_WIDTH: f32 = 300.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub until: Instant,
    pub words: Cow<'static, str>,
}

impl Toast {
    pub fn saved(now: Instant) -> Toast {
        Toast {
            until: now + SHOWN_FOR,
            words: Cow::Borrowed(SAVED),
        }
    }

    /// A Settings write landed, which is not a note saved locally.
    pub fn setting(now: Instant) -> Toast {
        Toast {
            until: now + SHOWN_FOR,
            words: Cow::Borrowed(SETTING_SAVED),
        }
    }

    /// A note went to the Trash, and ⌘Z still brings it back.
    pub fn trashed(now: Instant) -> Toast {
        Toast::for_duration(now, TRASHED, UNDO_FOR)
    }

    /// The undone note is back in its place.
    pub fn restored(now: Instant) -> Toast {
        Toast::saying(now, "Restored")
    }

    pub fn for_duration(
        now: Instant,
        words: impl Into<Cow<'static, str>>,
        shown_for: Duration,
    ) -> Toast {
        Toast {
            until: now + shown_for,
            words: words.into(),
        }
    }

    /// Any words, such as the name of the hook that was started.
    pub fn saying(now: Instant, words: impl Into<Cow<'static, str>>) -> Toast {
        Toast {
            until: now + SHOWN_FOR,
            words: words.into(),
        }
    }
}

/// The toast takes the hint's place at the right end of the field row. It mounts and unmounts
/// with the state, and Rune fades an element in and out on its transition.
pub fn text(toast: &Option<Toast>) -> Option<El> {
    let fade = Spring::new(FADE_SECONDS, 0.0);
    toast.as_ref().map(|toast| {
        rune::text(toast.words.clone())
            .key("toast")
            .font(TextStyle::new(12.5, 400.0))
            .color(INK_2.into())
            .truncate()
            .max_w(MAX_WIDTH)
            .transition(Transition {
                springs: SpringPair::new(fade, fade),
                ..Transition::opacity()
            })
    })
}
