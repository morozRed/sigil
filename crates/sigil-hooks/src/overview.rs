//! What the Hooks tab shows: each enabled hook with its next slot and its last run, read in one
//! pass so the caller can run it off the UI thread.

use std::path::PathBuf;

pub use jiff::Zoned;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use sigil_core::{HookId, Paths};

use crate::hook::{Hook, LoadError, Trigger, load_files};
use crate::runlog::{RunLog, RunOutcome, RunRecord};
use crate::schedule::Slot;

/// Long enough that a hook on one weekday always has a next slot, DST shifts included.
const LOOKAHEAD: SignedDuration = SignedDuration::from_hours(8 * 24);

/// One enabled hook. `next` is `None` for a manual hook and for a schedule with no slot in the
/// look-ahead. `last` is the hook's newest record that is not a duplicate skip.
#[derive(Clone, Debug)]
pub struct HookRow {
    pub hook: Hook,
    /// Where the hook's file lives, so a pick can open it.
    pub path: PathBuf,
    pub next: Option<Slot>,
    pub last: Option<RunRecord>,
}

/// Enabled hooks in the order the tab lists them: scheduled hooks by next slot, then manual
/// hooks by id. `errors` holds the files that did not load, which hide no other hook.
#[derive(Debug, Default)]
pub struct HookOverview {
    pub rows: Vec<HookRow>,
    pub errors: Vec<LoadError>,
}

impl HookOverview {
    /// A disabled hook is left out. A missing or unreadable run folder is a hook that never ran.
    pub fn load(paths: &Paths, now: &Zoned) -> HookOverview {
        Self::load_filtered(paths, now, false)
    }

    /// Every hook in one pass over `hooks/`: enabled hooks sorted by next slot then manual id,
    /// followed by disabled hooks sorted by id.
    pub fn load_all(paths: &Paths, now: &Zoned) -> HookOverview {
        Self::load_filtered(paths, now, true)
    }

    fn load_filtered(paths: &Paths, now: &Zoned, include_disabled: bool) -> HookOverview {
        let (files, errors) = load_files(&paths.hooks());
        let runs = RunLog::new(paths);
        let until = now
            .timestamp()
            .checked_add(LOOKAHEAD)
            .unwrap_or(Timestamp::MAX);
        let mut enabled = Vec::new();
        let mut disabled = Vec::new();
        for (path, hook) in files {
            if hook.enabled {
                let next = match &hook.trigger {
                    Trigger::Schedule(schedule) => schedule
                        .slots_between(now.timestamp(), until, now.time_zone())
                        .into_iter()
                        .next(),
                    Trigger::Manual => None,
                };
                enabled.push(HookRow {
                    path,
                    last: runs.latest(&hook.id),
                    next,
                    hook,
                });
            } else if include_disabled {
                disabled.push(HookRow {
                    path,
                    last: runs.latest(&hook.id),
                    next: None,
                    hook,
                });
            }
        }
        enabled.sort_by(|a, b| {
            let scheduled = |row: &HookRow| matches!(row.hook.trigger, Trigger::Schedule(_));
            let slot = |row: &HookRow| row.next.map_or(Timestamp::MAX, |slot| slot.0);
            (!scheduled(a), slot(a), &a.hook.id).cmp(&(!scheduled(b), slot(b), &b.hook.id))
        });
        disabled.sort_by(|a, b| a.hook.id.cmp(&b.hook.id));
        enabled.extend(disabled);
        HookOverview {
            rows: enabled,
            errors,
        }
    }
}

impl HookRow {
    pub fn id(&self) -> &HookId {
        &self.hook.id
    }

    pub fn scheduled(&self) -> bool {
        matches!(self.hook.trigger, Trigger::Schedule(_))
    }

    /// The last run failed, timed out, or died before it wrote its end.
    pub fn last_failed(&self) -> bool {
        self.last
            .as_ref()
            .is_some_and(|record| match record.outcome {
                RunOutcome::Failed(_) | RunOutcome::TimedOut => true,
                RunOutcome::Running { .. } => record.is_abandoned(),
                _ => false,
            })
    }

    /// The next slot's local time, `08:30`.
    pub fn next_time(&self, now: &Zoned) -> Option<String> {
        let at = self.next?.0.to_zoned(now.time_zone().clone());
        Some(at.strftime("%H:%M").to_string())
    }

