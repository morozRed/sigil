use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, Mods};
use sigil_core::{Config, HookId};
use sigil_hooks::{RunLog, RunOutcome};

use super::super::super::hint::HintState;
use super::super::super::state::{Effect, Panel};
use super::*;
use crate::panel::tabs::{Keyed, Tab, TabsState};

fn plain(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

fn paths(name: &str) -> Paths {
    let home = std::env::temp_dir().join(format!("sigil-hooks-tab-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    let paths = Paths::new(home, &Config::default());
    paths.ensure().expect("home");
    fs::create_dir_all(paths.hooks()).expect("hooks folder");
    paths
}

fn hook(paths: &Paths, id: &str, title: &str, trigger: &str) -> PathBuf {
    let file = paths.hooks().join(format!("{id}.yaml"));
    let yaml = format!("title: {title}\n{trigger}steps:\n  - save_note:\n      path: out.md\n");
    fs::write(&file, yaml).expect("hook file");
    file
}

const DAILY: &str = "trigger:\n  schedule:\n    at: \"08:30\"\n";
const EVENING: &str = "trigger:\n  schedule:\n    at: \"18:00\"\n";
const MANUAL: &str = "trigger: manual\n";

fn at(text: &str) -> Zoned {
    text.parse().expect("a zoned time")
}

fn ran(paths: &Paths, id: &str, started: &str, outcome: RunOutcome) {
    let log = RunLog::new(paths);
    let id: HookId = id.parse().unwrap();
    let started = at(started).timestamp();
    let mut record = log.start_manual(&id, started).expect("record");
    record.finished = Some(started + Duration::from_secs(41));
    record.outcome = outcome;
    log.finish(&record).expect("record");
}

fn rows(paths: &Paths, now: &Zoned) -> Vec<Row> {
    rows_of(&HookOverview::load(paths, now), now)
}

fn landed(tabs: &mut TabsState) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !tabs.take_hooks() {
        assert!(Instant::now() < deadline, "the hooks list never landed");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn nothing_lands(tabs: &mut TabsState) {
    std::thread::sleep(Duration::from_millis(300));
    assert!(!tabs.take_hooks(), "a list landed that nobody asked for");
}

fn shown(tabs: &TabsState) -> Vec<&str> {
    tabs.hooks.rows.iter().map(|r| r.title.as_str()).collect()
}

#[test]
fn rows_read_like_the_design() {
    let paths = paths("design");
    hook(&paths, "brief", "Morning brief", DAILY);
    hook(&paths, "changelog", "End-of-day changelog", EVENING);
    ran(
        &paths,
        "brief",
        "2026-11-13T08:30[America/Chicago]",
        RunOutcome::Ok,
    );

    let rows = rows(&paths, &at("2026-11-13T09:00[America/Chicago]"));

    let line = |r: &Row| {
        (
            r.time.clone(),
            r.title.clone(),
            r.day.clone(),
            r.result.clone(),
        )
    };
    assert_eq!(
        line(&rows[0]),
        (
            "18:00".into(),
            "End-of-day changelog".into(),
            None,
            "not run yet".into()
        )
    );
    assert_eq!(
        line(&rows[1]),
        (
            "08:30".into(),
            "Morning brief".into(),
            Some("tomorrow".into()),
            "ran 41 s, today 08:30".into()
        )
    );
    assert!(rows.iter().all(|r| !r.failed));
    assert_eq!(rows[1].path, paths.hooks().join("brief.yaml"));
    assert!(!rows[1].key.contains('/'), "{}", rows[1].key);
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn a_failed_run_is_orange_and_manual_and_broken_files_list_after() {
    let paths = paths("failed");
    hook(&paths, "brief", "Morning brief", DAILY);
    hook(&paths, "tidy", "Tidy inbox", MANUAL);
    fs::write(
        paths.hooks().join("broken.yaml"),
        "title: Bad\ntrigger: [oops\n",
    )
    .unwrap();
    ran(
        &paths,
        "brief",
        "2026-11-13T08:30[America/Chicago]",
        RunOutcome::Failed("unknown variable {{nope}}".into()),
    );

    let rows = rows(&paths, &at("2026-11-13T09:00[America/Chicago]"));

    let titles: Vec<_> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["Morning brief", "Tidy inbox", "broken.yaml"]);
    assert!(rows[0].failed);
    assert_eq!(
        rows[0].result,
        "failed today 08:30, unknown variable {{nope}}"
    );
    assert_eq!((rows[1].time.as_str(), rows[1].failed), ("manual", false));
    assert_eq!((rows[2].time.as_str(), rows[2].failed), ("error", true));
    assert!(rows[2].result.contains("line 2"), "{}", rows[2].result);
    assert_eq!(rows[2].path, paths.hooks().join("broken.yaml"));
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn a_list_that_changes_nothing_is_not_a_change() {
    let mut list = HookList::default();
    let one = || {
        vec![Row {
            path: "/h/a.yaml".into(),
            key: "a".into(),
            time: "08:30".into(),
            title: "A".into(),
            day: None,
            result: "not run yet".into(),
            failed: false,
        }]
    };
    assert!(
        list.show(Vec::new()),
        "the first answer, even an empty one, is a change"
    );
    assert!(list.loaded);
    assert!(!list.show(Vec::new()));
    assert!(list.show(one()));
    let generation = list.generation;
    assert!(!list.show(one()), "an identical list redraws nothing");
    assert_eq!(list.generation, generation);
    let mut changed = one();
    changed[0].failed = true;
    assert!(list.show(changed));
    assert_eq!(list.generation, generation + 1);
}

fn with_rows(names: &[&str]) -> TabsState {
    let mut tabs = TabsState::default();
    tabs.select(Tab::Hooks);
    tabs.hooks.show(
        names
            .iter()
            .map(|n| Row {
                path: format!("/h/{n}.yaml").into(),
                key: (*n).into(),
                time: "08:30".into(),
                title: (*n).into(),
                day: None,
                result: String::new(),
                failed: false,
            })
            .collect(),
    );
    tabs
}

#[test]
fn enter_on_a_picked_hook_opens_its_file() {
    let mut tabs = with_rows(&["a", "b", "c"]);
    assert_eq!(
        tabs.on_key(&plain(Key::Enter), true),
        Keyed::Ignored,
        "nothing picked"
    );
    tabs.on_key(&plain(Key::Down), true);
    tabs.on_key(&plain(Key::Down), true);
    assert_eq!(
        tabs.on_key(&plain(Key::Enter), true),
        Keyed::Open(PathBuf::from("/h/b.yaml"))
    );
    assert_eq!(
        tabs.on_key(&plain(Key::Enter), false),
        Keyed::Ignored,
        "a field with text keeps Enter for saving"
    );
}

#[test]
fn the_hook_pick_wraps_and_belongs_to_its_own_tab() {
    let mut tabs = with_rows(&["a", "b"]);
    let down = plain(Key::Down);
    let picks: Vec<_> = (0..3)
        .map(|_| {
            tabs.on_key(&down, true);
            tabs.picked_row()
        })
        .collect();
    assert_eq!(picks, [Some(0), Some(1), Some(0)]);
    tabs.select(Tab::Today);
    assert_eq!(tabs.picked, None, "leaving the tab drops its pick");
    assert_eq!(
        tabs.on_key(&down, true),
        Keyed::Ignored,
        "Today has no rows here"
    );
}

#[test]
fn a_refresh_that_reorders_hooks_keeps_the_pick_on_its_file() {
    let mut tabs = with_rows(&["a", "b", "c"]);
    tabs.on_key(&plain(Key::Down), true);
    tabs.on_key(&plain(Key::Down), true);
    assert_eq!(tabs.picked_row(), Some(1));

    let mut reordered = tabs.hooks.rows.clone();
    reordered.reverse();
    tabs.hooks.show(reordered);
    tabs.drop_gone_pick();

    assert_eq!(tabs.picked_row(), Some(1), "b is still the middle row");
    let mut shifted = tabs.hooks.rows.clone();
    shifted.remove(0);
    tabs.hooks.show(shifted);
    assert_eq!(tabs.picked_row(), Some(0));
    assert_eq!(
        tabs.on_key(&plain(Key::Enter), true),
        Keyed::Open(PathBuf::from("/h/b.yaml"))
    );
}

#[test]
fn a_list_that_lands_without_the_picked_hook_drops_the_pick() {
    let paths = paths("gone");
    let kept = hook(&paths, "kept", "Kept", DAILY);
    let gone = hook(&paths, "gone", "Gone", EVENING);
    let mut tabs = TabsState::default();
    tabs.attach(paths.clone());
    tabs.select(Tab::Hooks);
    landed(&mut tabs);
    tabs.picked = Some(gone.clone());
    assert!(tabs.picked_row().is_some());

    fs::remove_file(&gone).unwrap();
    tabs.hooks.request();
    landed(&mut tabs);

    assert_eq!(shown(&tabs), ["Kept"]);
    assert_eq!(tabs.picked, None);
    assert_eq!(kept, paths.hooks().join("kept.yaml"));
    let _ = fs::remove_dir_all(&paths.home);
}

/// A FIFO where the hook's `.latest` pointer belongs: reading it waits for a writer, so only a
/// job off the UI thread can be waiting there. The hook loader refuses FIFOs, but the run log
/// does not.
fn pipe_in_place_of_latest(paths: &Paths, hook: &str) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    let dir = paths.state.join("runs").join(hook);
    fs::create_dir_all(&dir).expect("run folder");
    let pipe = dir.join(".latest");
    let name = std::ffi::CString::new(pipe.as_os_str().as_bytes()).unwrap();
    let made = unsafe { libc::mkfifo(name.as_ptr(), 0o600) };
    assert_eq!(made, 0, "mkfifo: {}", std::io::Error::last_os_error());
    pipe
}

/// Opens the write end once a reader waits on it, so the read ends. Whether one ever waited.
fn release_reader(pipe: &Path) -> bool {
    use std::os::unix::fs::OpenOptionsExt;
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        let opened = fs::OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(pipe);
        if opened.is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn selecting_hooks_reads_them_off_the_ui_thread() {
    let paths = paths("offthread");
    hook(&paths, "brief", "Morning brief", DAILY);
    let pipe = pipe_in_place_of_latest(&paths, "brief");
    let mut tabs = TabsState::default();
    tabs.attach(paths.clone());

    let (done, selected) = std::sync::mpsc::channel();
    let ui = std::thread::spawn(move || {
        tabs.select(Tab::Hooks);
        done.send(()).expect("test is waiting");
        tabs
    });
    let returned = selected.recv_timeout(Duration::from_secs(2));
    let read_began = release_reader(&pipe);
    assert!(
        returned.is_ok(),
        "select waited for a file read that cannot finish"
    );
    assert!(read_began, "select never asked for the hooks to be read");

    let mut tabs = ui.join().expect("ui thread");
    landed(&mut tabs);
    assert_eq!(shown(&tabs), ["Morning brief"]);
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn a_keystroke_in_the_field_reads_nothing() {
    let paths = paths("keys");
    hook(&paths, "brief", "Morning brief", DAILY);
    let mut panel = Panel::new(Instant::now(), None, HintState::default());
    panel.tabs.attach(paths.clone());
    panel.tabs.select(Tab::Hooks);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !panel.on_tabs_due(Instant::now()).0 {
        assert!(Instant::now() < deadline, "the hooks list never landed");
        std::thread::sleep(Duration::from_millis(10));
    }
    fs::remove_dir_all(paths.hooks()).unwrap();
    let before = (panel.tabs.hooks.rows.clone(), panel.tabs.hooks.generation);

    for letter in "typing into the field".chars() {
        let key = plain(Key::Text(letter.to_string()));
        assert_eq!(panel.on_field_key(&key), None);
        panel.edit.insert(&letter.to_string());
        panel.on_text_changed(Instant::now());
        let _ = body(&panel.tabs);
    }
    std::thread::sleep(Duration::from_millis(300));

    assert!(
        !panel.on_tabs_due(Instant::now()).0,
        "typing started a read"
    );
    assert_eq!(
        (panel.tabs.hooks.rows.clone(), panel.tabs.hooks.generation),
        before
    );
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn a_refresh_asks_for_hooks_only_while_their_tab_shows() {
    let paths = paths("refresh");
    hook(&paths, "brief", "Morning brief", DAILY);
    let mut tabs = TabsState::default();
    tabs.attach(paths.clone());

    tabs.refresh();
    nothing_lands(&mut tabs);

    tabs.select(Tab::Hooks);
    landed(&mut tabs);
    hook(&paths, "tidy", "Tidy inbox", MANUAL);
    tabs.on_summon();
    tabs.refresh();
    landed(&mut tabs);
    assert_eq!(
        shown(&tabs),
        ["Morning brief", "Tidy inbox"],
        "a re-summon on the tab reads again"
    );

    tabs.select(Tab::Today);
    tabs.refresh();
    hook(&paths, "late", "Late one", MANUAL);
    nothing_lands(&mut tabs);
    assert_eq!(tabs.hooks.rows.len(), 2);
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn a_hooks_folder_that_is_a_file_is_one_error_row_not_a_dead_tab() {
    let paths = paths("file");
    fs::remove_dir_all(paths.hooks()).unwrap();
    fs::write(paths.hooks(), "not a folder").unwrap();
    let mut tabs = TabsState::default();
    tabs.attach(paths.clone());

    tabs.select(Tab::Hooks);
    landed(&mut tabs);

    assert_eq!(tabs.hooks.rows.len(), 1);
    assert!(tabs.hooks.rows[0].failed);
    assert_eq!(tabs.hooks.rows[0].path, paths.hooks());
    let _ = fs::remove_dir_all(&paths.home);
}

#[test]
fn enter_on_a_hook_row_hands_the_file_to_the_editor() {
    let mut panel = Panel::new(Instant::now(), None, HintState::default());
    panel.tabs = with_rows(&["a", "b"]);
    panel.on_field_key(&plain(Key::Down));
    assert_eq!(
        panel.on_field_key(&plain(Key::Enter)),
        Some(vec![Effect::Open(PathBuf::from("/h/a.yaml"))])
    );
    let missing: &Path = Path::new("/h/a.yaml");
    panel.tabs.forget(missing);
    assert_eq!(panel.tabs.picked, None);
}
