//! Comment-preserving edits of hook files.
//!
//! A hook file is hand-written YAML, so every change goes through [`sigil_core::yaml_edit`]'s
//! line editor and nothing is re-serialized. Each typed edit is then checked the way
//! `sigil_core::config_edit` checks settings: the new text is parsed again and must equal the old
//! [`Hook`] with exactly the intended change, or the edit is an `Err` and nothing is written.
//!
//! The text functions are pure. [`apply`] reads a file, runs one of them and writes the result
//! atomically; [`create`] writes a new file from [`new_hook`].

use std::fmt;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use jiff::SignedDuration;
use jiff::civil::Time;
pub use jiff::civil::Weekday;
use sigil_core::writer::{Mode, create_dir_durable, write_atomic};
use sigil_core::yaml_edit::{quote_scalar, remove_key, replace_value, set_scalar};
use sigil_core::{AgentId, HookId};

use crate::MissedPolicy;
use crate::hook::{Action, Hook, MAX_HOOK_BYTES, Trigger, file_for_id, parse, read_hook_file};
use crate::schedule::{DAYS, Schedule, WeekdaySet};

/// Why an edit did not happen. Nothing is written in any case.
#[derive(Debug)]
pub enum EditError {
    /// The file could not be read or does not parse, so it is left alone.
    Invalid {
        path: PathBuf,
        reason: String,
    },
    /// The edit was refused, or would have changed more than it should.
    Refused {
        path: PathBuf,
        reason: String,
    },
    /// `create` found a hook with this id already.
    Exists(PathBuf),
    Write(sigil_core::Error),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EditError::Invalid { path, reason } | EditError::Refused { path, reason } => {
                write!(f, "{}: {reason}", path.display())
            }
            EditError::Exists(path) => write!(f, "{} already exists", path.display()),
            EditError::Write(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for EditError {}

/// Reads `path` like the loader does (regular files only, at most `MAX_HOOK_BYTES`), runs `edit`
/// on its text, checks the result parses and writes it atomically. A file that does not parse is
/// an `Invalid` error and is never rewritten, and text the edit leaves unchanged is not written.
/// A symlinked hook file is edited through the link, so the link survives.
pub fn apply(
    path: &Path,
    edit: impl FnOnce(&str) -> Result<String, String>,
) -> Result<Hook, EditError> {
    let invalid = |reason: String| EditError::Invalid {
        path: path.to_owned(),
        reason,
    };
    let refused = |reason: String| EditError::Refused {
        path: path.to_owned(),
        reason,
    };
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let id: HookId = stem
        .parse()
        .map_err(|e| invalid(format!("the file name {e}")))?;
    let text = read_hook_file(path).map_err(invalid)?;
    parse(id.clone(), &text).map_err(invalid)?;
    let new = edit(&text).map_err(refused)?;
    if new.len() as u64 > MAX_HOOK_BYTES {
        return Err(refused(format!(
            "the result would be larger than {MAX_HOOK_BYTES} bytes"
        )));
    }
    let hook = parse(id, &new).map_err(refused)?;
    if new != text {
        let target = std::fs::canonicalize(path).map_err(|source| {
            EditError::Write(sigil_core::Error::Io {
                path: path.to_owned(),
                source,
            })
        })?;
        write_atomic(&target, new.as_bytes(), Mode::Replace).map_err(EditError::Write)?;
    }
    Ok(hook)
}

fn parse_text(text: &str) -> Result<Hook, String> {
    parse("hook".parse().expect("hook is a valid id"), text)
}

/// Accepts `new` only when it parses to `old` with `change` applied and nothing else.
fn verified(old: &Hook, new: String, change: impl FnOnce(&mut Hook)) -> Result<String, String> {
    let mut want = old.clone();
    change(&mut want);
    let got = parse_text(&new)
        .map_err(|e| format!("the edit would leave a hook that does not parse: {e}"))?;
    if got != want {
        return Err("the edit would change more than it should, so nothing was written".into());
    }
    Ok(new)
}

fn schedule_of(hook: &Hook) -> Result<Schedule, String> {
    match hook.trigger {
        Trigger::Schedule(schedule) => Ok(schedule),
        Trigger::Manual => Err(
            "the hook is manual, so it has no schedule; switch its trigger to a schedule first"
                .into(),
        ),
    }
}

/// Turns the hook on or off. `enabled` defaults to true, so enabling a file without the key
/// changes nothing. Disabling inserts `enabled: false` on the line after `title`.
pub fn set_enabled(text: &str, enabled: bool) -> Result<String, String> {
    let old = parse_text(text)?;
    if old.enabled == enabled {
        return Ok(text.to_owned());
    }
    let mut new = set_scalar(text, &["enabled"], if enabled { "true" } else { "false" })?;
    if new.lines().count() == text.lines().count() + 1 {
        new = move_after_title(&new);
    }
    verified(&old, new, |hook| hook.enabled = enabled)
}

/// `set_scalar` appends a missing top-level key at the end of the file. When that line is the
/// new `enabled`, move it below `title`, where a reader looks for it. Any shape that is not a
/// plain one-line title keeps the line at the end.
fn move_after_title(text: &str) -> String {
    let mut lines: Vec<&str> = text.lines().collect();
    let Some(added) = lines.pop().filter(|l| l.starts_with("enabled:")) else {
        return text.to_owned();
    };
    let Some(title) = lines.iter().position(|l| l.starts_with("title:")) else {
        return text.to_owned();
    };
    let value = lines[title]["title:".len()..].trim_start();
    if value.starts_with(['|', '>', '&', '*', '!']) {
        return text.to_owned();
    }
    let mut at = title + 1;
    while lines.get(at).is_some_and(|l| {
        l.starts_with(' ') && !l.trim().is_empty() && !l.trim_start().starts_with('#')
    }) {
        at += 1;
    }
    lines.insert(at, added);
    lines.join("\n") + "\n"
}

pub fn set_title(text: &str, title: &str) -> Result<String, String> {
    let old = parse_text(text)?;
    let title = title.trim();
    if title.is_empty() {
        return Err("the title is empty".into());
    }
    if title.chars().any(char::is_control) {
        return Err("the title must be one line of plain text".into());
    }
    if old.title == title {
        return Ok(text.to_owned());
    }
    let new = set_scalar(text, &["title"], &quote_scalar(title))?;
    verified(&old, new, |hook| hook.title = title.to_owned())
}

/// Parses `H:MM` or `HH:MM`, 24-hour.
fn parse_time(at: &str) -> Result<Time, String> {
    let bad = || format!("{at:?} is not a time of day such as 08:30");
    let (h, m) = at.trim().split_once(':').ok_or_else(bad)?;
    let digits = |s: &str, len: std::ops::RangeInclusive<usize>| {
        len.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
    };
    if !digits(h, 1..=2) || !digits(m, 2..=2) {
        return Err(bad());
    }
    let (h, m): (i8, i8) = (h.parse().map_err(|_| bad())?, m.parse().map_err(|_| bad())?);
    Time::new(h, m, 0, 0).map_err(|_| bad())
}

fn clock(time: Time) -> String {
    time.strftime("%H:%M").to_string()
}

/// Sets `trigger.schedule.at`. Only valid on a scheduled hook.
pub fn set_schedule_at(text: &str, at: &str) -> Result<String, String> {
    let old = parse_text(text)?;
    let schedule = schedule_of(&old)?;
    let time = parse_time(at)?;
    if schedule.at == time {
        return Ok(text.to_owned());
    }
    let new = set_scalar(
        text,
        &["trigger", "schedule", "at"],
        &quote_scalar(&clock(time)),
    )?;
    verified(&old, new, |hook| {
        if let Trigger::Schedule(s) = &mut hook.trigger {
            s.at = time;
        }
    })
}

/// The `[mon, tue]` flow list for a set, or `None` for every day, which a file says by leaving
/// `weekdays` out.
fn weekdays_value(days: WeekdaySet) -> Option<String> {
    if days == WeekdaySet::all() {
        return None;
    }
    let names: Vec<&str> = DAYS
        .iter()
        .filter(|(day, _)| days.contains(*day))
        .map(|(_, name)| *name)
        .collect();
    Some(format!("[{}]", names.join(", ")))
}

fn weekday_set(days: &[Weekday]) -> Result<WeekdaySet, String> {
    if days.is_empty() {
        return Err("weekdays is empty, so the hook never runs; choose every day instead".into());
    }
    Ok(WeekdaySet::of(days.iter().copied()))
}

/// Sets `trigger.schedule.weekdays` as a flow list in week order. All seven days remove the
/// key, which means every day. Only valid on a scheduled hook.
pub fn set_schedule_weekdays(text: &str, days: &[Weekday]) -> Result<String, String> {
    let old = parse_text(text)?;
    let schedule = schedule_of(&old)?;
    let set = weekday_set(days)?;
    if schedule.weekdays == set {
        return Ok(text.to_owned());
    }
    let path = ["trigger", "schedule", "weekdays"];
    let new = match weekdays_value(set) {
        Some(list) => replace_value(text, &path, &list)?,
        None => remove_key(text, &path)?,
    };
    verified(&old, new, |hook| {
        if let Trigger::Schedule(s) = &mut hook.trigger {
            s.weekdays = set;
        }
    })
}

/// Makes the hook manual. Comments inside the old trigger block go with it.
pub fn set_trigger_manual(text: &str) -> Result<String, String> {
    let old = parse_text(text)?;
    if old.trigger == Trigger::Manual {
        return Ok(text.to_owned());
    }
    let new = replace_value(text, &["trigger"], "manual")?;
    verified(&old, new, |hook| hook.trigger = Trigger::Manual)
}

/// Makes the hook run on a schedule. A hook that is already scheduled keeps its comments, because
/// only `at` and `weekdays` change.
pub fn set_trigger_schedule(text: &str, days: &[Weekday], at: &str) -> Result<String, String> {
    let old = parse_text(text)?;
    let set = weekday_set(days)?;
    let time = parse_time(at)?;
    if matches!(old.trigger, Trigger::Schedule(_)) {
        let text = set_schedule_at(text, at)?;
        return set_schedule_weekdays(&text, days);
    }
    let mut block = String::from("schedule:\n");
    if let Some(list) = weekdays_value(set) {
        block.push_str(&format!("  weekdays: {list}\n"));
    }
    block.push_str(&format!("  at: {}", quote_scalar(&clock(time))));
    let new = replace_value(text, &["trigger"], &block)?;
    verified(&old, new, |hook| {
        hook.trigger = Trigger::Schedule(Schedule {
            weekdays: set,
            at: time,
        });
    })
}

/// Sets `agent` on the hook's only `run_agent` step.
///
/// `yaml_edit` addresses mappings, not list items, so this finds the step's lines itself and
/// hands the step body, shifted to column 0, to `set_scalar`. Only the line that changes is
/// written back. A step written in flow style (`- run_agent: {agent: x}`) is refused.
pub fn set_agent(text: &str, agent: &AgentId) -> Result<String, String> {
    let old = parse_text(text)?;
    let agents = old
        .steps
        .iter()
        .filter(|step| matches!(step, Action::RunAgent { .. }))
        .count();
    match agents {
        0 => return Err("the hook has no run_agent step".into()),
        1 => {}
        n => {
            return Err(format!(
                "the hook has {n} run_agent steps; edit the file to choose which"
            ));
        }
    }
    if old
        .steps
        .iter()
        .any(|step| matches!(step, Action::RunAgent { agent: a, .. } if a == agent))
    {
        return Ok(text.to_owned());
    }
    let new = set_step_agent(text, agent)?;
    verified(&old, new, |hook| {
        for step in &mut hook.steps {
            if let Action::RunAgent { agent: a, .. } = step {
                *a = agent.clone();
            }
        }
    })
}

/// The indentation of a line with content, or `None` for blank and comment-only lines.
fn indent(line: &str) -> Option<usize> {
    let t = line.trim_start();
    (!t.is_empty() && !t.starts_with('#')).then(|| line.len() - t.len())
}

fn set_step_agent(text: &str, agent: &AgentId) -> Result<String, String> {
    const SHAPE: &str = "its run_agent step is written in a style that cannot be edited here";
    if text.contains('\r') {
        return Err("carriage returns are not supported".into());
    }
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let steps = lines
        .iter()
        .position(|l| l.starts_with("steps:"))
        .ok_or(SHAPE)?;
    let block_end = (steps + 1..lines.len())
        .find(|&j| indent(&lines[j]) == Some(0) && !lines[j].starts_with('-'))
        .unwrap_or(lines.len());
    let headers: Vec<usize> = (steps + 1..block_end)
        .filter(|&j| lines[j].trim_start().starts_with("- run_agent:"))
        .collect();
    let [header] = headers[..] else {
        return Err(SHAPE.into());
    };
    let dash = indent(&lines[header]).ok_or(SHAPE)?;
    let after = lines[header].trim_start()["- run_agent:".len()..].trim();
    if !after.is_empty() && !after.starts_with('#') {
        return Err(SHAPE.into());
    }
    let mut last = header;
    for (j, line) in lines.iter().enumerate().take(block_end).skip(header + 1) {
        match indent(line) {
            None => {}
            Some(i) if i <= dash => break,
            Some(_) => last = j,
        }
    }
    let body = header + 1..last + 1;
    let child = lines
        .get(body.clone())
        .and_then(|b| b.iter().find_map(|l| indent(l)))
        .ok_or(SHAPE)?;
    let mut sub = Vec::new();
    for line in &lines[body.clone()] {
        let strip = match indent(line) {
            Some(i) if i < child => return Err(SHAPE.into()),
            Some(_) => child,
            None => child.min(line.len() - line.trim_start_matches(' ').len()),
        };
        sub.push(line[strip..].to_owned());
    }
    let edited = set_scalar(
        &(sub.join("\n") + "\n"),
        &["agent"],
        &quote_scalar(agent.as_str()),
    )
    .map_err(|e| format!("the run_agent step: {e}"))?;
    let edited: Vec<&str> = edited.lines().collect();
    if edited.len() != sub.len() {
        return Err(SHAPE.into());
    }
    let pad = " ".repeat(child);
    for (n, (was, now)) in sub.iter().zip(&edited).enumerate() {
        if was != now {
            lines[header + 1 + n] = format!("{pad}{now}");
        }
    }
    Ok(lines.join("\n"))
}

fn duration_text(d: Duration) -> Result<String, String> {
    let signed = SignedDuration::try_from(d).map_err(|e| e.to_string())?;
    Ok(format!("{signed:#}"))
}

/// Sets `missed`: `missed: skip`, or `catch_up_within: <duration>` under it, which is how the
/// loader reads the two variants.
pub fn set_missed(text: &str, missed: MissedPolicy) -> Result<String, String> {
    let old = parse_text(text)?;
    if old.missed == missed {
        return Ok(text.to_owned());
    }
    let value = match missed {
        MissedPolicy::Skip => "skip".to_owned(),
        MissedPolicy::CatchUpWithin(d) => {
            format!("catch_up_within: {}\n", quote_scalar(&duration_text(d)?))
        }
    };
    let new = replace_value(text, &["missed"], &value)?;
    verified(&old, new, |hook| hook.missed = missed)
}

/// An editable part of a hook, as the Hooks tab and `sigil hooks set` name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Enabled,
    Title,
    At,
    Weekdays,
    Agent,
    Missed,
}

impl Field {
    /// The label a UI shows.
    pub fn title(self) -> &'static str {
        match self {
            Field::Enabled => "Enabled",
            Field::Title => "Title",
            Field::At => "Time of day",
            Field::Weekdays => "Days",
            Field::Agent => "Agent",
            Field::Missed => "If missed",
        }
    }

