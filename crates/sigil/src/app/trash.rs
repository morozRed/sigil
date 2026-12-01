//! Removing a note, as the panel and `sigil rm` both do it: which files may go, and where they go.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use sigil_core::paths::visible_markdown_path;
use sigil_core::{NoteKind, Parsed, Paths, Store};

/// Moves `path` to the macOS Trash and returns where it landed. `SIGIL_TRASH_DIR` names a folder
/// to use instead, so a test never fills the real Trash.
pub(crate) fn trash_note(path: &Path) -> io::Result<PathBuf> {
    match std::env::var_os("SIGIL_TRASH_DIR").filter(|dir| !dir.is_empty()) {
        Some(dir) => move_into(Path::new(&dir), path),
        None => sigil_mac::trash_item(path),
    }
}

/// Moves `path` into `dir` under its own name, or with a number when that name is taken.
fn move_into(dir: &Path, path: &Path) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let dir = std::path::absolute(dir)?;
    let (Some(stem), Some(extension)) = (path.file_stem(), path.extension()) else {
        return Err(io::Error::new(ErrorKind::InvalidInput, "not a note's name"));
    };
    let (stem, extension) = (stem.to_string_lossy(), extension.to_string_lossy());
    for n in 1..1000 {
        let name = match n {
            1 => format!("{stem}.{extension}"),
            n => format!("{stem} {n}.{extension}"),
        };
        let to = dir.join(name);
        match sigil_core::move_exclusive(path, &to) {
            Ok(()) => return Ok(to),
            Err(sigil_core::Error::Io { source, .. })
                if source.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(io::Error::other(error.to_string())),
        }
    }
    Err(io::Error::new(
        ErrorKind::AlreadyExists,
        "every name for it is taken in SIGIL_TRASH_DIR",
    ))
}

/// The canonical path of a note that may be removed: a Markdown file inside the notes folder
/// that is no agent session note, whose file `sigil ingest` owns. A note whose frontmatter does
/// not parse may go, since the lists show it as a plain note.
pub(crate) fn validate_removable_note(paths: &Paths, path: &Path) -> Result<PathBuf, String> {
    let at = |error: io::Error| format!("{}: {error}", path.display());
    if !std::fs::symlink_metadata(path).map_err(at)?.is_file() {
        return Err(format!("{} is not a regular file", path.display()));
    }
    let notes = std::fs::canonicalize(&paths.notes)
        .map_err(|error| format!("{}: {error}", paths.notes.display()))?;
    let file = std::fs::canonicalize(path).map_err(at)?;
    let Ok(relative) = file.strip_prefix(&notes) else {
        return Err(format!(
            "{} is outside the notes folder {}",
            path.display(),
            paths.notes.display()
        ));
    };
    if !visible_markdown_path(relative) {
        return Err(format!("{} is not a note", path.display()));
    }
    let session = match Store::new(paths.clone()).read(&file) {
        Ok((_, Parsed::Note(note))) => note.kind == NoteKind::AgentSession,
        Ok((_, Parsed::Newer { frontmatter, .. })) => {
            frontmatter.get("kind").and_then(|kind| kind.as_str()) == Some("agent_session")
        }
        Ok((_, Parsed::Bare { .. })) | Err(sigil_core::Error::Note { .. }) => false,
        Err(error) => return Err(error.to_string()),
    };
    if session {
        return Err(format!(
            "{} is an agent session note, which Sigil does not delete",
            path.display()
        ));
    }
    Ok(file)
}
