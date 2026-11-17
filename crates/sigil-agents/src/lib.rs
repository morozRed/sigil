pub mod detail;
pub mod event;
pub mod ingest;
pub mod live;
mod note;
mod title;
pub mod tracking;
mod transcript;

pub use detail::{Detail, Excerpt};
pub use event::{AgentEvent, Dropped, EventKind};
pub use ingest::{Outcome, ingest};
pub use jiff::Timestamp;
pub use live::{AgentState, Damaged, DoneReason, LiveSession, LiveStore, Loaded};
pub use note::{find_session_note, session_note_matches, session_note_path};