    /// The short name `sigil hooks set` takes.
    pub fn name(self) -> &'static str {
        match self {
            Field::Enabled => "enabled",
            Field::Title => "title",
            Field::At => "at",
            Field::Weekdays => "weekdays",
            Field::Agent => "agent",
            Field::Missed => "missed",
        }
    }
}

impl FromStr for Field {
    type Err = String;

    fn from_str(s: &str) -> Result<Field, String> {
        const ALL: [Field; 6] = [
            Field::Enabled,
            Field::Title,
            Field::At,
            Field::Weekdays,
            Field::Agent,
            Field::Missed,
        ];
        let name = s.trim().to_ascii_lowercase();
        ALL.into_iter().find(|f| f.name() == name).ok_or_else(|| {
            let names: Vec<&str> = ALL.iter().map(|f| f.name()).collect();
            format!(
                "{s:?} is not a hook field; choose one of {}",
                names.join(", ")
            )
        })
    }
}

/// The fields that apply to this hook with their current values, in display order. The
/// schedule fields need a scheduled hook, and `agent` needs exactly one `run_agent` step.
pub fn fields(hook: &Hook) -> Vec<(Field, String)> {
    let mut out = vec![
        (Field::Enabled, hook.enabled.to_string()),
        (Field::Title, hook.title.clone()),
    ];
    if let Trigger::Schedule(schedule) = &hook.trigger {
        out.push((Field::At, clock(schedule.at)));
        out.push((Field::Weekdays, schedule.weekdays.to_string()));
    }
    let mut agents = hook.steps.iter().filter_map(|step| match step {
        Action::RunAgent { agent, .. } => Some(agent),
        _ => None,
    });
    if let (Some(agent), None) = (agents.next(), agents.next()) {
        out.push((Field::Agent, agent.to_string()));
    }
    if matches!(hook.trigger, Trigger::Schedule(_)) {
        let missed = match hook.missed {
            MissedPolicy::Skip => "skip".to_owned(),
            MissedPolicy::CatchUpWithin(d) => duration_text(d).unwrap_or_else(|_| "?".into()),
        };
        out.push((Field::Missed, missed));
    }
    out
}

