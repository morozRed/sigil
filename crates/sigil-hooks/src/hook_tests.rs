use super::*;

const FIXTURE: &str = include_str!("../tests/fixtures/daily-note.yaml");

fn hooks_dir(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp dir");
    for (name, text) in files {
        std::fs::write(dir.path().join(name), text).expect("write hook");
    }
    dir
}

#[test]
fn bad_hook_does_not_hide_good_hooks() {
    let broken = "title: Broken\ntrigger: manual\nsteps: [\n  - notify: {title: x}\n";
    let dir = hooks_dir(&[("daily-note.yaml", FIXTURE), ("broken.yaml", broken)]);
    let loaded = Hooks::load(dir.path());
    let ids: Vec<&str> = loaded.hooks.iter().map(|hook| hook.id.as_str()).collect();
    assert_eq!(ids, ["daily-note"]);
    assert_eq!(loaded.errors.len(), 1);
    let error = loaded.errors[0].to_string();
    assert!(error.contains("broken.yaml"), "names the file: {error}");
    assert!(error.contains("line 4"), "names the line: {error}");
    assert!(loaded.error_for("broken").is_some());
}

#[test]
fn unknown_yaml_key_is_an_error_naming_the_key() {
    let id: HookId = "typo".parse().unwrap();
    let top = parse(id.clone(), "title: T\ntrigger: manual\nstep: []\n").unwrap_err();
    assert!(top.contains("`step`"), "{top}");
    let nested =
        "title: T\ntrigger: manual\nsteps:\n  - save_note:\n      path: a.md\n      tempalte: x\n";
    let nested = parse(id, nested).unwrap_err();
    assert!(nested.contains("`tempalte`"), "{nested}");
    assert!(nested.contains("line 6"), "{nested}");
}

#[test]
fn fixture_is_a_daily_save_note_hook() {
    let hook = parse("daily-note".parse().unwrap(), FIXTURE).expect("the fixture parses");
    assert!(hook.enabled);
    assert!(matches!(hook.trigger, Trigger::Schedule(_)));
    let [Action::SaveNote { path, kind, .. }] = &hook.steps[..] else {
        panic!("one save_note step: {:?}", hook.steps);
    };
    assert_eq!(*kind, NoteKind::HookOutput);
    let date = |name: &str| (name == "date").then(|| "2026-11-09".to_owned());
    assert_eq!(
        path.template().expand(date).as_deref(),
        Ok("daily/2026-11-09.md")
    );
}

#[test]
fn note_path_must_stay_under_notes() {
    for path in [
        "../out.md",
        "/tmp/out.md",
        "daily/{{date}}.txt",
        "a/../../b.md",
    ] {
        let text =
            format!("title: T\ntrigger: manual\nsteps:\n  - save_note: {{path: '{path}'}}\n");
        assert!(
            parse("t".parse().unwrap(), &text).is_err(),
            "{path} is refused"
        );
    }
}

#[test]
fn missed_policy_reads_a_duration() {
    let text = "title: T\ntrigger: manual\nmissed: {catch_up_within: 90m}\nsteps:\n  - notify: {title: x}\n";
    let hook = parse("t".parse().unwrap(), text).expect("parses");
    assert_eq!(
        hook.missed,
        MissedPolicy::CatchUpWithin(Duration::from_secs(5400))
    );
}

#[test]
fn missed_window_defaults_to_twelve_hours() {
    let hook = parse("daily-note".parse().unwrap(), FIXTURE).expect("the fixture parses");
    assert_eq!(
        hook.missed,
        MissedPolicy::CatchUpWithin(Duration::from_secs(12 * 60 * 60))
    );
}

#[test]
fn yml_file_is_an_error_naming_the_file() {
    let dir = hooks_dir(&[("daily-note.yaml", FIXTURE), ("brief.yml", FIXTURE)]);
    let loaded = Hooks::load(dir.path());
    let ids: Vec<&str> = loaded.hooks.iter().map(|hook| hook.id.as_str()).collect();
    assert_eq!(ids, ["daily-note"]);
    let error = loaded.error_for("brief").expect("brief.yml is reported");
    let error = error.to_string();
    assert!(error.contains("brief.yml"), "names the file: {error}");
    assert!(error.contains("rename it to brief.yaml"), "{error}");
}

#[test]
fn extension_matches_in_any_case() {
    let dir = hooks_dir(&[("loud.YAML", FIXTURE), ("short.YML", FIXTURE)]);
    let loaded = Hooks::load(dir.path());
    let ids: Vec<&str> = loaded.hooks.iter().map(|hook| hook.id.as_str()).collect();
    assert_eq!(ids, ["loud"]);
    let error = loaded.error_for("short").expect("short.YML is reported");
    let error = error.to_string();
    assert!(error.contains("short.YML"), "names the file: {error}");
    assert!(error.contains("rename it to short.yaml"), "{error}");
}
