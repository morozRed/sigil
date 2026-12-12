use std::fmt;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rusqlite::backup::{Backup, StepResult};
use rusqlite::config::DbConfig;
use rusqlite::{Connection, ErrorCode, TransactionBehavior};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sigil_core::{Paths, Tag};

use crate::reconcile::ReconcileReport;

/// Bump on any change to the tables below. A file at another version is rebuilt.
pub const VERSION: u32 = 4;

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
        app TEXT,
        source TEXT,
        first_line TEXT NOT NULL,
        edited TEXT,
        continues TEXT
    );
    CREATE INDEX IF NOT EXISTS notes_created ON notes(created);
    CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(id UNINDEXED, body, tags, place);
";

/// How long a process waits for another one's write, such as a cold rebuild of 10,000 notes
/// on a loaded Mac. A reconcile that waits longer searches the index as it stands.
const BUSY_WAIT: Duration = Duration::from_secs(30);

/// A rebuild leaves a WAL as big as the index while a reader holds the file open. After the
/// next checkpoint the WAL restarts and SQLite cuts it down to this size.
const WAL_SIZE_LIMIT: i64 = 1 << 20;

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
            if is_corrupt(&error) {
                Error::Corrupt { path, reason }
            } else {
                Error::Db { path, reason }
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

/// Why `Index` rebuilt the file from `notes/`.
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
/// problem with this file is solved by reading `notes/` again.
///
/// Other processes may have the file open at any time, so Sigil never deletes or replaces
/// it. A rebuild writes a fresh index into the same file as one SQLite write transaction:
/// every reader sees the old index or the new one, never a missing or half-built file.
pub struct Index {
    pub(crate) conn: Connection,
    pub(crate) notes: PathBuf,
    pub(crate) file: PathBuf,
    reset: Option<Reset>,
}

/// What `connect` found in the file.
enum Found {
    Ready,
    Stale(u32),
    Damaged(String),
}

/// An index brought up to date with `notes/`, and what `read` returned from it.
pub struct Fresh<T> {
    pub index: Index,
    pub report: ReconcileReport,
    pub value: T,
}

impl Index {
    /// Opens the index, reconciles it with `notes/` and runs `read` on it. When SQLite finds
    /// the file damaged at any of those steps, even in a page only a query reaches, it
    /// rebuilds the index from `notes/` and runs `read` once more. `index.reset()` says why.
    /// Racing processes that find the same damage rebuild it once.
    pub fn open_or_rebuild<T>(
        paths: &Paths,
        mut read: impl FnMut(&Index) -> Result<T>,
    ) -> Result<Fresh<T>> {
        let mut fresh = |mut index: Index| -> Result<Fresh<T>> {
            let report = index.reconcile()?;
            let value = read(&index)?;
            Ok(Fresh {
                index,
                report,
                value,
            })
        };
        let reason = match Index::open(paths).and_then(&mut fresh) {
            Err(Error::Corrupt { reason, .. }) => reason,
            done => return done,
        };
        let _lock = rebuild_lock(paths)?;
        match Index::open_locked(paths).and_then(|(mut index, report)| {
            let report = match report {
                Some(report) => report,
                None => index.reconcile()?,
            };
            let value = read(&index)?;
            Ok(Fresh {
                index,
                report,
                value,
            })
        }) {
            Err(Error::Corrupt { .. }) => {}
            repaired => return repaired,
        }
        let (mut index, report) = Index::rebuild_locked(paths)?;
        index.reset = Some(Reset::Corrupt(reason));
        let value = read(&index)?;
        Ok(Fresh {
            index,
            report,
            value,
        })
    }

    /// Opens the index, creating it if it is missing. When the file is damaged or from
    /// another schema version, it rebuilds the index from `notes/` first.
    pub fn open(paths: &Paths) -> Result<Index> {
        std::fs::create_dir_all(&paths.state).map_err(Error::io(&paths.state))?;
        if let (conn, Found::Ready) = connect(&Index::file(paths))? {
            return Ok(Index::new(conn, paths));
        }
        let _lock = rebuild_lock(paths)?;
        Index::open_locked(paths).map(|(index, _)| index)
    }

    /// Builds the index again from every note and writes it over the file in one
    /// transaction. Returns what the build read.
    pub fn rebuild(paths: &Paths) -> Result<(Index, ReconcileReport)> {
        std::fs::create_dir_all(&paths.state).map_err(Error::io(&paths.state))?;
        let _lock = rebuild_lock(paths)?;
        Index::rebuild_locked(paths)
    }

    pub fn file(paths: &Paths) -> PathBuf {
        paths.state.join("index.sqlite")
    }

    pub fn reset(&self) -> Option<&Reset> {
        self.reset.as_ref()
    }

    fn new(conn: Connection, paths: &Paths) -> Index {
        Index {
            conn,
            notes: paths.notes.clone(),
            file: Index::file(paths),
            reset: None,
        }
    }

    /// `open` for a caller holding the rebuild lock. Another process may have rebuilt the
    /// file while this one waited for the lock, so it looks again before it rebuilds.
    /// Returns `Some(report)` when a rebuild already reconciled `notes/`.
    fn open_locked(paths: &Paths) -> Result<(Index, Option<ReconcileReport>)> {
        let (conn, found) = connect(&Index::file(paths))?;
        let reset = match found {
            Found::Ready => return Ok((Index::new(conn, paths), None)),
            Found::Stale(found) => Reset::Version { found },
            Found::Damaged(reason) => Reset::Corrupt(reason),
        };
        let (mut index, report) = Index::refill(conn, paths)?;
        index.reset = Some(reset);
        Ok((index, Some(report)))
    }

    fn rebuild_locked(paths: &Paths) -> Result<(Index, ReconcileReport)> {
        let (conn, _) = connect(&Index::file(paths))?;
        Index::refill(conn, paths)
    }

    /// Reads every note into a private temporary database, then copies it over the live
    /// file with SQLite's backup API, which writes every page in one transaction through
    /// the file's own WAL. It never parses the old pages, so damage below the header does
    /// not stop it. The private database takes the live file's page size, because the
    /// backup refuses to write pages of another size into a WAL file.
    fn refill(mut live: Connection, paths: &Paths) -> Result<(Index, ReconcileReport)> {
        let file = Index::file(paths);
        let db = |e| Error::db(&file)(e);
        let size = match page_size(&live) {
            Ok(size) => size,
            Err(e) if is_damage(&e) => {
                reset(&live).map_err(db)?;
                page_size(&live).map_err(db)?
            }
            Err(e) => return Err(db(e)),
        };
        let private = Connection::open("").map_err(db)?;
        private.pragma_update(None, "page_size", size).map_err(db)?;
        let mut fresh = Index::new(private, paths);
        create(&mut fresh.conn).map_err(db)?;
        let report = fresh.reconcile()?;
        if let Err(e) = copy(&fresh.conn, &mut live) {
            if !is_damage(&e) {
                return Err(db(e));
            }
            reset(&live).map_err(db)?;
            copy(&fresh.conn, &mut live).map_err(db)?;
        }
        match setup(&mut live).map_err(db)? {
            VERSION => Ok((Index::new(live, paths), report)),
            other => Err(Error::Db {
                path: file.clone(),
                reason: format!(
                    "another process wrote schema version {other} while Sigil rebuilt it"
                ),
            }),
        }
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

/// Held while a process rebuilds the index, so processes that find the same damage rebuild
/// it once. The OS drops the lock when its holder exits, so a crash leaves nothing stale.
fn rebuild_lock(paths: &Paths) -> Result<File> {
    let path = paths.state.join("index.lock");
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(Error::io(&path))?;
    file.lock().map_err(Error::io(&path))?;
    Ok(file)
}

fn connect(file: &Path) -> Result<(Connection, Found)> {
    let db = |e| Error::db(file)(e);
    let mut conn = Connection::open(file).map_err(db)?;
    conn.busy_timeout(BUSY_WAIT).map_err(db)?;
    let found = match setup(&mut conn) {
        Ok(VERSION) => Found::Ready,
        Ok(other) => Found::Stale(other),
        Err(e) if is_corrupt(&e) => Found::Damaged(e.to_string()),
        Err(e) => return Err(db(e)),
    };
    Ok((conn, found))
}

/// Puts the file in WAL mode, creates the tables in an empty file, and returns the version
/// the file ends up at.
fn setup(conn: &mut Connection) -> rusqlite::Result<u32> {
    wal(conn)?;
    conn.pragma_update(None, "synchronous", "normal")?;
    conn.pragma_update(None, "journal_size_limit", WAL_SIZE_LIMIT)?;
    match version(conn)? {
        0 => match create(conn) {
            // A process that waited out another one's write still finds the tables it created.
            Err(e) if is_busy(&e) && version(conn)? == VERSION => Ok(VERSION),
            created => created,
        },
        found => Ok(found),
    }
}

/// Switching a new file to WAL needs an exclusive lock, and SQLite reports busy at once,
/// without the busy handler, while another process holds any lock on it. So this waits here.
fn wal(conn: &Connection) -> rusqlite::Result<()> {
    let deadline = Instant::now() + BUSY_WAIT;
    loop {
        match conn
            .pragma_update_and_check(None, "journal_mode", "wal", |row| row.get::<_, String>(0))
        {
            Err(e) if is_busy(&e) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            switched => return switched.map(drop),
        }
    }
}

/// Creates the tables in an empty file, and returns the version the file ends up at.
fn create(conn: &mut Connection) -> rusqlite::Result<u32> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let found = version(&tx)?;
    if found == 0 {
        tx.execute_batch(TABLES)?;
        tx.pragma_update(None, "user_version", VERSION)?;
        tx.commit()?;
        return Ok(VERSION);
    }
    Ok(found)
}

fn page_size(conn: &Connection) -> rusqlite::Result<u32> {
    conn.pragma_query_value(None, "page_size", |row| row.get(0))
}

fn version(conn: &Connection) -> rusqlite::Result<u32> {
    conn.pragma_query_value(None, "user_version", |row| row.get(0))
}

/// Writes every page of `from` over `to` in one write transaction on `to`.
fn copy(from: &Connection, to: &mut Connection) -> rusqlite::Result<()> {
    match Backup::new(from, to)?.step(-1)? {
        StepResult::Done => Ok(()),
        _ => Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
            Some("another process held the index for the whole wait".into()),
        )),
    }
}

/// Empties a file whose header SQLite cannot read, in place. SQLite documents this
/// sequence as working on any damaged file.
fn reset(conn: &Connection) -> rusqlite::Result<()> {
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_RESET_DATABASE, true)?;
    let vacuumed = conn.execute_batch("VACUUM");
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_RESET_DATABASE, false)?;
    vacuumed
}

/// Another process held the write lock for all of `BUSY_WAIT`.
pub(crate) fn is_busy(error: &rusqlite::Error) -> bool {
    error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy)
}

/// A header or page SQLite cannot use, or a page size the backup cannot write into the file.
fn is_damage(error: &rusqlite::Error) -> bool {
    is_corrupt(error) || error.sqlite_error_code() == Some(ErrorCode::ReadOnly)
}

fn is_corrupt(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
    )
}
