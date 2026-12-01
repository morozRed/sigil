//! How a state changes: a checked reply lands, a note is gone, or one counts as read unasked.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;

use super::super::reply::{Change, Delta, Handle, Op, StreamHandle, StreamOp};
use super::{Focus, NoteKey, Plan, State, Stream, StreamId, Thread, ThreadId};

impl State {
    /// Records a note as read without a batch, for one with nothing to say. Whether the state
    /// changed.
    pub fn mark_read(&mut self, key: NoteKey, stamp: Timestamp) -> bool {
        self.reduced.0.insert(key, stamp) != Some(stamp)
    }

    /// Forgets the notes that were read and are no longer `present`: their cites, the threads
    /// that rested on them alone, and the streams those threads leave empty. A note that comes
    /// back, as ⌘Z brings one, is new again. Whether anything changed. A cite of a note that
    /// was never read stays, since nothing says it was ever here.
    pub fn prune_missing(&mut self, present: &HashSet<NoteKey>) -> bool {
        let gone = self.reduced.forget_missing(present);
        if gone.is_empty() {
            return false;
        }
        let mut emptied = Vec::new();
        self.threads
            .retain_mut(|thread| match thread.cites.without(&gone) {
                Some(cites) => {
                    thread.cites = cites;
                    true
                }
                None => {
                    emptied.extend(thread.stream);
                    false
                }
            });
        let threads = &self.threads;
        self.streams.retain(|stream| {
            !emptied.contains(&stream.id) || threads.iter().any(|t| t.stream == Some(stream.id))
        });
        let known = |id: &ThreadId| threads.iter().any(|thread| thread.id == *id);
        self.focus = self.focus.take().filter(|focus| known(&focus.thread));
        if let Some(plan) = &mut self.plan {
            plan.items.retain(known);
        }
        true
    }

    /// Applies a parsed reply that lands at `at`, and records the notes its batch read. A
    /// `Delta` is already checked against what the prompt showed, so this cannot fail. Ids come
    /// from `next_stream` / `next_thread` and cites dedup by note, so a replay over the same notes
    /// repeats exactly.
    pub fn apply(&mut self, delta: Delta, at: Timestamp) {
        for note in &delta.read {
            self.reduced.0.insert(note.cite.key.clone(), note.stamp);
        }
        let mut minted_streams = HashMap::new();
        let mut merging = Vec::new();
        for op in delta.streams {
            match op {
                StreamOp::Open {
                    key,
                    name,
                    gist,
                    status,
                } => {
                    let id = StreamId(self.next_stream);
                    self.next_stream += 1;
                    minted_streams.insert(key, id);
                    self.streams.push(Stream {
                        id,
                        name,
                        gist,
                        status,
                    });
                }
                StreamOp::Update {
                    id,
                    name,
                    gist,
                    status,
                } => {
                    let Some(stream) = self.streams.iter_mut().find(|s| s.id == id) else {
                        continue;
                    };
                    if let Some(name) = name {
                        stream.name = name;
                    }
                    gist.apply(&mut stream.gist);
                    if let Some(status) = status {
                        stream.status = status;
                    }
                }
                // A merge can target a stream the reply opens further down.
                StreamOp::Merge { from, into } => merging.push((from, into)),
            }
        }
        let merges: Vec<(StreamId, StreamId)> = merging
            .into_iter()
            .filter_map(|(from, into)| match into {
                StreamHandle::Existing(id) => Some((from, id)),
                StreamHandle::New(key) => minted_streams.get(&key).map(|&id| (from, id)),
            })
            .collect();
        let redirect = self.merge_streams(&merges);
        let streams = &self.streams;
        let resolve_stream = |handle: &StreamHandle| {
            let id = match handle {
                StreamHandle::Existing(id) => follow(&redirect, *id),
                StreamHandle::New(key) => follow(&redirect, *minted_streams.get(key)?),
            };
            streams
                .binary_search_by_key(&id, |s| s.id)
                .is_ok()
                .then_some(id)
        };
        let mut minted = HashMap::new();
        for op in delta.ops {
            match op {
                Op::Open {
                    key,
                    title,
                    status,
                    with,
                    stream,
                    next,
                    due,
                    cites,
                } => {
                    let id = ThreadId(self.next_thread);
                    self.next_thread += 1;
                    minted.insert(key, id);
                    // A thread only sessions speak for never joins a stream of the user's.
                    let stream = stream.filter(|_| cites.has_capture());
                    self.threads.push(Thread {
                        id,
                        title,
                        status,
                        with,
                        stream: stream.as_ref().and_then(resolve_stream),
                        next,
                        due,
                        cites,
                    });
                }
                Op::Update {
                    id,
                    title,
                    status,
                    with,
                    stream,
                    next,
                    due,
                    cites,
                } => {
                    let resolved_stream = match &stream {
                        Change::Keep => Change::Keep,
                        Change::Clear => Change::Clear,
                        Change::Set(handle) => match resolve_stream(handle) {
                            Some(sid) => Change::Set(sid),
                            None => Change::Keep,
                        },
                    };
                    let Some(thread) = self.threads.iter_mut().find(|t| t.id == id) else {
                        continue;
                    };
                    if let Some(title) = title {
                        thread.title = title;
                    }
                    if let Some(status) = status {
                        thread.status = status;
                    }
                    if let Some(with) = with {
                        thread.with = with;
                    }
                    next.apply(&mut thread.next);
                    due.apply(&mut thread.due);
                    for cite in Vec::from(cites) {
                        thread.cites.add(cite);
                    }
                    if !matches!(resolved_stream, Change::Set(_)) || thread.cites.has_capture() {
                        resolved_stream.apply(&mut thread.stream);
                    }
                }
            }
        }
        let resolve = |handle: &Handle| match handle {
            Handle::Existing(id) => self.thread(*id).map(|thread| thread.id),
            Handle::New(key) => minted.get(key).copied(),
        };
        let focus = match &delta.focus {
            Change::Keep => self.focus.clone(),
            Change::Clear => None,
            Change::Set(handle) => resolve(handle)
                .map(|thread| Focus {
                    thread,
                    on: delta.day,
                })
                .or(self.focus.clone()),
        };
        let plan = match &delta.plan {
            Change::Keep => self.plan.clone(),
            Change::Clear => None,
            Change::Set(draft) => {
                let mut items = Vec::new();
                for id in draft.items.iter().filter_map(resolve) {
                    if !items.contains(&id) {
                        items.push(id);
                    }
                }
                Some(Plan {
                    day: draft.day,
                    items,
                })
            }
        };
        self.focus = focus;
        self.plan = plan;
        self.updated = Some(at);
    }

    /// Folds each `from` stream into its target, and returns where each merged one went.
    fn merge_streams(&mut self, merges: &[(StreamId, StreamId)]) -> HashMap<StreamId, StreamId> {
        let mut redirect = HashMap::new();
        for &(from, into) in merges {
            let into = follow(&redirect, into);
            if from == into || self.stream(from).is_none() || self.stream(into).is_none() {
                continue;
            }
            for thread in &mut self.threads {
                if thread.stream == Some(from) {
                    thread.stream = Some(into);
                }
            }
            self.streams.retain(|stream| stream.id != from);
            redirect.insert(from, into);
        }
        redirect
    }
}

/// Where a stream's threads went. A merge never targets a stream already folded away, so this
/// ends.
fn follow(redirect: &HashMap<StreamId, StreamId>, mut id: StreamId) -> StreamId {
    while let Some(&next) = redirect.get(&id) {
        id = next;
    }
    id
}
