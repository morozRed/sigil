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
    assert_eq!(path.expand(date).as_deref(), Ok("daily/2026-11-09.md"));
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
fn hidden_note_paths_are_refused_before_a_hook_runs() {
    for path in [
        ".draft/saved.md",
        "daily/.draft/saved.md",
        "daily/.saved.md",
    ] {
        let text =
            format!("title: T\ntrigger: manual\nsteps:\n  - save_note: {{path: '{path}'}}\n");
        let error = parse("t".parse().unwrap(), &text).unwrap_err();
        assert!(error.contains(path) && error.contains("hidden"), "{error}");
    }
}

#[test]
fn a_note_path_is_validated_after_expansion() {
    let path = PathTemplate::try_from("daily/{{name}}.md".to_owned()).unwrap();
    for name in [".hidden", "../elsewhere"] {
        assert!(path.expand(|_| Some(name.to_owned())).is_err());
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
    let dir = hooks_dir(&[("daily-note.yaml", FIXTURE), ("standup.yml", FIXTURE)]);
    let loaded = Hooks::load(dir.path());
    let ids: Vec<&str> = loaded.hooks.iter().map(|hook| hook.id.as_str()).collect();
    assert_eq!(ids, ["daily-note"]);
    let error = loaded
        .error_for("standup")
        .expect("standup.yml is reported");
    let error = error.to_string();
    assert!(error.contains("standup.yml"), "names the file: {error}");
    assert!(error.contains("rename it to standup.yaml"), "{error}");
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

#[test]
fn a_broken_canonical_file_wins_over_mixed_case_duplicates() {
    let canonical = hooks_dir(&[("standup.yaml", "title: [broken")]);
    let mixed = hooks_dir(&[("standup.YAML", FIXTURE)]);
    let lower_path = canonical.path().join("standup.yaml");
    let upper_path = mixed.path().join("standup.YAML");
    let (files, errors) = load_files_from([upper_path.clone(), lower_path.clone()]);

    assert!(files.is_empty());
    assert_eq!(errors.len(), 2);
    let loaded = Hooks {
        hooks: Vec::new(),
        errors,
    };
    let primary = loaded.error_for("standup").unwrap();
    assert_eq!(primary.path, lower_path);
    let duplicate = loaded
        .errors
        .iter()
        .find(|error| error.is_duplicate())
        .unwrap();
    assert_eq!(duplicate.path, upper_path);
    assert!(duplicate.reason.contains("standup.yaml"));
    assert!(
        duplicate
            .reason
            .contains("rename it to a different hook ID")
    );
}

#[test]
fn mixed_case_duplicates_use_lexical_filename_order() {
    let first = hooks_dir(&[("standup.YAML", FIXTURE)]);
    let second = hooks_dir(&[("standup.Yaml", "title: [broken")]);
    let first_path = first.path().join("standup.YAML");
    let second_path = second.path().join("standup.Yaml");
    let (files, errors) = load_files_from([second_path.clone(), first_path.clone()]);

    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, first_path);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].path, second_path);
    assert!(errors[0].is_duplicate());
}

fn load_within(dir: &std::path::Path) -> Hooks {
    let (sent, received) = std::sync::mpsc::channel();
    let dir = dir.to_owned();
    std::thread::spawn(move || {
        let _ = sent.send(Hooks::load(&dir));
    });
    received
        .recv_timeout(Duration::from_secs(5))
        .expect("Hooks::load blocked on a file that is not a regular file")
}

fn make_fifo(path: &std::path::Path) {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    let made = unsafe { libc::mkfifo(name.as_ptr(), 0o600) };
    assert_eq!(made, 0, "mkfifo: {}", std::io::Error::last_os_error());
}

