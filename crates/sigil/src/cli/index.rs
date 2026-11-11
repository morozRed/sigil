use std::error::Error;
use std::process::ExitCode;
use std::time::Instant;

use clap::{Args, Subcommand};
use sigil_core::Paths;

/// Manage the search index in state/index.sqlite, which Sigil derives from notes/.
#[derive(Args)]
pub struct Index {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Delete the index and build it again from every note.
    Rebuild,
}

impl Index {
    pub fn run(self) -> ExitCode {
        let result = match self.action {
            Action::Rebuild => rebuild(),
        };
        match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sigil index: {error}");
                ExitCode::FAILURE
            }
        }
    }
}

fn rebuild() -> Result<(), Box<dyn Error>> {
    let paths = Paths::resolve()?;
    let started = Instant::now();
    let report = sigil_index::Index::rebuild(&paths)?.reconcile()?;
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    for skipped in &report.skipped {
        let path = skipped.path.display();
        eprintln!("sigil index: skipped {path}: {}", skipped.reason);
    }
    println!(
        "indexed {} of {} notes in {ms:.0} ms",
        report.added, report.notes
    );
    Ok(())
}
