use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::frontmatter::{self, Parsed};
use crate::note::{Draft, Note, NoteId};
use crate::paths::Paths;
use crate::writer::{Mode, create_dir_durable, remove_file, sync_dir, write_atomic};

/// What `state/draft.md` holds. A draft keeps one id from its first autosave to its commit.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Saved {
    Typing(Draft),
    /// A commit of this text chose this note id. Whether the note landed is read from the inbox.
    Committing(Draft, NoteId),
    /// The note is durable. The text is gone, so nothing comes back as a draft.
    Committed {
        draft: NoteId,
        note: NoteId,
    },
}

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

    /// A late autosave is dropped: one of a committed draft, or one older than the saved
    /// revision. An autosave of a draft whose commit failed keeps the note id that commit chose,
    /// so a retry with the same text finds its note.
    pub fn save_draft(&self, draft: &Draft) -> Result<()> {
        let saved = match self.saved().ok().flatten() {
            Some(Saved::Committed { draft: id, .. }) if id == draft.id => return Ok(()),
            Some(Saved::Typing(old) | Saved::Committing(old, _))
                if old.id == draft.id && old.revision > draft.revision =>
            {
                return Ok(());
            }
            Some(Saved::Committing(old, note)) if old.id == draft.id => {
                Saved::Committing(draft.clone(), note)
            }
            _ => Saved::Typing(draft.clone()),
        };
        self.write_saved(&saved)
    }

    /// A commit cut short after its note landed is finished here instead of restored. Text
    /// typed after a failed commit differs from that note, so it is restored.
    pub fn load_draft(&self) -> Result<Option<Draft>> {
        match self.saved()? {
            Some(Saved::Typing(draft)) => Ok(Some(draft)),
            Some(Saved::Committing(draft, note)) => match self.landed(note, &draft.text) {
                Some(path) => self.finish(&draft, note, &path).map(|()| None),
                None => Ok(Some(draft)),
            },
            None | Some(Saved::Committed { .. }) => Ok(None),
        }
    }

    /// Stamps the note at commit time and returns its id and path. A retry, or a second
    /// delivery of the same draft and text, returns the note an earlier try landed and syncs its
    /// folder again. While `draft.md` holds another draft's uncommitted text, which happens when
    /// that draft's commit failed, the note is written and `draft.md` is left alone.
    pub fn commit_draft(&self, draft: &Draft) -> Result<(NoteId, PathBuf)> {
        let saved = self.saved().ok().flatten();
        let chosen = match &saved {
            Some(Saved::Committing(s, note)) if s.id == draft.id => Some(*note),
            Some(Saved::Committed { draft: id, note }) if *id == draft.id => Some(*note),
            _ => None,
        };
        if let Some(note) = chosen
            && let Some(path) = self.landed(note, &draft.text)
        {
            self.finish(draft, note, &path)?;
            return Ok((note, path));
        }
        let other = matches!(
            &saved,
            Some(Saved::Typing(s) | Saved::Committing(s, _)) if s.id != draft.id
        );
        let note = NoteId::generate();
        if !other {
            self.write_saved(&Saved::Committing(draft.clone(), note))?;
        }
        let path = self.commit(&draft.clone().into_note(note))?;
        if !other {
            self.write_saved(&Saved::Committed {
                draft: draft.id,
                note,
            })?;
        }
        Ok((note, path))
    }

    /// Leaves another draft, and a committed one, in place.
    pub fn clear_draft(&self, id: NoteId) -> Result<()> {
        match self.saved()? {
            Some(Saved::Typing(draft) | Saved::Committing(draft, _)) if draft.id == id => {
                self.remove_draft()
            }
            _ => Ok(()),
        }
    }

    fn saved(&self) -> Result<Option<Saved>> {
        let path = self.paths.draft();
        match std::fs::read_to_string(&path) {
            Ok(text) => frontmatter::parse_draft(&path, &text).map(Some),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Error::io(path)(e)),
        }
    }

    fn write_saved(&self, saved: &Saved) -> Result<()> {
        create_dir_durable(&self.paths.state)?;
        let text = frontmatter::render_draft(saved);
        write_atomic(&self.paths.draft(), text.as_bytes(), Mode::Replace)
    }

    /// Ids alone cannot tell a landed commit from text typed after it, so the body decides.
    fn landed(&self, note: NoteId, text: &str) -> Option<PathBuf> {
        self.inbox_paths(note).into_iter().find(|path| {
            self.read(path)
                .is_ok_and(|(_, parsed)| parsed.id() == Some(note) && parsed.body() == text)
        })
    }

    /// The folder fsync may be what failed before. Text typed since stays a draft.
    fn finish(&self, draft: &Draft, note: NoteId, path: &Path) -> Result<()> {
        sync_dir(path.parent().expect("a note has a folder"))?;
        match self.saved()? {
            Some(Saved::Committing(saved, _))
                if saved.id == draft.id && saved.text == draft.text =>
            {
                self.write_saved(&Saved::Committed {
                    draft: draft.id,
                    note,
                })
            }
            _ => Ok(()),
        }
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
