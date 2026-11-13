pub mod config;
#[cfg(test)]
mod crash_tests;
mod error;
#[cfg(test)]
mod fault;
pub mod frontmatter;
pub mod hint;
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
pub use writer::{Commit, StoreHandle, Written};
