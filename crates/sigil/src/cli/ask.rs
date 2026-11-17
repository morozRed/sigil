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
        let (paths, config) = Paths::resolve_with_config()?;
        paths.ensure()?;
        self.ask_in(&paths, &config)
    }

    fn ask_in(self, paths: &Paths, config: &Config) -> Result<ExitCode, Box<dyn Error>> {
        let profile = sigil_acp::find(config, self.agent.as_ref())?;
        let cwd = match self.cwd {
            Some(cwd) => cwd,
            None => std::env::current_dir()?,
        };
        let mut ask = sigil_acp::Ask::new(self.prompt.join(" "), &cwd)?;
        if let Some(note) = &self.note {
            ask = ask.attach(attachment(&Store::new(paths.clone()), note)?)?;
        }
        if let Some(warning) = home_warning(ask.cwd(), std::env::home_dir().as_deref()) {
            say(&warning);
        }
        let launch = sigil_acp::launch(profile.profile())?;
        let finished = sigil_acp::ask(paths, &launch, ask, stream, sigil_acp::interrupted())?;

        let session = &finished.session;
        if !session.reply.is_empty() && !session.reply.ends_with('\n') {
            let _ = writeln!(std::io::stdout().lock());
        }
        let (code, said) = match &session.outcome {
            Some(Outcome::Stopped(StopReason::Cancelled)) => (ExitCode::from(130), "cancelled"),
            Some(Outcome::Stopped(StopReason::Refusal)) => (ExitCode::FAILURE, "refused"),
            Some(Outcome::Stopped(_)) => (ExitCode::SUCCESS, "saved"),
            Some(Outcome::Failed(error)) => {
                say(error);
                (ExitCode::FAILURE, "partial transcript")
            }
            None => (ExitCode::FAILURE, "unfinished"),
        };
        if let Some(path) = &finished.path {
            say(&format!(
                "{said}, {}",
                path.strip_prefix(&paths.home).unwrap_or(path).display()
            ));
        }
        Ok(code)
    }
}

/// The agent may read anything under its cwd over ACP, and the home folder holds keys and
/// tokens. A cwd that is the home folder or any folder above it covers them.
fn home_warning(cwd: &Path, home: Option<&Path>) -> Option<String> {
    let home = home?.canonicalize().ok()?;
    let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_owned());
    home.starts_with(&cwd).then(|| {
        "warning: the cwd is your home folder or holds it, so the agent may read any file in \
         your home folder; pass --cwd to narrow it"
            .to_owned()
    })
}

/// Never panics, unlike `eprintln!`, because the terminal may be gone after a SIGHUP and Sigil
/// still has an agent to stop and a transcript to save.
fn say(line: &str) {
    let _ = writeln!(std::io::stderr(), "sigil ask: {line}");
}

fn stream(event: Event) {
    match event {
        Event::Text(text) => {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
        }
        Event::Activity(entry) => say(&sigil_acp::session::describe(entry)),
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

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use sigil_core::{Config, Paths};

    use super::{Ask, home_warning};

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sigil-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_bad_note_or_cwd_fails_before_the_keychain_is_read() {
        let dir = temp("ask-order");
        let paths = Paths::new(dir.clone(), &Config::default());
        paths.ensure().unwrap();
        let service = format!("sigil-test-absent-{}", std::process::id());
        let config = format!(
            "agents:\n  - id: vault\n    command: /bin/sh\n    env:\n      TOKEN: {{ keychain: \
             {{ service: {service}, account: nobody }} }}\n"
        );
        std::fs::write(paths.config_file(), config).unwrap();
        let config = Config::load(&paths.config_file()).unwrap();
        let ask = |note: Option<&str>, cwd: &Path| Ask {
            prompt: vec!["ping".into()],
            agent: Some("vault".parse().unwrap()),
            note: note.map(str::to_owned),
            cwd: Some(cwd.to_owned()),
        };

        let said = ask(Some("missing-note.md"), &dir)
            .ask_in(&paths, &config)
            .unwrap_err()
            .to_string();
        assert!(said.contains("missing-note.md"), "{said}");
        let said = ask(None, &dir.join("no-such-dir"))
            .ask_in(&paths, &config)
            .unwrap_err()
            .to_string();
        assert!(said.contains("no-such-dir"), "{said}");
        let said = ask(None, &dir)
            .ask_in(&paths, &config)
            .unwrap_err()
            .to_string();
        assert!(said.contains("Keychain"), "{said}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn asking_from_the_home_folder_or_above_it_warns() {
        let dir = temp("ask-home");
        let home = dir.join("Users/me");
        let sibling = dir.join("Users/other");
        let project = home.join("project");
        for folder in [&project, &sibling] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let link = dir.join("link-to-users");
        std::os::unix::fs::symlink(dir.join("Users"), &link).unwrap();
        let root = Path::new("/");

        for cwd in [&home, &dir.join("Users"), &dir, root, &link] {
            assert!(
                home_warning(cwd, Some(&home)).is_some(),
                "{}",
                cwd.display()
            );
        }
        let linked_home = link.join("me");
        assert!(home_warning(&home, Some(&linked_home)).is_some());
        assert!(home_warning(&dir.join("Users"), Some(&linked_home)).is_some());
        for cwd in [&project, &sibling] {
            assert_eq!(home_warning(cwd, Some(&home)), None, "{}", cwd.display());
        }
        assert_eq!(home_warning(&home, None), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