/// Sets one field from the text a person typed. Booleans read `true/false/on/off/yes/no`,
/// weekdays `mon,tue,wed`, `weekdays`, `weekends` or `daily`, and `missed` is `skip` or a duration
/// such as `12h`.
pub fn set_field(text: &str, field: Field, value: &str) -> Result<String, String> {
    let value = value.trim();
    match field {
        Field::Enabled => set_enabled(text, parse_bool(value)?),
        Field::Title => set_title(text, value),
        Field::At => set_schedule_at(text, value),
        Field::Weekdays => set_schedule_weekdays(text, &parse_weekdays(value)?),
        Field::Agent => set_agent(text, &value.parse::<AgentId>()?),
        Field::Missed => {
            let hook = parse_text(text)?;
            schedule_of(&hook)?;
            set_missed(text, parse_missed(value)?)
        }
    }
}

fn parse_bool(s: &str) -> Result<bool, String> {
    match s.to_ascii_lowercase().as_str() {
        "true" | "on" | "yes" => Ok(true),
        "false" | "off" | "no" => Ok(false),
        _ => Err(format!("{s:?} is not true or false")),
    }
}

fn parse_weekdays(s: &str) -> Result<Vec<Weekday>, String> {
    match s.to_ascii_lowercase().as_str() {
        "daily" | "every day" | "everyday" | "all" => {
            return Ok(DAYS.iter().map(|(day, _)| *day).collect());
        }
        "weekdays" => return Ok(DAYS[..5].iter().map(|(day, _)| *day).collect()),
        "weekends" => return Ok(DAYS[5..].iter().map(|(day, _)| *day).collect()),
        _ => {}
    }
    s.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|name| !name.is_empty())
        .map(|name| {
            let name = name.to_ascii_lowercase();
            DAYS.iter()
                .find(|(day, short)| {
                    name == *short || name == format!("{day:?}").to_ascii_lowercase()
                })
                .map(|(day, _)| *day)
                .ok_or_else(|| format!("{name:?} is not a weekday, such as mon or monday"))
        })
        .collect()
}

