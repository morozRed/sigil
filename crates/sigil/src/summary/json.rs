//! `sigil summary --json`: the briefing for other programs, each thread with what the state knows
//! of it beyond the words on screen.

use jiff::Timestamp;
use jiff::civil::Date;
use serde::Serialize;

use super::state::{NoteKey, NoteRef, State, StreamId, StreamStatus, ThreadId};
use super::view::{Published, StreamRow, ThreadRow};

#[derive(Serialize)]
struct Summary<'a> {
    as_of: Option<&'a str>,
    updated: Option<Timestamp>,
    headline: &'a str,
    waiting: &'a [String],
    streams: Vec<Stream<'a>>,
    parked: Vec<Stream<'a>>,
    landed: Vec<Landed<'a>>,
    resting: Vec<Thread<'a>>,
}

/// A stream, or with a null `id` one thread that belongs to none.
#[derive(Serialize)]
struct Stream<'a> {
    id: Option<String>,
    name: &'a str,
    gist: &'a str,
    status: StreamStatus,
    meta: &'a str,
    threads: Vec<Thread<'a>>,
}

#[derive(Serialize)]
struct Thread<'a> {
    id: String,
    title: &'a str,
    status: &'static str,
    meta: &'a str,
    detail: &'a str,
    with: String,
    due: Option<Date>,
    latest_capture: Option<&'a NoteKey>,
    cites: Vec<&'a NoteRef>,
}

#[derive(Serialize)]
struct Landed<'a> {
    title: &'a str,
    when: &'a str,
}

/// One JSON object and a newline. `published` must be derived from `state`.
pub fn render(state: &State, published: &Published) -> String {
    let brief = &published.brief;
    let summary = Summary {
        as_of: published.as_of.as_deref(),
        updated: published.updated,
        headline: &brief.headline,
        waiting: &brief.waiting,
        streams: streams(state, &brief.streams),
        parked: streams(state, &brief.parked),
        landed: brief
            .landed
            .iter()
            .map(|item| Landed {
                title: &item.title,
                when: &item.when,
            })
            .collect(),
        resting: threads(state, &brief.resting),
    };
    let json = serde_json::to_string_pretty(&summary).expect("the summary serializes");
    format!("{json}\n")
}

fn streams<'a>(state: &'a State, rows: &'a [StreamRow]) -> Vec<Stream<'a>> {
    rows.iter().map(|row| stream(state, row)).collect()
}

fn threads<'a>(state: &'a State, rows: &'a [ThreadRow]) -> Vec<Thread<'a>> {
    rows.iter().filter_map(|row| thread(state, row)).collect()
}

fn stream<'a>(state: &'a State, row: &'a StreamRow) -> Stream<'a> {
    let id: Option<StreamId> = row.stream;
    Stream {
        id: id.map(|id| id.to_string()),
        name: &row.name,
        gist: &row.gist,
        status: id
            .and_then(|id| state.stream(id))
            .map_or_else(StreamStatus::default, |stream| stream.status),
        meta: &row.meta,
        threads: row
            .standalone
            .iter()
            .chain(&row.threads)
            .filter_map(|row| thread(state, row))
            .collect(),
    }
}

fn thread<'a>(state: &'a State, row: &'a ThreadRow) -> Option<Thread<'a>> {
    let id: ThreadId = row.id;
    let known = state.thread(id)?;
    Some(Thread {
        id: id.to_string(),
        title: &row.title,
        status: known.status.name(),
        meta: &row.meta,
        detail: &row.detail,
        with: known.with.label().to_owned(),
        due: known.due,
        latest_capture: row.latest_capture.as_ref(),
        cites: known.cites.iter().collect(),
    })
}
