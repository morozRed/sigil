//! Sigil's note model and the Markdown store under `~/.sigil`. Notes on disk are the only
//! source of truth. External text is parsed into these types at the file boundary.

pub mod config;
mod error;
pub mod frontmatter;
pub mod note;
pub mod paths;
pub mod store;
pub mod writer;

pub use config::Config;
pub use error::{Error, Result};
pub use frontmatter::Parsed;
pub use note::{
    AgentId, AgentTool, CaptureContext, Draft, HookId, Intent, Note, NoteId, NoteKind, SCHEMA,
    SessionId, Source, Tag,
};
pub use paths::Paths;
pub use store::Store;
pub use writer::{StoreHandle, Written};
