use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use ulid::Ulid;

use super::*;
use crate::config::Config;
use crate::note::{Intent, Source};
use crate::writer::{Commit, StoreHandle, Written};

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
    assert_eq!(again.expect("an id already saved"), p2);
    assert_eq!(body_of(&store, &p2), "second");
    assert_eq!(markdown_files(&store.paths().inbox()).len(), 2);
}

#[test]
fn committing_a_note_twice_keeps_one_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let note = Note::new("retried after a failed folder fsync", Source::Panel);
    let first = store.commit(&note).expect("first");
    let second = store.commit(&note).expect("retry");
    assert_eq!(second, first);
    assert_eq!(markdown_files(&store.paths().inbox()), [first]);
}

#[test]
fn draft_latest_wins() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let handle = StoreHandle::spawn(store.clone(), |_| {}).expect("spawn");
    let mut draft = Draft::new("");
    for i in 0..100 {
        draft.text = format!("draft {i}");
        draft.revision += 1;
        handle.save_draft(draft.clone());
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

    let mut draft = Draft::new("typing");
    handle.save_draft(draft.clone());
    handle.flush();
    assert!(store.load_draft().expect("loads").is_some());

    draft.text = "typed".into();
    handle.commit(draft);
    handle.flush();
    assert_eq!(store.load_draft().expect("loads"), None);

    let committed = rx
        .try_iter()
        .find_map(|w| match w {
            Written::Committed { id, path } => Some((id, path)),
            _ => None,
        })
        .expect("a Committed report");
    assert_eq!(store.find(committed.0).expect("found"), committed.1);
    assert_eq!(body_of(&store, &committed.1), "typed");
}

#[test]
fn committed_is_reported_after_the_draft_is_gone() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let (tx, rx) = mpsc::channel();
    let reader = store.clone();
    let handle = StoreHandle::spawn(store.clone(), move |written| {
        if let Written::Committed { .. } = written {
            let left = reader.load_draft().expect("loads");
            tx.send(left).expect("receiver alive");
        }
    })
    .expect("spawn");

    for wait in [true, false] {
        let draft = Draft::new("typed then saved");
        handle.save_draft(draft.clone());
        if wait {
            handle.flush();
        }
        handle.commit(draft);
        handle.flush();
        let left = rx.recv_timeout(Duration::from_secs(5)).expect("Committed");
        assert_eq!(left, None, "the draft would come back at Committed");
    }
}

#[test]
fn a_draft_committed_days_after_it_started_is_stamped_at_commit() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let (tx, rx) = mpsc::channel();
    let handle =
        StoreHandle::spawn(store.clone(), move |w| tx.send(w).expect("alive")).expect("spawn");

    let started = Timestamp::now() - SignedDuration::from_hours(48);
    let draft = Draft {
        continues: None,
        id: id_at(started.as_millisecond() as u64, 7),
        revision: 0,
        text: "typed over two days".into(),
        context: None,
        intent: None,
        tags: Vec::new(),
    };
    handle.save_draft(draft.clone());
    handle.flush();
    let before = Timestamp::from_second(Timestamp::now().as_second()).expect("a whole second");
    handle.commit(draft);
    handle.flush();
    let after = Timestamp::now();

    let (id, path) = rx
        .try_iter()
        .find_map(|w| match w {
            Written::Committed { id, path } => Some((id, path)),
            _ => None,
        })
        .expect("a Committed report");
    let Parsed::Note(note) = store.read(&path).expect("reads").1 else {
        panic!("{} is not a schema 1 note", path.display());
    };
    assert_eq!(note.id, id);
    assert!(
        before <= note.created && note.created <= after,
        "created {} is not the commit time, between {before} and {after}",
        note.created
    );
    let month = note.created.strftime("%Y/%m").to_string();
    let stamp = note.created.strftime("%Y%m%dT%H%M%SZ").to_string();
    assert_eq!(
        path.parent(),
        Some(store.paths().inbox().join(month).as_path())
    );
    let name = path.file_name().expect("name").to_string_lossy();
    assert!(name.starts_with(&stamp), "{name} is not stamped {stamp}");
    assert_eq!(note.body, "typed over two days");
    assert_eq!(store.load_draft().expect("loads"), None);
}

