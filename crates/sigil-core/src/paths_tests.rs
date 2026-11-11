use std::collections::BTreeMap;
use std::path::Path;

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

    let paths = Paths::new(PathBuf::from("/tmp/lane"), &Config::default());
    assert_eq!(paths.notes, Path::new("/tmp/lane/notes"));
    assert_eq!(paths.state, Path::new("/tmp/lane/state"));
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
