//! The Settings tab's model: the rows the list shows, the words on them, and the small parsers
//! the field uses when it doubles as the value editor.
//!
//! Everything here is pure. The rows are built from the config in force, so a reload that
//! changes the config changes the rows, and a row keeps a stable id so the pick survives it.
//! What a key does with a row lives in `panel::editing`, and the file reads and writes in
//! `panel::settings_io`.

use std::path::PathBuf;

use rune::{Key, KeyEvent, Latest, Shortcut, Waker};
use sigil_acp::AgentStatus;
use sigil_agents::tracking::Status;
use sigil_core::config::{AgentProfile, PermissionPolicy, TagRule};
use sigil_core::{AgentId, AgentTool, Config, Paths, Setting, SettingKind, Tag};

use crate::panel::settings_io;

/// The longest reason the right end of the field row shows, in characters.
const REASON_LIMIT: usize = 56;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// A section's name. Not pickable.
    Label,
    /// `config.yaml` did not parse. Enter opens the file.
    ConfigError,
    /// Applied settings that wait for a restart. Not pickable.
    RestartNeeded,
    Setting(Setting),
    Agent(AgentId),
    AddAgent,
    Tracking(AgentTool),
    Tag(Tag),
    AddTag,
    OpenConfig,
    /// The `n`th choice while an agent setting is being picked.
    Choice(usize),
}

impl RowKind {
    pub fn pickable(&self) -> bool {
        !matches!(self, RowKind::Label | RowKind::RestartNeeded)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    /// A notice, drawn in orange.
    Warn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Stable across reloads and free of `/`, so it is also the element key.
    pub id: String,
    pub kind: RowKind,
    pub left: String,
    /// Right-aligned, in the dim ink.
    pub right: String,
    pub tone: Tone,
    /// How the right-hand words are drawn: a failed agent's reason is orange.
    pub right_tone: Tone,
}

impl Row {
    fn new(id: String, kind: RowKind, left: impl Into<String>, right: impl Into<String>) -> Row {
        Row {
            id,
            kind,
            left: left.into(),
            right: right.into(),
            tone: Tone::Plain,
            right_tone: Tone::Plain,
        }
    }

    fn label(name: &str) -> Row {
        Row::label_saying(name, "")
    }

    /// A section label with a dim line at its right end that says what the section is for.
    fn label_saying(name: &str, what: &str) -> Row {
        Row::new(
            format!("label-{}", id_part(&name.to_lowercase()).replace(' ', "-")),
            RowKind::Label,
            name,
            what,
        )
    }

    fn notice(id: &str, kind: RowKind, words: String) -> Row {
        Row {
            tone: Tone::Warn,
            ..Row::new(id.to_owned(), kind, words, "")
        }
    }
}

/// What an agent setting does, said above its choices.
pub fn agent_purpose(setting: Setting) -> &'static str {
    match setting {
        Setting::BriefAgent => "Writes the morning brief from your notes",
        Setting::SummaryAgent => "Sums up today's notes on the Today tab",
        Setting::BriefModel | Setting::BriefEffort => {
            "For the morning brief, when Claude writes it"
        }
        Setting::SummaryModel | Setting::SummaryEffort => {
            "For the Today summary, when Claude writes it"
        }
        _ => "",
    }
}

/// The rows while an agent setting is being picked: what it does, then the choices.
pub fn choice_rows(setting: Setting, choices: &[crate::panel::editing::Choice]) -> Vec<Row> {
    use crate::panel::editing::{Choice, choice_id};
    let mut rows = vec![Row::label_saying(setting.title(), agent_purpose(setting))];
    for (at, choice) in choices.iter().enumerate() {
        let (left, right, warn) = match choice {
            Choice::Agent {
                left, right, warn, ..
            } => (left.clone(), right.clone(), *warn),
            Choice::Value { left, right, .. } => (left.clone(), right.clone(), false),
            Choice::Off => ("None".to_owned(), "turns it off".to_owned(), false),
            Choice::Custom => (
                "Custom agent…".to_owned(),
                "any ACP agent, by its command".to_owned(),
                false,
            ),
        };
        let mut row = Row::new(choice_id(at), RowKind::Choice(at), left, right);
        if warn {
            row.right_tone = Tone::Warn;
        }
        rows.push(row);
    }
    rows
}

