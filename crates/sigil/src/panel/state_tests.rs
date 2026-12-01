use sigil_core::Error;

use super::*;

fn panel() -> (Panel, Instant) {
    let now = Instant::now();
    (Panel::new(now, None, HintState::default()), now)
}

fn type_text(p: &mut Panel, now: Instant, text: &str) -> Vec<Effect> {
    p.edit.insert(text);
    p.on_text_changed(now)
}

fn summoned() -> (Panel, Instant) {
    let (mut p, now) = panel();
    p.on_hotkey();
    p.on_summon(now, None);
    p.on_focus(true);
    (p, now)
}

fn commits(effects: &[Effect]) -> Vec<&Draft> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Commit(d) => Some(d),
            _ => None,
        })
        .collect()
}

fn context(app: &str) -> CaptureContext {
    CaptureContext {
        app: app.into(),
        bundle_id: format!("com.example.{app}"),
        window_title: None,
        url: None,
        selection: None,
    }
}

#[test]
fn submit_commits_clears_and_stays_shown() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "want to benchmark virtual_rows tomorrow");
    let effects = p.on_submit(now);
    let sent = commits(&effects);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].text, "want to benchmark virtual_rows tomorrow");
    assert_eq!(p.edit.text, "");
    assert!(p.shown && p.keys, "the panel stays shown with keys");
    assert!(!effects.contains(&Effect::Hide));
}

#[test]
fn submit_shows_the_toast_in_the_field_row() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "a line");
    assert!(toast::text(&p.toast).is_none());
    let effects = p.on_submit(now);
    assert!(toast::text(&p.toast).is_some());
    assert!(effects.contains(&Effect::Wake(toast::SHOWN_FOR)));
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Show | Effect::Place)),
        "the toast is part of the plate, not a window"
    );
    assert!(
        !p.on_toast_due(now + toast::SHOWN_FOR - Duration::from_millis(1))
            .0
    );
    assert!(p.toast.is_some());
    assert!(p.on_toast_due(now + toast::SHOWN_FOR).0);
    assert!(p.toast.is_none());
}

#[test]
fn escape_hides_and_keeps_draft() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "half a thought");
    assert_eq!(p.on_dismiss().last(), Some(&Effect::Hide));
    assert!(!p.shown);
    assert_eq!(p.edit.text, "half a thought");
    assert_eq!(p.draft.text, "half a thought");
    p.on_hotkey();
    p.on_summon(now, None);
    assert_eq!(p.edit.text, "half a thought");
    assert_eq!(p.edit.range(), (14, 14), "the caret is back at the end");
}

#[test]
fn escape_hands_a_pending_autosave_to_the_store_before_hiding() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "typed just before Esc");
    let effects = p.on_dismiss();
    let saved = p.draft.clone();
    assert_eq!(effects, vec![Effect::SaveDraft(saved), Effect::Hide]);
    assert_eq!(p.draft_save, DraftSave::Writing);
    assert!(
        p.on_autosave_due(now + AUTOSAVE_DELAY).is_empty(),
        "the timer has nothing left to save"
    );
}

#[test]
fn quitting_hands_a_pending_autosave_to_the_store_before_the_quit() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "typed just before the quit link");
    let effects = p.on_quit();
    let saved = p.draft.clone();
    assert_eq!(
        effects,
        vec![Effect::SaveDraft(saved), Effect::Hide, Effect::Quit]
    );
}

#[test]
fn quitting_a_hidden_panel_only_quits() {
    let (mut p, _) = panel();
    assert_eq!(p.on_quit(), vec![Effect::Quit]);
}

#[test]
fn hotkey_hide_hands_a_pending_autosave_to_the_store_before_hiding() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "typed just before the chord");
    let effects = p.on_hotkey();
    assert_eq!(effects.len(), 2);
    assert!(matches!(&effects[0], Effect::SaveDraft(d) if d.text == "typed just before the chord"));
    assert_eq!(effects[1], Effect::Hide);
}

#[test]
fn hiding_with_no_pending_autosave_saves_nothing_again() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "already on disk");
    p.on_autosave_due(now + AUTOSAVE_DELAY);
    p.on_written(Written::Draft {
        id: p.draft.id,
        revision: p.draft.revision,
        durable: Duration::ZERO,
    });
    assert_eq!(p.on_dismiss(), vec![Effect::Hide]);
}

