use jiff::tz::TimeZone;

use super::*;
use crate::summary::reply::Seen;

fn note(name: &str, at: &str) -> NoteRef {
    NoteRef {
        key: NoteKey::Path(format!("{name}.md").into()),
        at: at.parse().unwrap(),
    }
}

/// Applies `reply` as the agent's answer to a batch of `notes`, with every thread shown.
fn reduce(state: &mut State, reply: &str, notes: &[NoteRef]) {
    let seen = Seen {
        threads: state.threads().iter().map(|thread| thread.id).collect(),
        notes: notes.to_vec(),
        zone: TimeZone::UTC,
        day: notes
            .iter()
            .map(|n| n.at)
            .max()
            .unwrap()
            .to_zoned(TimeZone::UTC)
            .date(),
    };
    let delta = Delta::parse(reply, &seen).unwrap();
    assert!(delta.dropped.is_empty(), "{:?}", delta.dropped);
    let through = notes.iter().map(|n| n.at).max().unwrap();
    state.apply(delta, through);
}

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
            {"id": "+3", "title": "Benchmark the plugin's row cache", "status": "open", "due": "Friday", "cite": ["n3"]}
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
            on: "2026-11-11".parse().unwrap()
        }
    );
    assert_eq!(export.next.as_ref().unwrap().as_str(), "send the draft");
    assert_eq!(state.as_of, Some("2026-11-11T09:00:00Z".parse().unwrap()));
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
    let other = json.replacen("\"format\": 1", "\"format\": 0", 1);
    assert_eq!(State::from_json(&other), None);
    assert_eq!(State::from_json("format: 3\nlines: []\n"), None);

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
