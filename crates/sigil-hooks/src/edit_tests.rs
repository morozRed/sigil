use super::*;

const STANDUP: &str = "title: Morning standup\nenabled: false\ntrigger:\n  schedule:\n    weekdays: [mon, tue, wed, thu, fri]\n    at: \"08:30\"\nsteps:\n  - run_agent:\n      agent: claude\n      prompt: standup.md\n  - save_note:\n      path: standup/{{date}}.md\n      template: \"{{agent.reply}}\"\n";
const DAILY: &str = include_str!("../tests/fixtures/daily-note.yaml");

/// Comments on most lines, no `enabled` key, two steps with a comment between them.
const NOTED: &str = "\
# Standup digest
title: Standup digest # shown in the Hooks tab
# when it runs
trigger: # the trigger
  schedule: # a weekday schedule
    # days
    weekdays: [mon, tue, wed] # which days
    at: \"09:15\" # local time
# what happens
steps:
  # first, ask the agent
  - run_agent: # the agent step
      agent: claude # which agent
      prompt: standup.md # the prompt file
      timeout: 5m # give up after
  # then save it
  - save_note: # the note step
      path: standup/{{date}}.md # where
";

fn hook(text: &str) -> Hook {
    parse_text(text).expect("the text parses")
}

fn lines(text: &str) -> Vec<&str> {
    text.lines().collect()
}

/// The lines that differ, as (old, new), after trimming what both texts share at each end.
fn diff(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let (a, b) = (lines(old), lines(new));
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let own = |s: &[&str]| s.iter().map(|l| l.to_string()).collect();
    (own(&a[head..a.len() - tail]), own(&b[head..b.len() - tail]))
}

fn agent(name: &str) -> AgentId {
    name.parse().unwrap()
}

fn comments(text: &str) -> usize {
    text.matches('#').count()
}

const MON: Weekday = Weekday::Monday;
const TUE: Weekday = Weekday::Tuesday;
const WED: Weekday = Weekday::Wednesday;
const THU: Weekday = Weekday::Thursday;
const FRI: Weekday = Weekday::Friday;
const SAT: Weekday = Weekday::Saturday;
const SUN: Weekday = Weekday::Sunday;

#[test]
fn enabling_standup_changes_only_the_enabled_line() {
    let new = set_enabled(STANDUP, true).unwrap();
    assert_eq!(
        diff(STANDUP, &new),
        (vec!["enabled: false".into()], vec!["enabled: true".into()])
    );
    assert!(hook(&new).enabled);
    assert_eq!(set_enabled(STANDUP, false).unwrap(), STANDUP);
}

#[test]
fn enabling_a_file_without_the_key_is_a_no_op() {
    assert_eq!(set_enabled(NOTED, true).unwrap(), NOTED);
}

#[test]
fn disabling_a_file_without_the_key_inserts_it_after_the_title() {
    let new = set_enabled(NOTED, false).unwrap();
    assert_eq!(
        diff(NOTED, &new),
        (vec![], vec!["enabled: false".into()]),
        "one line added"
    );
    assert_eq!(
        lines(&new)[1],
        "title: Standup digest # shown in the Hooks tab"
    );
    assert_eq!(lines(&new)[2], "enabled: false");
    assert_eq!(comments(&new), comments(NOTED));
    let mut want = hook(NOTED);
    want.enabled = false;
    assert_eq!(hook(&new), want);
    // And back on again.
    let on = set_enabled(&new, true).unwrap();
    assert!(hook(&on).enabled);
    assert_eq!(lines(&on).len(), lines(&new).len());
}

#[test]
fn disabling_without_a_trailing_newline_or_with_a_quoted_title() {
    let text = "title: \"Quoted: title\"\ntrigger: manual\nsteps:\n  - notify: {title: x}";
    let new = set_enabled(text, false).unwrap();
    assert_eq!(lines(&new)[1], "enabled: false");
    assert!(!hook(&new).enabled);
    let folded = "title: >-\n  A long\n  title\ntrigger: manual\nsteps:\n  - notify: {title: x}\n";
    let new = set_enabled(folded, false).unwrap();
    assert!(!hook(&new).enabled);
    assert_eq!(hook(&new).title, "A long title");
}

