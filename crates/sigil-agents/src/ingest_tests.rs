use std::path::Path;
use std::process::Command;

use sigil_core::{AgentTool, Note, NoteId, Source, frontmatter};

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
fn a_deleted_closing_marker_never_costs_the_user_their_text() {
    let home = home();
    let project = tempfile::tempdir().expect("tempdir");
    let transcript = project.path().join("t.jsonl");
    let feed = |name: &str, at| {
        let input = hook(name, project.path(), &transcript);
        ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), at).expect("ingests")
    };
    std::fs::write(&transcript, reply("first answer")).expect("writes");
    let live = written(feed("Stop", t(0)));
    let path = note::path(&home.paths.notes, &live);
    let note_text = std::fs::read_to_string(&path).expect("the note exists");

    let damaged = note_text.replace("<!-- /sigil:last-message -->\n", "") + "USER TAIL\n";
    std::fs::write(&path, damaged).expect("the user deletes the closing marker");

    for (answer, at) in [("second answer", 1), ("third answer", 3)] {
        std::fs::write(&transcript, reply(answer)).expect("writes");
        written(feed("UserPromptSubmit", t(at)));
        written(feed("Stop", t(at + 1)));
        let text = std::fs::read_to_string(&path).expect("still there");
        assert!(text.contains("USER TAIL\n"), "after {answer}: {text}");
        assert!(text.contains("> first answer\n"), "after {answer}: {text}");
        assert!(
            text.ends_with(&format!(
                "<!-- sigil:last-message -->\nLast message from Claude Code, copied from its transcript:\n\n> {answer}\n<!-- /sigil:last-message -->\n"
            )),
            "after {answer}: {text}"
        );
    }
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

fn notes_holding(notes: &Path, id: &str) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let mut dirs = vec![notes.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if std::fs::read_to_string(&path).is_ok_and(|text| text.contains(id)) {
                found.push(path);
            }
        }
    }
    found
}

#[test]
fn a_moved_note_is_updated_where_it_lives() {
    let home = home();
    let project = tempfile::tempdir().expect("tempdir");
    let transcript = project.path().join("t.jsonl");
    std::fs::write(&transcript, reply("Fixed the race.")).expect("writes");
    let feed = |name: &str, at| {
        let input = hook(name, project.path(), &transcript);
        ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), at).expect("ingests")
    };

    let live = written(feed("UserPromptSubmit", t(0)));
    let moved = home.paths.notes.join("projects").join("s1.md");
    std::fs::create_dir_all(moved.parent().expect("a folder")).expect("mkdir");
    let original = note::path(&home.paths.notes, &live);
    std::fs::rename(&original, &moved).expect("the user moves it");
    let other = frontmatter::render(&Note::new("an unrelated note", Source::Cli));
    std::fs::write(&original, &other).expect("a new note takes the original path");

    let done = written(feed("Stop", t(1)));
    assert_eq!(done.note, live.note);
    let holders = notes_holding(&home.paths.notes, &live.note.to_string());
    assert_eq!(
        holders,
        std::slice::from_ref(&moved),
        "one note, where the user put it"
    );
    let text = std::fs::read_to_string(&moved).expect("still there");
    assert!(text.contains(&format!("ended: {}", t(1))), "{text}");
    assert!(text.contains("> Fixed the race.\n"), "{text}");
    assert_eq!(std::fs::read_to_string(original).unwrap(), other);
}

#[test]
fn providers_and_acp_can_use_the_same_session_id() {
    let home = home();
    let project = tempfile::tempdir().unwrap();
    let transcript = project.path().join("t.jsonl");
    let feed = |tool, name, at| {
        let input = hook(name, project.path(), &transcript);
        written(ingest(&home.paths, tool, input.as_bytes(), t(at)).unwrap())
    };
    let event = crate::AgentEvent::parse(
        AgentTool::ClaudeCode,
        hook("UserPromptSubmit", project.path(), &transcript).as_bytes(),
        t(0),
    )
    .unwrap();
    let new = LiveSession::start(&event, None, NoteId::generate());
    let shared = note::path(&home.paths.notes, &new);
    std::fs::create_dir_all(shared.parent().unwrap()).unwrap();
    let acp = frontmatter::render(&Note::new(
        "an ACP transcript",
        Source::Agent {
            agent: "fake".parse().unwrap(),
            session: new.session,
        },
    ));
    std::fs::write(&shared, &acp).unwrap();

    let claude = feed(AgentTool::ClaudeCode, "UserPromptSubmit", 0);
    let codex = feed(AgentTool::Codex, "UserPromptSubmit", 0);
    assert_ne!(claude.note, codex.note);
    std::fs::remove_dir_all(&home.paths.state).unwrap();
    for previous in [claude, codex] {
        let done = feed(previous.tool, "Stop", 1);
        assert_eq!(done.note, previous.note);
        let path = note::find_session_note(&home.paths, &done, true)
            .unwrap()
            .unwrap();
        let text = std::fs::read_to_string(path).unwrap();
        assert!(text.contains(&format!("source: ingest:{}:s1", done.tool.as_str())));
        assert!(text.contains(&format!("ended: {}", t(1))));
    }
    assert_eq!(std::fs::read_to_string(shared).unwrap(), acp);
}

