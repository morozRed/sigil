use std::io::{Seek, SeekFrom, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Barrier;
use std::time::Duration;

use sigil_core::{Config, Note, Paths, Source, Store};
use tempfile::TempDir;

use crate::{Hit, Index, Query, ReconcileReport, Reset};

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
        ..Query::default()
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
                    ..Query::default()
                };
                index.search(&query).unwrap()
            })
            .collect();
        answers.push(index.recent(50).unwrap());
        answers
    };
    let incremental = answers(&index);
    drop(index);
    let (mut rebuilt, report) = Index::rebuild(&paths).unwrap();
    assert_eq!(report.added, 3);
    assert_eq!(
        rebuilt.reconcile().unwrap(),
        ReconcileReport {
            notes: 3,
            ..Default::default()
        }
    );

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
            ..Query::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].path.clone(), hits[0].id), (path, None));
}

#[test]
fn racing_reconciles_write_each_note_once() {
    let (_dir, paths) = home();
    let inbox = paths.notes.join("inbox");
    std::fs::create_dir_all(&inbox).unwrap();
    let count = 2000;
    for i in 0..count {
        std::fs::write(inbox.join(format!("{i}.md")), format!("racing note {i}\n")).unwrap();
    }
    drop(Index::open(&paths).unwrap());

    let start = Barrier::new(8);
    let reports: Vec<_> = std::thread::scope(|scope| {
        let racers: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    let mut index = Index::open(&paths).unwrap();
                    start.wait();
                    index.reconcile()
                })
            })
            .collect();
        racers.into_iter().map(|r| r.join().unwrap()).collect()
    });

    let reports: Vec<_> = reports.into_iter().map(Result::unwrap).collect();
    let written: usize = reports.iter().map(|r| r.added + r.changed).sum();
    assert_eq!(
        written, count,
        "one racer indexes, the rest find it done: {reports:?}"
    );
    assert!(reports.iter().all(|r| !r.busy && r.notes == count));
    assert_eq!(search(&reconciled(&paths), "racing").len(), 50);
}

#[test]
fn a_reconcile_behind_a_long_write_reads_the_old_snapshot() {
    let (_dir, paths) = home();
    let old = add(&paths, "snapshot note one");
    drop(reconciled(&paths));
    let new = add(&paths, "snapshot note two");
    let writer = rusqlite::Connection::open(Index::file(&paths)).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();

    let mut index = Index::open(&paths).unwrap();
    index.conn.busy_timeout(Duration::from_millis(100)).unwrap();
    let report = index.reconcile().unwrap();
    assert!(report.busy, "{report:?}");
    assert_eq!(search(&index, "snapshot"), std::slice::from_ref(&old));

    drop(writer);
    let report = index.reconcile().unwrap();
    assert_eq!((report.busy, report.added), (false, 1), "{report:?}");
    assert_eq!(search(&index, "two"), [new]);
}

#[test]
fn an_unreadable_folder_is_skipped_by_name() {
    let (_dir, paths) = home();
    let locked = paths.notes.join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::write(locked.join("hidden.md"), "folder note behind a lock\n").unwrap();
    let open = add(&paths, "folder note in the open");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();

    let mut index = Index::open(&paths).unwrap();
    let report = index.reconcile();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();

    let report = report.unwrap();
    let skipped: Vec<&PathBuf> = report.skipped.iter().map(|s| &s.path).collect();
    assert_eq!(skipped, [&locked], "{report:?}");
    assert_eq!(search(&index, "folder"), [open]);
}

#[test]
fn open_or_rebuild_recovers_from_damage_past_the_header() {
    let (_dir, paths) = home();
    for i in 0..300 {
        add(
            &paths,
            &format!("damaged pages note {i} {}", "padding ".repeat(40)),
        );
    }
    drop(reconciled(&paths));
    let file = Index::file(&paths);
    let mut bytes = std::fs::read(&file).unwrap();
    assert!(bytes.len() > 64 * 1024, "{} bytes", bytes.len());
    bytes[4096..].fill(0xA5);
    std::fs::write(&file, bytes).unwrap();
    assert!(
        Index::open(&paths).unwrap().reset().is_none(),
        "the header still reads fine"
    );

    let query = Query {
        terms: "damaged".into(),
        tags: Vec::new(),
        limit: 50,
        ..Query::default()
    };
    let fresh = Index::open_or_rebuild(&paths, |index| index.search(&query)).unwrap();
    assert!(
        matches!(fresh.index.reset(), Some(Reset::Corrupt(_))),
        "{:?}",
        fresh.index.reset()
    );
    assert_eq!(fresh.report.added, 300);
    assert_eq!(fresh.value.len(), 50);
}

#[test]
fn a_rebuild_keeps_the_file_that_open_handles_share() {
    let (_dir, paths) = home();
    add(&paths, "written before the rebuild");
    let mut early = reconciled(&paths);

    drop(Index::rebuild(&paths).unwrap());
    let late_note = add(&paths, "written after the rebuild");
    assert_eq!(early.reconcile().unwrap().added, 1);

    let late = Index::open(&paths).unwrap();
    assert_eq!(search(&late, "after"), [late_note]);
    assert_eq!(search(&late, "written").len(), 2);
}

