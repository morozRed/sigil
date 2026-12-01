use std::cell::RefCell;

use serde_json::json;

use super::*;
use crate::summary::fixtures::{capture, edit, home, touch, zoned};

const PANEL: Run = Run::Advance {
    throttle: Some(Duration::from_secs(600)),
};

/// A deterministic agent: one open thread per new note, titled with the note's first words.
fn per_note(prompt: String) -> Option<Result<String, String>> {
    let (_, notes) = prompt.split_once("# New notes").unwrap();
    let threads: Vec<_> = notes
        .lines()
        .filter_map(|line| line.strip_prefix('['))
        .enumerate()
        .map(|(at, line)| {
            let (label, rest) = line.split_once("] ").unwrap();
            let (_, body) = rest.split_once(": ").unwrap();
            let title: String = body.chars().take(40).collect();
            json!({"id": format!("+{}", at + 1), "title": title, "status": "open", "cite": [label]})
        })
        .collect();
    Some(Ok(json!({ "threads": threads }).to_string()))
}

fn saved(paths: &Paths, file: &str) -> Option<State> {
    State::from_json(&std::fs::read_to_string(paths.state.join("summary").join(file)).ok()?)
}

fn long_notes(paths: &Paths) {
    let long = "word ".repeat(2_000);
    for n in 1..=12 {
        capture(
            paths,
            n,
            &format!("2026-11-12T09:{n:02}:00Z"),
            &format!("Note {n} {long}"),
        );
    }
}

#[test]
fn advance_reads_new_notes_in_batches_and_saves_after_each() {
    let home = home();
    long_notes(&home.paths);
    let asked = RefCell::new(0);
    let landed = RefCell::new(0);
    let ran = run(
        &home.paths,
        &zoned("2026-11-12T12:00:00Z"),
        Run::Advance { throttle: None },
        |prompt| {
            if *asked.borrow() == 1 {
                let first = saved(&home.paths, "state.json").expect("saved after batch one");
                assert!(!first.threads().is_empty() && first.threads().len() < 12);
            }
            *asked.borrow_mut() += 1;
            per_note(prompt)
        },
        |_| *landed.borrow_mut() += 1,
    )
    .unwrap();
    assert_eq!((*asked.borrow(), *landed.borrow()), (2, 2));
    assert_eq!(ran.published.brief.streams.len(), 12);
    let state = saved(&home.paths, "state.json").unwrap();
    assert_eq!(state.threads().len(), 12);
    assert_eq!(state.updated, Some("2026-11-12T12:00:00Z".parse().unwrap()));
}

#[test]
fn a_reply_that_is_not_json_fails_and_the_next_run_resumes_after_the_last_good_batch() {
    let home = home();
    long_notes(&home.paths);
    let now = zoned("2026-11-12T12:00:00Z");
    let mut calls = 0;
    let failed = run(
        &home.paths,
        &now,
        Run::Advance { throttle: None },
        |prompt| {
            calls += 1;
            if calls == 1 {
                per_note(prompt)
            } else {
                Some(Ok("You wrote twelve notes.".into()))
            }
        },
        |_| {},
    );
    assert!(matches!(failed, Err(RunError::Failed(_))));
    let first = saved(&home.paths, "state.json").unwrap();
    let kept = first.threads().len();
    assert!(kept > 0 && kept < 12);

    let mut prompts = Vec::new();
    run(
        &home.paths,
        &now,
        Run::Advance { throttle: None },
        |prompt| {
            prompts.push(prompt.clone());
            per_note(prompt)
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(prompts.len(), 1);
    assert!(
        !prompts[0].contains("captured: Note 1 "),
        "batch one is not asked again"
    );
    assert_eq!(
        saved(&home.paths, "state.json").unwrap().threads().len(),
        12
    );
}

#[test]
fn rebuild_twice_gives_the_same_state() {
    let home = home();
    capture(
        &home.paths,
        1,
        "2026-11-12T09:00:00Z",
        "Answer Priya on the retry policy.",
    );
    capture(
        &home.paths,
        2,
        "2026-11-12T10:00:00Z",
        "Northwind export moved to Friday.",
    );
    let now = zoned("2026-11-12T12:00:00Z");
    run(
        &home.paths,
        &now,
        Run::Advance { throttle: None },
        per_note,
        |_| {},
    )
    .unwrap();
    let file = home.paths.state.join("summary/state.json");
    run(&home.paths, &now, Run::Rebuild, per_note, |_| {}).unwrap();
    let once = std::fs::read_to_string(&file).unwrap();
    run(&home.paths, &now, Run::Rebuild, per_note, |_| {}).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), once);
    assert_eq!(saved(&home.paths, "state.json").unwrap().threads().len(), 2);
    assert!(!home.paths.state.join("summary/rebuild.json").exists());
}

