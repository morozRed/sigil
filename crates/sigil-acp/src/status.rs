//! Whether an agent can work, in one call: [`status`]. The panel's Settings rows and choices and
//! `sigil agents list` all call it, so "is this agent OK" is answered one way.
//!
//! It combines a cheap probe (is the command found, on the profile's PATH or the login PATH) with
//! the last real outcome. The client records an outcome at the end of every `check` and every
//! `ask` (summary, hooks, `sigil ask`). `record` below is the only writer of
//! `state/acp/<id>.json`, and nothing outside this crate can call it.
//!
//! An outcome stores a fingerprint of the profile it ran (id, command name and args), so after
//! the user edits a profile an old failure stops showing without anyone clearing it.

use std::path::PathBuf;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sigil_core::config::AgentProfile;
use sigil_core::writer::{Mode, write_atomic};
use sigil_core::{AgentId, Config, Paths};

use crate::login_path;
use crate::profile::{self, Launch};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentStatus {
    /// No such agent, or its command is not found even on the login PATH. The reason says which.
    NotFound(String),
    /// Found, but never run with this profile.
    Untried,
    /// The last check or turn with this profile reached its end.
    Worked { at: Timestamp },
    /// The last check or turn with this profile failed. `reason` is one short line.
    Failed { at: Timestamp, reason: String },
}

/// A profile lookup, a PATH search and one small JSON read. It spawns nothing except, on a
/// missing bare command, the login shell once a minute at most (see `login_path`), so call it on
/// a worker, never on the UI thread.
pub fn status(paths: &Paths, config: &Config, id: &AgentId) -> AgentStatus {
    let Some(agent) = config.agent(id) else {
        return AgentStatus::NotFound(format!("no agent {id}"));
    };
    status_of(paths, agent.profile(), agent.requires())
}

fn status_of(paths: &Paths, profile: &AgentProfile, requires: Option<&str>) -> AgentStatus {
    let id = &profile.id;
    if let Some(required) = requires
        && let Err(error) = profile::require_with(profile, required, login_path::on_miss)
    {
        return AgentStatus::NotFound(first_line(&error.to_string()));
    }
    let resolved = match profile::command(profile) {
        Ok(resolved) => resolved,
        Err(error) => return AgentStatus::NotFound(first_line(&error.to_string())),
    };
    let print = fingerprint(id, &resolved, &profile.args);
    match read(paths, id) {
        Some(Recorded {
            fingerprint,
            at,
            failure,
        }) if fingerprint == print => match (at.parse(), failure) {
            (Ok(at), None) => AgentStatus::Worked { at },
            (Ok(at), Some(reason)) => AgentStatus::Failed { at, reason },
            (Err(_), _) => AgentStatus::Untried,
        },
        _ => AgentStatus::Untried,
    }
}

#[derive(Serialize, Deserialize)]
struct Recorded {
    fingerprint: String,
    /// RFC 3339.
    at: String,
    /// `None` when it worked.
    failure: Option<String>,
}

/// Called from `client::check` and `client::ask` with the outcome. Best effort: a failed write is
/// ignored, because the run's own result is what callers see.
pub(crate) fn record(paths: &Paths, launch: &Launch, result: Result<(), &str>) {
    let recorded = Recorded {
        fingerprint: fingerprint(&launch.agent, &launch.command, &launch.args),
        at: Timestamp::now().to_string(),
        failure: result.err().map(first_line),
    };
    let path = file(paths, &launch.agent);
    let Ok(json) = serde_json::to_vec(&recorded) else {
        return;
    };
    if let Some(dir) = path.parent()
        && std::fs::create_dir_all(dir).is_ok()
    {
        let _ = write_atomic(&path, &json, Mode::Replace);
    }
}

fn read(paths: &Paths, id: &AgentId) -> Option<Recorded> {
    let bytes = std::fs::read(file(paths, id)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn file(paths: &Paths, id: &AgentId) -> PathBuf {
    paths.state.join("acp").join(format!("{id}.json"))
}

fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_owned()
}

/// FNV-1a over the parts of a profile that decide what runs: id, resolved command path, and args.
/// The policy is left out because an unattended run overrides it.
fn fingerprint(id: &AgentId, command: &std::path::Path, args: &[String]) -> String {
    let command = command.to_string_lossy();
    let mut hash: u64 = 0xcbf29ce484222325;
    let parts = std::iter::once(id.as_str())
        .chain(std::iter::once(command.as_ref()))
        .chain(args.iter().map(String::as_str));
    for part in parts {
        for byte in part.bytes().chain(std::iter::once(0)) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    format!("{hash:016x}")
}

#[cfg(test)]
#[path = "status_tests.rs"]
mod tests;
