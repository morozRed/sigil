use jiff::Zoned;
use jiff::civil::date;
use sigil_core::{Config, Note, NoteKind, Paths, Source, Store};
use sigil_index::Index;

use super::{first_url, header, list};

#[test]
fn the_header_names_today_yesterday_or_the_date() {
    let today = date(2026, 11, 19);
    assert_eq!(header(today, today), "Today");
    assert_eq!(header(date(2026, 11, 18), today), "Yesterday");
    assert_eq!(header(date(2026, 11, 17), today), "Tue 17 Nov");
    assert_eq!(header(date(2025, 12, 29), today), "Mon 29 Dec 2025");
}

fn at(time: &str) -> Zoned {
    format!("{time}[Europe/Berlin]").parse().unwrap()
}

fn note(store: &Store, body: &str, kind: NoteKind, created: &str) {
    let mut note = Note::new(body, Source::Cli);
    note.kind = kind;
    note.created = at(created).timestamp();
    store.commit(&note).unwrap();
}

/// Steps from `from`, or from today, on 19 Nov 2026 at noon, as (header, first line of each row).
fn walk(index: &Index, from: Option<&str>, steps: i32) -> (String, Vec<String>) {
    let from = from.map(at);
    let day = list(
        index,
        from.as_ref(),
        steps,
        &at("2026-11-19T12:00:00+01:00"),
    )
    .unwrap();
    let rows = day.rows.into_iter().map(|row| row.text).collect();
    (day.header, rows)
}

#[test]
fn arrows_step_over_days_without_captures_and_stop_at_today() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().to_owned(), &Config::default());
    paths.ensure().unwrap();
    let store = Store::new(paths.clone());
    note(
        &store,
        "planned the week",
        NoteKind::Scrap,
        "2026-11-12T09:00:00+01:00",
    );
    note(
        &store,
        "a session",
        NoteKind::AgentSession,
        "2026-11-16T10:00:00+01:00",
    );
    note(
        &store,
        "reviewed the parser",
        NoteKind::Scrap,
        "2026-11-18T09:00:00+01:00",
    );
    note(
        &store,
        "fixed the flaky test",
        NoteKind::Scrap,
        "2026-11-18T17:30:00+01:00",
    );
    let mut index = Index::open(&paths).unwrap();
    index.reconcile().unwrap();
    let words = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();

    let recent = list(&index, None, 0, &at("2026-11-19T12:00:00+01:00")).unwrap();
    assert_eq!(recent.header, "Recent");
    assert_eq!(recent.headings.get(&0).unwrap(), "Yesterday");
    assert_eq!(recent.headings.get(&2).unwrap(), "Thu 12 Nov");
    assert_eq!(recent.rows.len(), 3);
    assert_eq!(
        walk(&index, None, -1),
        (
            "Yesterday".to_owned(),
            words(&["fixed the flaky test", "reviewed the parser"])
        )
    );
    assert_eq!(
        walk(&index, None, -2),
        ("Thu 12 Nov".to_owned(), words(&["planned the week"])),
        "the day with only an agent session is skipped"
    );
    assert_eq!(
        walk(&index, None, -5).0,
        "Thu 12 Nov",
        "nothing before the first day"
    );
    let first = Some("2026-11-12T09:00:00+01:00");
    assert_eq!(walk(&index, first, 1).0, "Yesterday");
    assert_eq!(
        walk(&index, first, 2).0,
        "Recent",
        "the latest notes return even when today is empty"
    );
    assert_eq!(walk(&index, first, 5).0, "Recent");
}

#[test]
fn every_day_names_the_newest_note_command_e_can_edit() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().to_owned(), &Config::default());
    paths.ensure().unwrap();
    let store = Store::new(paths.clone());
    note(
        &store,
        "older",
        NoteKind::Scrap,
        "2026-11-16T09:00:00+01:00",
    );
    note(
        &store,
        "hook said",
        NoteKind::HookOutput,
        "2026-11-17T09:00:00+01:00",
    );
    note(
        &store,
        "a later session",
        NoteKind::AgentSession,
        "2026-11-18T09:00:00+01:00",
    );
    let mut index = Index::open(&paths).unwrap();
    index.reconcile().unwrap();

    let day = list(&index, None, 0, &at("2026-11-19T12:00:00+01:00")).unwrap();
    assert_eq!(day.rows.len(), 2);
    let newest = day.newest.expect("a note to edit");
    let body = std::fs::read_to_string(newest).unwrap();
    assert!(
        body.trim_end().ends_with("hook said"),
        "the agent session is newer but not editable"
    );
}

#[test]
fn the_first_web_address_is_found_without_the_punctuation_around_it() {
    for (text, url) in [
        ("see https://example.com/a", "https://example.com/a"),
        ("read http://example.com.", "http://example.com"),
        ("(https://example.com/x), then", "https://example.com/x"),
        ("<https://example.com>;", "https://example.com"),
        ("[docs](https://example.com/d)", "https://example.com/d"),
        ("'https://example.com'\"", "https://example.com"),
        (
            "`https://example.com/q?a=1&b=2`",
            "https://example.com/q?a=1&b=2",
        ),
        (
            "https://en.wikipedia.org/wiki/Rust_(language))",
            "https://en.wikipedia.org/wiki/Rust_(language)",
        ),
        (
            "one\nhttps://first.test https://second.test",
            "https://first.test",
        ),
    ] {
        assert_eq!(first_url(text), Some(url), "{text}");
    }
    for text in [
        "",
        "no address",
        "https://",
        "ftp://example.com",
        "http:// x",
    ] {
        assert_eq!(first_url(text), None, "{text:?}");
    }
}
