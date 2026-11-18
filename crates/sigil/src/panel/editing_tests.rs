use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, Mods};
use sigil_core::config::PermissionPolicy;
use sigil_core::{Commit, Config, Error, Written};

use super::super::hint::{self, HintState};
use super::super::reload::ConfigState;
use super::super::state::DraftSave;
use super::*;

fn config(yaml: &str) -> Config {
    Config::parse(yaml).expect("a config")
}

/// A summoned panel on the Settings tab with `yaml` as its config and nothing typed.
fn settings(yaml: &str) -> (Panel, Instant) {
    let now = Instant::now();
    let mut p = Panel::new(now, None, HintState::default());
    p.config = ConfigState::new(config(yaml), None);
    p.on_hotkey();
    p.on_summon(now, None);
    p.on_focus(true);
    p.select_tab(Tab::Settings);
    (p, now)
}

fn press(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

fn cmd_key(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods {
            cmd: true,
            logo: true,
            ..Mods::default()
        },
    }
}

fn pick(p: &mut Panel, id: &str) {
    assert!(
        p.settings_rows().iter().any(|row| row.id == id),
        "no row {id}"
    );
    p.tabs.settings.picked = Some(id.to_owned());
}

fn enter(p: &mut Panel) -> Vec<Effect> {
    p.on_field_key(&press(Key::Enter)).unwrap_or_default()
}

/// Picks `id` and presses Enter on it.
fn open(p: &mut Panel, id: &str) -> Vec<Effect> {
    pick(p, id);
    enter(p)
}

fn set(setting: Setting, value: Option<&str>) -> Effect {
    Effect::ApplyEdit(ConfigEdit::Set {
        setting,
        value: value.map(str::to_owned),
    })
}

fn draft_effects(effects: &[Effect]) -> Vec<&Effect> {
    effects
        .iter()
        .filter(|e| {
            matches!(
                e,
                Effect::SaveDraft(_) | Effect::Commit(_) | Effect::ClearDraft(_)
            )
        })
        .collect()
}

fn type_value(p: &mut Panel, now: Instant, text: &str) -> Vec<Effect> {
    p.value.insert(text);
    p.on_input_changed(now)
}

const CODEX: &str = "agents:\n  - id: codex\n    command: /bin/codex-acp\n";

#[test]
fn cmd_5_and_cmd_comma_select_the_settings_tab() {
    let (mut p, _) = settings("");
    p.select_tab(Tab::Today);
    p.on_field_key(&cmd_key(Key::Command('5')));
    assert_eq!(p.tabs.tab, Tab::Settings);
    p.select_tab(Tab::Agents);
    p.on_field_key(&cmd_key(Key::Command(',')));
    assert_eq!(p.tabs.tab, Tab::Settings, "⌘, selects it from any tab");
    assert_eq!(Tab::Settings.name(), "Settings");
    assert_eq!(Tab::Settings.digit(), '5');
}

#[test]
fn selecting_the_tab_asks_for_the_tracking_status() {
    let (mut p, _) = settings("");
    p.select_tab(Tab::Today);
    assert_eq!(p.select_tab(Tab::Settings), Some(Effect::RefreshTracking));
    p.select_tab(Tab::Hooks);
    let effects = p.on_field_key(&cmd_key(Key::Command(','))).unwrap();
    assert_eq!(effects, vec![Effect::RefreshTracking]);
}

#[test]
fn up_and_down_pick_rows_when_the_field_is_empty() {
    let (mut p, _) = settings("");
    assert_eq!(
        p.tabs.settings.picked.as_deref(),
        Some("setting-hotkey"),
        "opening the tab picks its first row"
    );
    let effects = p.on_field_key(&press(Key::Down)).unwrap();
    assert_eq!(effects, vec![Effect::RevealRow("setting-notes_dir".into())]);
    p.on_field_key(&press(Key::Up));
    p.on_field_key(&press(Key::Up));
    assert_eq!(
        p.tabs.settings.picked.as_deref(),
        Some("open-config"),
        "Up from the first row wraps to the last"
    );
}