#[test]
fn a_failed_draft_commit_lands_once_at_the_next_launch() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let inbox = store.paths().inbox();
    std::fs::create_dir_all(&inbox).expect("inbox");
    let typed = Draft::new("typed, then committed");
    store.save_draft(&typed).expect("draft");

    std::fs::set_permissions(&inbox, std::fs::Permissions::from_mode(0o555)).expect("chmod");
    let result = store.commit_draft(&typed);
    std::fs::set_permissions(&inbox, std::fs::Permissions::from_mode(0o755)).expect("chmod back");
    result.expect_err("a read-only inbox");
    assert_eq!(
        store.load_draft().expect("loads"),
        None,
        "the launch commits it"
    );

    let [path] = &markdown_files(&inbox)[..] else {
        panic!("one note, not {:?}", markdown_files(&inbox));
    };
    assert_eq!(body_of(&store, path), typed.text);
    let (_, again) = store
        .commit_draft(&typed)
        .expect("a retry after the launch");
    assert_eq!(&again, path);
    assert_eq!(markdown_files(&inbox).len(), 1);
}

fn hinted(text: &str) -> Draft {
    let mut draft = Draft::new(text);
    draft.intent = Some(Intent::Todo);
    draft.tags = vec!["perf".parse().expect("a tag")];
    draft
}

fn frontmatter_of(store: &Store, path: &Path) -> Note {
    match store.read(path).expect("reads").1 {
        Parsed::Note(note) => *note,
        other => panic!("{} is not a schema 1 note: {other:?}", path.display()),
    }
}

#[test]
fn a_committed_draft_writes_its_intent_and_tags() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let (_, path) = store
        .commit_draft(&hinted("want to benchmark virtual_rows tomorrow"))
        .expect("commit");
    let note = frontmatter_of(&store, &path);
    assert_eq!(note.intent, Some(Intent::Todo));
    assert_eq!(note.tags, hinted("").tags);
    let plain = store.commit_draft(&Draft::new("plain")).expect("commit").1;
    let plain = frontmatter_of(&store, &plain);
    assert_eq!((plain.intent, plain.tags), (None, Vec::new()));
}

#[test]
fn a_commit_recovered_after_a_failure_keeps_the_intent_and_tags() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let inbox = store.paths().inbox();
    std::fs::create_dir_all(&inbox).expect("inbox");
    let typed = hinted("typed, then committed");
    store.save_draft(&typed).expect("draft");

    std::fs::set_permissions(&inbox, std::fs::Permissions::from_mode(0o555)).expect("chmod");
    let result = store.commit_draft(&typed);
    std::fs::set_permissions(&inbox, std::fs::Permissions::from_mode(0o755)).expect("chmod back");
    result.expect_err("a read-only inbox");
    assert_eq!(
        store.load_draft().expect("loads"),
        None,
        "the launch commits it"
    );

    let [path] = &markdown_files(&inbox)[..] else {
        panic!("one note, not {:?}", markdown_files(&inbox));
    };
    let note = frontmatter_of(&store, path);
    assert_eq!(note.intent, typed.intent);
    assert_eq!(note.tags, typed.tags);
}

#[test]
fn a_cleared_draft_stays_gone_after_its_late_autosave() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let handle = StoreHandle::spawn(store.clone(), |_| {}).expect("spawn");
    let draft = Draft::new("typed, then cleared");
    handle.save_draft(draft.clone());
    handle.clear_draft(draft.clone());
    handle.save_draft(draft);
    handle.flush();
    assert_eq!(store.load_draft().expect("loads"), None);
}

#[test]
fn committing_one_draft_leaves_another_drafts_text_on_disk() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let failed = Draft::new("its commit failed, so it is still a draft");
    let next = Draft::new("typed and sent before the failure showed");
    store.save_draft(&failed).expect("draft");

    store.commit_draft(&next).expect("commit");
    assert_eq!(store.load_draft().expect("loads"), Some(failed));
}

#[test]
fn retrying_a_pending_commit_finds_its_moved_note() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let draft = Draft::new("already saved, then moved");
    let note = NoteId::generate();
    store.write_pending(&draft, note).expect("pending commit");
    let original = store.commit(&draft.clone().into_note(note)).expect("note");
    let moved = store.paths().notes.join("moved.md");
    std::fs::rename(original, &moved).expect("move");

    assert_eq!(
        store.commit_draft(&draft).expect("retry"),
        (note, moved.clone())
    );
    assert_eq!(markdown_files(&store.paths().notes), [moved]);
}

