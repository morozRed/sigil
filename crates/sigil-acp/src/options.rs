//! The models and efforts an agent offers, read from its ACP session config options.
//!
//! `session/new` answers with `configOptions`. An agent that lets the client pick a model lists
//! a select of category `model`, and one that lets it pick how hard to think lists a select of
//! category `thought_level`. The Claude adapter sends both, and the efforts depend on the model,
//! so [`discover`] sets each model in turn and reads the efforts that come back. A catalog too
//! large for that (OpenCode lists hundreds) is read from `session/new` alone, with one effort
//! list for all its models. Nothing is prompted, so no note text leaves the Mac. The result is
//! cached in
//! `state/acp/<id>.options.json`, and a run picks its model and effort with
//! `session/set_config_option` ([`apply`]).

use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::{Agent, Client, UntypedMessage};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sigil_core::config::Tuning;
use sigil_core::writer::{Mode, create_dir_durable, write_atomic};
use sigil_core::{AgentId, Paths};

use crate::Error;
use crate::client::{AgentProcess, Exit, initialize, new_session, run, stopped_early, to_json};
use crate::profile::Launch;

/// How long discovery may take: a start, a session, and at most [`PROBE_EFFORTS_LIMIT`] model
/// switches.
pub const DISCOVER_TIMEOUT: Duration = Duration::from_secs(60);

/// The most models [`discover`] switches through to read each one's efforts.
const PROBE_EFFORTS_LIMIT: usize = 8;

/// Mode values that keep an agent from changing anything, the preferred one first.
const READ_ONLY_MODES: [&str; 4] = ["plan", "read_only", "readonly", "ask"];

