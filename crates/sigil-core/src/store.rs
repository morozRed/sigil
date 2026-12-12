use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use jiff::Timestamp;

use crate::error::{Error, Result};
use crate::frontmatter::{self, Parsed};
use crate::note::{Draft, Note, NoteId, NoteKind};
use crate::paths::{PENDING, Paths, hidden_component};
use crate::writer::{
    Mode, create_dir_durable, create_dirs_synced, remove_file, rename, sync_dir, write_atomic,
};
use crate::yaml_edit;

/// A draft commit that has not ended: the draft as Enter sent it and the note id it chose.
#[derive(Clone, Debug, PartialEq)]
struct Pending {
    draft: Draft,
    note: NoteId,
}

/// The drafts that ended last, oldest first, committed as a note or cleared. A late autosave or
/// a repeated Enter arrives within moments of its draft's end, so a few dozen ends are enough.
#[derive(Debug, Default)]
struct Ended(Vec<End>);

#[derive(Clone, Copy, Debug)]
struct End {
    draft: NoteId,
    revision: u64,
    note: Option<NoteId>,
}

const ENDED_KEPT: usize = 32;

impl Ended {
    fn parse(text: &str) -> Ended {
        let end = |line: &str| {
            let mut fields = line.split(' ');
            let draft = fields.next()?.parse().ok()?;
            let revision = fields.next()?.parse().ok()?;
            let note = match fields.next()? {
                "-" => None,
                id => Some(id.parse().ok()?),
            };
            Some(End {
                draft,
                revision,
                note,
            })
        };
        Ended(text.lines().filter_map(end).collect())
    }

    fn render(&self) -> String {
        self.0
            .iter()
            .map(|end| {
                let note = end.note.map_or_else(|| "-".to_owned(), |id| id.to_string());
                format!("{} {} {note}\n", end.draft, end.revision)
            })
            .collect()
    }

    fn covering(&self, draft: &Draft) -> Option<End> {
        self.0
            .iter()
            .find(|end| end.draft == draft.id && end.revision >= draft.revision)
            .copied()
    }

    fn push(&mut self, mut end: End) {
        if let Some(at) = self.0.iter().position(|old| old.draft == end.draft) {
            let old = self.0.remove(at);
            end.revision = end.revision.max(old.revision);
            end.note = end.note.or(old.note);
        }
        self.0.push(end);
        let over = self.0.len().saturating_sub(ENDED_KEPT);
        self.0.drain(..over);
    }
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
        create_dirs_synced(&self.paths.notes, &dir)?;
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

    /// Replaces the body of the note at `path` and sets `edited` in its frontmatter. Every
    /// other line of the frontmatter stays as written, `created` included, so the note keeps
    /// its place in the day it was captured. Only a note this Sigil reads in full is rewritten,
    /// and never an agent session note, whose body `sigil ingest` owns.
    pub fn edit_body(&self, path: &Path, body: &str, edited: Timestamp) -> Result<()> {
        let refuse = |reason: String| Error::Note {
            path: path.to_owned(),
            reason,
        };
        let (text, parsed) = self.read(path)?;
        if let Some(warning) = parsed.warning(path) {
            return Err(refuse(warning));
        }
        if matches!(&parsed, Parsed::Note(note) if note.kind == NoteKind::AgentSession) {
            return Err(refuse("is an agent session note".into()));
        }
        let (head, _) = frontmatter::split(&text)
            .map_err(refuse)?
            .ok_or_else(|| refuse("has no frontmatter".into()))?;
        let head = yaml_edit::set_scalar(head, &["edited"], &edited.to_string()).map_err(refuse)?;
        let newline = if body.ends_with('\n') { "" } else { "\n" };
        let edited = format!("---\n{head}---\n{body}{newline}");
        frontmatter::parse(path, &edited)?;
        write_atomic(path, edited.as_bytes(), Mode::Replace)
    }

