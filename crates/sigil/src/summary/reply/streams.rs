//! The stream items of a reply: what one opens, changes or folds into another.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;

use super::{Change, Seen, StreamHandle, change, parse_cites, present};
use crate::summary::state::{Author, Short, StreamId, StreamStatus, number};

#[derive(Debug)]
pub enum StreamOp {
    Open {
        key: u32,
        name: Short<32>,
        gist: Option<Short<90>>,
        status: StreamStatus,
    },
    Update {
        id: StreamId,
        name: Option<Short<32>>,
        gist: Change<Short<90>>,
        status: Option<StreamStatus>,
    },
    /// Moves every thread of `from` to `into` and removes `from`.
    Merge { from: StreamId, into: StreamHandle },
}

#[derive(Deserialize)]
struct WireStream {
    id: String,
    name: Option<String>,
    #[serde(default, deserialize_with = "present")]
    gist: Option<Option<String>>,
    /// Any JSON, so an odd value drops itself and not the item.
    status: Option<Value>,
    merge_into: Option<Value>,
    #[serde(default)]
    cite: Vec<String>,
}

/// A merge an item asked for, checked once every item has said which streams it opens.
struct Asked {
    from: StreamId,
    into: Value,
    author: Author,
}

/// The ops the stream items ask, and the keys of the streams they open. Only a capture parks,
/// resumes or merges a stream, or gives it a gist.
pub(super) fn parse(
    items: &[Value],
    seen: &Seen,
    dropped: &mut Vec<String>,
) -> (Vec<StreamOp>, BTreeSet<u32>) {
    let mut ops = Vec::new();
    let mut opened = BTreeSet::new();
    let mut merges = Vec::new();
    for item in items {
        match stream_op(item, seen, &mut opened, dropped) {
            Ok((mut op, author, merge_into)) => {
                if author == Author::Agent {
                    strip_agent_gist(&mut op, dropped);
                }
                match (&op, merge_into) {
                    (StreamOp::Update { id, .. }, Some(into)) => merges.push(Asked {
                        from: *id,
                        into,
                        author,
                    }),
                    (StreamOp::Open { key, .. }, Some(_)) => {
                        dropped.push(format!("~{key}: a new stream cannot merge"));
                    }
                    _ => {}
                }
                ops.push(op);
            }
            Err(why) => dropped.push(why),
        }
    }
    let mut moved: BTreeMap<StreamHandle, StreamHandle> = BTreeMap::new();
    for Asked { from, into, author } in merges {
        let target = into
            .as_str()
            .and_then(stream_handle)
            .filter(|handle| match handle {
                StreamHandle::Existing(id) => seen.streams.contains_key(id),
                StreamHandle::New(key) => opened.contains(key),
            });
        let Some(target) = target else {
            dropped.push(format!("{from}: no stream to merge into in {into}"));
            continue;
        };
        let mut end = target;
        while let Some(&next) = moved.get(&end) {
            end = next;
        }
        let source = StreamHandle::Existing(from);
        if author == Author::Agent {
            dropped.push(format!("{from}: merge from a session alone"));
        } else if end == source || moved.contains_key(&source) {
            dropped.push(format!("{from}: merge into {into} loops or repeats"));
        } else {
            moved.insert(source, end);
            ops.push(StreamOp::Merge { from, into: target });
        }
    }
    (ops, opened)
}

/// What one item asks, who wrote the notes it cites, and what it asked to merge into.
fn stream_op(
    item: &Value,
    seen: &Seen,
    opened: &mut BTreeSet<u32>,
    dropped: &mut Vec<String>,
) -> Result<(StreamOp, Author, Option<Value>), String> {
    let wire: WireStream =
        serde_json::from_value(item.clone()).map_err(|error| format!("{item}: {error}"))?;
    let id = &wire.id;
    let (_, _, author) = parse_cites(id, &wire.cite, seen)?;
    let name = match &wire.name {
        None => None,
        Some(name) => Some(Short::parse(name).ok_or_else(|| format!("{id}: empty stream name"))?),
    };
    let gist = change(wire.gist).ok_or_else(|| format!("{id}: empty stream gist"))?;
    let status = stream_status(wire.status.as_ref(), id, author, dropped);
    let merge_into = wire.merge_into;
    match stream_handle(id) {
        Some(StreamHandle::New(key)) => {
            if !opened.insert(key) {
                return Err(format!("{id}: stream opened twice"));
            }
            let name = name.ok_or_else(|| format!("{id}: a new stream needs a name"))?;
            Ok((
                StreamOp::Open {
                    key,
                    name,
                    gist: gist.set(),
                    status: status.unwrap_or_default(),
                },
                author,
                merge_into,
            ))
        }
        Some(StreamHandle::Existing(stream)) if seen.streams.contains_key(&stream) => Ok((
            StreamOp::Update {
                id: stream,
                name,
                gist,
                status,
            },
            author,
            merge_into,
        )),
        _ => Err(format!("{id}: not a stream the prompt showed")),
    }
}

fn strip_agent_gist(op: &mut StreamOp, dropped: &mut Vec<String>) {
    match op {
        StreamOp::Open { key, gist, .. } => {
            if gist.take().is_some() {
                dropped.push(format!("~{key}: gist from a session alone"));
            }
        }
        StreamOp::Update { id, gist, .. } => {
            if matches!(gist, Change::Set(_)) {
                *gist = Change::Keep;
                dropped.push(format!("{id}: gist from a session alone"));
            }
        }
        StreamOp::Merge { .. } => {}
    }
}

/// The status an item sets, when it is one a capture backs.
fn stream_status(
    wire: Option<&Value>,
    id: &str,
    author: Author,
    dropped: &mut Vec<String>,
) -> Option<StreamStatus> {
    let wire = wire?;
    let status = wire
        .as_str()
        .and_then(|name| match name.trim().to_ascii_lowercase().as_str() {
            "active" => Some(StreamStatus::Active),
            "parked" => Some(StreamStatus::Parked),
            _ => None,
        });
    match status {
        None => dropped.push(format!("{id}: stream status {wire}")),
        Some(_) if author == Author::Agent => {
            dropped.push(format!("{id}: stream status from a session alone"));
        }
        Some(status) => return Some(status),
    }
    None
}

pub(super) fn stream_handle(text: &str) -> Option<StreamHandle> {
    let text = text.trim();
    match text.strip_prefix('~') {
        Some(key) => number(key).map(StreamHandle::New),
        None => StreamId::parse(text).map(StreamHandle::Existing),
    }
}
