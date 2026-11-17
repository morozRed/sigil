//! Picking up `config.yaml` changes while the panel runs.
//!
//! A summon stats the file, and a changed one is read and parsed off the UI thread, like the tabs'
//! lists. What changed between two configs is decided by `plan`, `ConfigState` holds what the
//! panel knows about the config, and `Host::apply_config` is the one place that applies a new
//! `Config` to the running panel. There is no watcher and no timer, so a hidden panel stays idle.

use std::path::Path;
use std::time::SystemTime;

use rune::{Latest, Shortcut, ShortcutError, ShortcutId, Tx, Waker};
use sigil_core::Config;

use super::state::Panel;
use super::{Host, chord, hint, on_hotkey, report_shortcut_error};

/// Modification time and length of `config.yaml`, or `None` when there is no file.
pub type Stamp = Option<(SystemTime, u64)>;

/// One `stat`, so a summon pays microseconds for the check.
pub fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// One part of the running panel a config change reaches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigAction {
    /// The tag rules, and the hint for the text in the field.
    Hint,
    BriefOnSummon,
    /// The Today summary's agent, refresh and timeout, or the agent profiles it asks through.
    Summary,
    /// Rebind the global hotkey to this chord.
    Hotkey(String),
    /// The setting is read once at launch, so the new value waits for a restart.
    RestartNeeded(&'static str),
}

/// What a switch from `old` to `new` asks of the panel, in a fixed order.
pub fn plan(old: &Config, new: &Config) -> Vec<ConfigAction> {
    let mut actions = Vec::new();
    if old.hint != new.hint {
        actions.push(ConfigAction::Hint);
    }
    if old.brief.open_on_summon != new.brief.open_on_summon {
        actions.push(ConfigAction::BriefOnSummon);
    }
    if old.summary != new.summary || old.agents != new.agents {
        actions.push(ConfigAction::Summary);
    }
    if old.hotkey != new.hotkey {
        actions.push(ConfigAction::Hotkey(new.hotkey.clone()));
    }
    // The store and the index hold the old folder, and a second folder would split the notes.
    if old.notes_dir != new.notes_dir {
        actions.push(ConfigAction::RestartNeeded("notes_dir"));
    }
    actions
}

/// The settings whose value differs from the one the process started with. Compared with the
/// launch config, so putting a value back clears its entry.
fn restart_settings(started: &Config, now: &Config) -> Vec<&'static str> {
    let mut names = Vec::new();
    if started.notes_dir != now.notes_dir {
        names.push("notes_dir");
    }
    names
}

/// What a read of `config.yaml` came to. The error is the text a parse failure shows.
pub struct Landed {
    pub stamp: Stamp,
    pub config: Result<Config, String>,
}

/// Reads the file. The stamp is taken first, so a write that lands during the read leaves the
/// stamp behind the file, and the next summon reads again.
pub fn read(path: &Path) -> Landed {
    let stamp = stamp(path);
    Landed {
        stamp,
        config: Config::load(path).map_err(|error| error.to_string()),
    }
}

/// What the panel knows about its config, which a Settings view reads.
#[derive(Clone, Debug, Default)]
pub struct ConfigState {
    /// The config in force.
    pub current: Config,
    /// The last reload failed to parse, and `current` stays in force. Cleared by the next good one.
    pub error: Option<String>,
    /// Applied settings that only take effect after a restart, by name.
    pub restart_needed: Vec<&'static str>,
    started: Config,
    stamp: Stamp,
}

impl ConfigState {
    pub fn new(config: Config, stamp: Stamp) -> ConfigState {
        ConfigState {
            started: config.clone(),
            current: config,
            error: None,
            restart_needed: Vec::new(),
            stamp,
        }
    }

    /// The file is not the one `current` was read from. A missing file differs from an existing
    /// one, so deleting the file reads as the defaults.
    pub fn is_stale(&self, on_disk: Stamp) -> bool {
        self.stamp != on_disk
    }

    /// A write of our own produced the file in force, so a summon need not read it again.
    pub fn record_stamp(&mut self, stamp: Stamp) {
        self.stamp = stamp;
    }

    /// Records a read. A good config is handed back to apply, and a bad one sets `error` and
    /// leaves the config in force. The stamp is kept either way, so a broken file is read once.
    pub fn landed(&mut self, landed: Landed) -> Option<Config> {
        self.stamp = landed.stamp;
        match landed.config {
            Ok(config) => Some(config),
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }

    /// Makes `config` the one in force and says what that changes.
    fn accept(&mut self, config: Config) -> Vec<ConfigAction> {
        let actions = plan(&self.current, &config);
        self.restart_needed = restart_settings(&self.started, &config);
        self.current = config;
        self.error = None;
        actions
    }
}

impl Panel {
    /// The pure half of applying a config: the state, the hint and the brief flag. What needs a
    /// handle, the summary worker and the hotkey, comes back for the host.
    pub fn apply_config(&mut self, config: Config) -> Vec<ConfigAction> {
        let actions = self.config.accept(config);
        self.tabs.settings.set_config(self.config.current.clone());
        for action in &actions {
            match action {
                ConfigAction::Hint => {
                    hint::reconfigure(&mut self.hint, &self.config.current, &self.edit.text)
                }
                ConfigAction::BriefOnSummon => self
                    .tabs
                    .enable_brief_on_summon(self.config.current.brief.open_on_summon),
                _ => {}
            }
        }
        actions
            .into_iter()
            .filter(|action| matches!(action, ConfigAction::Summary | ConfigAction::Hotkey(_)))
            .collect()
    }
}

/// Reads the file off the UI thread. The newest request wins.
#[derive(Default)]
pub struct Loader {
    latest: Latest<Landed>,
}

impl Loader {
    pub fn set_waker(&self, waker: Waker) {
        self.latest.set_waker(waker);
    }

