//! The agent's side of a batch: the shape it must reply in, and the parse that turns a reply into
//! a `Delta` the state can apply. The contract text and its parser live together, so a prompt
//! override can change the agent's judgment but never what the parser accepts.

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::CloseKind;
use super::state::{
    Author, Ball, Cites, Next, NoteRef, Short, Status, StreamId, Thread, ThreadId, number,
};
pub use streams::StreamOp;
use streams::stream_handle;

mod streams;

/// Appended after the user's prompt. Placeholders only, so there is no sample to copy.
pub const CONTRACT: &str = r#"# Reply
Reply with one JSON object and nothing else:
{
  "streams": [
    {"id": "<sN of a stream you track, or ~1, ~2 for a new stream>", "name": "<short area or project name>", "gist": "<where this stream stands in under 12 words, from captures only, or null>", "status": "<active or parked>", "merge_into": "<sN or ~k that takes over this sN stream and its threads>", "cite": ["<nK of each new note the change rests on>"]}
  ],
  "threads": [
    {"id": "<tN of a thread you track, or +1, +2 for a new thread>", "title": "<a few words naming the work>", "status": "<open, doing, done or dropped>", "with": "<you, agent, or a person's name>", "stream": "<sN or ~k, or null>", "next": "<the next step in a few words, or null to clear it>", "due": "<the YYYY-MM-DD day it is due, counted from the date of the note that says it, or null to clear it>", "cite": ["<nK of each new note the change rests on>"]}
  ],
  "now": "<tN or +k the user is working on now, or null when nothing is>",
  "plan": {"day": "<YYYY-MM-DD>", "items": ["<tN or +k, in the order the user means to do them>"]}
}
- List only the streams and threads the new notes change. Anything you leave out stays as it is.
- Each stream and thread item cites at least one nK from the new notes. An item without a cite is ignored.
- A new stream ("~k") needs "name". A new thread ("+k") needs "title" and "status". An existing item ("sN" or "tN") takes only the keys that change.
- "status" and "merge_into" count only on a stream item that cites a captured note. "merge_into" removes the sN stream it is on, so leave it out unless two streams are the same work.
- A key you leave out keeps its value. null clears "gist", "stream", "next", "due", "now" or "plan", and resets "with" to "you".
- "now" names a thread that this reply updates or opens with a cite of a captured note. A "now" backed only by agent sessions is ignored.
- "plan" replaces the whole plan. Leave it out to keep the plan as it is. A plan with no items keeps it too.
- An item that cites only agent sessions never sets "doing", "next", "gist" or "with: you", and never changes the status of a thread the user closed. A new thread that cites only agent sessions joins no stream.
- When the new notes change nothing, reply {"threads": []}."#;

/// What one prompt showed the agent: the only streams, threads and notes its reply may name.
pub struct Seen {
    pub streams: BTreeMap<StreamId, String>,
    pub threads: BTreeMap<ThreadId, Standing>,
    /// `n1` is the first.
    pub notes: Vec<NewNote>,
    pub zone: TimeZone,
    /// The local day of the batch's newest note, the day a new focus is set on.
    pub day: Date,
}

/// What a reply needs to know of a thread its prompt showed.
#[derive(Clone, Debug)]
pub struct Standing {
    pub title: String,
    pub live: bool,
    /// Some capture cites it, so it is the user's work and not only an agent's account of it.
    pub from_user: bool,
    /// The user closed it, so only another capture changes its status.
    pub closed_by_user: bool,
}

impl Standing {
    pub fn of(thread: &Thread) -> Standing {
        Standing {
            title: thread.title.as_str().to_owned(),
            live: thread.status.live(),
            from_user: thread.cites.has_capture(),
            closed_by_user: thread.status.closed_by_user(),
        }
    }
}

/// A note one prompt showed as new.
#[derive(Clone, Debug)]
pub struct NewNote {
    /// What a thread that rests on it cites.
    pub cite: NoteRef,
    /// When it became new: a capture's `created` or later `edited`, a session's mtime. A status
    /// change it carries happened then.
    pub stamp: Timestamp,
    /// The close kind and title a "Done: <title>" or "Dropped: <title>" capture names.
    pub(crate) closes: Option<(CloseKind, String)>,
    pub(crate) parent_threads: Option<Vec<ThreadId>>,
}

/// A reply checked against what its prompt showed: every id resolved, every cite a note of this
/// batch, every string short.
#[derive(Debug)]
pub struct Delta {
    pub streams: Vec<StreamOp>,
    pub ops: Vec<Op>,
    pub focus: Change<Handle>,
    pub plan: Change<PlanDraft>,
    pub day: Date,
    /// The notes the batch read, which the state records as reduced.
    pub read: Vec<NewNote>,
    /// Why each left-out item was left out.
    pub dropped: Vec<String>,
}

