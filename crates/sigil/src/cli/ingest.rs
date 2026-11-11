use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::Args;
use sigil_agents::{Outcome, Timestamp};
use sigil_core::paths::home_dir;
use sigil_core::{AgentTool, Paths};

/// Claude Code and Codex wait on their hooks, and Codex clamps `Interrupt` and `SessionEnd` hooks
/// to 3 s, so Sigil gives up well before.
const BUDGET: Duration = Duration::from_secs(2);

/// Record a Claude Code or Codex hook event read from stdin. Prints nothing and always exits 0.
#[derive(Args)]
pub struct Ingest {
    // Raw text, because a clap error exits 2, which Claude Code reads as a denied permission.
    /// claude-code or codex.
    #[arg(
        trailing_var_arg = true,
        allow_hyphen_values = true,
        value_name = "TOOL"
    )]
    args: Vec<String>,
}

impl Ingest {
    pub fn run(self) -> ExitCode {
        std::thread::spawn(|| {
            std::thread::sleep(BUDGET);
            eprintln!("sigil ingest: gave up after {} s", BUDGET.as_secs());
            std::process::exit(0);
        });
        let tool = self.args.first().cloned().unwrap_or_default();
        let failure = catch_unwind(AssertUnwindSafe(|| self.ingest().err()))
            .unwrap_or_else(|_| Some("panicked".into()));
        if let Some(failure) = failure {
            report(&tool, &failure);
        }
        ExitCode::SUCCESS
    }

    fn ingest(&self) -> Result<(), String> {
        let tool = match &self.args[..] {
            [tool] => tool.parse::<AgentTool>()?,
            _ => return Err(format!("takes one tool, claude-code or codex, not {:?}", self.args)),
        };
        let mut input = Vec::new();
        std::io::stdin()
            .read_to_end(&mut input)
            .map_err(|e| format!("stdin: {e}"))?;
        let paths = Paths::resolve().map_err(|e| e.to_string())?;
        match sigil_agents::ingest(&paths, tool, &input, Timestamp::now())? {
            Outcome::Written {
                note_failed: Some(reason),
                ..
            } => Err(format!("note: {reason}")),
            _ => Ok(()),
        }
    }
}

/// The log is the record. Stderr is the fallback when the log cannot be written.
fn report(tool: &str, failure: &str) {
    let logged = home()
        .ok_or_else(|| std::io::Error::other("no home"))
        .and_then(|home| sigil_agents::ingest::log(&home, tool, failure));
    if let Err(error) = logged {
        eprintln!("sigil ingest: {failure} (and the log failed: {error})");
    }
}

fn home() -> Option<PathBuf> {
    home_dir(std::env::var_os("SIGIL_HOME"), std::env::var_os("HOME")).ok()
}
