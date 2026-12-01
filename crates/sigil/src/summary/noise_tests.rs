//! Capture metadata in the prompt, and the sessions with nothing to say, which are never asked
//! about.

use std::path::Path;

use sigil_core::{CaptureContext, Intent, Paths, frontmatter};

use super::fixtures::{capture, home, session, touch, zoned};
use super::run::{Run, first_prompt, run};
use super::state::{NoteKey, State};

const NOW: &str = "2026-11-13T12:00:00Z";
const ADVANCE: Run = Run::Advance { throttle: None };
const NOTHING: &str = r#"{"threads": []}"#;

/// Rewrites a capture with what the panel records beside its words.
fn annotate(path: &Path, app: &str, intent: Option<Intent>, tags: &[&str]) {
    let text = std::fs::read_to_string(path).unwrap();
    let frontmatter::Parsed::Note(mut note) = frontmatter::parse(path, &text).unwrap() else {
        panic!("a note");
    };
    note.context = (!app.is_empty()).then(|| CaptureContext {
        app: app.into(),
        bundle_id: "com.example.app".into(),
        ..CaptureContext::default()
    });
    note.intent = intent;
    note.tags = tags.iter().map(|tag| tag.parse().unwrap()).collect();
    let created = note.created.to_string();
    std::fs::write(path, frontmatter::render(&note)).unwrap();
    touch(path, &created);
}

fn saved(paths: &Paths) -> State {
    let text = std::fs::read_to_string(paths.state.join("summary/state.json")).unwrap();
    State::from_json(&text).unwrap()
}

/// Runs and returns every prompt the agent got.
fn asked(paths: &Paths, now: &str, how: Run) -> Vec<String> {
    let mut prompts = Vec::new();
    run(
        paths,
        &zoned(now),
        how,
        |prompt| {
            prompts.push(prompt);
            Some(Ok(NOTHING.into()))
        },
        |_| {},
    )
    .unwrap();
    prompts
}

fn block(inner: &str) -> String {
    format!("<!-- sigil:last-message -->\n{inner}\n<!-- /sigil:last-message -->\n")
}

#[test]
fn a_captures_app_intent_and_tags_reach_the_prompt() {
    let home = home();
    let all = capture(
        &home.paths,
        1,
        "2026-11-13T09:00:00Z",
        "fix slow virtual list",
    );
    annotate(&all, "Cursor", Some(Intent::Todo), &["perf", "ui"]);
    let app = capture(&home.paths, 2, "2026-11-13T09:01:00Z", "from the browser");
    annotate(&app, "Safari", None, &[]);
    let done = capture(&home.paths, 3, "2026-11-13T09:02:00Z", "shipped it");
    annotate(&done, "", Some(Intent::Done), &[]);
    let question = capture(&home.paths, 4, "2026-11-13T09:03:00Z", "why now?");
    annotate(&question, "", Some(Intent::Question), &["ops"]);
    capture(&home.paths, 5, "2026-11-13T09:04:00Z", "plain words");

    let prompt = first_prompt(&home.paths, &zoned(NOW), ADVANCE)
        .unwrap()
        .unwrap();
    for line in [
        "[n1] Fri 13 Nov 09:00 captured [Cursor · todo · #perf #ui]: fix slow virtual list\n",
        "[n2] Fri 13 Nov 09:01 captured [Safari]: from the browser\n",
        "[n3] Fri 13 Nov 09:02 captured [done]: shipped it\n",
        "[n4] Fri 13 Nov 09:03 captured [question · #ops]: why now?\n",
        "[n5] Fri 13 Nov 09:04 captured: plain words\n",
    ] {
        assert!(prompt.contains(line), "{line}\n{prompt}");
    }
}