#[test]
fn with_a_line_typed_up_down_and_enter_stay_with_the_field() {
    let (mut p, now) = settings("");
    p.edit.insert("a line");
    p.on_text_changed(now);
    pick(&mut p, "setting-brief.open_on_summon");
    assert_eq!(p.on_field_key(&press(Key::Down)), None);
    assert_eq!(p.on_field_key(&press(Key::Enter)), None);
    assert_eq!(p.mode, Mode::Capture);
}

#[test]
fn a_typed_capture_line_on_the_settings_tab_still_commits_on_enter() {
    let (mut p, now) = settings("");
    pick(&mut p, "setting-brief.open_on_summon");
    p.edit.insert("buy milk");
    p.on_text_changed(now);
    assert_eq!(
        p.on_field_key(&press(Key::Enter)),
        None,
        "Enter is the field's"
    );
    let effects = p.on_input_submit(now);
    assert!(
        matches!(effects.first(), Some(Effect::Commit(d)) if d.text == "buy milk"),
        "{effects:?}"
    );
    assert_eq!(p.edit.text, "");
}

#[test]
fn enter_on_a_bool_applies_the_flipped_value_at_once() {
    let (mut p, _) = settings("");
    let effects = open(&mut p, "setting-brief.open_on_summon");
    assert_eq!(
        effects,
        vec![set(Setting::BriefOpenOnSummon, Some("false"))]
    );
    assert_eq!(p.mode, Mode::Capture, "a bool has nothing to type");
    let (mut off, _) = settings("brief:\n  open_on_summon: false\n");
    assert_eq!(
        open(&mut off, "setting-brief.open_on_summon"),
        vec![set(Setting::BriefOpenOnSummon, Some("true"))]
    );
}

#[test]
fn enter_on_a_number_starts_editing_with_the_value_selected() {
    let (mut p, _) = settings("");
    assert!(open(&mut p, "setting-summary.refresh_minutes").is_empty());
    assert_eq!(
        p.mode,
        Mode::Editing {
            target: Target::Setting(Setting::SummaryRefreshMinutes),
            saving: false
        }
    );
    assert_eq!(p.value.text, "10");
    assert_eq!(p.value.range(), (0, 2), "typing replaces it");
    assert_eq!(p.active_edit().text, "10");
    assert_eq!(
        p.field_note().map(|n| n.words),
        Some("↵ set · esc cancel".to_owned())
    );
    assert_eq!(p.editing_label().as_deref(), Some("Summary refresh"));
}

#[test]
fn entering_and_cancelling_an_edit_leaves_the_capture_state_as_it_was() {
    let (mut p, _) = settings("");
    let before = (p.edit.clone(), p.draft.clone(), p.draft_save);
    let started = open(&mut p, "setting-notes_dir");
    assert!(draft_effects(&started).is_empty());
    let cancelled = p.on_escape();
    assert!(
        cancelled.is_empty(),
        "no draft effect and no hide: {cancelled:?}"
    );
    assert_eq!(p.mode, Mode::Capture);
    assert_eq!((p.edit.clone(), p.draft.clone(), p.draft_save), before);
    assert!(p.shown, "Esc cancelled the edit and kept the panel");
}

#[test]
fn typing_while_editing_never_reaches_the_draft_or_the_hint() {
    let (mut p, now) = settings("");
    open(&mut p, "setting-notes_dir");
    let hint_before = hint::shown(&p.hint);
    let before = (p.edit.clone(), p.draft.clone(), p.draft_save);
    let effects = type_value(
        &mut p,
        now,
        "~/Documents/Sigil to benchmark virtual_rows tomorrow",
    );
    assert!(effects.is_empty(), "{effects:?}");
    assert_eq!((p.edit.clone(), p.draft.clone(), p.draft_save), before);
    assert_eq!(
        hint::shown(&p.hint),
        hint_before,
        "the save hint ignores settings text"
    );
    assert!(p.on_autosave_due(now + Duration::from_secs(1)).is_empty());
    assert_eq!(p.draft_save, DraftSave::Clean);
}

