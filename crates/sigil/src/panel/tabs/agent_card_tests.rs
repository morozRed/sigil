use std::path::PathBuf;

use sigil_agents::{AgentState, DoneReason, Excerpt, LiveSession, Timestamp};
use sigil_core::{AgentTool, NoteId};

use super::*;

fn now() -> Timestamp {
    Timestamp::from_second(1_800_000_000).expect("a time")
}

fn ago_secs(secs: i64) -> Timestamp {
    Timestamp::from_second(1_800_000_000 - secs).expect("a time")
}

fn session(state: AgentState, secs: i64) -> LiveSession {
    LiveSession {
        tool: AgentTool::ClaudeCode,
        session: "s1".parse().expect("a session id"),
        cwd: PathBuf::from("/Users/you/sources/rune"),
        branch: Some("router".into()),
        state,
        since: ago_secs(secs),
        started: ago_secs(secs + 600),
        last_event: ago_secs(secs),
        note: NoteId::generate(),
        detail: Default::default(),
    }
}

fn say(text: &str) -> Option<Excerpt> {
    Some(Excerpt::new(text).expect("an excerpt"))
}

fn done(reason: DoneReason, secs: i64) -> LiveSession {
    session(AgentState::Done { reason }, secs)
}

#[test]
fn a_session_with_no_detail_is_headed_by_its_place_and_never_repeats_it() {
    let card = Card::new(&session(AgentState::WaitingOnYou, 180), now());
    assert_eq!(card.headline, "rune/router");
    assert_eq!(card.detail, "needs you");
    let card = Card::new(&session(AgentState::Running, 720), now());
    assert_eq!(card.detail, "running 12m");
    let card = Card::new(&done(DoneReason::Stopped, 300), now());
    assert_eq!(card.detail, "finished turn 5m ago");
}

#[test]
fn a_waiting_card_says_what_it_asks_and_where() {
    let mut live = session(AgentState::WaitingOnYou, 190);
    live.detail.title = say("Fix router race");
    live.detail.ask = say("Bash: cargo test");
    let card = Card::new(&live, now());
    assert_eq!(card.status, Status::Waiting);
    assert_eq!(card.headline, "Fix router race");
    assert_eq!(card.detail, "needs you · Bash: cargo test · rune/router");
    assert_eq!(card.time, "3m");
    assert_eq!(
        card.line.text,
        "Fix router race needs you · 3m · Bash: cargo test"
    );
}

#[test]
fn a_running_card_counts_from_the_turn_start_not_the_last_state_change() {
    let mut live = session(AgentState::Running, 60);
    live.detail.title = say("Agents tab summary");
    live.detail.prompt = say("make the summary say what each session is doing");
    live.detail.turn_started = Some(ago_secs(12 * 60 + 20));
    let card = Card::new(&live, now());
    assert_eq!(
        card.detail,
        "running 12m · “make the summary say what each session is doing” · rune/router"
    );
    assert_eq!(
        card.line.text,
        "Agents tab summary has run 12m on “make the summary say what…”"
    );
    live.detail.turn_started = None;
    assert_eq!(Card::new(&live, now()).time, "1m", "falls back to since");
}

#[test]
fn a_done_card_labels_the_reply_as_the_last_reply() {
    let mut live = done(DoneReason::Stopped, 300);
    live.detail.title = say("Assess read models");
    live.detail.reply = say("Found two slow queries");
    let card = Card::new(&live, now());
    assert_eq!(
        card.detail,
        "finished turn 5m ago · last reply: “Found two slow queries”"
    );
    assert_eq!(card.line.text, "Assess read models finished 5m ago");
    live.detail.reply = None;
    assert_eq!(
        Card::new(&live, now()).detail,
        "finished turn 5m ago · rune/router",
        "a titled card with no reply still says where"
    );
}

