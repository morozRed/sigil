//! Installs, removes and inspects the hooks that feed `sigil ingest`.
//!
//! The text functions are pure: they take the settings file's text and return the new text, so the CLI and the
//! panel share one merge and tests need no files. [`apply`] is the only function that touches the disk.
//! The tables below mirror `docs/agent-hooks.md`, and a test parses that doc so the two cannot drift.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{Map, Value};
use sigil_core::AgentTool;

/// One hook event Sigil listens to, with the timeout the tool should give `sigil ingest`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HookEvent {
    pub name: &'static str,
    pub timeout: u64,
}

const fn event(name: &'static str, timeout: u64) -> HookEvent {
    HookEvent { name, timeout }
}

/// `Notification` and `SessionStart` are left out on purpose: the doc explains why they would mislead.
const CLAUDE_CODE_EVENTS: [HookEvent; 6] = [
    event("UserPromptSubmit", 5),
    event("PermissionRequest", 5),
    event("PostToolUse", 5),
    event("PostToolUseFailure", 5),
    event("Stop", 5),
    event("SessionEnd", 5),
];

/// Codex clamps `Interrupt` and `SessionEnd` to 3 s, so we ask for exactly that.
const CODEX_EVENTS: [HookEvent; 6] = [
    event("UserPromptSubmit", 5),
    event("PermissionRequest", 5),
    event("PostToolUse", 5),
    event("Interrupt", 3),
    event("Stop", 5),
    event("SessionEnd", 3),
];

pub fn events(tool: AgentTool) -> &'static [HookEvent] {
    match tool {
        AgentTool::ClaudeCode => &CLAUDE_CODE_EVENTS,
        AgentTool::Codex => &CODEX_EVENTS,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    NotInstalled,
    Installed,
    /// Some events have a Sigil hook and these do not.
    Partial {
        missing: Vec<&'static str>,
    },
    /// Sigil hooks exist but run a different binary, such as an old build. Installing repairs them.
    OtherBinary {
        command: String,
    },
    Unreadable(String),
}

/// `<home>/.claude/settings.json`, or `<dir>/settings.json` when `CLAUDE_CONFIG_DIR` is set.
/// The caller reads the environment so this stays pure. Codex always lives under `<home>/.codex`.
pub fn default_settings_path(
    tool: AgentTool,
    home: &Path,
    claude_config_dir: Option<&Path>,
) -> PathBuf {
    match tool {
        AgentTool::ClaudeCode => claude_config_dir
            .map_or_else(|| home.join(".claude"), Path::to_path_buf)
            .join("settings.json"),
        AgentTool::Codex => home.join(".codex").join("hooks.json"),
    }
}

/// Codex ignores `hooks.json` unless `[features] hooks = true`. We report this and never edit the file.
pub fn codex_config_path(home: &Path) -> PathBuf {
    home.join(".codex").join("config.toml")
}

/// A tolerant line check, not a TOML parser. It also accepts a root-level `features.hooks = true`.
/// An inline `features = { hooks = true }` is not recognised.
pub fn codex_features_enabled(config_toml: Option<&str>) -> bool {
    let mut table = String::new();
    let mut enabled = false;
    for raw in config_toml.unwrap_or_default().lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(header) = line.strip_prefix('[') {
            table = if header.starts_with('[') {
                // An array of tables never holds the feature flags.
                String::from("[[]]")
            } else {
                header.trim_end_matches(']').trim().to_owned()
            };
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().trim_matches(['"', '\'']);
        let hit = match table.as_str() {
            "features" => key == "hooks",
            "" => key.replace(' ', "") == "features.hooks",
            _ => false,
        };
        if hit {
            enabled = value.trim() == "true";
        }
    }
    enabled
}

fn strip_comment(line: &str) -> &str {
    let mut quote = None;
    for (at, c) in line.char_indices() {
        match (quote, c) {
            (None, '#') => return &line[..at],
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            _ => {}
        }
    }
    line
}

/// Quotes `path` so a shell runs it as one word. Plain paths stay bare so the doc's snippet matches.
fn shell_quote(path: &str) -> String {
    let plain = !path.is_empty()
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+:,=@%".contains(c));
    if plain {
        path.to_owned()
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

/// Undoes `shell_quote`, and tolerates the other quoting a user might have typed by hand.
fn shell_unquote(word: &str) -> String {
    let mut out = String::new();
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    out.push(c);
                }
            }
            '"' => {
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some(n @ ('"' | '\\' | '$' | '`')) => out.push(n),
                            Some(n) => {
                                out.push('\\');
                                out.push(n);
                            }
                            None => out.push('\\'),
                        },
                        c => out.push(c),
                    }
                }
            }
            '\\' => out.extend(chars.next()),
            c => out.push(c),
        }
    }
    out
}

