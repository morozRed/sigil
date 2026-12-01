use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use sigil_core::AgentTool;

use super::*;

const DOC: &str = include_str!("../../../docs/agent-hooks.md");
const BOTH: [AgentTool; 2] = [AgentTool::ClaudeCode, AgentTool::Codex];

fn sigil() -> &'static Path {
    Path::new("/opt/sigil/bin/sigil")
}

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).expect("valid JSON")
}

fn doc_snippet(tool: AgentTool, path: &str) -> Value {
    let needle = format!("ingest {}", tool.as_str());
    let block = DOC
        .split("```json\n")
        .skip(1)
        .map(|rest| rest.split("```").next().expect("a closing fence"))
        .find(|block| block.contains(&needle))
        .expect("the doc has a snippet for the tool");
    json_of(&block.replace("/ABSOLUTE/PATH/sigil", path))
}

fn installed(tool: AgentTool) -> String {
    install(tool, None, sigil()).expect("installs")
}

#[test]
fn installing_on_a_missing_file_writes_the_snippet_from_the_doc() {
    for tool in BOTH {
        let text = installed(tool);
        assert_eq!(json_of(&text), doc_snippet(tool, "/opt/sigil/bin/sigil"));
        assert!(text.ends_with("}\n"));
        assert!(text.contains("\n  \"hooks\""), "two-space indent");
    }
}

#[test]
fn the_event_tables_match_the_doc() {
    for tool in BOTH {
        let snippet = doc_snippet(tool, "x");
        let doc: Vec<(&str, u64)> = snippet["hooks"]
            .as_object()
            .expect("hooks object")
            .iter()
            .map(|(name, groups)| {
                (
                    name.as_str(),
                    groups[0]["hooks"][0]["timeout"].as_u64().expect("timeout"),
                )
            })
            .collect();
        let table: Vec<_> = events(tool).iter().map(|e| (e.name, e.timeout)).collect();
        assert_eq!(table, doc);
    }
}

#[test]
fn a_blank_file_is_treated_as_an_empty_object() {
    assert_eq!(
        install(AgentTool::Codex, Some("  \n"), sigil()).expect("installs"),
        installed(AgentTool::Codex)
    );
}

const REALISTIC: &str = r#"{
  "model": "opus",
  "permissions": { "allow": ["Bash(ls:*)"], "deny": [] },
  "hooks": {
    "Stop": [
      { "hooks": [{ "type": "command", "command": "~/bin/notify-done", "timeout": 10 }] }
    ],
    "PreToolUse": [
      { "matcher": "Bash", "hooks": [{ "type": "command", "command": "~/bin/guard" }] }
    ],
    "PostToolUse": [
      { "matcher": "Edit|Write", "hooks": [{ "type": "command", "command": "prettier --write" }] }
    ]
  },
  "env": { "FOO": "bar" }
}
"#;

#[test]
fn merging_keeps_unrelated_keys_hooks_and_order() {
    let out = install(AgentTool::ClaudeCode, Some(REALISTIC), sigil()).expect("installs");
    let value = json_of(&out);
    let top: Vec<_> = value.as_object().expect("object").keys().collect();
    assert_eq!(top, ["model", "permissions", "hooks", "env"]);
    assert_eq!(value["permissions"], json_of(REALISTIC)["permissions"]);
    let hooks = value["hooks"].as_object().expect("hooks");
    let names: Vec<_> = hooks.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "Stop",
            "PreToolUse",
            "PostToolUse",
            "UserPromptSubmit",
            "PermissionRequest",
            "PostToolUseFailure",
            "SessionEnd"
        ]
    );
    assert_eq!(
        hooks["PreToolUse"],
        json_of(REALISTIC)["hooks"]["PreToolUse"]
    );
    // The user's entry comes first and ours is appended after it.
    assert_eq!(hooks["Stop"][0]["hooks"][0]["command"], "~/bin/notify-done");
    assert_eq!(
        hooks["Stop"][1]["hooks"][0]["command"],
        "/opt/sigil/bin/sigil ingest claude-code"
    );
    assert_eq!(hooks["PostToolUse"][0]["matcher"], "Edit|Write");
    assert_eq!(hooks["PostToolUse"].as_array().expect("array").len(), 2);
    assert_eq!(
        status(AgentTool::ClaudeCode, Some(&out), sigil()),
        Status::Installed
    );
}

#[test]
fn installing_twice_is_installing_once() {
    for tool in BOTH {
        let once = install(tool, Some(REALISTIC), sigil()).expect("installs");
        let twice = install(tool, Some(&once), sigil()).expect("installs");
        assert_eq!(once, twice);
        let fresh = installed(tool);
        assert_eq!(
            json_of(&install(tool, Some(&fresh), sigil()).expect("installs")),
            json_of(&fresh)
        );
    }
}

