//! Sigil's ACP client. It spawns an agent from a `config.yaml` profile, runs one read-only
//! prompt turn, and saves the turn as an `agent_session` note.

mod client;
mod login_path;
pub mod options;
mod pi_wrapper;
pub mod policy;
pub mod profile;
pub mod session;
mod status;
#[cfg(feature = "test-support")]
mod test_support;
mod unattended;

use std::fmt;
use std::path::PathBuf;

use sigil_core::AgentId;

pub use client::{
    Ask, CHECK_TIMEOUT, Checked, Event, Finished, Transcript, agent_log, ask, check, interrupted,
    read_only_meta,
};
pub use options::{AgentOptions, Level, ModelOption, cached as cached_options, discover};
pub use policy::{Policy, READ_CAP, ReadGauge, Verdict};
pub use profile::{Launch, find, launch, launch_agent};
pub use session::{Activity, AgentSession, Attached, Outcome, StopReason};
pub use status::{AgentStatus, status};
#[cfg(feature = "test-support")]
pub use test_support::fake_agent_path;
pub use unattended::{Unattended, UnattendedError, ask_unattended, ask_unattended_until};

#[derive(Debug)]
pub enum Error {
    UnknownAgent {
        id: AgentId,
        known: Vec<AgentId>,
    },
    NoAgentChosen {
        known: Vec<AgentId>,
    },
    Command {
        agent: AgentId,
        command: PathBuf,
        reason: String,
    },
    Secret {
        agent: AgentId,
        var: String,
        reason: String,
    },
    Cwd {
        path: PathBuf,
        reason: String,
    },
    Agent {
        agent: AgentId,
        reason: String,
    },
    Store(sigil_core::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let list = |known: &[AgentId]| match known {
            [] => "no agents are known".to_owned(),
            known => {
                let ids: Vec<&str> = known.iter().map(AgentId::as_str).collect();
                format!("known agents: {}", ids.join(", "))
            }
        };
        match self {
            Error::UnknownAgent { id, known } => write!(f, "no agent {id}; {}", list(known)),
            Error::NoAgentChosen { known } => {
                write!(f, "name an agent with --agent; {}", list(known))
            }
            Error::Command {
                agent,
                command,
                reason,
            } => write!(
                f,
                "agent {agent}: cannot run its command {}: {reason}",
                command.display()
            ),
            Error::Secret { agent, var, reason } => {
                write!(f, "agent {agent}: cannot read {var}: {reason}")
            }
            Error::Cwd { path, reason } => write!(f, "cwd {}: {reason}", path.display()),
            Error::Agent { agent, reason } => write!(f, "agent {agent}: {reason}"),
            Error::Store(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}