fn suffix(tool: AgentTool) -> String {
    format!(" ingest {}", tool.as_str())
}

fn command_for(tool: AgentTool, sigil: &Path) -> String {
    format!(
        "{} ingest {}",
        shell_quote(&sigil.to_string_lossy()),
        tool.as_str()
    )
}

/// The binary a hook command runs, when the command is one of ours.
fn our_binary(hook: &Value, tool: AgentTool) -> Option<(&str, String)> {
    let command = hook.get("command")?.as_str()?;
    let binary = command.trim().strip_suffix(&suffix(tool))?.trim();
    Some((command, shell_unquote(binary)))
}

fn parse_root(text: Option<&str>) -> Result<Map<String, Value>, String> {
    let text = text.map(str::trim).filter(|text| !text.is_empty());
    let Some(text) = text else {
        return Ok(Map::new());
    };
    match serde_json::from_str(text) {
        Ok(Value::Object(root)) => Ok(root),
        Ok(_) => Err("the file's top level is not a JSON object".into()),
        Err(error) => Err(format!("the file is not valid JSON: {error}")),
    }
}

fn hooks_of(root: &Map<String, Value>) -> Result<Option<&Map<String, Value>>, String> {
    match root.get("hooks") {
        None => Ok(None),
        Some(Value::Object(hooks)) => Ok(Some(hooks)),
        Some(_) => Err("`hooks` in the file is not an object".into()),
    }
}

fn expect_groups<'a>(name: &str, value: &'a mut Value) -> Result<&'a mut Vec<Value>, String> {
    match value {
        Value::Array(groups) => Ok(groups),
        _ => Err(format!("`hooks.{name}` in the file is not an array")),
    }
}

/// The hook objects inside one event's groups, for the groups that have any.
fn group_hooks<'a>(name: &str, group: &'a mut Value) -> Result<Option<&'a mut Vec<Value>>, String> {
    let Value::Object(group) = group else {
        return Err(format!("an entry of `hooks.{name}` is not an object"));
    };
    match group.get_mut("hooks") {
        None => Ok(None),
        Some(Value::Array(hooks)) => Ok(Some(hooks)),
        Some(_) => Err(format!(
            "a `hooks` list under `hooks.{name}` is not an array"
        )),
    }
}

pub fn status(tool: AgentTool, settings_text: Option<&str>, sigil: &Path) -> Status {
    let root = match parse_root(settings_text) {
        Ok(root) => root,
        Err(error) => return Status::Unreadable(error),
    };
    let mut root = Value::Object(root);
    let Some(Value::Object(hooks)) = root.get_mut("hooks") else {
        return match root.get("hooks") {
            None => Status::NotInstalled,
            Some(_) => Status::Unreadable("`hooks` in the file is not an object".into()),
        };
    };
    let want = sigil.to_string_lossy();
    let mut missing = Vec::new();
    let mut other = None;
    let mut any_ours = false;
    for event in events(tool) {
        let mut exact = false;
        if let Some(value) = hooks.get_mut(event.name) {
            let groups = match expect_groups(event.name, value) {
                Ok(groups) => groups,
                Err(error) => return Status::Unreadable(error),
            };
            for group in groups {
                let group_hooks = match group_hooks(event.name, group) {
                    Ok(hooks) => hooks.into_iter().flatten(),
                    Err(error) => return Status::Unreadable(error),
                };
                for hook in group_hooks {
                    if let Some((command, binary)) = our_binary(hook, tool) {
                        any_ours = true;
                        if binary == want {
                            exact = true;
                        } else if other.is_none() {
                            other = Some(command.to_owned());
                        }
                    }
                }
            }
        }
        if !exact {
            missing.push(event.name);
        }
    }
    if missing.is_empty() {
        Status::Installed
    } else if let Some(command) = other {
        Status::OtherBinary { command }
    } else if any_ours {
        Status::Partial { missing }
    } else {
        Status::NotInstalled
    }
}

fn render(root: Map<String, Value>) -> String {
    let mut text = serde_json::to_string_pretty(&Value::Object(root)).expect("a JSON value prints");
    text.push('\n');
    text
}

