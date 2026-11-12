use std::collections::VecDeque;
use std::fmt::Write as _;
use std::future::Future;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    CancelNotification, ClientCapabilities, ContentBlock, EmbeddedResource,
    EmbeddedResourceResource, FileSystemCapabilities, Implementation, InitializeRequest,
    NewSessionRequest, PermissionOptionKind, PromptRequest, ReadTextFileRequest,
    ReadTextFileResponse, RequestPermissionOutcome, RequestPermissionRequest,
    RequestPermissionResponse, SelectedPermissionOutcome, SessionNotification, SessionUpdate,
    StopReason as WireStop, TextContent, TextResourceContents, WriteTextFileRequest,
};
use agent_client_protocol::{Agent, ByteStreams, Client};
use async_process::{ChildStdin, ChildStdout};
use futures::AsyncBufReadExt;
use jiff::Timestamp;
use serde_json::{Map, Value, json};
use sigil_core::{NoteId, Paths};

use crate::Error;
use crate::policy::{Policy, Verdict};
use crate::profile::Launch;
use crate::session::{Activity, AgentSession, Attached, Outcome, StopReason};

/// How long an agent gets to answer `session/cancel` before Sigil kills it. The Claude adapter
/// answered in 44 ms in spike A3. With the two shutdown waits below, a stuck agent is gone 2 s
/// after the cancel, as SG-06 asks.
const CANCEL_GRACE: Duration = Duration::from_millis(1000);
/// How long an agent gets to exit by itself once its stdin closes, and then after `SIGTERM`.
const EXIT_GRACE: Duration = Duration::from_millis(500);
const TERM_GRACE: Duration = Duration::from_millis(500);
const STDERR_LINES: usize = 20;

/// The read-only switch from spike A3. `tools` leaves Claude Code without Write and Bash, and
/// `settingSources: []` keeps the user's own hooks, MCP servers and CLAUDE.md out of the run.
pub fn read_only_meta() -> Map<String, Value> {
    let Value::Object(meta) = json!({
        "claudeCode": {"options": {"tools": ["Read", "Glob", "Grep"], "settingSources": []}}
    }) else {
        unreachable!("an object literal")
    };
    meta
}

#[derive(Clone, Debug)]
pub struct Ask {
    pub prompt: String,
    pub cwd: PathBuf,
    pub attach: Option<Attached>,
}

