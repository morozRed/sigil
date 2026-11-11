use std::fmt;
use std::str::FromStr;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_yaml_ng::Mapping;
use ulid::Ulid;

/// The frontmatter schema this build writes. A note with a higher one is read-only here.
pub const SCHEMA: u32 = 1;

/// Sortable by time and safe in file names. Its time, cut to the second, is the note's `created`
/// and the stamp in its file name, so the id alone locates an inbox note.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct NoteId(Ulid);

impl NoteId {
    pub fn generate() -> NoteId {
        NoteId(Ulid::generate())
    }

    pub fn from_ulid(ulid: Ulid) -> Result<NoteId, String> {
        Timestamp::from_millisecond(ulid.timestamp_ms() as i64)
            .map(|_| NoteId(ulid))
            .map_err(|_| format!("{ulid} has a time outside the years 1970 to 9999"))
    }

    pub fn ulid(&self) -> Ulid {
        self.0
    }

    pub fn created(&self) -> Timestamp {
        Timestamp::from_second((self.0.timestamp_ms() / 1000) as i64)
            .expect("from_ulid checked the range")
    }

    /// The last six characters, which are random, so two notes saved in the same second differ.
    pub fn short(&self) -> String {
        self.0.to_string()[20..].to_owned()
    }
}

impl fmt::Display for NoteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for NoteId {
    type Err = String;

    fn from_str(s: &str) -> Result<NoteId, String> {
        let ulid = Ulid::from_string(s).map_err(|e| format!("{s:?} is not a ULID: {e}"))?;
        NoteId::from_ulid(ulid)
    }
}

impl TryFrom<String> for NoteId {
    type Error = String;

    fn try_from(s: String) -> Result<NoteId, String> {
        s.parse()
    }
}

impl From<NoteId> for String {
    fn from(id: NoteId) -> String {
        id.to_string()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteKind {
    Scrap,
    Brief,
    AgentSession,
    HookOutput,
}

/// From the save hint (SG-10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    Done,
    Todo,
    Question,
}

macro_rules! name {
    ($(#[$doc:meta])* $name:ident, $what:literal, $parse:expr) => {
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(into = "String", try_from = "String")]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = String;

            fn try_from(s: String) -> Result<$name, String> {
                let parse: fn(&str) -> Option<&str> = $parse;
                match parse(&s) {
                    Some(name) => Ok($name(name.to_owned())),
                    None => Err(format!("{s:?} is not a valid {}", $what)),
                }
            }
        }

        impl FromStr for $name {
            type Err = String;

            fn from_str(s: &str) -> Result<$name, String> {
                s.to_owned().try_into()
            }
        }

        impl From<$name> for String {
            fn from(name: $name) -> String {
                name.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

fn slug(s: &str) -> Option<&str> {
    let ok = !s.is_empty()
        && !s.starts_with('.')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    ok.then_some(s)
}

name!(
    /// Names an agent profile in `config.yaml`. Also a file name, so letters, digits, `-`, `_`, `.`.
    AgentId,
    "agent id",
    slug
);

name!(
    /// Names a hook, and its file `hooks/<id>.yaml`.
    HookId,
    "hook id",
    slug
);

name!(
    /// An agent's session id, also used in file names, so no `/` and no whitespace.
    SessionId,
    "session id",
    |s| (!s.is_empty() && !s.contains('/') && !s.chars().any(char::is_whitespace)).then_some(s)
);

name!(
    /// Stored without the `#`, which YAML would read as a comment.
    Tag,
    "tag",
    |s| {
        let s = s.strip_prefix('#').unwrap_or(s);
        let ok = !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || "-_/".contains(c));
        ok.then_some(s)
    }
);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentTool {
    ClaudeCode,
    Codex,
}

impl AgentTool {
    pub fn as_str(self) -> &'static str {
        match self {
            AgentTool::ClaudeCode => "claude-code",
            AgentTool::Codex => "codex",
        }
    }
}

impl FromStr for AgentTool {
    type Err = String;

    fn from_str(s: &str) -> Result<AgentTool, String> {
        [AgentTool::ClaudeCode, AgentTool::Codex]
            .into_iter()
            .find(|tool| tool.as_str() == s)
            .ok_or_else(|| format!("{s:?} is not claude-code or codex"))
    }
}

/// Who wrote a note. One string in frontmatter and in `sigil add --source`: `panel`, `cli`,
/// `hook:<id>`, `agent:<agent>:<session>` or `ingest:<tool>:<session>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Source {
    Panel,
    Cli,
    Hook(HookId),
    Agent { agent: AgentId, session: SessionId },
    Ingest { tool: AgentTool, session: SessionId },
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Source::Panel => f.write_str("panel"),
            Source::Cli => f.write_str("cli"),
            Source::Hook(hook) => write!(f, "hook:{hook}"),
            Source::Agent { agent, session } => write!(f, "agent:{agent}:{session}"),
            Source::Ingest { tool, session } => write!(f, "ingest:{}:{session}", tool.as_str()),
        }
    }
}

impl FromStr for Source {
    type Err = String;

    fn from_str(s: &str) -> Result<Source, String> {
        let parts: Vec<&str> = s.splitn(3, ':').collect();
        match parts[..] {
            ["panel"] => Ok(Source::Panel),
            ["cli"] => Ok(Source::Cli),
            ["hook", hook] => Ok(Source::Hook(hook.parse()?)),
            ["agent", agent, session] => Ok(Source::Agent {
                agent: agent.parse()?,
                session: session.parse()?,
            }),
            ["ingest", tool, session] => Ok(Source::Ingest {
                tool: tool.parse()?,
                session: session.parse()?,
            }),
            _ => Err(format!(
                "{s:?} is not panel, cli, hook:<id>, agent:<agent>:<session> or ingest:<tool>:<session>"
            )),
        }
    }
}

impl TryFrom<String> for Source {
    type Error = String;

    fn try_from(s: String) -> Result<Source, String> {
        s.parse()
    }
}

impl From<Source> for String {
    fn from(source: Source) -> String {
        source.to_string()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureContext {
    pub app: String,
    pub bundle_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<String>,
}

/// A schema 1 note. A file from a newer schema never becomes a `Note`, so Sigil cannot rewrite it.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: NoteId,
    pub kind: NoteKind,
    pub intent: Option<Intent>,
    pub created: Timestamp,
    pub tags: Vec<Tag>,
    pub source: Source,
    pub context: Option<CaptureContext>,
    /// Frontmatter keys Sigil does not know, kept in their order so a user's own keys survive.
    pub extra: Mapping,
    pub body: String,
}

impl Note {
    pub fn new(body: impl Into<String>, source: Source) -> Note {
        Note::with_id(NoteId::generate(), body, source)
    }

    pub fn with_id(id: NoteId, body: impl Into<String>, source: Source) -> Note {
        Note {
            id,
            kind: NoteKind::Scrap,
            intent: None,
            created: id.created(),
            tags: Vec::new(),
            source,
            context: None,
            extra: Mapping::new(),
            body: body.into(),
        }
    }
}

/// The capture in progress, kept in `state/draft.md`.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub text: String,
    pub context: Option<CaptureContext>,
    pub started: Timestamp,
}

impl Draft {
    pub fn new(text: impl Into<String>) -> Draft {
        Draft {
            text: text.into(),
            context: None,
            started: Timestamp::now(),
        }
    }

    pub fn into_note(self) -> Note {
        let mut note = Note::new(self.text, Source::Panel);
        note.context = self.context;
        note
    }
}

#[cfg(test)]
#[path = "note_tests.rs"]
mod tests;
