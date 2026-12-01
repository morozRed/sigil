use std::path::PathBuf;
use std::time::Instant;

use rune::{Key, KeyEvent, Mods};

use super::super::editing::{Mode, Target};
use super::super::hint::HintState;
use super::super::state::{Effect, Panel};
use super::super::tabs::Tab;
use super::super::tabs::notes::Row;

fn note(name: &str) -> PathBuf {
    PathBuf::from(format!("/notes/{name}.md"))
}

fn row(name: &str, text: &str) -> Row {
    Row {
        path: note(name),
        id: None,
        key: name.to_owned(),
        time: "09:00".to_owned(),
        text: text.to_owned(),
    }
}

fn press(panel: &mut Panel, key: Key) -> Option<Vec<Effect>> {
    panel.on_field_key(&KeyEvent {
        key,
        mods: Mods::default(),
    })
}

fn chord(panel: &mut Panel, key: Key, shift: bool) -> Option<Vec<Effect>> {
    panel.on_field_key(&KeyEvent {
        key,
        mods: Mods {
            cmd: true,
            logo: true,
            shift,
            ..Mods::default()
        },
    })
}

fn cmd(panel: &mut Panel, c: char) -> Option<Vec<Effect>> {
    chord(panel, Key::Command(c), false)
}

/// A panel with a half-typed line, searching, with two results landed.
fn searching() -> Panel {
    let mut panel = Panel::new(Instant::now(), None, HintState::default());
    panel.shown = true;
    panel.edit.insert("half a thought");
    panel.on_text_changed(Instant::now());
    assert_eq!(cmd(&mut panel, 'f'), Some(Vec::new()));
    panel.search.show(vec![
        row("first", "see https://example.com/a."),
        row("second", "no address"),
    ]);
    panel
}

#[test]
fn a_search_types_into_its_own_value_and_escape_brings_the_draft_back() {
    let mut p = searching();
    let draft = p.draft.clone();
    assert_eq!(p.mode, Mode::Searching);
    assert_eq!(p.editing_label().as_deref(), Some("Search"));
    assert!(!p.multi_line());
    p.active_edit_mut().insert("parser");
    assert!(p.on_input_changed(Instant::now()).is_empty());
    assert_eq!(p.value.text, "parser");
    assert_eq!(p.edit.text, "half a thought");
    assert_eq!(p.draft, draft);

    assert!(
        p.on_escape().is_empty(),
        "the first Esc only ends the search"
    );
    assert_eq!(p.mode, Mode::Capture);
    assert_eq!(p.tabs.tab, Tab::Today);
    assert_eq!(p.active_edit().text, "half a thought");
    assert_eq!(p.draft, draft);
}

#[test]
fn up_down_and_enter_work_on_the_results() {
    let mut p = searching();
    assert_eq!(p.search.picked, Some(note("first")), "picked as it lands");
    assert_eq!(
        press(&mut p, Key::Down),
        Some(vec![Effect::RevealRow("second".to_owned())])
    );
    assert_eq!(
        press(&mut p, Key::Down),
        Some(vec![Effect::RevealRow("first".to_owned())])
    );
    press(&mut p, Key::Up);
    assert_eq!(
        press(&mut p, Key::Enter),
        Some(vec![Effect::EditNote(note("second"))])
    );
    assert_eq!(
        p.on_input_submit(Instant::now()),
        vec![Effect::EditNote(note("second"))],
        "Enter never commits the draft"
    );

    p.start_note_edit(note("second"), "no address");
    assert!(matches!(
        p.mode,
        Mode::Editing {
            target: Target::Note { .. },
            ..
        }
    ));
}

#[test]
fn with_nothing_picked_enter_edits_the_first_result_and_no_results_do_nothing() {
    let mut p = searching();
    assert!(p.press_note_row(note("first")).is_empty());
    assert_eq!(p.search.picked, None, "a second click lets the row go");
    assert_eq!(
        press(&mut p, Key::Enter),
        Some(vec![Effect::EditNote(note("first"))])
    );
    p.search.show(Vec::new());
    assert_eq!(press(&mut p, Key::Enter), Some(Vec::new()));
}

#[test]
fn the_picked_result_opens_its_file_and_its_address() {
    let mut p = searching();
    assert_eq!(cmd(&mut p, 'o'), Some(vec![Effect::Open(note("first"))]));
    assert_eq!(
        chord(&mut p, Key::Command('o'), true),
        Some(vec![Effect::OpenUrl("https://example.com/a".to_owned())])
    );
    press(&mut p, Key::Down);
    assert_eq!(chord(&mut p, Key::Command('o'), true), Some(Vec::new()));
}