#[test]
fn the_two_tools_do_not_touch_each_others_entries() {
    let claude = installed(AgentTool::ClaudeCode);
    let both = install(AgentTool::Codex, Some(&claude), sigil()).expect("installs");
    assert_eq!(
        status(AgentTool::ClaudeCode, Some(&both), sigil()),
        Status::Installed
    );
    let without_codex = uninstall(AgentTool::Codex, &both).expect("uninstalls");
    assert_eq!(json_of(&without_codex), json_of(&claude));
}

#[test]
fn status_reads_every_state() {
    let tool = AgentTool::ClaudeCode;
    assert_eq!(status(tool, None, sigil()), Status::NotInstalled);
    assert_eq!(status(tool, Some("{}"), sigil()), Status::NotInstalled);
    assert_eq!(
        status(tool, Some(REALISTIC), sigil()),
        Status::NotInstalled,
        "a user's own hooks are not ours"
    );
    assert_eq!(
        status(tool, Some(&installed(tool)), sigil()),
        Status::Installed
    );
    assert!(matches!(
        status(tool, Some("{ nope"), sigil()),
        Status::Unreadable(_)
    ));
    assert!(matches!(
        status(tool, Some("[]"), sigil()),
        Status::Unreadable(_)
    ));
    assert!(matches!(
        status(tool, Some(r#"{"hooks": 3}"#), sigil()),
        Status::Unreadable(_)
    ));
    assert!(matches!(
        status(tool, Some(r#"{"hooks": {"Stop": {}}}"#), sigil()),
        Status::Unreadable(_)
    ));
}

#[test]
fn a_different_binary_is_reported_and_repaired() {
    for tool in BOTH {
        let old = install(tool, None, Path::new("/old/build/sigil")).expect("installs");
        assert_eq!(
            status(tool, Some(&old), sigil()),
            Status::OtherBinary {
                command: format!("/old/build/sigil ingest {}", tool.as_str())
            }
        );
        let fixed = install(tool, Some(&old), sigil()).expect("installs");
        assert_eq!(status(tool, Some(&fixed), sigil()), Status::Installed);
        assert_eq!(json_of(&fixed), json_of(&installed(tool)));
    }
}

#[test]
fn repair_rewrites_the_timeout_too_and_keeps_the_entry_in_place() {
    let text = r#"{ "hooks": { "Stop": [
        { "hooks": [{ "type": "command", "command": "mine" }] },
        { "hooks": [{ "type": "command", "command": "/x/sigil ingest codex", "timeout": 60 }] }
    ] } }"#;
    let out = install(AgentTool::Codex, Some(text), sigil()).expect("installs");
    let stop = &json_of(&out)["hooks"]["Stop"];
    assert_eq!(stop.as_array().expect("array").len(), 2);
    assert_eq!(stop[0]["hooks"][0]["command"], "mine");
    assert_eq!(stop[1]["hooks"][0]["timeout"], 5);
    assert_eq!(
        stop[1]["hooks"][0]["command"],
        "/opt/sigil/bin/sigil ingest codex"
    );
}

#[test]
fn a_partial_install_names_the_missing_events() {
    let tool = AgentTool::Codex;
    let mut value = json_of(&installed(tool));
    let hooks = value["hooks"].as_object_mut().expect("hooks");
    hooks.shift_remove("Interrupt");
    hooks.shift_remove("Stop");
    assert_eq!(
        status(tool, Some(&value.to_string()), sigil()),
        Status::Partial {
            missing: vec!["Interrupt", "Stop"]
        }
    );
    let fixed = install(tool, Some(&value.to_string()), sigil()).expect("installs");
    assert_eq!(status(tool, Some(&fixed), sigil()), Status::Installed);
}

#[test]
fn a_path_with_spaces_and_quotes_is_quoted_and_recognised() {
    for raw in [
        "/Users/me/My Apps/sigil",
        "/Users/o'brien/sigil",
        "/tmp/a$b`c\"d;e/sigil",
    ] {
        let path = Path::new(raw);
        let text = install(AgentTool::ClaudeCode, None, path).expect("installs");
        let command = json_of(&text)["hooks"]["Stop"][0]["hooks"][0]["command"]
            .as_str()
            .expect("command")
            .to_owned();
        assert!(command.starts_with('\''), "{command}");
        assert!(command.ends_with(" ingest claude-code"));
        assert_eq!(
            status(AgentTool::ClaudeCode, Some(&text), path),
            Status::Installed
        );
        assert!(matches!(
            status(AgentTool::ClaudeCode, Some(&text), sigil()),
            Status::OtherBinary { .. }
        ));
    }
    assert_eq!(
        shell_quote("/Users/o'brien/sigil"),
        r"'/Users/o'\''brien/sigil'"
    );
}

#[test]
fn a_shell_runs_a_quoted_command_as_written() {
    // The proof that quoting is right is a real shell, which only needs `printf` to echo the argv back.
    let raw = "/tmp/it's a $path;/sigil";
    let script = format!("set -- {}; printf %s \"$1\"", shell_quote(raw));
    let out = std::process::Command::new("sh")
        .args(["-c", &script])
        .output()
        .expect("sh runs");
    assert_eq!(String::from_utf8_lossy(&out.stdout), raw);
}

#[test]
fn hand_quoted_commands_are_still_ours() {
    let text = r#"{ "hooks": { "Stop": [
        { "hooks": [{ "type": "command", "command": "  \"/opt/sigil/bin/sigil\" ingest codex  " }] }
    ] } }"#;
    let tool = AgentTool::Codex;
    assert!(matches!(
        status(tool, Some(text), sigil()),
        Status::Partial { .. }
    ));
    let out = uninstall(tool, text).expect("uninstalls");
    assert_eq!(json_of(&out), json!({}));
}

