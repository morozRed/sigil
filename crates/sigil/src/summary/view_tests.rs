use super::*;
use crate::summary::fixtures::{self, note, zoned};

const NOW: &str = "2026-11-20T12:00:00Z";

/// Applies a reply to one note made at `at`.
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

fn titles(sections: &Sections, section: Section) -> Vec<String> {
    sections
        .iter()
        .find(|block| block.section == section)
        .map(|block| {
            block
                .rows
                .iter()
                .map(|row| format!("{}{}", row.title, row.after_title().unwrap_or_default()))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn an_open_thread_goes_quiet_after_seven_days() {
    let mut state = State::default();
    open(&mut state, "Pricing page copy", "2026-11-12T09:00:00Z");
    open(
        &mut state,
        "Northwind invoice export",
        "2026-11-13T09:00:00Z",
    );
    let sections = Sections::derive(&state, &zoned(NOW), &[]);
    assert_eq!(
        titles(&sections, Section::Open),
        ["Northwind invoice export"]
    );
    assert_eq!(
        titles(&sections, Section::Quiet),
        ["Pricing page copy · 8 days"]
    );
}

#[test]
fn done_shows_for_three_days_and_dropped_never_shows() {
    let mut state = State::default();
    for (title, at) in [
        ("Router race fixed", "2026-11-17T09:00:00Z"),
        ("Focus return shipped", "2026-11-18T09:00:00Z"),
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
    let sections = Sections::derive(&state, &zoned(NOW), &[]);
    assert_eq!(
        titles(&sections, Section::Done),
        [
            "Draft restore fixed · today",
            "Retry policy answered · yesterday",
            "Focus return shipped · Wed"
        ]
    );
    assert!(
        sections
            .iter()
            .all(|block| block.rows.iter().all(|row| row.title != "Old idea"))
    );
}

#[test]
fn plan_numbers_its_items_checks_done_ones_and_hides_a_past_day() {
    let mut state = State::default();
    reduce(
        &mut state,
        r#"{"threads": [
            {"id": "+1", "title": "Benchmark the plugin", "status": "open", "cite": ["n1"]},
            {"id": "+2", "title": "Answer Priya on retries", "status": "done", "cite": ["n1"]},
            {"id": "+3", "title": "Review the Northwind import", "status": "open", "cite": ["n1"]},
            {"id": "+4", "title": "Skip the offsite deck", "status": "dropped", "cite": ["n1"]}
        ], "plan": {"day": "2026-11-21", "items": ["+1", "+2", "+4", "+3"]}}"#,
        &["2026-11-20T09:00:00Z"],
    );
    let sections = Sections::derive(&state, &zoned(NOW), &[]);
    let plan = sections
        .iter()
        .find(|b| b.section == Section::Plan)
        .unwrap();
    assert_eq!(plan.label, "Plan · Sat 21 Nov");
    let marks: Vec<Mark> = plan.rows.iter().map(|row| row.mark).collect();
    assert_eq!(marks, [Mark::Number(1), Mark::Check, Mark::Number(3)]);
    assert!(plan.rows[1].dim);
    assert!(
        titles(&sections, Section::Open).is_empty() && titles(&sections, Section::Done).is_empty(),
        "planned threads show once"
    );

    let saturday = Sections::derive(&state, &zoned("2026-11-21T08:00:00Z"), &[]);
    assert_eq!(
        saturday
            .iter()
            .find(|b| b.section == Section::Plan)
            .unwrap()
            .label,
        "Plan"
    );
    let sunday = Sections::derive(&state, &zoned("2026-11-22T08:00:00Z"), &[]);
    assert!(titles(&sunday, Section::Plan).is_empty());
    assert_eq!(
        titles(&sunday, Section::Open),
        ["Review the Northwind import", "Benchmark the plugin"],
        "a past plan's open items fall back to Open"
    );
    assert_eq!(
        titles(&sunday, Section::Done),
        ["Answer Priya on retries · Fri"]
    );
}

#[test]
fn now_shows_on_its_day_while_its_thread_is_open_and_leaves_open() {
    let mut state = State::default();
    reduce(
        &mut state,
        r#"{"threads": [
            {"id": "+1", "title": "Benchmark the plugin", "status": "doing", "cite": ["n1"]},
            {"id": "+2", "title": "Northwind export", "status": "open", "next": "send the draft", "cite": ["n1"]},
            {"id": "+3", "title": "Answer Priya", "status": "open", "due": "2026-11-21", "cite": ["n1"]}
        ], "now": "+1"}"#,
        &["2026-11-20T09:00:00Z"],
    );
    let sections = Sections::derive(&state, &zoned(NOW), &[]);
    assert_eq!(titles(&sections, Section::Now), ["Benchmark the plugin"]);
    assert_eq!(
        titles(&sections, Section::Open),
        ["Answer Priya · due tomorrow", "Northwind export"],
        "a line holds the title and a short tail, never the next step"
    );
    let open = sections
        .iter()
        .find(|block| block.section == Section::Open)
        .unwrap();
    let details: Vec<Option<&str>> = open.rows.iter().map(|r| r.detail.as_deref()).collect();
    assert_eq!(
        details,
        [None, Some("next: send the draft")],
        "the next step is what a picked line opens to"
    );
    let tomorrow = Sections::derive(&state, &zoned("2026-11-21T08:00:00Z"), &[]);
    assert!(titles(&tomorrow, Section::Now).is_empty());
    assert_eq!(
        titles(&tomorrow, Section::Open)[0],
        "Benchmark the plugin",
        "doing first"
    );
    reduce(
        &mut state,
        r#"{"threads": [{"id": "t1", "status": "done", "cite": ["n1"]}]}"#,
        &["2026-11-20T11:00:00Z"],
    );
    assert!(titles(&Sections::derive(&state, &zoned(NOW), &[]), Section::Now).is_empty());
}

