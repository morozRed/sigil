//! One decision serves every way a slot can arrive: launchd firing on time, launchd running a
//! slot it coalesced during sleep, `RunAtLoad` after login, and a hand-run `sigil hooks tick`.
//! Each asks the run log for the latest due slot, and the log's slot claim lets exactly one of
//! them run it.

use std::fs::OpenOptions;
use std::time::Duration;

pub use jiff::Zoned;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use sigil_core::writer::create_dir_durable;
use sigil_core::{Error, HookId, Paths, Result};

use crate::agent_step::{Local, Runtime};
use crate::hook::{Action, Hook, MissedPolicy, Trigger};
use crate::launchd::{Place, write_small};
use crate::regular_file;
use crate::runlog::{Claim, FiredBy, RunId, RunLog, RunOutcome, RunRecord, SlotKey};
use crate::runner::{self, Ran};
use crate::schedule::{Schedule, Slot};

/// A slot reached this soon after its time is launchd firing on time. Later is a catch-up.
pub const ON_TIME: Duration = Duration::from_secs(60);

/// A `running` record whose process is still alive is not a run once it is older than this, or
/// than twice the hook's longest agent timeout, whichever is longer. It is a recycled pid or a hang.
pub const MIN_STUCK: Duration = Duration::from_secs(60 * 60);

/// At most this many unrecorded slots before the latest are closed as superseded in one tick.
const SUPERSEDED_LIMIT: usize = 14;

/// The current time. `SIGIL_NOW` replaces it for tests and lanes. It reads as an RFC 3339 instant
/// such as `2026-11-10T09:05:00+01:00`, a zoned one, or a local time such as `2026-11-10T09:05` in
/// the zone `TZ` (or the system) names. A value that does not parse is an error, never a silent fallback
/// to the real clock, because a lane that thinks it is in the future must not run in the present.
pub fn clock() -> std::result::Result<Zoned, String> {
    match std::env::var("SIGIL_NOW") {
        Ok(text) => instant(&text).map_err(|why| format!("SIGIL_NOW: {why}")),
        Err(std::env::VarError::NotPresent) => Ok(Zoned::now()),
        Err(error) => Err(format!("SIGIL_NOW: {error}")),
    }
}

/// An instant given as text, read by the parser the Hooks tab's clock shares.
pub fn instant(text: &str) -> std::result::Result<Zoned, String> {
    crate::overview::parse_now(text, TimeZone::system())
}

/// How a tick or a forced fire ended.
#[derive(Debug)]
pub enum Ticked {
    /// Nothing was owed: the hook has no schedule, the slot already has its record, or another
    /// process is running it.
    Idle,
    Ran(Ran),
    /// The slot was too late for the hook's `missed` policy and is recorded as skipped.
    Skipped(RunRecord),
    /// Another process claimed the slot first. This run's `skipped_duplicate` record is the proof.
    Duplicate(RunRecord),
    /// A `running` record whose process died, or is alive long past any run. Its slot is closed
    /// as failed and is never run again.
    Reported(RunRecord),
}

/// A slot that no record holds, and what the hook's `missed` policy says to do with it.
#[derive(Debug, PartialEq)]
pub struct Owed {
    pub key: SlotKey,
    pub verdict: Verdict,
    /// Slots between the hook's newest recorded slot and `key` that no record holds.
    pub earlier: Vec<Slot>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Run,
    TooLate(String),
}

#[derive(Debug)]
pub enum Due {
    Nothing,
    Owed(Owed),
}

/// Posts a notification. The posting side decides whether it can, so a hook process outside the
/// app bundle says so and the run goes on.
pub trait Notifier {
    /// Whether a post from this process can reach the user. A slot's one notice is spent only on
    /// a poster that can, so a `tick` run from a terminal leaves it for launchd's.
    fn can_post(&self) -> bool {
        true
    }

    fn post(&self, id: &str, title: &str, body: &str) -> std::result::Result<(), String>;
}

pub struct Silent;

impl Notifier for Silent {
    fn can_post(&self) -> bool {
        false
    }

    fn post(&self, _: &str, _: &str, _: &str) -> std::result::Result<(), String> {
        Ok(())
    }
}

