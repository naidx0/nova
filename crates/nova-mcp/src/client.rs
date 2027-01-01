//! Nova as the one who uses a server: a program that it starts, or an address that it calls. The words of the protocol
//! are at modelcontextprotocol.io, versions 2025-11-25 and, for programs, 2026-07-28.

mod slack;

use crate::{KNOWN, NEWEST, PROTOCOL};
use nova_agents::process::{Process, find};
use nova_model::servers::{Access, NO_PROGRAM, Patience, Reach, Ready, WANTS_KEY};
use reqwest::{StatusCode, header::CONTENT_TYPE};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufReader, Read},
    path::Path,
    pin::Pin,
    sync::{
        Arc, Mutex, Once, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::{Instant, sleep, timeout, timeout_at},
};

/// More than one page of tools is rare. A list without an end is not read to its end.
const PAGES: usize = 20;
/// Most of one answer.
const MOST: usize = 32 << 20;

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    /// Only a person can start a new sign-in.
    SignIn,
    /// The server says no. It is well.
    Says(String),
    /// It is gone, or says nothing: another one has to be started. Whether the call was done, nobody knows.
    Lost(String),
}

impl Fault {
    pub fn words(self) -> String {
        match self {
            Self::SignIn => "Sign in to use this service.".into(),
            Self::Says(words) | Self::Lost(words) => words,
        }
    }
}

impl From<String> for Fault {
    fn from(words: String) -> Self {
        Self::Says(words)
    }
}

type Answer = Result<Value, Fault>;

/// The engine trades a refused grant for a fresh one.
pub type Renew = Arc<dyn Fn(uuid::Uuid) -> Pin<Box<dyn Future<Output = Result<Access, String>> + Send>> + Send + Sync>;

/// The two ways to begin: the newest one, and that of all before.
const DISCOVER: &str = "server/discover";
const HELLO: &str = "initialize";

fn me() -> Value {
    json!({"name": "nova", "title": "Nova", "version": env!("CARGO_PKG_VERSION")})
}

pub(crate) fn hello() -> Value {
    json!({"protocolVersion": PROTOCOL, "capabilities": {"roots": {}}, "clientInfo": me()})
}

/// Whether this tool works in something that stays open between two calls: a page, or a sign-in. The newest version of MCP has no
/// word for that, so its name says it, and what it is for.
fn remembers(tool: &Value) -> bool {
    const OPEN: [&str; 7] = ["browser", "navigate", "tab", "tabs", "click", "session", "sessions"];
    let has = |words: &str, all: &[&str]| {
        let words = words.to_lowercase();
        words.split(|c: char| !c.is_alphanumeric()).any(|word| all.contains(&word))
    };
    let [name, about] = ["name", "description"].map(|it| tool[it].as_str().unwrap_or_default());
    has(name, &OPEN) || has(about, &["browser", "session"])
}

/// A tool that says nothing about changing things must wait for the person.
pub fn allowed(tool: &Value, reads: bool) -> bool {
    !reads || tool["annotations"]["readOnlyHint"] == true
}

/// A server that has said hello. Dropping it ends its program and everything that one started.
pub struct Client {
    to: To,
    next: AtomicU64,
    patience: Patience,
    // Hide every setting in complaints. In successful answers hide only private ones.
    values: Vec<(String, bool)>,
    ended: watch::Sender<bool>,
    /// It speaks the newest version, in which nothing said holds from one call to the next.
    newest: bool,
    /// How often a mailbox said by itself that something is new there. It closes when its program ends.
    news: watch::Receiver<u64>,
    /// Whole, as it told them.
    pub tools: Vec<Value>,
}

enum To {
    Program(mpsc::UnboundedSender<Told>),
    Address(Box<Address>),
}

enum Told {
    Ask { id: u64, line: Value, silent: Duration, back: oneshot::Sender<Answer> },
    Note(Value),
    End,
}

/// These launchers can fetch a package or image without printing anything.
fn downloads(command: &str, args: &[String]) -> bool {
    let file = command.rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
    let name = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".cmd")).unwrap_or(&file);
    matches!(
        (name, args.first().map(String::as_str)),
        ("npx" | "uvx" | "bunx", _) | ("pnpm", Some("dlx")) | ("pipx" | "docker", Some("run"))
    )
}

