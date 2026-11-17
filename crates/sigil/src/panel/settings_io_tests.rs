use std::fs;

use sigil_agents::tracking::Status;

use super::*;

const FILE: &str = "# my notes\nhotkey: cmd+shift+space # summon\nbrief:\n  agent: null\n  open_on_summon: true # keep\n";

fn home() -> tempfile::TempDir {
    tempfile::tempdir().expect("a folder")
}

#[test]
fn an_edit_changes_one_value_and_keeps_the_comments() {
    let dir = home();
    let file = dir.path().join("config.yaml");
    fs::write(&file, FILE).unwrap();
    let edit = ConfigEdit::Set {
        setting: Setting::BriefOpenOnSummon,
        value: Some("false".into()),
    };
    let (config, stamp) = edit.run(&file).expect("written");
    assert!(!config.brief.open_on_summon);
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(
        text,
        FILE.replace("open_on_summon: true", "open_on_summon: false")
    );
    assert_eq!(
        stamp,
        reload::stamp(&file),
        "the stamp is of the file written"
    );
    assert!(stamp.is_some());
}

#[test]
fn a_refused_edit_gives_the_reason_alone_and_writes_nothing() {
    let dir = home();
    let file = dir.path().join("config.yaml");
    fs::write(&file, FILE).unwrap();
    let edit = ConfigEdit::Set {
        setting: Setting::BriefAgent,
        value: Some("nobody".into()),
    };
    let reason = edit.run(&file).unwrap_err();
    assert!(
        !reason.starts_with("config /"),
        "no file path prefix: {reason}"
    );
    assert!(reason.contains("nobody"), "{reason}");
    assert_eq!(fs::read_to_string(&file).unwrap(), FILE);
}

#[test]
fn a_file_that_does_not_parse_is_never_overwritten() {
    let dir = home();
    let file = dir.path().join("config.yaml");
    fs::write(&file, "hotkey: [oops\n").unwrap();
    let edit = ConfigEdit::Set {
        setting: Setting::BriefOpenOnSummon,
        value: Some("false".into()),
    };
    let reason = edit.run(&file).unwrap_err();
    assert!(reason.starts_with("config.yaml has an error:"), "{reason}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "hotkey: [oops\n");
}

#[test]
fn tag_rules_and_agents_go_through_the_same_layer() {
    let dir = home();
    let file = dir.path().join("config.yaml");
    fs::write(&file, FILE).unwrap();
    let rule = crate::panel::tabs::settings::parse_tag_rule("rune rune ui").unwrap();
    let before = Config::parse(FILE).unwrap().hint.tags.len();
    let (config, _) = ConfigEdit::AddTag(rule).run(&file).unwrap();
    assert_eq!(config.hint.tags.len(), before + 1);
    let tag = config.hint.tags.last().unwrap().tag.clone();
    let (config, _) = ConfigEdit::RemoveTag(tag).run(&file).unwrap();
    assert_eq!(config.hint.tags.len(), before);
    let agent = crate::panel::tabs::settings::parse_custom_agent("/bin/sh", |_| false).unwrap();
    let (config, _) = ConfigEdit::AddAgent(agent).run(&file).unwrap();
    assert_eq!(config.agents.len(), 1);
    assert_eq!(config.agents[0].id.to_string(), "sh");
}

#[test]
fn a_custom_agent_whose_command_is_not_found_is_refused_and_nothing_is_written() {
    let dir = home();
    let file = dir.path().join("config.yaml");
    fs::write(&file, FILE).unwrap();
    let agent = crate::panel::tabs::settings::parse_custom_agent("/nowhere/no-such-acp", |_| false)
        .unwrap();
    let reason = ConfigEdit::AddAgent(agent).run(&file).unwrap_err();
    assert!(reason.contains("/nowhere/no-such-acp"), "{reason}");
    assert_eq!(fs::read_to_string(&file).unwrap(), FILE);
}

fn tools(home: &Path) -> Tools {
    Tools {
        home: home.to_owned(),
        claude_dir: None,
        sigil: PathBuf::from("/Applications/Sigil.app/sigil"),
    }
}

#[test]
fn tracking_reads_both_tools_and_the_codex_feature_flag() {
    let dir = home();
    let tools = tools(dir.path());
    let read = read_with(&tools);
    assert_eq!(read.claude, Status::NotInstalled);
    assert_eq!(read.codex, Status::NotInstalled);
    assert!(!read.codex_features);
    assert_eq!(
        (read.claude_file.as_str(), read.codex_file.as_str()),
        ("settings.json", "hooks.json")
    );
    fs::create_dir_all(dir.path().join(".codex")).unwrap();
    fs::write(
        dir.path().join(".codex/config.toml"),
        "[features]\nhooks = true\n",
    )
    .unwrap();
    assert!(read_with(&tools).codex_features);
}

#[test]
fn tracking_reports_a_file_it_cannot_parse() {
    let dir = home();
    fs::create_dir_all(dir.path().join(".claude")).unwrap();
    fs::write(dir.path().join(".claude/settings.json"), "{ nope").unwrap();
    let read = read_with(&tools(dir.path()));
    assert!(matches!(read.claude, Status::Unreadable(_)));
}

#[test]
fn installed_hooks_read_back_as_installed_for_the_same_binary() {
    let dir = home();
    let tools = tools(dir.path());
    let path = tools.settings(AgentTool::ClaudeCode);
    let text = tracking::install(AgentTool::ClaudeCode, None, &tools.sigil).unwrap();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    assert_eq!(read_with(&tools).claude, Status::Installed);
}
