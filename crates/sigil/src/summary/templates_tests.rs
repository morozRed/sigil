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