/// The models or efforts a Model or Effort row offers, Default first. A model typed with
/// `sigil config set` that the list lacks is kept as a choice, so picking leaves it alone.
pub fn value_choices(setting: Setting, current: &str) -> Vec<crate::panel::editing::Choice> {
    use crate::panel::editing::Choice;
    let listed: &[(&str, &str)] = match setting.kind() {
        SettingKind::Model => &[
            ("haiku", "fastest and cheapest"),
            ("sonnet", "balanced"),
            ("opus", "most capable, slowest"),
        ],
        _ => &[
            ("low", "quickest answers"),
            ("medium", "a balance"),
            ("high", "thinks longer"),
            ("xhigh", "thinks much longer"),
            ("max", "no limit on thinking"),
        ],
    };
    let mut choices = vec![Choice::Value {
        value: None,
        left: "Default".to_owned(),
        right: "Claude Code picks".to_owned(),
    }];
    if !current.is_empty() && !listed.iter().any(|(name, _)| *name == current) {
        choices.push(Choice::Value {
            value: Some(current.to_owned()),
            left: current.to_owned(),
            right: "set in config.yaml".to_owned(),
        });
    }
    choices.extend(listed.iter().map(|(name, about)| Choice::Value {
        value: Some((*name).to_owned()),
        left: capitalized(name),
        right: (*about).to_owned(),
    }));
    choices
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// What each agent's last check or run said, read off the UI thread.
pub type AgentStatuses = Vec<(AgentId, AgentStatus)>;

/// An agent's status in the few words a row has room for, and whether they are a warning.
pub fn agent_words(status: Option<&AgentStatus>) -> (String, bool) {
    match status {
        None => ("checking…".to_owned(), false),
        Some(AgentStatus::NotFound(_)) => ("not found".to_owned(), true),
        Some(AgentStatus::Untried) => ("found · not tried yet".to_owned(), false),
        Some(AgentStatus::Worked { .. }) => ("ready".to_owned(), false),
        Some(AgentStatus::Failed { reason, .. }) => (short_reason(reason), true),
    }
}

pub fn status_of<'a>(statuses: &'a AgentStatuses, id: &AgentId) -> Option<&'a AgentStatus> {
    statuses
        .iter()
        .find_map(|(known, status)| (known == id).then_some(status))
}

/// What the tracking status files said, read off the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackingRead {
    pub claude: Status,
    pub codex: Status,
    /// Codex ignores its hooks unless `config.toml` turns them on.
    pub codex_features: bool,
    /// The file each status came from, so "Can't read ..." names the right one.
    pub claude_file: String,
    pub codex_file: String,
}

impl TrackingRead {
    pub fn status(&self, tool: AgentTool) -> &Status {
        match tool {
            AgentTool::ClaudeCode => &self.claude,
            AgentTool::Codex => &self.codex,
        }
    }

    fn words(&self, tool: AgentTool) -> String {
        let file = match tool {
            AgentTool::ClaudeCode => &self.claude_file,
            AgentTool::Codex => &self.codex_file,
        };
        let mut words = status_words(self.status(tool), file);
        if tool == AgentTool::Codex && !self.codex_features {
            words.push_str(" · enable hooks in config.toml");
        }
        words
    }
}

pub fn status_words(status: &Status, file: &str) -> String {
    match status {
        Status::Installed => "Installed".to_owned(),
        Status::NotInstalled => "Not installed".to_owned(),
        Status::Partial { .. } => "Partly installed".to_owned(),
        Status::OtherBinary { .. } => "Points at an old Sigil".to_owned(),
        Status::Unreadable(_) => format!("Can't read {file}"),
    }
}

pub fn tool_name(tool: AgentTool) -> &'static str {
    match tool {
        AgentTool::ClaudeCode => "Claude Code",
        AgentTool::Codex => "Codex",
    }
}

pub fn policy_words(policy: PermissionPolicy) -> &'static str {
    match policy {
        PermissionPolicy::NotesOnly => "notes only",
        PermissionPolicy::NotesAndCwd => "notes and cwd",
    }
}

