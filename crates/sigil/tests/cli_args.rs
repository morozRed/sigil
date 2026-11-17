use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

fn sigil(args: &[&str]) -> Output {
    sigil_in(args, &scratch("home"))
}

fn sigil_in(args: &[&str], home: &Path) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_HOME", home)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("sigil starts");
    let deadline = Instant::now() + Duration::from_secs(30);
    while child.try_wait().expect("sigil can be waited on").is_none() {
        if Instant::now() > deadline {
            child.kill().ok();
            panic!("sigil {args:?} still running after 30 s");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().expect("sigil output")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn scratch(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

#[test]
fn rune_args_pass_through_after_panel() {
    let listed = sigil(&["panel", "--list-windows"]);
    assert!(listed.status.success(), "{}", stderr(&listed));
    assert_eq!(stdout(&listed), "panel\n");

    let malformed = sigil(&["panel", "--scale", "nope"]);
    assert_eq!(malformed.status.code(), Some(2));
    assert!(
        stderr(&malformed).contains("--scale is a number above 0"),
        "Rune, not clap, rejects it: {}",
        stderr(&malformed)
    );

    let path = scratch("panel-tree.json");
    if let Err(error) = std::fs::remove_file(&path) {
        assert_eq!(
            error.kind(),
            ErrorKind::NotFound,
            "clears the last run's tree: {error}"
        );
    }
    let drawn = sigil(&["panel", "--tree", path.to_str().expect("a UTF-8 path")]);
    assert!(drawn.status.success(), "{}", stderr(&drawn));
    let tree: Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("--tree wrote"))
        .expect("tree JSON");
    let element = |key: &str| {
        tree["elements"]
            .as_array()
            .and_then(|all| all.iter().find(|e| e["key"] == key))
            .cloned()
            .unwrap_or_else(|| panic!("no {key}"))
    };
    assert_eq!(
        element("plate")["rect"],
        serde_json::json!([0.0, 0.0, 720.0, 258.0])
    );
    assert_eq!(element("field-row")["fill"], "#1b1b1bff");
    assert_eq!(element("field")["text"], "");
    assert_eq!(element("field")["color"], "#f2f2f2ff");
    assert_eq!(element("field")["rect"][0], 54.0);
    assert_eq!(element("hint")["text"], "↵ save");
    assert_eq!(element("hint")["color"], "#5f5f5fff");
}

#[test]
fn unknown_subcommand_exits_2() {
    let out = sigil(&["bogus"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stdout(&out).is_empty());
    assert!(
        stderr(&out).contains("unrecognized subcommand 'bogus'"),
        "{}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("Usage: sigil <COMMAND>"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn no_subcommand_runs_the_panel_like_sigil_panel() {
    let home = scratch("home-bad-config");
    std::fs::create_dir_all(&home).expect("home");
    std::fs::write(home.join("config.yaml"), "hotkey: [unclosed\n").expect("config");

    let bare = sigil_in(&[], &home);
    let explicit = sigil_in(&["panel"], &home);
    assert_eq!(explicit.status.code(), Some(1), "{}", stderr(&explicit));
    assert_eq!(bare.status.code(), Some(1), "{}", stderr(&bare));
    assert_eq!(stderr(&bare), stderr(&explicit));
    assert!(stderr(&bare).contains("sigil panel:"), "{}", stderr(&bare));
}

#[test]
fn unknown_panel_flag_exits_2_without_opening_a_panel() {
    let out = sigil(&["panel", "--snp", "plate.png"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("--snp"),
        "names the stray flag: {}",
        stderr(&out)
    );
}

#[test]
fn version_names_the_pinned_rune_rev() {
    let lock =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"))
            .expect("Cargo.lock");
    let pinned = |name: &str| {
        let package = lock
            .split("[[package]]")
            .find(|p| p.contains(&format!("\nname = \"{name}\"\n")))
            .unwrap_or_else(|| panic!("{name} in Cargo.lock"));
        let source = package
            .lines()
            .find_map(|l| l.strip_prefix("source = \""))
            .unwrap_or_else(|| panic!("{name} has a source"));
        let (rev, resolved) = source
            .strip_prefix("git+https://github.com/anomalyco/rune?rev=")
            .unwrap_or_else(|| panic!("{name} pinned by rev to anomalyco/rune"))
            .trim_end_matches('"')
            .split_once('#')
            .unwrap_or_else(|| panic!("{name} has a resolved commit"));
        assert_eq!(rev, resolved, "{name} resolves to its pinned rev");
        assert_eq!(rev.len(), 40, "{name} pins a full SHA, not a branch: {rev}");
        rev
    };
    let rev = pinned("rune");
    for name in ["rune-kit", "rune-mac"] {
        assert_eq!(pinned(name), rev, "{name} shares rune's rev");
    }

    let want = format!("sigil {} (rune {})\n", env!("CARGO_PKG_VERSION"), &rev[..8]);
    for args in [&["--version"][..], &["version"]] {
        let out = sigil(args);
        assert!(out.status.success());
        assert_eq!(stdout(&out), want, "sigil {args:?}");
    }
}
