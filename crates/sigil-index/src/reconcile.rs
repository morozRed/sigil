use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use jiff::Timestamp;
use rusqlite::{Transaction, TransactionBehavior, params};
use sigil_core::frontmatter::{self, Parsed};
use sigil_core::{Intent, NoteId, NoteKind, Tag};

use crate::schema::{Error, Index, Result};

/// What one reconcile found. `notes` counts every Markdown file under `notes/`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    pub notes: usize,
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
    pub skipped: Vec<Skipped>,
}

/// A file the reconcile could not read. It stays out of the index, and the next reconcile
/// tries it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stat {
    mtime_ns: i64,
    size: i64,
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
    body: String,
}

impl Index {
    /// Walks `notes/` with one `stat` per file and re-reads only files whose
    /// `(path, mtime_ns, size)` differs from the index, in one transaction. A reconcile that
    /// finds no change writes nothing, so concurrent searches never wait on each other.
    pub fn reconcile(&mut self) -> Result<ReconcileReport> {
        let mut report = ReconcileReport::default();
        let disk = walk(&self.notes, &mut report.skipped)?;
        let known = self.known()?;
        report.notes = disk.len() + report.skipped.len();
        let changed: Vec<(&String, Stat)> = disk
            .iter()
            .filter(|(path, stat)| known.get(*path) != Some(stat))
            .map(|(path, stat)| (path, *stat))
            .collect();
        let removed: Vec<&String> = known.keys().filter(|p| !disk.contains_key(*p)).collect();
        if changed.is_empty() && removed.is_empty() {
            return Ok(report);
        }
        let rows: Vec<Result<Row, Skipped>> = changed
            .iter()
            .map(|(path, stat)| read(&self.notes, path, *stat))
            .collect();
        let db = |e| Error::db(&self.file)(e);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)?;
        for path in removed {
            forget(&tx, path).map_err(db)?;
            report.removed += 1;
        }
        for (row, (path, _)) in rows.into_iter().zip(&changed) {
            forget(&tx, path).map_err(db)?;
            match row {
                Ok(row) => {
                    insert(&tx, &row).map_err(db)?;
                    if known.contains_key(*path) {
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

    fn known(&self) -> Result<HashMap<String, Stat>> {
        let db = |e| Error::db(&self.file)(e);
        let mut statement = self
            .conn
            .prepare("SELECT path, mtime_ns, size FROM notes")
            .map_err(db)?;
        let rows = statement
            .query_map([], |row| {
                let stat = Stat {
                    mtime_ns: row.get(1)?,
                    size: row.get(2)?,
                };
                Ok((row.get(0)?, stat))
            })
            .map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }
}

/// Paths are relative to `notes/` and use `/`, so the index survives a moved home folder.
fn walk(notes: &Path, skipped: &mut Vec<Skipped>) -> Result<HashMap<String, Stat>> {
    let mut found = HashMap::new();
    let mut dirs = vec![notes.to_owned()];
    while let Some(dir) = dirs.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(Error::io(dir)(e)),
        };
        for entry in entries {
            let entry = entry.map_err(Error::io(&dir))?;
            let path = entry.path();
            if entry.file_name().as_encoded_bytes().starts_with(b".") {
                continue;
            }
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => dirs.push(path),
                Ok(kind) if kind.is_file() && path.extension().is_some_and(|e| e == "md") => {
                    let relative = path.strip_prefix(notes).expect("walked from notes/");
                    let (Some(relative), Ok(meta)) = (relative.to_str(), entry.metadata()) else {
                        skipped.push(Skipped {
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
    Ok(found)
}

/// A file with broken frontmatter is still the user's text, so it is indexed whole, like a
/// file with none. Only an unreadable file is skipped.
fn read(notes: &Path, path: &str, stat: Stat) -> Result<Row, Skipped> {
    let full = notes.join(path);
    let bytes = std::fs::read(&full).map_err(|e| Skipped {
        path: full.clone(),
        reason: e.to_string(),
    })?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let parsed = frontmatter::parse(&full, &text).unwrap_or(Parsed::Bare { body: text });
    let modified = Timestamp::from_nanosecond(stat.mtime_ns.into()).unwrap_or_default();
    let row = match parsed {
        Parsed::Note(note) => Row {
            path: path.to_owned(),
            stat,
            id: Some(note.id),
            kind: note.kind,
            intent: note.intent,
            created: note.created,
            tags: note.tags,
            app: note.context.map(|c| c.app),
            body: note.body,
        },
        other => Row {
            path: path.to_owned(),
            stat,
            id: other.id(),
            kind: NoteKind::Scrap,
            intent: None,
            created: other.id().map_or(modified, |id| id.created()),
            tags: Vec::new(),
            app: None,
            body: other.body().to_owned(),
        },
    };
    Ok(row)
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
        "INSERT INTO notes (path, mtime_ns, size, id, kind, intent, created, tags, app)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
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
    ])?;
    tx.prepare_cached(
        "INSERT INTO notes_fts (rowid, id, body, tags) VALUES (last_insert_rowid(), ?1, ?2, ?3)",
    )?
    .execute(params![id, row.body, tags])?;
    Ok(())
}

#[cfg(test)]
#[path = "reconcile_tests.rs"]
mod tests;
