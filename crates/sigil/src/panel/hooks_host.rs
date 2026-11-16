//! Running the Hooks tab's effects. A file edit goes to a background thread, because the atomic
//! write fsyncs, and lands back on the UI thread through `AppHandle::update`, as the Settings
//! writes do. Starting a hook and setting up the brief run `sigil hooks ...` as a child, as
//! `sync_schedules` does, so a slow agent never holds the UI thread, and a thread reaps the child.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use sigil_hooks::edit::{self, EditError, Field, Template};

use super::{Host, Tx, sync_schedules};

/// What a hook write did, for the toast and for what to refresh.
enum Done {
    Toggled(bool),
    Edited(Field),
    Created(PathBuf),
}

/// The reason an edit was refused, without the file's path in front, which would use up the
/// words the field row has.
fn reason(error: &EditError) -> String {
    match error {
        EditError::Invalid { reason, .. } | EditError::Refused { reason, .. } => reason.clone(),
        EditError::Exists(_) => "a hook with that name exists already".to_owned(),
        EditError::Write(error) => error.to_string(),
    }
}

impl Host {
    pub(super) fn toggle_hook(&mut self, path: PathBuf, enable: bool) {
        self.write_hook(move || {
            edit::apply(&path, |text| edit::set_enabled(text, enable))
                .map(|_| Done::Toggled(enable))
        });
    }

    pub(super) fn apply_hook_edit(&mut self, path: PathBuf, field: Field, value: String) {
        self.write_hook(move || {
            edit::apply(&path, |text| edit::set_field(text, field, &value))
                .map(|_| Done::Edited(field))
        });
    }

    pub(super) fn create_hook(&mut self, title: String) {
        let dir = self.paths.hooks();
        self.write_hook(move || edit::create(&dir, &title, Template::Scheduled).map(Done::Created));
    }

    fn write_hook(&mut self, job: impl FnOnce() -> Result<Done, EditError> + Send + 'static) {
        let me = self.me.clone();
        std::thread::spawn(move || {
            let result = job().map_err(|error| reason(&error));
            me.update(move |host: &mut Host, tx| host.on_hook_written(result, tx));
        });
    }

    fn on_hook_written(&mut self, result: Result<Done, String>, tx: &mut Tx) {
        match result {
            Ok(done) => {
                let words = match &done {
                    Done::Toggled(true) => "Turned on",
                    Done::Toggled(false) => "Turned off",
                    Done::Edited(_) => "Saved",
                    Done::Created(_) => "Created, off until you turn it on",
                };
                // The title and the agent do not change when launchd runs a hook.
                let schedule = !matches!(&done, Done::Edited(Field::Title | Field::Agent));
                if let Done::Created(path) = done {
                    self.panel.tabs.hooks.select_after = Some(path);
                }
                if schedule {
                    sync_schedules();
                }
                let mut effects = self.panel.on_hook_saved(self.now(tx), words);
                effects.push(super::Effect::RefreshHooks);
                self.run(effects, tx);
            }
            Err(why) => self.panel.on_setting_refused(&why),
        }
        tx.instant();
    }

    /// Starts `sigil hooks run <id>`. The hook's own run record says how it went, so the list is
    /// read again when the child exits.
    pub(super) fn run_hook(&mut self, id: String, tx: &mut Tx) {
        let key = id.clone();
        self.spawn_cli(&["hooks", "run", &id], tx, move |host, _ok, _| {
            host.panel.tabs.hooks.running.remove(&key);
            host.panel.tabs.hooks.request();
        });
    }

    /// Starts `sigil hooks enable brief`, which installs the prompt and the hook file.
    pub(super) fn setup_brief(&mut self, tx: &mut Tx) {
        self.spawn_cli(&["hooks", "enable", "brief"], tx, |host, ok, tx| {
            if ok {
                sync_schedules();
                let words = "Morning brief is on".to_owned();
                let effects = host.panel.show_toast(host.now(tx), words);
                host.run(effects, tx);
            } else {
                host.panel
                    .on_setting_refused("Could not set up the brief; see sigil hooks enable brief");
            }
            host.panel.tabs.hooks.request();
        });
    }

    fn spawn_cli(
        &mut self,
        args: &[&str],
        tx: &mut Tx,
        done: impl FnOnce(&mut Host, bool, &mut Tx) + Send + 'static,
    ) {
        let spawned = std::env::current_exe().and_then(|exe| {
            Command::new(exe)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        });
        match spawned {
            Ok(mut child) => {
                let me = self.me.clone();
                std::thread::spawn(move || {
                    let ok = child.wait().is_ok_and(|status| status.success());
                    me.update(move |host: &mut Host, tx| {
                        done(host, ok, tx);
                        tx.instant();
                    });
                });
            }
            Err(error) => {
                eprintln!(
                    "sigil panel: sigil {} did not start: {error}",
                    args.join(" ")
                );
                done(self, false, tx);
            }
        }
    }
}
