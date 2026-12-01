//! A scripted ACP agent for Sigil's tests and perf probe. It answers `initialize`,
//! `session/new` and `session/prompt` over stdio, as its flags script it.

use std::fs::OpenOptions;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema::{
    AgentCapabilities, ContentBlock, ContentChunk, Implementation, InitializeResponse,
    NewSessionResponse, PermissionOption, PermissionOptionKind, PromptCapabilities, PromptResponse,
    ReadTextFileRequest, RequestPermissionRequest, SessionNotification, SessionUpdate, StopReason,
    TextContent, ToolCall, ToolCallUpdate, ToolCallUpdateFields,
};
use serde_json::{Value, json};

const USAGE: &str = "fake_agent [--updates N] [--size BYTES] [--delay-ms MS] [--crash-after N] \
                     [--read PATH] [--read-burst N] [--ask-permission] [--early] [--narrate] [--stop-reason RAW] \
                     [--hang] [--record FILE] [--reply TEXT] [--emit-only] [--options] \
                     [--models N] [--modes] [--legacy-modes] [--refuse-mode]";

#[derive(Default)]
struct Script {
    updates: usize,
    size: Option<usize>,
    delay: Duration,
    crash_after: Option<usize>,
    read: Option<PathBuf>,
    /// Sends this many `--read` requests before waiting for any reply.
    read_burst: usize,
    ask_permission: bool,
    /// Sends `--read` and `--ask-permission` while answering `session/new`, not the prompt.
    early: bool,
    /// Says a line, starts a tool call, then sends the scripted chunks.
    narrate: bool,
    /// Ends the turn with this raw `stopReason` in place of `end_turn`.
    stop_reason: Option<String>,
    /// Takes the prompt, then never answers or exits until it is killed.
    hang: bool,
    record: Option<PathBuf>,
    reply: Option<String>,
    emit_only: bool,
    /// Offers a model select (default, fast, deep) and an effort select that depends on it:
    /// none for fast, low and high for the others.
    options: bool,
    /// With `--options`, lists this many models, `m0` onwards, in place of those three.
    models: usize,
    /// Offers a mode select, `build` (current) or `plan`.
    modes: bool,
    /// Offers legacy `modes` state (`availableModes`: `default`, `plan`).
    legacy_modes: bool,
    /// With `--modes` or `--legacy-modes`, answers a switch of mode with an error.
    refuse_mode: bool,
}

fn parse() -> Script {
    let mut script = Script::default();
    let mut args = std::env::args().skip(1);
    let fail = |why: String| -> ! {
        eprintln!("fake_agent: {why}\nusage: {USAGE}");
        std::process::exit(2)
    };
    while let Some(flag) = args.next() {
        let mut value = || {
            args.next()
                .unwrap_or_else(|| fail(format!("{flag} needs a value")))
        };
        let mut number = || {
            let raw = value();
            raw.parse::<usize>()
                .unwrap_or_else(|_| fail(format!("{raw:?} is not a number")))
        };
        match flag.as_str() {
            "--updates" => script.updates = number(),
            "--size" => script.size = Some(number()),
            "--delay-ms" => script.delay = Duration::from_millis(number() as u64),
            "--crash-after" => script.crash_after = Some(number()),
            "--read" => script.read = Some(value().into()),
            "--read-burst" => script.read_burst = number(),
            "--record" => script.record = Some(value().into()),
            "--reply" => script.reply = Some(value()),
            "--ask-permission" => script.ask_permission = true,
            "--early" => script.early = true,
            "--narrate" => script.narrate = true,
            "--stop-reason" => script.stop_reason = Some(value()),
            "--hang" => script.hang = true,
            "--emit-only" => script.emit_only = true,
            "--options" => script.options = true,
            "--models" => script.models = number(),
            "--modes" => script.modes = true,
            "--legacy-modes" => script.legacy_modes = true,
            "--refuse-mode" => script.refuse_mode = true,
            other => fail(format!("unknown flag {other}")),
        }
    }
    script
}

impl Script {
    /// Numbered so a test can check order and loss.
    fn chunks(&self) -> Vec<String> {
        if let Some(reply) = &self.reply {
            return vec![reply.clone()];
        }
        if self.updates == 0 {
            return vec!["pong".into()];
        }
        (0..self.updates)
            .map(|i| {
                let mut chunk = format!("{i} ");
                let pad = self
                    .size
                    .map_or(0, |size| size.saturating_sub(chunk.len() + 1));
                chunk.extend(std::iter::repeat_n('.', pad));
                chunk.push('\n');
                chunk
            })
            .collect()
    }
}

struct Agent {
    script: Script,
    incoming: Receiver<Value>,
    session: String,
    next_id: u64,
    preface: String,
    model: String,
    effort: String,
    mode: String,
}

