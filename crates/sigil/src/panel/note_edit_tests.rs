use std::path::PathBuf;
use std::time::Instant;

use rune::{Key, KeyEvent, Mods};
use sigil_core::{Edit, NoteId, Written};

use super::super::editing::{Mode, Target};
use super::super::hint::HintState;
use super::super::state::{Effect, Panel};
use super::super::tabs::Tab;
use super::super::tabs::notes::{Day, Row};

fn note(name: &str) -> PathBuf {
    PathBuf::from(format!("/notes/{name}.md"))
}

fn panel() -> Panel {
    let mut panel = Panel::new(Instant::now(), None, HintState::default());
    let rows = ["newer", "older"]
        .iter()
        .map(|name| Row {
            path: note(name),
            id: None,
            key: (*name).to_owned(),
            time: "09:00".to_owned(),
            text: (*name).to_owned(),
        })
        .collect();
    panel.tabs.notes.show(Day::today(rows));
    panel
}

fn press(panel: &mut Panel, key: Key) -> Option<Vec<Effect>> {
    panel.on_field_key(&KeyEvent {
        key,
        mods: Mods::default(),
    })
}

fn cmd(panel: &mut Panel, c: char) -> Option<Vec<Effect>> {
    panel.on_field_key(&KeyEvent {
        key: Key::Command(c),
        mods: Mods {
            cmd: true,
            logo: true,
            ..Mods::default()
        },
    })
}

#[test]
fn enter_on_a_picked_note_edits_it_and_leaves_the_draft_alone() {
    let mut p = panel();
    press(&mut p, Key::Down);
    assert_eq!(
        press(&mut p, Key::Enter),
        Some(vec![Effect::EditNote(note("newer"))])
    );

    p.start_note_edit(note("newer"), "fixed the parser\n");
    assert_eq!(p.active_edit().text, "fixed the parser");
    assert_eq!(
        p.field_note().map(|n| n.words).as_deref(),
        Some("↵ save · esc cancel")
    );
    assert!(p.edit.text.is_empty(), "the capture field is not the note");

    p.value.insert(" and its tests");
    let now = Instant::now();
    assert_eq!(
        p.on_input_submit(now),
        vec![Effect::SaveNote {
            path: note("newer"),
            body: "fixed the parser and its tests".to_owned(),
        }]
    );
    assert_eq!(
        p.mode,
        Mode::Capture,
        "the next keys go to the capture field"
    );
    assert_eq!(p.tabs.picked, None, "the pick was for the edit");
    assert!(
        p.on_input_submit(now).is_empty(),
        "a save in flight is not repeated"
    );
    p.on_note_saved(now);
    assert!(p.toast.is_some());
}

#[test]
fn a_refused_save_puts_the_text_back_for_another_try() {
    let mut p = panel();
    let edit = Edit {
        path: note("older"),
        body: "the new words".to_owned(),
        edited: jiff::Timestamp::now(),
    };
    p.on_note_failed(edit.clone(), "Permission denied");
    assert_eq!(p.active_edit().text, "the new words");
    assert!(p.problem.is_some());

    let mut typing = panel();
    typing.edit.insert("the next line");
    typing.on_note_failed(edit, "Permission denied");
    assert_eq!(
        typing.mode,
        Mode::Capture,
        "a line being typed keeps the field"
    );
    assert!(typing.problem.is_some());
}

#[test]
fn escape_cancels_a_note_edit_before_it_hides_the_panel() {
    let mut p = panel();
    p.shown = true;
    p.edit.insert("half a thought");
    let draft = p.draft.clone();
    p.start_note_edit(note("older"), "the saved text");

    assert!(p.on_escape().is_empty(), "the first Esc only ends the edit");
    assert_eq!(p.mode, Mode::Capture);
    assert_eq!(p.active_edit().text, "half a thought");
    assert_eq!(p.draft, draft);
    assert!(p.on_escape().contains(&Effect::Hide));
}

#[test]
fn a_note_left_empty_is_not_saved() {
    let mut p = panel();
    p.start_note_edit(note("older"), "the saved text");
    p.value.clear();
    assert!(p.on_input_submit(Instant::now()).is_empty());
    assert!(p.problem.is_some());
    assert!(matches!(
        p.mode,
        Mode::Editing {
            target: Target::Note { .. },
            saving: false
        }
    ));
}