#[test]
fn a_click_on_a_result_stays_in_the_search() {
    let mut p = searching();
    assert!(p.press_note_row(note("second")).is_empty());
    assert_eq!(p.search.picked, Some(note("second")));
    assert_eq!(p.tabs.picked, None, "the list's pick is its own");
    assert_eq!(
        p.edit_note_row(note("first")),
        vec![Effect::EditNote(note("first"))]
    );
    assert_eq!(p.mode, Mode::Searching, "until the note is read");
}

#[test]
fn copy_takes_the_picked_result_only_while_nothing_is_typed() {
    let mut p = searching();
    assert_eq!(
        cmd(&mut p, 'c'),
        Some(vec![Effect::Copy(
            "see https://example.com/a.\n\n(sigil note: /notes/first.md)".to_owned()
        )])
    );
    p.value.insert("see");
    assert_eq!(cmd(&mut p, 'c'), None, "the field copies its own selection");
}

#[test]
fn keys_the_search_does_not_use_stay_with_the_field() {
    let mut p = searching();
    assert_eq!(
        chord(&mut p, Key::Backspace, false),
        Some(vec![Effect::TrashNote(note("first"))]),
        "with an empty search box, ⌘⌫ deletes the picked note"
    );

    p.value.insert("example");
    assert_eq!(
        chord(&mut p, Key::Backspace, false),
        None,
        "with a query typed, ⌘⌫ edits the search box"
    );
    assert_eq!(
        chord(&mut p, Key::Backspace, true),
        Some(vec![Effect::TrashNote(note("first"))]),
        "with a query typed, ⌘⇧⌫ deletes the picked note"
    );

    p.value.clear();
    p.search.toggle(note("first"));
    assert_eq!(
        chord(&mut p, Key::Backspace, false),
        None,
        "with no result picked, ⌘⌫ deletes text"
    );
    assert_eq!(press(&mut p, Key::Left), None);
    assert_eq!(p.mode, Mode::Searching);
}

#[test]
fn a_tab_key_or_click_leaves_the_search_for_that_tab() {
    let mut p = searching();
    cmd(&mut p, '2');
    assert_eq!((p.mode.clone(), p.tabs.tab), (Mode::Capture, Tab::Agents));

    let mut p = searching();
    press(&mut p, Key::Tab);
    assert_eq!((p.mode.clone(), p.tabs.tab), (Mode::Capture, Tab::Agents));

    let mut p = searching();
    p.select_tab(Tab::Today);
    assert_eq!(
        p.mode,
        Mode::Capture,
        "the tab already showing closes it too"
    );
    assert_eq!(p.edit.text, "half a thought");
}

#[test]
fn hiding_the_panel_ends_the_search() {
    let mut p = searching();
    assert!(p.on_dismiss().contains(&Effect::Hide));
    assert_eq!(p.mode, Mode::Capture);
}

#[test]
fn cmd_f_never_takes_the_field_from_a_note_edit() {
    let mut p = Panel::new(Instant::now(), None, HintState::default());
    p.start_note_edit(note("first"), "unsaved words");
    cmd(&mut p, 'f');
    assert_eq!(p.editing_note_path(), Some(note("first").as_path()));
    assert_eq!(p.value.text, "unsaved words");
}

#[test]
fn a_gone_note_leaves_the_results() {
    let mut p = searching();
    p.forget_note(&note("first"));
    assert_eq!(p.search.rows.len(), 1);
    assert_eq!(p.search.picked, None);
}

#[test]
fn fast_enter_before_new_results_land_never_edits_a_stale_pick() {
    let mut p = searching();
    p.value.insert("alpha");
    p.on_input_changed(Instant::now());
    p.search.show(vec![row("alpha", "alpha hit")]);
    assert_eq!(
        press(&mut p, Key::Enter),
        Some(vec![Effect::EditNote(note("alpha"))])
    );

    p.value.replace_text("beta");
    p.on_input_changed(Instant::now());
    assert!(p.search.pending());
    assert_eq!(press(&mut p, Key::Enter), Some(Vec::new()));

    p.search.show(vec![row("beta", "beta hit")]);
    assert!(!p.search.pending());
    assert_eq!(
        press(&mut p, Key::Enter),
        Some(vec![Effect::EditNote(note("beta"))])
    );
}
