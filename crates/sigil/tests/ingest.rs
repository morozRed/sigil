use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::SystemTime;

use serde_json::Value;

const CLAUDE: &str = include_str!("../../sigil-agents/fixtures/a4-claude-code.jsonl");

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("ingest")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

fn sigil(home: &Path, args: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sigil"))
        .args(args)
        .env("SIGIL_HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("sigil starts");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(stdin)
        .expect("writes stdin");
    child.wait_with_output().expect("sigil output")
}

fn ingest(home: &Path, payload: &str) -> Output {
    let out = sigil(home, &["ingest", "claude-code"], payload.as_bytes());
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    out
}

fn hook(name: &str, cwd: &Path, transcript: &Path) -> String {
    serde_json::json!({
        "hook_event_name": name,
        "session_id": "s1",
        "cwd": cwd,
        "transcript_path": transcript,
    })
    .to_string()
}

fn log_lines(home: &Path) -> Vec<String> {
    std::fs::read_to_string(home.join("state/logs/ingest.log"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn tree(dir: &Path) -> Vec<(PathBuf, SystemTime, Vec<u8>)> {
    let mut found = Vec::new();
    let mut dirs = vec![dir.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("lists").flatten() {
            let path = entry.path();
            let meta = entry.metadata().expect("stat");
            if meta.is_dir() {
                dirs.push(path);
            } else {
                let bytes = std::fs::read(&path).expect("reads");
                found.push((path, meta.modified().expect("mtime"), bytes));
            }
        }
    }
    found.sort();
    found
}

fn states(home: &Path) -> Vec<String> {
    let out = sigil(home, &["sessions", "--json"], b"");
    assert!(out.status.success(), "{out:?}");
    let sessions: Value = serde_json::from_slice(&out.stdout).expect("JSON");
    sessions
        .as_array()
        .expect("a list")
        .iter()
        .map(|s| s["state"].as_str().expect("a state").to_owned())
        .collect()
}

#[test]
fn garbage_stdin_exits_zero_and_logs() {
    let home = scratch("garbage");
    let out = ingest(&home, "not json");
    assert!(out.stdout.is_empty());
    assert_eq!(log_lines(&home).len(), 1, "{:?}", log_lines(&home));
    assert!(log_lines(&home)[0].contains("does not parse"));

    for args in [
        &["ingest"][..],
        &["ingest", "claude-cod"],
        &["ingest", "codex", "--bogus"],
    ] {
        let out = sigil(&home, args, b"{}");
        assert_eq!(
            out.status.code(),
            Some(0),
            "{args:?} never exits 2: {out:?}"
        );
        assert!(out.stdout.is_empty());
    }
    assert_eq!(log_lines(&home).len(), 4, "{:?}", log_lines(&home));
}

#[test]
fn unparseable_transcript_writes_metadata_only() {
    let home = scratch("unparseable");
    let project = scratch("unparseable-project");
    let transcript = project.join("t.jsonl");
    std::fs::write(&transcript, "a format from the future\n").expect("writes");
    ingest(&home, &hook("Stop", &project, &transcript));

    assert_eq!(states(&home), ["done"]);
    let notes: Vec<_> = tree(&home.join("notes/agents"));
    assert_eq!(notes.len(), 1, "{notes:?}");
    let note = String::from_utf8(notes[0].2.clone()).expect("UTF-8");
    assert!(note.contains("kind: agent_session"), "{note}");
    assert!(
        note.contains(&format!("cwd: {}", project.display())),
        "{note}"
    );
    assert!(
        note.contains(&format!("transcript: {}", transcript.display())),
        "{note}"
    );
    assert!(note.contains("ended: "), "{note}");
    let body = note.rsplit("---\n").next().expect("a body");
    assert!(
        body.starts_with("claude-code session in unparseable-project"),
        "{note}"
    );
    assert_eq!(body.lines().count(), 1, "metadata only: {note}");
    assert!(log_lines(&home).is_empty(), "{:?}", log_lines(&home));
}

#[test]
fn permission_request_prints_nothing() {
    let home = scratch("permission");
    let request = CLAUDE
        .lines()
        .find(|line| line.contains("\"PermissionRequest\""))
        .expect("A4 recorded a PermissionRequest");
    let out = ingest(&home, request);
    assert!(
        out.stdout.is_empty(),
        "stdout: {:?}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        out.stderr.is_empty(),
        "stderr: {:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(states(&home), ["waiting_on_you"]);
}

#[test]
fn post_tool_use_while_running_writes_nothing() {
    let home = scratch("post-tool-use");
    let project = scratch("post-tool-use-project");
    let transcript = project.join("t.jsonl");
    ingest(&home, &hook("UserPromptSubmit", &project, &transcript));
    let before = tree(&home);

    let out = ingest(&home, &hook("PostToolUse", &project, &transcript));
    assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
    assert_eq!(tree(&home), before, "no file written, touched or added");
    assert_eq!(states(&home), ["running"]);
}

#[test]
fn sessions_names_a_damaged_live_file() {
    let home = scratch("damaged");
    let project = scratch("damaged-project");
    ingest(
        &home,
        &hook("UserPromptSubmit", &project, &project.join("t.jsonl")),
    );
    let bad = home.join("state/agents/claude-code-broken.json");
    std::fs::write(&bad, "{ not json").expect("writes");

    for args in [&["sessions"][..], &["sessions", "--json"]] {
        let out = sigil(&home, args, b"");
        assert!(out.status.success(), "{out:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(stderr.lines().count(), 1, "{stderr}");
        assert!(stderr.contains(&bad.display().to_string()), "{stderr}");
        assert!(String::from_utf8_lossy(&out.stdout).contains("running"));
    }
}