#[test]
fn racing_repairs_of_one_damage_rebuild_once() {
    let (_dir, paths) = home();
    for i in 0..300 {
        add(
            &paths,
            &format!("racing repair note {i} {}", "padding ".repeat(40)),
        );
    }
    drop(reconciled(&paths));
    let file = Index::file(&paths);
    let mut bytes = std::fs::read(&file).unwrap();
    bytes[4096..].fill(0xA5);
    std::fs::write(&file, bytes).unwrap();

    let query = Query {
        terms: "racing".into(),
        tags: Vec::new(),
        limit: 50,
        ..Query::default()
    };
    let start = Barrier::new(8);
    let results: Vec<_> = std::thread::scope(|scope| {
        let racers: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    Index::open_or_rebuild(&paths, |index| index.search(&query))
                })
            })
            .collect();
        racers.into_iter().map(|r| r.join().unwrap()).collect()
    });

    let fresh: Vec<_> = results.into_iter().map(Result::unwrap).collect();
    assert!(fresh.iter().all(|f| f.value.len() == 50));
    let added: usize = fresh.iter().map(|f| f.report.added).sum();
    assert_eq!(added, 300, "one racer rebuilds, the rest find it repaired");
}

#[test]
fn a_new_file_waits_out_another_process_lock() {
    let (_dir, paths) = home();
    add(&paths, "first open of a new index");
    let holder = rusqlite::Connection::open(Index::file(&paths)).unwrap();
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();

    let opened = std::thread::scope(|scope| {
        let opener = scope.spawn(|| Index::open(&paths).map(|mut index| index.reconcile()));
        std::thread::sleep(Duration::from_millis(300));
        holder.execute_batch("COMMIT").unwrap();
        opener.join().unwrap()
    });
    assert_eq!(opened.unwrap().unwrap().added, 1);
}

fn page_size(paths: &Paths) -> u32 {
    let conn = rusqlite::Connection::open(Index::file(paths)).unwrap();
    conn.pragma_query_value(None, "page_size", |row| row.get(0))
        .unwrap()
}

fn assert_searchable_after_rebuild(paths: &Paths, word: &str, note: &PathBuf) {
    let query = Query {
        terms: word.into(),
        tags: Vec::new(),
        limit: 50,
        ..Query::default()
    };
    let fresh = Index::open_or_rebuild(paths, |index| index.search(&query)).unwrap();
    assert_eq!(
        fresh.value.into_iter().map(|h| h.path).collect::<Vec<_>>(),
        std::slice::from_ref(note)
    );
    drop(fresh.index);
    drop(Index::rebuild(paths).unwrap());
    let index = Index::open(paths).unwrap();
    assert_eq!(search(&index, word), std::slice::from_ref(note));
}

#[test]
fn a_header_with_another_page_size_is_rebuilt() {
    let (_dir, paths) = home();
    let note = add(&paths, "pagesize header survives");
    drop(reconciled(&paths));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .open(Index::file(&paths))
        .unwrap();
    file.seek(SeekFrom::Start(16)).unwrap();
    file.write_all(&[0x20, 0x00]).unwrap();
    drop(file);

    assert_searchable_after_rebuild(&paths, "pagesize", &note);
}

#[test]
fn a_file_with_another_page_size_is_rebuilt_and_keeps_its_page_size() {
    let (_dir, paths) = home();
    let note = add(&paths, "foreign pages survive");
    let conn = rusqlite::Connection::open(Index::file(&paths)).unwrap();
    conn.pragma_update(None, "page_size", 8192).unwrap();
    conn.pragma_update(None, "journal_mode", "wal").unwrap();
    conn.pragma_update(None, "user_version", 1).unwrap();
    conn.execute_batch("CREATE TABLE other (x)").unwrap();
    drop(conn);
    assert_eq!(page_size(&paths), 8192);

    assert_searchable_after_rebuild(&paths, "foreign", &note);
    assert_eq!(page_size(&paths), 8192);
}

#[test]
fn the_wal_shrinks_after_a_rebuild_beside_an_open_reader() {
    let (_dir, paths) = home();
    for i in 0..1500 {
        add(
            &paths,
            &format!("wal size note {i} {}", "padding words ".repeat(120)),
        );
    }
    drop(reconciled(&paths));
    let reader = Index::open(&paths).unwrap();
    drop(Index::rebuild(&paths).unwrap());
    let wal = Index::file(&paths).with_extension("sqlite-wal");
    let after_rebuild = std::fs::metadata(&wal).unwrap().len();
    assert!(after_rebuild > 2 << 20, "{after_rebuild} bytes");

    let mut index = Index::open(&paths).unwrap();
    add(&paths, "wal size one more write");
    index.reconcile().unwrap();
    add(&paths, "wal size second write");
    index.reconcile().unwrap();
    let after_write = std::fs::metadata(&wal).unwrap().len();
    assert!(after_write <= 1 << 20, "{after_write} bytes");
    drop(reader);
}
