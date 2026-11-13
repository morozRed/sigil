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
