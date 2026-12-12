use std::path::PathBuf;

use jiff::{Timestamp, Zoned};
use sigil_core::{Config, Note, NoteId, NoteKind, Paths, Source, Store, Tag};
use tempfile::TempDir;

use crate::search::day_start;
use crate::{Hit, Index, Query, Toward};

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
        ..Query::default()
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
fn captures_in_one_second_sort_by_the_timestamp_in_their_ids() {
    let (_dir, paths) = home();
    let older = "01KB000000ZZZZZZZZZZZZZZZZ".parse().unwrap();
    let newer = "01KB0000010000000000000000".parse().unwrap();
    let older = Note::with_id(older, "same words", Source::Cli);
    let newer = Note::with_id(newer, "same words", Source::Cli);
    assert_eq!(older.created, newer.created);
    let older = commit(&paths, &older);
    let newer = commit(&paths, &newer);
    let index = index(&paths);
    assert_eq!(find(&index, "", &[]), [newer.clone(), older.clone()]);
    assert_eq!(find(&index, "same words", &[]), [newer, older]);
}

fn created_at(paths: &Paths, body: &str, created: &str) -> PathBuf {
    let mut note = Note::new(body, Source::Cli);
    note.created = created.parse().unwrap();
    commit(paths, &note)
}

fn paths_of(hits: Vec<Hit>) -> Vec<PathBuf> {
    hits.into_iter().map(|hit| hit.path).collect()
}

/// Chicago falls back from CDT (-05:00) to CST (-06:00) at 02:00 on 1 Nov 2026, so that day
/// starts at an offset its evening no longer has.
#[test]
fn since_spans_local_midnight() {
    let (_dir, paths) = home();
    created_at(
        &paths,
        "late on the last of October",
        "2026-10-31T23:59:00-05:00",
    );
    let id: NoteId = "01JC8K0000000000000000TEST".parse().unwrap();
    let after = paths.notes.join("inbox/hand-written.md");
    std::fs::write(
        &after,
        format!(
            "---\nschema: 1\nid: {id}\ncreated: 2026-11-01T00:01:00-05:00\nkind: scrap\nsource: cli\n---\njust after midnight\n"
        ),
    )
    .unwrap();
    let repeated = created_at(&paths, "in the repeated hour", "2026-11-01T01:30:00-06:00");
    let index = index(&paths);

    let now: Zoned = "2026-11-01T23:30:00-06:00[America/Chicago]"
        .parse()
        .unwrap();
    assert_eq!(
        day_start(&now),
        "2026-11-01T05:00:00Z".parse::<Timestamp>().unwrap()
    );
    let today = paths_of(index.since(day_start(&now)).unwrap());
    assert_eq!(today, [repeated, after]);
    assert_eq!(index.recent(10).unwrap().len(), 3);
}

/// Santiago springs forward from 00:00 to 01:00 on 6 Sep 2026, so that day has no midnight.
#[test]
fn a_day_without_midnight_starts_at_one() {
    let (_dir, paths) = home();
    created_at(
        &paths,
        "last minute of the fifth",
        "2026-09-05T23:59:30-04:00",
    );
    let first = created_at(
        &paths,
        "first minute of the sixth",
        "2026-09-06T01:00:30-03:00",
    );
    let index = index(&paths);

    let now: Zoned = "2026-09-06T12:00:00-03:00[America/Santiago]"
        .parse()
        .unwrap();
    assert_eq!(
        day_start(&now),
        "2026-09-06T04:00:00Z".parse::<Timestamp>().unwrap()
    );
    assert_eq!(paths_of(index.since(day_start(&now)).unwrap()), [first]);
}

fn kiritimati(at: &str) -> Zoned {
    format!("{at}[Pacific/Kiritimati]").parse().unwrap()
}

/// Kiritimati is 14 hours ahead of UTC, so its day never starts at UTC midnight: a note just
/// after its midnight was written on the UTC day before.
#[test]
fn a_day_lists_the_notes_of_that_day_in_its_zone() {
    let (_dir, paths) = home();
    created_at(&paths, "late on the sixteenth", "2026-11-16T23:30:00+14:00");
    let early = created_at(&paths, "just after midnight", "2026-11-17T00:10:00+14:00");
    let late = created_at(&paths, "last thing that day", "2026-11-17T23:50:00+14:00");
    created_at(
        &paths,
        "early on the eighteenth",
        "2026-11-18T00:05:00+14:00",
    );
    let index = index(&paths);

    let day = kiritimati("2026-11-17T12:00:00+14:00");
    assert_eq!(paths_of(index.day(&day, &[]).unwrap()), [late, early]);
    let empty = kiritimati("2026-11-20T12:00:00+14:00");
    assert!(index.day(&empty, &[]).unwrap().is_empty());
}

