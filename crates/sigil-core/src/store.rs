use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::frontmatter::{self, Parsed};
use crate::note::{Draft, Note, NoteId};
use crate::paths::Paths;
use crate::writer::{Mode, create_dir_durable, remove_file, sync_dir, write_atomic};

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

    pub fn commit(&self, note: &Note) -> Result<PathBuf> {
        let [short, full] = self.inbox_paths(note.id);
        let dir = short.parent().expect("inbox month folder").to_owned();
        create_dir_durable(&dir)?;
        let text = frontmatter::render(note);
        for path in [short, full] {
            match write_atomic(&path, text.as_bytes(), Mode::CreateNew) {
                Err(Error::Io { source, .. }) if source.kind() == ErrorKind::AlreadyExists => {
                    if self.holds(&path, note.id) {
                        // An earlier commit of this note may have failed at the folder fsync.
                        sync_dir(&dir)?;
                        return Ok(path);
                    }
                }
                written => return written.map(|()| path),
            }
        }
        Err(Error::Note {
            path: self.inbox_paths(note.id)[1].clone(),
            reason: format!("both file names for note {} hold other notes", note.id),
        })
    }

    /// Walks `notes/` when neither name `commit` gives the id holds it, because users move notes.
    pub fn find(&self, id: NoteId) -> Result<PathBuf> {
        let mut broken = None;
        for path in self.inbox_paths(id) {
            match self.read(&path) {
                Ok((_, parsed)) if parsed.id() == Some(id) => return Ok(path),
                Ok((_, Parsed::Bare { .. })) => {
                    broken.get_or_insert(Error::Note {
                        path,
                        reason: "has no frontmatter, so it has no id".into(),
                    });
                }
                Ok(_) => {}
                Err(Error::Io { source, .. }) if source.kind() == ErrorKind::NotFound => {}
                Err(error) => {
                    broken.get_or_insert(error);
                }
            }
        }
        if let Some(path) = self.search(id)? {
            return Ok(path);
        }
        Err(broken.unwrap_or_else(|| Error::NotFound {
            query: id.to_string(),
            notes: self.paths.notes.clone(),
        }))
    }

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

    /// A draft whose note already exists was committed just before a crash, so it is deleted
    /// instead of returned.
    pub fn load_draft(&self) -> Result<Option<Draft>> {
        let Some(draft) = self.saved_draft()? else {
            return Ok(None);
        };
        if self.committed(draft.id).is_some() {
            self.remove_draft()?;
            return Ok(None);
        }
        Ok(Some(draft))
    }

    /// Stamps the note with the commit time. The draft takes a fresh id and is saved under it
    /// before its note is written, so `load_draft` restores it until the note exists and drops
    /// it after. A saved draft started later than this one is left alone. A retry whose earlier
    /// try landed returns that note. The caller clears the draft by `draft.id` afterwards.
    pub fn commit_draft(&self, draft: &mut Draft) -> Result<PathBuf> {
        let saved = self.saved_draft().ok().flatten();
        let same = saved.as_ref().filter(|s| s.started == draft.started);
        for id in [Some(draft.id), same.map(|s| s.id)].into_iter().flatten() {
            if let Some(path) = self.committed(id) {
                draft.id = id;
                return Ok(path);
            }
        }
        draft.id = NoteId::generate();
        if saved.is_none_or(|s| s.started <= draft.started) {
            self.save_draft(draft)?;
        }
        self.commit(&draft.clone().into_note())
    }

    /// Leaves the draft of any other note, so a commit never deletes text typed after it.
    pub fn clear_draft(&self, id: NoteId) -> Result<()> {
        match self.saved_draft()? {
            Some(draft) if draft.id == id => self.remove_draft(),
            _ => Ok(()),
        }
    }

    fn saved_draft(&self) -> Result<Option<Draft>> {
        let path = self.paths.draft();
        match std::fs::read_to_string(&path) {
            Ok(text) => frontmatter::parse_draft(&path, &text).map(Some),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Error::io(path)(e)),
        }
    }

    fn committed(&self, id: NoteId) -> Option<PathBuf> {
        self.inbox_paths(id)
            .into_iter()
            .find(|path| self.holds(path, id))
    }

    fn remove_draft(&self) -> Result<()> {
        let path = self.paths.draft();
        match remove_file(&path) {
            Ok(()) => sync_dir(&self.paths.state),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Error::io(path)(e)),
        }
    }

    fn holds(&self, path: &Path, id: NoteId) -> bool {
        self.read(path)
            .is_ok_and(|(_, parsed)| parsed.id() == Some(id))
    }

    /// Reading every note costs about 190 ms at 10,000 notes, so files whose name still carries
    /// the short id go first. A moved note usually keeps its name.
    fn search(&self, id: NoteId) -> Result<Option<PathBuf>> {
        let mut files = Vec::new();
        let mut dirs = vec![self.paths.notes.clone()];
        while let Some(dir) = dirs.pop() {
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(e) => return Err(Error::io(dir)(e)),
            };
            for entry in entries {
                let entry = entry.map_err(Error::io(&dir))?;
                let path = entry.path();
                match entry.file_type() {
                    _ if entry.file_name().to_string_lossy().starts_with('.') => {}
                    Ok(kind) if kind.is_dir() => dirs.push(path),
                    Ok(kind) if kind.is_file() && path.extension().is_some_and(|e| e == "md") => {
                        files.push(path)
                    }
                    _ => {}
                }
            }
        }
        let short = id.short();
        files.sort_by_key(|path| {
            !path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().contains(&short))
        });
        let needle = id.to_string();
        Ok(files.into_iter().find(|path| {
            std::fs::read_to_string(path).is_ok_and(|text| {
                text.contains(&needle)
                    && frontmatter::parse(path, &text).is_ok_and(|p| p.id() == Some(id))
            })
        }))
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
