use std::fmt;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use jiff::{SignedDuration, Zoned};
use sigil_core::writer::{Mode, create_dirs_synced, write_atomic};
use sigil_core::{AgentId, Error, Note, NoteKind, Paths, Source, frontmatter};

use crate::agent_step::{AgentFailure, AgentRequest, Local, Notice, Runtime};
use crate::hook::{Action, Hook, Template};
use crate::runlog::{FiredBy, RunLog, RunOutcome, RunRecord};
use crate::template::Variables;

#[derive(Debug)]
pub enum StepError {
    TimedOut,
    Agent(String),
    Template(String),
    Write(Error),
}

impl fmt::Display for StepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StepError::TimedOut => f.write_str("the agent timed out"),
            StepError::Agent(reason) | StepError::Template(reason) => f.write_str(reason),
            StepError::Write(error) => error.fmt(f),
        }
    }
}

#[derive(Debug)]
pub struct Ran {
    pub record: RunRecord,
    pub notes: Vec<PathBuf>,
}

enum Prepared {
    Ask {
        agent: AgentId,
        prompt: String,
        cwd: PathBuf,
        timeout: Duration,
    },
    Save {
        relative: String,
        kind: NoteKind,
        body: Body,
    },
    Notify {
        title: String,
        link: Option<String>,
    },
}

enum Body {
    Text(String),
    WithReply(Vec<String>),
}

pub fn run_manual(paths: &Paths, hook: &Hook) -> sigil_core::Result<Ran> {
    run_manual_at(paths, hook, &Zoned::now())
}

pub fn run_manual_at(paths: &Paths, hook: &Hook, now: &Zoned) -> sigil_core::Result<Ran> {
    run_manual_with(paths, hook, now, &Local)
}

pub fn run_manual_with(
    paths: &Paths,
    hook: &Hook,
    now: &Zoned,
    runtime: &dyn Runtime,
) -> sigil_core::Result<Ran> {
    let log = RunLog::new(paths);
    let record = log.start_manual(&hook.id, now.timestamp())?;
    execute_with(paths, &log, hook, record, now, runtime)
}

pub fn dry_run(paths: &Paths, hook: &Hook, now: &Zoned) -> Result<Vec<String>, StepError> {
    Ok(prepare(paths, hook, now, "dry-run")?
        .into_iter()
        .filter_map(|step| match step {
            Prepared::Ask { prompt, .. } => Some(prompt),
            _ => None,
        })
        .collect())
}

fn prepare(paths: &Paths, hook: &Hook, now: &Zoned, run: &str) -> Result<Vec<Prepared>, StepError> {
    let variables = Variables::new(paths, hook, now, run);
    let mut has_reply = false;
    hook.steps
        .iter()
        .map(|step| {
            let prepared = match step {
                Action::RunAgent {
                    agent,
                    prompt,
                    cwd,
                    timeout,
                } => {
                    let prompts = paths
                        .prompts()
                        .canonicalize()
                        .map_err(|e| StepError::Write(io_error(paths.prompts())(e)))?;
                    let path = prompts.join(prompt.path());
                    let resolved = path
                        .canonicalize()
                        .map_err(|e| StepError::Write(io_error(&path)(e)))?;
                    if !resolved.starts_with(&prompts) {
                        return Err(StepError::Template(format!(
                            "prompt {} is outside prompts/",
                            path.display()
                        )));
                    }
                    let text = read_prompt(&resolved).map_err(StepError::Write)?;
                    let prompt = variables
                        .expand(&Template::new(text))
                        .map_err(StepError::Template)?;
                    let cwd = cwd
                        .as_ref()
                        .map_or_else(|| paths.notes.clone(), |cwd| paths.notes.join(cwd));
                    has_reply = true;
                    Prepared::Ask {
                        agent: agent.clone(),
                        prompt,
                        cwd,
                        timeout: *timeout,
                    }
                }
                Action::SaveNote {
                    path,
                    kind,
                    template,
                } => {
                    let relative = path
                        .expand(|name| variables.simple(name))
                        .map_err(StepError::Template)?;
                    let mut parts = variables
                        .expand_parts(template, Some("agent.reply"))
                        .map_err(StepError::Template)?;
                    let body = if parts.len() > 1 {
                        if !has_reply {
                            return Err(StepError::Template(
                                "agent.reply requires an earlier run_agent step".into(),
                            ));
                        }
                        Body::WithReply(parts)
                    } else {
                        Body::Text(parts.pop().expect("expand_parts returns at least one part"))
                    };
                    Prepared::Save {
                        relative,
                        kind: *kind,
                        body,
                    }
                }
                Action::Notify { title, link } => Prepared::Notify {
                    title: variables.expand(title).map_err(StepError::Template)?,
                    link: link.clone(),
                },
            };
            Ok(prepared)
        })
        .collect()
}