#[test]
fn day_beside_skips_days_without_notes_of_the_kinds_asked_for() {
    let (_dir, paths) = home();
    created_at(&paths, "first day", "2026-11-10T09:00:00+14:00");
    let mut session = Note::new("an agent session", Source::Cli);
    session.kind = NoteKind::AgentSession;
    session.created = "2026-11-14T09:00:00+14:00".parse().unwrap();
    commit(&paths, &session);
    created_at(&paths, "middle day", "2026-11-17T23:50:00+14:00");
    created_at(&paths, "last day", "2026-11-19T00:05:00+14:00");
    let index = index(&paths);
    let beside = |at: &str, toward, kinds: &[NoteKind]| {
        index
            .day_beside(&kiritimati(at), toward, kinds)
            .unwrap()
            .map(|day| {
                (
                    day.date().to_string(),
                    day.time_zone().iana_name().map(str::to_owned),
                )
            })
    };
    let on = |date: &str| Some((date.to_owned(), Some("Pacific/Kiritimati".to_owned())));
    let captured = [NoteKind::Scrap];

    let from = "2026-11-17T08:00:00+14:00";
    assert_eq!(beside(from, Toward::Earlier, &captured), on("2026-11-10"));
    assert_eq!(beside(from, Toward::Earlier, &[]), on("2026-11-14"));
    assert_eq!(beside(from, Toward::Later, &captured), on("2026-11-19"));
    let empty_day = "2026-11-12T08:00:00+14:00";
    assert_eq!(
        beside(empty_day, Toward::Later, &captured),
        on("2026-11-17")
    );
    assert_eq!(
        beside("2026-11-10T20:00:00+14:00", Toward::Earlier, &captured),
        None
    );
    assert_eq!(
        beside("2026-11-19T20:00:00+14:00", Toward::Later, &captured),
        None
    );
}

#[test]
fn hits_carry_source_first_line_and_mtime() {
    let (_dir, paths) = home();
    let source: Source = "ingest:claude-code:4f1c-session".parse().unwrap();
    let body = "\n  Fixed the router race,   then   checked\tthe bench\nsecond line\n";
    let path = commit(&paths, &Note::new(body, source.clone()));
    let index = index(&paths);

    let hits = index.recent(5).unwrap();
    let [hit] = hits.as_slice() else {
        panic!("{hits:?}")
    };
    assert_eq!(hit.source.as_ref(), Some(&source));
    assert_eq!(
        hit.first_line,
        "  Fixed the router race,   then   checked\tthe bench"
    );
    assert_eq!(
        hit.snippet,
        "Fixed the router race, then checked the bench second line"
    );
    let mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(hit.modified, Timestamp::try_from(mtime).unwrap());
    let json: serde_json::Value = serde_json::from_str(&crate::json(&hits)).unwrap();
    for key in ["source", "first_line", "modified", "snippet"] {
        assert!(json[0].get(key).is_some(), "{key} missing from {json}");
    }
}

#[test]
fn cwd_and_branch_are_searchable() {
    let (_dir, paths) = home();
    let mut note = Note::new("session ended", Source::Cli);
    note.kind = NoteKind::AgentSession;
    note.extra
        .insert("cwd".into(), "/Users/me/sources/rune".into());
    note.extra.insert("branch".into(), "sg-07-agents".into());
    let session = commit(&paths, &note);
    add(&paths, "a session about something else");
    let index = index(&paths);

    assert_eq!(find(&index, "rune", &[]), std::slice::from_ref(&session));
    assert_eq!(find(&index, "sg-07", &[]), std::slice::from_ref(&session));
    assert_eq!(find(&index, "agents session", &[]), [session]);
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
            ..Query::default()
        };
        assert!(index.search(&query).is_ok(), "{terms:?} failed");
    }
    assert_eq!(find(&index, "\"bench", &[]), std::slice::from_ref(&note));
    assert_eq!(find(&index, "NEAR(", &[]), std::slice::from_ref(&note));
    assert_eq!(find(&index, "star* -", &[]), [note]);
    assert_eq!(find(&index, "-", &[]), Vec::<PathBuf>::new());
}

#[test]
fn kind_and_time_filters_narrow_search_and_listing() {
    let (_dir, paths) = home();
    let early = created_at(&paths, "deploy the relay", "2026-11-01T09:00:00Z");
    let late = created_at(&paths, "deploy the panel", "2026-11-03T09:00:00Z");
    let mut session = Note::new("deploy session notes", Source::Cli);
    session.kind = NoteKind::AgentSession;
    session.created = "2026-11-02T09:00:00Z".parse().unwrap();
    let session = commit(&paths, &session);
    let index = index(&paths);
    let run = |terms: &str, kinds: &[NoteKind], since: Option<&str>, until: Option<&str>| {
        let query = Query {
            terms: terms.into(),
            kinds: kinds.to_vec(),
            since: since.map(|t| t.parse().unwrap()),
            until: until.map(|t| t.parse().unwrap()),
            limit: 50,
            ..Query::default()
        };
        paths_of(index.search(&query).unwrap())
    };

    for terms in ["deploy", ""] {
        assert_eq!(
            run(terms, &[NoteKind::Scrap], None, None),
            [late.clone(), early.clone()],
            "{terms:?}"
        );
        assert_eq!(
            run(terms, &[NoteKind::AgentSession], None, None),
            std::slice::from_ref(&session)
        );
        assert_eq!(
            run(terms, &[], Some("2026-11-02T09:00:00Z"), None),
            [late.clone(), session.clone()],
            "since is inclusive"
        );
        assert_eq!(
            run(terms, &[], None, Some("2026-11-02T09:00:00Z")),
            std::slice::from_ref(&early),
            "until is exclusive"
        );
        assert_eq!(
            run(
                terms,
                &[NoteKind::Scrap, NoteKind::AgentSession],
                Some("2026-11-02T00:00:00Z"),
                Some("2026-11-04T00:00:00Z")
            ),
            [late.clone(), session.clone()]
        );
    }
}

#[test]
fn captures_track_edits_only_when_they_have_arrived() {
    let (_dir, paths) = home();
    let mut note = Note::new("one line", Source::Panel);
    let at = note.created;
    let edit = at.checked_add(jiff::SignedDuration::from_secs(60)).unwrap();
    note.extra.insert("edited".into(), edit.to_string().into());
    commit(&paths, &note);
    let index = index(&paths);
    assert_eq!(index.captures(at).unwrap()[0].stamp, at);
    assert_eq!(index.captures(edit).unwrap()[0].stamp, edit);
}