/// The next policy Enter cycles to.
pub fn next_policy(policy: PermissionPolicy) -> PermissionPolicy {
    match policy {
        PermissionPolicy::NotesAndCwd => PermissionPolicy::NotesOnly,
        PermissionPolicy::NotesOnly => PermissionPolicy::NotesAndCwd,
    }
}

/// A setting's value as the row shows it.
pub fn format_value(setting: Setting, config: &Config) -> String {
    let raw = setting.get(config);
    match setting.kind() {
        SettingKind::Bool => if raw == "true" { "On" } else { "Off" }.to_owned(),
        SettingKind::Model | SettingKind::Effort if raw.is_empty() => "Default".to_owned(),
        SettingKind::Model | SettingKind::Effort => capitalized(&raw),
        _ if raw.is_empty() => "Not set".to_owned(),
        SettingKind::Minutes => format!("{raw} min"),
        SettingKind::Seconds => format!("{raw} s"),
        SettingKind::Hours => format!("{raw} h"),
        _ => raw,
    }
}

/// An element key is a path, so a `/` inside a tag would split it.
fn id_part(text: &str) -> String {
    text.replace('/', "\u{2215}")
}

fn tracking_id(tool: AgentTool) -> String {
    format!("track-{}", tool.as_str())
}

/// The rows in the order the list shows them. Notices come first, and only when there is
/// something to say.
pub fn rows(
    config: &Config,
    error: Option<&str>,
    restart_needed: &[&str],
    tracking: Option<&TrackingRead>,
    agents: &AgentStatuses,
) -> Vec<Row> {
    let mut rows = Vec::new();
    if let Some(error) = error {
        let first = error.lines().next().unwrap_or_default().trim();
        rows.push(Row::notice(
            "notice-error",
            RowKind::ConfigError,
            format!("config.yaml has an error: {first}"),
        ));
    }
    if !restart_needed.is_empty() {
        rows.push(Row::notice(
            "notice-restart",
            RowKind::RestartNeeded,
            format!("Restart Sigil to apply: {}", restart_needed.join(", ")),
        ));
    }
    rows.push(Row::label("General"));
    for setting in Setting::ALL {
        rows.push(Row::new(
            format!("setting-{}", setting.key()),
            RowKind::Setting(setting),
            setting.title(),
            format_value(setting, config),
        ));
    }
    rows.push(Row::label_saying(
        "Agents",
        "ACP agents that write the Brief and the Summary",
    ));
    for agent in config.known_agents() {
        let (words, warn) = agent_words(status_of(agents, agent.id()));
        let what = match agent.about() {
            Some(about) => about.to_owned(),
            None => format!(
                "{} · {}",
                agent.profile().command.display(),
                policy_words(agent.profile().policy)
            ),
        };
        let mut row = Row::new(
            format!("agent-{}", agent.id()),
            RowKind::Agent(agent.id().clone()),
            agent.label(),
            format!("{what} · {words}"),
        );
        if warn {
            row.right_tone = Tone::Warn;
        }
        rows.push(row);
    }
    rows.push(Row::new(
        "add-agent".to_owned(),
        RowKind::AddAgent,
        "Custom agent…",
        "",
    ));
    rows.push(Row::label_saying(
        "Tracking",
        "Lists Claude Code and Codex sessions on the Agents tab",
    ));
    for tool in [AgentTool::ClaudeCode, AgentTool::Codex] {
        let words = tracking.map_or_else(|| "Checking…".to_owned(), |read| read.words(tool));
        rows.push(Row::new(
            tracking_id(tool),
            RowKind::Tracking(tool),
            tool_name(tool),
            words,
        ));
    }
    rows.push(Row::label_saying(
        "Tags",
        "Words that tag a note as you type",
    ));
    for rule in &config.hint.tags {
        rows.push(Row::new(
            format!("tag-{}", id_part(&rule.tag.to_string())),
            RowKind::Tag(rule.tag.clone()),
            format!("#{}", rule.tag),
            rule.any_of.join(", "),
        ));
    }
    rows.push(Row::new(
        "add-tag".to_owned(),
        RowKind::AddTag,
        "Add tag rule…",
        "",
    ));
    rows.push(Row::new(
        "open-config".to_owned(),
        RowKind::OpenConfig,
        "Open config.yaml",
        "",
    ));
    rows
}