#[test]
fn command_e_edits_the_last_saved_note_and_command_o_opens_the_pick() {
    let mut p = panel();
    assert_eq!(
        cmd(&mut p, 'e'),
        Some(vec![Effect::EditNote(note("newer"))]),
        "after a restart the newest note in the index stands in"
    );
    let mut empty = panel();
    empty.tabs.notes.show(Day::today(Vec::new()));
    assert_eq!(cmd(&mut empty, 'e'), Some(Vec::new()), "no notes at all");
    p.on_written(Written::Committed {
        id: NoteId::generate(),
        path: note("just-saved"),
    });
    assert_eq!(
        cmd(&mut p, 'e'),
        Some(vec![Effect::EditNote(note("just-saved"))])
    );

    press(&mut p, Key::Down);
    press(&mut p, Key::Down);
    assert_eq!(cmd(&mut p, 'o'), Some(vec![Effect::Open(note("older"))]));
    assert_eq!(
        cmd(&mut p, 'e'),
        Some(vec![Effect::EditNote(note("older"))]),
        "a pick wins over the last saved note"
    );
}

#[test]
fn the_first_summon_asks_what_just_happened_and_no_prompt_repeats() {
    let mut p = panel();
    p.advance_prompt(20, 7);
    assert_eq!(p.placeholder(), "What just happened?");
    let mut last = p.placeholder();
    for roll in 0..50 {
        p.advance_prompt(20, roll);
        assert_ne!(p.placeholder(), last);
        last = p.placeholder();
    }
}

#[test]
fn an_open_note_edit_holds_against_tab_switches_and_another_command_e() {
    let mut p = panel();
    p.start_note_edit(note("older"), "the saved text");
    p.value.insert(" and more");
    let tab = p.tabs.tab;
    let keys = [
        KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        },
        KeyEvent {
            key: Key::Tab,
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
        },
    ];
    for event in keys {
        assert_eq!(p.on_field_key(&event), Some(Vec::new()));
    }
    for c in ['2', '4', ',', 'e'] {
        assert_eq!(cmd(&mut p, c), Some(Vec::new()), "⌘{c}");
    }
    let cmd_shift_2 = KeyEvent {
        key: Key::Command('2'),
        mods: Mods {
            cmd: true,
            logo: true,
            shift: true,
            ..Mods::default()
        },
    };
    assert_eq!(
        p.on_field_key(&cmd_shift_2),
        None,
        "⌘⇧2 is not a tab switch and does not warn"
    );
    assert_eq!(p.select_tab(Tab::Agents), None, "a click on a tab");
    assert_eq!(p.tabs.tab, tab);
    assert_eq!(p.active_edit().text, "the saved text and more");
    assert!(p.editing_note());
    assert_eq!(
        p.field_note().map(|n| n.words).as_deref(),
        Some("↵ save or esc cancel first")
    );

    p.on_escape();
    assert_eq!(cmd(&mut p, '2'), Some(Vec::new()));
    assert_eq!(
        p.tabs.tab,
        Tab::Agents,
        "with the edit ended the tabs switch"
    );
}

#[test]
fn a_note_edit_survives_hiding_the_panel_until_the_next_summon() {
    let mut p = panel();
    p.shown = true;
    p.keys = true;
    p.edit.insert("half a thought");
    p.start_note_edit(note("older"), "the saved text");
    p.value.insert(" and more");

    assert!(p.on_hotkey().contains(&Effect::Hide));
    assert!(p.on_hotkey().contains(&Effect::Capture));
    p.on_summon(Instant::now(), None);
    assert!(p.editing_note());
    assert_eq!(p.active_edit().text, "the saved text and more");
    assert_eq!(p.edit.text, "half a thought", "the draft is still its own");

    assert_eq!(
        p.on_input_submit(Instant::now()),
        vec![Effect::SaveNote {
            path: note("older"),
            body: "the saved text and more".to_owned(),
        }]
    );
}

#[test]
fn a_click_toggles_the_pick_and_hover_edit_or_enter_edits_the_note() {
    let mut p = panel();
    assert!(p.press_note_row(note("older")).is_empty());
    assert_eq!(p.tabs.picked, Some(note("older")));
    assert!(p.press_note_row(note("older")).is_empty());
    assert_eq!(p.tabs.picked, None, "a second click lets the note go");
    p.press_note_row(note("older"));
    assert_eq!(
        press(&mut p, Key::Enter),
        Some(vec![Effect::EditNote(note("older"))])
    );
    assert_eq!(
        p.edit_note_row(note("newer")),
        vec![Effect::EditNote(note("newer"))],
        "hover edit or double-click edits immediately"
    );
    p.start_note_edit(note("newer"), "body");
    assert_eq!(p.editing_note_path(), Some(note("newer").as_path()));
    assert!(
        p.press_note_row(note("older")).is_empty(),
        "an open note edit holds against switching to another note"
    );
    assert!(p.problem.is_some());
}
