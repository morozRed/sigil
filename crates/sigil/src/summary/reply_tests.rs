use super::*;
use crate::summary::fixtures::{new_notes, note, session_note};
use crate::summary::state::State;

/// A batch that shows the threads `threads`, each open and written about by the user.
fn seen(threads: &[u32], notes: &[NoteRef]) -> Seen {
    let standing = |n: u32| Standing {
        title: format!("Thread {n}"),
        live: true,
        from_user: true,
        closed_by_user: false,
    };
    Seen {
        streams: BTreeMap::new(),
        threads: threads
            .iter()
            .map(|n| (ThreadId::parse(&format!("t{n}")).unwrap(), standing(*n)))
            .collect(),
        notes: new_notes(notes),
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
        {"id": "+2", "title": "Northwind invoice export", "status": "open", "due": "2026-11-13", "cite": ["n2"]}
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
            on: "2026-11-12".parse().unwrap(),
            by: Author::User,
        },
        "done takes the date of the note that closed it"
    );
    assert_eq!(state.thread(t(2)).unwrap().status, Status::Open);
    assert_eq!(state.threads().len(), 2);
}

#[test]
fn an_update_with_no_cite_is_dropped() {
    let notes = [note("later", "2026-11-12T08:00:00Z")];
    let reply = r#"{"threads": [{"id": "t1", "status": "done"}, {"id": "t2", "status": "done", "cite": []}, {"id": "t2", "status": "doing", "cite": ["n1"]}]}"#;
    let delta = Delta::parse(reply, &seen(&[1, 2], &notes)).unwrap();
    assert_eq!(delta.ops.len(), 1);
    assert_eq!(delta.dropped.len(), 2);
}

#[test]
fn a_reply_whose_every_item_is_dropped_fails_and_one_that_changes_nothing_does_not() {
    let notes = [note("later", "2026-11-12T08:00:00Z")];
    let unusable = r#"{"threads": [{"id": "t1", "status": "done", "cite": ["n7"]}, {"id": "t9", "status": "done", "cite": ["n1"]}],
        "now": "t9", "plan": {"day": "2026-11-13", "items": ["t9"]}}"#;
    let error = Delta::parse(unusable, &seen(&[1, 2], &notes)).unwrap_err();
    assert!(error.contains("t1: cites n7"), "{error}");
    let quiet = Delta::parse(r#"{"threads": []}"#, &seen(&[1, 2], &notes)).unwrap();
    assert!(quiet.ops.is_empty() && quiet.dropped.is_empty());
    assert_eq!(quiet.read.len(), 1, "the note still counts as read");
}

#[test]
fn a_plan_with_no_usable_items_keeps_the_old_one_and_only_null_clears_it() {
    let notes = [note("later", "2026-11-12T08:00:00Z")];
    for plan in [
        r#"{"day": "2026-11-13", "items": []}"#,
        r#"{"day": "2026-11-13", "items": ["t9", "+4"]}"#,
        r#"{"day": "2026-11-13"}"#,
    ] {
        let reply = format!(
            r#"{{"threads": [{{"id": "t1", "status": "doing", "cite": ["n1"]}}], "plan": {plan}}}"#
        );
        let delta = Delta::parse(&reply, &seen(&[1, 2], &notes)).unwrap();
        assert_eq!(delta.plan, Change::Keep, "{plan}");
    }
    let cleared = r#"{"threads": [], "plan": null}"#;
    let delta = Delta::parse(cleared, &seen(&[1, 2], &notes)).unwrap();
    assert_eq!(delta.plan, Change::Clear);
}

#[test]
fn a_close_dates_from_when_the_note_changed_not_when_it_was_made() {
    let made = note("old", "2026-11-03T09:00:00Z");
    let notes = [NewNote {
        cite: made.clone(),
        stamp: "2026-11-12T16:00:00Z".parse().unwrap(),
        parent_threads: None,
        closes: None,
    }];
    let reply = r#"{"threads": [{"id": "t1", "status": "done", "cite": ["n1"]}]}"#;
    let mut shown = seen(&[1], &[]);
    shown.notes = notes.to_vec();
    let delta = Delta::parse(reply, &shown).unwrap();
    let Op::Update { status, cites, .. } = &delta.ops[0] else {
        panic!("an update");
    };
    assert_eq!(
        *status,
        Some(Status::Done {
            on: "2026-11-12".parse().unwrap(),
            by: Author::User,
        })
    );
    assert_eq!(cites.last(), made.at, "activity stays when it was made");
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
    assert!(
        Delta::parse(&CONTRACT[start..=end], &seen(&[], &[])).is_err(),
        "placeholders name no real thread"
    );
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
    assert_eq!(state.updated, Some(notes[0].at));
}

fn standing(title: &str, from_user: bool, closed_by_user: bool) -> Standing {
    Standing {
        title: title.to_owned(),
        live: !closed_by_user,
        from_user,
        closed_by_user,
    }
}

