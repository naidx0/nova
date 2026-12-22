//! Finds the engine that owns a data folder, or starts it, and opens an authenticated socket to it.
//!
//! `host.json` says who and where. Only the local channel, which the system keeps to this person, hands over the key,
//! and it stays in memory.
use crate::{wire, Options};
use futures_util::SinkExt;
use serde_json::{json, Value};
use std::io;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout, Instant};
use tokio_tungstenite::tungstenite::{
    client::IntoClientRequest,
    http::{header::AUTHORIZATION, HeaderValue, StatusCode},
    protocol::WebSocketConfig,
    Error, Message,
};
use tokio_tungstenite::{client_async_with_config, WebSocketStream};

pub type Socket = WebSocketStream<TcpStream>;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// A live engine answers well within this.
const ANSWER: Duration = Duration::from_millis(2500);
const LOOK: Duration = Duration::from_millis(100);
/// How long the engine that won a race may take to say so after ours gave way to it.
const GRACE: Duration = Duration::from_secs(3);
/// A long chat arrives as one message.
const LARGEST: usize = 256 << 20;

enum Miss {
    /// No engine answers for this folder.
    Absent,
    /// One does, and this window cannot use it.
    Refused(String),
}

impl<E: std::error::Error> From<E> for Miss {
    fn from(_: E) -> Miss {
        Miss::Absent
    }
}

/// A connection to the engine, and which start of it that is.
pub async fn reach(options: &Options) -> Result<(Socket, String), String> {
    match attach(options).await {
        Ok(socket) => return Ok(socket),
        Err(Miss::Refused(why)) => return Err(why),
        Err(Miss::Absent) => {}
    }
    let mut child = start(options)
        .map_err(|e| format!("Nova's engine could not be started ({}).", e.kind()))?;
    let mut ended: Option<Instant> = None;
    // The system may hold a first start up for as long as the person takes to allow it.
    loop {
        sleep(LOOK).await;
        match attach(options).await {
            Ok(socket) => return Ok(socket),
            Err(Miss::Refused(why)) => return Err(why),
            Err(Miss::Absent) => {}
        }
        if ended.is_none() && !matches!(child.try_wait(), Ok(None)) {
            ended = Some(Instant::now());
        }
        if ended.is_some_and(|at| at.elapsed() > GRACE) {
            return Err("Nova's engine stopped while it was starting.".into());
        }
    }
}

/// Runs on after this window. Its output goes nowhere: a pipe nobody reads would end it.
fn start(options: &Options) -> io::Result<Child> {
    let mut command = Command::new(&options.engine);
    command
        .arg("--persist")
        .env("SEQUENCE_DATA", &options.data)
        .envs(options.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match &options.profile {
        Some(profile) => command.env("SEQUENCE_DEBUG_PROFILE", profile),
        None => command.env_remove("SEQUENCE_DEBUG_PROFILE"),
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0200;
        command.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command.spawn()
}

async fn attach(options: &Options) -> Result<(Socket, String), Miss> {
    timeout(ANSWER, attached(options)).await?
}

async fn attached(options: &Options) -> Result<(Socket, String), Miss> {
    let data = std::path::absolute(&options.data)?;
    let profile = options
        .profile
        .as_ref()
        .map(std::path::absolute)
        .transpose()?;
    let host: Value = serde_json::from_slice(&std::fs::read(data.join("host.json"))?)?;
    let generation = host["host_generation"].as_str().unwrap_or_default();
    let port = host["port"].as_u64().and_then(|p| u16::try_from(p).ok());
    let (Some(port), true) = (port, is_hex(generation, 32)) else {
        return Err(Miss::Absent);
    };
    if host["profile"].as_str().map(Path::new) != profile.as_deref() {
        return Err(Miss::Absent);
    }

    let mut line = String::new();
    let channel = channel(&data, generation).await?;
    BufReader::new(channel.take(65536))
        .read_line(&mut line)
        .await?;
    let owner: Value = serde_json::from_str(&line)?;
    let same = ["host_generation", "port", "pid", "profile"]
        .iter()
        .all(|k| owner[*k] == host[*k]);
    let key = owner["credential"].as_str().unwrap_or_default();
    if !same || owner["data"].as_str().map(Path::new) != Some(&data) || !is_hex(key, 64) {
        return Err(Miss::Absent);
    }
    // Only now is it known to be alive: a file left behind says nothing about which engine runs.
    match host["version"].as_str() {
        Some(VERSION) => {}
        Some(other) => {
            return Err(Miss::Refused(format!(
                "The running Nova engine is version {other} and this window is {VERSION}. Quit Nova and open it again."
            )))
        }
        None => {
            return Err(Miss::Refused(format!(
                "The running Nova engine is older than this window ({VERSION}). Quit Nova and open it again."
            )))
        }
    }

    let mut request = format!("ws://127.0.0.1:{port}/").into_client_request()?;
    let mut bearer = HeaderValue::from_str(&format!("Bearer {key}"))?;
    bearer.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, bearer);
    let config = WebSocketConfig::default()
        .max_message_size(Some(LARGEST))
        .max_frame_size(Some(LARGEST));
    let stream = TcpStream::connect(("127.0.0.1", port)).await?;
    stream.set_nodelay(true)?;
    let mut socket = match client_async_with_config(request, stream, Some(config)).await {
        Ok((socket, _)) => socket,
        Err(Error::Http(r)) if r.status() == StatusCode::FORBIDDEN => {
            return Err(Miss::Refused(
                "Nova's engine did not accept this window's key.".into(),
            ))
        }
        Err(_) => return Err(Miss::Absent),
    };
    let hello = json!({"jsonrpc":"2.0","id":0,"method":"host.hello","params":{}}).to_string();
    socket.send(Message::text(hello)).await?;
    let hello = wire::first_reply(&mut socket).await;
    let hello = hello.and_then(Result::ok).ok_or(Miss::Absent)?;
    if hello["host_generation"] != host["host_generation"] || hello["pid"] != host["pid"] {
        return Err(Miss::Absent);
    }
    Ok((socket, generation.to_owned()))
}

/// An engine that runs already.
pub async fn join(options: &Options) -> Result<Socket, String> {
    match attach(options).await {
        Ok((socket, _)) => Ok(socket),
        Err(Miss::Absent) => Err("Nova's engine is not running.".into()),
        Err(Miss::Refused(why)) => Err(why),
    }
}

/// One call on a connection of its own.
pub async fn once(options: &Options, method: &str, params: Value) -> Result<Value, String> {
    let gone = || "Nova's engine is not answering.".to_owned();
    let mut socket = join(options).await?;
    let call = json!({"jsonrpc":"2.0","id":0,"method":method,"params":params}).to_string();
    socket.send(Message::text(call)).await.map_err(|_| gone())?;
    wire::first_reply(&mut socket)
        .await
        .ok_or_else(gone)?
        .map_err(|fault| fault.why)
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(unix)]
async fn channel(data: &Path, _: &str) -> io::Result<impl AsyncRead + Unpin> {
    tokio::net::UnixStream::connect(data.join("host.sock")).await
}

#[cfg(windows)]
async fn channel(_: &Path, generation: &str) -> io::Result<impl AsyncRead + Unpin> {
    const ALL_PIPES_BUSY: i32 = 231;
    let name = format!(r"\\.\pipe\nova-{generation}");
    loop {
        match tokio::net::windows::named_pipe::ClientOptions::new().open(&name) {
            Err(e) if e.raw_os_error() == Some(ALL_PIPES_BUSY) => sleep(LOOK / 4).await,
            opened => return opened,
        }
    }
}
