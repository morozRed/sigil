use std::fmt;
use std::io;
use std::path::PathBuf;

#[derive(Debug)]
pub enum Error {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Note {
        path: PathBuf,
        reason: String,
    },
    Config {
        path: PathBuf,
        reason: String,
    },
    /// A settings change that was refused, with nothing written.
    ConfigEdit {
        path: PathBuf,
        reason: String,
    },
    NoHome,
    NotFound {
        query: String,
        notes: PathBuf,
    },
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> Error {
        let path = path.into();
        move |source| Error::Io { path, source }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Error::Note { path, reason } => write!(f, "note {}: {reason}", path.display()),
            Error::Config { path, reason } => write!(f, "config {}: {reason}", path.display()),
            Error::ConfigEdit { path, reason } => {
                write!(f, "config {}: {reason}", path.display())
            }
            Error::NoHome => f.write_str("neither SIGIL_HOME nor HOME is set"),
            Error::NotFound { query, notes } => {
                write!(f, "no note {query:?} under {}", notes.display())
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
