use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use rune::{Key, KeyEvent, Mods};
use sigil_core::{Config, Paths};
use sigil_hooks::edit::Field;
use sigil_hooks::overview::Zoned;

use super::super::hint::HintState;
use super::super::reload::ConfigState;
use super::super::state::DraftSave;
use super::super::tabs::hooks::load_rows;
use super::*;

const STEPS: &str = "steps:\n  - save_note:\n      path: out.md\n";
const AGENT_STEPS: &str = "steps:\n  - run_agent:\n      agent: claude\n      prompt: p.md\n";
const DAILY: &str = "trigger:\n  schedule:\n    at: \"08:30\"\n";

fn home(name: &str) -> Paths {
    let home = std::env::temp_dir().join(format!("sigil-hook-keys-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    let paths = Paths::new(home, &Config::default());
    paths.ensure().expect("home");
    fs::create_dir_all(paths.hooks()).expect("hooks folder");
    paths
}

fn write(paths: &Paths, id: &str, title: &str, extra: &str, trigger: &str, steps: &str) -> PathBuf {
    let file = paths.hooks().join(format!("{id}.yaml"));
    fs::write(&file, format!("title: {title}\n{extra}{trigger}{steps}")).expect("hook file");
    file
}

/// A summoned panel on the Hooks list with the hooks in `paths` loaded and nothing typed.
fn panel(paths: &Paths, config: &str) -> (Panel, Instant) {
    let now = Instant::now();
    let mut p = Panel::new(now, None, HintState::default());
    p.config = ConfigState::new(Config::parse(config).expect("a config"), None);
    p.on_hotkey();
    p.on_summon(now, None);
    p.on_focus(true);
    p.select_tab(Tab::Hooks);
    p.tabs.set_view(View::List);
    reload(&mut p, paths);
    (p, now)
}

fn reload(p: &mut Panel, paths: &Paths) {
    let at: Zoned = "2026-11-13T09:00[America/Chicago]".parse().unwrap();
    p.tabs.hooks.show(load_rows(paths, &at));
    p.tabs.hooks.settle();
}

fn press(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

fn cmd(key: char) -> KeyEvent {
    KeyEvent {
        key: Key::Command(key),
        mods: Mods {
            cmd: true,
            logo: true,
            ..Mods::default()
        },
    }
}

fn space() -> KeyEvent {
    press(Key::Text(" ".into()))
}

fn key(p: &mut Panel, event: KeyEvent) -> Vec<Effect> {
    p.on_field_key(&event).unwrap_or_default()
}

fn pick(p: &mut Panel, id: &str) {
    assert!(
        p.tabs.hooks.items().iter().any(|i| i.id == id),
        "no row {id}"
    );
    p.tabs.hooks.picked = Some(id.to_owned());
    p.tabs.picked = p.tabs.hooks.picked_path();
}

/// Picks the hook with this id, whose row key is its path.
fn pick_hook(p: &mut Panel, id: &str) {
    let key = p
        .tabs
        .hooks
        .rows
        .iter()
        .find(|row| row.id.as_deref() == Some(id))
        .map(|row| row.key.clone())
        .expect("a hook with that id");
    pick(p, &key);
}

fn note(p: &Panel) -> Option<String> {
    p.field_note().map(|n| n.words)
}

fn draft_effects(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|e| {
            matches!(
                e,
                Effect::SaveDraft(_) | Effect::Commit(_) | Effect::ClearDraft(_)
            )
        })
        .count()
}

#[test]
fn space_turns_the_picked_hook_off_and_a_disabled_one_on() {
    let paths = home("space");
    let on = write(&paths, "on", "On", "", DAILY, STEPS);
    let off = write(&paths, "off", "Off one", "enabled: false\n", DAILY, STEPS);
    let (mut p, _) = panel(&paths, "");
    pick_hook(&mut p, "on");
    assert_eq!(
        key(&mut p, space()),
        vec![Effect::ToggleHook {
            path: on,
            enable: false
        }]
    );
    let off_key = p
        .tabs
        .hooks
        .rows
        .iter()
        .find(|r| r.off)
        .unwrap()
        .key
        .clone();
    pick(&mut p, &off_key);
    assert_eq!(
        key(&mut p, space()),
        vec![Effect::ToggleHook {
            path: off,
            enable: true
        }]
    );
    assert_eq!(p.mode, Mode::Capture, "no agent, so no confirmation");
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn space_types_when_nothing_is_picked_or_a_line_is_typed() {
    let paths = home("types");
    write(&paths, "a", "A", "", DAILY, STEPS);
    let (mut p, now) = panel(&paths, "");
    assert_eq!(p.on_field_key(&space()), None, "nothing picked");
    pick_hook(&mut p, "a");
    p.edit.insert("a line");
    p.on_text_changed(now);
    assert_eq!(
        p.on_field_key(&space()),
        None,
        "a typed line keeps its space"
    );
    for event in [cmd('r'), cmd('e'), press(Key::Right), press(Key::Enter)] {
        assert_eq!(p.on_field_key(&event), None);
    }
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn turning_on_an_agent_hook_needs_a_second_press() {
    let paths = home("agent");
    let file = write(&paths, "ask", "Ask", "enabled: false\n", DAILY, AGENT_STEPS);
    let (mut p, _) = panel(&paths, "");
    let id = p.tabs.hooks.rows[0].key.clone();
    pick(&mut p, &id);

    assert!(key(&mut p, space()).is_empty());
    assert!(matches!(p.mode, Mode::HookConfirm { .. }));
    assert_eq!(
        note(&p).as_deref(),
        Some("Sends your notes to claude's provider · space or ↵ confirm · esc cancel")
    );
    assert_eq!(
        key(&mut p, space()),
        vec![Effect::ToggleHook {
            path: file.clone(),
            enable: true
        }]
    );
    assert_eq!(p.mode, Mode::Capture);

    key(&mut p, space());
    assert_eq!(
        key(&mut p, press(Key::Enter)),
        vec![Effect::ToggleHook {
            path: file,
            enable: true
        }],
        "Enter confirms too"
    );

    key(&mut p, space());
    p.on_escape();
    assert_eq!(p.mode, Mode::Capture, "Esc cancels and keeps the panel");
    assert!(p.shown);
    key(&mut p, space());
    assert_eq!(
        p.on_field_key(&press(Key::Down)),
        Some(vec![Effect::RevealRow(id.clone())])
    );
    assert_eq!(
        p.mode,
        Mode::Capture,
        "another key withdraws it and does its job"
    );
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn turning_an_agent_hook_off_needs_no_confirmation() {
    let paths = home("agent-off");
    let file = write(&paths, "ask", "Ask", "", DAILY, AGENT_STEPS);
    let (mut p, _) = panel(&paths, "");
    let id = p.tabs.hooks.rows[0].key.clone();
    pick(&mut p, &id);
    assert_eq!(
        key(&mut p, space()),
        vec![Effect::ToggleHook {
            path: file,
            enable: false
        }]
    );
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn cmd_r_runs_the_hook_once_until_it_finishes() {
    let paths = home("run");
    write(&paths, "a", "Morning brief", "", DAILY, STEPS);
    let (mut p, _) = panel(&paths, "");
    let id = p.tabs.hooks.rows[0].key.clone();
    pick(&mut p, &id);

    let effects = key(&mut p, cmd('r'));
    assert_eq!(
        effects,
        vec![
            Effect::Toast("Running Morning brief…".into()),
            Effect::RunHook { id: "a".into() }
        ]
    );
    assert!(key(&mut p, cmd('r')).is_empty(), "no second copy");
    assert_eq!(
        note(&p).as_deref(),
        Some("Morning brief is already running")
    );
    assert!(p.field_note().unwrap().warn);

    p.tabs.hooks.running.remove("a");
    assert_eq!(
        key(&mut p, cmd('r')).len(),
        2,
        "it can run again after it finished"
    );
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn cmd_e_opens_the_hook_file() {
    let paths = home("open");
    let file = write(&paths, "a", "A", "", DAILY, STEPS);
    let (mut p, _) = panel(&paths, "");
    let id = p.tabs.hooks.rows[0].key.clone();
    pick(&mut p, &id);
    assert_eq!(key(&mut p, cmd('e')), vec![Effect::Open(file.clone())]);
    assert_eq!(key(&mut p, press(Key::Enter)), vec![Effect::Open(file)]);
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn right_expands_and_left_collapses_with_the_pick_on_a_sensible_row() {
    let paths = home("expand");
    write(&paths, "a", "A", "", DAILY, STEPS);
    write(&paths, "b", "B", "", "trigger: manual\n", STEPS);
    let (mut p, _) = panel(&paths, "");
    key(&mut p, press(Key::Down));
    let first = p.tabs.hooks.picked.clone().unwrap();

    key(&mut p, press(Key::Right));
    let ids: Vec<_> = p.tabs.hooks.items().into_iter().map(|i| i.id).collect();
    assert_eq!(
        p.tabs.hooks.picked.as_deref(),
        Some(first.as_str()),
        "the pick stays on the hook"
    );
    assert_eq!(
        &ids[1..6],
        &[
            format!("{first}\u{b7}enabled"),
            format!("{first}\u{b7}title"),
            format!("{first}\u{b7}at"),
            format!("{first}\u{b7}weekdays"),
            format!("{first}\u{b7}missed"),
        ]
    );

    key(&mut p, press(Key::Down));
    key(&mut p, press(Key::Down));
    assert_eq!(p.tabs.hooks.picked.as_deref(), Some(ids[2].as_str()));
    key(&mut p, press(Key::Left));
    assert_eq!(p.tabs.hooks.picked.as_deref(), Some(first.as_str()));
    assert_eq!(p.tabs.hooks.expanded, None);

    let manual = p.tabs.hooks.rows[1].key.clone();
    pick(&mut p, &manual);
    key(&mut p, press(Key::Right));
    let fields: Vec<_> = p.tabs.hooks.rows[1]
        .fields
        .iter()
        .map(|(f, _)| f.name())
        .collect();
    assert_eq!(
        fields,
        ["enabled", "title"],
        "a manual hook has no schedule fields"
    );
    let _ = fs::remove_dir_all(&paths.home);
}

fn expanded(paths: &Paths, config: &str) -> (Panel, Instant, String) {
    let (mut p, now) = panel(paths, config);
    let id = p.tabs.hooks.rows[0].key.clone();
    pick(&mut p, &id);
    key(&mut p, press(Key::Right));
    (p, now, id)
}

#[test]
fn enter_on_a_field_starts_editing_with_its_current_value() {
    let paths = home("edit");
    let file = write(&paths, "a", "A", "", DAILY, STEPS);
    let (mut p, _, id) = expanded(&paths, "");
    pick(&mut p, &format!("{id}\u{b7}at"));

    assert!(key(&mut p, press(Key::Enter)).is_empty());

    assert_eq!(
        p.mode,
        Mode::Editing {
            target: Target::HookField {
                path: file,
                field: Field::At
            },
            saving: false
        }
    );
    assert_eq!(p.value.text, "08:30");
    assert_eq!(p.active_edit().text, "08:30");
    assert_eq!(
        note(&p).as_deref(),
        Some("↵ set Time of day · HH:MM · esc cancel")
    );
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn enter_on_the_enabled_field_toggles_like_space() {
    let paths = home("enabled-field");
    let file = write(&paths, "ask", "Ask", "enabled: false\n", DAILY, AGENT_STEPS);
    let (mut p, _, id) = expanded(&paths, "");
    pick(&mut p, &format!("{id}\u{b7}enabled"));
    assert!(key(&mut p, press(Key::Enter)).is_empty());
    assert!(
        matches!(p.mode, Mode::HookConfirm { .. }),
        "an agent hook asks first"
    );
    assert_eq!(
        key(&mut p, press(Key::Enter)),
        vec![Effect::ToggleHook {
            path: file,
            enable: true
        }]
    );
    pick(&mut p, &format!("{id}\u{b7}enabled"));
    assert_eq!(
        key(&mut p, space()).len(),
        0,
        "Space on the field asks as well"
    );
    assert!(matches!(p.mode, Mode::HookConfirm { .. }));
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn committing_a_field_yields_the_apply_effect_never_a_note() {
    let paths = home("commit");
    let file = write(&paths, "a", "A", "", DAILY, STEPS);
    let (mut p, now, id) = expanded(&paths, "");
    pick(&mut p, &format!("{id}\u{b7}at"));
    key(&mut p, press(Key::Enter));
    p.value.replace_text("09:15".to_owned());
    p.on_input_changed(now);

    let effects = p.on_input_submit(now);

    assert_eq!(
        effects,
        vec![Effect::ApplyHookEdit {
            path: file,
            field: Field::At,
            value: "09:15".into()
        }]
    );
    assert_eq!(draft_effects(&effects), 0);
    assert!(matches!(p.mode, Mode::Editing { saving: true, .. }));
    assert!(
        p.on_input_submit(now).is_empty(),
        "a write in flight is not repeated"
    );
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn a_refusal_keeps_editing_and_says_why_in_orange() {
    let paths = home("refuse");
    write(&paths, "a", "A", "", DAILY, STEPS);
    let (mut p, now, id) = expanded(&paths, "");
    pick(&mut p, &format!("{id}\u{b7}at"));
    key(&mut p, press(Key::Enter));
    p.value.replace_text("soon".to_owned());
    p.on_input_submit(now);

    p.on_setting_refused("\"soon\" is not a time of day such as 08:30");

    assert!(matches!(
        p.mode,
        Mode::Editing {
            target: Target::HookField { .. },
            saving: false
        }
    ));
    let shown = p.field_note().unwrap();
    assert!(
        shown.warn && shown.words.contains("not a time of day"),
        "{shown:?}"
    );
    assert_eq!(p.value.text, "soon", "the text is kept for another try");

    p.on_input_submit(now);
    let effects = p.on_hook_saved(now, "Saved");
    assert_eq!(p.mode, Mode::Capture, "a write that lands ends the edit");
    assert_eq!(p.toast.as_ref().map(|t| &*t.words), Some("Saved"));
    assert_eq!(effects.len(), 1);
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn cancelling_a_hook_edit_leaves_the_capture_draft_untouched() {
    let paths = home("cancel");
    write(&paths, "a", "A", "", DAILY, STEPS);
    let (mut p, now, id) = expanded(&paths, "");
    p.edit.insert("half a thought");
    p.on_text_changed(now);
    p.edit.replace_text(String::new());
    p.draft_save = DraftSave::Clean;
    // A draft that is mid-save while the edit opens and closes.
    p.draft_save = DraftSave::Waiting(now);
    let before = (p.edit.clone(), p.draft.clone(), p.draft_save);
    pick(&mut p, &format!("{id}\u{b7}title"));
    let started = key(&mut p, press(Key::Enter));
    assert_eq!(draft_effects(&started), 0);
    p.value.insert(" more");
    assert_eq!(draft_effects(&p.on_input_changed(now)), 0);

    p.on_escape();

    assert_eq!(p.mode, Mode::Capture);
    assert_eq!((p.edit.clone(), p.draft.clone(), p.draft_save), before);
    assert_eq!(p.value.text, "");
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn new_hook_asks_for_a_title_and_creates_it() {
    let paths = home("new");
    write(&paths, "brief", "Brief", "", DAILY, STEPS);
    let (mut p, now) = panel(&paths, "");
    pick(&mut p, super::super::tabs::hook_rows::NEW_ID);

    assert!(key(&mut p, press(Key::Enter)).is_empty());
    assert_eq!(
        p.mode,
        Mode::Editing {
            target: Target::NewHook,
            saving: false
        }
    );
    assert_eq!(p.placeholder(), "Title of the new hook");
    assert_eq!(note(&p).as_deref(), Some("↵ create hook · esc cancel"));

    assert!(
        p.on_input_submit(now).is_empty(),
        "an empty title is not sent"
    );
    assert_eq!(note(&p).as_deref(), Some("give the hook a title"));

    p.value.insert("Weekly review");
    p.on_input_changed(now);
    let effects = p.on_input_submit(now);
    assert_eq!(
        effects,
        vec![Effect::CreateHook {
            title: "Weekly review".into()
        }]
    );
    assert_eq!(draft_effects(&effects), 0);

    p.on_setting_refused("a hook with that name exists already");
    assert!(matches!(
        p.mode,
        Mode::Editing {
            target: Target::NewHook,
            saving: false
        }
    ));
    assert!(p.field_note().unwrap().warn);
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn a_created_hook_is_picked_and_expanded_when_the_list_lands() {
    let paths = home("created");
    write(&paths, "brief", "Brief", "", DAILY, STEPS);
    let (mut p, now) = panel(&paths, "");
    let made = write(
        &paths,
        "weekly-review",
        "Weekly review",
        "enabled: false\n",
        DAILY,
        STEPS,
    );
    p.tabs.hooks.select_after = Some(made.clone());
    p.mode = Mode::Editing {
        target: Target::NewHook,
        saving: true,
    };

    let effects = p.on_hook_saved(now, "Created, off until you turn it on");
    reload(&mut p, &paths);

    assert_eq!(p.mode, Mode::Capture);
    assert_eq!(
        p.toast.as_ref().map(|t| &*t.words),
        Some("Created, off until you turn it on")
    );
    assert_eq!(effects, vec![Effect::Wake(toast::SHOWN_FOR)]);
    let picked = p.tabs.hooks.picked_item().expect("a pick");
    assert_eq!(p.tabs.hooks.rows[picked.hook.unwrap()].path, made);
    assert!(p.tabs.hooks.expanded.is_some());
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn setting_up_the_brief_needs_an_agent_and_a_second_press() {
    let paths = home("brief");
    let (mut p, _) = panel(&paths, "");
    pick(&mut p, super::super::tabs::hook_rows::BRIEF_ID);

    assert!(key(&mut p, press(Key::Enter)).is_empty());
    assert_eq!(p.mode, Mode::Capture, "nothing to confirm without an agent");
    let shown = p.field_note().unwrap();
    assert_eq!(
        (shown.words.as_str(), shown.warn),
        ("Set Brief agent in Settings first", true)
    );

    let (mut p, _) = panel(&paths, "brief:\n  agent: codex\n");
    pick(&mut p, super::super::tabs::hook_rows::BRIEF_ID);
    assert!(key(&mut p, press(Key::Enter)).is_empty());
    assert_eq!(
        note(&p).as_deref(),
        Some("Sends your notes to codex's provider · space or ↵ confirm · esc cancel")
    );
    assert_eq!(key(&mut p, space()), vec![Effect::SetupBrief]);
    assert_eq!(p.mode, Mode::Capture);
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn a_typed_capture_line_on_the_hooks_tab_still_commits_on_enter() {
    let paths = home("capture");
    write(&paths, "a", "A", "", DAILY, STEPS);
    let (mut p, now) = panel(&paths, "");
    let id = p.tabs.hooks.rows[0].key.clone();
    pick(&mut p, &id);
    p.edit.insert("buy milk");
    p.on_text_changed(now);

    assert_eq!(
        p.on_field_key(&press(Key::Enter)),
        None,
        "Enter is the field's"
    );
    let effects = p.on_input_submit(now);

    assert!(
        matches!(effects.first(), Some(Effect::Commit(d)) if d.text == "buy milk"),
        "{effects:?}"
    );
    assert_eq!(p.edit.text, "");
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn switching_tabs_or_dismissing_cancels_a_hook_edit() {
    let paths = home("leave");
    write(&paths, "a", "A", "", DAILY, STEPS);
    let (mut p, _, id) = expanded(&paths, "");
    pick(&mut p, &format!("{id}\u{b7}title"));
    key(&mut p, press(Key::Enter));
    assert!(matches!(p.mode, Mode::Editing { .. }));
    p.select_tab(Tab::Today);
    assert_eq!(p.mode, Mode::Capture);
    assert_eq!(
        p.tabs.hooks.picked, None,
        "the pick and the expansion go with the tab"
    );
    assert_eq!(p.tabs.hooks.expanded, None);

    p.select_tab(Tab::Hooks);
    reload(&mut p, &paths);
    p.mode = Mode::HookConfirm {
        turn: HookTurn::Brief,
        agent: "claude".into(),
    };
    p.on_dismiss();
    assert_eq!(p.mode, Mode::Capture);
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn the_list_keys_belong_to_the_summary_view_only_when_it_is_a_list() {
    let paths = home("summary");
    write(&paths, "a", "A", "", DAILY, STEPS);
    let (mut p, _) = panel(&paths, "");
    p.tabs.set_view(View::Summary);
    assert_eq!(p.on_field_key(&space()), None);
    assert_eq!(p.on_field_key(&cmd('r')), None);
    let _ = fs::remove_dir_all(&paths.home);
}
