mod context;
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

    /// A Summary line from the agent: `**bold**` marks the highlight, and code backticks are
    /// dropped, since the line has no code style.
    pub fn styled(line: &str) -> Self {
        let line = &line.replace('`', "");
        if let Some(at) = waiting_at(line) {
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

    /// Whether the line says an agent is waiting on the user.
    pub fn waits(line: &str) -> bool {
        waiting_at(line).is_some()
    }

    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            spans: Vec::new(),
        }
    }
}

/// Where "codex needs one answer from you" or "… is waiting on you" starts its waiting part.
fn waiting_at(line: &str) -> Option<usize> {
    line.find(" needs ")
        .filter(|&at| line[at..].contains(" from you"))
        .or_else(|| line.find(" is waiting on you"))
}