    pub fn request(&self, path: std::path::PathBuf) {
        self.latest.request(path, |path| read(&path));
    }

    pub fn take(&self) -> Option<Landed> {
        self.latest.take()
    }
}

/// The registered global hotkey. `chord` is the one that works, which a refused rebind leaves be.
pub struct Hotkey {
    pub chord: String,
    id: Option<ShortcutId>,
}

impl Hotkey {
    pub fn new(chord: String) -> Hotkey {
        Hotkey { chord, id: None }
    }
}

/// What a changed `hotkey` asks for: the chord to register, if it is not the active one, and the
/// warning for a value that is no chord, which falls back to the default as at launch.
#[derive(Debug, PartialEq, Eq)]
pub struct Rebind {
    pub chord: Option<String>,
    pub warning: Option<String>,
}

pub fn rebind(active: &str, wanted: &str, config_file: &str) -> Rebind {
    let (chord, warning) = chord(wanted, config_file);
    Rebind {
        chord: (chord != active).then_some(chord),
        warning,
    }
}

fn register(me: &rune::AppHandle<Host>, chord: &str) -> Result<ShortcutId, ShortcutError> {
    let parsed: Shortcut = chord
        .parse()
        .map_err(|_| ShortcutError::InvalidAccelerator(chord.to_owned()))?;
    me.register_shortcut(parsed, on_hotkey)
}

impl Host {
    /// The one place a new `Config` reaches the running panel. The new chord is registered before
    /// the old one is released, so a refused rebind leaves the old chord working.
    pub fn apply_config(&mut self, config: Config, tx: &mut Tx) {
        for action in self.panel.apply_config(config) {
            match action {
                ConfigAction::Summary => {
                    let config = self.panel.config.current.clone();
                    self.panel.tabs.today_summary.set_config(config);
                    // The agents changed, so their statuses are read again off the UI thread.
                    self.panel.tabs.settings.request();
                }
                ConfigAction::Hotkey(wanted) => self.rebind_hotkey(&wanted),
                _ => {}
            }
        }
        tx.instant();
    }

    /// Lands a finished read. Whether anything on screen changed.
    pub fn on_config_read(&mut self, landed: Landed, tx: &mut Tx) -> bool {
        match self.panel.config.landed(landed) {
            Some(config) => self.apply_config(config, tx),
            None => {
                let error = self.panel.config.error.as_deref().unwrap_or_default();
                eprintln!(
                    "sigil panel: config.yaml not reloaded, keeping the old settings: {error}"
                );
            }
        }
        true
    }

    /// Summon-time check: one `stat`, and a read only when the file is not the one in force.
    pub fn check_config(&self) {
        let file = self.paths.config_file();
        if self.panel.config.is_stale(stamp(&file)) {
            self.loader.request(file);
        }
    }

    pub fn reload_config(&self) {
        self.loader.request(self.paths.config_file());
    }

    /// Registers the launch chord. It runs from a queued update, because Rune takes runtime
    /// registrations only once the app runs, and only a runtime registration can be released.
    pub fn start_hotkey(&mut self) {
        let chord = self.hotkey.chord.clone();
        match register(&self.me, &chord) {
            Ok(id) => self.hotkey.id = Some(id),
            Err(error) => {
                let file = self.paths.config_file().display().to_string();
                report_shortcut_error(&self.me, &error, &chord, &file);
            }
        }
    }

    fn rebind_hotkey(&mut self, wanted: &str) {
        let file = self.paths.config_file().display().to_string();
        let rebind = rebind(&self.hotkey.chord, wanted, &file);
        if let Some(warning) = rebind.warning {
            eprintln!("{warning}");
        }
        let Some(chord) = rebind.chord else { return };
        match register(&self.me, &chord) {
            Ok(id) => {
                if let Some(old) = self.hotkey.id.replace(id)
                    && let Err(error) = self.me.unregister_shortcut(old)
                {
                    eprintln!("sigil panel: the old hotkey was not released: {error}");
                }
                self.hotkey.chord = chord;
            }
            Err(error) => report_shortcut_error(&self.me, &error, &chord, &file),
        }
    }
}

#[cfg(test)]
#[path = "reload_tests.rs"]
mod tests;
