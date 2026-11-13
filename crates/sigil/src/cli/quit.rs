use std::process::{Command, ExitCode};

use clap::Args;

use crate::app::notify::{open_args, spawn_open};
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
        spawn_open(&open_args(Some(&id), "sigil://quit"));
        ExitCode::SUCCESS
    }
}

fn running(bundle_id: &str) -> bool {
    Command::new("/usr/bin/lsappinfo")
        .args(["find", &format!("bundleid={bundle_id}")])
        .output()
        .is_ok_and(|out| !out.stdout.iter().all(u8::is_ascii_whitespace))
}