fn parse_missed(s: &str) -> Result<MissedPolicy, String> {
    if s.eq_ignore_ascii_case("skip") {
        return Ok(MissedPolicy::Skip);
    }
    let signed: SignedDuration = s
        .parse()
        .map_err(|e| format!("{s:?} is neither skip nor a duration such as 12h: {e}"))?;
    Duration::try_from(signed)
        .map(MissedPolicy::CatchUpWithin)
        .map_err(|_| format!("{s:?} is negative"))
}

/// The kinds of hook `new_hook` can start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    /// Runs when started by hand and shows a notification.
    Manual,
    /// Runs on weekday mornings and shows a notification.
    Scheduled,
    /// Asks an agent a question on weekday mornings and saves the reply as a note.
    Agent,
}

const MANUAL: &str = "\
# A manual hook: it runs only when you start it.
# New hooks are created disabled. Set `enabled: true` when you want it to run.
title: @TITLE@
enabled: false
trigger: manual
steps:
  # Each step is one action. `notify` shows a notification.
  - notify:
      title: \"{{hook}} ran at {{time}}\"
";

const SCHEDULED: &str = "\
# A scheduled hook: it runs at `at` on the listed days.
# New hooks are created disabled. Set `enabled: true` when you want it to run.
title: @TITLE@
enabled: false
trigger:
  schedule:
    # Leave `weekdays` out to run every day.
    weekdays: [mon, tue, wed, thu, fri]
    # Local time, 24-hour.
    at: \"09:00\"
