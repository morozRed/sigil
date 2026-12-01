use std::path::PathBuf;

use crate::Config;
use crate::config::{AgentProfile, EnvValue, PermissionPolicy};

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
    assert_eq!(claude.requires(), None);
    assert_eq!(ids(&config), ["claude", "opencode", "gemini", "pi"]);
    assert!(config.agent(&"codex".parse().unwrap()).is_none());
}

#[test]
fn opencode_gemini_and_pi_are_built_in_and_only_pi_requires_another_binary() {
    let config = Config::default();
    let expected = [
        (
            "opencode",
            "OpenCode",
            "uses your OpenCode setup",
            "OpenCode",
            "opencode",
            vec!["acp"],
            None,
        ),
        (
            "gemini",
            "Gemini CLI",
            "uses your Google login",
            "Google",
            "gemini",
            vec!["--acp", "--approval-mode", "plan"],
            None,
        ),
        (
            "pi",
            "Pi",
            "uses your Pi coding agent",
            "Pi",
            "npx",
            vec!["--yes", "pi-acp@0.0.35"],
            Some("pi"),
        ),
    ];
    for (id, label, about, provider, command, args, requires) in expected {
        let agent = config.agent(&id.parse().unwrap()).unwrap();
        assert!(agent.is_built_in(), "{id}");
        assert_eq!(agent.label(), label);
        assert_eq!(agent.about(), Some(about));
        assert_eq!(agent.provider(), Some(provider));
        assert_eq!(agent.profile().command, PathBuf::from(command));
        assert_eq!(agent.profile().args, args);
        assert_eq!(agent.requires(), requires, "{id}");
    }
    let opencode = config.agent(&"opencode".parse().unwrap()).unwrap();
    assert_eq!(
        opencode.profile().env.get("OPENCODE_PERMISSION"),
        Some(&EnvValue::Plain(
            r#"{"*":"deny","read":"allow","glob":"allow","grep":"allow","list":"allow"}"#.into()
        ))
    );
}

#[test]
fn a_configured_pi_requires_nothing_beyond_its_command() {
    let config = Config {
        agents: vec![profile("pi", "/opt/pi-acp")],
        ..Config::default()
    };
    let pi = config.agent(&"pi".parse().unwrap()).unwrap();
    assert_eq!(pi.requires(), None);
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
    assert_eq!(ids(&config), ["opencode", "gemini", "pi", "zed", "claude"]);

    let config = Config {
        agents: vec![profile("zed", "/bin/z")],
        ..Config::default()
    };
    assert_eq!(ids(&config), ["claude", "opencode", "gemini", "pi", "zed"]);
}
