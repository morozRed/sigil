use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sigil_core::config::PermissionPolicy;

use super::{MAX_CONCURRENT_READS, Policy, READ_CAP, ReadGauge, Verdict};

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

fn allowed(policy: &Policy, path: &Path) -> bool {
    policy.read(path).is_ok()
}

fn refused(policy: &Policy, path: &Path) -> String {
    policy.read(path).expect_err("the read is refused")
}

#[test]
fn reads_inside_notes_and_cwd_are_allowed() {
    let t = tree();
    let policy = Policy::new(PermissionPolicy::NotesAndCwd, &t.notes, &t.cwd);
    assert_eq!(policy.read(&t.notes.join("a.md")).unwrap(), "note");
    assert_eq!(policy.read(&t.cwd.join("seed.txt")).unwrap(), "seed");
    refused(&policy, &t.outside.join("secret"));
}

#[test]
fn notes_only_denies_the_cwd() {
    let t = tree();
    let policy = Policy::new(PermissionPolicy::NotesOnly, &t.notes, &t.cwd);
    assert!(allowed(&policy, &t.notes.join("a.md")));
    refused(&policy, &t.cwd.join("seed.txt"));
}

#[test]
fn symlink_escape_is_denied() {
    let t = tree();
    symlink(t.outside.join("secret"), t.cwd.join("link.txt")).unwrap();
    symlink(&t.outside, t.notes.join("linked-dir")).unwrap();
    let policy = Policy::new(PermissionPolicy::NotesAndCwd, &t.notes, &t.cwd);
    refused(&policy, &t.cwd.join("link.txt"));
    refused(&policy, &t.notes.join("linked-dir/secret"));
}

#[test]
fn dotdot_path_is_denied() {
    let t = tree();
    let policy = Policy::new(PermissionPolicy::NotesAndCwd, &t.notes, &t.cwd);
    refused(&policy, &t.cwd.join("../outside/secret"));
    refused(&policy, &t.notes.join("../outside/secret"));
    assert!(allowed(&policy, &t.cwd.join("../notes/a.md")));
}

#[test]
fn relative_and_missing_paths_are_denied() {
    let t = tree();
    let policy = Policy::new(PermissionPolicy::NotesAndCwd, &t.notes, &t.cwd);
    refused(&policy, "seed.txt".as_ref());
    refused(&policy, &t.cwd.join("missing.txt"));
}

#[test]
fn every_permission_request_is_denied() {
    let t = tree();
    for rule in [PermissionPolicy::NotesAndCwd, PermissionPolicy::NotesOnly] {
        let verdict = Policy::new(rule, &t.notes, &t.cwd).permission();
        assert!(matches!(verdict, Verdict::Deny(_)));
    }
}

