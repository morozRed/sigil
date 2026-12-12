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

/// Makes each missing folder below `root` on the way to `dir`, then syncs the parent of every
/// level, new or not. A level an earlier call made may still lack its parent's fsync, because
/// that fsync failed or the process died before it.
pub fn create_dirs_synced(root: &Path, dir: &Path) -> Result<()> {
    create_dir_durable(dir)?;
    let mut level = dir;
    while level != root
        && let Some(parent) = level.parent()
        && parent.starts_with(root)
    {
        sync_dir(parent)?;
        level = parent;
    }
    Ok(())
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

pub(crate) fn rename(from: &Path, to: &Path, mode: Mode) -> io::Result<()> {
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

/// A failed commit hands back what it was given. Committing that draft again with the same text
/// cannot write a second note.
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
    Separated {
        id: NoteId,
        parent: Option<NoteId>,
        undo: bool,
        result: crate::Result<()>,
    },
    Draft {
        id: NoteId,
        revision: u64,
        durable: Duration,
    },
    DraftFailed {
        id: NoteId,
        revision: u64,
        error: Error,
    },
    ClearFailed(Error),
    Committed {
        id: NoteId,
        path: PathBuf,
    },
    CommitFailed {
        commit: Box<Commit>,
        error: Error,
    },
    Edited {
        path: PathBuf,
    },
    EditFailed {
        edit: Box<Edit>,
        error: Error,
    },
    Trashed {
        from: PathBuf,
        trashed_to: PathBuf,
    },
    TrashFailed {
        path: PathBuf,
        error: Error,
    },
    Restored {
        path: PathBuf,
    },
    RestoreFailed {
        from: PathBuf,
        to: PathBuf,
        error: Error,
    },
}

/// Moves a file out of the way and says where it went. The caller picks the Trash, which this
/// crate knows nothing about.
type Trasher = Box<dyn FnOnce(&Path) -> io::Result<PathBuf> + Send>;

/// A new body for the note at `path`, edited at `edited`. See `Store::edit_body`.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub path: PathBuf,
    pub body: String,
    pub edited: jiff::Timestamp,
}

/// Calls return without touching disk, and every job runs in the order of the calls, so a late
/// autosave runs after the commit or clear it lost to and the store drops it. Autosaves of one
/// draft are latest-wins, except that a lower revision never replaces a higher one.
pub struct StoreHandle {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Shared {
    jobs: Mutex<Jobs>,
    changed: Condvar,
}

enum Job {
    Separate(PathBuf, NoteId, Option<NoteId>, bool, jiff::Timestamp),
    Commit(Commit),
    Clear(Draft),
    Edit(Edit),
    Trash { path: PathBuf, trash: Trasher },
    Restore { from: PathBuf, to: PathBuf },
}

#[derive(Default)]
struct Jobs {
    queue: VecDeque<Job>,
    /// One autosave per draft: the draft, when it was handed over, and how many queued jobs
    /// came before it. A stale autosave of one draft must not replace another draft's.
    drafts: Vec<(Draft, Instant, usize)>,
    busy: bool,
    closing: bool,
}

impl Jobs {
    fn idle(&self) -> bool {
        !self.busy && self.queue.is_empty() && self.drafts.is_empty()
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
        self.shared.update(|jobs| {
            let same = jobs.drafts.iter().position(|(d, ..)| d.id == draft.id);
            if let Some(at) = same {
                if jobs.drafts[at].0.revision > draft.revision {
                    return;
                }
                jobs.drafts.remove(at);
            }
            jobs.drafts.push((draft, Instant::now(), jobs.queue.len()));
        });
    }

    pub fn commit(&self, commit: impl Into<Commit>) {
        let job = Job::Commit(commit.into());
        self.shared.update(|jobs| jobs.queue.push_back(job));
    }

    pub fn separate(
        &self,
        path: PathBuf,
        id: NoteId,
        parent: Option<NoteId>,
        undo: bool,
        at: jiff::Timestamp,
    ) {
        self.shared.update(|jobs| {
            jobs.queue
                .push_back(Job::Separate(path, id, parent, undo, at))
        });
    }
    /// Rewrites a note's body after every commit handed over before it, so an edit of a note
    /// whose commit is still queued lands on the committed file.
    pub fn edit(&self, edit: Edit) {
        self.shared
            .update(|jobs| jobs.queue.push_back(Job::Edit(edit)));
    }

