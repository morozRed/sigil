//! `sigil hooks enable`, `disable`, `new`, `show` and `set`: the comment-preserving edits of
//! `sigil_hooks::edit`, as commands. Included by `hooks.rs`.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::ValueEnum;
use sigil_core::{AgentId, Config, HookId, Paths};
use sigil_hooks::edit::{self, EditError, Field, Template};
use sigil_hooks::{Action, Hook, Trigger, hook};

use super::{fail, sync_quiet};
use crate::app::Bundle;

/// The `--template` choices of `sigil hooks new`.
#[derive(Clone, Copy, ValueEnum)]
pub enum TemplateArg {
    Manual,
    Scheduled,
    Agent,
}

/// What a person is told before a hook starts sending note text to an agent's provider.
pub fn provider_warning(subject: &str, data: &str, agent: &AgentId) -> String {
    format!("{subject} sends {data} to {agent}'s provider.")
}

/// The hook's file, or the exit code to return when there is none.
fn file_of(paths: &Paths, id: &str) -> Result<PathBuf, ExitCode> {
    let id = id.parse::<HookId>().map_err(|error| {
        eprintln!("sigil hooks: {error}");
        ExitCode::from(2)
    })?;
    let dir = paths.hooks();
    let path = hook::file_for_id(&dir, &id).map_err(fail)?;
    match std::fs::symlink_metadata(&path) {
        Ok(_) => Ok(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            eprintln!(
                "sigil hooks: no hook {:?}: {} does not exist",
                id.as_str(),
                path.display()
            );
            Err(ExitCode::FAILURE)
        }
        Err(error) => Err(fail(format!("{}: {error}", path.display()))),
    }
}

/// Loads schedules into launchd after an edit that can change them. The edit is already on disk
/// and is what was asked for, so a failure here is a warning and the exit code stays 0: the
/// panel syncs again when it opens. Outside an app bundle there is nothing to load into, which
/// is the same condition `enable` has always used to skip it (and what keeps tests off launchd).
fn reconcile(paths: &Paths) {
    if Bundle::current().is_err() {
        eprintln!("sigil hooks: run sigil hooks sync from the app bundle to load the schedule");
        return;
    }
    match sync_quiet(paths, None, None, false) {
        Ok(report) => {
            for (what, why) in &report.failed {
                eprintln!("sigil hooks: warning: {what}: {why}");
            }
        }
        Err(error) => eprintln!("sigil hooks: warning: schedule not synced: {error}"),
    }
}

fn agents_of(hook: &Hook) -> Vec<&AgentId> {
    hook.steps
        .iter()
        .filter_map(|step| match step {
            Action::RunAgent { agent, .. } => Some(agent),
            _ => None,
        })
        .collect()
}

fn refused(error: EditError) -> ExitCode {
    fail(error)
}

/// Enable any existing hook. `--agent` is checked against config.yaml and written in the same
/// edit that flips `enabled`, so the file never sits enabled with the wrong agent.
pub fn enable(paths: &Paths, id: &str, agent: Option<AgentId>) -> ExitCode {
    let path = match file_of(paths, id) {
        Ok(path) => path,
        Err(code) => return code,
    };
    if let Some(agent) = &agent {
        let config = match Config::load(&paths.config_file()) {
            Ok(config) => config,
            Err(error) => return fail(error),
        };
        if let Err(error) = sigil_acp::find(&config, Some(agent)) {
            return fail(error);
        }
    }
    let hook = match edit::apply(&path, |text| {
        let text = match &agent {
            Some(agent) => edit::set_field(text, Field::Agent, agent.as_str())?,
            None => text.to_owned(),
        };
        edit::set_enabled(&text, true)
    }) {
        Ok(hook) => hook,
        Err(error) => return refused(error),
    };
    for agent in agents_of(&hook) {
        println!(
            "{}",
            provider_warning(&format!("Hook {id}"), "note text", agent)
        );
    }
    println!("Enabled {id}.");
    reconcile(paths);
    ExitCode::SUCCESS
}