#[test]
fn only_installer_commands_get_longer_without_progress() {
    for (program, arg) in [
        ("npx", "-y"),
        ("/bin/uvx", "server"),
        (r"C:\bin\BUNX.EXE", "server"),
        ("pnpm.cmd", "dlx"),
        ("pipx", "run"),
        ("docker", "run"),
    ] {
        assert!(downloads(program, &[arg.into()]), "{program}");
    }
    for program in ["node", "pnpm", "pipx", "docker", "my-npx", "npx.py"] {
        assert!(!downloads(program, &["start".into()]), "{program}");
    }
}

impl Client {
    /// Starts it, says hello and asks for its tools.
    pub async fn open(ready: &Ready) -> Result<Self, String> {
        Self::opening(ready, None, None, None).await.map_err(Fault::words)
    }

    /// Allow up to five start intervals for installers or a program that keeps printing progress.
    ///
    /// `alone`: what `alone` said of this server before, if it ever spoke.
    pub async fn opening(
        ready: &Ready,
        old: Option<bool>,
        renew: Option<Renew>,
        on_loading: Option<Arc<dyn Fn(Duration) + Send + Sync>>,
    ) -> Result<Self, Fault> {
        let both = matches!(ready.reach, Reach::Program { .. }) && old != Some(true);
        match Self::begin(ready, renew.clone(), on_loading.clone(), both).await {
            // Some old ones end when their first word is another than hello. That one gets the hello alone, also where a newer
            // one was before.
            Err(Fault::Lost(_)) if both => Self::begin(ready, renew, on_loading, false).await,
            came => came,
        }
    }

    /// `both`: it is asked in both ways at once which version it speaks.
    async fn begin(
        ready: &Ready,
        renew: Option<Renew>,
        on_loading: Option<Arc<dyn Fn(Duration) + Send + Sync>>,
        both: bool,
    ) -> Result<Self, Fault> {
        let start = Duration::from_millis(ready.patience.start);
        let cap = start * 5;
        let mut said = None;
        let mut loaded = false;
        let (new, news) = watch::channel(0);
        let to = match &ready.reach {
            Reach::Program { command, args } => {
                let program = find(Path::new(command)).ok_or(NO_PROGRAM.join(command))?;
                let process = Process::start(&program, args, Path::new(&ready.folder), &ready.with);
                let process = process.map_err(|e| format!("{command} could not be started: {e}"))?;
                loaded = downloads(command, args);
                if !loaded {
                    said = Some(process.said.clone());
                }
                let (tell, told) = mpsc::unbounded_channel();
                tokio::spawn(work(process, told, ready.folder.clone(), new));
                To::Program(tell)
            }
            Reach::Address(url) => To::Address(Box::new(Address::new(url, ready, renew)?)),
        };
        let patience = ready.patience;
        let private = ready.secrets.iter().map(|s| (s.clone(), true));
        let settings = ready.with.iter().filter(|(_, s)| !ready.secrets.contains(s)).map(|(_, s)| (s.clone(), false));
        // One as short as "1" is no key, and it stands everywhere.
        let mut values: Vec<_> = private.chain(settings).filter(|(s, _)| s.len() > 3).collect();
        values.sort_by_key(|(s, _)| std::cmp::Reverse(s.len()));
        let ended = watch::Sender::new(false);
        let mut me = Self { to, next: AtomicU64::new(1), patience, values, ended, news, newest: false, tools: vec![] };
        let began = Instant::now();
        let mut deadline = began + if loaded { cap } else { start };
        let mut last_told = began;
        if loaded && let Some(tell) = &on_loading {
            tell(cap);
        }
        let tools = {
            let hello = me.hello(cap, both);
            tokio::pin!(hello);
            loop {
                tokio::select! {
                    came = &mut hello => break came?,
                    changed = async {
                        match &mut said {
                            Some(rx) => rx.changed().await,
                            None => std::future::pending().await,
                        }
                    } => {
                        if changed.is_err() {
                            said = None;
                            continue;
                        }
                        let now = Instant::now();
                        deadline = (now + start).min(began + cap);
                        if !loaded || now.saturating_duration_since(last_told) >= start / 4 {
                            loaded = true;
                            last_told = now;
                            if let Some(tell) = &on_loading {
                                tell(deadline.saturating_duration_since(now));
                            }
                        }
                    }
                    () = tokio::time::sleep_until(deadline) => {
                        return Err(Fault::Says(if loaded && deadline >= began + cap {
                            format!("It was still loading after {}.", span(cap))
                        } else {
                            format!("It did not answer within {}.", span(start))
                        }));
                    }
                }
            }
        };
        me.tools = tools;
        Ok(me)
    }