/// What a caller sees while the turn streams.
#[derive(Debug)]
pub enum Event<'a> {
    Text(&'a str),
    Activity(&'a Activity),
}

#[derive(Debug)]
pub struct Finished {
    pub session: AgentSession,
    pub path: PathBuf,
}

/// What `initialize` told Sigil about an agent, kept as JSON so the wire types stay inside.
#[derive(Debug)]
pub struct Checked {
    pub name: Option<String>,
    pub version: Option<String>,
    pub protocol: Value,
    pub capabilities: Value,
    pub auth_methods: Vec<String>,
    pub ready: Duration,
}

/// Spawns the agent, sends `initialize` only, then stops it.
pub fn check(launch: &Launch) -> Result<Checked, Error> {
    let started = Instant::now();
    let (result, exited) = runtime(launch)?.block_on(async {
        let (transport, mut agent) = AgentProcess::start(launch)?;
        let result = Client
            .v1()
            .connect_with(transport, async |cx: ConnectionTo<Agent>| {
                let init = cx.send_request(initialize()).block_task().await?;
                let info = init.agent_info.as_ref();
                Ok(Checked {
                    name: info.map(|i| i.title.clone().unwrap_or_else(|| i.name.clone())),
                    version: info.map(|i| i.version.clone()),
                    protocol: to_json(&init.protocol_version),
                    capabilities: to_json(&init.agent_capabilities),
                    auth_methods: init
                        .auth_methods
                        .iter()
                        .map(|m| m.id().0.to_string())
                        .collect(),
                    ready: started.elapsed(),
                })
            })
            .await;
        Ok::<_, Error>((result, agent.finish().await))
    })?;
    result.map_err(|e| Error::Agent {
        agent: launch.agent.clone(),
        reason: exited.unwrap_or_else(|| e.to_string()),
    })
}

/// Runs one prompt turn and saves its transcript however the turn ends. `stop` resolving
/// cancels the turn. An error means no session started, so there is nothing to save.
pub fn ask(
    paths: &Paths,
    launch: &Launch,
    ask: Ask,
    on_event: impl FnMut(Event) + Send + 'static,
    stop: impl Future<Output = ()>,
) -> Result<Finished, Error> {
    let started = Timestamp::now();
    let cwd = ask.cwd.canonicalize().map_err(|e| Error::Cwd {
        path: ask.cwd.clone(),
        reason: e.to_string(),
    })?;
    let attached = match &ask.attach {
        Some(note) => Some((
            note,
            std::fs::read_to_string(&note.path).map_err(|source| {
                Error::Store(sigil_core::Error::Io {
                    path: note.path.clone(),
                    source,
                })
            })?,
        )),
        None => None,
    };
    let policy = Arc::new(Policy::new(launch.policy, &paths.notes, &cwd));
    let turn = Arc::new(Mutex::new(Turn {
        session: None,
        sink: Box::new(on_event),
    }));

    let (on_update, on_permission, on_read, on_write) =
        (turn.clone(), turn.clone(), turn.clone(), turn.clone());
    let (permission_policy, read_policy) = (policy.clone(), policy.clone());
    let client = Client
        .v1()
        .on_receive_notification(
            async move |note: SessionNotification, _cx| {
                lock(&on_update).update(note.update);
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |req: RequestPermissionRequest, responder, _cx| {
                let verdict = permission_policy.permission();
                let want = match verdict {
                    Verdict::Allow => PermissionOptionKind::AllowOnce,
                    Verdict::Deny(_) => PermissionOptionKind::RejectOnce,
                };
                let tool = req.tool_call.fields.title.clone();
                lock(&on_permission).record(Activity::Permission {
                    tool: tool.unwrap_or_else(|| req.tool_call.tool_call_id.0.to_string()),
                    verdict,
                });
                let outcome = match req.options.iter().find(|o| o.kind == want) {
                    Some(option) => RequestPermissionOutcome::Selected(
                        SelectedPermissionOutcome::new(option.option_id.clone()),
                    ),
                    None => RequestPermissionOutcome::Cancelled,
                };
                responder.respond(RequestPermissionResponse::new(outcome))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: ReadTextFileRequest, responder, _cx| {
                let verdict = read_policy.read(&req.path);
                lock(&on_read).record(Activity::Read {
                    path: req.path.clone(),
                    verdict: verdict.clone(),
                });
                match verdict {
                    Verdict::Deny(why) => {
                        responder.respond_with_error(agent_client_protocol::Error::new(
                            -32001,
                            format!("Sigil denied the read: {why}"),
                        ))
                    }
                    Verdict::Allow => match std::fs::read_to_string(&req.path) {
                        Ok(text) => responder
                            .respond(ReadTextFileResponse::new(slice(&text, req.line, req.limit))),
                        Err(e) => responder.respond_with_internal_error(e),
                    },
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: WriteTextFileRequest, responder, _cx| {
                lock(&on_write).record(Activity::Write { path: req.path });
                responder.respond_with_error(agent_client_protocol::Error::method_not_found())
            },
            agent_client_protocol::on_receive_request!(),
        );

    let (result, exited) = runtime(launch)?.block_on(async {
        let (transport, mut agent) = AgentProcess::start(launch)?;
        let result = client.connect_with(
        transport,
        async |cx: ConnectionTo<Agent>| {
            tokio::pin!(stop);
            let setup = async {
                let init = cx.send_request(initialize()).block_task().await?;
                let created = cx
                    .send_request(NewSessionRequest::new(&cwd).meta(read_only_meta()))
                    .block_task()
                    .await?;
                let embedded = init.agent_capabilities.prompt_capabilities.embedded_context;
                Ok::<_, agent_client_protocol::Error>((embedded, created.session_id))
            };
            let (embedded, wire_id) = tokio::select! {
                setup = setup => setup?,
                () = &mut stop => return Err(agent_client_protocol::Error::new(
                    -32800,
                    "cancelled before the session started",
                )),
            };
            let session = wire_id.0.parse().map_err(|e: String| {
                agent_client_protocol::Error::new(-32603, format!("session/new: {e}"))
            })?;
            lock(&turn).session = Some(AgentSession {
                session,
                agent: launch.agent.clone(),
                cwd: cwd.clone(),
                started,
                ended: None,
                outcome: None,
                transcript: NoteId::generate(),
                prompt: ask.prompt.clone(),
                attached: ask.attach.clone(),
                reply: String::new(),
                activity: Vec::new(),
            });

            let blocks = prompt_blocks(&ask.prompt, attached, embedded);
            let prompt = cx
                .send_request(PromptRequest::new(wire_id.clone(), blocks))
                .block_task();
            tokio::pin!(prompt);
            let response = tokio::select! {
                response = &mut prompt => response?,
                () = &mut stop => {
                    cx.send_notification(CancelNotification::new(wire_id))?;
                    lock(&turn).record(Activity::CancelSent);
                    match tokio::time::timeout(CANCEL_GRACE, &mut prompt).await {
                        Ok(response) => response?,
                        Err(_) => {
                            lock(&turn).end(Outcome::Stopped(StopReason::Cancelled));
                            return Err(agent_client_protocol::Error::new(
                                -32603,
                                "the agent did not stop after session/cancel, so Sigil killed it",
                            ));
                        }
                    }
                }
            };
            lock(&turn).end(Outcome::Stopped(stop_reason(response.stop_reason)));
            Ok(())
        },
    ).await;
        Ok::<_, Error>((result, agent.finish().await))
    })?;

    let session = lock(&turn).session.take();
    let error = exited.or_else(|| result.err().map(|e| e.to_string()));
    let Some(mut session) = session else {
        let error = error
            .unwrap_or_else(|| "the agent closed the connection before a session started".into());
        return Err(Error::Agent {
            agent: launch.agent.clone(),
            reason: error,
        });
    };
    if session.outcome.is_none() {
        let error = error.unwrap_or_else(|| "the agent closed the connection mid-turn".into());
        session.outcome = Some(Outcome::Failed(error));
        session.ended = Some(Timestamp::now());
    }
    let path = session.write(paths).map_err(Error::Store)?;
    Ok(Finished { session, path })
}

struct Turn {
    session: Option<AgentSession>,
    sink: Box<dyn FnMut(Event) + Send>,
}

impl Turn {
    fn record(&mut self, entry: Activity) {
        if let Some(session) = &mut self.session {
            session.activity.push(entry);
            (self.sink)(Event::Activity(
                session.activity.last().expect("just pushed"),
            ));
        }
    }

    /// The first ending wins. A late prompt response after a forced cancel does not rewrite it.
    fn end(&mut self, outcome: Outcome) {
        if let Some(session) = &mut self.session
            && session.outcome.is_none()
        {
            session.outcome = Some(outcome);
            session.ended = Some(Timestamp::now());
        }
    }

    fn update(&mut self, update: SessionUpdate) {
        let Some(session) = &mut self.session else {
            return;
        };
        let new_tool = |session: &mut AgentSession, id: String, title, status| {
            let before = session.activity.len();
            session.tool(id, title, status);
            session.activity.len() > before
        };
        let pushed = match update {
            SessionUpdate::AgentMessageChunk(chunk) => {
                if let ContentBlock::Text(text) = chunk.content {
                    session.reply.push_str(&text.text);
                    (self.sink)(Event::Text(&text.text));
                }
                false
            }
            SessionUpdate::ToolCall(call) => new_tool(
                session,
                call.tool_call_id.0.to_string(),
                Some(call.title),
                Some(wire_name(&call.status)),
            ),
            SessionUpdate::ToolCallUpdate(update) => new_tool(
                session,
                update.tool_call_id.0.to_string(),
                update.fields.title,
                update.fields.status.map(|s| wire_name(&s)),
            ),
            _ => false,
        };
        if pushed {
            (self.sink)(Event::Activity(
                session.activity.last().expect("just pushed"),
            ));
        }
    }
}

fn initialize() -> InitializeRequest {
    let caps = ClientCapabilities::new()
        .fs(FileSystemCapabilities::new()
            .read_text_file(true)
            .write_text_file(false))
        .terminal(false);
    InitializeRequest::new(ProtocolVersion::V1)
        .client_capabilities(caps)
        .client_info(Implementation::new("sigil", env!("CARGO_PKG_VERSION")))
}

/// The agent's process. Sigil owns it rather than handing it to the crate's `AcpAgent`, which
/// drops the output still in the pipe when an agent exits nonzero. Here the connection reads
/// stdout to its end first, so a crashed agent's last chunks reach the transcript.
struct AgentProcess {
    child: async_process::Child,
    stderr: tokio::task::JoinHandle<VecDeque<String>>,
}

impl AgentProcess {
    fn start(launch: &Launch) -> Result<(ByteStreams<ChildStdin, ChildStdout>, Self), Error> {
        let mut command = std::process::Command::new(&launch.command);
        command.args(&launch.args).envs(&launch.env);
        // Its own process group, so `finish` also reaches what a launcher such as npx started.
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = async_process::Command::from(command)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| Error::Command {
                agent: launch.agent.clone(),
                command: launch.command.clone(),
                reason: e.to_string(),
            })?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            unreachable!("all three are piped")
        };
        let stderr = tokio::spawn(async move {
            let mut tail = VecDeque::new();
            let mut lines = futures::io::BufReader::new(stderr).lines();
            while let Some(Ok(line)) = futures::StreamExt::next(&mut lines).await {
                if tail.len() == STDERR_LINES {
                    tail.pop_front();
                }
                tail.push_back(line);
            }
            tail
        });
        let agent = AgentProcess { child, stderr };
        Ok((ByteStreams::new(stdin, stdout), agent))
    }

    /// Stops the agent once the connection is over, and describes its exit when it failed on
    /// its own, before Sigil signalled it.
    async fn finish(&mut self) -> Option<String> {
        let group = self.child.id() as libc::pid_t;
        let signal = |sig| {
            // SAFETY: killpg only sends a signal. ESRCH means the group is already gone.
            unsafe { libc::killpg(group, sig) };
        };
        let own = tokio::time::timeout(EXIT_GRACE, self.child.status()).await;
        if own.is_err() {
            signal(libc::SIGTERM);
            if tokio::time::timeout(TERM_GRACE, self.child.status())
                .await
                .is_err()
            {
                signal(libc::SIGKILL);
                let _ = self.child.status().await;
            }
        }
        signal(libc::SIGKILL);
        let status = own.ok()?.ok().filter(|status| !status.success())?;
        let tail = match tokio::time::timeout(EXIT_GRACE, &mut self.stderr).await {
            Ok(Ok(tail)) => Vec::from(tail).join("\n"),
            _ => String::new(),
        };
        Some(match tail.is_empty() {
            true => format!("the agent ended with {status}"),
            false => format!("the agent ended with {status}, saying:\n{tail}"),
        })
    }
}

fn runtime(launch: &Launch) -> Result<tokio::runtime::Runtime, Error> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| Error::Agent {
            agent: launch.agent.clone(),
            reason: format!("cannot start the async runtime: {e}"),
        })
}

fn prompt_blocks(
    prompt: &str,
    attached: Option<(&Attached, String)>,
    embedded: bool,
) -> Vec<ContentBlock> {
    let mut blocks = vec![ContentBlock::Text(TextContent::new(prompt))];
    if let Some((note, text)) = attached {
        blocks.push(if embedded {
            ContentBlock::Resource(EmbeddedResource::new(
                EmbeddedResourceResource::TextResourceContents(
                    TextResourceContents::new(text, file_uri(&note.path))
                        .mime_type("text/markdown"),
                ),
            ))
        } else {
            ContentBlock::Text(TextContent::new(format!(
                "The note at {}:\n\n{text}",
                note.path.display()
            )))
        });
    }
    blocks
}

fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                uri.push(byte as char)
            }
            _ => {
                let _ = write!(uri, "%{byte:02X}");
            }
        }
    }
    uri
}