    /// Which day the next slot falls on, left out when it is today.
    pub fn next_day(&self, now: &Zoned) -> Option<String> {
        let at = self.next?.0.to_zoned(now.time_zone().clone());
        let ahead = (at.date() - now.date()).get_days();
        match ahead {
            ..=0 => None,
            1 => Some("tomorrow".to_owned()),
            2..=6 => Some(at.strftime("%A").to_string()),
            _ => Some(at.strftime("next %A").to_string()),
        }
    }

    /// The last result as one line, `ran 41 s, today 08:30`, or why it did not work.
    pub fn last_text(&self, now: &Zoned) -> String {
        let Some(record) = &self.last else {
            return "not run yet".to_owned();
        };
        let when = when(record.started, now);
        let took = || {
            let end = record.finished.unwrap_or(record.started);
            took(record.started.duration_until(end))
        };
        match &record.outcome {
            RunOutcome::Ok => format!("ran {}, {when}", took()),
            RunOutcome::Failed(why) => with_reason(format!("failed {when}"), why),
            RunOutcome::TimedOut => format!("timed out after {}, {when}", took()),
            RunOutcome::Running { .. } if record.is_abandoned() => {
                format!("stopped before it finished, {when}")
            }
            RunOutcome::Running { .. } => format!("running since {when}"),
            RunOutcome::SkippedDuplicate => format!("skipped {when}, a duplicate"),
            RunOutcome::SkippedStale(why) => with_reason(format!("skipped {when}"), why),
        }
    }
}

/// `lead, reason`, or just `lead` when the reason has no text to show.
fn with_reason(lead: String, why: &str) -> String {
    match first_line(why) {
        "" => lead,
        reason => format!("{lead}, {reason}"),
    }
}

fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

/// `41 s`, `2 min 5 s`, `1 h 5 min`, and `85 ms` below a second.
pub fn took(span: SignedDuration) -> String {
    let ms = span.as_millis().max(0);
    let secs = (ms + 500) / 1000;
    match ms {
        0..1000 => format!("{ms} ms"),
        _ if secs < 60 => format!("{secs} s"),
        _ if secs < 3600 => match secs % 60 {
            0 => format!("{} min", secs / 60),
            rest => format!("{} min {rest} s", secs / 60),
        },
        _ => match (secs % 3600) / 60 {
            0 => format!("{} h", secs / 3600),
            rest => format!("{} h {rest} min", secs / 3600),
        },
    }
}

/// `today 08:30`, `yesterday 08:30`, `Mon 08:30` within the last week, else `12 Nov 08:30`.
fn when(at: Timestamp, now: &Zoned) -> String {
    let at = at.to_zoned(now.time_zone().clone());
    let ago = (now.date() - at.date()).get_days();
    let time = at.strftime("%H:%M");
    match ago {
        0 => format!("today {time}"),
        1 => format!("yesterday {time}"),
        2..=6 => format!("{} {time}", at.strftime("%a")),
        _ => format!("{} {time}", at.strftime("%-d %b")),
    }
}

/// The clock for anything that decides what is due or next, as the Hooks tab reads it. It is
/// [`crate::catchup::clock`], except that a `SIGIL_NOW` that does not parse says so on stderr and
/// the real clock runs, because a tab must still draw. `tick` and `fire` refuse instead.
pub fn clock() -> Zoned {
    crate::catchup::clock().unwrap_or_else(|why| {
        eprintln!("sigil: {why}; the real clock runs");
        Zoned::now()
    })
}

/// The one parser of `SIGIL_NOW` and `--slot`: an RFC 3339 time (`2026-11-13T19:00:00-06:00`), a
/// zoned one (`2026-11-13T19:00:00+01:00[Europe/Madrid]`), a local one with no offset
/// (`2026-11-13T19:00`) or a date.
pub fn parse_now(text: &str, tz: TimeZone) -> Result<Zoned, String> {
    let text = text.trim();
    if let Ok(zoned) = text.parse::<Zoned>() {
        return Ok(zoned);
    }
    if let Ok(instant) = text.parse::<Timestamp>() {
        return Ok(instant.to_zoned(tz));
    }
    let local: DateTime = text
        .parse()
        .or_else(|_| {
            text.parse::<Date>()
                .map(|day| day.to_datetime(Default::default()))
        })
        .map_err(|_| {
            format!("{text:?} is not a time such as 2026-11-13T19:00 or 2026-11-13T19:00:00Z")
        })?;
    local
        .to_zoned(tz)
        .map_err(|e| format!("{text:?} is not a local time here: {e}"))
}

#[cfg(test)]
#[path = "overview_tests.rs"]
mod tests;
