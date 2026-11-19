//! What the Summary shows: the state's threads sorted into sections at a given time. Every rule
//! about age lives here, so a summon with no new notes still ages the view without the agent.

use std::cmp::Reverse;
use std::fmt::Write as _;

use jiff::civil::Date;
use jiff::{Span, Timestamp, Zoned};

use super::state::{State, Status, Thread, ThreadId};

/// The operator's rule: an open thread with no note for longer than this has gone quiet.
const QUIET_AFTER_DAYS: i64 = 7;
/// Done recently is today and the days before it, up to this many.
const DONE_DAYS: i64 = 2;
const MAX_OPEN: usize = 6;
const MAX_DONE: usize = 5;
const MAX_QUIET: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Now,
    Plan,
    Waiting,
    Open,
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

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub mark: Mark,
    pub title: String,
    pub detail: Option<String>,
    /// Drawn faint: a finished plan item, or the count of rows left out.
    pub dim: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    None,
    Number(usize),
    Check,
    /// The detail is the waiting words, which follow the title without a dot.
    Waiting,
}

/// What the panel and `sigil summary` show.
#[derive(Clone, Debug, PartialEq)]
pub struct Published {
    pub sections: Sections,
    /// When a run last brought the state up to date: "16:05", or "Tue 16:05" on an earlier day.
    pub as_of: Option<String>,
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
        }
    }
}

impl Row {
    fn of(mark: Mark, title: impl Into<String>, detail: Option<String>) -> Row {
        Row {
            mark,
            title: title.into(),
            detail,
            dim: false,
        }
    }

    /// The words after the title, with the separator that joins them.
    pub fn tail(&self) -> Option<String> {
        let detail = self.detail.as_ref()?;
        Some(match self.mark {
            Mark::Waiting => format!(" {detail}"),
            _ => format!(" · {detail}"),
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
        let now_rows = focus.map(|t| Row::of(Mark::None, t.title.as_str(), None));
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
        let plan_rows = planned
            .iter()
            .enumerate()
            .map(|(at, t)| match t.status {
                Status::Done { .. } => Row {
                    dim: true,
                    ..Row::of(Mark::Check, t.title.as_str(), None)
                },
                _ => Row::of(Mark::Number(at + 1), t.title.as_str(), None),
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
        let mut open: Vec<&Thread> = state
            .threads()
            .iter()
            .filter(|t| t.status.live() && day(t.cites.last()) >= quiet_from)
            .filter(|t| !elsewhere(t))
            .collect();
        open.sort_by_key(|t| {
            (
                t.status != Status::Doing,
                t.due.is_none(),
                Reverse((t.cites.last(), t.id)),
            )
        });
        let mut open_rows: Vec<Row> = open.iter().take(MAX_OPEN).map(|t| thread_row(t)).collect();
        if open.len() > MAX_OPEN {
            open_rows.push(Row {
                dim: true,
                ..Row::of(
                    Mark::None,
                    format!("and {} more", open.len() - MAX_OPEN),
                    None,
                )
            });
        }
        push(Section::Open, Section::Open.label().into(), open_rows);

        let done_from = days_before(DONE_DAYS);
        let mut done: Vec<(Date, &Thread)> = state
            .threads()
            .iter()
            .filter_map(|t| match t.status {
                Status::Done { on } if on >= done_from && on <= today => Some((on, t)),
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
            .filter(|t| !elsewhere(t))
            .collect();
        quiet.sort_by_key(|t| Reverse((t.cites.last(), t.id)));
        let quiet_rows = quiet
            .iter()
            .take(MAX_QUIET)
            .map(|t| {
                let days = today.since(day(t.cites.last())).map_or(0, |s| s.get_days());
                Row::of(Mark::None, t.title.as_str(), Some(format!("{days} days")))
            })
            .collect();
        push(Section::Quiet, Section::Quiet.label().into(), quiet_rows);
        Sections(blocks)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Block> {
        self.0.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What `sigil summary` prints: each section's name on its own line, then its items indented
    /// two spaces.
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
                let tail = row.tail().unwrap_or_default();
                let _ = writeln!(text, "  {mark}{}{tail}", row.title);
            }
        }
        text
    }
}

/// An open thread's row: its title, then its next step or else when it is due.
fn thread_row(thread: &Thread) -> Row {
    let detail = match (&thread.next, &thread.due) {
        (Some(next), _) => Some(format!("next: {}", next.as_str())),
        (None, Some(due)) => Some(format!("due {}", due.as_str())),
        (None, None) => None,
    };
    Row::of(Mark::None, thread.title.as_str(), detail)
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
