use std::cell::RefCell;

use sigil_core::{Note, Source, Store};

use super::*;

fn setup() -> (tempfile::TempDir, Paths, Config, Zoned) {
    let home = tempfile::tempdir().unwrap();
    let config = Config {
        summary: sigil_core::config::SummaryConfig {
            agent: Some("fake".parse().unwrap()),
            ..Default::default()
        },
        ..Default::default()
    };
    let paths = Paths::new(home.path().into(), &config);
    paths.ensure().unwrap();
    let now = "2026-11-13T09:00:00+00:00[UTC]".parse().unwrap();
    (home, paths, config, now)
}

fn note(paths: &Paths, now: &Zoned, body: &str) {
    let mut note = Note::new(body, Source::Cli);
    note.created = now.timestamp();
    Store::new(paths.clone()).commit(&note).unwrap();
}

#[test]
fn a_cache_hit_skips_the_agent_and_changes_respect_the_refresh_interval() {
    let (_home, paths, config, now) = setup();
    note(&paths, &now, "The original note.");
    let lines = RefCell::new(Vec::new());
    let publish = |next| {
        lines.replace(next);
    };

    refresh(&paths, &config, &now, &publish, |prompt, timeout| {
        assert!(prompt.contains("The original note."));
        assert_eq!(timeout, Duration::from_secs(60));
        Ok("The router race is fixed.".into())
    })
    .unwrap();
    assert_eq!(*lines.borrow(), [Line::plain("The router race is fixed.")]);
    refresh(&paths, &config, &now, &publish, |_, _| panic!("cache hit")).unwrap();
    note(&paths, &now, "The second note.");
    refresh(&paths, &config, &now, &publish, |_, _| {
        panic!("inside the throttle")
    })
    .unwrap();
    assert_eq!(*lines.borrow(), [Line::plain("The router race is fixed.")]);

    let later = "2026-11-13T09:11:00+00:00[UTC]".parse().unwrap();
    refresh(&paths, &config, &later, &publish, |prompt, _| {
        assert!(prompt.contains("The second note."));
        assert_eq!(*lines.borrow(), [Line::plain("The router race is fixed.")]);
        Ok("The index is rebuilt.".into())
    })
    .unwrap();
    assert_eq!(*lines.borrow(), [Line::plain("The index is rebuilt.")]);
}

#[test]
fn no_profile_and_failed_refresh_leave_the_list_available() {
    let (_home, paths, mut config, now) = setup();
    note(&paths, &now, "Do not send this without opt-in.");
    let agent = config.summary.agent.take();
    refresh(&paths, &config, &now, &|_| {}, |_, _| {
        panic!("summary is disabled")
    })
    .unwrap();
    assert!(!paths.state.join("summary").exists());
    config.summary.agent = agent;
    let answer = refresh(&paths, &config, &now, &|_| {}, |_, _| {
        Err("provider failed".into())
    });
    assert_eq!(answer.unwrap_err(), "provider failed");
    refresh(
        &paths,
        &config,
        &now,
        &|lines| assert!(lines.is_empty()),
        |_, _| panic!("failure is throttled"),
    )
    .unwrap();
}

#[test]
fn an_emphasized_outcome_and_a_waiting_line_keep_their_colors() {
    let lines = styled(&[
        "The router race is **fixed.**".into(),
        "**codex** needs one answer from you.".into(),
    ]);
    assert_eq!(lines[0].text, "The router race is fixed.");
    assert_eq!(lines[0].spans, [(19..25, Tone::Highlight)]);
    assert_eq!(lines[1].text, "codex needs one answer from you.");
    assert_eq!(lines[1].spans[1].1, Tone::Waiting);
}

#[test]
fn changing_profiles_hides_the_old_summary_while_the_attempt_is_throttled() {
    let (_home, paths, mut config, now) = setup();
    note(&paths, &now, "An outcome for the first provider.");
    refresh(&paths, &config, &now, &|_| {}, |_, _| {
        Ok("The first summary.".into())
    })
    .unwrap();

    config.summary.agent = Some("other".parse().unwrap());
    let publish = |lines: Vec<Line>| {
        assert!(!lines.iter().any(|line| line.text == "The first summary."));
    };
    refresh(&paths, &config, &now, &publish, |_, _| {
        panic!("changing profiles does not bypass the interval")
    })
    .unwrap();
    let later = "2026-11-13T09:10:00+00:00[UTC]".parse().unwrap();
    let results = RefCell::new(Vec::new());
    refresh(
        &paths,
        &config,
        &later,
        &|lines| {
            publish(lines.clone());
            results.replace(lines);
        },
        |_, _| Ok("The other summary.".into()),
    )
    .unwrap();
    assert_eq!(*results.borrow(), [Line::plain("The other summary.")]);
}
