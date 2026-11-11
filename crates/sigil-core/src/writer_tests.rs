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
