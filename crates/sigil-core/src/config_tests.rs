use super::*;

#[test]
fn default_file_parses_to_the_defaults() {
    assert_eq!(Config::parse(DEFAULT_FILE), Ok(Config::default()));
}

#[test]
fn commented_agent_example_parses() {
    let example: String = DEFAULT_FILE
        .lines()
        .skip_while(|line| *line != "# agents:")
        .take_while(|line| line.starts_with('#'))
        .map(|line| format!("{}\n", &line[2..]))
        .collect();
    let config = Config::parse(&example).expect("the example in the file is valid");
    let claude = &config.agents[0];
    assert_eq!(claude.id.as_str(), "claude");
    assert_eq!(
        claude.env["ANTHROPIC_API_KEY"],
        EnvValue::Secret {
            keychain: SecretRef {
                service: "sigil-notes".into(),
                account: "anthropic".into()
            }
        }
    );
    assert_eq!(
        claude.env["PATH"],
        EnvValue::Plain("/opt/homebrew/bin:/usr/bin:/bin".into())
    );
    assert_eq!(claude.policy, PermissionPolicy::NotesAndCwd);
}

#[test]
fn missing_sections_keep_their_defaults() {
    let config = Config::parse("hotkey: ctrl+alt+cmd+space\n").expect("parses");
    assert_eq!(config.hotkey, "ctrl+alt+cmd+space");
    assert_eq!(config.hint, Config::default().hint);
    assert_eq!(config.summary.refresh_minutes, 10);
    assert_eq!(Config::parse(""), Ok(Config::default()));
}

#[test]
fn a_misspelled_key_is_an_error_not_a_silent_default() {
    let error = Config::parse("notes-dir: ~/Notes\n").expect_err("typo");
    assert!(error.contains("notes-dir"), "{error}");
}

#[test]
fn load_names_the_file_when_it_does_not_parse() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yaml");
    std::fs::write(&path, "hint: [not, a, mapping]\n").expect("write");
    let error = Config::load(&path).expect_err("bad hint").to_string();
    assert!(error.contains(&path.display().to_string()), "{error}");
}
