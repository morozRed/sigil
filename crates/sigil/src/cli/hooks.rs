use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

use clap::{Args, Subcommand};
use rune_mac::notify::Notification;
use sigil_core::{HookId, Paths};
use sigil_hooks::catchup::{self, Notifier, Ticked};
use sigil_hooks::launchd::{self, Agents, Launchctl};
use sigil_hooks::{Hooks as Loaded, RunLog, RunOutcome, Slot, Trigger, hook, runner};

use crate::app::{Bundle, notify};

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
            HooksCommand::Fire { id, slot } => fire(&paths, &id, &slot),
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

fn sync(paths: &Paths, app: Option<&Path>, agents_dir: Option<PathBuf>, no_load: bool) -> ExitCode {
    let bundle = match app.map_or_else(Bundle::current, Bundle::read) {
        Ok(bundle) => bundle,
        Err(error) => return fail(error),
    };
    let dir = match agents_dir.or_else(|| {
        std::env::var_os("HOME").map(|home| Path::new(&home).join("Library/LaunchAgents"))
    }) {
        Some(dir) => dir,
        None => return fail("HOME is not set; pass --agents-dir"),
    };
    let now = match catchup::clock() {
        Ok(now) => now,
        Err(error) => return fail(error),
    };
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
    let report = launchd::sync(paths, &load(paths), &agents, launchd, now.timestamp());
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

fn tick(paths: &Paths, id: &str) -> ExitCode {
    let (hook, now) = match scheduled(paths, id) {
        Ok(found) => found,
        Err(code) => return code,
    };
    finish(catchup::tick(paths, &hook, &now, &Poster))
}

fn fire(paths: &Paths, id: &str, slot: &str) -> ExitCode {
    let (hook, now) = match scheduled(paths, id) {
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
    finish(catchup::fire(paths, &hook, slot, &now, &Poster))
}

/// The one hook's file, read alone so a tick costs the same with 50 hooks, and the clock.
fn scheduled(paths: &Paths, id: &str) -> Result<(hook::Hook, catchup::Zoned), ExitCode> {
    let id = id.parse::<HookId>().map_err(|error| {
        eprintln!("sigil hooks: {error}");
        ExitCode::from(2)
    })?;
    let path = paths.hooks().join(format!("{id}.yaml"));
    if !path.exists() {
        eprintln!("sigil hooks: no hook {:?}, and {} does not exist", id.as_str(), path.display());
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

/// Posts from a process running inside the app bundle, and says so otherwise. The post is made
/// from this short-lived process, so a click is Appendix A6's question, not this PR's.
struct Poster;

impl Notifier for Poster {
    fn post(&self, id: &str, title: &str, body: &str) -> Result<(), String> {
        Bundle::current().map_err(|_| "only the app bundle can post".to_owned())?;
        match notify::post(&Notification::new(id, title).body(body)) {
            true => {
                std::thread::sleep(Duration::from_millis(1500));
                Ok(())
            }
            false => Err("the system did not take the notification".to_owned()),
        }
    }
}

struct System {
    domain: String,
}

impl System {
    fn new() -> System {
        // SAFETY: getuid has no preconditions and cannot fail.
        System {
            domain: format!("gui/{}", unsafe { libc::getuid() }),
        }
    }

    fn run(&self, args: &[&str]) -> Result<bool, String> {
        let out = Command::new("/bin/launchctl")
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|error| format!("launchctl did not start: {error}"))?;
        match out.status.success() || args[0] == "print" {
            true => Ok(out.status.success()),
            false => Err(format!(
                "launchctl {}: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            )),
        }
    }
}

impl Launchctl for System {
    fn loaded(&self, label: &str) -> bool {
        self.run(&["print", &format!("{}/{label}", self.domain)]) == Ok(true)
    }

    fn bootstrap(&self, plist: &Path) -> Result<(), String> {
        self.run(&["bootstrap", &self.domain, &plist.display().to_string()])
            .map(drop)
    }

    fn bootout(&self, label: &str) -> Result<(), String> {
        self.run(&["bootout", &format!("{}/{label}", self.domain)])
            .map(drop)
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