fn assert_one_error_beside_good_hook(loaded: &Hooks, file: &str, reason: &str) {
    let ids: Vec<&str> = loaded.hooks.iter().map(|hook| hook.id.as_str()).collect();
    assert_eq!(ids, ["daily-note"]);
    assert_eq!(loaded.errors.len(), 1, "{:?}", loaded.errors);
    let error = loaded.errors[0].to_string();
    assert!(error.contains(file), "names the file: {error}");
    assert!(error.contains(reason), "says why: {error}");
}

#[test]
fn fifo_named_like_a_hook_is_one_error_and_never_blocks() {
    let dir = hooks_dir(&[("daily-note.yaml", FIXTURE)]);
    make_fifo(&dir.path().join("x.yaml"));
    let loaded = load_within(dir.path());
    assert_one_error_beside_good_hook(&loaded, "x.yaml", "not a regular file");
    assert!(loaded.error_for("x").is_some());
}

#[test]
fn symlink_to_a_fifo_never_blocks() {
    let dir = hooks_dir(&[("daily-note.yaml", FIXTURE)]);
    let pipe = tempfile::tempdir().unwrap();
    make_fifo(&pipe.path().join("pipe"));
    std::os::unix::fs::symlink(pipe.path().join("pipe"), dir.path().join("x.yaml")).unwrap();
    let loaded = load_within(dir.path());
    assert_one_error_beside_good_hook(&loaded, "x.yaml", "not a regular file");
}

#[test]
fn directory_named_like_a_hook_is_one_error() {
    let dir = hooks_dir(&[("daily-note.yaml", FIXTURE)]);
    std::fs::create_dir(dir.path().join("y.yaml")).unwrap();
    let loaded = load_within(dir.path());
    assert_one_error_beside_good_hook(&loaded, "y.yaml", "not a regular file");
}

#[test]
fn symlink_loop_is_one_error() {
    let dir = hooks_dir(&[("daily-note.yaml", FIXTURE)]);
    std::os::unix::fs::symlink("b.yaml", dir.path().join("a.yaml")).unwrap();
    std::os::unix::fs::symlink("a.yaml", dir.path().join("b.yaml")).unwrap();
    let loaded = load_within(dir.path());
    let ids: Vec<&str> = loaded.hooks.iter().map(|hook| hook.id.as_str()).collect();
    assert_eq!(ids, ["daily-note"]);
    assert_eq!(loaded.errors.len(), 2, "{:?}", loaded.errors);
    assert!(loaded.error_for("a").is_some() && loaded.error_for("b").is_some());
}

#[test]
fn symlink_to_a_regular_file_still_loads() {
    let dir = hooks_dir(&[]);
    let target = tempfile::tempdir().unwrap();
    std::fs::write(target.path().join("real.yaml"), FIXTURE).unwrap();
    std::os::unix::fs::symlink(
        target.path().join("real.yaml"),
        dir.path().join("daily-note.yaml"),
    )
    .unwrap();
    let loaded = load_within(dir.path());
    assert_eq!(loaded.hooks.len(), 1);
    assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
}

#[test]
fn oversized_hook_file_is_one_error() {
    let padding = format!("\n# {}\n", "x".repeat(MAX_HOOK_BYTES as usize));
    let big = format!("{FIXTURE}{padding}");
    let dir = hooks_dir(&[("daily-note.yaml", FIXTURE), ("big.yaml", &big)]);
    let loaded = load_within(dir.path());
    assert_one_error_beside_good_hook(&loaded, "big.yaml", "larger than");
}

#[test]
fn hook_file_at_the_cap_still_loads() {
    let padding = "x".repeat(MAX_HOOK_BYTES as usize - FIXTURE.len() - 2);
    let text = format!("{FIXTURE}\n#{padding}");
    assert_eq!(text.len() as u64, MAX_HOOK_BYTES);
    let dir = hooks_dir(&[("daily-note.yaml", &text)]);
    let loaded = load_within(dir.path());
    assert_eq!(loaded.hooks.len(), 1, "{:?}", loaded.errors);
}
