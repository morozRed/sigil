use std::fs::File;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_channel::oneshot;
use serde::{Deserialize, Serialize};
use sigil_agents::{LiveStore, Timestamp};
use sigil_core::writer::{Mode, create_dir_durable, write_atomic};
use sigil_core::{Config, NoteKind, Paths, frontmatter};
use sigil_hooks::overview::Zoned;
use sigil_index::{Hit, Index};

use super::Line;

const DEFAULT_PROMPT: &str = include_str!("../../../../defaults/prompts/today.md");
const MAX_CONTEXT: usize = 48_000;
const MAX_NOTE: usize = 6_000;
const MAX_LINE: usize = 120;
const MAX_LINES: usize = 3;

#[derive(Default)]
pub struct TodaySummary {
    worker: Option<Worker>,
    waker: Option<rune::Waker>,
    paths: Option<Paths>,
    pub lines: Vec<Line>,
    /// When the agent wrote `lines`, as local "HH:MM".
    pub generated: Option<String>,
    /// The agent's last run failed, so the Summary says so instead of showing nothing.
    pub failed: bool,
}

impl TodaySummary {
    pub fn attach(&mut self, paths: Paths, config: Config) {
        self.paths = Some(paths);
        self.set_config(config);
    }

    /// Swaps the config of a running summary. The worker keeps its thread, and the cache on disk
    /// and the lines on screen stay, so a changed refresh interval or timeout costs nothing. A
    /// job already asking its agent finishes with the config it started with. Naming no agent
    /// stops the worker, and naming one starts it.
    pub fn set_config(&mut self, config: Config) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        if config.summary.agent.is_none() {
            if self.worker.take().is_some() {
                self.lines.clear();
                self.generated = None;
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

    pub fn request(&self) {
        if let Some(worker) = &self.worker
            && let Err(TrySendError::Disconnected(_)) = worker.requests.try_send(self.waker.clone())
        {
            log("the worker stopped");
        }
    }

    pub fn take(&mut self) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };
        let failed = worker.failed.load(Ordering::Relaxed);
        let moved = std::mem::replace(&mut self.failed, failed) != failed;
        let Some(Published { lines, generated }) = worker.results.try_iter().last() else {
            return moved;
        };
        if lines == self.lines && generated == self.generated {
            return moved;
        }
        self.lines = lines;
        self.generated = generated;
        true
    }
}

/// What the worker hands the panel: the Summary's lines and when the agent wrote them.
#[derive(Debug, Default, PartialEq)]
struct Published {
    lines: Vec<Line>,
    generated: Option<String>,
}

impl Published {
    fn empty() -> Published {
        Published::default()
    }