/// What one background read of the Settings tab found.
#[derive(Clone, Debug, PartialEq)]
pub struct Reads {
    pub tracking: TrackingRead,
    pub agents: AgentStatuses,
}

/// The tab's own state: the pick, kept by row id, and what the tracking files and the agents'
/// records said.
#[derive(Default)]
pub struct SettingsTab {
    pub picked: Option<String>,
    pub tracking: Option<TrackingRead>,
    /// Empty until the first read lands, so a row says "checking…".
    pub agent_status: AgentStatuses,
    latest: Latest<Reads>,
    /// What the worker reads statuses against: where the records are and which agents exist.
    source: Option<(Paths, Config)>,
}

impl SettingsTab {
    pub fn set_waker(&self, waker: Waker) {
        self.latest.set_waker(waker);
    }

    pub fn attach(&mut self, paths: Paths, config: Config) {
        self.source = Some((paths, config));
    }

    /// The config in force, for the next read.
    pub fn set_config(&mut self, config: Config) {
        if let Some((_, held)) = &mut self.source {
            *held = config;
        }
    }

    /// Reads the tracking files and every known agent's status off the UI thread, because a
    /// status may search the login shell's PATH. A newer request supersedes this one.
    pub fn request(&self) {
        let source = self.source.clone();
        self.latest.request(source, |source| Reads {
            tracking: settings_io::read_tracking(),
            agents: source
                .map(|(paths, config)| settings_io::read_agents(&paths, &config))
                .unwrap_or_default(),
        });
    }

    /// Takes the newest read. Whether the view changed.
    pub fn take(&mut self) -> bool {
        let Some(read) = self.latest.take() else {
            return false;
        };
        let changed =
            self.tracking.as_ref() != Some(&read.tracking) || self.agent_status != read.agents;
        self.tracking = Some(read.tracking);
        self.agent_status = read.agents;
        changed
    }

    /// Where the pick sits in `rows`, or `None` when nothing is picked or the row is gone.
    pub fn picked_index(&self, rows: &[Row]) -> Option<usize> {
        let id = self.picked.as_deref()?;
        rows.iter().position(|row| row.id == id)
    }

    pub fn picked_row<'a>(&self, rows: &'a [Row]) -> Option<&'a Row> {
        self.picked_index(rows).map(|at| &rows[at])
    }

    /// Moves the pick one pickable row, wrapping at both ends and stepping over the labels.
    /// Down from nothing picks the first row and Up from nothing the last. Returns the id to
    /// reveal.
    pub fn pick(&mut self, rows: &[Row], backwards: bool) -> Option<String> {
        let pickable: Vec<usize> = (0..rows.len())
            .filter(|at| rows[*at].kind.pickable())
            .collect();
        if pickable.is_empty() {
            return None;
        }
        let at = self
            .picked_index(rows)
            .and_then(|at| pickable.iter().position(|p| *p == at));
        let next = match (at, backwards) {
            (None, false) => 0,
            (None, true) => pickable.len() - 1,
            (Some(at), false) => (at + 1) % pickable.len(),
            (Some(at), true) => (at + pickable.len() - 1) % pickable.len(),
        };
        let id = rows[pickable[next]].id.clone();
        self.picked = Some(id.clone());
        Some(id)
    }

    /// After a write changed the rows: a pick whose row is gone moves to the row now at its old
    /// place, so removing a rule leaves the pick beside it.
    pub fn settle(&mut self, before: &[Row], after: &[Row]) {
        if self.picked_index(after).is_some() {
            return;
        }
        let Some(old) = self.picked_index(before) else {
            self.picked = None;
            return;
        };
        let near = (old..after.len())
            .chain((0..old.min(after.len())).rev())
            .find(|at| after[*at].kind.pickable());
        self.picked = near.map(|at| after[at].id.clone());
    }
}

/// Splits `text` on whitespace. A double quote keeps the spaces inside it, so
/// `claude "my agent"` is two words. An unclosed quote is an error.
pub fn split_words(text: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if quoted {
        return Err("a quote is not closed".to_owned());
    }
    if started {
        words.push(word);
    }
    Ok(words)
}

