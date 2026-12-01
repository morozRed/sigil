use std::process::ExitCode;

use clap::Parser;

mod app;
mod cli;
mod panel;
mod summary;

fn main() -> ExitCode {
    let mut args: Vec<_> = std::env::args_os().collect();
    // LaunchServices starts a bundle with no arguments (a `sigil://` link or Spotlight), and
    // that is the panel.
    if args.len() == 1 {
        args.push("panel".into());
    }
    cli::Cli::parse_from(args).command.run()
}

fn run_panel(rune_args: Vec<String>) -> ExitCode {
    rune_mac::launch();
    panel::run(rune_args)
}
