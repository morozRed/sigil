pub mod config;
pub mod config_edit;
#[cfg(test)]
mod crash_tests;
mod error;
#[cfg(test)]
mod fault;
pub mod frontmatter;
pub mod hint;
mod known_agents;
pub mod note;
pub mod paths;
pub mod store;
pub mod writer;
pub mod yaml_edit;

pub use config::Config;
pub use config_edit::{Setting, SettingKind};
pub use error::{Error, Result};
pub use frontmatter::Parsed;
pub use known_agents::{BuiltIn, KnownAgent};
pub use note::{
    AgentId, AgentTool, CaptureContext, Draft, HookId, Intent, Note, NoteId, NoteKind, SCHEMA,
    SessionId, Source, Tag,
};
pub use paths::Paths;
pub use store::{Store, move_exclusive};
pub use writer::{Commit, Edit, StoreHandle, Written};
