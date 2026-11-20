//! The agent's side of a batch: the shape it must reply in, and the parse that turns a reply into
//! a `Delta` the state can apply. The contract text and its parser live together, so a prompt
//! override can change the agent's judgment but never what the parser accepts.

use std::collections::BTreeSet;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::state::{Cites, NoteRef, Short, Status, ThreadId, number};

/// Appended after the user's prompt. Placeholders only, so there is no sample to copy.
pub const CONTRACT: &str = r#"# Reply
Reply with one JSON object and nothing else:
{
  "threads": [
    {"id": "<tN of a thread you track, or +1, +2 for a new thread>", "title": "<a few words naming the work>", "status": "<open, doing, done or dropped>", "next": "<the next step, or null to clear it>", "due": "<when it is due, in the notes' words, or null to clear it>", "cite": ["<nK of each new note the change rests on>"]}
  ],
  "now": "<tN or +k the user is working on now, or null when nothing is>",
  "plan": {"day": "<YYYY-MM-DD>", "items": ["<tN or +k, in the order the user means to do them>"]}
}
- List only the threads the new notes change. A thread you leave out stays as it is.
- Each thread item cites at least one nK from the new notes. An item without a cite is ignored.
- A new thread ("+k") needs "title" and "status". An existing thread ("tN") takes only the keys that change.
- A key you leave out keeps its value. null clears "next", "due", "now" or "plan".
- "now" names a thread that this reply updates or opens with a cite of a captured note. A "now" backed only by agent sessions is ignored.
- "plan" replaces the whole plan. Leave it out to keep the plan as it is. A plan with no items keeps it too.
- When the new notes change nothing, reply {"threads": []}."#;

/// What one prompt showed the agent: the only threads and notes its reply may name.
pub struct Seen {
    pub threads: BTreeSet<ThreadId>,
    /// `n1` is the first.
    pub notes: Vec<NewNote>,
    pub zone: TimeZone,
    /// The local day of the batch's newest note, the day a new focus is set on.
    pub day: Date,
}

/// A note one prompt showed as new.
#[derive(Clone, Debug)]
pub struct NewNote {
    /// What a thread that rests on it cites.
    pub cite: NoteRef,
    /// When it became new: a capture's `created` or later `edited`, a session's mtime. A status
    /// change it carries happened then.
    pub stamp: Timestamp,
    /// A note the user wrote, not an agent session. Only these can say what the user is on.
    pub captured: bool,
}

/// A reply checked against what its prompt showed: every id resolved, every cite a note of this
/// batch, every string short.
#[derive(Debug)]
pub struct Delta {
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
        next: Option<Short<120>>,
        due: Option<Short<40>>,
        cites: Cites,
    },
    Update {
        id: ThreadId,
        title: Option<Short<100>>,
        status: Option<Status>,
        next: Change<Short<120>>,
        due: Change<Short<40>>,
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

    /// What a new thread starts with: only a set value.
    fn set(self) -> Option<T> {
        match self {
            Change::Set(value) => Some(value),
            Change::Keep | Change::Clear => None,
        }
    }
}