/// The latest due slot that has no record, within the hook's `missed` window. Reads the run log
/// and nothing else. A `running` record that is stranded is [`tick`]'s to close, not owed.
pub fn due(paths: &Paths, hook: &Hook, now: &Zoned) -> Result<Due> {
    let Trigger::Schedule(schedule) = &hook.trigger else {
        return Ok(Due::Nothing);
    };
    if !hook.enabled {
        return Ok(Due::Nothing);
    }
    let tz = now.time_zone();
    let Some(latest) = schedule.latest_due(now.timestamp(), tz) else {
        return Ok(Due::Nothing);
    };
    let armed = armed(paths, &hook.id);
    if armed.is_some_and(|armed| latest.0 < armed) {
        return Ok(Due::Nothing);
    }
    let log = RunLog::new(paths);
    let key = SlotKey {
        hook: hook.id.clone(),
        slot: latest,
    };
    if !matches!(inspect(&log, hook, &key, now)?, Slotted::Free) {
        return Ok(Due::Nothing);
    }
    let missed_by = lateness(now, latest);
    let newest = log.latest(&hook.id).and_then(|newest| newest.slot);
    let earlier = unrecorded_before(schedule, tz, newest, armed, latest);
    Ok(Due::Owed(Owed {
        verdict: verdict(hook.missed, missed_by, latest, tz),
        key,
        earlier,
    }))
}

/// Closes every stranded `running` record of the hook, on whatever slot, then runs or skips the
/// slot that is owed at `now`. It returns what it did with the owed slot, or [`Ticked::Reported`]
/// when closing a stranded record was all it did.
pub fn tick(paths: &Paths, hook: &Hook, now: &Zoned, notifier: &dyn Notifier) -> Result<Ticked> {
    tick_with(paths, hook, now, notifier, &Local)
}

pub fn tick_with(
    paths: &Paths,
    hook: &Hook,
    now: &Zoned,
    notifier: &dyn Notifier,
    runtime: &dyn Runtime,
) -> Result<Ticked> {
    let mut closed = Vec::new();
    for record in RunLog::new(paths).running(&hook.id)? {
        if stranded(hook, &record, now) {
            closed.extend(close(paths, hook, record, now, notifier)?);
        }
    }
    let done = match due(paths, hook, now)? {
        Due::Nothing => Ticked::Idle,
        Due::Owed(owed) => attempt(paths, hook, &owed, now, notifier, runtime)?,
    };
    let mut closed = closed.into_iter();
    match (done, closed.next()) {
        (Ticked::Idle, Some(record)) => Ok(Ticked::Reported(record)),
        (done, first) => {
            for record in first.into_iter().chain(closed) {
                eprintln!("sigil hooks: {}", record.row());
            }
            Ok(done)
        }
    }
}

/// Forces one slot, whether or not the schedule has it, for lanes. It still claims the slot, so
/// firing a slot that has run does nothing.
pub fn fire(
    paths: &Paths,
    hook: &Hook,
    slot: Slot,
    now: &Zoned,
    notifier: &dyn Notifier,
) -> Result<Ticked> {
    fire_with(paths, hook, slot, now, notifier, &Local)
}

pub fn fire_with(
    paths: &Paths,
    hook: &Hook,
    slot: Slot,
    now: &Zoned,
    notifier: &dyn Notifier,
    runtime: &dyn Runtime,
) -> Result<Ticked> {
    let key = SlotKey {
        hook: hook.id.clone(),
        slot,
    };
    match inspect(&RunLog::new(paths), hook, &key, now)? {
        Slotted::Handled => Ok(Ticked::Idle),
        Slotted::Stranded(record) => {
            Ok(close(paths, hook, *record, now, notifier)?.map_or(Ticked::Idle, Ticked::Reported))
        }
        Slotted::Free => {
            let owed = Owed {
                key,
                verdict: Verdict::Run,
                earlier: Vec::new(),
            };
            attempt(paths, hook, &owed, now, notifier, runtime)
        }
    }
}

enum Slotted {
    Free,
    Handled,
    Stranded(Box<RunRecord>),
}

/// A slot is free only when no record holds it. A record that holds it is handled, or stranded
/// when it is `running` and its process died or has outlived any run.
fn inspect(log: &RunLog, hook: &Hook, key: &SlotKey, now: &Zoned) -> Result<Slotted> {
    let Some(held) = log.for_slot(key)? else {
        return Ok(Slotted::Free);
    };
    Ok(match held.outcome {
        RunOutcome::Running { .. } if stranded(hook, &held, now) => {
            Slotted::Stranded(Box::new(held))
        }
        _ => Slotted::Handled,
    })
}

fn stranded(hook: &Hook, held: &RunRecord, now: &Zoned) -> bool {
    held.is_abandoned() || outlived(hook, held, now)
}

pub fn stuck_after(hook: &Hook) -> Duration {
    let agent_time = hook
        .steps
        .iter()
        .filter_map(|step| match step {
            Action::RunAgent { timeout, .. } => Some(*timeout),
            _ => None,
        })
        .fold(Duration::ZERO, Duration::saturating_add);
    MIN_STUCK.max(agent_time.saturating_mul(2))
}

fn outlived(hook: &Hook, held: &RunRecord, now: &Zoned) -> bool {
    lateness_since(now.timestamp(), held.started) > stuck_after(hook)
}

