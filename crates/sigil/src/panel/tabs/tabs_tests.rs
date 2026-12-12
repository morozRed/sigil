use std::path::PathBuf;
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, Mods};

use super::super::hint::HintState;
use super::super::state::{Effect, Panel};
use super::notes::{Day, Row};
use super::*;
use crate::summary::CloseKind;

fn key(key: Key, mods: Mods) -> KeyEvent {
    KeyEvent { key, mods }
}

fn plain(k: Key) -> KeyEvent {
    key(k, Mods::default())
}

fn cmd(digit: char) -> KeyEvent {
    key(
        Key::Command(digit),
        Mods {
            cmd: true,
            logo: true,
            ..Mods::default()
        },
    )
}

fn held(mods: Mods) -> Mods {
    Mods {
        cmd: true,
        logo: true,
        ..mods
    }
}

fn row(name: &str) -> Row {
    Row {
        path: PathBuf::from(format!("/notes/{name}.md")),
        id: None,
        key: name.to_owned(),
        time: "09:00".to_owned(),
        text: name.to_owned(),
    }
}

fn panel_with(names: &[&str]) -> Panel {
    let mut panel = Panel::new(Instant::now(), None, HintState::default());
    panel
        .tabs
        .notes
        .show(Day::today(names.iter().map(|n| row(n)).collect()));
    panel
}

fn field_key(panel: &mut Panel, event: &KeyEvent) -> Option<Vec<Effect>> {
    panel.on_field_key(event)
}

#[test]
fn cmd_digit_selects_tab() {
    let mut tabs = TabsState::default();
    for (digit, tab) in ['1', '2', '3', '4'].into_iter().zip(Tab::ALL) {
        let expected = match tab {
            Tab::Hooks => Keyed::RefreshHooks,
            Tab::Settings => Keyed::RefreshTracking,
            _ => Keyed::Taken,
        };
        assert_eq!(tabs.on_key(&cmd(digit), false), expected);
        assert_eq!(tabs.tab, tab, "cmd+{digit}");
    }
    assert_eq!(tabs.on_key(&cmd('5'), false), Keyed::Ignored);
    assert_eq!(tabs.tab, Tab::Settings);
    assert_eq!(
        tabs.on_key(&plain(Key::Text("2".into())), false),
        Keyed::Ignored
    );
    let cmd_shift = held(Mods {
        shift: true,
        ..Mods::default()
    });
    assert_eq!(
        tabs.on_key(&key(Key::Command('1'), cmd_shift), false),
        Keyed::Ignored,
        "extra modifiers must not switch tabs"
    );
    assert_eq!(
        tabs.on_key(&key(Key::Command(','), cmd_shift), false),
        Keyed::Ignored,
        "extra modifiers must not open Settings"
    );
    assert_eq!(tabs.tab, Tab::Settings);
}