/// `line` is 1-based, as ACP defines it.
fn slice(text: &str, line: Option<u32>, limit: Option<u32>) -> String {
    if line.is_none() && limit.is_none() {
        return text.to_owned();
    }
    let skip = line.map_or(0, |l| l.saturating_sub(1) as usize);
    let take = limit.map_or(usize::MAX, |l| l as usize);
    text.split_inclusive('\n').skip(skip).take(take).collect()
}

fn stop_reason(reason: WireStop) -> StopReason {
    match reason {
        WireStop::EndTurn => StopReason::EndTurn,
        WireStop::MaxTokens => StopReason::MaxTokens,
        WireStop::MaxTurnRequests => StopReason::MaxTurnRequests,
        WireStop::Refusal => StopReason::Refusal,
        WireStop::Cancelled => StopReason::Cancelled,
        _ => StopReason::EndTurn,
    }
}

fn wire_name(value: &impl serde::Serialize) -> String {
    match to_json(value) {
        Value::String(name) => name,
        other => other.to_string(),
    }
}

fn to_json(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn lock(turn: &Mutex<Turn>) -> MutexGuard<'_, Turn> {
    turn.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Resolves on the first Ctrl-C, as the `stop` of `ask`. If the handler cannot be installed it
/// never resolves, so the turn runs to its end.
pub async fn ctrl_c() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}
