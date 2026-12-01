use rune::{Key, KeyEvent, Mods};

use super::*;

fn config(yaml: &str) -> Config {
    Config::parse(yaml).expect("a config")
}

fn ids(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|row| row.id.as_str()).collect()
}

fn press(key: Key, mods: Mods) -> KeyEvent {
    KeyEvent { key, mods }
}

fn tab_picking(id: &str) -> SettingsTab {
    SettingsTab {
        picked: Some(id.to_owned()),
        ..SettingsTab::default()
    }
}

fn cmd() -> Mods {
    Mods {
        cmd: true,
        logo: true,
        ..Mods::default()
    }
}

fn read(claude: Status, codex: Status, features: bool) -> TrackingRead {
    TrackingRead {
        claude,
        codex,
        codex_features: features,
        claude_file: "settings.json".to_owned(),
        codex_file: "hooks.json".to_owned(),
    }
}

#[test]
fn a_default_config_lists_every_section_in_order() {
    let rows = rows(&Config::default(), None, &[], None, &Vec::new());
    let labels: Vec<&str> = rows
        .iter()
        .filter(|row| row.kind == RowKind::Label)
        .map(|row| row.left.as_str())
        .collect();
    assert_eq!(labels, ["General", "Agents", "Tracking"]);
    assert_eq!(rows.first().map(|row| row.left.as_str()), Some("General"));
    assert_eq!(
        rows.last().map(|row| (&row.kind, row.left.as_str())),
        Some((&RowKind::OpenConfig, "Open config.yaml"))
    );
    let settings: Vec<Setting> = rows
        .iter()
        .filter_map(|row| match row.kind {
            RowKind::Setting(setting) => Some(setting),
            _ => None,
        })
        .collect();
    let listed: Vec<Setting> = Setting::ALL
        .into_iter()
        .filter(|s| !matches!(s.kind(), SettingKind::Model | SettingKind::Effort))
        .collect();
    assert_eq!(
        settings, listed,
        "one row per setting, in order; a model and an effort are picked on their agent's row"
    );
    assert!(
        !rows.iter().any(|row| row.id.contains('/')),
        "an id is an element key"
    );
}

#[test]
fn values_read_with_their_units() {
    let rows = rows(&Config::default(), None, &[], None, &Vec::new());
    let value = |title: &str| {
        rows.iter()
            .find(|row| row.left == title)
            .map(|row| row.right.clone())
            .expect("a row")
    };
    assert_eq!(value("Summon hotkey"), "cmd+shift+space");
    assert_eq!(value("Notes folder"), "Not set");
    assert_eq!(value("Summary agent"), "Not set");
    assert_eq!(value("Summary refresh"), "10 min");
    assert_eq!(value("Summary timeout"), "60 s");
}

#[test]
fn agents_get_a_row_each_before_their_add_row() {
    let config = config(
        "agents:\n  - id: codex\n    command: /usr/bin/codex-acp\n    policy: notes_only\n  - id: other\n    command: other-acp\n",
    );
    let rows = rows(&config, None, &[], None, &Vec::new());
    let find = |id: &str| rows.iter().find(|row| row.id == id).expect(id);
    assert_eq!(find("agent-codex").left, "codex");
    assert_eq!(
        find("agent-codex").right,
        "/usr/bin/codex-acp · notes only · checking…"
    );
    assert_eq!(
        find("agent-other").right,
        "other-acp · notes and cwd · checking…"
    );
    let at = |id: &str| rows.iter().position(|row| row.id == id).expect(id);
    assert!(at("agent-other") < at("add-agent") && at("add-agent") < at("label-tracking"));
    assert!(at("track-codex") < at("open-context") && at("open-context") < at("open-config"));
    assert_eq!(find("agent-claude").left, "Claude Code");
    assert!(
        at("agent-claude") < at("agent-codex"),
        "the built-in comes first"
    );
}

#[test]
fn the_built_in_agent_is_a_row_even_with_no_config() {
    let rows = rows(&Config::default(), None, &[], None, &Vec::new());
    let claude = rows
        .iter()
        .find(|row| row.id == "agent-claude")
        .expect("a built-in row");
    assert_eq!(claude.right, "uses your Claude Code login · checking…");
}