#[test]
fn hotkey_toggles_shown_and_hidden() {
    let (mut p, _) = panel();
    assert_eq!(
        p.on_hotkey(),
        vec![
            Effect::Capture,
            Effect::CheckConfig,
            Effect::Place,
            Effect::Show
        ]
    );
    assert!(p.shown);
    p.on_focus(true);
    assert_eq!(p.on_hotkey(), vec![Effect::Hide]);
    assert!(!p.shown);
}

#[test]
fn hotkey_on_shown_panel_without_keys_takes_keys_back() {
    let (mut p, _) = summoned();
    p.on_focus(false);
    assert_eq!(p.on_hotkey(), vec![Effect::Focus]);
    assert!(p.shown);
    p.on_focus(true);
    assert_eq!(p.on_hotkey(), vec![Effect::Hide]);
}

#[test]
fn whitespace_submit_is_a_no_op() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "   ");
    let draft = p.draft.clone();
    assert_eq!(p.on_submit(now), vec![]);
    assert_eq!(p.edit.text, "   ");
    assert_eq!(p.draft, draft);
    assert!(p.toast.is_none());
}

#[test]
fn focus_loss_keeps_the_panel_shown() {
    let (mut p, _) = summoned();
    p.on_focus(false);
    assert!(p.shown);
    assert!(!p.keys);
}

#[test]
fn context_is_captured_before_show() {
    let (mut p, now) = panel();
    let effects = p.on_hotkey();
    let at = |e: Effect| {
        effects
            .iter()
            .position(|x| *x == e)
            .expect("effect present")
    };
    assert!(at(Effect::Capture) < at(Effect::Place));
    assert!(at(Effect::Place) < at(Effect::Show));
    p.on_summon(now, Some(context("TextEdit")));
    assert_eq!(p.context, Some(context("TextEdit")));
    assert_eq!(p.draft.context, Some(context("TextEdit")));
    type_text(&mut p, now, "x");
    let sent = p.on_submit(now);
    assert_eq!(commits(&sent)[0].context, Some(context("TextEdit")));
    assert_eq!(p.draft.context, Some(context("TextEdit")));
}

#[test]
fn resummon_records_the_app_in_front_at_the_last_summon() {
    let (mut p, now) = panel();
    p.on_hotkey();
    p.on_summon(now, Some(context("TextEdit")));
    p.on_focus(true);
    type_text(&mut p, now, "half a thought");
    p.on_dismiss();
    p.on_hotkey();
    p.on_summon(now, Some(context("Finder")));
    p.on_focus(true);
    let sent = p.on_submit(now);
    assert_eq!(commits(&sent)[0].text, "half a thought");
    assert_eq!(commits(&sent)[0].context, Some(context("Finder")));
}

#[test]
fn a_recovered_draft_keeps_its_saved_context_until_the_next_summon() {
    let now = Instant::now();
    let mut saved = Draft::new("left over");
    saved.context = Some(context("TextEdit"));
    let mut p = Panel::new(now, Some(saved), HintState::default());
    assert_eq!(p.draft.context, Some(context("TextEdit")));
    p.on_hotkey();
    p.on_summon(now, Some(context("Finder")));
    assert_eq!(p.draft.context, Some(context("Finder")));
    assert_eq!(p.draft.text, "left over");
}

#[test]
fn every_edit_bumps_the_revision() {
    let (mut p, now) = summoned();
    let before = p.draft.revision;
    type_text(&mut p, now, "a");
    type_text(&mut p, now, "b");
    type_text(&mut p, now, "c");
    assert_eq!(p.draft.revision, before + 3);
    assert_eq!(p.draft.text, "abc");
}

#[test]
fn enter_cancels_the_autosave_timer_and_starts_a_new_draft() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "line");
    assert!(matches!(p.draft_save, DraftSave::Waiting(_)));
    let first = p.draft.id;
    let effects = p.on_submit(now);
    assert_eq!(p.draft_save, DraftSave::Clean);
    let late = now + AUTOSAVE_DELAY * 2;
    assert_eq!(
        p.on_autosave_due(late),
        vec![],
        "no late autosave of the committed draft"
    );
    assert_eq!(commits(&effects)[0].id, first);
    assert_ne!(p.draft.id, first);
    assert_eq!(p.draft.revision, 0);
}