#[derive(Debug)]
pub enum Op {
    Open {
        key: u32,
        title: Short<100>,
        status: Status,
        with: Ball,
        stream: Option<StreamHandle>,
        next: Option<Next>,
        due: Option<jiff::civil::Date>,
        cites: Cites,
    },
    Update {
        id: ThreadId,
        title: Option<Short<100>>,
        status: Option<Status>,
        with: Option<Ball>,
        stream: Change<StreamHandle>,
        next: Change<Next>,
        due: Change<jiff::civil::Date>,
        cites: Cites,
    },
}

/// A key left out keeps its value, `null` clears it.
#[derive(Debug, PartialEq)]
pub enum Change<T> {
    Keep,
    Clear,
    Set(T),
}

impl<T> Change<T> {
    pub fn apply(self, value: &mut Option<T>) {
        match self {
            Change::Keep => {}
            Change::Clear => *value = None,
            Change::Set(set) => *value = Some(set),
        }
    }

    /// What a new item starts with: only a set value.
    fn set(self) -> Option<T> {
        match self {
            Change::Set(value) => Some(value),
            Change::Keep | Change::Clear => None,
        }
    }
}

/// A thread a reply names: one from the state (`t4`) or one it opens (`+1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Handle {
    Existing(ThreadId),
    New(u32),
}

/// A stream a reply names: one from the state (`s1`) or one it opens (`~1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StreamHandle {
    Existing(StreamId),
    New(u32),
}

#[derive(Debug, PartialEq)]
pub struct PlanDraft {
    pub day: Date,
    pub items: Vec<Handle>,
}

#[derive(Deserialize)]
struct WireThread {
    id: String,
    title: Option<String>,
    status: Option<String>,
    #[serde(default, deserialize_with = "present")]
    with: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    stream: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    next: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    due: Option<Option<String>>,
    #[serde(default)]
    cite: Vec<String>,
}

/// Tells `null` (`Some(None)`) from a missing key (`None`, through `default`).
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}

impl Delta {
    /// The trust boundary. Reads the outermost `{…}`, so a fenced reply or a stray sentence
    /// still parses. Captures outrank agent sessions here, whatever the reply says.
    pub fn parse(text: &str, seen: &Seen) -> Result<Delta, String> {
        let object = outermost(text)
            .and_then(|json| serde_json::from_str::<Value>(json).ok())
            .filter(Value::is_object)
            .ok_or("the summary agent's reply has no JSON object")?;
        let mut delta = Delta {
            streams: Vec::new(),
            ops: Vec::new(),
            focus: Change::Keep,
            plan: Change::Keep,
            day: seen.day,
            read: seen.notes.clone(),
            dropped: Vec::new(),
        };
        let stream_items = object.get("streams").and_then(Value::as_array);
        let stream_items = stream_items.map_or(&[][..], Vec::as_slice);
        let opened_streams;
        (delta.streams, opened_streams) = streams::parse(stream_items, seen, &mut delta.dropped);
        let mut opened = BTreeSet::new();
        let mut heard = BTreeSet::new();
        let items = object.get("threads").and_then(Value::as_array);
        for item in items.into_iter().flatten() {
            match op(item, seen, &opened_streams, &mut opened) {
                Ok((handle, mut op, author)) => {
                    if author == Author::User {
                        heard.insert(handle);
                    }
                    author.heed(&mut op, seen, &mut delta.dropped);
                    delta.ops.push(op);
                }
                Err(why) => delta.dropped.push(why),
            }
        }
        let known = |handle: &Handle| match handle {
            Handle::Existing(id) => seen.threads.contains_key(id),
            Handle::New(key) => opened.contains(key),
        };
        let named = |value: &Value| value.as_str().and_then(handle).filter(known);
        let from_user = |handle: &Handle| {
            heard.contains(handle)
                || matches!(handle, Handle::Existing(id) if seen.threads[id].from_user)
        };
        let mut unbacked = Vec::new();
        delta.focus = match object.get("now") {
            None => Change::Keep,
            Some(Value::Null) => Change::Clear,
            Some(value) => match named(value) {
                Some(handle) if heard.contains(&handle) => Change::Set(handle),
                Some(_) => {
                    unbacked.push(format!("now: {value} cites no capture in this reply"));
                    Change::Keep
                }
                None => {
                    delta
                        .dropped
                        .push(format!("now: no thread it may name in {value}"));
                    Change::Keep
                }
            },
        };
        let captured = seen.notes.iter().any(|n| n.cite.author == Author::User);
        delta.plan = match object.get("plan") {
            None => Change::Keep,
            Some(Value::Null) => Change::Clear,
            Some(plan) if !captured => {
                unbacked.push(format!("plan: only agent sessions are new, in {plan}"));
                Change::Keep
            }
            Some(plan) => {
                let wire = plan["items"].as_array().map_or(&[][..], Vec::as_slice);
                let items: Vec<Handle> = wire.iter().filter_map(named).filter(from_user).collect();
                match plan["day"].as_str().and_then(|day| day.parse().ok()) {
                    None => {
                        delta.dropped.push(format!("plan: no day in {plan}"));
                        Change::Keep
                    }
                    Some(_) if items.is_empty() => {
                        if !wire.is_empty() {
                            delta
                                .dropped
                                .push(format!("plan: no thread it may name in {plan}"));
                        }
                        Change::Keep
                    }
                    Some(day) => Change::Set(PlanDraft { day, items }),
                }
            }
        };
        delta.ops.extend(closes(seen));
        let nothing_kept = delta.streams.is_empty()
            && delta.ops.is_empty()
            && matches!(delta.focus, Change::Keep)
            && matches!(delta.plan, Change::Keep);
        if nothing_kept && !delta.dropped.is_empty() {
            return Err(format!(
                "none of the summary agent's reply was usable: {}",
                delta.dropped.join("; ")
            ));
        }
        delta.dropped.extend(unbacked);
        Ok(delta)
    }
}

