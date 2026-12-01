use std::path::Path;

use serde_yaml_ng::Value;

use super::*;
use crate::note::{CaptureContext, Draft, Intent, Note, Source};

const PATH: &str = "/home/notes/inbox/2026/11/20261109T094112Z-00ABCD.md";

const HAND_EDITED: &str = "---
id: 01KA0000000000000000ABCDEF
created: 2026-11-09T09:41:12Z
kind: scrap
mood: tired
source: cli
links:
  - https://example.com/a
  - nested: { deep: [1, 2] }
---
fixed auth token refresh race
";

fn parse_note(text: &str) -> Note {
    match parse(Path::new(PATH), text).expect("parses") {
        Parsed::Note(note) => *note,
        other => panic!("expected a schema 1 note, got {other:?}"),
    }
}

fn keys(map: &Mapping) -> Vec<&str> {
    map.keys()
        .map(|k| k.as_str().expect("string key"))
        .collect()
}

#[test]
fn round_trips_unknown_keys() {
    let note = parse_note(HAND_EDITED);
    assert_eq!(keys(&note.extra), ["mood", "links"]);

    let rendered = render(&note);
    assert!(rendered.contains("\nmood: tired\n"), "{rendered}");
    let again = parse_note(&rendered);
    assert_eq!(again.extra, note.extra);
    assert_eq!(again, note);
}

#[test]
fn writes_schema_1() {
    let rendered = render(&Note::new("hello", Source::Cli));
    assert!(
        rendered.starts_with("---\nschema: 1\nid: "),
        "schema is the first key: {rendered}"
    );
    for key in ["created", "kind", "source"] {
        assert!(
            rendered.contains(&format!("\n{key}: ")),
            "{key}: {rendered}"
        );
    }
    assert!(rendered.ends_with("---\nhello"));
}

#[test]
fn missing_schema_reads_as_1() {
    let without = parse_note(HAND_EDITED);
    let with = parse_note(&HAND_EDITED.replacen("---\n", "---\nschema: 1\n", 1));
    assert_eq!(without, with);
    assert!(render(&without).starts_with("---\nschema: 1\n"));
}

#[test]
fn higher_schema_is_read_only() {
    let text = "---\nschema: 2\nid: something-new\nshape: unknown\n---\nbody\n";
    let parsed = parse(Path::new(PATH), text).expect("a newer note still reads");
    let Parsed::Newer {
        schema,
        frontmatter,
        body,
    } = &parsed
    else {
        panic!("a schema 2 note must not become a writable Note: {parsed:?}");
    };
    assert_eq!(*schema, 2);
    assert_eq!(frontmatter.get("shape"), Some(&Value::from("unknown")));
    assert_eq!(body, "body\n");

    let warning = parsed.warning(Path::new(PATH)).expect("a warning");
    assert!(warning.contains(PATH), "{warning}");
    assert!(warning.contains("schema 2"), "{warning}");
}

#[test]
fn rejects_missing_id_with_path_in_error() {
    let text = HAND_EDITED.replace("id: 01KA0000000000000000ABCDEF\n", "");
    let error = parse(Path::new(PATH), &text)
        .expect_err("no id")
        .to_string();
    assert!(error.contains(PATH), "{error}");
    assert!(error.contains("`id`"), "{error}");
}

#[test]
fn body_with_triple_dash_survives() {
    let mut note = Note::new(
        "---\ntitle: not frontmatter\n---\r\n\r\n---\nend with no newline",
        Source::Cli,
    );
    note.extra
        .insert("quote".into(), "a line\n---\nanother".into());
    let again = parse_note(&render(&note));
    assert_eq!(again.body, note.body);
    assert_eq!(again, note);
}

#[test]
fn file_without_frontmatter_reads_bare_with_a_warning() {
    let text = "# Groceries\n\n---\n\neggs\n";
    let parsed = parse(Path::new(PATH), text).expect("bare notes read");
    assert_eq!(
        parsed,
        Parsed::Bare {
            body: text.to_owned()
        }
    );
    let warning = parsed.warning(Path::new(PATH)).expect("a warning");
    assert!(warning.contains(PATH), "{warning}");
}

#[test]
fn unclosed_frontmatter_is_an_error() {
    let error = parse(Path::new(PATH), "---\nid: x\nbody")
        .expect_err("never closes")
        .to_string();
    assert!(error.contains("never closes"), "{error}");
}

#[test]
fn a_draft_and_a_pending_commit_round_trip() {
    let mut draft = Draft::new("half a thought\n---\nstill typing");
    draft.revision = 7;
    draft.intent = Some(Intent::Todo);
    draft.tags = vec!["perf".parse().expect("a tag")];
    draft.context = Some(CaptureContext {
        app: "Safari".into(),
        bundle_id: "com.apple.Safari".into(),
        ..CaptureContext::default()
    });
    for note in [None, Some(NoteId::generate())] {
        let again =
            parse_draft(Path::new("draft.md"), &render_draft(&draft, note)).expect("parses");
        assert_eq!(again, (draft.clone(), note));
    }
}

#[test]
fn a_draft_saved_before_this_format_still_loads() {
    let old = "---\nid: 01KA0000000000000000ABCDEF\nstarted: 2026-11-09T09:41:12Z\n---\nkept";
    let (draft, note) = parse_draft(Path::new("draft.md"), old).expect("parses");
    assert_eq!(note, None);
    assert_eq!(draft.text, "kept");
    assert_eq!((draft.intent, draft.tags), (None, Vec::new()));
}

#[test]
fn a_note_from_the_removed_brief_reads_as_hook_output() {
    let note = parse_note(&HAND_EDITED.replace("kind: scrap", "kind: brief"));
    assert_eq!(note.kind, crate::note::NoteKind::HookOutput);
}
