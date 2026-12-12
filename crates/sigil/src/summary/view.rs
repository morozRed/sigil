//! What the Summary shows: a calm briefing built from the running state at a given time.
//!
//! Instead of a flat backlog, open work is organized into work streams with a short gist and a
//! ball saying who acts next (`you`, `agent`, or a person). Landed work stays visible above the
//! fold, past due dates gently carry over as `from Fri`, and quiet threads rest without guilt.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use jiff::{Span, Timestamp, Zoned};

use super::state::{NoteKey, State, Status, StreamId, StreamStatus, Thread, ThreadId};
use rows::{build_stream_row, build_thread_row};

mod rows;
mod text;

/// An open thread with no activity for longer than this moves to Resting.
const QUIET_AFTER_DAYS: i64 = 7;
/// Landed ribbon shows work done over the last 7 days (today + 6 prior days).
const LANDED_DAYS: i64 = 6;
const MAX_LANDED: usize = 8;
/// A thread only agent sessions speak for leaves the briefing this long after the last of them.
const AGENT_ONLY_MAX_AGE_HOURS: i64 = 48;

/// Which item is picked in the Summary view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SummaryPick {
    Thought(sigil_core::NoteId),
    Projects,
    Stream(StreamId),
    Thread(ThreadId),
}

/// One thread row: inside an expanded stream, standalone, or resting.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreadRow {
    pub id: ThreadId,
    pub title: String,
    /// Right-aligned status/ball label: e.g. "due today", "from Fri", "Noor", "agent", "you".
    pub meta: String,
    /// True when the ball is with the user (drawn in bright INK).
    pub yours: bool,
    /// Detail opened when picked: next step and note span.
    pub detail: String,
    /// Newest user capture behind this thread, for `edit` and `notes`.
    pub latest_capture: Option<NoteKey>,
    pub latest_capture_at: Option<Timestamp>,
}

/// One top-level row in the briefing table: either a work stream grouping threads, or a standalone
/// ungrouped thread.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamRow {
    pub stream: Option<StreamId>,
    /// Present when this row represents a standalone ungrouped thread directly.
    pub standalone: Option<ThreadRow>,
    pub name: String,
    pub gist: String,
    pub meta: String,
    pub yours: bool,
    pub threads: Vec<ThreadRow>,
}

impl StreamRow {
    pub fn pick(&self) -> Option<SummaryPick> {
        if let Some(stream) = self.stream {
            Some(SummaryPick::Stream(stream))
        } else {
            self.standalone.as_ref().map(|t| SummaryPick::Thread(t.id))
        }
    }
}

/// One item in the Landed ribbon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LandedItem {
    pub title: String,
    pub when: String,
}

/// The derived briefing shown by the panel and `sigil summary`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brief {
    pub headline: String,
    pub waiting: Vec<String>,
    pub streams: Vec<StreamRow>,
    /// Streams set aside, with every live thread of theirs.
    pub parked: Vec<StreamRow>,
    pub landed: Vec<LandedItem>,
    pub resting: Vec<ThreadRow>,
}

/// The original sources stay separate from the model's description.
#[derive(Clone, Debug, PartialEq)]
pub struct Sources {
    pub parked: bool,
    pub title: String,
    pub stream: Option<StreamId>,
    pub live: bool,
    pub notes: Vec<sigil_core::NoteId>,
    pub sessions: Vec<Timestamp>,
}
impl Sources {
    fn of(t: &Thread, state: &State) -> Self {
        let mut notes = Vec::new();
        let mut sessions = Vec::new();
        for cite in t.cites.iter() {
            if cite.author == super::state::Author::Agent {
                sessions.push(cite.at);
            } else if let NoteKey::Id(id) = cite.key {
                notes.push(id);
            }
        }
        Self {
            title: t.title.as_str().to_owned(),
            stream: t.stream,
            live: t.status.live(),
            parked: t
                .stream
                .and_then(|id| state.stream(id))
                .is_some_and(|s| s.status == StreamStatus::Parked),
            notes,
            sessions,
        }
    }
}

/// What the panel and `sigil summary` show.
#[derive(Clone, Debug, PartialEq)]
pub struct Published {
    pub by_original: BTreeMap<sigil_core::NoteId, ThreadId>,
    pub sources: BTreeMap<ThreadId, Sources>,
    pub(crate) reduced: super::state::Reduced,
    pub brief: Brief,
    /// When a run last brought the state up to date: "16:05", or "Tue 16:05" on an earlier day.
    pub as_of: Option<String>,
    pub panel_date: Option<String>,
    /// The same moment, so the panel knows a run that started after a close it showed.
    pub updated: Option<Timestamp>,
    /// Maps cited note keys to their stream name, for subtle stream tags in Notes → List.
    pub note_streams: BTreeMap<NoteKey, String>,
}

