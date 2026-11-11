use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use sigil_core::config::PermissionPolicy;

use super::{Policy, Verdict};

struct Tree {
    _dir: tempfile::TempDir,
    notes: PathBuf,
    cwd: PathBuf,
    outside: PathBuf,
}

fn tree() -> Tree {
    let dir = tempfile::tempdir().unwrap();
    let [notes, cwd, outside] = ["notes", "cwd", "outside"].map(|name| dir.path().join(name));
    for folder in [&notes, &cwd, &outside] {
        fs::create_dir(folder).unwrap();
    }
    fs::write(notes.join("a.md"), "note").unwrap();
    fs::write(cwd.join("seed.txt"), "seed").unwrap();
    fs::write(outside.join("secret"), "secret").unwrap();
    Tree {
        _dir: dir,
        notes,
        cwd,
        outside,
    }
}

fn denied(verdict: Verdict) -> bool {
    matches!(verdict, Verdict::Deny(_))
}

#[test]
fn reads_inside_notes_and_cwd_are_allowed() {
    let t = tree();
    let policy = Policy::new(PermissionPolicy::NotesAndCwd, &t.notes, &t.cwd);
    assert_eq!(policy.read(&t.notes.join("a.md")), Verdict::Allow);
    assert_eq!(policy.read(&t.cwd.join("seed.txt")), Verdict::Allow);
    assert!(denied(policy.read(&t.outside.join("secret"))));
}

#[test]
fn notes_only_denies_the_cwd() {
    let t = tree();
    let policy = Policy::new(PermissionPolicy::NotesOnly, &t.notes, &t.cwd);
    assert_eq!(policy.read(&t.notes.join("a.md")), Verdict::Allow);
    assert!(denied(policy.read(&t.cwd.join("seed.txt"))));
}

#[test]
fn symlink_escape_is_denied() {
    let t = tree();
    symlink(t.outside.join("secret"), t.cwd.join("link.txt")).unwrap();
    symlink(&t.outside, t.notes.join("linked-dir")).unwrap();
    let policy = Policy::new(PermissionPolicy::NotesAndCwd, &t.notes, &t.cwd);
    assert!(denied(policy.read(&t.cwd.join("link.txt"))));
    assert!(denied(policy.read(&t.notes.join("linked-dir/secret"))));
}

#[test]
fn dotdot_path_is_denied() {
    let t = tree();
    let policy = Policy::new(PermissionPolicy::NotesAndCwd, &t.notes, &t.cwd);
    assert!(denied(policy.read(&t.cwd.join("../outside/secret"))));
    assert!(denied(policy.read(&t.notes.join("../outside/secret"))));
    assert_eq!(policy.read(&t.cwd.join("../notes/a.md")), Verdict::Allow);
}

#[test]
fn relative_and_missing_paths_are_denied() {
    let t = tree();
    let policy = Policy::new(PermissionPolicy::NotesAndCwd, &t.notes, &t.cwd);
    assert!(denied(policy.read("seed.txt".as_ref())));
    assert!(denied(policy.read(&t.cwd.join("missing.txt"))));
}

#[test]
fn every_permission_request_is_denied() {
    let t = tree();
    for rule in [PermissionPolicy::NotesAndCwd, PermissionPolicy::NotesOnly] {
        assert!(denied(Policy::new(rule, &t.notes, &t.cwd).permission()));
    }
}
