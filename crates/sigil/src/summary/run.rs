//! One run of the Summary: bring a state up to a time by reading the new notes in batches, each
//! answered by the agent, parsed and applied, then saved. The panel, `sigil summary`, its
//! `--rebuild` and its `--at` all go through `run`.
//!
//! A run that writes holds `state/summary/lock`. The state is saved after every batch with an
//! atomic write, so a crash resumes after the last saved batch and nothing is applied twice.

use std::fs::{File, TryLockError};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::Duration;

use jiff::{Timestamp, Zoned};
use sigil_core::Paths;
use sigil_core::writer::{Mode, create_dir_durable, sync_dir, write_atomic};

use super::input::{self, Clock, Input};
use super::reply::Delta;
use super::state::State;
use super::view::Published;

/// A state file this big is not one Sigil wrote.
const MAX_STATE_FILE: usize = 16 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    /// Bring `state.json` up to now. With a throttle this is the panel's run: it skips asking
    /// when the last attempt is younger than the throttle, and it never waits for the lock.
    Advance { throttle: Option<Duration> },
    /// Replay every note from an empty state into `rebuild.json`, resuming one an interrupted
    /// rebuild left, then move it over `state.json`.
    Rebuild,
    /// Replay every note up to now from an empty state, in memory. Never locks, reads or writes
    /// `state/summary`.
    At,
}

#[derive(Debug)]
pub struct Ran {
    pub published: Published,
    /// What `published` was derived from.
    pub state: State,
    /// Reply items left out for naming a note or thread the prompt did not show.
    pub dropped: usize,
}

#[derive(Debug, PartialEq)]
pub enum RunError {
    /// Another run holds the lock.
    Busy,
    Failed(String),
}

/// Brings a state up to `now` and returns what it shows. `ask` sends one prompt to the agent;
/// `None` stops the run between batches. `landed` gets what to show whenever it changes: the
/// saved state first, if it was ever reduced, then each batch.
pub fn run(
    paths: &Paths,
    now: &Zoned,
    run: Run,
    mut ask: impl FnMut(String) -> Option<Result<String, String>>,
    mut landed: impl FnMut(&Published),
) -> Result<Ran, RunError> {
    let store = Store::new(paths);
    let waiting = super::waiting(paths, now.timestamp()).map_err(RunError::Failed)?;
    let show = |state: &State| Published::of(state, now, &waiting);
    let slot = Slot::of(run);
    if let Run::Advance { .. } = run {
        let saved = store.load(Slot::Current);
        if saved.updated.is_some() {
            landed(&show(&saved));
        }
    }
    let _lock = match run {
        Run::At => None,
        Run::Advance { throttle: Some(_) } => Some(store.lock(false)?),
        Run::Advance { throttle: None } | Run::Rebuild => Some(store.lock(true)?),
    };
    let mut state = slot.map(|slot| store.load(slot)).unwrap_or_default();
    let mut input = Input::gather(paths, &state, now).map_err(RunError::Failed)?;
    // Deleted notes leave at once, whether or not this run asks the agent anything.
    if prune(&mut state, &input)
        && let Some(slot) = slot
    {
        store.save(slot, &state)?;
        if let Run::Advance { .. } = run {
            landed(&show(&state));
        }
    }
    // Sessions with nothing to say count as read without asking.
    let before = input.pending();
    if mark_skipped(&mut state, &mut input, before)
        && let Some(slot) = slot
    {
        store.save(slot, &state)?;
    }
    let throttled = match run {
        Run::Advance {
            throttle: Some(throttle),
        } => state.attempted.is_some_and(|at| {
            let since = now.timestamp().as_second() - at.as_second();
            (0..throttle.as_secs() as i64).contains(&since)
        }),
        _ => false,
    };
    let mut dropped = 0;
    let mut stopped = false;
    if !input.is_empty() && !throttled {
        state.attempted = Some(now.timestamp());
        if let Some(slot) = slot {
            store.save(slot, &state)?;
        }
        let template = input::template(paths).map_err(RunError::Failed)?;
        let context = input::context(paths).map_err(RunError::Failed)?;
        let clock = clock(run, now);
        while let Some(batch) = input.next(&template, context.as_deref(), &state, &clock) {
            let Some(reply) = ask(batch.prompt) else {
                stopped = true;
                break;
            };
            let delta = reply
                .and_then(|text| Delta::parse(&text, &batch.seen))
                .map_err(RunError::Failed)?;
            dropped += delta.dropped.len();
            state.apply(delta, now.timestamp());
            let before = input.pending();
            mark_skipped(&mut state, &mut input, before);
            if let Some(slot) = slot {
                store.save(slot, &state)?;
            }
            landed(&show(&state));
        }
    }
    if run == Run::Rebuild && input.is_empty() && !stopped {
        store.save(Slot::Rebuild, &state)?;
        store.promote()?;
    }
    Ok(Ran {
        published: show(&state),
        state,
        dropped,
    })
}

