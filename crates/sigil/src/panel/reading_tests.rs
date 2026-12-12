use super::*;
use crate::summary::{
    NoteKey,
    fixtures::{id, zoned},
};
use sigil_index::Capture;

fn original(n: u32, title: &str, parent: Option<u32>) -> Capture {
    let created = format!("2026-11-{n:02}T08:00:00Z").parse().unwrap();
    Capture {
        id: Some(id(n)),
        created,
        stamp: created,
        parent: parent.map(id),
        path: Default::default(),
        separate: false,
        title: title.into(),
        intent: None,
    }
}

fn reading(notes: Vec<Capture>) -> Vec<Thought> {
    let mut tabs = TabsState::default();
    tabs.notes.by_key = notes
        .iter()
        .enumerate()
        .map(|(i, c)| (NoteKey::Id(c.id.unwrap()), i))
        .collect();
    tabs.notes.connections = connections::Connections::build(&notes);
    tabs.notes.captures = notes;
    derive(&tabs, &zoned("2026-11-20T12:00:00Z"))
}

#[test]
fn a_linked_closure_hides_uncited_follow_ups_until_a_new_capture() {
    let chain = vec![
        original(18, "Done: First draft", Some(14)),
        original(16, "The margins should be wider", Some(14)),
        original(14, "What makes the layout uneven?", None),
    ];
    assert!(reading(chain.clone()).is_empty());
    let rows = reading([vec![original(19, "Try a smaller page", Some(16))], chain].concat());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id(19));
}

#[test]
fn an_answer_is_the_way_back_to_the_question() {
    let rows = reading(vec![
        original(19, "Soft rock erodes faster", Some(1)),
        original(1, "Why does the river bend?", None),
    ]);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].section == Section::Continue);
    assert!(
        rows[0]
            .context
            .as_ref()
            .unwrap()
            .contains("Why does the river bend?")
    );
}

#[test]
fn no_agent_is_needed_to_revisit_an_older_subject() {
    let rows = reading(vec![
        original(20, "The reporting query can be tested", None),
        original(15, "A separate subject", None),
        original(1, "Reporting query scans every month", None),
    ]);
    assert_eq!(rows.len(), 3);
    assert!(rows[2].section == Section::Resurface);
    assert!(rows[2].context.is_some());
}
