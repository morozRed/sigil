use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::note::AgentId;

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

# The summary sends your notes to this agent's provider, so it stays off until named.
# model and effort are values the agent lists (`sigil agents models <agent>`), such as sonnet
# and high for Claude. Unset, the agent picks.
summary:
  agent: null
  refresh_minutes: 10
  timeout_seconds: 60
  model: null
  effort: null
"#;

/// Sections of settings Sigil no longer has. A config.yaml that still holds one loads, and the
/// section is ignored. `brief` is the removed morning brief, `updates` was reserved for
/// unimplemented auto-updates, and `hint` held the removed keyword tag rules.
pub(crate) const RETIRED: &[&str] = &["brief", "updates", "hint"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub hotkey: String,
    pub notes_dir: Option<PathBuf>,
    pub agents: Vec<AgentProfile>,
    pub summary: SummaryConfig,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            hotkey: "cmd+shift+space".into(),
            notes_dir: None,
            agents: Vec::new(),
            summary: SummaryConfig::default(),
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
        let mut value: serde_yaml_ng::Value =
            serde_yaml_ng::from_str(text).map_err(|e| e.to_string())?;
        let retired = value.as_mapping_mut().is_some_and(|map| {
            let before = map.len();
            map.retain(|key, _| !key.as_str().is_some_and(|key| RETIRED.contains(&key)));
            map.len() < before
        });
        if retired {
            return serde_yaml_ng::from_value(value).map_err(|e| e.to_string());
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

/// The model and effort a feature asks its agent for, as the values the agent's own session
/// options list (`sigil_acp::options`). Unset, the agent picks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tuning {
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl SummaryConfig {
    pub fn tuning(&self) -> Tuning {
        Tuning {
            model: self.model.clone(),
            effort: self.effort.clone(),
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
    pub effort: Option<String>,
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

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