    async fn hello(&mut self, silent: Duration, both: bool) -> Result<Vec<Value>, Fault> {
        let old = self.ask_with(HELLO, hello(), silent);
        let said = if both {
            // `server/discover` goes out first, and that is not to be turned round: those that speak both go by the first word
            // they hear, and after a hello all of them are old. The first yes counts, so nobody waits for one that says
            // nothing to what it does not know.
            let new = self.ask_with(DISCOVER, json!({}), silent);
            let knows = |came: Answer| {
                let all = came.ok()?;
                all["supportedVersions"].as_array()?.iter().any(|it| it == NEWEST).then_some(())
            };
            tokio::pin!(old, new);
            tokio::select! {
                biased;
                came = &mut new => match knows(came) {
                    Some(()) => None,
                    None => Some(old.await?),
                },
                came = &mut old => match came {
                    Ok(said) => Some(said),
                    Err(why) => match knows(new.await) {
                        Some(()) => None,
                        None => return Err(why),
                    },
                },
            }
        } else {
            Some(old.await?)
        };
        let Some(said) = said else {
            self.newest = true;
            return self.list(silent).await;
        };
        let version = said["protocolVersion"].as_str().unwrap_or_default();
        if !KNOWN.contains(&version) {
            return Err(Fault::Says("It speaks a version of MCP that Nova does not know.".into()));
        }
        if let To::Address(address) = &mut self.to {
            address.version = version.into();
        }
        self.note("notifications/initialized", json!({})).await;
        self.list(silent).await
    }

    async fn list(&self, silent: Duration) -> Result<Vec<Value>, Fault> {
        let (mut all, mut from) = (vec![], json!({}));
        for _ in 0..PAGES {
            let mut said = self.ask_with("tools/list", from, silent).await?;
            let tools = said.get_mut("tools").and_then(Value::as_array_mut);
            all.extend(tools.map(std::mem::take).into_iter().flatten());
            match said["nextCursor"].as_str() {
                Some(next) => from = json!({"cursor": next}),
                None => break,
            }
        }
        all.retain(|tool| tool["name"].is_string());
        Ok(all)
    }

    /// One use of a tool. Given up when the future is dropped, and then the server is told.
    pub async fn call(&self, name: &str, given: &Value) -> Answer {
        self.ask("tools/call", json!({"name": name, "arguments": given})).await
    }

    async fn ask(&self, method: &str, params: Value) -> Answer {
        self.ask_with(method, params, Duration::from_millis(self.patience.silent)).await
    }

    async fn ask_with(&self, method: &str, params: Value, silent: Duration) -> Answer {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        // With it a server can say that it is still at it.
        line["params"]["_meta"] = json!({"progressToken": id});
        if self.newest || method == DISCOVER {
            // Nothing holds from one line to the next, so each says it all.
            for (name, value) in
                [("protocolVersion", NEWEST.into()), ("clientInfo", me()), ("clientCapabilities", json!({}))]
            {
                line["params"]["_meta"][format!("io.modelcontextprotocol/{name}")] = value;
            }
        }
        let mut ended = self.ended.subscribe();
        let answer = tokio::select! {
            answer = self.answer(id, line, silent) => answer,
            _ = ended.wait_for(|ended| *ended) => Err(Fault::Lost("It was switched off.".into())),
        };
        let mut answer = answer.map_err(|fault| match fault {
            Fault::SignIn => Fault::SignIn,
            Fault::Says(words) => Fault::Says(self.hide(words)),
            Fault::Lost(words) => Fault::Lost(self.hide(words)),
        })?;
        if self.newest && !matches!(answer["resultType"].as_str(), None | Some("complete")) {
            return Err(Fault::Says("It asks for something that Nova does not give.".into()));
        }
        // The protocol version and next page cursor stay between us and the service.
        let error = answer["isError"] == true;
        let shown = match method {
            "tools/list" => answer.get_mut("tools"),
            "tools/call" => Some(&mut answer),
            _ => None,
        };
        if let Some(shown) = shown {
            for (value, private) in &self.values {
                if *private || error {
                    redact(shown, value);
                }
            }
        }
        Ok(answer)
    }

