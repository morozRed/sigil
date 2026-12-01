//! The one list of agents Sigil knows: the built-ins that need no `agents:` entry, then the ones
//! `config.yaml` lists. [`Config::agent`] and [`Config::known_agents`] are the only way to ask
//! which agents exist or what an id runs, so `config_edit` validation, `sigil_acp::find`, the
//! panel and `sigil agents list` cannot disagree.
//!
//! Codex is not a built-in. How read-only a built-in's turn is depends on its adapter: see
//! `sigil_acp::read_only_meta` and the mode switch in `sigil_acp::options`.

use std::sync::LazyLock;

use crate::Config;
use crate::config::{AgentProfile, EnvValue, PermissionPolicy};
use crate::note::AgentId;

/// What a person reads when picking a built-in agent.
#[derive(Debug)]
pub struct BuiltIn {
    pub id: &'static str,
    /// `Claude Code`.
    pub label: &'static str,
    /// `uses your Claude Code login`.
    pub about: &'static str,
    /// Who receives your notes: `Anthropic`.
    pub provider: &'static str,
    /// A binary the adapter runs that must be installed too, beside its launch command.
    pub requires: Option<&'static str>,
    profile: fn() -> AgentProfile,
}

fn built_in(id: &str, command: &str, args: &[&str]) -> AgentProfile {
    AgentProfile {
        id: id.parse().expect("a built-in id is a valid agent id"),
        command: command.into(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        env: Default::default(),
        policy: PermissionPolicy::default(),
    }
}

/// The pin is the adapter version spike A3 checked.
fn claude() -> AgentProfile {
    let adapter = "@agentclientprotocol/claude-agent-acp@0.106.0";
    built_in("claude", "npx", &["--yes", adapter])
}

fn opencode() -> AgentProfile {
    let mut profile = built_in("opencode", "opencode", &["acp"]);
    profile.env.insert(
        "OPENCODE_PERMISSION".into(),
        EnvValue::Plain(
            r#"{"*":"deny","read":"allow","glob":"allow","grep":"allow","list":"allow"}"#.into(),
        ),
    );
    profile
}

/// The installed binary rather than `npx`, so a Mac without Gemini reads "not found" instead of
/// downloading it.
fn gemini() -> AgentProfile {
    built_in("gemini", "gemini", &["--acp", "--approval-mode", "plan"])
}

fn pi() -> AgentProfile {
    built_in("pi", "npx", &["--yes", "pi-acp@0.0.35"])
}

static BUILT_INS: [BuiltIn; 4] = [
    BuiltIn {
        id: "claude",
        label: "Claude Code",
        about: "uses your Claude Code login",
        provider: "Anthropic",
        requires: None,
        profile: claude,
    },
    BuiltIn {
        id: "opencode",
        label: "OpenCode",
        about: "uses your OpenCode setup",
        provider: "OpenCode",
        requires: None,
        profile: opencode,
    },
    BuiltIn {
        id: "gemini",
        label: "Gemini CLI",
        about: "uses your Google login",
        provider: "Google",
        requires: None,
        profile: gemini,
    },
    BuiltIn {
        id: "pi",
        label: "Pi",
        about: "uses your Pi coding agent",
        provider: "Pi",
        requires: Some("pi"),
        profile: pi,
    },
];

/// The built-in profiles, built once so a `KnownAgent` can borrow them.
static BUILT_IN_PROFILES: LazyLock<Vec<AgentProfile>> =
    LazyLock::new(|| BUILT_INS.iter().map(|b| (b.profile)()).collect());

/// An agent Sigil can run: a configured entry or a built-in.
#[derive(Clone, Copy, Debug)]
pub struct KnownAgent<'a> {
    profile: &'a AgentProfile,
    built_in: Option<&'static BuiltIn>,
}

impl<'a> KnownAgent<'a> {
    pub fn id(&self) -> &AgentId {
        &self.profile.id
    }

    /// `Claude Code` for a built-in, the id for a configured agent.
    pub fn label(&self) -> &str {
        self.built_in.map_or(self.profile.id.as_str(), |b| b.label)
    }

    /// `uses your Claude Code login` for a built-in, `None` for a configured agent.
    pub fn about(&self) -> Option<&'static str> {
        self.built_in.map(|b| b.about)
    }

    /// Who receives your notes (`Anthropic`), `None` for a configured agent.
    pub fn provider(&self) -> Option<&'static str> {
        self.built_in.map(|b| b.provider)
    }

    /// The other binary this agent needs installed, `pi` for the Pi adapter.
    pub fn requires(&self) -> Option<&'static str> {
        self.built_in.and_then(|b| b.requires)
    }

    pub fn profile(&self) -> &'a AgentProfile {
        self.profile
    }

    pub fn is_built_in(&self) -> bool {
        self.built_in.is_some()
    }
}

impl Config {
    /// The configured profile with this id, else the built-in one.
    pub fn agent(&self, id: &AgentId) -> Option<KnownAgent<'_>> {
        if let Some(profile) = self.agents.iter().find(|a| &a.id == id) {
            return Some(KnownAgent {
                profile,
                built_in: None,
            });
        }
        built_ins().find(|a| a.id() == id)
    }

    /// Built-ins first, minus any a configured entry shadows, then the configured ones in file
    /// order.
    pub fn known_agents(&self) -> Vec<KnownAgent<'_>> {
        let configured = |id: &AgentId| self.agents.iter().any(|a| &a.id == id);
        built_ins()
            .filter(|a| !configured(a.id()))
            .chain(self.agents.iter().map(|profile| KnownAgent {
                profile,
                built_in: None,
            }))
            .collect()
    }
}

fn built_ins<'a>() -> impl Iterator<Item = KnownAgent<'a>> {
    BUILT_INS
        .iter()
        .zip(BUILT_IN_PROFILES.iter())
        .map(|(built_in, profile)| KnownAgent {
            profile,
            built_in: Some(built_in),
        })
}

#[cfg(test)]
#[path = "known_agents_tests.rs"]
mod tests;