/// Merges Sigil's hooks into the file, keeping everything that is not ours. Returns the new text.
pub fn install(
    tool: AgentTool,
    settings_text: Option<&str>,
    sigil: &Path,
) -> Result<String, String> {
    let mut root = parse_root(settings_text)?;
    hooks_of(&root)?;
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()));
    let Value::Object(hooks) = hooks else {
        unreachable!("checked above");
    };
    let command = command_for(tool, sigil);
    for event in events(tool) {
        let value = hooks
            .entry(event.name)
            .or_insert_with(|| Value::Array(Vec::new()));
        let groups = expect_groups(event.name, value)?;
        let mut found = false;
        for group in groups.iter_mut() {
            for hook in group_hooks(event.name, group)?.into_iter().flatten() {
                if our_binary(hook, tool).is_some() {
                    found = true;
                    let Value::Object(hook) = hook else {
                        unreachable!("our_binary read a command from it");
                    };
                    hook.insert("command".into(), command.clone().into());
                    hook.insert("timeout".into(), event.timeout.into());
                }
            }
        }
        if !found {
            groups.push(serde_json::json!({
                "hooks": [{ "type": "command", "command": command, "timeout": event.timeout }]
            }));
        }
    }
    Ok(render(root))
}

/// Removes only Sigil's entries, whatever binary they run, and the containers they leave empty.
/// Returns the text unchanged when there is nothing to remove.
pub fn uninstall(tool: AgentTool, settings_text: &str) -> Result<String, String> {
    let mut root = parse_root(Some(settings_text))?;
    hooks_of(&root)?;
    let Some(Value::Object(hooks)) = root.get_mut("hooks") else {
        return Ok(settings_text.to_owned());
    };
    let mut removed = false;
    let mut emptied = Vec::new();
    for (name, value) in hooks.iter_mut() {
        // An event we do not recognise the shape of is not ours to judge: leave it alone.
        let Value::Array(groups) = value else {
            continue;
        };
        let before = groups.len();
        groups.retain_mut(|group| {
            let Ok(Some(list)) = group_hooks(name, group) else {
                return true;
            };
            let before = list.len();
            list.retain(|hook| our_binary(hook, tool).is_none());
            removed |= list.len() != before;
            !(list.is_empty() && list.len() != before)
        });
        if groups.is_empty() && before != 0 {
            emptied.push(name.clone());
        }
    }
    if !removed {
        return Ok(settings_text.to_owned());
    }
    for name in emptied {
        hooks.shift_remove(&name);
    }
    if hooks.is_empty() {
        root.shift_remove("hooks");
    }
    Ok(render(root))
}

static TEMP_COUNTER: AtomicU32 = AtomicU32::new(0);

/// Reads `path` if it exists, runs `edit`, and writes the result atomically.
///
/// The outer `Result` is an I/O failure; the inner one is the edit refusing the file, which leaves it
/// untouched. The first overwrite of a file keeps a copy at `<file>.sigil-backup`, which later edits leave alone.
/// A symlinked settings file is edited through the link, since dotfile managers commonly use them.
pub fn apply(
    path: &Path,
    edit: impl FnOnce(Option<&str>) -> Result<String, String>,
) -> io::Result<Result<(), String>> {
    let target = match fs::canonicalize(path) {
        Ok(target) => target,
        Err(error) if error.kind() == io::ErrorKind::NotFound => path.to_path_buf(),
        Err(error) => return Err(error),
    };
    let existing = match fs::read(&target) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let text = match &existing {
        None => None,
        Some(bytes) => Some(
            std::str::from_utf8(bytes)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "the file is not UTF-8"))?,
        ),
    };
    let new = match edit(text) {
        Ok(new) => new,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if text == Some(new.as_str()) {
        return Ok(Ok(()));
    }
    let name = target
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the path names no file"))?
        .to_string_lossy()
        .into_owned();
    let dir = match target.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    };
    fs::create_dir_all(&dir)?;
    if let Some(bytes) = &existing {
        let backup = dir.join(format!("{name}.sigil-backup"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&backup)
        {
            Ok(mut file) => {
                file.write_all(bytes)?;
                file.sync_all()?;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    let temp = dir.join(format!(
        ".{name}.sigil-tmp-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let written = (|| -> io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(new.as_bytes())?;
        file.sync_all()?;
        if existing.is_some() {
            fs::set_permissions(&temp, fs::metadata(&target)?.permissions())?;
        }
        fs::rename(&temp, &target)?;
        if let Err(error) = sigil_core::writer::sync_dir(&dir) {
            return Err(io::Error::other(error.to_string()));
        }
        Ok(())
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written.map(|()| Ok(()))
}

#[cfg(test)]
#[path = "tracking_tests.rs"]
mod tests;