fn main() {
    let script = parse();
    let session = format!(
        "fake-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    if script.emit_only {
        for chunk in script.chunks() {
            send(&notification(&session, chunk));
        }
        return;
    }
    let (tx, incoming) = mpsc::channel();
    let record = script.record.clone();
    std::thread::spawn(move || {
        let mut log = record.map(|path| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .expect("the record file opens")
        });
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Some(log) = &mut log {
                let _ = writeln!(log, "{line}");
            }
            if let Ok(message) = serde_json::from_str::<Value>(&line)
                && tx.send(message).is_err()
            {
                break;
            }
        }
    });
    let mut agent = Agent {
        script,
        incoming,
        session,
        next_id: 0,
        preface: String::new(),
        model: "default".into(),
        effort: "default".into(),
        mode: "build".into(),
    };
    while let Ok(message) = agent.incoming.recv() {
        agent.handle(message);
    }
}

impl Agent {
    fn handle(&mut self, message: Value) {
        let Some(method) = message["method"].as_str() else {
            return;
        };
        let id = message["id"].clone();
        match method {
            "initialize" => {
                let caps = AgentCapabilities::new()
                    .prompt_capabilities(PromptCapabilities::new().embedded_context(true));
                respond(
                    &id,
                    InitializeResponse::new(ProtocolVersion::V1)
                        .agent_capabilities(caps)
                        .agent_info(Implementation::new("fake_agent", "1.0.0")),
                )
            }
            "session/new" => {
                if self.script.early {
                    self.preface = self.ask_client();
                }
                if self.script.options || self.script.modes || self.script.legacy_modes {
                    let session = self.session.clone();
                    let mut result = json!({"sessionId": session});
                    if self.script.options || self.script.modes {
                        result["configOptions"] = self.config_options();
                    }
                    if self.script.legacy_modes {
                        result["modes"] = json!({
                            "currentModeId": "default",
                            "availableModes": [
                                {"id": "default", "name": "Default"},
                                {"id": "plan", "name": "Plan"}
                            ]
                        });
                    }
                    send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
                } else {
                    respond(&id, NewSessionResponse::new(self.session.clone()))
                }
            }
            "session/set_mode" if self.script.legacy_modes => {
                let mode = message["params"]["modeId"].as_str().unwrap_or_default();
                if !self.script.refuse_mode && matches!(mode, "default" | "plan") {
                    self.mode = mode.to_owned();
                    send(&json!({"jsonrpc": "2.0", "id": id, "result": {}}));
                } else {
                    send(&json!({"jsonrpc": "2.0", "id": id,
                        "error": {"code": -32602, "message": format!("no mode {mode}")}}));
                }
            }
            "session/set_config_option" if self.script.options || self.script.modes => {
                let params = &message["params"];
                let value = params["value"].as_str().unwrap_or_default().to_owned();
                let offered = |list: &[&str]| list.contains(&value.as_str());
                let ok = match params["configId"].as_str() {
                    Some("mode") if !self.script.refuse_mode && offered(&["build", "plan"]) => {
                        self.mode = value.clone();
                        true
                    }
                    Some("model") if offered(&["default", "fast", "deep"]) => {
                        self.model = value.clone();
                        self.effort = "default".into();
                        true
                    }
                    Some("effort")
                        if self.model != "fast" && offered(&["default", "low", "high"]) =>
                    {
                        self.effort = value.clone();
                        true
                    }
                    _ => false,
                };
                if ok {
                    let options = self.config_options();
                    send(
                        &json!({"jsonrpc": "2.0", "id": id, "result": {"configOptions": options}}),
                    );
                } else {
                    send(&json!({"jsonrpc": "2.0", "id": id,
                        "error": {"code": -32602, "message": format!("no option {value}")}}));
                }
            }
            "session/prompt" => self.prompt(&id),
            _ if !id.is_null() => send(&json!({
                "jsonrpc": "2.0", "id": id,
                "error": {"code": -32601, "message": format!("fake_agent has no {method}")}
            })),
            _ => {}
        }
    }

    fn config_options(&self) -> Value {
        let select = |id: &str, category: &str, current: &str, values: &[(&str, &str)]| {
            json!({"id": id, "name": id, "category": category, "type": "select",
                "currentValue": current,
                "options": values.iter().map(|(v, n)| json!({"value": v, "name": n})).collect::<Vec<_>>()})
        };
        let mut options = Vec::new();
        if self.script.modes {
            let modes = [("build", "Build"), ("plan", "Plan")];
            options.push(select("mode", "mode", &self.mode, &modes));
        }
        if !self.script.options {
            return Value::Array(options);
        }
        let many: Vec<String> = (0..self.script.models).map(|n| format!("m{n}")).collect();
        let models: Vec<(&str, &str)> = match many.is_empty() {
            true => vec![("default", "Default"), ("fast", "Fast"), ("deep", "Deep")],
            false => many.iter().map(|m| (m.as_str(), m.as_str())).collect(),
        };
        options.push(select("model", "model", &self.model, &models));
        if self.model != "fast" {
            options.push(select(
                "effort",
                "thought_level",
                &self.effort,
                &[("default", "Default"), ("low", "Low"), ("high", "High")],
            ));
        }
        Value::Array(options)
    }

