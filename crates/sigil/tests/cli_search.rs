//! `sigil search` filters by kind and creation time, from the built binary.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

fn home(name: &str) -> PathBuf {
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&home);
    let inbox = home.join("notes/inbox");
    std::fs::create_dir_all(&inbox).unwrap();
    let notes = [
        (
            "01KA0000000000000000000001",
            "2026-11-01T09:00:00Z",
            "scrap",
            "relay deploy",
        ),
        (
            "01KA0000000000000000000002",
            "2026-11-02T09:00:00Z",
            "agent_session",
            "deploy session",
        ),
        (
            "01KA0000000000000000000003",
            "2026-11-03T09:00:00Z",
            "scrap",
            "panel deploy",
        ),
    ];
    for (id, created, kind, body) in notes {
        let text = format!(
            "---\nschema: 1\nid: {id}\ncreated: {created}\nkind: {kind}\nsource: cli\n---\n{body}\n"
        );
        std::fs::write(inbox.join(format!("{id}.md")), text).unwrap();
    }
    home
}

fn search(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_HOME", home)
        .arg("search")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("sigil runs")
}

fn bodies(home: &Path, args: &[&str]) -> Vec<String> {
    let out = search(home, args);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {stderr}");
    let hits: Vec<Value> = serde_json::from_slice(&out.stdout).unwrap();
    hits.iter()
        .map(|hit| hit["first_line"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn kind_and_time_flags_narrow_the_hits() {
    let home = home("cli-search-filters");
    assert_eq!(
        bodies(&home, &["--json", "--kind", "scrap"]),
        ["panel deploy", "relay deploy"]
    );
    assert_eq!(
        bodies(&home, &["--kind", "agent_session", "--json", "deploy"]),
        ["deploy session"]
    );
    assert_eq!(
        bodies(&home, &["--json", "--since", "2026-11-02T00:00:00Z"]),
        ["panel deploy", "deploy session"]
    );
    assert_eq!(
        bodies(
            &home,
            &[
                "--json",
                "--kind",
                "scrap",
                "--until",
                "2026-11-02T00:00:00Z",
                "deploy"
            ]
        ),
        ["relay deploy"]
    );
    assert_eq!(
        bodies(&home, &["--json", "--since", "1d", "deploy"]),
        Vec::<String>::new()
    );
}

#[test]
fn bad_kind_or_time_exits_2_and_names_the_forms() {
    let home = home("cli-search-refusals");
    let kind = search(&home, &["--kind", "capture"]);
    assert_eq!(kind.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&kind.stderr).contains("agent_session"));
    let when = search(&home, &["--since", "soon"]);
    assert_eq!(when.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&when.stderr).contains("2026-11-17"));
}
