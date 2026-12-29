//! JSON-RPC on stdio. Only the host knows anything about a project, a page or a person's answer.
use super::{Call, Loaded, Request};
use nova_link::{Local, Out, Road};
use nova_model::ThingId;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, BufRead, Read, Write},
    path::PathBuf,
    process::ExitCode,
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot},
    task::{AbortHandle, JoinSet},
    time::timeout,
};

const LINE: usize = 1 << 20;
const OPEN: usize = 8;
const LOST: &str = "Nova stopped answering. Check the session before you try again.";
const MCP: &str = "2025-11-25";

#[derive(Clone, Copy, PartialEq)]
enum Protocol {
    Acp,
    Mcp,
}

/// Run the editor adapter. The desktop executable knows the default folder, the standalone host does not.
pub fn program(args: impl Iterator<Item = String>, default: Option<PathBuf>) -> ExitCode {
    let mut args = args;
    let protocol = match args.next().as_deref() {
        Some("acp") => Protocol::Acp,
        Some("mcp") => Protocol::Mcp,
        _ => {
            eprintln!("editor acp|mcp [--data <folder>]");
            return ExitCode::FAILURE;
        }
    };
    let folder = match args.next().as_deref() {
        None => default,
        Some("--data") => args.next().map(PathBuf::from),
        _ => None,
    };
    let Some(folder) = folder.filter(|p| p.is_absolute() && args.next().is_none()) else {
        eprintln!("Give Nova's data folder with --data and its full path.");
        return ExitCode::FAILURE;
    };
    let run = || {
        let road = Local::of(&folder)?;
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let (tx, rx) = mpsc::channel(OPEN);
        std::thread::spawn(move || input(io::stdin().lock(), tx));
        let (replies, out) = mpsc::channel(OPEN);
        let (done, written) = oneshot::channel();
        std::thread::spawn(move || {
            let _ = done.send(output(io::stdout().lock(), out));
        });
        runtime.block_on(async move {
            let result = serve(protocol, road, rx, replies).await;
            // The host lines close first. Give a reader still there a moment to drain the last reply.
            match timeout(Duration::from_secs(1), written).await {
                Ok(Ok(sent)) => result.and(sent),
                Ok(Err(_)) => Err(io::ErrorKind::BrokenPipe.into()),
                Err(_) => result,
            }
        })
    };
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Nova's editor connection ended: {e}");
            ExitCode::FAILURE
        }
    }
}

// Read at most one bounded line ahead per slot, including when a client omits the newline.
fn input(mut reader: impl BufRead, tx: mpsc::Sender<Vec<u8>>) {
    loop {
        let mut bytes = vec![];
        let Ok(n) = (&mut reader).take(LINE as u64 + 1).read_until(b'\n', &mut bytes) else { return };
        if n == 0 {
            return;
        }
        if n > LINE && !bytes.ends_with(b"\n") && reader.skip_until(b'\n').is_err() {
            return;
        }
        if !bytes.trim_ascii().is_empty() && tx.blocking_send(bytes).is_err() {
            return;
        }
    }
}

// A full pipe must never keep the runtime from noticing a cancellation, a deadline or EOF.
fn output(mut out: impl Write, mut replies: mpsc::Receiver<Vec<u8>>) -> io::Result<()> {
    while let Some(bytes) = replies.blocking_recv() {
        out.write_all(&bytes)?;
        out.flush()?;
    }
    Ok(())
}

fn send(out: &mut impl Write, message: Value) -> io::Result<()> {
    serde_json::to_writer(&mut *out, &message)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn fail(out: &mut impl Write, id: &Value, code: i32, message: &str) -> io::Result<()> {
    send(out, json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))
}

fn result(out: &mut impl Write, id: &Value, value: Value) -> io::Result<()> {
    send(out, json!({"jsonrpc":"2.0","id":id,"result":value}))
}

fn update(out: &mut impl Write, session: ThingId, role: &str, text: &str) -> io::Result<()> {
    let update = json!({"sessionUpdate":role,"content":{"type":"text","text":text}});
    send(out, json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session,"update":update}}))
}