#[test]
fn a_restored_draft_mid_edit_stays_out_of_the_value() {
    let (mut p, now) = settings("");
    open(&mut p, "setting-notes_dir");
    type_value(&mut p, now, "~/notes");
    // A draft that lands in the capture field while the edit is open, as a failed commit does.
    p.edit.replace_text("restored line");
    assert_eq!(p.value.text, "~/notes");
    assert_eq!(
        p.active_edit().text,
        "~/notes",
        "the field still shows the value"
    );
    p.on_escape();
    assert_eq!(p.active_edit().text, "restored line");
}

#[test]
fn enter_while_editing_applies_the_setting_and_commits_no_note() {
    let (mut p, now) = settings("");
    open(&mut p, "setting-summary.refresh_minutes");
    type_value(&mut p, now, "15");
    assert_eq!(p.value.text, "15");
    let effects = p.on_input_submit(now);
    assert_eq!(
        effects,
        vec![set(Setting::SummaryRefreshMinutes, Some("15"))]
    );
    assert!(draft_effects(&effects).is_empty());
    assert_eq!(p.edit.text, "");
    assert!(
        matches!(p.mode, Mode::Editing { saving: true, .. }),
        "the edit stays open until the write lands"
    );
    assert!(
        p.on_input_submit(now).is_empty(),
        "a second Enter does not write twice"
    );
}

#[test]
fn enter_with_an_empty_value_unsets_an_optional_setting() {
    let (mut p, now) = settings("notes_dir: ~/elsewhere\n");
    open(&mut p, "setting-notes_dir");
    assert_eq!(p.value.text, "~/elsewhere");
    p.value.clear();
    assert_eq!(p.on_input_submit(now), vec![set(Setting::NotesDir, None)]);
}

#[test]
fn a_refused_value_keeps_editing_and_shows_the_reason() {
    let (mut p, now) = settings("");
    open(&mut p, "setting-summary.refresh_minutes");
    type_value(&mut p, now, "soon");
    p.on_input_submit(now);
    p.on_setting_refused("summary.refresh_minutes must be a number of minutes\nsecond line");
    assert_eq!(
        p.mode,
        Mode::Editing {
            target: Target::Setting(Setting::SummaryRefreshMinutes),
            saving: false
        },
        "the user can fix the value"
    );
    assert_eq!(
        p.value.text, "soon",
        "the text is kept, and replaced the selected 10"
    );
    let note = p.field_note().unwrap();
    assert!(note.warn);
    assert_eq!(
        note.words,
        "summary.refresh_minutes must be a number of minutes"
    );
    type_value(&mut p, now, "1");
    assert!(!p.field_note().unwrap().warn, "typing clears the reason");
}

#[test]
fn a_long_reason_is_truncated() {
    let (mut p, _) = settings("");
    p.on_setting_refused(&"why ".repeat(60));
    assert!(p.field_note().unwrap().words.chars().count() <= 56);
}

#[test]
fn naming_an_agent_for_the_brief_asks_twice() {
    let (mut p, now) = settings(CODEX);
    open(&mut p, "setting-brief.agent");
    assert!(matches!(p.mode, Mode::Choosing { at: 0, .. }));
    let rows = p.settings_rows();
    assert_eq!(
        rows.iter().map(|row| row.left.as_str()).collect::<Vec<_>>(),
        ["Brief agent", "Claude Code", "codex", "Custom agent…"],
        "the built-in, the configured agents, then a custom one, under what the setting does"
    );
    p.on_field_key(&press(Key::Down));
    let first = enter(&mut p);
    assert!(first.is_empty(), "picking only asks: {first:?}");
    assert_eq!(
        p.field_note().map(|n| n.words),
        Some("Sends your notes to codex's provider · ↵ confirm · esc cancel".to_owned())
    );
    let second = p.on_input_submit(now);
    assert_eq!(second, vec![set(Setting::BriefAgent, Some("codex"))]);
}

