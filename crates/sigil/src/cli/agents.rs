use std::collections::BTreeMap;
use std::error::Error;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::{Args, Subcommand, ValueEnum};
use sigil_acp::AgentStatus;
use sigil_core::config::{AgentProfile, EnvValue, PermissionPolicy, SecretRef};
use sigil_core::config_edit;
use sigil_core::{AgentId, Config, Paths};

use super::track::Track;

/// Add, remove, list or check the ACP agents in config.yaml, and set up session tracking.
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
    /// Add an agent profile to config.yaml. Options go before the command.
    Add {
        /// A name for the profile, such as `claude` or `my-agent`.
        id: AgentId,
        /// The ACP agent's executable.
        command: PathBuf,
        /// Arguments passed to the command.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
        /// What the agent may read: only notes, or notes and the working folder.
        #[arg(long, value_enum, default_value = "notes_and_cwd")]
        policy: Policy,
        /// An environment variable written into the file as KEY=VALUE.
        #[arg(long, value_name = "KEY=VALUE")]
        env: Vec<String>,
        /// An environment variable read from the Keychain as KEY=service/account.
        #[arg(long, value_name = "KEY=service/account")]
        secret: Vec<String>,
    },
    /// Remove an agent profile. Refused while summary.agent names it.
    Remove { id: AgentId },
    /// Change what an agent may read.
    Policy {
        id: AgentId,
        #[arg(value_enum)]
        policy: Policy,
    },
    /// List the models an agent offers and the efforts each takes, the values summary.model and
    /// summary.effort accept. Starts the agent without a prompt.
    Models {
        id: AgentId,
        /// Print what the last read cached instead of starting the agent.
        #[arg(long)]
        cached: bool,
    },
    /// Install, remove or report the hooks that let Sigil track Claude Code and Codex sessions.
    Track(Track),
}

#[derive(Clone, Copy, ValueEnum)]
enum Policy {
    #[value(name = "notes_only")]
    NotesOnly,
    #[value(name = "notes_and_cwd")]
    NotesAndCwd,
}

impl From<Policy> for PermissionPolicy {
    fn from(policy: Policy) -> PermissionPolicy {
        match policy {
            Policy::NotesOnly => PermissionPolicy::NotesOnly,
            Policy::NotesAndCwd => PermissionPolicy::NotesAndCwd,
        }
    }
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
        match self {
            AgentsCommand::Add {
                id,
                command,
                args,
                policy,
                env,
                secret,
            } => return add(id, command, args, policy.into(), &env, &secret),
            AgentsCommand::Remove { id } => {
                let path = Paths::resolve()?.config_file();
                config_edit::apply(&path, |text| config_edit::remove_agent(text, &id))?;
                println!("removed agent {id}");
                return Ok(ExitCode::SUCCESS);
            }
            AgentsCommand::Policy { id, policy } => {
                let policy = policy.into();
                let path = Paths::resolve()?.config_file();
                config_edit::apply(&path, |text| {
                    config_edit::set_agent_policy(text, &id, policy)
                })?;
                println!("{id}  policy {}", policy_name(policy));
                return Ok(ExitCode::SUCCESS);
            }
            AgentsCommand::Track(track) => return track.run(),
            _ => {}
        }
        let (paths, config) = Paths::resolve_with_config()?;
        match self {
            AgentsCommand::List => Ok(list(&config, &paths)),
            AgentsCommand::Check { id, timeout } => {
                let launch = sigil_acp::launch_agent(sigil_acp::find(&config, Some(&id))?)?;
                let timeout = Duration::from_secs(timeout);
                let checked = sigil_acp::check(&paths, &launch, timeout, sigil_acp::interrupted())?;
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
            AgentsCommand::Models { id, cached } => {
                let options = if cached {
                    sigil_acp::cached_options(&paths, &id)
                        .ok_or_else(|| format!("no models read for {id} yet; run without --cached"))?
                } else {
                    paths.ensure()?;
                    let launch = sigil_acp::launch_agent(sigil_acp::find(&config, Some(&id))?)?;
                    sigil_acp::discover(&paths, &launch, &paths.notes, sigil_acp::interrupted())?
                };
                print!("{}", models_table(&options));
                Ok(ExitCode::SUCCESS)
            }
            _ => unreachable!("handled above"),
        }
    }
}

/// One line per model: its value, its name, and the efforts it takes.
fn models_table(options: &sigil_acp::AgentOptions) -> String {
    let words = |levels: &[sigil_acp::Level]| {
        let values: Vec<&str> = levels.iter().map(|l| l.value.as_str()).collect();
        if values.is_empty() {
            "no effort choice".to_owned()
        } else {
            format!("effort {}", values.join(" "))
        }
    };
    if options.models.is_empty() {
        return format!("no model choice; {}\n", words(&options.efforts));
    }
    let width = options.models.iter().map(|m| m.value.len()).max().unwrap_or(0);
    options
        .models
        .iter()
        .map(|m| {
            let efforts = words(options.efforts_for(Some(&m.value)));
            format!("{:width$}  {}  ({efforts})\n", m.value, m.name)
        })
        .collect()
}

