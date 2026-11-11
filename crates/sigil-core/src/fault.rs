//! A test-only disk that the crash checker drives. Every write the store makes passes through
//! `seam`, which logs it and can hold the writer, fail the call, or kill the store there.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The writer blocks before the call until the checker releases it.
    Hold,
    /// The process dies before the call runs, so neither it nor any later call takes effect.
    CrashBefore,
    /// The call takes effect and the process dies before it returns.
    CrashAfter,
    /// The call fails with EIO and has no effect. The process lives on.
    Fail,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub op: &'static str,
    pub path: PathBuf,
    pub ok: bool,
    /// What a rename put at `path`, read back right after it.
    pub text: Option<String>,
}

#[derive(Default)]
struct State {
    plan: Vec<(usize, Fault)>,
    log: Vec<Entry>,
    dead: bool,
    held: bool,
}

pub struct Disk {
    root: PathBuf,
    state: Mutex<State>,
    changed: Condvar,
}

static DISKS: Mutex<Vec<Arc<Disk>>> = Mutex::new(Vec::new());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Disk {
    pub fn attach(root: &Path, plan: Vec<(usize, Fault)>) -> Arc<Disk> {
        let disk = Arc::new(Disk {
            root: root.to_owned(),
            state: Mutex::new(State {
                plan,
                ..State::default()
            }),
            changed: Condvar::new(),
        });
        lock(&DISKS).push(Arc::clone(&disk));
        disk
    }

    pub fn detach(&self) {
        lock(&DISKS).retain(|d| d.root != self.root);
    }

    pub fn log(&self) -> Vec<Entry> {
        lock(&self.state).log.clone()
    }

    pub fn ops(&self) -> usize {
        lock(&self.state).log.len()
    }

    pub fn dead(&self) -> bool {
        lock(&self.state).dead
    }

    /// The next launch: the disk keeps what landed and stops injecting faults.
    pub fn restart(&self) {
        let mut state = lock(&self.state);
        state.plan.clear();
        state.dead = false;
    }

    /// Returns false when the store died before it reached the hold.
    pub fn wait_held(&self) -> bool {
        let state = lock(&self.state);
        let (state, timeout) = self
            .changed
            .wait_timeout_while(state, Duration::from_secs(10), |s| !s.held && !s.dead)
            .unwrap_or_else(|p| p.into_inner());
        assert!(!timeout.timed_out(), "the writer never reached the hold");
        state.held
    }

    pub fn release(&self) {
        lock(&self.state).held = false;
        self.changed.notify_all();
    }

    fn step(
        &self,
        op: &'static str,
        path: &Path,
        run: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        let mut state = lock(&self.state);
        if state.dead {
            return Err(killed());
        }
        let at = state.log.len();
        let faults: Vec<Fault> = state
            .plan
            .iter()
            .filter(|(i, _)| *i == at)
            .map(|(_, f)| *f)
            .collect();
        if faults.contains(&Fault::Hold) {
            state.held = true;
            self.changed.notify_all();
            state = self
                .changed
                .wait_while(state, |s| s.held)
                .unwrap_or_else(|p| p.into_inner());
        }
        let mut entry = Entry {
            op,
            path: path.to_owned(),
            ok: false,
            text: None,
        };
        if faults.contains(&Fault::CrashBefore) {
            state.dead = true;
            state.log.push(entry);
            return Err(killed());
        }
        if faults.contains(&Fault::Fail) {
            state.log.push(entry);
            return Err(io::Error::from_raw_os_error(libc::EIO));
        }
        // The checker's crash model is a killed process, which keeps every finished call, so a
        // real fsync would only slow the run.
        let result = if op == "fsync" { Ok(()) } else { run() };
        entry.ok = result.is_ok();
        if entry.ok && op.starts_with("rename") {
            entry.text = std::fs::read_to_string(path).ok();
        }
        state.log.push(entry);
        if faults.contains(&Fault::CrashAfter) {
            state.dead = true;
            return Err(killed());
        }
        result
    }
}

fn killed() -> io::Error {
    io::Error::other("the process was killed here")
}

pub fn seam(op: &'static str, path: &Path, run: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    let disk = lock(&DISKS)
        .iter()
        .find(|d| path.starts_with(&d.root))
        .cloned();
    match disk {
        Some(disk) => disk.step(op, path, run),
        None => run(),
    }
}