fn hello(protocol: Protocol, params: &Value) -> Option<Value> {
    let info = json!({"name":"nova","title":"Nova","version":env!("CARGO_PKG_VERSION")});
    let version = &params["protocolVersion"];
    match protocol {
        Protocol::Acp if version.as_u64().is_some() => Some(json!({
            "protocolVersion":1,"agentInfo":info,"authMethods":[],
            "agentCapabilities":{"loadSession":true,"sessionCapabilities":{"list":{}},"promptCapabilities":{}}
        })),
        Protocol::Acp => None,
        Protocol::Mcp => {
            let known = ["2024-11-05", "2025-03-26", "2025-06-18", MCP];
            let version = version.as_str()?;
            let chosen = if known.contains(&version) { version } else { MCP };
            Some(json!({"protocolVersion":chosen,"capabilities":{"tools":{}},"serverInfo":info}))
        }
    }
}

fn tools() -> Value {
    let tool = |name: &str, description: &str, required: &[&str], optional: &[&str]| {
        let mut properties = json!({});
        for &field in required.iter().chain(optional) {
            properties[field] = json!({"type":"string"});
        }
        let schema = json!({"type":"object","properties":properties,"required":required,"additionalProperties":false});
        json!({"name":name,"description":description,"inputSchema":schema})
    };
    json!({"tools":[
        tool("sessions","List Nova sessions, optionally in one project folder.",&[],&["cwd","cursor"]),
        tool("read_session","Read recent messages from one Nova session.",&["sessionId"],&[]),
        tool("new_session","Start a Nova session in an absolute project folder.",&["cwd"],&[]),
        tool("prompt","Ask an idle Nova session and wait for its reply. Answer questions in Nova.",&["sessionId","text"],&[]),
        tool("inbox","Find messages in Inbox sources open to agents.",&["words"],&[]),
        tool("pages","List web pages open in Nova.",&[],&[]),
        tool("read_page","Read visible text from a page listed by pages.",&["pageId"],&[])
    ]})
}

/// Each call has a line of its own. A broken line can never cause a second call.
async fn ask(road: Local, request: Request) -> Result<Value, String> {
    let stream = road.dial().await.map_err(|_| "Open Nova on this computer and try again.")?;
    let (mut ear, line, send) = nova_link::open(stream);
    let request = Out::words(&request).map_err(|_| "This request is too large.")?;
    line.send(request);
    tokio::select! {
        _ = send => Err(LOST.into()),
        reply = ear.next::<Result<Value, String>>() => reply.map_err(|_| LOST)?,
    }
}

#[derive(PartialEq)]
enum Reply {
    Tool,
    List,
    New(String),
    Load(ThingId, String),
    Prompt(ThingId),
}

impl Reply {
    // A session/update carries only the session ID. Two streams for it cannot be told apart.
    fn stream(&self) -> Option<ThingId> {
        match self {
            Self::Load(id, _) | Self::Prompt(id) => Some(*id),
            _ => None,
        }
    }
}

struct Active {
    id: Value,
    reply: Reply,
    task: AbortHandle,
}

fn acp_prompt(session_id: ThingId, cwd: &str, parts: &Value) -> Option<Call> {
    let text = parts
        .as_array()?
        .iter()
        .map(|part| (part["type"] == "text").then(|| part["text"].as_str()).flatten())
        .collect::<Option<Vec<_>>>()?
        .join("\n");
    let plain = text.trim();
    Some(match plain {
        "/pages" => Call::Pages {},
        "/inbox" | "/read-page" => return None,
        _ if plain.starts_with("/inbox ") => Call::Inbox { words: plain[7..].trim().into() },
        _ if plain.starts_with("/read-page ") => Call::ReadPage { page_id: plain[11..].trim().parse().ok()? },
        _ => Call::Prompt { session_id, text, cwd: Some(cwd.into()) },
    })
}

