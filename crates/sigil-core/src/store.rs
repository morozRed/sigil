use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::frontmatter::{self, Parsed};
use crate::note::{Draft, Note, NoteId};
use crate::paths::Paths;
use crate::writer::{Mode, create_dir_durable, sync_dir, write_atomic};

/// Notes on disk, written synchronously. The panel goes through `StoreHandle` instead.
#[derive(Clone, Debug)]
pub struct Store {
    paths: Paths,
}

impl Store {
    pub fn new(paths: Paths) -> Store {
        Store { paths }
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    /// Writes `notes/inbox/YYYY/MM/<utc stamp>-<id short>.md`. It never replaces a file. If
    /// another note took that name, which needs the same second and the same 30 random bits,
    /// the note takes the name spelled with its full id instead.
    pub fn commit(&self, note: &Note) -> Result<PathBuf> {
        let [short, full] = self.inbox_paths(note.id);
        create_dir_durable(short.parent().expect("inbox month folder"))?;
        let text = frontmatter::render(note);
        for path in [short, full] {
            match write_atomic(&path, text.as_bytes(), Mode::CreateNew) {
                Err(Error::Io { source, .. }) if source.kind() == ErrorKind::AlreadyExists => {}
                written => return written.map(|()| path),
            }
        }
        Err(Error::Note {
            path: self.inbox_paths(note.id)[1].clone(),
            reason: format!("note {} is already saved", note.id),
        })
    }

    /// Finds an inbox note by id, checking the id inside the file, not only its name.
    pub fn find(&self, id: NoteId) -> Result<PathBuf> {
        for path in self.inbox_paths(id) {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            if let Ok(Parsed::Note(note)) = frontmatter::parse(&path, &text)
                && note.id == id
            {
                return Ok(path);
            }
        }
        Err(Error::NotFound {
            query: id.to_string(),
            notes: self.paths.inbox(),
        })
    }

    /// The file's text as it is on disk, and what it parses to.
    pub fn read(&self, path: &Path) -> Result<(String, Parsed)> {
        let text = std::fs::read_to_string(path).map_err(Error::io(path))?;
        let parsed = frontmatter::parse(path, &text)?;
        Ok((text, parsed))
    }

    pub fn save_draft(&self, draft: &Draft) -> Result<()> {
        create_dir_durable(&self.paths.state)?;
        let text = frontmatter::render_draft(draft);
        write_atomic(&self.paths.draft(), text.as_bytes(), Mode::Replace)
    }

    pub fn load_draft(&self) -> Result<Option<Draft>> {
        let path = self.paths.draft();
        match std::fs::read_to_string(&path) {
            Ok(text) => frontmatter::parse_draft(&path, &text).map(Some),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Error::io(path)(e)),
        }
    }

    pub fn clear_draft(&self) -> Result<()> {
        let path = self.paths.draft();
        match std::fs::remove_file(&path) {
            Ok(()) => sync_dir(&self.paths.state),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Error::io(path)(e)),
        }
    }

    fn inbox_paths(&self, id: NoteId) -> [PathBuf; 2] {
        let created = id.created();
        let dir = self
            .paths
            .inbox()
            .join(created.strftime("%Y/%m").to_string());
        let stamp = created.strftime("%Y%m%dT%H%M%SZ");
        [
            dir.join(format!("{stamp}-{}.md", id.short())),
            dir.join(format!("{stamp}-{id}.md")),
        ]
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