#[test]
fn a_done_capture_with_metadata_still_closes_its_thread() {
    let home = home();
    capture(&home.paths, 1, "2026-11-13T09:00:00Z", "Write the docs");
    run(
        &home.paths,
        &zoned("2026-11-13T09:05:00Z"),
        ADVANCE,
        |_| {
            Some(Ok(r#"{"threads": [{"id": "+1", "title": "Write the docs", "status": "open", "cite": ["n1"]}]}"#.into()))
        },
        |_| {},
    )
    .unwrap();
    let done = capture(
        &home.paths,
        2,
        "2026-11-13T10:00:00Z",
        "Done: Write the docs",
    );
    annotate(&done, "Cursor", None, &["docs"]);
    asked(&home.paths, NOW, ADVANCE);
    assert_eq!(saved(&home.paths).threads()[0].status.name(), "done");
}

#[test]
fn sessions_with_nothing_to_say_are_marked_read_without_asking() {
    let home = home();
    let bodies = [
        "claude-code session in rune\n".to_owned(),
        "codex session in rune (main)\n".to_owned(),
        String::new(),
        format!(
            "claude-code session in rune\n\n{}",
            block("The agent named no transcript, so it was missing.")
        ),
        format!(
            "Fix the router · codex in rune\n\n{}",
            block("The transcript was missing at `/tmp/x.jsonl`.")
        ),
    ];
    for (n, body) in (1..).zip(&bodies) {
        session(&home.paths, n, "2026-11-13T09:00:00Z", body);
    }
    assert!(asked(&home.paths, NOW, ADVANCE).is_empty());
    let state = saved(&home.paths);
    for n in 1..=5 {
        let key = NoteKey::Id(super::fixtures::id(n));
        assert!(state.reduced().stamp(&key).is_some(), "session {n} is read");
    }
    assert_eq!(state.updated, None, "no batch landed");
    let before = std::fs::read_to_string(home.paths.state.join("summary/state.json")).unwrap();
    assert!(asked(&home.paths, NOW, ADVANCE).is_empty());
    let after = std::fs::read_to_string(home.paths.state.join("summary/state.json")).unwrap();
    assert_eq!(before, after);
    assert!(asked(&home.paths, NOW, Run::Rebuild).is_empty());
}

#[test]
fn a_session_with_a_message_a_title_or_the_users_words_is_sent() {
    let home = home();
    let said = block("Last message from Claude Code:\n\n> The transcript was missing a field.");
    let bodies = [
        format!("claude-code session in rune\n\n{said}"),
        "Row cache bench · claude-code in rune\n".to_owned(),
        "claude-code session in rune\n\nKeep an eye on the cache.\n".to_owned(),
        "Router race, mine\n".to_owned(),
    ];
    for (n, body) in (1..).zip(&bodies) {
        session(&home.paths, n, "2026-11-13T09:00:00Z", body);
    }
    let prompt = asked(&home.paths, NOW, ADVANCE).concat();
    for line in [
        "Last said: The transcript was missing a field.",
        "agent session: Row cache bench · claude-code in rune\n",
        "claude-code session in rune. Note: Keep an eye on the cache.",
        "agent session: Router race, mine\n",
    ] {
        assert!(prompt.contains(line), "{line}\n{prompt}");
    }
}

/// The newest stamp read decides which known notes are opened again, so a skipped session never
/// moves it past a note a failed batch left unread.
#[test]
fn a_skipped_session_never_hides_an_edit_a_failed_batch_left_unread() {
    let home = home();
    let path = capture(&home.paths, 1, "2026-11-13T08:00:00Z", "Send the export.");
    asked(&home.paths, "2026-11-13T08:30:00Z", ADVANCE);
    super::fixtures::edit(
        &home.paths,
        &path,
        "2026-11-13T09:00:00Z",
        "Sent the export.",
    );
    session(
        &home.paths,
        2,
        "2026-11-13T10:00:00Z",
        "claude-code session in rune\n",
    );
    let failed = run(
        &home.paths,
        &zoned(NOW),
        ADVANCE,
        |_| Some(Err("offline".into())),
        |_| {},
    );
    assert!(failed.is_err());
    let prompts = asked(&home.paths, NOW, ADVANCE);
    assert!(prompts.concat().contains("Sent the export."), "{prompts:?}");
    let key = NoteKey::Id(super::fixtures::id(2));
    assert!(saved(&home.paths).reduced().stamp(&key).is_some());
}
