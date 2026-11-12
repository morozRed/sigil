//! Each subcommand is one line in `commands!`, so PRs that add commands in parallel don't collide.

use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{Args, CommandFactory, Parser};
use install::Uninstall;

pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), " (rune b5f8c8f3)");

#[derive(Parser)]
#[command(name = "sigil", version = VERSION, about = "One line, saved as a Markdown note.")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

impl Cli {
    /// LaunchServices starts a bundle with no arguments (a `sigil://` link, Spotlight, a
    /// notification click), and that is the panel.
    pub fn parse_env() -> Cli {
        let mut args: Vec<_> = std::env::args_os().collect();
        if args.len() == 1 {
            args.push("panel".into());
        }
        Cli::parse_from(args)
    }
}

macro_rules! commands {
    ($($variant:ident $(in $module:ident)?),* $(,)?) => {
        $($(mod $module;)?)*

        #[derive(clap::Subcommand)]
        pub enum Command {
            $($variant($($module::)? $variant),)*
        }

        impl Command {
            pub fn run(self) -> ExitCode {
                match self {
                    $(Command::$variant(command) => command.run(),)*
                }
            }
        }
    };
}

commands! {
    Panel,
    Version,
    Add in add,
    Show in show,
    Hooks in hooks,
    Ask in ask, Agents in agents,
    Search in search,
    Index in index,
    Ingest in ingest, Sessions in sessions,
    Install in install, Uninstall, Quit in quit, Notify in notify,
}

/// Run the capture panel. Everything after `panel` goes to Rune (--snap, --tree, --script; --help lists them).
#[derive(Args)]
#[command(disable_help_flag = true)]
pub struct Panel {
    #[arg(
        trailing_var_arg = true,
        allow_hyphen_values = true,
        value_name = "RUNE_ARGS"
    )]
    rune_args: Vec<String>,
}

impl Panel {
    fn run(self) -> ExitCode {
        rune::tooling::Args::parse_from(self.rune_args.clone());
        if let Some(stray) = rune::extra_args().first() {
            Cli::command()
                .error(
                    ErrorKind::UnknownArgument,
                    format!("`sigil panel` does not take {stray:?}; `sigil panel --help` lists Rune's flags"),
                )
                .exit();
        }
        crate::run_panel(self.rune_args)
    }
}

/// Print the version and the Rune rev Sigil is pinned to.
#[derive(Args)]
pub struct Version {}

impl Version {
    fn run(self) -> ExitCode {
        println!("sigil {VERSION}");
        ExitCode::SUCCESS
    }
}
