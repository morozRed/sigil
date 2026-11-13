use std::fmt;
use std::io::ErrorKind;
use std::path::PathBuf;

use std::time::Instant;

use jiff::{SignedDuration, Zoned};
use sigil_core::writer::{Mode, create_dirs_synced, write_atomic};
use sigil_core::{Error, Note, NoteId, NoteKind, Paths, Source, frontmatter};

use crate::hook::{Action, Hook, PathTemplate, Template};
use crate::runlog::{RunLog, RunOutcome, RunRecord};

#[derive(Debug)]
pub enum StepError {
    Unsupported(&'static str),
    Template(String),
    Write(Error),
}

impl fmt::Display for StepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StepError::Unsupported(step) => write!(f, "{step} steps are not supported yet"),
            StepError::Template(reason) => f.write_str(reason),
            StepError::Write(error) => error.fmt(f),
        }
    }
}

/// A finished run: its record as written, and the notes its steps saved.
#[derive(Debug)]
pub struct Ran {
    pub record: RunRecord,
    pub notes: Vec<PathBuf>,
}

/// A manual run has no slot, so it gets its own record and never meets another run.
pub fn run_manual(paths: &Paths, hook: &Hook) -> sigil_core::Result<Ran> {
    run_manual_at(paths, hook, &Zoned::now())
}

pub fn run_manual_at(paths: &Paths, hook: &Hook, now: &Zoned) -> sigil_core::Result<Ran> {
    let log = RunLog::new(paths);
    let record = log.start_manual(&hook.id, now.timestamp())?;
    execute(paths, &log, hook, record, now)
}

/// Runs the steps in order and stops at the first that fails. `now` is the local time the
/// templates see. A run ends at its start plus the time it took, so under `SIGIL_NOW` both ends
/// come from the one clock. The error is only for a record that cannot be written.
pub fn execute(
    paths: &Paths,
    log: &RunLog,
    hook: &Hook,
    mut record: RunRecord,
    now: &Zoned,
) -> sigil_core::Result<Ran> {
    let began = Instant::now();
    let run = record.run.to_string();
    let lookup = |name: &str| match name {
        "date" => Some(now.strftime("%Y-%m-%d").to_string()),
        "time" => Some(now.strftime("%H:%M").to_string()),
        "hook" => Some(hook.id.to_string()),
        "run" => Some(run.clone()),
        _ => None,
    };
    let mut notes = Vec::new();
    let mut outcome = RunOutcome::Ok;
    for step in &hook.steps {
        let done = match step {
            Action::SaveNote {
                path,
                kind,
                template,
            } => save_note(paths, hook, path, *kind, template, &lookup).map(Some),
            Action::Notify { title, link } => {
                notify(title, link.as_deref(), &lookup).map(|()| None)
            }
            Action::RunAgent { .. } => Err(StepError::Unsupported("run_agent")),
        };
        match done {
            Ok(Some((id, path))) => {
                record.output = Some(id);
                notes.push(path);
            }
            Ok(None) => {}
            Err(error) => {
                outcome = RunOutcome::Failed(error.to_string());
                break;
            }
        }
    }
    record.outcome = outcome;
    let took = SignedDuration::try_from(began.elapsed()).unwrap_or_default();
    record.finished = Some(record.started.checked_add(took).unwrap_or(record.started));
    log.finish(&record)?;
    Ok(Ran { record, notes })
}

/// Writes nothing until both templates expand. A note already at the path stays, and this one
/// takes the name with its short id, then its full id, as `Store::commit` does.
fn save_note(
    paths: &Paths,
    hook: &Hook,
    path: &PathTemplate,
    kind: NoteKind,
    template: &Template,
    lookup: &impl Fn(&str) -> Option<String>,
) -> Result<(NoteId, PathBuf), StepError> {
    let relative = path
        .template()
        .expand(lookup)
        .map_err(StepError::Template)?;
    let body = template.expand(lookup).map_err(StepError::Template)?;
    let mut note = Note::new(body, Source::Hook(hook.id.clone()));
    note.kind = kind;
    let text = frontmatter::render(&note);
    let target = paths.notes.join(relative);
    let dir = target
        .parent()
        .expect("a note path names a file")
        .to_owned();
    create_dirs_synced(&paths.notes, &dir).map_err(StepError::Write)?;
    let stem = target.file_stem().expect("ends in .md").to_string_lossy();
    let candidates = [
        target.clone(),
        dir.join(format!("{stem}-{}.md", note.id.short())),
        dir.join(format!("{stem}-{}.md", note.id)),
    ];
    for candidate in candidates {
        match write_atomic(&candidate, text.as_bytes(), Mode::CreateNew) {
            Err(Error::Io { source, .. }) if source.kind() == ErrorKind::AlreadyExists => {}
            written => {
                return written
                    .map(|()| (note.id, candidate))
                    .map_err(StepError::Write);
            }
        }
    }
    Err(StepError::Write(Error::Note {
        path: target,
        reason: format!("it and both names with note {}'s id are taken", note.id),
    }))
}

/// Stderr only until the app can post notifications.
fn notify(
    title: &Template,
    link: Option<&str>,
    lookup: &impl Fn(&str) -> Option<String>,
) -> Result<(), StepError> {
    let title = title.expand(lookup).map_err(StepError::Template)?;
    match link {
        Some(link) => eprintln!("notify: {title} ({link})"),
        None => eprintln!("notify: {title}"),
    }
    Ok(())
}

#[cfg(test)]
#[path = "runner_tests.rs"]
mod tests;
