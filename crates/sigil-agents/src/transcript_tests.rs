use std::io::Write;

use super::{FIRST, Tail, last_assistant_text};

fn claude_line(role: &str, parts: serde_json::Value) -> String {
    serde_json::json!({ "type": role, "message": { "role": role, "content": parts } }).to_string()
}

fn transcript(lines: &[String]) -> tempfile::NamedTempFile {
    let mut file = tempfile::NamedTempFile::new().expect("temp file");
    for line in lines {
        writeln!(file, "{line}").expect("writes");
    }
    file
}

#[test]
fn claude_code_tail_skips_tool_calls_and_system_lines() {
    let file = transcript(&[
        claude_line("user", serde_json::json!("make hello.txt")),
        claude_line(
            "assistant",
            serde_json::json!([{ "type": "text", "text": "first reply" }]),
        ),
        claude_line(
            "assistant",
            serde_json::json!([
                { "type": "text", "text": "Done." },
                { "type": "text", "text": "It says hi." },
            ]),
        ),
        claude_line(
            "assistant",
            serde_json::json!([{ "type": "tool_use", "id": "t", "input": {} }]),
        ),
        r#"{"type":"system","subtype":"stop_hook_summary"}"#.into(),
    ]);
    assert_eq!(
        last_assistant_text(file.path()),
        Tail::Message("Done.\n\nIt says hi.".into())
    );
}

#[test]
fn codex_tail_reads_the_response_item() {
    let file = transcript(&[
        serde_json::json!({ "type": "response_item", "payload": { "type": "message", "role": "assistant",
            "content": [{ "type": "output_text", "text": "Created `hello.txt`." }] } })
        .to_string(),
        r#"{"type":"event_msg","payload":{"type":"task_complete","last_agent_message":"x"}}"#.into(),
    ]);
    assert_eq!(
        last_assistant_text(file.path()),
        Tail::Message("Created `hello.txt`.".into())
    );
}

#[test]
fn a_reply_behind_long_lines_is_still_found() {
    let filler = "y".repeat(FIRST as usize);
    let file = transcript(&[
        claude_line(
            "assistant",
            serde_json::json!([{ "type": "text", "text": "old" }]),
        ),
        claude_line(
            "assistant",
            serde_json::json!([{ "type": "text", "text": "found" }]),
        ),
        claude_line(
            "user",
            serde_json::json!([{ "type": "tool_result", "content": filler }]),
        ),
        claude_line(
            "user",
            serde_json::json!([{ "type": "tool_result", "content": filler }]),
        ),
    ]);
    assert_eq!(
        last_assistant_text(file.path()),
        Tail::Message("found".into())
    );
}

#[test]
fn missing_and_unknown_formats() {
    let dir = tempfile::tempdir().expect("tempdir");
    assert_eq!(
        last_assistant_text(&dir.path().join("gone.jsonl")),
        Tail::Missing
    );
    let garbage = transcript(&["not json".into(), r#"{"role":"assistant"}"#.into()]);
    assert_eq!(last_assistant_text(garbage.path()), Tail::NoText);
    let empty = transcript(&[]);
    assert_eq!(last_assistant_text(empty.path()), Tail::NoText);
}

#[test]
fn scan_back_visits_newest_first_and_grows_its_window_to_the_limit() {
    use std::ops::ControlFlow;
    use std::path::Path;

    use super::{Scan, scan_back};

    let filler = "y".repeat(1000);
    let mut lines: Vec<String> = (0..200)
        .map(|i| format!("{{\"n\":{i},\"f\":\"{filler}\"}}"))
        .collect();
    lines[0] = "{\"n\":-1,\"target\":true}".into();
    let file = transcript(&lines);
    let find = |line: &str| {
        if line.contains("target") {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };

    let mut first = None;
    let scan = scan_back(file.path(), 1024 * 1024, |line| {
        first.get_or_insert_with(|| line.to_owned());
        find(line)
    });
    assert_eq!(scan, Scan::Stopped, "grew past the first 64 KiB window");
    assert!(first.expect("a line").contains("\"n\":199"), "newest first");

    assert_eq!(scan_back(file.path(), FIRST, find), Scan::Exhausted);
    assert_eq!(
        scan_back(Path::new("/no/such"), FIRST, |_| ControlFlow::Break(())),
        Scan::Missing
    );
}
