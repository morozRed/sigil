use std::error::Error;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Subcommand};
use sigil_core::config_edit::{self, Setting};
use sigil_core::Config as CoreConfig;

use crate::app::launch_services::open_file;

/// Read and change settings in config.yaml without losing your comments.
#[derive(Args)]
pub struct Config {
    #[command(subcommand)]
    command: ConfigCommand,
}

#[derive(Subcommand)]
enum ConfigCommand {
    /// Print every setting and its value.
    List {
        /// Print one JSON object instead of columns.
        #[arg(long)]
        json: bool,
    },
    /// Print one setting's value alone.
    Get {
        /// A dotted key such as `summary.agent`.
        key: Setting,
    },
    /// Change a setting. The file is checked before it is written.
    Set {
        key: Setting,
        value: String,
        /// Confirm that naming an agent sends your note text to its provider.
        #[arg(long)]
        yes: bool,
    },
    /// Return an optional setting to its default.
    Unset { key: Setting },
    /// Print the config file's path.
    Path,
    /// Open the config file in the default editor.
    Edit,
}

impl Config {
    pub fn run(self) -> ExitCode {
        match self.command.run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sigil config: {error}");
                ExitCode::FAILURE
            }
        }
    }
}

/// Resolved from the environment alone, so a file that does not parse can still be opened and fixed.
fn config_path() -> Result<PathBuf, Box<dyn Error>> {
    let home =
        sigil_core::paths::home_dir(std::env::var_os("SIGIL_HOME"), std::env::var_os("HOME"))?;
    Ok(home.join("config.yaml"))
}

fn ensure_config_exists(path: &std::path::Path) -> Result<(), Box<dyn Error>> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            config_edit::apply(path, |text| Ok(text.to_owned()))?;
            Ok(())
        }
        Err(error) => Err(error.into()),
    }
}

fn validate_hotkey(chord: &str) -> Result<(), String> {
    let shortcut: rune::Shortcut = chord
        .parse()
        .map_err(|_| format!("{chord:?} is not a chord such as cmd+shift+space"))?;
    shortcut
        .require_modifier()
        .map_err(|error| format!("{chord:?}: {error}"))
}

impl ConfigCommand {
    fn run(self) -> Result<(), Box<dyn Error>> {
        let path = config_path()?;
        match self {
            ConfigCommand::List { json } => list(&CoreConfig::load(&path)?, json),
            ConfigCommand::Get { key } => println!("{}", key.get(&CoreConfig::load(&path)?)),
            ConfigCommand::Set { key, value, yes } => set(&path, key, Some(value.trim()), yes)?,
            ConfigCommand::Unset { key } => set(&path, key, None, true)?,
            ConfigCommand::Path => println!("{}", path.display()),
            ConfigCommand::Edit => {
                // Opening a missing file would fail in the editor, so write the commented defaults
                // first, but leave an existing file alone so a syntax error can still be fixed.
                ensure_config_exists(&path)?;
                let status = open_file(&path)?;
                if !status.success() {
                    return Err(
                        format!("the editor did not open {} ({status})", path.display()).into(),
                    );
                }
            }
        }
        Ok(())
    }
}

fn list(config: &CoreConfig, json: bool) {
    if json {
        let fields: Vec<String> = Setting::ALL
            .iter()
            .map(|setting| format!("{}: {}", quote(setting.key()), json_value(*setting, config)))
            .collect();
        println!("{{{}}}", fields.join(", "));
        return;
    }
    let width = Setting::ALL
        .iter()
        .map(|s| s.key().len())
        .max()
        .unwrap_or(0);
    for setting in Setting::ALL {
        println!("{:width$}  {}", setting.key(), shown(&setting.get(config)));
    }
}

fn shown(value: &str) -> &str {
    if value.is_empty() { "-" } else { value }
}

/// Numbers keep their JSON type; an unset optional setting is `null`.
fn json_value(setting: Setting, config: &CoreConfig) -> String {
    use config_edit::SettingKind::*;
    let value = setting.get(config);
    match setting.kind() {
        Minutes | Seconds => value,
        _ if value.is_empty() && setting.optional() => "null".into(),
        _ => quote(&value),
    }
}

fn quote(text: &str) -> String {
    serde_json::to_string(text).expect("a string serializes as JSON")
}

fn set(
    path: &std::path::Path,
    key: Setting,
    value: Option<&str>,
    yes: bool,
) -> Result<(), Box<dyn Error>> {
    if key.sends_notes() && value.is_some_and(|v| !v.is_empty()) && !yes {
        return Err(format!(
            "{key} sends your note text to {}'s provider; run again with --yes to allow it",
            value.unwrap_or_default()
        )
        .into());
    }
    if key == Setting::Hotkey
        && let Some(chord) = value
        && let Err(reason) = validate_hotkey(chord)
    {
        return Err(reason.into());
    }
    let config = config_edit::apply(path, |text| config_edit::set(text, key, value))?;
    println!("{key} = {}", shown(&key.get(&config)));
    match key {
        Setting::NotesDir => eprintln!(
            "notes_dir takes effect after a restart: run `sigil quit`, then open Sigil again."
        ),
        Setting::Hotkey => eprintln!(
            "The running panel picks up the new hotkey at its next summon; most settings apply then."
        ),
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ensure_config_exists_creates_missing_and_leaves_broken_file_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.yaml");
        ensure_config_exists(&path).unwrap();
        assert!(path.is_file());

        let broken = "hotkey: [unterminated\n";
        std::fs::write(&path, broken).unwrap();
        ensure_config_exists(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
    }

    #[test]
    fn validate_hotkey_requires_a_modifier_or_function_key() {
        assert!(validate_hotkey("cmd+shift+space").is_ok());
        assert!(validate_hotkey("f5").is_ok());
        assert!(validate_hotkey("k").is_err());
        assert!(validate_hotkey("shift+k").is_err());
    }
}
