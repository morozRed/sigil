use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::config::{Config, DEFAULT_FILE};
use crate::error::{Error, Result};
use crate::writer::{Mode, create_dir_durable, write_atomic};

/// Everything Sigil keeps lives under `home`. Only `notes` can move, through `notes_dir`.
/// Nothing goes to `~/Library/Application Support` or Rune `Prefs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub home: PathBuf,
    pub notes: PathBuf,
    pub state: PathBuf,
}

impl Paths {
    /// `SIGIL_HOME`, else `~/.sigil`, with `notes_dir` from its `config.yaml`.
    pub fn resolve() -> Result<Paths> {
        let home = home_dir(std::env::var_os("SIGIL_HOME"), std::env::var_os("HOME"))?;
        let config = Config::load(&home.join("config.yaml"))?;
        Ok(Paths::new(home, &config))
    }

    pub fn new(home: PathBuf, config: &Config) -> Paths {
        let notes = match &config.notes_dir {
            None => home.join("notes"),
            Some(dir) => match (dir.strip_prefix("~"), std::env::var_os("HOME")) {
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

    /// Creates the folders and the starting `config.yaml` and `.gitignore`. It never overwrites
    /// a file, so every start runs it, and racing processes each see one complete file.
    pub fn ensure(&self) -> Result<()> {
        for dir in [
            &self.home,
            &self.notes,
            &self.state,
            &self.hooks(),
            &self.prompts(),
        ] {
            create_dir_durable(dir)?;
        }
        write_once(&self.config_file(), DEFAULT_FILE)?;
        write_once(&self.home.join(".gitignore"), "state/\n")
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
