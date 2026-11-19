use super::*;
use crate::summary::state::{NoteKey, State};

fn note(name: &str, at: &str) -> NoteRef {
    NoteRef {
        key: NoteKey::Path(format!("{name}.md").into()),
        at: at.parse().unwrap(),
    }
}

fn seen(threads: &[u32], notes: &[NoteRef]) -> Seen {
    Seen {
        threads: threads
            .iter()
            .map(|n| ThreadId::parse(&format!("t{n}")).unwrap())
            .collect(),
        notes: notes.to_vec(),
        zone: TimeZone::UTC,
        day: "2026-11-12".parse().unwrap(),
    }
}

fn t(n: u32) -> ThreadId {
    ThreadId::parse(&format!("t{n}")).unwrap()
}

/// Two open threads from earlier notes: t1 about Priya's retry policy, t2 about the Northwind
/// export.
fn two_threads() -> State {
    let mut state = State::default();
    let notes = [
        note("priya", "2026-11-10T09:00:00Z"),
        note("northwind", "2026-11-10T10:00:00Z"),
    ];
    let reply = r#"{"threads": [
        {"id": "+1", "title": "Answer Priya on the retry policy", "status": "open", "cite": ["n1"]},
        {"id": "+2", "title": "Northwind invoice export", "status": "open", "due": "Friday", "cite": ["n2"]}
    ]}"#;
    let delta = Delta::parse(reply, &seen(&[], &notes)).unwrap();
    state.apply(delta, notes[1].at);
    state
}

#[test]
fn an_item_citing_an_unknown_ref_is_dropped_and_the_rest_apply() {
    let mut state = two_threads();
    let notes = [note("answered", "2026-11-12T08:00:00Z")];
    let reply = r#"{"threads": [
        {"id": "t1", "status": "done", "cite": ["n1"]},
        {"id": "t2", "status": "done", "cite": ["n1", "n7"]},
        {"id": "+1", "title": "Invented", "status": "open", "cite": ["n9"]}
    ]}"#;
    let delta = Delta::parse(reply, &seen(&[1, 2], &notes)).unwrap();
    assert_eq!(delta.dropped.len(), 2, "{:?}", delta.dropped);
    state.apply(delta, notes[0].at);
    assert_eq!(
        state.thread(t(1)).unwrap().status,
        Status::Done {
            on: "2026-11-12".parse().unwrap()
        },
        "done takes the date of the note that closed it"
    );
    assert_eq!(state.thread(t(2)).unwrap().status, Status::Open);
    assert_eq!(state.threads().len(), 2);
}

#[test]
fn an_update_with_no_cite_is_dropped() {
    let notes = [note("later", "2026-11-12T08:00:00Z")];
    let reply = r#"{"threads": [{"id": "t1", "status": "done"}, {"id": "t2", "status": "done", "cite": []}]}"#;
    let delta = Delta::parse(reply, &seen(&[1, 2], &notes)).unwrap();
    assert!(delta.ops.is_empty());
    assert_eq!(delta.dropped.len(), 2);
}

#[test]
fn an_unknown_thread_a_repeated_plus_key_and_a_bare_new_thread_are_dropped() {
    let notes = [note("later", "2026-11-12T08:00:00Z")];
    let reply = r#"{"threads": [
        {"id": "t3", "status": "done", "cite": ["n1"]},
        {"id": "+1", "title": "The plugin's row cache", "status": "doing", "cite": ["n1"]},
        {"id": "+1", "title": "Again", "status": "open", "cite": ["n1"]},
        {"id": "+2", "status": "open", "cite": ["n1"]},
        {"id": "+3", "title": "  ", "status": "open", "cite": ["n1"]},
        {"id": "+4", "title": "Odd", "status": "someday", "cite": ["n1"]},
        {"id": "+5", "title": "Odd", "status": "open", "next": 7, "cite": ["n1"]}
    ]}"#;
    let delta = Delta::parse(reply, &seen(&[1, 2], &notes)).unwrap();
    assert_eq!(delta.ops.len(), 1);
    assert_eq!(delta.dropped.len(), 6, "{:?}", delta.dropped);
}

#[test]
fn a_plan_keeps_known_items_and_a_bad_day_keeps_the_old_plan() {
    let notes = [note("plan", "2026-11-12T21:00:00Z")];
    let reply = r#"{"threads": [{"id": "+1", "title": "Benchmark the plugin", "status": "open", "cite": ["n1"]}],
        "now": "t9",
        "plan": {"day": "2026-11-13", "items": ["+1", "t2", "t9", "+4"]}}"#;
    let delta = Delta::parse(reply, &seen(&[1, 2], &notes)).unwrap();
    assert_eq!(delta.focus, Change::Keep, "an unknown thread names nothing");
    assert_eq!(
        delta.plan,
        Change::Set(PlanDraft {
            day: "2026-11-13".parse().unwrap(),
            items: vec![Handle::New(1), Handle::Existing(t(2))],
        })
    );
    let bad = r#"{"threads": [], "plan": {"day": "Friday", "items": ["t1"]}, "now": null}"#;
    let delta = Delta::parse(bad, &seen(&[1, 2], &notes)).unwrap();
    assert_eq!(delta.plan, Change::Keep);
    assert_eq!(delta.focus, Change::Clear);
}

#[test]
fn a_fenced_reply_parses_and_prose_fails_the_batch() {
    let notes = [note("later", "2026-11-12T08:00:00Z")];
    let fenced = "Here you go:\n```json\n{\"threads\": [{\"id\": \"t1\", \"status\": \"doing\", \"cite\": [\"[n1]\"]}]}\n```";
    let delta = Delta::parse(fenced, &seen(&[1], &notes)).unwrap();
    assert_eq!(delta.ops.len(), 1);
    assert!(Delta::parse("You finished the export.", &seen(&[1], &notes)).is_err());
    assert!(Delta::parse("[1, 2]", &seen(&[1], &notes)).is_err());
}

#[test]
fn the_contract_skeleton_parses() {
    let start = CONTRACT.find('{').unwrap();
    let end = CONTRACT.rfind("}\n").unwrap();
    let skeleton: Value = serde_json::from_str(&CONTRACT[start..=end]).unwrap();
    for item in skeleton["threads"].as_array().unwrap() {
        serde_json::from_value::<WireThread>(item.clone()).unwrap();
    }
    let delta = Delta::parse(&CONTRACT[start..=end], &seen(&[], &[])).unwrap();
    assert!(delta.ops.is_empty(), "placeholders name no real thread");
    assert!(!CONTRACT.contains("Priya"));
}

#[test]
fn next_and_due_tell_null_from_a_missing_key() {
    let mut state = two_threads();
    let notes = [note("moved", "2026-11-12T08:00:00Z")];
    let reply =
        r#"{"threads": [{"id": "t2", "next": "send the draft", "due": null, "cite": ["n1"]}]}"#;
    state.apply(
        Delta::parse(reply, &seen(&[1, 2], &notes)).unwrap(),
        notes[0].at,
    );
    let export = state.thread(t(2)).unwrap();
    assert_eq!(export.next.as_ref().unwrap().as_str(), "send the draft");
    assert_eq!(export.due, None);
    let reply = r#"{"threads": [{"id": "t2", "cite": ["n1"]}]}"#;
    state.apply(
        Delta::parse(reply, &seen(&[1, 2], &notes)).unwrap(),
        notes[0].at,
    );
    let export = state.thread(t(2)).unwrap();
    assert_eq!(export.next.as_ref().unwrap().as_str(), "send the draft");
    assert_eq!(state.as_of, Some(notes[0].at));
}
