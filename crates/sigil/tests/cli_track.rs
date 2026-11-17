use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};

/// Every run gets a temp HOME and no CLAUDE_CONFIG_DIR, so nothing reaches the real ~/.claude or ~/.codex.
fn sigil(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sigil"))
        .args(args)
        .env("SIGIL_HOME", home.join(".sigil"))
        .env("HOME", home)
        .env_remove("CLAUDE_CONFIG_DIR")
        .output()
        .unwrap()
}

fn ok(home: &Path, args: &[&str]) -> String {
    let out = sigil(home, args);
    assert!(
        out.status.success(),
        "sigil {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn binary() -> String {
    std::fs::canonicalize(env!("CARGO_BIN_EXE_sigil"))
        .unwrap()
        .display()
        .to_string()
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

const EVENTS: [&str; 6] = [
    "UserPromptSubmit",
    "PermissionRequest",
    "PostToolUse",
    "PostToolUseFailure",
    "Stop",
    "SessionEnd",
];

#[test]
fn installing_into_an_empty_home_writes_all_six_events_with_the_binary_path() {
    let home = tempfile::tempdir().unwrap();
    ok(home.path(), &["agents", "track", "install", "claude-code"]);
    let file = home.path().join(".claude/settings.json");
    let hooks = read(&file)["hooks"].clone();
    for event in EVENTS {
        let command = hooks[event][0]["hooks"][0]["command"].as_str().unwrap();
        assert_eq!(
            command,
            format!("{} ingest claude-code", binary()),
            "{event}"
        );
    }
    assert_eq!(hooks.as_object().unwrap().len(), 6);
    let status = ok(home.path(), &["agents", "track", "status", "claude-code"]);
    assert!(
        status.contains("Installed") && status.contains("settings.json"),
        "{status}"
    );
}

#[test]
fn installing_needs_a_tool() {
    let home = tempfile::tempdir().unwrap();
    assert_eq!(
        sigil(home.path(), &["agents", "track", "install"])
            .status
            .code(),
        Some(2)
    );
    assert!(!home.path().join(".claude").exists());
}

#[test]
fn an_existing_file_keeps_its_keys_and_hooks_and_gets_a_backup() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join(".claude");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let original = json!({
        "model": "opus",
        "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "echo mine" }] }] },
    });
    std::fs::write(&file, original.to_string()).unwrap();
    let out = ok(home.path(), &["agents", "track", "install", "claude-code"]);
    assert!(out.contains("sigil-backup"), "{out}");
    let backup = dir.join("settings.json.sigil-backup");
    assert_eq!(read(&backup), original);
    let now = read(&file);
    assert_eq!(now["model"], "opus");
    let stop = now["hooks"]["Stop"].as_array().unwrap();
    assert_eq!(stop[0]["hooks"][0]["command"], "echo mine");
    assert_eq!(stop.len(), 2);

    ok(
        home.path(),
        &["agents", "track", "uninstall", "claude-code"],
    );
    assert_eq!(read(&file), original);
    let status = ok(home.path(), &["agents", "track", "status", "claude-code"]);
    assert!(status.contains("Not installed"), "{status}");
}

#[test]
fn a_settings_override_edits_that_file_and_leaves_the_default_alone() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("elsewhere.json");
    let path = file.to_str().unwrap();
    ok(
        home.path(),
        &[
            "agents",
            "track",
            "install",
            "claude-code",
            "--settings",
            path,
        ],
    );
    assert!(file.exists());
    assert!(!home.path().join(".claude").exists());
    let status = ok(
        home.path(),
        &[
            "agents",
            "track",
            "status",
            "claude-code",
            "--settings",
            path,
        ],
    );
    assert!(status.contains("Installed"), "{status}");
    ok(
        home.path(),
        &[
            "agents",
            "track",
            "uninstall",
            "claude-code",
            "--settings",
            path,
        ],
    );
    assert!(read(&file).get("hooks").is_none());
}

#[test]
fn another_binary_is_reported_and_install_repairs_it() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("s.json");
    let path = file.to_str().unwrap();
    ok(
        home.path(),
        &[
            "agents",
            "track",
            "install",
            "claude-code",
            "--settings",
            path,
            "--sigil",
            "/bin/sh",
        ],
    );
    let status = ok(
        home.path(),
        &[
            "agents",
            "track",
            "status",
            "claude-code",
            "--settings",
            path,
        ],
    );
    assert!(status.contains("another binary"), "{status}");
    ok(
        home.path(),
        &[
            "agents",
            "track",
            "install",
            "claude-code",
            "--settings",
            path,
        ],
    );
    assert!(
        ok(
            home.path(),
            &[
                "agents",
                "track",
                "status",
                "claude-code",
                "--settings",
                path
            ]
        )
        .contains("Installed")
    );
}

#[test]
fn an_unreadable_file_is_refused_and_untouched() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("s.json");
    std::fs::write(&file, "{ not json").unwrap();
    let out = sigil(
        home.path(),
        &[
            "agents",
            "track",
            "install",
            "claude-code",
            "--settings",
            file.to_str().unwrap(),
        ],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).starts_with("sigil agents: "));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json");
}

#[test]
fn codex_status_names_the_missing_hooks_flag_and_the_trust_screen() {
    let home = tempfile::tempdir().unwrap();
    let out = ok(home.path(), &["agents", "track", "install", "codex"]);
    assert!(home.path().join(".codex/hooks.json").exists());
    assert!(out.contains("hooks = true is not set"), "{out}");
    let status = ok(home.path(), &["agents", "track", "status", "codex"]);
    assert!(
        status.contains("Installed") && status.contains("/hooks"),
        "{status}"
    );
    std::fs::write(
        home.path().join(".codex/config.toml"),
        "[features]\nhooks = true\n",
    )
    .unwrap();
    let status = ok(home.path(), &["agents", "track", "status", "codex"]);
    assert!(status.contains("hooks = true is set"), "{status}");
}

#[test]
fn status_without_a_tool_reports_both() {
    let home = tempfile::tempdir().unwrap();
    let out = ok(home.path(), &["agents", "track", "status"]);
    assert!(
        out.contains("claude-code") && out.contains("codex") && out.contains("Not installed"),
        "{out}"
    );
    assert!(!home.path().join(".claude").exists() && !home.path().join(".codex").exists());
}
