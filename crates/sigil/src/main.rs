use std::process::ExitCode;

use clap::Parser;

mod cli;
mod panel;

fn main() -> ExitCode {
    cli::Cli::parse().command.run()
}

fn run_panel(rune_args: Vec<String>) -> ExitCode {
    panel::run(rune_args)
}