#[test]
fn a_hook_that_does_not_parse_is_refused_by_every_edit() {
    let broken = "title: T\ntrigger: manual\nsteps: []\n";
    assert!(set_enabled(broken, false).is_err());
    assert!(set_title(broken, "x").is_err());
    assert!(set_missed(broken, MissedPolicy::Skip).is_err());
}

#[test]
fn a_new_title_replaces_the_value_and_keeps_the_comment() {
    let new = set_title(NOTED, "Daily: standup #1").unwrap();
    assert_eq!(
        diff(NOTED, &new),
        (
            vec!["title: Standup digest # shown in the Hooks tab".into()],
            vec!["title: \"Daily: standup #1\" # shown in the Hooks tab".into()]
        )
    );
    assert_eq!(hook(&new).title, "Daily: standup #1");
    let new = set_title(STANDUP, "  Evening standup ").unwrap();
    assert_eq!(hook(&new).title, "Evening standup");
    assert_eq!(set_title(STANDUP, "Morning standup").unwrap(), STANDUP);
    assert!(set_title(STANDUP, "  ").is_err());
    assert!(set_title(STANDUP, "two\nlines").is_err());
}

#[test]
fn the_time_of_day_changes_in_place() {
    let new = set_schedule_at(STANDUP, "07:05").unwrap();
    assert_eq!(
        diff(STANDUP, &new),
        (
            vec!["    at: \"08:30\"".into()],
            vec!["    at: \"07:05\"".into()]
        )
    );
    let new = set_schedule_at(NOTED, "9:00").unwrap();
    assert_eq!(
        diff(NOTED, &new),
        (
            vec!["    at: \"09:15\" # local time".into()],
            vec!["    at: \"09:00\" # local time".into()]
        )
    );
    assert_eq!(comments(&new), comments(NOTED));
    assert_eq!(set_schedule_at(NOTED, "09:15").unwrap(), NOTED);
    for bad in [
        "", "25:00", "8:60", "0830", "08:5", "08:30:00", "noon", "-1:00",
    ] {
        assert!(set_schedule_at(NOTED, bad).is_err(), "{bad:?} is refused");
    }
}

#[test]
fn weekdays_are_written_as_a_flow_list_in_week_order() {
    let new = set_schedule_weekdays(STANDUP, &[SAT, MON, MON, FRI]).unwrap();
    assert_eq!(
        diff(STANDUP, &new),
        (
            vec!["    weekdays: [mon, tue, wed, thu, fri]".into()],
            vec!["    weekdays: [mon, fri, sat]".into()]
        )
    );
    let new = set_schedule_weekdays(NOTED, &[SUN]).unwrap();
    assert_eq!(
        diff(NOTED, &new).1,
        vec!["    weekdays: [sun] # which days".to_owned()]
    );
    assert_eq!(comments(&new), comments(NOTED));
    assert!(set_schedule_weekdays(NOTED, &[]).is_err());
}

#[test]
fn every_day_leaves_weekdays_out_and_a_missing_key_is_added() {
    let all = [MON, TUE, WED, THU, FRI, SAT, SUN];
    let new = set_schedule_weekdays(NOTED, &all).unwrap();
    assert_eq!(
        diff(NOTED, &new),
        (
            vec!["    weekdays: [mon, tue, wed] # which days".into()],
            vec![]
        )
    );
    assert_eq!(hook(&new).trigger, every_day("09:15"));
    // The daily-note fixture has no weekdays key: every day already, so a no-op.
    assert_eq!(set_schedule_weekdays(DAILY, &all).unwrap(), DAILY);
    let new = set_schedule_weekdays(DAILY, &[MON, WED]).unwrap();
    assert_eq!(
        diff(DAILY, &new),
        (vec![], vec!["    weekdays: [mon, wed]".into()])
    );
}

