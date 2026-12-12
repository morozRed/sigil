//! Small, local reading aids over personal captures. Similarity only proposes a
//! detour. It never writes metadata or joins two histories.
use sigil_core::{Intent, NoteId};
use sigil_index::Capture;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Question,
    Idea,
    Decision,
    Observation,
    Task,
    Closed,
}

pub fn kind(note: &Capture) -> Kind {
    let line = note.title.trim().to_lowercase();
    let begins = |starts: &[&str]| starts.iter().any(|s| line.starts_with(s));
    if note.intent == Some(Intent::Done) || begins(&["done:", "dropped:"]) {
        Kind::Closed
    } else if note.intent == Some(Intent::Question) || line.ends_with(['?', '？']) {
        Kind::Question
    } else if begins(&[
        "decided ",
        "we decided ",
        "decision:",
        "i decided ",
        "we chose ",
        "i chose ",
    ]) {
        Kind::Decision
    } else if begins(&[
        "idea:",
        "maybe ",
        "what if ",
        "could try ",
        "try ",
        "we could ",
    ]) {
        Kind::Idea
    } else if note.intent == Some(Intent::Todo) {
        Kind::Task
    } else {
        Kind::Observation
    }
}

#[derive(Default)]
pub struct Connections {
    children: BTreeMap<NoteId, Vec<NoteId>>,
    pub suggestions: BTreeMap<NoteId, Vec<NoteId>>,
}

fn terms(title: &str) -> BTreeSet<String> {
    const COMMON: &str = "about after again already another before being better could doing first going great having ideas later maybe might needs should something still their there these think those today tomorrow trying using want wants where which would working thing things really started finished update change changes";
    title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 5 && w.chars().any(char::is_alphabetic))
        .map(str::to_lowercase)
        .filter(|w| !COMMON.split_whitespace().any(|x| x == w))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .take(20)
        .collect()
}

impl Connections {
    pub fn build(captures: &[Capture]) -> Self {
        let mut result = Self::default();
        let mut index: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, c) in captures.iter().enumerate() {
            let Some(id) = c.id else { continue };
            if let Some(parent) = c.parent {
                result.children.entry(parent).or_default().push(id);
            }
            if c.separate || kind(c) == Kind::Closed {
                continue;
            }
            for word in terms(&c.title) {
                index.entry(word).or_default().push(i);
            }
        }
        // Very frequent terms are poor evidence and must not create quadratic work.
        let mut scores: BTreeMap<usize, BTreeMap<usize, usize>> = BTreeMap::new();
        let limit = (captures.len() / 10).clamp(10, 32);
        for positions in index.values().filter(|v| (2..=limit).contains(&v.len())) {
            for &a in positions {
                for &b in positions {
                    if a != b {
                        *scores.entry(a).or_default().entry(b).or_default() += 1;
                    }
                }
            }
        }
        for (i, candidates) in scores {
            let mut ranked: Vec<_> = candidates
                .into_iter()
                .filter(|&(_, score)| score >= 2)
                .collect();
            ranked.sort_by_key(|&(j, score)| (std::cmp::Reverse(score), j));
            if let Some(id) = captures[i].id
                && !ranked.is_empty()
            {
                result.suggestions.insert(
                    id,
                    ranked
                        .into_iter()
                        .filter_map(|(j, _)| captures[j].id)
                        .take(6)
                        .collect(),
                );
            }
        }
        result
    }

    pub fn linked<'a>(
        &self,
        ids: &mut BTreeSet<NoteId>,
        lookup: impl Fn(NoteId) -> Option<&'a Capture>,
    ) {
        let mut stack: Vec<_> = ids.iter().copied().collect();
        while let Some(id) = stack.pop() {
            let parent = lookup(id)
                .and_then(|c| c.parent)
                .filter(|p| lookup(*p).is_some());
            for next in parent
                .into_iter()
                .chain(self.children.get(&id).into_iter().flatten().copied())
            {
                if ids.insert(next) {
                    stack.push(next)
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "connections_tests.rs"]
mod tests;
