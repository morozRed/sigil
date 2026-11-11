//! `config.yaml`, with every section later PRs read. They read it and never add fields.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::note::{AgentId, Tag};

/// What `Paths::ensure` writes when `config.yaml` is missing. It parses to `Config::default()`.
pub const DEFAULT_FILE: &str = r#"# Sigil settings. Sigil writes this file once and never overwrites it.
# Delete a section to get its defaults back.

# The chord that summons the panel.
hotkey: cmd+shift+space

# Keep notes in another folder, such as one Finder and Spotlight can see.
# state/ always stays next to this file.
# notes_dir: ~/Documents/Sigil

# Agents Sigil talks to over ACP. Keep keys in the Keychain, never in this file.
agents: []
# agents:
#   - id: claude
#     command: /opt/homebrew/bin/claude-code-acp
#     args: []
#     env:
#       PATH: /opt/homebrew/bin:/usr/bin:/bin
#       ANTHROPIC_API_KEY: { keychain: { service: sigil-notes, account: anthropic } }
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

# The Today summary sends today's notes to this agent's provider, so it stays off until named.
summary:
  agent: null
  refresh_minutes: 10
  timeout_seconds: 60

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
    /// Moves only the notes. Relative paths and `~/` resolve against the Sigil home and `HOME`.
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
    /// Absolute, because launchd starts hooks with a bare `PATH`.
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

/// A Keychain generic password, read at spawn time and never written to disk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretRef {
    pub service: String,
    pub account: String,
}

/// Which reads an agent may ask Sigil for. Edits and commands are always refused in v1.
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

/// Substring match on the lowercased line. The first matching rule wins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagRule {
    pub any_of: Vec<String>,
    pub tag: Tag,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BriefConfig {
    /// The profile `sigil hooks enable brief` uses when it gets no `--agent`.
    pub agent: Option<AgentId>,
    pub open_on_summon: bool,
}

impl Default for BriefConfig {
    fn default() -> BriefConfig {
        BriefConfig {
            agent: None,
            open_on_summon: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SummaryConfig {
    /// Today's agent summary is off while this is unset.
    pub agent: Option<AgentId>,
    pub refresh_minutes: u32,
    pub timeout_seconds: u32,
}

impl Default for SummaryConfig {
    fn default() -> SummaryConfig {
        SummaryConfig {
            agent: None,
            refresh_minutes: 10,
            timeout_seconds: 60,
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