fn io_error(path: impl Into<PathBuf>) -> impl FnOnce(std::io::Error) -> Error {
    let path = path.into();
    move |source| Error::Io { path, source }
}

fn read_prompt(path: &Path) -> sigil_core::Result<String> {
    use std::io::Read as _;
    const MAX_BYTES: u64 = 1 << 20;
    let too_big = || Error::Note {
        path: path.to_owned(),
        reason: "prompt exceeds 1 MiB".into(),
    };
    let (file, metadata) = crate::regular_file::open(path, std::fs::File::options().read(true))
        .map_err(io_error(path))?;
    if metadata.len() > MAX_BYTES {
        return Err(too_big());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error(path))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(too_big());
    }
    String::from_utf8(bytes).map_err(|_| Error::Note {
        path: path.to_owned(),
        reason: "prompt is not UTF-8 text".into(),
    })
}

pub fn execute_with(
    paths: &Paths,
    log: &RunLog,
    hook: &Hook,
    mut record: RunRecord,
    now: &Zoned,
    runtime: &dyn Runtime,
) -> sigil_core::Result<Ran> {
    let began = Instant::now();
    let mut notes = Vec::new();
    let result = prepare(paths, hook, now, &record.run.to_string())
        .and_then(|steps| execute_steps(paths, hook, &mut record, &mut notes, steps, runtime));
    record.outcome = match result {
        Ok(()) => RunOutcome::Ok,
        Err(StepError::TimedOut) => RunOutcome::TimedOut,
        Err(error) => RunOutcome::Failed(error.to_string()),
    };
    let took = SignedDuration::try_from(began.elapsed()).unwrap_or_default();
    record.finished = Some(record.started.checked_add(took).unwrap_or(record.started));
    log.finish(&record)?;
    Ok(Ran { record, notes })
}

fn execute_steps(
    paths: &Paths,
    hook: &Hook,
    record: &mut RunRecord,
    notes: &mut Vec<PathBuf>,
    steps: Vec<Prepared>,
    runtime: &dyn Runtime,
) -> Result<(), StepError> {
    let mut reply = String::new();
    for step in steps {
        match step {
            Prepared::Ask {
                agent,
                prompt,
                cwd,
                timeout,
            } => {
                record.agent = Some(agent.clone());
                record.prompt_digest = Some(blake3::hash(prompt.as_bytes()).to_hex().to_string());
                reply = runtime
                    .ask(AgentRequest {
                        agent: &agent,
                        prompt,
                        cwd: &cwd,
                        timeout,
                    })
                    .map_err(|error| match error {
                        AgentFailure::TimedOut => StepError::TimedOut,
                        AgentFailure::Failed(reason) => StepError::Agent(reason),
                    })?;
            }
            Prepared::Save {
                relative,
                kind,
                body,
            } => {
                let body = match body {
                    Body::Text(text) => text,
                    Body::WithReply(parts) => parts.join(&reply),
                };
                let mut note = Note::new(body, Source::Hook(hook.id.clone()));
                note.kind = kind;
                let target = paths.notes.join(relative);
                let path = save_note(paths, target, &note).map_err(StepError::Write)?;
                record.output = Some(note.id);
                notes.push(path);
            }
            Prepared::Notify { title, link } => {
                let body = if matches!(record.fired_by, FiredBy::CatchUp { .. }) {
                    "This hook ran late after its scheduled time."
                } else {
                    ""
                };
                let id = format!("hook-{}-{}", hook.id, record.key());
                if let Err(error) = runtime.notify(Notice {
                    id: &id,
                    title: &title,
                    body,
                    link: link.as_deref(),
                }) {
                    eprintln!("sigil hooks: notification for {}: {error}", hook.id);
                }
            }
        }
    }
    Ok(())
}

fn save_note(paths: &Paths, target: PathBuf, note: &Note) -> sigil_core::Result<PathBuf> {
    let dir = target.parent().expect("a note path names a file");
    create_dirs_synced(&paths.notes, dir)?;
    let text = frontmatter::render(note);
    let stem = target.file_stem().expect("ends in .md").to_string_lossy();
    let candidates = [
        target.clone(),
        dir.join(format!("{stem}-{}.md", note.id.short())),
        dir.join(format!("{stem}-{}.md", note.id)),
    ];
    for candidate in candidates {
        match write_atomic(&candidate, text.as_bytes(), Mode::CreateNew) {
            Err(Error::Io { source, .. }) if source.kind() == ErrorKind::AlreadyExists => {}
            written => return written.map(|()| candidate),
        }
    }
    Err(Error::Note {
        path: target,
        reason: format!("it and both names with note {}'s id are taken", note.id),
    })
}

#[cfg(test)]
#[path = "runner_tests.rs"]
mod tests;
