use std::fmt;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use sigil_core::{AgentId, HookId, NoteKind};

use crate::{regular_file, schedule::Schedule};

/// The largest hook file `load` reads.
pub(crate) const MAX_HOOK_BYTES: u64 = 1 << 20;

/// One `hooks/<id>.yaml` file, parsed. The id is the file name.
#[derive(Clone, Debug, PartialEq)]
pub struct Hook {
    pub id: HookId,
    pub title: String,
    pub enabled: bool,
    pub trigger: Trigger,
    pub steps: Vec<Action>,
    pub missed: MissedPolicy,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HookFile {
    title: String,
    #[serde(default = "enabled")]
    enabled: bool,
    trigger: Trigger,
    steps: Steps,
    #[serde(default)]
    missed: MissedPolicy,
}

fn enabled() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(try_from = "Vec<Action>")]
struct Steps(Vec<Action>);

impl TryFrom<Vec<Action>> for Steps {
    type Error = &'static str;

    fn try_from(steps: Vec<Action>) -> Result<Steps, &'static str> {
        match steps.is_empty() {
            true => Err("steps is empty, so the hook does nothing"),
            false => Ok(Steps(steps)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    Schedule(Schedule),
    Manual,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    RunAgent {
        agent: AgentId,
        prompt: PromptRef,
        #[serde(default)]
        cwd: Option<PathBuf>,
        #[serde(default = "agent_timeout", with = "duration")]
        timeout: Duration,
    },
    SaveNote {
        path: PathTemplate,
        #[serde(default = "hook_output")]
        kind: NoteKind,
        #[serde(default)]
        template: Template,
    },
    Notify {
        title: Template,
        #[serde(default)]
        link: Option<String>,
    },
}

fn agent_timeout() -> Duration {
    Duration::from_secs(10 * 60)
}

fn hook_output() -> NoteKind {
    NoteKind::HookOutput
}

/// What a scheduled hook does about a slot it missed, such as one that passed while the Mac slept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MissedPolicy {
    CatchUpWithin(#[serde(with = "duration")] Duration),
    Skip,
}

impl Default for MissedPolicy {
    fn default() -> MissedPolicy {
        MissedPolicy::CatchUpWithin(Duration::from_secs(12 * 60 * 60))
    }
}

/// Text with `{{name}}` variables, expanded when a step runs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Template(String);

impl Template {
    pub fn new(text: impl Into<String>) -> Template {
        Template(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Fails with the first variable that `lookup` does not know, or with an unclosed `{{`.
    pub fn expand(&self, lookup: impl FnMut(&str) -> Option<String>) -> Result<String, String> {
        let mut parts = self.expand_parts(None, lookup)?;
        Ok(parts.pop().expect("expand_parts returns at least one part"))
    }

    /// Expands variables like [`Self::expand`], splitting the output around every `{{split_on}}`
    /// placeholder so its value can be joined in verbatim later without re-parsing.
    pub(crate) fn expand_parts(
        &self,
        split_on: Option<&str>,
        mut lookup: impl FnMut(&str) -> Option<String>,
    ) -> Result<Vec<String>, String> {
        let mut parts = Vec::new();
        let mut out = String::with_capacity(self.0.len());
        let mut rest = self.0.as_str();
        while let Some(open) = rest.find("{{") {
            out.push_str(&rest[..open]);
            let after = &rest[open + 2..];
            let close = after.find("}}").ok_or_else(|| {
                format!(
                    "{{{{ at byte {} is never closed",
                    self.0.len() - rest.len() + open
                )
            })?;
            let name = after[..close].trim();
            if split_on == Some(name) {
                parts.push(std::mem::take(&mut out));
            } else {
                out.push_str(
                    &lookup(name).ok_or_else(|| format!("unknown variable {{{{{name}}}}}"))?,
                );
            }
            rest = &after[close + 2..];
        }
        out.push_str(rest);
        parts.push(out);
        Ok(parts)
    }
}

/// A visible Markdown path relative to the notes folder.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct PathTemplate(Template);

impl PathTemplate {
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    pub fn expand(&self, lookup: impl Fn(&str) -> Option<String>) -> Result<String, String> {
        let path = self.0.expand(lookup)?;
        note_path(&path)?;
        Ok(path)
    }
}

impl TryFrom<String> for PathTemplate {
    type Error = String;

    fn try_from(path: String) -> Result<PathTemplate, String> {
        note_path(&path)?;
        Ok(PathTemplate(Template(path)))
    }
}

fn note_path(path: &str) -> Result<(), String> {
    if !path.ends_with(".md") {
        return Err(format!("note path {path:?} does not end in .md"));
    }
    inside(path).map_err(|why| format!("note path {path:?} {why}"))?;
    if !sigil_core::paths::visible_markdown_path(Path::new(path)) {
        return Err(format!(
            "note path {path:?} contains a hidden file or folder"
        ));
    }
    Ok(())
}

/// A prompt file under `prompts/`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct PromptRef(PathBuf);

impl PromptRef {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl TryFrom<String> for PromptRef {
    type Error = String;

    fn try_from(path: String) -> Result<PromptRef, String> {
        inside(&path).map_err(|why| format!("prompt {path:?} {why}"))?;
        Ok(PromptRef(path.into()))
    }
}

fn inside(path: &str) -> Result<(), &'static str> {
    let normal = |c: Component| matches!(c, Component::Normal(_) | Component::CurDir);
    match Path::new(path) {
        p if p.as_os_str().is_empty() => Err("is empty"),
        p if !p.components().all(normal) => Err("must be relative, with no .."),
        _ => Ok(()),
    }
}

/// Durations read as `90s`, `2h 30m` or ISO 8601 `PT2H30M`, and are written in the short form.
pub(crate) mod duration {
    use std::time::Duration;

    use jiff::SignedDuration;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
        let text = String::deserialize(deserializer)?;
        let signed: SignedDuration = text
            .parse()
            .map_err(|e| serde::de::Error::custom(format!("{text:?} is not a duration: {e}")))?;
        Duration::try_from(signed)
            .map_err(|_| serde::de::Error::custom(format!("{text:?} is negative")))
    }

    pub fn serialize<S: Serializer>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
        let signed = SignedDuration::try_from(*duration).map_err(serde::ser::Error::custom)?;
        serializer.collect_str(&format_args!("{signed:#}"))
    }
}

/// A hook file that did not load or was discarded as a duplicate.
#[derive(Debug)]
pub struct LoadError {
    pub path: PathBuf,
    pub reason: String,
    duplicate: bool,
}

impl LoadError {
    pub(crate) fn duplicate(path: PathBuf, chosen: &Path) -> Self {
        Self {
            path,
            reason: format!(
                "duplicate hook. Using {}. Remove this file or rename it to a different hook ID",
                chosen.display()
            ),
            duplicate: true,
        }
    }

    pub(crate) fn is_duplicate(&self) -> bool {
        self.duplicate
    }
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.reason)
    }
}

