//! The Today Summary in the panel: a worker thread that runs the Summary when the panel asks,
//! and hands back what to show. It never runs on its own, so a hidden panel costs nothing.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use futures_channel::oneshot;
use jiff::Timestamp;
use sigil_core::{Config, Paths};

use super::CloseKind;
use super::run::{Run, RunError, run};
use super::state::{NoteKey, ThreadId};
use super::view::Published;

#[derive(Default)]
pub struct TodaySummary {
    worker: Option<Worker>,
    waker: Option<rune::Waker>,
    paths: Option<Paths>,
    shown: Shown,
    failed: bool,
    context_blank: bool,
    /// Threads the user closed from the Summary, how, and when. Each shows done or dropped until
    /// a run that started after it lands, which read the capture and says for itself.
    closed: Vec<(ThreadId, CloseKind, Timestamp)>,
}

/// `Pending` until the worker first publishes, which it does at once unless no state was ever
/// reduced and the first reduction is still running. An empty `Ready` is a real answer:
/// nothing is open.
#[derive(Default)]
enum Shown {
    #[default]
    Pending,
    Ready(Box<Published>),
}

impl TodaySummary {
    pub fn attach(&mut self, paths: Paths, config: Config) {
        self.paths = Some(paths);
        self.set_config(config);
    }

    /// Swaps the config of a running summary. The worker keeps its thread and what shows stays,
    /// so a changed refresh interval or timeout costs nothing. A job already asking its agent
    /// finishes with the config it started with. Naming no agent stops the worker, and naming
    /// one starts it.
    pub fn set_config(&mut self, config: Config) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        if config.summary.agent.is_none() {
            if self.worker.take().is_some() {
                self.shown = Shown::Pending;
            }
            self.failed = false;
            self.context_blank = false;
            self.closed.clear();
            return;
        }
        match &self.worker {
            Some(worker) => *worker.config.lock().unwrap() = config,
            None => self.worker = Worker::spawn(paths, config).map_err(log).ok(),
        }
    }

    pub fn set_waker(&mut self, waker: rune::Waker) {
        self.waker = Some(waker);
    }

    pub fn enabled(&self) -> bool {
        self.worker.is_some()
    }

    /// Rebuilds the Summary from every note now, whatever `summary.refresh_minutes` says. A run
    /// already asking the agent is left to finish, and the lock keeps a run from the CLI from
    /// being doubled. Returns whether a rebuild was queued.
    pub fn rebuild_now(&self) -> bool {
        if self.busy() {
            return false;
        }
        self.enqueue(RefreshMode::Rebuild)
    }

    /// Reads the new notes now, whatever `summary.refresh_minutes` says. During a run it waits
    /// its turn, since that run may have started before the newest note. Returns whether a run
    /// was queued.
    pub fn advance_now(&self) -> bool {
        self.enqueue(RefreshMode::Advance)
    }

    fn enqueue(&self, mode: RefreshMode) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| worker.enqueue(self.waker.clone(), mode))
    }

    /// Shows the thread done or dropped at once, until a run that started after `at` lands.
    pub fn close_as(&mut self, thread: ThreadId, kind: CloseKind, at: Timestamp) {
        self.closed.push((thread, kind, at));
    }

    pub fn closed(&self, thread: ThreadId) -> bool {
        self.close_kind(thread).is_some()
    }

    /// How the user closed the thread, while no later run has spoken for it.
    pub fn close_kind(&self, thread: ThreadId) -> Option<CloseKind> {
        self.closed
            .iter()
            .rev()
            .find(|(id, ..)| *id == thread)
            .map(|(_, kind, _)| *kind)
    }

    /// The agent is reading new notes, or an explicit refresh/rebuild is in flight.
    pub fn busy(&self) -> bool {
        self.worker.as_ref().is_some_and(|worker| {
            worker.asking.load(Ordering::Relaxed)
                || worker.manual_done.load(Ordering::Acquire)
                    < worker.manual_pending.load(Ordering::Acquire)
        })
    }

    /// Reads the new notes, unless the agent was asked within `summary.refresh_minutes`.
    pub fn request(&self) {
        self.enqueue(RefreshMode::Throttled);
    }

    /// Takes what the worker published last. Whether anything on screen changed.
    pub fn take(&mut self) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };
        let failed = worker.failed.load(Ordering::Relaxed);
        let mut moved = std::mem::replace(&mut self.failed, failed) != failed;
        let Some(published) = worker.results.try_iter().last() else {
            return moved;
        };
        // The worker looked at `context.md` before it published.
        let blank = worker.context_blank.load(Ordering::Relaxed);
        moved |= std::mem::replace(&mut self.context_blank, blank) != blank;
        let before = self.closed.len();
        self.closed
            .retain(|(.., at)| published.updated.is_none_or(|updated| updated <= *at));
        if matches!(&self.shown, Shown::Ready(shown) if **shown == published) {
            return moved || self.closed.len() != before;
        }
        self.shown = Shown::Ready(Box::new(published));
        true
    }

    /// Has something to show, so the Notes tab opens on its Summary.
    pub fn ready(&self) -> bool {
        self.published()
            .is_some_and(|published| !published.brief.is_empty())
    }

    /// Which stream a note fed, for subtle tags on Notes → List.
    pub fn stream_for(&self, key: &NoteKey) -> Option<&str> {
        self.published()?.note_streams.get(key).map(String::as_str)
    }

    pub fn published(&self) -> Option<&Published> {
        match &self.shown {
            Shown::Ready(published) => Some(published),
            _ => None,
        }
    }

    /// The agent's last run failed, so the Summary says so instead of showing nothing.
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// `context.md` told the agent nothing when the worker last looked.
    pub fn context_blank(&self) -> bool {
        self.context_blank
    }
}

