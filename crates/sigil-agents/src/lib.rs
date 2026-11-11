//! Live Claude Code and Codex sessions, fed by their hooks through `sigil ingest`.

pub mod event;
pub mod ingest;
pub mod live;
mod note;
mod transcript;

pub use event::{AgentEvent, Dropped, EventKind};
pub use ingest::{Outcome, ingest};
pub use jiff::Timestamp;
pub use live::{AgentState, DoneReason, LiveSession, LiveStore};
