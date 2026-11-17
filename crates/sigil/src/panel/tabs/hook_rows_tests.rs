use std::fs;
use std::path::Path;

use sigil_core::{Config, Paths};
use sigil_hooks::edit::Field;
use sigil_hooks::overview::Zoned;

use super::super::hooks::{HookList, Row, load_rows};
use super::*;

fn row(name: &str, fields: &[Field]) -> Row {
    Row {
        path: format!("/h/{name}.yaml").into(),
        key: name.into(),
        title: name.into(),
        time: "08:30".into(),
        id: Some(name.into()),
        fields: fields.iter().map(|f| (*f, "v".to_owned())).collect(),
        ..Row::default()
    }
}

fn broken(name: &str) -> Row {
    Row {
        path: format!("/h/{name}.yaml").into(),
        key: name.into(),
        time: "error".into(),
        failed: true,
        ..Row::default()
    }
}

const FIELDS: [Field; 3] = [Field::Enabled, Field::Title, Field::At];

fn list(rows: Vec<Row>) -> HookList {
    let mut list = HookList::default();
    list.show(rows);
    list
}

fn ids(list: &HookList) -> Vec<String> {
    list.items().into_iter().map(|item| item.id).collect()
}

#[test]
fn nothing_shows_before_the_first_list_lands() {
    assert!(HookList::default().items().is_empty());
}

#[test]
fn no_hooks_still_offers_the_two_actions() {
    let list = list(Vec::new());
    assert_eq!(ids(&list), [BRIEF_ID, NEW_ID]);
    let kinds: Vec<_> = list.items().into_iter().map(|i| i.kind).collect();
    assert_eq!(kinds, [RowKind::SetupBrief, RowKind::NewHook]);
}

#[test]
fn a_brief_file_hides_the_setup_row_even_when_it_did_not_load() {
    let loaded = list(vec![row("brief", &FIELDS)]);
    assert_eq!(ids(&loaded), ["brief", NEW_ID]);
    let bad = list(vec![broken("brief")]);
    assert_eq!(ids(&bad), ["brief", NEW_ID]);
    let other = list(vec![row("tidy", &FIELDS)]);
    assert_eq!(ids(&other), ["tidy", BRIEF_ID, NEW_ID]);
}

#[test]
fn an_expanded_hook_lists_its_fields_under_it_and_only_one_expands() {
    let mut list = list(vec![row("a", &FIELDS), row("b", &FIELDS)]);
    list.picked = Some("a".into());
    assert!(list.expand());
    assert_eq!(
        ids(&list),
        [
            "a",
            "a\u{b7}enabled",
            "a\u{b7}title",
            "a\u{b7}at",
            "b",
            BRIEF_ID,
            NEW_ID
        ]
    );
    list.picked = Some("b".into());
    assert!(list.expand());
    assert_eq!(
        ids(&list),
        [
            "a",
            "b",
            "b\u{b7}enabled",
            "b\u{b7}title",
            "b\u{b7}at",
            BRIEF_ID,
            NEW_ID
        ],
        "opening b closes a"
    );
    let heights: Vec<f32> = list.items().iter().map(Item::height).collect();
    assert_eq!(heights[0], 52.0);
    assert_eq!(heights[2], 32.0);
}

#[test]
fn a_file_that_did_not_load_has_no_fields_to_expand() {
    let mut list = list(vec![broken("bad")]);
    list.picked = Some("bad".into());
    assert!(list.expand(), "the key is taken");
    assert_eq!(list.expanded, None);
    assert_eq!(ids(&list), ["bad", BRIEF_ID, NEW_ID]);
}

#[test]
fn the_pick_walks_hooks_and_fields_and_wraps() {
    let mut list = list(vec![row("a", &FIELDS)]);
    list.picked = Some("a".into());
    list.expand();
    let mut seen = Vec::new();
    for _ in 0..7 {
        seen.push(list.pick(false).unwrap());
    }
    assert_eq!(
        seen,
        [
            "a\u{b7}enabled",
            "a\u{b7}title",
            "a\u{b7}at",
            BRIEF_ID,
            NEW_ID,
            "a",
            "a\u{b7}enabled"
        ]
    );
    assert_eq!(list.pick(true).as_deref(), Some("a"));
    let mut fresh = HookList::default();
    fresh.show(vec![row("a", &FIELDS)]);
    assert_eq!(
        fresh.pick(true).as_deref(),
        Some(NEW_ID),
        "Up from nothing is the last row"
    );
}