    /// It knows only the versions before the newest one.
    pub fn old(&self) -> bool {
        !self.newest
    }

    /// Whether it may keep something from one call to the next, so that no other session may use it.
    pub fn alone(&self) -> bool {
        self.old() || self.tools.iter().any(remembers)
    }

    /// Goes up when a mailbox says that something is new there, and closes when its program ends.
    pub fn news(&self) -> watch::Receiver<u64> {
        self.news.clone()
    }

    /// For good, also for those who wait for an answer.
    pub fn end(&self) {
        self.ended.send_replace(true);
        if let To::Program(tell) = &self.to {
            _ = tell.send(Told::End);
        }
    }

    async fn answer(&self, id: u64, line: Value, silent: Duration) -> Answer {
        match &self.to {
            To::Program(tell) => {
                let (back, answer) = oneshot::channel();
                // When nobody takes it, `answer` ends at once.
                _ = tell.send(Told::Ask { id, line, silent, back });
                answer.await.unwrap_or_else(|_| Err(Fault::Lost("It has ended.".into())))
            }
            To::Address(address) if address.slack.is_some() => address.slack(&line, silent).await,
            To::Address(address) => address.ask(id, &line, silent).await,
        }
    }

    /// What it complains about can hold a key.
    fn hide(&self, words: String) -> String {
        self.values.iter().fold(words, |words, (value, _)| words.replace(value.as_str(), "..."))
    }

    async fn note(&self, method: &str, params: Value) {
        let line = json!({"jsonrpc": "2.0", "method": method, "params": params});
        match &self.to {
            To::Program(tell) => _ = tell.send(Told::Note(line)),
            To::Address(address) if address.slack.is_some() => {}
            To::Address(address) => _ = address.post(&line).await,
        }
    }
}

fn span(time: Duration) -> String {
    match time.as_secs() {
        0 | 1 => "a second".into(),
        secs @ 2..120 => format!("{secs} seconds"),
        secs => format!("{} minutes", secs / 60),
    }
}

fn silent(time: Duration) -> Fault {
    Fault::Lost(format!("It said nothing for {}.", span(time)))
}

/// What an answer holds.
fn read(mut line: Value) -> Answer {
    if let Some(error) = line.get("error") {
        let words = error["message"].as_str().filter(|words| !words.is_empty());
        return Err(Fault::Says(words.unwrap_or("The server says that this went wrong.").into()));
    }
    // Not every address that answers is a server, so this may be a list or a word.
    Ok(line.get_mut("result").map(Value::take).unwrap_or_default())
}

/// What a server asks of us, and our answer. Nothing for its news.
fn asked(line: &Value, folder: &str) -> Option<Value> {
    let (id, method) = (line.get("id").filter(|id| !id.is_null())?, line["method"].as_str()?);
    let mut answer = json!({"jsonrpc": "2.0", "id": id});
    match method {
        "ping" => answer["result"] = json!({}),
        "roots/list" => {
            let path = folder.replace('\\', "/");
            let uri = format!("file://{}{}", if path.starts_with('/') { "" } else { "/" }, path.replace(' ', "%20"));
            answer["result"] = json!({"roots": [{"uri": uri}]});
        }
        _ => answer["error"] = json!({"code": -32601, "message": "Nova does not do this."}),
    }
    Some(answer)
}

struct Waits {
    back: oneshot::Sender<Answer>,
    silent: Duration,
    until: Instant,
    /// Which version it speaks was asked in both ways, and one answer is enough. That is never called off.
    begins: bool,
}

