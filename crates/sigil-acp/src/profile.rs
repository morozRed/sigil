use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use sigil_core::config::{AgentProfile, EnvValue, PermissionPolicy, SecretRef};
use sigil_core::{AgentId, Config, KnownAgent};

use crate::{Error, login_path};

/// `env` holds secrets read from the Keychain, so `Debug` prints only its keys.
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

/// The named agent (configured, else built in), or the only configured one when none is named.
pub fn find<'a>(config: &'a Config, id: Option<&AgentId>) -> Result<KnownAgent<'a>, Error> {
    let known = || {
        config
            .known_agents()
            .iter()
            .map(|a| a.id().clone())
            .collect()
    };
    match id {
        Some(id) => config.agent(id).ok_or_else(|| Error::UnknownAgent {
            id: id.clone(),
            known: known(),
        }),
        None => match &config.agents[..] {
            [only] => Ok(config.agent(&only.id).expect("a configured agent is known")),
            _ => Err(Error::NoAgentChosen { known: known() }),
        },
    }
}

pub fn launch(profile: &AgentProfile) -> Result<Launch, Error> {
    launch_with(profile, login_path::on_miss)
}

/// [`launch`] for a known agent, which also needs whatever the agent [`requires`] installed.
///
/// [`requires`]: KnownAgent::requires
pub fn launch_agent(agent: KnownAgent<'_>) -> Result<Launch, Error> {
    let required = match agent.requires() {
        Some(required) => require_with(agent.profile(), required, login_path::on_miss)?,
        None => None,
    };
    let mut launch = launch(agent.profile())?;
    // The adapter must find the required binary the way Sigil found it.
    if let Some(login) = required {
        launch
            .env
            .entry("PATH".to_owned())
            .or_insert_with(|| login.to_string_lossy().into_owned());
    }
    Ok(launch)
}

/// Whether `required` is on the paths `profile`'s command is looked up on. Returns the login
/// shell's `PATH` when it was found only there.
pub(crate) fn require_with(
    profile: &AgentProfile,
    required: &str,
    login: impl FnOnce() -> Option<OsString>,
) -> Result<Option<OsString>, Error> {
    let mut wanted = profile.clone();
    wanted.command = required.into();
    resolve_with(&wanted, login).map(|found| found.login_path)
}

/// `launch` with the login shell's `PATH` supplied by `login`, which runs only on a miss.
fn launch_with(
    profile: &AgentProfile,
    login: impl FnOnce() -> Option<OsString>,
) -> Result<Launch, Error> {
    let found = resolve_with(profile, login)?;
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
    // A launcher such as `npx` must find `node` the way the command itself was found.
    if let Some(login) = found.login_path {
        env.entry("PATH".to_owned())
            .or_insert_with(|| login.to_string_lossy().into_owned());
    }
    Ok(Launch {
        agent: profile.id.clone(),
        command: found.command,
        args: profile.args.clone(),
        env,
        policy: profile.policy,
    })
}

/// The profile's command, found on the profile's own `PATH` when it sets one, else on the
/// process `PATH`, else on the login shell's. Found up front so a missing agent fails with its
/// name, not as a broken pipe mid-handshake. Reads no secret. It may start the login shell (see
/// `login_path`), so call it on a worker, not the UI thread.
pub fn command(profile: &AgentProfile) -> Result<PathBuf, Error> {
    resolve_with(profile, login_path::on_miss).map(|found| found.command)
}

struct Found {
    command: PathBuf,
    /// The login shell's `PATH`, when the command was found only there.
    login_path: Option<OsString>,
}

fn resolve_with(
    profile: &AgentProfile,
    login: impl FnOnce() -> Option<OsString>,
) -> Result<Found, Error> {
    let own = match profile.env.get("PATH") {
        Some(EnvValue::Plain(path)) => Some(OsString::from(path)),
        _ => None,
    };
    let fail = |reason| Error::Command {
        agent: profile.id.clone(),
        command: profile.command.clone(),
        reason,
    };
    let search = own.clone().or_else(|| std::env::var_os("PATH"));
    let missing = match resolve_command(&profile.command, search.as_deref()) {
        Ok(command) => {
            return Ok(Found {
                command,
                login_path: None,
            });
        }
        Err(reason) => reason,
    };
    // A PATH the profile pins is the user's word. Only a bare command on an inherited PATH is
    // worth asking the login shell about.
    if own.is_some() || profile.command.components().count() > 1 {
        return Err(fail(missing));
    }
    match login() {
        Some(login) => match resolve_command(&profile.command, Some(&login)) {
            Ok(command) => Ok(Found {
                command,
                login_path: Some(login),
            }),
            Err(_) => Err(fail("it is not on PATH or your login shell's PATH".into())),
        },
        None => Err(fail(missing)),
    }
}

/// Resolves a bare binary name on `own_path`, else process `PATH`, else login shell `PATH`.
pub(crate) fn resolve_binary(name: &str, own_path: Option<&str>) -> Option<PathBuf> {
    let path = Path::new(name);
    let search = own_path
        .map(OsString::from)
        .or_else(|| std::env::var_os("PATH"));
    resolve_command(path, search.as_deref()).ok().or_else(|| {
        login_path::on_miss().and_then(|login| resolve_command(path, Some(&login)).ok())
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