#[test]
fn every_done_reason_has_its_own_words() {
    for (reason, want) in [
        (DoneReason::Stopped, "finished turn 2m ago"),
        (DoneReason::Interrupted, "interrupted 2m ago"),
        (DoneReason::Stale, "no recent events 2m ago"),
        (DoneReason::Ended("logout".into()), "ended 2m ago"),
    ] {
        assert_eq!(Card::new(&done(reason, 120), now()).detail, want);
    }
    assert_eq!(
        Card::new(&done(DoneReason::Stopped, 10), now()).detail,
        "finished turn just now"
    );
}

#[test]
fn cards_a_few_seconds_apart_are_equal() {
    let mut live = session(AgentState::Running, 125);
    live.detail.turn_started = Some(ago_secs(125));
    let later = Timestamp::from_second(1_800_000_000 + 20).expect("a time");
    assert_eq!(Card::new(&live, now()), Card::new(&live, later));
}

#[test]
fn the_summary_orders_waiting_running_finished_and_stops_at_three() {
    let cards: Vec<Card> = [
        session(AgentState::WaitingOnYou, 60),
        session(AgentState::Running, 120),
        done(DoneReason::Stopped, 300),
        done(DoneReason::Stopped, 600),
    ]
    .iter()
    .map(|live| Card::new(live, now()))
    .collect();
    let lines = summary(&cards);
    assert_eq!(lines.len(), 3);
    assert!(lines[0].text.contains("needs you"));
    assert!(lines[1].text.contains("has run"));
    assert!(lines[2].text.contains("finished"));
}

#[test]
fn the_summary_is_not_empty_while_only_finished_sessions_exist() {
    let cards = [Card::new(&done(DoneReason::Stopped, 300), now())];
    let lines = summary(&cards);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text, "rune/router finished 5m ago");
    assert!(!lines[0].text.contains("No agents running"));
}

#[test]
fn the_label_counts_states() {
    let card = |live| Card::new(&live, now());
    assert_eq!(label(&[]), "Agents");
    assert_eq!(
        label(&[
            card(session(AgentState::WaitingOnYou, 5)),
            card(session(AgentState::Running, 5)),
            card(session(AgentState::Running, 5)),
            card(done(DoneReason::Stopped, 5)),
        ]),
        "1 waiting on you · 2 agents running"
    );
    assert_eq!(
        label(&[card(session(AgentState::Running, 5))]),
        "1 agent running"
    );
    assert_eq!(
        label(&[card(done(DoneReason::Stopped, 5))]),
        "1 finished recently"
    );
}

#[test]
fn elapsed_formats_minutes_and_hours() {
    for (secs, want) in [
        (-5, "<1m"),
        (0, "<1m"),
        (59, "<1m"),
        (60, "1m"),
        (719, "11m"),
        (3599, "59m"),
        (3600, "1h"),
        (3900, "1h 5m"),
        (86399, "23h 59m"),
        (86400 * 2, "2d"),
    ] {
        assert_eq!(elapsed(secs), want, "{secs} s");
    }
    assert_eq!(ago(30), "just now");
    assert_eq!(ago(7200), "2h ago");
}

#[test]
fn a_question_reads_as_a_short_quote_without_the_tool_name() {
    let mut live = session(AgentState::WaitingOnYou, 190);
    live.detail.title = say("Java 17 RCE");
    live.detail.ask = say(
        "AskUserQuestion: Corretto has a fixed build (25.0.5.1.2) but no image yet; it's probably hours away.",
    );
    let card = Card::new(&live, now());
    assert!(
        !card.line.text.contains("AskUserQuestion"),
        "{}",
        card.line.text
    );
    let starts = "Java 17 RCE needs you · 3m · “Corretto has a fixed build";
    assert!(card.line.text.starts_with(starts), "{}", card.line.text);
    assert!(card.line.text.chars().count() < 100, "{}", card.line.text);
    assert!(
        card.detail.starts_with("needs you · “Corretto"),
        "{}",
        card.detail
    );
}
