//! `sigil agents track`: wire Sigil's `ingest` hook into Claude Code's and Codex's settings files.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand};
use sigil_agents::tracking::{self, Status};
use sigil_core::AgentTool;

/// Install, remove or report the hooks that let Sigil track Claude Code and Codex sessions.
#[derive(Args)]
pub struct Track {
    #[command(subcommand)]
    command: TrackCommand,
}

#[derive(Subcommand)]
enum TrackCommand {
    /// Say whether each tool's settings file has Sigil's hooks.
    Status {
        /// `claude-code` or `codex`. Both are checked by default.
        tool: Option<AgentTool>,
        /// Read this file instead of the tool's own settings file. Needs a tool.
        #[arg(long, value_name = "PATH")]
        settings: Option<PathBuf>,
        /// The sigil binary the hooks should run. Defaults to this one.
        #[arg(long, value_name = "PATH")]
        sigil: Option<PathBuf>,
    },
    /// Merge Sigil's hooks into a tool's settings file, keeping everything else in it.
    Install {
        tool: AgentTool,
        /// Edit this file instead of the tool's own settings file.
        #[arg(long, value_name = "PATH")]
        settings: Option<PathBuf>,
        /// The sigil binary the hooks should run. Defaults to this one.
        #[arg(long, value_name = "PATH")]
        sigil: Option<PathBuf>,
    },
    /// Remove only Sigil's hooks from a tool's settings file.
    Uninstall {
        tool: AgentTool,
        /// Edit this file instead of the tool's own settings file.
        #[arg(long, value_name = "PATH")]
        settings: Option<PathBuf>,
    },
}

impl Track {
    pub fn run(self) -> Result<ExitCode, Box<dyn Error>> {
        match self.command {
            TrackCommand::Status {
                tool,
                settings,
                sigil,
            } => status(tool, settings, sigil),
            TrackCommand::Install {
                tool,
                settings,
                sigil,
            } => install(tool, settings, sigil),
            TrackCommand::Uninstall { tool, settings } => uninstall(tool, settings),
        }
        .map(|()| ExitCode::SUCCESS)
    }
}

fn user_home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

fn settings_path(tool: AgentTool, over: Option<PathBuf>) -> Result<PathBuf, Box<dyn Error>> {
    if let Some(path) = over {
        return Ok(path);
    }
    let home = user_home().ok_or("HOME is not set; pass --settings")?;
    let claude_dir = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from);
    Ok(tracking::default_settings_path(
        tool,
        &home,
        claude_dir.as_deref(),
    ))
}

fn sigil_path(over: Option<PathBuf>) -> Result<PathBuf, Box<dyn Error>> {
    let path = match over {
        Some(path) => path,
        None => std::env::current_exe()?,
    };
    Ok(std::fs::canonicalize(&path).map_err(|error| format!("{}: {error}", path.display()))?)
}

fn read(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn describe(status: &Status) -> String {
    match status {
        Status::Installed => "Installed".into(),
        Status::NotInstalled => "Not installed".into(),
        Status::Partial { missing } => format!("Partial, missing: {}", missing.join(", ")),
        Status::OtherBinary { command } => format!("Points at another binary: {command}"),
        Status::Unreadable(reason) => format!("Unreadable: {reason}"),
    }
}

fn status(
    tool: Option<AgentTool>,
    settings: Option<PathBuf>,
    sigil: Option<PathBuf>,
) -> Result<(), Box<dyn Error>> {
    if tool.is_none() && settings.is_some() {
        return Err("--settings needs a tool: claude-code or codex".into());
    }
    let sigil = sigil_path(sigil)?;
    let tools = tool.map_or(vec![AgentTool::ClaudeCode, AgentTool::Codex], |t| vec![t]);
    for tool in tools {
        let path = settings_path(tool, settings.clone())?;
        let status = match read(&path) {
            Ok(text) => tracking::status(tool, text.as_deref(), &sigil),
            Err(error) => Status::Unreadable(error.to_string()),
        };
        println!(
            "{}  {}: {}",
            tool.as_str(),
            path.display(),
            describe(&status)
        );
        if tool == AgentTool::Codex {
            codex_notes(user_home().as_deref());
        }
    }
    Ok(())
}

fn codex_notes(home: Option<&Path>) {
    let config = home.map(tracking::codex_config_path);
    let on = config
        .as_ref()
        .and_then(|path| read(path).ok())
        .is_some_and(|text| tracking::codex_features_enabled(text.as_deref()));
    let place = config.map_or("~/.codex/config.toml".into(), |p| p.display().to_string());
    if on {
        println!("codex  hooks = true is set in {place}");
    } else {
        println!(
            "codex  hooks = true is not set under [features] in {place}; Codex ignores hooks until it is"
        );
    }
    println!(
        "codex  Codex runs hooks only after you trust them in its /hooks screen (see docs/agent-hooks.md)"
    );
}

fn install(
    tool: AgentTool,
    settings: Option<PathBuf>,
    sigil: Option<PathBuf>,
) -> Result<(), Box<dyn Error>> {
    let path = settings_path(tool, settings)?;
    let sigil = sigil_path(sigil)?;
    let existed = path.exists();
    tracking::apply(&path, |text| tracking::install(tool, text, &sigil))?
        .map_err(|reason| format!("{}: {reason}", path.display()))?;
    println!(
        "Installed {} hooks in {} running {}",
        tool.as_str(),
        path.display(),
        sigil.display()
    );
    report_backup(&path, existed);
    if tool == AgentTool::Codex {
        codex_notes(user_home().as_deref());
    }
    Ok(())
}

fn report_backup(path: &Path, existed: bool) {
    if !existed {
        return;
    }
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let Some(name) = target.file_name() else {
        return;
    };
    let backup = target.with_file_name(format!("{}.sigil-backup", name.to_string_lossy()));
    if backup.exists() {
        println!("Your previous file is kept at {}", backup.display());
    }
}

fn uninstall(tool: AgentTool, settings: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
    let path = settings_path(tool, settings)?;
    if !path.exists() {
        println!("{} does not exist; nothing to remove", path.display());
        return Ok(());
    }
    tracking::apply(&path, |text| {
        tracking::uninstall(tool, text.unwrap_or("{}"))
    })?
    .map_err(|reason| format!("{}: {reason}", path.display()))?;
    println!(
        "Removed Sigil's {} hooks from {}",
        tool.as_str(),
        path.display()
    );
    report_backup(&path, true);
    Ok(())
}
