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
        fsync(&file, &temp).map_err(Error::io(&temp))?;
        drop(file);
        rename(&temp, path, mode).map_err(Error::io(path))
    })();
    if placed.is_err() {
        let _ = fs::remove_file(&temp);
    }
    placed?;
    sync_dir(dir)
}

pub fn create_dir_durable(dir: &Path) -> Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    let parent = dir.parent().expect("the root folder exists");
    create_dir_durable(parent)?;
    match seam("mkdir", dir, || fs::create_dir(dir)) {
        Ok(()) => sync_dir(parent),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(Error::io(dir)(e)),
    }
}

pub fn sync_dir(dir: &Path) -> Result<()> {
    File::open(dir)
        .and_then(|folder| fsync(&folder, dir))
        .map_err(Error::io(dir))
}

/// Not `File::sync_all`: on macOS std makes that `F_FULLFSYNC`, whose p95 of about 20 ms
/// (spike A2) breaks the commit budget, while `fsync` measured p95 0.5 ms.
fn fsync(file: &File, path: &Path) -> io::Result<()> {
    seam("fsync", path, || {
        // SAFETY: the descriptor is open for as long as `file` is borrowed.
        match unsafe { libc::fsync(file.as_raw_fd()) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    })
}

fn rename(from: &Path, to: &Path, mode: Mode) -> io::Result<()> {
    match mode {
        Mode::Replace => seam("rename", to, || fs::rename(from, to)),
        Mode::CreateNew => seam("renamex_np", to, || rename_exclusive(from, to)),
    }
}

pub(crate) fn remove_file(path: &Path) -> io::Result<()> {
    seam("unlink", path, || fs::remove_file(path))
}

#[cfg(test)]
use crate::fault::seam;

#[cfg(not(test))]
fn seam(_: &str, _: &Path, run: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    run()
}

#[cfg(target_os = "macos")]
fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(io::Error::other);
    let (c_from, c_to) = (c(from)?, c(to)?);
    // SAFETY: both pointers are NUL-terminated strings that outlive the call.
    match unsafe { libc::renamex_np(c_from.as_ptr(), c_to.as_ptr(), libc::RENAME_EXCL) } {
        0 => Ok(()),
        _ => match io::Error::last_os_error() {
            e if e.raw_os_error() == Some(libc::ENOTSUP) => rename_if_absent(from, to),
            e => Err(e),
        },
    }
}

/// exFAT has no `RENAME_EXCL`. Two writers can both pass the check and the later rename then
/// replaces the earlier file. Sigil's note names meet only on a shared second and 30 random bits,
/// and `Paths::ensure` writes the same bytes each time, so the window is accepted.
#[cfg(target_os = "macos")]
fn rename_if_absent(from: &Path, to: &Path) -> io::Result<()> {
    match fs::symlink_metadata(to) {
        Ok(_) => Err(ErrorKind::AlreadyExists.into()),
        Err(e) if e.kind() == ErrorKind::NotFound => fs::rename(from, to),
        Err(e) => Err(e),
    }
}

#[cfg(not(target_os = "macos"))]
fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)?;
    fs::remove_file(from)
}

/// A draft's note is stamped when its commit starts, not when the draft started. A failed commit
/// hands the draft back with the id it was given, and committing that again cannot write a
/// second note.
#[derive(Clone, Debug, PartialEq)]
pub enum Commit {
    Note(Note),
    Draft(Draft),
}

impl From<Note> for Commit {
    fn from(note: Note) -> Commit {
        Commit::Note(note)
    }
}

impl From<Draft> for Commit {
    fn from(draft: Draft) -> Commit {
        Commit::Draft(draft)
    }
}

#[derive(Debug)]
pub enum Written {
    Draft { durable: Duration },
    DraftFailed(Error),
    Committed { id: NoteId, path: PathBuf },
    CommitFailed { commit: Box<Commit>, error: Error },
}

/// Calls return without touching disk. Drafts are latest-wins and commits are written in order.
/// A draft commit that lands deletes its draft, pending or saved, before it reports `Committed`.
/// A commit that fails leaves the draft on disk.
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
    commits: VecDeque<Commit>,
    draft: Option<(Draft, Instant)>,
    busy: bool,
    closing: bool,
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
            .update(|jobs| jobs.draft = Some((draft, Instant::now())));
    }

    pub fn commit(&self, commit: impl Into<Commit>) {
        let commit = commit.into();
        self.shared.update(|jobs| jobs.commits.push_back(commit));
    }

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
        let (commits, mut draft) = {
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
        for mut commit in commits {
            let landed = match &mut commit {
                Commit::Note(note) => store.commit(note).map(|path| (note.id, path)),
                Commit::Draft(committing) => {
                    draft.take_if(|(pending, _)| pending.started == committing.started);
                    store
                        .commit_draft(committing)
                        .map(|path| (committing.id, path))
                }
            };
            match landed {
                Ok((id, path)) => {
                    if let Err(error) = store.clear_draft(id) {
                        report(Written::DraftFailed(error));
                    }
                    report(Written::Committed { id, path });
                }
                Err(error) => report(Written::CommitFailed {
                    commit: Box::new(commit),
                    error,
                }),
            }
        }
        if let Some((draft, asked)) = draft {
            match store.save_draft(&draft) {
                Ok(()) => report(Written::Draft {
                    durable: asked.elapsed(),
                }),
                Err(error) => report(Written::DraftFailed(error)),
            }
        }
        shared.update(|jobs| jobs.busy = false);
    }
}

#[cfg(test)]
#[path = "writer_tests.rs"]
mod tests;