impl std::error::Error for LoadError {}

/// Every hook in the folder, sorted by id. A file that does not load is reported and does not
/// hide the others. A missing folder holds no hooks.
#[derive(Debug, Default)]
pub struct Hooks {
    pub hooks: Vec<Hook>,
    pub errors: Vec<LoadError>,
}

impl Hooks {
    pub fn load(dir: &Path) -> Hooks {
        let (files, errors) = load_files(dir);
        Hooks {
            hooks: files.into_iter().map(|(_, hook)| hook).collect(),
            errors,
        }
    }

    pub fn get(&self, id: &str) -> Option<&Hook> {
        self.hooks.iter().find(|hook| hook.id.as_str() == id)
    }

    /// The load error of `hooks/<id>.yaml`, when that file is the one that failed.
    pub fn error_for(&self, id: &str) -> Option<&LoadError> {
        self.errors.iter().find(|error| {
            !error.is_duplicate() && error.path.file_stem().is_some_and(|stem| stem == id)
        })
    }
}

pub(crate) fn load_files(dir: &Path) -> (Vec<(PathBuf, Hook)>, Vec<LoadError>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return (Vec::new(), Vec::new()),
        Err(e) => {
            return (
                Vec::new(),
                vec![LoadError {
                    path: dir.to_owned(),
                    reason: e.to_string(),
                    duplicate: false,
                }],
            );
        }
    };
    load_files_from(entries.flatten().map(|entry| entry.path()))
}

