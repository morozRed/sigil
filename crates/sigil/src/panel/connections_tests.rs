use super::*;
fn capture(title: &str) -> Capture {
    Capture {
        id: Some(NoteId::generate()),
        parent: None,
        separate: false,
        path: Default::default(),
        created: Default::default(),
        stamp: Default::default(),
        intent: None,
        title: title.into(),
    }
}
#[test]
fn same_minute_is_weak_and_a_shared_subject_is_only_a_suggestion() {
    let a = capture("Reporting query scans every account");
    let b = capture("Maybe filter the reporting query first");
    let c = capture("Maybe filter the river water first");
    let d = capture("Maybe switch to another account");
    let [one, two, three, four] = [&a, &b, &c, &d].map(|c| c.id.unwrap());
    let graph = Connections::build(&[a, b, c, d]);
    assert_eq!(graph.suggestions[&one], [two]);
    assert!(!graph.suggestions.contains_key(&three));
    assert!(!graph.suggestions.contains_key(&four));
}
#[test]
fn explicit_cycles_terminate_and_a_missing_parent_is_not_a_bridge() {
    let mut a = capture("Could we build a bridge?");
    let mut b = capture("We decided to use a ferry");
    let mut c = capture("Idea: collect tickets");
    let d = capture("The water is cold");
    assert_eq!(
        [&a, &b, &c, &d].map(kind),
        [
            Kind::Question,
            Kind::Decision,
            Kind::Idea,
            Kind::Observation
        ]
    );
    a.parent = b.id;
    b.parent = a.id;
    c.parent = Some(NoteId::generate());
    let mut ids = BTreeSet::from([a.id.unwrap()]);
    let expected = BTreeSet::from([a.id.unwrap(), b.id.unwrap()]);
    let notes = [a, b, c, d];
    Connections::build(&notes).linked(&mut ids, |id| notes.iter().find(|c| c.id == Some(id)));
    assert_eq!(ids, expected);
}
