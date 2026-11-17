use std::fmt;
use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sigil_core::config::PermissionPolicy;
use sigil_core::{AgentId, Config, Paths};

use crate::{Ask, Outcome, StopReason, Transcript, ask, find, launch};

#[derive(Debug)]
pub enum UnattendedError {
    TimedOut,
    Failed(String),
}

impl fmt::Display for UnattendedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TimedOut => f.write_str("the agent timed out"),
            Self::Failed(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for UnattendedError {}

pub fn ask_unattended(
    paths: &Paths,
    config: &Config,
    agent: &AgentId,
    prompt: String,
    cwd: &Path,
    timeout: Duration,
) -> Result<String, UnattendedError> {
    ask_unattended_until(
        paths,
        config,
        agent,
        prompt,
        cwd,
        timeout,
        crate::interrupted(),
    )
}

pub fn ask_unattended_until(
    paths: &Paths,
    config: &Config,
    agent: &AgentId,
    prompt: String,
    cwd: &Path,
    timeout: Duration,
    stop: impl Future<Output = ()>,
) -> Result<String, UnattendedError> {
    let failed = |error: crate::Error| UnattendedError::Failed(error.to_string());
    let request = Ask::new(prompt, cwd)
        .map_err(failed)?
        .transcript(Transcript::Skip);
    let notes = paths.notes.canonicalize().map_err(|error| {
        UnattendedError::Failed(format!("cannot resolve the notes folder: {error}"))
    })?;
    if !request.cwd().starts_with(&notes) {
        return Err(UnattendedError::Failed(
            "an unattended agent's working folder must be inside notes/".into(),
        ));
    }
    let mut profile =
        launch(find(config, Some(agent)).map_err(failed)?.profile()).map_err(failed)?;
    profile.policy = PermissionPolicy::NotesOnly;
    let timed_out = AtomicBool::new(false);
    let finished = ask(paths, &profile, request, |_| {}, async {
        tokio::select! {
            () = tokio::time::sleep(timeout) => timed_out.store(true, Ordering::Relaxed),
            () = stop => {}
        }
    });
    if timed_out.load(Ordering::Relaxed) {
        return Err(UnattendedError::TimedOut);
    }
    let session = finished.map_err(failed)?.session;
    match session.outcome {
        Some(Outcome::Stopped(StopReason::EndTurn)) if !session.final_message.trim().is_empty() => {
            Ok(session.final_message)
        }
        Some(Outcome::Stopped(StopReason::EndTurn)) => Err(UnattendedError::Failed(
            "the agent returned no final message".into(),
        )),
        Some(Outcome::Stopped(reason)) => Err(UnattendedError::Failed(format!(
            "the agent stopped with {}",
            reason.as_str()
        ))),
        Some(Outcome::Failed(reason)) => Err(UnattendedError::Failed(reason)),
        None => Err(UnattendedError::Failed("the agent did not finish".into())),
    }
}
