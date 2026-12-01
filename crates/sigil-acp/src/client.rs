use std::fmt::Write as _;
use std::fs::{File, Permissions};
use std::future::Future;
use std::io::Write as _;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::pin::Pin;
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
    TextContent, TextResourceContents, WriteTextFileRequest,
};
use agent_client_protocol::{Agent, ByteStreams, Client, UntypedMessage};
use async_process::{ChildStdin, ChildStdout};
use jiff::Timestamp;
use serde_json::{Map, Value, json};
use sigil_core::config::Tuning;
use sigil_core::{AgentId, NoteId, Paths};

use crate::Error;
use crate::policy::{Policy, ReadGauge, Verdict};
use crate::profile::Launch;
use crate::session::{Activity, AgentSession, Attached, Outcome, StopReason};
use crate::status;

/// With `EXIT_GRACE` and `TERM_GRACE`, a stuck agent is gone 2 s after `session/cancel`, as SG-06
/// requires. The Claude adapter answered a cancel in 44 ms in spike A3.
const CANCEL_GRACE: Duration = Duration::from_millis(1000);
const EXIT_GRACE: Duration = Duration::from_millis(500);
const TERM_GRACE: Duration = Duration::from_millis(500);

/// How long `sigil agents check` waits for `initialize` by default.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

/// Claude Code's read-only switch. `tools` leaves Claude Code without Write and Bash, and
/// `settingSources: []` keeps the user's own hooks, MCP servers and CLAUDE.md out of the run.
pub fn read_only_meta() -> Map<String, Value> {
    let Value::Object(meta) = json!({
        "claudeCode": {"options": {"tools": ["Read", "Glob", "Grep"], "settingSources": []}}
    }) else {
        unreachable!("an object literal")
    };
    meta
}

/// [`read_only_meta`] for Claude's adapter, and `None` for every other agent, which must not be
/// sent Claude's own `_meta`.
pub(crate) fn read_only_meta_for(launch: &Launch) -> Option<Map<String, Value>> {
    // A configured agent may run Claude's adapter under any id, as a binary or through `npx`.
    let adapter = |text: &str| {
        ["claude-agent-acp", "claude-code-acp"]
            .iter()
            .any(|name| text.contains(name))
    };
    let claude = launch.agent.as_str() == "claude"
        || adapter(&launch.command.to_string_lossy())
        || launch.args.iter().any(|arg| adapter(arg));
    claude.then(read_only_meta)
}

/// `session/new` in `cwd`, with Claude's read-only `_meta` when the agent is Claude.
pub(crate) fn new_session(launch: &Launch, cwd: &Path) -> NewSessionRequest {
    let request = NewSessionRequest::new(cwd);
    match read_only_meta_for(launch) {
        Some(meta) => request.meta(meta),
        None => request,
    }
}

/// Where `ask` saves the turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transcript {
    /// An `agent_session` note under `notes/agents/YYYY/MM/`.
    #[default]
    Notes,
    /// The same Markdown under `state/transcripts/YYYY/MM/`, out of the notes.
    State,
    /// Nowhere. `Finished::session` still holds the whole turn.
    Skip,
}

/// One prompt turn, checked before any agent starts or secret is read.
#[derive(Clone, Debug)]
pub struct Ask {
    prompt: String,
    cwd: PathBuf,
    attach: Option<(Attached, String)>,
    transcript: Transcript,
    gauge: Option<Arc<ReadGauge>>,
    tuning: Tuning,
}

impl Ask {
    /// Fails when `cwd` is not a folder that resolves.
    pub fn new(prompt: impl Into<String>, cwd: &Path) -> Result<Ask, Error> {
        let fail = |reason: String| Error::Cwd {
            path: cwd.to_owned(),
            reason,
        };
        let cwd = cwd.canonicalize().map_err(|e| fail(e.to_string()))?;
        if !cwd.is_dir() {
            return Err(fail("it is not a folder".into()));
        }
        Ok(Ask {
            prompt: prompt.into(),
            cwd,
            attach: None,
            transcript: Transcript::default(),
            gauge: None,
            tuning: Tuning::default(),
        })
    }

    /// Reads the note now, so a note that cannot be read fails before the agent starts.
    pub fn attach(mut self, note: Attached) -> Result<Ask, Error> {
        let text = std::fs::read_to_string(&note.path).map_err(|source| {
            Error::Store(sigil_core::Error::Io {
                path: note.path.clone(),
                source,
            })
        })?;
        self.attach = Some((note, text));
        Ok(self)
    }

