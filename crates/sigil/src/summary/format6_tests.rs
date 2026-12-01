//! Format 6: parked and merged streams, and what a thread only agent sessions speak for may do.

use jiff::tz::TimeZone;

use super::fixtures::{new_notes, note, reduce, session_note, zoned};
use super::reply::{Delta, Seen, Standing};
use super::state::{NoteRef, State, StreamId, StreamStatus, ThreadId};
use super::view::{Brief, SummaryPick};

const AT: &str = "2026-11-12T09:00:00Z";

fn s(n: u32) -> StreamId {
    StreamId::parse(&format!("s{n}")).unwrap()
}

fn t(n: u32) -> ThreadId {
    ThreadId::parse(&format!("t{n}")).unwrap()
}

/// Streams Alpha, Beta and Gamma, each with one captured thread.
fn three_streams() -> State {
    let mut state = State::default();
    reduce(
        &mut state,
        r#"{"streams": [
            {"id": "~1", "name": "Alpha", "cite": ["n1"]},
            {"id": "~2", "name": "Beta", "cite": ["n1"]},
            {"id": "~3", "name": "Gamma", "cite": ["n1"]}
        ], "threads": [
            {"id": "+1", "title": "A work", "status": "open", "stream": "~1", "cite": ["n1"]},
            {"id": "+2", "title": "B work", "status": "open", "stream": "~2", "cite": ["n1"]},
            {"id": "+3", "title": "C work", "status": "open", "stream": "~3", "cite": ["n1"]}
        ]}"#,
        &[note("a", AT)],
    );
    state
}

/// Applies `reply` to a batch of `notes`, and returns what it left out.
fn apply(state: &mut State, reply: &str, notes: &[NoteRef]) -> Vec<String> {
    let seen = Seen {
        streams: state
            .streams()
            .iter()
            .map(|stream| (stream.id, stream.name.as_str().to_owned()))
            .collect(),
        threads: state
            .threads()
            .iter()
            .map(|thread| (thread.id, Standing::of(thread)))
            .collect(),
        notes: new_notes(notes),
        zone: TimeZone::UTC,
        day: "2026-11-12".parse().unwrap(),
    };
    let delta = Delta::parse(reply, &seen).unwrap();
    let dropped = delta.dropped.clone();
    state.apply(delta, notes[0].at);
    dropped
}

fn status(state: &State, id: u32) -> StreamStatus {
    state.stream(s(id)).unwrap().status
}

#[test]
fn only_a_capture_parks_or_resumes_a_stream() {
    let mut state = three_streams();
    let by_session = [session_note("run", AT)];
    let dropped = apply(
        &mut state,
        r#"{"streams": [{"id": "s1", "status": "parked", "cite": ["n1"]},
            {"id": "~1", "name": "Delta", "status": "parked", "cite": ["n1"]}]}"#,
        &by_session,
    );
    assert_eq!(dropped.len(), 2, "{dropped:?}");
    assert_eq!(status(&state, 1), StreamStatus::Active);
    assert_eq!(status(&state, 4), StreamStatus::Active);

    let captured = [note("pause", AT)];
    apply(
        &mut state,
        r#"{"streams": [{"id": "s1", "status": "parked", "cite": ["n1"]},
            {"id": "~1", "name": "Later", "status": "parked", "cite": ["n1"]}]}"#,
        &captured,
    );
    assert_eq!(status(&state, 1), StreamStatus::Parked);
    assert_eq!(status(&state, 5), StreamStatus::Parked);

    let dropped = apply(
        &mut state,
        r#"{"streams": [{"id": "s1", "status": "asleep", "merge_into": 7, "extra": true, "cite": ["n1"]}]}"#,
        &captured,
    );
    assert_eq!(dropped.len(), 2, "{dropped:?}");
    assert_eq!(status(&state, 1), StreamStatus::Parked, "left alone");

    apply(
        &mut state,
        r#"{"streams": [{"id": "s1", "status": "active", "cite": ["n1"]}]}"#,
        &captured,
    );
    assert_eq!(status(&state, 1), StreamStatus::Active);
}

#[test]
fn a_merge_moves_threads_and_redirects_later_ops_of_the_same_reply() {
    let mut state = three_streams();
    let dropped = apply(
        &mut state,
        r#"{"streams": [
            {"id": "s1", "merge_into": "s2", "cite": ["n1"]},
            {"id": "s2", "merge_into": "s1", "cite": ["n1"]},
            {"id": "s3", "merge_into": "s3", "cite": ["n1"]}
        ], "threads": [
            {"id": "+1", "title": "More A work", "status": "open", "stream": "s1", "cite": ["n1"]},
            {"id": "t3", "stream": "s1", "cite": ["n1"]}
        ]}"#,
        &[note("b", AT)],
    );
    assert_eq!(
        dropped.len(),
        2,
        "the cycle and the self-merge: {dropped:?}"
    );
    assert!(state.stream(s(1)).is_none());
    for id in [1, 2, 3, 4] {
        assert_eq!(state.thread(t(id)).unwrap().stream, Some(s(2)), "t{id}");
    }
    assert_eq!(State::from_json(&state.to_json()), Some(state));
}