/// Carries lines to one program and back until it ends or nobody wants it any more.
async fn work(mut process: Process, mut told: mpsc::UnboundedReceiver<Told>, folder: String, news: watch::Sender<u64>) {
    let mut open: HashMap<u64, Waits> = HashMap::new();
    let mut look = tokio::time::interval(Duration::from_millis(100));
    loop {
        tokio::select! {
            it = told.recv() => match it {
                Some(Told::Ask { id, line, silent, back }) => {
                    process.write(&line);
                    let begins = line["method"] == HELLO || line["method"] == DISCOVER;
                    open.insert(id, Waits { back, silent, until: Instant::now() + silent, begins });
                }
                Some(Told::Note(line)) => process.write(&line),
                Some(Told::End) | None => return,
            },
            line = process.lines.recv() => {
                let Some(line) = line else { break };
                if let Some(answer) = asked(&line, &folder) {
                    process.write(&answer);
                } else if let Some(waits) = line["id"].as_u64().and_then(|id| open.remove(&id)) {
                    _ = waits.back.send(read(line));
                } else if let Some(waits) = line["params"]["progressToken"].as_u64().and_then(|id| open.get_mut(&id)) {
                    waits.until = Instant::now() + waits.silent;
                } else if line["method"] == crate::mailbox::CHANGED {
                    news.send_modify(|n| *n += 1);
                }
            },
            _ = look.tick(), if !open.is_empty() => {
                let over = |waits: &Waits| waits.back.is_closed() || waits.until <= Instant::now();
                let ids: Vec<u64> = open.iter().filter(|(_, waits)| over(waits)).map(|(id, _)| *id).collect();
                for (id, waits) in ids.into_iter().filter_map(|id| Some((id, open.remove(&id)?))) {
                    if !waits.begins {
                        let why = json!({"requestId": id});
                        process.write(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": why}));
                    }
                    _ = waits.back.send(Err(silent(waits.silent)));
                }
            }
        }
    }
    drop(news);
    let words = format!("It ended by itself{}.", process.last_words().await.trim_end_matches('.'));
    for (_, waits) in open {
        _ = waits.back.send(Err(Fault::Lost(words.clone())));
    }
    // Who asks now hears the same.
    while let Some(it) = told.recv().await {
        match it {
            Told::Ask { back, .. } => _ = back.send(Err(Fault::Lost(words.clone()))),
            Told::Note(_) => {}
            Told::End => return,
        }
    }
}

/// "Streamable HTTP": each message is a POST, and the answer is one JSON or a stream of events that ends with it.
struct Address {
    http: reqwest::Client,
    url: String,
    head: Vec<(String, String)>,
    pasted: bool,
    access: Mutex<Option<Access>>,
    renew: Option<Renew>,
    version: String,
    session: Mutex<Option<String>>,
    folder: String,
    /// It is Slack, and what Nova knows of it.
    slack: Option<slack::Known>,
}

const CANNOT_REACH: &str = "Can't reach this address. Check your internet connection.";

/// Its errors would name the address, and that can hold a key.
fn plain(error: &reqwest::Error) -> String {
    let words = if error.is_connect() { CANNOT_REACH } else { "The line broke off." };
    words.into()
}

/// Whether this Nova only pretends. Then it reaches nobody, whatever is pressed in it by itself.
static PRETENDS: AtomicBool = AtomicBool::new(false);

pub fn pretends() {
    PRETENDS.store(true, Ordering::Relaxed);
}

/// `host`: without its port.
pub fn reaches(host: &str) -> Result<(), &'static str> {
    let far = PRETENDS.load(Ordering::Relaxed) && !crate::mailbox::own(host);
    if far { Err("With --pretend Nova reaches only this computer.") } else { Ok(()) }
}

/// For what lies at `url`: the same TLS provider and no redirects for a public repository or a service.
pub fn http(url: &str) -> Result<reqwest::ClientBuilder, &'static str> {
    reaches(reqwest::Url::parse(url).ok().as_ref().and_then(|it| it.host_str()).unwrap_or_default())?;
    static ONCE: Once = Once::new();
    #[allow(deprecated, reason = "what follows it needs a C compiler and cmake, and iroh uses this one, too")]
    // Fails only when somebody was there first.
    ONCE.call_once(|| _ = rustls::crypto::ring::default_provider().install_default());
    // A key goes only where the person sent it.
    Ok(reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()))
}

/// Sends it. Where no line came to be, nothing was sent, so it can be tried again: a network that has just woken up, or a
/// port of this computer that Windows gives out twice.
pub(crate) async fn sent(call: reqwest::RequestBuilder) -> reqwest::Result<reqwest::Response> {
    for wait in [100, 400] {
        let Some(call) = call.try_clone() else { break };
        match call.send().await {
            Err(why) if why.is_connect() && !why.is_timeout() => sleep(Duration::from_millis(wait)).await,
            came => return came,
        }
    }
    call.send().await
}

/// What came, unzipped if it came zipped, and then no more than `most` of it.
pub fn unzipped(said: &[u8], most: u64) -> Box<dyn Read + '_> {
    if said.starts_with(&[0x1f, 0x8b]) {
        Box::new(BufReader::new(flate2::read::GzDecoder::new(said).take(most)))
    } else {
        Box::new(said)
    }
}

