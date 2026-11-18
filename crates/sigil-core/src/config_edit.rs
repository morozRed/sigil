//! Typed edits of `config.yaml` that keep the user's comments.
//!
//! Each edit changes the text through [`crate::yaml_edit`], then parses the result and checks
//! that it equals the old config with exactly the requested change. A mismatch is an error
//! and nothing is written, so a bad edit cannot silently rewrite someone else's setting.

use std::fmt;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::config::{AgentProfile, Config, DEFAULT_FILE, EnvValue, PermissionPolicy, TagRule};
use crate::error::{Error, Result};
use crate::note::{AgentId, Tag};
use crate::writer::{Mode, create_dir_durable, write_atomic};
use crate::yaml_edit::{
    append_items, has_block, quote_flow, quote_scalar, remove_key, replace_value, set_scalar,
};

/// Every scalar in the config file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Setting {
    Hotkey,
    NotesDir,
    BriefAgent,
    BriefOpenOnSummon,
    BriefModel,
    BriefEffort,
    SummaryAgent,
    SummaryRefreshMinutes,
    SummaryTimeoutSeconds,
    SummaryModel,
    SummaryEffort,
    UpdatesCheck,
    UpdatesIntervalHours,
    UpdatesInstall,
}

/// What a UI should offer to edit a setting, without knowing the setting itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingKind {
    Chord,
    Path,
    Agent,
    /// A model the agent lists, such as `sonnet` or `claude-opus-5-5`.
    Model,
    /// An effort the agent lists for the model, such as `high`.
    Effort,
    Bool,
    Minutes,
    Seconds,
    Hours,
}

impl Setting {
    pub const ALL: [Setting; 14] = [
        Setting::Hotkey,
        Setting::NotesDir,
        Setting::BriefAgent,
        Setting::BriefOpenOnSummon,
        Setting::BriefModel,
        Setting::BriefEffort,
        Setting::SummaryAgent,
        Setting::SummaryRefreshMinutes,
        Setting::SummaryTimeoutSeconds,
        Setting::SummaryModel,
        Setting::SummaryEffort,
        Setting::UpdatesCheck,
        Setting::UpdatesIntervalHours,
        Setting::UpdatesInstall,
    ];