#[test]
fn a_session_alone_cannot_set_doing_or_next() {
    let notes = [session_note("failed", "2026-11-12T08:00:00Z")];
    let reply = r#"{"threads": [
        {"id": "+1", "title": "Export cleanup", "status": "doing", "next": "merge PRs", "cite": ["n1"]},
        {"id": "t1", "status": "doing", "next": "rerun the import", "cite": ["n1"]}
    ]}"#;
    let delta = Delta::parse(reply, &seen(&[1], &notes)).unwrap();
    let Op::Open { status, next, .. } = &delta.ops[0] else {
        panic!("an open");
    };
    assert_eq!((*status, next), (Status::Open, &None));
    let Op::Update { status, next, .. } = &delta.ops[1] else {
        panic!("an update");
    };
    assert_eq!((*status, next), (None, &Change::Keep));
    assert_eq!(delta.dropped.len(), 4, "{:?}", delta.dropped);
}

#[test]
fn only_a_capture_changes_a_thread_the_user_closed() {
    let mut shown = seen(&[], &[session_note("agent", "2026-11-12T08:00:00Z")]);
    shown
        .threads
        .insert(t(1), standing("Ledger import", true, true));
    let reopen =
        r#"{"threads": [{"id": "t1", "status": "open", "next": "merge it", "cite": ["n1"]}]}"#;
    let delta = Delta::parse(reopen, &shown).unwrap();
    let Op::Update { status, next, .. } = &delta.ops[0] else {
        panic!("an update");
    };
    assert_eq!((*status, next), (None, &Change::Keep));

    shown.notes = new_notes(&[note("back", "2026-11-12T09:00:00Z")]);
    let delta = Delta::parse(reopen, &shown).unwrap();
    let Op::Update { status, .. } = &delta.ops[0] else {
        panic!("an update");
    };
    assert_eq!(*status, Some(Status::Open), "a newer capture reopens it");
}

#[test]
fn a_plan_needs_a_capture_and_keeps_only_threads_the_user_wrote_about() {
    let plan = r#"{"threads": [], "plan": {"day": "2026-11-13", "items": ["t1", "t2"]}}"#;
    let mut shown = seen(&[], &[note("plan", "2026-11-12T21:00:00Z")]);
    shown.threads.insert(t(1), standing("Mine", true, false));
    shown.threads.insert(t(2), standing("Theirs", false, false));
    let delta = Delta::parse(plan, &shown).unwrap();
    assert_eq!(
        delta.plan,
        Change::Set(PlanDraft {
            day: "2026-11-13".parse().unwrap(),
            items: vec![Handle::Existing(t(1))],
        })
    );
    shown.notes = new_notes(&[session_note("agent", "2026-11-12T21:00:00Z")]);
    let delta = Delta::parse(plan, &shown).unwrap();
    assert_eq!(delta.plan, Change::Keep, "a session plans nothing");
    assert_eq!(delta.read.len(), 1, "the batch still counts as read");
}

#[test]
fn a_done_capture_closes_the_live_thread_of_its_title() {
    let mut shown = seen(&[], &[]);
    shown
        .threads
        .insert(t(1), standing("Ledger import", true, false));
    shown
        .threads
        .insert(t(2), standing("Ledger export", true, false));
    let done = note("done", "2026-11-12T10:00:00Z");
    shown.notes = vec![NewNote {
        cite: done.clone(),
        stamp: done.at,
        parent_threads: None,
        closes: Some((CloseKind::Done, "Ledger import".into())),
    }];
    let reply = r#"{"threads": [{"id": "t1", "status": "open", "cite": ["n1"]}]}"#;
    let delta = Delta::parse(reply, &shown).unwrap();
    let Some(Op::Update { id, status, .. }) = delta.ops.last() else {
        panic!("a close goes last");
    };
    assert_eq!(*id, t(1));
    assert_eq!(
        *status,
        Some(Status::Done {
            on: "2026-11-12".parse().unwrap(),
            by: Author::User,
        })
    );
    assert_eq!(delta.ops.len(), 2, "the other title is left alone");
    shown
        .threads
        .insert(t(2), standing("Ledger import", true, false));
    assert!(
        super::closes(&shown).is_empty(),
        "titles alone cannot disambiguate"
    );
    shown.notes[0].parent_threads = Some(vec![t(2)]);
    assert!(matches!(super::closes(&shown).as_slice(),[Op::Update{id,..}] if *id==t(2)));
}

/// A batch of one capture (`n1`) and one agent session (`n2`).
fn capture_and_session() -> Seen {
    let mut shown = seen(&[1, 2], &[]);
    shown.notes = vec![
        NewNote {
            cite: note("on-it", "2026-11-12T08:00:00Z"),
            stamp: "2026-11-12T08:00:00Z".parse().unwrap(),
            parent_threads: None,
            closes: None,
        },
        NewNote {
            cite: session_note("session", "2026-11-12T09:00:00Z"),
            stamp: "2026-11-12T09:00:00Z".parse().unwrap(),
            parent_threads: None,
            closes: None,
        },
    ];
    shown
}