#[test]
fn agent_rows_say_what_the_last_run_said_and_a_failure_is_orange() {
    let claude: AgentId = "claude".parse().unwrap();
    let at = sigil_agents::Timestamp::UNIX_EPOCH;
    let row = |status: AgentStatus| {
        rows(
            &Config::default(),
            None,
            &[],
            None,
            &vec![(claude.clone(), status)],
        )
        .into_iter()
        .find(|row| row.id == "agent-claude")
        .expect("a row")
    };
    assert_eq!(
        row(AgentStatus::Worked { at }).right,
        "uses your Claude Code login · ready"
    );
    assert_eq!(
        row(AgentStatus::Untried).right,
        "uses your Claude Code login · found · not tried yet"
    );
    let missing = row(AgentStatus::NotFound("npx is not on PATH".into()));
    assert_eq!(missing.right, "uses your Claude Code login · not installed");
    assert_eq!(missing.right_tone, Tone::Plain);
    let failed = row(AgentStatus::Failed {
        at,
        reason: "not signed in".into(),
    });
    assert_eq!(failed.right, "uses your Claude Code login · not signed in");
    assert_eq!(failed.right_tone, Tone::Warn);
    assert_eq!(failed.tone, Tone::Plain, "only the reason is orange");
}

/// Two custom agents, one of them missing, with Claude and Gemini not installed.
fn some_missing() -> (Config, AgentStatuses) {
    let config = config(
        "agents:\n  - id: gone\n    command: /nowhere/gone\n  - id: here\n    command: /bin/echo\n",
    );
    let at = sigil_agents::Timestamp::UNIX_EPOCH;
    let missing = || AgentStatus::NotFound("not on PATH".into());
    let statuses = [
        ("claude", missing()),
        ("opencode", AgentStatus::Worked { at }),
        ("gemini", missing()),
        ("gone", missing()),
        (
            "here",
            AgentStatus::Failed {
                at,
                reason: "boom".into(),
            },
        ),
    ];
    let statuses = statuses
        .into_iter()
        .map(|(id, status)| (id.parse().unwrap(), status))
        .collect();
    (config, statuses)
}

#[test]
fn installed_agents_come_first_in_both_lists_in_their_own_order() {
    let (config, statuses) = some_missing();
    let sorted: Vec<String> = installed_first(&config, &statuses)
        .iter()
        .map(|agent| agent.id().to_string())
        .collect();
    // `pi` has no status yet, so it is still being checked.
    assert_eq!(
        sorted,
        ["opencode", "pi", "here", "claude", "gemini", "gone"]
    );
    let rows = rows(&config, None, &[], None, &statuses);
    let listed: Vec<&str> = ids(&rows)
        .into_iter()
        .filter_map(|id| id.strip_prefix("agent-"))
        .collect();
    assert_eq!(listed, sorted);
}

#[test]
fn a_missing_built_in_is_dim_and_a_missing_custom_agent_is_orange() {
    let (config, statuses) = some_missing();
    let rows = rows(&config, None, &[], None, &statuses);
    let find = |id: &str| rows.iter().find(|row| row.id == id).expect(id);
    let gemini = find("agent-gemini");
    assert_eq!(gemini.right, "uses your Google login · not installed");
    assert_eq!(gemini.right_tone, Tone::Plain);
    let gone = find("agent-gone");
    assert_eq!(gone.right, "/nowhere/gone · notes and cwd · not found");
    assert_eq!(gone.right_tone, Tone::Warn);
    assert_eq!(find("agent-here").right_tone, Tone::Warn);
}

#[test]
fn a_config_error_and_a_pending_restart_come_first_in_orange() {
    let rows = rows(
        &Config::default(),
        Some("line 3: bad indent\nmore"),
        &["notes_dir"],
        None,
        &Vec::new(),
    );
    assert_eq!(rows[0].left, "config.yaml has an error: line 3: bad indent");
    assert_eq!(
        (rows[0].kind.clone(), rows[0].tone),
        (RowKind::ConfigError, Tone::Warn)
    );
    assert_eq!(rows[1].left, "Restart Sigil to apply: notes_dir");
    assert_eq!(
        (rows[1].kind.clone(), rows[1].tone),
        (RowKind::RestartNeeded, Tone::Warn)
    );
    assert!(
        !rows[1].kind.pickable(),
        "a restart notice has nothing to do"
    );
    assert!(rows[0].kind.pickable(), "Enter opens the broken file");
    assert_eq!(rows[2].left, "General");
}