    /// Discards the draft at its revision, in order with the autosaves and commits before it.
    pub fn clear_draft(&self, draft: Draft) {
        self.shared
            .update(|jobs| jobs.queue.push_back(Job::Clear(draft)));
    }

    /// Hands the note at `path` to `trash` after every commit and edit handed over before it,
    /// so neither can write the file back once it is gone.
    pub fn trash(
        &self,
        path: PathBuf,
        trash: impl FnOnce(&Path) -> io::Result<PathBuf> + Send + 'static,
    ) {
        let job = Job::Trash {
            path,
            trash: Box::new(trash),
        };
        self.shared.update(|jobs| jobs.queue.push_back(job));
    }

    /// Puts a trashed file back. See `Store::restore_trashed`.
    pub fn restore(&self, from: PathBuf, to: PathBuf) {
        let job = Job::Restore { from, to };
        self.shared.update(|jobs| jobs.queue.push_back(job));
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
        let (queue, drafts) = {
            let jobs = shared.lock();
            let mut jobs = shared
                .changed
                .wait_while(jobs, |jobs| jobs.idle() && !jobs.closing)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if jobs.idle() {
                return;
            }
            jobs.busy = true;
            (
                std::mem::take(&mut jobs.queue),
                std::mem::take(&mut jobs.drafts),
            )
        };
        let mut drafts = drafts.into_iter().peekable();
        for (i, job) in queue.into_iter().enumerate() {
            while let Some(draft) = drafts.next_if(|(.., before)| *before <= i) {
                save(store, draft, &mut report);
            }
            match job {
                Job::Commit(commit) => {
                    let landed = match &commit {
                        Commit::Note(note) => store.commit(note).map(|path| (note.id, path)),
                        Commit::Draft(draft) => store.commit_draft(draft),
                    };
                    report(match landed {
                        Ok((id, path)) => Written::Committed { id, path },
                        Err(error) => Written::CommitFailed {
                            commit: Box::new(commit),
                            error,
                        },
                    });
                }
                Job::Separate(path, id, parent, undo, at) => report(Written::Separated {
                    id,
                    parent,
                    undo,
                    result: store.change_link(&path, id, parent, undo, at),
                }),
                Job::Edit(edit) => {
                    report(match store.edit_body(&edit.path, &edit.body, edit.edited) {
                        Ok(()) => Written::Edited { path: edit.path },
                        Err(error) => Written::EditFailed {
                            edit: Box::new(edit),
                            error,
                        },
                    });
                }
                Job::Trash { path, trash } => {
                    report(match trash(&path) {
                        Ok(trashed_to) => {
                            // The move happened, so a failed folder fsync is not a failed trash.
                            if let Some(dir) = path.parent() {
                                let _ = sync_dir(dir);
                            }
                            Written::Trashed {
                                from: path,
                                trashed_to,
                            }
                        }
                        Err(source) => Written::TrashFailed {
                            error: Error::io(&path)(source),
                            path,
                        },
                    });
                }
                Job::Restore { from, to } => {
                    report(match store.restore_trashed(&from, &to) {
                        Ok(()) => Written::Restored { path: to },
                        Err(error) => Written::RestoreFailed { from, to, error },
                    });
                }
                Job::Clear(draft) => {
                    if let Err(error) = store.clear_draft(&draft) {
                        report(Written::ClearFailed(error));
                    }
                }
            }
        }
        for draft in drafts {
            save(store, draft, &mut report);
        }
        shared.update(|jobs| jobs.busy = false);
    }
}

fn save(
    store: &Store,
    (draft, asked, _): (Draft, Instant, usize),
    report: &mut impl FnMut(Written),
) {
    report(match store.save_draft(&draft) {
        Ok(()) => Written::Draft {
            id: draft.id,
            revision: draft.revision,
            durable: asked.elapsed(),
        },
        Err(error) => Written::DraftFailed {
            id: draft.id,
            revision: draft.revision,
            error,
        },
    });
}

#[cfg(test)]
#[path = "writer_tests.rs"]
mod tests;