fn load_files_from(
    paths: impl IntoIterator<Item = PathBuf>,
) -> (Vec<(PathBuf, Hook)>, Vec<LoadError>) {
    let mut candidates = Vec::new();
    let mut errors = Vec::new();
    for path in paths {
        if path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with('.'))
        {
            continue;
        }
        let extension = path.extension().and_then(|e| e.to_str());
        match extension.map(str::to_ascii_lowercase).as_deref() {
            Some("yaml") => candidates.push(path),
            Some("yml") => {
                let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                errors.push(LoadError {
                    reason: format!(
                        "not loaded, because hooks end in .yaml; rename it to {stem}.yaml"
                    ),
                    path,
                    duplicate: false,
                });
            }
            _ => {}
        }
    }
    candidates.sort_by(|a, b| {
        a.file_stem()
            .cmp(&b.file_stem())
            .then_with(|| file_order(a).cmp(&file_order(b)))
    });
    let mut files = Vec::new();
    for group in candidates.chunk_by(|a, b| a.file_stem() == b.file_stem()) {
        let (chosen, duplicates) = group.split_first().expect("each file group is nonempty");
        for path in duplicates {
            errors.push(LoadError::duplicate(path.clone(), chosen));
        }
        match load(chosen) {
            Ok(hook) => files.push((chosen.clone(), hook)),
            Err(error) => errors.push(error),
        }
    }
    errors.sort_by(|a, b| a.path.cmp(&b.path));
    (files, errors)
}

fn file_order(path: &Path) -> (bool, Option<&std::ffi::OsStr>) {
    (path.extension() != Some("yaml".as_ref()), path.file_name())
}

pub fn file_for_id(dir: &Path, id: &HookId) -> std::io::Result<PathBuf> {
    let canonical = dir.join(format!("{id}.yaml"));
    match std::fs::symlink_metadata(&canonical) {
        Ok(_) => return Ok(canonical),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(canonical),
        Err(error) => return Err(error),
    };
    Ok(entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_stem().is_some_and(|stem| stem == id.as_str())
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("yaml"))
        })
        .min_by(|a, b| file_order(a).cmp(&file_order(b)))
        .unwrap_or(canonical))
}

pub fn load(path: &Path) -> Result<Hook, LoadError> {
    let error = |reason: String| LoadError {
        path: path.to_owned(),
        reason,
        duplicate: false,
    };
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let id: HookId = stem
        .parse()
        .map_err(|e| error(format!("the file name {e}")))?;
    let text = read_hook_file(path).map_err(error)?;
    parse(id, &text).map_err(error)
}

pub(crate) fn read_hook_file(path: &Path) -> Result<String, String> {
    let (file, meta) =
        regular_file::open(path, File::options().read(true)).map_err(|e| e.to_string())?;
    let too_big = || format!("not loaded, because it is larger than {MAX_HOOK_BYTES} bytes");
    if meta.len() > MAX_HOOK_BYTES {
        return Err(too_big());
    }
    let mut bytes = Vec::new();
    file.take(MAX_HOOK_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_HOOK_BYTES {
        return Err(too_big());
    }
    String::from_utf8(bytes).map_err(|_| "it is not UTF-8 text".into())
}

/// Enums read as one-key maps, such as `trigger: {schedule: ...}`, not as YAML `!tags`.
pub fn parse(id: HookId, text: &str) -> Result<Hook, String> {
    let yaml = serde_yaml_ng::Deserializer::from_str(text);
    let file: HookFile = serde_yaml_ng::with::singleton_map_recursive::deserialize(yaml)
        .map_err(|e| e.to_string())?;
    Ok(Hook {
        id,
        title: file.title,
        enabled: file.enabled,
        trigger: file.trigger,
        steps: file.steps.0,
        missed: file.missed,
    })
}

#[cfg(test)]
#[path = "hook_tests.rs"]
mod tests;
