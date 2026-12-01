use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use sigil_core::Config;
use sigil_core::config::{AgentProfile, EnvValue, PermissionPolicy};

use super::{find, launch, launch_with};
use crate::Error;

fn profile(id: &str, command: impl Into<PathBuf>) -> AgentProfile {
    AgentProfile {
        id: id.parse().unwrap(),
        command: command.into(),
        args: vec!["--flag".into()],
        env: BTreeMap::new(),
        policy: PermissionPolicy::NotesAndCwd,
    }
}

fn executable(dir: &std::path::Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn a_missing_command_names_the_command_and_the_agent() {
    let error = launch(&profile("claude", "/nowhere/claude-agent-acp")).unwrap_err();
    assert!(matches!(&error, Error::Command { agent, .. } if agent.as_str() == "claude"));
    let said = error.to_string();
    assert!(
        said.contains("claude") && said.contains("/nowhere/claude-agent-acp"),
        "{said}"
    );
}

#[test]
fn a_bare_command_is_found_on_the_profile_path() {
    let dir = tempfile::tempdir().unwrap();
    let found = executable(dir.path(), "my-agent");
    let mut agent = profile("mine", "my-agent");
    agent.env.insert(
        "PATH".into(),
        EnvValue::Plain(dir.path().display().to_string()),
    );
    let ready = launch(&agent).unwrap();
    assert_eq!(ready.command, found);
    assert_eq!(ready.args, ["--flag"]);
    assert_eq!(ready.env["PATH"], dir.path().display().to_string());

    agent
        .env
        .insert("PATH".into(), EnvValue::Plain("/nowhere".into()));
    assert!(matches!(launch(&agent), Err(Error::Command { .. })));
}

#[test]
fn a_file_that_is_not_executable_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("agent.txt");
    std::fs::write(&plain, "not a program").unwrap();
    assert!(matches!(
        launch(&profile("plain", plain)),
        Err(Error::Command { .. })
    ));
}

#[test]
fn find_picks_the_named_or_the_only_agent() {
    let dir = tempfile::tempdir().unwrap();
    let cmd = executable(dir.path(), "a");
    let mut config = Config {
        agents: vec![profile("one", &cmd)],
        ..Config::default()
    };
    assert_eq!(find(&config, None).unwrap().id().as_str(), "one");

    config.agents.push(profile("two", &cmd));
    assert!(matches!(
        find(&config, None),
        Err(Error::NoAgentChosen { .. })
    ));
    let two = "two".parse().unwrap();
    assert_eq!(find(&config, Some(&two)).unwrap().id().as_str(), "two");
    let three = "three".parse().unwrap();
    let error = find(&config, Some(&three)).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("claude, opencode, gemini, pi, one, two"),
        "{error}"
    );
}

#[test]
fn claude_runs_the_pinned_adapter_unless_config_names_its_own() {
    let claude = "claude".parse().unwrap();
    let empty = Config::default();
    let builtin = find(&empty, Some(&claude)).unwrap();
    assert!(builtin.is_built_in());
    let builtin = builtin.profile();
    assert_eq!(builtin.command, PathBuf::from("npx"));
    assert_eq!(
        builtin.args,
        ["--yes", "@agentclientprotocol/claude-agent-acp@0.106.0"]
    );
    assert_eq!(builtin.policy, PermissionPolicy::NotesAndCwd);

    let config = Config {
        agents: vec![profile("claude", "/opt/claude-acp")],
        ..Config::default()
    };
    let configured = find(&config, Some(&claude)).unwrap().profile();
    assert_eq!(configured.command, PathBuf::from("/opt/claude-acp"));
    assert!(matches!(
        find(&empty, None),
        Err(Error::NoAgentChosen { .. })
    ));
}

#[test]
fn an_unknown_agent_is_named_plainly() {
    let error = find(&Config::default(), Some(&"nope".parse().unwrap())).unwrap_err();
    let said = error.to_string();
    assert!(said.starts_with("no agent nope;"), "{said}");
    assert!(said.contains("known agents: claude"), "{said}");
}

#[test]
fn a_command_missing_from_path_is_found_on_the_login_path_and_launched_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let found = executable(dir.path(), "shim-agent");
    let login = dir.path().as_os_str().to_owned();
    let agent = profile("mine", "shim-agent");

    let ready = launch_with(&agent, || Some(login.clone())).unwrap();
    assert_eq!(ready.command, found);
    assert_eq!(ready.env["PATH"], dir.path().display().to_string());

    let error = launch_with(&agent, || Some("/nowhere".into())).unwrap_err();
    assert!(error.to_string().contains("login shell"), "{error}");
    assert!(matches!(
        launch_with(&agent, || None),
        Err(Error::Command { .. })
    ));
}

#[test]
fn the_login_shell_is_asked_only_on_a_miss_for_a_bare_command() {
    let dir = tempfile::tempdir().unwrap();
    let found = executable(dir.path(), "here");
    let asked = std::cell::Cell::new(0);
    let ask = || {
        asked.set(asked.get() + 1);
        None
    };

    let mut pinned = profile("pinned", "here");
    pinned.env.insert(
        "PATH".into(),
        EnvValue::Plain(dir.path().display().to_string()),
    );
    assert!(launch_with(&pinned, ask).is_ok());
    // A path, or a PATH the profile pins, is the user's word: no login shell.
    assert!(launch_with(&profile("abs", "/nowhere/agent"), ask).is_err());
    let mut nowhere = profile("nowhere", "here");
    nowhere
        .env
        .insert("PATH".into(), EnvValue::Plain("/nowhere".into()));
    assert!(launch_with(&nowhere, ask).is_err());
    assert_eq!(asked.get(), 0);

    let absolute = profile("abs", found.to_str().unwrap());
    assert_eq!(launch_with(&absolute, ask).unwrap().command, found);
    assert_eq!(asked.get(), 0);
    assert!(launch_with(&profile("bare", "surely-not-installed-anywhere"), ask).is_err());
    assert_eq!(asked.get(), 1);
}
