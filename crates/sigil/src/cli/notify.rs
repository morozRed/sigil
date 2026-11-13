use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::Args;
use sigil_core::NoteId;

use crate::app::notify;

/// Post a notification from the app bundle. A click on it opens the note given with `--note`.
#[derive(Args)]
pub struct Notify {
    title: String,
    /// The id of the note a click opens.
    #[arg(long)]
    note: Option<NoteId>,
    #[arg(long)]
    body: Option<String>,
}

impl Notify {
    pub fn run(self) -> ExitCode {
        let unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis());
        let notification = notify::message(&self.title, self.body.as_deref(), self.note, unix_ms);
        if !notify::post(&notification) {
            eprintln!(
                "sigil notify: only the app bundle can post. Run Sigil Notes.app/Contents/MacOS/sigil notify (scripts/bundle.sh builds one)."
            );
            return ExitCode::FAILURE;
        }
        // The system takes the request on its own queue, after the user answers a first prompt.
        std::thread::sleep(Duration::from_millis(1500));
        ExitCode::SUCCESS
    }
}
