use super::*;

#[test]
fn the_brief_reads_sections_in_display_order() {
    let body = "## Next\n- Finish the tests\n\n## Shipped\n- Fixed the race\n- Updated docs\n## Waiting\nReview";
    assert_eq!(
        sections(body),
        ["Fixed the race Updated docs", "Review", "Finish the tests"]
    );
}

#[test]
fn the_read_marker_survives_a_reload() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().to_owned(), &sigil_core::Config::default());
    paths.ensure().unwrap();
    let id = NoteId::generate();
    mark_read(&paths, id).unwrap();
    assert_eq!(load(&paths).read, Some(id));
}

#[test]
fn a_nonregular_read_marker_does_not_stall_the_snapshot() {
    use std::os::unix::ffi::OsStrExt as _;

    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().to_owned(), &sigil_core::Config::default());
    paths.ensure().unwrap();
    let fifo = std::ffi::CString::new(read_file(&paths).as_os_str().as_bytes()).unwrap();
    // SAFETY: fifo is a valid path in the isolated state folder.
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
    let (done, snapshot) = std::sync::mpsc::channel();
    let read = std::thread::spawn(move || done.send(load(&paths)).unwrap());
    assert_eq!(
        snapshot
            .recv_timeout(std::time::Duration::from_secs(2))
            .expect("a Brief snapshot must not block on a FIFO")
            .read,
        None
    );
    read.join().unwrap();
}
