use std::fmt;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, TransactionBehavior};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sigil_core::{Paths, Tag};

/// Bump on any change to the tables below. A file at another version is dropped and rebuilt.
pub const VERSION: u32 = 1;

const TABLES: &str = "
    CREATE TABLE IF NOT EXISTS notes (
        doc INTEGER PRIMARY KEY,
        path TEXT NOT NULL UNIQUE,
        mtime_ns INTEGER NOT NULL,
        size INTEGER NOT NULL,
        id TEXT,
        kind TEXT NOT NULL,
        intent TEXT,
        created INTEGER NOT NULL,
        tags TEXT NOT NULL,
        app TEXT
    );
    CREATE INDEX IF NOT EXISTS notes_created ON notes(created);
    CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(id UNINDEXED, body, tags);
";

const BUSY_WAIT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum Error {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Db {
        path: PathBuf,
        reason: String,
    },
    /// SQLite found the file damaged. `Index::rebuild` recovers from it.
    Corrupt {
        path: PathBuf,
        reason: String,
    },
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(std::io::Error) -> Error {
        let path = path.into();
        move |source| Error::Io { path, source }
    }

    pub(crate) fn db(path: &Path) -> impl FnOnce(rusqlite::Error) -> Error {
        let path = path.to_owned();
        move |error| {
            let reason = error.to_string();
            match error.sqlite_error_code() {
                Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => {
                    Error::Corrupt { path, reason }
                }
                _ => Error::Db { path, reason },
            }
        }
    }

    pub fn is_corrupt(&self) -> bool {
        matches!(self, Error::Corrupt { .. })
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Error::Db { path, reason } => write!(f, "{}: {reason}", path.display()),
            Error::Corrupt { path, reason } => {
                write!(f, "{} is damaged: {reason}", path.display())
            }
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Why `Index::open` dropped the file and started over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reset {
    Version { found: u32 },
    Corrupt(String),
}

impl fmt::Display for Reset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reset::Version { found } => {
                write!(
                    f,
                    "it had schema version {found}, this Sigil uses {VERSION}"
                )
            }
            Reset::Corrupt(reason) => write!(f, "it was damaged ({reason})"),
        }
    }
}

/// The derived index in `state/index.sqlite`. `notes/` is the source of truth, so every
/// problem with this file is solved by deleting it and reading `notes/` again.
pub struct Index {
    pub(crate) conn: Connection,
    pub(crate) notes: PathBuf,
    pub(crate) file: PathBuf,
    reset: Option<Reset>,
}

enum Opened {
    Ready(Connection),
    Stale(u32),
}

impl Index {
    /// Opens the index, creating it if it is missing, and rebuilds the file once if it is
    /// damaged or from another schema version. It does not read `notes/`; `reconcile` does.
    pub fn open(paths: &Paths) -> Result<Index> {
        let file = Index::file(paths);
        std::fs::create_dir_all(&paths.state).map_err(Error::io(&paths.state))?;
        let (conn, reset) = match connect(&file) {
            Ok(Opened::Ready(conn)) => (conn, None),
            Ok(Opened::Stale(found)) => (reconnect(&file)?, Some(Reset::Version { found })),
            Err(Error::Corrupt { reason, .. }) => (reconnect(&file)?, Some(Reset::Corrupt(reason))),
            Err(error) => return Err(error),
        };
        Ok(Index {
            conn,
            notes: paths.notes.clone(),
            file,
            reset,
        })
    }

    /// Deletes the file and opens an empty one. The next `reconcile` reads every note.
    pub fn rebuild(paths: &Paths) -> Result<Index> {
        let file = Index::file(paths);
        std::fs::create_dir_all(&paths.state).map_err(Error::io(&paths.state))?;
        let conn = reconnect(&file)?;
        Ok(Index {
            conn,
            notes: paths.notes.clone(),
            file,
            reset: None,
        })
    }

    pub fn file(paths: &Paths) -> PathBuf {
        paths.state.join("index.sqlite")
    }

    pub fn reset(&self) -> Option<&Reset> {
        self.reset.as_ref()
    }
}

/// The frontmatter spelling of an enum such as `NoteKind`, so the index and the notes agree.
pub(crate) fn name<T: Serialize>(value: T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => unreachable!("kinds and intents serialize as strings"),
    }
}

pub(crate) fn parse<T: DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(name.to_owned())).ok()
}

/// Tags hold no whitespace, so one space joins them.
pub(crate) fn tags_column(tags: &[Tag]) -> String {
    tags.iter().map(Tag::as_str).collect::<Vec<_>>().join(" ")
}

fn reconnect(file: &Path) -> Result<Connection> {
    delete(file)?;
    match connect(file)? {
        Opened::Ready(conn) => Ok(conn),
        Opened::Stale(found) => Err(Error::Db {
            path: file.to_owned(),
            reason: format!("another process wrote schema version {found} while Sigil rebuilt it"),
        }),
    }
}

fn connect(file: &Path) -> Result<Opened> {
    let db = |e| Error::db(file)(e);
    let conn = Connection::open(file).map_err(db)?;
    let setup = || -> rusqlite::Result<bool> {
        conn.busy_timeout(BUSY_WAIT)?;
        conn.pragma_update_and_check(None, "journal_mode", "wal", |row| row.get::<_, String>(0))?;
        conn.pragma_update(None, "synchronous", "normal")?;
        let found: u32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        Ok(found == VERSION)
    };
    if setup().map_err(db)? {
        return Ok(Opened::Ready(conn));
    }
    let mut conn = conn;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db)?;
    let found: u32 = tx
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(db)?;
    match found {
        VERSION => {}
        0 => {
            tx.execute_batch(TABLES).map_err(db)?;
            tx.pragma_update(None, "user_version", VERSION)
                .map_err(db)?;
        }
        other => return Ok(Opened::Stale(other)),
    }
    tx.commit().map_err(db)?;
    Ok(Opened::Ready(conn))
}

fn delete(file: &Path) -> Result<()> {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut name = file.as_os_str().to_owned();
        name.push(suffix);
        match std::fs::remove_file(&name) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(Error::io(name)(e)),
            _ => {}
        }
    }
    Ok(())
}
