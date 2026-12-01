use super::*;
use crate::config::SecretRef;

fn diff(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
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

fn id(s: &str) -> AgentId {
    s.parse().unwrap()
}

fn profile(name: &str) -> AgentProfile {
    AgentProfile {
        id: id(name),
        command: "/opt/bin/acp".into(),
        args: vec!["--yes".into(), "a b".into(), "x,y".into()],
        env: [
            ("PATH".to_owned(), EnvValue::Plain("/bin:/usr/bin".into())),
            (
                "KEY".to_owned(),
                EnvValue::Secret {
                    keychain: SecretRef {
                        service: "sigil-notes".into(),
                        account: "me@x: y".into(),
                    },
                },
            ),
        ]
        .into(),
        policy: PermissionPolicy::NotesOnly,
    }
}

/// A value for each setting that differs from the default and needs a listed agent.
fn sample(setting: Setting) -> &'static str {
    match setting.kind() {
        SettingKind::Chord => "ctrl+alt+space",
        SettingKind::Path => "~/My Notes #1",
        SettingKind::Agent => "claude",
        SettingKind::Model => "haiku",
        SettingKind::Effort => "low",
        SettingKind::Minutes => "15",
        SettingKind::Seconds => "90",
    }
}

#[test]
fn each_setting_on_the_default_file_changes_only_its_own_line() {
    for setting in Setting::ALL {
        let new = set(DEFAULT_FILE, setting, Some(sample(setting))).expect("sets");
        let (removed, added) = diff(DEFAULT_FILE, &new);
        if setting == Setting::NotesDir {
            // The only mention is a comment, so the key is appended and nothing is removed.
            assert!(removed.is_empty(), "{setting}: {removed:?}");
            assert_eq!(added.len(), 1, "{setting}: {added:?}");
        } else {
            assert_eq!(removed.len(), 1, "{setting}: {removed:?}");
            assert_eq!(added.len(), 1, "{setting}: {added:?}");
            let key = setting.key().rsplit('.').next().unwrap();
            assert!(removed[0].trim_start().starts_with(key), "{removed:?}");
            assert!(added[0].trim_start().starts_with(key), "{added:?}");
        }
        let config = Config::parse(&new).unwrap();
        assert_eq!(setting.get(&config), sample(setting), "{setting}");
    }
}

#[test]
fn a_trailing_comment_survives_a_change() {
    let text = "hotkey: cmd+shift+space   # my chord\n";
    let new = set(text, Setting::Hotkey, Some("ctrl+space")).unwrap();
    assert_eq!(new, "hotkey: ctrl+space   # my chord\n");
}

#[test]
fn a_key_in_a_deleted_section_is_recreated() {
    let text: String = DEFAULT_FILE
        .lines()
        .filter(|l| !l.starts_with("summary:") && !l.starts_with("  agent:"))
        .filter(|l| !l.starts_with("  refresh_minutes:") && !l.starts_with("  timeout_seconds:"))
        .filter(|l| !l.starts_with("  model:") && !l.starts_with("  effort:"))
        .map(|l| format!("{l}\n"))
        .collect();
    assert!(!text.contains("timeout_seconds"));
    let new = set(&text, Setting::SummaryTimeoutSeconds, Some("90")).unwrap();
    assert!(new.ends_with("summary:\n  timeout_seconds: 90\n"), "{new}");
    let config = Config::parse(&new).unwrap();
    assert_eq!(config.summary.timeout_seconds, 90);
    assert_eq!(config.summary.refresh_minutes, 10);
}

#[test]
fn settings_apply_to_an_empty_file() {
    for setting in Setting::ALL {
        let new = set("", setting, Some(sample(setting))).unwrap();
        let config = Config::parse(&new).unwrap();
        assert_eq!(setting.get(&config), sample(setting), "{setting}");
    }
    assert_eq!(
        set("", Setting::SummaryRefreshMinutes, Some("5")).unwrap(),
        "summary:\n  refresh_minutes: 5\n"
    );
}

#[test]
fn unsetting_notes_dir_when_only_a_comment_names_it_changes_nothing() {
    let new = set(DEFAULT_FILE, Setting::NotesDir, None).unwrap();
    assert_eq!(new, DEFAULT_FILE);
    assert_eq!(
        set(DEFAULT_FILE, Setting::NotesDir, Some("")).unwrap(),
        DEFAULT_FILE
    );
}

#[test]
fn unsetting_notes_dir_removes_the_line_and_leaves_the_comments() {
    let with = set(DEFAULT_FILE, Setting::NotesDir, Some("~/Notes")).unwrap();
    assert!(with.ends_with("notes_dir: ~/Notes\n"));
    let without = set(&with, Setting::NotesDir, None).unwrap();
    assert_eq!(without, DEFAULT_FILE);
}