#[test]
fn a_block_style_weekday_list_becomes_a_flow_list() {
    let text = "title: T\ntrigger:\n  schedule:\n    weekdays:\n      - mon # first\n      - tue\n    at: \"08:00\"\nsteps:\n  - notify: {title: x}\n";
    let new = set_schedule_weekdays(text, &[WED, THU]).unwrap();
    assert_eq!(
        new,
        "title: T\ntrigger:\n  schedule:\n    weekdays: [wed, thu]\n    at: \"08:00\"\nsteps:\n  - notify: {title: x}\n"
    );
}

#[test]
fn schedule_edits_on_a_manual_hook_are_refused() {
    let manual = new_hook("Manual", Template::Manual);
    for result in [
        set_schedule_at(&manual, "08:00"),
        set_schedule_weekdays(&manual, &[MON]),
    ] {
        let error = result.unwrap_err();
        assert!(error.contains("manual"), "{error}");
    }
    let error = set_field(&manual, Field::Missed, "skip").unwrap_err();
    assert!(error.contains("manual"), "{error}");
}

#[test]
fn a_schedule_written_as_a_flow_mapping_is_refused_not_guessed() {
    let text = "title: T\ntrigger: {schedule: {at: \"08:00\"}}\nsteps:\n  - notify: {title: x}\n";
    assert!(set_schedule_at(text, "09:00").is_err());
}

#[test]
fn switching_to_manual_and_back() {
    let manual = set_trigger_manual(NOTED).unwrap();
    assert_eq!(hook(&manual).trigger, Trigger::Manual);
    assert!(manual.contains("trigger: # the trigger\n") || manual.contains("trigger: manual"));
    assert!(
        manual.contains("# what happens"),
        "the next key's comment stays"
    );
    assert!(manual.contains("# first, ask the agent"));
    assert_eq!(set_trigger_manual(&manual).unwrap(), manual);

    let back = set_trigger_schedule(&manual, &[MON, FRI], "7:30").unwrap();
    let Trigger::Schedule(schedule) = hook(&back).trigger else {
        panic!("scheduled")
    };
    assert_eq!(schedule.to_string(), "mon,fri at 07:30");
    assert!(back.contains("  schedule:\n    weekdays: [mon, fri]\n    at: \"07:30\"\n"));

    let daily =
        set_trigger_schedule(&manual, &[MON, TUE, WED, THU, FRI, SAT, SUN], "06:00").unwrap();
    assert!(!daily.contains("weekdays"));
    assert_eq!(hook(&daily).trigger, every_day("06:00"));
}

#[test]
fn switching_to_manual_on_a_plain_scalar_trigger_line() {
    let new = set_trigger_manual(STANDUP).unwrap();
    assert_eq!(
        diff(STANDUP, &new),
        (
            vec![
                "trigger:".into(),
                "  schedule:".into(),
                "    weekdays: [mon, tue, wed, thu, fri]".into(),
                "    at: \"08:30\"".into()
            ],
            vec!["trigger: manual".into()]
        )
    );
}

#[test]
fn scheduling_an_already_scheduled_hook_keeps_its_comments() {
    let new = set_trigger_schedule(NOTED, &[SAT], "10:00").unwrap();
    assert_eq!(comments(&new), comments(NOTED));
    assert_eq!(diff(NOTED, &new).0.len(), 2, "only weekdays and at change");
    assert!(set_trigger_schedule(NOTED, &[], "10:00").is_err());
    assert!(set_trigger_schedule(NOTED, &[SAT], "late").is_err());
}

#[test]
fn the_agent_changes_on_its_own_line() {
    let new = set_agent(STANDUP, &agent("codex")).unwrap();
    assert_eq!(
        diff(STANDUP, &new),
        (
            vec!["      agent: claude".into()],
            vec!["      agent: codex".into()]
        )
    );
    let new = set_agent(NOTED, &agent("codex")).unwrap();
    assert_eq!(
        diff(NOTED, &new),
        (
            vec!["      agent: claude # which agent".into()],
            vec!["      agent: codex # which agent".into()]
        )
    );
    assert_eq!(comments(&new), comments(NOTED));
    assert_eq!(set_agent(NOTED, &agent("claude")).unwrap(), NOTED);
    let quoted = set_agent(STANDUP, &agent("no")).unwrap();
    assert!(quoted.contains("agent: \"no\""));
    assert!(
        matches!(&hook(&quoted).steps[0], Action::RunAgent { agent, .. } if agent.as_str() == "no")
    );
}