#[test]
fn tab_and_shift_tab_cycle() {
    let mut tabs = TabsState::default();
    let forward = plain(Key::Tab);
    let back = key(
        Key::Tab,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    let mut seen = Vec::new();
    for _ in 0..4 {
        assert_ne!(tabs.on_key(&forward, false), Keyed::Ignored);
        seen.push(tabs.tab);
    }
    assert_eq!(seen, [Tab::Agents, Tab::Hooks, Tab::Settings, Tab::Today]);
    assert_eq!(tabs.on_key(&back, false), Keyed::RefreshTracking);
    assert_eq!(tabs.tab, Tab::Settings);
    assert_eq!(tabs.on_key(&back, false), Keyed::RefreshHooks);
    assert_eq!(tabs.tab, Tab::Hooks);
}

#[test]
fn mods_reveal_after_250ms_only() {
    let mut tabs = TabsState::default();
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    assert_eq!(tabs.on_mods(t0, held(Mods::default())), Some(REVEAL_AFTER));
    assert_eq!(tabs.on_due(t0 + ms(249)), (false, Some(ms(1))));
    assert!(!tabs.mods_held);
    assert_eq!(tabs.on_due(t0 + ms(250)), (true, None));
    assert!(tabs.mods_held);

    tabs.on_mods(t0 + ms(400), Mods::default());
    assert!(!tabs.mods_held, "letting go hides the numbers");

    tabs.on_mods(t0 + ms(500), held(Mods::default()));
    tabs.on_mods(t0 + ms(600), Mods::default());
    assert_eq!(tabs.on_due(t0 + ms(900)), (false, None));
    assert!(
        !tabs.mods_held,
        "a tap shorter than 250 ms never shows them"
    );
}

#[test]
fn another_modifier_or_a_tab_jump_cancels_the_pending_reveal() {
    let t0 = Instant::now();
    let mut tabs = TabsState::default();
    tabs.on_mods(t0, held(Mods::default()));
    tabs.on_mods(
        t0,
        held(Mods {
            shift: true,
            ..Mods::default()
        }),
    );
    assert_eq!(tabs.on_due(t0 + REVEAL_AFTER), (false, None));

    tabs.on_mods(t0, held(Mods::default()));
    tabs.on_key(&cmd('2'), false);
    assert_eq!(tabs.on_due(t0 + REVEAL_AFTER), (false, None));
    assert!(!tabs.mods_held);
}

#[test]
fn a_hold_wakes_the_panel_for_the_reveal() {
    let mut panel = panel_with(&[]);
    let t0 = Instant::now();
    assert_eq!(
        panel.on_mods(t0, held(Mods::default())),
        [Effect::Wake(REVEAL_AFTER)]
    );
    assert!(!panel.on_tabs_due(t0 + Duration::from_millis(100)).0);
    assert!(panel.on_tabs_due(t0 + REVEAL_AFTER).0);
    assert!(panel.tabs.mods_held);
}

#[test]
fn enter_with_text_saves_not_opens() {
    let mut panel = panel_with(&["first", "second"]);
    panel.tabs.on_key(&plain(Key::Down), true);
    panel.edit.insert("a thought");
    panel.on_text_changed(Instant::now());

    assert_eq!(field_key(&mut panel, &plain(Key::Enter)), None);
    let effects = panel.on_submit(Instant::now());
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Commit(d) if d.text == "a thought"))
    );
    assert!(!effects.iter().any(|e| matches!(e, Effect::Open(_))));
}

#[test]
fn enter_with_empty_field_edits_the_picked_note() {
    let mut panel = panel_with(&["first", "second", "third"]);
    assert_eq!(
        field_key(&mut panel, &plain(Key::Enter)),
        None,
        "nothing is picked yet"
    );
    assert_eq!(
        field_key(&mut panel, &plain(Key::Down)),
        Some(vec![Effect::RevealRow("first".into())])
    );
    assert_eq!(
        field_key(&mut panel, &plain(Key::Down)),
        Some(vec![Effect::RevealRow("second".into())])
    );
    let opened = field_key(&mut panel, &plain(Key::Enter));
    assert_eq!(
        opened,
        Some(vec![Effect::EditNote(PathBuf::from("/notes/second.md"))])
    );
    assert!(
        panel.on_submit(Instant::now()).is_empty(),
        "an empty field saves nothing"
    );
}

#[test]
fn a_field_with_only_spaces_still_belongs_to_the_list() {
    let mut panel = panel_with(&["first"]);
    panel.edit.insert("  ");
    assert_eq!(
        field_key(&mut panel, &plain(Key::Down)),
        Some(vec![Effect::RevealRow("first".into())])
    );
    assert_eq!(panel.tabs.picked_row(), Some(0));
}

#[test]
fn up_and_down_leave_the_field_alone_while_it_has_text() {
    let mut panel = panel_with(&["first"]);
    panel.edit.insert("x");
    assert_eq!(field_key(&mut panel, &plain(Key::Down)), None);
    assert_eq!(panel.tabs.picked, None);
}

#[test]
fn left_and_right_switch_the_day_only_from_an_empty_field() {
    let mut panel = panel_with(&["first", "second"]);
    let down = plain(Key::Down);
    field_key(&mut panel, &down);
    assert_eq!(
        field_key(&mut panel, &plain(Key::Right)),
        Some(Vec::new()),
        "→ on today goes nowhere"
    );
    assert_eq!(panel.tabs.picked_row(), Some(0), "and keeps the pick");
    assert_eq!(field_key(&mut panel, &plain(Key::Left)), Some(Vec::new()));
    assert_eq!(panel.tabs.picked, None, "a pick belongs to its day");

    panel.edit.insert("x");
    assert_eq!(field_key(&mut panel, &plain(Key::Left)), None);
    panel.edit.clear();
    panel.tabs.select(Tab::Agents);
    assert_eq!(field_key(&mut panel, &plain(Key::Left)), None);
}

