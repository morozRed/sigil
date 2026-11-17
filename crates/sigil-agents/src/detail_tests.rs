use jiff::Timestamp;

use super::{Detail, Excerpt};
use crate::event::EventKind;

fn at(secs: i64) -> Timestamp {
    Timestamp::from_second(1_793_000_000 + secs).expect("a time")
}

fn prompted(text: &str) -> EventKind {
    EventKind::Prompted {
        prompt: Some(text.into()),
    }
}

fn stopped(reply: Option<&str>) -> EventKind {
    EventKind::TurnDone {
        interrupted: false,
        reply: reply.map(Into::into),
    }
}

#[test]
fn an_excerpt_is_one_bounded_line() {
    let line = |text: &str| Excerpt::new(text).map(|e| e.as_str().to_owned());
    assert_eq!(
        line("  fix\n\nthe\trace\u{7} now "),
        Some("fix the race now".into())
    );
    assert_eq!(line(" \n\t "), None);
    let long = "é".repeat(500);
    let cut = Excerpt::new(&long).expect("text");
    assert_eq!(cut.as_str().chars().count(), Excerpt::MAX);
    assert!(cut.as_str().ends_with('…'));
    assert_eq!(
        Excerpt::title(&long)
            .expect("text")
            .as_str()
            .chars()
            .count(),
        Excerpt::MAX_TITLE
    );
}

#[test]
fn an_excerpt_is_checked_again_when_it_is_read_back() {
    let fixed: Excerpt = serde_json::from_str("\"two\\nlines\"").expect("normalised");
    assert_eq!(fixed.as_str(), "two lines");
    assert!(serde_json::from_str::<Excerpt>("\"  \"").is_err());
    // One bad field in a live file costs that field and not the file.
    let detail: Detail =
        serde_json::from_str(r#"{"title":"  ","prompt":"fix it"}"#).expect("still loads");
    assert_eq!(detail.title, None);
    assert_eq!(detail.prompt.as_ref().map(Excerpt::as_str), Some("fix it"));
}

#[test]
fn each_event_changes_the_detail_by_the_table() {
    let mut detail = Detail::default();
    detail.after(true, &prompted("fix\nthe race"), at(0));
    assert_eq!(
        detail.prompt.as_ref().map(Excerpt::as_str),
        Some("fix the race")
    );
    assert_eq!(detail.turn_started, Some(at(0)));

    let ask = EventKind::NeedsYou {
        ask: Some("Bash: cargo test".into()),
    };
    detail.after(false, &ask, at(1));
    assert_eq!(
        detail.ask.as_ref().map(Excerpt::as_str),
        Some("Bash: cargo test")
    );
    detail.after(false, &EventKind::Resumed, at(2));
    assert_eq!(detail.ask, None);

    detail.after(false, &stopped(Some("All done.")), at(3));
    assert_eq!(
        detail.reply.as_ref().map(Excerpt::as_str),
        Some("All done.")
    );
    // A queued prompt during a turn does not restart it.
    detail.after(false, &prompted("and also this"), at(4));
    assert_eq!(detail.turn_started, Some(at(0)));
    // A new turn does.
    detail.after(true, &prompted("next"), at(9));
    assert_eq!(detail.turn_started, Some(at(9)));
}

#[test]
fn a_field_the_payload_lacks_keeps_its_value() {
    let mut detail = Detail::default();
    detail.after(true, &prompted("first"), at(0));
    detail.after(false, &stopped(Some("answer")), at(1));
    detail.after(true, &EventKind::Prompted { prompt: None }, at(2));
    detail.after(false, &stopped(None), at(3));
    assert_eq!(detail.prompt.as_ref().map(Excerpt::as_str), Some("first"));
    assert_eq!(detail.reply.as_ref().map(Excerpt::as_str), Some("answer"));
}