impl Published {
    pub fn pending(&self, key: &NoteKey, stamp: Timestamp) -> bool {
        self.reduced.stamp(key) != Some(stamp)
    }

    /// `waiting` names each agent waiting on the user, from the live sessions.
    pub fn of(state: &State, now: &Zoned, waiting: &[String]) -> Published {
        let date = |earlier: &str| {
            state.updated.map(|at| {
                let local = at.to_zoned(now.time_zone().clone());
                let format = if local.date() == now.date() {
                    "%H:%M"
                } else {
                    earlier
                };
                local.strftime(format).to_string()
            })
        };
        let mut by_original = BTreeMap::new();
        for thread in state.threads() {
            for c in thread.cites.iter() {
                if let NoteKey::Id(id) = c.key
                    && c.author == super::state::Author::User
                {
                    if thread.status.live() {
                        by_original.insert(id, thread.id);
                    } else {
                        by_original.entry(id).or_insert(thread.id);
                    }
                }
            }
        }
        Published {
            by_original,
            sources: state
                .threads()
                .iter()
                .map(|t| (t.id, Sources::of(t, state)))
                .collect(),
            reduced: state.reduced().clone(),
            brief: Brief::derive(state, now, waiting),
            as_of: date("%a %H:%M"),
            panel_date: date("%-d %b %Y · %H:%M"),
            updated: state.updated,
            note_streams: note_streams(state),
        }
    }
}

fn note_streams(state: &State) -> BTreeMap<NoteKey, String> {
    let mut map = BTreeMap::new();
    for thread in state.threads() {
        let Some(stream) = thread.stream.and_then(|id| state.stream(id)) else {
            continue;
        };
        for cite in thread.cites.iter() {
            map.entry(cite.key.clone())
                .or_insert_with(|| stream.name.as_str().to_owned());
        }
    }
    map
}

