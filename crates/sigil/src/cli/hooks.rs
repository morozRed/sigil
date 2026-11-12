use std::path::Path;
use std::process::ExitCode;

use clap::{Args, Subcommand};
use sigil_core::{HookId, Paths};
use sigil_hooks::{Hooks as Loaded, RunLog, RunOutcome, Trigger, runner};

/// List hooks, run one by hand, and read the run log.
#[derive(Args)]
pub struct Hooks {
    #[command(subcommand)]
    command: HooksCommand,
}

#[derive(Subcommand)]
enum HooksCommand {
    /// List every hook in hooks/, with its trigger and whether it is enabled.
    List,
    /// Run a hook now. A disabled hook runs too, because you asked for it.
    Run { id: String },
    /// Print past runs, oldest first, for one hook or for all.
    Log {
        id: Option<String>,
        /// One JSON record per line.
        #[arg(long)]
        json: bool,
    },
}

impl Hooks {
    pub fn run(self) -> ExitCode {
        let paths = match Paths::resolve().and_then(|paths| paths.ensure().map(|()| paths)) {
            Ok(paths) => paths,
            Err(error) => return fail(error),
        };
        match self.command {
            HooksCommand::List => list(&paths),
            HooksCommand::Run { id } => run(&paths, &id),
            HooksCommand::Log { id, json } => log(&paths, id.as_deref(), json),
        }
    }
}

fn list(paths: &Paths) -> ExitCode {
    let loaded = load(paths);
    for hook in &loaded.hooks {
        let trigger = match &hook.trigger {
            Trigger::Schedule(schedule) => schedule.to_string(),
            Trigger::Manual => "manual".to_owned(),
        };
        let state = if hook.enabled { "enabled" } else { "disabled" };
        println!("{:<20}  {trigger:<24}  {state:<8}  {}", hook.id.as_str(), hook.title);
    }
    if loaded.errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn run(paths: &Paths, id: &str) -> ExitCode {
    let loaded = load(paths);
    let Some(hook) = loaded.get(id) else {
        if loaded.error_for(id).is_some() {
            return ExitCode::FAILURE;
        }
        let known: Vec<&str> = loaded.hooks.iter().map(|hook| hook.id.as_str()).collect();
        match known.is_empty() {
            true => eprintln!("sigil hooks: no hook {id:?}, and {} holds none", paths.hooks().display()),
            false => eprintln!("sigil hooks: no hook {id:?}; known hooks: {}", known.join(", ")),
        }
        return ExitCode::from(2);
    };
    let ran = match runner::run_manual(paths, hook) {
        Ok(ran) => ran,
        Err(error) => return fail(error),
    };
    for note in &ran.notes {
        println!("{}", relative(note, &paths.home).display());
    }
    match &ran.record.outcome {
        RunOutcome::Ok => ExitCode::SUCCESS,
        _ => {
            eprintln!("sigil hooks: {}", ran.record.row());
            ExitCode::FAILURE
        }
    }
}

fn log(paths: &Paths, id: Option<&str>, json: bool) -> ExitCode {
    let runs = RunLog::new(paths);
    let hooks = match id.map(str::parse::<HookId>) {
        Some(Ok(hook)) => vec![hook],
        Some(Err(error)) => {
            eprintln!("sigil hooks: {error}");
            return ExitCode::from(2);
        }
        None => runs.hooks(),
    };
    let mut records = Vec::new();
    let mut code = ExitCode::SUCCESS;
    for hook in &hooks {
        let found = runs.records(hook);
        for (path, reason) in found.unreadable {
            eprintln!("sigil hooks: {}: {reason}", path.display());
            code = ExitCode::FAILURE;
        }
        records.extend(found.records);
    }
    records.sort_by_key(|record| (record.started, record.run));
    for record in &records {
        match json {
            true => println!("{}", record.json()),
            false => println!("{}", record.row()),
        }
    }
    code
}

fn load(paths: &Paths) -> Loaded {
    let loaded = Loaded::load(&paths.hooks());
    for error in &loaded.errors {
        eprintln!("sigil hooks: {error}");
    }
    loaded
}

fn relative<'a>(path: &'a Path, home: &Path) -> &'a Path {
    path.strip_prefix(home).unwrap_or(path)
}

fn fail(error: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigil hooks: {error}");
    ExitCode::FAILURE
}
