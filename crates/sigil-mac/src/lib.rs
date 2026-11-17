//! What Sigil needs from macOS and Rune does not give it.

mod frontmost;
mod modifiers;

pub use frontmost::{FrontApp, frontmost};
pub use modifiers::{ModifierMonitor, Modifiers};
