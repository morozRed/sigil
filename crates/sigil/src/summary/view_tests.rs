use super::*;
use crate::summary::fixtures::{self, note, zoned};

const NOW: &str = "2026-11-20T20:00:00Z";

fn reduce(state: &mut State, reply: &str, at: &[&str]) {
    fixtures::reduce(state, reply, &[note(at[0], at[0])]);
}

fn open(state: &mut State, title: &str, at: &str) {
    reduce(
        state,
        &format!(
            r#"{{"threads": [{{"id": "+1", "title": "{title}", "status": "open", "cite": ["n1"]}}]}}"#
        ),
        &[at],
    );
}

#[test]
fn an_open_thread_rests_after_seven_days_without_a_day_count() {
    let mut state = State::default();
    open(&mut state, "Pricing page copy", "2026-11-12T09:00:00Z");
    open(
        &mut state,
        "Northwind invoice export",
        "2026-11-13T09:00:00Z",
    );
    let brief = Brief::derive(&state, &zoned(NOW), &[]);
    assert_eq!(
        brief
            .streams
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["Northwind invoice export"]
    );
    assert_eq!(
        brief
            .resting
            .iter()
            .map(|r| r.title.as_str())
            .collect::<Vec<_>>(),
        ["Pricing page copy"]
    );
    assert!(
        brief.resting[0].meta.is_empty(),
        "resting threads carry no guilt day count"
    );
}

#[test]
fn landed_shows_for_seven_days_and_dropped_never_shows() {
    let mut state = State::default();
    for (title, at) in [
        ("Older done", "2026-11-13T09:00:00Z"),
        ("Router race fixed", "2026-11-14T09:00:00Z"),
        ("Retry policy answered", "2026-11-19T09:00:00Z"),
        ("Draft restore fixed", "2026-11-20T09:00:00Z"),
        ("Old idea", "2026-11-20T10:00:00Z"),
    ] {
        open(&mut state, title, "2026-11-10T09:00:00Z");
        let id = state.threads().last().unwrap().id;
        let status = if title == "Old idea" {
            "dropped"
        } else {
            "done"
        };
        reduce(
            &mut state,
            &format!(r#"{{"threads": [{{"id": "{id}", "status": "{status}", "cite": ["n1"]}}]}}"#),
            &[at],
        );
    }
    let brief = Brief::derive(&state, &zoned(NOW), &[]);
    let landed: Vec<(&str, &str)> = brief
        .landed
        .iter()
        .map(|l| (l.title.as_str(), l.when.as_str()))
        .collect();
    assert_eq!(
        landed,
        [
            ("Draft restore fixed", "today"),
            ("Retry policy answered", "yesterday"),
            ("Router race fixed", "Sat"),
        ]
    );
    assert!(!brief.to_text().contains("Old idea"));
    assert!(!brief.to_text().contains("Older done"));
}

#[test]
fn streams_group_threads_and_surface_who_has_the_ball() {
    let mut state = State::default();
    fixtures::reduce(
        &mut state,
        r#"{
            "streams": [
                {"id": "~1", "name": "Reporting speed-up", "gist": "Prep shadow test for reporting table", "cite": ["n1"]},
                {"id": "~2", "name": "Integrations", "gist": "CSV in review · mappers next", "cite": ["n1"]},
                {"id": "~3", "name": "Codebase cleanup", "gist": "Sessions on tests and auth", "cite": ["n1"]}
            ],
            "threads": [
                {"id": "+1", "title": "Shadow testing", "status": "open", "with": "you", "stream": "~1", "due": "2026-11-20", "cite": ["n1"]},
                {"id": "+2", "title": "CSV import", "status": "open", "with": "Noor", "stream": "~2", "cite": ["n1"]},
                {"id": "+3", "title": "Mappers refactor", "status": "open", "with": "you", "stream": "~2", "cite": ["n1"]},
                {"id": "+4", "title": "Tests review", "status": "open", "with": "agent", "stream": "~3", "cite": ["n1"]},
                {"id": "+5", "title": "Auth cleanup", "status": "open", "with": "agent", "stream": "~3", "cite": ["n1"]}
            ]
        }"#,
        &[note("day", "2026-11-20T18:00:00Z")],
    );
    let brief = Brief::derive(&state, &zoned(NOW), &[]);
    assert_eq!(brief.headline, "Fri evening · 1 due · 2 with agents");
    let rows: Vec<(&str, &str, bool)> = brief
        .streams
        .iter()
        .map(|s| (s.name.as_str(), s.meta.as_str(), s.yours))
        .collect();
    assert_eq!(
        rows,
        [
            ("Reporting speed-up", "due today", true),
            ("Integrations", "Noor · you", true),
            ("Codebase cleanup", "2 agents", false),
        ]
    );
    let s2 = StreamId::parse("s2").unwrap();
    assert_eq!(
        brief.pickable(None, false),
        [
            SummaryPick::Stream(StreamId::parse("s1").unwrap()),
            SummaryPick::Stream(s2),
            SummaryPick::Stream(StreamId::parse("s3").unwrap()),
        ]
    );
    let expanded = brief.pickable(Some(s2), false);
    assert_eq!(expanded.len(), 5, "expanding s2 inserts its 2 threads");
    assert_eq!(
        expanded[2],
        SummaryPick::Thread(ThreadId::parse("t3").unwrap()),
        "user-owned thread leads inside the stream"
    );
}

