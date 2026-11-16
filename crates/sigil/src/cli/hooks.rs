use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand};
use sigil_core::{AgentId, Config, HookId, Paths};
use sigil_hooks::catchup::{self, Silent, Ticked};
use sigil_hooks::launchd::{self, Agents, Launchctl};
use sigil_hooks::{Hooks as Loaded, RunLog, RunOutcome, Slot, Trigger, hook, runner};

#[path = "hook_runtime.rs"]
mod hook_runtime;
use hook_runtime::HookRuntime;

#[path = "hooks_edit.rs"]
mod hooks_edit;

use super::install::{self, System};
use crate::app::Bundle;

/// List hooks, run one by hand, read the run log, and keep their schedules in launchd.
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
    /// Make launchd run each scheduled hook: write, load and remove one job per hook.
    Sync {
        /// The app bundle the jobs run. Defaults to the one this executable runs from.
        #[arg(long, value_name = "APP")]
        app: Option<PathBuf>,
        /// Where LaunchAgents live. Defaults to ~/Library/LaunchAgents.
        #[arg(long, value_name = "DIR")]
        agents_dir: Option<PathBuf>,
        /// Write and remove plists and leave launchd alone.
        #[arg(long)]
        no_load: bool,
    },
    /// Run the slot that is due, if its record is missing. launchd calls this at each slot and at
    /// load, so a slot missed in sleep runs once on wake, within the hook's missed window.
    Tick { id: String },
    /// Run one slot by its time, whether or not the schedule has it. A slot that has run stays run.
    Fire {
        id: String,
        /// Such as 2026-11-10T08:30 in local time, or 2026-11-10T08:30:00+01:00.
        #[arg(long)]
        slot: String,
        /// Use this ACP profile for the hook's agent step.
        #[arg(long)]
        agent: Option<AgentId>,
        /// Print expanded prompts without calling an agent or claiming the slot.
        #[arg(long)]
        dry_run: bool,
    },
    /// Turn a hook on. For the built-in morning brief this also installs its prompt.
    Enable {
        id: String,
        /// Profile to receive your notes. The brief defaults to brief.agent in config.yaml.
        #[arg(long)]
        agent: Option<AgentId>,
    },
    /// Turn a hook off and remove its schedule from launchd.
    Disable { id: String },
    /// Create a disabled hook file from a template and print its path.
    New {
        title: String,
        /// What the new hook starts as.
        #[arg(long, value_enum, default_value = "manual")]
        template: hooks_edit::TemplateArg,
    },
    /// Print a hook's settings.
    Show { id: String },
    /// Change one setting: enabled, title, at, weekdays, agent or missed. Comments stay.
    Set {
        id: String,
        field: String,
        value: String,
    },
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
            HooksCommand::Sync {
                app,
                agents_dir,
                no_load,
            } => sync(&paths, app.as_deref(), agents_dir, no_load),
            HooksCommand::Tick { id } => tick(&paths, &id),
            HooksCommand::Fire {
                id,
                slot,
                agent,
                dry_run,
            } => fire(&paths, &id, &slot, agent, dry_run),
            HooksCommand::Enable { id, agent } => enable(&paths, &id, agent),
            HooksCommand::Disable { id } => hooks_edit::disable(&paths, &id),
            HooksCommand::New { title, template } => hooks_edit::new(&paths, &title, template),
            HooksCommand::Show { id } => hooks_edit::show(&paths, &id),
            HooksCommand::Set { id, field, value } => hooks_edit::set(&paths, &id, &field, &value),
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
        println!(
            "{:<20}  {trigger:<24}  {state:<8}  {}",
            hook.id.as_str(),
            hook.title
        );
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
            true => eprintln!(
                "sigil hooks: no hook {id:?}, and {} holds none",
                paths.hooks().display()
            ),
            false => eprintln!(
                "sigil hooks: no hook {id:?}; known hooks: {}",
                known.join(", ")
            ),
        }
        return ExitCode::from(2);
    };
    let ran =
        match runner::run_manual_with(paths, hook, &catchup::Zoned::now(), &HookRuntime(paths)) {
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

fn sync(paths: &Paths, app: Option<&Path>, agents_dir: Option<PathBuf>, no_load: bool) -> ExitCode {
    let report = match sync_quiet(paths, app, agents_dir, no_load) {
        Ok(report) => report,
        Err(error) => return fail(error),
    };
    for label in &report.written {
        println!("wrote {label}");
    }
    for label in &report.removed {
        println!("removed {label}");
    }
    println!("{} unchanged", report.unchanged.len());
    for (what, why) in &report.failed {
        eprintln!("sigil hooks: {what}: {why}");
    }
    match report.is_clean() {
        true => ExitCode::SUCCESS,
        false => ExitCode::FAILURE,
    }
}

/// The reconciliation `sync` prints, without printing, so a command that edits a hook can run it
/// and say its own thing.
fn sync_quiet(
    paths: &Paths,
    app: Option<&Path>,
    agents_dir: Option<PathBuf>,
    no_load: bool,
) -> Result<launchd::SyncReport, String> {
    let bundle = app.map_or_else(Bundle::current, Bundle::read)?;
    let dir = agents_dir
        .or_else(|| {
            std::env::var_os("HOME").map(|home| Path::new(&home).join("Library/LaunchAgents"))
        })
        .ok_or("HOME is not set; pass --agents-dir")?;
    let now = catchup::clock().map_err(|error| error.to_string())?;
    let executable = bundle.executable();
    let home = std::env::var_os("SIGIL_HOME");
    let agents = Agents {
        dir: &dir,
        bundle_id: &bundle.id,
        executable: &executable,
        sigil_home: home.as_deref(),
    };
    let system = System::new();
    let launchd: Option<&dyn Launchctl> = (!no_load).then_some(&system);
    Ok(launchd::sync(
        paths,
        &load(paths),
        &agents,
        launchd,
        now.timestamp(),
    ))
}

fn tick(paths: &Paths, id: &str) -> ExitCode {
    let (hook, now) = match scheduled(paths, id) {
        Ok(found) => found,
        Err(code) => return code,
    };
    finish(catchup::tick_with(
        paths,
        &hook,
        &now,
        &Silent,
        &HookRuntime(paths),
    ))
}

fn fire(paths: &Paths, id: &str, slot: &str, agent: Option<AgentId>, dry_run: bool) -> ExitCode {
    let (mut hook, now) = match scheduled(paths, id) {
        Ok(found) => found,
        Err(code) => return code,
    };
    let slot = match catchup::instant(slot) {
        Ok(slot) => Slot(slot.timestamp()),
        Err(error) => {
            eprintln!("sigil hooks: --slot {error}");
            return ExitCode::from(2);
        }
    };
    if let Some(agent) = agent {
        for step in &mut hook.steps {
            if let sigil_hooks::Action::RunAgent { agent: current, .. } = step {
                *current = agent.clone();
            }
        }
    }
    if dry_run {
        return match runner::dry_run(paths, &hook, &slot.0.to_zoned(now.time_zone().clone())) {
            Ok(prompts) => {
                for prompt in prompts {
                    println!("{prompt}");
                }
                ExitCode::SUCCESS
            }
            Err(error) => fail(error),
        };
    }
    finish(catchup::fire_with(
        paths,
        &hook,
        slot,
        &now,
        &Silent,
        &HookRuntime(paths),
    ))
}

fn enable(paths: &Paths, id: &str, agent: Option<AgentId>) -> ExitCode {
    use sigil_core::writer::{Mode, write_atomic};

    let known = hook::file_for_id(
        &paths.hooks(),
        &match id.parse::<HookId>() {
            Ok(id) => id,
            Err(error) => {
                eprintln!("sigil hooks: {error}");
                return ExitCode::from(2);
            }
        },
    );
    // The brief is installed from the built-in files only when its hook file is missing; once
    // it exists, enabling it is an edit like any other hook's.
    let exists = known.is_ok_and(|path| std::fs::symlink_metadata(path).is_ok());
    if id != "brief" || exists {
        return hooks_edit::enable(paths, id, agent);
    }
    let config = match Config::load(&paths.config_file()) {
        Ok(config) => config,
        Err(error) => return fail(error),
    };
    let agent = match agent.or_else(|| config.brief.agent.clone()) {
        Some(agent) => agent,
        None => return fail("name an agent with --agent or set brief.agent in config.yaml"),
    };
    if let Err(error) = sigil_acp::find(&config, Some(&agent)) {
        return fail(error);
    }
    let prompt = paths.prompts().join("brief.md");
    let yaml = include_str!("../../../../defaults/hooks/brief.yaml")
        .replace("enabled: false", "enabled: true")
        .replace("agent: claude", &format!("agent: {agent}"));
    let hook = paths.hooks().join("brief.yaml");
    let existing = match std::fs::symlink_metadata(&hook) {
        Ok(meta) if !meta.is_file() => return fail("hooks/brief.yaml is not a regular file"),
        Ok(_) => match hook::load(&hook) {
            Ok(existing) if existing.enabled && existing.steps.iter().any(|step| {
                matches!(step, sigil_hooks::Action::RunAgent { agent: current, .. } if *current == agent)
            }) => true,
            Ok(_) => return fail("hooks/brief.yaml already exists; edit it to change its settings"),
            Err(error) => return fail(error),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return fail(error),
    };
    if let Err(error) = write_atomic(
        &prompt,
        include_bytes!("../../../../defaults/prompts/brief.md"),
        Mode::CreateNew,
    ) && !matches!(&error, sigil_core::Error::Io { source, .. } if source.kind() == std::io::ErrorKind::AlreadyExists)
    {
        return fail(error);
    }
    if !existing && let Err(error) = write_atomic(&hook, yaml.as_bytes(), Mode::CreateNew) {
        return fail(error);
    }
    println!(
        "{}",
        hooks_edit::provider_warning("Morning brief", "recent note and session text", &agent)
    );
    if Bundle::current().is_ok() {
        return sync(paths, None, None, false);
    }
    println!("Enabled brief. Run sigil hooks sync from the app bundle to load the schedule.");
    ExitCode::SUCCESS
}

/// The one hook's file, read alone so a tick costs the same with 50 hooks, and the clock.
fn scheduled(paths: &Paths, id: &str) -> Result<(hook::Hook, catchup::Zoned), ExitCode> {
    let id = id.parse::<HookId>().map_err(|error| {
        eprintln!("sigil hooks: {error}");
        ExitCode::from(2)
    })?;
    let path = hook::file_for_id(&paths.hooks(), &id).map_err(fail)?;
    if !path.exists() {
        eprintln!(
            "sigil hooks: no hook {:?}, and {} does not exist",
            id.as_str(),
            path.display()
        );
        return Err(ExitCode::from(2));
    }
    let hook = hook::load(&path).map_err(|error| {
        eprintln!("sigil hooks: {error}");
        ExitCode::FAILURE
    })?;
    let now = catchup::clock().map_err(|error| {
        eprintln!("sigil hooks: {error}");
        ExitCode::from(2)
    })?;
    Ok((hook, now))
}

fn finish(ticked: sigil_core::Result<Ticked>) -> ExitCode {
    match ticked {
        Err(error) => fail(error),
        Ok(Ticked::Idle) => {
            println!("nothing due");
            ExitCode::SUCCESS
        }
        Ok(Ticked::Ran(ran)) => {
            println!("{}", ran.record.row());
            match ran.record.outcome {
                RunOutcome::Ok => ExitCode::SUCCESS,
                _ => ExitCode::FAILURE,
            }
        }
        Ok(Ticked::Skipped(record) | Ticked::Duplicate(record)) => {
            println!("{}", record.row());
            ExitCode::SUCCESS
        }
        Ok(Ticked::Reported(record)) => {
            eprintln!("sigil hooks: {}", record.row());
            ExitCode::FAILURE
        }
    }
}

impl launchd::Launchctl for System {
    fn loaded(&self, label: &str) -> bool {
        install::Launchctl::loaded(self, label)
    }

    fn bootstrap(&self, plist: &Path) -> Result<(), String> {
        install::Launchctl::bootstrap(self, plist)
    }

    fn bootout(&self, label: &str) -> Result<(), String> {
        install::Launchctl::bootout(self, label)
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
