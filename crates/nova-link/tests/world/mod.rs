//! A real engine in a folder of its own, with fake agents, and a window that keeps only what it is told.
// Each test file uses its own part of this.
#![allow(dead_code)]
use futures_util::{SinkExt, StreamExt};
use nova_link::model::{
    Act, Ask, Block, Engine, EngineState, Event, Id, Link, Model, Pick, Project, Reply, Session,
    Start,
};
use nova_link::Options;
use sequence_core::process::hide_console;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::{timeout, Instant};

const PATIENCE: Duration = Duration::from_secs(60);

/// A program on this computer's PATH, past the Windows Store's stand-ins.
fn found(name: &str) -> PathBuf {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .filter(|dir| !dir.ends_with("WindowsApps"))
        .map(|dir| dir.join(&file))
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("no {name} on PATH"))
}

/// What the tests take from the person's computer. Everything else in the environment is cleared, so no engine started
/// here can see a real account, key or home.
struct Machine {
    engine: PathBuf,
    python: PathBuf,
    git: PathBuf,
}

fn machine() -> &'static Machine {
    static MACHINE: OnceLock<Machine> = OnceLock::new();
    MACHINE.get_or_init(|| {
        let machine = Machine {
            engine: engine(),
            python: found(if cfg!(windows) { "python" } else { "python3" }),
            git: found("git"),
        };
        let keep = [
            "SYSTEMROOT",
            "SYSTEMDRIVE",
            "WINDIR",
            "COMSPEC",
            "PATHEXT",
            "PATH",
            "TEMP",
            "TMP",
            "TMPDIR",
            "NUMBER_OF_PROCESSORS",
        ];
        for (name, _) in std::env::vars_os() {
            if !keep.contains(&name.to_string_lossy().to_uppercase().as_str()) {
                std::env::remove_var(name);
            }
        }
        machine
    })
}

/// The engine pair, built where this test was. Another package's binary is not built for a test. It keeps seq-vault's
/// test switch, as those packages' own tests need of the same files.
fn engine() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let is_profile = |a: &&Path| a.ends_with("debug") || a.ends_with("release");
    let profile = exe.ancestors().find(is_profile).expect("a cargo target");
    let mut cargo = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    hide_console(&mut cargo);
    cargo
        .args(["build", "-q", "--locked", "-p", "seq-bridge"])
        .args(["-p", "sequence-daemon", "--features", "seq-vault/testing"])
        .args(profile.ends_with("release").then_some("--release"))
        .current_dir(env!("CARGO_MANIFEST_DIR"));
    if std::env::var_os("CARGO_TARGET_DIR").is_none() {
        cargo.env("CARGO_TARGET_DIR", profile.parent().unwrap());
    }
    let built = cargo.output().expect("cargo runs");
    let why = String::from_utf8_lossy(&built.stderr);
    assert!(built.status.success(), "the engine did not build:\n{why}");
    profile.join(format!("seq-bridge{}", std::env::consts::EXE_SUFFIX))
}

pub struct World {
    dir: tempfile::TempDir,
    pub options: Options,
}

