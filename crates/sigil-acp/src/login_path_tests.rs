use std::cell::Cell;
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

use super::{Cache, REPROBE_AFTER, extract, on_miss, probe};

#[test]
fn the_path_is_read_between_sentinels_past_rc_file_noise() {
    let said = "Welcome back\n__SIGIL_PATH__/a/bin:/b/bin__SIGIL_PATH__\nbye\n";
    assert_eq!(extract(said), Some(OsString::from("/a/bin:/b/bin")));
    assert_eq!(extract("no sentinels"), None);
    assert_eq!(extract("__SIGIL_PATH__half"), None);
    assert_eq!(extract("__SIGIL_PATH____SIGIL_PATH__"), None);
}

#[test]
fn the_probe_runs_once_and_a_miss_asks_again_only_after_a_minute() {
    let runs = Cell::new(0);
    let probe = || {
        runs.set(runs.get() + 1);
        Some(OsString::from(format!("/run{}", runs.get())))
    };
    let mut cache = Cache::default();
    let start = Instant::now();
    assert_eq!(cache.get(start, probe), Some("/run1".into()));
    assert_eq!(
        cache.get(start + Duration::from_secs(5), probe),
        Some("/run1".into())
    );
    assert_eq!(runs.get(), 1);
    let later = start + REPROBE_AFTER;
    assert_eq!(cache.get(later, probe), Some("/run2".into()));
    assert_eq!(runs.get(), 2);
}

#[test]
fn a_failed_probe_is_remembered_for_the_same_minute() {
    let runs = Cell::new(0);
    let probe = || {
        runs.set(runs.get() + 1);
        None
    };
    let mut cache = Cache::default();
    let start = Instant::now();
    assert_eq!(cache.get(start, probe), None);
    assert_eq!(cache.get(start + Duration::from_secs(1), probe), None);
    assert_eq!(runs.get(), 1);
}

#[test]
fn unit_tests_never_start_the_real_login_shell() {
    assert_eq!(on_miss(), None);
}

fn script(dir: &std::path::Path, body: &str) -> std::path::PathBuf {
    let path = dir.join("shell");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn the_probe_runs_a_login_shell_on_empty_stdin_and_kills_a_hung_one() {
    let dir = tempfile::tempdir().unwrap();
    // A stand-in for the user's shell. `cat` would hang if stdin were a terminal or a pipe.
    let good = script(
        dir.path(),
        r#"[ "$1 $2 $3" = "-l -i -c" ] || exit 1
cat > /dev/null
echo "banner from .zshrc"
eval "$4"
echo trailing"#,
    );
    let path = probe(good.as_os_str(), Duration::from_secs(5)).expect("a path");
    assert_eq!(path, std::env::var_os("PATH").expect("PATH"));

    let hung = script(dir.path(), "sleep 30");
    let started = Instant::now();
    assert_eq!(probe(hung.as_os_str(), Duration::from_millis(300)), None);
    assert!(started.elapsed() < Duration::from_secs(5));

    assert_eq!(
        probe("/nonexistent/shell".as_ref(), Duration::from_secs(1)),
        None
    );
}
