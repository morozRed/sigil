//! The `sigil` command line. A subcommand is one line in `commands!`, so parallel PRs that each
//! add one touch one line here: `Panel` names a type in this file, `Add in add` declares
//! `mod add` and dispatches to `add::Add`. Each type's doc comment is its help line, and its
//! `run(self) -> ExitCode` is `pub` when it lives in its own file.

use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{Args, CommandFactory, Parser};

/// What `sigil --version` prints after the name: the crate version and the pinned Rune rev.
/// `version_names_the_pinned_rune_rev` checks the rev against Cargo.lock.
pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), " (rune b5f8c8f3)");

#[derive(Parser)]
#[command(name = "sigil", version = VERSION, about = "One line, saved as a Markdown note.")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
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
        // Rune hands flags it doesn't know to the app, and the panel takes none, so a mistyped
        // flag would start a hidden panel that never exits.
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
