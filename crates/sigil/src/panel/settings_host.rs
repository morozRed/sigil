//! Running the Settings tab's effects. Every file write goes to a background thread, because
//! the atomic write fsyncs, and lands back on the UI thread through `AppHandle::update`, as the
//! store's writes do. The config a write made is applied through `Host::apply_config`, the one
//! place a new `Config` reaches the panel, and its stamp is recorded so the next summon does not
//! read the file again.

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Instant;

use futures_channel::oneshot;
use sigil_acp::AgentOptions;
use sigil_core::{AgentId, AgentTool, Config, Paths};

use super::reload::Stamp;
use super::settings_io::{self, ConfigEdit};
use super::state::{Effect, Panel};
use super::tabs::settings::{TrackingRead, short_reason};
use super::{Host, Tx};

/// The agent checks in flight. Dropping them stops each agent and waits until it is reaped, so
/// quitting leaves no agent running.
#[derive(Default)]
pub(super) struct AgentChecks(BTreeMap<AgentId, Running>);

struct Running {
    /// Dropped to stop the check, then the model read.
    stop: [oneshot::Sender<()>; 2],
    /// Closes once the agent has been reaped.
    done: mpsc::Receiver<()>,
}

impl Drop for AgentChecks {
    fn drop(&mut self) {
        for (_, Running { stop, done }) in std::mem::take(&mut self.0) {
            drop(stop);
            let _ = done.recv();
        }
    }
}

/// Starts the agent to see that it answers, then reads what it offers, which caches it for the
/// agent pick.
fn verify(
    paths: &Paths,
    config: &Config,
    id: &AgentId,
    [check, read]: [oneshot::Receiver<()>; 2],
) -> Result<AgentOptions, String> {
    let stopped = |stop: oneshot::Receiver<()>| async move {
        let _ = stop.await;
    };
    let known = sigil_acp::find(config, Some(id)).map_err(|e| e.to_string())?;
    let launch = sigil_acp::launch_agent(known).map_err(|e| e.to_string())?;
    sigil_acp::check(paths, &launch, sigil_acp::CHECK_TIMEOUT, stopped(check))
        .map_err(|e| e.to_string())?;
    sigil_acp::discover(paths, &launch, &paths.notes, stopped(read)).map_err(|e| e.to_string())
}

impl Panel {
    /// A check of the agent called `label` finished. It leaves the mode alone, since the user
    /// may be editing something else by now.
    pub(super) fn on_agent_checked(
        &mut self,
        now: Instant,
        label: &str,
        result: Result<(), &str>,
    ) -> Vec<Effect> {
        match result {
            Ok(()) => {
                self.problem = None;
                self.show_toast(now, format!("{label} ready"))
            }
            Err(reason) => {
                self.toast = None;
                self.problem = Some(short_reason(reason));
                Vec::new()
            }
        }
    }
}

impl Host {
    pub(super) fn check_agent(&mut self, id: AgentId, tx: &mut Tx) {
        let config = self.panel.config.current.clone();
        let label = match sigil_acp::find(&config, Some(&id)) {
            Ok(known) => known.label().to_owned(),
            Err(error) => return self.panel.on_setting_refused(&error.to_string()),
        };
        self.run([Effect::Toast(format!("Checking {label}…"))], tx);
        if self.checks.0.contains_key(&id) {
            return;
        }
        let (stop_check, check) = oneshot::channel();
        let (stop_read, read) = oneshot::channel();
        let (completed, done) = mpsc::channel();
        let stop = [stop_check, stop_read];
        self.checks.0.insert(id.clone(), Running { stop, done });
        let (paths, me) = (self.paths.clone(), self.me.clone());
        std::thread::spawn(move || {
            let result = verify(&paths, &config, &id, [check, read]);
            drop(completed);
            me.update(move |host: &mut Host, tx| host.on_check_done(id, &label, result, tx));
        });
    }

    fn on_check_done(
        &mut self,
        id: AgentId,
        label: &str,
        result: Result<AgentOptions, String>,
        tx: &mut Tx,
    ) {
        self.checks.0.remove(&id);
        let outcome = match result {
            Ok(options) => {
                self.panel
                    .tabs
                    .settings
                    .agent_options
                    .insert(id.as_str(), options);
                Ok(())
            }
            Err(reason) => {
                eprintln!("sigil panel: check of {id}: {reason}");
                Err(reason)
            }
        };
        self.panel.tabs.settings.request_agents();
        let now = self.now(tx);
        let effects = self.panel.on_agent_checked(
            now,
            label,
            outcome.as_ref().map(|_| ()).map_err(|e| e.as_str()),
        );
        self.run(effects, tx);
        tx.instant();
    }

    pub(super) fn apply_edit(&mut self, edit: ConfigEdit) {
        let (file, me) = (self.paths.config_file(), self.me.clone());
        std::thread::spawn(move || {
            let result = edit.run(&file);
            me.update(move |host: &mut Host, tx| host.on_setting_written(result, tx));
        });
    }

    pub(super) fn change_tracking(&mut self, tool: AgentTool, install: bool) {
        let me = self.me.clone();
        std::thread::spawn(move || {
            let result = settings_io::change_tracking(tool, install);
            me.update(move |host: &mut Host, tx| host.on_tracking_changed(result, tx));
        });
    }

    fn on_setting_written(&mut self, result: Result<(Config, Stamp), String>, tx: &mut Tx) {
        match result {
            Ok((config, stamp)) => {
                let before = self.panel.settings_rows();
                self.apply_config(config, tx);
                self.panel.config.record_stamp(stamp);
                self.panel.settle_pick(&before);
                let effects = self.panel.on_setting_saved(self.now(tx));
                self.run(effects, tx);
            }
            Err(reason) => self.panel.on_setting_refused(&reason),
        }
        tx.instant();
    }

    fn on_tracking_changed(&mut self, result: Result<TrackingRead, String>, tx: &mut Tx) {
        match result {
            Ok(read) => self.panel.tabs.settings.tracking = Some(read),
            Err(reason) => self.panel.on_setting_refused(&reason),
        }
        tx.instant();
    }
}
