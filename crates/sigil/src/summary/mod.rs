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

    pub fn styled(line: &str) -> Self {
        let waiting = line
            .find(" needs ")
            .filter(|&at| line[at..].contains(" from you"))
            .or_else(|| line.find(" is waiting on you"));
        if let Some(at) = waiting {
            return Self::new([
                (line[..at].replace("**", ""), Tone::Highlight),
                (line[at..].replace("**", ""), Tone::Waiting),
            ]);
        }
        if !line.matches("**").count().is_multiple_of(2) {
            return Self::plain(line);
        }
        Self::new(line.split("**").enumerate().map(|(index, part)| {
            (
                part,
                if index.is_multiple_of(2) {
                    Tone::Plain
                } else {
                    Tone::Highlight
                },
            )
        }))
    }

    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            spans: Vec::new(),
        }
    }
}
