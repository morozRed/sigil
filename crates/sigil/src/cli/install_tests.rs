use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use plist::Value;
use tempfile::tempdir;

use std::time::{Duration, Instant};

use super::{Installed, Launchctl, System, install, owns, plist, uninstall};
use crate::app::{BUNDLE_ID, Bundle};

#[derive(Default)]
struct Fake {
    loaded: RefCell<BTreeSet<String>>,
    bootstraps: RefCell<Vec<String>>,
    bootouts: RefCell<Vec<String>>,
}

impl Launchctl for Fake {
    fn loaded(&self, label: &str) -> bool {
        self.loaded.borrow().contains(label)
    }

    fn bootstrap(&self, plist: &Path) -> Result<(), String> {
        let label = plist.file_stem().expect("a stem").to_string_lossy().into_owned();
        self.bootstraps.borrow_mut().push(label.clone());
        self.loaded.borrow_mut().insert(label);
        Ok(())
    }

    fn bootout(&self, label: &str) -> Result<(), String> {
        self.bootouts.borrow_mut().push(label.to_owned());
        self.loaded.borrow_mut().remove(label);
        Ok(())
    }
}

fn bundle(path: &str) -> Bundle {
    Bundle {
        path: path.into(),
        id: BUNDLE_ID.into(),
    }
}

fn read(path: &Path) -> plist::Dictionary {
    Value::from_file(path)
        .expect("a plist")
        .into_dictionary()
        .expect("a dictionary")
}

#[test]
fn plist_points_at_bundle_executable() {
    let agents = tempdir().expect("temp dir");
    let app = bundle("/Applications/Sigil Notes.app");
    install(agents.path(), &app, None, None).expect("install");

    let job = read(&agents.path().join(format!("{BUNDLE_ID}.plist")));
    assert_eq!(job["Label"].as_string(), Some(BUNDLE_ID));
    assert_eq!(job["RunAtLoad"].as_boolean(), Some(true));
    let arguments = job["ProgramArguments"].as_array().expect("arguments");
    assert_eq!(
        arguments[0].as_string(),
        Some("/Applications/Sigil Notes.app/Contents/MacOS/sigil")
    );
    assert_eq!(arguments[1].as_string(), Some("panel"));
    assert!(!job.contains_key("KeepAlive"), "a quit app stays quit");
}

fn relative_from_here(target: &Path) -> PathBuf {
    let here = std::env::current_dir().expect("a working directory");
    let up = here.components().filter(|c| matches!(c, Component::Normal(_)));
    let mut path: PathBuf = up.map(|_| "..").collect();
    path.extend(target.components().filter(|c| matches!(c, Component::Normal(_))));
    path
}

#[test]
fn a_relative_app_path_is_written_to_the_job_as_an_absolute_one() {
    let root = tempdir().expect("temp dir");
    let app = root.path().join("Sigil Notes.app");
    std::fs::create_dir_all(app.join("Contents")).expect("bundle");
    let mut info = plist::Dictionary::new();
    info.insert("CFBundleIdentifier".into(), BUNDLE_ID.into());
    Value::Dictionary(info)
        .to_file_xml(app.join("Contents/Info.plist"))
        .expect("Info.plist");

    let relative = relative_from_here(&app);
    assert!(relative.is_relative());
    let bundle = Bundle::read(&relative).expect("reads through a relative path");
    let agents = tempdir().expect("temp dir");
    install(agents.path(), &bundle, None, None).expect("install");

    let job = read(&agents.path().join(format!("{BUNDLE_ID}.plist")));
    let program = job["ProgramArguments"].as_array().expect("arguments")[0]
        .as_string()
        .expect("path");
    assert!(Path::new(program).is_absolute(), "{program}");
    assert_eq!(
        Path::new(program),
        app.canonicalize().expect("exists").join("Contents/MacOS/sigil")
    );
}