#[test]
fn the_agent_step_can_come_after_other_steps_and_comments() {
    let text = "\
title: T
trigger: manual
steps:
  # tell me first
  - notify:
      title: hi # said
  # the agent
  # still the agent

  - run_agent:
      # which one
      prompt: p.md
      agent: claude # chosen
      cwd: work
  # last
  - save_note:
      path: out.md
";
    let new = set_agent(text, &agent("codex")).unwrap();
    assert_eq!(
        diff(text, &new),
        (
            vec!["      agent: claude # chosen".into()],
            vec!["      agent: codex # chosen".into()]
        )
    );
    // Same shape with the list not indented under `steps:`.
    let flat = "title: T\ntrigger: manual\nsteps:\n- run_agent:\n    agent: claude\n    prompt: p.md\n- notify:\n    title: x\n";
    let new = set_agent(flat, &agent("codex")).unwrap();
    assert_eq!(diff(flat, &new).1, vec!["    agent: codex".to_owned()]);
}

#[test]
fn set_agent_needs_exactly_one_run_agent_step() {
    let none = new_hook("m", Template::Manual);
    let error = set_agent(&none, &agent("codex")).unwrap_err();
    assert!(error.contains("no run_agent"), "{error}");

    let two = "title: T\ntrigger: manual\nsteps:\n  - run_agent:\n      agent: claude\n      prompt: a.md\n  - run_agent:\n      agent: codex\n      prompt: b.md\n";
    let error = set_agent(two, &agent("gemini")).unwrap_err();
    assert!(error.contains("2 run_agent"), "{error}");
}

#[test]
fn a_flow_style_agent_step_is_refused() {
    let text = "title: T\ntrigger: manual\nsteps:\n  - run_agent: {agent: claude, prompt: a.md}\n";
    assert!(set_agent(text, &agent("codex")).is_err());
    let text =
        "title: T\ntrigger: manual\nsteps:\n  - {run_agent: {agent: claude, prompt: a.md}}\n";
    assert!(set_agent(text, &agent("codex")).is_err());
}

#[test]
fn a_run_agent_line_inside_a_block_scalar_is_not_a_step() {
    let text = "title: T\ntrigger: manual\nsteps:\n  - save_note:\n      path: a.md\n      template: |\n        - run_agent:\n            agent: fake\n  - run_agent:\n      agent: claude\n      prompt: a.md\n";
    // Two text matches, one real step: refused rather than risking the wrong one.
    assert!(set_agent(text, &agent("codex")).is_err());
}

#[test]
fn missed_is_written_the_way_the_loader_reads_it() {
    let new = set_missed(STANDUP, MissedPolicy::Skip).unwrap();
    assert_eq!(diff(STANDUP, &new), (vec![], vec!["missed: skip".into()]));
    assert_eq!(hook(&new).missed, MissedPolicy::Skip);

    let back = set_missed(
        &new,
        MissedPolicy::CatchUpWithin(Duration::from_secs(90 * 60)),
    )
    .unwrap();
    assert!(
        back.ends_with("missed:\n  catch_up_within: 1h 30m\n"),
        "{back}"
    );
    assert_eq!(
        hook(&back).missed,
        MissedPolicy::CatchUpWithin(Duration::from_secs(5400))
    );
    let new = set_missed(
        &back,
        MissedPolicy::CatchUpWithin(Duration::from_secs(3600)),
    )
    .unwrap();
    assert!(new.ends_with("missed:\n  catch_up_within: 1h\n"), "{new}");
    // The default is already in force.
    assert_eq!(
        set_missed(STANDUP, MissedPolicy::default()).unwrap(),
        STANDUP
    );
}