    fn prompt(&mut self, id: &Value) {
        if self.script.hang {
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }
        let preface = match self.script.early {
            true => std::mem::take(&mut self.preface),
            false => self.ask_client(),
        };
        if self.script.narrate {
            send(&notification(&self.session, "Let me look.\n".into()));
            let call = ToolCall::new("fake-read", "Read seed.txt");
            send(&update(&self.session, SessionUpdate::ToolCall(call)));
        }
        let chunks = std::iter::once(preface)
            .filter(|p| !p.is_empty())
            .chain(self.script.chunks());
        for (sent, chunk) in chunks.enumerate() {
            if self.script.crash_after == Some(sent) {
                crash(sent);
            }
            if self.cancelled() {
                return respond(id, PromptResponse::new(StopReason::Cancelled));
            }
            send(&notification(&self.session, chunk));
            std::thread::sleep(self.script.delay);
        }
        match &self.script.stop_reason {
            Some(raw) => respond(id, json!({"stopReason": raw})),
            None => respond(id, PromptResponse::new(StopReason::EndTurn)),
        }
    }

    fn ask_client(&mut self) -> String {
        let mut preface = String::new();
        if let (Some(path), burst @ 1..) = (self.script.read.clone(), self.script.read_burst) {
            preface += &self.read_burst(&path, burst);
        } else if let Some(path) = self.script.read.clone() {
            let answer = self.call(
                "fs/read_text_file",
                ReadTextFileRequest::new(self.session.clone(), path.clone()),
            );
            preface += &format!("read {}: {answer}\n", path.display());
        }
        if self.script.ask_permission {
            let tool = ToolCallUpdate::new(
                "fake-write",
                ToolCallUpdateFields::new().title("Write made.txt"),
            );
            let options = vec![
                PermissionOption::new("allow", "Allow", PermissionOptionKind::AllowOnce),
                PermissionOption::new("reject", "Reject", PermissionOptionKind::RejectOnce),
            ];
            let answer = self.call(
                "session/request_permission",
                RequestPermissionRequest::new(self.session.clone(), tool, options),
            );
            preface += &format!("permission: {answer}\n");
        }
        preface
    }

    /// Sends every request first, then collects the replies, so the client sees them all at once.
    fn read_burst(&mut self, path: &std::path::Path, burst: usize) -> String {
        let first = self.next_id + 1;
        for _ in 0..burst {
            self.next_id += 1;
            send(&json!({
                "jsonrpc": "2.0", "id": format!("fake-{}", self.next_id),
                "method": "fs/read_text_file",
                "params": ReadTextFileRequest::new(self.session.clone(), path),
            }));
        }
        let wanted: Vec<Value> = (first..=self.next_id)
            .map(|n| json!(format!("fake-{n}")))
            .collect();
        let (mut ok, mut denied) = (0, 0);
        while ok + denied < burst {
            let Ok(message) = self.incoming.recv() else {
                std::process::exit(0)
            };
            if message.get("method").is_some() || !wanted.contains(&message["id"]) {
                continue;
            }
            match message.get("result") {
                Some(_) => ok += 1,
                None => denied += 1,
            }
        }
        format!("burst of {burst}: {ok} read, {denied} denied\n")
    }

    fn call(&mut self, method: &str, params: impl serde::Serialize) -> String {
        self.next_id += 1;
        let id = json!(format!("fake-{}", self.next_id));
        send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        while let Ok(message) = self.incoming.recv() {
            if message["id"] == id && message.get("method").is_none() {
                let answer = message.get("result").or(message.get("error"));
                return answer.map_or("null".into(), Value::to_string);
            }
        }
        std::process::exit(0)
    }

    fn cancelled(&self) -> bool {
        loop {
            match self.incoming.try_recv() {
                Ok(message) if message["method"] == "session/cancel" => return true,
                Ok(_) => {}
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => std::process::exit(0),
            }
        }
    }
}

fn crash(sent: usize) -> ! {
    eprintln!("fake_agent: crashing after {sent} updates, as --crash-after asked");
    std::process::exit(3)
}

fn notification(session: &str, text: String) -> Value {
    update(
        session,
        SessionUpdate::AgentMessageChunk(ContentChunk::new(ContentBlock::Text(TextContent::new(
            text,
        )))),
    )
}

fn update(session: &str, update: SessionUpdate) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": SessionNotification::new(session.to_owned(), update),
    })
}

fn respond(id: &Value, result: impl serde::Serialize) {
    send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn send(message: &Value) {
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{message}")
        .and_then(|()| out.flush())
        .is_err()
    {
        std::process::exit(0);
    }
}