fn verdict(policy: MissedPolicy, missed_by: Duration, slot: Slot, tz: &TimeZone) -> Verdict {
    let late = friendly(missed_by);
    let at = label(slot, tz);
    match policy {
        _ if missed_by <= ON_TIME => Verdict::Run,
        MissedPolicy::CatchUpWithin(window) if missed_by <= window => Verdict::Run,
        MissedPolicy::CatchUpWithin(window) => Verdict::TooLate(format!(
            "the {at} slot was {late} late, past the hook's {} catch-up window",
            friendly(window)
        )),
        MissedPolicy::Skip => Verdict::TooLate(format!(
            "the {at} slot was {late} late, and the hook's missed policy is skip"
        )),
    }
}

fn attempt(
    paths: &Paths,
    hook: &Hook,
    owed: &Owed,
    now: &Zoned,
    notifier: &dyn Notifier,
    runtime: &dyn Runtime,
) -> Result<Ticked> {
    let log = RunLog::new(paths);
    let tz = now.time_zone();
    let missed_by = lateness(now, owed.key.slot);
    let fired_by = match missed_by <= ON_TIME {
        true => FiredBy::Launchd,
        false => FiredBy::CatchUp { missed_by },
    };
    let mut record = match log.claim(&owed.key, fired_by, now.timestamp())? {
        Claim::Claimed(record) => record,
        Claim::SkippedDuplicate(_) => {
            return duplicate(&log, &owed.key, fired_by, now).map(Ticked::Duplicate);
        }
    };
    let later = label(owed.key.slot, tz);
    for slot in &owed.earlier {
        let key = SlotKey {
            hook: hook.id.clone(),
            slot: *slot,
        };
        let missed = FiredBy::CatchUp {
            missed_by: lateness(now, *slot),
        };
        let why = format!("superseded, because the {later} slot was due when Sigil caught up");
        skip(&log, &key, missed, why, now)?;
    }
    match &owed.verdict {
        Verdict::TooLate(why) => {
            record.outcome = RunOutcome::SkippedStale(why.clone());
            record.finished = Some(now.timestamp());
            log.finish(&record)?;
            let body = format!("Skipped: {why}.");
            notify_once(
                paths,
                &owed.key,
                notifier,
                &format!("{} was missed", hook.title),
                &body,
            );
            Ok(Ticked::Skipped(record))
        }
        Verdict::Run => {
            let slot_time = owed.key.slot.0.to_zoned(tz.clone());
            let ran = runner::execute_with(paths, &log, hook, record, &slot_time, runtime)?;
            if let RunOutcome::Failed(_) | RunOutcome::TimedOut = ran.record.outcome {
                let body = match &ran.record.outcome {
                    RunOutcome::Failed(why) => why.clone(),
                    _ => "It ran past its timeout.".to_owned(),
                };
                notify_once(
                    paths,
                    &owed.key,
                    notifier,
                    &format!("{} failed", hook.title),
                    &body,
                );
            }
            Ok(Ticked::Ran(ran))
        }
    }
}

/// Closes a slot as skipped through the same claim a run takes, so two processes recording the
/// same missed slot write one record. `None` when the slot already has its record.
fn skip(
    log: &RunLog,
    key: &SlotKey,
    fired_by: FiredBy,
    why: String,
    now: &Zoned,
) -> Result<Option<RunRecord>> {
    match log.claim(key, fired_by, now.timestamp())? {
        Claim::Claimed(mut record) => {
            record.outcome = RunOutcome::SkippedStale(why);
            record.finished = Some(now.timestamp());
            log.finish(&record)?;
            Ok(Some(record))
        }
        Claim::SkippedDuplicate(_) => Ok(None),
    }
}

fn duplicate(log: &RunLog, key: &SlotKey, fired_by: FiredBy, now: &Zoned) -> Result<RunRecord> {
    let record = RunRecord {
        run: RunId::generate(),
        hook: key.hook.clone(),
        slot: Some(key.slot),
        fired_by,
        started: now.timestamp(),
        finished: Some(now.timestamp()),
        outcome: RunOutcome::SkippedDuplicate,
        agent: None,
        prompt_digest: None,
        output: None,
    };
    log.finish(&record)?;
    Ok(record)
}

/// Ends a stranded record as failed and posts the failure once. A run whose process died is
/// never run again, because its steps may have finished before it died. `None` when another
/// process closed the record first.
fn close(
    paths: &Paths,
    hook: &Hook,
    record: RunRecord,
    now: &Zoned,
    notifier: &dyn Notifier,
) -> Result<Option<RunRecord>> {
    let RunOutcome::Running { pid } = record.outcome else {
        return Ok(None);
    };
    let why = match record.is_abandoned() {
        true => format!("its run (pid {pid}) died before it finished; not rerun"),
        false => {
            let age = friendly(lateness_since(now.timestamp(), record.started));
            format!("never finished: process {pid} was still alive {age} after it started")
        }
    };
    let Some(slot) = record.slot else {
        return Ok(None);
    };
    let Some(closed) = RunLog::new(paths).close_running(&record, why.clone(), now.timestamp())?
    else {
        return Ok(None);
    };
    let key = SlotKey {
        hook: hook.id.clone(),
        slot,
    };
    notify_once(
        paths,
        &key,
        notifier,
        &format!("{} failed", hook.title),
        &why,
    );
    Ok(Some(closed))
}