    /// The dotted path in `config.yaml`, which is also the name `sigil config` takes.
    pub fn key(self) -> &'static str {
        match self {
            Setting::Hotkey => "hotkey",
            Setting::NotesDir => "notes_dir",
            Setting::BriefAgent => "brief.agent",
            Setting::BriefOpenOnSummon => "brief.open_on_summon",
            Setting::BriefModel => "brief.model",
            Setting::BriefEffort => "brief.effort",
            Setting::SummaryAgent => "summary.agent",
            Setting::SummaryRefreshMinutes => "summary.refresh_minutes",
            Setting::SummaryTimeoutSeconds => "summary.timeout_seconds",
            Setting::SummaryModel => "summary.model",
            Setting::SummaryEffort => "summary.effort",
            Setting::UpdatesCheck => "updates.check",
            Setting::UpdatesIntervalHours => "updates.interval_hours",
            Setting::UpdatesInstall => "updates.install",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Setting::Hotkey => "Summon hotkey",
            Setting::NotesDir => "Notes folder",
            Setting::BriefAgent => "Brief agent",
            Setting::BriefOpenOnSummon => "Open on Brief",
            Setting::BriefModel => "Brief model",
            Setting::BriefEffort => "Brief effort",
            Setting::SummaryAgent => "Summary agent",
            Setting::SummaryRefreshMinutes => "Summary refresh",
            Setting::SummaryTimeoutSeconds => "Summary timeout",
            Setting::SummaryModel => "Summary model",
            Setting::SummaryEffort => "Summary effort",
            Setting::UpdatesCheck => "Check for updates",
            Setting::UpdatesIntervalHours => "Update interval",
            Setting::UpdatesInstall => "Install updates",
        }
    }

    pub fn kind(self) -> SettingKind {
        match self {
            Setting::Hotkey => SettingKind::Chord,
            Setting::NotesDir => SettingKind::Path,
            Setting::BriefAgent | Setting::SummaryAgent => SettingKind::Agent,
            Setting::BriefModel | Setting::SummaryModel => SettingKind::Model,
            Setting::BriefEffort | Setting::SummaryEffort => SettingKind::Effort,
            Setting::BriefOpenOnSummon | Setting::UpdatesCheck | Setting::UpdatesInstall => {
                SettingKind::Bool
            }
            Setting::SummaryRefreshMinutes => SettingKind::Minutes,
            Setting::SummaryTimeoutSeconds => SettingKind::Seconds,
            Setting::UpdatesIntervalHours => SettingKind::Hours,
        }
    }

    /// The display value. An unset optional setting is the empty string.
    pub fn get(self, config: &Config) -> String {
        let agent = |a: &Option<AgentId>| a.as_ref().map(ToString::to_string).unwrap_or_default();
        match self {
            Setting::Hotkey => config.hotkey.clone(),
            Setting::NotesDir => config
                .notes_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            Setting::BriefAgent => agent(&config.brief.agent),
            Setting::BriefOpenOnSummon => config.brief.open_on_summon.to_string(),
            Setting::BriefModel => config.brief.model.clone().unwrap_or_default(),
            Setting::BriefEffort => config.brief.effort.clone().unwrap_or_default(),
            Setting::SummaryAgent => agent(&config.summary.agent),
            Setting::SummaryRefreshMinutes => config.summary.refresh_minutes.to_string(),
            Setting::SummaryTimeoutSeconds => config.summary.timeout_seconds.to_string(),
            Setting::SummaryModel => config.summary.model.clone().unwrap_or_default(),
            Setting::SummaryEffort => config.summary.effort.clone().unwrap_or_default(),
            Setting::UpdatesCheck => config.updates.check.to_string(),
            Setting::UpdatesIntervalHours => config.updates.interval_hours.to_string(),
            Setting::UpdatesInstall => config.updates.install.to_string(),
        }
    }

    /// Naming an agent here sends note text to its provider, so a UI or CLI must confirm.
    pub fn sends_notes(self) -> bool {
        matches!(self, Setting::BriefAgent | Setting::SummaryAgent)
    }

    /// These can be unset, which returns them to the default.
    pub fn optional(self) -> bool {
        matches!(
            self,
            Setting::NotesDir
                | Setting::BriefAgent
                | Setting::SummaryAgent
                | Setting::BriefModel
                | Setting::BriefEffort
                | Setting::SummaryModel
                | Setting::SummaryEffort
        )
    }
}

impl fmt::Display for Setting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl FromStr for Setting {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Setting, String> {
        Setting::ALL
            .into_iter()
            .find(|setting| setting.key() == s)
            .ok_or_else(|| {
                let keys: Vec<&str> = Setting::ALL.iter().map(|s| s.key()).collect();
                format!(
                    "{s:?} is not a setting; the settings are {}",
                    keys.join(", ")
                )
            })
    }
}

/// A checked value, ready to render and to apply to a [`Config`].
enum Value {
    Text(String),
    Bool(bool),
    Number(u32),
    Agent(AgentId),
    Unset,
}

impl Value {
    fn render(&self) -> String {
        match self {
            Value::Text(text) => quote_scalar(text),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            Value::Agent(id) => quote_scalar(id.as_str()),
            Value::Unset => "null".into(),
        }
    }
}

fn bounds(kind: SettingKind) -> (u32, u32) {
    match kind {
        SettingKind::Minutes => (1, 10_080),
        SettingKind::Seconds => (1, 3_600),
        _ => (1, 8_760),
    }
}

fn unit(kind: SettingKind) -> &'static str {
    match kind {
        SettingKind::Minutes => "minutes",
        SettingKind::Seconds => "seconds",
        _ => "hours",
    }
}