#[test]
fn unsetting_an_agent_writes_null() {
    let text = "summary:\n  agent: claude  # today\n  refresh_minutes: 10\n";
    let new = set(text, Setting::SummaryAgent, None).unwrap();
    assert_eq!(
        new,
        "summary:\n  agent: null  # today\n  refresh_minutes: 10\n"
    );
    assert_eq!(Config::parse(&new).unwrap().summary.agent, None);
}

#[test]
fn a_path_needing_quotes_round_trips_with_its_tilde() {
    let new = set(DEFAULT_FILE, Setting::NotesDir, Some("~/My Notes #1")).unwrap();
    assert!(new.contains("notes_dir: \"~/My Notes #1\"\n"), "{new}");
    let config = Config::parse(&new).unwrap();
    assert_eq!(config.notes_dir, Some(PathBuf::from("~/My Notes #1")));
    assert_eq!(Setting::NotesDir.get(&config), "~/My Notes #1");
}

#[test]
fn a_tilde_path_stays_as_typed() {
    let new = set("", Setting::NotesDir, Some("~/Documents/Sigil")).unwrap();
    assert_eq!(new, "notes_dir: ~/Documents/Sigil\n");
}

#[test]
fn an_agent_must_be_built_in_or_listed() {
    let error = set(DEFAULT_FILE, Setting::SummaryAgent, Some("codex")).expect_err("unknown");
    assert!(
        error.contains("codex") && error.contains("claude"),
        "{error}"
    );
    let text = add_agent(DEFAULT_FILE, &profile("codex")).unwrap();
    let new = set(&text, Setting::SummaryAgent, Some("codex")).unwrap();
    assert_eq!(
        Config::parse(&new).unwrap().summary.agent,
        Some(id("codex"))
    );
    set(DEFAULT_FILE, Setting::SummaryAgent, Some("bad id")).expect_err("not a slug");
}

#[test]
fn invalid_values_are_refused() {
    for (setting, value) in [
        (Setting::Hotkey, ""),
        (Setting::Hotkey, "a\nb"),
        (Setting::NotesDir, "a\nb"),
        (Setting::SummaryRefreshMinutes, "0"),
        (Setting::SummaryRefreshMinutes, "-3"),
        (Setting::SummaryRefreshMinutes, "ten"),
        (Setting::SummaryRefreshMinutes, "99999999"),
        (Setting::SummaryTimeoutSeconds, "3601"),
        (Setting::SummaryTimeoutSeconds, "1.5"),
    ] {
        let result = set(DEFAULT_FILE, setting, Some(value));
        assert!(result.is_err(), "{setting} {value:?} gave {result:?}");
    }
    for setting in [
        Setting::Hotkey,
        Setting::SummaryTimeoutSeconds,
        Setting::SummaryRefreshMinutes,
    ] {
        set(DEFAULT_FILE, setting, None).expect_err("cannot be unset");
    }
}

#[test]
fn a_file_that_does_not_parse_is_refused() {
    let error = set("summary: [not, a, mapping]\n", Setting::Hotkey, Some("a")).expect_err("bad");
    assert!(error.contains("does not parse"), "{error}");
}

#[test]
fn a_parent_the_editor_cannot_change_safely_is_refused_not_guessed() {
    let text = "summary: { agent: null }\n";
    let error = set(text, Setting::SummaryRefreshMinutes, Some("5")).expect_err("flow");
    assert!(error.contains("summary"), "{error}");
}

#[test]
fn setting_names_round_trip_and_unknown_ones_list_the_choices() {
    for setting in Setting::ALL {
        assert_eq!(setting.key().parse::<Setting>(), Ok(setting));
        assert!(!setting.title().is_empty());
    }
    let error = "nope".parse::<Setting>().expect_err("unknown");
    assert!(error.contains("summary.refresh_minutes"), "{error}");
    assert!(Setting::SummaryAgent.sends_notes());
    assert!(!Setting::Hotkey.sends_notes() && !Setting::NotesDir.sends_notes());
    assert_eq!(Setting::SummaryRefreshMinutes.kind(), SettingKind::Minutes);
}

#[test]
fn get_shows_every_default() {
    let config = Config::default();
    let shown: Vec<String> = Setting::ALL.iter().map(|s| s.get(&config)).collect();
    assert_eq!(shown, ["cmd+shift+space", "", "", "10", "60", "", ""]);
}

#[test]
fn adding_then_removing_an_agent_returns_to_the_original_config() {
    let original = Config::parse(DEFAULT_FILE).unwrap();
    let added = add_agent(DEFAULT_FILE, &profile("codex")).unwrap();
    let config = Config::parse(&added).unwrap();
    assert_eq!(config.agents, vec![profile("codex")]);
    let removed = remove_agent(&added, &id("codex")).unwrap();
    assert_eq!(Config::parse(&removed).unwrap(), original);
}

