use std::path::{Path, PathBuf};

use sigil_core::{AgentTool, SessionId};

use super::{codex_index, read};

fn session(id: &str) -> SessionId {
    id.parse().expect("a session id")
}

fn custom(title: &str, id: &str) -> String {
    serde_json::json!({ "type": "custom-title", "customTitle": title, "sessionId": id }).to_string()
        + "\n"
}

fn ai(title: &str, id: &str) -> String {
    serde_json::json!({ "type": "ai-title", "aiTitle": title, "sessionId": id }).to_string() + "\n"
}

const NOISE: &str = "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"hi\"}}\n";

fn claude_title(lines: &str, id: &str) -> Option<String> {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, lines).expect("writes");
    read(AgentTool::ClaudeCode, &session(id), Some(&path)).map(|e| e.as_str().to_owned())
}

#[test]
fn the_newest_custom_title_wins_over_older_and_ai_titles() {
    let lines = [
        ai("An AI guess", "s1"),
        custom("First name", "s1"),
        NOISE.into(),
        custom("Router race fix", "s1"),
        NOISE.into(),
    ]
    .concat();
    assert_eq!(claude_title(&lines, "s1"), Some("Router race fix".into()));
}

#[test]
fn an_ai_title_stands_in_when_nothing_was_named() {
    let lines = [ai("Old guess", "s1"), NOISE.into(), ai("New guess", "s1")].concat();
    assert_eq!(claude_title(&lines, "s1"), Some("New guess".into()));
}

#[test]
fn a_forks_copied_lines_with_a_foreign_session_id_are_ignored() {
    let lines = [
        custom("The parent's name", "parent"),
        NOISE.into(),
        custom("Forked and named", "child"),
        custom("The parent again", "parent"),
    ]
    .concat();
    assert_eq!(
        claude_title(&lines, "child"),
        Some("Forked and named".into())
    );
    assert_eq!(
        claude_title(&custom("Only the parent", "parent"), "child"),
        None
    );
}

#[test]
fn side_chat_placeholders_are_not_titles() {
    let lines = [
        custom("Real work", "s1"),
        custom("Side chat", "s1"),
        custom("btw: what was that flag", "s1"),
    ]
    .concat();
    assert_eq!(claude_title(&lines, "s1"), Some("Real work".into()));
    assert_eq!(claude_title(&custom("Side chat", "s1"), "s1"), None);
    assert_eq!(claude_title(&custom("btw: quick one", "s1"), "s1"), None);
}

#[test]
fn a_title_further_back_than_the_first_window_is_found() {
    let filler = format!(
        "{{\"type\":\"assistant\",\"x\":\"{}\"}}\n",
        "y".repeat(1000)
    );
    let lines = [custom("Deep title", "s1"), filler.repeat(120)].concat();
    assert!(lines.len() > 100 * 1024, "past the 64 KiB first window");
    assert_eq!(claude_title(&lines, "s1"), Some("Deep title".into()));
}

#[test]
fn every_failure_is_no_title() {
    let dir = tempfile::tempdir().expect("tempdir");
    let s = session("s1");
    assert_eq!(read(AgentTool::ClaudeCode, &s, None), None);
    assert_eq!(
        read(AgentTool::ClaudeCode, &s, Some(&dir.path().join("none"))),
        None
    );
    assert_eq!(read(AgentTool::ClaudeCode, &s, Some(dir.path())), None);
    assert_eq!(
        claude_title("not json -title\"\n{\"type\":\"custom-title\"}\n", "s1"),
        None
    );
    assert_eq!(read(AgentTool::Codex, &s, None), None);
}

fn rollout(home: &Path) -> PathBuf {
    let dir = home.join("sessions/2026/11/11");
    std::fs::create_dir_all(&dir).expect("mkdir");
    dir.join("rollout-2026-11-11T14-15-28-01a1.jsonl")
}

fn index_line(id: &str, name: &str) -> String {
    serde_json::json!({ "id": id, "thread_name": name, "updated_at": "2026-11-11T14:16:00Z" })
        .to_string()
        + "\n"
}

#[test]
fn codex_titles_come_from_the_session_index_in_its_own_home() {
    // A home that is not `~/.codex`, and not the process's `CODEX_HOME`: the rollout names it.
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().join("custom-codex-home");
    let path = rollout(&home);
    let index = [
        index_line("01a1", "First name"),
        index_line("other", "Someone else's"),
        index_line("01a1", "Renamed thread"),
        index_line("other", "Someone else's again"),
    ]
    .concat();
    std::fs::write(home.join("session_index.jsonl"), index).expect("writes");
    let title = read(AgentTool::Codex, &session("01a1"), Some(&path));
    assert_eq!(title.as_ref().map(|e| e.as_str()), Some("Renamed thread"));
    assert_eq!(
        read(AgentTool::Codex, &session("nobody"), Some(&path)),
        None
    );
}

#[test]
fn only_a_rollout_path_of_the_known_layout_names_a_codex_home() {
    let index = |p: &str| codex_index(Path::new(p));
    assert_eq!(
        index("/h/.codex/sessions/2026/11/11/rollout-a.jsonl"),
        Some(PathBuf::from("/h/.codex/session_index.jsonl"))
    );
    for bad in [
        "/h/.codex/sessions/2026/11/rollout-a.jsonl",
        "/h/.codex/archive/2026/11/11/rollout-a.jsonl",
        "/h/.codex/sessions/2026/11/11/other.jsonl",
        "/h/.codex/sessions/26/11/11/rollout-a.jsonl",
        "rollout-a.jsonl",
    ] {
        assert_eq!(index(bad), None, "{bad}");
    }
}
