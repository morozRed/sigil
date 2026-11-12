use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use sigil_core::config::{AgentProfile, EnvValue, PermissionPolicy, SecretRef};
use sigil_core::{AgentId, Config};

use crate::Error;

/// A profile ready to spawn: the command found, and every Keychain secret read. It lives only
/// in memory, so a secret never reaches disk.
#[derive(Clone)]
pub struct Launch {
    pub agent: AgentId,
    pub command: PathBuf,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub policy: PermissionPolicy,
}

impl std::fmt::Debug for Launch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Launch")
            .field("agent", &self.agent)
            .field("command", &self.command)
            .field("args", &self.args)
            .field("env", &self.env.keys().collect::<Vec<_>>())
            .field("policy", &self.policy)
            .finish()
    }
}

/// Used for `--agent claude` when config.yaml has no `claude` entry. The pin is the adapter
/// version spike A3 checked.
static CLAUDE: LazyLock<AgentProfile> = LazyLock::new(|| AgentProfile {
    id: "claude".parse().expect("claude is a valid agent id"),
    command: "npx".into(),
    args: vec![
        "--yes".into(),
        "@agentclientprotocol/claude-agent-acp@0.106.0".into(),
    ],
    env: BTreeMap::new(),
    policy: PermissionPolicy::default(),
});

/// The named profile, or the only one when none is named.
pub fn find<'a>(config: &'a Config, id: Option<&AgentId>) -> Result<&'a AgentProfile, Error> {
    let known = || config.agents.iter().map(|a| a.id.clone()).collect();
    match id {
        Some(id) => config
            .agents
            .iter()
            .find(|a| &a.id == id)
            .or_else(|| (*id == CLAUDE.id).then_some(&*CLAUDE))
            .ok_or_else(|| Error::UnknownAgent {
                id: id.clone(),
                known: known(),
            }),
        None => match &config.agents[..] {
            [only] => Ok(only),
            _ => Err(Error::NoAgentChosen { known: known() }),
        },
    }
}

pub fn launch(profile: &AgentProfile) -> Result<Launch, Error> {
    let command = command(profile)?;
    let mut env = BTreeMap::new();
    for (name, value) in &profile.env {
        let value = match value {
            EnvValue::Plain(value) => value.clone(),
            EnvValue::Secret { keychain } => {
                keychain_secret(keychain).map_err(|reason| Error::Secret {
                    agent: profile.id.clone(),
                    var: name.clone(),
                    reason,
                })?
            }
        };
        env.insert(name.clone(), value);
    }
    Ok(Launch {
        agent: profile.id.clone(),
        command,
        args: profile.args.clone(),
        env,
        policy: profile.policy,
    })
}

/// The profile's command, found on the profile's own `PATH` when it sets one. Found up front so a
/// missing agent fails with its name, not as a broken pipe mid-handshake. Reads no secret.
pub fn command(profile: &AgentProfile) -> Result<PathBuf, Error> {
    let search = match profile.env.get("PATH") {
        Some(EnvValue::Plain(path)) => Some(OsString::from(path)),
        _ => std::env::var_os("PATH"),
    };
    resolve_command(&profile.command, search.as_deref()).map_err(|reason| Error::Command {
        agent: profile.id.clone(),
        command: profile.command.clone(),
        reason,
    })
}

fn resolve_command(command: &Path, search: Option<&std::ffi::OsStr>) -> Result<PathBuf, String> {
    if command.components().count() > 1 {
        return match executable(command) {
            true => Ok(command.to_owned()),
            false if command.exists() => Err("it is not an executable file".into()),
            false => Err("no such file".into()),
        };
    }
    search
        .into_iter()
        .flat_map(std::env::split_paths)
        .map(|dir| dir.join(command))
        .find(|path| executable(path))
        .ok_or_else(|| "it is not on PATH".into())
}

fn executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

fn keychain_secret(secret: &SecretRef) -> Result<String, String> {
    let bytes =
        security_framework::passwords::get_generic_password(&secret.service, &secret.account)
            .map_err(|e| {
                format!(
                    "no Keychain item for service {:?} account {:?}: {e}",
                    secret.service, secret.account
                )
            })?;
    String::from_utf8(bytes).map_err(|_| "the Keychain item is not UTF-8 text".into())
}

#[cfg(test)]
#[path = "profile_tests.rs"]
mod tests;