#[test]
fn clearing_the_field_cancels_the_timer_and_clears_through_the_handle() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "a");
    let first = p.draft.id;
    p.edit.clear();
    let effects = p.on_text_changed(now);
    assert_eq!(p.draft_save, DraftSave::Clean);
    match effects.as_slice() {
        [Effect::ClearDraft(ended)] => {
            assert_eq!(ended.id, first);
            assert_eq!(
                ended.revision, 2,
                "the clear covers every revision sent before it"
            );
        }
        other => panic!("expected one clear, got {other:?}"),
    }
    assert_ne!(p.draft.id, first);
    assert_eq!(p.on_autosave_due(now + AUTOSAVE_DELAY), vec![]);
}

#[test]
fn a_whitespace_only_field_clears_the_draft_like_an_empty_one() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "a");
    let first = p.draft.id;
    p.edit.replace_text("  \t ");
    let effects = p.on_text_changed(now);
    assert_eq!(p.draft_save, DraftSave::Clean);
    match effects.as_slice() {
        [Effect::ClearDraft(ended)] => assert_eq!(ended.id, first),
        other => panic!("expected one clear, got {other:?}"),
    }
    assert_ne!(p.draft.id, first);
    assert_eq!(p.on_autosave_due(now + AUTOSAVE_DELAY), vec![]);
}

#[test]
fn a_leading_space_is_not_autosaved_until_text_follows() {
    let (mut p, now) = summoned();
    let effects = type_text(&mut p, now, " ");
    assert_eq!(p.draft_save, DraftSave::Clean);
    assert!(!effects.iter().any(|e| matches!(e, Effect::SaveDraft(_))));
    type_text(&mut p, now, "a");
    assert_eq!(
        p.on_autosave_due(now + AUTOSAVE_DELAY),
        vec![Effect::SaveDraft(p.draft.clone())]
    );
    assert_eq!(p.draft.text, " a");
}

#[test]
fn autosave_hands_over_the_latest_text_after_the_delay() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "a");
    type_text(&mut p, now + Duration::from_millis(60), "b");
    assert_eq!(
        p.on_autosave_due(now + AUTOSAVE_DELAY),
        vec![Effect::Wake(Duration::from_millis(60))],
        "the second key moved the deadline"
    );
    let effects = p.on_autosave_due(now + Duration::from_millis(60) + AUTOSAVE_DELAY);
    match effects.as_slice() {
        [Effect::SaveDraft(d)] => assert_eq!((d.text.as_str(), d.revision), ("ab", 2)),
        other => panic!("expected one save, got {other:?}"),
    }
    assert_eq!(p.draft_save, DraftSave::Writing);
}

#[test]
fn a_committed_draft_is_never_queued_again() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "line");
    let first = p.draft.id;
    p.on_submit(now);
    type_text(&mut p, now, "next");
    let mut queued = p.on_autosave_due(now + AUTOSAVE_DELAY);
    queued.extend(p.on_submit(now));
    for effect in &queued {
        match effect {
            Effect::SaveDraft(d) | Effect::Commit(d) | Effect::ClearDraft(d) => {
                assert_ne!(d.id, first)
            }
            _ => {}
        }
    }
    assert_eq!(commits(&queued).len(), 1);
}

#[test]
fn a_failed_commit_refills_only_an_empty_field() {
    let failed = |p: &mut Panel, now: Instant| {
        type_text(p, now, "first");
        let Effect::Commit(d) = p.on_submit(now).remove(0) else {
            panic!("a commit")
        };
        Written::CommitFailed {
            commit: Box::new(Commit::Draft(d)),
            error: Error::Config {
                path: "x".into(),
                reason: "disk".into(),
            },
        }
    };

    let (mut p, now) = summoned();
    let written = failed(&mut p, now);
    let id = match &written {
        Written::CommitFailed { commit, .. } => match &**commit {
            Commit::Draft(d) => d.id,
            Commit::Note(_) => unreachable!(),
        },
        _ => unreachable!(),
    };
    assert_eq!(
        p.on_written(written),
        Some(Effect::SaveDraft(p.draft.clone())),
        "a restored submission is autosaved"
    );
    assert_eq!(p.edit.text, "first");
    assert_eq!(
        p.draft.id, id,
        "a retry reuses the draft, so the same note id"
    );
    assert!(p.toast.is_none());

    let (mut p, now) = summoned();
    let written = failed(&mut p, now);
    type_text(&mut p, now, "second");
    p.on_written(written);
    assert_eq!(p.edit.text, "second", "the next line is not replaced");
}