fn parse_cites(
    id: &str,
    labels: &[String],
    seen: &Seen,
) -> Result<(Cites, Timestamp, Author), String> {
    let mut refs = Vec::new();
    let mut changed = Timestamp::MIN;
    for label in labels {
        let at = label
            .trim_matches(['[', ']'])
            .strip_prefix('n')
            .and_then(number);
        let cite = at
            .and_then(|at| seen.notes.get((at as usize).checked_sub(1)?))
            .ok_or_else(|| format!("{id}: cites {label}, which is not a new note"))?;
        changed = changed.max(cite.stamp);
        refs.push(cite.cite.clone());
    }
    let author = refs.iter().map(|cite| cite.author).max();
    let cites = Cites::try_from(refs).map_err(|_| format!("{id}: cites no note"))?;
    Ok((cites, changed, author.expect("cites hold a note")))
}

/// What one thread item asks, the thread it names, and who wrote the notes it cites: the user when
/// any of them is a capture.
fn op(
    item: &Value,
    seen: &Seen,
    opened_streams: &BTreeSet<u32>,
    opened: &mut BTreeSet<u32>,
) -> Result<(Handle, Op, Author), String> {
    let wire: WireThread =
        serde_json::from_value(item.clone()).map_err(|error| format!("{item}: {error}"))?;
    let id = &wire.id;
    let (cites, changed, author) = parse_cites(id, &wire.cite, seen)?;
    let closed = changed.to_zoned(seen.zone.clone()).date();
    let status = match wire.status.as_deref().map(str::trim) {
        None => None,
        Some(name) => {
            Some(status(name, closed, author).ok_or_else(|| format!("{id}: status {name}"))?)
        }
    };
    let title = match &wire.title {
        None => None,
        Some(title) => Some(Short::parse(title).ok_or_else(|| format!("{id}: empty title"))?),
    };
    let with = ball_change(wire.with);
    let stream = stream_change(wire.stream, seen, opened_streams);
    let next = change(wire.next).ok_or_else(|| format!("{id}: empty next"))?;
    let due = due_change(wire.due);
    match handle(id) {
        Some(Handle::New(key)) => {
            if !opened.insert(key) {
                return Err(format!("{id}: opened twice"));
            }
            let (Some(title), Some(status)) = (title, status) else {
                return Err(format!("{id}: a new thread needs a title and a status"));
            };
            let op = Op::Open {
                key,
                title,
                status,
                with: with.unwrap_or_default(),
                stream: stream.set(),
                next: next.set(),
                due: due.set(),
                cites,
            };
            Ok((Handle::New(key), op, author))
        }
        Some(Handle::Existing(thread)) if seen.threads.contains_key(&thread) => {
            let op = Op::Update {
                id: thread,
                title,
                status,
                with,
                stream,
                next,
                due,
                cites,
            };
            Ok((Handle::Existing(thread), op, author))
        }
        _ => Err(format!("{id}: not a thread the prompt showed")),
    }
}

fn handle(text: &str) -> Option<Handle> {
    let text = text.trim();
    match text.strip_prefix('+') {
        Some(key) => number(key).map(Handle::New),
        None => ThreadId::parse(text).map(Handle::Existing),
    }
}