impl World {
    pub fn new() -> World {
        let machine = machine();
        let dir = tempfile::Builder::new()
            .prefix("nova-link-")
            .tempdir()
            .unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        // Windows' long form, which the engine does not use.
        let root = PathBuf::from(root.to_str().unwrap().trim_start_matches(r"\\?\"));
        for folder in ["bin", "data", "Studio", "tmp", "home/.claude"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        std::fs::write(root.join("home/.claude/.signed-in"), "").unwrap();
        std::fs::write(root.join("data/first-run.json"), r#"{"done_at":1}"#).unwrap();
        let fake = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude");
        let fake = std::path::absolute(fake).unwrap();
        #[cfg(windows)]
        {
            let run = format!(
                "@echo off\r\n\"{}\" \"{}\" %*\r\n",
                machine.python.display(),
                fake.display()
            );
            std::fs::write(root.join("bin/claude.cmd"), run).unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&fake, root.join("bin/claude")).unwrap();

        let mut path = vec![root.join("bin")];
        path.extend([&machine.python, &machine.git].map(|p| p.parent().unwrap().to_owned()));
        match std::env::var_os("SYSTEMROOT") {
            Some(system) => path.push(Path::new(&system).join("System32")),
            None => path.extend(["/usr/bin", "/bin"].map(PathBuf::from)),
        }
        let home = root.join("home").into_os_string();
        let tmp = root.join("tmp").into_os_string();
        let env = [
            ("PATH", std::env::join_paths(path).unwrap()),
            ("HOME", home.clone()),
            ("USERPROFILE", home),
            ("TEMP", tmp.clone()),
            ("TMP", tmp.clone()),
            ("TMPDIR", tmp),
            ("SEQUENCE_ID_URL", OsString::new()),
            ("COMPUTERNAME", "DESK".into()),
        ];
        let options = Options {
            engine: machine.engine.clone(),
            data: root.join("data"),
            profile: Some(root),
            env: env.map(|(k, v)| (k.into(), v)).into(),
        };
        World { dir, options }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.options.profile.as_ref().unwrap().join(name)
    }

    pub fn env(&mut self, name: &str, value: impl Into<OsString>) {
        self.options.env.push((name.into(), value.into()));
    }

    pub async fn call(&self, method: &str, params: Value) -> Value {
        nova_link::call(&self.options, method, params)
            .await
            .unwrap_or_else(|why| panic!("{method}: {why}"))
    }

    pub fn host(&self) -> Value {
        let text = std::fs::read(self.options.data.join("host.json")).unwrap();
        serde_json::from_slice(&text).unwrap()
    }

    /// A window on a new engine, with one project and one agent added.
    pub async fn ready(&self) -> Window {
        let mut window = Window::open(&self.options);
        window.until("the first engine", Window::is_ready).await;
        let project = json!({"path":self.path("Studio"),"name":"Studio"});
        self.call("project", project).await;
        let added = json!({"patch":{"added":["claude"]}});
        self.call("settings.save", added).await;
        window
            .until("the project and its models", |w| {
                !w.projects.is_empty() && !w.models.is_empty()
            })
            .await;
        window
    }

    /// Ends the engine at once, as a crash does.
    pub fn kill(&self) {
        let pid = self.host()["pid"].to_string();
        let (program, args) = match cfg!(windows) {
            true => ("taskkill", vec!["/T", "/F", "/PID", &pid]),
            false => ("kill", vec!["-9", &pid]),
        };
        let mut end = Command::new(program);
        hide_console(&mut end);
        let quiet = end.args(args).stdout(Stdio::null()).stderr(Stdio::null());
        let _ = quiet.status();
    }
}

impl Drop for World {
    fn drop(&mut self) {
        // A clean end removes the file. An engine that does not take one is killed.
        let file = self.options.data.join("host.json");
        let options = self.options.clone();
        let asked = std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let stop = nova_link::call(&options, "host.stop", json!({}));
            runtime.block_on(async { stop.await.is_ok() })
        });
        let asked = asked.join().unwrap_or(false);
        for _ in 0..100 {
            if !asked || !file.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if file.exists() {
            self.kill();
        }
        // Windows lets go of a dead program's files a moment later.
        for _ in 0..50 {
            if std::fs::remove_dir_all(self.dir.path()).is_ok() || !self.dir.path().exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// What a window would show, made only from the events it was sent.
pub struct Window {
    events: mpsc::UnboundedReceiver<Event>,
    pub acts: mpsc::UnboundedSender<Act>,
    pub link: Option<Link>,
    pub projects: Vec<Project>,
    pub sessions: HashMap<Id, Session>,
    pub models: Vec<Model>,
    pub engines: Vec<Engine>,
    pub asks: Vec<Ask>,
    pub chats: HashMap<Id, Vec<Block>>,
    /// Whether more of a chat lies before what is here.
    pub earlier: HashMap<Id, bool>,
    pub picks: HashMap<Id, Pick>,
    pub terms: HashMap<Id, String>,
    pub ended: Vec<Id>,
    starts: u32,
    /// Every event in order, for what the lists above do not keep.
    pub log: Vec<Event>,
}

impl Window {
    pub fn open(options: &Options) -> Window {
        let (events, acts) = nova_link::open(options.clone());
        Window {
            events,
            acts,
            link: None,
            projects: Vec::new(),
            sessions: HashMap::new(),
            models: Vec::new(),
            engines: Vec::new(),
            asks: Vec::new(),
            chats: HashMap::new(),
            earlier: HashMap::new(),
            picks: HashMap::new(),
            terms: HashMap::new(),
            ended: Vec::new(),
            starts: 0,
            log: Vec::new(),
        }
    }

    pub fn act(&self, act: Act) {
        self.acts.send(act).unwrap();
    }

    pub fn is_ready(&self) -> bool {
        self.link == Some(Link::Ready)
    }

    pub fn why_lost(&self) -> Option<&str> {
        match &self.link {
            Some(Link::Lost { why, .. }) => Some(why),
            _ => None,
        }
    }

    /// Takes events until `done`, or fails naming `what`.
    pub async fn until(&mut self, what: &str, done: impl Fn(&Window) -> bool) {
        let end = Instant::now() + PATIENCE;
        while !done(self) {
            let left = end.saturating_duration_since(Instant::now());
            match timeout(left, self.events.recv()).await {
                Ok(Some(event)) => self.take(event),
                Ok(None) => panic!("the link closed before {what}"),
                Err(_) => panic!(
                    "waited too long for {what}\nlast events: {:#?}",
                    &self.log[self.log.len().saturating_sub(12)..]
                ),
            }
        }
    }

    fn take(&mut self, event: Event) {
        self.log.push(event.clone());
        match event {
            Event::Link(link) => self.link = Some(link),
            Event::Projects(list) => self.projects = list,
            Event::Engines(list) => self.engines = list,
            Event::Sessions(list) => {
                self.sessions = list.into_iter().map(|s| (s.id.clone(), s)).collect();
            }
            Event::Session(s) => {
                self.sessions.insert(s.id.clone(), s);
            }
            Event::Gone(id) => {
                self.sessions.remove(&id);
            }
            Event::Asks(list) => self.asks = list,
            Event::Earlier { session, more } => {
                self.earlier.insert(session, more);
            }
            Event::Models { list, .. } => self.models = list,
            Event::Pick { session, pick } => {
                self.picks.insert(session, pick);
            }
            Event::Chat {
                session,
                at,
                blocks,
            } => {
                let chat = self.chats.entry(session).or_default();
                assert!(at <= chat.len(), "a gap in the chat");
                chat.truncate(at);
                chat.extend(blocks);
            }
            Event::Text { session, at, more } => {
                match &mut self.chats.get_mut(&session).unwrap()[at] {
                    Block::Say { text, .. } | Block::Work { text, .. } => text.push_str(&more),
                    other => panic!("words for {other:?}"),
                }
            }
            Event::Term { id, bytes } => {
                let text = self.terms.entry(id).or_default();
                *text += &String::from_utf8_lossy(&bytes);
            }
            Event::TermEnded { id } => self.ended.push(id),
            _ => {}
        }
    }

    /// Work in the first project, under a name of its own.
    pub fn new_start(&mut self, text: &str) -> Start {
        self.starts += 1;
        Start {
            id: format!("start{}", self.starts),
            project: self.projects[0].id.clone(),
            text: text.into(),
            ..Start::default()
        }
    }

    pub fn engine(&self, id: &str) -> &Engine {
        let mut engines = self.engines.iter();
        engines
            .find(|e| e.id == id)
            .expect("an engine of that name")
    }

    /// Looks for the engines, and waits until each check has answered.
    pub async fn look(&mut self, again: bool) {
        self.engines.clear();
        self.act(Act::Engines { again });
        let known = |e: &Engine| e.state != EngineState::Checking;
        self.until("each engine's check", |w| {
            !w.engines.is_empty() && w.engines.iter().all(known)
        })
        .await;
    }

    /// What came of a start, when it worked.
    pub fn started(&self, id: &str) -> Option<Id> {
        self.log.iter().find_map(|e| match e {
            Event::Started { start, session } if start.id == id => Some(session.clone()),
            _ => None,
        })
    }

    pub fn answer(&self, ask: &Ask, reply: Reply) {
        self.act(Act::Answer {
            ask: ask.id.clone(),
            reply,
        });
    }

    /// Starts a session, watches it and returns its id.
    pub async fn start(&mut self, text: &str) -> Id {
        let start = self.new_start(text);
        self.act(Act::Start(start.clone()));
        self.until("the session to start", |w| w.started(&start.id).is_some())
            .await;
        let session = self.started(&start.id).unwrap();
        self.watch(&session);
        session
    }

    pub fn watch(&self, session: &Id) {
        self.act(Act::Watch {
            session: session.clone(),
            on: true,
        });
    }

    /// The answers' words, in order.
    pub fn says(&self, session: &Id) -> String {
        let chat = self.chats.get(session).into_iter().flatten();
        let say = |b: &Block| match b {
            Block::Say { text, .. } => Some(text.clone()),
            _ => None,
        };
        chat.filter_map(say).collect::<Vec<_>>().join("\n")
    }

    pub fn turns(&self, session: &Id) -> usize {
        let chat = self.chats.get(session).into_iter().flatten();
        chat.filter(|b| matches!(b, Block::Ended { .. })).count()
    }

    pub async fn ended(&mut self, session: &Id, turns: usize) {
        self.until("the turn to end", |w| w.turns(session) == turns)
            .await;
    }

    pub fn failures(&self) -> Vec<&Event> {
        let failed = |e: &&Event| {
            matches!(
                e,
                Event::Failed { .. } | Event::NotStarted { .. } | Event::Unanswered { .. }
            )
        };
        self.log.iter().filter(failed).collect()
    }
}

/// What a relay says about itself.
#[derive(Clone, Copy, Default)]
pub struct Claims {
    /// Another version than the engine's; an empty one is left out.
    pub version: Option<&'static str>,
    /// The socket wants another key than the local channel gave.
    pub wrong_key: bool,
    /// Messages no window knows come before each of the engine's.
    pub noise: bool,
}

/// An engine's stand-in in a folder of its own that passes everything on to the real one, so a test can cut the
/// connection, or change what is said, while the engine goes on.
pub struct Relay {
    pub options: Options,
    on: watch::Sender<bool>,
}

const RELAY: &str = "0123456789abcdef";

impl Relay {
    pub async fn new(world: &World, claims: Claims) -> Relay {
        let data = world.path("relay");
        std::fs::create_dir_all(&data).unwrap();
        let real = world.host();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        // Its own port keeps the pipe's name apart from another test's.
        let generation = format!("{:016x}{RELAY}", port as u64 | 1 << 40);
        let mut host = real.clone();
        host["host_generation"] = json!(generation);
        host["port"] = json!(port);
        match claims.version {
            Some("") => drop(host.as_object_mut().unwrap().remove("version")),
            Some(version) => host["version"] = json!(version),
            None => {}
        }
        std::fs::write(data.join("host.json"), host.to_string()).unwrap();
        let key = RELAY.repeat(4);
        let mut owner = host.clone();
        owner["credential"] = json!(key);
        owner["data"] = json!(data);
        serve(&data, &generation, format!("{owner}\n"));

        let (on, open) = watch::channel(true);
        let wanted = if claims.wrong_key { "nothing" } else { &key };
        let wanted = Arc::<str>::from(format!("Bearer {wanted}"));
        let real_options = world.options.clone();
        let (hello, real_hello) = (generation, real["host_generation"].to_string());
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (mut open, wanted) = (open.clone(), wanted.clone());
                if !*open.borrow_and_update() {
                    continue;
                }
                let (real_options, hello) = (real_options.clone(), hello.clone());
                let real_hello = real_hello.clone();
                tokio::spawn(async move {
                    use tokio_tungstenite::tungstenite::handshake::server::{
                        ErrorResponse, Request, Response,
                    };
                    #[allow(clippy::result_large_err)]
                    let check = |request: &Request, response: Response| {
                        let key = request.headers().get("authorization");
                        if key.is_some_and(|k| k == wanted.as_ref()) {
                            return Ok(response);
                        }
                        let mut no = ErrorResponse::new(None);
                        *no.status_mut() =
                            tokio_tungstenite::tungstenite::http::StatusCode::FORBIDDEN;
                        Err(no)
                    };
                    let accepted = tokio_tungstenite::accept_hdr_async(stream, check).await;
                    let Ok(mut near) = accepted else { return };
                    let mut far = nova_link::socket(&real_options).await.unwrap();
                    loop {
                        tokio::select! {
                            Some(Ok(message)) = near.next() => {
                                if message.is_close() || far.send(message).await.is_err() {
                                    return;
                                }
                            }
                            Some(Ok(message)) = far.next() => {
                                if claims.noise {
                                    for text in ["{", r#"{"method":"later","params":{}}"#, r#"{"jsonrpc":"2.0","id":99999,"result":1}"#] {
                                        near.send(text.into()).await.unwrap();
                                    }
                                }
                                let Ok(text) = message.into_text() else { return };
                                let text = text.replace(&real_hello, &json!(hello).to_string());
                                if near.send(text.into()).await.is_err() {
                                    return;
                                }
                            }
                            _ = open.changed() => return,
                            else => return,
                        }
                    }
                });
            }
        });
        let mut options = world.options.clone();
        options.data = data;
        // Only this relay answers for its folder.
        options.engine = world.path("none");
        Relay { options, on }
    }

    /// Drops every connection, and takes no new one until `mend`.
    pub fn cut(&self) {
        self.on.send(false).unwrap();
    }

    pub fn mend(&self) {
        self.on.send(true).unwrap();
    }
}

#[cfg(windows)]
fn serve(_: &Path, generation: &str, line: String) {
    use tokio::io::AsyncWriteExt;
    use tokio::net::windows::named_pipe::ServerOptions;
    let name = format!(r"\\.\pipe\nova-{generation}");
    let mut listener = ServerOptions::new().create(&name).unwrap();
    tokio::spawn(async move {
        while listener.connect().await.is_ok() {
            let next = ServerOptions::new().create(&name).unwrap();
            let mut pipe = std::mem::replace(&mut listener, next);
            let line = line.clone();
            tokio::spawn(async move {
                let _ = pipe.write_all(line.as_bytes()).await;
                // Ends when the reader closes it: ending it here would throw away what is not read yet.
                let _ = tokio::io::AsyncReadExt::read_u8(&mut pipe).await;
            });
        }
    });
}

#[cfg(unix)]
fn serve(data: &Path, _: &str, line: String) {
    use tokio::io::AsyncWriteExt;
    let listener = tokio::net::UnixListener::bind(data.join("host.sock")).unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let _ = stream.write_all(line.as_bytes()).await;
        }
    });
}
