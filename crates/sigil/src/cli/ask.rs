use std::error::Error;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use sigil_acp::{Attached, Event, Outcome, StopReason};
use sigil_core::{AgentId, Config, NoteId, Paths, Store};

/// Ask an agent one question over ACP. The reply streams to stdout and is saved as a note under
/// notes/agents. Agents run read-only: Sigil refuses every edit and command.
#[derive(Args)]
pub struct Ask {
    /// The question. Several arguments join with spaces.
    #[arg(required = true)]
    prompt: Vec<String>,
    /// The agent's id in config.yaml. Optional when config.yaml lists only one. `claude` runs
    /// the Claude Code adapter through npx when config.yaml has no `claude` entry.
    #[arg(long)]
    agent: Option<AgentId>,
    /// Attach a note, by id or path, for the agent to read.
    #[arg(long, value_name = "NOTE")]
    note: Option<String>,
    /// The session's working folder. Defaults to the current folder.
    #[arg(long, value_name = "DIR")]
    cwd: Option<PathBuf>,
}

impl Ask {
    pub fn run(self) -> ExitCode {
        match self.ask() {
            Ok(code) => code,
            Err(error) => {
                eprintln!("sigil ask: {error}");
                ExitCode::FAILURE
            }
        }
    }

    fn ask(self) -> Result<ExitCode, Box<dyn Error>> {
        let paths = Paths::resolve()?;
        paths.ensure()?;
        let config = Config::load(&paths.config_file())?;
        let launch = sigil_acp::launch(sigil_acp::find(&config, self.agent.as_ref())?)?;
        let attach = match &self.note {
            Some(note) => Some(attachment(&Store::new(paths.clone()), note)?),
            None => None,
        };
        let cwd = match self.cwd {
            Some(cwd) => cwd,
            None => std::env::current_dir()?,
        };
        let ask = sigil_acp::Ask {
            prompt: self.prompt.join(" "),
            cwd,
            attach,
        };
        let finished = sigil_acp::ask(&paths, &launch, ask, stream, sigil_acp::ctrl_c())?;

        let session = &finished.session;
        if !session.reply.is_empty() && !session.reply.ends_with('\n') {
            println!();
        }
        let shown = finished.path.strip_prefix(&paths.home).unwrap_or(&finished.path);
        let (code, said) = match &session.outcome {
            Some(Outcome::Stopped(StopReason::Cancelled)) => (ExitCode::from(130), "cancelled"),
            Some(Outcome::Stopped(StopReason::Refusal)) => (ExitCode::FAILURE, "refused"),
            Some(Outcome::Stopped(_)) => (ExitCode::SUCCESS, "saved"),
            Some(Outcome::Failed(error)) => {
                eprintln!("sigil ask: {error}");
                (ExitCode::FAILURE, "partial transcript")
            }
            None => (ExitCode::FAILURE, "unfinished"),
        };
        eprintln!("sigil ask: {said}, {}", shown.display());
        Ok(code)
    }
}

fn stream(event: Event) {
    match event {
        Event::Text(text) => {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
        }
        Event::Activity(entry) => eprintln!("sigil ask: {}", sigil_acp::session::describe(entry)),
    }
}

fn attachment(store: &Store, note: &str) -> sigil_core::Result<Attached> {
    let path = match note.parse::<NoteId>() {
        Ok(id) => store.find(id)?,
        Err(_) => locate(Path::new(note), &store.paths().home),
    };
    let (_, parsed) = store.read(&path)?;
    Ok(Attached {
        id: parsed.id(),
        path: std::path::absolute(&path).unwrap_or(path),
    })
}

fn locate(path: &Path, home: &Path) -> PathBuf {
    if path.is_relative() && !path.exists() {
        home.join(path)
    } else {
        path.to_owned()
    }
}
