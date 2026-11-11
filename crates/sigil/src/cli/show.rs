use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use sigil_core::{NoteId, Paths, Store};

/// Print a note as it is saved, frontmatter and all.
#[derive(Args)]
pub struct Show {
    /// The note's id from its frontmatter, or its path (relative paths also try the Sigil home).
    note: String,
    /// Print only the body.
    #[arg(long)]
    body: bool,
}

impl Show {
    pub fn run(self) -> ExitCode {
        match self.show() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sigil show: {error}");
                ExitCode::FAILURE
            }
        }
    }

    fn show(&self) -> sigil_core::Result<()> {
        let store = Store::new(Paths::resolve()?);
        let path = match self.note.parse::<NoteId>() {
            Ok(id) => store.find(id)?,
            Err(_) => locate(Path::new(&self.note), &store.paths().home),
        };
        let (text, parsed) = store.read(&path)?;
        if let Some(warning) = parsed.warning(&path) {
            eprintln!("sigil show: warning: {warning}");
        }
        let out = if self.body { parsed.body() } else { &text };
        match std::io::stdout().lock().write_all(out.as_bytes()) {
            Err(e) if e.kind() != ErrorKind::BrokenPipe => Err(sigil_core::Error::Io {
                path: "stdout".into(),
                source: e,
            }),
            _ => Ok(()),
        }
    }
}

fn locate(path: &Path, home: &Path) -> PathBuf {
    if path.is_relative() && !path.exists() {
        home.join(path)
    } else {
        path.to_owned()
    }
}
