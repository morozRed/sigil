use ulid::Ulid;

use super::*;

#[test]
fn source_round_trips_through_its_string() {
    for text in [
        "panel",
        "cli",
        "hook:daily-note",
        "agent:claude:4f1c-a2",
        "ingest:claude-code:sess:with:colons",
        "ingest:codex:abc",
    ] {
        let source: Source = text.parse().unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(source.to_string(), text);
    }
    for bad in [
        "",
        "web",
        "hook:",
        "hook:a/b",
        "agent:claude",
        "ingest:cursor:x",
    ] {
        assert!(bad.parse::<Source>().is_err(), "{bad:?} parsed");
    }
}

#[test]
fn id_carries_its_second_and_random_tail() {
    let ms = 1_762_681_272_345;
    let id = NoteId::from_ulid(Ulid::from_parts(ms, 0xABCDEF)).expect("in range");
    assert_eq!(id.created().to_string(), "2025-11-09T09:41:12Z");
    assert_eq!(id.short(), id.to_string()[20..]);
    assert_eq!(id.short().len(), 6);
    assert_eq!(id.to_string().parse::<NoteId>(), Ok(id));
    assert!(NoteId::from_ulid(Ulid::max()).is_err(), "past year 9999");
}

#[test]
fn tags_drop_the_hash_and_refuse_spaces() {
    assert_eq!("#perf".parse::<Tag>().map(String::from), Ok("perf".into()));
    assert_eq!(
        "area/router".parse::<Tag>().map(String::from),
        Ok("area/router".into())
    );
    for bad in ["", "#", "two words", "a,b"] {
        assert!(bad.parse::<Tag>().is_err(), "{bad:?} parsed");
    }
}

#[test]
fn draft_becomes_a_panel_note_with_its_context() {
    let mut draft = Draft::new("want to bench");
    draft.context = Some(CaptureContext {
        app: "TextEdit".into(),
        bundle_id: "com.apple.TextEdit".into(),
        ..CaptureContext::default()
    });
    let id = NoteId::generate();
    let note = draft.clone().into_note(id);
    assert_eq!(note.id, id);
    assert_eq!(note.body, "want to bench");
    assert_eq!(note.source, Source::Panel);
    assert_eq!(note.kind, NoteKind::Scrap);
    assert_eq!(note.context, draft.context);
    assert_eq!(note.created, note.id.created());
}
