//! `sigil install` makes the bundled app start at login, and `sigil uninstall` undoes it and every
//! other job the app owns. The job is one LaunchAgent plist that runs the bundle's own executable.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use clap::Args;
use plist::{Dictionary, Value};

use crate::app::{BUNDLE_ID, Bundle};

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;

/// Start the app at login, with no Dock icon. Run it from the bundled executable.
#[derive(Args)]
pub struct Install {
    #[command(flatten)]
    target: Target,
}

/// Stop the app, and remove its login item and every scheduled hook job.
#[derive(Args)]
pub struct Uninstall {
    #[command(flatten)]
    target: Target,
}

#[derive(Args)]
struct Target {
    /// The app bundle to use. Defaults to the one this executable runs from.
    #[arg(long, value_name = "APP")]
    app: Option<PathBuf>,
    /// Where LaunchAgents live. Defaults to ~/Library/LaunchAgents.
    #[arg(long, value_name = "DIR")]
    agents_dir: Option<PathBuf>,
    /// Write or remove the plist and leave launchd alone.
    #[arg(long)]
    no_load: bool,
}

impl Target {
    fn agents_dir(&self) -> Result<PathBuf, String> {
        match &self.agents_dir {
            Some(dir) => Ok(dir.clone()),
            None => std::env::var_os("HOME")
                .filter(|h| !h.is_empty())
                .map(|home| Path::new(&home).join("Library/LaunchAgents"))
                .ok_or_else(|| "HOME is not set; pass --agents-dir".to_owned()),
        }
    }

    fn launchctl(&self) -> Option<System> {
        (!self.no_load).then(System::new)
    }
}

impl Install {
    pub fn run(self) -> ExitCode {
        finish("install", self.install())
    }

    fn install(&self) -> Result<String, String> {
        let bundle = match &self.target.app {
            Some(app) => Bundle::read(app)?,
            None => Bundle::current()?,
        };
        let home = std::env::var_os("SIGIL_HOME").filter(|h| !h.is_empty());
        let outcome = install(
            &self.target.agents_dir()?,
            &bundle,
            home.as_deref(),
            self.target.launchctl().as_ref().map(|c| c as &dyn Launchctl),
        )?;
        Ok(format!("{outcome} {}", bundle.id))
    }
}

impl Uninstall {
    pub fn run(self) -> ExitCode {
        finish("uninstall", self.uninstall())
    }

    fn uninstall(&self) -> Result<String, String> {
        let id = match &self.target.app {
            Some(app) => Bundle::read(app)?.id,
            None => Bundle::current().map_or_else(|_| BUNDLE_ID.to_owned(), |bundle| bundle.id),
        };
        let removed = uninstall(
            &self.target.agents_dir()?,
            &id,
            self.target.launchctl().as_ref().map(|c| c as &dyn Launchctl),
        )?;
        Ok(match removed.as_slice() {
            [] => format!("nothing to remove for {id}"),
            labels => format!("removed {}", labels.join(", ")),
        })
    }
}

fn finish(command: &str, result: Result<String, String>) -> ExitCode {
    match result {
        Ok(message) => {
            println!("sigil {command}: {message}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("sigil {command}: {error}");
            ExitCode::FAILURE
        }
    }
}

/// launchd, behind a trait so tests never touch the real one.
pub trait Launchctl {
    fn loaded(&self, label: &str) -> bool;
    fn bootstrap(&self, plist: &Path) -> Result<(), String>;
    fn bootout(&self, label: &str) -> Result<(), String>;
}

/// How long one `launchctl` call may take before it is killed.
const LAUNCHCTL_WAIT: Duration = Duration::from_secs(10);

pub(crate) struct System {
    domain: String,
    program: PathBuf,
    wait: Duration,
}

impl System {
    pub(crate) fn new() -> System {
        // SAFETY: getuid has no preconditions and cannot fail.
        let domain = format!("gui/{}", unsafe { libc::getuid() });
        System::with("/bin/launchctl".into(), domain, LAUNCHCTL_WAIT)
    }

    fn with(program: PathBuf, domain: String, wait: Duration) -> System {
        System {
            domain,
            program,
            wait,
        }
    }

    fn run(&self, args: &[&str]) -> Result<bool, String> {
        let mut child = Command::new(&self.program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("launchctl did not start: {error}"))?;
        let stderr_reader = child.stderr.take().map(|mut pipe| {
            std::thread::spawn(move || {
                let mut text = String::new();
                let _ = pipe.read_to_string(&mut text);
                text
            })
        });
        let deadline = Instant::now() + self.wait;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    if let Some(reader) = stderr_reader {
                        let _ = reader.join();
                    }
                    return Err(format!(
                        "launchctl {} did not finish in {} s and was stopped",
                        args.join(" "),
                        self.wait.as_secs_f32()
                    ));
                }
                Err(error) => {
                    if let Some(reader) = stderr_reader {
                        let _ = reader.join();
                    }
                    return Err(format!("launchctl {}: {error}", args.join(" ")));
                }
            }
        };
        let stderr = stderr_reader
            .and_then(|reader| reader.join().ok())
            .unwrap_or_default();
        if status.success() || args[0] == "print" {
            return Ok(status.success());
        }
        Err(format!("launchctl {}: {}", args.join(" "), stderr.trim()))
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

#[derive(Debug, PartialEq)]
pub enum Installed {
    Unchanged,
    Written,
    Replaced,
}