/// A thread a reply names: one from the state (`t4`) or one it opens (`+1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Existing(ThreadId),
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
    /// still parses. A bad item is dropped, not the reply: one citing a note outside this batch
    /// or none, naming a thread the prompt did not show, repeating a `+k`, opening a thread
    /// without a title or status, or carrying a string that cannot show. A `now` or plan item
    /// naming a dropped or unknown thread loses just that name, and so does a `now` whose thread
    /// cites none of the batch's captures in this reply. A plan whose day does not parse
    /// or that names no thread it may is kept as it was. Fails when there is no JSON object, or
    /// when the reply said something and none of it was usable, so the batch is asked again
    /// rather than counted as read.
    pub fn parse(text: &str, seen: &Seen) -> Result<Delta, String> {
        let object = outermost(text)
            .and_then(|json| serde_json::from_str::<Value>(json).ok())
            .filter(Value::is_object)
            .ok_or("the summary agent's reply has no JSON object")?;
        let mut delta = Delta {
            ops: Vec::new(),
            focus: Change::Keep,
            plan: Change::Keep,
            day: seen.day,
            read: seen.notes.clone(),
            dropped: Vec::new(),
        };
        let mut opened = BTreeSet::new();
        let items = object.get("threads").and_then(Value::as_array);
        for item in items.into_iter().flatten() {
            match op(item, seen, &mut opened) {
                Ok(op) => delta.ops.push(op),
                Err(why) => delta.dropped.push(why),
            }
        }
        let known = |handle: &Handle| match handle {
            Handle::Existing(id) => seen.threads.contains(id),
            Handle::New(key) => opened.contains(key),
        };
        let named = |value: &Value| value.as_str().and_then(handle).filter(known);
        let captured: Vec<Handle> = delta
            .ops
            .iter()
            .filter(|op| {
                seen.notes
                    .iter()
                    .any(|note| note.captured && op.cites().contains(&note.cite.key))
            })
            .map(Op::handle)
            .collect();
        // An agent session moves threads along but never says what the user is on, so a
        // `now` the reply does not back with one of the user's own notes keeps the old one.
        // It is not counted against the reply, or a batch of sessions would be asked forever.
        let mut unbacked = None;
        delta.focus = match object.get("now") {
            None => Change::Keep,
            Some(Value::Null) => Change::Clear,
            Some(value) => match named(value) {
                Some(handle) if captured.contains(&handle) => Change::Set(handle),
                Some(_) => {
                    unbacked = Some(format!("now: {value} cites no capture in this reply"));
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
        delta.plan = match object.get("plan") {
            None => Change::Keep,
            Some(Value::Null) => Change::Clear,
            Some(plan) => {
                let wire = plan["items"].as_array().map_or(&[][..], Vec::as_slice);
                let items: Vec<Handle> = wire.iter().filter_map(named).collect();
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
        let nothing_kept = delta.ops.is_empty()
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

impl Op {
    fn handle(&self) -> Handle {
        match self {
            Op::Open { key, .. } => Handle::New(*key),
            Op::Update { id, .. } => Handle::Existing(*id),
        }
    }

    fn cites(&self) -> &Cites {
        match self {
            Op::Open { cites, .. } | Op::Update { cites, .. } => cites,
        }
    }
}

fn op(item: &Value, seen: &Seen, opened: &mut BTreeSet<u32>) -> Result<Op, String> {
    let wire: WireThread =
        serde_json::from_value(item.clone()).map_err(|error| format!("{item}: {error}"))?;
    let id = &wire.id;
    let mut refs = Vec::new();
    let mut changed = Timestamp::MIN;
    for label in &wire.cite {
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
    let cites = Cites::try_from(refs).map_err(|_| format!("{id}: cites no note"))?;
    let closed = changed.to_zoned(seen.zone.clone()).date();
    let status = match wire.status.as_deref().map(str::trim) {
        None => None,
        Some(name) => Some(status(name, closed).ok_or_else(|| format!("{id}: status {name}"))?),
    };
    let title = match &wire.title {
        None => None,
        Some(title) => Some(Short::parse(title).ok_or_else(|| format!("{id}: empty title"))?),
    };
    let next = change(wire.next).ok_or_else(|| format!("{id}: empty next"))?;
    let due = change(wire.due).ok_or_else(|| format!("{id}: empty due"))?;
    match handle(id) {
        Some(Handle::New(key)) => {
            if !opened.insert(key) {
                return Err(format!("{id}: opened twice"));
            }
            let (Some(title), Some(status)) = (title, status) else {
                return Err(format!("{id}: a new thread needs a title and a status"));
            };
            Ok(Op::Open {
                key,
                title,
                status,
                next: next.set(),
                due: due.set(),
                cites,
            })
        }
        Some(Handle::Existing(thread)) if seen.threads.contains(&thread) => Ok(Op::Update {
            id: thread,
            title,
            status,
            next,
            due,
            cites,
        }),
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

fn status(name: &str, on: Date) -> Option<Status> {
    match name.to_ascii_lowercase().as_str() {
        "open" => Some(Status::Open),
        "doing" => Some(Status::Doing),
        "done" => Some(Status::Done { on }),
        "dropped" => Some(Status::Dropped { on }),
        _ => None,
    }
}

/// `None` when the agent set a string that cannot show.
fn change<const N: usize>(wire: Option<Option<String>>) -> Option<Change<Short<N>>> {
    match wire {
        None => Some(Change::Keep),
        Some(None) => Some(Change::Clear),
        Some(Some(text)) => Short::parse(&text).map(Change::Set),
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
