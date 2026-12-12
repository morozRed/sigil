use std::fmt;
use std::path::Path;
use std::str::FromStr;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_yaml_ng::Mapping;
use ulid::Ulid;

pub const SCHEMA: u32 = 1;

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
    AgentSession,
    /// `brief` is the kind the removed morning brief wrote, so its old notes read as hook output.
    #[serde(alias = "brief")]
    HookOutput,
}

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

name!(AgentId, "agent id", slug);

name!(HookId, "hook id", slug);

name!(SessionId, "session id", |s| (!s.is_empty()
    && !s.contains('/')
    && !s.chars().any(char::is_whitespace))
.then_some(s));

name!(Tag, "tag", |s| {
    let s = s.strip_prefix('#').unwrap_or(s);
    let ok = !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || "-_/".contains(c));
    ok.then_some(s)
});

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

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: NoteId,
    pub kind: NoteKind,
    pub intent: Option<Intent>,
    pub created: Timestamp,
    pub tags: Vec<Tag>,
    pub source: Source,
    pub context: Option<CaptureContext>,
    pub extra: Mapping,
    pub body: String,
}

impl Note {
    pub fn agent_location(&self) -> (Option<&str>, Option<&str>) {
        let get = |key| self.extra.get(key).and_then(serde_yaml_ng::Value::as_str);
        (get("cwd"), get("branch"))
    }

    pub fn set_agent_location(&mut self, cwd: &Path, branch: Option<&str>) {
        self.extra
            .insert("cwd".into(), cwd.display().to_string().into());
        if let Some(branch) = branch {
            self.extra.insert("branch".into(), branch.into());
        } else {
            self.extra.remove("branch");
        }
    }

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    /// Names the draft from its first keystroke to its commit, retries included. Its note gets
    /// a fresh id when the commit starts, so the note is stamped at commit time.
    pub id: NoteId,
    /// The panel adds one per edit. An autosave that fires late with an older revision than the
    /// saved draft is dropped, so it cannot overwrite newer text.
    pub revision: u64,
    pub continues: Option<NoteId>,
    pub text: String,
    pub context: Option<CaptureContext>,
    /// What the save hint showed. They ride in the pending record, so a commit that recovers
    /// after a crash writes the note the user saw.
    pub intent: Option<Intent>,
    pub tags: Vec<Tag>,
}

impl Draft {
    pub fn new(text: impl Into<String>) -> Draft {
        Draft {
            id: NoteId::generate(),
            revision: 0,
            continues: None,
            text: text.into(),
            context: None,
            intent: None,
            tags: Vec::new(),
        }
    }

    pub(crate) fn into_note(self, id: NoteId) -> Note {
        let mut note = Note::with_id(id, self.text, Source::Panel);
        if let Some(parent) = self.continues {
            note.extra
                .insert("continues".into(), parent.to_string().into());
        }
        note.context = self.context;
        note.intent = self.intent;
        note.tags = self.tags;
        note
    }
}

#[cfg(test)]
#[path = "note_tests.rs"]
mod tests;