fn operation(protocol: Protocol, method: &str, p: &Value, loaded: &HashMap<ThingId, String>) -> Option<(Call, Reply)> {
    let cwd = || p["cwd"].as_str().map(str::to_owned);
    let session = || p["sessionId"].as_str()?.parse().ok();
    let servers = || p.get("mcpServers").is_none_or(|v| v.as_array().is_some_and(Vec::is_empty));
    match (protocol, method) {
        (Protocol::Mcp, "tools/call") => {
            let name = p["name"].as_str()?;
            let args = p.get("arguments").cloned().unwrap_or_else(|| json!({}));
            if args.as_object()?.values().any(|v| !v.is_string())
                || args.get("cwd").is_some() && !matches!(name, "sessions" | "new_session")
            {
                return None;
            }
            Some((serde_json::from_value(json!({name:args})).ok()?, Reply::Tool))
        }
        (Protocol::Acp, "session/list") => {
            let cwd = serde_json::from_value(p["cwd"].clone()).ok()?;
            let cursor = serde_json::from_value(p["cursor"].clone()).ok()?;
            Some((Call::Sessions { cwd, cursor }, Reply::List))
        }
        (Protocol::Acp, "session/new") if servers() => {
            let cwd = cwd()?;
            Some((Call::NewSession { cwd: cwd.clone() }, Reply::New(cwd)))
        }
        (Protocol::Acp, "session/load") if servers() => {
            let session_id = session()?;
            let cwd = cwd()?;
            Some((Call::ReadSession { session_id, cwd: Some(cwd.clone()) }, Reply::Load(session_id, cwd)))
        }
        (Protocol::Acp, "session/prompt") => {
            let id = session()?;
            Some((acp_prompt(id, loaded.get(&id)?, &p["prompt"])?, Reply::Prompt(id)))
        }
        _ => None,
    }
}

fn finish(
    out: &mut impl Write,
    loaded: &mut HashMap<ThingId, String>,
    active: Active,
    answer: Result<Value, String>,
) -> io::Result<()> {
    let id = &active.id;
    if active.reply == Reply::Tool {
        let value = match answer {
            Ok(value) if value["stopReason"] == "cancelled" => {
                json!({"content":[{"type":"text","text":"The person stopped this turn in Nova."}],"isError":true})
            }
            Ok(value) => json!({"content":[{"type":"text","text":value.to_string()}],"structuredContent":value}),
            Err(message) => json!({"content":[{"type":"text","text":message}],"isError":true}),
        };
        return result(out, id, value);
    }
    let value = match answer {
        Ok(value) => value,
        Err(why) => return fail(out, id, -32000, &why),
    };
    match active.reply {
        Reply::New(cwd) => {
            let Ok(session) = serde_json::from_value(value["sessionId"].clone()) else {
                return fail(out, id, -32603, LOST);
            };
            loaded.insert(session, cwd);
            result(out, id, value)
        }
        Reply::Load(session, cwd) => {
            let Some(messages) = value["messages"].as_array() else { return fail(out, id, -32603, LOST) };
            for message in messages {
                let role = if message["role"] == "user" { "user_message_chunk" } else { "agent_message_chunk" };
                if let Some(text) = message["text"].as_str() {
                    update(out, session, role, text)?;
                }
            }
            loaded.insert(session, cwd);
            result(out, id, json!({}))
        }
        Reply::Prompt(session) => {
            if value["stopReason"] == "cancelled" {
                return result(out, id, json!({"stopReason":"cancelled"}));
            }
            let text = value["text"].as_str().map(str::to_owned).unwrap_or_else(|| value.to_string());
            if !text.is_empty() {
                update(out, session, "agent_message_chunk", &text)?;
            }
            result(out, id, json!({"stopReason":"end_turn"}))
        }
        Reply::List | Reply::Tool => result(out, id, value),
    }
}

