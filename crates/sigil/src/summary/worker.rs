//! The Today Summary in the panel: a worker thread that runs the Summary when the panel asks,
//! and hands back what to show. It never runs on its own, so a hidden panel costs nothing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_channel::oneshot;
use jiff::Timestamp;
use sigil_core::{Config, Paths};

use super::run::{Run, RunError, run};
use super::state::ThreadId;
use super::view::Published;

#[derive(Default)]
pub struct TodaySummary {
    worker: Option<Worker>,
    waker: Option<rune::Waker>,
    paths: Option<Paths>,
    shown: Shown,
    failed: bool,
    /// Threads the user closed from the Summary, and when. Each shows done until a run that
    /// started after it lands, which read the "Done:" capture and says for itself.
    closed: Vec<(ThreadId, Timestamp)>,
}

/// `Pending` until the worker first publishes, which it does at once unless no state was ever
/// reduced and the first reduction is still running. An empty `Ready` is a real answer:
/// nothing is open.
#[derive(Default)]
enum Shown {
    #[default]
    Pending,
    Ready(Published),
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
    /// being doubled.
    pub fn refresh_now(&self) {
        let Some(worker) = &self.worker else {
            return;
        };
        if self.busy() {
            return;
        }
        worker.forced.store(true, Ordering::Relaxed);
        self.request();
    }

    /// Shows the thread done at once, until a run that started after `at` lands.
    pub fn close(&mut self, thread: ThreadId, at: Timestamp) {
        self.closed.push((thread, at));
    }

    pub fn closed(&self, thread: ThreadId) -> bool {
        self.closed.iter().any(|(id, _)| *id == thread)
    }

    /// The agent is reading new notes.
    pub fn busy(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| worker.asking.load(Ordering::Relaxed))
    }

    pub fn request(&self) {
        if let Some(worker) = &self.worker
            && let Err(TrySendError::Disconnected(_)) = worker.requests.try_send(self.waker.clone())
        {
            log("the worker stopped");
        }
    }

    /// Takes what the worker published last. Whether anything on screen changed.
    pub fn take(&mut self) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };
        let failed = worker.failed.load(Ordering::Relaxed);
        let moved = std::mem::replace(&mut self.failed, failed) != failed;
        let Some(published) = worker.results.try_iter().last() else {
            return moved;
        };
        let before = self.closed.len();
        self.closed
            .retain(|(_, at)| published.updated.is_none_or(|updated| updated <= *at));
        if matches!(&self.shown, Shown::Ready(shown) if *shown == published) {
            return moved || self.closed.len() != before;
        }
        self.shown = Shown::Ready(published);
        true
    }

    /// Has a section to show, so the Today tab opens on its Summary.
    pub fn ready(&self) -> bool {
        self.published()
            .is_some_and(|published| !published.sections.is_empty())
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
}

/// A summary showing `published`, as if its worker had published it.
#[cfg(test)]
impl TodaySummary {
    pub fn showing(published: Published) -> TodaySummary {
        TodaySummary {
            shown: Shown::Ready(published),
            ..TodaySummary::default()
        }
    }
}

struct Worker {
    requests: SyncSender<Option<rune::Waker>>,
    results: Receiver<Published>,
    /// Read at the start of each job, so `TodaySummary::set_config` applies to the next one.
    config: Arc<Mutex<Config>>,
    stop: Option<oneshot::Sender<()>>,
    phase: Arc<Mutex<Phase>>,
    /// Whether the agent's last recorded run failed. Written by the worker after each job.
    failed: Arc<AtomicBool>,
    /// A job is asking the agent. Set at its first prompt and cleared when it ends.
    asking: Arc<AtomicBool>,
    /// The next job skips the refresh throttle.
    forced: Arc<AtomicBool>,
    #[cfg(test)]
    thread: Option<std::thread::JoinHandle<()>>,
}

enum Phase {
    Preparing,
    Agent(Receiver<()>),
    Stopped,
}

impl Worker {
    fn spawn(paths: Paths, config: Config) -> std::io::Result<Worker> {
        if let Some(moved) = super::moved_prompt(&paths) {
            log(moved);
        }
        let config = Arc::new(Mutex::new(config));
        let shared = config.clone();
        let (requests, jobs) = mpsc::sync_channel::<Option<rune::Waker>>(1);
        let (send, results) = mpsc::channel();
        let (stop, mut cancelled) = oneshot::channel();
        let phase = Arc::new(Mutex::new(Phase::Preparing));
        let running = phase.clone();
        let failed = Arc::new(AtomicBool::new(false));
        let failing = failed.clone();
        let asking = Arc::new(AtomicBool::new(false));
        let forced = Arc::new(AtomicBool::new(false));
        let (asked, forcing) = (asking.clone(), forced.clone());
        let thread = std::thread::Builder::new()
            .name("sigil-today-summary".into())
            .spawn(move || {
                while cancelled.try_recv() == Ok(None) {
                    let Ok(waker) = jobs.recv() else { break };
                    if cancelled.try_recv() != Ok(None) {
                        break;
                    }
                    let config = shared.lock().unwrap().clone();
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
                    // A press on the star rereads every note from scratch, so a judgment the
                    // summary got wrong earlier is made again, not kept.
                    let forced = forcing.swap(false, Ordering::Relaxed);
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
                    let ran = if forced {
                        // The rebuild starts from an empty state, so its batches stay off screen
                        // and the Summary changes once, when it lands.
                        run(&paths, &now, Run::Rebuild, ask, |_: &Published| {})
                    } else {
                        let throttle = Some(throttle);
                        run(&paths, &now, Run::Advance { throttle }, ask, &publish)
                    };
                    if asked.swap(false, Ordering::Relaxed) {
                        wake();
                    }
                    // The status reads the agent's record and may probe the login PATH, so it is
                    // asked here and never on the UI thread.
                    let now_failed = match ran {
                        Ok(ran) => {
                            publish(&ran.published);
                            matches!(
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
            requests,
            results,
            config,
            stop: Some(stop),
            phase,
            failed,
            asking,
            forced,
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
        let _ = self.requests.try_send(None);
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
