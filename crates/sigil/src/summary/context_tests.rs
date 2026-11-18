use std::fs::File;
use std::path::PathBuf;

use sigil_core::{Config, Note, NoteKind, Source, Store};

use super::*;

fn home() -> (tempfile::TempDir, Paths, Zoned) {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().into(), &Config::default());
    paths.ensure().unwrap();
    let now = "2026-11-13T09:00:00+00:00[UTC]".parse().unwrap();
    (home, paths, now)
}

fn commit(paths: &Paths, kind: NoteKind, created: &str, body: &str) -> PathBuf {
    let mut note = Note::new(body, Source::Cli);
    note.kind = kind;
    note.created = created.parse().unwrap();
    let path = Store::new(paths.clone()).commit(&note).unwrap();
    // A session note counts by when it last changed, so its mtime is set to its own time.
    let at: jiff::Timestamp = created.parse().unwrap();
    let file = File::options().write(true).open(&path).unwrap();
    file.set_modified(std::time::SystemTime::from(at)).unwrap();
    path
}

const SESSION: &str = "Java 17 RCE · claude-code in metrics (main)\n\n<!-- sigil:last-message -->\nLast message from Claude Code:\n\n> The amd64 build **passed** with the fix.\n>\n> **Next:** commit to main.\n<!-- /sigil:last-message -->\n";

fn prompt(paths: &Paths, now: &Zoned) -> String {
    context(paths, now, "fake", "Sum up.")
        .unwrap()
        .prompt("Sum up.")
}

#[test]
fn today_holds_captures_and_sessions_and_the_week_before_is_background() {
    let (_home, paths, now) = home();
    commit(
        &paths,
        NoteKind::Scrap,
        "2026-11-13T08:15:00Z",
        "Move omas.cloud to Corretto.",
    );
    commit(
        &paths,
        NoteKind::AgentSession,
        "2026-11-13T08:40:00Z",
        SESSION,
    );
    commit(
        &paths,
        NoteKind::Scrap,
        "2026-11-12T17:00:00Z",
        "Promised Michael the extension.",
    );
    commit(
        &paths,
        NoteKind::Scrap,
        "2026-11-04T10:00:00Z",
        "Too old to matter.",
    );
    commit(
        &paths,
        NoteKind::Brief,
        "2026-11-13T08:30:00Z",
        "A brief is not a record.",
    );
    let prompt = prompt(&paths, &now);

    let today = prompt.find("# Today").unwrap();
    let before = prompt.find("# The 7 days before").unwrap();
    let capture = prompt
        .find("- 08:15 captured: Move omas.cloud to Corretto.")
        .unwrap();
    let session = prompt
        .find("- 08:40 agent session: Java 17 RCE · claude-code in metrics (main). Last said: The amd64 build **passed** with the fix. **Next:** commit to main.")
        .unwrap();
    let yesterday = prompt
        .find("- Thu 12 Nov 17:00 captured: Promised Michael the extension.")
        .unwrap();
    assert!(
        today < capture && capture < session && session < before && before < yesterday,
        "{prompt}"
    );
    assert!(!prompt.contains("Too old"), "{prompt}");
    assert!(!prompt.contains("A brief"), "{prompt}");
}

#[test]
fn a_session_from_earlier_days_shows_only_its_headline() {
    let (_home, paths, now) = home();
    commit(&paths, NoteKind::Scrap, "2026-11-13T08:00:00Z", "Today.");
    commit(
        &paths,
        NoteKind::AgentSession,
        "2026-11-11T12:00:00Z",
        SESSION,
    );
    let prompt = prompt(&paths, &now);
    assert!(
        prompt.contains(
            "- Wed 11 Nov 12:00 agent session: Java 17 RCE · claude-code in metrics (main)\n"
        ),
        "{prompt}"
    );
    assert!(!prompt.contains("amd64"), "{prompt}");
}

#[test]
fn a_week_without_today_is_empty_and_changes_move_the_digest() {
    let (_home, paths, now) = home();
    commit(
        &paths,
        NoteKind::Scrap,
        "2026-11-12T17:00:00Z",
        "Yesterday only.",
    );
    let quiet = context(&paths, &now, "fake", "p").unwrap();
    assert!(
        quiet.is_empty(),
        "nothing today, so no summary is asked for"
    );
    commit(&paths, NoteKind::Scrap, "2026-11-13T08:00:00Z", "Today.");
    let busy = context(&paths, &now, "fake", "p").unwrap();
    assert!(!busy.is_empty());
    assert_ne!(quiet.digest, busy.digest);
}
