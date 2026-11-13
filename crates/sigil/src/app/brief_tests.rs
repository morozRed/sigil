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
