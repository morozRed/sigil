use std::io::Write;
use std::process::ExitCode;

use clap::Args;
use jiff::Zoned;
use jiff::tz::TimeZone;
use sigil_core::{Config, Paths};

use crate::summary::run::{self, Ran, Run, RunError};

/// Print where things stand across all notes: streams, Parked, Landed and Resting. Reads the
/// notes that are new since the last run first. This sends note text to the summary agent.
#[derive(Args)]
pub struct Summary {
    /// Replay every note made by this time from scratch, in memory, and print the Summary as it
    /// stood then. Writes no summary state. An RFC 3339 time, or a local "YYYY-MM-DD HH:MM". A
    /// note's current text is what replays.
    #[arg(long, value_name = "TIME", conflicts_with = "rebuild")]
    at: Option<String>,
    /// Replay every note from scratch into a new state, then put it in place of the saved one.
    /// Picks up a rebuild that was interrupted.
    #[arg(long)]
    rebuild: bool,
    /// Print the first prompt the agent would get, and send and write nothing.
    #[arg(long)]
    context_only: bool,
    /// Print the Summary as JSON, with each thread's cited notes.
    #[arg(long, conflicts_with = "context_only")]
    json: bool,
    /// Print what the saved state shows, without asking the agent or writing it. Needs no
    /// summary agent.
    #[arg(long, conflicts_with_all = ["rebuild", "at", "context_only"])]
    no_refresh: bool,
}

impl Summary {
    pub fn run(self) -> ExitCode {
        match self.print() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sigil summary: {error}");
                ExitCode::FAILURE
            }
        }
    }

    fn print(self) -> Result<(), String> {
        let now = match &self.at {
            Some(at) => sigil_hooks::overview::parse_now(at, TimeZone::system())?,
            None => sigil_hooks::overview::clock(),
        };
        let (paths, config) = Paths::resolve_with_config().map_err(|error| error.to_string())?;
        paths.ensure().map_err(|error| error.to_string())?;
        if let Some(moved) = crate::summary::moved_prompt(&paths) {
            eprintln!("sigil summary: {moved}");
        }
        let how = match (self.rebuild, self.at.is_some()) {
            (true, _) => Run::Rebuild,
            (false, true) => Run::At,
            (false, false) => Run::Advance { throttle: None },
        };
        let text = if self.context_only {
            run::first_prompt(&paths, &now, how)?.unwrap_or_else(|| {
                eprintln!("sigil summary: no new notes to read");
                String::new()
            })
        } else {
            let ran = if self.no_refresh {
                run::cached(&paths, &now)?
            } else {
                refresh(&paths, &config, &now, how)?
            };
            if self.json {
                crate::summary::json::render(&ran.state, &ran.published)
            } else {
                ran.published.brief.to_text()
            }
        };
        let mut out = std::io::stdout().lock();
        match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
            Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => Err(error.to_string()),
            _ => Ok(()),
        }
    }
}

fn refresh(paths: &Paths, config: &Config, now: &Zoned, how: Run) -> Result<Ran, String> {
    let agent = config.summary.agent.as_ref().ok_or(
        "no summary agent is set; `sigil config set summary.agent <id> --yes` picks one",
    )?;
    let mut batch = 0;
    let ask = |prompt| {
        batch += 1;
        if batch > 1 {
            eprintln!("sigil summary: reading batch {batch}");
        }
        let stop = sigil_acp::interrupted();
        Some(crate::summary::ask_agent(paths, config, agent, prompt, stop))
    };
    let ran = run::run(paths, now, how, ask, |_| {}).map_err(|error| match error {
        RunError::Busy => "another summary run holds the lock".to_owned(),
        RunError::Failed(error) => error,
    })?;
    if ran.dropped > 0 {
        eprintln!(
            "sigil summary: left out {} reply items that named no new note or no thread it was shown",
            ran.dropped
        );
    }
    Ok(ran)
}
