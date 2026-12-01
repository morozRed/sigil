use std::path::Path;
use std::process::{Command, Output};

fn sigil(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sigil"))
        .args(args)
        .env("SIGIL_HOME", home)
        .env("HOME", home)
        .env("SIGIL_LOGIN_PATH", "off")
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

fn fails(home: &Path, args: &[&str], code: i32) -> String {
    let out = sigil(home, args);
    assert_eq!(out.status.code(), Some(code), "sigil {args:?}");
    String::from_utf8(out.stderr).unwrap()
}

/// A home whose config.yaml exists, as it does after the first run.
fn home() -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    let default = sigil_core::config::DEFAULT_FILE;
    std::fs::write(home.path().join("config.yaml"), default).unwrap();
    home
}

fn comments(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|l| l.trim_start().starts_with('#'))
        .map(str::to_owned)
        .collect()
}

#[test]
fn list_on_a_fresh_home_shows_the_defaults() {
    let home = tempfile::tempdir().unwrap();
    let out = ok(home.path(), &["config", "list"]);
    assert!(out.lines().any(|l| l.starts_with("hotkey")), "{out}");
    let notes = out.lines().find(|l| l.starts_with("notes_dir")).unwrap();
    assert!(notes.ends_with('-'), "{notes}");
    assert_eq!(out.lines().count(), 7);
    let json = ok(home.path(), &["config", "list", "--json"]);
    assert!(json.contains("\"notes_dir\": null"), "{json}");
    assert!(json.contains("\"summary.refresh_minutes\": 10"), "{json}");
    assert!(json.contains("\"summary.model\": null"), "{json}");
}

#[test]
fn set_then_get_round_trips_each_kind_and_keeps_comments() {
    let home = home();
    let file = home.path().join("config.yaml");
    let before = comments(&file);
    for (key, value) in [
        ("hotkey", "cmd+shift+k"),
        ("notes_dir", "~/Elsewhere"),
        ("summary.refresh_minutes", "45"),
        ("summary.timeout_seconds", "90"),
        ("summary.model", "haiku"),
        ("summary.effort", "high"),
    ] {
        let line = ok(home.path(), &["config", "set", key, value]);
        assert_eq!(
            line.trim(),
            format!(
                "{key} = {}",
                ok(home.path(), &["config", "get", key]).trim()
            )
        );
        assert_eq!(ok(home.path(), &["config", "get", key]).trim(), value);
    }
    assert_eq!(comments(&file), before);
}

#[test]
fn set_notes_dir_says_it_needs_a_restart_and_unset_clears_it() {
    let home = home();
    let out = sigil(home.path(), &["config", "set", "notes_dir", "~/Elsewhere"]);
    assert!(String::from_utf8_lossy(&out.stderr).contains("restart"));
    ok(home.path(), &["config", "unset", "notes_dir"]);
    assert_eq!(ok(home.path(), &["config", "get", "notes_dir"]), "\n");
}