#[test]
fn no_notice_rows_without_a_notice() {
    let rows = rows(&Config::default(), None, &[], None, &Vec::new());
    assert!(!ids(&rows).iter().any(|id| id.starts_with("notice")));
}

#[test]
fn tracking_rows_say_the_status_in_words() {
    let claude = |status| {
        rows(
            &Config::default(),
            None,
            &[],
            Some(&read(status, Status::NotInstalled, true)),
            &Vec::new(),
        )
        .into_iter()
        .find(|row| row.id == "track-claude-code")
        .map(|row| row.right)
        .expect("a row")
    };
    assert_eq!(claude(Status::Installed), "Installed");
    assert_eq!(claude(Status::NotInstalled), "Not installed");
    assert_eq!(
        claude(Status::Partial {
            missing: vec!["Stop"]
        }),
        "Partly installed"
    );
    assert_eq!(
        claude(Status::OtherBinary {
            command: "/old/sigil".into()
        }),
        "Points at an old Sigil"
    );
    assert_eq!(
        claude(Status::Unreadable("bad json".into())),
        "Can't read settings.json"
    );
    let waiting = rows(&Config::default(), None, &[], None, &Vec::new());
    let row = waiting.iter().find(|row| row.id == "track-codex").unwrap();
    assert_eq!(row.right, "Checking…", "nothing is read on the UI thread");
}

#[test]
fn codex_says_when_its_hooks_are_off() {
    let off = read(Status::Installed, Status::Installed, false);
    let rows = rows(&Config::default(), None, &[], Some(&off), &Vec::new());
    let right = |id: &str| rows.iter().find(|row| row.id == id).unwrap().right.clone();
    assert_eq!(
        right("track-codex"),
        "Installed · enable hooks in config.toml"
    );
    assert_eq!(right("track-claude-code"), "Installed");
}

#[test]
fn up_and_down_skip_the_labels_and_wrap() {
    let rows = rows(&Config::default(), None, &[], None, &Vec::new());
    let mut tab = SettingsTab::default();
    assert_eq!(tab.pick(&rows, false).as_deref(), Some("setting-hotkey"));
    for _ in 1..5 {
        tab.pick(&rows, false);
    }
    assert_eq!(
        tab.picked.as_deref(),
        Some("setting-summary.timeout_seconds")
    );
    assert_eq!(tab.pick(&rows, false).as_deref(), Some("agent-claude"));
    for id in ["agent-opencode", "agent-gemini", "agent-pi", "add-agent"] {
        assert_eq!(tab.pick(&rows, false).as_deref(), Some(id));
    }
    for id in ["agent-pi", "agent-gemini", "agent-opencode", "agent-claude"] {
        assert_eq!(tab.pick(&rows, true).as_deref(), Some(id));
    }
    assert_eq!(
        tab.pick(&rows, true).as_deref(),
        Some("setting-summary.timeout_seconds")
    );
    tab.picked = Some("setting-hotkey".into());
    assert_eq!(
        tab.pick(&rows, true).as_deref(),
        Some("open-config"),
        "Up wraps to the end"
    );
    assert_eq!(
        tab.pick(&rows, false).as_deref(),
        Some("setting-hotkey"),
        "Down wraps to the start"
    );
}

#[test]
fn up_from_nothing_picks_the_last_row() {
    let rows = rows(&Config::default(), None, &[], None, &Vec::new());
    let mut tab = SettingsTab::default();
    assert_eq!(tab.pick(&rows, true).as_deref(), Some("open-config"));
}

#[test]
fn the_pick_follows_its_row_when_the_rows_change() {
    let before = rows(&Config::default(), None, &[], None, &Vec::new());
    let tab = tab_picking("setting-summary.timeout_seconds");
    let with_notice = rows(&Config::default(), Some("oops"), &[], None, &Vec::new());
    assert!(with_notice.len() > before.len());
    assert_eq!(
        tab.picked_index(&with_notice),
        Some(
            with_notice
                .iter()
                .position(|r| r.id == "setting-summary.timeout_seconds")
                .unwrap()
        ),
        "a row keeps its pick by id when another row appears above it"
    );
}

#[test]
fn a_pick_whose_row_is_gone_settles_on_the_row_that_took_its_place() {
    let two = config("agents:\n  - id: one\n    command: a\n  - id: two\n    command: b\n");
    let one = config("agents:\n  - id: two\n    command: b\n");
    let before = rows(&two, None, &[], None, &Vec::new());
    let after = rows(&one, None, &[], None, &Vec::new());
    let mut tab = tab_picking("agent-one");
    tab.settle(&before, &after);
    assert_eq!(tab.picked.as_deref(), Some("agent-two"));
    let mut kept = tab_picking("agent-two");
    kept.settle(&before, &after);
    assert_eq!(kept.picked.as_deref(), Some("agent-two"));
}