impl Brief {
    pub fn derive(state: &State, now: &Zoned, waiting: &[String]) -> Brief {
        let today = now.date();
        let zone = now.time_zone();
        let day = |at: Timestamp| at.to_zoned(zone.clone()).date();
        let days_before = |days: i64| {
            today
                .checked_sub(Span::new().days(days))
                .unwrap_or(Date::MIN)
        };
        let quiet_from = days_before(QUIET_AFTER_DAYS);
        let landed_from = days_before(LANDED_DAYS);

        let focus_id = state
            .focus
            .as_ref()
            .filter(|focus| focus.on == today)
            .map(|focus| focus.thread);
        let plan_ids: BTreeSet<ThreadId> = state
            .plan
            .as_ref()
            .filter(|plan| plan.day >= today)
            .map(|plan| plan.items.iter().copied().collect())
            .unwrap_or_default();

        // Landed over the last 7 days (user-backed done threads).
        let mut done: Vec<(Date, &Thread)> = state
            .threads()
            .iter()
            .filter(|t| t.cites.has_capture())
            .filter_map(|t| match t.status {
                Status::Done { on, .. } if on >= landed_from && on <= today => Some((on, t)),
                _ => None,
            })
            .collect();
        done.sort_by_key(|(on, t)| Reverse((*on, t.id)));
        let landed_count = done.len();
        let landed: Vec<LandedItem> = done
            .into_iter()
            .take(MAX_LANDED)
            .map(|(on, t)| LandedItem {
                title: t.title.as_str().to_owned(),
                when: when_landed(on, today),
            })
            .collect();

        // Partition live threads into recent vs quiet.
        let mut by_stream: BTreeMap<StreamId, Vec<&Thread>> = BTreeMap::new();
        let mut standalone: Vec<&Thread> = Vec::new();
        let mut resting_threads: Vec<&Thread> = Vec::new();
        let mut due_count = 0usize;
        let mut agent_count = 0usize;

        let mut parked_members: BTreeMap<StreamId, Vec<&Thread>> = BTreeMap::new();
        let expired = |t: &Thread| {
            !t.cites.has_capture()
                && now.timestamp().as_second() - t.cites.last().as_second()
                    >= AGENT_ONLY_MAX_AGE_HOURS * 3600
        };

        for t in state
            .threads()
            .iter()
            .filter(|t| t.status.live() && !expired(t))
        {
            let parked = t
                .stream
                .and_then(|sid| state.stream(sid))
                .filter(|stream| stream.status == StreamStatus::Parked);
            if let Some(stream) = parked {
                parked_members.entry(stream.id).or_default().push(t);
                continue;
            }
            let recent = day(t.cites.last()) >= quiet_from
                || focus_id == Some(t.id)
                || plan_ids.contains(&t.id);
            if t.cites.has_capture() && t.due.is_some_and(|d| d <= today) {
                due_count += 1;
            }
            if t.with.is_agent() || !t.cites.has_capture() {
                agent_count += 1;
            }
            if !recent {
                if t.cites.has_capture() {
                    resting_threads.push(t);
                }
                continue;
            }
            match t.stream {
                Some(sid) if state.stream(sid).is_some() => {
                    by_stream.entry(sid).or_default().push(t);
                }
                _ if t.cites.has_capture() => standalone.push(t),
                _ => resting_threads.push(t),
            }
        }

        let is_priority = |t: &Thread| {
            focus_id == Some(t.id)
                || plan_ids.contains(&t.id)
                || (t.cites.has_capture() && t.due.is_some_and(|d| d <= today))
        };
        let is_yours = |t: &Thread| t.cites.has_capture() && t.with.is_you();

        let mut ranked_streams: Vec<(StreamRank, StreamRow)> = Vec::new();

        let member_order = |t: &&Thread| {
            (
                !is_priority(t),
                !is_yours(t),
                t.status != Status::Doing,
                t.due.is_none(),
                t.due,
                Reverse(t.cites.last()),
                t.id,
            )
        };

        // Parked streams, the one heard from last first.
        let mut parked_members: Vec<(StreamId, Vec<&Thread>)> =
            parked_members.into_iter().collect();
        parked_members.sort_by_key(|(sid, members)| {
            (Reverse(members.iter().map(|t| t.cites.last()).max()), *sid)
        });
        let parked: Vec<StreamRow> = parked_members
            .into_iter()
            .filter_map(|(sid, mut members)| {
                members.sort_by_key(member_order);
                Some(build_stream_row(state.stream(sid)?, &members, today, &day))
            })
            .collect();

        for (sid, mut members) in by_stream {
            let Some(stream) = state.stream(sid) else {
                continue;
            };
            members.sort_by_key(member_order);
            let priority = members.iter().any(|t| is_priority(t));
            let yours = members.iter().any(|t| is_yours(t));
            let earliest_due = members.iter().filter_map(|t| t.due).min();
            let last_at = members
                .iter()
                .map(|t| t.cites.last())
                .max()
                .unwrap_or(Timestamp::MIN);
            let row = build_stream_row(stream, &members, today, &day);
            ranked_streams.push((
                StreamRank {
                    priority,
                    yours,
                    earliest_due,
                    last_at,
                    tie: (0, sid.to_string()),
                },
                row,
            ));
        }

        for t in standalone {
            let thread_row = build_thread_row(t, today, &day);
            let gist = t
                .next
                .as_ref()
                .map(|n| n.as_str().to_owned())
                .unwrap_or_default();
            let row = StreamRow {
                stream: None,
                name: t.title.as_str().to_owned(),
                gist,
                meta: thread_row.meta.clone(),
                yours: thread_row.yours,
                standalone: Some(thread_row),
                threads: Vec::new(),
            };
            ranked_streams.push((
                StreamRank {
                    priority: is_priority(t),
                    yours: is_yours(t),
                    earliest_due: t.due,
                    last_at: t.cites.last(),
                    tie: (1, format!("{:08}", t.id)),
                },
                row,
            ));
        }

        ranked_streams.sort_by(|(a, _), (b, _)| a.cmp(b));
        let streams: Vec<StreamRow> = ranked_streams.into_iter().map(|(_, row)| row).collect();

        resting_threads.sort_by_key(|t| (Reverse(t.cites.last()), t.id));
        let resting: Vec<ThreadRow> = resting_threads
            .into_iter()
            .map(|t| {
                let mut row = build_thread_row(t, today, &day);
                if t.cites.has_capture() {
                    row.meta.clear();
                } else {
                    row.meta = "agent".to_owned();
                }
                row.yours = false;
                row
            })
            .collect();

        let headline = build_headline(
            now,
            landed_count,
            due_count,
            agent_count,
            streams.len(),
            !waiting.is_empty(),
        );

        Brief {
            headline,
            waiting: waiting.to_vec(),
            streams,
            parked,
            landed,
            resting,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
            && self.streams.is_empty()
            && self.parked.is_empty()
            && self.landed.is_empty()
            && self.resting.is_empty()
    }

    /// Every pickable row in display order, including threads inside the currently expanded stream
    /// and, while the Parked band is open, the parked streams.
    pub fn pickable(&self, expanded: Option<StreamId>, parked_open: bool) -> Vec<SummaryPick> {
        let mut out = Vec::new();
        let rows = |out: &mut Vec<SummaryPick>, streams: &[StreamRow]| {
            for stream in streams {
                out.extend(stream.pick());
                if stream.stream.is_some() && stream.stream == expanded {
                    out.extend(stream.threads.iter().map(|t| SummaryPick::Thread(t.id)));
                }
            }
        };
        rows(&mut out, &self.streams);
        out.extend(self.resting.iter().map(|t| SummaryPick::Thread(t.id)));
        if parked_open {
            rows(&mut out, &self.parked);
        }
        out
    }

    /// Active streams, then parked ones.
    fn all_streams(&self) -> impl Iterator<Item = &StreamRow> {
        self.streams.iter().chain(&self.parked)
    }

    /// Finds any live thread row in the brief by id.
    pub fn thread(&self, id: ThreadId) -> Option<&ThreadRow> {
        for stream in self.all_streams() {
            if let Some(t) = stream.standalone.as_ref().filter(|t| t.id == id) {
                return Some(t);
            }
            if let Some(t) = stream.threads.iter().find(|t| t.id == id) {
                return Some(t);
            }
        }
        self.resting.iter().find(|t| t.id == id)
    }

    /// The stream that contains `thread`, if it lives inside an expandable stream.
    pub fn parent_stream(&self, thread: ThreadId) -> Option<StreamId> {
        self.all_streams().find_map(|stream| {
            let sid = stream.stream?;
            stream.threads.iter().any(|t| t.id == thread).then_some(sid)
        })
    }

    pub fn has_stream(&self, id: StreamId) -> bool {
        self.all_streams().any(|s| s.stream == Some(id))
    }
}

#[derive(Eq, PartialEq)]
struct StreamRank {
    priority: bool,
    yours: bool,
    earliest_due: Option<Date>,
    last_at: Timestamp,
    tie: (u8, String),
}

impl Ord for StreamRank {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (!self.priority)
            .cmp(&(!other.priority))
            .then_with(|| (!self.yours).cmp(&(!other.yours)))
            .then_with(|| {
                self.earliest_due
                    .is_none()
                    .cmp(&other.earliest_due.is_none())
            })
            .then_with(|| self.earliest_due.cmp(&other.earliest_due))
            .then_with(|| other.last_at.cmp(&self.last_at))
            .then_with(|| self.tie.cmp(&other.tie))
    }
}