/// A summary showing `published`, as if its worker had published it.
#[cfg(test)]
impl TodaySummary {
    pub fn showing(published: Published) -> TodaySummary {
        TodaySummary {
            shown: Shown::Ready(Box::new(published)),
            ..TodaySummary::default()
        }
    }
}

/// How much a request asks. Requests that wait together run once, as the greatest of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum RefreshMode {
    /// A summon or a tab switch: asks only outside `summary.refresh_minutes`.
    Throttled,
    /// A changed note or a press: reads what is new now.
    Advance,
    /// Rereads every note from scratch, so a judgment the summary got wrong earlier is made
    /// again, not kept.
    Rebuild,
}

struct Request {
    waker: Option<rune::Waker>,
    mode: RefreshMode,
    /// Non-zero for explicit `advance_now` / `rebuild_now` requests.
    manual_seq: u64,
}

#[derive(Default)]
struct Pending {
    request: Option<Request>,
    stopped: bool,
}

impl Pending {
    fn push(&mut self, waker: Option<rune::Waker>, mode: RefreshMode, manual_seq: u64) {
        match &mut self.request {
            Some(queued) => {
                queued.mode = queued.mode.max(mode);
                queued.manual_seq = queued.manual_seq.max(manual_seq);
                if waker.is_some() {
                    queued.waker = waker;
                }
            }
            None => {
                self.request = Some(Request {
                    waker,
                    mode,
                    manual_seq,
                })
            }
        }
    }
}

struct Worker {
    pending: Arc<(Mutex<Pending>, Condvar)>,
    results: Receiver<Published>,
    /// Read at the start of each job, so `TodaySummary::set_config` applies to the next one.
    config: Arc<Mutex<Config>>,
    stop: Option<oneshot::Sender<()>>,
    phase: Arc<Mutex<Phase>>,
    /// Whether the agent's last recorded run failed. Written by the worker after each job.
    failed: Arc<AtomicBool>,
    /// A job is asking the agent. Set at its first prompt and cleared when it ends.
    asking: Arc<AtomicBool>,
    /// Sequence number of the newest manual refresh/rebuild enqueued.
    manual_pending: Arc<AtomicU64>,
    /// Sequence number of the newest manual refresh/rebuild finished by the worker.
    manual_done: Arc<AtomicU64>,
    /// Read by the worker at the start of each job, never by a frame.
    context_blank: Arc<AtomicBool>,
    #[cfg(test)]
    thread: Option<std::thread::JoinHandle<()>>,
}

enum Phase {
    Preparing,
    Agent(Receiver<()>),
    Stopped,
}

impl Worker {
    fn enqueue(&self, waker: Option<rune::Waker>, mode: RefreshMode) -> bool {
        let (lock, wake) = &*self.pending;
        let mut pending = lock.lock().unwrap();
        if pending.stopped {
            return false;
        }
        let manual_seq = if mode == RefreshMode::Throttled {
            0
        } else {
            self.manual_pending.fetch_add(1, Ordering::AcqRel) + 1
        };
        pending.push(waker, mode, manual_seq);
        wake.notify_one();
        true
    }

