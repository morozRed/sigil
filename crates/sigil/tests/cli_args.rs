use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn sigil(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sigil"))
        .args(args)
        .output()
        .expect("sigil starts")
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
        serde_json::json!([0.0, 0.0, 720.0, 48.0])
    );
    assert_eq!(element("plate")["fill"], "#1b1b1bff");
    assert_eq!(element("label")["text"], "What just happened?");
    assert_eq!(element("label")["color"], "#5f5f5fff");
    assert_eq!(element("label")["rect"][0], 54.0);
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
fn version_names_the_pinned_rune_rev() {
    let lock =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"))
            .expect("Cargo.lock");
    let rune = lock
        .split("[[package]]")
        .find(|p| p.contains("\nname = \"rune\"\n"))
        .expect("rune in Cargo.lock");
    let source = rune
        .lines()
        .find_map(|l| l.strip_prefix("source = \""))
        .expect("rune has a source");
    let rev = source
        .strip_prefix("git+https://github.com/anomalyco/rune?rev=")
        .expect("rune pinned by rev to anomalyco/rune");
    let (rev, _) = rev.split_once('#').expect("a resolved commit");
    assert_eq!(rev.len(), 40, "a full SHA, not a branch: {rev}");

    let want = format!("sigil {} (rune {})\n", env!("CARGO_PKG_VERSION"), &rev[..8]);
    for args in [&["--version"][..], &["version"]] {
        let out = sigil(args);
        assert!(out.status.success());
        assert_eq!(stdout(&out), want, "sigil {args:?}");
    }
}