fn check(setting: Setting, old: &Config, raw: &str) -> std::result::Result<Value, String> {
    let name = setting.key();
    match setting.kind() {
        SettingKind::Chord | SettingKind::Path => {
            if raw.is_empty() {
                return Err(format!("{name} cannot be empty"));
            }
            if raw.chars().any(char::is_control) {
                return Err(format!("{name} cannot contain control characters"));
            }
            Ok(Value::Text(raw.to_owned()))
        }
        SettingKind::Agent => {
            let id: AgentId = raw.parse()?;
            if old.agent(&id).is_none() {
                let known: Vec<String> = old
                    .known_agents()
                    .iter()
                    .map(|a| a.id().to_string())
                    .collect();
                return Err(format!(
                    "no agent {id}; add it first. Known agents: {}",
                    known.join(", ")
                ));
            }
            Ok(Value::Agent(id))
        }
        // The agent says which values it takes, so only the shape is checked here; a run fails
        // with the reason when the agent no longer offers one.
        SettingKind::Model | SettingKind::Effort => {
            let valid = |c: char| c.is_ascii_alphanumeric() || "-._[]:/".contains(c);
            if raw.is_empty() || !raw.chars().all(valid) {
                return Err(format!(
                    "{name} takes a value the agent lists, such as {}, not {raw:?}",
                    if setting.kind() == SettingKind::Model {
                        "sonnet"
                    } else {
                        "high"
                    }
                ));
            }
            Ok(Value::Text(raw.to_owned()))
        }
        SettingKind::Bool => match raw.to_ascii_lowercase().as_str() {
            "true" | "on" | "yes" => Ok(Value::Bool(true)),
            "false" | "off" | "no" => Ok(Value::Bool(false)),
            _ => Err(format!("{name} takes true or false, not {raw:?}")),
        },
        kind => {
            let (low, high) = bounds(kind);
            let n: u32 = raw
                .parse()
                .map_err(|_| format!("{name} takes a whole number of {}", unit(kind)))?;
            if !(low..=high).contains(&n) {
                return Err(format!(
                    "{name} must be between {low} and {high} {}",
                    unit(kind)
                ));
            }
            Ok(Value::Number(n))
        }
    }
}

fn assign(config: &mut Config, setting: Setting, value: Value) {
    match (setting, value) {
        (Setting::Hotkey, Value::Text(t)) => config.hotkey = t,
        (Setting::NotesDir, Value::Text(t)) => config.notes_dir = Some(PathBuf::from(t)),
        (Setting::NotesDir, Value::Unset) => config.notes_dir = None,
        (Setting::BriefAgent, Value::Agent(a)) => config.brief.agent = Some(a),
        (Setting::BriefAgent, Value::Unset) => config.brief.agent = None,
        (Setting::SummaryAgent, Value::Agent(a)) => config.summary.agent = Some(a),
        (Setting::SummaryAgent, Value::Unset) => config.summary.agent = None,
        (Setting::BriefOpenOnSummon, Value::Bool(b)) => config.brief.open_on_summon = b,
        (Setting::BriefModel, Value::Text(t)) => config.brief.model = Some(t),
        (Setting::BriefModel, Value::Unset) => config.brief.model = None,
        (Setting::BriefEffort, Value::Text(t)) => config.brief.effort = Some(t),
        (Setting::BriefEffort, Value::Unset) => config.brief.effort = None,
        (Setting::SummaryModel, Value::Text(t)) => config.summary.model = Some(t),
        (Setting::SummaryModel, Value::Unset) => config.summary.model = None,
        (Setting::SummaryEffort, Value::Text(t)) => config.summary.effort = Some(t),
        (Setting::SummaryEffort, Value::Unset) => config.summary.effort = None,
        (Setting::UpdatesCheck, Value::Bool(b)) => config.updates.check = b,
        (Setting::UpdatesInstall, Value::Bool(b)) => config.updates.install = b,
        (Setting::SummaryRefreshMinutes, Value::Number(n)) => config.summary.refresh_minutes = n,
        (Setting::SummaryTimeoutSeconds, Value::Number(n)) => config.summary.timeout_seconds = n,
        (Setting::UpdatesIntervalHours, Value::Number(n)) => config.updates.interval_hours = n,
        _ => unreachable!("check yields the value type its setting takes"),
    }
}

fn parse_old(text: &str) -> std::result::Result<Config, String> {
    Config::parse(text).map_err(|e| format!("the file does not parse: {e}"))
}

/// Returns the edited text only when it parses to exactly `expected`.
fn verified(new: String, expected: Config) -> std::result::Result<String, String> {
    let got = Config::parse(&new).map_err(|e| format!("the edit would not parse: {e}"))?;
    if got != expected {
        return Err("the edit would change more than the requested setting".into());
    }
    Ok(new)
}