#[test]
fn the_built_in_agent_is_picked_by_its_label_and_confirmed_by_its_provider() {
    let (mut p, now) = settings("");
    open(&mut p, "setting-brief.agent");
    let rows = p.settings_rows();
    assert_eq!(rows[1].left, "Claude Code");
    assert_eq!(
        rows[1].right, "uses your Claude Code login · checking…",
        "before the worker has read a status"
    );
    assert!(enter(&mut p).is_empty());
    assert_eq!(
        p.field_note().map(|n| n.words),
        Some("Sends your notes to Claude Code (Anthropic) · ↵ confirm · esc cancel".to_owned())
    );
    assert_eq!(
        p.on_input_submit(now),
        vec![set(Setting::BriefAgent, Some("claude"))]
    );
}

#[test]
fn a_choice_shows_the_status_the_worker_read_and_a_failure_in_orange() {
    let (mut p, _) = settings(CODEX);
    p.tabs.settings.agent_status = vec![
        (
            "claude".parse().unwrap(),
            sigil_acp::AgentStatus::Worked {
                at: sigil_agents::Timestamp::UNIX_EPOCH,
            },
        ),
        (
            "codex".parse().unwrap(),
            sigil_acp::AgentStatus::Failed {
                at: sigil_agents::Timestamp::UNIX_EPOCH,
                reason: "not signed in".into(),
            },
        ),
    ];
    open(&mut p, "setting-brief.agent");
    let rows = p.settings_rows();
    assert_eq!(rows[1].right, "uses your Claude Code login · ready");
    assert_eq!(
        rows[1].right_tone,
        crate::panel::tabs::settings::Tone::Plain
    );
    assert_eq!(rows[2].right, "/bin/codex-acp · not signed in");
    assert_eq!(rows[2].right_tone, crate::panel::tabs::settings::Tone::Warn);
}

#[test]
fn typing_after_the_question_withdraws_it() {
    let (mut p, now) = settings(CODEX);
    open(&mut p, "setting-summary.agent");
    enter(&mut p);
    assert!(matches!(p.mode, Mode::Confirming { .. }));
    type_value(&mut p, now, "x");
    assert!(
        matches!(p.mode, Mode::Choosing { .. }),
        "back to the choices"
    );
    assert!(enter(&mut p).is_empty(), "it asks again");
    assert!(matches!(p.mode, Mode::Confirming { .. }));
}

#[test]
fn custom_agent_follows_the_agents_and_opens_a_command_field() {
    let (mut p, now) = settings("");
    open(&mut p, "setting-summary.agent");
    let choices = p.choices(Setting::SummaryAgent);
    assert!(matches!(choices[0], Choice::Agent { .. }));
    assert_eq!(choices[1..], [Choice::Custom]);
    p.on_field_key(&press(Key::Down));
    enter(&mut p);
    assert!(matches!(
        p.mode,
        Mode::Editing {
            target: Target::AddAgent,
            ..
        }
    ));
    assert_eq!(p.placeholder(), "command [args…]");
    assert_eq!(p.editing_label().as_deref(), Some("Custom agent"));
    let _ = now;
}

#[test]
fn a_click_on_a_choice_picks_it() {
    let (mut p, _) = settings(CODEX);
    open(&mut p, "setting-brief.agent");
    assert!(p.press_settings_row("choice-0").is_empty());
    assert!(matches!(p.mode, Mode::Confirming { .. }));
}

#[test]
fn unsetting_an_agent_needs_no_confirmation() {
    let (mut p, _) = settings(&format!("{CODEX}brief:\n  agent: codex\n"));
    open(&mut p, "setting-brief.agent");
    assert_eq!(p.choices(Setting::BriefAgent).last(), Some(&Choice::Off));
    p.on_field_key(&press(Key::Down));
    p.on_field_key(&press(Key::Down));
    assert_eq!(enter(&mut p), vec![set(Setting::BriefAgent, None)]);
}

