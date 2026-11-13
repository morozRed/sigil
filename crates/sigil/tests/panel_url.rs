use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

fn run(dir: &Path, events: &str) -> Output {
    let script = dir.join("links.json");
    let events = format!(
        r#"{{"displays": [{{"id": 1, "frame": [0, 0, 1280, 800], "scale": 2, "primary": true}}], "events": [{events}]}}"#
    );
    fs::write(&script, events).expect("script");
    Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_HOME", dir.join("home"))
        .env_remove("SIGIL_PERF")
        .args(["panel", "--script"])
        .arg(&script)
        .output()
        .expect("sigil starts")
}

fn placed(out: &Output) -> usize {
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|line| line.starts_with("rune-placed"))
        .count()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn a_summon_link_places_the_panel_once_and_a_second_link_does_not_toggle_it() {
    let dir = scratch("panel-url-summon");
    let out = run(
        &dir,
        r#"{"t": 0.3, "open_url": "sigil://summon"},
           {"t": 0.5, "focus": true},
           {"t": 0.7, "open_url": "sigil://summon"},
           {"t": 0.9, "open_url": "sigil://summon"},
           {"t": 1.2, "type": "mark", "name": "end"}"#,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(placed(&out), 1, "{}", String::from_utf8_lossy(&out.stdout));
}

#[test]
fn a_bad_link_is_logged_with_its_reason_and_changes_nothing() {
    let dir = scratch("panel-url-bad");
    let out = run(
        &dir,
        r#"{"t": 0.3, "open_url": "sigil://open?note=../../etc/passwd"},
           {"t": 0.5, "open_url": "sigil://elsewhere"},
           {"t": 0.9, "type": "mark", "name": "end"}"#,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(placed(&out), 0, "a rejected link must not summon the panel");
    let log = stderr(&out);
    assert!(
        log.contains("../../etc/passwd") && log.contains("not a ULID"),
        "{log}"
    );
    assert!(log.contains("elsewhere"), "{log}");
}

#[test]
fn an_oversized_link_is_logged_once_and_clipped_with_its_size() {
    let dir = scratch("panel-url-oversized");
    let huge = format!("sigil://open?note={}", "A".repeat(100_000));
    let out = run(
        &dir,
        &format!(
            r#"{{"t": 0.3, "open_url": "{huge}"}},
               {{"t": 0.9, "type": "mark", "name": "end"}}"#
        ),
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let log = stderr(&out);
    let ignored: Vec<&str> = log.lines().filter(|l| l.contains("ignored link")).collect();
    assert_eq!(ignored.len(), 1, "{log}");
    assert!(ignored[0].len() < 500, "{} bytes logged", ignored[0].len());
    assert!(ignored[0].contains("100018 bytes"), "{}", ignored[0]);
}