#[test]
fn missed_keeps_comments_around_it() {
    let text = format!("{NOTED}# policy\nmissed: skip # never catch up\n");
    let new = set_missed(
        &text,
        MissedPolicy::CatchUpWithin(Duration::from_secs(7200)),
    )
    .unwrap();
    assert!(
        new.contains("missed: # never catch up\n  catch_up_within: 2h\n"),
        "{new}"
    );
    assert!(new.contains("# policy\n"));
    assert_eq!(
        hook(&new).missed,
        MissedPolicy::CatchUpWithin(Duration::from_secs(7200))
    );
}

#[test]
fn every_template_parses_and_starts_disabled() {
    for kind in [Template::Manual, Template::Scheduled, Template::Agent] {
        let text = new_hook("Morning: standup #1", kind);
        let hook = hook(&text);
        assert!(!hook.enabled, "{kind:?}");
        assert_eq!(hook.title, "Morning: standup #1");
        assert!(text.starts_with('#'), "commented");
        assert_eq!(
            matches!(hook.trigger, Trigger::Schedule(_)),
            kind != Template::Manual
        );
        assert_eq!(
            hook.steps
                .iter()
                .filter(|s| matches!(s, Action::RunAgent { .. }))
                .count(),
            usize::from(kind == Template::Agent)
        );
        // They are editable with the functions here.
        assert!(set_enabled(&text, true).is_ok());
        assert!(set_title(&text, "Other").is_ok());
    }
    let agent_hook = hook(&new_hook("Weekly review", Template::Agent));
    assert_eq!(agent_hook.steps.len(), 2);
    let text = new_hook("Weekly review", Template::Agent);
    assert!(text.contains("prompt: weekly-review.md"));
    let new = set_agent(&text, &agent("codex")).unwrap();
    assert_eq!(diff(&text, &new).1, vec!["      agent: codex".to_owned()]);
}

#[test]
fn awkward_titles_still_make_valid_hooks() {
    for title in [
        "",
        "   ",
        "line\nbreak",
        "@SLUG@ \"quoted\" # x: y",
        "日本語",
    ] {
        for kind in [Template::Manual, Template::Scheduled, Template::Agent] {
            let text = new_hook(title, kind);
            assert!(!hook(&text).enabled, "{title:?}");
        }
    }
    assert_eq!(hook(&new_hook("", Template::Manual)).title, "New hook");
}

#[test]
fn slugs_are_valid_file_ids() {
    let id = |t: &str| slug(t).map(|id| id.to_string());
    assert_eq!(id("Morning standup").as_deref(), Ok("morning-standup"));
    assert_eq!(id("  Daily  --  note!! ").as_deref(), Ok("daily-note"));
    assert_eq!(id("Q4 / Review (draft)").as_deref(), Ok("q4-review-draft"));
    assert_eq!(id("Café au lait").as_deref(), Ok("caf-au-lait"));
    assert_eq!(id(".hidden").as_deref(), Ok("hidden"));
    assert_eq!(id("A.B_c").as_deref(), Ok("a-b-c"));
    let long = id(&"word ".repeat(30)).unwrap();
    assert!(long.len() <= 48 && !long.ends_with('-'), "{long}");
    for none in ["", "   ", "!!!", "日本語", "-"] {
        assert!(slug(none).is_err(), "{none:?}");
    }
}

#[test]
fn create_writes_a_new_hook_and_refuses_to_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let hooks = dir.path().join("hooks");
    let path = create(&hooks, "Morning standup", Template::Agent).unwrap();
    assert_eq!(path, hooks.join("morning-standup.yaml"));
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text, new_hook("Morning standup", Template::Agent));
    assert_eq!(crate::Hooks::load(&hooks).hooks.len(), 1);

    std::fs::write(&path, "mine").unwrap();
    let error = create(&hooks, "Morning Standup!", Template::Manual).unwrap_err();
    assert!(
        matches!(error, EditError::Exists(ref p) if *p == path),
        "{error}"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine");

    // A .YAML or dangling link under the same id counts too.
    std::os::unix::fs::symlink("nowhere", hooks.join("linked.yaml")).unwrap();
    assert!(matches!(
        create(&hooks, "linked", Template::Manual),
        Err(EditError::Exists(_))
    ));
    assert!(matches!(
        create(&hooks, "???", Template::Manual),
        Err(EditError::Refused { .. })
    ));
}