pub(crate) fn request(http: &reqwest::Client, url: &str, version: &str) -> reqwest::RequestBuilder {
    http.post(url)
        .header(CONTENT_TYPE, "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("MCP-Protocol-Version", version)
}

impl Address {
    fn new(url: &str, ready: &Ready, renew: Option<Renew>) -> Result<Self, String> {
        let http = http(url)?
            .connect_timeout(Duration::from_millis(ready.patience.start))
            .build()
            .map_err(|_| "Nova cannot call addresses here.")?;
        let (head, folder) = (ready.with.clone(), ready.folder.clone());
        let pasted = !head.is_empty() || !ready.secrets.is_empty();
        let access = Mutex::new(ready.access.clone());
        Ok(Self {
            http,
            url: url.into(),
            head,
            pasted,
            access,
            renew,
            version: PROTOCOL.into(),
            session: Mutex::default(),
            folder,
            slack: slack::is(url).then(Default::default),
        })
    }

    fn session(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn access(&self) -> std::sync::MutexGuard<'_, Option<Access>> {
        self.access.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, line: &Value, access: Option<&Access>) -> reqwest::RequestBuilder {
        let mut call = request(&self.http, &self.url, &self.version);
        if let Some(access) = access {
            call = call.bearer_auth(&access.bearer);
        }
        for (name, value) in &self.head {
            call = call.header(name, value);
        }
        if let Some(session) = self.session().as_ref() {
            call = call.header("Mcp-Session-Id", session);
        }
        call.body(line.to_string())
    }

    async fn post(&self, line: &Value) -> Result<(reqwest::Response, Option<Access>), Fault> {
        let mut access = self.access().clone();
        let lost = |e| Fault::Lost(plain(&e));
        let mut came = sent(self.send(line, access.as_ref())).await.map_err(lost)?;
        // Only an explicit refusal says we can send the very same call again.
        if came.status() == StatusCode::UNAUTHORIZED
            && let (Some(old), Some(renew)) = (access.as_ref(), &self.renew)
        {
            access = self.renewed(old, renew).await?;
            came = sent(self.send(line, access.as_ref())).await.map_err(lost)?;
        }
        if came.status().is_success()
            && let Some(session) = came.headers().get("Mcp-Session-Id").and_then(|id| id.to_str().ok())
        {
            *self.session() = Some(session.into());
        }
        let words = match came.status() {
            status if status.is_success() => return Ok((came, access)),
            StatusCode::UNAUTHORIZED if !self.pasted && crate::sign_in::offered(&came) => return Err(Fault::SignIn),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => WANTS_KEY.into(),
            StatusCode::NOT_FOUND if self.session().is_some() => {
                return Err(Fault::Lost("It forgot this talk.".into()));
            }
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => "There is no MCP server at this address.".into(),
            StatusCode::TOO_MANY_REQUESTS => "It was asked too often. Try again later.".into(),
            status if status.is_redirection() => {
                "This address sends us elsewhere. Use the one that it leads to.".into()
            }
            status => format!("The address answers with the error {}.", status.as_u16()),
        };
        Err(Fault::Says(words))
    }

    /// The next one after this. Somebody else may have asked for it at the same moment.
    async fn renewed(&self, old: &Access, renew: &Renew) -> Result<Option<Access>, Fault> {
        let fresh = renew(old.grant).await?;
        let mut current = self.access();
        if current.as_ref().is_some_and(|it| it.grant == old.grant) {
            *current = Some(fresh);
        }
        Ok(current.clone())
    }

    async fn ask(&self, id: u64, line: &Value, silence: Duration) -> Answer {
        let mut gives_up = GivesUp(Some((self, id)));
        let answer = self.hear(id, line, silence).await;
        gives_up.0 = None;
        answer
    }

    async fn hear(&self, id: u64, line: &Value, silence: Duration) -> Answer {
        let (mut came, access) = timeout(silence, self.post(line)).await.map_err(|_| silent(silence))??;
        let read = |mut line: Value| {
            if let Some(access) = &access {
                redact(&mut line, &access.bearer);
            }
            read(line)
        };
        let kind = came.headers().get(CONTENT_TYPE).and_then(|kind| kind.to_str().ok()).unwrap_or_default();
        let events = kind.starts_with("text/event-stream");
        let (mut text, mut done) = (Vec::new(), 0);
        let mut until = Instant::now() + silence;
        loop {
            let more = timeout_at(until, came.chunk()).await.map_err(|_| silent(silence))?;
            let Some(more) = more.map_err(|e| Fault::Lost(plain(&e)))? else { break };
            text.extend_from_slice(&more);
            if text.len() > MOST {
                return Err(Fault::Says("The answer was too long.".into()));
            }
            while events && let Some((event, end)) = event(&text[done..]) {
                done += end;
                let Some(line) = event else { continue };
                if let Some(answer) = asked(&line, &self.folder) {
                    _ = self.post(&answer).await;
                } else if line["id"] == id {
                    return read(line);
                }
                until = Instant::now() + silence;
            }
            text.drain(..std::mem::take(&mut done));
        }
        let line = if events { None } else { serde_json::from_slice(&text).ok() };
        line.map_or_else(|| Err(Fault::Lost("It gave no answer.".into())), read)
    }
}

/// Tells the address that nobody waits any more.
struct GivesUp<'a>(Option<(&'a Address, u64)>);

