//! What other programs read from Sigil: `sigil summary --json` and `--no-refresh`,
//! `sigil search --stream`, and a note's inline `#tags` and app reaching the summary's prompt.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

const NOW: &str = "2026-11-13T12:00:00Z";
const NOTES: [(&str, &str); 4] = [
    ("01KA0000000000000000000001", "relay deploy"),
    ("01KA0000000000000000000002", "relay retry policy"),
    ("01KA0000000000000000000003", "billing deploy"),
    ("01KA0000000000000000000004", "old relay deploy"),
];

fn note(home: &Path, id: &str, head: &str, body: &str) {
    let text = format!(
        "---\nschema: 1\nid: {id}\ncreated: 2026-11-13T09:00:00Z\nkind: scrap\nsource: cli\n{head}---\n{body}\n"
    );
    std::fs::write(home.join("notes/inbox").join(format!("{id}.md")), text).unwrap();
}

/// Four notes and a saved state: `Relay` cites the first two, `Relay v1` (parked) the fourth and
/// `Billing` the third. Every note counts as read at its creation.
fn home(name: &str) -> PathBuf {
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("notes/inbox")).unwrap();
    for (id, body) in NOTES {
        note(&home, id, "", body);
    }
    let cite = |at: usize| json!({"key": {"id": NOTES[at].0}, "at": "2026-11-13T09:00:00Z", "author": "user"});
    let reduced: Vec<Value> = NOTES
        .iter()
        .map(|(id, _)| json!({"key": {"id": id}, "stamp": "2026-11-13T09:00:00Z"}))
        .collect();
    let thread = |id: u32, title: &str, stream: u32, cites: Vec<Value>| {
        json!({"id": id, "title": title, "status": "open", "with": "you", "stream": stream,
            "next": null, "due": "2026-11-14", "cites": cites})
    };
    let state = json!({
        "format": 6, "updated": "2026-11-13T09:30:00Z", "reduced": reduced,
        "attempted": null, "next_thread": 4, "next_stream": 4, "focus": null, "plan": null,
        "streams": [
            {"id": 1, "name": "Relay", "gist": "deploy next"},
            {"id": 2, "name": "Billing", "gist": null},
            {"id": 3, "name": "Relay v1", "gist": null, "status": "parked"}
        ],
        "threads": [
            thread(1, "Deploy the relay", 1, vec![cite(0), cite(1)]),
            thread(2, "Billing deploy", 2, vec![cite(2)]),
            thread(3, "Retire the old relay", 3, vec![cite(3)]),
        ]
    });
    std::fs::create_dir_all(home.join("state/summary")).unwrap();
    std::fs::write(home.join("state/summary/state.json"), state.to_string()).unwrap();
    home
}

fn sigil(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sigil"))
        .env("SIGIL_HOME", home)
        .env("SIGIL_LOGIN_PATH", "off")
        .env("SIGIL_NOW", NOW)
        .env("TZ", "UTC")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("sigil runs")
}

fn stdout(home: &Path, args: &[&str]) -> String {
    let out = sigil(home, args);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {stderr}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn parsed(home: &Path, args: &[&str]) -> Value {
    serde_json::from_str(&stdout(home, args)).unwrap()
}

fn first_lines(hits: &Value) -> Vec<&str> {
    let mut lines: Vec<&str> = hits
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["first_line"].as_str().unwrap())
        .collect();
    lines.sort_unstable();
    lines
}