#[test]
fn agent_only_ungrouped_threads_rest_and_never_enter_user_streams() {
    let mut state = State::default();
    fixtures::reduce(
        &mut state,
        r#"{"threads": [
            {"id": "+1", "title": "Export cleanup", "status": "open", "cite": ["n1"]},
            {"id": "+2", "title": "Parser docs", "status": "open", "cite": ["n2"]}
        ]}"#,
        &[
            fixtures::session_note("agent", "2026-11-20T09:00:00Z"),
            note("mine", "2026-11-20T09:30:00Z"),
        ],
    );
    let brief = Brief::derive(&state, &zoned(NOW), &[]);
    assert_eq!(
        brief
            .streams
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["Parser docs"]
    );
    assert_eq!(
        brief
            .resting
            .iter()
            .map(|r| r.title.as_str())
            .collect::<Vec<_>>(),
        ["Export cleanup"]
    );
    assert!(!brief.resting[0].yours);
}

#[test]
fn text_is_clean_and_published_formats_as_of() {
    let mut state = State::default();
    reduce(
        &mut state,
        r#"{"threads": [
            {"id": "+1", "title": "Benchmark the plugin", "status": "open", "cite": ["n1"]},
            {"id": "+2", "title": "Router race fixed", "status": "done", "cite": ["n1"]}
        ]}"#,
        &["2026-11-20T09:00:00Z"],
    );
    let waiting = ["claude-code in northwind".to_owned()];
    let published = Published::of(&state, &zoned(NOW), &waiting);
    let text = published.brief.to_text();
    assert!(text.contains("Fri evening · 1 landed this week"), "{text}");
    assert!(
        text.contains("claude-code in northwind is waiting on you."),
        "{text}"
    );
    assert!(text.contains("Benchmark the plugin · you"), "{text}");
    assert!(text.contains("Landed: Router race fixed · today"), "{text}");
    assert_eq!(published.as_of.as_deref(), Some("09:00"));
    assert_eq!(Brief::default().to_text(), "Nothing open.\n");
    let later = Published::of(&state, &zoned("2026-11-23T09:00:00Z"), &[]);
    assert_eq!(later.panel_date.as_deref(), Some("20 Nov 2026 · 09:00"));
}

#[test]
fn a_due_day_is_said_gently_from_the_day_the_summary_shows() {
    let today: jiff::civil::Date = "2026-11-20".parse().unwrap();
    let say = |day: &str| super::when_due(day.parse().unwrap(), today);
    assert_eq!(say("2026-11-20"), "due today");
    assert_eq!(say("2026-11-21"), "due tomorrow");
    assert_eq!(say("2026-11-24"), "due Tue");
    assert_eq!(say("2026-12-04"), "due 4 Dec");
    assert_eq!(
        say("2026-11-19"),
        "from Thu",
        "gentle carryover, never overdue"
    );
    assert_eq!(say("2026-11-10"), "from 10 Nov");
}