#[test]
fn escape_cancels_the_question_and_keeps_the_panel() {
    let (mut p, now) = settings(CODEX);
    open(&mut p, "setting-brief.agent");
    enter(&mut p);
    let _ = now;
    assert!(p.on_escape().is_empty());
    assert_eq!(p.mode, Mode::Capture);
    assert!(p.shown);
}

#[test]
fn a_chord_setting_records_the_next_chord() {
    let (mut p, _) = settings("");
    assert!(open(&mut p, "setting-hotkey").is_empty());
    assert!(matches!(p.mode, Mode::Recording { saving: false, .. }));
    assert_eq!(
        p.field_note().map(|n| n.words),
        Some("esc cancel".to_owned())
    );
    assert_eq!(p.placeholder(), "Press the new shortcut");
    let chord = KeyEvent {
        key: Key::Command('k'),
        mods: Mods {
            cmd: true,
            logo: true,
            shift: true,
            ..Mods::default()
        },
    };
    let effects = p.on_field_key(&chord).unwrap();
    assert_eq!(effects, vec![set(Setting::Hotkey, Some("cmd+shift+k"))]);
}

#[test]
fn recording_ignores_plain_keys_and_never_commits() {
    let (mut p, now) = settings("");
    open(&mut p, "setting-hotkey");
    for key in [Key::Text("k".into()), Key::Enter, Key::Down, Key::Tab] {
        assert_eq!(p.on_field_key(&press(key)), Some(Vec::new()), "swallowed");
    }
    assert!(matches!(p.mode, Mode::Recording { saving: false, .. }));
    assert!(p.on_input_submit(now).is_empty());
    assert_eq!(p.edit.text, "");
}

#[test]
fn escape_cancels_recording_without_hiding() {
    let (mut p, _) = settings("");
    open(&mut p, "setting-hotkey");
    assert!(p.on_escape().is_empty());
    assert_eq!(p.mode, Mode::Capture);
    assert!(p.shown);
    let effects = p.on_escape();
    assert!(
        effects.contains(&Effect::Hide),
        "a second Esc hides: {effects:?}"
    );
}

#[test]
fn escape_in_capture_mode_still_hides_and_keeps_the_draft() {
    let (mut p, now) = settings("");
    p.edit.insert("half a thought");
    p.on_text_changed(now);
    let effects = p.on_escape();
    assert!(
        matches!(effects.as_slice(), [Effect::SaveDraft(d), Effect::Hide] if d.text == "half a thought")
    );
    assert!(!p.shown);
}

#[test]
fn the_hotkey_while_editing_cancels_the_edit_and_hides() {
    let (mut p, _) = settings("");
    open(&mut p, "setting-notes_dir");
    let effects = p.on_hotkey();
    assert_eq!(effects, vec![Effect::Hide]);
    assert_eq!(p.mode, Mode::Capture);
    assert_eq!(p.value.text, "");
    assert!(!p.shown);
}

#[test]
fn quitting_while_editing_cancels_the_edit() {
    let (mut p, _) = settings("");
    open(&mut p, "setting-hotkey");
    let effects = p.on_quit();
    assert_eq!(effects.last(), Some(&Effect::Quit));
    assert_eq!(p.mode, Mode::Capture);
}

#[test]
fn switching_tabs_cancels_the_edit() {
    let (mut p, now) = settings("");
    open(&mut p, "setting-notes_dir");
    type_value(&mut p, now, "x");
    p.on_field_key(&cmd_key(Key::Command('1')));
    assert_eq!(p.mode, Mode::Capture);
    assert_eq!(p.value.text, "");
    open(&mut p, "setting-notes_dir");
    p.select_tab(Tab::Today);
    assert_eq!(p.mode, Mode::Capture, "a click on a tab does the same");
}

