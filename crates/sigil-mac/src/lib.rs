//! What Sigil needs from macOS and Rune does not give it.

mod frontmost;
mod modifiers;
mod trash;

pub use frontmost::{FrontApp, frontmost, reduce_motion};
pub use modifiers::{ModifierMonitor, Modifiers};
pub use trash::trash_item;
