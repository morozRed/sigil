use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;

use sigil_core::config::{AgentProfile, EnvValue, PermissionPolicy};
use sigil_core::{Config, Paths};

use super::{AgentStatus, record, status, status_of};
use crate::profile::{Launch, launch};

struct Home {
    dir: tempfile::TempDir,
    paths: Paths,
}

fn home() -> Home {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().join("home"), &Config::default());
    Home { dir, paths }
}

/// A profile whose command exists on its own PATH, so no login shell is involved.
fn found(home: &Home, args: &[&str]) -> AgentProfile {
    let bin = home.dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let command = bin.join("my-agent");
    std::fs::write(&command, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&command, std::fs::Permissions::from_mode(0o755)).unwrap();
    AgentProfile {
        id: "mine".parse().unwrap(),
        command: "my-agent".into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        env: BTreeMap::from([("PATH".into(), EnvValue::Plain(bin.display().to_string()))]),
        policy: PermissionPolicy::NotesOnly,
    }
}

fn config(profile: &AgentProfile) -> Config {
    Config {
        agents: vec![profile.clone()],
        ..Config::default()
    }
}

fn outcome(home: &Home, profile: &AgentProfile, result: Result<(), &str>) {
    let ready: Launch = launch(profile).unwrap();
    record(&home.paths, &ready, result);
}

#[test]
fn an_unknown_agent_and_a_missing_command_are_not_found() {
    let home = home();
    let nobody = "nobody".parse().unwrap();
    assert!(matches!(
        status(&home.paths, &Config::default(), &nobody),
        AgentStatus::NotFound(reason) if reason.contains("no agent nobody")
    ));

    let mut profile = found(&home, &[]);
    profile
        .env
        .insert("PATH".into(), EnvValue::Plain("/nowhere".into()));
    let id = profile.id.clone();
    let said = status(&home.paths, &config(&profile), &id);
    assert!(
        matches!(&said, AgentStatus::NotFound(reason) if reason.contains("my-agent")),
        "{said:?}"
    );
}

#[test]
fn a_found_agent_is_untried_until_a_run_is_recorded() {
    let home = home();
    let profile = found(&home, &["--flag"]);
    let config = config(&profile);
    let id = profile.id.clone();
    assert_eq!(status(&home.paths, &config, &id), AgentStatus::Untried);

    outcome(&home, &profile, Ok(()));
    assert!(matches!(
        status(&home.paths, &config, &id),
        AgentStatus::Worked { .. }
    ));
    assert!(home.paths.state.join("acp/mine.json").is_file());
}

#[test]
fn a_failure_keeps_one_line_until_the_profile_is_edited() {
    let home = home();
    let profile = found(&home, &["--flag"]);
    let id = profile.id.clone();
    outcome(&home, &profile, Err("not logged in\nstack trace follows"));
    match status(&home.paths, &config(&profile), &id) {
        AgentStatus::Failed { reason, .. } => assert_eq!(reason, "not logged in"),
        other => panic!("{other:?}"),
    }

    let edited = found(&home, &["--other"]);
    assert_eq!(
        status(&home.paths, &config(&edited), &id),
        AgentStatus::Untried,
        "an old failure does not outlive an edit to the profile"
    );
}

#[test]
fn a_later_success_replaces_a_failure() {
    let home = home();
    let profile = found(&home, &[]);
    let id = profile.id.clone();
    outcome(&home, &profile, Err("boom"));
    outcome(&home, &profile, Ok(()));
    assert!(matches!(
        status(&home.paths, &config(&profile), &id),
        AgentStatus::Worked { .. }
    ));
}

#[test]
fn an_unreadable_record_reads_as_untried() {
    let home = home();
    let profile = found(&home, &[]);
    let dir = home.paths.state.join("acp");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("mine.json"), "{ not json").unwrap();
    assert_eq!(
        status(&home.paths, &config(&profile), &profile.id),
        AgentStatus::Untried
    );
}

#[test]
fn changing_command_directory_with_same_name_clears_old_failure() {
    let home = home();
    let first = found(&home, &[]);
    let id = first.id.clone();
    outcome(&home, &first, Err("broken build"));
    assert!(matches!(
        status(&home.paths, &config(&first), &id),
        AgentStatus::Failed { .. }
    ));

    let other_bin = home.dir.path().join("other-bin");
    std::fs::create_dir_all(&other_bin).unwrap();
    let command = other_bin.join("my-agent");
    std::fs::write(&command, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&command, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut moved = first;
    moved.command = command;
    assert_eq!(
        status(&home.paths, &config(&moved), &id),
        AgentStatus::Untried
    );
}

#[test]
fn a_missing_required_binary_is_not_found_even_when_the_command_exists() {
    let home = home();
    let profile = found(&home, &[]);
    assert_eq!(status_of(&home.paths, &profile, None), AgentStatus::Untried);
    let said = status_of(&home.paths, &profile, Some("nonexistent-pi-bin"));
    assert!(
        matches!(&said, AgentStatus::NotFound(reason) if reason.contains("nonexistent-pi-bin")),
        "{said:?}"
    );
    assert_eq!(
        status_of(&home.paths, &profile, Some("my-agent")),
        AgentStatus::Untried,
        "a required binary that exists changes nothing"
    );
}