#[test]
fn up_and_down_while_editing_stay_in_the_field() {
    let (mut p, _) = settings("");
    open(&mut p, "setting-notes_dir");
    p.value.clear();
    assert_eq!(p.on_field_key(&press(Key::Down)), None);
    assert_eq!(
        p.on_field_key(&press(Key::Enter)),
        None,
        "Enter reaches on_submit"
    );
    assert_eq!(p.tabs.settings.picked.as_deref(), Some("setting-notes_dir"));
}

#[test]
fn a_failed_commit_landing_mid_edit_does_not_touch_the_value() {
    let (mut p, now) = settings("");
    p.edit.insert("a line that failed");
    p.on_text_changed(now);
    let effects = p.on_submit(now);
    let Some(Effect::Commit(failed)) = effects.first().cloned() else {
        panic!("{effects:?}");
    };
    open(&mut p, "setting-notes_dir");
    type_value(&mut p, now, "~/typed");
    let retry = p.on_written(Written::CommitFailed {
        commit: Box::new(Commit::Draft(failed)),
        error: Error::NoHome,
    });
    assert_eq!(p.value.text, "~/typed");
    assert_eq!(p.active_edit().text, "~/typed");
    assert_eq!(
        p.edit.text, "a line that failed",
        "the capture text came back"
    );
    assert!(matches!(retry, Some(Effect::SaveDraft(_))));
    assert!(matches!(p.mode, Mode::Editing { .. }));
}

#[test]
fn the_cycle_of_an_agent_policy_is_one_enter() {
    let (mut p, _) = settings(CODEX);
    let effects = open(&mut p, "agent-codex");
    assert_eq!(
        effects,
        vec![Effect::ApplyEdit(ConfigEdit::AgentPolicy {
            id: "codex".parse().unwrap(),
            policy: PermissionPolicy::NotesOnly
        })]
    );
    let (mut only, _) = settings(&format!("{CODEX}    policy: notes_only\n"));
    let effects = open(&mut only, "agent-codex");
    assert!(matches!(
        effects.as_slice(),
        [Effect::ApplyEdit(ConfigEdit::AgentPolicy {
            policy: PermissionPolicy::NotesAndCwd,
            ..
        })]
    ));
}

#[test]
fn cmd_backspace_removes_an_agent_or_a_tag_rule() {
    let yaml = format!("{CODEX}hint:\n  tags:\n    - any_of: [a]\n      tag: one\n");
    let (mut p, _) = settings(&yaml);
    pick(&mut p, "agent-codex");
    assert_eq!(
        p.on_field_key(&cmd_key(Key::Backspace)),
        Some(vec![Effect::ApplyEdit(ConfigEdit::RemoveAgent(
            "codex".parse().unwrap()
        ))])
    );
    pick(&mut p, "tag-one");
    assert_eq!(
        p.on_field_key(&cmd_key(Key::Backspace)),
        Some(vec![Effect::ApplyEdit(ConfigEdit::RemoveTag(
            "one".parse().unwrap()
        ))])
    );
    pick(&mut p, "setting-hotkey");
    assert_eq!(
        p.on_field_key(&cmd_key(Key::Backspace)),
        Some(Vec::new()),
        "nothing to remove"
    );
}

#[test]
fn cmd_backspace_leaves_a_typed_line_to_the_field() {
    let (mut p, now) = settings(CODEX);
    pick(&mut p, "agent-codex");
    p.edit.insert("text");
    p.on_text_changed(now);
    assert_eq!(p.on_field_key(&cmd_key(Key::Backspace)), None);
}

#[test]
fn a_refused_removal_shows_its_reason_in_orange() {
    let (mut p, _) = settings(CODEX);
    p.on_setting_refused("brief.agent still uses agent codex; change it first");
    let note = p.field_note().unwrap();
    assert!(note.warn && note.words.starts_with("brief.agent still uses"));
    p.on_field_key(&press(Key::Down));
    assert_eq!(p.field_note(), None, "the next key clears it");
}