/// A notification for a slot goes out at most once, however many ticks retry it. The marker is
/// created before the post, so a crash between the two loses the notification and never doubles
/// it. A marker that cannot be created means no post, because posting without it could repeat.
/// A poster that cannot post makes no marker, and one that reports a refusal gives its marker
/// back, because nothing was posted to repeat. Nothing here can fail the run.
fn notify_once(paths: &Paths, key: &SlotKey, notifier: &dyn Notifier, title: &str, body: &str) {
    if !notifier.can_post() {
        return;
    }
    let dir = paths.state.join("runs").join(key.hook.as_str());
    let marker = dir.join(format!(".notified-{}", key.slot.key()));
    let created = create_dir_durable(&dir)
        .map_err(|error| error.to_string())
        .and_then(|()| {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&marker)
                .map_err(|error| error.kind().to_string() + ": " + &error.to_string())
        });
    match created {
        Ok(_) => {}
        Err(_) if marker.exists() => return,
        Err(error) => {
            eprintln!(
                "sigil hooks: no notification for {}: {error}",
                marker.display()
            );
            return;
        }
    }
    let id = format!("hook-{}-{}", key.hook, key.slot.key());
    if let Err(error) = notifier.post(&id, title, body) {
        let _ = std::fs::remove_file(&marker);
        eprintln!("sigil hooks: no notification for {}: {error}", key.hook);
    }
}

/// The slots no record holds between the hook's lower bound and `latest`. The bound is the newest
/// recorded slot or the arming time, whichever is later, so a hook that never ran still records
/// the slots it missed since it was armed. A hook with neither has no bound.
fn unrecorded_before(
    schedule: &Schedule,
    tz: &TimeZone,
    newest: Option<Slot>,
    armed: Option<Timestamp>,
    latest: Slot,
) -> Vec<Slot> {
    let from = match (newest, armed) {
        (Some(newest), Some(armed)) => armed.max(newest.0),
        (Some(newest), None) => newest.0,
        (None, Some(armed)) => armed
            .checked_sub(SignedDuration::from_nanos(1))
            .unwrap_or(armed),
        (None, None) => return Vec::new(),
    };
    let mut slots = schedule.slots_between(from, latest.0, tz);
    slots.retain(|slot| *slot != latest && Some(*slot) != newest);
    let drop = slots.len().saturating_sub(SUPERSEDED_LIMIT);
    slots.split_off(drop)
}

fn lateness(now: &Zoned, slot: Slot) -> Duration {
    lateness_since(now.timestamp(), slot.0)
}

fn lateness_since(now: Timestamp, then: Timestamp) -> Duration {
    Duration::try_from(now.duration_since(then)).unwrap_or_default()
}

fn friendly(duration: Duration) -> String {
    let signed = SignedDuration::try_from(duration).unwrap_or_default();
    format!("{signed:#}")
}

fn label(slot: Slot, tz: &TimeZone) -> String {
    slot.0.to_zoned(tz.clone()).strftime("%a %H:%M").to_string()
}

fn armed_file(paths: &Paths, hook: &HookId) -> std::path::PathBuf {
    paths.state.join("launchd").join(format!("{hook}.armed"))
}

/// When `sync` first scheduled the hook. A slot before it was never owed, so a hook created at
/// 10:00 does not run, or report as missed, its 08:30 slot. A hook that was never synced has no
/// such time, and every due slot is owed.
pub fn armed(paths: &Paths, hook: &HookId) -> Option<Timestamp> {
    let bytes = regular_file::read(&armed_file(paths, hook)).ok()?;
    std::str::from_utf8(&bytes).ok()?.trim().parse().ok()
}

/// Records the arming time once. Later calls keep the first.
pub fn arm(paths: &Paths, hook: &HookId, now: Timestamp) -> Result<()> {
    let file = armed_file(paths, hook);
    let dir = file.parent().expect("a file path has a folder");
    create_dir_durable(dir)?;
    match write_small(
        &dir.join(".armed"),
        &file,
        format!("{now}\n").as_bytes(),
        Place::CreateNew,
    ) {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(source) => Err(Error::Io { path: file, source }),
    }
}

pub fn disarm(paths: &Paths, hook: &HookId) {
    let _ = std::fs::remove_file(armed_file(paths, hook));
}

#[cfg(test)]
#[path = "catchup_tests.rs"]
mod tests;
