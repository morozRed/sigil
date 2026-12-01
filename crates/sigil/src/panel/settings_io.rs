//! What the Settings tab does to files, all of it for a background thread: the `config.yaml`
//! edits and the agent tools' hook files. The state only names an edit, so it stays pure.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sigil_agents::tracking::{self, Status};
use sigil_core::config::{AgentProfile, PermissionPolicy};
use sigil_core::config_edit::{self, Setting};
use sigil_core::{AgentId, AgentTool, Config, Error};

use super::reload::{self, Stamp};
use super::tabs::settings::{AgentStatuses, TrackingRead};

/// One change to `config.yaml`. Writes run one at a time, so two quick edits never read the
/// same old text.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfigEdit {
    /// `None` unsets an optional setting.
    Set {
        setting: Setting,
        value: Option<String>,
    },
    /// Several settings in one write, as the agent pick saves an agent with its model and
    /// effort. Each is checked as it applies, and nothing is written unless all apply.
    SetAll(Vec<(Setting, Option<String>)>),
    AddAgent(AgentProfile),
    RemoveAgent(AgentId),
    AgentPolicy {
        id: AgentId,
        policy: PermissionPolicy,
    },
}

static WRITING: Mutex<()> = Mutex::new(());

impl ConfigEdit {
    fn edit_text(&self, text: &str) -> Result<String, String> {
        match self {
            ConfigEdit::Set { setting, value } => {
                config_edit::set(text, *setting, value.as_deref())
            }
            ConfigEdit::SetAll(values) => {
                values.iter().try_fold(text.to_owned(), |text, (s, v)| {
                    config_edit::set(&text, *s, v.as_deref())
                })
            }
            ConfigEdit::AddAgent(agent) => config_edit::add_agent(text, agent),
            ConfigEdit::RemoveAgent(id) => config_edit::remove_agent(text, id),
            ConfigEdit::AgentPolicy { id, policy } => {
                config_edit::set_agent_policy(text, id, *policy)
            }
        }
    }

    /// Writes the edit atomically and returns the config it made, with the stamp of the file
    /// that holds it. The stamp is taken after the write, so the next summon sees a file that
    /// is already in force and does not read it again.
    pub fn run(&self, file: &Path) -> Result<(Config, Stamp), String> {
        // A custom agent is refused unless its command is found, so a typo never lands in the
        // file. Finding it may start the login shell, which is why this runs on the writer's
        // thread.
        if let ConfigEdit::AddAgent(agent) = self {
            sigil_acp::profile::command(agent).map_err(|error| command_reason(&error))?;
        }
        let _one_at_a_time = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let config = config_edit::apply(file, |text| self.edit_text(text)).map_err(reason)?;
        Ok((config, reload::stamp(file)))
    }
}

/// The words of a refusal without the file name `Error` prefixes, which the panel does not need.
fn reason(error: Error) -> String {
    match error {
        Error::ConfigEdit { reason, .. } => reason,
        Error::Config { reason, .. } => format!("config.yaml has an error: {reason}"),
        other => other.to_string(),
    }
}

/// Why a command was not found, in one line without the agent's id, which the user has not
/// seen yet.
fn command_reason(error: &sigil_acp::Error) -> String {
    match error {
        sigil_acp::Error::Command {
            command, reason, ..
        } => format!("{}: {reason}", command.display()),
        other => other.to_string(),
    }
}

/// Every known agent's status. Each may search the login shell's PATH, so this is for a worker.
pub fn read_agents(paths: &sigil_core::Paths, config: &Config) -> AgentStatuses {
    config
        .known_agents()
        .iter()
        .map(|agent| {
            let id = agent.id().clone();
            let status = sigil_acp::status(paths, config, &id);
            (id, status)
        })
        .collect()
}

/// Every known agent's cached model/effort options from disk, so Settings shows friendly model
/// names without starting a subprocess or opening the picker first.
pub fn read_cached_options(
    paths: &sigil_core::Paths,
    config: &Config,
) -> Vec<(String, sigil_acp::AgentOptions)> {
    config
        .known_agents()
        .iter()
        .filter_map(|agent| {
            let id = agent.id();
            sigil_acp::cached_options(paths, id).map(|options| (id.to_string(), options))
        })
        .collect()
}

/// Where the agent tools keep their hooks, and the binary the hooks run.
struct Tools {
    home: PathBuf,
    claude_dir: Option<PathBuf>,
    sigil: PathBuf,
}

impl Tools {
    fn from_env() -> Result<Tools, String> {
        let home = std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map(PathBuf::from)
            .ok_or("HOME is not set")?;
        let claude_dir = std::env::var_os("CLAUDE_CONFIG_DIR")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from);
        let exe = std::env::current_exe().map_err(|error| format!("this binary: {error}"))?;
        Ok(Tools {
            home,
            claude_dir,
            sigil: exe.canonicalize().unwrap_or(exe),
        })
    }

    fn settings(&self, tool: AgentTool) -> PathBuf {
        tracking::default_settings_path(tool, &self.home, self.claude_dir.as_deref())
    }
}

fn read_text(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(OsString::from)
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn status_of(tools: &Tools, tool: AgentTool) -> (Status, String) {
    let path = tools.settings(tool);
    let status = match read_text(&path) {
        Ok(text) => tracking::status(tool, text.as_deref(), &tools.sigil),
        Err(error) => Status::Unreadable(error),
    };
    (status, file_name(&path))
}

fn read_with(tools: &Tools) -> TrackingRead {
    let (claude, claude_file) = status_of(tools, AgentTool::ClaudeCode);
    let (codex, codex_file) = status_of(tools, AgentTool::Codex);
    let codex_config = read_text(&tracking::codex_config_path(&tools.home)).unwrap_or_default();
    TrackingRead {
        claude,
        codex,
        codex_features: tracking::codex_features_enabled(codex_config.as_deref()),
        claude_file,
        codex_file,
    }
}

/// Reads both tools' hook files. A missing `HOME` is reported as unreadable files, so the rows
/// say something instead of staying on "Checking…".
pub fn read_tracking() -> TrackingRead {
    match Tools::from_env() {
        Ok(tools) => read_with(&tools),
        Err(error) => TrackingRead {
            claude: Status::Unreadable(error.clone()),
            codex: Status::Unreadable(error),
            codex_features: true,
            claude_file: "settings.json".to_owned(),
            codex_file: "hooks.json".to_owned(),
        },
    }
}

/// Installs (or repairs) or removes Sigil's hooks for `tool`, then reads the status again.
pub fn change_tracking(tool: AgentTool, install: bool) -> Result<TrackingRead, String> {
    let tools = Tools::from_env()?;
    let path = tools.settings(tool);
    let changed = tracking::apply(&path, |text| {
        if install {
            tracking::install(tool, text, &tools.sigil)
        } else {
            match text {
                Some(text) => tracking::uninstall(tool, text),
                None => Err("Sigil's hooks are not installed".to_owned()),
            }
        }
    });
    match changed {
        Ok(Ok(())) => Ok(read_with(&tools)),
        Ok(Err(refusal)) => Err(refusal),
        Err(error) => Err(format!("{}: {error}", file_name(&path))),
    }
}

#[cfg(test)]
#[path = "settings_io_tests.rs"]
mod tests;