#[test]
fn pick_wraps() {
    let mut tabs = TabsState::default();
    tabs.notes
        .show(Day::today(vec![row("a"), row("b"), row("c")]));
    let (up, down) = (plain(Key::Up), plain(Key::Down));
    let mut picks = Vec::new();
    for _ in 0..4 {
        tabs.on_key(&down, true);
        picks.push(tabs.picked_row());
    }
    assert_eq!(picks, [Some(0), Some(1), Some(2), Some(0)]);
    tabs.on_key(&up, true);
    assert_eq!(
        tabs.picked_row(),
        Some(2),
        "Up from the first row wraps to the last"
    );

    let mut fresh = TabsState::default();
    fresh
        .notes
        .show(Day::today(vec![row("a"), row("b"), row("c")]));
    fresh.on_key(&up, true);
    assert_eq!(
        fresh.picked_row(),
        Some(2),
        "Up from nothing picks the last row"
    );
}

#[test]
fn an_empty_list_or_another_tab_has_nothing_to_pick() {
    let mut tabs = TabsState::default();
    assert_eq!(tabs.on_key(&plain(Key::Down), true), Keyed::Ignored);
    tabs.notes.show(Day::today(vec![row("a")]));
    tabs.select(Tab::Agents);
    assert_eq!(tabs.on_key(&plain(Key::Down), true), Keyed::Ignored);
    assert_eq!(tabs.on_key(&plain(Key::Enter), true), Keyed::Ignored);
}

#[test]
fn a_refresh_that_shifts_the_rows_keeps_the_pick_on_its_note() {
    let mut panel = panel_with(&["a", "b", "c"]);
    field_key(&mut panel, &plain(Key::Down));
    field_key(&mut panel, &plain(Key::Down));
    assert_eq!(panel.tabs.picked_row(), Some(1));

    panel
        .tabs
        .notes
        .show(Day::today(vec![row("new"), row("a"), row("b"), row("c")]));
    panel.tabs.drop_gone_pick();

    assert_eq!(panel.tabs.picked_row(), Some(2), "the highlight follows b");
    assert_eq!(
        field_key(&mut panel, &plain(Key::Enter)),
        Some(vec![Effect::EditNote(PathBuf::from("/notes/b.md"))])
    );
}

#[test]
fn a_refresh_that_lost_the_picked_note_drops_the_pick() {
    let mut tabs = TabsState::default();
    tabs.notes.show(Day::today(vec![row("a"), row("b")]));
    tabs.on_key(&plain(Key::Up), true);
    assert_eq!(tabs.picked_row(), Some(1));

    tabs.notes.show(Day::today(vec![row("a"), row("c")]));
    tabs.drop_gone_pick();

    assert_eq!(tabs.picked, None);
    assert_eq!(tabs.on_key(&plain(Key::Enter), true), Keyed::Ignored);
}

