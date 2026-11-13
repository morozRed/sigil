use std::ffi::{CStr, OsStr};
use std::fs::File;
use std::io::Read as _;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use std::sync::Arc;

use sigil_core::config::PermissionPolicy;
use tokio::sync::Semaphore;

/// The most an agent may read in one `fs/read_text_file`.
pub const READ_CAP: u64 = 4 * 1024 * 1024;

/// How many reads run at once. Each holds up to `READ_CAP` bytes, so an agent that fires reads
/// in a burst costs at most `MAX_CONCURRENT_READS` x 4 MB = 16 MB of file text at a time. The
/// rest wait for a slot with nothing allocated.
pub const MAX_CONCURRENT_READS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Deny(String),
}

/// Answers an agent's file reads and permission requests. It only answers what the agent asks
/// over ACP, so it is not a sandbox: an agent that reads through its own tools never asks.
#[derive(Clone, Debug)]
pub struct Policy {
    rule: PermissionPolicy,
    roots: Vec<PathBuf>,
    slots: Arc<Semaphore>,
}

impl Policy {
    pub fn new(rule: PermissionPolicy, notes: &Path, cwd: &Path) -> Policy {
        let roots = match rule {
            PermissionPolicy::NotesAndCwd => vec![notes, cwd],
            PermissionPolicy::NotesOnly => vec![notes],
        };
        Policy {
            rule,
            roots: roots
                .into_iter()
                .filter_map(|root| root.canonicalize().ok())
                .collect(),
            slots: Arc::new(Semaphore::new(MAX_CONCURRENT_READS)),
        }
    }

    /// `read` off the runtime, with at most `MAX_CONCURRENT_READS` running across every clone of
    /// this policy.
    pub async fn read_bounded(&self, path: PathBuf) -> Result<String, String> {
        let _slot = self
            .slots
            .acquire()
            .await
            .map_err(|e| format!("the read failed: {e}"))?;
        let policy = self.clone();
        tokio::task::spawn_blocking(move || policy.read(&path))
            .await
            .unwrap_or_else(|e| Err(format!("the read failed: {e}")))
    }

    /// The text of a regular file inside the roots, or why it is refused. It blocks on disk
    /// I/O, so async callers run it off the runtime.
    pub fn read(&self, path: &Path) -> Result<String, String> {
        if !path.is_absolute() {
            return Err("the path is not absolute".into());
        }
        let real = path
            .canonicalize()
            .map_err(|e| format!("it cannot be resolved: {e}"))?;
        self.holds(&real)?;
        self.read_resolved(&real)
    }

    /// Reads the path `read` resolved and checked. A folder on it may have been swapped for a
    /// symlink since, so the check that counts is on the file actually opened.
    fn read_resolved(&self, real: &Path) -> Result<String, String> {
        // Nonblocking, so opening a FIFO returns at once instead of waiting for a writer.
        let file = File::options()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(real)
            .map_err(|e| format!("it cannot be opened: {e}"))?;
        let meta = file
            .metadata()
            .map_err(|e| format!("it cannot be read: {e}"))?;
        if !meta.is_file() {
            return Err("it is not a regular file".into());
        }
        self.holds(&opened_path(&file)?)?;
        if meta.len() > READ_CAP {
            return Err(too_big());
        }
        let mut bytes = Vec::new();
        file.take(READ_CAP + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("it cannot be read: {e}"))?;
        if bytes.len() as u64 > READ_CAP {
            return Err(too_big());
        }
        String::from_utf8(bytes).map_err(|_| "it is not UTF-8 text".into())
    }

    fn holds(&self, real: &Path) -> Result<(), String> {
        if self.roots.iter().any(|root| real.starts_with(root)) {
            return Ok(());
        }
        Err(match self.rule {
            PermissionPolicy::NotesAndCwd => "it is outside notes/ and the session cwd".into(),
            PermissionPolicy::NotesOnly => "it is outside notes/".into(),
        })
    }

    /// Every v1 run is read-only. The `tools` list in `session/new` is the first fence, and
    /// this refusal is the second.
    pub fn permission(&self) -> Verdict {
        Verdict::Deny("Sigil runs agents read-only and refuses every permission request".into())
    }
}

fn too_big() -> String {
    format!("it is larger than {} MB", READ_CAP / (1024 * 1024))
}

fn opened_path(file: &File) -> Result<PathBuf, String> {
    let mut buf = [0 as libc::c_char; libc::PATH_MAX as usize];
    // SAFETY: F_GETPATH writes at most PATH_MAX bytes, NUL included, into `buf`.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, buf.as_mut_ptr()) } == -1 {
        let e = std::io::Error::last_os_error();
        return Err(format!("it cannot be resolved: {e}"));
    }
    // SAFETY: on success `buf` holds a NUL-terminated path.
    let path = unsafe { CStr::from_ptr(buf.as_ptr()) };
    Ok(PathBuf::from(OsStr::from_bytes(path.to_bytes())))
}

#[cfg(test)]
#[path = "policy_tests.rs"]
mod tests;