#[test]
fn fifos_sockets_and_folders_are_refused_without_blocking() {
    let t = tree();
    let fifo = t.notes.join("pipe.md");
    let c_path = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    // SAFETY: a valid NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
    let socket = t.cwd.join("agent.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let policy = Policy::new(PermissionPolicy::NotesAndCwd, &t.notes, &t.cwd);

    let started = Instant::now();
    assert!(refused(&policy, &fifo).contains("not a regular file"));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(!refused(&policy, &socket).is_empty());
    assert!(refused(&policy, &t.cwd).contains("not a regular file"));
}

#[test]
fn files_over_the_cap_are_refused() {
    let t = tree();
    let at_cap = t.cwd.join("at-cap.txt");
    let over = t.cwd.join("over.txt");
    fs::write(&at_cap, vec![b'a'; READ_CAP as usize]).unwrap();
    fs::write(&over, vec![b'a'; READ_CAP as usize + 1]).unwrap();
    let policy = Policy::new(PermissionPolicy::NotesAndCwd, &t.notes, &t.cwd);

    assert_eq!(policy.read(&at_cap).unwrap().len(), READ_CAP as usize);
    assert!(refused(&policy, &over).contains("larger than 4 MB"));
}

/// `read` resolved `cwd/real/file` while `real` was a folder, and `real` became a symlink to
/// `outside` before the open: the state a swap between the check and the read leaves.
#[test]
fn a_folder_swapped_for_a_symlink_after_the_check_is_refused() {
    let t = tree();
    let real = t.cwd.join("real");
    fs::create_dir(&real).unwrap();
    fs::write(real.join("file"), "inside").unwrap();
    fs::write(t.outside.join("file"), "outside").unwrap();
    let policy = Policy::new(PermissionPolicy::NotesAndCwd, &t.notes, &t.cwd);
    let resolved = real.join("file").canonicalize().unwrap();
    assert_eq!(policy.read_resolved(&resolved).unwrap(), "inside");

    fs::rename(&real, t.cwd.join("parked")).unwrap();
    symlink(&t.outside, &real).unwrap();
    assert!(refused_resolved(&policy, &resolved).contains("outside"));
}

fn refused_resolved(policy: &Policy, path: &Path) -> String {
    policy
        .read_resolved(path)
        .expect_err("a file outside the roots is refused")
}

#[test]
fn a_read_waits_while_every_slot_is_taken() {
    let t = tree();
    let policy = Policy::new(PermissionPolicy::NotesAndCwd, &t.notes, &t.cwd);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    runtime.block_on(async {
        let busy = policy
            .slots
            .clone()
            .acquire_many_owned(MAX_CONCURRENT_READS as u32)
            .await
            .unwrap();
        let mut read = Box::pin(policy.read_bounded(t.cwd.join("seed.txt")));
        let waited = tokio::time::timeout(Duration::from_millis(200), &mut read).await;
        assert!(waited.is_err(), "the read ran with no slot free");

        drop(busy);
        assert_eq!(read.await.unwrap(), "seed");
        assert_eq!(policy.slots.available_permits(), MAX_CONCURRENT_READS);
    });
}

#[test]
fn a_burst_of_reads_all_get_answers_and_free_their_slots() {
    let t = tree();
    let policy = Policy::new(PermissionPolicy::NotesAndCwd, &t.notes, &t.cwd);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    let answers = runtime.block_on(async {
        tokio::time::timeout(
            Duration::from_secs(10),
            futures::future::join_all((0..32).map(|i| {
                let path = match i % 2 {
                    0 => t.cwd.join("seed.txt"),
                    _ => t.outside.join("secret"),
                };
                policy.read_bounded(path)
            })),
        )
        .await
        .expect("a read slot leaked, so the burst never finished")
    });

    assert_eq!(answers.iter().filter(|a| a.is_ok()).count(), 16);
    assert_eq!(answers.iter().filter(|a| a.is_err()).count(), 16);
    assert_eq!(policy.slots.available_permits(), MAX_CONCURRENT_READS);
}

#[test]
fn a_cancelled_read_keeps_its_slot_until_the_disk_read_ends() {
    let t = tree();
    let gauge = Arc::new(ReadGauge::holding(Duration::from_millis(400)));
    let policy = Policy::new(PermissionPolicy::NotesAndCwd, &t.notes, &t.cwd).gauged(gauge.clone());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    runtime.block_on(async {
        let mut read = Box::pin(policy.read_bounded(t.cwd.join("seed.txt")));
        let deadline = Instant::now() + Duration::from_secs(5);
        while gauge.running() == 0 {
            assert!(Instant::now() < deadline, "the read never reached the disk");
            let _ = tokio::time::timeout(Duration::from_millis(5), &mut read).await;
        }
        drop(read);

        assert_eq!(policy.slots.available_permits(), MAX_CONCURRENT_READS - 1);
        let deadline = Instant::now() + Duration::from_secs(5);
        while policy.slots.available_permits() != MAX_CONCURRENT_READS {
            assert!(Instant::now() < deadline, "the slot was never freed");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(gauge.running(), 0);
    });
}
