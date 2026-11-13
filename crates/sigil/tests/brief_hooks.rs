use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};
use sigil_core::{Config, NoteKind, Parsed, Paths, Store};

const SLOT: &str = "2026-11-09T08:30:00-06:00";
const NOW: &str = "2026-11-09T09:05[America/Chicago]";
const REPLY: &str = "## Shipped\n- Fixed router race.\n\n## Waiting\n- Needs a review.\n\n## Next\n- Run the tests.\n\n## Summary\n- Fixed router race.\n- A review is pending.\n";

fn invoke(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sigil"))
        .args(args)
        .env("SIGIL_HOME", home)
        .env("SIGIL_NOW", NOW)
        .env("TZ", "America/Chicago")
        .output()
        .unwrap()
}

fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn configure(home: &Path, args: &[&str]) -> Paths {
    configure_agent(home, sigil_acp::fake_agent_path(), args)
}

fn configure_agent(home: &Path, path: &Path, args: &[&str]) -> Paths {
    let settings = json!({
        "agents": [{
            "id": "fake",
            "command": path,
            "args": args,
        }],
    });
    std::fs::write(home.join("config.yaml"), settings.to_string()).unwrap();
    success(invoke(
        home,
        &["hooks", "enable", "brief", "--agent", "fake"],
    ));
    Paths::new(home.to_owned(), &Config::default())
}

#[test]
fn firing_the_same_slot_keeps_one_brief_with_sections_and_summary() {
    let home = tempfile::tempdir().unwrap();
    let paths = configure(home.path(), &["--reply", REPLY]);
    for _ in 0..2 {
        success(invoke(
            home.path(),
            &["hooks", "fire", "brief", "--slot", SLOT],
        ));
    }
    let dir = paths.notes.join("briefs");
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert_eq!(files.len(), 1);
    let (_, parsed) = Store::new(paths).read(&dir.join("2026-11-09.md")).unwrap();
    let Parsed::Note(note) = parsed else {
        panic!("expected a brief note")
    };
    assert_eq!(note.kind, NoteKind::Brief);
    assert!(note.body.contains("## Shipped") && note.body.contains("## Next"));
    assert!(!note.body.contains("## Summary"));
    assert_eq!(
        note.extra.get("fired_by").unwrap().as_str(),
        Some("catch_up")
    );
    let summary = note.extra.get("summary").unwrap().as_sequence().unwrap();
    assert_eq!(summary[0].as_str(), Some("Fixed router race."));
    let runs = success(invoke(home.path(), &["hooks", "log", "brief", "--json"]));
    let run: Value = serde_json::from_str(runs.trim()).unwrap();
    assert_eq!(run["outcome"], "ok");
    assert_eq!(run["agent"], "fake");
    assert_eq!(run["output"], note.id.to_string());
}

#[test]
fn dry_run_uses_the_monday_window_without_invoking_the_agent() {
    let home = tempfile::tempdir().unwrap();
    let log = home.path().join("wire");
    let paths = configure(home.path(), &["--record", log.to_str().unwrap()]);
    for (name, time) in [
        ("Thursday", "2026-11-05T20:00:00-06:00"),
        ("Friday", "2026-11-06T12:00:00-06:00"),
        ("Saturday", "2026-11-07T12:00:00-06:00"),
        ("Sunday", "2026-11-08T12:00:00-06:00"),
        ("Monday", "2026-11-09T00:00:00-06:00"),
    ] {
        let mut note = sigil_core::Note::new(format!("{name} evidence"), sigil_core::Source::Cli);
        note.created = time.parse().unwrap();
        Store::new(paths.clone()).commit(&note).unwrap();
    }
    let prompt = success(invoke(
        home.path(),
        &["hooks", "fire", "brief", "--slot", SLOT, "--dry-run"],
    ));
    for day in ["Friday", "Saturday", "Sunday"] {
        assert!(prompt.contains(&format!("{day} evidence")));
    }
    for day in ["Thursday", "Monday"] {
        assert!(!prompt.contains(&format!("{day} evidence")));
    }
    assert!(!log.exists());
    assert!(!paths.state.join("runs").exists());
}

#[test]
fn a_hung_agent_times_out_without_saving_a_brief() {
    let home = tempfile::tempdir().unwrap();
    let pid_file = home.path().join("pid");
    let paths = configure_agent(
        home.path(),
        Path::new("/bin/sh"),
        &[
            "-c",
            r#"printf '%s' "$$" > "$1"; exec "$2" --hang"#,
            "fake-agent",
            pid_file.to_str().unwrap(),
            sigil_acp::fake_agent_path().to_str().unwrap(),
        ],
    );
    let hook = paths.hooks().join("brief.yaml");
    let yaml = std::fs::read_to_string(&hook)
        .unwrap()
        .replace("prompt: brief.md", "prompt: brief.md\n      timeout: 300ms");
    std::fs::write(hook, yaml).unwrap();
    let output = invoke(home.path(), &["hooks", "fire", "brief", "--slot", SLOT]);
    assert_eq!(output.status.code(), Some(1));
    let pid: i32 = std::fs::read_to_string(pid_file).unwrap().parse().unwrap();
    // SAFETY: signal zero only checks that the process no longer exists.
    assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ESRCH)
    );
    assert!(!paths.notes.join("briefs").exists());
    let runs = success(invoke(home.path(), &["hooks", "log", "brief", "--json"]));
    let run: Value = serde_json::from_str(runs.trim()).unwrap();
    assert_eq!(run["outcome"], "timed_out");
}

#[test]
fn unattended_cwd_outside_notes_is_rejected_before_the_agent_starts() {
    let home = tempfile::tempdir().unwrap();
    let log = home.path().join("wire");
    let paths = configure(home.path(), &["--record", log.to_str().unwrap()]);
    let hook = paths.hooks().join("brief.yaml");
    let yaml = std::fs::read_to_string(&hook)
        .unwrap()
        .replace("prompt: brief.md", "prompt: brief.md\n      cwd: ..");
    std::fs::write(hook, yaml).unwrap();
    let output = invoke(home.path(), &["hooks", "fire", "brief", "--slot", SLOT]);
    assert_eq!(output.status.code(), Some(1));
    assert!(!log.exists());
    let runs = success(invoke(home.path(), &["hooks", "log", "brief", "--json"]));
    let run: Value = serde_json::from_str(runs.trim()).unwrap();
    assert!(
        run["outcome"]["failed"]
            .as_str()
            .unwrap()
            .contains("inside notes/")
    );
}
