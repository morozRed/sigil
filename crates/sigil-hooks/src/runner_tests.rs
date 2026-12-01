use std::path::Path;

use sigil_core::{Config, Parsed, Store};

use super::*;
use crate::hook::parse;
use crate::runlog::FiredBy;

const FIXTURE: &str = include_str!("../tests/fixtures/daily-note.yaml");

fn paths_in(dir: &Path) -> Paths {
    let paths = Paths::new(dir.to_owned(), &Config::default());
    paths.ensure().unwrap();
    paths
}

fn monday_morning() -> Zoned {
    "2026-11-09T09:15[America/Chicago]".parse().unwrap()
}

fn hook(id: &str, yaml: &str) -> Hook {
    parse(id.parse().unwrap(), yaml).expect("hook parses")
}

#[test]
fn daily_note_writes_its_dated_note_and_one_record() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let daily = hook("daily-note", FIXTURE);

    let ran = run_manual_at(&paths, &daily, &monday_morning()).unwrap();

    let note = paths.notes.join("daily/2026-11-09.md");
    assert_eq!(ran.notes, std::slice::from_ref(&note));
    let (_, parsed) = Store::new(paths.clone()).read(&note).unwrap();
    let Parsed::Note(saved) = parsed else {
        panic!("the note has frontmatter: {parsed:?}");
    };
    assert_eq!(saved.kind, NoteKind::HookOutput);
    assert_eq!(saved.source, Source::Hook(daily.id.clone()));
    assert_eq!(
        saved.body,
        "# 2026-11-09\n\nOpened by the daily-note hook at 09:15.\n"
    );

    let records = RunLog::new(&paths).records(&daily.id);
    assert_eq!(records.records, std::slice::from_ref(&ran.record));
    let record = &records.records[0];
    assert_eq!(record.fired_by, FiredBy::Manual);
    assert_eq!(record.outcome, RunOutcome::Ok);
    assert_eq!(record.output, Some(saved.id));
    assert!(record.finished.is_some());
}

#[test]
fn second_run_on_one_day_keeps_both_notes() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let daily = hook("daily-note", FIXTURE);

    let first = run_manual_at(&paths, &daily, &monday_morning()).unwrap();
    let second = run_manual_at(&paths, &daily, &monday_morning()).unwrap();

    assert_ne!(first.notes, second.notes);
    assert!(
        first
            .notes
            .iter()
            .chain(&second.notes)
            .all(|note| note.is_file())
    );
    assert_eq!(RunLog::new(&paths).records(&daily.id).records.len(), 2);
}

#[test]
fn missing_variable_fails_naming_it_and_writes_no_note() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    let yaml = "title: T\ntrigger: manual\nsteps:\n  - save_note:\n      path: x/{{date}}.md\n      template: 'hi {{weather}}'\n";
    let broken = hook("broken", yaml);

    let ran = run_manual_at(&paths, &broken, &monday_morning()).unwrap();

    let RunOutcome::Failed(why) = &ran.record.outcome else {
        panic!("the run fails: {:?}", ran.record.outcome);
    };
    assert!(why.contains("weather"), "{why}");
    assert!(ran.notes.is_empty());
    assert!(!paths.notes.join("x").exists(), "no note and no folder");
    assert_eq!(
        RunLog::new(&paths).records(&broken.id).records,
        [ran.record]
    );
}

#[test]
fn run_agent_is_unsupported_and_stops_the_run() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    std::fs::write(paths.prompts().join("standup.md"), "Describe the notes.").unwrap();
    let yaml = "title: T\ntrigger: manual\nsteps:\n  - run_agent: {agent: claude, prompt: standup.md}\n  - save_note: {path: after.md}\n";
    let ran = run_manual_at(&paths, &hook("agent", yaml), &monday_morning()).unwrap();
    assert!(matches!(&ran.record.outcome, RunOutcome::Failed(why) if why.contains("run_agent")));
    assert!(
        !paths.notes.join("after.md").exists(),
        "later steps do not run"
    );
}

#[test]
fn an_unknown_variable_in_a_later_step_prevents_launch() {
    struct NoLaunch;
    impl Runtime for NoLaunch {
        fn ask(&self, _: AgentRequest<'_>) -> Result<String, AgentFailure> {
            panic!("the agent must not launch")
        }
        fn notify(&self, _: Notice<'_>) -> Result<(), String> {
            panic!("no notification should post")
        }
    }
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    std::fs::write(paths.prompts().join("standup.md"), "Describe the notes.").unwrap();
    let yaml = "title: T\ntrigger: manual\nsteps:\n  - run_agent: {agent: claude, prompt: standup.md}\n  - save_note: {path: after.md, template: '{{weather}}'}\n";
    let ran = run_manual_with(&paths, &hook("agent", yaml), &monday_morning(), &NoLaunch).unwrap();
    assert!(matches!(&ran.record.outcome, RunOutcome::Failed(why) if why.contains("weather")));
}

#[test]
fn agent_reply_expands_inside_larger_save_note_templates_verbatim() {
    struct Reply(&'static str);
    impl Runtime for Reply {
        fn ask(&self, _: AgentRequest<'_>) -> Result<String, AgentFailure> {
            Ok(self.0.to_owned())
        }
        fn notify(&self, _: Notice<'_>) -> Result<(), String> {
            Ok(())
        }
    }
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    std::fs::write(paths.prompts().join("standup.md"), "Describe the notes.").unwrap();
    let yaml = "title: T\ntrigger: manual\nsteps:\n  - run_agent: {agent: claude, prompt: standup.md}\n  - save_note:\n      path: daily/{{date}}.md\n      template: \"# Daily {{date}}\\n\\n{{ agent.reply }}\\n\"\n";
    let runtime = Reply("Talked about {{weather}} and {{date}}.");
    let ran = run_manual_with(&paths, &hook("agent", yaml), &monday_morning(), &runtime).unwrap();
    assert_eq!(ran.record.outcome, RunOutcome::Ok);
    let (_, parsed) = Store::new(paths.clone()).read(&ran.notes[0]).unwrap();
    let Parsed::Note(saved) = parsed else {
        panic!("expected note");
    };
    assert_eq!(
        saved.body,
        "# Daily 2026-11-09\n\nTalked about {{weather}} and {{date}}.\n"
    );

    let no_agent = "title: T\ntrigger: manual\nsteps:\n  - save_note:\n      path: bad.md\n      template: \"# Daily {{date}}\\n\\n{{agent.reply}}\"\n";
    let failed =
        run_manual_with(&paths, &hook("bad", no_agent), &monday_morning(), &runtime).unwrap();
    assert!(
        matches!(&failed.record.outcome, RunOutcome::Failed(why) if why.contains("earlier run_agent")),
        "{:?}",
        failed.record.outcome
    );
}
