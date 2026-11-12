//! SG-11 replaces this file. It may move `TabsState`, `on_key` and `on_mods` into `tabs/mod.rs`
//! and re-export them here.

use rune::{El, KeyEvent, Mods};

#[derive(Clone, Copy, Debug, Default)]
pub struct TabsState;

pub fn view(_state: &TabsState) -> Option<El> {
    None
}

/// Called for keys the field leaves alone. True takes the key.
pub fn on_key(_state: &mut TabsState, _event: &KeyEvent) -> bool {
    false
}

pub fn on_mods(_state: &mut TabsState, _mods: Mods) {}
