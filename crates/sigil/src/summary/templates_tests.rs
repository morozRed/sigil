use super::*;

#[test]
fn hooks_show_the_next_runs() {
    let lines = hooks([
        ("Morning brief", "08:30", None),
        ("Changelog", "18:00", Some("tomorrow")),
    ]);
    assert_eq!(lines[0].text, "Morning brief at 8:30.");
    assert_eq!(lines[1].text, "Changelog at 18:00 tomorrow.");
    assert_eq!(hooks([]), [Line::plain("No hooks scheduled.")]);
}

#[test]
fn an_agent_written_line_keeps_emphasis_and_never_shows_as_waiting() {
    let outcome = Line::styled("The router race is **fixed.**");
    assert_eq!(outcome.text, "The router race is fixed.");
    assert_eq!(outcome.spans, [(19..25, Tone::Highlight)]);
    let agent = Line::styled("**codex** needs one answer from you.");
    assert_eq!(agent.text, "codex needs one answer from you.");
    assert_eq!(agent.spans, [(0..5, Tone::Highlight)]);
}
