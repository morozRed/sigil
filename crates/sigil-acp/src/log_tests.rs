use std::collections::BTreeMap;
use std::os::unix::fs::symlink;

use sigil_core::config::PermissionPolicy;

use super::open_log;
use crate::Launch;

fn launch() -> Launch {
    Launch {
        agent: "fake".parse().unwrap(),
        command: "/bin/fake".into(),
        args: Vec::new(),
        env: BTreeMap::new(),
        policy: PermissionPolicy::NotesAndCwd,
    }
}

#[test]
fn a_log_the_user_cannot_chmod_is_appended_to_with_a_warning_that_names_it() {
    // Root may chmod anything, so there is nothing to warn about.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("agent-fake.log");
    // Writable by everyone and owned by root, as a log someone else made would be.
    symlink("/dev/null", &log).unwrap();

    let (_file, warning) = open_log(&log, &launch()).expect("the log still opens");

    let warning = warning.expect("a warning");
    assert!(warning.contains(log.to_str().unwrap()), "{warning}");
}

#[test]
fn a_log_the_user_owns_opens_without_a_warning() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("logs").join("agent-fake.log");

    let (_file, warning) = open_log(&log, &launch()).unwrap();

    assert_eq!(warning, None);
}
