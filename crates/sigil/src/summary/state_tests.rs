use std::collections::HashSet;

use super::*;
use crate::summary::fixtures::{note, reduce, session_note};

fn t(n: u32) -> ThreadId {
    ThreadId(n)
}

fn three_threads() -> State {
    let mut state = State::default();
    reduce(
        &mut state,
        r#"{"threads": [
            {"id": "+1", "title": "Answer Priya on the retry policy", "status": "open", "cite": ["n1"]},
            {"id": "+2", "title": "Northwind invoice export", "status": "doing", "next": "send the draft", "cite": ["n2"]},
            {"id": "+3", "title": "Benchmark the plugin's row cache", "status": "open", "due": "2026-11-13", "cite": ["n3"]}
        ]}"#,
        &[
            note("a", "2026-11-10T09:00:00Z"),
            note("b", "2026-11-10T10:00:00Z"),
            note("c", "2026-11-10T11:00:00Z"),
        ],
    );
    state
}

#[test]
fn a_delta_changes_only_the_threads_it_names() {
    let mut state = three_threads();
    let before = state.clone();
    reduce(
        &mut state,
        r#"{"threads": [{"id": "t2", "status": "done", "cite": ["n1"]}]}"#,
        &[note("d", "2026-11-11T09:00:00Z")],
    );
    assert_eq!(state.thread(t(1)), before.thread(t(1)));
    assert_eq!(state.thread(t(3)), before.thread(t(3)));
    let export = state.thread(t(2)).unwrap();
    assert_eq!(
        export.status,
        Status::Done {
            on: "2026-11-11".parse().unwrap(),
            by: Author::User,
        }
    );
    assert_eq!(export.next.as_ref().unwrap().as_str(), "send the draft");
    assert_eq!(state.updated, Some("2026-11-11T09:00:00Z".parse().unwrap()));
}

#[test]
fn a_new_thread_gets_the_next_id_and_now_and_plan_resolve_its_plus_key() {
    let mut state = three_threads();
    reduce(
        &mut state,
        r#"{"threads": [{"id": "+1", "title": "Review the Northwind import", "status": "open", "cite": ["n1"]}],
            "now": "+1",
            "plan": {"day": "2026-11-12", "items": ["+1", "t3", "t3", "+1"]}}"#,
        &[note("e", "2026-11-11T20:00:00Z")],
    );
    assert_eq!(
        state.thread(t(4)).unwrap().title.as_str(),
        "Review the Northwind import"
    );
    assert_eq!(
        state.focus,
        Some(Focus {
            thread: t(4),
            on: "2026-11-11".parse().unwrap()
        })
    );
    assert_eq!(state.plan.as_ref().unwrap().items, [t(4), t(3)]);
    reduce(
        &mut state,
        r#"{"threads": [], "plan": null}"#,
        &[note("f", "2026-11-12T08:00:00Z")],
    );
    assert_eq!(state.plan, None);
    assert_eq!(state.focus.as_ref().unwrap().thread, t(4), "absent keeps");
}

#[test]
fn recited_notes_dedup_and_since_and_last_follow_the_cites() {
    let mut state = three_threads();
    let edited = note("a", "2026-11-10T09:00:00Z");
    reduce(
        &mut state,
        r#"{"threads": [{"id": "t1", "cite": ["n1", "n2"]}]}"#,
        &[edited.clone(), note("g", "2026-11-12T09:00:00Z")],
    );
    let priya = state.thread(t(1)).unwrap();
    assert_eq!(Vec::from(priya.cites.clone()).len(), 2);
    assert_eq!(priya.cites.since(), edited.at);
    assert_eq!(priya.cites.last(), "2026-11-12T09:00:00Z".parse().unwrap());
    assert_eq!(state.citing(&edited.key), [t(1)]);

    let mut cites = Cites::new(note("first", "2026-01-01T00:00:00Z"));
    for day in 1..=60 {
        cites.add(note(
            &format!("n{day}"),
            &format!("2026-03-{:02}T00:00:00Z", day % 28 + 1),
        ));
    }
    assert_eq!(Vec::from(cites.clone()).len(), MAX_CITES);
    assert_eq!(cites.since(), "2026-01-01T00:00:00Z".parse().unwrap());
}

#[test]
fn a_state_file_from_another_format_or_with_a_broken_invariant_loads_as_none() {
    let state = three_threads();
    let json = state.to_json();
    assert_eq!(State::from_json(&json), Some(state.clone()));
    let other = json.replacen("\"format\": 6", "\"format\": 4", 1);
    assert_eq!(State::from_json(&other), None);
    assert_eq!(State::from_json("format: 5\nlines: []\n"), None);

    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    value["threads"][0]["cites"] = serde_json::json!([]);
    assert_eq!(State::from_json(&value.to_string()), None, "empty cites");
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    value["threads"][1]["id"] = serde_json::json!(1);
    assert_eq!(State::from_json(&value.to_string()), None, "duplicate ids");
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    value["threads"][0]["title"] = serde_json::json!("two\nlines");
    assert_eq!(
        State::from_json(&value.to_string()),
        None,
        "a title that cannot show"
    );
}