#[test]
fn a_failed_autosave_is_retried_on_dismiss_and_quit() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "keep this draft");
    let save = Effect::SaveDraft(p.draft.clone());
    assert_eq!(p.on_autosave_due(now + AUTOSAVE_DELAY), vec![save.clone()]);

    let failed = Written::DraftFailed {
        id: p.draft.id,
        revision: p.draft.revision,
        error: Error::Config {
            path: "x".into(),
            reason: "disk".into(),
        },
    };
    p.on_written(failed);
    assert_eq!(p.on_dismiss(), vec![save.clone(), Effect::Hide]);
    assert_eq!(p.on_quit(), vec![save, Effect::Quit]);
}

#[test]
fn a_stale_autosave_cannot_clean_the_latest_revision() {
    let (mut p, now) = summoned();
    type_text(&mut p, now, "first");
    p.on_autosave_due(now + AUTOSAVE_DELAY);
    let first = p.draft.clone();
    type_text(&mut p, now, " and latest");
    p.on_autosave_due(now + AUTOSAVE_DELAY);

    p.on_written(Written::Draft {
        id: first.id,
        revision: first.revision,
        durable: Duration::ZERO,
    });
    assert_eq!(
        p.on_dismiss(),
        vec![Effect::SaveDraft(p.draft.clone()), Effect::Hide]
    );
}

#[test]
fn a_summon_checks_the_config_file_once_before_the_panel_shows() {
    let (mut p, _) = panel();
    let effects = p.on_hotkey();
    let checks = effects
        .iter()
        .filter(|e| **e == Effect::CheckConfig)
        .count();
    assert_eq!(checks, 1, "{effects:?}");
    let at = |e: Effect| effects.iter().position(|x| *x == e).unwrap();
    assert!(at(Effect::CheckConfig) < at(Effect::Show));
    p.on_focus(false);
    assert!(
        !p.on_hotkey().contains(&Effect::CheckConfig),
        "a refocus does not stat"
    );
}

fn enable_summary(p: &mut Panel) -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    let config = sigil_core::Config {
        summary: sigil_core::config::SummaryConfig {
            agent: Some("fake".parse().unwrap()),
            ..Default::default()
        },
        ..Default::default()
    };
    let paths = sigil_core::Paths::new(home.path().into(), &config);
    p.tabs.today_summary.attach(paths, config);
    home
}

#[test]
fn a_changed_note_advances_the_summary_once_after_the_last_change_settles() {
    let (mut p, now) = summoned();
    assert!(p.on_notes_changed(now).is_empty(), "no summary agent");
    assert!(p.on_summary_due(now + SUMMARY_DEBOUNCE).is_empty());

    let _home = enable_summary(&mut p);
    assert_eq!(p.on_notes_changed(now), [Effect::Wake(SUMMARY_DEBOUNCE)]);
    let later = now + Duration::from_secs(5);
    p.on_notes_changed(later);
    assert_eq!(
        p.on_summary_due(now + SUMMARY_DEBOUNCE),
        [Effect::Wake(Duration::from_secs(5))],
        "a later change starts the wait over"
    );
    assert_eq!(
        p.on_summary_due(later + SUMMARY_DEBOUNCE),
        [Effect::AdvanceSummary]
    );
    assert!(p.on_summary_due(later + SUMMARY_DEBOUNCE).is_empty());
}

#[test]
fn the_panel_knows_while_shift_is_down() {
    let (mut p, now) = summoned();
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    p.on_mods(now, shift);
    assert!(p.shift_held);
    p.on_mods(now, Mods::default());
    assert!(!p.shift_held);
    p.on_mods(now, shift);
    p.on_summon(now, None);
    assert!(!p.shift_held, "a hidden panel hears no release");
}