/// Sets one setting in the file text, or unsets it with `None` (or an empty value, for the
/// optional ones). Returns the new text with all comments and other lines untouched.
///
/// A hotkey is only checked to be non-empty: Rune parses chords, so the caller validates the
/// syntax. A path keeps its `~` as typed, because `Paths` expands it when it resolves the
/// folder. An agent must be the built-in `claude` or listed under `agents:`.
pub fn set(
    text: &str,
    setting: Setting,
    value: Option<&str>,
) -> std::result::Result<String, String> {
    let old = parse_old(text)?;
    let raw = value.map(str::trim);
    let unset = match raw {
        None => true,
        Some("") => setting.optional(),
        Some(_) => false,
    };
    if unset && !setting.optional() {
        return Err(format!("{} cannot be unset", setting.key()));
    }
    let path: Vec<&str> = setting.key().split('.').collect();
    let mut expected = old.clone();
    let new = if unset {
        if setting.get(&old).is_empty() {
            return Ok(text.to_owned());
        }
        assign(&mut expected, setting, Value::Unset);
        if setting == Setting::NotesDir {
            remove_key(text, &path)?
        } else {
            set_scalar(text, &path, &Value::Unset.render())?
        }
    } else {
        let value = check(setting, &old, raw.unwrap_or_default())?;
        let rendered = value.render();
        assign(&mut expected, setting, value);
        set_scalar(text, &path, &rendered)?
    };
    verified(new, expected)
}

fn policy_name(policy: PermissionPolicy) -> &'static str {
    match policy {
        PermissionPolicy::NotesAndCwd => "notes_and_cwd",
        PermissionPolicy::NotesOnly => "notes_only",
    }
}

fn render_agent(agent: &AgentProfile) -> String {
    let mut out = format!(
        "- id: {}\n  command: {}\n",
        quote_scalar(agent.id.as_str()),
        quote_scalar(&agent.command.to_string_lossy())
    );
    if agent.args.is_empty() {
        out.push_str("  args: []\n");
    } else {
        out.push_str("  args:\n");
        for arg in &agent.args {
            out.push_str(&format!("    - {}\n", quote_scalar(arg)));
        }
    }
    if agent.env.is_empty() {
        out.push_str("  env: {}\n");
    } else {
        out.push_str("  env:\n");
        for (name, value) in &agent.env {
            let value = match value {
                EnvValue::Plain(v) => quote_scalar(v),
                EnvValue::Secret { keychain } => format!(
                    "{{ keychain: {{ service: {}, account: {} }} }}",
                    quote_flow(&keychain.service),
                    quote_flow(&keychain.account)
                ),
            };
            out.push_str(&format!("    {}: {value}\n", quote_scalar(name)));
        }
    }
    out.push_str(&format!("  policy: {}", policy_name(agent.policy)));
    out
}

fn render_rule(rule: &TagRule) -> String {
    let words: Vec<String> = rule.any_of.iter().map(|w| quote_flow(w)).collect();
    format!(
        "- any_of: [{}]\n  tag: {}",
        words.join(", "),
        quote_scalar(rule.tag.as_str())
    )
}

fn render_list<T>(items: &[T], one: fn(&T) -> String) -> String {
    if items.is_empty() {
        return "[]".into();
    }
    items.iter().map(one).collect::<Vec<_>>().join("\n")
}

/// Adds the item to the list's block when the file has one, so comments in it survive, and
/// writes the whole list otherwise (the file may hold `[]` or lack the key and rely on defaults).
fn add_item(
    text: &str,
    path: &[&str],
    item: String,
    all: String,
) -> std::result::Result<String, String> {
    if has_block(text, path)? {
        append_items(text, path, &item)
    } else {
        replace_value(text, path, &all)
    }
}

const AGENTS: [&str; 1] = ["agents"];
const TAGS: [&str; 2] = ["hint", "tags"];

/// Adds an agent profile. A duplicate id is an error.
pub fn add_agent(text: &str, agent: &AgentProfile) -> std::result::Result<String, String> {
    let old = parse_old(text)?;
    if old.agents.iter().any(|a| a.id == agent.id) {
        return Err(format!("agent {} already exists", agent.id));
    }
    let mut expected = old;
    expected.agents.push(agent.clone());
    let all = render_list(&expected.agents, render_agent);
    let new = add_item(text, &AGENTS, render_agent(agent), all)?;
    verified(new, expected)
}

