//! Crash-safe file writes, and the one background thread that does them for the panel.
//!
//! Every write goes to a hidden temp file in the target's folder, is synced with `fsync`, is
//! renamed over the target, and then the folder is synced. A kill at any point leaves the old
//! file or the new one. `File::sync_all` is not used: on macOS it is `F_FULLFSYNC`, whose p95 of
//! about 20 ms (spike A2) breaks the commit budget, while `fsync` measured p95 0.5 ms.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::note::{Draft, Note, NoteId};
use crate::store::Store;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Replace,
    /// Fails with `AlreadyExists` instead of replacing a file that is already there.
    CreateNew,
}

pub fn write_atomic(path: &Path, bytes: &[u8], mode: Mode) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().expect("a file path has a folder");
    let name = path.file_name().expect("a file path").to_string_lossy();
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let temp = dir.join(format!(".{name}.{}-{n}.tmp", std::process::id()));

    let placed = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(Error::io(dir))?;
        file.write_all(bytes).map_err(Error::io(&temp))?;
        fsync(&file).map_err(Error::io(&temp))?;
        drop(file);
        rename(&temp, path, mode).map_err(Error::io(path))
    })();
    if placed.is_err() {
        let _ = fs::remove_file(&temp);
    }
    placed?;
    sync_dir(dir)
}

/// Creates `dir` and any missing parents, syncing each new folder's parent so the entry survives.
pub fn create_dir_durable(dir: &Path) -> Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    let parent = dir.parent().expect("the root folder exists");
    create_dir_durable(parent)?;
    match fs::create_dir(dir) {
        Ok(()) => sync_dir(parent),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(Error::io(dir)(e)),
    }
}

pub fn sync_dir(dir: &Path) -> Result<()> {
    File::open(dir)
        .and_then(|folder| fsync(&folder))
        .map_err(Error::io(dir))
}

fn fsync(file: &File) -> io::Result<()> {
    // SAFETY: the descriptor is open for as long as `file` is borrowed.
    match unsafe { libc::fsync(file.as_raw_fd()) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

fn rename(from: &Path, to: &Path, mode: Mode) -> io::Result<()> {
    match mode {
        Mode::Replace => fs::rename(from, to),
        Mode::CreateNew => rename_exclusive(from, to),
    }
}

#[cfg(target_os = "macos")]
fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(io::Error::other);
    let (from, to) = (c(from)?, c(to)?);
    // SAFETY: both pointers are NUL-terminated strings that outlive the call.
    match unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(not(target_os = "macos"))]
fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)?;
    fs::remove_file(from)
}

/// What the writer thread reports after each job, on the writer thread.
#[derive(Debug)]
pub enum Written {
    /// `durable` runs from the `save_draft` call to the synced rename.
    Draft {
        durable: Duration,
    },
    DraftFailed(Error),
    Committed {
        id: NoteId,
        path: PathBuf,
    },
    /// Hands the note back so its text is not lost.
    CommitFailed {
        note: Box<Note>,
        error: Error,
    },
}

/// The panel's way to the store. Calls return at once, and one thread does the disk work.
/// Drafts share a latest-wins slot, commits queue in order, and a commit discards the draft.
pub struct StoreHandle {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Shared {
    jobs: Mutex<Jobs>,
    changed: Condvar,
}

#[derive(Default)]
struct Jobs {
    commits: VecDeque<Note>,
    draft: Option<DraftJob>,
    busy: bool,
    closing: bool,
}

enum DraftJob {
    Save(Draft, Instant),
    Clear,
}

impl Jobs {
    fn idle(&self) -> bool {
        !self.busy && self.commits.is_empty() && self.draft.is_none()
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Jobs> {
        self.jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn update(&self, f: impl FnOnce(&mut Jobs)) {
        f(&mut self.lock());
        self.changed.notify_all();
    }
}

impl StoreHandle {
    pub fn spawn(store: Store, report: impl FnMut(Written) + Send + 'static) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let thread = thread::Builder::new().name("sigil-writer".into()).spawn({
            let shared = Arc::clone(&shared);
            move || run(&store, &shared, report)
        })?;
        Ok(StoreHandle {
            shared,
            thread: Some(thread),
        })
    }

    pub fn save_draft(&self, draft: Draft) {
        self.shared
            .update(|jobs| jobs.draft = Some(DraftJob::Save(draft, Instant::now())));
    }

    pub fn commit(&self, note: Note) {
        self.shared.update(|jobs| {
            jobs.commits.push_back(note);
            jobs.draft = Some(DraftJob::Clear);
        });
    }

    /// Blocks until every job queued so far is on disk.
    pub fn flush(&self) {
        let jobs = self.shared.lock();
        drop(
            self.shared
                .changed
                .wait_while(jobs, |jobs| !jobs.idle())
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
    }
}

impl Drop for StoreHandle {
    fn drop(&mut self) {
        self.shared.update(|jobs| jobs.closing = true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(store: &Store, shared: &Shared, mut report: impl FnMut(Written)) {
    loop {
        let (commits, draft) = {
            let jobs = shared.lock();
            let mut jobs = shared
                .changed
                .wait_while(jobs, |jobs| jobs.idle() && !jobs.closing)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if jobs.idle() {
                return;
            }
            jobs.busy = true;
            (std::mem::take(&mut jobs.commits), jobs.draft.take())
        };
        for note in commits {
            match store.commit(&note) {
                Ok(path) => report(Written::Committed { id: note.id, path }),
                Err(error) => report(Written::CommitFailed {
                    note: Box::new(note),
                    error,
                }),
            }
        }
        match draft {
            Some(DraftJob::Save(draft, asked)) => match store.save_draft(&draft) {
                Ok(()) => report(Written::Draft {
                    durable: asked.elapsed(),
                }),
                Err(error) => report(Written::DraftFailed(error)),
            },
            Some(DraftJob::Clear) => {
                if let Err(error) = store.clear_draft() {
                    report(Written::DraftFailed(error));
                }
            }
            None => {}
        }
        shared.update(|jobs| jobs.busy = false);
    }
}

#[cfg(test)]
#[path = "writer_tests.rs"]
mod tests;