    fn of(cache: &Cache, now: &Zoned) -> Published {
        Published {
            lines: cache.lines.iter().map(|line| Line::styled(line)).collect(),
            generated: cache.generated.map(|at| {
                let local = at.to_zoned(now.time_zone().clone());
                format!("{:02}:{:02}", local.hour(), local.minute())
            }),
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
        let config = Arc::new(Mutex::new(config));
        let shared = config.clone();
        let (requests, jobs) = mpsc::sync_channel::<Option<rune::Waker>>(1);
        let (send, results) = mpsc::channel();
        let (stop, mut cancelled) = oneshot::channel();
        let phase = Arc::new(Mutex::new(Phase::Preparing));
        let running = phase.clone();
        let failed = Arc::new(AtomicBool::new(false));
        let failing = failed.clone();
        let thread = std::thread::Builder::new()
            .name("sigil-today-summary".into())
            .spawn(move || {
                while cancelled.try_recv() == Ok(None) {
                    let Ok(waker) = jobs.recv() else { break };
                    if cancelled.try_recv() != Ok(None) {
                        break;
                    }
                    let config = shared.lock().unwrap().clone();
                    let publish = |lines| {
                        if send.send(lines).is_ok()
                            && let Some(waker) = &waker
                        {
                            waker();
                        }
                    };
                    let now = sigil_hooks::overview::clock();
                    let stopped = || matches!(*running.lock().unwrap(), Phase::Stopped);
                    let answer = refresh(
                        &paths,
                        &config,
                        &now,
                        &publish,
                        stopped,
                        |prompt, timeout| {
                            let (completed, wait) = mpsc::channel();
                            {
                                let mut phase = running.lock().unwrap();
                                if matches!(*phase, Phase::Stopped) {
                                    return None;
                                }
                                *phase = Phase::Agent(wait);
                            }
                            let agent = config.summary.agent.as_ref().expect("configured worker");
                            let run = sigil_acp::Unattended {
                                agent,
                                prompt,
                                cwd: &paths.notes,
                                timeout,
                                tuning: config.summary.tuning(),
                            };
                            let answer =
                                sigil_acp::ask_unattended_until(&paths, &config, run, async {
                                    let _ = (&mut cancelled).await;
                                })
                                .map_err(|error| error.to_string());
                            let mut phase = running.lock().unwrap();
                            if matches!(*phase, Phase::Agent(_)) {
                                *phase = Phase::Preparing;
                            }
                            drop(completed);
                            Some(answer)
                        },
                    );
                    // The status reads the agent's record and may probe the login PATH, so it is
                    // asked here and never on the UI thread.
                    let agent = config.summary.agent.as_ref().expect("configured worker");
                    // A reply the Summary cannot use fails too, so the panel stops waiting on it.
                    let now_failed = answer.is_err()
                        || matches!(
                            sigil_acp::status(&paths, &config, agent),
                            sigil_acp::AgentStatus::Failed { .. }
                        );
                    let changed = failing.swap(now_failed, Ordering::Relaxed) != now_failed;
                    if let Err(error) = answer {
                        log(error);
                        publish(Published::empty());
                    } else if changed && let Some(waker) = &waker {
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

#[derive(Default, Deserialize, Serialize)]
struct Cache {
    agent: String,
    digest: String,
    lines: Vec<String>,
    attempted: Option<Timestamp>,
    /// When the agent wrote `lines`.
    generated: Option<Timestamp>,
}

fn refresh(
    paths: &Paths,
    config: &Config,
    now: &Zoned,
    publish: &impl Fn(Published),
    stopped: impl FnOnce() -> bool,
    ask: impl FnOnce(String, Duration) -> Option<Result<String, String>>,
) -> Result<(), String> {
    let Some(agent) = &config.summary.agent else {
        return Ok(());
    };
    let cache_path = paths
        .state
        .join("summary")
        .join(format!("today-{}.yaml", now.date()));
    let mut cache = load_cache(&cache_path);
    if cache.agent != agent.as_str() {
        cache.digest.clear();
        cache.lines.clear();
        cache.generated = None;
    }
    publish(Published::of(&cache, now));

    let prompt = prompt(paths)?;
    let context = context(paths, now, agent.as_str(), &prompt)?;
    if context.is_empty() {
        publish(Published::empty());
        return Ok(());
    }
    if context.digest == cache.digest {
        return Ok(());
    }
    let zoned = now;
    let now = now.timestamp();
    let interval = i64::from(config.summary.refresh_minutes).max(1) * 60;
    if cache.attempted.is_some_and(|at| {
        let elapsed = now.duration_since(at).as_secs();
        (0..interval).contains(&elapsed)
    }) {
        return Ok(());
    }

    let prompt = context.prompt(&prompt);
    if stopped() {
        return Ok(());
    }
    cache.agent = agent.to_string();
    cache.attempted = Some(now);
    save_cache(&cache_path, &cache)?;
    let Some(reply) = ask(
        prompt,
        Duration::from_secs(u64::from(config.summary.timeout_seconds).max(1)),
    ) else {
        return Ok(());
    };
    match reply.and_then(parse_lines) {
        Ok(lines) => {
            cache.digest = context.digest;
            cache.lines = lines;
            cache.generated = Some(now);
            save_cache(&cache_path, &cache)?;
            publish(Published::of(&cache, zoned));
            Ok(())
        }
        Err(reason) => {
            cache.digest.clear();
            cache.lines.clear();
            cache.generated = None;
            save_cache(&cache_path, &cache)?;
            Err(reason)
        }
    }
}

fn load_cache(path: &Path) -> Cache {
    read(path, 8192)
        .ok()
        .and_then(|text| serde_yaml_ng::from_str::<Cache>(&text).ok())
        .filter(|cache| valid_lines(&cache.lines))
        .unwrap_or_default()
}

fn save_cache(path: &Path, cache: &Cache) -> Result<(), String> {
    create_dir_durable(path.parent().expect("cache directory"))
        .map_err(|error| error.to_string())?;
    let text = serde_yaml_ng::to_string(cache).map_err(|error| error.to_string())?;
    write_atomic(path, text.as_bytes(), Mode::Replace).map_err(|error| error.to_string())
}

/// Takes the agent's reply as the Summary's lines. A reply longer than the Summary holds is cut
/// down rather than thrown away: at most three lines, keeping any line about a waiting agent, and
/// each shortened at a word to `MAX_LINE` characters.
fn parse_lines(text: String) -> Result<Vec<String>, String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let (waiting, rest): (Vec<&str>, Vec<&str>) =
        lines.iter().partition(|line| super::Line::waits(line));
    let waiting = &waiting[..waiting.len().min(MAX_LINES)];
    let rest = &rest[..rest.len().min(MAX_LINES - waiting.len())];
    let lines: Vec<String> = rest
        .iter()
        .chain(waiting)
        .map(|line| shorten(line))
        .collect();
    if lines.is_empty() || !valid_lines(&lines) {
        return Err("expected one to three short summary lines".into());
    }
    Ok(lines)
}

/// `line` cut at a word to fit `MAX_LINE` characters, ending in "…". A cut that leaves a bold
/// marker unpaired drops the markers, so no stray `**` shows.
fn shorten(line: &str) -> String {
    if line.chars().count() <= MAX_LINE {
        return line.to_owned();
    }
    let limit = line
        .char_indices()
        .nth(MAX_LINE - 1)
        .map_or(line.len(), |(at, _)| at);
    let cut = line[..limit]
        .rfind(' ')
        .filter(|&at| at > 0)
        .unwrap_or(limit);
    let mut short = format!("{}…", line[..cut].trim_end_matches([' ', ',', ';', ':']));
    if !short.matches("**").count().is_multiple_of(2) {
        short = short.replace("**", "");
    }
    short
}

fn valid_lines(lines: &[String]) -> bool {
    lines.len() <= MAX_LINES
        && lines.iter().all(|line| {
            !line.trim().is_empty()
                && line.chars().count() <= MAX_LINE
                && !line.chars().any(char::is_control)
        })
}

fn prompt(paths: &Paths) -> Result<String, String> {
    let path = paths.prompts().join("today.md");
    match read(&path, MAX_NOTE) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(DEFAULT_PROMPT.into()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

struct Context {
    digest: String,
    /// The clock, whose zone gives the times on the notes.
    now: Zoned,
    notes: Vec<Hit>,
    sessions: String,
}

impl Context {
    fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.sessions.is_empty()
    }

    fn prompt(&self, template: &str) -> String {
        let mut notes = String::new();
        for hit in &self.notes {
            if notes.len() >= MAX_CONTEXT {
                break;
            }
            if let Ok(text) = read(&hit.path, MAX_NOTE) {
                let body = frontmatter::parse(&hit.path, &text).ok();
                let local = hit.created.to_zoned(self.now.time_zone().clone());
                let body = body.as_ref().map_or(text.as_str(), |note| note.body());
                let record = format!("{:02}:{:02} {}", local.hour(), local.minute(), body.trim());
                push_record(&mut notes, &record, MAX_CONTEXT);
            }
        }
        format!(
            "{template}\n\n# What the user captured today, oldest first\n{notes}\n# Coding agents active today\n{}",
            self.sessions
        )
    }
}

fn context(paths: &Paths, now: &Zoned, agent: &str, prompt: &str) -> Result<Context, String> {
    let start = now
        .start_of_day()
        .map_err(|error| error.to_string())?
        .timestamp();
    let end = now
        .end_of_day()
        .map_err(|error| error.to_string())?
        .timestamp();
    let found = Index::open_or_rebuild(paths, |index| index.since(start))
        .map_err(|error| error.to_string())?;
    let mut hash = blake3::Hasher::new();
    hash_field(&mut hash, agent.as_bytes());
    hash_field(&mut hash, prompt.as_bytes());

    // Only what the user captured. A session note holds an agent's own words, which would
    // outweigh the user's lines; the sessions below say what each agent is doing in one line.
    let mut notes: Vec<_> = found
        .value
        .into_iter()
        .filter(|hit| hit.created <= end && hit.kind == NoteKind::Scrap)
        .collect();
    // Oldest first, so the agent reads the day in order.
    notes.reverse();
    for hit in &notes {
        hash_note(&mut hash, hit);
    }

    let mut sessions = String::new();
    let loaded = LiveStore::new(paths).load(now.timestamp())?;
    for live in loaded
        .sessions
        .into_iter()
        .filter(|live| live.last_event >= start && live.last_event <= end)
    {
        let entry = format!(
            "{} in {} is {}",
            live.tool.as_str(),
            live.project(),
            live.state
        );
        hash_field(&mut hash, live.session.as_str().as_bytes());
        hash_field(&mut hash, entry.as_bytes());
        hash_field(&mut hash, &live.last_event.as_nanosecond().to_le_bytes());
        push_record(&mut sessions, &entry, MAX_NOTE);
    }

    Ok(Context {
        digest: hash.finalize().to_hex().to_string(),
        now: now.clone(),
        notes,
        sessions,
    })
}

fn hash_note(hash: &mut blake3::Hasher, hit: &Hit) {
    if let Some(id) = hit.id {
        hash_field(hash, id.to_string().as_bytes());
    } else {
        hash_field(hash, hit.path.as_os_str().as_encoded_bytes());
    }
    hash_field(hash, &hit.modified.as_nanosecond().to_le_bytes());
}

fn hash_field(hash: &mut blake3::Hasher, bytes: &[u8]) {
    hash.update(&bytes.len().to_le_bytes());
    hash.update(bytes);
}

fn push_record(out: &mut String, text: &str, limit: usize) {
    let remaining = limit.saturating_sub(out.len());
    let text = text.trim();
    if remaining > 3 && !text.is_empty() {
        let end = text.floor_char_boundary(text.len().min(remaining - 3));
        out.push_str("- ");
        out.push_str(&text[..end]);
        out.push('\n');
    }
}

fn read(path: &Path, limit: usize) -> std::io::Result<String> {
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::other("expected a regular file"));
    }
    let mut bytes = Vec::new();
    file.take(limit as u64).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
#[path = "today_tests.rs"]
mod tests;