fn add(
    id: AgentId,
    command: PathBuf,
    args: Vec<String>,
    policy: PermissionPolicy,
    env: &[String],
    secret: &[String],
) -> Result<ExitCode, Box<dyn Error>> {
    let mut vars = BTreeMap::new();
    let mut secret_keys = Vec::new();
    for pair in env {
        let (key, value) = split_pair(pair, "--env", "KEY=VALUE")?;
        insert_env(&mut vars, key, EnvValue::Plain(value.to_owned()))?;
        if looks_secret(key) {
            secret_keys.push(key);
        }
    }
    for pair in secret {
        let (key, reference) = split_pair(pair, "--secret", "KEY=service/account")?;
        let (service, account) = match reference.split_once('/') {
            Some((service, account)) if !service.is_empty() && !account.is_empty() => {
                (service, account)
            }
            _ => return Err(format!("--secret takes KEY=service/account, not {pair:?}").into()),
        };
        let keychain = SecretRef {
            service: service.to_owned(),
            account: account.to_owned(),
        };
        insert_env(&mut vars, key, EnvValue::Secret { keychain })?;
    }
    let executable = is_executable(&command, &vars);
    let profile = AgentProfile {
        id: id.clone(),
        command,
        args,
        env: vars,
        policy,
    };
    let path = Paths::resolve()?.config_file();
    config_edit::apply(&path, |text| config_edit::add_agent(text, &profile))?;
    if !executable {
        eprintln!(
            "sigil agents: warning: {} is not an executable file; the profile is saved anyway",
            profile.command.display()
        );
    }
    for key in secret_keys {
        println!(
            "{key} is saved in config.yaml as plain text. Keep API keys in the Keychain with --secret {key}=service/account."
        );
    }
    println!("added agent {id}");
    Ok(ExitCode::SUCCESS)
}

fn split_pair<'a>(
    pair: &'a str,
    flag: &str,
    shape: &str,
) -> Result<(&'a str, &'a str), Box<dyn Error>> {
    match pair.split_once('=') {
        Some((key, value)) if !key.is_empty() => Ok((key, value)),
        _ => Err(format!("{flag} takes {shape}, not {pair:?}").into()),
    }
}

fn insert_env(
    vars: &mut BTreeMap<String, EnvValue>,
    key: &str,
    value: EnvValue,
) -> Result<(), Box<dyn Error>> {
    if vars.insert(key.to_owned(), value).is_some() {
        return Err(format!("{key} is given twice").into());
    }
    Ok(())
}

fn looks_secret(key: &str) -> bool {
    let key = key.to_ascii_uppercase();
    ["KEY", "TOKEN", "SECRET"]
        .iter()
        .any(|word| key.contains(word))
}

/// A bare name is looked up on the profile's `PATH` (from `--env`), or the process `PATH`, the way
/// a shell would.
fn is_executable(command: &Path, env: &BTreeMap<String, EnvValue>) -> bool {
    let runs = |path: &Path| {
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if command.components().count() > 1 {
        return runs(command);
    }
    let path = match env.get("PATH") {
        Some(EnvValue::Plain(value)) => Some(std::ffi::OsString::from(value)),
        _ => std::env::var_os("PATH"),
    };
    path.is_some_and(|dirs| std::env::split_paths(&dirs).any(|dir| runs(&dir.join(command))))
}

fn list(config: &Config, paths: &Paths) -> ExitCode {
    for agent in config.known_agents() {
        let status = status_words(&sigil_acp::status(paths, config, agent.id()));
        if agent.is_built_in() {
            println!("{}  built in  {status}", agent.id());
            continue;
        }
        let profile = agent.profile();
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
        println!("{line}  {status}");
    }
    ExitCode::SUCCESS
}

fn status_words(status: &AgentStatus) -> String {
    match status {
        AgentStatus::NotFound(reason) => format!("not found: {reason}"),
        AgentStatus::Untried => "not tried yet".into(),
        AgentStatus::Worked { at } => format!("worked {at:.0}"),
        AgentStatus::Failed { at, reason } => format!("failed {at:.0}: {reason}"),
    }
}

fn policy_name(policy: PermissionPolicy) -> &'static str {
    match policy {
        PermissionPolicy::NotesAndCwd => "notes_and_cwd",
        PermissionPolicy::NotesOnly => "notes_only",
    }
}
