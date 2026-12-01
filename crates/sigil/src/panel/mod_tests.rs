use super::*;

const FILE: &str = "/home/x/config.yaml";

fn chord_from(yaml: &str) -> (String, Option<String>) {
    let config = Config::parse(yaml).expect("config parses");
    chord(&config.hotkey, FILE)
}

#[test]
fn a_chord_rune_parses_is_kept() {
    assert_eq!(
        chord_from("hotkey: ctrl+alt+cmd+space\n"),
        ("ctrl+alt+cmd+space".to_owned(), None)
    );
}

#[test]
fn a_hotkey_rune_cannot_parse_falls_back_and_names_the_value_and_the_file() {
    for bad in ["cmd+shift+", "banana", "cmd+shift+space+x", "cmd+cmd+space"] {
        let (used, warning) = chord_from(&format!("hotkey: {bad}\n"));
        assert_eq!(used, "cmd+shift+space", "{bad}");
        let warning = warning.unwrap_or_else(|| panic!("no warning for {bad}"));
        assert!(warning.contains(bad) && warning.contains(FILE), "{warning}");
    }
}

#[test]
fn an_empty_or_null_hotkey_falls_back() {
    for yaml in [
        "hotkey:\n",
        "hotkey: \"\"\n",
        "hotkey: null\n",
        "hotkey: '  '\n",
    ] {
        let (used, warning) = chord_from(yaml);
        assert_eq!(used, "cmd+shift+space", "{yaml:?}");
        assert!(warning.is_some(), "{yaml:?}");
    }
}

#[test]
fn a_missing_hotkey_is_the_default_without_a_warning() {
    assert_eq!(
        chord_from("agents: []\n"),
        ("cmd+shift+space".to_owned(), None)
    );
}

#[test]
fn a_second_lock_on_one_home_is_refused_until_the_first_is_released() {
    let home = std::env::temp_dir().join(format!("sigil-lock-{}", std::process::id()));
    let paths = Paths::new(home.clone(), &Config::default());
    paths.ensure().expect("home");
    let first = lock_home(&paths).expect("first lock");
    let refused = lock_home(&paths).expect_err("second lock");
    assert!(refused.contains("another panel") && refused.contains(&home.display().to_string()));
    drop(first);
    lock_home(&paths).expect("lock after release");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_note_deleted_while_the_panel_stayed_open_is_not_opened() {
    let dir = std::env::temp_dir().join(format!("sigil-open-gone-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let note = dir.join("note.md");
    std::fs::write(&note, "a line\n").unwrap();

    let mut opened = Vec::new();
    assert!(open_if_present(&note, |path| opened.push(path)));
    assert_eq!(opened, std::slice::from_ref(&note));

    std::fs::remove_file(&note).unwrap();
    assert!(!open_if_present(&note, |path| opened.push(path)));
    assert_eq!(opened.len(), 1, "a missing note reaches no opener");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn opening_a_note_that_is_gone_forgets_its_pick_and_opens_nothing() {
    use rune::{Env, Runtime};

    let home = std::env::temp_dir().join(format!("sigil-open-forget-{}", std::process::id()));
    let mut state = super::motion_tests::host(&home);
    let missing = home.join("deleted.md");
    let row = |name: &str| super::tabs::notes::Row {
        path: home.join(name),
        id: None,
        key: name.to_owned(),
        time: "09:00".to_owned(),
        text: name.to_owned(),
    };
    state
        .panel
        .tabs
        .notes
        .show(super::tabs::notes::Day::today(vec![
            row("deleted.md"),
            row("other.md"),
        ]));
    state.panel.tabs.picked = Some(missing.clone());

    let mut runtime = Runtime::new(state, super::view::view, (720.0, 48.0), Env::new(true, 1.0));
    runtime.update(|s, tx| s.run(vec![Effect::Open(missing.clone())], tx));

    assert_eq!(runtime.state.panel.tabs.picked, None);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn only_a_plain_web_address_is_opened() {
    assert!(openable("http://example.com"));
    assert!(openable("https://example.com/a?b=1#c"));
    for url in [
        "file:///etc/passwd",
        "sigil://quit",
        "-a Calculator",
        "https://a b",
        "https://a\nb",
        "https://a\u{7}",
        "HTTPS",
        "",
    ] {
        assert!(!openable(url), "{url:?}");
    }
}
