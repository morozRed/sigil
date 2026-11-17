use rune_mac::notify::{Click, Notification};
use sigil_core::NoteId;

use super::launch_services::open_args;
use super::notify::{click_link, config_error, hotkey, message};

const ID: &str = "01J8ZQ3K5V7M2N4P6R8T0W1XYZ";

fn id() -> NoteId {
    ID.parse().expect("a ULID")
}

#[test]
fn a_note_notification_carries_the_id_a_click_reads_back() {
    let posted = message("test", None, Some(id()), 7);
    assert_eq!(
        posted,
        Notification::new(format!("note-{ID}"), "test").info("note", ID)
    );
    let click = Click {
        id: format!("note-{ID}"),
        info: vec![("note".into(), ID.into())],
    };
    assert_eq!(
        click_link(&click).as_deref(),
        Some(format!("sigil://open?note={ID}").as_str())
    );
}

#[test]
fn a_message_without_a_note_has_a_fresh_id_and_no_click_target() {
    let first = message("hi", Some("there"), None, 1);
    let second = message("hi", Some("there"), None, 2);
    assert_ne!(first, second);
    assert_eq!(first, Notification::new("message-1", "hi").body("there"));
}

#[test]
fn a_click_without_a_valid_note_opens_nothing() {
    for value in ["../../etc/passwd", "", "not-a-ulid"] {
        let click = Click {
            id: "x".into(),
            info: vec![("note".into(), value.into())],
        };
        assert_eq!(click_link(&click), None, "{value:?}");
    }
    assert_eq!(click_link(&Click::default()), None);
}

#[test]
fn a_long_title_is_cut() {
    let posted = message(&"x".repeat(500), None, None, 0);
    assert_eq!(posted, Notification::new("message-0", "x".repeat(120)));
}

#[test]
fn the_hotkey_notification_has_a_fixed_id_and_the_problem_as_body() {
    let problem = "Conflict, cmd+shift+space is taken (owner: unknown). Set `hotkey` in /h/config.yaml to a free chord.";
    assert_eq!(
        hotkey(problem),
        Notification::new("hotkey", "Sigil hotkey is not working").body(problem)
    );
}

#[test]
fn the_config_notification_has_a_fixed_id_and_the_problem_as_body() {
    let problem = "/h/config.yaml: unknown field `hotkeys` at line 3";
    assert_eq!(
        config_error(problem),
        Notification::new("config", "Sigil could not read config.yaml").body(problem)
    );
}

#[test]
fn open_targets_the_bundle_by_id_when_it_has_one() {
    assert_eq!(
        open_args(Some("io.x.y"), "sigil://summon"),
        ["-g", "-b", "io.x.y", "sigil://summon"]
    );
    assert_eq!(open_args(None, "sigil://summon"), ["-g", "sigil://summon"]);
}