/// What an agent lets a run pick. Both lists are empty for an agent that offers no choice.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentOptions {
    /// The models in the agent's order, the agent's own default among them.
    pub models: Vec<ModelOption>,
    /// The efforts of an agent with no model choice, or shared by all models of a catalog too
    /// large to probe.
    #[serde(default)]
    pub efforts: Vec<Level>,
    pub read: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelOption {
    pub value: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// The efforts this model takes, empty when it takes none.
    #[serde(default)]
    pub efforts: Vec<Level>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Level {
    pub value: String,
    pub name: String,
}

impl AgentOptions {
    pub fn model(&self, value: &str) -> Option<&ModelOption> {
        self.models.iter().find(|model| model.value == value)
    }

    /// The efforts a run with `model` can pick: that model's own, else the agent's shared ones.
    /// A probed model with no efforts takes none, since a probed catalog has no shared list.
    pub fn efforts_for(&self, model: Option<&str>) -> &[Level] {
        let known = model.and_then(|value| self.model(value));
        if let Some(model) = known
            && !model.efforts.is_empty()
        {
            return &model.efforts;
        }
        if !self.efforts.is_empty() || known.is_some() {
            return &self.efforts;
        }
        self.models
            .first()
            .map_or(&[][..], |model| &model.efforts[..])
    }
}

/// One select from `configOptions`, as Sigil needs it.
#[derive(Debug, PartialEq)]
struct Select {
    id: String,
    levels: Vec<(Level, Option<String>)>,
}

/// The model select and the effort select in a `configOptions` array, found by category and,
/// for an agent that sets none, by the ids the Claude adapter uses.
fn selects(options: &Value) -> (Option<Select>, Option<Select>) {
    let list = options.as_array().map(Vec::as_slice).unwrap_or_default();
    let find = |category: &str, id: &str| {
        let pick = list
            .iter()
            .find(|o| o["category"] == category)
            .or_else(|| list.iter().find(|o| o["id"] == id))?;
        if pick["type"] != "select" {
            return None;
        }
        Some(Select {
            id: pick["id"].as_str()?.to_owned(),
            levels: flatten(&pick["options"]),
        })
    };
    (find("model", "model"), find("thought_level", "effort"))
}

/// A select's options, with any groups flattened in order.
fn flatten(options: &Value) -> Vec<(Level, Option<String>)> {
    let mut out = Vec::new();
    for option in options.as_array().map(Vec::as_slice).unwrap_or_default() {
        if option.get("options").is_some() {
            out.extend(flatten(&option["options"]));
            continue;
        }
        let (Some(value), Some(name)) = (option["value"].as_str(), option["name"].as_str()) else {
            continue;
        };
        out.push((
            Level {
                value: value.to_owned(),
                name: name.to_owned(),
            },
            option["description"].as_str().map(str::to_owned),
        ));
    }
    out
}

fn levels(select: Option<Select>) -> Vec<Level> {
    select
        .map(|select| select.levels.into_iter().map(|(level, _)| level).collect())
        .unwrap_or_default()
}

/// Starts the agent, opens a read-only session in `cwd`, and reads what it offers. Sends no
/// prompt. `stop` resolving ends it early.
pub fn discover(
    paths: &Paths,
    launch: &Launch,
    cwd: &Path,
    stop: impl Future<Output = ()>,
) -> Result<AgentOptions, Error> {
    let fail = |reason: String| Error::Agent {
        agent: launch.agent.clone(),
        reason,
    };
    let (result, exit) = run(launch, async {
        tokio::pin!(stop);
        if stopped_early(stop.as_mut()).await {
            return Err(fail("interrupted before the agent started".into()));
        }
        let (transport, mut agent) = AgentProcess::start(paths, launch)?;
        let read = Client
            .v1()
            .connect_with(transport, async |cx: ConnectionTo<Agent>| {
                cx.send_request(initialize()).block_task().await?;
                let created = cx
                    .send_request(new_session(launch, cwd))
                    .block_task()
                    .await?;
                let session = created.session_id.0.to_string();
                let (model, effort) = selects(&to_json(&created.config_options));
                let Some(model) = model else {
                    return Ok(AgentOptions {
                        efforts: levels(effort),
                        ..AgentOptions::default()
                    });
                };
                if model.levels.len() > PROBE_EFFORTS_LIMIT {
                    let models = model
                        .levels
                        .into_iter()
                        .map(|(level, description)| ModelOption {
                            value: level.value,
                            name: level.name,
                            description,
                            efforts: Vec::new(),
                        });
                    return Ok(AgentOptions {
                        models: models.collect(),
                        efforts: levels(effort),
                        ..AgentOptions::default()
                    });
                }
                let mut models = Vec::new();
                for (level, description) in model.levels {
                    let changed = set_option(&cx, &session, &model.id, &level.value).await?;
                    let (_, effort) = selects(&changed["configOptions"]);
                    models.push(ModelOption {
                        value: level.value,
                        name: level.name,
                        description,
                        efforts: levels(effort),
                    });
                }
                Ok(AgentOptions {
                    models,
                    ..AgentOptions::default()
                })
            });
        let result = tokio::select! {
            result = read => result.map_err(|e| e.to_string()),
            () = tokio::time::sleep(DISCOVER_TIMEOUT) => Err(format!(
                "no models within {} s, so Sigil stopped it",
                DISCOVER_TIMEOUT.as_secs()
            )),
            () = &mut stop => Err("interrupted, so Sigil stopped it".into()),
        };
        Ok((result, agent.finish().await))
    })?;
    let mut options = result.map_err(|reason| match exit {
        Exit::Failed(ended) => fail(ended),
        Exit::Clean | Exit::Killed => fail(reason),
    })?;
    options.read = Some(Timestamp::now());
    save(paths, &launch.agent, &options).map_err(Error::Store)?;
    Ok(options)
}

/// `session/set_config_option`, answered with the session's options after the change.
async fn set_option(
    cx: &ConnectionTo<Agent>,
    session: &str,
    id: &str,
    value: &str,
) -> Result<Value, agent_client_protocol::Error> {
    let params = json!({"sessionId": session, "configId": id, "value": value});
    let request = UntypedMessage::new("session/set_config_option", params)?;
    cx.send_request(request).block_task().await
}

/// The mode select's id and the value to switch it to, when the agent offers a read-only mode
/// it is not already in.
fn read_only_mode(options: &Value) -> Option<(String, String)> {
    let list = options.as_array()?;
    let mode = list
        .iter()
        .find(|o| o["category"] == "mode")
        .or_else(|| list.iter().find(|o| o["id"] == "mode"))?;
    if mode["type"] != "select" {
        return None;
    }
    let offered = flatten(&mode["options"]);
    let value = READ_ONLY_MODES.iter().find_map(|wanted| {
        offered
            .iter()
            .map(|(level, _)| &level.value)
            .find(|value| value.eq_ignore_ascii_case(wanted))
    })?;
    if mode["currentValue"].as_str() == Some(value) {
        return None;
    }
    Some((mode["id"].as_str()?.to_owned(), value.clone()))
}

fn legacy_read_only_mode(modes: &Value) -> Option<String> {
    let available = modes.get("availableModes")?.as_array()?;
    let current = modes.get("currentModeId").and_then(|v| v.as_str());
    let picked = READ_ONLY_MODES.iter().find_map(|wanted| {
        available
            .iter()
            .filter_map(|m| m.get("id").and_then(|v| v.as_str()))
            .find(|id| id.eq_ignore_ascii_case(wanted))
    })?;
    if current == Some(picked) {
        return None;
    }
    Some(picked.to_owned())
}

/// Switches a new session to the read-only mode it offers, before any prompt is sent, and
/// returns the session's options afterwards. Supports both `configOptions` mode selects and
/// legacy `modes` / `session/set_mode`. An agent that offers such a mode and refuses it fails the
/// run.
pub(crate) async fn enter_read_only(
    cx: &ConnectionTo<Agent>,
    session: &str,
    options: Value,
    modes: &Value,
) -> Result<Value, agent_client_protocol::Error> {
    if let Some((id, value)) = read_only_mode(&options) {
        let refused = |why: String| {
            agent_client_protocol::Error::new(
                -32603,
                format!("the agent would not switch to its read-only {value:?} mode: {why}"),
            )
        };
        let changed = set_option(cx, session, &id, &value)
            .await
            .map_err(|error| refused(error.message))?;
        let options = changed["configOptions"].clone();
        if read_only_mode(&options).is_some() {
            return Err(refused("it stayed in another mode".to_owned()));
        }
        return Ok(options);
    }
    if let Some(mode_id) = legacy_read_only_mode(modes) {
        let refused = |why: String| {
            agent_client_protocol::Error::new(
                -32603,
                format!("the agent would not switch to its read-only {mode_id:?} mode: {why}"),
            )
        };
        let params = json!({"sessionId": session, "modeId": mode_id});
        let request = UntypedMessage::new("session/set_mode", params)?;
        cx.send_request(request)
            .block_task()
            .await
            .map_err(|error| refused(error.message))?;
    }
    Ok(options)
}

/// Picks the run's model and then its effort, by the selects `session/new` listed. A value the
/// agent does not offer fails the run, so a stale setting says so instead of being ignored.
pub(crate) async fn apply(
    cx: &ConnectionTo<Agent>,
    session: &str,
    options: &Value,
    tuning: &Tuning,
) -> Result<(), agent_client_protocol::Error> {
    let refuse = |what: &str, value: &str| {
        agent_client_protocol::Error::new(
            -32602,
            format!("the agent offers no {what} {value:?}; pick another in Settings"),
        )
    };
    let map_set = |what: &str, value: &str, error: agent_client_protocol::Error| {
        if error.code == agent_client_protocol::ErrorCode::from(-32602) {
            refuse(what, value)
        } else {
            error
        }
    };
    let (model, _) = selects(options);
    let mut options = options.clone();
    if let Some(value) = &tuning.model {
        let model = model.ok_or_else(|| refuse("model choice, so no model", value))?;
        if !model.levels.iter().any(|(level, _)| level.value == *value) {
            return Err(refuse("model", value));
        }
        let changed = set_option(cx, session, &model.id, value)
            .await
            .map_err(|error| map_set("model", value, error))?;
        options = changed["configOptions"].clone();
    }
    if let Some(value) = &tuning.effort {
        let (_, effort) = selects(&options);
        let effort = effort.ok_or_else(|| refuse("effort choice, so no effort", value))?;
        if !effort.levels.iter().any(|(level, _)| level.value == *value) {
            return Err(refuse("effort", value));
        }
        set_option(cx, session, &effort.id, value)
            .await
            .map_err(|error| map_set("effort", value, error))?;
    }
    Ok(())
}

fn file(paths: &Paths, agent: &AgentId) -> PathBuf {
    paths
        .state
        .join("acp")
        .join(format!("{agent}.options.json"))
}

/// What [`discover`] last read for `agent`, if it ever ran.
pub fn cached(paths: &Paths, agent: &AgentId) -> Option<AgentOptions> {
    let text = std::fs::read_to_string(file(paths, agent)).ok()?;
    serde_json::from_str(&text).ok()
}

fn save(paths: &Paths, agent: &AgentId, options: &AgentOptions) -> sigil_core::Result<()> {
    let path = file(paths, agent);
    create_dir_durable(path.parent().expect("state/acp"))?;
    let text = serde_json::to_string_pretty(options).expect("options are plain data");
    write_atomic(&path, text.as_bytes(), Mode::Replace)
}

#[cfg(test)]
#[path = "options_tests.rs"]
mod tests;
