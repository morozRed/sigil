//! The Summary's running state: the work streams and threads the notes describe, who has the ball
//! on each thread, what the user is on, and the plan for a day. It is a cache of the notes, so
//! replaying every note rebuilds it.

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::path::PathBuf;

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sigil_core::NoteId;

/// Which shape `state.json` has. A file with another one loads as empty, which rebuilds it.
/// Format 5 adds streams (with short gists) and `with` (who acts next on each thread). Format 6
/// adds each stream's status, which a format 5 file reads as active.
pub const FORMAT: u32 = 6;
const COMPATIBLE: u32 = 5;
/// A thread keeps its first note and its newest ones, so `since` holds and the file stays small.
const MAX_CITES: usize = 48;

fn first_id() -> u32 {
    1
}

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
    #[serde(default = "first_id")]
    next_stream: u32,
    pub focus: Option<Focus>,
    pub plan: Option<Plan>,
    /// Sorted by id.
    #[serde(default)]
    streams: Vec<Stream>,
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
            next_stream: 1,
            focus: None,
            plan: None,
            streams: Vec::new(),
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

/// A work stream grouping related threads under one project or area.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StreamId(u32);

impl StreamId {
    pub fn parse(text: &str) -> Option<StreamId> {
        number(text.strip_prefix('s')?).map(StreamId)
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

impl fmt::Display for StreamId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "s{}", self.0)
    }
}

/// A work stream (project or area) holding related threads and a short capture-backed gist.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stream {
    pub id: StreamId,
    pub name: Short<32>,
    pub gist: Option<Short<90>>,
    #[serde(default)]
    pub status: StreamStatus,
}

/// Whether the user is on a stream or has set it aside.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StreamStatus {
    #[default]
    Active,
    Parked,
}

/// Who acts next on a thread: the user, coding agents, or a named person.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ball {
    #[default]
    You,
    Agent,
    Person(Short<40>),
}

impl Ball {
    pub fn is_you(&self) -> bool {
        matches!(self, Ball::You)
    }

    pub fn is_agent(&self) -> bool {
        matches!(self, Ball::Agent)
    }

    pub fn label(&self) -> &str {
        match self {
            Ball::You => "you",
            Ball::Agent => "agent",
            Ball::Person(name) => name.as_str(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    pub id: ThreadId,
    pub title: Short<100>,
    pub status: Status,
    #[serde(default)]
    pub with: Ball,
    #[serde(default)]
    pub stream: Option<StreamId>,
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

    /// Drops the notes that are not `present` and returns them.
    fn forget_missing(&mut self, present: &HashSet<NoteKey>) -> HashSet<NoteKey> {
        let gone: HashSet<NoteKey> = self
            .0
            .keys()
            .filter(|key| !present.contains(key))
            .cloned()
            .collect();
        self.0.retain(|key, _| !gone.contains(key));
        gone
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

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &NoteRef> {
        self.0.iter()
    }

    pub fn newest_capture(&self) -> Option<&NoteRef> {
        self.0.iter().rev().find(|cite| cite.author == Author::User)
    }

    pub fn since(&self) -> Timestamp {
        self.0[0].at
    }

    pub fn last(&self) -> Timestamp {
        self.0[self.0.len() - 1].at
    }

    /// The cites that are not `gone`, or `None` when none are left.
    fn without(&self, gone: &HashSet<NoteKey>) -> Option<Cites> {
        let left: Vec<NoteRef> = self
            .0
            .iter()
            .filter(|cite| !gone.contains(&cite.key))
            .cloned()
            .collect();
        (!left.is_empty()).then_some(Cites(left))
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
        if head.format != FORMAT && head.format != COMPATIBLE {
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
        let streams_rise = self.streams.windows(2).all(|pair| pair[0].id < pair[1].id);
        let streams_minted = self.streams.iter().all(|s| s.id.0 < self.next_stream);
        let known_thread = |id: &ThreadId| self.thread(*id).is_some();
        let known_stream = |id: StreamId| self.stream(id).is_some();
        ids_rise
            && minted
            && streams_rise
            && streams_minted
            && self
                .threads
                .iter()
                .all(|t| t.stream.is_none_or(known_stream))
            && self
                .focus
                .as_ref()
                .is_none_or(|focus| known_thread(&focus.thread))
            && self
                .plan
                .as_ref()
                .is_none_or(|plan| plan.items.iter().all(known_thread))
    }

    pub fn reduced(&self) -> &Reduced {
        &self.reduced
    }

    pub fn streams(&self) -> &[Stream] {
        &self.streams
    }

    pub fn stream(&self, id: StreamId) -> Option<&Stream> {
        self.streams
            .binary_search_by_key(&id, |stream| stream.id)
            .ok()
            .map(|at| &self.streams[at])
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
}

mod apply;

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
