use std::os::unix::fs::PermissionsExt;

use super::*;

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("read_dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn replace_swaps_the_whole_file_and_leaves_no_temp() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("draft.md");
    write_atomic(&path, b"first, and longer", Mode::Replace).expect("first");
    write_atomic(&path, b"second", Mode::Replace).expect("second");
    assert_eq!(fs::read(&path).expect("read"), b"second");
    assert_eq!(entries(dir.path()), ["draft.md"]);
}

#[test]
fn create_new_never_replaces() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("note.md");
    write_atomic(&path, b"kept", Mode::CreateNew).expect("first");
    let Err(Error::Io { source, .. }) = write_atomic(&path, b"lost", Mode::CreateNew) else {
        panic!("the second write must fail");
    };
    assert_eq!(source.kind(), ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&path).expect("read"), b"kept");
    assert_eq!(entries(dir.path()), ["note.md"]);
}

#[test]
fn failed_write_names_the_folder_and_leaves_no_temp() {
    let dir = tempfile::tempdir().expect("tempdir");
    let locked = dir.path().join("locked");
    fs::create_dir(&locked).expect("mkdir");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).expect("chmod");
    let result = write_atomic(&locked.join("note.md"), b"x", Mode::CreateNew);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("chmod back");

    let error = result.expect_err("read-only folder").to_string();
    assert!(error.contains(&locked.display().to_string()), "{error}");
    assert!(entries(&locked).is_empty());
}

#[test]
fn create_dir_durable_makes_every_missing_level() {
    let dir = tempfile::tempdir().expect("tempdir");
    let deep = dir.path().join("inbox/2026/11");
    create_dir_durable(&deep).expect("create");
    create_dir_durable(&deep).expect("again");
    assert!(deep.is_dir());
}

/// Runs `jobs` through a writer over a temporary home and returns what it reported.
fn reported(jobs: impl FnOnce(&StoreHandle, &Path)) -> (tempfile::TempDir, Vec<Written>) {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = crate::Paths::new(dir.path().into(), &crate::Config::default());
    paths.ensure().expect("ensure");
    let (send, written) = std::sync::mpsc::channel();
    let handle = StoreHandle::spawn(Store::new(paths), move |report| {
        send.send(report).expect("the test listens")
    })
    .expect("spawn");
    jobs(&handle, dir.path());
    drop(handle);
    (dir, written.try_iter().collect())
}

/// A trash that is a plain folder beside the home.
fn into_folder(to: PathBuf) -> impl FnOnce(&Path) -> io::Result<PathBuf> + Send {
    move |path| fs::rename(path, &to).map(|()| to)
}

#[test]
fn a_trash_runs_after_the_commit_and_edit_before_it_and_a_restore_after_that() {
    let note = Note::new("first", crate::Source::Cli);
    let (dir, written) = reported(|handle, home| {
        let store = Store::new(crate::Paths::new(home.into(), &crate::Config::default()));
        let path = store.commit(&Note::new("probe", crate::Source::Cli));
        let folder = path.expect("probe").parent().expect("month").to_owned();
        let path = folder.join(format!(
            "{}-{}.md",
            note.id.created().strftime("%Y%m%dT%H%M%SZ"),
            note.id.short()
        ));
        let trashed = home.join("trashed.md");
        handle.commit(note.clone());
        handle.edit(Edit {
            path: path.clone(),
            body: "second".into(),
            edited: jiff::Timestamp::now(),
        });
        handle.trash(path.clone(), into_folder(trashed.clone()));
        handle.restore(trashed, path);
    });
    let [
        Written::Committed { path, .. },
        Written::Edited { .. },
        Written::Trashed { from, trashed_to },
        Written::Restored { path: restored },
    ] = &written[..]
    else {
        panic!("{written:?}");
    };
    assert_eq!((from, restored), (path, path));
    assert_eq!(*trashed_to, dir.path().join("trashed.md"));
    assert!(!trashed_to.exists());
    assert!(
        fs::read_to_string(path)
            .expect("read")
            .ends_with("second\n")
    );
}

#[test]
fn a_failed_trash_and_a_restore_onto_a_taken_name_are_reported_and_change_nothing() {
    let (dir, written) = reported(|handle, home| {
        fs::write(home.join("note.md"), "kept").expect("write");
        fs::write(home.join("old.md"), "old").expect("write");
        handle.trash(home.join("note.md"), |_| {
            Err(io::Error::other("the Trash said no"))
        });
        handle.restore(home.join("old.md"), home.join("note.md"));
    });
    let [
        Written::TrashFailed { path, error },
        Written::RestoreFailed {
            to, error: taken, ..
        },
    ] = &written[..]
    else {
        panic!("{written:?}");
    };
    assert_eq!((path, to), (&dir.path().join("note.md"), path));
    assert!(error.to_string().contains("the Trash said no"), "{error}");
    let Error::Io { source, .. } = taken else {
        panic!("{taken}");
    };
    assert_eq!(source.kind(), ErrorKind::AlreadyExists);
    assert_eq!(fs::read(path).expect("read"), b"kept");
    assert!(dir.path().join("old.md").exists());
}

#[test]
fn a_restore_makes_the_missing_folder_again() {
    let (dir, written) = reported(|handle, home| {
        fs::write(home.join("old.md"), "old").expect("write");
        handle.restore(home.join("old.md"), home.join("notes/gone/note.md"));
    });
    assert!(
        matches!(written[..], [Written::Restored { .. }]),
        "{written:?}"
    );
    let back = dir.path().join("notes/gone/note.md");
    assert_eq!(fs::read(back).expect("read"), b"old");
}
