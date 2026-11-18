use std::path::PathBuf;

use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use rusqlite::types::Value;
use rusqlite::{Row, params_from_iter};
use serde::Serialize;
use sigil_core::{Intent, NoteId, NoteKind, Source, Tag};

use crate::schema::{Error, Index, Result, name, parse};

/// `terms` is the user's text as typed. Each word matches as a prefix, and every word must
/// match. FTS5 syntax in it is matched as literal text, never parsed. The other fields narrow
/// the hits: every tag must be on the note, its kind must be one of `kinds` when any are given,
/// and it must be created at or after `since` and before `until`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub terms: String,
    pub tags: Vec<Tag>,
    pub kinds: Vec<NoteKind>,
    pub since: Option<Timestamp>,
    pub until: Option<Timestamp>,
    pub limit: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hit {
    pub id: Option<NoteId>,
    pub path: PathBuf,
    pub created: Timestamp,
    pub kind: NoteKind,
    pub intent: Option<Intent>,
    pub tags: Vec<Tag>,
    pub app: Option<String>,
    /// Who wrote the note, such as `ingest:claude-code:<session>`. `None` for a file without
    /// Sigil frontmatter.
    pub source: Option<Source>,
    /// The body's first line with any text on it, as written: not trimmed, joined or cut.
    pub first_line: String,
    /// The file's mtime when the index last read it.
    pub modified: Timestamp,
    /// Part of the body on one line, cut at 160 characters: around the match for a search,
    /// the start of the body for a listing.
    pub snippet: String,
}

impl Hit {
    pub fn local_created(&self) -> Zoned {
        self.created.to_zoned(TimeZone::system())
    }
}

/// A JSON array of hits, for `sigil search --json`.
pub fn json(hits: &[Hit]) -> String {
    serde_json::to_string(hits).expect("hits are plain data")
}

const COLUMNS: &str =
    "n.id, n.path, n.created, n.kind, n.intent, n.tags, n.app, n.source, n.first_line, n.mtime_ns";
const SNIPPET_CHARS: usize = 160;

impl Index {
    /// Ranked by `bm25`, then newest first. Query only after `reconcile`.
    pub fn search(&self, query: &Query) -> Result<Vec<Hit>> {
        let Some(expression) = expression(&query.terms) else {
            if !query.terms.trim().is_empty() {
                return Ok(Vec::new());
            }
            return self.listed(query, Some(query.limit));
        };
        let mut sql = format!(
            "SELECT {COLUMNS}, snippet(notes_fts, 1, '', '', '…', 24)
             FROM notes_fts JOIN notes n ON n.doc = notes_fts.rowid
             WHERE notes_fts MATCH ?"
        );
        let mut params = vec![Value::Text(expression)];
        filter(query, &mut sql, &mut params);
        sql.push_str(
            " ORDER BY bm25(notes_fts), n.created DESC, substr(n.id, 1, 10) DESC, n.path LIMIT ?",
        );
        params.push(Value::Integer(query.limit as i64));
        self.hits(&sql, params)
    }

    /// The newest notes first.
    pub fn recent(&self, limit: usize) -> Result<Vec<Hit>> {
        self.listed(&Query::default(), Some(limit))
    }

    /// Every note created at or after `start`, newest first. Compares instants, so a note
    /// whose frontmatter names another UTC offset still lands on the right side of `start`.
    pub fn since(&self, start: Timestamp) -> Result<Vec<Hit>> {
        let query = Query {
            since: Some(start),
            ..Query::default()
        };
        self.listed(&query, None)
    }

    /// Every note created since the start of today in the Mac's time zone, newest first.
    pub fn today(&self) -> Result<Vec<Hit>> {
        self.since(day_start(&Zoned::now()))
    }

    fn listed(&self, query: &Query, limit: Option<usize>) -> Result<Vec<Hit>> {
        let mut sql = format!(
            "SELECT {COLUMNS}, substr(f.body, 1, {SNIPPET_CHARS} * 2)
             FROM notes n JOIN notes_fts f ON f.rowid = n.doc
             WHERE 1"
        );
        let mut params = Vec::new();
        filter(query, &mut sql, &mut params);
        sql.push_str(" ORDER BY n.created DESC, substr(n.id, 1, 10) DESC, n.path LIMIT ?");
        params.push(Value::Integer(limit.map_or(-1, |l| l as i64)));
        self.hits(&sql, params)
    }

    fn hits(&self, sql: &str, params: Vec<Value>) -> Result<Vec<Hit>> {
        let db = |e| Error::db(&self.file)(e);
        let mut statement = self.conn.prepare_cached(sql).map_err(db)?;
        let rows = statement
            .query_map(params_from_iter(params), |row| self.hit(row))
            .map_err(db)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db)
    }

    /// The index is derived and written only by `reconcile`, so a value it cannot read back
    /// falls back to a default instead of failing the search.
    fn hit(&self, row: &Row) -> rusqlite::Result<Hit> {
        let text = |at: usize| row.get::<_, Option<String>>(at);
        let path: String = row.get(1)?;
        let created = Timestamp::from_millisecond(row.get(2)?).unwrap_or_default();
        Ok(Hit {
            id: text(0)?.and_then(|id| id.parse().ok()),
            path: self.notes.join(path),
            created,
            kind: text(3)?.and_then(|k| parse(&k)).unwrap_or(NoteKind::Scrap),
            intent: text(4)?.and_then(|i| parse(&i)),
            tags: text(5)?
                .unwrap_or_default()
                .split_whitespace()
                .filter_map(|t| t.parse().ok())
                .collect(),
            app: text(6)?,
            source: text(7)?.and_then(|s| s.parse().ok()),
            first_line: text(8)?.unwrap_or_default(),
            modified: Timestamp::from_nanosecond(row.get::<_, i64>(9)?.into()).unwrap_or_default(),
            snippet: one_line(&text(10)?.unwrap_or_default()),
        })
    }
}

/// The first instant of `now`'s day in its zone. On a day whose midnight a daylight-saving
/// change skips, that is the first time the clock shows.
pub(crate) fn day_start(now: &Zoned) -> Timestamp {
    now.start_of_day()
        .map_or_else(|_| now.timestamp(), |day| day.timestamp())
}

fn expression(terms: &str) -> Option<String> {
    let words: Vec<String> = terms
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// Appends `AND` clauses for everything in `query` except its terms and limit. `created` holds
/// milliseconds since the epoch, so the time bounds compare instants.
fn filter(query: &Query, sql: &mut String, params: &mut Vec<Value>) {
    for tag in &query.tags {
        sql.push_str(" AND instr(' ' || lower(n.tags) || ' ', ' ' || lower(?) || ' ') > 0");
        params.push(Value::Text(tag.as_str().to_owned()));
    }
    if !query.kinds.is_empty() {
        let marks = vec!["?"; query.kinds.len()].join(", ");
        sql.push_str(&format!(" AND n.kind IN ({marks})"));
        params.extend(query.kinds.iter().map(|&kind| Value::Text(name(kind))));
    }
    if let Some(since) = query.since {
        sql.push_str(" AND n.created >= ?");
        params.push(Value::Integer(since.as_millisecond()));
    }
    if let Some(until) = query.until {
        sql.push_str(" AND n.created < ?");
        params.push(Value::Integer(until.as_millisecond()));
    }
}

fn one_line(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match joined.char_indices().nth(SNIPPET_CHARS) {
        Some((at, _)) => format!("{}…", &joined[..at]),
        None => joined,
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