impl Drop for GivesUp<'_> {
    fn drop(&mut self) {
        let Some((address, id)) = self.0.take() else { return };
        let line = json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id}});
        let call = address.send(&line, address.access().as_ref());
        if let Ok(now) = tokio::runtime::Handle::try_current() {
            now.spawn(call.timeout(Duration::from_secs(5)).send());
        }
    }
}

/// A service may echo a private value in its tool list or even in a successful answer.
fn redact(value: &mut Value, secret: &str) {
    match value {
        Value::String(text) if text.contains(secret) => *text = text.replace(secret, "..."),
        Value::Array(items) => items.iter_mut().for_each(|item| redact(item, secret)),
        Value::Object(fields) => fields.retain(|key, value| {
            redact(value, secret);
            !key.contains(secret)
        }),
        _ => {}
    }
}

/// The first whole event in there, when it holds a message, and where it ends.
fn event(text: &[u8]) -> Option<(Option<Value>, usize)> {
    let ends = |mark: &[u8]| text.windows(mark.len()).position(|part| part == mark).map(|at| at + mark.len());
    let end = [ends(b"\n\n"), ends(b"\r\n\r\n")].into_iter().flatten().min()?;
    let words = String::from_utf8_lossy(&text[..end]);
    let data =
        words.lines().filter_map(|line| line.strip_prefix("data:")).map(|part| part.strip_prefix(' ').unwrap_or(part));
    Some((serde_json::from_str(&data.collect::<Vec<_>>().join("\n")).ok(), end))
}

#[test]
fn what_came_zipped_is_read_so_far_and_no_further() -> std::io::Result<()> {
    let (mut zipped, mut came) = (vec![], vec![]);
    flate2::read::GzEncoder::new(&[b'.'; 5000][..], flate2::Compression::fast()).read_to_end(&mut zipped)?;
    unzipped(&zipped, 9).read_to_end(&mut came)?;
    assert_eq!(came, b".........");
    Ok(())
}

#[test]
fn an_event_is_read_when_it_is_whole() {
    assert_eq!(event(b"data: {\"id\":"), None);
    let two = b": hi\n\nid: 4\r\ndata: {\"id\":\ndata:  1}\r\n\r\ndata";
    assert_eq!(event(two), Some((None, 6)));
    let Some((Some(line), end)) = event(&two[6..]) else { panic!("nothing") };
    assert_eq!((line["id"].as_u64(), &two[6 + end..]), (Some(1), &b"data"[..]));
}

#[cfg(test)]
fn garden(addr: std::net::SocketAddr, pasted: bool) -> Ready {
    Ready {
        name: "garden".into(),
        reach: Reach::Address(format!("http://{addr}/mcp")),
        with: if pasted { vec![("Authorization".into(), "Bearer".into())] } else { vec![] },
        access: None,
        secrets: vec![],
        folder: String::new(),
        tools: vec![],
        reads: false,
        patience: Patience { start: 3000, silent: 3000 },
    }
}