#[test]
fn the_commented_agent_example_is_not_touched_by_add_agent() {
    let added = add_agent(DEFAULT_FILE, &profile("codex")).unwrap();
    let (removed, new) = diff(DEFAULT_FILE, &added);
    assert_eq!(removed, vec!["agents: []".to_string()]);
    assert_eq!(new[0], "agents:");
    for line in DEFAULT_FILE
        .lines()
        .filter(|l| l.starts_with("# ") || *l == "#")
    {
        assert!(added.lines().any(|l| l == line), "lost {line:?}");
    }
    let example = "# agents:\n#   - id: claude\n#     command: npx\n";
    assert!(added.contains(example));
}

#[test]
fn a_second_agent_is_appended_to_the_existing_list() {
    let text =
        "agents:\n  - id: a   # mine\n    command: /bin/a\n# about hint\nhint:\n  tags: []\n";
    let new = add_agent(text, &profile("b")).unwrap();
    assert!(new.starts_with("agents:\n  - id: a   # mine\n    command: /bin/a\n  - id: b\n"));
    assert!(new.contains("# about hint\nhint:"));
    assert_eq!(Config::parse(&new).unwrap().agents.len(), 2);
}

#[test]
fn agent_values_that_need_quoting_round_trip() {
    let mut weird = profile("weird");
    weird.command = "/Applications/My Agent #2/run".into();
    weird.args = vec![
        "".into(),
        "true".into(),
        "08:30".into(),
        "[x]".into(),
        "a: b".into(),
    ];
    weird.env.insert("Y".into(), EnvValue::Plain("yes".into()));
    weird
        .env
        .insert("EMPTY".into(), EnvValue::Plain(String::new()));
    let new = add_agent("", &weird).unwrap();
    assert_eq!(Config::parse(&new).unwrap().agents, vec![weird]);
}

#[test]
fn a_duplicate_agent_is_refused() {
    let added = add_agent(DEFAULT_FILE, &profile("codex")).unwrap();
    add_agent(&added, &profile("codex")).expect_err("duplicate agent");
}

#[test]
fn removing_an_agent_is_refused_while_a_setting_uses_it() {
    let text = add_agent(DEFAULT_FILE, &profile("codex")).unwrap();
    let text = set(&text, Setting::SummaryAgent, Some("codex")).unwrap();
    let error = remove_agent(&text, &id("codex")).expect_err("in use");
    assert!(error.contains("summary.agent"), "{error}");
    remove_agent(DEFAULT_FILE, &id("ghost")).expect_err("missing");
}

#[test]
fn an_agent_policy_changes_and_nothing_else_does() {
    let mut plain = profile("codex");
    plain.policy = PermissionPolicy::NotesAndCwd;
    let text = add_agent(DEFAULT_FILE, &plain).unwrap();
    let new = set_agent_policy(&text, &id("codex"), PermissionPolicy::NotesOnly).unwrap();
    let (removed, added) = diff(&text, &new);
    assert_eq!(removed, vec!["    policy: notes_and_cwd".to_string()]);
    assert_eq!(added, vec!["    policy: notes_only".to_string()]);
    set_agent_policy(&text, &id("ghost"), PermissionPolicy::NotesOnly).expect_err("missing");
}

#[test]
fn the_first_comment_lines_describe_in_place_edits() {
    let head: Vec<&str> = DEFAULT_FILE.lines().take(3).collect();
    assert!(
        head[1].contains("edits that one value in place"),
        "{head:?}"
    );
    assert!(!DEFAULT_FILE.contains("never overwrites"));
}

