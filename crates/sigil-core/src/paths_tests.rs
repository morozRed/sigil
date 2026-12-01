use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use super::*;
use crate::note::{Note, Source};
use crate::store::Store;

fn tree(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read_dir") {
            let path = entry.expect("entry").path();
            let key = path.strip_prefix(root).expect("under root").to_owned();
            if path.is_dir() {
                stack.push(path);
                out.insert(key, None);
            } else {
                out.insert(key, Some(std::fs::read(&path).expect("read")));
            }
        }
    }
    out
}

#[test]
fn sigil_home_overrides_default() {
    let home = |sigil: &str, user: &str| {
        let opt = |s: &str| (!s.is_empty()).then(|| OsString::from(s));
        home_dir(opt(sigil), opt(user))
    };
    assert_eq!(
        home("/tmp/lane", "/Users/me").expect("set"),
        Path::new("/tmp/lane")
    );
    assert_eq!(
        home("", "/Users/me").expect("default"),
        Path::new("/Users/me/.sigil")
    );
    assert!(matches!(home("", ""), Err(Error::NoHome)));

    let root = tempfile::tempdir().expect("tempdir");
    let (lane, user) = (root.path().join("lane"), root.path().join("user"));
    let resolved = resolve_with(Some(&lane), &user).expect("SIGIL_HOME set");
    assert_eq!(resolved.home, lane);
    assert_eq!(resolved.notes, lane.join("notes"));
    assert_eq!(resolved.state, lane.join("state"));
    for unset in [None, Some(Path::new(""))] {
        let resolved = resolve_with(unset, &user).expect("SIGIL_HOME unset");
        assert_eq!(resolved.home, user.join(".sigil"));
        assert_eq!(resolved.notes, user.join(".sigil/notes"));
    }

    std::fs::create_dir_all(&lane).expect("lane");
    std::fs::write(lane.join("config.yaml"), "notes_dir: visible\n").expect("config");
    let resolved = resolve_with(Some(&lane), &user).expect("with config");
    assert_eq!(resolved.notes, lane.join("visible"));
    assert_eq!(resolved.state, lane.join("state"));
}

#[test]
fn tilde_in_notes_dir_expands() {
    let root = tempfile::tempdir().expect("tempdir");
    let (lane, user) = (root.path().join("lane"), root.path().join("user"));
    std::fs::create_dir_all(&lane).expect("lane");
    std::fs::write(lane.join("config.yaml"), "notes_dir: ~/Notes/sigil\n").expect("config");
    let resolved = resolve_with(Some(&lane), &user).expect("resolves");
    assert_eq!(resolved.notes, user.join("Notes/sigil"));
    assert_eq!(resolved.state, lane.join("state"));
}

#[test]
fn path_resolution_ignores_invalid_agent_settings_but_rejects_an_invalid_notes_dir() {
    let root = tempfile::tempdir().expect("tempdir");
    let config = root.path().join("config.yaml");
    std::fs::write(&config, "notes_dir: visible\nagents: invalid\n").expect("config");
    let resolved = resolve_with(Some(root.path()), root.path()).expect("paths resolve");
    assert_eq!(resolved.notes, root.path().join("visible"));
    assert!(Config::load(&config).is_err());
    std::fs::write(&config, "brief: {agent: claude}\nnotes_dir: visible\n").expect("config");
    let resolved = resolve_with(Some(root.path()), root.path()).expect("the retired brief section");
    assert_eq!(resolved.notes, root.path().join("visible"));
    std::fs::write(&config, "hint: {tags: []}\nnotes_dir: visible\n").expect("config");
    let resolved = resolve_with(Some(root.path()), root.path()).expect("the retired hint section");
    assert_eq!(resolved.notes, root.path().join("visible"));
    std::fs::write(&config, "notes_dir: [invalid]\n").expect("config");
    assert!(resolve_with(Some(root.path()), root.path()).is_err());
}

#[test]
fn known_config_keys_match_config_struct_fields() {
    use std::collections::BTreeSet;
    let value = serde_yaml_ng::to_value(Config::default()).expect("config serializes");
    let actual: BTreeSet<&str> = value
        .as_mapping()
        .expect("config is a mapping")
        .keys()
        .map(|key| key.as_str().expect("string key"))
        .collect();
    let expected: BTreeSet<&str> = KNOWN_CONFIG_KEYS.iter().copied().collect();
    assert_eq!(
        expected, actual,
        "update KNOWN_CONFIG_KEYS in paths.rs when Config's top-level fields change"
    );
}

const RESOLVE: &str = "SIGIL_TEST_RESOLVE";