/// `command [args…]`, with the default policy. The id is the command's file name as a slug, and
/// `-2`, `-3`… when `taken` says that id is already an agent.
pub fn parse_custom_agent(
    text: &str,
    taken: impl Fn(&str) -> bool,
) -> Result<AgentProfile, String> {
    let mut words = split_words(text)?.into_iter();
    let Some(command) = words.next() else {
        return Err("give the agent's command: command [args…]".to_owned());
    };
    let command = PathBuf::from(command);
    let base = slug_of(&command);
    let mut id = base.clone();
    let mut n = 2;
    while taken(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    Ok(AgentProfile {
        id: id.parse()?,
        command,
        args: words.collect(),
        env: Default::default(),
        policy: PermissionPolicy::default(),
    })
}

/// A command's file name as an agent id: lowercase letters and digits, joined by single dashes.
fn slug_of(command: &std::path::Path) -> String {
    let name = command
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut slug = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() { "agent" } else { slug }.to_owned()
}

/// `tag word [word…]`. Commas between the words are allowed, so a rule can be typed the way
/// its row reads.
pub fn parse_tag_rule(text: &str) -> Result<TagRule, String> {
    let mut words = split_words(text)?.into_iter();
    let Some(tag) = words.next() else {
        return Err("give a tag and its words: tag word [word…]".to_owned());
    };
    let any_of: Vec<String> = words
        .map(|word| word.trim_matches(',').to_owned())
        .filter(|word| !word.is_empty())
        .collect();
    if any_of.is_empty() {
        return Err("give at least one word for the tag".to_owned());
    }
    Ok(TagRule {
        any_of,
        tag: tag.parse()?,
    })
}

/// A reason cut to one line that fits the right end of the field row.
pub fn short_reason(reason: &str) -> String {
    let line = reason.lines().next().unwrap_or_default().trim();
    if line.chars().count() <= REASON_LIMIT {
        return line.to_owned();
    }
    let cut: String = line.chars().take(REASON_LIMIT - 1).collect();
    format!("{}…", cut.trim_end())
}

/// What a key press records as a chord, or `None` while it is not one yet. A chord needs ⌘, ⌃
/// or ⌥, or is F1 to F24, so a plain key never takes a key from typing. The text is what
/// `config.yaml` stores, and parses as a `rune::Shortcut`.
pub fn chord_from_key(event: &KeyEvent) -> Option<String> {
    let mods = event.mods;
    let name = match &event.key {
        Key::Function(n) => format!("f{n}"),
        _ if !(mods.cmd || mods.ctrl || mods.alt) => return None,
        Key::Command(' ') => "space".to_owned(),
        Key::Command(c) => c.to_string(),
        // Option types another character on a Mac, so only a plain ASCII one names its key.
        Key::Text(t) if t == " " => "space".to_owned(),
        Key::Text(t) if t.len() == 1 && t.chars().all(|c| c.is_ascii_alphanumeric()) => {
            t.to_ascii_lowercase()
        }
        Key::Enter => "enter".to_owned(),
        Key::Tab => "tab".to_owned(),
        Key::Backspace => "backspace".to_owned(),
        Key::Delete => "delete".to_owned(),
        Key::Left => "left".to_owned(),
        Key::Right => "right".to_owned(),
        Key::Up => "up".to_owned(),
        Key::Down => "down".to_owned(),
        Key::Home => "home".to_owned(),
        Key::End => "end".to_owned(),
        Key::PageUp => "pageup".to_owned(),
        Key::PageDown => "pagedown".to_owned(),
        _ => return None,
    };
    let mut chord = String::new();
    if mods.cmd {
        chord.push_str("cmd+");
    }
    // Off macOS Rune sets `cmd` with ⌃, and the pair must not read as two modifiers.
    if mods.ctrl && (cfg!(target_os = "macos") || !mods.cmd) {
        chord.push_str("ctrl+");
    }
    if mods.alt {
        chord.push_str("alt+");
    }
    if mods.shift {
        chord.push_str("shift+");
    }
    chord.push_str(&name);
    Some(chord)
}

/// Checks a recorded chord the way the hotkey is registered. The reason is Rune's own words.
pub fn validate_chord(chord: &str) -> Result<(), String> {
    let shortcut: Shortcut = chord.parse().map_err(|error| format!("{error}"))?;
    shortcut
        .require_modifier()
        .map_err(|error| format!("{error}"))
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