impl PartialOrd for StreamRank {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

fn build_headline(
    now: &Zoned,
    landed: usize,
    due: usize,
    agents: usize,
    active_streams: usize,
    has_waiting: bool,
) -> String {
    let part = match now.hour() {
        5..12 => "morning",
        12..17 => "afternoon",
        17..22 => "evening",
        _ => "night",
    };
    let mut parts = vec![format!("{} {part}", now.strftime("%a"))];
    if landed > 0 {
        parts.push(format!("{landed} landed this week"));
    }
    if due > 0 {
        parts.push(format!("{due} due"));
    }
    if agents > 0 {
        parts.push(format!("{agents} with agents"));
    }
    if landed == 0 && due == 0 && agents == 0 {
        if active_streams > 0 {
            parts.push(format!("{active_streams} active"));
        } else if has_waiting {
            parts.push("waiting on you".to_owned());
        }
    }
    parts.join(" · ")
}

fn when_landed(on: Date, today: Date) -> String {
    match today.since(on).map_or(0, |span| span.get_days()) {
        0 => "today".to_owned(),
        1 => "yesterday".to_owned(),
        _ => on.strftime("%a").to_string(),
    }
}

/// A due day said gently from `today`: "due today", "due tomorrow", "due Fri" within the week,
/// "due 4 Dec" past it, and "from Fri" / "from 12 Nov" once it has passed (never "overdue since").
pub fn when_due(due: Date, today: Date) -> String {
    let days = (due - today).get_days();
    match days {
        -6..0 => format!("from {}", due.strftime("%a")),
        ..=-7 => format!("from {}", due.strftime("%-d %b")),
        0 => "due today".to_owned(),
        1 => "due tomorrow".to_owned(),
        2..=6 => format!("due {}", due.strftime("%a")),
        _ => format!("due {}", due.strftime("%-d %b")),
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