#[test]
fn words_split_on_whitespace_and_quotes_keep_spaces() {
    assert_eq!(
        split_words("  codex   /bin/codex-acp  --fast ").unwrap(),
        ["codex", "/bin/codex-acp", "--fast"]
    );
    assert_eq!(
        split_words(r#"a "b c" d"e f"g"#).unwrap(),
        ["a", "b c", "de fg"]
    );
    assert_eq!(split_words(r#"x """#).unwrap(), ["x", ""]);
    assert!(split_words("").unwrap().is_empty());
    assert!(split_words(r#"a "b c"#).is_err());
}

#[test]
fn a_custom_agent_is_a_command_and_its_args_and_the_id_is_the_commands_name() {
    let free = |_: &str| false;
    let agent = parse_custom_agent(r#"/usr/bin/codex-acp --profile "my profile""#, free).unwrap();
    assert_eq!(agent.id.to_string(), "codex-acp");
    assert_eq!(agent.command, PathBuf::from("/usr/bin/codex-acp"));
    assert_eq!(agent.args, ["--profile", "my profile"]);
    assert_eq!(agent.policy, PermissionPolicy::default());
    assert_eq!(
        parse_custom_agent("/opt/My Tool_v2.sh", free)
            .unwrap()
            .command,
        PathBuf::from("/opt/My"),
        "a space splits the words"
    );
    assert_eq!(
        parse_custom_agent(r#""/opt/My Tool_v2.sh""#, free)
            .unwrap()
            .id
            .to_string(),
        "my-tool-v2-sh"
    );
    assert!(parse_custom_agent("", free).is_err());
}

#[test]
fn a_taken_id_gets_a_number() {
    let taken = |id: &str| ["claude", "claude-2"].contains(&id);
    let agent = parse_custom_agent("claude --flag", taken).unwrap();
    assert_eq!(agent.id.to_string(), "claude-3");
}

#[test]
fn a_long_reason_is_cut_to_one_line() {
    assert_eq!(short_reason("short\nsecond line"), "short");
    let long = "x".repeat(200);
    let cut = short_reason(&long);
    assert_eq!(cut.chars().count(), 56);
    assert!(cut.ends_with('…'));
}

#[test]
fn a_chord_needs_cmd_ctrl_or_alt() {
    let shift = Mods {
        shift: true,
        ..cmd()
    };
    assert_eq!(
        chord_from_key(&press(Key::Command('k'), shift)).as_deref(),
        Some("cmd+shift+k")
    );
    assert_eq!(
        chord_from_key(&press(Key::Command(' '), cmd())).as_deref(),
        Some("cmd+space")
    );
    assert_eq!(
        chord_from_key(&press(Key::Text("k".into()), Mods::default())),
        None
    );
    assert_eq!(
        chord_from_key(&press(
            Key::Text("k".into()),
            Mods {
                shift: true,
                ..Mods::default()
            }
        )),
        None
    );
    assert_eq!(
        chord_from_key(&press(Key::Function(5), Mods::default())).as_deref(),
        Some("f5"),
        "a function key needs no modifier"
    );
    assert_eq!(
        chord_from_key(&press(
            Key::Text("k".into()),
            Mods {
                alt: true,
                ..Mods::default()
            }
        ))
        .as_deref(),
        Some("alt+k")
    );
    assert_eq!(
        chord_from_key(&press(
            Key::Text("å".into()),
            Mods {
                alt: true,
                ..Mods::default()
            }
        )),
        None
    );
    assert_eq!(chord_from_key(&press(Key::Escape, cmd())), None);
}

#[test]
fn a_recorded_chord_parses_as_a_shortcut() {
    for chord in ["cmd+shift+k", "cmd+space", "alt+k", "f5", "cmd+shift+enter"] {
        assert_eq!(validate_chord(chord), Ok(()), "{chord}");
    }
    assert!(validate_chord("k").is_err(), "a plain key takes typing");
    assert!(
        validate_chord("shift+k").is_err(),
        "shift alone is not enough"
    );
    assert!(validate_chord("cmd+").is_err());
}