#[test]
fn a_bad_value_exits_1_and_leaves_the_file_byte_identical() {
    let home = home();
    let file = home.path().join("config.yaml");
    let before = std::fs::read(&file).unwrap();
    let err = fails(
        home.path(),
        &["config", "set", "summary.refresh_minutes", "soon"],
        1,
    );
    assert!(err.starts_with("sigil config: "), "{err}");
    fails(home.path(), &["config", "unset", "hotkey"], 1);
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn an_unknown_key_exits_2_and_lists_the_keys() {
    let home = home();
    let err = fails(home.path(), &["config", "get", "colour"], 2);
    assert!(err.contains("summary.agent"), "{err}");
}

#[test]
fn naming_a_summary_agent_needs_yes() {
    let home = home();
    let file = home.path().join("config.yaml");
    let before = std::fs::read(&file).unwrap();
    let err = fails(
        home.path(),
        &["config", "set", "summary.agent", "claude"],
        1,
    );
    assert!(err.contains("--yes") && err.contains("provider"), "{err}");
    assert_eq!(std::fs::read(&file).unwrap(), before);
    ok(
        home.path(),
        &["config", "set", "summary.agent", "claude", "--yes"],
    );
    assert_eq!(
        ok(home.path(), &["config", "get", "summary.agent"]).trim(),
        "claude"
    );
}

#[test]
fn a_hotkey_that_is_not_a_chord_is_refused() {
    let home = home();
    let file = home.path().join("config.yaml");
    let before = std::fs::read(&file).unwrap();
    let err = fails(home.path(), &["config", "set", "hotkey", "notachord"], 1);
    assert!(err.contains("chord"), "{err}");
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn path_prints_the_config_file() {
    let home = tempfile::tempdir().unwrap();
    let out = ok(home.path(), &["config", "path"]);
    assert!(out.trim().ends_with("config.yaml"));
    assert!(out.starts_with(home.path().to_str().unwrap()));
}

#[test]
fn agents_add_list_policy_and_remove() {
    let home = home();
    let out = sigil(
        home.path(),
        &[
            "agents",
            "add",
            "mine",
            "/bin/sh",
            "-c",
            "true",
            "--env",
            "API_KEY=x",
        ],
    );
    // Options after the command belong to it, so --env here is an argument to /bin/sh.
    assert!(out.status.success());
    ok(
        home.path(),
        &[
            "agents",
            "add",
            "other",
            "--env",
            "MY_TOKEN=x",
            "--secret",
            "OPENAI_API_KEY=svc/acct",
            "--policy",
            "notes_only",
            "/bin/sh",
        ],
    );
    let list = ok(home.path(), &["agents", "list"]);
    assert!(
        list.contains("mine  /bin/sh -c true --env API_KEY=x"),
        "{list}"
    );
    assert!(
        list.contains("other")
            && list.contains("policy notes_only")
            && list.contains("keychain OPENAI_API_KEY"),
        "{list}"
    );
    let reminder = ok(
        home.path(),
        &["agents", "add", "third", "--env", "A_SECRET=1", "/bin/sh"],
    );
    assert!(reminder.contains("Keychain"), "{reminder}");
    fails(home.path(), &["agents", "add", "mine", "/bin/sh"], 1);

    ok(home.path(), &["agents", "policy", "mine", "notes_only"]);
    assert!(
        ok(home.path(), &["agents", "list"])
            .contains("mine  /bin/sh -c true --env API_KEY=x  policy notes_only")
    );

    ok(
        home.path(),
        &["config", "set", "summary.agent", "mine", "--yes"],
    );
    fails(home.path(), &["agents", "remove", "mine"], 1);
    ok(home.path(), &["config", "unset", "summary.agent"]);
    ok(home.path(), &["agents", "remove", "mine"]);
    assert!(!ok(home.path(), &["agents", "list"]).contains("mine"));
}

#[test]
fn the_built_in_claude_is_listed_and_picked_without_an_agents_entry() {
    let home = home();
    let list = ok(home.path(), &["agents", "list"]);
    let claude = list.lines().find(|l| l.starts_with("claude")).expect(&list);
    assert!(claude.starts_with("claude  built in  "), "{claude}");
    // The command is `npx`, so the status depends on this machine: either found or not.
    assert!(
        claude.contains("not tried yet") || claude.contains("not found: "),
        "{claude}"
    );

    ok(
        home.path(),
        &["config", "set", "summary.agent", "claude", "--yes"],
    );
    assert_eq!(
        ok(home.path(), &["config", "get", "summary.agent"]).trim(),
        "claude"
    );
    let said = fails(
        home.path(),
        &["config", "set", "summary.agent", "nope", "--yes"],
        1,
    );
    assert!(said.contains("Known agents: claude"), "{said}");
}

#[test]
fn adding_a_command_that_is_not_there_warns_but_succeeds() {
    let home = home();
    let out = sigil(
        home.path(),
        &["agents", "add", "ghost", "/nonexistent/agent"],
    );
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not an executable"));
}

#[test]
fn adding_a_command_found_on_env_path_does_not_warn() {
    use std::os::unix::fs::PermissionsExt;
    let home = home();
    let bin = home.path().join("custom-bin");
    std::fs::create_dir_all(&bin).unwrap();
    let exe = bin.join("my-custom-acp");
    std::fs::write(&exe, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();

    let path_arg = format!("PATH={}", bin.display());
    let out = sigil(
        home.path(),
        &[
            "agents",
            "add",
            "custom",
            "--env",
            &path_arg,
            "my-custom-acp",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !String::from_utf8_lossy(&out.stderr).contains("not an executable"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn set_hotkey_rejects_bare_keys_without_a_modifier() {
    let home = home();
    let file = home.path().join("config.yaml");
    let before = std::fs::read(&file).unwrap();
    let err = fails(home.path(), &["config", "set", "hotkey", "k"], 1);
    assert!(err.starts_with("sigil config: "), "{err}");
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn failed_agents_add_does_not_claim_plain_text_secret_was_saved() {
    let home = home();
    ok(home.path(), &["agents", "add", "bot", "/bin/echo"]);
    let out = sigil(
        home.path(),
        &[
            "agents",
            "add",
            "bot",
            "/nonexistent/bot",
            "--env",
            "API_KEY=secret",
        ],
    );
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stdout).is_empty(),
        "stdout: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        !String::from_utf8_lossy(&out.stderr).contains("saved anyway"),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}
