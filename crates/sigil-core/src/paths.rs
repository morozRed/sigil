use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::config::{Config, DEFAULT_FILE, RETIRED};
use crate::error::{Error, Result};
use crate::note::NoteId;
use crate::writer::{Mode, create_dir_durable, sync_dir, write_atomic};

pub(crate) const PENDING: &str = "pending-";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub home: PathBuf,
    pub notes: PathBuf,
    pub state: PathBuf,
}

impl Paths {
    pub fn resolve() -> Result<Paths> {
        let home = home_dir(std::env::var_os("SIGIL_HOME"), std::env::var_os("HOME"))?;
        let config = home.join("config.yaml");
        let text = match std::fs::read_to_string(&config) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
            Err(error) => return Err(Error::io(&config)(error)),
        };
        let notes_dir = note_directory(&text).map_err(|reason| Error::Config {
            path: config,
            reason,
        })?;
        Ok(Self::with_notes_dir(home, notes_dir.as_deref()))
    }

    pub fn resolve_with_config() -> Result<(Paths, Config)> {
        let home = home_dir(std::env::var_os("SIGIL_HOME"), std::env::var_os("HOME"))?;
        let config = Config::load(&home.join("config.yaml"))?;
        Ok((Paths::new(home, &config), config))
    }

    pub fn new(home: PathBuf, config: &Config) -> Paths {
        Self::with_notes_dir(home, config.notes_dir.as_deref())
    }

    fn with_notes_dir(home: PathBuf, notes_dir: Option<&Path>) -> Paths {
        let notes = match notes_dir {
            None => home.join("notes"),
            Some(dir) => match (
                dir.strip_prefix("~"),
                std::env::var_os("HOME").filter(|h| !h.is_empty()),
            ) {
                (Ok(rest), Some(user)) => PathBuf::from(user).join(rest),
                _ => home.join(dir),
            },
        };
        Paths {
            state: home.join("state"),
            notes,
            home,
        }
    }

    pub fn config_file(&self) -> PathBuf {
        self.home.join("config.yaml")
    }

    pub fn context_file(&self) -> PathBuf {
        self.home.join("context.md")
    }

    pub fn hooks(&self) -> PathBuf {
        self.home.join("hooks")
    }

    pub fn prompts(&self) -> PathBuf {
        self.home.join("prompts")
    }

    pub fn inbox(&self) -> PathBuf {
        self.notes.join("inbox")
    }

    pub fn draft(&self) -> PathBuf {
        self.state.join("draft.md")
    }

    /// A draft's commit in flight, kept apart from `draft.md` so the next draft's autosave
    /// cannot overwrite it.
    pub fn pending(&self, draft: NoteId) -> PathBuf {
        self.state.join(format!("{PENDING}{draft}.md"))
    }

    pub fn ended(&self) -> PathBuf {
        self.state.join("ended")
    }

    /// Syncs the parent of every folder it ensures, new or not, because another process may
    /// have made one and died or not yet reached its fsync. `Store::commit` syncs only below
    /// the notes folder.
    pub fn ensure(&self) -> Result<()> {
        let mut parents: Vec<PathBuf> = Vec::new();
        for dir in [
            &self.home,
            &self.notes,
            &self.state,
            &self.hooks(),
            &self.prompts(),
        ] {
            create_dir_durable(dir)?;
            let parent = dir.parent().expect("the root folder exists");
            if !parents.iter().any(|p| p == parent) {
                parents.push(parent.to_owned());
            }
        }
        for parent in &parents {
            sync_dir(parent)?;
        }
        write_once(&self.config_file(), DEFAULT_FILE)?;
        write_once(&self.home.join(".gitignore"), "state/\n")
    }
}

/// Top-level keys recognized in `config.yaml`, kept in sync with [`Config`].
pub(crate) const KNOWN_CONFIG_KEYS: &[&str] = &["notes_dir", "hotkey", "agents", "summary"];

fn note_directory(text: &str) -> std::result::Result<Option<PathBuf>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let map: serde_yaml_ng::Mapping = serde_yaml_ng::from_str(text).map_err(|e| e.to_string())?;
    for key in map.keys() {
        let known = key
            .as_str()
            .is_some_and(|key| KNOWN_CONFIG_KEYS.contains(&key));
        if !known && !key.as_str().is_some_and(|key| RETIRED.contains(&key)) {
            return Err(format!("unknown config field {key:?}"));
        }
    }
    match map.get("notes_dir") {
        Some(value) => serde_yaml_ng::from_value(value.clone()).map_err(|e| e.to_string()),
        None => Ok(None),
    }
}

pub fn home_dir(sigil_home: Option<OsString>, user_home: Option<OsString>) -> Result<PathBuf> {
    let home = match (sigil_home.filter(|h| !h.is_empty()), user_home) {
        (Some(home), _) => PathBuf::from(home),
        (None, Some(user)) if !user.is_empty() => PathBuf::from(user).join(".sigil"),
        (None, _) => return Err(Error::NoHome),
    };
    std::path::absolute(&home).map_err(Error::io(home))
}

pub fn hidden_component(name: &std::ffi::OsStr) -> bool {
    name.as_encoded_bytes().starts_with(b".")
}

pub fn visible_markdown_path(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "md")
        && path.components().all(|part| match part {
            Component::Normal(name) => !hidden_component(name),
            Component::CurDir => true,
            _ => false,
        })
}

fn write_once(path: &Path, text: &str) -> Result<()> {
    if path.exists() {
        return Ok(());
    }
    match write_atomic(path, text.as_bytes(), Mode::CreateNew) {
        Err(Error::Io { source, .. }) if source.kind() == ErrorKind::AlreadyExists => Ok(()),
        written => written,
    }
}

#[cfg(test)]
#[path = "paths_tests.rs"]
mod tests;
