use std::time::Duration;

use rune::Mods;
use sigil_core::Draft;

use super::*;
use crate::panel::hint::HintState;

fn panel(now: Instant) -> Panel {
    Panel::new(now, None::<Draft>, HintState::default())
}

fn chord(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    }
}

fn removed(p: &mut Panel, now: Instant) {
    let effects = p.on_trashed(now, "notes/a.md".into(), "trash/a.md".into());
    assert_eq!(effects, [Effect::Wake(toast::UNDO_FOR)]);
}

#[test]
fn cmd_z_puts_the_note_back_once() {
    let now = Instant::now();
    let mut p = panel(now);
    p.last_saved = Some("notes/a.md".into());
    assert_eq!(p.undo_trash_key(&chord(Key::Command('z'))), None);
    removed(&mut p, now);
    assert_eq!(p.last_saved, None, "⌘E no longer aims at it");
    assert_eq!(p.toast, Some(Toast::trashed(now)));

    let restore = Effect::RestoreTrash {
        from: "trash/a.md".into(),
        to: "notes/a.md".into(),
    };
    assert_eq!(
        p.on_field_key(&chord(Key::Command('z'))),
        Some(vec![restore])
    );
    assert_eq!(p.undo_trash_key(&chord(Key::Command('z'))), None);
}

#[test]
fn the_undo_waits_out_its_five_seconds() {
    let now = Instant::now();
    let mut p = panel(now);
    removed(&mut p, now);
    let almost = now + toast::UNDO_FOR - Duration::from_millis(1);
    assert_eq!(
        p.on_undo_due(almost),
        [Effect::Wake(Duration::from_millis(1))]
    );
    assert!(p.last_trash.is_some());
    assert!(p.on_undo_due(now + toast::UNDO_FOR).is_empty());
    assert_eq!(p.last_trash, None);

    // A summon after the time ends it too, in case the hidden panel ran no timer.
    removed(&mut p, now);
    p.on_summon(now + toast::UNDO_FOR, None);
    assert_eq!(p.last_trash, None);
}

#[test]
fn an_open_note_edit_holds_the_note_rows() {
    let now = Instant::now();
    let mut p = panel(now);
    assert_eq!(
        p.trash_note_row("notes/a.md".into()),
        [Effect::TrashNote("notes/a.md".into())]
    );
    p.start_note_edit("notes/a.md".into(), "words");
    assert!(p.trash_note_row("notes/a.md".into()).is_empty());
    assert!(p.trash_note_row("notes/b.md".into()).is_empty());
    assert_eq!(p.problem.as_deref(), Some("↵ save or esc cancel first"));
}

#[test]
fn a_search_undoes_with_its_words_unchanged_and_leaves_new_words_their_undo() {
    let now = Instant::now();
    let mut p = panel(now);
    p.start_search();
    p.value.insert("needle");
    removed(&mut p, now);
    p.value.insert("s");
    assert_eq!(p.undo_trash_key(&chord(Key::Command('z'))), None);
    p.value.replace_text("needle".to_owned());
    assert!(p.undo_trash_key(&chord(Key::Command('z'))).is_some());

    // The capture field gives ⌘Z to the note only while it is empty.
    let mut p = panel(now);
    p.edit.insert("half a line");
    removed(&mut p, now);
    assert_eq!(p.undo_trash_key(&chord(Key::Command('z'))), None);
    assert!(p.last_trash.is_some());
}