/// Reading some of these broke the task that tries a server, and it tried it again at once, for ever.
#[tokio::test]
async fn an_address_that_is_no_server_is_told_by_any_answer() {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    for said in ["[]", "\"All is well\"", "7", "null", "{}", "<html></html>"] {
        let Ok(at) = TcpListener::bind("127.0.0.1:0").await else { panic!("no loopback port") };
        let Ok(addr) = at.local_addr() else { panic!("no address") };
        let ready = garden(addr, false);
        let reply = async {
            let Ok((mut stream, _)) = at.accept().await else { panic!("no request") };
            _ = stream.read(&mut [0; 4096]).await;
            let head = format!("Content-Type: application/json\r\nContent-Length: {}", said.len());
            _ = stream.write_all(format!("HTTP/1.1 200 Here\r\n{head}\r\n\r\n{said}").as_bytes()).await;
        };
        let (opened, ()) = tokio::join!(Client::open(&ready), reply);
        assert!(opened.is_err(), "{said}");
    }
}

#[tokio::test]
async fn only_a_challenge_without_a_pasted_key_offers_browser_sign_in() {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    for (status, scheme, pasted, signs_in) in [
        (401, "Bearer", false, true),
        (401, "Bearer", true, false),
        (403, "Bearer", false, false),
        (401, "Basic", false, false),
    ] {
        let Ok(at) = TcpListener::bind("127.0.0.1:0").await else { panic!("no loopback port") };
        let Ok(addr) = at.local_addr() else { panic!("no address") };
        let ready = garden(addr, pasted);
        let reply = async {
            let Ok((mut stream, _)) = at.accept().await else { panic!("no request") };
            _ = stream.read(&mut [0; 4096]).await;
            let header = format!("WWW-Authenticate: {scheme} resource_metadata=\"http://{addr}/meta\"");
            let response = format!("HTTP/1.1 {status} No\r\n{header}\r\nContent-Length: 0\r\n\r\n");
            _ = stream.write_all(response.as_bytes()).await;
        };
        let (opened, ()) = tokio::join!(Client::open(&ready), reply);
        let Err(words) = opened else { panic!("accepted") };
        assert_eq!(
            words,
            if signs_in { "Sign in to use this service." } else { "It wants a key, or does not take this one." }
        );
    }
}

/// Fails to know the name so many times.
#[cfg(test)]
struct Sleepy(std::sync::atomic::AtomicUsize, std::net::SocketAddr);

#[cfg(test)]
impl reqwest::dns::Resolve for Sleepy {
    fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
        use std::sync::atomic::Ordering::SeqCst;
        let awake = self.0.try_update(SeqCst, SeqCst, |left| left.checked_sub(1)).is_err();
        let at = self.1;
        Box::pin(async move {
            if awake { Ok(Box::new(std::iter::once(at)) as reqwest::dns::Addrs) } else { Err("no network yet".into()) }
        })
    }
}

#[tokio::test]
async fn what_never_left_is_sent_again_and_what_left_is_not() -> Result<(), Box<dyn std::error::Error>> {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    let at = TcpListener::bind("127.0.0.1:0").await?;
    let addr = at.local_addr()?;
    let call = |fails: usize| {
        let Ok(http) = http("http://garden.example") else { panic!("refused") };
        let http = http.no_proxy().dns_resolver(Arc::new(Sleepy(fails.into(), addr))).build()?;
        reqwest::Result::Ok(http.post(format!("http://garden.example:{}/", addr.port())).body("seeds"))
    };
    let answers = async |says: &[u8]| {
        // Other programs of this computer knock at any port: only the one that posts here is answered.
        loop {
            let (mut stream, _) = at.accept().await?;
            let mut head = [0; 4];
            let read = timeout(Duration::from_millis(300), stream.read_exact(&mut head)).await;
            if matches!(read, Ok(Ok(_))) && &head == b"POST" {
                _ = stream.read(&mut [0; 4096]).await?;
                break stream.write_all(says).await;
            }
        }
    };
    let mut stranger = tokio::net::TcpStream::connect(addr).await?;
    stranger.write_all(b"GET / HTTP/1.1\r\n\r\n").await?;
    let (came, _) = tokio::join!(sent(call(2)?), answers(b"HTTP/1.1 204 Here\r\nConnection: close\r\n\r\n"));
    assert_eq!(came?.status(), StatusCode::NO_CONTENT, "the network came back");
    assert!(sent(call(9)?).await.is_err_and(|why| why.is_connect()), "it does not try for ever");

    let (broke, _) = tokio::join!(sent(call(0)?), answers(b""));
    assert!(broke.is_err_and(|why| !why.is_connect()));
    assert!(timeout(Duration::from_millis(700), answers(b"")).await.is_err(), "it may have arrived, so not twice");
    Ok(())
}
