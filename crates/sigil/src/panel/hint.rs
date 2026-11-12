//! SG-10 replaces this file.

use rune::{El, TextStyle};
use sigil_core::Config;

use sigil::ui::tokens::INK_3;

pub type HintText = El;

#[derive(Clone, Copy, Debug, Default)]
pub struct HintState;

impl HintState {
    pub fn new(_config: &Config) -> HintState {
        HintState
    }
}

/// Called after every edit with the field's whole text.
pub fn update(_state: &mut HintState, _text: &str) {}

pub fn text(_state: &HintState) -> HintText {
    rune::text("↵ save")
        .key("hint")
        .font(TextStyle::new(13.0, 400.0))
        .color(INK_3.into())
}