#[test]
fn a_failed_commit_keeps_the_draft() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let inbox = store.paths().inbox();
    std::fs::create_dir_all(&inbox).expect("inbox");
    std::fs::set_permissions(&inbox, std::fs::Permissions::from_mode(0o555)).expect("chmod");
    let handle = StoreHandle::spawn(store.clone(), |_| {}).expect("spawn");

    let saved = Draft::new("saved before the commit");
    handle.save_draft(saved.clone());
    handle.flush();
    handle.commit(saved.clone());
    handle.flush();
    let after_saved = store.load_draft();

    let pending = Draft::new("never saved on its own");
    handle.save_draft(pending.clone());
    handle.commit(pending.clone());
    handle.flush();
    let after_pending = store.load_draft();

    std::fs::set_permissions(&inbox, std::fs::Permissions::from_mode(0o755)).expect("chmod back");
    assert_eq!(
        after_saved.expect("loads").map(|d| d.text),
        Some(saved.text)
    );
    assert_eq!(
        after_pending.expect("loads").map(|d| d.text),
        Some(pending.text)
    );
    assert!(markdown_files(&inbox).is_empty());
}

#[test]
fn find_shows_a_newer_schema_note() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let note = Note::new("from a newer Sigil", Source::Cli);
    let path = store.commit(&note).expect("commit");
    let text = format!(
        "---\nschema: 2\nid: {}\nmood: calm\n---\nfrom a newer Sigil",
        note.id
    );
    std::fs::write(&path, text).expect("rewrite");

    assert_eq!(store.find(note.id).expect("found"), path);
    let (_, parsed) = store.read(&path).expect("reads");
    let warning = parsed.warning(&path).expect("a read-only warning");
    assert!(warning.contains("never rewrites"), "{warning}");
}

#[test]
fn find_names_a_broken_note_instead_of_not_found() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    for broken in [
        "---\nid: [never closed\n---\nbody",
        "the frontmatter was deleted",
    ] {
        let note = Note::new("about to break", Source::Cli);
        let path = store.commit(&note).expect("commit");
        std::fs::write(&path, broken).expect("break it");

        let error = store.find(note.id).expect_err("broken");
        assert!(!matches!(error, Error::NotFound { .. }), "{error}");
        let message = error.to_string();
        assert!(message.contains(&path.display().to_string()), "{message}");
    }
}

#[test]
fn find_follows_a_note_the_user_moved() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let note = Note::new("filed under a project", Source::Cli);
    let saved = store.commit(&note).expect("commit");
    let filed = store.paths().notes.join("projects/sigil/the-race.md");
    std::fs::create_dir_all(filed.parent().expect("folder")).expect("mkdir");
    std::fs::rename(&saved, &filed).expect("move");
    store
        .commit(&Note::new("another note", Source::Cli))
        .expect("other");

    assert_eq!(store.find(note.id).expect("found after the move"), filed);
    std::fs::remove_file(&filed).expect("delete");
    let error = store.find(note.id).expect_err("gone");
    assert!(matches!(error, Error::NotFound { .. }), "{error}");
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
        Written::CommitFailed { commit, .. } => match *commit {
            Commit::Note(note) => assert_eq!(note.body, "do not lose me"),
            other => panic!("expected the note back, got {other:?}"),
        },
        other => panic!("expected CommitFailed, got {other:?}"),
    }
}

struct Attached(PathBuf);

impl Drop for Attached {
    fn drop(&mut self) {
        let _ = Command::new("hdiutil")
            .args(["detach", "-force"])
            .arg(&self.0)
            .stdout(Stdio::null())
            .status();
    }
}

