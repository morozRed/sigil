//! Running the Settings tab's effects. Every file write goes to a background thread, because
//! the atomic write fsyncs, and lands back on the UI thread through `AppHandle::update`, as the
//! store's writes do. The config a write made is applied through `Host::apply_config`, the one
//! place a new `Config` reaches the panel, and its stamp is recorded so the next summon does not
//! read the file again.

use sigil_core::{AgentTool, Config};

use super::reload::Stamp;
use super::settings_io::{self, ConfigEdit};
use super::tabs::settings::TrackingRead;
use super::{Host, Tx};

impl Host {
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