    /// An explicit correction belongs to the source file. Verify the id again on
    /// the writer, since a file may have moved or been replaced after selection.
    pub fn change_link(
        &self,
        path: &Path,
        id: NoteId,
        parent: Option<NoteId>,
        undo: bool,
        at: Timestamp,
    ) -> Result<()> {
        let refuse = |reason: String| Error::Note {
            path: path.to_owned(),
            reason,
        };
        let canonical = path.canonicalize().map_err(Error::io(path))?;
        let root = self
            .paths
            .notes
            .canonicalize()
            .map_err(Error::io(&self.paths.notes))?;
        if !canonical.starts_with(&root) || path.is_symlink() {
            return Err(refuse("outside the notes folder".into()));
        }
        let (text, parsed) = self.read(path)?;
        if !matches!(&parsed,Parsed::Note(n) if n.kind==NoteKind::Scrap && n.id==id)
            || parsed.warning(path).is_some()
        {
            return Err(refuse("the original capture changed".into()));
        }
        let (head, body) = frontmatter::split(&text)
            .map_err(refuse)?
            .ok_or_else(|| refuse("missing frontmatter".into()))?;
        let Parsed::Note(note) = parsed else {
            unreachable!()
        };
        let parent = parent.map(|p| p.to_string());
        let (expected, value) = if undo {
            (Some("separate"), parent.as_deref())
        } else {
            (parent.as_deref(), Some("separate"))
        };
        if note.extra.get("continues").map(|v| v.as_str()) != expected.map(Some) {
            return Err(refuse("the link changed".into()));
        }
        let changed = match value {
            Some(v) => yaml_edit::set_scalar(head, &["continues"], v),
            None => yaml_edit::remove_key(head, &["continues"]),
        }
        .map_err(refuse)?;
        let changed =
            yaml_edit::set_scalar(&changed, &["edited"], &at.to_string()).map_err(refuse)?;
        let mut out = text.clone();
        let start = if text.starts_with("---\r\n") { 5 } else { 4 };
        out.replace_range(start..start + head.len(), &changed);
        let verified = frontmatter::parse(path, &out)?;
        if !matches!(verified, Parsed::Note(n) if n.id == id && n.body == body
            && n.extra.get("continues").and_then(|v|v.as_str()) == value
            && n.extra.get("edited").and_then(|v|v.as_str()) == Some(at.to_string().as_str()))
        {
            return Err(refuse("could not verify the correction".into()));
        }
        write_atomic(path, out.as_bytes(), Mode::Replace)
    }

    /// Puts a trashed file back at `to`, and never over a file that took its place.
    pub fn restore_trashed(&self, from: &Path, to: &Path) -> Result<()> {
        match std::fs::symlink_metadata(to) {
            Ok(_) => return Err(Error::io(to)(ErrorKind::AlreadyExists.into())),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(Error::io(to)(e)),
        }
        let dir = to.parent().expect("a file path has a folder");
        create_dirs_synced(&self.paths.notes, dir)?;
        move_exclusive(from, to)
    }

    /// Drops a late autosave: one of a draft that ended, or whose commit is pending, at its
    /// revision or a later one, and one older than the saved draft. Before a draft replaces
    /// another in `draft.md` that has not ended, it saves that one as pending, which the next
    /// launch commits.
    pub fn save_draft(&self, draft: &Draft) -> Result<()> {
        let ended = self.ended()?;
        let live = self.live_for(draft).ok().flatten();
        let unsaved = |draft: &Draft| {
            ended.covering(draft).is_none()
                && self
                    .pending(draft.id)
                    .ok()
                    .flatten()
                    .is_none_or(|pending| pending.draft.revision < draft.revision)
        };
        let older = live
            .as_ref()
            .is_some_and(|live| live.id == draft.id && live.revision > draft.revision);
        if older || !unsaved(draft) {
            return Ok(());
        }
        if let Some(live) = live.filter(|live| live.id != draft.id && unsaved(live)) {
            // A draft leaves `draft.md` without ending only when its Enter failed before the
            // commit was saved as pending, so its Enter still stands.
            self.write_pending(&live, NoteId::generate())?;
        }
        create_dir_durable(&self.paths.state)?;
        let text = frontmatter::render_draft(draft, None);
        write_atomic(&self.draft_path(draft), text.as_bytes(), Mode::Replace)
    }