/// `Paths::resolve` reads the process environment, so it runs in a child test process.
fn resolve_with(sigil_home: Option<&Path>, user_home: &Path) -> Result<Paths, String> {
    let mut child = Command::new(std::env::current_exe().expect("test binary"));
    child
        .args([
            "--exact",
            "paths::tests::resolve_child",
            "--ignored",
            "--nocapture",
        ])
        .env(RESOLVE, "1")
        .env("HOME", user_home);
    match sigil_home {
        Some(home) => child.env("SIGIL_HOME", home),
        None => child.env_remove("SIGIL_HOME"),
    };
    let out = child.output().expect("child runs");
    let stdout = String::from_utf8(out.stdout).expect("utf-8");
    let line = stdout
        .lines()
        .find_map(|line| line.strip_prefix("resolved\t"))
        .unwrap_or_else(|| panic!("no result from the child:\n{stdout}"));
    match line.split('\t').collect::<Vec<_>>()[..] {
        ["ok", home, notes, state] => Ok(Paths {
            home: home.into(),
            notes: notes.into(),
            state: state.into(),
        }),
        ["err", error] => Err(error.to_owned()),
        _ => panic!("unexpected child line {line:?}"),
    }
}

#[test]
#[ignore = "the child half of resolve_with"]
fn resolve_child() {
    if std::env::var_os(RESOLVE).is_none() {
        return;
    }
    match Paths::resolve() {
        Ok(p) => println!(
            "resolved\tok\t{}\t{}\t{}",
            p.home.display(),
            p.notes.display(),
            p.state.display()
        ),
        Err(error) => println!("resolved\terr\t{error}"),
    }
}

#[test]
fn notes_dir_override_moves_only_notes() {
    let root = tempfile::tempdir().expect("tempdir");
    let home = root.path().join("home");
    let visible = root.path().join("visible");
    let config = Config {
        notes_dir: Some(visible.clone()),
        ..Config::default()
    };
    let paths = Paths::new(home.clone(), &config);
    assert_eq!(paths.notes, visible);
    assert_eq!(paths.state, home.join("state"));
    assert_eq!(paths.config_file(), home.join("config.yaml"));

    paths.ensure().expect("ensure");
    let saved = Store::new(paths)
        .commit(&Note::new("seen by Spotlight", Source::Cli))
        .expect("commit");
    assert!(saved.starts_with(visible.join("inbox")), "{saved:?}");
    assert!(!home.join("notes").exists());
    assert!(home.join("state").is_dir());

    let relative = Config {
        notes_dir: Some("elsewhere".into()),
        ..Config::default()
    };
    assert_eq!(
        Paths::new(home.clone(), &relative).notes,
        home.join("elsewhere")
    );
}

#[test]
fn ensure_is_idempotent() {
    let root = tempfile::tempdir().expect("tempdir");
    let paths = Paths::new(root.path().join("home"), &Config::default());
    paths.ensure().expect("first");
    let first = tree(&paths.home);
    paths.ensure().expect("second");
    assert_eq!(tree(&paths.home), first);

    let names: Vec<_> = first.keys().map(|p| p.to_str().expect("utf-8")).collect();
    assert_eq!(
        names,
        [
            ".gitignore",
            "config.yaml",
            "hooks",
            "notes",
            "prompts",
            "state"
        ]
    );
    assert_eq!(
        first[Path::new(".gitignore")].as_deref(),
        Some(&b"state/\n"[..])
    );
    assert_eq!(
        Config::load(&paths.config_file()).expect("loads"),
        Config::default()
    );
}

#[test]
fn ensure_never_overwrites_config() {
    let root = tempfile::tempdir().expect("tempdir");
    let home = root.path().to_owned();
    std::fs::write(home.join("config.yaml"), "hotkey: ctrl+alt+cmd+space\n").expect("config");
    std::fs::write(home.join(".gitignore"), "state/\n*.bak\n").expect("gitignore");
    Paths::new(home.clone(), &Config::default())
        .ensure()
        .expect("ensure");
    assert_eq!(
        std::fs::read_to_string(home.join("config.yaml")).expect("read"),
        "hotkey: ctrl+alt+cmd+space\n"
    );
    assert_eq!(
        std::fs::read_to_string(home.join(".gitignore")).expect("read"),
        "state/\n*.bak\n"
    );
}

#[test]
fn ensure_syncs_the_parents_of_folders_another_process_made() {
    let root = tempfile::tempdir().expect("tempdir");
    let home = root.path().join("home");
    let config = Config {
        notes_dir: Some(root.path().join("elsewhere/notes")),
        ..Config::default()
    };
    let paths = Paths::new(home.clone(), &config);
    paths.ensure().expect("first launch");

    let disk = crate::fault::Disk::attach(root.path(), Vec::new());
    paths.ensure().expect("next launch");
    let log = disk.log();
    disk.detach();
    for parent in [root.path(), &root.path().join("elsewhere"), &home] {
        assert!(
            log.iter()
                .any(|e| e.ok && e.op == "fsync" && e.path == parent),
            "no fsync of {} in {:?}",
            parent.display(),
            log.iter().map(|e| (e.op, &e.path)).collect::<Vec<_>>()
        );
    }
}