pub fn disable(paths: &Paths, id: &str) -> ExitCode {
    let path = match file_of(paths, id) {
        Ok(path) => path,
        Err(code) => return code,
    };
    if let Err(error) = edit::apply(&path, |text| edit::set_enabled(text, false)) {
        return refused(error);
    }
    println!("Disabled {id}.");
    reconcile(paths);
    ExitCode::SUCCESS
}

/// Create a disabled hook. Disabled hooks have no launchd job, so nothing needs syncing until
/// `enable`.
pub fn new(paths: &Paths, title: &str, template: TemplateArg) -> ExitCode {
    let kind = match template {
        TemplateArg::Manual => Template::Manual,
        TemplateArg::Scheduled => Template::Scheduled,
        TemplateArg::Agent => Template::Agent,
    };
    let path = match edit::create(&paths.hooks(), title, kind) {
        Ok(path) => path,
        Err(error) => return refused(error),
    };
    println!("{}", path.display());
    let id = path.file_stem().unwrap_or_default().to_string_lossy();
    eprintln!("{id} is disabled until you run sigil hooks enable {id}");
    ExitCode::SUCCESS
}

fn steps_summary(hook: &Hook) -> Vec<String> {
    hook.steps
        .iter()
        .map(|step| match step {
            Action::RunAgent { agent, prompt, .. } => {
                format!("run_agent {agent} ({})", prompt.path().display())
            }
            Action::SaveNote { path, .. } => format!("save_note {}", path.as_str()),
            Action::Notify { title, .. } => format!("notify {:?}", title.as_str()),
        })
        .collect()
}

pub fn show(paths: &Paths, id: &str) -> ExitCode {
    let path = match file_of(paths, id) {
        Ok(path) => path,
        Err(code) => return code,
    };
    let hook = match hook::load(&path) {
        Ok(hook) => hook,
        Err(error) => return fail(error),
    };
    println!("{} ({})", hook.title, hook.id);
    let fields = edit::fields(&hook);
    let width = fields.iter().map(|(f, _)| f.name().len()).max().unwrap_or(0);
    for (field, value) in &fields {
        println!("{:<width$}  {value}", field.name());
    }
    if matches!(hook.trigger, Trigger::Manual) {
        println!("{:<width$}  manual", "trigger");
    }
    for (n, step) in steps_summary(&hook).iter().enumerate() {
        println!("{:<width$}  {step}", if n == 0 { "steps" } else { "" });
    }
    ExitCode::SUCCESS
}

pub fn set(paths: &Paths, id: &str, field: &str, value: &str) -> ExitCode {
    let field = match field.parse::<Field>() {
        Ok(field) => field,
        Err(error) => {
            eprintln!("sigil hooks: {error}");
            return ExitCode::from(2);
        }
    };
    let path = match file_of(paths, id) {
        Ok(path) => path,
        Err(code) => return code,
    };
    if field == Field::Agent {
        let agent = match value.trim().parse::<AgentId>() {
            Ok(agent) => agent,
            Err(error) => return fail(error),
        };
        let config = match Config::load(&paths.config_file()) {
            Ok(config) => config,
            Err(error) => return fail(error),
        };
        if let Err(error) = sigil_acp::find(&config, Some(&agent)) {
            return fail(error);
        }
    }
    let hook = match edit::apply(&path, |text| edit::set_field(text, field, value)) {
        Ok(hook) => hook,
        Err(error) => return refused(error),
    };
    if field == Field::Enabled && hook.enabled {
        for agent in agents_of(&hook) {
            println!(
                "{}",
                provider_warning(&format!("Hook {id}"), "note text", agent)
            );
        }
    }
    let shown = edit::fields(&hook)
        .into_iter()
        .find(|(f, _)| *f == field)
        .map_or_else(|| value.to_owned(), |(_, shown)| shown);
    println!("{} = {shown}", field.name());
    if matches!(field, Field::Enabled | Field::At | Field::Weekdays) {
        reconcile(paths);
    }
    ExitCode::SUCCESS
}
