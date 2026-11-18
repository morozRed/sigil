use std::path::Path;
use std::time::Duration;

use sigil_core::AgentId;

pub struct AgentRequest<'a> {
    /// The hook asking, so a runtime can apply that hook's own settings (the brief's model).
    pub hook: &'a str,
    pub agent: &'a AgentId,
    pub prompt: String,
    pub cwd: &'a Path,
    pub timeout: Duration,
}

#[derive(Debug)]
pub enum AgentFailure {
    TimedOut,
    Failed(String),
}

pub struct Notice<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub link: Option<&'a str>,
}

pub trait Runtime {
    fn ask(&self, request: AgentRequest<'_>) -> Result<String, AgentFailure>;

    fn notify(&self, notice: Notice<'_>) -> Result<(), String>;
}

pub(crate) struct Local;

impl Runtime for Local {
    fn ask(&self, _: AgentRequest<'_>) -> Result<String, AgentFailure> {
        Err(AgentFailure::Failed(
            "run_agent requires the Sigil app runtime".into(),
        ))
    }

    fn notify(&self, notice: Notice<'_>) -> Result<(), String> {
        eprintln!("notify: {}", notice.title);
        Ok(())
    }
}