#[test]
fn the_job_carries_a_custom_sigil_home_and_nothing_else_from_the_environment() {
    let with = read_from(plist("x", Path::new("/a"), Some(OsStr::new("/tmp/h"))));
    assert_eq!(
        with["EnvironmentVariables"].as_dictionary().expect("env")["SIGIL_HOME"].as_string(),
        Some("/tmp/h")
    );
    assert!(!read_from(plist("x", Path::new("/a"), None)).contains_key("EnvironmentVariables"));
}

#[test]
fn a_relative_sigil_home_is_written_to_the_job_as_an_absolute_one() {
    let agents = tempdir().expect("temp dir");
    install(agents.path(), &bundle("/Apps/Sigil Notes.app"), Some(OsStr::new("lane/home")), None)
        .expect("install");

    let job = read(&agents.path().join(format!("{BUNDLE_ID}.plist")));
    let home = job["EnvironmentVariables"].as_dictionary().expect("env")["SIGIL_HOME"]
        .as_string()
        .expect("string");
    let expected = std::env::current_dir().expect("a working directory").join("lane/home");
    assert_eq!(Path::new(home), expected);
}

fn read_from(bytes: Vec<u8>) -> plist::Dictionary {
    Value::from_reader(std::io::Cursor::new(bytes))
        .expect("a plist")
        .into_dictionary()
        .expect("a dictionary")
}

#[test]
fn install_twice_is_one_job() {
    let agents = tempdir().expect("temp dir");
    let launchd = Fake::default();
    let app = bundle("/Applications/Sigil Notes.app");

    let first = install(agents.path(), &app, None, Some(&launchd)).expect("first");
    let second = install(agents.path(), &app, None, Some(&launchd)).expect("second");

    assert_eq!((first, second), (Installed::Written, Installed::Unchanged));
    assert_eq!(launchd.bootstraps.borrow().as_slice(), [BUNDLE_ID]);
    assert!(launchd.bootouts.borrow().is_empty());
    assert_eq!(std::fs::read_dir(agents.path()).expect("dir").count(), 1);
}

#[test]
fn a_moved_bundle_replaces_the_job_instead_of_adding_one() {
    let agents = tempdir().expect("temp dir");
    let launchd = Fake::default();
    install(agents.path(), &bundle("/Old/Sigil Notes.app"), None, Some(&launchd)).expect("old");
    let moved = install(agents.path(), &bundle("/New/Sigil Notes.app"), None, Some(&launchd)).expect("new");

    assert_eq!(moved, Installed::Replaced);
    assert_eq!(launchd.bootouts.borrow().as_slice(), [BUNDLE_ID]);
    assert_eq!(launchd.loaded.borrow().len(), 1);
    let job = read(&agents.path().join(format!("{BUNDLE_ID}.plist")));
    assert!(job["ProgramArguments"].as_array().expect("arguments")[0]
        .as_string()
        .expect("path")
        .starts_with("/New/"));
}

#[test]
fn an_unloaded_but_current_plist_is_bootstrapped_again() {
    let agents = tempdir().expect("temp dir");
    let app = bundle("/A/Sigil Notes.app");
    install(agents.path(), &app, None, None).expect("written, never loaded");
    let launchd = Fake::default();
    install(agents.path(), &app, None, Some(&launchd)).expect("load");
    assert_eq!(launchd.bootstraps.borrow().as_slice(), [BUNDLE_ID]);
}

#[test]
fn without_launchd_only_the_file_is_written() {
    use std::os::unix::fs::PermissionsExt;
    let agents = tempdir().expect("temp dir");
    let nested = agents.path().join("Library/LaunchAgents");
    std::fs::create_dir_all(&nested).expect("dir");
    let stale = nested.join(format!(".{BUNDLE_ID}.plist.99999999-0.tmp"));
    std::fs::write(&stale, b"partial").expect("stale temp");
    install(&nested, &bundle("/A/Sigil Notes.app"), None, None).expect("install");
    let plist_path = nested.join(format!("{BUNDLE_ID}.plist"));
    assert!(plist_path.is_file());
    let mode = std::fs::metadata(&plist_path)
        .expect("meta")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o644);
    assert!(!stale.exists(), "stale temp from dead writer is swept");
}