#[test]
fn a_rebuild_stopped_halfway_leaves_state_json_alone_and_resumes() {
    let home = home();
    long_notes(&home.paths);
    let now = zoned("2026-11-12T12:00:00Z");
    run(
        &home.paths,
        &now,
        Run::Advance { throttle: None },
        per_note,
        |_| {},
    )
    .unwrap();
    let file = home.paths.state.join("summary/state.json");
    let before = std::fs::read_to_string(&file).unwrap();

    let mut calls = 0;
    run(
        &home.paths,
        &now,
        Run::Rebuild,
        |prompt| {
            calls += 1;
            (calls == 1).then(|| per_note(prompt)).flatten()
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    let partial = saved(&home.paths, "rebuild.json").unwrap();

    let mut prompts = Vec::new();
    run(
        &home.paths,
        &now,
        Run::Rebuild,
        |prompt| {
            prompts.push(prompt.clone());
            per_note(prompt)
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(prompts.len(), 1, "only the batches left are asked");
    assert!(prompts[0].contains(&format!("t{} open", partial.threads().len())));
    assert!(!home.paths.state.join("summary/rebuild.json").exists());
    assert_eq!(
        saved(&home.paths, "state.json").unwrap().threads().len(),
        12
    );
}

#[test]
fn a_state_file_from_another_version_rebuilds_into_state_json() {
    let home = home();
    let dir = home.paths.state.join("summary");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("state.json"), r#"{"format": 0, "lines": ["old"]}"#).unwrap();
    capture(
        &home.paths,
        1,
        "2026-11-12T09:00:00Z",
        "Benchmark the plugin's row cache.",
    );
    let mut prompts = Vec::new();
    run(
        &home.paths,
        &zoned("2026-11-12T12:00:00Z"),
        PANEL,
        |prompt| {
            prompts.push(prompt.clone());
            per_note(prompt)
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].contains("None yet.\n"));
    assert_eq!(saved(&home.paths, "state.json").unwrap().threads().len(), 1);
}

#[test]
fn at_reduces_in_memory_and_never_touches_state_summary() {
    let home = home();
    capture(
        &home.paths,
        1,
        "2026-11-12T09:00:00Z",
        "Answer Priya on the retry policy.",
    );
    capture(
        &home.paths,
        2,
        "2026-11-13T09:00:00Z",
        "Northwind export moved to Friday.",
    );
    let ran = run(
        &home.paths,
        &zoned("2026-11-12T12:00:00Z"),
        Run::At,
        per_note,
        |_| {},
    )
    .unwrap();
    assert_eq!(ran.published.brief.streams.len(), 1);
    assert_eq!(
        ran.published.brief.streams[0].name,
        "Answer Priya on the retry policy."
    );
    assert!(!home.paths.state.join("summary").exists());
    assert_eq!(
        first_prompt(&home.paths, &zoned("2026-11-12T12:00:00Z"), Run::At)
            .unwrap()
            .map(|prompt| prompt.contains("[n1] Thu 12 Nov 09:00 captured: Answer Priya")),
        Some(true)
    );
    assert!(!home.paths.state.join("summary").exists());
}

#[test]
fn a_held_lock_makes_the_panel_run_busy() {
    let home = home();
    capture(
        &home.paths,
        1,
        "2026-11-12T09:00:00Z",
        "Answer Priya on the retry policy.",
    );
    let dir = home.paths.state.join("summary");
    std::fs::create_dir_all(&dir).unwrap();
    let held = File::create(dir.join("lock")).unwrap();
    held.lock().unwrap();
    let busy = run(
        &home.paths,
        &zoned("2026-11-12T12:00:00Z"),
        PANEL,
        |_| panic!("a busy run asks nothing"),
        |_| {},
    );
    assert_eq!(busy.unwrap_err(), RunError::Busy);
    assert!(!dir.join("state.json").exists());
}

#[test]
fn the_panel_waits_out_the_throttle_before_asking_about_a_new_note() {
    let home = home();
    capture(
        &home.paths,
        1,
        "2026-11-12T09:00:00Z",
        "Answer Priya on the retry policy.",
    );
    run(
        &home.paths,
        &zoned("2026-11-12T09:01:00Z"),
        PANEL,
        per_note,
        |_| {},
    )
    .unwrap();
    capture(
        &home.paths,
        2,
        "2026-11-12T09:02:00Z",
        "Northwind export moved to Friday.",
    );
    run(
        &home.paths,
        &zoned("2026-11-12T09:06:00Z"),
        PANEL,
        |_| panic!("inside the throttle"),
        |_| {},
    )
    .unwrap();
    let mut asked = false;
    run(
        &home.paths,
        &zoned("2026-11-12T09:12:00Z"),
        PANEL,
        |prompt| {
            asked = true;
            per_note(prompt)
        },
        |_| {},
    )
    .unwrap();
    assert!(asked);
}

#[test]
fn an_edited_note_is_read_again_and_its_reply_can_close_the_thread() {
    let home = home();
    let path = capture(
        &home.paths,
        1,
        "2026-11-12T09:00:00Z",
        "Send Northwind the export by Friday.",
    );
    run(
        &home.paths,
        &zoned("2026-11-12T12:00:00Z"),
        Run::Advance { throttle: None },
        per_note,
        |_| {},
    )
    .unwrap();
    edit(
        &home.paths,
        &path,
        "2026-11-13T10:00:00Z",
        "Sent Northwind the export.",
    );
    let ran = run(
        &home.paths,
        &zoned("2026-11-13T12:00:00Z"),
        Run::Advance { throttle: None },
        |prompt| {
            assert!(
                prompt
                    .contains("captured (edited; threads t1 cite it): Sent Northwind the export.")
            );
            Some(Ok(
                r#"{"threads": [{"id": "t1", "status": "done", "cite": ["n1"]}]}"#.into(),
            ))
        },
        |_| {},
    )
    .unwrap();
    let state = saved(&home.paths, "state.json").unwrap();
    assert!(matches!(
        state.threads()[0].status,
        crate::summary::state::Status::Done { .. }
    ));
    assert!(!ran.published.brief.landed.is_empty());
}

#[test]
fn waiting_agents_come_from_the_live_state_and_never_from_the_reply() {
    let home = home();
    let live: sigil_agents::LiveSession = serde_json::from_value(json!({
        "tool": "claude-code",
        "session": "fake-session",
        "cwd": "/work/plugin",
        "state": "waiting_on_you",
        "since": "2026-11-12T08:50:00Z",
        "started": "2026-11-12T08:50:00Z",
        "last_event": "2026-11-12T08:50:00Z",
        "note": crate::summary::fixtures::id(9).to_string(),
    }))
    .unwrap();
    sigil_agents::LiveStore::new(&home.paths)
        .put(&live)
        .unwrap();
    let ran = run(
        &home.paths,
        &zoned("2026-11-12T09:00:00Z"),
        Run::At,
        |_| panic!("no notes"),
        |_| {},
    )
    .unwrap();
    assert!(
        ran.published
            .brief
            .to_text()
            .contains("Waiting\n  claude-code in plugin is waiting on you.\n")
    );
}

#[test]
fn a_note_copied_in_with_a_past_date_is_read_on_the_next_run_and_only_once() {
    let home = home();
    capture(
        &home.paths,
        1,
        "2026-11-12T10:00:00Z",
        "Answer Priya on the retry policy.",
    );
    let advance = Run::Advance { throttle: None };
    run(
        &home.paths,
        &zoned("2026-11-12T12:00:00Z"),
        advance,
        per_note,
        |_| {},
    )
    .unwrap();
    let synced = capture(
        &home.paths,
        2,
        "2026-11-11T09:00:00Z",
        "Northwind export moved to Friday.",
    );
    touch(&synced, "2026-11-12T13:00:00Z");
    capture(
        &home.paths,
        3,
        "2026-11-10T09:00:00Z",
        "Benchmark the plugin's row cache.",
    );
    let mut prompts = Vec::new();
    run(
        &home.paths,
        &zoned("2026-11-12T14:00:00Z"),
        advance,
        |prompt| {
            prompts.push(prompt.clone());
            per_note(prompt)
        },
        |_| {},
    )
    .unwrap();
    let prompt = prompts.concat();
    assert!(
        prompt.contains("captured: Northwind export moved"),
        "{prompt}"
    );
    assert!(
        prompt.contains("captured: Benchmark the plugin's row cache."),
        "a file that kept its old mtime is read too"
    );
    assert!(
        !prompt.contains("captured: Answer Priya"),
        "a read note is not asked again"
    );
    assert_eq!(saved(&home.paths, "state.json").unwrap().threads().len(), 3);
    run(
        &home.paths,
        &zoned("2026-11-12T15:00:00Z"),
        advance,
        |_| panic!("every note is read"),
        |_| {},
    )
    .unwrap();
}

#[test]
fn a_batch_whose_every_item_is_dropped_fails_and_its_notes_stay_new() {
    let home = home();
    capture(
        &home.paths,
        1,
        "2026-11-12T09:00:00Z",
        "Answer Priya on the retry policy.",
    );
    let now = zoned("2026-11-12T12:00:00Z");
    let advance = Run::Advance { throttle: None };
    let failed = run(
        &home.paths,
        &now,
        advance,
        |_| {
            Some(Ok(
                r#"{"threads": [{"id": "+1", "title": "Invented", "status": "open", "cite": ["n9"]}]}"#
                    .into(),
            ))
        },
        |_| {},
    );
    assert!(matches!(failed, Err(RunError::Failed(_))), "{failed:?}");
    let mut asked = false;
    run(
        &home.paths,
        &now,
        advance,
        |prompt| {
            asked = true;
            assert!(prompt.contains("captured: Answer Priya"));
            per_note(prompt)
        },
        |_| {},
    )
    .unwrap();
    assert!(asked, "the retry reads the note again");
    assert_eq!(saved(&home.paths, "state.json").unwrap().threads().len(), 1);
}

#[test]
fn a_reply_with_an_empty_or_unknown_plan_keeps_the_plan() {
    let home = home();
    capture(
        &home.paths,
        1,
        "2026-11-12T21:00:00Z",
        "For tomorrow: review the plugin PR.",
    );
    let advance = Run::Advance { throttle: None };
    run(
        &home.paths,
        &zoned("2026-11-12T22:00:00Z"),
        advance,
        |_| {
            Some(Ok(r#"{"threads": [{"id": "+1", "title": "Review the plugin PR", "status": "open", "cite": ["n1"]}],
                "plan": {"day": "2026-11-13", "items": ["+1"]}}"#
                .into()))
        },
        |_| {},
    )
    .unwrap();
    let planned = saved(&home.paths, "state.json").unwrap().plan;
    assert_eq!(planned.as_ref().map(|plan| plan.items.len()), Some(1));
    for (n, items) in [(2, r#"[]"#), (3, r#"["t9"]"#)] {
        capture(
            &home.paths,
            n,
            &format!("2026-11-13T0{n}:00:00Z"),
            "Started on the plugin PR.",
        );
        let ran = run(
            &home.paths,
            &zoned("2026-11-13T09:00:00Z"),
            advance,
            |_| {
                Some(Ok(format!(
                    r#"{{"threads": [{{"id": "t1", "status": "doing", "cite": ["n1"]}}],
                    "plan": {{"day": "2026-11-13", "items": {items}}}}}"#
                )))
            },
            |_| {},
        )
        .unwrap();
        assert_eq!(
            saved(&home.paths, "state.json").unwrap().plan,
            planned,
            "{items}"
        );
        assert_eq!(ran.published.brief.streams.len(), 1, "{items}");
    }
}

#[test]
fn closing_a_thread_by_editing_an_old_note_shows_in_done_recently() {
    let home = home();
    let path = capture(
        &home.paths,
        1,
        "2026-11-05T09:00:00Z",
        "Send Northwind the export by Friday.",
    );
    let advance = Run::Advance { throttle: None };
    run(
        &home.paths,
        &zoned("2026-11-05T12:00:00Z"),
        advance,
        per_note,
        |_| {},
    )
    .unwrap();
    edit(
        &home.paths,
        &path,
        "2026-11-13T10:00:00Z",
        "Sent Northwind the export.",
    );
    let ran = run(
        &home.paths,
        &zoned("2026-11-13T12:00:00Z"),
        advance,
        |_| {
            Some(Ok(
                r#"{"threads": [{"id": "t1", "status": "done", "cite": ["n1"]}]}"#.into(),
            ))
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(ran.published.brief.landed[0].when, "today");
}

#[test]
fn the_header_says_when_the_state_was_last_brought_up_to_date() {
    let home = home();
    capture(
        &home.paths,
        1,
        "2026-11-12T09:00:00Z",
        "Answer Priya on the retry policy.",
    );
    let ran = run(
        &home.paths,
        &zoned("2026-11-12T14:30:00Z"),
        Run::Advance { throttle: None },
        per_note,
        |_| {},
    )
    .unwrap();
    assert_eq!(ran.published.as_of.as_deref(), Some("14:30"));
}

#[test]
fn a_deleted_note_leaves_the_summary_at_once_and_returns_when_restored() {
    let home = home();
    let first = capture(
        &home.paths,
        1,
        "2026-11-12T09:00:00Z",
        "Answer Priya on the retry policy.",
    );
    capture(
        &home.paths,
        2,
        "2026-11-12T10:00:00Z",
        "Northwind export moved to Friday.",
    );
    run(
        &home.paths,
        &zoned("2026-11-12T12:00:00Z"),
        PANEL,
        per_note,
        |_| {},
    )
    .unwrap();
    let kept = std::fs::read(&first).unwrap();
    std::fs::remove_file(&first).unwrap();

    // Inside the throttle and with nothing new, so no agent is asked.
    let mut landed = Vec::new();
    run(
        &home.paths,
        &zoned("2026-11-12T12:01:00Z"),
        PANEL,
        |_| panic!("nothing to ask"),
        |published| landed.push(published.brief.streams.len()),
    )
    .unwrap();
    assert_eq!(landed, [2, 1], "the saved state, then without the note");
    assert_eq!(saved(&home.paths, "state.json").unwrap().threads().len(), 1);

    std::fs::write(&first, kept).unwrap();
    touch(&first, "2026-11-12T09:00:00Z");
    let mut asked = String::new();
    run(
        &home.paths,
        &zoned("2026-11-12T12:20:00Z"),
        PANEL,
        |prompt| {
            asked.clone_from(&prompt);
            per_note(prompt)
        },
        |_| {},
    )
    .unwrap();
    assert!(asked.contains("Answer Priya"), "{asked}");
    assert!(!asked.contains("captured: Northwind"), "{asked}");
}

#[test]
fn a_missing_notes_folder_forgets_nothing() {
    let home = home();
    capture(
        &home.paths,
        1,
        "2026-11-12T09:00:00Z",
        "Answer Priya on the retry policy.",
    );
    let now = zoned("2026-11-12T12:00:00Z");
    run(&home.paths, &now, PANEL, per_note, |_| {}).unwrap();
    let away = home.paths.home.join("notes-away");
    std::fs::rename(&home.paths.notes, &away).unwrap();
    run(&home.paths, &now, PANEL, |_| panic!("no notes"), |_| {}).unwrap();
    assert_eq!(saved(&home.paths, "state.json").unwrap().threads().len(), 1);
}
