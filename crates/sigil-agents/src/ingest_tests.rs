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
                "<!-- sigil:last-message -->\nLast message from Claude Code:\n\n> {answer}\n<!-- /sigil:last-message -->\n"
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

fn hook_with(name: &str, cwd: &Path, transcript: &Path, extra: serde_json::Value) -> String {
    let mut payload: serde_json::Value =
        serde_json::from_str(&hook(name, cwd, transcript)).unwrap();
    payload
        .as_object_mut()
        .expect("an object")
        .extend(extra.as_object().expect("an object").clone());
    payload.to_string()
}

fn title_line(title: &str) -> String {
    serde_json::json!({ "type": "custom-title", "customTitle": title, "sessionId": "s1" })
        .to_string()
        + "\n"
}

fn append(path: &Path, text: &str) {
    use std::io::Write;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .expect("appends");
}

fn body_of(path: &Path) -> String {
    let text = std::fs::read_to_string(path).expect("the note exists");
    text.splitn(3, "---\n").nth(2).expect("a body").to_owned()
}

fn first_line(path: &Path) -> String {
    body_of(path).lines().next().unwrap_or_default().to_owned()
}

#[test]
fn a_post_tool_use_while_running_returns_unchanged_and_reads_no_title() {
    let home = home();
    let project = tempfile::tempdir().expect("tempdir");
    let transcript = project.path().join("t.jsonl");
    let feed = |name: &str, at| {
        let input = hook(name, project.path(), &transcript);
        ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), at).expect("ingests")
    };
    let live = written(feed("UserPromptSubmit", t(0)));
    let note = note::path(&home.paths.notes, &live);
    let store = crate::live::LiveStore::new(&home.paths);
    let json = std::fs::read(store.path(live.tool, &live.session)).expect("live file");
    let text = std::fs::read(&note).expect("note");

    // A title the transcript now holds would be picked up by any read. The hook that follows
    // every tool call must not look.
    append(&transcript, &title_line("Never read here"));
    assert_eq!(feed("PostToolUse", t(1)), Outcome::Unchanged);
    assert_eq!(feed("PostToolUse", t(2)), Outcome::Unchanged);
    assert_eq!(
        std::fs::read(store.path(live.tool, &live.session)).unwrap(),
        json
    );
    assert_eq!(std::fs::read(&note).unwrap(), text);

    let done = written(feed("Stop", t(3)));
    assert_eq!(
        done.detail.title.as_ref().map(|t| t.as_str()),
        Some("Never read here")
    );
}

#[test]
fn a_queued_prompt_writes_only_the_live_file() {
    let home = home();
    let project = tempfile::tempdir().expect("tempdir");
    let transcript = project.path().join("t.jsonl");
    let feed = |name: &str, prompt: &str, at| {
        let input = hook_with(
            name,
            project.path(),
            &transcript,
            serde_json::json!({ "prompt": prompt }),
        );
        ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), at).expect("ingests")
    };
    let first = written(feed("UserPromptSubmit", "first ask", t(0)));
    let note = note::path(&home.paths.notes, &first);
    let text = std::fs::read(&note).expect("note");

    let queued = written(feed("UserPromptSubmit", "second\nask", t(1)));
    assert_eq!(queued.state, AgentState::Running);
    assert_eq!(
        queued.detail.prompt.as_ref().map(|p| p.as_str()),
        Some("second ask")
    );
    assert_eq!(std::fs::read(&note).unwrap(), text, "the note is untouched");
    let store = crate::live::LiveStore::new(&home.paths);
    let stored = store
        .get(first.tool, &first.session)
        .unwrap()
        .expect("stored");
    assert_eq!(stored.detail.prompt, queued.detail.prompt);
}

#[test]
fn the_title_reaches_the_header_after_the_event_that_reveals_it() {
    let home = home();
    let project = tempfile::tempdir().expect("tempdir");
    let dir = project.path().join("rune");
    std::fs::create_dir(&dir).expect("mkdir");
    let transcript = dir.join("t.jsonl");
    let feed = |name: &str, at| {
        let input = hook(name, &dir, &transcript);
        ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), at).expect("ingests")
    };

    let live = written(feed("UserPromptSubmit", t(0)));
    let note = note::path(&home.paths.notes, &live);
    assert_eq!(first_line(&note), "claude-code session in rune");
    assert_eq!(live.detail.title, None);

    // Claude Code names the session after the first prompt. The next hook finds it.
    append(&transcript, &title_line("Router race fix"));
    let waiting = written(feed("PermissionRequest", t(1)));
    assert_eq!(
        waiting.detail.title.as_ref().map(|t| t.as_str()),
        Some("Router race fix")
    );
    assert_eq!(first_line(&note), "Router race fix · claude-code in rune");
    let text = std::fs::read_to_string(&note).expect("note");
    assert!(text.contains("session_title: Router race fix\n"), "{text}");
}

#[test]
fn a_rename_updates_the_header_that_sigil_wrote() {
    let home = home();
    let project = tempfile::tempdir().expect("tempdir");
    let dir = project.path().join("rune");
    std::fs::create_dir(&dir).expect("mkdir");
    let transcript = dir.join("t.jsonl");
    append(&transcript, &title_line("First name"));
    let feed = |name: &str, at| {
        let input = hook(name, &dir, &transcript);
        ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), at).expect("ingests")
    };
    let live = written(feed("UserPromptSubmit", t(0)));
    let note = note::path(&home.paths.notes, &live);
    assert_eq!(first_line(&note), "First name · claude-code in rune");

    append(&transcript, &title_line("Second: a \"quoted\" name"));
    written(feed("Stop", t(1)));
    assert_eq!(
        first_line(&note),
        "Second: a \"quoted\" name · claude-code in rune"
    );
    let text = std::fs::read_to_string(&note).expect("note");
    let parsed = frontmatter::parse(&note, &text).expect("still a note");
    let sigil_core::frontmatter::Parsed::Note(parsed) = parsed else {
        panic!("a note");
    };
    assert_eq!(
        parsed.extra.get("session_title").and_then(|v| v.as_str()),
        Some("Second: a \"quoted\" name")
    );
}

