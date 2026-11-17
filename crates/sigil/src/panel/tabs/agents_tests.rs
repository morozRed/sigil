use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, Mods};
use sigil_agents::{AgentState, DoneReason, LiveSession, LiveStore, Timestamp};
use sigil_core::{AgentTool, Config, Note, NoteId, Paths, Source, Store};

use super::super::super::hint::HintState;
use super::super::super::state::{Effect, Panel};
use super::super::{Keyed, Tab};
use super::*;

/// The one "now" of a test run, which the worker's own clock stays within seconds of.
fn base() -> i64 {
    static BASE: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *BASE.get_or_init(|| Timestamp::now().as_second())
}

fn at(secs_ago: i64) -> Timestamp {
    Timestamp::from_second(base() - secs_ago).expect("a time")
}

fn plain(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

fn live(tool: AgentTool, session: &str, state: AgentState, secs_ago: i64) -> LiveSession {
    LiveSession {
        tool,
        session: session.parse().expect("a session id"),
        cwd: PathBuf::from("/Users/you/sources/rune"),
        branch: Some("router".into()),
        state,
        since: at(secs_ago),
        started: at(secs_ago + 600),
        last_event: at(secs_ago),
        note: NoteId::generate(),
        detail: Default::default(),
    }
}

fn running(session: &str, secs_ago: i64) -> LiveSession {
    live(
        AgentTool::ClaudeCode,
        session,
        AgentState::Running,
        secs_ago,
    )
}

fn waiting(session: &str, secs_ago: i64) -> LiveSession {
    live(
        AgentTool::Codex,
        session,
        AgentState::WaitingOnYou,
        secs_ago,
    )
}

fn done(session: &str, secs_ago: i64) -> LiveSession {
    let state = AgentState::Done {
        reason: DoneReason::Stopped,
    };
    live(AgentTool::ClaudeCode, session, state, secs_ago)
}

struct Home {
    dir: PathBuf,
    paths: Paths,
}

impl Home {
    fn new(name: &str) -> Home {
        let dir =
            std::env::temp_dir().join(format!("sigil-agents-tab-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths::new(dir.clone(), &Config::default());
        paths.ensure().expect("home");
        Home { dir, paths }
    }

    fn store(&self) -> LiveStore {
        LiveStore::new(&self.paths)
    }

    fn agents(&self) -> Agents {
        let mut agents = Agents::default();
        agents.attach(self.paths.clone());
        agents
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn snap(sessions: Vec<LiveSession>) -> Snapshot {
    let paths = Paths::new(PathBuf::from("/sigil"), &Config::default());
    let loaded = Loaded {
        sessions,
        damaged: Vec::new(),
    };
    snapshot(loaded, &paths, at(0), &Reader::default())
}

fn texts(snap: &Snapshot) -> Vec<(&'static str, &str)> {
    snap.rows
        .iter()
        .map(|r| (r.tool, r.text.as_str()))
        .collect()
}

/// Asks for a read and waits until it lands, changed or not.
fn read(agents: &mut Agents) {
    let before = agents.reads;
    agents.request();
    let deadline = Instant::now() + Duration::from_secs(20);
    while agents.reads == before {
        assert!(Instant::now() < deadline, "the agent list never landed");
        agents.take();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// For a read that fails, which lands nothing to wait for.
fn read_that_fails(agents: &mut Agents) {
    agents.request();
    std::thread::sleep(Duration::from_millis(300));
    agents.take();
}

#[test]
fn waiting_sorts_first() {
    let shown = snap(vec![
        running("newest", 10),
        done("finished", 20),
        waiting("asking", 300),
        running("older", 400),
    ]);
    let order: Vec<Status> = shown.rows.iter().map(|r| r.status).collect();
    assert_eq!(
        order,
        [
            Status::Waiting,
            Status::Running,
            Status::Running,
            Status::Done
        ]
    );
    assert!(shown.rows[0].key.starts_with("codex-asking"));
    assert!(
        shown.rows[1].key.ends_with("newest"),
        "a group keeps its newest-first order"
    );
    assert!(shown.rows[2].key.ends_with("older"));
}

#[test]
fn label_counts_states() {
    let label = |sessions| snap(sessions).label;
    assert_eq!(label(vec![]), "Agents");
    assert_eq!(
        label(vec![
            waiting("a", 5),
            running("b", 5),
            running("c", 5),
            done("d", 5)
        ]),
        "1 waiting on you · 2 agents running"
    );
    assert_eq!(label(vec![running("b", 5)]), "1 agent running");
    assert_eq!(
        label(vec![waiting("a", 5), waiting("b", 5)]),
        "2 waiting on you"
    );
    assert_eq!(label(vec![done("d", 5)]), "No agents running");
}

#[test]
fn rows_read_as_the_design_words_them() {
    let shown = snap(vec![
        waiting("asking", 90),
        running("working", 12 * 60 + 30),
        done("finished", 3 * 60 + 10),
    ]);
    assert_eq!(
        texts(&shown),
        [
            ("codex", "waiting on you · rune/router"),
            ("claude", "running · rune/router · 12m"),
            ("claude", "done · 3m ago"),
        ]
    );
    let mut no_branch = running("plain", 60);
    no_branch.branch = None;
    assert_eq!(snap(vec![no_branch]).rows[0].text, "running · rune · 1m");
}

#[test]
fn elapsed_formats_minutes_and_hours() {
    for (secs, want) in [
        (-5, "<1m"),
        (0, "<1m"),
        (59, "<1m"),
        (60, "1m"),
        (719, "11m"),
        (3599, "59m"),
        (3600, "1h"),
        (3900, "1h 5m"),
        (86399, "23h 59m"),
        (86400 * 2, "2d"),
    ] {
        assert_eq!(elapsed(secs), want, "{secs} s");
    }
    assert_eq!(ago(30), "just now");
    assert_eq!(ago(7200), "2h ago");
}

#[test]
fn stale_session_never_shows_running() {
    let home = Home::new("stale");
    let store = home.store();
    let ago = at;
    let mut quiet = running("quiet", 0);
    quiet.last_event = ago(23 * 3600 + 3540);
    quiet.since = quiet.last_event;
    let mut lost = running("lost", 0);
    lost.last_event = ago(24 * 3600 + 60);
    lost.since = lost.last_event;
    store.put(&quiet).expect("put");
    store.put(&lost).expect("put");

    let mut agents = home.agents();
    read(&mut agents);
    let keys: Vec<&str> = agents.rows.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(
        keys,
        ["claude-code-quiet"],
        "past a day, SG-07 calls it done and the list drops it"
    );
    assert_eq!(agents.rows[0].status, Status::Running);
}

#[test]
fn a_bad_file_is_logged_and_the_good_rows_stay() {
    let home = Home::new("bad");
    let store = home.store();
    store.put(&running("good", 120)).expect("put");
    let dir = home.paths.state.join("agents");
    std::fs::write(dir.join("codex-broken.json"), "{ not json").expect("write");

    let mut agents = home.agents();
    read(&mut agents);
    assert_eq!(agents.rows.len(), 1);
    assert_eq!(agents.reported.len(), 1, "the bad file is named once");
    assert!(agents.reported[0].contains("codex-broken.json"));
    read(&mut agents);
    assert_eq!(agents.reported.len(), 1);
}

#[test]
fn a_folder_that_cannot_be_read_keeps_the_list() {
    let home = Home::new("unreadable");
    home.store().put(&waiting("asking", 30)).expect("put");
    let mut agents = home.agents();
    read(&mut agents);
    assert_eq!(agents.rows.len(), 1);

    let dir = home.paths.state.join("agents");
    std::fs::remove_dir_all(&dir).expect("remove");
    std::fs::write(&dir, "a file where the folder was").expect("write");
    let reads = agents.reads;
    read_that_fails(&mut agents);
    assert_eq!(agents.reads, reads, "the read failed");
    assert_eq!(
        agents.rows.len(),
        1,
        "a failed read leaves the last list on screen"
    );
    assert!(agents.loaded);
}

#[test]
fn a_file_the_hook_is_still_writing_never_shows_as_damaged() {
    let home = Home::new("partial");
    let dir = home.paths.state.join("agents");
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join(".claude-code-s1.json.tmp"), "{\"tool\":").expect("write");
    let mut agents = home.agents();
    read(&mut agents);
    assert!(agents.rows.is_empty());
    assert!(agents.reported.is_empty());
}

#[test]
fn reads_during_a_writer_never_see_a_torn_file() {
    let home = Home::new("race");
    let store = home.store();
    store.put(&running("racer", 10)).expect("put");
    let writer = {
        let store = store.clone();
        std::thread::spawn(move || {
            for n in 0..150 {
                let mut session = running("racer", 10);
                if n % 2 == 0 {
                    session.state = AgentState::WaitingOnYou;
                }
                store.put(&session).expect("put");
            }
        })
    };
    let mut agents = home.agents();
    for _ in 0..150 {
        read(&mut agents);
        assert_eq!(agents.rows.len(), 1);
        assert!(agents.reported.is_empty(), "{:?}", agents.reported);
    }
    writer.join().expect("writer");
}

#[test]
fn an_unchanged_read_leaves_the_list_alone() {
    let home = Home::new("same");
    home.store().put(&running("steady", 700)).expect("put");
    let mut agents = home.agents();
    read(&mut agents);
    let generation = agents.generation;
    read(&mut agents);
    read(&mut agents);
    assert_eq!(
        agents.generation, generation,
        "no rebuild when no word changed"
    );
}

#[test]
fn a_changed_state_bumps_the_generation() {
    let home = Home::new("changes");
    let store = home.store();
    store.put(&running("flip", 700)).expect("put");
    let mut agents = home.agents();
    read(&mut agents);
    let generation = agents.generation;
    let mut flipped = waiting("flip", 5);
    flipped.tool = AgentTool::ClaudeCode;
    store.put(&flipped).expect("put");
    read(&mut agents);
    assert!(agents.generation > generation);
    assert_eq!(agents.rows[0].status, Status::Waiting);
}

#[test]
fn the_open_tab_rereads_once_a_second_and_a_hidden_one_never() {
    let mut agents = Agents::default();
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    assert_eq!(
        agents.refresh_due(t0, false),
        None,
        "a hidden panel schedules nothing"
    );
    assert_eq!(
        agents.refresh_due(t0, true),
        Some(REFRESH),
        "showing the tab reads at once"
    );
    assert_eq!(
        agents.refresh_due(t0 + ms(400), true),
        None,
        "a frame between ticks asks for nothing"
    );
    assert_eq!(agents.refresh_due(t0 + ms(999), true), None);
    assert_eq!(agents.refresh_due(t0 + ms(1000), true), Some(REFRESH));
    assert_eq!(agents.refresh_due(t0 + ms(1500), false), None);
    assert_eq!(
        agents.refresh_due(t0 + ms(1600), true),
        Some(REFRESH),
        "coming back reads at once, not at the old tick"
    );
}

fn panel_on_agents(shown: bool) -> Panel {
    let mut panel = Panel::new(Instant::now(), None, HintState::default());
    panel.shown = shown;
    panel.tabs.select(Tab::Agents);
    panel
}

#[test]
fn only_a_shown_panel_on_the_agents_tab_wakes_for_a_refresh() {
    let now = Instant::now();
    let (_, hidden) = panel_on_agents(false).on_tabs_due(now);
    assert!(hidden.is_empty());

    let (_, shown) = panel_on_agents(true).on_tabs_due(now);
    assert_eq!(shown, vec![Effect::RefreshAgents, Effect::Wake(REFRESH)]);

    let mut elsewhere = panel_on_agents(true);
    elsewhere.tabs.select(Tab::Hooks);
    assert!(elsewhere.on_tabs_due(now).1.is_empty());

    let mut left = panel_on_agents(true);
    left.on_tabs_due(now);
    left.shown = false;
    left.on_tabs_due(now + Duration::from_secs(2));
    assert_eq!(left.on_tabs_due(now + Duration::from_secs(3)).1, vec![]);
}

fn with_sessions(sessions: Vec<LiveSession>) -> Panel {
    let mut panel = panel_on_agents(true);
    panel.tabs.set_view(super::super::View::List);
    panel.tabs.agents.show(snap(sessions));
    panel
}

#[test]
fn enter_on_a_picked_row_opens_the_session_note() {
    let home = Home::new("selected-note");
    let session = running("working", 60);
    let note = session_note(&home, &session);
    home.store().put(&session).expect("put");
    let mut panel = panel_reading(&home);
    assert_eq!(
        panel.on_field_key(&plain(Key::Enter)),
        None,
        "nothing is picked yet"
    );
    assert_eq!(
        enter_on_first_row(&mut panel),
        Some(vec![Effect::Open(note)])
    );
}

#[test]
fn enter_with_text_in_the_field_still_saves() {
    let mut panel = with_sessions(vec![waiting("asking", 5)]);
    panel.tabs.on_key(&plain(Key::Down), true);
    panel.edit.insert("a thought");
    assert_eq!(panel.on_field_key(&plain(Key::Enter)), None);
}

#[test]
fn the_pick_follows_its_session_through_a_reorder_and_dies_with_it() {
    let mut panel = with_sessions(vec![
        running("a", 100),
        running("b", 200),
        running("c", 300),
    ]);
    panel.tabs.on_key(&plain(Key::Up), true);
    let picked = panel.tabs.picked.clone().expect("the last row is picked");
    assert!(picked.ends_with("c.md"));
    assert_eq!(panel.tabs.picked_row(), Some(2));

    let mut c = running("c", 300);
    c.state = AgentState::WaitingOnYou;
    c.since = at(5);
    let sessions = vec![c, running("a", 100), running("b", 200)];
    panel.tabs.agents.show(snap(sessions));
    assert_eq!(
        panel.tabs.picked_row(),
        Some(0),
        "c moved to the top and kept the highlight"
    );

    let before = panel.tabs.agents.generation;
    let home = Home::new("gone");
    home.store().put(&running("a", 100)).expect("put");
    panel.tabs.agents.attach(home.paths.clone());
    panel.tabs.agents.request();
    let deadline = Instant::now() + Duration::from_secs(20);
    while panel.tabs.agents.reads == 0 {
        assert!(Instant::now() < deadline, "the list never landed");
        panel.tabs.take_agents();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(panel.tabs.agents.generation > before);
    assert_eq!(panel.tabs.picked, None, "session c is gone, so is its pick");
    assert_eq!(panel.tabs.on_key(&plain(Key::Enter), true), Keyed::Ignored);
}

#[test]
fn a_summon_and_a_tab_switch_clear_the_pick() {
    let mut panel = with_sessions(vec![running("a", 100)]);
    panel.tabs.on_key(&plain(Key::Down), true);
    assert!(panel.tabs.picked.is_some());
    panel.tabs.on_summon();
    assert_eq!(panel.tabs.picked, None);
    panel.tabs.on_key(&plain(Key::Down), true);
    panel.tabs.select(Tab::Today);
    assert_eq!(panel.tabs.picked, None);
}

#[test]
fn an_empty_tab_has_nothing_to_pick() {
    let mut tabs = super::super::TabsState::default();
    tabs.select(Tab::Agents);
    tabs.agents.show(Snapshot::default());
    assert_eq!(tabs.on_key(&plain(Key::Down), true), Keyed::Ignored);
}

fn session_note(home: &Home, live: &LiveSession) -> PathBuf {
    let source = Source::Ingest {
        tool: live.tool,
        session: live.session.clone(),
    };
    let note = Note::with_id(live.note, "the session", source);
    Store::new(home.paths.clone())
        .commit(&note)
        .expect("commit")
}

fn move_to(home: &Home, from: &Path, name: &str) -> PathBuf {
    let to = home.paths.notes.join("projects").join(name);
    std::fs::create_dir_all(to.parent().expect("parent")).expect("dir");
    std::fs::rename(from, &to).expect("move");
    to
}

/// A shown panel on the Agents tab whose first read has landed.
fn panel_reading(home: &Home) -> Panel {
    let mut panel = panel_on_agents(true);
    panel.tabs.set_view(super::super::View::List);
    panel.tabs.agents.attach(home.paths.clone());
    reread(&mut panel);
    panel
}

fn reread(panel: &mut Panel) {
    let before = panel.tabs.agents.reads;
    panel.tabs.agents.request();
    let deadline = Instant::now() + Duration::from_secs(20);
    while panel.tabs.agents.reads == before {
        assert!(Instant::now() < deadline, "the agent list never landed");
        panel.tabs.take_agents();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn enter_on_first_row(panel: &mut Panel) -> Option<Vec<Effect>> {
    panel.tabs.picked = None;
    panel.on_field_key(&plain(Key::Down));
    panel.on_field_key(&plain(Key::Enter))
}

#[test]
fn enter_opens_a_session_note_the_user_moved() {
    let home = Home::new("moved");
    let session = running("moved1", 60);
    let moved = move_to(&home, &session_note(&home, &session), "renamed-by-user.md");
    home.store().put(&session).expect("put");

    let mut panel = panel_reading(&home);
    assert_eq!(
        enter_on_first_row(&mut panel),
        Some(vec![Effect::Open(moved)])
    );
}

#[test]
fn a_note_moved_while_the_tab_is_open_is_found_on_the_next_read() {
    let home = Home::new("moved-late");
    let session = running("late1", 60);
    home.store().put(&session).expect("put");
    let at_home = session_note_path(&home.paths, &session);
    std::fs::create_dir_all(at_home.parent().expect("parent")).expect("dir");
    std::fs::rename(session_note(&home, &session), &at_home).expect("place");
    let mut panel = panel_reading(&home);
    assert_eq!(
        enter_on_first_row(&mut panel),
        Some(vec![Effect::Open(at_home.clone())])
    );

    let first = move_to(&home, &at_home, "one.md");
    let unrelated = |name| {
        Store::new(home.paths.clone())
            .commit(&Note::new(name, Source::Cli))
            .expect("ordinary note")
    };
    std::fs::rename(unrelated("old path reused"), at_home).expect("reuse original path");
    reread(&mut panel);
    assert_eq!(
        enter_on_first_row(&mut panel),
        Some(vec![Effect::Open(first.clone())])
    );
    let second = move_to(&home, &first, "two.md");
    std::fs::rename(unrelated("cached path reused"), first).expect("reuse cached path");
    reread(&mut panel);
    assert_eq!(
        enter_on_first_row(&mut panel),
        Some(vec![Effect::Open(second)])
    );
}

#[test]
fn a_session_with_no_note_does_not_walk_notes_on_every_read() {
    let home = Home::new("no-note");
    let session = running("nonote1", 60);
    home.store().put(&session).expect("put");
    let mut panel = panel_reading(&home);

    session_note(&home, &session);
    reread(&mut panel);
    assert_eq!(
        enter_on_first_row(&mut panel),
        None,
        "the miss is remembered, so the second read did not walk"
    );
}

fn logging() -> (Agents, Arc<Mutex<Vec<String>>>) {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&lines);
    let agents = Agents::logging_to(Box::new(move |line| {
        sink.lock().unwrap().push(line.to_owned())
    }));
    (agents, lines)
}

fn break_folder(home: &Home) {
    let dir = home.paths.state.join("agents");
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::remove_dir_all(&dir).expect("remove");
    std::fs::write(&dir, "a file where the folder was").expect("write");
}

fn heal_folder(home: &Home) {
    let dir = home.paths.state.join("agents");
    std::fs::remove_file(&dir).expect("remove");
    std::fs::create_dir_all(&dir).expect("dir");
}

#[test]
fn an_unreadable_folder_is_logged_once_not_every_second() {
    let home = Home::new("log-once");
    let (mut agents, lines) = logging();
    agents.attach(home.paths.clone());
    read(&mut agents);
    break_folder(&home);
    for _ in 0..4 {
        read_that_fails(&mut agents);
    }
    let logged = lines.lock().unwrap().clone();
    assert_eq!(logged.len(), 1, "{logged:?}");
}

#[test]
fn a_failure_after_a_good_read_is_logged_again() {
    let home = Home::new("log-again");
    let (mut agents, lines) = logging();
    agents.attach(home.paths.clone());
    read(&mut agents);
    break_folder(&home);
    read_that_fails(&mut agents);
    read_that_fails(&mut agents);
    assert_eq!(lines.lock().unwrap().len(), 1);

    heal_folder(&home);
    read(&mut agents);
    break_folder(&home);
    read_that_fails(&mut agents);
    assert_eq!(lines.lock().unwrap().len(), 2, "a new outage is reported");
}

#[test]
fn a_moved_note_that_is_gone_drops_the_pick() {
    let home = Home::new("moved-gone");
    let session = running("gone1", 60);
    let moved = move_to(&home, &session_note(&home, &session), "away.md");
    home.store().put(&session).expect("put");
    let mut panel = panel_reading(&home);
    enter_on_first_row(&mut panel);
    assert!(panel.tabs.picked.is_some());
    panel.tabs.forget(&moved);
    assert_eq!(panel.tabs.picked, None);
}
