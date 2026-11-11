use std::path::PathBuf;

use jiff::Timestamp;
use sigil_core::{Config, Note, NoteId, Paths, Source, Store, Tag};
use tempfile::TempDir;

use crate::{Index, Query};

fn home() -> (TempDir, Paths) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().to_owned(), &Config::default());
    paths.ensure().unwrap();
    (dir, paths)
}

fn commit(paths: &Paths, note: &Note) -> PathBuf {
    Store::new(paths.clone()).commit(note).unwrap()
}

fn add(paths: &Paths, body: &str) -> PathBuf {
    commit(paths, &Note::new(body, Source::Cli))
}

fn tagged(paths: &Paths, body: &str, tag: &str) -> PathBuf {
    let mut note = Note::new(body, Source::Cli);
    note.tags = vec![tag.parse().unwrap()];
    commit(paths, &note)
}

fn index(paths: &Paths) -> Index {
    let mut index = Index::open(paths).unwrap();
    index.reconcile().unwrap();
    index
}

fn find(index: &Index, terms: &str, tags: &[&str]) -> Vec<PathBuf> {
    let query = Query {
        terms: terms.into(),
        tags: tags.iter().map(|t| t.parse::<Tag>().unwrap()).collect(),
        limit: 50,
    };
    index
        .search(&query)
        .unwrap()
        .into_iter()
        .map(|hit| hit.path)
        .collect()
}

#[test]
fn prefix_match() {
    let (_dir, paths) = home();
    let wanted = add(&paths, "want to benchmark virtual_rows tomorrow");
    add(&paths, "an unrelated line about the router");
    let index = index(&paths);

    assert_eq!(find(&index, "bench", &[]), std::slice::from_ref(&wanted));
    assert_eq!(find(&index, "virt", &[]), std::slice::from_ref(&wanted));
    assert_eq!(find(&index, "virtual_rows tom", &[]), [wanted]);
    assert_eq!(find(&index, "benchmarks", &[]), Vec::<PathBuf>::new());
}

#[test]
fn tag_filter() {
    let (_dir, paths) = home();
    let perf = tagged(&paths, "profile the frame loop", "perf");
    tagged(&paths, "profile the hook runner", "hooks");
    add(&paths, "profile nothing in particular");
    let index = index(&paths);

    assert_eq!(find(&index, "profile", &[]).len(), 3);
    assert_eq!(
        find(&index, "profile", &["perf"]),
        std::slice::from_ref(&perf)
    );
    assert_eq!(find(&index, "", &["#Perf"]), [perf]);
    assert_eq!(
        find(&index, "profile", &["perf", "hooks"]),
        Vec::<PathBuf>::new()
    );
}

#[test]
fn ties_break_by_recency() {
    let (_dir, paths) = home();
    let mut newer = Note::new("same words in both notes", Source::Cli);
    newer.created = "2026-11-10T12:00:00Z".parse().unwrap();
    let mut older = Note::new("same words in both notes", Source::Cli);
    older.created = "2026-11-01T12:00:00Z".parse().unwrap();
    let newer = commit(&paths, &newer);
    let older = commit(&paths, &older);
    let index = index(&paths);

    assert_eq!(find(&index, "same words", &[]), [newer, older]);
}

#[test]
fn since_spans_local_midnight() {
    let (_dir, paths) = home();
    let mut before = Note::new("late on the tenth", Source::Cli);
    before.created = "2026-11-10T23:59:00-06:00".parse().unwrap();
    commit(&paths, &before);
    let id: NoteId = "01JC8K0000000000000000TEST".parse().unwrap();
    let after = paths.notes.join("inbox/hand-written.md");
    std::fs::write(
        &after,
        format!(
            "---\nschema: 1\nid: {id}\ncreated: 2026-11-11T00:01:00-06:00\nkind: scrap\nsource: cli\n---\njust after midnight\n"
        ),
    )
    .unwrap();
    let index = index(&paths);

    let midnight: Timestamp = "2026-11-11T00:00:00-06:00".parse().unwrap();
    let today: Vec<PathBuf> = index
        .since(midnight)
        .unwrap()
        .into_iter()
        .map(|hit| hit.path)
        .collect();
    assert_eq!(today, [after]);
    assert_eq!(index.recent(10).unwrap().len(), 2);
}

#[test]
fn query_syntax_is_matched_as_text() {
    let (_dir, paths) = home();
    let note = add(&paths, "NEAR the \"quoted\" bench - star*");
    let index = index(&paths);

    for terms in [
        "\"",
        "*",
        "NEAR(",
        "-",
        "AND",
        "a OR",
        "^x",
        "NEAR(bench",
        "{bench}",
    ] {
        let query = Query {
            terms: terms.into(),
            tags: Vec::new(),
            limit: 5,
        };
        assert!(index.search(&query).is_ok(), "{terms:?} failed");
    }
    assert_eq!(find(&index, "\"bench", &[]), std::slice::from_ref(&note));
    assert_eq!(find(&index, "NEAR(", &[]), std::slice::from_ref(&note));
    assert_eq!(find(&index, "star* -", &[]), [note]);
    assert_eq!(find(&index, "-", &[]), Vec::<PathBuf>::new());
}