#[test]
fn no_refresh_prints_the_saved_summary_without_an_agent_and_writes_nothing() {
    let home = home("cli-v6-no-refresh");
    let file = home.join("state/summary/state.json");
    let before = std::fs::read_to_string(&file).unwrap();
    let text = stdout(&home, &["summary", "--no-refresh"]);
    assert!(
        text.contains("Relay · due tomorrow\n  deploy next\n"),
        "{text}"
    );
    assert!(text.contains("Parked: Relay v1\n"), "{text}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    assert!(!home.join("state/summary/lock").exists());

    // A deleted note leaves what is printed, and the file stays as it was.
    std::fs::remove_file(home.join(format!("notes/inbox/{}.md", NOTES[2].0))).unwrap();
    let text = stdout(&home, &["summary", "--no-refresh"]);
    assert!(!text.contains("Billing"), "{text}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);

    for flag in ["--rebuild", "--context-only"] {
        assert!(
            !sigil(&home, &["summary", "--no-refresh", flag])
                .status
                .success()
        );
    }
    let at = ["summary", "--no-refresh", "--at", "2026-11-13 09:00"];
    assert!(!sigil(&home, &at).status.success());
}

#[test]
fn json_names_every_stream_and_thread_with_its_cites() {
    let home = home("cli-v6-json");
    let summary = parsed(&home, &["summary", "--json", "--no-refresh"]);
    for key in [
        "as_of", "updated", "headline", "waiting", "streams", "parked", "landed", "resting",
    ] {
        assert!(summary.get(key).is_some(), "{key}: {summary}");
    }
    assert_eq!(summary["as_of"], "09:30");
    assert_eq!(summary["updated"], "2026-11-13T09:30:00Z");
    let relay = summary["streams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|stream| stream["id"] == "s1")
        .unwrap();
    assert_eq!(relay["name"], "Relay");
    assert_eq!(relay["gist"], "deploy next");
    assert_eq!(relay["status"], "active");
    assert_eq!(relay["meta"], "due tomorrow");
    let thread = &relay["threads"][0];
    assert_eq!(thread["id"], "t1");
    assert_eq!(thread["title"], "Deploy the relay");
    assert_eq!(thread["status"], "open");
    assert_eq!(thread["with"], "you");
    assert_eq!(thread["due"], "2026-11-14");
    assert_eq!(thread["meta"], "due tomorrow");
    assert_eq!(thread["detail"], "2 notes · Fri");
    assert!(thread["latest_capture"]["id"].is_string(), "{thread}");
    assert_eq!(thread["cites"].as_array().unwrap().len(), 2);
    assert_eq!(thread["cites"][0]["author"], "user");
    assert_eq!(summary["parked"][0]["name"], "Relay v1");
    assert_eq!(summary["parked"][0]["status"], "parked");
    assert_eq!(summary["parked"][0]["threads"][0]["id"], "t3");
}

#[test]
fn search_by_stream_keeps_only_the_notes_its_threads_cite() {
    let home = home("cli-v6-search");
    let hits = |args: &[&str]| {
        let args: Vec<&str> = ["search", "--json"].iter().chain(args).copied().collect();
        parsed(&home, &args)
    };
    // The full name wins over names that only contain it.
    assert_eq!(
        first_lines(&hits(&["--stream", "relay"])),
        ["relay deploy", "relay retry policy"]
    );
    assert_eq!(
        first_lines(&hits(&["--stream", "ELA"])),
        ["old relay deploy", "relay deploy", "relay retry policy"]
    );
    assert_eq!(
        first_lines(&hits(&["--stream", "relay", "deploy"])),
        ["relay deploy"]
    );
    // The limit counts hits of the stream, not hits the stream then drops.
    assert_eq!(
        hits(&["--stream", "billing", "--limit", "1"])
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let text = stdout(&home, &["search", "--stream", "billing"]);
    assert!(text.contains("billing deploy"), "{text}");
    assert!(!text.contains("relay"), "{text}");

    let out = sigil(&home, &["search", "--stream", "nowhere"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("no stream matches \"nowhere\""), "{stderr}");

    std::fs::remove_file(home.join("state/summary/state.json")).unwrap();
    let out = sigil(&home, &["search", "--stream", "relay"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no streams yet"));
}

#[test]
fn added_tags_and_a_captures_app_reach_the_summary_prompt() {
    let home = home("cli-v6-add");
    std::fs::remove_dir_all(home.join("state")).unwrap();
    let path = stdout(
        &home,
        &[
            "add",
            "--tag",
            "ui",
            "profile the list #Perf #ui, see https://a.b/#frag and #12",
        ],
    );
    let saved = std::fs::read_to_string(home.join(path.trim())).unwrap();
    assert!(saved.contains("\ntags:\n- ui\n- perf\n"), "{saved}");
    note(
        &home,
        "01KA0000000000000000000009",
        "intent: todo\ntags:\n- perf\ncontext:\n  app: Cursor\n  bundle_id: com.example.cursor\n",
        "fix slow virtual list",
    );
    // `add` stamps the real clock, so the prompt is asked for a time past it.
    let prompt = stdout(
        &home,
        &["summary", "--at", "2099-01-01 00:00", "--context-only"],
    );
    assert!(
        prompt.contains("captured [Cursor · todo · #perf]: fix slow virtual list\n"),
        "{prompt}"
    );
    assert!(
        prompt.contains("captured [#ui #perf]: profile the list"),
        "{prompt}"
    );
}