#[test]
fn collapsing_from_a_field_moves_the_pick_up_to_its_hook() {
    let mut list = list(vec![row("a", &FIELDS)]);
    list.picked = Some("a".into());
    list.expand();
    list.picked = Some("a\u{b7}title".into());
    assert!(list.collapse());
    assert_eq!(list.picked.as_deref(), Some("a"));
    assert_eq!(list.expanded, None);
    assert_eq!(list.picked_path().as_deref(), Some(Path::new("/h/a.yaml")));
    list.picked = Some(NEW_ID.into());
    assert!(!list.collapse(), "an action row is not a hook");
    assert!(!list.expand());
}

#[test]
fn a_list_that_lost_the_picked_field_settles_on_its_hook() {
    let mut list = list(vec![row("a", &FIELDS)]);
    list.picked = Some("a".into());
    list.expand();
    list.picked = Some("a\u{b7}at".into());
    list.show(vec![row("a", &[Field::Enabled])]);
    list.settle();
    assert_eq!(list.picked.as_deref(), Some("a"));
    list.show(Vec::new());
    list.settle();
    assert_eq!((list.picked, list.expanded), (None, None));
}

#[test]
fn a_new_hook_is_picked_and_expanded_once_its_list_lands() {
    let mut list = list(vec![row("a", &FIELDS)]);
    list.select_after = Some("/h/b.yaml".into());
    list.settle();
    assert_eq!(list.picked, None, "the hook is not in the list yet");
    list.show(vec![row("a", &FIELDS), row("b", &FIELDS)]);
    list.settle();
    assert_eq!(list.picked.as_deref(), Some("b"));
    assert_eq!(list.expanded.as_deref(), Some("b"));
    assert_eq!(list.select_after, None);
}

fn home(name: &str) -> Paths {
    let home = std::env::temp_dir().join(format!("sigil-hook-rows-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    let paths = Paths::new(home, &Config::default());
    paths.ensure().expect("home");
    fs::create_dir_all(paths.hooks()).expect("hooks folder");
    paths
}

fn write(paths: &Paths, id: &str, text: &str) {
    fs::write(paths.hooks().join(format!("{id}.yaml")), text).expect("hook file");
}

#[test]
fn rows_say_off_for_a_disabled_hook_and_keep_orange_for_a_failed_one() {
    let paths = home("off");
    let steps = "steps:\n  - save_note:\n      path: out.md\n";
    write(
        &paths,
        "daily",
        &format!("title: Daily\ntrigger:\n  schedule:\n    at: \"08:30\"\n{steps}"),
    );
    write(
        &paths,
        "idle",
        &format!("title: Idle\nenabled: false\ntrigger:\n  schedule:\n    at: \"07:00\"\n{steps}"),
    );
    write(&paths, "broken", "title: Bad\ntrigger: [oops\n");
    let now: Zoned = "2026-11-13T09:00[America/Chicago]".parse().unwrap();

    let rows = load_rows(&paths, &now);

    let shown: Vec<_> = rows
        .iter()
        .map(|r| (r.title.as_str(), r.time.as_str(), r.off, r.failed))
        .collect();
    assert_eq!(
        shown,
        [
            ("Daily", "08:30", false, false),
            ("Idle", "Off", true, false),
            ("broken.yaml", "error", false, true),
        ],
        "enabled hooks, then disabled ones, then files that did not load"
    );
    assert_eq!(rows[1].day, None);
    assert_eq!(rows[1].id.as_deref(), Some("idle"));
    assert_eq!(rows[2].id, None);
    let names: Vec<_> = rows[1]
        .fields
        .iter()
        .map(|(f, v)| (f.name(), v.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("enabled", "false"),
            ("title", "Idle"),
            ("at", "07:00"),
            ("weekdays", "every day"),
            ("missed", "12h")
        ]
    );
    let _ = fs::remove_dir_all(&paths.home);
}
