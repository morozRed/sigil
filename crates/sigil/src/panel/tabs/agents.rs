//! SG-12 replaces this body.

use rune::El;

use super::TabsState;
use crate::panel::below::{empty_line, label};

pub fn body(_: &TabsState) -> El {
    rune::col()
        .child(label("Agents"))
        .child(empty_line("No agents tracked yet."))
}