/// Removes an agent profile. It is refused while `brief.agent` or `summary.agent` names it,
/// because that would leave a setting pointing at nothing.
pub fn remove_agent(text: &str, id: &AgentId) -> std::result::Result<String, String> {
    let old = parse_old(text)?;
    if !old.agents.iter().any(|a| &a.id == id) {
        return Err(format!("no agent {id} in the file"));
    }
    for (setting, used) in [
        (Setting::BriefAgent, &old.brief.agent),
        (Setting::SummaryAgent, &old.summary.agent),
    ] {
        if used.as_ref() == Some(id) {
            return Err(format!(
                "{} still uses agent {id}; change it first",
                setting.key()
            ));
        }
    }
    let mut expected = old;
    expected.agents.retain(|a| &a.id != id);
    let new = replace_value(text, &AGENTS, &render_list(&expected.agents, render_agent))?;
    verified(new, expected)
}

/// Changes what an agent may read. The profile's own list is rewritten, so comments inside
/// `agents:` do not survive.
pub fn set_agent_policy(
    text: &str,
    id: &AgentId,
    policy: PermissionPolicy,
) -> std::result::Result<String, String> {
    let mut expected = parse_old(text)?;
    let agent = expected
        .agents
        .iter_mut()
        .find(|a| &a.id == id)
        .ok_or_else(|| format!("no agent {id} in the file"))?;
    agent.policy = policy;
    let new = replace_value(text, &AGENTS, &render_list(&expected.agents, render_agent))?;
    verified(new, expected)
}

/// Adds a tag rule after the existing ones, where it has the lowest priority. A tag that
/// already has a rule is an error.
pub fn add_tag_rule(text: &str, rule: &TagRule) -> std::result::Result<String, String> {
    let old = parse_old(text)?;
    if old.hint.tags.iter().any(|r| r.tag == rule.tag) {
        return Err(format!("a rule for tag {} already exists", rule.tag));
    }
    let mut expected = old;
    expected.hint.tags.push(rule.clone());
    let all = render_list(&expected.hint.tags, render_rule);
    let new = add_item(text, &TAGS, render_rule(rule), all)?;
    verified(new, expected)
}

pub fn remove_tag_rule(text: &str, tag: &Tag) -> std::result::Result<String, String> {
    let mut expected = parse_old(text)?;
    let before = expected.hint.tags.len();
    expected.hint.tags.retain(|r| &r.tag != tag);
    if expected.hint.tags.len() == before {
        return Err(format!("no rule for tag {tag}"));
    }
    let new = replace_value(text, &TAGS, &render_list(&expected.hint.tags, render_rule))?;
    verified(new, expected)
}

/// Reads the file (a missing one starts from [`DEFAULT_FILE`]), runs `edit` on its text, writes
/// the result atomically and returns the new config. The file is left alone when `edit`
/// refuses, and an existing file that does not parse is an `Error::Config`, never overwritten.
pub fn apply(
    path: &Path,
    edit: impl FnOnce(&str) -> std::result::Result<String, String>,
) -> Result<Config> {
    let (text, existed) = match std::fs::read_to_string(path) {
        Ok(text) => (text, true),
        Err(e) if e.kind() == ErrorKind::NotFound => (DEFAULT_FILE.to_owned(), false),
        Err(e) => return Err(Error::io(path)(e)),
    };
    if existed {
        Config::parse(&text).map_err(|reason| Error::Config {
            path: path.to_owned(),
            reason,
        })?;
    }
    let new = edit(&text).map_err(|reason| Error::ConfigEdit {
        path: path.to_owned(),
        reason,
    })?;
    let config = Config::parse(&new).map_err(|reason| Error::ConfigEdit {
        path: path.to_owned(),
        reason,
    })?;
    if new != text || !existed {
        let dir = path.parent().expect("a file path has a folder");
        create_dir_durable(dir)?;
        write_atomic(path, new.as_bytes(), Mode::Replace)?;
    }
    Ok(config)
}

#[cfg(test)]
#[path = "config_edit_tests.rs"]
mod tests;