impl std::fmt::Display for Installed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Installed::Unchanged => "already installed",
            Installed::Written => "installed",
            Installed::Replaced => "updated",
        })
    }
}

/// `sigil_home` is carried into the job, because launchd starts the app with an empty environment
/// and a lane's home would otherwise be lost. A relative home is made absolute here, because launchd
/// resolves it against its own working directory. It need not exist yet.
pub fn plist(label: &str, executable: &Path, sigil_home: Option<&std::ffi::OsStr>) -> Vec<u8> {
    let mut job = Dictionary::new();
    job.insert("Label".into(), label.into());
    job.insert(
        "ProgramArguments".into(),
        Value::Array(vec![executable.display().to_string().into(), "panel".into()]),
    );
    job.insert("RunAtLoad".into(), true.into());
    job.insert("ProcessType".into(), "Interactive".into());
    job.insert("LimitLoadToSessionType".into(), "Aqua".into());
    if let Some(home) = sigil_home {
        let mut env = Dictionary::new();
        let home = std::path::absolute(home).unwrap_or_else(|_| home.into());
        env.insert("SIGIL_HOME".into(), home.to_string_lossy().into_owned().into());
        job.insert("EnvironmentVariables".into(), Value::Dictionary(env));
    }
    let mut out = Vec::new();
    Value::Dictionary(job)
        .to_writer_xml(&mut out)
        .expect("a plist writes to memory");
    out
}

/// Running it again changes nothing. A plist that changed (the bundle moved) is booted out and
/// bootstrapped again so launchd never holds a job that points at the old path.
pub fn install(
    agents: &Path,
    bundle: &Bundle,
    sigil_home: Option<&std::ffi::OsStr>,
    launchd: Option<&dyn Launchctl>,
) -> Result<Installed, String> {
    let path = agents.join(format!("{}.plist", bundle.id));
    let wanted = plist(&bundle.id, &bundle.executable(), sigil_home);
    let existing = fs::read(&path).ok();
    let changed = existing.as_deref() != Some(wanted.as_slice());
    if changed {
        fs::create_dir_all(agents).map_err(|error| format!("{}: {error}", agents.display()))?;
        sweep_stale_temps(agents, &bundle.id);
        write_replacing(&path, &wanted)?;
    }
    let mut loaded = launchd.is_some_and(|launchd| launchd.loaded(&bundle.id));
    if let Some(launchd) = launchd {
        if loaded && changed {
            launchd.bootout(&bundle.id)?;
            loaded = false;
        }
        if !loaded {
            launchd.bootstrap(&path)?;
        }
    }
    Ok(match (changed, existing.is_some()) {
        (false, _) => Installed::Unchanged,
        (true, false) => Installed::Written,
        (true, true) => Installed::Replaced,
    })
}

fn write_replacing(path: &Path, bytes: &[u8]) -> Result<(), String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().expect("a plist path names a file"));
    name.push(format!(".{}-{n}.tmp", std::process::id()));
    let temp = path.with_file_name(name);
    let placed = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&temp)?;
        file.set_permissions(Permissions::from_mode(0o644))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    let _ = fs::remove_file(&temp);
    placed.map_err(|error| format!("{}: {error}", path.display()))?;
    if let Some(dir) = path.parent() {
        let _ = File::open(dir).and_then(|dir| dir.sync_all());
    }
    Ok(())
}

/// Removes `.tmp` files left beside this bundle's login plist by a killed writer.
fn sweep_stale_temps(agents: &Path, bundle_id: &str) {
    let prefix = format!(".{bundle_id}.plist.");
    let Ok(entries) = fs::read_dir(agents) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(&prefix) || !name.ends_with(".tmp") {
            continue;
        }
        let pid = name
            .strip_prefix(&prefix)
            .and_then(|rest| rest.strip_suffix(".tmp"))
            .and_then(|tag| tag.split_once('-').map(|(pid, _)| pid).or(Some(tag)))
            .and_then(|pid| pid.parse::<u32>().ok());
        let dead = pid.is_none_or(|pid| {
            // SAFETY: signal 0 only probes whether the process exists.
            let alive = unsafe { libc::kill(pid as libc::pid_t, 0) } == 0
                || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH);
            !alive
        });
        if dead {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// A label belongs to the app when it is the bundle id or one of its hook jobs. Matching any
/// longer prefix would also take a lane bundle, whose id is the app's id plus a suffix.
pub fn owns(bundle_id: &str, label: &str) -> bool {
    label == bundle_id
        || label
            .strip_prefix(bundle_id)
            .is_some_and(|rest| rest.starts_with(".hook."))
}

pub fn uninstall(
    agents: &Path,
    bundle_id: &str,
    launchd: Option<&dyn Launchctl>,
) -> Result<Vec<String>, String> {
    let mut labels = BTreeSet::new();
    if let Ok(entries) = fs::read_dir(agents) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(label) = name.strip_suffix(".plist").filter(|l| owns(bundle_id, l)) {
                labels.insert(label.to_owned());
            }
        }
    }
    if launchd.is_some_and(|launchd| launchd.loaded(bundle_id)) {
        labels.insert(bundle_id.to_owned());
    }
    for label in &labels {
        if let Some(launchd) = launchd.filter(|launchd| launchd.loaded(label)) {
            launchd.bootout(label)?;
        }
        match fs::remove_file(agents.join(format!("{label}.plist"))) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{label}.plist: {error}"));
            }
            _ => {}
        }
    }
    Ok(labels.into_iter().collect())
}
