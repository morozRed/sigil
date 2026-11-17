use std::error::Error;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Subcommand};
use sigil_core::config::TagRule;
use sigil_core::config_edit::{self, Setting};
use sigil_core::{Config as CoreConfig, Tag};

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
    /// The word lists that suggest tags for a note.
    Tags {
        #[command(subcommand)]
        command: TagsCommand,
    },
}

#[derive(Subcommand)]
enum TagsCommand {
    /// Print each tag rule.
    List,
    /// Suggest a tag when a note contains any of the words.
    Add {
        tag: Tag,
        #[arg(required = true)]
        words: Vec<String>,
    },
    /// Delete the rule for a tag.
    Remove { tag: Tag },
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
                // Opening a missing file would fail in the editor, so write the commented defaults first.
                config_edit::apply(&path, |text| Ok(text.to_owned()))?;
                let status = open_file(&path)?;
                if !status.success() {
                    return Err(
                        format!("the editor did not open {} ({status})", path.display()).into(),
                    );
                }
            }
            ConfigCommand::Tags { command } => tags(&path, command)?,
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

/// Booleans and numbers keep their JSON type; an unset optional setting is `null`.
fn json_value(setting: Setting, config: &CoreConfig) -> String {
    use config_edit::SettingKind::*;
    let value = setting.get(config);
    match setting.kind() {
        Bool | Minutes | Seconds | Hours => value,
        _ if value.is_empty() && setting.optional() => "null".into(),
        _ => quote(&value),
    }
}

fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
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
        && chord.parse::<rune::Shortcut>().is_err()
    {
        return Err(format!("{chord:?} is not a chord such as cmd+shift+space").into());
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

fn tags(path: &std::path::Path, command: TagsCommand) -> Result<(), Box<dyn Error>> {
    match command {
        TagsCommand::List => {
            let config = CoreConfig::load(path)?;
            if config.hint.tags.is_empty() {
                println!("No tag rules. Add one with `sigil config tags add <tag> <word>...`.");
            }
            for rule in &config.hint.tags {
                println!("{}  {}", rule.tag, rule.any_of.join(" "));
            }
        }
        TagsCommand::Add { tag, words } => {
            let rule = TagRule { any_of: words, tag };
            config_edit::apply(path, |text| config_edit::add_tag_rule(text, &rule))?;
            println!("{}  {}", rule.tag, rule.any_of.join(" "));
        }
        TagsCommand::Remove { tag } => {
            config_edit::apply(path, |text| config_edit::remove_tag_rule(text, &tag))?;
            println!("removed the rule for {tag}");
        }
    }
    Ok(())
}
