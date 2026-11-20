//! The Summary's running state: the threads of work the notes describe, what the user is on, and
//! the plan for a day. It is a cache of the notes, so replaying every note rebuilds it.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::PathBuf;

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sigil_core::NoteId;

use super::reply::{Change, Delta, Handle, Op};

/// Which shape `state.json` has. A file with another one loads as empty, which rebuilds it.
/// Format 3 records who wrote each cited note, so a state reduced before that is replayed.
pub const FORMAT: u32 = 4;
/// A thread keeps its first note and its newest ones, so `since` holds and the file stays small.
const MAX_CITES: usize = 48;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// When a batch last landed. `None` until the first one, which tells "never reduced" apart
    /// from "reduced, nothing open".
    pub updated: Option<Timestamp>,
    /// Which version of each note has been reduced.
    reduced: Reduced,
    /// When a run last started asking the agent, for the refresh throttle.
    pub attempted: Option<Timestamp>,
    next_thread: u32,
    pub focus: Option<Focus>,
    pub plan: Option<Plan>,
    /// Sorted by id. Closed threads stay for history; the view decides what shows.
    threads: Vec<Thread>,
}

impl Default for State {
    fn default() -> State {
        State {
            updated: None,
            reduced: Reduced::default(),
            attempted: None,
            next_thread: 1,
            focus: None,
            plan: None,
            threads: Vec::new(),
        }
    }
}

/// Only `State` mints these, so the model can name an existing thread but never invent one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ThreadId(u32);

impl ThreadId {
    pub fn parse(text: &str) -> Option<ThreadId> {
        number(text.strip_prefix('t')?).map(ThreadId)
    }
}

/// Plain digits only, since `str::parse` also takes a leading `+`.
pub fn number(digits: &str) -> Option<u32> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

impl fmt::Display for ThreadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "t{}", self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    pub id: ThreadId,
    pub title: Short<100>,
    pub status: Status,
    pub next: Option<Next>,
    /// The day it is due. The model works it out from the note's own date, so a "tomorrow"
    /// written yesterday is today, and the view says it relative to the day it shows.
    pub due: Option<jiff::civil::Date>,
    pub cites: Cites,
}

/// A closed thread carries the local date of the note that closed it and who wrote that note,
/// so a close without either cannot exist.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Open,
    Doing,
    Done { on: Date, by: Author },
    Dropped { on: Date, by: Author },
}

/// Who wrote a note. The user's captures outrank a coding agent's session notes: a session's
/// last message is a snapshot of the agent's turn, not what the user did or does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Author {
    Agent,
    User,
}

impl Status {
    pub fn live(self) -> bool {
        matches!(self, Status::Open | Status::Doing)
    }

    /// The user closed it, so only another capture of theirs reopens it.
    pub fn closed_by_user(self) -> bool {
        matches!(
            self,
            Status::Done {
                by: Author::User,
                ..
            } | Status::Dropped {
                by: Author::User,
                ..
            }
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Status::Open => "open",
            Status::Doing => "doing",
            Status::Done { .. } => "done",
            Status::Dropped { .. } => "dropped",
        }
    }

    pub fn closed_on(self) -> Option<Date> {
        match self {
            Status::Done { on, .. } | Status::Dropped { on, .. } => Some(on),
            Status::Open | Status::Doing => None,
        }
    }
}

/// The version of each note a state has reduced, by its stamp: a capture's `created` or later
/// `edited`, a session's mtime. A note is new until this exact version is read, however old its
/// stamp, so a note copied in with a past date is read too, and reading a batch twice records
/// the same thing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Vec<Version>", into = "Vec<Version>")]
pub struct Reduced(BTreeMap<NoteKey, Timestamp>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub key: NoteKey,
    pub stamp: Timestamp,
}

impl Reduced {
    pub fn stamp(&self, key: &NoteKey) -> Option<Timestamp> {
        self.0.get(key).copied()
    }

    /// The newest stamp read. A known note whose file has not changed since cannot have a new
    /// version, so most notes are judged without opening them.
    pub fn newest(&self) -> Option<Timestamp> {
        self.0.values().max().copied()
    }
}