#[test]
fn add_agent_parses_the_words_and_adds_with_the_default_policy() {
    let (mut p, now) = settings("");
    open(&mut p, "add-agent");
    assert_eq!(p.placeholder(), "command [args…]");
    assert_eq!(p.value.text, "");
    type_value(&mut p, now, r#"/bin/codex-acp --profile "my profile""#);
    let effects = p.on_input_submit(now);
    let [Effect::ApplyEdit(ConfigEdit::AddAgent(agent))] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    assert_eq!(agent.id.to_string(), "codex-acp");
    assert_eq!(agent.args, ["--profile", "my profile"]);
    assert_eq!(agent.policy, PermissionPolicy::default());
}

#[test]
fn a_custom_agent_with_no_command_stays_open_with_the_reason() {
    let (mut p, now) = settings("");
    open(&mut p, "add-agent");
    type_value(&mut p, now, "   ");
    assert!(p.on_input_submit(now).is_empty());
    assert!(p.field_note().unwrap().warn);
    assert!(matches!(p.mode, Mode::Editing { saving: false, .. }));
}

#[test]
fn add_tag_rule_parses_a_tag_and_its_words() {
    let (mut p, now) = settings("");
    open(&mut p, "add-tag");
    assert_eq!(p.placeholder(), "tag word [word…]");
    type_value(&mut p, now, "rune rune ui");
    let effects = p.on_input_submit(now);
    let [Effect::ApplyEdit(ConfigEdit::AddTag(rule))] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    assert_eq!(
        (rule.tag.to_string(), rule.any_of.clone()),
        ("rune".into(), vec!["rune".into(), "ui".into()])
    );
}

#[test]
fn a_write_that_lands_ends_the_edit_and_toasts() {
    let (mut p, now) = settings("");
    open(&mut p, "setting-summary.refresh_minutes");
    type_value(&mut p, now, "15");
    p.on_input_submit(now);
    let effects = p.on_setting_saved(now);
    assert_eq!(p.mode, Mode::Capture);
    assert_eq!(p.value.text, "");
    assert_eq!(p.toast.as_ref().map(|t| &*t.words), Some("Saved"));
    assert_eq!(effects, vec![Effect::Wake(toast::SHOWN_FOR)]);
}

#[test]
fn a_toggle_that_lands_toasts_without_touching_a_new_edit() {
    let (mut p, now) = settings("");
    open(&mut p, "setting-notes_dir");
    p.on_setting_saved(now);
    assert!(
        matches!(p.mode, Mode::Editing { saving: false, .. }),
        "not the edit that was saved"
    );
}

#[test]
fn tracking_enter_installs_unless_installed_and_cmd_backspace_removes() {
    use crate::panel::tabs::settings::TrackingRead;
    use sigil_agents::tracking::Status;
    let (mut p, _) = settings("");
    pick(&mut p, "track-claude-code");
    assert!(
        enter(&mut p).is_empty(),
        "nothing is known until the read lands"
    );
    p.tabs.settings.tracking = Some(TrackingRead {
        claude: Status::NotInstalled,
        codex: Status::Installed,
        codex_features: true,
        claude_file: "settings.json".into(),
        codex_file: "hooks.json".into(),
    });
    assert_eq!(
        enter(&mut p),
        vec![Effect::ChangeTracking {
            tool: AgentTool::ClaudeCode,
            install: true
        }]
    );
    assert_eq!(
        p.on_field_key(&cmd_key(Key::Backspace)),
        Some(Vec::new()),
        "nothing to remove"
    );
    pick(&mut p, "track-codex");
    assert!(enter(&mut p).is_empty(), "already installed");
    assert_eq!(
        p.on_field_key(&cmd_key(Key::Backspace)),
        Some(vec![Effect::ChangeTracking {
            tool: AgentTool::Codex,
            install: false
        }])
    );
}

#[test]
fn open_config_and_the_error_notice_open_the_file() {
    let (mut p, _) = settings("");
    assert_eq!(open(&mut p, "open-config"), vec![Effect::OpenConfig]);
    p.config.error = Some("bad".into());
    assert_eq!(open(&mut p, "notice-error"), vec![Effect::OpenConfig]);
}

#[test]
fn enter_on_a_tag_row_or_with_nothing_picked_does_nothing() {
    let (mut p, _) = settings("hint:\n  tags:\n    - any_of: [a]\n      tag: one\n");
    assert!(open(&mut p, "tag-one").is_empty());
    p.tabs.settings.picked = None;
    assert_eq!(p.on_field_key(&press(Key::Enter)), None);
}

#[test]
fn settings_keys_do_nothing_on_other_tabs() {
    let (mut p, _) = settings("");
    pick(&mut p, "setting-brief.open_on_summon");
    p.select_tab(Tab::Today);
    assert_eq!(p.on_field_key(&press(Key::Enter)), None);
}

#[test]
fn a_click_on_a_row_picks_it_and_does_what_enter_does() {
    let (mut p, _) = settings("");
    let effects = p.press_settings_row("setting-notes_dir");
    assert!(effects.is_empty());
    assert_eq!(p.tabs.settings.picked.as_deref(), Some("setting-notes_dir"));
    assert!(
        matches!(
            &p.mode,
            Mode::Editing {
                target: Target::Setting(_),
                ..
            }
        ),
        "the field now edits the value"
    );
    assert!(p.edit.text.is_empty(), "the capture draft is untouched");
}

#[test]
fn a_click_on_a_section_label_does_nothing() {
    let (mut p, _) = settings("");
    assert!(p.press_settings_row("label-general").is_empty());
    assert_eq!(p.mode, Mode::Capture);
    assert_eq!(p.tabs.settings.picked.as_deref(), Some("setting-hotkey"));
}

#[test]
fn the_hotkey_while_recording_is_heard_as_a_chord_not_a_dismiss() {
    let (mut p, _) = settings("");
    p.shown = true;
    p.keys = true;
    open(&mut p, "setting-hotkey");
    assert!(p.on_hotkey().is_empty(), "the panel stays");
    assert!(p.shown);
    assert!(matches!(p.mode, Mode::Recording { .. }));
    assert!(
        p.field_note()
            .unwrap()
            .words
            .starts_with("That is the hotkey now")
    );
}

#[test]
fn a_model_or_effort_is_picked_from_a_list_without_a_second_enter() {
    let (mut p, _) = settings("summary:\n  effort: high\n");
    open(&mut p, "setting-summary.model");
    assert!(
        matches!(p.mode, Mode::Choosing { at: 0, .. }),
        "Default is current"
    );
    let rows = p.settings_rows();
    assert_eq!(
        rows.iter().map(|row| row.left.as_str()).collect::<Vec<_>>(),
        ["Summary model", "Default", "Haiku", "Sonnet", "Opus"]
    );
    p.on_field_key(&press(Key::Down));
    assert_eq!(
        enter(&mut p),
        vec![set(Setting::SummaryModel, Some("haiku"))]
    );

    let (mut p, _) = settings("summary:\n  effort: high\n");
    open(&mut p, "setting-summary.effort");
    assert!(
        matches!(p.mode, Mode::Choosing { at: 3, .. }),
        "the list opens on High"
    );
    p.on_field_key(&press(Key::Up));
    p.on_field_key(&press(Key::Up));
    p.on_field_key(&press(Key::Up));
    assert_eq!(
        enter(&mut p),
        vec![set(Setting::SummaryEffort, None)],
        "Default unsets it"
    );
}

#[test]
fn a_model_typed_in_config_stays_a_choice() {
    let (mut p, _) = settings("brief:\n  model: claude-opus-5-5\n");
    open(&mut p, "setting-brief.model");
    assert!(matches!(p.mode, Mode::Choosing { at: 1, .. }));
    let rows = p.settings_rows();
    assert_eq!(rows[2].left, "claude-opus-5-5");
    assert_eq!(rows[2].right, "set in config.yaml");
}