# If the Mac was asleep at that time: `skip`, or catch up when less than this late.
missed:
  catch_up_within: 12h
steps:
  # Each step is one action. `notify` shows a notification.
  - notify:
      title: \"{{hook}} ran at {{time}}\"
";

const AGENT: &str = "\
# Asks an agent to answer a prompt on weekday mornings and saves the reply as a note.
# New hooks are created disabled. Set `enabled: true` when you want it to run.
title: @TITLE@
enabled: false
trigger:
  schedule:
    # Leave `weekdays` out to run every day.
    weekdays: [mon, tue, wed, thu, fri]
    # Local time, 24-hour.
    at: \"08:30\"
# If the Mac was asleep at that time: `skip`, or catch up when less than this late.
missed:
  catch_up_within: 12h
steps:
  # The agent reads prompts/@SLUG@.md (create it) and its reply is {{agent.reply}} below.
  - run_agent:
      agent: claude
      prompt: @SLUG@.md
  # The note goes under your notes folder. Dates expand when the step runs.
  - save_note:
      path: @SLUG@/{{date}}.md
      kind: hook_output
      template: \"{{agent.reply}}\"
";

/// The text of a new hook file: valid, commented and disabled.
pub fn new_hook(title: &str, kind: Template) -> String {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = if title.chars().any(char::is_control) || title.is_empty() {
        "New hook".to_owned()
    } else {
        title
    };
    let slug = slug(&title).map_or_else(|_| "hook".to_owned(), |id| id.to_string());
    match kind {
        Template::Manual => MANUAL,
        Template::Scheduled => SCHEDULED,
        Template::Agent => AGENT,
    }
    .replace("@SLUG@", &slug)
    .replace("@TITLE@", &quote_scalar(&title))
}

