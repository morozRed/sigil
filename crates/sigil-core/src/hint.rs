//! The save hint: what a line will be saved as, read from its words.

use crate::config::HintConfig;
use crate::note::{Intent, Tag};

const DONE: [&str; 5] = ["fixed", "done", "shipped", "merged", "landed"];
const TODO: [&str; 4] = ["tomorrow", "todo", "want to", "need to"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hint {
    pub intent: Option<Intent>,
    pub tag: Option<Tag>,
}

/// The intent rules are built in. The tag rules come from `config.yaml`, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HintRules {
    tags: Vec<(Vec<String>, Tag)>,
}

impl HintRules {
    /// An empty word matches every line, so it is left out.
    pub fn new(config: &HintConfig) -> HintRules {
        let tags = config.tags.iter().map(|rule| {
            let words = rule
                .any_of
                .iter()
                .filter(|word| !word.is_empty())
                .map(|word| word.to_lowercase())
                .collect();
            (words, rule.tag.clone())
        });
        HintRules {
            tags: tags.collect(),
        }
    }

    fn tag(&self, text: &str) -> Option<Tag> {
        self.tags
            .iter()
            .find(|(words, _)| words.iter().any(|word| text.contains(word.as_str())))
            .map(|(_, tag)| tag.clone())
    }
}

impl Default for HintRules {
    fn default() -> HintRules {
        HintRules::new(&crate::Config::default().hint)
    }
}

/// A word ends at a character that is not a Unicode letter, digit or `_`. The design's JS `\b` counts
/// only ASCII, so `fixedé` has no hint here and does in the design.
pub fn infer(text: &str, rules: &HintRules) -> Hint {
    let text = text.trim().to_lowercase();
    Hint {
        intent: intent(&text),
        tag: rules.tag(&text),
    }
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
