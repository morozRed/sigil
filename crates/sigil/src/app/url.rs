//! `sigil://` links. They come from outside the app, so everything here is parsed strictly and
//! a link that does not fit is rejected, never guessed at.

use std::fmt;

use sigil_core::NoteId;

use super::SCHEME;

#[derive(Debug, PartialEq)]
pub enum Url {
    Summon,
    Brief,
    Open(NoteId),
    Quit,
}

/// Longer than any link Sigil makes (a note link is under 60 bytes), so it is refused before it
/// is parsed or echoed.
const MAX_LINK: usize = 2048;
const CLIP: usize = 120;

#[derive(Debug, PartialEq)]
pub enum Rejected {
    TooLong(usize),
    Scheme,
    Host(String),
    Query { host: &'static str, query: String },
    Note(String),
}

impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Rejected::TooLong(bytes) => {
                write!(f, "{bytes} bytes is over the {MAX_LINK} byte limit")
            }
            Rejected::Scheme => write!(f, "not a {SCHEME}:// link"),
            Rejected::Host(host) => write!(f, "unknown action {:?}", clip(host)),
            Rejected::Query { host, query } => {
                write!(f, "{SCHEME}://{host} does not take {:?}", clip(query))
            }
            Rejected::Note(id) => write!(f, "note id {:?} is not a ULID", clip(id)),
        }
    }
}

/// What a log line says about a link: the link itself when it is short, else its start and its
/// size.
pub fn preview(raw: &str) -> String {
    let shown = clip(raw);
    if shown.len() == raw.len() {
        format!("{raw:?}")
    } else {
        format!("{shown:?}... ({} bytes)", raw.len())
    }
}

fn clip(text: &str) -> &str {
    let end = (0..=CLIP.min(text.len()))
        .rev()
        .find(|&at| text.is_char_boundary(at))
        .unwrap_or(0);
    &text[..end]
}

pub fn parse(raw: &str) -> Result<Url, Rejected> {
    if raw.len() > MAX_LINK {
        return Err(Rejected::TooLong(raw.len()));
    }
    let rest = strip_scheme(raw).ok_or(Rejected::Scheme)?;
    let rest = rest.split_once('#').map_or(rest, |(before, _)| before);
    let (host, query) = rest.split_once('?').unwrap_or((rest, ""));
    let host = host.strip_suffix('/').unwrap_or(host);
    match host.to_ascii_lowercase().as_str() {
        "brief" => no_query("brief", query).map(|()| Url::Brief),
        "summon" => no_query("summon", query).map(|()| Url::Summon),
        "quit" => no_query("quit", query).map(|()| Url::Quit),
        "open" => note(query).map(Url::Open),
        _ => Err(Rejected::Host(host.to_owned())),
    }
}

/// The link a notification click or a script uses to open a note.
pub fn open_link(id: NoteId) -> String {
    format!("{SCHEME}://open?note={id}")
}

fn strip_scheme(raw: &str) -> Option<&str> {
    let (scheme, rest) = raw.split_once("://")?;
    scheme.eq_ignore_ascii_case(SCHEME).then_some(rest)
}

fn no_query(host: &'static str, query: &str) -> Result<(), Rejected> {
    if query.is_empty() {
        Ok(())
    } else {
        Err(Rejected::Query {
            host,
            query: query.to_owned(),
        })
    }
}

/// Exactly `note=<ULID>`. A ULID has no `/`, `.` or `%`, so a path or an escaped id fails here.
fn note(query: &str) -> Result<NoteId, Rejected> {
    let id = query.strip_prefix("note=").ok_or_else(|| Rejected::Query {
        host: "open",
        query: query.to_owned(),
    })?;
    id.parse().map_err(|_| Rejected::Note(id.to_owned()))
}