    /// Ends every draft commit that a crash or a failure left pending, then returns the draft
    /// to show. Call it before the handle takes a job, since both write `state/`.
    pub fn load_draft(&self) -> Result<Option<Draft>> {
        let live = self.live()?;
        for pending in self.pendings()? {
            // One that fails stays pending for the next launch.
            if pending.draft.continues.is_some() {
                if let Ok(saved) = self.live_for(&pending.draft) {
                    let _ = self.recover(pending, saved.as_ref());
                }
            } else {
                let _ = self.recover(pending, live.as_ref());
            }
        }
        let Some(live) = live else {
            return Ok(None);
        };
        if self.ended()?.covering(&live).is_some() {
            return Ok(None);
        }
        match self.pending(live.id)? {
            Some(pending) if pending.draft.revision >= live.revision => Ok(Some(pending.draft)),
            _ => Ok(Some(live)),
        }
    }

    /// Stamps the note at commit time and returns its id and path. The text is first saved as
    /// pending under the note id the commit chose, apart from `draft.md`, so the next draft's
    /// autosave cannot overwrite it, and a retry with the same text reuses that id. A repeat of
    /// a commit that ended returns its note.
    pub fn commit_draft(&self, draft: &Draft) -> Result<(NoteId, PathBuf)> {
        if let Some(note) = self.ended()?.covering(draft).and_then(|end| end.note) {
            return Ok((note, self.find(note)?));
        }
        let (note, path) = match self.pending(draft.id)? {
            Some(pending) if pending.draft.text == draft.text => {
                (pending.note, self.commit_pending_note(draft, pending.note)?)
            }
            _ => {
                let note = NoteId::generate();
                self.write_pending(draft, note)?;
                (note, self.commit(&draft.clone().into_note(note))?)
            }
        };
        // The note and its folders are durable, so the commit succeeded. Until `end` lands, the
        // pending record drops late autosaves of this draft, and the next launch ends it.
        let _ = self.end(draft, Some(note));
        Ok((note, path))
    }

    /// Ends the draft at its revision. Its autosaves up to that revision are dropped, and its
    /// saved text and any failed commit of it are removed.
    pub fn clear_draft(&self, draft: &Draft) -> Result<()> {
        self.end(draft, None)
    }

    /// The user's Enter stands, so a commit whose note never landed is committed again under the
    /// note id it chose. However often this runs, that makes one note. A draft the user kept
    /// editing after its commit failed holds newer text, which the live draft restores.
    fn recover(&self, pending: Pending, live: Option<&Draft>) -> Result<()> {
        let Pending { draft, note } = pending;
        let edited = live.is_some_and(|live| live.id == draft.id && live.revision > draft.revision);
        if edited || self.ended()?.covering(&draft).is_some() {
            return remove(&self.paths.pending(draft.id));
        }
        self.commit_pending_note(&draft, note)?;
        self.end(&draft, Some(note))
    }

    fn commit_pending_note(&self, draft: &Draft, note: NoteId) -> Result<PathBuf> {
        let in_inbox = self
            .inbox_paths(note)
            .iter()
            .any(|path| self.holds(path, note));
        if !in_inbox && let Some(moved) = self.search(note)? {
            return Ok(moved);
        }
        self.commit(&draft.clone().into_note(note))
    }

    /// The removals skip their own fsync. Once `ended` names the draft, a file that comes back
    /// is ignored, and the next write in `state/` syncs the folder.
    fn end(&self, draft: &Draft, note: Option<NoteId>) -> Result<()> {
        let mut ended = self.ended()?;
        ended.push(End {
            draft: draft.id,
            revision: draft.revision,
            note,
        });
        create_dir_durable(&self.paths.state)?;
        write_atomic(
            &self.paths.ended(),
            ended.render().as_bytes(),
            Mode::Replace,
        )?;
        let pending = self.pending(draft.id).ok().flatten();
        if pending.is_some_and(|pending| pending.draft.revision <= draft.revision) {
            let _ = remove(&self.paths.pending(draft.id));
        }
        let live = self.live_for(draft).ok().flatten();
        if live.is_some_and(|live| live.id == draft.id && live.revision <= draft.revision) {
            let _ = remove(&self.draft_path(draft));
        }
        Ok(())
    }

