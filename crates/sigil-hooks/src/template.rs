use std::cell::OnceCell;
use std::fmt::Write as _;
use std::io::Read;

use jiff::civil::Weekday;
use jiff::{Timestamp, Zoned};
use sigil_core::{NoteKind, Paths, frontmatter};
use sigil_index::Index;

use crate::hook::{Hook, Template};
use crate::regular_file;
use crate::runlog::RunLog;

const NOTE_BYTES: u64 = 32 * 1024;
const CONTEXT_BYTES: usize = 128 * 1024;

pub(crate) struct Variables<'a> {
    paths: &'a Paths,
    now: &'a Zoned,
    hook: &'a Hook,
    run: &'a str,
    notes: OnceCell<Result<NoteContext, String>>,
    runs: OnceCell<Result<String, String>>,
}

impl<'a> Variables<'a> {
    pub(crate) fn new(paths: &'a Paths, hook: &'a Hook, now: &'a Zoned, run: &'a str) -> Self {
        Self {
            paths,
            now,
            hook,
            run,
            notes: OnceCell::new(),
            runs: OnceCell::new(),
        }
    }

    pub(crate) fn simple(&self, name: &str) -> Option<String> {
        match name {
            "date" => Some(self.now.date().to_string()),
            "time" => Some(self.now.strftime("%H:%M").to_string()),
            "hook" => Some(self.hook.id.to_string()),
            "run" => Some(self.run.to_owned()),
            _ => None,
        }
    }

    pub(crate) fn expand(&self, template: &Template) -> Result<String, String> {
        let mut parts = self.expand_parts(template, None)?;
        Ok(parts.pop().expect("expand_parts returns at least one part"))
    }

    pub(crate) fn expand_parts(
        &self,
        template: &Template,
        split_on: Option<&str>,
    ) -> Result<Vec<String>, String> {
        let mut error = None;
        let result = template.expand_parts(split_on, |name| match self.lookup(name) {
            Ok(value) => value,
            Err(reason) => {
                error = Some(reason);
                None
            }
        });
        error.map_or(result, Err)
    }

    fn lookup(&self, name: &str) -> Result<Option<String>, String> {
        match name {
            "notes.since(yesterday)" | "sessions.since(yesterday)" => {
                let notes = self.notes.get_or_init(|| {
                    let (start, end) = window(self.now)?;
                    NoteContext::load(self.paths, start, end)
                });
                let notes = notes.as_ref().map_err(Clone::clone)?;
                Ok(Some(
                    if name.starts_with("notes") {
                        &notes.notes
                    } else {
                        &notes.sessions
                    }
                    .clone(),
                ))
            }
            "runs.since(yesterday)" => {
                let runs = self.runs.get_or_init(|| {
                    let (start, end) = window(self.now)?;
                    Ok(runs(self.paths, start, end))
                });
                Ok(Some(runs.as_ref().map_err(Clone::clone)?.clone()))
            }
            _ => Ok(self.simple(name)),
        }
    }
}

fn window(now: &Zoned) -> Result<(Timestamp, Timestamp), String> {
    let range = || {
        let end = now.start_of_day()?;
        let mut start = end.date().yesterday()?;
        if end.weekday() == Weekday::Monday {
            start = start.yesterday()?.yesterday()?;
        }
        Ok::<_, jiff::Error>((
            start.to_zoned(now.time_zone().clone())?.timestamp(),
            end.timestamp(),
        ))
    };
    range().map_err(|e| e.to_string())
}

#[derive(Default)]
struct NoteContext {
    notes: String,
    sessions: String,
}

impl NoteContext {
    fn load(paths: &Paths, start: Timestamp, end: Timestamp) -> Result<Self, String> {
        let hits = Index::open_or_rebuild(paths, |index| index.since(start))
            .map_err(|e| e.to_string())?
            .value;
        let root = paths.notes.canonicalize().map_err(|e| e.to_string())?;
        let mut context = Self::default();
        for hit in hits.into_iter().filter(|hit| hit.created < end) {
            let target = if hit.kind == NoteKind::AgentSession {
                &mut context.sessions
            } else {
                &mut context.notes
            };
            if target.len() >= CONTEXT_BYTES {
                continue;
            }
            let Ok(path) = hit.path.canonicalize() else {
                continue;
            };
            if !path.starts_with(&root) {
                continue;
            }
            let Ok((file, _)) = regular_file::open(&path, std::fs::File::options().read(true))
            else {
                continue;
            };
            let mut bytes = Vec::new();
            if file.take(NOTE_BYTES).read_to_end(&mut bytes).is_err() {
                continue;
            }
            let text = String::from_utf8_lossy(&bytes);
            let parsed = frontmatter::parse(&hit.path, &text);
            let body = parsed.as_ref().map_or(text.as_ref(), |note| note.body());
            let _ = writeln!(target, "\n---\n{}\n{}", hit.created, body.trim());
        }
        Ok(context)
    }
}

fn runs(paths: &Paths, start: Timestamp, end: Timestamp) -> String {
    let log = RunLog::new(paths);
    let mut runs = String::new();
    for hook in log.hooks() {
        for run in log.records(&hook).records {
            if run.started >= start && run.started < end {
                let _ = writeln!(runs, "{}", run.row());
                if runs.len() >= CONTEXT_BYTES {
                    return runs;
                }
            }
        }
    }
    runs
}

#[cfg(test)]
#[path = "template_tests.rs"]
mod tests;
