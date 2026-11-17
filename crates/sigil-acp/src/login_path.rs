//! Private. The `PATH` your terminal has.
//!
//! The panel (an app) and launchd hooks start with `/usr/bin:/bin:/usr/sbin:/sbin`, so `npx` (a
//! mise shim), `claude` (`~/.local/bin`) and every `*-acp` binary are invisible to them. Rather
//! than freezing a PATH into `config.yaml`, Sigil asks the user's login shell, and only when a
//! bare command is not found on the PATH it already has. The answer is cached in memory for this
//! process. A miss re-asks at most once a minute, so a newly installed tool is found without a
//! restart and a command that really is missing does not spawn a shell on every read.
//!
//! Nothing is written to disk. Only `profile.rs` calls this.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A login shell that hangs (an rc file that waits on a terminal) must not hang a brief run or a
/// panel worker.
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
/// A miss re-probes at most this often.
const REPROBE_AFTER: Duration = Duration::from_secs(60);
const SENTINEL: &str = "__SIGIL_PATH__";
/// Set to `off` to never start the login shell, for tests and for people who do not want it.
const SWITCH: &str = "SIGIL_LOGIN_PATH";

#[derive(Default)]
struct Cache {
    probed: Option<(Instant, Option<OsString>)>,
}

impl Cache {
    /// The cached answer, or a fresh one when there is none or it is older than `REPROBE_AFTER`.
    fn get(&mut self, now: Instant, probe: impl FnOnce() -> Option<OsString>) -> Option<OsString> {
        if let Some((at, path)) = &self.probed
            && now.saturating_duration_since(*at) < REPROBE_AFTER
        {
            return path.clone();
        }
        let path = probe();
        self.probed = Some((now, path.clone()));
        path
    }
}

static CACHE: Mutex<Cache> = Mutex::new(Cache { probed: None });

/// The login shell's `PATH`, for a command the process `PATH` lacks. `None` when `$SHELL` is
/// unset, the probe timed out or failed, or the probe is switched off.
pub(crate) fn on_miss() -> Option<OsString> {
    if probing_is_off() {
        return None;
    }
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.get(Instant::now(), || {
        probe(std::env::var_os("SHELL")?.as_os_str(), PROBE_TIMEOUT)
    })
}

fn probing_is_off() -> bool {
    cfg!(test) || std::env::var_os(SWITCH).is_some_and(|v| v == "off")
}

/// Runs `shell -l -i -c 'printf "<S>%s<S>" "$PATH"'` with stdin from /dev/null, stderr discarded,
/// in its own process group, and kills the group after `timeout`. `-i` because mise, asdf and nvm
/// usually activate in `.zshrc`, which a login-only shell skips; the sentinels strip whatever an
/// interactive rc file prints.
fn probe(shell: &OsStr, timeout: Duration) -> Option<OsString> {
    let mut child = Command::new(shell)
        .args(["-l", "-i", "-c"])
        .arg(format!("printf '{SENTINEL}%s{SENTINEL}' \"$PATH\""))
        .env("TERM", "dumb")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        let _ = send.send(bytes);
    });
    let output = receive.recv_timeout(timeout).ok();
    // The shell may leave children holding the pipe, or may never have exited.
    // SAFETY: killpg only signals the process group this function created.
    unsafe { libc::killpg(child.id() as libc::pid_t, libc::SIGKILL) };
    let _ = child.wait();
    extract(&String::from_utf8_lossy(&output?))
}

/// The text between the first two sentinels, when it is not empty.
fn extract(output: &str) -> Option<OsString> {
    let start = output.find(SENTINEL)? + SENTINEL.len();
    let len = output[start..].find(SENTINEL)?;
    let path = &output[start..start + len];
    (!path.is_empty()).then(|| OsString::from(path))
}

#[cfg(test)]
#[path = "login_path_tests.rs"]
mod tests;