/// The saved state as it is, empty when none was saved.
pub(super) fn saved(paths: &Paths) -> State {
    Store::new(paths).load(Slot::Current)
}

/// What the saved state shows at `now`, for `--no-refresh`: waiting agents are read live and
/// deleted notes are left out in memory. Asks no agent, and neither locks nor writes
/// `state/summary`.
pub fn cached(paths: &Paths, now: &Zoned) -> Result<Ran, String> {
    let waiting = super::waiting(paths, now.timestamp())?;
    let mut state = saved(paths);
    let input = Input::gather(paths, &state, now)?;
    prune(&mut state, &input);
    Ok(Ran {
        published: Published::of(&state, now, &waiting),
        state,
        dropped: 0,
    })
}

/// The first prompt `run` would send, for `--context-only`. Locks and writes no summary state.
/// `None` when no note is new.
pub fn first_prompt(paths: &Paths, now: &Zoned, run: Run) -> Result<Option<String>, String> {
    let store = Store::new(paths);
    let mut state = Slot::of(run)
        .map(|slot| store.load(slot))
        .unwrap_or_default();
    let mut input = Input::gather(paths, &state, now)?;
    prune(&mut state, &input);
    let template = input::template(paths)?;
    let context = input::context(paths)?;
    Ok(input
        .next(&template, context.as_deref(), &state, &clock(run, now))
        .map(|batch| batch.prompt))
}

/// Marks the skipped sessions older than `pending`, the oldest note still to read, or all of
/// them when none is left. A newer one waits: the newest stamp read is how `Input::gather`
/// tells which known notes to open, so it must not pass a note that is still unread.
fn mark_skipped(state: &mut State, input: &mut Input, pending: Option<Timestamp>) -> bool {
    let ready = input
        .skipped
        .partition_point(|(_, stamp)| pending.is_none_or(|pending| *stamp < pending));
    let mut changed = false;
    for (key, stamp) in input.skipped.drain(..ready) {
        changed |= state.mark_read(key, stamp);
    }
    changed
}

fn prune(state: &mut State, input: &Input) -> bool {
    input
        .present
        .as_ref()
        .is_some_and(|present| state.prune_missing(present))
}

fn clock(run: Run, now: &Zoned) -> Clock {
    match run {
        Run::Rebuild => Clock::Notes(now.time_zone().clone()),
        Run::Advance { .. } => Clock::Now(now.clone()),
        Run::At => Clock::Replay(now.clone()),
    }
}

/// Which file a run reads and writes.
#[derive(Clone, Copy)]
enum Slot {
    Current,
    Rebuild,
}

impl Slot {
    fn of(run: Run) -> Option<Slot> {
        match run {
            Run::Advance { .. } => Some(Slot::Current),
            Run::Rebuild => Some(Slot::Rebuild),
            Run::At => None,
        }
    }

    fn file(self) -> &'static str {
        match self {
            Slot::Current => "state.json",
            Slot::Rebuild => "rebuild.json",
        }
    }
}

struct Store {
    dir: PathBuf,
}

impl Store {
    fn new(paths: &Paths) -> Store {
        Store {
            dir: paths.state.join("summary"),
        }
    }

    /// A missing, unreadable or other-format file loads empty, so the next run rebuilds it.
    fn load(&self, slot: Slot) -> State {
        input::read(&self.dir.join(slot.file()), MAX_STATE_FILE)
            .ok()
            .and_then(|text| State::from_json(&text))
            .unwrap_or_default()
    }

    fn save(&self, slot: Slot, state: &State) -> Result<(), RunError> {
        create_dir_durable(&self.dir).map_err(failed)?;
        let path = self.dir.join(slot.file());
        write_atomic(&path, state.to_json().as_bytes(), Mode::Replace).map_err(failed)
    }

    fn promote(&self) -> Result<(), RunError> {
        let from = self.dir.join(Slot::Rebuild.file());
        std::fs::rename(&from, self.dir.join(Slot::Current.file()))
            .map_err(|error| failed(format!("{}: {error}", from.display())))?;
        sync_dir(&self.dir).map_err(failed)
    }

    /// The lock is released when the returned file closes.
    fn lock(&self, wait: bool) -> Result<File, RunError> {
        create_dir_durable(&self.dir).map_err(failed)?;
        let path = self.dir.join("lock");
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
            .map_err(|error| failed(format!("{}: {error}", path.display())))?;
        if wait {
            file.lock().map_err(failed)?;
            return Ok(file);
        }
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(TryLockError::WouldBlock) => Err(RunError::Busy),
            Err(TryLockError::Error(error)) => Err(failed(error)),
        }
    }
}

fn failed(error: impl std::fmt::Display) -> RunError {
    RunError::Failed(error.to_string())
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
