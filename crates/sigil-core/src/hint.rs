//! The save hint: what a line will be saved as, read from its words.

use crate::note::{Intent, Tag};

const DONE: [&str; 5] = ["fixed", "done", "shipped", "merged", "landed"];
const TODO: [&str; 4] = ["tomorrow", "todo", "want to", "need to"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hint {
    pub intent: Option<Intent>,
    /// The line's inline `#tags`, lowercased, each once, in the order first written.
    pub tags: Vec<Tag>,
}

/// A word ends at a character that is not a Unicode letter, digit or `_`. The design's JS `\b` counts
/// only ASCII, so `fixedé` has no hint here and does in the design.
pub fn infer(text: &str) -> Hint {
    let tags = tags(text);
    let text = text.trim().to_lowercase();
    Hint {
        intent: intent(&text),
        tags,
    }
}

/// A `#tag` begins the text or follows whitespace, so a URL's fragment and `foo#bar` are none.
/// It runs while ASCII letters, digits, `_` and `-` do, and starts with a letter, so `#123` stays
/// an issue number.
fn tags(text: &str) -> Vec<Tag> {
    let mut found: Vec<Tag> = Vec::new();
    for (at, _) in text.match_indices('#') {
        if text[..at]
            .chars()
            .next_back()
            .is_some_and(|before| !before.is_whitespace())
        {
            continue;
        }
        let rest = &text[at + 1..];
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
            .unwrap_or(rest.len());
        let token = &rest[..end];
        if !token.starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        if let Ok(tag) = token.to_ascii_lowercase().parse::<Tag>()
            && !found.contains(&tag)
        {
            found.push(tag);
        }
    }
    found
}

fn intent(text: &str) -> Option<Intent> {
    if DONE.iter().any(|word| starts_with_word(text, word)) {
        Some(Intent::Done)
    } else if TODO.iter().any(|phrase| has_word(text, phrase)) {
        Some(Intent::Todo)
    } else if text.ends_with('?') {
        Some(Intent::Question)
    } else {
        None
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn starts_with_word(text: &str, word: &str) -> bool {
    text.strip_prefix(word)
        .is_some_and(|rest| !rest.starts_with(is_word))
}

fn has_word(text: &str, phrase: &str) -> bool {
    text.match_indices(phrase).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + phrase.len()..].chars().next();
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    })
}

#[cfg(test)]
#[path = "hint_tests.rs"]
mod tests;