fn landed(tabs: &mut TabsState) {
    let before = tabs.notes.generation;
    tabs.notes.request();
    let deadline = Instant::now() + Duration::from_secs(20);
    while tabs.notes.generation == before {
        assert!(Instant::now() < deadline, "the Today list never landed");
        tabs.take_notes();
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_list_that_lands_without_the_picked_note_drops_the_pick() {
    let home = std::env::temp_dir().join(format!("sigil-take-today-{}", std::process::id()));
    let paths = sigil_core::Paths::new(home.clone(), &sigil_core::Config::default());
    paths.ensure().expect("home");
    let store = sigil_core::Store::new(paths.clone());
    let kept = store
        .commit_draft(&sigil_core::Draft::new("kept"))
        .expect("commit")
        .1;
    let gone = store
        .commit_draft(&sigil_core::Draft::new("gone"))
        .expect("commit")
        .1;

    let mut tabs = TabsState::default();
    tabs.notes.attach(paths);
    landed(&mut tabs);
    assert_eq!(tabs.notes.rows.len(), 2);
    let at = tabs.notes.rows.iter().position(|r| r.path == gone).unwrap();
    tabs.picked = Some(gone.clone());
    assert_eq!(tabs.picked_row(), Some(at));

    std::fs::remove_file(&gone).expect("delete the note");
    landed(&mut tabs);

    assert_eq!(tabs.notes.rows.len(), 1);
    assert_eq!(tabs.notes.rows[0].path, kept);
    assert_eq!(
        tabs.picked, None,
        "a landed list drops a pick it no longer holds"
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn forgetting_a_gone_note_drops_only_its_own_pick() {
    let mut tabs = TabsState::default();
    tabs.notes.show(Day::today(vec![row("a"), row("b")]));
    tabs.on_key(&plain(Key::Down), true);
    tabs.forget(&PathBuf::from("/notes/b.md"));
    assert_eq!(tabs.picked_row(), Some(0));
    tabs.forget(&PathBuf::from("/notes/a.md"));
    assert_eq!(tabs.picked, None);
}

#[test]
fn a_summon_clears_the_pick() {
    let mut tabs = TabsState::default();
    tabs.notes
        .show(Day::today(vec![row("a"), row("b"), row("c")]));
    tabs.on_key(&plain(Key::Up), true);
    tabs.on_summon();
    assert_eq!(tabs.picked, None);
}

fn first_open(panel: &mut Panel) -> Option<Vec<Effect>> {
    panel.tabs.picked = None;
    panel.on_field_key(&plain(Key::Down));
    panel.on_field_key(&plain(Key::Enter))
}

#[test]
fn one_refresh_fills_every_list_and_enter_edits_a_note_or_opens_the_file() {
    use sigil_agents::{AgentState, LiveSession, LiveStore, Timestamp};
    use sigil_core::{AgentTool, NoteId, Source};

    let home = std::env::temp_dir().join(format!("sigil-three-tabs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let paths = sigil_core::Paths::new(home.clone(), &sigil_core::Config::default());
    paths.ensure().expect("home");
    let today_note = sigil_core::Store::new(paths.clone())
        .commit_draft(&sigil_core::Draft::new("a thought"))
        .expect("commit")
        .1;
    let id = NoteId::generate();
    let note = sigil_core::Note::with_id(
        id,
        "the session",
        Source::Ingest {
            tool: AgentTool::ClaudeCode,
            session: "three1".parse().expect("session"),
        },
    );
    let session_note = sigil_core::Store::new(paths.clone())
        .commit(&note)
        .expect("commit");
    let moved = paths.notes.join("projects").join("renamed.md");
    std::fs::create_dir_all(moved.parent().unwrap()).expect("dir");
    std::fs::rename(&session_note, &moved).expect("move");
    let now = Timestamp::now();
    LiveStore::new(&paths)
        .put(&LiveSession {
            tool: AgentTool::ClaudeCode,
            session: "three1".parse().expect("session"),
            cwd: PathBuf::from("/Users/you/sources/rune"),
            branch: None,
            state: AgentState::Running,
            since: now,
            started: now,
            last_event: now,
            note: id,
            detail: Default::default(),
        })
        .expect("session");
    std::fs::create_dir_all(paths.hooks()).expect("hooks folder");
    let hook_file = paths.hooks().join("standup.yaml");
    std::fs::write(
        &hook_file,
        "title: Standup\ntrigger: manual\nsteps:\n  - save_note:\n      path: out.md\n",
    )
    .expect("hook");

    let mut panel = Panel::new(Instant::now(), None, HintState::default());
    panel.tabs.attach(paths);
    panel.tabs.refresh();
    panel.tabs.set_view(super::View::List);
    panel.tabs.select(Tab::Hooks);
    panel.tabs.hooks.request();
    let deadline = Instant::now() + Duration::from_secs(20);
    let filled = |tabs: &TabsState| {
        !tabs.notes.rows.is_empty() && !tabs.agents.rows.is_empty() && !tabs.hooks.rows.is_empty()
    };
    while !filled(&panel.tabs) {
        assert!(Instant::now() < deadline, "a list never landed");
        panel.on_tabs_due(Instant::now());
        std::thread::sleep(Duration::from_millis(10));
    }

    let mut seen = Vec::new();
    for (digit, tab) in [('1', Tab::Today), ('2', Tab::Agents), ('3', Tab::Hooks)] {
        panel.on_field_key(&cmd(digit));
        assert_eq!(panel.tabs.tab, tab);
        let rows = if tab == Tab::Today { 2 } else { 1 };
        assert_eq!(panel.tabs.rows(), rows, "{tab:?} shows its rows");
        seen.push((tab, first_open(&mut panel)));
    }
    let top = panel.tabs.notes.rows[0].path.clone();
    assert!(
        [&today_note, &moved].contains(&&top),
        "Today lists the capture and the moved session note"
    );
    assert_eq!(
        seen,
        [
            (Tab::Today, Some(vec![Effect::EditNote(top)])),
            (Tab::Agents, Some(vec![Effect::Open(moved)])),
            (Tab::Hooks, Some(vec![Effect::Open(hook_file)])),
        ]
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn cmd_comma_selects_settings_from_any_tab_and_it_has_only_a_list() {
    let mut tabs = TabsState::default();
    let comma = cmd(',');
    assert_eq!(tabs.on_key(&comma, false), Keyed::RefreshTracking);
    assert_eq!(tabs.tab, Tab::Settings);
    assert_eq!(tabs.on_key(&comma, false), Keyed::Taken, "already there");
    tabs.select(Tab::Hooks);
    assert_eq!(tabs.on_key(&comma, false), Keyed::RefreshTracking);
    tabs.set_view(View::Summary);
    assert_eq!(tabs.effective_view(), View::List);
}

#[test]
fn a_picked_summary_shows_even_before_it_has_lines() {
    let mut tabs = TabsState::default();
    assert_eq!(
        tabs.effective_view(),
        View::List,
        "with nothing picked, a tab without a summary shows its list"
    );
    tabs.set_view(View::Summary);
    assert_eq!(tabs.effective_view(), View::Summary, "the click sticks");
    tabs.set_view(View::List);
    assert_eq!(tabs.effective_view(), View::List);
}

/// The Notes tab on its Summary with two open threads, t2 "Parser docs" listed first.
fn summary_with_two_threads() -> TabsState {
    use crate::summary::fixtures;
    let published = fixtures::published(
        r#"{"threads": [
            {"id": "+1", "title": "Answer Dana", "status": "open", "cite": ["n1"]},
            {"id": "+2", "title": "Parser docs", "status": "open", "cite": ["n1"]}
        ]}"#,
        &[fixtures::note("plan", "2026-11-20T09:00:00Z")],
        "2026-11-20T12:00:00Z",
    );
    TabsState {
        today_summary: TodaySummary::showing(published),
        view: Some(View::Summary),
        ..TabsState::default()
    }
}

fn thread(n: u32) -> ThreadId {
    ThreadId::parse(&format!("t{n}")).unwrap()
}

#[test]
fn up_and_down_pick_the_summarys_threads_and_wrap() {
    let mut tabs = summary_with_two_threads();
    assert_eq!(
        tabs.on_key(&plain(Key::Up), true),
        Keyed::PickedLine("thread-t2".into()),
        "up from nothing picks the last"
    );
    assert_eq!(
        tabs.on_key(&plain(Key::Down), true),
        Keyed::PickedLine("thread-t1".into()),
        "down wraps to the first"
    );
    assert_eq!(tabs.picked_line(), Some(thread(1)));
    assert_eq!(
        tabs.on_key(&plain(Key::Down), false),
        Keyed::Ignored,
        "a typed line keeps its arrows"
    );
}

#[test]
fn cmd_d_closes_the_picked_thread_once() {
    let mut tabs = summary_with_two_threads();
    let cmd_d = cmd('d');
    assert_eq!(tabs.on_key(&cmd_d, true), Keyed::Ignored, "nothing picked");
    tabs.on_key(&plain(Key::Down), true);
    assert_eq!(
        tabs.on_key(&cmd_d, true),
        Keyed::Close {
            thread: thread(1),
            title: "Answer Dana".into()
        }
    );
    tabs.today_summary.close_as(
        thread(1),
        CloseKind::Done,
        "2026-11-20T12:00:00Z".parse().unwrap(),
    );
    assert_eq!(tabs.on_key(&cmd_d, true), Keyed::Taken, "already closed");
}

#[test]
fn cmd_d_captures_done_and_marks_the_thread_without_touching_the_draft() {
    let mut panel = Panel::new(Instant::now(), None, HintState::default());
    panel.tabs = summary_with_two_threads();
    panel.edit.replace_text("half a thought".to_owned());
    panel.on_tab_key(&plain(Key::Down), true);
    let effects = panel.on_field_key(&cmd('d')).unwrap();
    let [
        Effect::Commit(done),
        Effect::MarkClosed {
            thread: closed,
            kind: CloseKind::Done,
        },
    ] = effects.as_slice()
    else {
        panic!("{effects:?}");
    };
    assert_eq!(done.text, "Done: Answer Dana");
    assert_ne!(done.id, panel.draft.id, "a note of its own");
    assert_eq!(*closed, thread(1));
    assert_eq!(panel.edit.text, "half a thought");
}

#[test]
fn cmd_backspace_drops_the_picked_summary_thread_into_a_dropped_capture() {
    let mut panel = Panel::new(Instant::now(), None, HintState::default());
    panel.tabs = summary_with_two_threads();
    panel.on_tab_key(&plain(Key::Down), true);
    let cmd_bs = key(
        Key::Backspace,
        Mods {
            cmd: true,
            logo: true,
            ..Mods::default()
        },
    );
    let effects = panel.on_field_key(&cmd_bs).unwrap();
    let [
        Effect::Commit(dropped),
        Effect::MarkClosed {
            thread: closed,
            kind: CloseKind::Dropped,
        },
    ] = effects.as_slice()
    else {
        panic!("{effects:?}");
    };
    assert_eq!(dropped.text, "Dropped: Answer Dana");
    assert_eq!(*closed, thread(1));
}

#[test]
fn an_agent_row_click_toggles_its_pick_and_a_double_click_opens_its_note() {
    let mut panel = Panel::new(Instant::now(), None, HintState::default());
    let path = std::path::PathBuf::from("/notes/session.md");
    assert!(panel.press_agent_row(path.clone()).is_empty());
    assert_eq!(panel.tabs.picked, Some(path.clone()));
    assert!(panel.press_agent_row(path.clone()).is_empty());
    assert_eq!(panel.tabs.picked, None);
    assert_eq!(
        panel.open_agent_row(Some(path.clone())),
        vec![Effect::Open(path)]
    );
    assert!(panel.open_agent_row(None).is_empty(), "no note to open");
}

#[test]
fn cmd_r_advances_and_cmd_shift_r_rebuilds_the_summary_on_the_notes_tab_alone() {
    let rebuild = key(
        Key::Command('r'),
        held(Mods {
            shift: true,
            ..Mods::default()
        }),
    );
    let mut panel = panel_with(&["a"]);
    assert_eq!(
        field_key(&mut panel, &cmd('r')),
        Some(vec![Effect::AdvanceSummary])
    );
    assert_eq!(
        field_key(&mut panel, &rebuild),
        Some(vec![Effect::RebuildSummary])
    );
    let mut tabs = TabsState::default();
    tabs.select(Tab::Agents);
    assert_eq!(tabs.on_key(&cmd('r'), true), Keyed::Ignored);
    assert_eq!(tabs.on_key(&rebuild, true), Keyed::Ignored);
}

#[test]
fn view_changes_keep_separate_picks_and_never_open_a_hidden_note() {
    let mut tabs = summary_with_two_threads();
    tabs.notes.show(Day::today(vec![row("first")]));
    tabs.on_key(&plain(Key::Down), true);
    let summary = tabs.picked_summary;
    tabs.set_view(View::List);
    tabs.on_key(&plain(Key::Down), true);
    tabs.set_view(View::Summary);
    assert_eq!(tabs.picked_summary, summary);
    assert_eq!(tabs.on_key(&cmd('o'), true), Keyed::Ignored);
    tabs.set_view(View::List);
    assert_eq!(tabs.picked_row(), Some(0));
}
