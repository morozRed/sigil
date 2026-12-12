use std::path::PathBuf;
use std::time::Instant;

use rune::{Key, KeyEvent, Mods};

use super::super::hint::HintState;
use super::super::state::{Effect, Panel};
use super::super::tabs::View;
use super::super::tabs::notes::{Day, Row};
use crate::summary::view::{Brief, Published, StreamRow, SummaryPick, ThreadRow};
use crate::summary::worker::TodaySummary;
use crate::summary::{StreamId, ThreadId};

fn thread(id: u32, title: &str, detail: &str) -> ThreadRow {
    ThreadRow {
        id: ThreadId::parse(&format!("t{id}")).unwrap(),
        title: title.to_owned(),
        meta: String::new(),
        yours: true,
        detail: detail.to_owned(),
        latest_capture: None,
        latest_capture_at: None,
    }
}

fn stream_id() -> StreamId {
    StreamId::parse("s1").unwrap()
}

fn summary() -> TodaySummary {
    let nested = StreamRow {
        stream: Some(stream_id()),
        standalone: None,
        name: "Integrations".to_owned(),
        gist: String::new(),
        meta: String::new(),
        yours: true,
        threads: vec![
            thread(1, "CSV import", "next: review"),
            thread(2, "Mappers", ""),
        ],
    };
    let alone = StreamRow {
        stream: None,
        standalone: Some(thread(3, "Parser docs", "1 note · Fri")),
        name: "Parser docs".to_owned(),
        gist: String::new(),
        meta: String::new(),
        yours: true,
        threads: Vec::new(),
    };
    TodaySummary::showing(Published {
        brief: Brief {
            streams: vec![nested, alone],
            resting: vec![thread(4, "Old idea", "")],
            ..Brief::default()
        },
        as_of: None,
        panel_date: None,
        sources: Default::default(),
        by_original: Default::default(),
        updated: None,
        note_streams: Default::default(),
        reduced: Default::default(),
    })
}

fn panel() -> Panel {
    Panel::new(Instant::now(), None, HintState::default())
}

fn copy(panel: &mut Panel) -> Option<Vec<Effect>> {
    panel.on_field_key(&KeyEvent {
        key: Key::Command('c'),
        mods: Mods {
            cmd: true,
            logo: true,
            ..Mods::default()
        },
    })
}

fn copied(words: &str) -> Option<Vec<Effect>> {
    Some(vec![Effect::Copy(words.to_owned())])
}

fn with_a_note() -> Panel {
    let mut panel = panel();
    panel.tabs.notes.show(Day::today(vec![Row {
        path: PathBuf::from("/notes/a.md"),
        id: None,
        key: "a".to_owned(),
        time: "09:00".to_owned(),
        text: "first line\nsecond".to_owned(),
    }]));
    panel
}

#[test]
fn a_picked_note_copies_with_its_path() {
    let mut p = with_a_note();
    assert_eq!(copy(&mut p), None, "nothing picked");
    p.press_note_row(PathBuf::from("/notes/a.md"));
    assert_eq!(
        copy(&mut p),
        copied("first line\nsecond\n\n(sigil note: /notes/a.md)")
    );
}

#[test]
fn a_typed_line_keeps_the_system_copy() {
    let mut p = with_a_note();
    p.press_note_row(PathBuf::from("/notes/a.md"));
    p.edit.insert(" ");
    assert_eq!(copy(&mut p), None);
}

#[test]
fn threads_and_streams_copy_with_what_surrounds_them() {
    let mut p = panel();
    p.tabs.today_summary = summary();
    p.tabs.set_view(View::Summary);
    assert_eq!(copy(&mut p), None, "nothing picked");

    let id = |n: u32| ThreadId::parse(&format!("t{n}")).unwrap();
    p.press_summary_stream(stream_id());
    assert_eq!(
        copy(&mut p),
        copied("Integrations\n- CSV import\n- Mappers")
    );
    p.tabs.picked_summary = Some(SummaryPick::Thread(id(1)));
    assert_eq!(
        copy(&mut p),
        copied("CSV import\nnext: review\n(stream: Integrations)")
    );
    p.tabs.picked_summary = Some(SummaryPick::Thread(id(3)));
    assert_eq!(copy(&mut p), copied("Parser docs\n1 note · Fri"));
    p.tabs.picked_summary = Some(SummaryPick::Thread(id(4)));
    assert_eq!(copy(&mut p), copied("Old idea"));
}
