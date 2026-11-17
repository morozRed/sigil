use std::time::{Duration, Instant};

use sigil_core::config::{SummaryConfig, TagRule};

use super::*;
use crate::panel::hint::HintState;

fn config(yaml: &str) -> Config {
    Config::parse(yaml).expect("config parses")
}

#[test]
fn nothing_changed_plans_nothing() {
    let config = Config::default();
    assert_eq!(plan(&config, &config.clone()), vec![]);
}

#[test]
fn a_tag_rule_change_plans_the_hint() {
    let new = config("hint:\n  tags:\n    - any_of: [rune]\n      tag: rune\n");
    assert_eq!(plan(&Config::default(), &new), [ConfigAction::Hint]);
}

#[test]
fn the_brief_flag_plans_only_itself() {
    let new = config("brief:\n  open_on_summon: false\n");
    assert_eq!(
        plan(&Config::default(), &new),
        [ConfigAction::BriefOnSummon]
    );
}

#[test]
fn each_summary_setting_plans_the_summary() {
    let old = Config::default();
    for yaml in [
        "summary:\n  agent: claude\n",
        "summary:\n  refresh_minutes: 30\n",
        "summary:\n  timeout_seconds: 5\n",
    ] {
        assert_eq!(plan(&old, &config(yaml)), [ConfigAction::Summary], "{yaml}");
    }
}

#[test]
fn an_agent_profile_change_plans_the_summary_because_it_asks_through_the_profile() {
    let new = config("agents:\n  - id: claude\n    command: /bin/claude\n");
    assert_eq!(plan(&Config::default(), &new), [ConfigAction::Summary]);
}

#[test]
fn a_new_hotkey_plans_a_rebind_to_it() {
    let new = config("hotkey: ctrl+alt+k\n");
    assert_eq!(
        plan(&Config::default(), &new),
        [ConfigAction::Hotkey("ctrl+alt+k".into())]
    );
}

#[test]
fn a_new_notes_dir_waits_for_a_restart() {
    let new = config("notes_dir: ~/Documents/Sigil\n");
    assert_eq!(
        plan(&Config::default(), &new),
        [ConfigAction::RestartNeeded("notes_dir")]
    );
}

#[test]
fn several_changes_plan_in_a_fixed_order() {
    let new = config(
        "hotkey: ctrl+alt+k\nnotes_dir: /n\nsummary:\n  agent: claude\nbrief:\n  open_on_summon: false\nhint:\n  tags: []\n",
    );
    assert_eq!(
        plan(&Config::default(), &new),
        [
            ConfigAction::Hint,
            ConfigAction::BriefOnSummon,
            ConfigAction::Summary,
            ConfigAction::Hotkey("ctrl+alt+k".into()),
            ConfigAction::RestartNeeded("notes_dir"),
        ]
    );
}

#[test]
fn updates_settings_need_nothing_from_the_panel() {
    let new = config("updates:\n  check: false\n");
    assert_eq!(plan(&Config::default(), &new), vec![]);
}

fn state() -> ConfigState {
    ConfigState::new(Config::default(), None)
}

fn good(config: Config) -> Landed {
    Landed {
        stamp: None,
        config: Ok(config),
    }
}

fn bad(reason: &str) -> Landed {
    Landed {
        stamp: None,
        config: Err(reason.into()),
    }
}

#[test]
fn a_parse_failure_keeps_the_old_config_and_sets_the_error() {
    let mut state = state();
    assert!(state.landed(bad("unknown field `hotkeys`")).is_none());
    assert_eq!(state.error.as_deref(), Some("unknown field `hotkeys`"));
    assert_eq!(state.current, Config::default());
}

#[test]
fn a_later_good_load_clears_the_error() {
    let mut state = state();
    state.landed(bad("nope"));
    let fixed = state
        .landed(good(config("hotkey: ctrl+alt+k\n")))
        .expect("good");
    assert_eq!(
        state.error.as_deref(),
        Some("nope"),
        "landing alone keeps it"
    );
    state.accept(fixed);
    assert_eq!(state.error, None);
    assert_eq!(state.current.hotkey, "ctrl+alt+k");
}

#[test]
fn a_changed_notes_dir_is_listed_until_it_is_put_back() {
    let mut state = state();
    state.accept(config("notes_dir: /elsewhere\n"));
    assert_eq!(state.restart_needed, ["notes_dir"]);
    state.accept(config("hotkey: ctrl+alt+k\nnotes_dir: /elsewhere\n"));
    assert_eq!(
        state.restart_needed,
        ["notes_dir"],
        "a later reload keeps it"
    );
    state.accept(Config::default());
    assert!(state.restart_needed.is_empty());
}