#[test]
fn every_setting_applied_in_sequence_always_reparses_to_the_expected_config() {
    let mut text = DEFAULT_FILE.to_owned();
    let mut config = Config::parse(&text).unwrap();
    let values = |kind: SettingKind| -> Vec<&'static str> {
        match kind {
            SettingKind::Chord => vec!["ctrl+alt+space", "cmd+shift+k", "f13"],
            SettingKind::Path => vec![
                "~/Notes",
                "~/My Notes #1",
                "rel/dir",
                "/abs/with: colon",
                "true",
            ],
            SettingKind::Agent => vec!["claude", "codex"],
            SettingKind::Model => vec!["haiku", "claude-sonnet-5-5", "opus[1m]"],
            SettingKind::Effort => vec!["low", "xhigh", "max"],
            SettingKind::Minutes => vec!["1", "10", "10080"],
            SettingKind::Seconds => vec!["1", "60", "3600"],
        }
    };
    text = add_agent(&text, &profile("codex")).unwrap();
    config.agents.push(profile("codex"));
    for round in 0..3 {
        for setting in Setting::ALL {
            for value in values(setting.kind()) {
                let new = set(&text, setting, Some(value))
                    .unwrap_or_else(|e| panic!("round {round} {setting}={value}: {e}"));
                let parsed = Config::parse(&new).unwrap();
                assert_eq!(parsed.agents, config.agents);
                assert_eq!(setting.get(&parsed), value, "{setting}");
                let others: Vec<(Setting, String)> = Setting::ALL
                    .iter()
                    .filter(|s| **s != setting)
                    .map(|s| (*s, s.get(&config)))
                    .collect();
                for (other, before) in others {
                    assert_eq!(other.get(&parsed), before, "{setting} disturbed {other}");
                }
                text = new;
                config = parsed;
            }
            if setting.optional() {
                text = set(&text, setting, None).unwrap();
                config = Config::parse(&text).unwrap();
                assert_eq!(setting.get(&config), "");
            }
        }
    }
    // Everything the user wrote around the settings is still there.
    for line in DEFAULT_FILE.lines().filter(|l| l.starts_with('#')) {
        assert!(text.lines().any(|l| l == line), "lost {line:?}");
    }
}

#[test]
fn apply_writes_the_edit_atomically_and_returns_the_new_config() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.yaml");
    std::fs::write(&path, DEFAULT_FILE).unwrap();
    let config = apply(&path, |t| set(t, Setting::Hotkey, Some("ctrl+space"))).unwrap();
    assert_eq!(config.hotkey, "ctrl+space");
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(diff(DEFAULT_FILE, &text).0.len(), 1);
    let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(names.len(), 1, "no temp file is left behind");
}

#[test]
fn apply_on_a_missing_file_starts_from_the_default_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("home").join("config.yaml");
    let config = apply(&path, |t| {
        set(t, Setting::SummaryTimeoutSeconds, Some("90"))
    })
    .unwrap();
    assert_eq!(config.summary.timeout_seconds, 90);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("# Sigil settings."));
    assert_eq!(
        diff(DEFAULT_FILE, &text).0,
        vec!["  timeout_seconds: 60".to_string()]
    );
}

#[test]
fn apply_leaves_the_file_alone_when_the_edit_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.yaml");
    std::fs::write(&path, DEFAULT_FILE).unwrap();
    let error = apply(&path, |t| {
        set(t, Setting::SummaryRefreshMinutes, Some("zero"))
    })
    .expect_err("invalid");
    assert!(matches!(error, Error::ConfigEdit { .. }), "{error}");
    assert!(error.to_string().contains("config.yaml"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), DEFAULT_FILE);
}

#[test]
fn apply_on_a_file_that_does_not_parse_is_an_error_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.yaml");
    let bad = "# mine\nhotkey: [unclosed\n";
    std::fs::write(&path, bad).unwrap();
    let error = apply(&path, |t| {
        set(t, Setting::SummaryTimeoutSeconds, Some("90"))
    })
    .expect_err("bad");
    assert!(matches!(error, Error::Config { .. }), "{error}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
}

#[test]
fn apply_does_not_rewrite_a_file_an_edit_leaves_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.yaml");
    std::fs::write(&path, DEFAULT_FILE).unwrap();
    let before = std::fs::metadata(&path).unwrap().modified().unwrap();
    apply(&path, |t| set(t, Setting::NotesDir, None)).unwrap();
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        before
    );
}

#[test]
fn model_and_effort_refuse_what_is_no_option_value() {
    for (setting, bad) in [
        (Setting::SummaryModel, "two words"),
        (Setting::SummaryModel, "haiku\""),
        (Setting::SummaryEffort, "very high"),
    ] {
        assert!(
            set(DEFAULT_FILE, setting, Some(bad)).is_err(),
            "{setting}={bad}"
        );
    }
    let new = set(DEFAULT_FILE, Setting::SummaryEffort, Some("high")).unwrap();
    assert_eq!(
        Config::parse(&new).unwrap().summary.effort.as_deref(),
        Some("high")
    );
    let unset = set(&new, Setting::SummaryEffort, Some("")).unwrap();
    assert_eq!(Config::parse(&unset).unwrap().summary.effort, None);
}

#[test]
fn a_file_with_the_retired_brief_section_still_takes_edits() {
    let text = format!("{DEFAULT_FILE}\nbrief:\n  agent: claude\n  open_on_summon: true\n");
    let new = set(&text, Setting::SummaryAgent, Some("claude")).unwrap();
    assert_eq!(
        Config::parse(&new).unwrap().summary.agent,
        Some(id("claude"))
    );
    assert!(new.ends_with("brief:\n  agent: claude\n  open_on_summon: true\n"));
}