async fn serve(
    protocol: Protocol,
    road: Local,
    mut lines: mpsc::Receiver<Vec<u8>>,
    replies: mpsc::Sender<Vec<u8>>,
) -> io::Result<()> {
    let mut out = vec![];
    let mut initialized = false;
    let mut loaded = HashMap::new();
    let mut calls: Vec<Active> = vec![];
    let mut tasks = JoinSet::new();
    loop {
        // One slot holds a whole reply, including the updates for an ACP load. Drop all calls on overflow.
        if !out.is_empty() {
            replies
                .try_send(std::mem::take(&mut out))
                .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "The editor stopped reading Nova's replies."))?;
        }
        let bytes = tokio::select! {
            () = replies.closed() => return Err(io::ErrorKind::BrokenPipe.into()),
            line = lines.recv() => match line {
                Some(bytes) => bytes,
                None => return Ok(()),
            },
            Some(done) = tasks.join_next_with_id(), if !tasks.is_empty() => {
                let (job, answer) = done.unwrap_or_else(|e| (e.id(), Err(LOST.into())));
                if let Some(at) = calls.iter().position(|it| it.task.id() == job) {
                    finish(&mut out, &mut loaded, calls.swap_remove(at), answer)?;
                }
                continue;
            }
        };
        if bytes.len() > LINE {
            fail(&mut out, &Value::Null, -32600, "The request is too large.")?;
            continue;
        }
        let Ok(line) = serde_json::from_slice::<Value>(&bytes) else {
            fail(&mut out, &Value::Null, -32700, "This is not JSON.")?;
            continue;
        };
        let id = &line["id"];
        let method = line["method"].as_str();
        if line["jsonrpc"] != "2.0"
            || method.is_none()
            || line.get("id").is_some_and(|v| !v.is_string() && !v.is_i64() && !v.is_u64())
        {
            fail(&mut out, &Value::Null, -32600, "Expected a JSON-RPC request.")?;
            continue;
        }
        let empty = json!({});
        let p = line.get("params").unwrap_or(&empty);
        let method = method.unwrap_or_default();
        if id.is_null() {
            let cancel = |it: &Active| match (protocol, method) {
                (Protocol::Acp, "session/cancel") => {
                    let id = p["sessionId"].as_str().and_then(|s| s.parse::<ThingId>().ok());
                    matches!(&it.reply, Reply::Prompt(session) if id == Some(*session))
                }
                (Protocol::Mcp, "notifications/cancelled") => p["requestId"] == it.id,
                _ => false,
            };
            if let Some(at) = calls.iter().position(cancel) {
                let it = calls.swap_remove(at);
                it.task.abort();
                if protocol == Protocol::Acp {
                    result(&mut out, &it.id, json!({"stopReason":"cancelled"}))?;
                }
            }
            continue;
        }
        let bad = |out: &mut _| fail(out, id, -32602, "Check the arguments for this request.");
        if calls.iter().any(|it| it.id == *id) {
            fail(&mut out, id, -32600, "This request ID is in use.")?;
        } else if !p.is_object() {
            bad(&mut out)?;
        } else if method == "initialize" && !initialized {
            if let Some(info) = hello(protocol, p) {
                initialized = true;
                result(&mut out, id, info)?;
            } else {
                bad(&mut out)?;
            }
        } else if !initialized || method == "initialize" {
            fail(&mut out, id, -32600, "Initialize the connection once.")?;
        } else if protocol == Protocol::Mcp && method == "ping" {
            result(&mut out, id, json!({}))?;
        } else if protocol == Protocol::Mcp && method == "tools/list" {
            result(&mut out, id, tools())?;
        } else if !matches!(
            (protocol, method),
            (Protocol::Mcp, "tools/call")
                | (Protocol::Acp, "session/new" | "session/load" | "session/list" | "session/prompt")
        ) {
            fail(&mut out, id, -32601, "Nova does not offer that method.")?;
        } else if let Some((call, reply)) = operation(protocol, method, p, &loaded).filter(|(call, _)| call.valid(None))
        {
            let busy = reply.stream().is_some_and(|id| calls.iter().any(|it| it.reply.stream() == Some(id)));
            if calls.len() >= OPEN || busy {
                fail(&mut out, id, -32000, "Let the current request finish first.")?;
                continue;
            }
            let local = road.clone();
            let scope = match &reply {
                Reply::Prompt(id) if !matches!(call, Call::Prompt { .. }) => {
                    Some(Loaded { session_id: *id, cwd: loaded[id].clone() })
                }
                _ => None,
            };
            let request = Request { editor: call, loaded: scope };
            let task = tasks.spawn(async move {
                timeout(Duration::from_secs(60 * 60), ask(local, request)).await.unwrap_or_else(|_| Err(LOST.into()))
            });
            calls.push(Active { id: id.clone(), reply, task });
        } else {
            bad(&mut out)?;
        }
    }
}
