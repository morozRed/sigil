use super::*;

#[test]
fn waiting_is_warned_and_running_has_no_guessed_progress() {
    let lines = agents([
        ("codex", AgentState::Waiting),
        ("claude-code", AgentState::Running("rune/docs")),
        ("codex", AgentState::Done),
    ]);
    assert_eq!(lines[0].text, "codex needs one answer from you.");
    assert_eq!(lines[0].spans.last().unwrap().1, Tone::Waiting);
    assert_eq!(lines[1].text, "claude-code is running in rune/docs.");
    assert_eq!(lines.len(), 2);
}

#[test]
fn hooks_show_the_next_runs() {
    let lines = hooks([
        ("Morning brief", "08:30", None),
        ("Changelog", "18:00", Some("tomorrow")),
    ]);
    assert_eq!(lines[0].text, "Morning brief at 8:30.");
    assert_eq!(lines[1].text, "Changelog at 18:00 tomorrow.");
    assert_eq!(hooks([]), [Line::plain("No hooks scheduled.")]);
    assert_eq!(agents([]), [Line::plain("No agents running.")]);
}

#[test]
fn note_and_agent_summaries_keep_emphasis_and_highlight_waiting() {
    let outcome = Line::styled("The router race is **fixed.**");
    assert_eq!(outcome.text, "The router race is fixed.");
    assert_eq!(outcome.spans, [(19..25, Tone::Highlight)]);
    let agent = Line::styled("**codex** needs one answer from you.");
    assert_eq!(agent.text, "codex needs one answer from you.");
    assert_eq!(
        agent.spans,
        [(0..5, Tone::Highlight), (5..32, Tone::Waiting)]
    );
    let brief = Line::styled("One review is waiting on you.");
    assert_eq!(brief.text, "One review is waiting on you.");
    assert_eq!(
        brief.spans,
        [(0..10, Tone::Highlight), (10..29, Tone::Waiting)]
    );
}
