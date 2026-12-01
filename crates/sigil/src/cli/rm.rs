use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use sigil_core::writer::sync_dir;
use sigil_core::{NoteId, Paths, Store};
use sigil_index::Index;

use crate::app::trash::{trash_note, validate_removable_note};

/// Move a note to the macOS Trash. Agent session notes and files outside the notes folder are
/// refused.
#[derive(Args)]
pub struct Rm {
    /// Note ULID or path inside your notes directory.
    target: String,
    /// Unlink directly instead of moving to macOS Trash.
    #[arg(long)]
    permanent: bool,
}

impl Rm {
    pub fn run(self) -> ExitCode {
        match self.remove() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("sigil rm: {error}");
                ExitCode::FAILURE
            }
        }
    }

    fn remove(&self) -> Result<(), Box<dyn Error>> {
        let paths = Paths::resolve()?;
        let target = match self.target.parse::<NoteId>() {
            Ok(id) => Store::new(paths.clone()).find(id)?,
            Err(_) => locate(Path::new(&self.target), &paths),
        };
        let path = validate_removable_note(&paths, &target)?;
        let done = if self.permanent {
            std::fs::remove_file(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            sync_dir(path.parent().expect("a note has a folder"))?;
            "removed"
        } else {
            trash_note(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            "trashed"
        };
        println!("{done} {}", target.display());
        // The note is gone either way, and the next search reconciles a stale index.
        if let Err(error) = Index::open_or_rebuild(&paths, |_| Ok(())) {
            eprintln!("sigil rm: warning: the index was not updated: {error}");
        }
        Ok(())
    }
}

/// A relative path that names nothing from here is tried from the notes folder, and then from
/// the Sigil home, which `sigil search` prints paths against.
fn locate(path: &Path, paths: &Paths) -> PathBuf {
    if path.is_absolute() || path.symlink_metadata().is_ok() {
        return path.to_owned();
    }
    [&paths.notes, &paths.home]
        .into_iter()
        .map(|root| root.join(path))
        .find(|candidate| candidate.symlink_metadata().is_ok())
        .unwrap_or_else(|| path.to_owned())
}
