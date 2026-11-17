use std::path::PathBuf;

use crate::Config;
use crate::config::{AgentProfile, PermissionPolicy};

fn profile(id: &str, command: &str) -> AgentProfile {
    AgentProfile {
        id: id.parse().unwrap(),
        command: PathBuf::from(command),
        args: Vec::new(),
        env: Default::default(),
        policy: PermissionPolicy::NotesOnly,
    }
}

fn ids(config: &Config) -> Vec<String> {
    config
        .known_agents()
        .iter()
        .map(|a| a.id().to_string())
        .collect()
}

#[test]
fn claude_is_built_in_and_runs_the_pinned_adapter() {
    let config = Config::default();
    let claude = config.agent(&"claude".parse().unwrap()).unwrap();
    assert!(claude.is_built_in());
    assert_eq!(claude.label(), "Claude Code");
    assert_eq!(claude.about(), Some("uses your Claude Code login"));
    assert_eq!(claude.provider(), Some("Anthropic"));
    assert_eq!(claude.profile().command, PathBuf::from("npx"));
    assert_eq!(
        claude.profile().args,
        ["--yes", "@agentclientprotocol/claude-agent-acp@0.106.0"]
    );
    assert_eq!(ids(&config), ["claude"]);
    assert!(config.agent(&"codex".parse().unwrap()).is_none());
}

#[test]
fn a_configured_entry_shadows_the_built_in_and_the_rest_follow_in_file_order() {
    let config = Config {
        agents: vec![
            profile("zed", "/bin/z"),
            profile("claude", "/opt/claude-acp"),
        ],
        ..Config::default()
    };
    let claude = config.agent(&"claude".parse().unwrap()).unwrap();
    assert!(!claude.is_built_in());
    assert_eq!(claude.label(), "claude");
    assert_eq!(claude.provider(), None);
    assert_eq!(claude.profile().command, PathBuf::from("/opt/claude-acp"));
    assert_eq!(ids(&config), ["zed", "claude"]);

    let config = Config {
        agents: vec![profile("zed", "/bin/z")],
        ..Config::default()
    };
    assert_eq!(ids(&config), ["claude", "zed"]);
}
