use rune::{Key, KeyEvent, Mods, Tx};

use super::{Host, below, opening};

pub fn on_change(s: &mut Host, tx: &mut Tx) {
    let effects = s.panel.on_text_changed(s.now(tx));
    s.run(effects, tx);
}

pub fn on_submit(s: &mut Host, tx: &mut Tx) {
    let effects = s.panel.on_submit(s.now(tx));
    s.run(effects, tx);
}

/// The field hears every key before its editor does.
pub fn on_field_key(s: &mut Host, event: &KeyEvent, tx: &mut Tx) -> bool {
    if matches!(event.key, Key::Text(_)) {
        s.perf.key(tx.input_time());
    }
    let now = s.now(tx);
    opening::on_key(&mut s.panel.opening, now);
    escape(s, event, tx)
}

/// The window hears a key first when nothing has focus, and again after the field passed it on.
pub fn on_key(s: &mut Host, event: &KeyEvent, tx: &mut Tx) -> bool {
    if tx.focused().is_none() {
        let now = s.now(tx);
        opening::on_key(&mut s.panel.opening, now);
        if escape(s, event, tx) {
            return true;
        }
    }
    below::on_key(&mut s.panel.tabs, event)
}

pub fn on_mods(s: &mut Host, mods: Mods, _: &mut Tx) {
    below::on_mods(&mut s.panel.tabs, mods);
}

fn escape(s: &mut Host, event: &KeyEvent, tx: &mut Tx) -> bool {
    if !matches!(event.key, Key::Escape) {
        return false;
    }
    let effects = s.panel.on_dismiss();
    s.run(effects, tx);
    true
}
