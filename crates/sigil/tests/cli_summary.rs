//! `sigil summary --at` replays the Summary's prompt from the notes made by then.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn home(name: &str) -> PathBuf {
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&home);
    let inbox = home.join("notes/inbox");
    std::fs::create_dir_all(&inbox).unwrap();
    let notes = [
        (
            "01KA0000000000000000000001",
            "2026-11-12T22:27:00Z",
            "For tomorrow: call the bank, then ship the relay.",
        ),
        (
            "01KA0000000000000000000002",
            "2026-11-13T08:30:00Z",
            "Called the bank.",
        ),
        (
            "01KA0000000000000000000003",
            "2026-11-13T10:00:00Z",
            "Shipped the relay.",
        ),
    ];
    for (id, created, body) in notes {
        let text = format!(
            "---\nschema: 1\nid: {id}\ncreated: {created}\nkind: scrap\nsource: cli\n---\n{body}\n"
        );
        std::fs::write(inbox.join(format!("{id}.md")), text).unwrap();
    }
    home
}

fn summary(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_HOME", home)
        .env("TZ", "UTC")
        .arg("summary")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("sigil runs")
}

#[test]
fn context_only_prints_the_prompt_as_of_a_local_time_and_caches_nothing() {
    let home = home("cli-summary-replay");
    let out = summary(&home, &["--at", "2026-11-13 09:00", "--context-only"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let (_, today) = stdout.split_once("# Today").unwrap();
    let (today, last) = today.split_once("# Last notes before today").unwrap();
    assert!(
        today.contains("- 08:30 captured: Called the bank.\n"),
        "{stdout}"
    );
    assert!(
        last.contains(
            "- Thu 12 Nov 22:27 captured: For tomorrow: call the bank, then ship the relay.\n"
        ),
        "{stdout}"
    );
    assert!(!stdout.contains("Shipped the relay."), "{stdout}");
    assert!(!home.join("state/summary").exists());

    let rfc = summary(&home, &["--at", "2026-11-13T11:00:00Z", "--context-only"]);
    assert!(
        String::from_utf8_lossy(&rfc.stdout).contains("- 10:00 captured: Shipped the relay.\n")
    );
}

#[test]
fn asking_needs_a_summary_agent_and_a_bad_time_is_refused() {
    let home = home("cli-summary-refused");
    let out = summary(&home, &["--at", "2026-11-13 09:00"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("summary.agent"));
    let out = summary(&home, &["--at", "yesterday-ish", "--context-only"]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
}
