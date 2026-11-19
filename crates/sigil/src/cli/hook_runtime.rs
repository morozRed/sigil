use sigil_core::config::Tuning;
use sigil_core::{Config, Paths};
use sigil_hooks::agent_step::{AgentFailure, AgentRequest, Notice, Runtime};

pub(super) struct HookRuntime<'a>(pub &'a Paths);

impl Runtime for HookRuntime<'_> {
    fn ask(&self, request: AgentRequest<'_>) -> Result<String, AgentFailure> {
        let config =
            Config::load(&self.0.config_file()).map_err(|e| AgentFailure::Failed(e.to_string()))?;
        let run = sigil_acp::Unattended {
            agent: request.agent,
            prompt: request.prompt,
            cwd: request.cwd,
            timeout: request.timeout,
            tuning: Tuning::default(),
        };
        sigil_acp::ask_unattended(self.0, &config, run)
        .map_err(|error| match error {
            sigil_acp::UnattendedError::TimedOut => AgentFailure::TimedOut,
            sigil_acp::UnattendedError::Failed(reason) => AgentFailure::Failed(reason),
        })
    }

    fn notify(&self, notice: Notice<'_>) -> Result<(), String> {
        eprintln!("notify: {}", notice.title);
        Ok(())
    }
}