#[test]
fn now_needs_a_capture_the_reply_cites_on_that_thread() {
    let shown = capture_and_session();
    let backed = r#"{"threads": [{"id": "t1", "status": "doing", "cite": ["n1"]}], "now": "t1"}"#;
    let delta = Delta::parse(backed, &shown).unwrap();
    assert_eq!(delta.focus, Change::Set(Handle::Existing(t(1))));
    assert!(delta.dropped.is_empty(), "{:?}", delta.dropped);

    let opened = r#"{"threads": [{"id": "+1", "title": "Pair on the cache", "status": "doing", "cite": ["n2", "n1"]}], "now": "+1"}"#;
    let delta = Delta::parse(opened, &shown).unwrap();
    assert_eq!(delta.focus, Change::Set(Handle::New(1)));
}

#[test]
fn an_agent_session_alone_cannot_set_now_but_still_moves_its_thread() {
    let shown = capture_and_session();
    let session = r#"{"threads": [
        {"id": "t1", "status": "doing", "cite": ["n2"]},
        {"id": "t2", "next": "send the draft", "cite": ["n1"]}
    ], "now": "t1"}"#;
    let delta = Delta::parse(session, &shown).unwrap();
    assert_eq!(delta.focus, Change::Keep, "the old focus stays");
    assert_eq!(delta.ops.len(), 2, "the session still updates its thread");
    assert!(
        delta
            .dropped
            .iter()
            .any(|why| why.contains("cites no capture")),
        "{:?}",
        delta.dropped
    );

    let uncited = r#"{"threads": [], "now": "t2"}"#;
    let delta = Delta::parse(uncited, &shown).unwrap();
    assert_eq!(
        delta.focus,
        Change::Keep,
        "a thread the reply does not touch has no capture behind it"
    );
    assert_eq!(delta.read.len(), 2, "the batch still counts as read");
}

#[test]
fn a_due_is_a_calendar_day_and_the_notes_words_are_left_out() {
    let mut state = two_threads();
    let notes = [note("moved", "2026-11-12T08:00:00Z")];
    let reply = r#"{"threads": [{"id": "t2", "due": "2026-11-13", "cite": ["n1"]}]}"#;
    state.apply(
        Delta::parse(reply, &seen(&[1, 2], &notes)).unwrap(),
        notes[0].at,
    );
    let day: jiff::civil::Date = "2026-11-13".parse().unwrap();
    assert_eq!(state.thread(t(2)).unwrap().due, Some(day));
    let reply = r#"{"threads": [{"id": "t2", "due": "tomorrow", "cite": ["n1"]}]}"#;
    state.apply(
        Delta::parse(reply, &seen(&[1, 2], &notes)).unwrap(),
        notes[0].at,
    );
    assert_eq!(
        state.thread(t(2)).unwrap().due,
        Some(day),
        "a word that only reads right on the day it was written keeps the day before"
    );
}

#[test]
fn streams_with_and_dropped_captures_apply_and_agent_sessions_cannot_write_gists() {
    let mut state = State::default();
    let notes = [
        note("start", "2026-11-20T09:00:00Z"),
        session_note("sess", "2026-11-20T09:30:00Z"),
    ];
    let reply = r#"{
        "streams": [
            {"id": "~1", "name": "Integrations", "gist": "CSV in review, mappers next", "cite": ["n1"]},
            {"id": "~2", "name": "Cleanup", "gist": "agent invented gist", "cite": ["n2"]}
        ],
        "threads": [
            {"id": "+1", "title": "CSV import", "status": "open", "with": "Noor", "stream": "~1", "cite": ["n1"]},
            {"id": "+2", "title": "Deslop tests", "status": "open", "with": "you", "stream": "~2", "cite": ["n2"]}
        ]
    }"#;
    let delta = Delta::parse(reply, &seen(&[], &notes)).unwrap();
    state.apply(delta, notes[1].at);
    let s1 = StreamId::parse("s1").unwrap();
    let s2 = StreamId::parse("s2").unwrap();
    assert_eq!(
        state.stream(s1).unwrap().gist.as_ref().unwrap().as_str(),
        "CSV in review, mappers next"
    );
    assert_eq!(
        state.stream(s2).unwrap().gist,
        None,
        "agent session alone cannot set stream gist"
    );
    assert_eq!(
        state.thread(t(1)).unwrap().with,
        Ball::Person(Short::parse("Noor").unwrap())
    );
    assert_eq!(state.thread(t(1)).unwrap().stream, Some(s1));
    assert_eq!(
        state.thread(t(2)).unwrap().with,
        Ball::Agent,
        "agent session alone forces with=agent"
    );

    let mut drop_seen = seen(&[], &[]);
    drop_seen
        .threads
        .insert(t(1), standing("CSV import", true, false));
    let dropped_note = note("drop", "2026-11-20T10:00:00Z");
    drop_seen.notes = vec![NewNote {
        cite: dropped_note.clone(),
        stamp: dropped_note.at,
        parent_threads: None,
        closes: Some((CloseKind::Dropped, "CSV import".into())),
    }];
    let delta = Delta::parse(r#"{"threads": []}"#, &drop_seen).unwrap();
    state.apply(delta, dropped_note.at);
    assert!(matches!(
        state.thread(t(1)).unwrap().status,
        Status::Dropped {
            by: Author::User,
            ..
        }
    ));
}
