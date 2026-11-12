use std::error::Error;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Args, Subcommand};
use sigil_core::config::{EnvValue, PermissionPolicy};
use sigil_core::{AgentId, Config, Paths};

/// List the ACP agents in config.yaml, or check that one starts and speaks ACP.
#[derive(Args)]
pub struct Agents {
    #[command(subcommand)]
    command: AgentsCommand,
}

#[derive(Subcommand)]
enum AgentsCommand {
    /// Print each agent profile and whether its command is found.
    List,
    /// Start the agent and send ACP `initialize` only, then stop it.
    Check {
        /// The agent's id in config.yaml, or `claude` for the built-in Claude Code adapter.
        id: AgentId,
        /// Seconds to wait for the agent to answer `initialize` before stopping it.
        #[arg(long, value_name = "SECS", default_value_t = sigil_acp::CHECK_TIMEOUT.as_secs())]
        timeout: u64,
    },
}

impl Agents {
    pub fn run(self) -> ExitCode {
        match self.command.run() {
            Ok(code) => code,
            Err(error) => {
                eprintln!("sigil agents: {error}");
                ExitCode::FAILURE
            }
        }
    }
}

impl AgentsCommand {
    fn run(self) -> Result<ExitCode, Box<dyn Error>> {
        let paths = Paths::resolve()?;
        let config = Config::load(&paths.config_file())?;
        match self {
            AgentsCommand::List => Ok(list(&config, &paths)),
            AgentsCommand::Check { id, timeout } => {
                let launch = sigil_acp::launch(sigil_acp::find(&config, Some(&id))?)?;
                let timeout = Duration::from_secs(timeout);
                let checked =
                    sigil_acp::check(&paths, &launch, timeout, sigil_acp::interrupted())?;
                let name = match (&checked.name, &checked.version) {
                    (Some(name), Some(version)) => format!("{name} {version}"),
                    _ => "(the agent sent no agentInfo)".into(),
                };
                println!("agent         {id}: {name}");
                println!("command       {}", launch.command.display());
                println!("protocol      {}", checked.protocol);
                println!("capabilities  {}", checked.capabilities);
                match &checked.auth_methods[..] {
                    [] => println!("auth          none asked for"),
                    methods => println!("auth          {}", methods.join(", ")),
                }
                println!("ready in      {} ms", checked.ready.as_millis());
                Ok(ExitCode::SUCCESS)
            }
        }
    }
}

fn list(config: &Config, paths: &Paths) -> ExitCode {
    if config.agents.is_empty() {
        println!(
            "No agents yet. Add one under agents: in {}.",
            paths.config_file().display()
        );
        return ExitCode::SUCCESS;
    }
    for profile in &config.agents {
        let mut line = format!("{}  {}", profile.id, profile.command.display());
        for arg in &profile.args {
            line.push(' ');
            line.push_str(arg);
        }
        let policy = policy_name(profile.policy);
        line.push_str(&format!("  policy {policy}"));
        let secrets = profile
            .env
            .iter()
            .filter(|(_, value)| matches!(value, EnvValue::Secret { .. }))
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>();
        if !secrets.is_empty() {
            line.push_str(&format!("  keychain {}", secrets.join(",")));
        }
        match sigil_acp::profile::command(profile) {
            Ok(_) => line.push_str("  ok"),
            Err(error) => line.push_str(&format!("  not ready: {error}")),
        }
        println!("{line}");
    }
    ExitCode::SUCCESS
}

fn policy_name(policy: PermissionPolicy) -> &'static str {
    match policy {
        PermissionPolicy::NotesAndCwd => "notes_and_cwd",
        PermissionPolicy::NotesOnly => "notes_only",
    }
}