#[test]
fn short_text_is_one_line_and_cut_at_a_word() {
    assert_eq!(
        Short::<100>::parse(" Ship\tthe\n plugin ")
            .unwrap()
            .as_str(),
        "Ship the plugin"
    );
    assert_eq!(Short::<100>::parse(" \u{7} "), None);
    let long = Short::<20>::parse("Answer Priya about the retry policy today").unwrap();
    assert_eq!(long.as_str(), "Answer Priya about…");
    assert!(long.as_str().chars().count() <= 20);
}

const LONG_NEXT: &str = "ask the platform team which bucket policy covers the archive and whether retention needs a ticket first";

#[test]
fn a_next_step_is_a_few_words_cut_at_a_word() {
    let next = Next::parse(LONG_NEXT).unwrap();
    let kept = next
        .as_str()
        .strip_suffix('…')
        .expect("a long step ends in …");
    assert!(next.as_str().chars().count() <= 60, "{next:?}");
    assert!(kept.len() > 40, "most of the room is used: {next:?}");
    assert!(
        LONG_NEXT[kept.len()..].starts_with(' '),
        "the cut falls between words: {next:?}"
    );
    assert_eq!(
        Next::parse("get the PR merged").unwrap().as_str(),
        "get the PR merged"
    );
}

#[test]
fn a_long_next_step_saved_before_the_cap_loads_cut() {
    let thread = serde_json::json!({
        "id": 1, "title": "Move the export job", "status": "open", "next": LONG_NEXT, "due": null,
        "cites": [{"key": {"path": "a.md"}, "at": "2026-11-10T09:00:00Z", "author": "user"}],
    });
    let thread: Thread = serde_json::from_value(thread).expect("a saved thread still loads");
    assert_eq!(thread.next, Next::parse(LONG_NEXT));
    let mut broken = serde_json::to_value(&thread).unwrap();
    broken["next"] = serde_json::json!("two\nlines");
    assert!(serde_json::from_value::<Thread>(broken).is_err());
}

#[test]
fn a_full_thread_drops_old_sessions_before_the_users_capture() {
    let mut cites = Cites::new(session_note("first", "2026-01-01T00:00:00Z"));
    cites.add(note("mine", "2026-01-02T00:00:00Z"));
    for day in 1..=60 {
        cites.add(session_note(
            &format!("s{day}"),
            &format!("2026-03-{:02}T00:00:00Z", day % 28 + 1),
        ));
    }
    assert_eq!(Vec::from(cites.clone()).len(), MAX_CITES);
    assert!(cites.has_capture(), "the capture stays");
}

#[test]
fn pruning_drops_missing_notes_with_the_threads_streams_focus_and_plan_that_rested_on_them() {
    let mut state = State::default();
    reduce(
        &mut state,
        r#"{"streams": [{"id": "~1", "name": "Alone", "cite": ["n1"]}, {"id": "~2", "name": "Shared", "cite": ["n2"]}],
            "threads": [
              {"id": "+1", "title": "Only on a", "status": "open", "stream": "~1", "cite": ["n1"]},
              {"id": "+2", "title": "On a and b", "status": "open", "stream": "~2", "cite": ["n1", "n2"]}
            ], "now": "+1", "plan": {"day": "2026-11-10", "items": ["+1", "+2"]}}"#,
        &[
            note("a", "2026-11-10T09:00:00Z"),
            note("b", "2026-11-10T10:00:00Z"),
        ],
    );
    let key = |name: &str| note(name, "2026-11-10T09:00:00Z").key;
    let all = HashSet::from([key("a"), key("b")]);
    assert!(!state.prune_missing(&all));
    assert!(state.prune_missing(&HashSet::from([key("b")])));

    assert_eq!(state.threads().len(), 1);
    assert_eq!(state.threads()[0].id, t(2));
    assert_eq!(state.threads()[0].cites.len(), 1);
    assert_eq!(state.streams().len(), 1);
    assert_eq!(state.streams()[0].name.as_str(), "Shared");
    assert_eq!(state.focus, None);
    assert_eq!(state.plan.as_ref().unwrap().items, [t(2)]);
    assert_eq!(state.reduced().stamp(&key("a")), None);
    assert!(State::from_json(&state.to_json()).is_some(), "still valid");
}
