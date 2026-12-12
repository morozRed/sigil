//! One stream's or thread's row: its gist, its right-hand meta and the detail a pick opens.

use jiff::Timestamp;
use jiff::civil::Date;

use super::{StreamRow, ThreadRow, when_due};
use crate::summary::state::{Ball, Stream, Thread};

pub(super) fn build_stream_row(
    stream: &Stream,
    members: &[&Thread],
    today: Date,
    day: &impl Fn(Timestamp) -> Date,
) -> StreamRow {
    let yours = members
        .iter()
        .any(|t| t.cites.has_capture() && t.with.is_you());
    let gist = stream
        .gist
        .as_ref()
        .map(|g| g.as_str().to_owned())
        .unwrap_or_else(|| fallback_gist(members));
    let meta = stream_meta(members, today);
    let threads = members
        .iter()
        .map(|t| build_thread_row(t, today, day))
        .collect();
    StreamRow {
        stream: Some(stream.id),
        standalone: None,
        name: stream.name.as_str().to_owned(),
        gist,
        meta,
        yours,
        threads,
    }
}

fn fallback_gist(members: &[&Thread]) -> String {
    if let Some(next) = members.iter().find_map(|t| t.next.as_ref()) {
        return next.as_str().to_owned();
    }
    members
        .iter()
        .take(2)
        .map(|t| t.title.as_str())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn stream_meta(members: &[&Thread], today: Date) -> String {
    if let Some(due) = members
        .iter()
        .filter(|t| t.cites.has_capture())
        .filter_map(|t| t.due)
        .min()
    {
        return when_due(due, today);
    }
    let mut persons: Vec<&str> = Vec::new();
    let mut you = 0usize;
    let mut agents = 0usize;
    for t in members {
        if !t.cites.has_capture() || t.with.is_agent() {
            agents += 1;
        } else {
            match &t.with {
                Ball::You => you += 1,
                Ball::Agent => agents += 1,
                Ball::Person(name) => {
                    if !persons.contains(&name.as_str()) {
                        persons.push(name.as_str());
                    }
                }
            }
        }
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(first) = persons.first() {
        parts.push((*first).to_owned());
    }
    if you > 0 {
        parts.push("you".to_owned());
    }
    if agents > 0 && parts.is_empty() {
        parts.push(if agents == 1 {
            "agent".to_owned()
        } else {
            format!("{agents} agents")
        });
    } else if agents > 0 && persons.is_empty() && you == 0 {
        parts.push(format!("{agents} agents"));
    }
    parts.join(" · ")
}

pub(super) fn build_thread_row(
    thread: &Thread,
    today: Date,
    day: &impl Fn(Timestamp) -> Date,
) -> ThreadRow {
    let yours = thread.cites.has_capture() && thread.with.is_you();
    let due = thread
        .cites
        .has_capture()
        .then_some(thread.due)
        .flatten()
        .map(|d| when_due(d, today));
    let ball = if !thread.cites.has_capture() || thread.with.is_agent() {
        "agent".to_owned()
    } else {
        thread.with.label().to_owned()
    };
    let meta = match due {
        Some(due) if yours => due,
        Some(due) => format!("{due} · {ball}"),
        None => ball,
    };
    let mut detail_parts = Vec::new();
    if let Some(next) = &thread.next {
        detail_parts.push(format!("next: {}", next.as_str()));
    }
    detail_parts.push(note_span(thread, day));
    let latest = thread.cites.newest_capture();
    ThreadRow {
        id: thread.id,
        title: thread.title.as_str().to_owned(),
        meta,
        yours,
        detail: detail_parts.join(" · "),
        latest_capture: latest.map(|c| c.key.clone()),
        latest_capture_at: latest.map(|c| c.at),
    }
}

fn note_span(thread: &Thread, day: &impl Fn(Timestamp) -> Date) -> String {
    let mut captures = thread
        .cites
        .iter()
        .filter(|c| c.author == crate::summary::state::Author::User);
    let count = thread
        .cites
        .iter()
        .filter(|c| c.author == crate::summary::state::Author::User)
        .count();
    let agents = thread.cites.len() - count;
    let activity = if agents == 1 {
        "1 session".to_owned()
    } else {
        format!("{agents} sessions")
    };
    let Some(start) = captures.next() else {
        return activity;
    };
    let noun = if count == 1 { "note" } else { "notes" };
    let first = day(start.at);
    let last = day(thread.cites.newest_capture().unwrap_or(start).at);
    let range = if first == last {
        first.strftime("%a").to_string()
    } else {
        format!("{}–{}", first.strftime("%a"), last.strftime("%a"))
    };
    let span = format!("{count} {noun} · {range}");
    if agents == 0 {
        span
    } else {
        format!("{span} · {activity}")
    }
}
