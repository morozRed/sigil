use std::fs::File;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use sigil_core::{NoteId, NoteKind, Parsed, Paths, Store};
use sigil_hooks::overview::clock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brief {
    pub id: NoteId,
    pub sections: [String; 3],
    pub summary: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub today: Option<Brief>,
    pub last: Option<String>,
    pub read: Option<NoteId>,
}

const HEADINGS: [&str; 3] = ["Shipped", "Waiting", "Next"];

fn sections(body: &str) -> [String; 3] {
    let mut sections = [String::new(), String::new(), String::new()];
    let mut section = None;
    for line in body.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            section = HEADINGS.iter().position(|name| heading.trim() == *name);
        } else if let Some(at) = section {
            let line = line.trim();
            if !line.is_empty() {
                if !sections[at].is_empty() {
                    sections[at].push(' ');
                }
                sections[at].push_str(line.strip_prefix("- ").unwrap_or(line));
            }
        }
    }
    sections
}

pub fn load(paths: &Paths) -> Snapshot {
    let date = clock().date().to_string();
    let dir = paths.notes.join("briefs");
    let store = Store::new(paths.clone());
    let read = read_marker(paths);
    let today = read_brief(&store, &dir.join(format!("{date}.md")));
    let last = if today.is_none() {
        latest_date(&dir, &date, &store)
    } else {
        None
    };
    Snapshot { today, last, read }
}

fn latest_date(dir: &Path, today: &str, store: &Store) -> Option<String> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let file = entry.file_name().into_string().ok()?;
            let date = file.strip_suffix(".md")?;
            (date.len() == 10 && date < today && entry.file_type().ok()?.is_file())
                .then(|| (date.to_owned(), entry.path()))
        })
        .collect();
    entries.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    entries
        .into_iter()
        .find_map(|(date, path)| read_brief(store, &path).map(|_| date))
}

fn read_brief(store: &Store, path: &Path) -> Option<Brief> {
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let (_, Parsed::Note(note)) = store.read(path).ok()? else {
        return None;
    };
    (note.kind == NoteKind::Brief).then(|| Brief {
        id: note.id,
        sections: sections(&note.body),
        summary: note
            .extra
            .get("summary")
            .and_then(serde_yaml_ng::Value::as_sequence)
            .into_iter()
            .flatten()
            .filter_map(serde_yaml_ng::Value::as_str)
            .filter(|line| !line.trim().is_empty())
            .take(3)
            .map(str::to_owned)
            .collect(),
    })
}

fn read_file(paths: &Paths) -> PathBuf {
    paths.state.join("brief-read.yaml")
}

fn read_marker(paths: &Paths) -> Option<NoteId> {
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(read_file(paths))
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut id = String::new();
    file.take(64).read_to_string(&mut id).ok()?;
    (id.len() < 64).then_some(())?;
    id.trim().parse().ok()
}

pub fn mark_read(paths: &Paths, id: NoteId) -> sigil_core::Result<()> {
    use sigil_core::writer::{Mode, write_atomic};
    write_atomic(
        &read_file(paths),
        format!("{id}\n").as_bytes(),
        Mode::Replace,
    )
}

#[cfg(test)]
#[path = "brief_tests.rs"]
mod tests;
