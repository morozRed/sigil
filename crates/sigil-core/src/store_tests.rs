use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use ulid::Ulid;

use super::*;
use crate::config::Config;
use crate::note::Source;
use crate::writer::{StoreHandle, Written};

const KILL_HOME: &str = "SIGIL_TEST_KILL_HOME";
const BODY_END: &str = "\nthe last line of the note\n";

fn store_in(dir: &Path) -> Store {
    let paths = Paths::new(dir.to_owned(), &Config::default());
    paths.ensure().expect("ensure");
    Store::new(paths)
}

fn id_at(ms: u64, random: u128) -> NoteId {
    NoteId::from_ulid(Ulid::from_parts(ms, random)).expect("in range")
}

fn body_of(store: &Store, path: &Path) -> String {
    store.read(path).expect("reads").1.body().to_owned()
}

fn markdown_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read_dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "md") {
                out.push(path);
            }
        }
    }
    out
}

#[test]
fn commit_writes_the_inbox_path_and_finds_it_by_id() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let id = id_at(1_762_681_272_345, 0x5EED);
    let path = store
        .commit(&Note::with_id(
            id,
            "fixed auth token refresh race",
            Source::Cli,
        ))
        .expect("commit");
    let relative = path.strip_prefix(dir.path()).expect("under home");
    assert_eq!(
        relative,
        Path::new(&format!(
            "notes/inbox/2025/11/20251109T094112Z-{}.md",
            id.short()
        ))
    );
    assert_eq!(store.find(id).expect("found"), path);
    assert_eq!(body_of(&store, &path), "fixed auth token refresh race");
}

#[test]
fn two_commits_same_second_get_distinct_paths() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let second = 1_762_681_272_000;
    let a = id_at(second + 3, Ulid::generate().random());
    let b = id_at(second + 997, Ulid::generate().random());
    let pa = store
        .commit(&Note::with_id(a, "a", Source::Cli))
        .expect("a");
    let pb = store
        .commit(&Note::with_id(b, "b", Source::Cli))
        .expect("b");

    assert_ne!(pa, pb);
    assert_eq!(pa.parent(), pb.parent());
    for (path, id) in [(&pa, a), (&pb, b)] {
        let name = path.file_name().expect("name").to_string_lossy();
        assert_eq!(name, format!("20251109T094112Z-{}.md", id.short()));
    }
    assert_eq!(body_of(&store, &pa), "a");
    assert_eq!(body_of(&store, &pb), "b");
}

#[test]
fn a_name_collision_falls_back_to_the_full_id_and_overwrites_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let first = id_at(1_762_681_272_001, 42);
    let second = id_at(1_762_681_272_500, 42);
    assert_eq!(first.short(), second.short());

    let p1 = store
        .commit(&Note::with_id(first, "first", Source::Cli))
        .expect("1");
    let p2 = store
        .commit(&Note::with_id(second, "second", Source::Cli))
        .expect("2");
    assert!(
        p2.to_string_lossy().ends_with(&format!("-{second}.md")),
        "{p2:?}"
    );
    assert_eq!(body_of(&store, &p1), "first");
    assert_eq!(store.find(second).expect("found by its full name"), p2);
    assert_eq!(store.find(first).expect("found by its short name"), p1);

    let again = store.commit(&Note::with_id(second, "dup", Source::Cli));
    assert!(again.is_err(), "the same id never saves twice");
    assert_eq!(body_of(&store, &p2), "second");
}

#[test]
fn draft_latest_wins() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let handle = StoreHandle::spawn(store.clone(), |_| {}).expect("spawn");
    for i in 0..100 {
        handle.save_draft(Draft::new(format!("draft {i}")));
    }
    drop(handle);
    let draft = store.load_draft().expect("loads").expect("a draft");
    assert_eq!(draft.text, "draft 99");
}

#[test]
fn a_commit_through_the_handle_reports_and_clears_the_draft() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let (tx, rx) = mpsc::channel();
    let handle = StoreHandle::spawn(store.clone(), move |written| {
        tx.send(written).expect("receiver alive")
    })
    .expect("spawn");

    handle.save_draft(Draft::new("typing"));
    handle.flush();
    assert!(store.load_draft().expect("loads").is_some());

    let note = Draft::new("typed").into_note();
    let id = note.id;
    handle.commit(note);
    handle.flush();
    assert_eq!(store.load_draft().expect("loads"), None);

    let committed = rx
        .try_iter()
        .find_map(|w| match w {
            Written::Committed { id, path } => Some((id, path)),
            _ => None,
        })
        .expect("a Committed report");
    assert_eq!(committed.0, id);
    assert_eq!(body_of(&store, &committed.1), "typed");
}

#[test]
fn a_failed_commit_hands_the_note_back() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    std::fs::write(store.paths().inbox(), "a file where the inbox folder goes").expect("block");
    let (tx, rx) = mpsc::channel();
    let handle = StoreHandle::spawn(store, move |w| tx.send(w).expect("alive")).expect("spawn");
    handle.commit(Note::new("do not lose me", Source::Panel));
    drop(handle);
    match rx.recv_timeout(Duration::from_secs(5)).expect("a report") {
        Written::CommitFailed { note, .. } => assert_eq!(note.body, "do not lose me"),
        other => panic!("expected CommitFailed, got {other:?}"),
    }
}

#[test]
#[ignore = "kills a child process 200 times; run with --ignored"]
fn commit_is_atomic_under_kill() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let exe = std::env::current_exe().expect("test binary");
    for _ in 0..200 {
        let mut child = Command::new(&exe)
            .args(["--exact", "store::tests::commit_loop_child", "--ignored"])
            .env(KILL_HOME, dir.path())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("child starts");
        let wait = 5_000 + (Ulid::generate().random() % 40_000) as u64;
        std::thread::sleep(Duration::from_micros(wait));
        child.kill().expect("SIGKILL");
        child.wait().expect("reaped");
    }

    let notes = markdown_files(&store.paths().inbox());
    assert!(notes.len() > 200, "only {} notes were written", notes.len());
    for path in &notes {
        let body = body_of(&store, path);
        assert!(body.ends_with(BODY_END), "{} is torn", path.display());
    }
}

#[test]
#[ignore = "the child half of commit_is_atomic_under_kill"]
fn commit_loop_child() {
    let Some(home) = std::env::var_os(KILL_HOME) else {
        return;
    };
    let store = Store::new(Paths::new(home.into(), &Config::default()));
    let body = format!("{}{BODY_END}", "x".repeat(16 * 1024));
    loop {
        store
            .commit(&Note::new(body.as_str(), Source::Cli))
            .expect("commit");
    }
}
