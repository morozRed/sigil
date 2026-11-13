//! With `SIGIL_PERF=1`, one JSON line per measurement in `state/perf.jsonl`. Without it every
//! call returns at once.
//!
//! A `Drawn` frame that carries typed keys also writes one `key_frame` line. `work_ms` is the
//! frame's `update_ms + encode_ms`, and `key_wait_ms` runs from the oldest key's input time to
//! the frame's start, `null` when no key carried an input time (headless scripts). Together with `refresh_hz` they give both typing budgets, and
//! `key_to_encode_ms` keeps its meaning.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::{FrameEncoded, FrameOutcome};

#[derive(Clone, Default)]
pub struct Perf {
    inner: Option<Arc<Mutex<Inner>>>,
}

/// Perf is a side channel, so a file that cannot be opened or written turns it off for the
/// session instead of stopping the panel.
enum Sink {
    Unopened(PathBuf),
    Open(Box<dyn Write + Send>),
    Off,
}

struct Inner {
    sink: Sink,
    summoned: Option<Instant>,
    awaiting_frame: bool,
    awaiting_key: bool,
    keys: Vec<(Instant, Duration)>,
    untimed_keys: usize,
    last_key: Option<Instant>,
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// A number, or `null` for a value Rune did not report, so a missing refresh rate is never
/// guessed.
fn num(value: Option<f64>) -> String {
    value
        .filter(|v| v.is_finite())
        .map_or_else(|| "null".to_owned(), |v| format!("{v:.3}"))
}

/// What `Perf` reads from a `Drawn` frame report.
#[derive(Clone, Copy)]
struct Drawn {
    at: Instant,
    started: Option<Instant>,
    update_ms: Option<f64>,
    encode_ms: Option<f64>,
    refresh_hz: Option<f64>,
}

impl From<&FrameEncoded> for Drawn {
    fn from(frame: &FrameEncoded) -> Drawn {
        Drawn {
            at: frame.at(),
            started: frame.started(),
            update_ms: frame.update_ms(),
            encode_ms: frame.encode_ms(),
            refresh_hz: frame.refresh_hz(),
        }
    }
}

impl Perf {
    pub fn from_env(state: PathBuf) -> Perf {
        if std::env::var_os("SIGIL_PERF").is_none_or(|v| v != "1") {
            return Perf::default();
        }
        Perf::writing_to(state.join("perf.jsonl"))
    }

    fn writing_to(path: PathBuf) -> Perf {
        Perf::with_sink(Sink::Unopened(path))
    }

    fn with_sink(sink: Sink) -> Perf {
        Perf {
            inner: Some(Arc::new(Mutex::new(Inner {
                sink,
                summoned: None,
                awaiting_frame: false,
                awaiting_key: false,
                keys: Vec::new(),
                untimed_keys: 0,
                last_key: None,
            }))),
        }
    }

    fn with(&self, f: impl FnOnce(&mut Inner)) {
        if let Some(inner) = &self.inner {
            f(&mut inner.lock().unwrap_or_else(|p| p.into_inner()));
        }
    }

    pub fn summoned(&self, at: Instant) {
        self.with(|p| {
            p.summoned = Some(at);
            p.awaiting_frame = true;
            p.awaiting_key = true;
        });
    }

    /// A typed key reached the field. `input_time` is when the system delivered it.
    pub fn key(&self, input_time: Option<Instant>) {
        self.with(|p| {
            let now = Instant::now();
            p.last_key = Some(now);
            let Some(summoned) = p.summoned else {
                return;
            };
            if std::mem::take(&mut p.awaiting_key) {
                let late = now.saturating_duration_since(summoned);
                p.line(&format!(
                    r#"{{"metric":"first_key_arrival_ms","ms":{:.3}}}"#,
                    ms(late)
                ));
            }
            match input_time {
                Some(sent) => p
                    .keys
                    .push((sent, sent.saturating_duration_since(summoned))),
                None => p.untimed_keys += 1,
            }
        });
    }

    pub fn frame(&self, frame: &FrameEncoded) {
        if frame.outcome() == FrameOutcome::Drawn {
            self.drawn(Drawn::from(frame));
        }
    }

    fn drawn(&self, frame: Drawn) {
        let drawn = frame.at;
        self.with(|p| {
            if let (true, Some(summoned)) = (std::mem::take(&mut p.awaiting_frame), p.summoned) {
                let took = drawn.saturating_duration_since(summoned);
                p.line(&format!(
                    r#"{{"metric":"summon_to_drawn_ms","ms":{:.3}}}"#,
                    ms(took)
                ));
            }
            let keys = std::mem::take(&mut p.keys);
            let untimed = std::mem::take(&mut p.untimed_keys);
            if !keys.is_empty() || untimed > 0 {
                let oldest = keys.iter().map(|&(sent, _)| sent).min();
                let work = frame.update_ms.zip(frame.encode_ms).map(|(u, e)| u + e);
                let wait = frame
                    .started
                    .zip(oldest)
                    .map(|(started, oldest)| ms(started.saturating_duration_since(oldest)));
                p.line(&format!(
                    r#"{{"metric":"key_frame","update_ms":{},"encode_ms":{},"work_ms":{},"refresh_hz":{},"key_wait_ms":{},"keys":{}}}"#,
                    num(frame.update_ms),
                    num(frame.encode_ms),
                    num(work),
                    num(frame.refresh_hz),
                    num(wait),
                    keys.len() + untimed
                ));
            }
            for (sent, since_summon) in keys {
                let took = drawn.saturating_duration_since(sent);
                p.line(&format!(
                    r#"{{"metric":"key_to_encode_ms","ms":{:.3},"since_summon_ms":{:.3}}}"#,
                    ms(took),
                    ms(since_summon)
                ));
            }
        });
    }

    /// `durable` is the writer's time from the handover to the file landing. `after_last_key_ms`
    /// runs from the last typed key to this report, so it also holds the debounce wait.
    pub fn draft_durable(&self, durable: Duration) {
        self.with(|p| {
            let since_key = p.last_key.map_or(0.0, |k| ms(k.elapsed()));
            p.line(&format!(
                r#"{{"metric":"draft_durable_ms","ms":{:.3},"after_last_key_ms":{since_key:.3}}}"#,
                ms(durable),
            ));
        });
    }
}

impl Inner {
    /// One `write_all`, so an append from another process cannot land between a line and its
    /// newline.
    fn line(&mut self, line: &str) {
        if let Sink::Unopened(path) = &self.sink {
            let opened = OpenOptions::new().create(true).append(true).open(path);
            self.sink = match opened {
                Ok(file) => Sink::Open(Box::new(file)),
                Err(error) => {
                    eprintln!("sigil panel: perf off, {}: {error}", path.display());
                    Sink::Off
                }
            };
        }
        let Sink::Open(out) = &mut self.sink else {
            return;
        };
        if let Err(error) = out.write_all(format!("{line}\n").as_bytes()) {
            eprintln!("sigil panel: perf off, write failed: {error}");
            self.sink = Sink::Off;
        }
    }
}

#[cfg(test)]
#[path = "perf_tests.rs"]
mod tests;
