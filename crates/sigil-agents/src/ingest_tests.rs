use std::path::Path;
use std::process::Command;

use sigil_core::AgentTool;

use super::{Outcome, ingest};
use crate::live::tests::{home, t};
use crate::live::{AgentState, LiveSession};
use crate::note;

fn hook(name: &str, cwd: &Path, transcript: &Path) -> String {
    serde_json::json!({
        "hook_event_name": name,
        "session_id": "s1",
        "cwd": cwd,
        "transcript_path": transcript,
    })
    .to_string()
}

fn reply(text: &str) -> String {
    serde_json::json!({ "type": "assistant", "message": { "role": "assistant",
        "content": [{ "type": "text", "text": text }] } })
    .to_string()
        + "\n"
}

fn written(outcome: Outcome) -> LiveSession {
    match outcome {
        Outcome::Written {
            live,
            note_failed: None,
        } => live,
        other => panic!("expected a clean write, got {other:?}"),
    }
}

#[test]
fn a_done_update_keeps_the_users_edits() {
    let home = home();
    let project = tempfile::tempdir().expect("tempdir");
    let transcript = project.path().join("t.jsonl");
    std::fs::write(
        &transcript,
        reply("first answer\n\n## heading in the reply"),
    )
    .expect("writes");
    let feed = |name: &str, at| {
        let input = hook(name, project.path(), &transcript);
        ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), at).expect("ingests")
    };

    written(feed("UserPromptSubmit", t(0)));
    let live = written(feed("Stop", t(1)));
    let path = note::path(&home.paths.notes, &live);
    let first = std::fs::read_to_string(&path).expect("the note exists");
    assert!(first.contains("source: ingest:claude-code:s1"), "{first}");
    assert!(first.contains(&format!("ended: {}", t(1))), "{first}");
    assert!(
        first.contains("> first answer\n>\n> ## heading in the reply\n"),
        "{first}"
    );

    let edited = first
        .replacen(
            "kind: agent_session\n",
            "kind: agent_session\n# keep me\nversion: 1.10\n",
            1,
        )
        .replacen(
            "<!-- sigil:last-message -->",
            "My intro.\n\n<!-- sigil:last-message -->",
            1,
        )
        + "\nMy own line.\n";
    std::fs::write(&path, &edited).expect("the user edits the note");
    std::fs::write(&transcript, reply("second answer")).expect("writes");

    written(feed("UserPromptSubmit", t(2)));
    let running = std::fs::read_to_string(&path).expect("still there");
    assert!(
        !running.contains("ended:"),
        "running again clears ended: {running}"
    );

    written(feed("Stop", t(3)));
    let last = std::fs::read_to_string(&path).expect("still there");
    let expected = edited
        .replace(&format!("ended: {}", t(1)), &format!("ended: {}", t(3)))
        .replace(
            "> first answer\n>\n> ## heading in the reply\n",
            "> second answer\n",
        );
    assert_eq!(last, expected, "only ended and Sigil's block changed");
}

#[test]
fn branch_comes_from_git_and_a_plain_folder_has_none() {
    let repo = tempfile::tempdir().expect("tempdir");
    let init = Command::new("git")
        .args(["init", "-q", "-b", "feature-x"])
        .arg(repo.path())
        .status()
        .expect("git runs");
    assert!(init.success());
    let plain = tempfile::tempdir().expect("tempdir");

    for (cwd, branch) in [(repo.path(), Some("feature-x")), (plain.path(), None)] {
        let home = home();
        let input = hook("UserPromptSubmit", cwd, &cwd.join("t.jsonl"));
        let live = written(
            ingest(&home.paths, AgentTool::Codex, input.as_bytes(), t(0)).expect("ingests"),
        );
        assert_eq!(live.branch.as_deref(), branch);
        let text = std::fs::read_to_string(note::path(&home.paths.notes, &live)).expect("note");
        assert_eq!(
            text.contains("branch: feature-x"),
            branch.is_some(),
            "{text}"
        );
        assert!(!text.contains("branch:") || branch.is_some(), "{text}");
    }
}

#[test]
fn a_note_sigil_cannot_edit_is_left_alone_while_the_state_moves() {
    let home = home();
    let input = |name| hook(name, Path::new("/nowhere"), Path::new("/nowhere/t.jsonl"));
    let live = written(
        ingest(
            &home.paths,
            AgentTool::ClaudeCode,
            input("UserPromptSubmit").as_bytes(),
            t(0),
        )
        .expect("ingests"),
    );
    let path = note::path(&home.paths.notes, &live);
    std::fs::write(&path, "the user replaced it all\n").expect("writes");

    let outcome = ingest(
        &home.paths,
        AgentTool::ClaudeCode,
        input("Stop").as_bytes(),
        t(1),
    )
    .expect("ingests");
    let Outcome::Written {
        live,
        note_failed: Some(reason),
    } = outcome
    else {
        panic!("the note fails and the live file is written: {outcome:?}");
    };
    assert!(reason.contains("no frontmatter"), "{reason}");
    assert!(live.state.is_done());
    assert_eq!(
        std::fs::read_to_string(&path).expect("still there"),
        "the user replaced it all\n"
    );
}

#[test]
fn deleted_state_adopts_the_note_already_on_disk() {
    let home = home();
    let input = |name| hook(name, Path::new("/nowhere"), Path::new("/nowhere/t.jsonl"));
    let first = written(
        ingest(
            &home.paths,
            AgentTool::ClaudeCode,
            input("UserPromptSubmit").as_bytes(),
            t(0),
        )
        .expect("ingests"),
    );
    std::fs::remove_dir_all(&home.paths.state).expect("state/ is safe to delete");

    let after = written(
        ingest(
            &home.paths,
            AgentTool::ClaudeCode,
            input("Stop").as_bytes(),
            t(1),
        )
        .expect("ingests"),
    );
    assert_eq!(after.note, first.note);
    assert!(matches!(after.state, AgentState::Done { .. }));
    let dir = note::path(&home.paths.notes, &after);
    let notes = std::fs::read_dir(dir.parent().expect("a folder"))
        .expect("lists")
        .count();
    assert_eq!(notes, 1);
}