    fn draft_path(&self, draft: &Draft) -> PathBuf {
        if draft.continues.is_some() {
            self.paths.state.join(format!("follow-{}.md", draft.id))
        } else {
            self.paths.draft()
        }
    }

    fn live_for(&self, draft: &Draft) -> Result<Option<Draft>> {
        Ok(self
            .read_draft(&self.draft_path(draft))?
            .map(|(draft, _)| draft))
    }

    /// Follow-ups never occupy the capture draft. Read after pending commits recover.
    pub fn follow_ups(&self) -> Result<Vec<Draft>> {
        let ended = self.ended()?;
        let entries = match std::fs::read_dir(&self.paths.state) {
            Ok(e) => e,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(Error::io(&self.paths.state)(e)),
        };
        let mut drafts = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("follow-") && n.ends_with(".md"))
                && let Ok(Some((d, None))) = self.read_draft(&path)
                && d.continues.is_some()
                && self.draft_path(&d) == path
                && ended.covering(&d).is_none()
            {
                drafts.push(d);
            }
        }
        Ok(drafts)
    }

    fn live(&self) -> Result<Option<Draft>> {
        Ok(self
            .read_draft(&self.paths.draft())?
            .map(|(draft, _)| draft))
    }

    fn pending(&self, draft: NoteId) -> Result<Option<Pending>> {
        let read = self.read_draft(&self.paths.pending(draft))?;
        Ok(read.and_then(|(draft, note)| Some(Pending { draft, note: note? })))
    }

    /// A record that cannot be read is skipped, and stays for a later launch.
    fn pendings(&self) -> Result<Vec<Pending>> {
        let entries = match std::fs::read_dir(&self.paths.state) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(Error::io(&self.paths.state)(e)),
        };
        let ids = entries.filter_map(|entry| {
            let name = entry.ok()?.file_name();
            let id = name.to_str()?.strip_prefix(PENDING)?.strip_suffix(".md")?;
            id.parse::<NoteId>().ok()
        });
        Ok(ids
            .filter_map(|id| self.pending(id).ok().flatten())
            .collect())
    }

    fn write_pending(&self, draft: &Draft, note: NoteId) -> Result<()> {
        create_dir_durable(&self.paths.state)?;
        let text = frontmatter::render_draft(draft, Some(note));
        write_atomic(
            &self.paths.pending(draft.id),
            text.as_bytes(),
            Mode::Replace,
        )
    }

    fn read_draft(&self, path: &Path) -> Result<Option<(Draft, Option<NoteId>)>> {
        match std::fs::read_to_string(path) {
            Ok(text) => frontmatter::parse_draft(path, &text).map(Some),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Error::io(path)(e)),
        }
    }

    fn ended(&self) -> Result<Ended> {
        let path = self.paths.ended();
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(Ended::parse(&text)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Ended::default()),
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
                    _ if hidden_component(&entry.file_name()) => {}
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

/// Moves a file to a name nothing holds. The Trash can sit on another volume than the notes,
/// where a rename cannot reach, so the bytes are written there and the source removed.
pub fn move_exclusive(from: &Path, to: &Path) -> Result<()> {
    match rename(from, to, Mode::CreateNew) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::CrossesDevices => {
            let bytes = std::fs::read(from).map_err(Error::io(from))?;
            write_atomic(to, &bytes, Mode::CreateNew)?;
            remove_file(from).map_err(Error::io(from))?;
        }
        Err(e) => return Err(Error::io(to)(e)),
    }
    sync_dir(to.parent().expect("a file path has a folder"))
}

fn remove(path: &Path) -> Result<()> {
    match remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(Error::io(path)(e)),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
