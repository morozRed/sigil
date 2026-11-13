//! Notifications. `rune_mac::notify` posts only from a process running inside a `.app`, and the
//! first post asks the user for permission, so a bare `target/release/sigil` posts nothing.

use rune_mac::notify::{Click, Notification};
use sigil_core::NoteId;
use sigil_hooks::agent_step::Notice;

use super::url::{self, Url, open_link};
use super::{Bundle, launch_services};

pub const NOTE_KEY: &str = "note";
const TARGET_KEY: &str = "target";
const BRIEF_LINK: &str = "sigil://brief";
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
    if click.get(TARGET_KEY) == Some("brief") {
        return Some(BRIEF_LINK.into());
    }
    let note = click.get(NOTE_KEY)?.parse::<NoteId>().ok()?;
    Some(open_link(note))
}

pub fn post_hook(notice: Notice<'_>) -> Result<(), String> {
    if !rune_mac::notify::available() {
        eprintln!("sigil hooks: {}", notice.title);
        return Ok(());
    }
    let title: String = notice.title.chars().take(TITLE_LIMIT).collect();
    let mut notification = Notification::new(notice.id, title).body(notice.body);
    notification = match notice.link {
        Some(link) => match url::parse(link) {
            Ok(Url::Brief) => notification.info(TARGET_KEY, "brief"),
            Ok(Url::Open(note)) => notification.info(NOTE_KEY, note.to_string()),
            _ => return Err("a hook notification link must open Brief or a note".into()),
        },
        None => notification,
    };
    if !post(&notification) {
        return Err("the system did not take the notification".into());
    }
    // The Cocoa callback is asynchronous, including in launchd's short-lived hook process.
    std::thread::sleep(std::time::Duration::from_millis(1500));
    Ok(())
}

/// Run at launch, before the window: on macOS a click that launched the app arrives too.
pub fn install_click_handler() {
    if !rune_mac::notify::available() {
        return;
    }
    let bundle = Bundle::current().ok().map(|bundle| bundle.id);
    rune_mac::notify::on_click(move |click| match click_link(&click) {
        Some(url) => launch_services::send_url(bundle.as_deref(), &url),
        None => eprintln!("sigil: a notification click carried no valid note id"),
    });
}
