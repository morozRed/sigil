use std::process::ExitCode;

mod app;
mod cli;
mod panel;

fn main() -> ExitCode {
    cli::Cli::parse_env().command.run()
}

fn run_panel(rune_args: Vec<String>) -> ExitCode {
    rune_mac::launch();
    app::notify::install_click_handler();
    panel::run(rune_args)
}
