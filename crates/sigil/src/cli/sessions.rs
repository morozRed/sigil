use std::process::ExitCode;

use clap::Args;
use sigil_agents::{LiveStore, Timestamp, live};
use sigil_core::Paths;

/// List agent sessions with their state and elapsed time: those not done, and those done in the
/// last day.
#[derive(Args)]
pub struct Sessions {
    /// Print JSON instead of a table.
    #[arg(long)]
    json: bool,
}

impl Sessions {
    pub fn run(self) -> ExitCode {
        let now = Timestamp::now();
        let loaded = Paths::resolve()
            .map_err(|e| e.to_string())
            .and_then(|paths| LiveStore::new(&paths).recent(now));
        let loaded = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                eprintln!("sigil sessions: {error}");
                return ExitCode::FAILURE;
            }
        };
        for damaged in &loaded.damaged {
            eprintln!("sigil sessions: skipped a damaged live file, {damaged}");
        }
        if self.json {
            print!("{}", live::json(&loaded.sessions));
        } else {
            print!("{}", live::table(&loaded.sessions, now));
        }
        ExitCode::SUCCESS
    }
}