fn stream_change(
    wire: Option<Option<String>>,
    seen: &Seen,
    opened: &BTreeSet<u32>,
) -> Change<StreamHandle> {
    match wire {
        None => Change::Keep,
        Some(None) => Change::Clear,
        Some(Some(raw)) => match stream_handle(&raw) {
            Some(StreamHandle::Existing(id)) if seen.streams.contains_key(&id) => {
                Change::Set(StreamHandle::Existing(id))
            }
            Some(StreamHandle::New(key)) if opened.contains(&key) => {
                Change::Set(StreamHandle::New(key))
            }
            _ => Change::Keep,
        },
    }
}

fn ball_change(wire: Option<Option<String>>) -> Option<Ball> {
    match wire {
        None => None,
        Some(None) => Some(Ball::You),
        Some(Some(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("you") {
                Some(Ball::You)
            } else if trimmed.eq_ignore_ascii_case("agent")
                || trimmed.eq_ignore_ascii_case("agents")
            {
                Some(Ball::Agent)
            } else {
                Short::parse(trimmed).map(Ball::Person)
            }
        }
    }
}

fn status(name: &str, on: Date, by: Author) -> Option<Status> {
    match name.to_ascii_lowercase().as_str() {
        "open" => Some(Status::Open),
        "doing" => Some(Status::Doing),
        "done" => Some(Status::Done { on, by }),
        "dropped" => Some(Status::Dropped { on, by }),
        _ => None,
    }
}

impl Author {
    /// Takes back from `op` what the notes it cites cannot say. A session note is the agent's
    /// account of its own turn: it never shows the user on the work (`doing` or `with: you`),
    /// never names the user's next step, and never changes a thread the user closed.
    fn heed(self, op: &mut Op, seen: &Seen, dropped: &mut Vec<String>) {
        if self == Author::User {
            return;
        }
        match op {
            Op::Open {
                key,
                status,
                with,
                next,
                ..
            } => {
                if *status == Status::Doing {
                    *status = Status::Open;
                    dropped.push(format!("+{key}: doing on a session alone, kept open"));
                }
                if next.take().is_some() {
                    dropped.push(format!("+{key}: next from a session alone"));
                }
                if !with.is_agent() {
                    *with = Ball::Agent;
                }
            }
            Op::Update {
                id,
                status,
                with,
                next,
                ..
            } => {
                let closed = seen.threads[id].closed_by_user;
                if status.is_some_and(|status| closed || status == Status::Doing) {
                    *status = None;
                    dropped.push(format!("{id}: status from a session alone"));
                }
                if matches!(next, Change::Set(_)) || (closed && *next != Change::Keep) {
                    *next = Change::Keep;
                    dropped.push(format!("{id}: next from a session alone"));
                }
                if with.as_ref().is_some_and(Ball::is_you) {
                    *with = None;
                }
            }
        }
    }
}

/// Closes each live thread a new "Done: <title>" or "Dropped: <title>" capture names, as the user
/// asked from the Summary. It goes last, so it stands over what the reply said of the thread.
fn closes(seen: &Seen) -> Vec<Op> {
    let mut ops = Vec::new();
    for note in &seen.notes {
        let Some((kind, title)) = &note.closes else {
            continue;
        };
        let on = note.stamp.to_zoned(seen.zone.clone()).date();
        let status = match kind {
            CloseKind::Done => Status::Done {
                on,
                by: Author::User,
            },
            CloseKind::Dropped => Status::Dropped {
                on,
                by: Author::User,
            },
        };
        let mut named = seen.threads.iter().filter(|(id, standing)| {
            standing.live
                && standing.title == *title
                && note
                    .parent_threads
                    .as_ref()
                    .is_none_or(|ts| ts.contains(id))
        });
        if let Some((id, _)) = named.next()
            && named.next().is_none()
        {
            ops.push(Op::Update {
                id: *id,
                title: None,
                status: Some(status),
                with: None,
                stream: Change::Keep,
                next: Change::Keep,
                due: Change::Keep,
                cites: Cites::new(note.cite.clone()),
            });
        }
    }
    ops
}

/// `None` when the agent set a string that cannot show.
fn change<const N: usize>(wire: Option<Option<String>>) -> Option<Change<Short<N>>> {
    match wire {
        None => Some(Change::Keep),
        Some(None) => Some(Change::Clear),
        Some(Some(text)) => Short::parse(&text).map(Change::Set),
    }
}

/// A due that is not a calendar day ("Friday", "soon") is left out, as the notes' words would
/// read wrong on any other day.
fn due_change(wire: Option<Option<String>>) -> Change<jiff::civil::Date> {
    match wire {
        None => Change::Keep,
        Some(None) => Change::Clear,
        Some(Some(text)) => text.trim().parse().map_or(Change::Keep, Change::Set),
    }
}

fn outermost(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    (start < end).then(|| &text[start..=end])
}

#[cfg(test)]
#[path = "reply_tests.rs"]
mod tests;