#[test]
fn apply_edits_the_file_and_returns_the_new_hook() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("standup.yaml");
    std::fs::write(&path, NOTED).unwrap();
    let hook = apply(&path, |text| set_enabled(text, false)).unwrap();
    assert!(!hook.enabled);
    assert_eq!(hook.id.as_str(), "standup");
    let written = std::fs::read_to_string(&path).unwrap();
    assert_eq!(written, set_enabled(NOTED, false).unwrap());
    let leftovers: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(leftovers.len(), 1, "no temp file stays");
}

#[test]
fn apply_leaves_a_file_that_does_not_parse_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.yaml");
    let broken = "title: T\ntrigger: manual\nsteps: [\n";
    std::fs::write(&path, broken).unwrap();
    let mut ran = false;
    let error = apply(&path, |text| {
        ran = true;
        set_enabled(text, false)
    })
    .unwrap_err();
    assert!(matches!(error, EditError::Invalid { .. }), "{error}");
    assert!(error.to_string().contains("broken.yaml"));
    assert!(!ran, "the edit is not even tried");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
}

#[test]
fn apply_does_not_rewrite_when_nothing_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("standup.yaml");
    std::fs::write(&path, NOTED).unwrap();
    let before = std::fs::metadata(&path).unwrap();
    use std::os::unix::fs::MetadataExt;
    apply(&path, |text| set_enabled(text, true)).unwrap();
    let after = std::fs::metadata(&path).unwrap();
    assert_eq!(before.ino(), after.ino(), "the same file, not replaced");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), NOTED);
}

#[test]
fn apply_refuses_a_bad_edit_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("standup.yaml");
    std::fs::write(&path, NOTED).unwrap();
    let error = apply(&path, |text| set_schedule_at(text, "noon")).unwrap_err();
    assert!(matches!(error, EditError::Refused { .. }));
    let error = apply(&path, |_| Ok("title: x\n".to_owned())).unwrap_err();
    assert!(
        matches!(error, EditError::Refused { .. }),
        "result must parse"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), NOTED);
}

#[test]
fn apply_refuses_what_the_loader_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("folder.yaml");
    std::fs::create_dir(&folder).unwrap();
    assert!(matches!(
        apply(&folder, |t| Ok(t.to_owned())),
        Err(EditError::Invalid { .. })
    ));
    let big = dir.path().join("big.yaml");
    std::fs::write(&big, "x".repeat(MAX_HOOK_BYTES as usize + 1)).unwrap();
    assert!(matches!(
        apply(&big, |t| Ok(t.to_owned())),
        Err(EditError::Invalid { .. })
    ));
    let bad_name = dir.path().join("two words.yaml");
    std::fs::write(&bad_name, NOTED).unwrap();
    assert!(matches!(
        apply(&bad_name, |t| Ok(t.to_owned())),
        Err(EditError::Invalid { .. })
    ));
}

#[test]
fn apply_edits_through_a_symlink_and_keeps_the_link() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real.yaml");
    let link = dir.path().join("linked.yaml");
    std::fs::write(&real, NOTED).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    apply(&link, |text| set_title(text, "Changed")).unwrap();
    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert!(
        std::fs::read_to_string(&real)
            .unwrap()
            .contains("title: Changed")
    );
}

#[test]
fn field_names_parse_and_have_labels() {
    for (name, field) in [
        ("enabled", Field::Enabled),
        ("title", Field::Title),
        ("at", Field::At),
        ("weekdays", Field::Weekdays),
        ("agent", Field::Agent),
        (" Missed ", Field::Missed),
    ] {
        assert_eq!(name.parse::<Field>(), Ok(field));
        assert!(!field.title().is_empty());
        assert_eq!(field.name().parse::<Field>(), Ok(field));
    }
    let error = "color".parse::<Field>().unwrap_err();
    assert!(error.contains("enabled, title, at"), "{error}");
}