#[test]
fn a_live_record_with_another_providers_note_id_is_repaired() {
    let home = home();
    let project = tempfile::tempdir().unwrap();
    let transcript = project.path().join("t.jsonl");
    let feed = |tool, name, at| {
        let input = hook(name, project.path(), &transcript);
        written(ingest(&home.paths, tool, input.as_bytes(), t(at)).unwrap())
    };
    let claude = feed(AgentTool::ClaudeCode, "UserPromptSubmit", 0);
    let path = note::path(&home.paths.notes, &claude);
    let original = std::fs::read_to_string(&path).unwrap();

    let mut codex = claude.clone();
    codex.tool = AgentTool::Codex;
    crate::LiveStore::new(&home.paths).put(&codex).unwrap();
    let repaired = feed(AgentTool::Codex, "Stop", 1);

    assert_ne!(repaired.note, claude.note);
    assert_eq!(std::fs::read_to_string(path).unwrap(), original);
    let path = note::find_session_note(&home.paths, &repaired, true)
        .unwrap()
        .unwrap();
    assert!(
        std::fs::read_to_string(path)
            .unwrap()
            .contains("source: ingest:codex:s1")
    );
}

#[test]
fn crlf_and_quoted_ended_keep_user_bytes_when_the_session_resumes() {
    let home = home();
    let project = tempfile::tempdir().unwrap();
    let transcript = project.path().join("t.jsonl");
    let feed = |name, at| {
        let input = hook(name, project.path(), &transcript);
        written(ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), t(at)).unwrap())
    };
    std::fs::write(&transcript, reply("first reply")).unwrap();
    let first = feed("Stop", 0);
    let path = note::path(&home.paths.notes, &first);
    let initial = std::fs::read_to_string(&path).unwrap();
    let ended = format!("ended: {}\n", t(0));
    let user = "# Keep this comment\ncustom:\n  ended: leave this alone\n";
    let edited =
        initial.replace(&ended, &format!("{user}\"ended\": {}\n", t(0))) + "\nUser tail.\n";
    let crlf = |text: &str| text.replace('\n', "\r\n");
    std::fs::write(&path, crlf(&edited)).unwrap();
    assert!(frontmatter::parse(&path, &crlf(&edited)).is_ok());
    feed("UserPromptSubmit", 1);
    let reopened = edited.replace(&format!("\"ended\": {}\n", t(0)), "");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), crlf(&reopened));

    std::fs::write(&transcript, reply("new reply")).unwrap();
    feed("Stop", 2);
    let updated = std::fs::read_to_string(&path).unwrap();
    let expected = reopened
        .replacen("\n---\n", &format!("\nended: {}\n---\n", t(2)), 1)
        .replace("> first reply\n", "> new reply\n");
    assert_eq!(updated, crlf(&expected));
    assert!(frontmatter::parse(&path, &updated).is_ok());
}

#[test]
fn concurrent_first_events_share_one_note() {
    let names = [
        "UserPromptSubmit",
        "PermissionRequest",
        "PostToolUse",
        "Stop",
    ];
    for round in 0..10 {
        let home = home();
        let input = |name| hook(name, Path::new("/nowhere"), Path::new("/nowhere/t.jsonl"));
        let start = std::sync::Barrier::new(names.len());
        let lives: Vec<LiveSession> = std::thread::scope(|scope| {
            let threads: Vec<_> = names
                .iter()
                .enumerate()
                .map(|(n, name)| {
                    let (input, start, paths) = (input(name), &start, &home.paths);
                    scope.spawn(move || {
                        start.wait();
                        let at = t(n as i64);
                        ingest(paths, AgentTool::ClaudeCode, input.as_bytes(), at)
                    })
                })
                .collect();
            threads
                .into_iter()
                .filter_map(|thread| match thread.join().expect("no panic") {
                    Ok(Outcome::Written { live, .. }) => Some(live),
                    _ => None,
                })
                .collect()
        });
        let first = &lives[0];
        assert!(
            lives.iter().all(|live| live.note == first.note),
            "round {round}: {lives:?}"
        );
        let stored = crate::live::LiveStore::new(&home.paths)
            .get(AgentTool::ClaudeCode, &first.session)
            .expect("reads")
            .expect("a live file");
        assert_eq!(stored.note, first.note, "round {round}");
        let holders = notes_holding(&home.paths.notes, &first.note.to_string());
        assert_eq!(holders.len(), 1, "round {round}: {holders:?}");
        let notes = notes_holding(&home.paths.notes, "kind: agent_session");
        assert_eq!(notes.len(), 1, "round {round}: {notes:?}");
    }
}

#[test]
fn the_note_opens_with_a_plain_header_line() {
    let repo = tempfile::tempdir().expect("tempdir");
    let project = repo.path().join("rune");
    std::fs::create_dir(&project).expect("mkdir");
    let init = Command::new("git")
        .args(["init", "-q", "-b", "router"])
        .arg(&project)
        .status()
        .expect("git runs");
    assert!(init.success());
    let transcript = project.join("t.jsonl");
    std::fs::write(&transcript, reply("Fixed the race.")).expect("writes");
    let home = home();
    let feed = |name: &str, at| {
        let input = hook(name, &project, &transcript);
        ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), at).expect("ingests")
    };
    let body = |path: &Path| {
        let text = std::fs::read_to_string(path).expect("the note exists");
        text.splitn(3, "---\n").nth(2).expect("a body").to_owned()
    };

    let live = written(feed("UserPromptSubmit", t(0)));
    let path = note::path(&home.paths.notes, &live);
    assert_eq!(body(&path), "claude-code session in rune (router)\n");

    written(feed("Stop", t(1)));
    let done = body(&path);
    assert!(
        done.starts_with("claude-code session in rune (router)\n\n<!-- sigil:last-message -->"),
        "{done}"
    );

    let text = std::fs::read_to_string(&path).expect("reads");
    let edited = text.replacen("claude-code session in rune (router)", "Router race fix", 1);
    std::fs::write(&path, &edited).expect("the user retitles it");
    written(feed("UserPromptSubmit", t(2)));
    written(feed("Stop", t(3)));
    assert!(
        body(&path).starts_with("Router race fix\n"),
        "{}",
        body(&path)
    );
}
