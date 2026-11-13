use sigil_core::NoteId;

use super::url::{Rejected, Url, open_link, parse, preview};

const ID: &str = "01J8ZQ3K5V7M2N4P6R8T0W1XYZ";

fn id() -> NoteId {
    ID.parse().expect("a ULID")
}

#[test]
fn parses_summon_and_quit() {
    assert_eq!(parse("sigil://summon"), Ok(Url::Summon));
    assert_eq!(parse("sigil://summon/"), Ok(Url::Summon));
    assert_eq!(parse("SIGIL://Quit"), Ok(Url::Quit));
    assert_eq!(parse("sigil://summon#top"), Ok(Url::Summon));
}

#[test]
fn parses_open_with_id() {
    assert_eq!(
        parse(&format!("sigil://open?note={ID}")),
        Ok(Url::Open(id()))
    );
    assert_eq!(parse(&open_link(id())), Ok(Url::Open(id())));
}

#[test]
fn rejects_unknown_host() {
    assert_eq!(
        parse("sigil://summary"),
        Err(Rejected::Host("summary".into()))
    );
    assert_eq!(parse("sigil://"), Err(Rejected::Host(String::new())));
    assert_eq!(
        parse("sigil://summon.evil"),
        Err(Rejected::Host("summon.evil".into()))
    );
    assert_eq!(
        parse("sigil://open/x?note=1"),
        Err(Rejected::Host("open/x".into()))
    );
    assert_eq!(parse("https://summon"), Err(Rejected::Scheme));
    assert_eq!(parse("summon"), Err(Rejected::Scheme));
}

#[test]
fn brief_links_take_no_query() {
    assert_eq!(parse("sigil://brief"), Ok(Url::Brief));
    assert_eq!(
        parse("sigil://brief?note=unexpected"),
        Err(Rejected::Query {
            host: "brief",
            query: "note=unexpected".into(),
        })
    );
}

#[test]
fn rejects_path_traversal_in_id() {
    for bad in [
        "../../etc/passwd",
        "..%2F..%2Fetc%2Fpasswd",
        &format!("{ID}/../x"),
        &format!("%30{}", &ID[1..]),
        "",
    ] {
        let rejected = parse(&format!("sigil://open?note={bad}"));
        assert_eq!(rejected, Err(Rejected::Note(bad.to_owned())), "{bad}");
    }
}

#[test]
fn open_needs_exactly_one_note_parameter() {
    for query in [
        "",
        "id=x",
        &format!("note={ID}&note={ID}"),
        &format!("x=1&note={ID}"),
    ] {
        let url = format!("sigil://open?{query}");
        assert!(
            matches!(parse(&url), Err(Rejected::Query { .. } | Rejected::Note(_))),
            "{url}"
        );
    }
}

#[test]
fn summon_and_quit_take_no_query() {
    assert!(matches!(
        parse("sigil://quit?now=1"),
        Err(Rejected::Query { host: "quit", .. })
    ));
    assert!(matches!(
        parse("sigil://summon?x"),
        Err(Rejected::Query { host: "summon", .. })
    ));
}

#[test]
fn a_rejection_names_the_id() {
    let message = parse("sigil://open?note=../../etc/passwd")
        .unwrap_err()
        .to_string();
    assert!(message.contains("../../etc/passwd"), "{message}");
}

#[test]
fn a_link_over_the_limit_is_refused_and_never_echoed_whole() {
    let huge = format!("sigil://open?note={}", "A".repeat(5000));
    let rejected = parse(&huge).expect_err("oversized");
    assert_eq!(rejected, Rejected::TooLong(huge.len()));
    assert!(rejected.to_string().len() < 100, "{rejected}");

    let within = format!("sigil://open?note={}", "A".repeat(1500));
    let shown = parse(&within).expect_err("not a ULID").to_string();
    assert!(shown.len() < 200, "{} bytes", shown.len());
}

#[test]
fn a_link_of_exactly_the_limit_is_parsed_and_one_byte_more_is_refused() {
    let prefix = "sigil://summon#";
    let at_limit = format!("{prefix}{}", "A".repeat(2048 - prefix.len()));
    assert_eq!(at_limit.len(), 2048);
    assert_eq!(parse(&at_limit), Ok(Url::Summon));

    let over = format!("{at_limit}A");
    assert_eq!(parse(&over), Err(Rejected::TooLong(2049)));
}

#[test]
fn a_preview_keeps_a_short_link_and_clips_a_long_one_on_a_char_boundary() {
    assert_eq!(preview("sigil://summon"), "\"sigil://summon\"");

    let prefix = "sigil://summon?";
    let long = format!("{prefix}{}", "é".repeat(100));
    assert!(
        !long.is_char_boundary(120),
        "offset 120 must fall inside a character"
    );
    let shown = preview(&long);
    let kept = format!("{prefix}{}", "é".repeat(52));
    assert_eq!(shown, format!("{kept:?}... (215 bytes)"));
}