/// A file id for a title: lowercase ASCII letters and digits with single dashes between words,
/// at most 48 characters. Other characters, accented letters included, count as separators, so a
/// title with nothing ASCII in it has no id and the caller must ask for one.
pub fn slug(title: &str) -> Result<HookId, String> {
    let mut id = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c.to_ascii_lowercase());
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    id.truncate(48);
    let id = id.trim_end_matches('-');
    if id.is_empty() {
        return Err(format!(
            "{title:?} has no letters or digits to make a hook id from; choose an id"
        ));
    }
    id.parse()
}

/// Writes `hooks/<slug>.yaml` from a template, creating the folder if needed. An existing hook
/// with that id, whatever its contents, is never replaced.
pub fn create(hooks_dir: &Path, title: &str, kind: Template) -> Result<PathBuf, EditError> {
    let id = slug(title).map_err(|reason| EditError::Refused {
        path: hooks_dir.to_owned(),
        reason,
    })?;
    let existing = file_for_id(hooks_dir, &id).map_err(|source| {
        EditError::Write(sigil_core::Error::Io {
            path: hooks_dir.to_owned(),
            source,
        })
    })?;
    if std::fs::symlink_metadata(&existing).is_ok() {
        return Err(EditError::Exists(existing));
    }
    let path = hooks_dir.join(format!("{id}.yaml"));
    create_dir_durable(hooks_dir).map_err(EditError::Write)?;
    match write_atomic(&path, new_hook(title, kind).as_bytes(), Mode::CreateNew) {
        Ok(()) => Ok(path),
        Err(sigil_core::Error::Io { source, .. }) if source.kind() == ErrorKind::AlreadyExists => {
            Err(EditError::Exists(path))
        }
        Err(error) => Err(EditError::Write(error)),
    }
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