#[test]
fn a_merge_may_target_a_new_stream_and_chains_follow() {
    let mut state = three_streams();
    let dropped = apply(
        &mut state,
        r#"{"streams": [
            {"id": "s1", "merge_into": "s2", "cite": ["n1"]},
            {"id": "s2", "merge_into": "~1", "cite": ["n1"]},
            {"id": "~1", "name": "Joined", "cite": ["n1"]},
            {"id": "s3", "merge_into": "s9", "cite": ["n1"]}
        ]}"#,
        &[note("b", AT)],
    );
    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert_eq!(state.thread(t(1)).unwrap().stream, Some(s(4)));
    assert_eq!(state.thread(t(2)).unwrap().stream, Some(s(4)));
    assert_eq!(state.thread(t(3)).unwrap().stream, Some(s(3)));
    assert_eq!(state.streams().len(), 2);

    let dropped = apply(
        &mut state,
        r#"{"streams": [{"id": "s3", "merge_into": "s4", "cite": ["n1"]}]}"#,
        &[session_note("run", AT)],
    );
    assert_eq!(dropped.len(), 1, "a session merges nothing: {dropped:?}");
    assert!(state.stream(s(3)).is_some());
}

#[test]
fn a_format_5_state_loads_with_every_stream_active_and_saves_as_6() {
    let state = three_streams();
    let mut value: serde_json::Value = serde_json::from_str(&state.to_json()).unwrap();
    assert_eq!(value["format"], 6);
    value["format"] = 5.into();
    for stream in value["streams"].as_array_mut().unwrap() {
        stream.as_object_mut().unwrap().remove("status");
    }
    assert_eq!(State::from_json(&value.to_string()), Some(state));
}

#[test]
fn a_thread_only_a_session_opens_joins_no_stream_but_a_session_may_add_to_the_users() {
    let mut state = three_streams();
    apply(
        &mut state,
        r#"{"threads": [
            {"id": "+1", "title": "Session chore", "status": "open", "stream": "s1", "cite": ["n1"]},
            {"id": "t1", "title": "A work, further", "cite": ["n1"]}
        ]}"#,
        &[session_note("run", AT)],
    );
    assert_eq!(state.thread(t(4)).unwrap().stream, None);
    let mine = state.thread(t(1)).unwrap();
    assert_eq!(mine.stream, Some(s(1)));
    assert_eq!(mine.cites.len(), 2, "the session is added as evidence");

    apply(
        &mut state,
        r#"{"threads": [{"id": "t4", "stream": "s1", "cite": ["n1"]}]}"#,
        &[session_note("again", AT)],
    );
    assert_eq!(state.thread(t(4)).unwrap().stream, None, "nor later");
}

#[test]
fn an_agent_only_thread_leaves_the_briefing_after_48_hours() {
    let mut state = State::default();
    reduce(
        &mut state,
        r#"{"threads": [{"id": "+1", "title": "Session chore", "status": "open", "cite": ["n1"]}]}"#,
        &[session_note("run", AT)],
    );
    reduce(
        &mut state,
        r#"{"threads": [{"id": "+1", "title": "Mine", "status": "open", "cite": ["n1"]}]}"#,
        &[note("a", AT)],
    );
    let resting = |now: &str| -> Vec<String> {
        let brief = Brief::derive(&state, &zoned(now), &[]);
        brief.resting.into_iter().map(|row| row.title).collect()
    };
    assert_eq!(resting("2026-11-14T08:59:59Z"), ["Session chore"]);
    assert!(resting("2026-11-14T09:00:00Z").is_empty());
    let brief = Brief::derive(&state, &zoned("2026-11-14T09:00:00Z"), &[]);
    assert_eq!(brief.streams.len(), 1, "the user's thread stays");
    assert!(!brief.headline.contains("agent"), "{}", brief.headline);
}

#[test]
fn a_parked_stream_leaves_the_active_ones_with_all_its_threads() {
    let mut state = three_streams();
    apply(
        &mut state,
        r#"{"streams": [{"id": "s2", "status": "parked", "cite": ["n1"]}]}"#,
        &[note("pause", AT)],
    );
    let brief = Brief::derive(&state, &zoned("2026-11-30T09:00:00Z"), &[]);
    assert!(brief.streams.is_empty(), "the rest are quiet by now");
    assert_eq!(brief.parked.len(), 1);
    assert_eq!(
        brief.parked[0].threads.len(),
        1,
        "a quiet thread stays in it"
    );
    assert_eq!(brief.resting.len(), 2);
    assert!(!brief.is_empty());
    assert!(brief.has_stream(s(2)));
    assert_eq!(brief.parent_stream(t(2)), Some(s(2)));
    assert_eq!(brief.thread(t(2)).unwrap().title, "B work");
    assert!(
        brief.to_text().contains("Parked: Beta\n"),
        "{}",
        brief.to_text()
    );
    assert!(
        !brief
            .pickable(None, false)
            .contains(&SummaryPick::Stream(s(2)))
    );
    let open = brief.pickable(Some(s(2)), true);
    assert_eq!(
        open[open.len() - 2..],
        [SummaryPick::Stream(s(2)), SummaryPick::Thread(t(2))]
    );
}