#[test]
fn uninstall_leaves_the_users_hooks_and_drops_empties() {
    let tool = AgentTool::ClaudeCode;
    let merged = install(tool, Some(REALISTIC), sigil()).expect("installs");
    let out = uninstall(tool, &merged).expect("uninstalls");
    assert_eq!(json_of(&out), json_of(REALISTIC));
    let top: Vec<_> = json_of(&out)
        .as_object()
        .expect("object")
        .keys()
        .cloned()
        .collect();
    assert_eq!(top, ["model", "permissions", "hooks", "env"]);

    let out = uninstall(tool, &installed(tool)).expect("uninstalls");
    assert_eq!(json_of(&out), json!({}), "no empty hooks object is left");
}

#[test]
fn uninstall_removes_one_of_our_hooks_that_shares_a_group_with_the_users() {
    let text = r#"{ "hooks": { "Stop": [ { "matcher": "x", "hooks": [
        { "type": "command", "command": "mine" },
        { "type": "command", "command": "/old/sigil ingest claude-code" }
    ] } ], "Idle": [] } }"#;
    let out = uninstall(AgentTool::ClaudeCode, text).expect("uninstalls");
    assert_eq!(
        json_of(&out),
        json!({ "hooks": { "Stop": [ { "matcher": "x", "hooks": [{ "type": "command", "command": "mine" }] } ], "Idle": [] } })
    );
}

#[test]
fn uninstall_with_nothing_to_remove_returns_the_text_unchanged() {
    assert_eq!(
        uninstall(AgentTool::Codex, REALISTIC).expect("uninstalls"),
        REALISTIC
    );
    assert_eq!(uninstall(AgentTool::Codex, "{}").expect("uninstalls"), "{}");
}

#[test]
fn files_we_do_not_understand_are_refused() {
    let bad = [
        "{ nope",
        "[]",
        "3",
        r#"{"hooks": []}"#,
        r#"{"hooks": {"Stop": "x"}}"#,
        r#"{"hooks": {"Stop": [3]}}"#,
        r#"{"hooks": {"Stop": [{"hooks": {}}]}}"#,
    ];
    for text in bad {
        for tool in BOTH {
            assert!(install(tool, Some(text), sigil()).is_err(), "{text}");
        }
    }
    for text in ["{ nope", "[]", r#"{"hooks": 1}"#] {
        assert!(uninstall(AgentTool::Codex, text).is_err(), "{text}");
    }
    let message = install(AgentTool::Codex, Some("{ nope"), sigil()).expect_err("refused");
    assert!(
        message.starts_with("the file is not valid JSON"),
        "{message}"
    );
}

#[test]
fn an_unrelated_event_of_an_odd_shape_survives_install() {
    let text = r#"{ "hooks": { "Weird": 7 } }"#;
    let out = install(AgentTool::Codex, Some(text), sigil()).expect("installs");
    assert_eq!(json_of(&out)["hooks"]["Weird"], 7);
}