impl From<Vec<Version>> for Reduced {
    fn from(versions: Vec<Version>) -> Reduced {
        Reduced(versions.into_iter().map(|v| (v.key, v.stamp)).collect())
    }
}

impl From<Reduced> for Vec<Version> {
    fn from(read: Reduced) -> Vec<Version> {
        read.0
            .into_iter()
            .map(|(key, stamp)| Version { key, stamp })
            .collect()
    }
}

/// A stable pointer to a note. The prompt's `n3` labels belong to one batch and are never kept.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteKey {
    Id(NoteId),
    /// Relative to the notes folder, for a file without Sigil frontmatter.
    Path(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRef {
    pub key: NoteKey,
    /// When the note counts as activity: a capture when it was made, a session when it changed.
    pub at: Timestamp,
    pub author: Author,
}

/// The notes a thread rests on: never empty, one entry per note, oldest first. `since` and
/// `last` come from here, so a thread's dates are exactly its evidence.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Vec<NoteRef>", into = "Vec<NoteRef>")]
pub struct Cites(Vec<NoteRef>);

impl Cites {
    pub fn new(first: NoteRef) -> Cites {
        Cites(vec![first])
    }

    /// Past `MAX_CITES` the oldest session note after the first goes, else the oldest note
    /// after the first, so a thread the user wrote about keeps a capture.
    pub fn add(&mut self, cite: NoteRef) {
        match self.0.iter_mut().find(|known| known.key == cite.key) {
            Some(known) => known.at = known.at.max(cite.at),
            None => self.0.push(cite),
        }
        self.0
            .sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.key.cmp(&b.key)));
        if self.0.len() > MAX_CITES {
            let session = self.0[1..]
                .iter()
                .position(|cite| cite.author == Author::Agent);
            self.0.remove(session.map_or(1, |at| at + 1));
        }
    }

    /// Some capture of the user's is among them. A thread only sessions cite is the agents'
    /// account of the work.
    pub fn has_capture(&self) -> bool {
        self.0.iter().any(|cite| cite.author == Author::User)
    }

    pub fn since(&self) -> Timestamp {
        self.0[0].at
    }

    pub fn last(&self) -> Timestamp {
        self.0[self.0.len() - 1].at
    }

    pub fn contains(&self, key: &NoteKey) -> bool {
        self.0.iter().any(|cite| &cite.key == key)
    }
}

impl TryFrom<Vec<NoteRef>> for Cites {
    type Error = &'static str;

    fn try_from(refs: Vec<NoteRef>) -> Result<Cites, Self::Error> {
        let mut refs = refs.into_iter();
        let mut cites = Cites::new(refs.next().ok_or("a thread cites at least one note")?);
        refs.for_each(|cite| cites.add(cite));
        Ok(cites)
    }
}

impl From<Cites> for Vec<NoteRef> {
    fn from(cites: Cites) -> Vec<NoteRef> {
        cites.0
    }
}

/// What the user is on, set on a day and hidden once that day has passed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Focus {
    pub thread: ThreadId,
    pub on: Date,
}

/// The plan for a day. Its items are threads, so an item's tick is its thread's status.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub day: Date,
    pub items: Vec<ThreadId>,
}

/// A thread's next step: a few words that fit on the line a picked thread opens to, never a
/// paragraph.
pub type Next = Short<60>;

/// Text from the model made fit to show: one line, no control characters, 1 to `N`
/// characters, cut at a word with "…" when longer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Short<const N: usize>(String);

