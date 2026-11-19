use std::io::Write;
use std::process::ExitCode;

use clap::Args;
use jiff::tz::TimeZone;
use sigil_core::Paths;

use crate::summary::today;

/// Print the Summary as summary.agent writes it, from the notes made by a given time. Nothing is
/// cached, so any moment can be replayed. This sends note text to the summary agent.
#[derive(Args)]
pub struct Summary {
    /// Sum up as if the clock read this: an RFC 3339 time, or a local "YYYY-MM-DD HH:MM".
    /// Defaults to now.
    #[arg(long, value_name = "TIME")]
    at: Option<String>,
    /// Print the prompt the agent would get, and do not ask it.
    #[arg(long)]
    context_only: bool,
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
        let text = today::replay(&paths, &config, &now, self.context_only, |agent, prompt| {
            let timeout = today::timeout(&config);
            today::ask_agent(&paths, &config, agent, prompt, timeout, sigil_acp::interrupted())
        })?;
        let mut out = std::io::stdout().lock();
        out.write_all(text.as_bytes())
            .and_then(|()| out.flush())
            .map_err(|error| error.to_string())
    }
}
