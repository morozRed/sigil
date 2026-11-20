//! What the Summary shows: the state's threads sorted into sections at a given time. Every rule
//! about age lives here, so a summon with no new notes still ages the view without the agent.
//!
//! Now, Plan, Open, Done recently and Gone quiet hold the threads the user wrote about. A thread
//! only agent sessions cite is the agents' account of their work, which may be stale or wrong,
//! so it shows apart under From agents, while it is recent, and never as what the user is on.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::fmt::Write as _;

use jiff::civil::Date;
use jiff::{Span, Timestamp, Zoned};

use super::state::{State, Status, Thread, ThreadId};

/// The operator's rule: an open thread with no note for longer than this has gone quiet.
const QUIET_AFTER_DAYS: i64 = 7;
/// Done recently is today and the days before it, up to this many.
const DONE_DAYS: i64 = 2;
const MAX_DONE: usize = 5;
const MAX_QUIET: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Now,
    Plan,
    Waiting,
    Open,
    Agents,
    Done,
    Quiet,
}

impl Section {
    pub fn label(self) -> &'static str {
        match self {
            Section::Now => "Now",
            Section::Plan => "Plan",
            Section::Waiting => "Waiting",
            Section::Open => "Open",
            Section::Agents => "From agents",
            Section::Done => "Done recently",
            Section::Quiet => "Gone quiet",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Section::Now => "now",
            Section::Plan => "plan",
            Section::Waiting => "waiting",
            Section::Open => "open",
            Section::Agents => "agents",
            Section::Done => "done",
            Section::Quiet => "quiet",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub section: Section,
    /// The section's name, with the plan's day when the plan is for another day.
    pub label: String,
    pub rows: Vec<Row>,
}

/// The sections with something in them, in display order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sections(Vec<Block>);

/// One line of a section. The title and its tail fit on one line; the detail is what a picked
/// line opens to.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub mark: Mark,
    pub title: String,
    /// A few words after the title: when it closed, how long it has been quiet, when it is due.
    pub tail: Option<String>,
    /// A thread's next step, and its due date when the tail says something else.
    pub detail: Option<String>,
    /// Drawn faint: a finished plan item.
    pub dim: bool,
    /// The live thread the row stands for, which the user can pick and close.
    pub thread: Option<ThreadId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    None,
    Number(usize),
    Check,
    /// The tail is the waiting words, which follow the title without a dot.
    Waiting,
}

/// What the panel and `sigil summary` show.
#[derive(Clone, Debug, PartialEq)]
pub struct Published {
    pub sections: Sections,
    /// When a run last brought the state up to date: "16:05", or "Tue 16:05" on an earlier day.
    pub as_of: Option<String>,
    /// The same moment, so the panel knows a run that started after a close it showed.
    pub updated: Option<Timestamp>,
}

impl Published {
    /// `waiting` names each agent waiting on the user, from the live sessions.
    pub fn of(state: &State, now: &Zoned, waiting: &[String]) -> Published {
        let as_of = state.updated.map(|at| {
            let local = at.to_zoned(now.time_zone().clone());
            let format = if local.date() == now.date() {
                "%H:%M"
            } else {
                "%a %H:%M"
            };
            local.strftime(format).to_string()
        });
        Published {
            sections: Sections::derive(state, now, waiting),
            as_of,
            updated: state.updated,
        }
    }
}

impl Row {
    fn of(mark: Mark, title: impl Into<String>, tail: Option<String>) -> Row {
        Row {
            mark,
            title: title.into(),
            tail,
            detail: None,
            dim: false,
            thread: None,
        }
    }

    /// A live thread's row, which the user can pick. Its tail is when it is due, unless `tail`
    /// says something else, and then the due date moves to the detail after the next step.
    fn thread(thread: &Thread, today: Date, mark: Mark, tail: Option<String>) -> Row {
        let due = thread.due.map(|due| when_due(due, today));
        let (tail, due) = match tail {
            Some(tail) => (Some(tail), due),
            None => (due, None),
        };
        let next = thread
            .next
            .as_ref()
            .map(|next| format!("next: {}", next.as_str()));
        let detail = [next, due].into_iter().flatten().collect::<Vec<_>>();
        Row {
            thread: Some(thread.id),
            detail: (!detail.is_empty()).then(|| detail.join(" · ")),
            ..Row::of(mark, thread.title.as_str(), tail)
        }
    }

