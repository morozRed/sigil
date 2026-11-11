use std::path::PathBuf;

use sigil_core::{Config, Note, Paths, Source, Store};
use tempfile::TempDir;

use crate::{Hit, Index, Query, Reset};

fn home() -> (TempDir, Paths) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().to_owned(), &Config::default());
    paths.ensure().unwrap();
    (dir, paths)
}

fn add(paths: &Paths, body: &str) -> PathBuf {
    Store::new(paths.clone())
        .commit(&Note::new(body, Source::Cli))
        .unwrap()
}

fn search(index: &Index, terms: &str) -> Vec<PathBuf> {
    let query = Query {
        terms: terms.into(),
        tags: Vec::new(),
        limit: 50,
    };
    index
        .search(&query)
        .unwrap()
        .into_iter()
        .map(|hit| hit.path)
        .collect()
}

fn reconciled(paths: &Paths) -> Index {
    let mut index = Index::open(paths).unwrap();
    index.reconcile().unwrap();
    index
}

#[test]
fn external_edit_is_picked_up() {
    let (_dir, paths) = home();
    let note = add(&paths, "notes on caching the router");
    assert_eq!(
        search(&reconciled(&paths), "caching"),
        std::slice::from_ref(&note)
    );

    let text = std::fs::read_to_string(&note).unwrap();
    std::fs::write(&note, text.replace("caching", "hashing")).unwrap();

    let mut index = Index::open(&paths).unwrap();
    let report = index.reconcile().unwrap();
    assert_eq!((report.changed, report.added), (1, 0), "{report:?}");
    assert_eq!(search(&index, "hashing"), [note]);
    assert_eq!(search(&index, "caching"), Vec::<PathBuf>::new());
}

#[test]
fn deleted_file_leaves_index() {
    let (_dir, paths) = home();
    let kept = add(&paths, "keep this layout note");
    let gone = add(&paths, "delete this layout note");
    assert_eq!(search(&reconciled(&paths), "layout").len(), 2);

    std::fs::remove_file(&gone).unwrap();

    let mut index = Index::open(&paths).unwrap();
    assert_eq!(index.reconcile().unwrap().removed, 1);
    assert_eq!(search(&index, "layout"), [kept]);
    assert_eq!(search(&index, "delete"), Vec::<PathBuf>::new());
}

#[test]
fn rebuild_equals_incremental() {
    let (_dir, paths) = home();
    let mut index = Index::open(&paths).unwrap();
    add(&paths, "first scroll note");
    index.reconcile().unwrap();
    let edited = add(&paths, "second scroll note");
    let deleted = add(&paths, "third scroll note");
    index.reconcile().unwrap();
    let text = std::fs::read_to_string(&edited).unwrap();
    std::fs::write(&edited, text.replace("second", "renamed")).unwrap();
    std::fs::remove_file(&deleted).unwrap();
    let mut tagged = Note::new("fourth scroll note", Source::Cli);
    tagged.tags = vec!["perf".parse().unwrap()];
    Store::new(paths.clone()).commit(&tagged).unwrap();
    index.reconcile().unwrap();

    let answers = |index: &Index| -> Vec<Vec<Hit>> {
        let mut answers: Vec<Vec<Hit>> = ["scroll", "second", "renamed", "third", "perf"]
            .into_iter()
            .map(|terms| {
                let query = Query {
                    terms: terms.into(),
                    tags: Vec::new(),
                    limit: 50,
                };
                index.search(&query).unwrap()
            })
            .collect();
        answers.push(index.recent(50).unwrap());
        answers
    };
    let incremental = answers(&index);
    drop(index);
    let mut rebuilt = Index::rebuild(&paths).unwrap();
    assert_eq!(rebuilt.reconcile().unwrap().added, 3);

    assert_eq!(incremental[0].len(), 3, "{incremental:?}");
    assert_eq!(answers(&rebuilt), incremental);
}

#[test]
fn corrupt_index_file_rebuilds() {
    let (_dir, paths) = home();
    let note = add(&paths, "survives a broken index");
    drop(reconciled(&paths));

    std::fs::write(Index::file(&paths), "not a database ".repeat(400)).unwrap();

    let mut index = Index::open(&paths).unwrap();
    assert!(
        matches!(index.reset(), Some(Reset::Corrupt(_))),
        "{:?}",
        index.reset()
    );
    index.reconcile().unwrap();
    assert_eq!(search(&index, "broken"), std::slice::from_ref(&note));
    assert!(note.exists());
}

#[test]
fn stale_schema_version_rebuilds() {
    let (_dir, paths) = home();
    let note = add(&paths, "outlives a schema change");
    drop(reconciled(&paths));
    let conn = rusqlite::Connection::open(Index::file(&paths)).unwrap();
    conn.pragma_update(None, "user_version", 99).unwrap();
    drop(conn);

    let mut index = Index::open(&paths).unwrap();
    assert_eq!(index.reset(), Some(&Reset::Version { found: 99 }));
    index.reconcile().unwrap();
    assert_eq!(search(&index, "schema"), [note]);
}

#[test]
fn a_note_with_broken_frontmatter_is_still_found() {
    let (_dir, paths) = home();
    let path = paths.notes.join("hand/written.md");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "---\nid: [unclosed\n---\nkeyboard shortcuts\n").unwrap();

    let index = reconciled(&paths);
    let hits = index
        .search(&Query {
            terms: "keyboard".into(),
            tags: Vec::new(),
            limit: 5,
        })
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].path.clone(), hits[0].id), (path, None));
}
