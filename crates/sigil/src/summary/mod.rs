pub mod templates;
pub mod today;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Highlight,
    Waiting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub spans: Vec<(std::ops::Range<usize>, Tone)>,
}

impl Line {
    pub fn new(parts: impl IntoIterator<Item = (impl AsRef<str>, Tone)>) -> Self {
        let mut text = String::new();
        let mut spans = Vec::new();
        for (part, tone) in parts {
            let start = text.len();
            text.push_str(part.as_ref());
            if tone != Tone::Plain && start != text.len() {
                spans.push((start..text.len(), tone));
            }
        }
        Self { text, spans }
    }

    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            spans: Vec::new(),
        }
    }
}