#[test]
fn uninstall_takes_the_app_and_its_hook_jobs_and_leaves_lane_bundles_and_others() {
    let agents = tempdir().expect("temp dir");
    let launchd = Fake::default();
    let mine = [
        BUNDLE_ID.to_owned(),
        format!("{BUNDLE_ID}.hook.morning-standup"),
        format!("{BUNDLE_ID}.hook.0f1e2d3c.morning-standup"),
    ];
    let theirs = [format!("{BUNDLE_ID}.swarm1"), "com.example.other".to_owned()];
    for label in mine.iter().chain(&theirs) {
        std::fs::write(agents.path().join(format!("{label}.plist")), "x").expect("write");
        launchd.loaded.borrow_mut().insert(label.clone());
    }

    let removed = uninstall(agents.path(), BUNDLE_ID, Some(&launchd)).expect("uninstall");

    let mut sorted = mine.to_vec();
    sorted.sort();
    assert_eq!(removed, sorted);
    let left: BTreeSet<_> = launchd.loaded.borrow().iter().cloned().collect();
    assert_eq!(left, theirs.iter().cloned().collect());
    for label in &theirs {
        assert!(agents.path().join(format!("{label}.plist")).is_file(), "{label}");
    }
    assert_eq!(std::fs::read_dir(agents.path()).expect("dir").count(), 2);
}

#[test]
fn uninstall_twice_and_with_nothing_installed_succeeds() {
    let agents = tempdir().expect("temp dir");
    let launchd = Fake::default();
    install(agents.path(), &bundle("/A/Sigil Notes.app"), None, Some(&launchd)).expect("install");
    assert_eq!(uninstall(agents.path(), BUNDLE_ID, Some(&launchd)).expect("first"), [BUNDLE_ID]);
    assert!(uninstall(agents.path(), BUNDLE_ID, Some(&launchd)).expect("second").is_empty());
    assert!(uninstall(&agents.path().join("missing"), BUNDLE_ID, None).expect("no dir").is_empty());
}

#[test]
fn a_job_loaded_without_a_plist_is_still_booted_out() {
    let agents = tempdir().expect("temp dir");
    let launchd = Fake::default();
    launchd.loaded.borrow_mut().insert(BUNDLE_ID.into());
    uninstall(agents.path(), BUNDLE_ID, Some(&launchd)).expect("uninstall");
    assert!(launchd.loaded.borrow().is_empty());
}

#[test]
fn owns_means_the_id_or_its_hook_labels() {
    assert!(owns("a.b", "a.b"));
    assert!(owns("a.b", "a.b.hook.x"));
    assert!(owns("a.b", "a.b.hook.0f1e2d3c.x"));
    assert!(!owns("a.b", "a.b.swarm1"));
    assert!(!owns("a.b", "a.bc"));
    assert!(!owns("a.b", "a.b.hook"));
}

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    path
}

#[test]
fn a_launchctl_that_hangs_is_killed_and_reported() {
    let dir = tempdir().expect("temp dir");
    let hung = System::with(
        script(dir.path(), "hangs", "exec sleep 30"),
        "gui/501".into(),
        Duration::from_millis(300),
    );
    let began = Instant::now();

    let bootstrap = hung.bootstrap(Path::new("/x/a.plist"));
    let loaded = hung.loaded("a");

    let error = bootstrap.unwrap_err();
    assert!(error.contains("did not finish") && error.contains("stopped"), "{error}");
    assert!(!loaded, "a launchctl that never answers has not loaded the job");
    assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
}

#[test]
fn a_launchctl_that_answers_keeps_its_exit_status_and_stderr() {
    let dir = tempdir().expect("temp dir");
    let failing = System::with(
        script(dir.path(), "fails", "echo boom >&2; exit 5"),
        "gui/501".into(),
        Duration::from_secs(5),
    );
    let working = System::with(script(dir.path(), "works", "exit 0"), "gui/501".into(), Duration::from_secs(5));

    let error = failing.bootout("a").unwrap_err();

    assert!(error.contains("boom"), "{error}");
    assert!(!failing.loaded("a"));
    assert!(working.loaded("a") && working.bootout("a").is_ok());
}
