//! Which notes belong to a stream of the saved Summary, for `sigil search --stream`.

use std::collections::HashSet;

use sigil_core::Paths;
use sigil_index::Hit;

use super::run;
use super::state::{NoteKey, State, StreamId};

/// The pointer a thread's cite would keep for `hit`.
pub fn note_key(paths: &Paths, hit: &Hit) -> NoteKey {
    super::input::key(paths, hit)
}

/// The notes cited by threads of the streams `name` names in the saved state. Streams called
/// exactly that win over those that only contain it, and case does not count.
pub fn matching_notes(paths: &Paths, name: &str) -> Result<HashSet<NoteKey>, String> {
    notes_of(&run::saved(paths), name)
}

fn notes_of(state: &State, name: &str) -> Result<HashSet<NoteKey>, String> {
    if state.streams().is_empty() {
        return Err("the Summary has no streams yet; `sigil summary` builds them".to_owned());
    }
    let wanted = name.trim().to_lowercase();
    let find = |matches: &dyn Fn(&str) -> bool| -> Vec<StreamId> {
        state
            .streams()
            .iter()
            .filter(|stream| matches(&stream.name.as_str().to_lowercase()))
            .map(|stream| stream.id)
            .collect()
    };
    let mut found = find(&|stream| stream == wanted);
    if found.is_empty() && !wanted.is_empty() {
        found = find(&|stream| stream.contains(&wanted));
    }
    if found.is_empty() {
        let names: Vec<&str> = state.streams().iter().map(|s| s.name.as_str()).collect();
        return Err(format!(
            "no stream matches {name:?}; the streams are {}",
            names.join(", ")
        ));
    }
    Ok(state
        .threads()
        .iter()
        .filter(|thread| thread.stream.is_some_and(|id| found.contains(&id)))
        .flat_map(|thread| thread.cites.iter().map(|cite| cite.key.clone()))
        .collect())
}
