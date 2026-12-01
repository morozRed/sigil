//! `sigil rm` from the built binary, always with `SIGIL_TRASH_DIR`, so none of it reaches the
//! real Trash.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const ID: &str = "01KA0000000000000000000001";
const SESSION: &str = "01KA0000000000000000000002";

struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Home {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("home/notes/inbox")).unwrap();
        Home { dir }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    fn note(&self, id: &str, kind: &str, body: &str) -> PathBuf {
        let text = format!(
            "---\nschema: 1\nid: {id}\ncreated: 2026-11-01T09:00:00Z\nkind: {kind}\nsource: cli\n---\n{body}\n"
        );
        let path = self.path(&format!("home/notes/inbox/{id}.md"));
        fs::write(&path, text).unwrap();
        path
    }

    fn sigil(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_sigil"))
            .env("SIGIL_HOME", self.path("home"))
            .env("SIGIL_TRASH_DIR", self.path("trash"))
            .current_dir(self.dir.path())
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("sigil runs")
    }

    fn rm(&self, args: &[&str]) -> Output {
        self.sigil(&[&["rm"], args].concat())
    }
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn ok(out: &Output) -> String {
    assert!(out.status.success(), "{}", stderr(out));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn an_id_moves_the_note_to_the_trash_and_out_of_search() {
    let home = Home::new();
    let path = home.note(ID, "scrap", "relay deploy");
    assert!(ok(&home.sigil(&["search", "relay"])).contains("relay deploy"));

    let said = ok(&home.rm(&[ID]));
    assert!(said.starts_with("trashed "), "{said}");
    assert!(!path.exists());
    let trashed = home.path(&format!("trash/{ID}.md"));
    assert!(
        fs::read_to_string(trashed)
            .unwrap()
            .contains("relay deploy")
    );
    assert_eq!(ok(&home.sigil(&["search", "relay"])), "");
    assert!(!home.sigil(&["show", ID]).status.success());
    assert!(!home.rm(&[ID]).status.success(), "it is gone");
}

#[test]
fn a_path_works_from_here_the_notes_folder_or_the_home_and_keeps_both_trashed_files() {
    let home = Home::new();
    for target in [
        format!("home/notes/inbox/{ID}.md"),
        format!("inbox/{ID}.md"),
        format!("notes/inbox/{ID}.md"),
    ] {
        let path = home.note(ID, "scrap", &target);
        ok(&home.rm(&[&target]));
        assert!(!path.exists(), "{target}");
    }
    assert_eq!(fs::read_dir(home.path("trash")).unwrap().count(), 3);
}

#[test]
fn permanent_unlinks_without_touching_the_trash() {
    let home = Home::new();
    let path = home.note(ID, "scrap", "for good");
    let said = ok(&home.rm(&[ID, "--permanent"]));
    assert!(said.starts_with("removed "), "{said}");
    assert!(!path.exists());
    assert!(!home.path("trash").exists());
}

#[test]
fn a_note_with_broken_frontmatter_can_go() {
    let home = Home::new();
    let path = home.path("home/notes/broken.md");
    fs::write(&path, "---\nkind: [\n---\nhalf written\n").unwrap();
    ok(&home.rm(&["broken.md"]));
    assert!(!path.exists());
}

#[test]
fn files_outside_the_notes_folder_and_hidden_ones_are_refused() {
    let home = Home::new();
    let outside = home.path("outside.md");
    fs::write(&outside, "keep").unwrap();
    let link = home.path("home/notes/link.md");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    fs::create_dir_all(home.path("home/notes/.git")).unwrap();
    let hidden = home.path("home/notes/.git/config.md");
    fs::write(&hidden, "keep").unwrap();
    for target in [
        outside.to_str().unwrap(),
        "home/notes/../../outside.md",
        "link.md",
        ".git/config.md",
        "inbox",
    ] {
        let out = home.rm(&[target, "--permanent"]);
        assert!(!out.status.success(), "{target}");
        assert!(stderr(&out).starts_with("sigil rm: "), "{}", stderr(&out));
    }
    assert!(outside.exists() && link.exists() && hidden.exists());
    assert!(!home.path("trash").exists());
}

#[test]
fn an_agent_session_note_is_refused() {
    let home = Home::new();
    let path = home.note(SESSION, "agent_session", "session");
    for args in [&[SESSION][..], &[SESSION, "--permanent"][..]] {
        let out = home.rm(args);
        assert!(!out.status.success());
        assert!(
            stderr(&out).contains("agent session note"),
            "{}",
            stderr(&out)
        );
    }
    assert!(path.exists());
    assert!(!home.path("trash").exists());
}