#[test]
fn a_header_the_user_retitled_is_never_touched_again() {
    let home = home();
    let project = tempfile::tempdir().expect("tempdir");
    let dir = project.path().join("rune");
    std::fs::create_dir(&dir).expect("mkdir");
    let transcript = dir.join("t.jsonl");
    append(&transcript, &title_line("First name"));
    let feed = |name: &str, at| {
        let input = hook(name, &dir, &transcript);
        ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), at).expect("ingests")
    };
    let live = written(feed("UserPromptSubmit", t(0)));
    let note = note::path(&home.paths.notes, &live);

    let text = std::fs::read_to_string(&note).expect("note");
    let edited = text.replacen("First name · claude-code in rune", "My own heading", 1);
    std::fs::write(&note, edited).expect("the user retitles it");

    for (n, title) in ["Second name", "Third name"].into_iter().enumerate() {
        append(&transcript, &title_line(title));
        written(feed("Stop", t(1 + 2 * n as i64)));
        written(feed("UserPromptSubmit", t(2 + 2 * n as i64)));
        assert_eq!(first_line(&note), "My own heading", "after {title}");
        let text = std::fs::read_to_string(&note).expect("note");
        assert!(
            text.contains(&format!("session_title: {title}\n")),
            "{text}"
        );
    }
}

#[test]
fn a_title_that_cannot_be_read_costs_nothing() {
    let home = home();
    let project = tempfile::tempdir().expect("tempdir");
    // A folder where the transcript should be: opening it succeeds and reading it fails.
    let transcript = project.path().join("t.jsonl");
    std::fs::create_dir(&transcript).expect("mkdir");
    let feed = |name: &str, at| {
        let input = hook(name, project.path(), &transcript);
        ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), at).expect("ingests")
    };
    let live = written(feed("UserPromptSubmit", t(0)));
    let done = written(feed("Stop", t(1)));
    assert_eq!(done.detail.title, None);
    assert!(
        first_line(&note::path(&home.paths.notes, &live)).starts_with("claude-code session in ")
    );
}

#[test]
fn the_stop_payloads_message_serves_without_a_transcript() {
    let home = home();
    let project = tempfile::tempdir().expect("tempdir");
    let transcript = project.path().join("gone.jsonl");
    let feed = |name: &str, extra: serde_json::Value, at| {
        let input = hook_with(name, project.path(), &transcript, extra);
        ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), at).expect("ingests")
    };
    let live = written(feed("UserPromptSubmit", serde_json::json!({}), t(0)));
    let done = written(feed(
        "Stop",
        serde_json::json!({ "last_assistant_message": "All\ndone." }),
        t(1),
    ));
    assert_eq!(
        done.detail.reply.as_ref().map(|r| r.as_str()),
        Some("All done.")
    );
    let text = std::fs::read_to_string(note::path(&home.paths.notes, &live)).expect("note");
    assert!(text.contains("> All\n> done.\n"), "{text}");
    assert!(!text.contains("transcript was missing"), "{text}");
}

#[test]
fn a_codex_title_comes_from_the_index_beside_its_rollout() {
    let home = home();
    let project = tempfile::tempdir().expect("tempdir");
    let codex_home = project.path().join("codex-home");
    let rollout = codex_home.join("sessions/2026/11/11/rollout-2026-11-11T14-15-28-s1.jsonl");
    std::fs::create_dir_all(rollout.parent().unwrap()).expect("mkdir");
    let cwd = project.path().join("proj");
    std::fs::create_dir(&cwd).expect("mkdir");
    let feed = |name: &str, at| {
        let input = hook(name, &cwd, &rollout);
        ingest(&home.paths, AgentTool::Codex, input.as_bytes(), at).expect("ingests")
    };
    let live = written(feed("UserPromptSubmit", t(0)));
    let note = note::path(&home.paths.notes, &live);
    assert_eq!(first_line(&note), "codex session in proj");

    let index =
        serde_json::json!({ "id": "s1", "thread_name": "Fix the parser", "updated_at": "x" });
    append(
        &codex_home.join("session_index.jsonl"),
        &format!("{index}\n"),
    );
    written(feed("Stop", t(5)));
    assert_eq!(first_line(&note), "Fix the parser · codex in proj");
}

#[test]
fn a_blank_stop_reply_falls_back_to_the_transcript_excerpt() {
    let home = home();
    let project = tempfile::tempdir().expect("tempdir");
    let transcript = project.path().join("t.jsonl");
    std::fs::write(&transcript, reply("Finished the migration.")).expect("writes");
    let feed = |name: &str, extra: serde_json::Value, at| {
        let input = hook_with(name, project.path(), &transcript, extra);
        ingest(&home.paths, AgentTool::ClaudeCode, input.as_bytes(), at).expect("ingests")
    };
    written(feed("UserPromptSubmit", serde_json::json!({}), t(0)));
    let done = written(feed(
        "Stop",
        serde_json::json!({ "last_assistant_message": "   \n\t " }),
        t(1),
    ));
    assert_eq!(
        done.detail.reply.as_ref().map(|r| r.as_str()),
        Some("Finished the migration.")
    );
}
