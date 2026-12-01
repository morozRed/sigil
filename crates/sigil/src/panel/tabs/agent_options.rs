//! The models and efforts each agent offers, for the Settings pick of agent, model, and effort.
//!
//! What an agent offers comes from starting it ([`sigil_acp::discover`]), which takes seconds,
//! so it runs on a worker and is cached on disk. The pick shows the cache at once and asks the
//! worker for a fresh read when there is none or it is a day old.

use std::collections::BTreeMap;
use std::sync::mpsc;

use futures_channel::oneshot;
use rune::{Latest, Waker};
use sigil_acp::AgentOptions;
use sigil_core::{AgentId, Config, Paths};

/// A cached read older than this is read again when the pick opens.
const STALE_AFTER: jiff::SignedDuration = jiff::SignedDuration::from_hours(24);

/// What a discovery run brought back for one agent.
type Discovered = (String, Result<AgentOptions, String>);

#[derive(Default)]
pub struct AgentOptionsState {
    /// By agent id: the last read, cached or fresh.
    known: BTreeMap<String, AgentOptions>,
    /// The agent a worker is reading now.
    reading: Option<String>,
    /// Why the last read of an agent failed, until a read of it works.
    failed: BTreeMap<String, String>,
    latest: Latest<Discovered>,
    source: Option<(Paths, Config)>,
    /// Cancels an in-flight `sigil_acp::discover` when replaced or when the panel exits.
    stop: Option<oneshot::Sender<()>>,
    /// Closes once the in-flight `sigil_acp::discover` has finished and reaped its child.
    done: Option<mpsc::Receiver<()>>,
}

/// What the pick can show for an agent right now.
pub enum Offer<'a> {
    Known(&'a AgentOptions),
    Reading,
    Failed(&'a str),
}

impl AgentOptionsState {
    pub fn set_waker(&self, waker: Waker) {
        self.latest.set_waker(waker);
    }

    pub fn set_source(&mut self, paths: Paths, config: Config) {
        self.source = Some((paths, config));
    }

    pub fn set_config(&mut self, config: Config) {
        if let Some((_, held)) = &mut self.source {
            *held = config;
        }
    }

    pub fn offer(&self, agent: &str) -> Offer<'_> {
        if let Some(options) = self.known.get(agent) {
            return Offer::Known(options);
        }
        match self.failed.get(agent) {
            Some(reason) if self.reading.as_deref() != Some(agent) => Offer::Failed(reason),
            _ => Offer::Reading,
        }
    }

    /// The display name of `model` for `agent`, when a read named it.
    pub fn model_name(&self, agent: &str, model: &str) -> Option<&str> {
        let options = self.known.get(agent)?;
        options.model(model).map(|m| m.name.as_str())
    }

    /// Populates cached options read on a background worker for agents not yet in memory.
    /// Returns whether anything new was added.
    pub fn seed_cached(&mut self, cached: Vec<(String, AgentOptions)>) -> bool {
        let mut changed = false;
        for (agent, options) in cached {
            if let std::collections::btree_map::Entry::Vacant(slot) = self.known.entry(agent) {
                slot.insert(options);
                changed = true;
            }
        }
        changed
    }

    /// Shows the cached read of `agent` and starts a fresh one when that is missing or old.
    /// Returns whether the shown options changed.
    pub fn open(&mut self, agent: &str) -> bool {
        let Some((paths, _)) = &self.source else {
            return false;
        };
        let Ok(id) = agent.parse::<AgentId>() else {
            return false;
        };
        let mut changed = false;
        if !self.known.contains_key(agent)
            && let Some(cached) = sigil_acp::cached_options(paths, &id)
        {
            self.known.insert(agent.to_owned(), cached);
            changed = true;
        }
        let stale = self.known.get(agent).is_none_or(|options| {
            options
                .read
                .is_none_or(|read| jiff::Timestamp::now().duration_since(read) > STALE_AFTER)
        });
        if stale {
            self.discover(agent);
        }
        changed
    }

    fn discover(&mut self, agent: &str) {
        if self.reading.as_deref() == Some(agent) {
            return;
        }
        let Some(source) = self.source.clone() else {
            return;
        };
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        let (stop, cancelled) = oneshot::channel();
        let (completed, done) = mpsc::channel();
        self.stop = Some(stop);
        self.done = Some(done);
        self.reading = Some(agent.to_owned());
        let agent = agent.to_owned();
        self.latest.request(
            (source, agent, cancelled, completed),
            |((paths, config), agent, cancelled, completed)| {
                let _completed = completed;
                let read = || -> Result<AgentOptions, String> {
                    let id: AgentId = agent.parse()?;
                    let known = sigil_acp::find(&config, Some(&id)).map_err(|e| e.to_string())?;
                    let launch = sigil_acp::launch_agent(known).map_err(|e| e.to_string())?;
                    sigil_acp::discover(&paths, &launch, &paths.notes, async move {
                        let _ = cancelled.await;
                    })
                    .map_err(|e| e.to_string())
                };
                let result = read();
                (agent, result)
            },
        );
    }

    /// Takes a read that landed. Whether the view changed.
    pub fn take(&mut self) -> bool {
        let Some((agent, result)) = self.latest.take() else {
            return false;
        };
        if self.reading.as_deref() == Some(agent.as_str()) {
            self.reading = None;
            self.stop = None;
            self.done = None;
        }
        match result {
            Ok(options) => {
                self.failed.remove(&agent);
                self.known.insert(agent, options);
            }
            Err(reason) => {
                eprintln!("sigil panel: models of {agent}: {reason}");
                self.failed.insert(agent, reason);
            }
        }
        true
    }

    /// Takes a read of `agent` made elsewhere, in place of what was held.
    pub fn insert(&mut self, agent: &str, options: AgentOptions) {
        self.failed.remove(agent);
        self.known.insert(agent.to_owned(), options);
    }
}

impl Drop for AgentOptionsState {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(done) = self.done.take() {
            let _ = done.recv();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    use sigil_core::config::{AgentProfile, PermissionPolicy};

    use super::*;

    #[test]
    fn drop_cancels_and_reaps_an_in_flight_discover_subprocess() {
        let root = tempfile::tempdir().unwrap();
        let script = root.path().join("hang-agent");
        std::fs::write(&script, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let config = Config {
            agents: vec![AgentProfile {
                id: "hang".parse().unwrap(),
                command: script,
                args: Vec::new(),
                env: BTreeMap::new(),
                policy: PermissionPolicy::NotesOnly,
            }],
            ..Config::default()
        };
        let paths = Paths::new(root.path().join("home"), &config);
        paths.ensure().unwrap();

        let mut options = AgentOptionsState::default();
        options.set_source(paths, config);
        options.open("hang");
        assert!(matches!(options.offer("hang"), Offer::Reading));

        // Give the worker a moment to spawn the script before dropping.
        std::thread::sleep(Duration::from_millis(100));
        let began = Instant::now();
        drop(options);
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "drop waited {:?} instead of cancelling discover",
            began.elapsed()
        );
    }
}