#[test]
#[ignore = "attaches an exFAT disk image with hdiutil; run with --ignored"]
fn notes_save_on_exfat() {
    let dir = tempfile::tempdir().expect("tempdir");
    let image = dir.path().join("x.dmg");
    let mount = dir.path().join("x");
    let created = Command::new("hdiutil")
        .args([
            "create", "-size", "20m", "-fs", "ExFAT", "-volname", "sigilx",
        ])
        .arg(&image)
        .stdout(Stdio::null())
        .status()
        .expect("hdiutil runs");
    assert!(created.success(), "hdiutil create");
    std::fs::create_dir(&mount).expect("mount point");
    let attached = Command::new("hdiutil")
        .args(["attach", "-nobrowse", "-mountpoint"])
        .arg(&mount)
        .arg(&image)
        .stdout(Stdio::null())
        .status()
        .expect("hdiutil runs");
    let _attached = Attached(mount.clone());
    assert!(attached.success(), "hdiutil attach");

    let store = store_in(&mount.join("sigil"));
    let note = Note::new("saved to an SD card", Source::Cli);
    let path = store.commit(&note).expect("commit");
    assert_eq!(store.find(note.id).expect("found"), path);
    assert_eq!(store.commit(&note).expect("again"), path);

    let first = id_at(1_762_681_272_001, 42);
    let second = id_at(1_762_681_272_500, 42);
    let p1 = store
        .commit(&Note::with_id(first, "first", Source::Cli))
        .expect("1");
    let p2 = store
        .commit(&Note::with_id(second, "second", Source::Cli))
        .expect("2");
    assert_ne!(p1, p2);
    assert_eq!(body_of(&store, &p1), "first");
    assert_eq!(body_of(&store, &p2), "second");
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

#[test]
fn an_edit_replaces_the_body_and_keeps_the_frontmatter_as_written() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let path = store.paths().notes.join("kept.md");
    let head = "schema: 1\nid: 01JC8K0000000000000000TEST\ncreated: 2026-11-17T09:30:00+01:00\nkind: scrap\nsource: cli\n# the user's own comment\nmood: calm\n";
    std::fs::write(&path, format!("---\n{head}---\nfirst take\n")).expect("note");
    let at = |s: &str| s.parse::<Timestamp>().expect("timestamp");

    store
        .edit_body(
            &path,
            "second take\nwith a new line",
            at("2026-11-18T10:00:00Z"),
        )
        .expect("edit");
    let text = std::fs::read_to_string(&path).expect("read");
    assert_eq!(
        text,
        format!("---\n{head}edited: 2026-11-18T10:00:00Z\n---\nsecond take\nwith a new line\n")
    );
    let Parsed::Note(note) = store.read(&path).expect("reads").1 else {
        panic!("still a note")
    };
    assert_eq!(note.created, at("2026-11-17T08:30:00Z"));

    store
        .edit_body(&path, "third take\n", at("2026-11-19T11:00:00Z"))
        .expect("edit again");
    let text = std::fs::read_to_string(&path).expect("read");
    assert_eq!(
        text,
        format!("---\n{head}edited: 2026-11-19T11:00:00Z\n---\nthird take\n"),
        "a second edit moves `edited`, never adds another"
    );
}

#[test]
fn an_edit_leaves_an_agent_session_and_a_file_this_sigil_does_not_fully_read_alone() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_in(dir.path());
    let now = Timestamp::now();
    for (name, text) in [
        ("bare.md", "just markdown\n"),
        (
            "session.md",
            "---\nschema: 1\nid: 01JC8K0000000000000000TEST\ncreated: 2026-11-17T09:30:00+01:00\nkind: agent_session\nsource: cli\n---\nthe agent's turns\n",
        ),
        (
            "newer.md",
            "---\nschema: 99\nid: 01JC8K0000000000000000TEST\n---\nfrom the future\n",
        ),
    ] {
        let path = store.paths().notes.join(name);
        std::fs::write(&path, text).expect("file");
        assert!(store.edit_body(&path, "replaced", now).is_err(), "{name}");
        assert_eq!(
            std::fs::read_to_string(&path).expect("read"),
            text,
            "{name}"
        );
    }
}

#[test]
fn retrying_a_follow_up_keeps_its_parent_and_the_unrelated_draft() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(dir.path());
    let ordinary = Draft::new("other subject");
    store.save_draft(&ordinary).unwrap();
    let mut next = Draft::new("this works");
    let parent = NoteId::generate();
    next.continues = Some(parent);
    let wire = crate::frontmatter::render_draft(&next, None);
    let decoded = crate::frontmatter::parse_draft(dir.path(), &wire)
        .unwrap()
        .0;
    let saved = store.commit_draft(&decoded).unwrap();
    assert_eq!(saved, store.commit_draft(&next).unwrap());
    assert_eq!(
        frontmatter_of(&store, &saved.1).extra["continues"].as_str(),
        Some(parent.to_string().as_str())
    );
    assert_eq!(store.load_draft().unwrap(), Some(ordinary));
}

#[test]
fn follow_up_recovery_honors_cancel_and_revised_text() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(dir.path());
    let mut draft = Draft::new("first");
    draft.continues = Some(NoteId::generate());
    store.save_draft(&draft).unwrap();
    store.write_pending(&draft, NoteId::generate()).unwrap();
    draft.revision += 1;
    draft.text = "revised".into();
    store.save_draft(&draft).unwrap();
    assert!(store.load_draft().unwrap().is_none());
    assert_eq!(store.follow_ups().unwrap(), [draft.clone()]);
    store.write_pending(&draft, NoteId::generate()).unwrap();
    store.clear_draft(&draft).unwrap();
    store.save_draft(&draft).unwrap();
    assert!(store.load_draft().unwrap().is_none());
    assert!(store.follow_ups().unwrap().is_empty());
    assert!(!store.paths.inbox().exists() || markdown_files(&store.paths.inbox()).is_empty());
}