#[test]
fn codex_features_cases() {
    let cases = [
        (None, false),
        (Some(""), false),
        (Some("[features]\nhooks = true\n"), true),
        (Some("[features]\nhooks=true"), true),
        (
            Some("  [ features ]  # on\n  hooks   =   true   # yes\n"),
            true,
        ),
        (Some("[features]\nhooks = false\n"), false),
        (Some("[features]\n# hooks = true\n"), false),
        (Some("hooks = true\n"), false),
        (Some("[other]\nhooks = true\n"), false),
        (
            Some("[other]\nx = 1\n[features]\nfoo = 1\nhooks = true\n[tail]\ny = 2\n"),
            true,
        ),
        (Some("[features]\nfoo = 1\n[other]\nhooks = true\n"), false),
        (Some("[[features]]\nhooks = true\n"), false),
        (Some("[features.sub]\nhooks = true\n"), false),
        (Some("[features]\nnote = \"# hooks = true\"\n"), false),
        (Some("features.hooks = true\n[x]\n"), true),
        (Some("[features]\nhooks = true\nhooks = false\n"), false),
        (Some("[features]\n\"hooks\" = true\n"), true),
    ];
    for (text, want) in cases {
        assert_eq!(codex_features_enabled(text), want, "{text:?}");
    }
}

#[test]
fn default_paths() {
    let home = Path::new("/h");
    assert_eq!(
        default_settings_path(AgentTool::ClaudeCode, home, None),
        Path::new("/h/.claude/settings.json")
    );
    assert_eq!(
        default_settings_path(AgentTool::ClaudeCode, home, Some(Path::new("/cfg"))),
        Path::new("/cfg/settings.json")
    );
    assert_eq!(
        default_settings_path(AgentTool::Codex, home, Some(Path::new("/cfg"))),
        Path::new("/h/.codex/hooks.json")
    );
    assert_eq!(codex_config_path(home), Path::new("/h/.codex/config.toml"));
}

#[test]
fn apply_creates_the_folder_and_the_file_without_a_backup() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(".claude/settings.json");
    apply(&path, |text| install(AgentTool::ClaudeCode, text, sigil()))
        .expect("io")
        .expect("edit");
    assert_eq!(
        fs::read_to_string(&path).expect("read"),
        installed(AgentTool::ClaudeCode)
    );
    let names: Vec<_> = fs::read_dir(path.parent().expect("parent"))
        .expect("dir")
        .map(|e| e.expect("entry").file_name())
        .collect();
    assert_eq!(names, ["settings.json"], "no temp file or backup is left");
}

#[test]
fn apply_backs_up_once_and_keeps_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    fs::write(&path, REALISTIC).expect("write");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("chmod");
    let backup = dir.path().join("settings.json.sigil-backup");

    apply(&path, |text| install(AgentTool::ClaudeCode, text, sigil()))
        .expect("io")
        .expect("edit");
    assert_eq!(fs::read_to_string(&backup).expect("backup"), REALISTIC);
    let mode = |p: &Path| fs::metadata(p).expect("meta").permissions().mode() & 0o777;
    assert_eq!(mode(&path), 0o600);
    let merged = fs::read_to_string(&path).expect("read");
    assert_ne!(merged, REALISTIC);

    apply(&path, |text| {
        uninstall(AgentTool::ClaudeCode, text.expect("exists"))
    })
    .expect("io")
    .expect("edit");
    assert_eq!(
        fs::read_to_string(&backup).expect("backup"),
        REALISTIC,
        "the first backup is kept"
    );
    assert_eq!(
        json_of(&fs::read_to_string(&path).expect("read")),
        json_of(REALISTIC)
    );
    assert_eq!(mode(&path), 0o600);
}

#[test]
fn apply_leaves_the_file_alone_when_the_edit_refuses_or_changes_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    fs::write(&path, "{ nope").expect("write");
    let refused = apply(&path, |text| install(AgentTool::Codex, text, sigil())).expect("io");
    assert!(refused.is_err());
    assert_eq!(fs::read_to_string(&path).expect("read"), "{ nope");
    assert!(!dir.path().join("settings.json.sigil-backup").exists());

    fs::write(&path, REALISTIC).expect("write");
    apply(&path, |text| {
        uninstall(AgentTool::Codex, text.expect("exists"))
    })
    .expect("io")
    .expect("edit");
    assert!(!dir.path().join("settings.json.sigil-backup").exists());
}

#[test]
fn apply_writes_through_a_symlink() {
    let dir = tempfile::tempdir().expect("tempdir");
    let real = dir.path().join("dotfiles.json");
    let link = dir.path().join("settings.json");
    fs::write(&real, "{}").expect("write");
    std::os::unix::fs::symlink(&real, &link).expect("symlink");
    apply(&link, |text| install(AgentTool::Codex, text, sigil()))
        .expect("io")
        .expect("edit");
    assert!(
        fs::symlink_metadata(&link)
            .expect("meta")
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read_to_string(&real).expect("read"),
        installed(AgentTool::Codex)
    );
}