    pub fn transcript(mut self, transcript: Transcript) -> Ask {
        self.transcript = transcript;
        self
    }

    /// The model and effort to pick once the session starts. Unset, the agent picks.
    pub fn tuning(mut self, tuning: Tuning) -> Ask {
        self.tuning = tuning;
        self
    }

    /// Counts this turn's reads as they run. For tests of the read cap.
    #[doc(hidden)]
    pub fn read_gauge(mut self, gauge: Arc<ReadGauge>) -> Ask {
        self.gauge = Some(gauge);
        self
    }

    /// The resolved working folder.
    pub fn cwd(&self) -> &Path {
        &self.cwd
    }
}

#[derive(Debug)]
pub enum Event<'a> {
    Text(&'a str),
    Activity(&'a Activity),
}

#[derive(Debug)]
pub struct Finished {
    pub session: AgentSession,
    /// The saved transcript, or `None` for `Transcript::Skip`.
    pub path: Option<PathBuf>,
}

/// Kept as JSON so the protocol crate's wire types stay out of Sigil's public API.
#[derive(Debug)]
pub struct Checked {
    pub name: Option<String>,
    pub version: Option<String>,
    pub protocol: Value,
    pub capabilities: Value,
    pub auth_methods: Vec<String>,
    pub ready: Duration,
}

/// Spawns the agent, sends `initialize` only, then stops it. It gives up after `timeout`, or
/// when `stop` resolves, and kills the agent's process group either way.
/// The outcome is recorded for `status`, unless the caller stopped the check.
pub fn check(
    paths: &Paths,
    launch: &Launch,
    timeout: Duration,
    stop: impl Future<Output = ()>,
) -> Result<Checked, Error> {
    let result = check_agent(paths, launch, timeout, stop);
    match &result {
        Ok(_) => status::record(paths, launch, Ok(())),
        Err(Error::Agent { reason, .. }) if reason.starts_with("interrupted") => {}
        Err(error) => status::record(paths, launch, Err(&error.to_string())),
    }
    result
}

fn check_agent(
    paths: &Paths,
    launch: &Launch,
    timeout: Duration,
    stop: impl Future<Output = ()>,
) -> Result<Checked, Error> {
    let started = Instant::now();
    let fail = |reason| Error::Agent {
        agent: launch.agent.clone(),
        reason,
    };
    let (result, exit) = run(launch, async {
        tokio::pin!(stop);
        if stopped_early(stop.as_mut()).await {
            return Err(fail("interrupted before the agent started".into()));
        }
        let (transport, mut agent) = AgentProcess::start(paths, launch)?;
        let handshake = Client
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
            });
        let result = tokio::select! {
            result = handshake => result.map_err(|e| e.to_string()),
            () = tokio::time::sleep(timeout) => Err(format!(
                "no answer to initialize within {} s, so Sigil stopped it",
                timeout.as_secs_f32()
            )),
            () = &mut stop => Err("interrupted, so Sigil stopped it".into()),
        };
        Ok((result, agent.finish().await))
    })?;
    result.map_err(|reason| match exit {
        Exit::Failed(ended) => fail(ended),
        Exit::Clean | Exit::Killed => fail(reason),
    })
}

/// Runs one prompt turn and saves its transcript however the turn ends. `stop` resolving
/// cancels the turn. An error means no session started, so there is nothing to save.
/// The outcome is recorded for `status`: a turn that ends, or fails, counts; one the caller
/// cancelled or the model cut short does not say whether the agent works.
pub fn ask(
    paths: &Paths,
    launch: &Launch,
    ask: Ask,
    on_event: impl FnMut(Event) + Send + 'static,
    stop: impl Future<Output = ()>,
) -> Result<Finished, Error> {
    let result = ask_agent(paths, launch, ask, on_event, stop);
    match &result {
        Err(Error::Agent { reason, .. })
            if reason == "cancelled before the agent started"
                || reason.contains("cancelled before the session started") => {}
        Err(error) => status::record(paths, launch, Err(&error.to_string())),
        Ok(finished) => match &finished.session.outcome {
            Some(Outcome::Stopped(StopReason::EndTurn)) => status::record(paths, launch, Ok(())),
            Some(Outcome::Failed(reason)) => status::record(paths, launch, Err(reason)),
            _ => {}
        },
    }
    result
}

