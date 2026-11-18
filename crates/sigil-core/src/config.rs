use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::note::{AgentId, Tag};

pub const DEFAULT_FILE: &str = r#"# Sigil settings. When you change a setting in the panel or with `sigil config set`, Sigil
# edits that one value in place and keeps your comments.
# Delete a section to get its defaults back.

# The chord that summons the panel.
hotkey: cmd+shift+space

# Keep notes in another folder, such as one Finder and Spotlight can see.
# state/ always stays next to this file.
# notes_dir: ~/Documents/Sigil

# Agents Sigil talks to over ACP. `claude` is built in, runs the adapter below and uses your
# Claude Code login, so it needs no entry. An entry with the same id replaces the built-in.
# Keep keys in the Keychain, never in this file.
agents: []
# agents:
#   - id: claude
#     command: npx
#     args: [--yes, "@agentclientprotocol/claude-agent-acp@0.106.0"]
#     policy: notes_and_cwd   # or notes_only; edits and commands are always refused

# The save hint. The first rule with a word in the line tags the note.
hint:
  tags:
    - any_of: [router, auth]
      tag: router
    - any_of: [bench, virtual_rows, perf]
      tag: perf
    - any_of: [brief, hook]
      tag: hooks

# The morning brief stays off until `sigil hooks enable brief`, which uses this agent when
# given no --agent. The first summon after a new brief opens on the Brief tab.
brief:
  agent: null
  open_on_summon: true
  model: null
  effort: null

# The Today summary sends today's notes to this agent's provider, so it stays off until named.
# model and effort apply to Claude: a model such as haiku, sonnet or opus, and an effort of
# low, medium, high, xhigh or max. Unset, Claude Code picks.
summary:
  agent: null
  refresh_minutes: 10
  timeout_seconds: 60
  model: null
  effort: null

# With install on, an update installs once no hook or agent run is in progress.
updates:
  check: true
  interval_hours: 24
  install: true
"#;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub hotkey: String,
    pub notes_dir: Option<PathBuf>,
    pub agents: Vec<AgentProfile>,
    pub hint: HintConfig,
    pub brief: BriefConfig,
    pub summary: SummaryConfig,
    pub updates: UpdateConfig,
}

impl Default for Config {
    fn default() -> Config {
        let rule = |words: &[&str], tag: &str| TagRule {
            any_of: words.iter().map(|w| w.to_string()).collect(),
            tag: tag.parse().expect("a valid tag"),
        };
        Config {
            hotkey: "cmd+shift+space".into(),
            notes_dir: None,
            agents: Vec::new(),
            hint: HintConfig {
                tags: vec![
                    rule(&["router", "auth"], "router"),
                    rule(&["bench", "virtual_rows", "perf"], "perf"),
                    rule(&["brief", "hook"], "hooks"),
                ],
            },
            brief: BriefConfig::default(),
            summary: SummaryConfig::default(),
            updates: UpdateConfig::default(),
        }
    }
}

impl Config {
    /// A missing file reads as the defaults. A file that does not parse is an error, because
    /// silently ignoring a `notes_dir` would split notes across two folders.
    pub fn load(path: &Path) -> Result<Config> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Config::default()),
            Err(e) => return Err(Error::io(path)(e)),
        };
        Config::parse(&text).map_err(|reason| Error::Config {
            path: path.to_owned(),
            reason,
        })
    }

    pub fn parse(text: &str) -> Result<Config, String> {
        if text.trim().is_empty() {
            return Ok(Config::default());
        }
        serde_yaml_ng::from_str(text).map_err(|e| e.to_string())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentProfile {
    pub id: AgentId,
    pub command: PathBuf,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, EnvValue>,
    #[serde(default)]
    pub policy: PermissionPolicy,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EnvValue {
    Plain(String),
    Secret { keychain: SecretRef },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretRef {
    pub service: String,
    pub account: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionPolicy {
    #[default]
    NotesAndCwd,
    NotesOnly,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HintConfig {
    pub tags: Vec<TagRule>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagRule {
    pub any_of: Vec<String>,
    pub tag: Tag,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BriefConfig {
    pub agent: Option<AgentId>,
    pub open_on_summon: bool,
    pub model: Option<String>,
    pub effort: Option<Effort>,
}

impl Default for BriefConfig {
    fn default() -> BriefConfig {
        BriefConfig {
            agent: None,
            open_on_summon: true,
            model: None,
            effort: None,
        }
    }
}

/// How hard Claude thinks on a run, as Claude Code's `effort` option names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl Effort {
    pub const ALL: [Effort; 5] = [
        Effort::Low,
        Effort::Medium,
        Effort::High,
        Effort::Xhigh,
        Effort::Max,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
            Effort::Xhigh => "xhigh",
            Effort::Max => "max",
        }
    }
}

impl std::str::FromStr for Effort {
    type Err = String;

    fn from_str(s: &str) -> Result<Effort, String> {
        Effort::ALL
            .into_iter()
            .find(|effort| effort.as_str() == s)
            .ok_or_else(|| format!("effort is low, medium, high, xhigh or max, not {s:?}"))
    }
}

/// The model and effort a feature asks its agent for. Claude reads them; other agents ignore
/// them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tuning {
    pub model: Option<String>,
    pub effort: Option<Effort>,
}

impl BriefConfig {
    pub fn tuning(&self) -> Tuning {
        Tuning {
            model: self.model.clone(),
            effort: self.effort,
        }
    }
}

impl SummaryConfig {
    pub fn tuning(&self) -> Tuning {
        Tuning {
            model: self.model.clone(),
            effort: self.effort,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SummaryConfig {
    pub agent: Option<AgentId>,
    pub refresh_minutes: u32,
    pub timeout_seconds: u32,
    pub model: Option<String>,
    pub effort: Option<Effort>,
}

impl Default for SummaryConfig {
    fn default() -> SummaryConfig {
        SummaryConfig {
            agent: None,
            refresh_minutes: 10,
            timeout_seconds: 60,
            model: None,
            effort: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UpdateConfig {
    pub check: bool,
    pub interval_hours: u32,
    pub install: bool,
}

impl Default for UpdateConfig {
    fn default() -> UpdateConfig {
        UpdateConfig {
            check: true,
            interval_hours: 24,
            install: true,
        }
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
