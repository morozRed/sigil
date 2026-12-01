use rune::{Key, KeyEvent, Mods, Tx};

use super::editing::Mode;
use super::{Host, opening};

pub fn on_change(s: &mut Host, tx: &mut Tx) {
    let effects = s.panel.on_input_changed(s.now(tx));
    s.run(effects, tx);
}

pub fn on_submit(s: &mut Host, tx: &mut Tx) {
    let effects = s.panel.on_input_submit(s.now(tx));
    s.run(effects, tx);
}

/// A key during the close ends it at once, so the panel stops holding the keyboard.
fn cut_close(s: &mut Host) -> bool {
    if s.panel.shown || !s.panel.opening.closing() {
        return false;
    }
    s.hide_now();
    true
}

/// The field hears every key before its editor does.
pub fn on_field_key(s: &mut Host, event: &KeyEvent, tx: &mut Tx) -> bool {
    if cut_close(s) {
        return true;
    }
    if matches!(event.key, Key::Text(_)) {
        s.perf.key(tx.input_time());
    }
    let now = s.now(tx);
    opening::on_key(&mut s.panel.opening, now);
    escape(s, event, tx) || tabs(s, event, tx)
}

/// The window hears a key first when nothing has focus, and again after the field passed it on.
pub fn on_key(s: &mut Host, event: &KeyEvent, tx: &mut Tx) -> bool {
    if cut_close(s) {
        return true;
    }
    if tx.focused().is_none() {
        let now = s.now(tx);
        opening::on_key(&mut s.panel.opening, now);
        if escape(s, event, tx) {
            return true;
        }
    }
    let Some(effects) = s.panel.on_tab_key(event, false) else {
        return false;
    };
    s.run(effects, tx);
    true
}

pub fn on_mods(s: &mut Host, mods: Mods, tx: &mut Tx) {
    let effects = s.panel.on_mods(s.now(tx), mods);
    s.run(effects, tx);
}

/// Tab, ⌘1 to ⌘4, ⌘, and, with nothing typed, Up, Down and Enter belong to the tabs. The field's
/// editor would take Up, Down and Enter, and focus traversal would take Tab, before the window
/// heard them, so the tabs hear them here.
fn tabs(s: &mut Host, event: &KeyEvent, tx: &mut Tx) -> bool {
    let searching = s.panel.mode == Mode::Searching;
    let effects = s.panel.on_field_key(event);
    // A search opening or closing swaps the text the field holds.
    if searching != (s.panel.mode == Mode::Searching) {
        s.panel.sync_field_grow(s.now(tx), opening::animates());
    }
    let Some(effects) = effects else {
        return false;
    };
    s.run(effects, tx);
    true
}

fn escape(s: &mut Host, event: &KeyEvent, tx: &mut Tx) -> bool {
    if !matches!(event.key, Key::Escape) {
        return false;
    }
    let effects = s.panel.on_escape();
    if s.panel.shown {
        s.panel.sync_field_grow(s.now(tx), opening::animates());
    }
    s.run(effects, tx);
    true
}
