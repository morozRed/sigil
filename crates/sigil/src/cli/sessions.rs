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
        let sessions = Paths::resolve()
            .map_err(|e| e.to_string())
            .and_then(|paths| LiveStore::new(&paths).recent(now));
        match sessions {
            Ok(sessions) if self.json => print!("{}", live::json(&sessions)),
            Ok(sessions) => print!("{}", live::table(&sessions, now)),
            Err(error) => {
                eprintln!("sigil sessions: {error}");
                return ExitCode::FAILURE;
            }
        }
        ExitCode::SUCCESS
    }
}
