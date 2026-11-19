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
    let before = prompt.find("# Last notes before today").unwrap();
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
fn an_empty_week_is_empty_and_a_note_yesterday_moves_the_digest() {
    let (_home, paths, now) = home();
    let quiet = context(&paths, &now, "fake", "p").unwrap();
    assert!(quiet.is_empty(), "nothing to sum up");
    commit(
        &paths,
        NoteKind::Scrap,
        "2026-11-12T17:00:00Z",
        "Yesterday only.",
    );
    let busy = context(&paths, &now, "fake", "p").unwrap();
    assert!(
        !busy.is_empty(),
        "yesterday's last notes are worth a summary"
    );
    assert_ne!(quiet.digest, busy.digest);
}

#[test]
fn a_long_capture_reaches_the_agent_whole_in_every_section() {
    let (_home, paths, now) = home();
    let long = format!(
        "For tomorrow: send the extension to Michael, {}check CI, and last, watch the reporting release.",
        "review the relay patch, ".repeat(7)
    );
    assert_eq!(long.len(), 261);
    for created in [
        "2026-11-13T08:00:00Z",
        "2026-11-12T22:27:00Z",
        "2026-11-09T10:00:00Z",
    ] {
        commit(&paths, NoteKind::Scrap, created, &long);
    }
    let prompt = prompt(&paths, &now);
    assert_eq!(prompt.matches(long.as_str()).count(), 3, "{prompt}");
}

#[test]
fn the_last_day_with_captures_is_its_own_section_before_the_background() {
    let (_home, paths, now) = home();
    commit(
        &paths,
        NoteKind::Scrap,
        "2026-11-10T09:00:00Z",
        "An older capture.",
    );
    commit(
        &paths,
        NoteKind::Scrap,
        "2026-11-11T09:00:00Z",
        "Shipped the relay.",
    );
    commit(
        &paths,
        NoteKind::Scrap,
        "2026-11-11T22:27:00Z",
        "For tomorrow: call the bank.",
    );
    commit(
        &paths,
        NoteKind::AgentSession,
        "2026-11-12T12:00:00Z",
        SESSION,
    );
    let prompt = prompt(&paths, &now);
    let (_, last) = prompt.split_once("# Last notes before today").unwrap();
    let (last, background) = last.split_once("# Earlier").unwrap();
    assert!(
        last.contains("- Wed 11 Nov 09:00 captured: Shipped the relay.\n"),
        "{prompt}"
    );
    assert!(
        last.contains("- Wed 11 Nov 22:27 captured: For tomorrow: call the bank.\n"),
        "{prompt}"
    );
    assert!(background.contains("An older capture."), "{prompt}");
    assert!(
        background.contains("Java 17 RCE"),
        "a session note stays background: {prompt}"
    );
}

#[test]
fn a_note_made_after_now_is_left_out() {
    let (_home, paths, now) = home();
    commit(
        &paths,
        NoteKind::Scrap,
        "2026-11-13T08:59:00Z",
        "Before now.",
    );
    commit(
        &paths,
        NoteKind::Scrap,
        "2026-11-13T09:01:00Z",
        "After now.",
    );
    let prompt = prompt(&paths, &now);
    assert!(prompt.contains("Before now."), "{prompt}");
    assert!(!prompt.contains("After now."), "{prompt}");
}

#[test]
fn the_oldest_background_is_left_out_whole_when_the_budget_runs_out() {
    let (_home, paths, now) = home();
    commit(&paths, NoteKind::Scrap, "2026-11-13T08:00:00Z", "Today.");
    let filler = "word ".repeat(1_000);
    for day in 6..=12 {
        for hour in 10..=12 {
            let created = format!("2026-11-{day:02}T{hour}:00:00Z");
            commit(
                &paths,
                NoteKind::Scrap,
                &created,
                &format!("{day}-{hour} {filler}"),
            );
        }
    }
    let prompt = prompt(&paths, &now);
    assert!(prompt.len() <= MAX_CONTEXT + 1_000, "{}", prompt.len());
    assert!(prompt.contains("- 08:00 captured: Today.\n"));
    assert!(
        prompt.contains("12-12 "),
        "the newest earlier capture stays"
    );
    assert!(!prompt.contains("6-10 "), "the oldest one goes");
    for line in prompt.lines().filter(|line| line.contains(" captured: ")) {
        assert!(
            line.ends_with("Today.") || line.ends_with("word"),
            "cut: {line}"
        );
    }
}