#[test]
fn a_changed_stamp_is_stale_and_an_unchanged_one_is_not() {
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(10);
    let state = ConfigState::new(Config::default(), Some((at, 7)));
    assert!(!state.is_stale(Some((at, 7))));
    assert!(state.is_stale(Some((at + Duration::from_secs(1), 7))));
    assert!(state.is_stale(Some((at, 8))));
    assert!(state.is_stale(None), "a deleted file is a change");
}

#[test]
fn a_broken_file_is_read_once_until_it_changes_again() {
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(10);
    let mut state = state();
    state.landed(Landed {
        stamp: Some((at, 3)),
        config: Err("bad".into()),
    });
    assert!(!state.is_stale(Some((at, 3))));
    assert!(state.is_stale(Some((at, 9))));
}

#[test]
fn the_stamp_follows_the_file_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.yaml");
    assert_eq!(stamp(&file), None, "no file");
    std::fs::write(&file, "hotkey: cmd+shift+space\n").unwrap();
    let first = stamp(&file);
    assert!(first.is_some());
    assert_eq!(stamp(&file), first, "unchanged");
    std::fs::write(&file, "hotkey: cmd+shift+space\n# longer\n").unwrap();
    assert_ne!(stamp(&file), first, "the length changed");
}

#[test]
fn reading_a_missing_file_gives_the_defaults_and_a_bad_one_gives_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.yaml");
    let missing = read(&file);
    assert_eq!(
        (missing.stamp, missing.config),
        (None, Ok(Config::default()))
    );
    std::fs::write(&file, "hotkeys: oops\n").unwrap();
    let broken = read(&file);
    assert!(broken.stamp.is_some());
    assert!(broken.config.is_err());
}

fn panel() -> (Panel, Instant) {
    let now = Instant::now();
    (Panel::new(now, None, HintState::default()), now)
}

#[test]
fn applying_a_config_changes_the_hint_rules_and_reruns_the_hint_on_the_field() {
    let (mut panel, now) = panel();
    panel.edit.insert("rune docs need a pass");
    panel.on_text_changed(now);
    assert_eq!(hint::shown(&panel.hint), "↵ save");
    // The field's text stays, so only a re-run of the hint can pick the new rules up.
    panel.apply_config(config(
        "hint:\n  tags:\n    - any_of: [rune]\n      tag: rune\n",
    ));
    assert_eq!(hint::shown(&panel.hint), "↵ save as #rune");
    let rule = TagRule {
        any_of: vec!["rune".into()],
        tag: "rune".parse().unwrap(),
    };
    assert_eq!(panel.config.current.hint.tags, [rule]);
    panel.apply_config(Config::default());
    assert_eq!(hint::shown(&panel.hint), "↵ save");
}

#[test]
fn applying_the_brief_flag_reaches_the_tabs() {
    let (mut panel, _) = panel();
    panel.tabs.enable_brief_on_summon(true);
    panel.apply_config(config("brief:\n  open_on_summon: false\n"));
    assert!(!panel.tabs.brief_on_summon());
}

#[test]
fn the_host_is_left_the_actions_that_need_a_handle() {
    let (mut panel, _) = panel();
    let left = panel.apply_config(config(
        "hotkey: ctrl+alt+k\nnotes_dir: /n\nsummary:\n  refresh_minutes: 3\nbrief:\n  open_on_summon: false\n",
    ));
    assert_eq!(
        left,
        [
            ConfigAction::Summary,
            ConfigAction::Hotkey("ctrl+alt+k".into())
        ]
    );
    assert_eq!(panel.config.restart_needed, ["notes_dir"]);
    assert_eq!(
        panel.config.current.summary,
        SummaryConfig {
            refresh_minutes: 3,
            ..Default::default()
        }
    );
}

#[test]
fn a_rebind_registers_a_new_chord_and_leaves_the_active_one_alone() {
    let file = "/h/config.yaml";
    let same = rebind("cmd+shift+space", "cmd+shift+space", file);
    assert_eq!((same.chord, same.warning), (None, None));
    let new = rebind("cmd+shift+space", "ctrl+alt+k", file);
    assert_eq!(new.chord.as_deref(), Some("ctrl+alt+k"));
    assert_eq!(new.warning, None);
}

#[test]
fn a_rebind_to_a_non_chord_falls_back_to_the_default_with_a_warning() {
    let file = "/h/config.yaml";
    let bad = rebind("ctrl+alt+k", "banana", file);
    assert_eq!(bad.chord.as_deref(), Some("cmd+shift+space"));
    assert!(
        bad.warning
            .is_some_and(|w| w.contains("banana") && w.contains(file))
    );
    let already = rebind("cmd+shift+space", "banana", file);
    assert_eq!(already.chord, None);
    assert!(already.warning.is_some());
}