    fn spawn(paths: Paths, config: Config) -> std::io::Result<Worker> {
        if let Some(moved) = super::moved_prompt(&paths) {
            log(moved);
        }
        let config = Arc::new(Mutex::new(config));
        let shared = config.clone();
        let pending = Arc::new((Mutex::new(Pending::default()), Condvar::new()));
        let jobs = pending.clone();
        let (send, results) = mpsc::channel();
        let (stop, mut cancelled) = oneshot::channel();
        let phase = Arc::new(Mutex::new(Phase::Preparing));
        let running = phase.clone();
        let failed = Arc::new(AtomicBool::new(false));
        let failing = failed.clone();
        let asking = Arc::new(AtomicBool::new(false));
        let asked = asking.clone();
        let manual_pending = Arc::new(AtomicU64::new(0));
        let manual_done = Arc::new(AtomicU64::new(0));
        let done = manual_done.clone();
        let context_blank = Arc::new(AtomicBool::new(false));
        let blank = context_blank.clone();
        let thread = std::thread::Builder::new()
            .name("sigil-today-summary".into())
            .spawn(move || {
                let (lock, wake) = &*jobs;
                loop {
                    let Request {
                        waker,
                        mode,
                        manual_seq,
                    } = {
                        let mut pending = lock.lock().unwrap();
                        loop {
                            if pending.stopped || cancelled.try_recv() != Ok(None) {
                                return;
                            }
                            if let Some(request) = pending.request.take() {
                                break request;
                            }
                            pending = wake.wait(pending).unwrap();
                        }
                    };
                    let config = shared.lock().unwrap().clone();
                    blank.store(super::context_blank(&paths), Ordering::Relaxed);
                    let agent = config.summary.agent.clone().expect("configured worker");
                    let publish = |published: &Published| {
                        if send.send(published.clone()).is_ok()
                            && let Some(waker) = &waker
                        {
                            waker();
                        }
                    };
                    let wake = || {
                        if let Some(waker) = &waker {
                            waker();
                        }
                    };
                    let throttle =
                        Duration::from_secs(u64::from(config.summary.refresh_minutes).max(1) * 60);
                    let ask = |prompt| {
                        let (completed, wait) = mpsc::channel();
                        {
                            let mut phase = running.lock().unwrap();
                            if matches!(*phase, Phase::Stopped) {
                                return None;
                            }
                            *phase = Phase::Agent(wait);
                        }
                        if !asked.swap(true, Ordering::Relaxed) {
                            wake();
                        }
                        let answer = super::ask_agent(&paths, &config, &agent, prompt, async {
                            let _ = (&mut cancelled).await;
                        });
                        let mut phase = running.lock().unwrap();
                        if matches!(*phase, Phase::Agent(_)) {
                            *phase = Phase::Preparing;
                        }
                        drop(completed);
                        Some(answer)
                    };
                    let now = sigil_hooks::overview::clock();
                    let ran = match mode {
                        // The rebuild starts from an empty state, so its batches stay off screen
                        // and the Summary changes once, when it lands.
                        RefreshMode::Rebuild => {
                            run(&paths, &now, Run::Rebuild, ask, |_: &Published| {})
                        }
                        RefreshMode::Throttled | RefreshMode::Advance => {
                            let throttle = (mode == RefreshMode::Throttled).then_some(throttle);
                            run(&paths, &now, Run::Advance { throttle }, ask, &publish)
                        }
                    };
                    let mut should_wake = asked.swap(false, Ordering::Relaxed);
                    if manual_seq > 0 {
                        done.store(manual_seq, Ordering::Release);
                        should_wake = true;
                    }
                    if should_wake {
                        wake();
                    }
                    // The status reads the agent's record and may probe the login PATH, so it is
                    // asked here and never on the UI thread.
                    let now_failed = match ran {
                        Ok(ran) => {
                            publish(&ran.published);
                            (failing.load(Ordering::Relaxed)
                                && ran.state.attempted > ran.state.updated)
                                || matches!(
                                    sigil_acp::status(&paths, &config, &agent),
                                    sigil_acp::AgentStatus::Failed { .. }
                                )
                        }
                        // A rebuild from the CLI holds the lock: what shows stays.
                        Err(RunError::Busy) => continue,
                        Err(RunError::Failed(error)) => {
                            log(error);
                            true
                        }
                    };
                    if failing.swap(now_failed, Ordering::Relaxed) != now_failed
                        && let Some(waker) = &waker
                    {
                        waker();
                    }
                }
            })?;
        #[cfg(not(test))]
        drop(thread);
        Ok(Worker {
            pending,
            results,
            config,
            stop: Some(stop),
            phase,
            failed,
            asking,
            manual_pending,
            manual_done,
            context_blank,
            #[cfg(test)]
            thread: Some(thread),
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Preparation can wait for SQLite. Only an active ACP turn needs reaping at exit.
        let phase = std::mem::replace(&mut *self.phase.lock().unwrap(), Phase::Stopped);
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        {
            let (lock, wake) = &*self.pending;
            lock.lock().unwrap().stopped = true;
            wake.notify_one();
        }
        if let Phase::Agent(wait) = phase {
            let _ = wait.recv();
        }
    }
}

fn log(error: impl std::fmt::Display) {
    eprintln!("sigil panel: today's summary: {error}");
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;