#[test]
fn fields_lists_what_applies_to_the_hook() {
    let names = |h: &Hook| -> Vec<(Field, String)> { fields(h) };
    assert_eq!(
        names(&hook(STANDUP)),
        [
            (Field::Enabled, "false".to_owned()),
            (Field::Title, "Morning standup".to_owned()),
            (Field::At, "08:30".to_owned()),
            (Field::Weekdays, "weekdays".to_owned()),
            (Field::Agent, "claude".to_owned()),
            (Field::Missed, "12h".to_owned()),
        ]
    );
    let manual = hook(&new_hook("m", Template::Manual));
    let listed: Vec<Field> = fields(&manual).into_iter().map(|(f, _)| f).collect();
    assert_eq!(listed, [Field::Enabled, Field::Title]);
    let skip = hook(&set_missed(STANDUP, MissedPolicy::Skip).unwrap());
    assert_eq!(fields(&skip).last().unwrap().1, "skip");
    let two = "title: T\ntrigger: manual\nsteps:\n  - run_agent:\n      agent: a\n      prompt: a.md\n  - run_agent:\n      agent: b\n      prompt: b.md\n";
    assert!(!fields(&hook(two)).iter().any(|(f, _)| *f == Field::Agent));
}

#[test]
fn set_field_parses_each_kind_of_value() {
    let on = |t: &str, f, v: &str| set_field(t, f, v).map(|t| hook(&t));
    for word in ["true", "ON", "Yes"] {
        assert!(on(STANDUP, Field::Enabled, word).unwrap().enabled, "{word}");
    }
    for word in ["false", "off", "NO"] {
        assert!(!on(NOTED, Field::Enabled, word).unwrap().enabled, "{word}");
    }
    assert!(set_field(STANDUP, Field::Enabled, "maybe").is_err());

    assert_eq!(on(STANDUP, Field::Title, " New ").unwrap().title, "New");
    assert_eq!(
        fields(&on(STANDUP, Field::At, "6:45").unwrap())[2].1,
        "06:45"
    );
    assert!(set_field(STANDUP, Field::At, "6pm").is_err());

    let days = |v: &str| -> Result<String, String> {
        on(STANDUP, Field::Weekdays, v).map(|h| fields(&h)[3].1.clone())
    };
    assert_eq!(days("mon,tue,wed").as_deref(), Ok("mon,tue,wed"));
    assert_eq!(days("Mon, Friday sat").as_deref(), Ok("mon,fri,sat"));
    assert_eq!(days("weekdays").as_deref(), Ok("weekdays"));
    assert_eq!(days("weekends").as_deref(), Ok("weekends"));
    assert_eq!(days("daily").as_deref(), Ok("every day"));
    assert_eq!(days("every day").as_deref(), Ok("every day"));
    for bad in ["", "funday", "mon,,xyz", ","] {
        assert!(days(bad).is_err(), "{bad:?}");
    }

    let agent = |v: &str| on(STANDUP, Field::Agent, v);
    assert!(
        matches!(&agent("codex").unwrap().steps[0], Action::RunAgent { agent, .. } if agent.as_str() == "codex")
    );
    assert!(agent("two words").is_err());
    assert!(agent("").is_err());

    let missed = |v: &str| on(STANDUP, Field::Missed, v).map(|h| h.missed);
    assert_eq!(missed("skip"), Ok(MissedPolicy::Skip));
    assert_eq!(missed("SKIP"), Ok(MissedPolicy::Skip));
    assert_eq!(
        missed("12h").map(|m| m == MissedPolicy::default()),
        Ok(true)
    );
    assert_eq!(
        missed("90m"),
        Ok(MissedPolicy::CatchUpWithin(Duration::from_secs(5400)))
    );
    assert_eq!(
        missed("PT2H30M"),
        Ok(MissedPolicy::CatchUpWithin(Duration::from_secs(9000)))
    );
    for bad in ["", "soon", "12", "-1h", "never"] {
        assert!(missed(bad).is_err(), "{bad:?}");
    }
}

fn every_day(at: &str) -> Trigger {
    Trigger::Schedule(Schedule {
        weekdays: WeekdaySet::all(),
        at: parse_time(at).unwrap(),
    })
}