/// One line, with control characters and runs of whitespace made single spaces.
fn one_line(raw: &str) -> String {
    let spaced: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl<const N: usize> Short<N> {
    pub fn parse(raw: &str) -> Option<Short<N>> {
        let text = one_line(raw);
        if text.is_empty() {
            return None;
        }
        if text.chars().count() <= N {
            return Some(Short(text));
        }
        let limit = text
            .char_indices()
            .nth(N - 1)
            .map_or(text.len(), |(at, _)| at);
        let cut = text[..limit]
            .rfind(' ')
            .filter(|&at| at > 0)
            .unwrap_or(limit);
        let kept = text[..cut].trim_end_matches([' ', ',', ';', ':', '.', '-']);
        Some(Short(format!("{kept}…")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<const N: usize> Serialize for Short<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

/// A saved line must already be one clean line. One longer than `N`, saved under a looser cap,
/// is cut the way `parse` cuts it, so a lower cap needs no rebuild.
impl<'de, const N: usize> Deserialize<'de> for Short<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Short<N>, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Short::parse(&raw)
            .filter(|_| one_line(&raw) == raw)
            .ok_or_else(|| serde::de::Error::custom(format!("not a short line: {raw:?}")))
    }
}

#[derive(Serialize, Deserialize)]
struct Stored {
    format: u32,
    #[serde(flatten)]
    state: State,
}

#[derive(Deserialize)]
struct Head {
    format: u32,
}

impl State {
    /// Reads `state.json`. Another format, a parse failure or a broken invariant is `None`, and
    /// the caller starts empty: that is the version-mismatch rebuild.
    pub fn from_json(text: &str) -> Option<State> {
        let head: Head = serde_json::from_str(text).ok()?;
        if head.format != FORMAT {
            return None;
        }
        let stored: Stored = serde_json::from_str(text).ok()?;
        stored.state.valid().then_some(stored.state)
    }

    pub fn to_json(&self) -> String {
        let stored = Stored {
            format: FORMAT,
            state: self.clone(),
        };
        serde_json::to_string_pretty(&stored).expect("the state serializes")
    }

    fn valid(&self) -> bool {
        let ids_rise = self.threads.windows(2).all(|pair| pair[0].id < pair[1].id);
        let minted = self.threads.iter().all(|t| t.id.0 < self.next_thread);
        let known = |id: &ThreadId| self.thread(*id).is_some();
        ids_rise
            && minted
            && self.focus.as_ref().is_none_or(|focus| known(&focus.thread))
            && self
                .plan
                .as_ref()
                .is_none_or(|plan| plan.items.iter().all(known))
    }

    pub fn reduced(&self) -> &Reduced {
        &self.reduced
    }

    pub fn threads(&self) -> &[Thread] {
        &self.threads
    }

    pub fn thread(&self, id: ThreadId) -> Option<&Thread> {
        self.threads
            .binary_search_by_key(&id, |thread| thread.id)
            .ok()
            .map(|at| &self.threads[at])
    }

    /// The threads that cite `key`, for the "edited" note in the prompt.
    pub fn citing(&self, key: &NoteKey) -> Vec<ThreadId> {
        self.threads
            .iter()
            .filter(|thread| thread.cites.contains(key))
            .map(|thread| thread.id)
            .collect()
    }

    /// Applies a parsed reply that lands at `at`, and records the notes its batch read. A
    /// `Delta` is already checked against what the prompt showed, so this cannot fail. Ids come
    /// from `next_thread` and cites dedup by note, so a replay over the same notes repeats
    /// exactly.
    pub fn apply(&mut self, delta: Delta, at: Timestamp) {
        for note in &delta.read {
            self.reduced.0.insert(note.cite.key.clone(), note.stamp);
        }
        let mut minted = HashMap::new();
        for op in delta.ops {
            match op {
                Op::Open {
                    key,
                    title,
                    status,
                    next,
                    due,
                    cites,
                } => {
                    let id = ThreadId(self.next_thread);
                    self.next_thread += 1;
                    minted.insert(key, id);
                    self.threads.push(Thread {
                        id,
                        title,
                        status,
                        next,
                        due,
                        cites,
                    });
                }
                Op::Update {
                    id,
                    title,
                    status,
                    next,
                    due,
                    cites,
                } => {
                    let Some(thread) = self.threads.iter_mut().find(|t| t.id == id) else {
                        continue;
                    };
                    if let Some(title) = title {
                        thread.title = title;
                    }
                    if let Some(status) = status {
                        thread.status = status;
                    }
                    next.apply(&mut thread.next);
                    due.apply(&mut thread.due);
                    for cite in Vec::from(cites) {
                        thread.cites.add(cite);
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
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
