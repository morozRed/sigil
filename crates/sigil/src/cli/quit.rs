use std::process::{Command, ExitCode};

use clap::Args;

use crate::app::launch_services::send_url_sync;
use crate::app::{BUNDLE_ID, Bundle};

/// Quit the running app, saving a draft in progress first.
#[derive(Args)]
pub struct Quit {}

impl Quit {
    pub fn run(self) -> ExitCode {
        let id = Bundle::current().map_or_else(|_| BUNDLE_ID.to_owned(), |bundle| bundle.id);
        // `open` would start a stopped app only to tell it to quit.
        if !running(&id) {
            println!("sigil quit: {id} is not running");
            return ExitCode::SUCCESS;
        }
        match send_url_sync(Some(&id), "sigil://quit") {
            Ok(status) if status.success() => ExitCode::SUCCESS,
            Ok(status) => {
                eprintln!("sigil quit: could not send quit link ({status})");
                ExitCode::FAILURE
            }
            Err(error) => {
                eprintln!("sigil quit: could not send quit link: {error}");
                ExitCode::FAILURE
            }
        }
    }
}

fn running(bundle_id: &str) -> bool {
    Command::new("/usr/bin/lsappinfo")
        .args(["find", &format!("bundleid={bundle_id}")])
        .output()
        .is_ok_and(|out| !out.stdout.iter().all(u8::is_ascii_whitespace))
}