#[test]
fn every_open_thread_shows_since_the_panel_scrolls() {
    let mut state = State::default();
    for n in 0..8 {
        open(
            &mut state,
            &format!("Thread {n}"),
            &format!("2026-11-19T0{n}:00:00Z"),
        );
    }
    let open = titles(&Sections::derive(&state, &zoned(NOW), &[]), Section::Open);
    assert_eq!(open.len(), 8);
    assert_eq!(open[0], "Thread 7");
    assert_eq!(open[7], "Thread 0");
}

#[test]
fn a_plan_of_one_item_has_no_number() {
    let mut state = State::default();
    reduce(
        &mut state,
        r#"{"threads": [
            {"id": "+1", "title": "Benchmark the plugin", "status": "open", "cite": ["n1"]},
            {"id": "+2", "title": "Skip the offsite deck", "status": "dropped", "cite": ["n1"]}
        ], "plan": {"day": "2026-11-20", "items": ["+1", "+2"]}}"#,
        &["2026-11-20T09:00:00Z"],
    );
    let sections = Sections::derive(&state, &zoned(NOW), &[]);
    let plan = sections
        .iter()
        .find(|b| b.section == Section::Plan)
        .unwrap();
    let marks: Vec<Mark> = plan.rows.iter().map(|row| row.mark).collect();
    assert_eq!(marks, [Mark::None], "a dropped item does not count");
    assert_eq!(sections.to_text(), "Plan\n  Benchmark the plugin\n");
}

#[test]
fn text_is_section_lines_with_two_space_items_and_skips_empty_sections() {
    let mut state = State::default();
    reduce(
        &mut state,
        r#"{"threads": [
            {"id": "+1", "title": "Benchmark the plugin", "status": "open", "cite": ["n1"]},
            {"id": "+2", "title": "Answer Priya on retries", "status": "done", "cite": ["n1"]},
            {"id": "+3", "title": "Router race fixed", "status": "done", "cite": ["n1"]}
        ], "plan": {"day": "2026-11-20", "items": ["+1", "+2"]}}"#,
        &["2026-11-20T09:00:00Z"],
    );
    let waiting = ["claude-code in northwind".to_owned()];
    let published = Published::of(&state, &zoned(NOW), &waiting);
    assert_eq!(
        published.sections.to_text(),
        "Plan\n  1. Benchmark the plugin\n  ✓ Answer Priya on retries\nWaiting\n  claude-code in northwind is waiting on you.\nDone recently\n  Router race fixed · today\n"
    );
    assert_eq!(published.as_of.as_deref(), Some("09:00"));
    assert_eq!(Sections::default().to_text(), "Nothing open.\n");
    let later = Published::of(&state, &zoned("2026-11-23T09:00:00Z"), &[]);
    assert_eq!(later.as_of.as_deref(), Some("Fri 09:00"));
}

#[test]
fn a_thread_only_sessions_cite_shows_from_agents_and_never_as_open() {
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
    let sections = Sections::derive(&state, &zoned(NOW), &[]);
    assert_eq!(titles(&sections, Section::Open), ["Parser docs"]);
    assert_eq!(titles(&sections, Section::Agents), ["Export cleanup"]);
    let picked: Vec<_> = sections.threads().map(|row| row.title.as_str()).collect();
    assert_eq!(picked, ["Parser docs", "Export cleanup"]);
}

#[test]
fn now_and_the_plan_sharing_a_thread_pick_it_once() {
    let mut state = State::default();
    reduce(
        &mut state,
        r#"{"threads": [
            {"id": "+1", "title": "Benchmark the plugin", "status": "doing", "cite": ["n1"]},
            {"id": "+2", "title": "Answer Priya", "status": "open", "cite": ["n1"]}
        ], "now": "+1", "plan": {"day": "2026-11-20", "items": ["+1", "+2"]}}"#,
        &["2026-11-20T09:00:00Z"],
    );
    let sections = Sections::derive(&state, &zoned(NOW), &[]);
    let picked: Vec<_> = sections.threads().map(|row| row.title.as_str()).collect();
    assert_eq!(picked, ["Benchmark the plugin", "Answer Priya"]);
}

#[test]
fn a_due_day_is_said_from_the_day_the_summary_shows() {
    let today: jiff::civil::Date = "2026-11-20".parse().unwrap();
    let say = |day: &str| super::when_due(day.parse().unwrap(), today);
    assert_eq!(
        say("2026-11-20"),
        "due today",
        "a tomorrow written yesterday"
    );
    assert_eq!(say("2026-11-21"), "due tomorrow");
    assert_eq!(say("2026-11-24"), "due Tue");
    assert_eq!(say("2026-12-04"), "due 4 Dec");
    assert_eq!(say("2026-11-19"), "overdue since Thu 19 Nov");
}
