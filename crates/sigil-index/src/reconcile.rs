use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use jiff::Timestamp;
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use sigil_core::frontmatter::{self, Parsed};
use sigil_core::paths::hidden_component;
use sigil_core::{Intent, NoteId, NoteKind, Source, Tag};

use crate::schema::{Error, Index, Result, is_busy};

/// What one reconcile found. `notes` counts every Markdown file the walk reached under
/// `notes/`, and a folder it could not read is one entry in `skipped`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    pub notes: usize,
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
    pub skipped: Vec<Skipped>,
    /// Another process held the write lock for the whole wait, so this reconcile wrote
    /// nothing and searches read the index as that process last committed it.
    pub busy: bool,
}

/// A file or folder the reconcile could not read. Its notes stay out of the index, and the
/// next reconcile tries again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub path: PathBuf,
    pub reason: String,
}

impl Skipped {
    fn unreadable(path: PathBuf, error: &std::io::Error) -> Skipped {
        let reason = error.to_string();
        Skipped { path, reason }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stat {
    mtime_ns: i64,
    size: i64,
}

type Stats = HashMap<String, Stat>;

struct Diff<'a> {
    changed: Vec<(&'a str, Stat)>,
    removed: Vec<&'a str>,
}

struct Row {
    path: String,
    stat: Stat,
    id: Option<NoteId>,
    kind: NoteKind,
    intent: Option<Intent>,
    created: Timestamp,
    tags: Vec<Tag>,
    app: Option<String>,
    source: Option<Source>,
    place: String,
    edited: Option<String>,
    continues: Option<String>,
    body: String,
}

impl Index {
    /// Walks `notes/` with one `stat` per file and compares `(path, mtime_ns, size)` with the
    /// index. A reconcile that finds no change writes nothing and takes no lock. Otherwise it
    /// takes the write lock, compares again, and re-reads only the files that still differ, so
    /// a process that waited behind another one's rebuild finds the work done.
    pub fn reconcile(&mut self) -> Result<ReconcileReport> {
        let mut report = ReconcileReport::default();
        let disk = walk(&self.notes, &mut report);
        let db = |e| Error::db(&self.file)(e);
        let before = known(&self.conn).map_err(db)?;
        if diff(&disk, &before).is_empty() {
            return Ok(report);
        }
        let tx = match self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
        {
            Err(e) if is_busy(&e) => {
                report.busy = true;
                return Ok(report);
            }
            tx => tx.map_err(db)?,
        };
        let known = known(&tx).map_err(db)?;
        let diff = diff(&disk, &known);
        if diff.is_empty() {
            return Ok(report);
        }
        for path in diff.removed {
            forget(&tx, path).map_err(db)?;
            report.removed += 1;
        }
        for (path, stat) in diff.changed {
            let existed = known.contains_key(path);
            if existed {
                forget(&tx, path).map_err(db)?;
            }
            match read(&self.notes, path, stat) {
                Ok(row) => {
                    insert(&tx, &row).map_err(db)?;
                    if existed {
                        report.changed += 1;
                    } else {
                        report.added += 1;
                    }
                }
                Err(skipped) => report.skipped.push(skipped),
            }
        }
        tx.commit().map_err(db)?;
        Ok(report)
    }
}

impl Diff<'_> {
    fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.removed.is_empty()
    }
}

fn diff<'a>(disk: &'a Stats, known: &'a Stats) -> Diff<'a> {
    Diff {
        changed: disk
            .iter()
            .filter(|(path, stat)| known.get(*path) != Some(stat))
            .map(|(path, stat)| (path.as_str(), *stat))
            .collect(),
        removed: known
            .keys()
            .filter(|path| !disk.contains_key(*path))
            .map(String::as_str)
            .collect(),
    }
}

fn known(conn: &Connection) -> rusqlite::Result<Stats> {
    let mut statement = conn.prepare_cached("SELECT path, mtime_ns, size FROM notes")?;
    let rows = statement.query_map([], |row| {
        let stat = Stat {
            mtime_ns: row.get(1)?,
            size: row.get(2)?,
        };
        Ok((row.get(0)?, stat))
    })?;
    rows.collect()
}