fn ask_agent(
    paths: &Paths,
    launch: &Launch,
    ask: Ask,
    on_event: impl FnMut(Event) + Send + 'static,
    stop: impl Future<Output = ()>,
) -> Result<Finished, Error> {
    let started = Timestamp::now();
    let Ask {
        prompt,
        cwd,
        attach,
        transcript,
        gauge,
        tuning,
    } = ask;
    let mut policy = Policy::new(launch.policy, &paths.notes, &cwd);
    if let Some(gauge) = gauge {
        policy = policy.gauged(gauge);
    }
    let policy = Arc::new(policy);
    let turn = Arc::new(Mutex::new(Turn {
        session: None,
        early: Vec::new(),
        sink: Box::new(on_event),
    }));

    let (on_update, on_permission, on_read, on_write) =
        (turn.clone(), turn.clone(), turn.clone(), turn.clone());
    let (permission_policy, read_policy) = (policy.clone(), policy);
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
                // Awaited here, because the connection runs handlers one at a time: reads stay
                // serial, so at most one read of up to `READ_CAP` is in memory, and activity is
                // recorded in request order. Spawning each read would lift both guarantees.
                let (policy, path) = (read_policy.clone(), req.path.clone());
                let read = tokio::task::spawn_blocking(move || policy.read(&path))
                    .await
                    .unwrap_or_else(|e| Err(format!("the read failed: {e}")));
                lock(&on_read).record(Activity::Read {
                    path: req.path,
                    verdict: match &read {
                        Ok(_) => Verdict::Allow,
                        Err(why) => Verdict::Deny(why.clone()),
                    },
                });
                match read {
                    Ok(text) => responder
                        .respond(ReadTextFileResponse::new(slice(&text, req.line, req.limit))),
                    Err(why) => responder.respond_with_error(agent_client_protocol::Error::new(
                        -32001,
                        format!("Sigil denied the read: {why}"),
                    )),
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

    let (result, exit) = run(launch, async {
        tokio::pin!(stop);
        if stopped_early(stop.as_mut()).await {
            return Err(Error::Agent {
                agent: launch.agent.clone(),
                reason: "cancelled before the agent started".into(),
            });
        }
        let (transport, mut agent) = AgentProcess::start(paths, launch)?;
        let result = client
            .connect_with(transport, async |cx: ConnectionTo<Agent>| {
                let setup = async {
                    let init = cx.send_request(initialize()).block_task().await?;
                    let created = cx
                        .send_request(new_session(launch, &cwd))
                        .block_task()
                        .await?;
                    let mut options = to_json(&created.config_options);
                    let modes = to_json(&created.modes);
                    let session = created.session_id.0.to_string();
                    // Claude's tools are already cut by `_meta`, and its plan mode would have it
                    // answer with a plan instead of the reply asked for.
                    if read_only_meta_for(launch).is_none() {
                        options =
                            crate::options::enter_read_only(&cx, &session, options, &modes).await?;
                    }
                    crate::options::apply(&cx, &session, &options, &tuning).await?;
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
                lock(&turn).begin(AgentSession {
                    session,
                    agent: launch.agent.clone(),
                    cwd: cwd.clone(),
                    started,
                    ended: None,
                    outcome: None,
                    transcript: NoteId::generate(),
                    prompt: prompt.clone(),
                    attached: attach.as_ref().map(|(note, _)| note.clone()),
                    reply: String::new(),
                    final_message: String::new(),
                    activity: Vec::new(),
                });

                let blocks = prompt_blocks(&prompt, attach.as_ref(), embedded);
                // Untyped, so a stop reason this crate does not know still reaches the transcript.
                let request = UntypedMessage::new(
                    "session/prompt",
                    PromptRequest::new(wire_id.clone(), blocks),
                )?;
                let pending = cx.send_request(request).block_task();
                tokio::pin!(pending);
                let response = tokio::select! {
                    response = &mut pending => response?,
                    () = &mut stop => {
                        cx.send_notification(CancelNotification::new(wire_id))?;
                        lock(&turn).record(Activity::CancelSent);
                        match tokio::time::timeout(CANCEL_GRACE, &mut pending).await {
                            Ok(response) => response?,
                            Err(_) => {
                                lock(&turn).end(Outcome::Stopped(StopReason::Cancelled));
                                return Ok(());
                            }
                        }
                    }
                };
                let reason = response
                    .get("stopReason")
                    .and_then(Value::as_str)
                    .map(StopReason::parse)
                    .ok_or_else(|| {
                        agent_client_protocol::Error::new(
                            -32603,
                            format!("session/prompt answered with no stopReason: {response}"),
                        )
                    })?;
                lock(&turn).end(Outcome::Stopped(reason));
                Ok(())
            })
            .await;
        Ok((result, agent.finish().await))
    })?;

    let mut turn = lock(&turn);
    if exit == Exit::Killed {
        turn.record(Activity::Killed);
    }
    let session = turn.session.take();
    drop(turn);
    let error = match exit {
        Exit::Failed(ended) => Some(ended),
        Exit::Clean | Exit::Killed => result.err().map(|e| e.to_string()),
    };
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
    let path = match transcript {
        Transcript::Notes => Some(session.write(paths)),
        Transcript::State => {
            Some(session.write_under(&paths.state, &paths.state.join("transcripts")))
        }
        Transcript::Skip => None,
    };
    let path = path.transpose().map_err(Error::Store)?;
    Ok(Finished { session, path })
}

struct Turn {
    session: Option<AgentSession>,
    /// What the agent asked for before `session/new` answered, kept for the transcript.
    early: Vec<Activity>,
    sink: Box<dyn FnMut(Event) + Send>,
}

impl Turn {
    fn begin(&mut self, mut session: AgentSession) {
        session.activity = std::mem::take(&mut self.early);
        self.session = Some(session);
    }

    fn record(&mut self, entry: Activity) {
        let activity = match &mut self.session {
            Some(session) => &mut session.activity,
            None => &mut self.early,
        };
        activity.push(entry);
        (self.sink)(Event::Activity(activity.last().expect("just pushed")));
    }

    fn end(&mut self, outcome: Outcome) {
        if let Some(session) = &mut self.session {
            session.outcome = Some(outcome);
            session.ended = Some(Timestamp::now());
        }
    }

    fn update(&mut self, update: SessionUpdate) {
        let Some(session) = &mut self.session else {
            return;
        };
        let pushed = match update {
            SessionUpdate::AgentMessageChunk(chunk) => {
                if let ContentBlock::Text(text) = chunk.content {
                    session.text(&text.text);
                    (self.sink)(Event::Text(&text.text));
                }
                false
            }
            SessionUpdate::ToolCall(call) => session.tool(
                call.tool_call_id.0.to_string(),
                Some(call.title),
                Some(wire_name(&call.status)),
            ),
            SessionUpdate::ToolCallUpdate(update) => session.tool(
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

pub(crate) fn initialize() -> InitializeRequest {
    let caps = ClientCapabilities::new()
        .fs(FileSystemCapabilities::new()
            .read_text_file(true)
            .write_text_file(false))
        .terminal(false);
    InitializeRequest::new(ProtocolVersion::V1)
        .client_capabilities(caps)
        .client_info(Implementation::new("sigil", env!("CARGO_PKG_VERSION")))
}

/// Polls `stop` once before the agent starts, so a signal handler that `stop` installs is in
/// place before there is a process to orphan.
pub(crate) async fn stopped_early(stop: Pin<&mut impl Future<Output = ()>>) -> bool {
    futures::poll!(stop).is_ready()
}

/// `state/logs/agent-<id>.log`, where every run of that agent appends its stderr.
pub fn agent_log(paths: &Paths, agent: &AgentId) -> PathBuf {
    paths.state.join("logs").join(format!("agent-{agent}.log"))
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Exit {
    Clean,
    /// Says how it ended and where its stderr is, never what it said, which can hold secrets.
    Failed(String),
    /// Still running when its input closed, so Sigil killed its process group.
    Killed,
}

/// The agent's process. Sigil owns it rather than handing it to the crate's `AcpAgent`, which
/// drops the output still in the pipe when an agent exits nonzero. Here the connection reads
/// stdout to its end first, so a crashed agent's last chunks reach the transcript.
pub(crate) struct AgentProcess {
    child: async_process::Child,
    log: PathBuf,
}

impl AgentProcess {
    pub(crate) fn start(
        paths: &Paths,
        launch: &Launch,
    ) -> Result<(ByteStreams<ChildStdin, ChildStdout>, Self), Error> {
        let log = agent_log(paths, &launch.agent);
        let (stderr, warning) = open_log(&log, launch).map_err(|e| Error::Agent {
            agent: launch.agent.clone(),
            reason: format!("cannot open its log {}: {e}", log.display()),
        })?;
        if let Some(warning) = warning {
            eprintln!("sigil: {warning}");
        }
        let mut command = std::process::Command::new(&launch.command);
        command.args(&launch.args).envs(&launch.env);
        crate::pi_wrapper::maybe_inject(paths, launch, &mut command)?;
        // Its own process group, so `finish` also reaches what a launcher such as npx started.
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = async_process::Command::from(command)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(stderr)
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| Error::Command {
                agent: launch.agent.clone(),
                command: launch.command.clone(),
                reason: e.to_string(),
            })?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            unreachable!("both are piped")
        };
        Ok((ByteStreams::new(stdin, stdout), AgentProcess { child, log }))
    }

    pub(crate) async fn finish(&mut self) -> Exit {
        let group = self.child.id() as libc::pid_t;
        let signal = |sig| {
            // SAFETY: killpg only sends a signal. ESRCH means the group is already gone.
            unsafe { libc::killpg(group, sig) };
        };
        let exit = match tokio::time::timeout(EXIT_GRACE, self.child.status()).await {
            Ok(Ok(status)) if !status.success() => Exit::Failed(format!(
                "the agent ended with {status}; its stderr is in {}",
                self.log.display()
            )),
            Ok(_) => Exit::Clean,
            Err(_) => {
                signal(libc::SIGTERM);
                if tokio::time::timeout(TERM_GRACE, self.child.status())
                    .await
                    .is_err()
                {
                    signal(libc::SIGKILL);
                    let _ = self.child.status().await;
                }
                Exit::Killed
            }
        };
        signal(libc::SIGKILL);
        exit
    }
}

/// Owner-only, because an agent can print a token on its way down. The warning says why a log
/// that cannot be tightened is still used: a log must never stop the agent from starting.
fn open_log(log: &Path, launch: &Launch) -> std::io::Result<(File, Option<String>)> {
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = File::options()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(log)?;
    // `mode` applies only to a file this call creates, and an older run or a person may have
    // left the log looser. The file may also be one this user may write but not chmod.
    let warning = file
        .set_permissions(Permissions::from_mode(0o600))
        .err()
        .map(|e| {
            format!(
                "cannot restrict the agent log {} to its owner ({e}); appending to it anyway",
                log.display()
            )
        });
    writeln!(file, "== {} {}", Timestamp::now(), launch.command.display())?;
    Ok((file, warning))
}

#[cfg(test)]
#[path = "log_tests.rs"]
mod log_tests;

/// Runs `work` on a fresh single-threaded runtime. The runtime is shut down without waiting
/// for blocking reads still in flight, so a stuck read can never hold Sigil open.
pub(crate) fn run<T>(
    launch: &Launch,
    work: impl Future<Output = Result<T, Error>>,
) -> Result<T, Error> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| Error::Agent {
            agent: launch.agent.clone(),
            reason: format!("cannot start the async runtime: {e}"),
        })?;
    let result = runtime.block_on(work);
    runtime.shutdown_background();
    result
}

fn prompt_blocks(
    prompt: &str,
    attached: Option<&(Attached, String)>,
    embedded: bool,
) -> Vec<ContentBlock> {
    let mut blocks = vec![ContentBlock::Text(TextContent::new(prompt))];
    if let Some((note, text)) = attached {
        blocks.push(if embedded {
            ContentBlock::Resource(EmbeddedResource::new(
                EmbeddedResourceResource::TextResourceContents(
                    TextResourceContents::new(text.clone(), file_uri(&note.path))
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

fn wire_name(value: &impl serde::Serialize) -> String {
    match to_json(value) {
        Value::String(name) => name,
        other => other.to_string(),
    }
}

pub(crate) fn to_json(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn lock(turn: &Mutex<Turn>) -> MutexGuard<'_, Turn> {
    turn.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Resolves on the first SIGINT, SIGTERM, SIGHUP or SIGQUIT, as the `stop` of `ask` and `check`. Once it
/// is first polled those signals no longer kill Sigil outright, so the agent's process group is
/// always stopped and the transcript saved, even when the terminal closes. A signal whose
/// handler cannot be installed keeps its default action.
pub async fn interrupted() {
    use tokio::signal::unix::{SignalKind, signal};
    let kinds = [
        SignalKind::interrupt(),
        SignalKind::terminate(),
        SignalKind::hangup(),
        SignalKind::quit(),
    ];
    let mut streams: Vec<_> = kinds.into_iter().filter_map(|k| signal(k).ok()).collect();
    if streams.is_empty() {
        return std::future::pending().await;
    }
    futures::future::select_all(streams.iter_mut().map(|s| Box::pin(s.recv()))).await;
}
