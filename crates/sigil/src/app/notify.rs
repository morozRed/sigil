//! Notifications. `rune_mac::notify` posts only from a process running inside a `.app`, and the
//! first post asks the user for permission, so a bare `target/release/sigil` posts nothing.

use std::path::Path;
use std::process::{Command, Stdio};

use rune_mac::notify::{Click, Notification};
use sigil_core::NoteId;

use super::Bundle;
use super::url::open_link;

pub const NOTE_KEY: &str = "note";
const TITLE_LIMIT: usize = 120;

pub fn post(notification: &Notification) -> bool {
    rune_mac::notify::post(notification)
}

/// A dead hotkey in an app with no Dock icon is invisible, so the conflict line also goes here.
/// One fixed id, so a relaunch replaces the earlier banner instead of stacking.
pub fn hotkey(problem: &str) -> Notification {
    Notification::new("hotkey", "Sigil hotkey is not working").body(problem)
}

/// What `sigil notify` posts. With a note the id is the note's, so a second notification for the
/// same note replaces the first, and the click opens it.
pub fn message(
    title: &str,
    body: Option<&str>,
    note: Option<NoteId>,
    unix_ms: u128,
) -> Notification {
    let title: String = title.chars().take(TITLE_LIMIT).collect();
    let id = match note {
        Some(note) => format!("note-{note}"),
        None => format!("message-{unix_ms}"),
    };
    let mut notification = Notification::new(id, title);
    if let Some(body) = body {
        notification = notification.body(body);
    }
    match note {
        Some(note) => notification.info(NOTE_KEY, note.to_string()),
        None => notification,
    }
}

/// The link a click stands for. A note key that is not a ULID opens nothing.
pub fn click_link(click: &Click) -> Option<String> {
    let note = click.get(NOTE_KEY)?.parse::<NoteId>().ok()?;
    Some(open_link(note))
}

/// `open` arguments that hand `url` to this bundle alone. Without `-b`, Launch Services picks the
/// scheme's default app, which can be another copy of Sigil.
pub fn open_args(bundle_id: Option<&str>, url: &str) -> Vec<String> {
    let mut args = vec!["-g".to_owned()];
    if let Some(id) = bundle_id {
        args.extend(["-b".to_owned(), id.to_owned()]);
    }
    args.push(url.to_owned());
    args
}

/// Run at launch, before the window: on macOS a click that launched the app arrives too.
pub fn install_click_handler() {
    if !rune_mac::notify::available() {
        return;
    }
    let bundle = Bundle::current().ok().map(|bundle| bundle.id);
    rune_mac::notify::on_click(move |click| match click_link(&click) {
        Some(url) => spawn_open(&open_args(bundle.as_deref(), &url)),
        None => eprintln!("sigil: a notification click carried no valid note id"),
    });
}

pub fn spawn_open(args: &[String]) {
    spawn_detached(Path::new("/usr/bin/open"), args);
}

/// The default app for the file's type, which for a note is the user's Markdown editor.
pub fn spawn_open_file(path: &Path) {
    spawn_open(&[path.display().to_string()]);
}

/// The click handler runs on a system thread and the panel must not wait for `open`.
pub fn spawn_detached(program: &Path, args: &[String]) {
    match Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(error) => eprintln!("sigil: {} did not start: {error}", program.display()),
    }
}