/// Paths are relative to `notes/` and use `/`, so the index survives a moved home folder.
fn walk(notes: &Path, report: &mut ReconcileReport) -> Stats {
    let mut found = HashMap::new();
    let mut dirs = vec![notes.to_owned()];
    while let Some(dir) = dirs.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => {
                report.skipped.push(Skipped::unreadable(dir, &e));
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    report.skipped.push(Skipped::unreadable(dir, &e));
                    break;
                }
            };
            let path = entry.path();
            if hidden_component(&entry.file_name()) {
                continue;
            }
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => dirs.push(path),
                Ok(kind) if kind.is_file() && path.extension().is_some_and(|e| e == "md") => {
                    report.notes += 1;
                    let relative = path.strip_prefix(notes).expect("walked from notes/");
                    let (Some(relative), Ok(meta)) = (relative.to_str(), entry.metadata()) else {
                        report.skipped.push(Skipped {
                            path,
                            reason: "its name is not UTF-8, or it vanished during the walk".into(),
                        });
                        continue;
                    };
                    let mtime_ns = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_nanos() as i64);
                    let stat = Stat {
                        mtime_ns,
                        size: meta.len() as i64,
                    };
                    found.insert(relative.to_owned(), stat);
                }
                _ => {}
            }
        }
    }
    found
}

/// A file with broken frontmatter is still the user's text, so it is indexed whole, like a
/// file with none. Only an unreadable file is skipped.
fn read(notes: &Path, path: &str, stat: Stat) -> Result<Row, Skipped> {
    let full = notes.join(path);
    let bytes = std::fs::read(&full).map_err(|e| Skipped::unreadable(full.clone(), &e))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let parsed = frontmatter::parse(&full, &text).unwrap_or(Parsed::Bare { body: text });
    let modified = Timestamp::from_nanosecond(stat.mtime_ns.into()).unwrap_or_default();
    let row = match parsed {
        Parsed::Note(note) => {
            let (cwd, branch) = note.agent_location();
            let place = [cwd, branch]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            Row {
                path: path.to_owned(),
                stat,
                id: Some(note.id),
                kind: note.kind,
                intent: note.intent,
                created: note.created,
                tags: note.tags,
                app: note.context.map(|c| c.app),
                source: Some(note.source),
                place,
                continues: note
                    .extra
                    .get("continues")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned),
                edited: note
                    .extra
                    .get("edited")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned),
                body: note.body,
            }
        }
        other => Row {
            path: path.to_owned(),
            stat,
            id: other.id(),
            kind: NoteKind::Scrap,
            intent: None,
            created: other.id().map_or(modified, |id| id.created()),
            tags: Vec::new(),
            app: None,
            source: None,
            place: String::new(),
            edited: None,
            continues: None,
            body: other.body().to_owned(),
        },
    };
    Ok(row)
}

/// The first line with any text on it, exactly as written.
fn first_line(body: &str) -> &str {
    body.lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default()
}

fn forget(tx: &Transaction, path: &str) -> rusqlite::Result<()> {
    tx.prepare_cached(
        "DELETE FROM notes_fts WHERE rowid IN (SELECT doc FROM notes WHERE path = ?1)",
    )?
    .execute([path])?;
    tx.prepare_cached("DELETE FROM notes WHERE path = ?1")?
        .execute([path])?;
    Ok(())
}

fn insert(tx: &Transaction, row: &Row) -> rusqlite::Result<()> {
    let id = row.id.map(|id| id.to_string());
    let tags = crate::schema::tags_column(&row.tags);
    tx.prepare_cached(
        "INSERT INTO notes
         (path, mtime_ns, size, id, kind, intent, created, tags, app, source, first_line, edited, continues)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
    )?
    .execute(params![
        row.path,
        row.stat.mtime_ns,
        row.stat.size,
        id,
        crate::schema::name(row.kind),
        row.intent.map(crate::schema::name),
        row.created.as_millisecond(),
        tags,
        row.app,
        row.source.as_ref().map(Source::to_string),
        first_line(&row.body),
        row.edited,
        row.continues,
    ])?;
    tx.prepare_cached(
        "INSERT INTO notes_fts (rowid, id, body, tags, place)
         VALUES (last_insert_rowid(), ?1, ?2, ?3, ?4)",
    )?
    .execute(params![id, row.body, tags, row.place])?;
    Ok(())
}

#[cfg(test)]
#[path = "reconcile_tests.rs"]
mod tests;
