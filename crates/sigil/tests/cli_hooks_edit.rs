//! `sigil hooks new|show|set|enable|disable` as the binary runs them. Every run gets a temp
//! `SIGIL_HOME` and `HOME`; the binary is not in an app bundle, so nothing reaches launchd and
//! nothing is written to the real ~/Library/LaunchAgents.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const COMMENTED: &str = "\
# Mine: keep this line.
title: Standup
# Off until I say so.
enabled: false
trigger:
  schedule:
    # Weekday mornings.
    weekdays: [mon, tue]
    at: \"08:30\"
missed: skip
steps:
  # One step.
  - notify:
      title: \"hi\"
";

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Home {
        Home(tempfile::tempdir().unwrap())
    }

    fn hooks(&self) -> PathBuf {
        self.0.path().join("sigil/hooks")
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        std::fs::create_dir_all(self.hooks()).unwrap();
        let path = self.hooks().join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_sigil"))
            .env("SIGIL_HOME", self.0.path().join("sigil"))
            .env("HOME", self.0.path())
            .env("TZ", "UTC")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(out.status.success(), "{}", text(&out.stderr));
        text(&out.stdout)
    }

    fn no_launch_agents(&self) {
        assert!(!self.0.path().join("Library/LaunchAgents").exists());
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn comments(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|l| l.trim_start().starts_with('#'))
        .collect()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn a_new_hook_is_a_disabled_file_that_list_shows_and_a_second_one_is_refused() {
    let home = Home::new();
    let out = home.run(&["hooks", "new", "Evening wrap", "--template", "scheduled"]);
    assert!(out.status.success());
    let path = PathBuf::from(text(&out.stdout).trim());
    assert!(path.ends_with("hooks/evening-wrap.yaml") && path.exists());
    assert!(text(&out.stderr).contains("sigil hooks enable evening-wrap"));
    let list = home.ok(&["hooks", "list"]);
    assert!(
        list.contains("evening-wrap") && list.contains("disabled"),
        "{list}"
    );
    let again = home.run(&["hooks", "new", "Evening wrap"]);
    assert_eq!(again.status.code(), Some(1));
    home.no_launch_agents();
}

#[test]
fn enable_and_disable_keep_every_comment() {
    let home = Home::new();
    let path = home.write("standup.yaml", COMMENTED);
    home.ok(&["hooks", "enable", "standup"]);
    assert!(
        home.ok(&["hooks", "show", "standup"])
            .contains("enabled   true")
    );
    assert_eq!(comments(&read(&path)), comments(COMMENTED));
    home.ok(&["hooks", "disable", "standup"]);
    assert!(
        home.ok(&["hooks", "show", "standup"])
            .contains("enabled   false")
    );
    assert_eq!(comments(&read(&path)), comments(COMMENTED));
    home.no_launch_agents();
}

#[test]
fn set_changes_what_show_prints() {
    let home = Home::new();
    home.write("standup.yaml", COMMENTED);
    for (field, value, shown) in [
        ("at", "09:15", "at        09:15"),
        ("weekdays", "mon,wed", "mon"),
        ("missed", "12h", "12h"),
        ("title", "X marks", "X marks (standup)"),
    ] {
        let line = home.ok(&["hooks", "set", "standup", field, value]);
        assert!(line.starts_with(&format!("{field} = ")), "{line}");
        let show = home.ok(&["hooks", "show", "standup"]);
        assert!(show.contains(shown), "{field}: {show}");
    }
    let show = home.ok(&["hooks", "show", "standup"]);
    assert!(show.contains("wed") && !show.contains("tue"), "{show}");
    assert!(show.contains("notify"));
    home.no_launch_agents();
}

#[test]
fn a_refused_value_exits_1_and_leaves_the_file_byte_identical() {
    let home = Home::new();
    let path = home.write("standup.yaml", COMMENTED);
    let out = home.run(&["hooks", "set", "standup", "at", "25:99"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("25:99"));
    assert_eq!(read(&path), COMMENTED);
}

#[test]
fn an_unknown_field_exits_2_and_lists_the_names() {
    let home = Home::new();
    home.write("standup.yaml", COMMENTED);
    let out = home.run(&["hooks", "set", "standup", "colour", "red"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("weekdays"));
}

#[test]
fn an_unknown_hook_exits_1_and_names_the_file() {
    let home = Home::new();
    for args in [
        &["hooks", "enable", "ghost"][..],
        &["hooks", "disable", "ghost"],
        &["hooks", "show", "ghost"],
        &["hooks", "set", "ghost", "title", "x"],
    ] {
        let out = home.run(args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        let err = text(&out.stderr);
        assert!(
            err.contains("ghost.yaml") && err.lines().count() == 1,
            "{err}"
        );
    }
}

#[test]
fn a_schedule_field_on_a_manual_hook_is_refused() {
    let home = Home::new();
    let path = home.write(
        "manual.yaml",
        "title: M\ntrigger: manual\nsteps:\n  - notify:\n      title: x\n",
    );
    let before = read(&path);
    let out = home.run(&["hooks", "set", "manual", "at", "09:00"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(read(&path), before);
}

#[test]
fn enabling_a_hook_with_an_agent_step_warns_about_the_provider() {
    let home = Home::new();
    let path = home.write(
        "ask.yaml",
        "title: Ask\nenabled: false\ntrigger: manual\nsteps:\n  - run_agent:\n      agent: claude\n      prompt: ask.md\n",
    );
    let out = home.run(&["hooks", "enable", "ask"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("claude's provider"));
    assert!(read(&path).contains("enabled: true"));

    home.ok(&["hooks", "disable", "ask"]);
    let set_on = home.run(&["hooks", "set", "ask", "enabled", "true"]);
    assert!(set_on.status.success(), "{}", text(&set_on.stderr));
    assert!(
        text(&set_on.stdout).contains("claude's provider"),
        "set enabled true warns like enable does: {}",
        text(&set_on.stdout)
    );

    let bad_agent = home.run(&["hooks", "set", "ask", "agent", "nobody"]);
    assert_eq!(bad_agent.status.code(), Some(1));
    assert!(text(&bad_agent.stderr).contains("no agent nobody"));

    let show = home.ok(&["hooks", "show", "ask"]);
    assert!(show.contains("run_agent claude (ask.md)"), "{show}");
    assert!(!show.contains("PromptRef"), "{show}");
}
