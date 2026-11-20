//! A capture is the user's own word, and an agent session's last message is a snapshot of the
//! agent's turn. Each test replays notes through a run whose reply trusts a session over a
//! capture, and checks that the Summary still says what the user wrote.

use super::fixtures::{capture, home, session, zoned};
use super::run::{Run, run};
use sigil_core::Paths;

/// One run over the new notes, answered with `reply`. What `sigil summary` would print.
fn advance(paths: &Paths, now: &str, reply: &str) -> String {
    let ran = run(
        paths,
        &zoned(now),
        Run::Advance { throttle: None },
        |_| Some(Ok(reply.to_owned())),
        |_| {},
    )
    .unwrap();
    ran.published.sections.to_text()
}

fn last_said(headline: &str, words: &str) -> String {
    format!(
        "{headline}\n\n<!-- sigil:last-message -->\n> Last message from claude:\n> {words}\n<!-- /sigil:last-message -->\n"
    )
}

#[test]
fn a_thread_the_user_said_is_done_stays_done_whatever_a_later_session_says() {
    let home = home();
    let paths = &home.paths;
    session(
        paths,
        1,
        "2026-11-20T09:00:00Z",
        &last_said(
            "Ledger import · claude in ledger",
            "Needs you: run cargo test",
        ),
    );
    advance(
        paths,
        "2026-11-20T09:05:00Z",
        r#"{"threads": [{"id": "+1", "title": "Ledger import", "status": "open", "next": "run cargo test", "cite": ["n1"]}]}"#,
    );
    capture(
        paths,
        2,
        "2026-11-20T10:00:00Z",
        "Ledger import is done and moved to ready for review",
    );
    advance(
        paths,
        "2026-11-20T10:05:00Z",
        r#"{"threads": [{"id": "t1", "status": "done", "cite": ["n1"]}]}"#,
    );
    session(
        paths,
        3,
        "2026-11-20T11:00:00Z",
        &last_said(
            "Ledger import · claude in ledger",
            "Needs you: merge the import PR",
        ),
    );
    let text = advance(
        paths,
        "2026-11-20T12:00:00Z",
        r#"{"threads": [{"id": "t1", "status": "open", "next": "merge the import PR", "cite": ["n1"]}]}"#,
    );
    assert_eq!(text, "Done recently\n  Ledger import · today\n");
}

#[test]
fn a_thread_only_sessions_mention_is_not_the_users_open_work_and_has_no_next_step() {
    let home = home();
    session(
        &home.paths,
        1,
        "2026-11-20T09:00:00Z",
        &last_said(
            "Export cleanup · claude in ledger",
            "Needs you: merge PRs 12 and 13",
        ),
    );
    let text = advance(
        &home.paths,
        "2026-11-20T12:00:00Z",
        r#"{"threads": [{"id": "+1", "title": "Export cleanup", "status": "open", "next": "merge PRs 12 and 13", "cite": ["n1"]}]}"#,
    );
    assert!(!text.contains("Open\n"), "{text}");
    assert!(!text.contains("next:"), "{text}");
    assert_eq!(text, "From agents\n  Export cleanup\n");
}

#[test]
fn a_failed_session_never_sets_now_or_doing() {
    let home = home();
    let paths = &home.paths;
    capture(
        paths,
        1,
        "2026-11-20T09:00:00Z",
        "Parser docs need a section on errors",
    );
    capture(
        paths,
        2,
        "2026-11-20T09:30:00Z",
        "Answer Dana on the retry policy",
    );
    advance(
        paths,
        "2026-11-20T09:35:00Z",
        r#"{"threads": [
            {"id": "+1", "title": "Parser docs", "status": "open", "cite": ["n1"]},
            {"id": "+2", "title": "Answer Dana", "status": "open", "cite": ["n2"]}
        ]}"#,
    );
    capture(
        paths,
        4,
        "2026-11-20T11:30:00Z",
        "Dana replied, one question left",
    );
    session(
        paths,
        3,
        "2026-11-20T11:00:00Z",
        &last_said("Parser docs · claude in parser", "Prompt is too long"),
    );
    let text = advance(
        paths,
        "2026-11-20T12:00:00Z",
        r#"{"threads": [
            {"id": "t1", "status": "doing", "cite": ["n1"]},
            {"id": "t2", "cite": ["n2"]}
        ], "now": "t1"}"#,
    );
    assert!(!text.contains("Now\n"), "{text}");
    assert_eq!(
        text, "Open\n  Answer Dana\n  Parser docs\n",
        "the newer thread leads, as a doing one would"
    );
}

#[test]
fn a_done_capture_closes_its_thread_even_when_the_reply_says_nothing() {
    let home = home();
    let paths = &home.paths;
    capture(
        paths,
        1,
        "2026-11-20T09:00:00Z",
        "Answer Dana on the retry policy",
    );
    advance(
        paths,
        "2026-11-20T09:05:00Z",
        r#"{"threads": [{"id": "+1", "title": "Answer Dana on the retry policy", "status": "open", "cite": ["n1"]}]}"#,
    );
    capture(
        paths,
        2,
        "2026-11-20T10:00:00Z",
        &super::done_note("Answer Dana on the retry policy"),
    );
    let text = advance(paths, "2026-11-20T12:00:00Z", r#"{"threads": []}"#);
    assert_eq!(
        text,
        "Done recently\n  Answer Dana on the retry policy · today\n"
    );
}