    /// The words after the title, with the separator that joins them.
    pub fn after_title(&self) -> Option<String> {
        let tail = self.tail.as_ref()?;
        Some(match self.mark {
            Mark::Waiting => format!(" {tail}"),
            _ => format!(" · {tail}"),
        })
    }
}

impl Sections {
    pub fn derive(state: &State, now: &Zoned, waiting: &[String]) -> Sections {
        let today = now.date();
        let day = |at: Timestamp| at.to_zoned(now.time_zone().clone()).date();
        let days_before = |days: i64| {
            today
                .checked_sub(Span::new().days(days))
                .unwrap_or(Date::MIN)
        };
        let quiet_from = days_before(QUIET_AFTER_DAYS);
        let live = |id: ThreadId| state.thread(id).filter(|t| t.status.live());
        let mut blocks = Vec::new();
        let mut push = |section: Section, label: String, rows: Vec<Row>| {
            if !rows.is_empty() {
                blocks.push(Block {
                    section,
                    label,
                    rows,
                });
            }
        };

        let focus = state
            .focus
            .as_ref()
            .filter(|focus| focus.on == today)
            .and_then(|focus| live(focus.thread));
        let now_rows = focus.map(|t| Row::thread(t, today, Mark::None, None));
        push(
            Section::Now,
            Section::Now.label().into(),
            now_rows.into_iter().collect(),
        );

        let plan = state.plan.as_ref().filter(|plan| plan.day >= today);
        let planned: Vec<&Thread> = plan
            .into_iter()
            .flat_map(|plan| plan.items.iter().filter_map(|id| state.thread(*id)))
            .filter(|t| !matches!(t.status, Status::Dropped { .. }))
            .collect();
        // A single item has no order to give, so only a plan of two or more is numbered.
        let numbered = planned.len() > 1;
        let plan_rows = planned
            .iter()
            .enumerate()
            .map(|(at, t)| match t.status {
                Status::Done { .. } => Row {
                    dim: true,
                    ..Row::of(Mark::Check, t.title.as_str(), None)
                },
                _ if numbered => Row::thread(t, today, Mark::Number(at + 1), None),
                _ => Row::thread(t, today, Mark::None, None),
            })
            .collect();
        let plan_label = match plan {
            Some(plan) if plan.day != today => format!("Plan · {}", plan.day.strftime("%a %-d %b")),
            _ => Section::Plan.label().into(),
        };
        push(Section::Plan, plan_label, plan_rows);

        let waiting_rows = waiting
            .iter()
            .map(|name| Row::of(Mark::Waiting, name, Some("is waiting on you.".into())))
            .collect();
        push(
            Section::Waiting,
            Section::Waiting.label().into(),
            waiting_rows,
        );

        let elsewhere = |t: &&Thread| {
            focus.is_some_and(|f| f.id == t.id) || planned.iter().any(|p| p.id == t.id)
        };
        let recent: Vec<&Thread> = state
            .threads()
            .iter()
            .filter(|t| t.status.live() && day(t.cites.last()) >= quiet_from)
            .filter(|t| !elsewhere(t))
            .collect();
        let (mut open, mut agents): (Vec<&Thread>, Vec<&Thread>) =
            recent.into_iter().partition(|t| t.cites.has_capture());
        open.sort_by_key(|t| {
            (
                t.status != Status::Doing,
                t.due.is_none(),
                Reverse((t.cites.last(), t.id)),
            )
        });
        // Every open thread shows: the panel scrolls, and a thread left out is one the user
        // cannot see is still open.
        let open_rows = open
            .iter()
            .map(|t| Row::thread(t, today, Mark::None, None))
            .collect();
        push(Section::Open, Section::Open.label().into(), open_rows);

        agents.sort_by_key(|t| Reverse((t.cites.last(), t.id)));
        let agent_rows = agents
            .iter()
            .map(|t| Row::thread(t, today, Mark::None, None))
            .collect();
        push(Section::Agents, Section::Agents.label().into(), agent_rows);

        let done_from = days_before(DONE_DAYS);
        let mut done: Vec<(Date, &Thread)> = state
            .threads()
            .iter()
            .filter(|t| t.cites.has_capture())
            .filter_map(|t| match t.status {
                Status::Done { on, .. } if on >= done_from && on <= today => Some((on, t)),
                _ => None,
            })
            .filter(|(_, t)| !elsewhere(t))
            .collect();
        done.sort_by_key(|(on, t)| Reverse((*on, t.id)));
        let done_rows = done
            .iter()
            .take(MAX_DONE)
            .map(|(on, t)| {
                let when = match today.since(*on).map_or(0, |span| span.get_days()) {
                    0 => "today".to_owned(),
                    1 => "yesterday".to_owned(),
                    _ => on.strftime("%a").to_string(),
                };
                Row::of(Mark::None, t.title.as_str(), Some(when))
            })
            .collect();
        push(Section::Done, Section::Done.label().into(), done_rows);

        let mut quiet: Vec<&Thread> = state
            .threads()
            .iter()
            .filter(|t| t.status.live() && day(t.cites.last()) < quiet_from)
            .filter(|t| t.cites.has_capture() && !elsewhere(t))
            .collect();
        quiet.sort_by_key(|t| Reverse((t.cites.last(), t.id)));
        let quiet_rows = quiet
            .iter()
            .take(MAX_QUIET)
            .map(|t| {
                let days = today.since(day(t.cites.last())).map_or(0, |s| s.get_days());
                Row::thread(t, today, Mark::None, Some(format!("{days} days")))
            })
            .collect();
        push(Section::Quiet, Section::Quiet.label().into(), quiet_rows);
        Sections(blocks)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Block> {
        self.0.iter()
    }

    /// Each live thread's row where it first shows, in display order: the rows ↑ and ↓ pick.
    /// Now's thread is often in the plan too, and the pick steps over it once.
    pub fn threads(&self) -> impl Iterator<Item = &Row> {
        let mut seen = BTreeSet::new();
        self.iter()
            .flat_map(|block| &block.rows)
            .filter(move |row| row.thread.is_some_and(|id| seen.insert(id)))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What `sigil summary` prints: each section's name on its own line, then its items indented
    /// two spaces, each with its detail under it indented four.
    pub fn to_text(&self) -> String {
        if self.is_empty() {
            return "Nothing open.\n".to_owned();
        }
        let mut text = String::new();
        for block in &self.0 {
            let _ = writeln!(text, "{}", block.label);
            for row in &block.rows {
                let mark = match row.mark {
                    Mark::Number(n) => format!("{n}. "),
                    Mark::Check => "✓ ".to_owned(),
                    Mark::None | Mark::Waiting => String::new(),
                };
                let tail = row.after_title().unwrap_or_default();
                let _ = writeln!(text, "  {mark}{}{tail}", row.title);
                if let Some(detail) = &row.detail {
                    let _ = writeln!(text, "    {detail}");
                }
            }
        }
        text
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;

/// A due day said from `today`: "due today", "due tomorrow", "due Fri" within the week,
/// "due 4 Dec" past it, and "overdue since Thu 19 Nov" once it has gone by.
pub fn when_due(due: Date, today: Date) -> String {
    let days = (due - today).get_days();
    match days {
        ..0 => format!("overdue since {}", due.strftime("%a %-d %b")),
        0 => "due today".to_owned(),
        1 => "due tomorrow".to_owned(),
        2..=6 => format!("due {}", due.strftime("%a")),
        _ => format!("due {}", due.strftime("%-d %b")),
    }
}
