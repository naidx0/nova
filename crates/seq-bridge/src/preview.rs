//! The Browser tool's build preview. The project's dev server, which the person runs and stops from the Browser tab, and
//! the link through which an agent may inspect the preview tab while the person allows it.
use seq_shell::{e, Api, Events, R};
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

/// How a project's dev server starts: the package manager, the `package.json` script, the framework it names, and a
/// fixed address when `.nova/preview.json` gives one.
#[derive(Debug, Clone, PartialEq)]
pub struct DevServer {
    pub manager: &'static str,
    pub script: Option<String>,
    pub framework: Option<&'static str>,
    pub url: Option<String>,
}

impl DevServer {
    fn json(&self) -> Value {
        json!({"manager":self.manager,"script":self.script,"framework":self.framework,"url":self.url})
    }
}

/// The scripts that serve a project while it is built, first found wins.
const SCRIPTS: [&str; 3] = ["dev", "preview", "start"];

/// A script name the shell reads as one plain word.
pub(crate) fn plain(name: &str) -> bool {
    // A leading dash would read as an option to npm, make or just, not as the name.
    !name.is_empty()
        && !name.starts_with('-')
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":_.-".contains(&b))
}

pub(crate) fn read_json(path: &Path) -> Value {
    match sequence_core::fsx::read_capped(path, 1 << 20) {
        sequence_core::fsx::Capped::Bytes(bytes) => {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        }
        _ => Value::Null,
    }
}

/// The dev server in `root`, if it has one. `.nova/preview.json` may name the script (one the project has) and the
/// address (a loopback one); anything else in it is ignored.
pub fn detect(root: &Path) -> Option<DevServer> {
    let package = read_json(&root.join("package.json"));
    let scripts = package["scripts"].as_object();
    let config = read_json(&root.join(".nova").join("preview.json"));
    let has = |name: &&str| {
        plain(name) && scripts.is_some_and(|s| s.get(*name).is_some_and(Value::is_string))
    };
    let script = config["script"]
        .as_str()
        .filter(has)
        .or_else(|| SCRIPTS.into_iter().find(has))
        .map(str::to_owned);
    let url = config["url"]
        .as_str()
        .filter(|u| loopback(u))
        .map(str::to_owned);
    if script.is_none() && url.is_none() {
        return None;
    }
    let command = script
        .as_deref()
        .and_then(|s| scripts?.get(s)?.as_str())
        .unwrap_or_default();
    let framework = [("astro", "Astro"), ("next", "Next.js"), ("vite", "Vite")]
        .into_iter()
        .find(|(word, _)| {
            command
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                .any(|w| w == *word)
        })
        .map(|(_, name)| name);
    Some(DevServer {
        manager: manager(root),
        script,
        framework,
        url,
    })
}

/// The package manager a JavaScript project in `root` uses, by its lockfile: `pnpm`, `yarn` or `bun`, else `npm`.
pub(crate) fn manager(root: &Path) -> &'static str {
    [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lock", "bun"),
        ("bun.lockb", "bun"),
    ]
    .into_iter()
    .find(|(lock, _)| root.join(lock).is_file())
    .map_or("npm", |(_, manager)| manager)
}

/// Whether `url` is an http(s) page on this computer's loopback address: `localhost`, `127.0.0.0/8` or `[::1]`, with no
/// user part that could hide another host.
pub fn loopback(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return false;
    }
    let (host, port) = match authority.strip_prefix('[') {
        Some(v6) => match v6.split_once(']') {
            Some((host, "")) => (host, None),
            Some((host, after)) => match after.strip_prefix(':') {
                Some(port) => (host, Some(port)),
                None => return false,
            },
            None => return false,
        },
        None => match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        },
    };
    let port_ok =
        port.is_none_or(|p| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()));
    port_ok
        && (host == "localhost"
            || host == "::1"
            || host
                .parse::<std::net::Ipv4Addr>()
                .is_ok_and(|a| a.is_loopback()))
}

/// `text` with its terminal colour and cursor codes taken out.
pub(crate) fn uncolored(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            plain.push(c);
            continue;
        }
        if chars.next() == Some('[') {
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        }
    }
    plain
}

/// The first loopback address a line of dev-server output prints, colour codes taken out. A server listening on every
/// interface (`0.0.0.0`, `[::]`) is opened at `localhost`.
pub fn url_in(line: &str) -> Option<String> {
    let plain = uncolored(line);
    plain
        .match_indices("http")
        .filter_map(|(at, _)| {
            let word = plain[at..].split(char::is_whitespace).next()?;
            let word = word.trim_end_matches([',', '.', ';', ')', '\'', '"']);
            let url = word.replacen("://0.0.0.0", "://localhost", 1).replacen(
                "://[::]",
                "://localhost",
                1,
            );
            loopback(&url).then_some(url)
        })
        .next()
}

/// A command line of the project's own, run by the system shell in its folder with no console window, its input empty
/// and its output piped. On Windows it runs in its own kill-on-close job and on Unix it leads its own process group,
/// so dropping it ends everything it started. The dev server and the project's actions both start this way.
pub(crate) struct Contained {
    pub child: Child,
    /// Closed last: whatever the line started, its own children included, ends here.
    #[cfg(windows)]
    _job: crate::terminal::job::Job,
}

impl Drop for Contained {
    fn drop(&mut self) {
        // Unix: the line leads its own process group, so whatever it started ends with it.
        #[cfg(unix)]
        if let Ok(group) = i32::try_from(self.child.id()) {
            // SAFETY: a signal to the process group this command leads.
            unsafe {
                libc::killpg(group, libc::SIGKILL);
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Start `line` in `root` through the system shell (`cmd /d /s /c` on Windows, `sh -c` on Unix) with `env` set. The
/// line is the project's own command, passed whole: nothing a person or an agent names is spliced into it.
pub(crate) fn contained(root: &Path, line: &str, env: &[(&str, &str)]) -> R<Contained> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new(std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into()));
        c.args(["/d", "/s", "/c"]);
        // `/s` takes the line between the first and last quote as it is, its own quotes included.
        c.raw_arg(format!("\"{line}\""));
        c
    };
    #[cfg(unix)]
    let mut cmd = {
        use std::os::unix::process::CommandExt;
        let mut c = Command::new("/bin/sh");
        c.args(["-c", line]);
        c.process_group(0);
        c
    };
    cmd.current_dir(root)
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    sequence_core::process::hide_console(&mut cmd);
    let child = cmd
        .spawn()
        .map_err(|err| format!("Could not start {line}: {err}"))?;
    #[cfg(windows)]
    let job = {
        use std::os::windows::io::AsRawHandle;
        match crate::terminal::job::Job::holding(child.as_raw_handle()) {
            Ok(job) => job,
            Err(_) => {
                let mut child = child;
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{line} could not be contained"));
            }
        }
    };
    Ok(Contained {
        child,
        #[cfg(windows)]
        _job: job,
    })
}

/// The dev server the person started: one at a time, ended when they stop it, start another or the bridge ends.
struct Server {
    process: Contained,
    generation: u64,
    script: String,
    url: Arc<Mutex<Option<String>>>,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn server_status() -> Value {
    let Ok(server) = SERVER.lock() else {
        return Value::Null;
    };
    server.as_ref().map_or(
        Value::Null,
        |s| json!({"script":s.script,"url":s.url.lock().ok().and_then(|u| u.clone())}),
    )
}

/// Stop the dev server, if one runs.
fn stop() -> bool {
    let server = SERVER.lock().ok().and_then(|mut s| s.take());
    server.is_some()
}

/// Ends the dev server when the bridge ends, however it ends.
pub struct Teardown;

impl Drop for Teardown {
    fn drop(&mut self) {
        stop();
    }
}

/// The last lines a server printed, for when it ends on its own.
type Tail = Arc<Mutex<VecDeque<String>>>;

/// Start `dev` in `root`, ending the one before. Its output is read to the end; once it prints a loopback address it is
/// `preview.server` `ready` at that address (or at the project's own, when `.nova/preview.json` gives one), and its own
/// ending is `exited` with its last lines.
fn start(root: &Path, dev: &DevServer, events: Arc<dyn Events>) -> R<Value> {
    let Some(script) = dev.script.clone() else {
        return Ok(json!({"script":null,"url":dev.url}));
    };
    stop();
    // `script` is a plain word the project has (`detect`), so the line is the manager's own `run` of it.
    let mut process = contained(
        root,
        &format!("{} run {script}", dev.manager),
        &[("BROWSER", "none"), ("FORCE_COLOR", "0")],
    )?;
    let child = &mut process.child;
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let url = Arc::new(Mutex::new(None));
    let tail: Tail = Arc::default();
    let open = Arc::new(AtomicUsize::new(2));
    let pipes: [Option<Box<dyn Read + Send>>; 2] = [
        child.stdout.take().map(|p| Box::new(p) as _),
        child.stderr.take().map(|p| Box::new(p) as _),
    ];
    for pipe in pipes {
        let (events, url, tail, open) = (events.clone(), url.clone(), tail.clone(), open.clone());
        let fixed = dev.url.clone();
        let read = move || {
            if let Some(pipe) = pipe {
                pump(pipe, generation, fixed, &*events, &url, &tail);
            }
            if open.fetch_sub(1, Ordering::SeqCst) == 1 {
                ended(generation, &*events, &tail);
            }
        };
        if let Err(err) = std::thread::Builder::new().spawn(read) {
            return Err(e(err));
        }
    }
    *SERVER.lock().map_err(e)? = Some(Server {
        process,
        generation,
        script: script.clone(),
        url,
    });
    Ok(json!({"script":script,"url":dev.url,"generation":generation}))
}

pub fn stop_generation(generation: u64, events: &dyn Events) {
    let gone = SERVER
        .lock()
        .ok()
        .and_then(|mut s| s.take_if(|v| v.generation == generation));
    if gone.is_some() {
        LINK.clear("The preview was stopped");
        events.emit("preview.server", json!({"state":"stopped"}));
    }
}

fn current(generation: u64) -> bool {
    SERVER
        .lock()
        .is_ok_and(|s| s.as_ref().is_some_and(|s| s.generation == generation))
}

/// Read one of the server's pipes to its end, a line at a time (a line without an end is cut at 4 KiB).
fn pump(
    mut pipe: impl Read,
    generation: u64,
    fixed: Option<String>,
    events: &dyn Events,
    url: &Mutex<Option<String>>,
    tail: &Mutex<VecDeque<String>>,
) {
    let line = |bytes: &[u8]| {
        let text = String::from_utf8_lossy(bytes);
        let text = text.trim_end();
        if text.is_empty() {
            return;
        }
        if let Ok(mut tail) = tail.lock() {
            tail.push_back(text.chars().take(300).collect());
            while tail.len() > 20 {
                tail.pop_front();
            }
        }
        let Some(found) = url_in(text) else { return };
        let found = fixed.clone().unwrap_or(found);
        // SERVER before the address, as `server_status` takes them: never the address first.
        if !current(generation) {
            return;
        }
        let Ok(mut slot) = url.lock() else { return };
        if slot.is_none() {
            *slot = Some(found.clone());
            events.emit("preview.server", json!({"state":"ready","url":found}));
        }
    };
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = match pipe.read(&mut chunk) {
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Ok(n) => n,
            Err(_) => 0,
        };
        if n == 0 {
            line(&buf);
            return;
        }
        buf.extend_from_slice(&chunk[..n]);
        while let Some(at) = buf.iter().position(|b| *b == b'\n') {
            let rest = buf.split_off(at + 1);
            line(&buf);
            buf = rest;
        }
        if buf.len() > 4096 {
            line(&buf);
            buf.clear();
        }
    }
}

/// Both pipes closed: if this is still the running server and it has ended, say so with its last lines.
fn ended(generation: u64, events: &dyn Events, tail: &Mutex<VecDeque<String>>) {
    let Ok(mut server) = SERVER.lock() else {
        return;
    };
    let Some(s) = server.as_mut().filter(|s| s.generation == generation) else {
        return;
    };
    let Ok(Some(status)) = s.process.child.try_wait() else {
        return;
    };
    server.take();
    let tail: Vec<String> = tail
        .lock()
        .map(|t| t.iter().cloned().collect())
        .unwrap_or_default();
    events.emit(
        "preview.server",
        json!({"state":"exited","code":status.code(),"tail":tail}),
    );
}

/// What an agent may ask of the preview.
const ASKS: [&str; 4] = ["state", "console", "screenshot", "dom"];
/// Inspections waiting on the host at once.
const WAITING: usize = 4;

struct Shared {
    url: Option<String>,
    viewport: String,
    /// The page is the one the person opened, not one it went to by itself.
    opened: bool,
    shared: bool,
    /// The thread whose Browser tab shows the page: what a live coding thread's guest may see is only its own.
    thread: Option<i64>,
    /// The host's page generation: it moves on with every navigation, reload and close of the preview.
    page: u64,
    next: u64,
    /// Each look waiting on the host: its id, the page (generation and address) it was asked on, and where its answer
    /// goes.
    waiting: Vec<Look>,
}

/// Who looks: an agent, while the person shares the preview with agents, or a guest of a live coding thread, while
/// the preview shows that thread (its session decides whether to share it at all).
#[derive(Clone, Copy, PartialEq)]
pub enum Asker {
    Agent,
    Guest(i64),
}

struct Look {
    id: u64,
    page: u64,
    url: String,
    asker: Asker,
    tx: mpsc::SyncSender<R<Value>>,
}

/// The page `asker` may inspect now, or why not.
fn eligible(s: &Shared, asker: Asker) -> Result<&str, String> {
    match asker {
        Asker::Agent if !s.shared => return Err(
            "The preview is not shared with agents: the person turns that on in the Browser tab"
                .into(),
        ),
        Asker::Guest(t) if s.thread != Some(t) => {
            return Err("The preview shows another thread".into())
        }
        _ => (),
    }
    let url = s.url.as_deref().ok_or("No build preview is open")?;
    let web = url.starts_with("http://") || url.starts_with("https://");
    if !web || !(loopback(url) || s.opened) {
        return Err(
            "The preview shows a page that is neither a local build nor one the person opened"
                .into(),
        );
    }
    Ok(url)
}

/// The shared preview an agent may inspect, and the inspections waiting on the host. Fail closed: no preview, a page
/// that is neither a local build nor one the person opened, sharing turned off, or a host that does not answer in time
/// is a refusal.
pub struct Link(Mutex<Shared>);

impl Link {
    pub const fn new() -> Link {
        Link(Mutex::new(Shared {
            url: None,
            viewport: String::new(),
            opened: false,
            // Fail closed: nobody's preview is shared until the person turns sharing on.
            shared: false,
            thread: None,
            page: 0,
            next: 0,
            waiting: Vec::new(),
        }))
    }

    /// Fail every inspection still waiting with `why`.
    fn fail_waiting(s: &mut Shared, why: &str) {
        for look in s.waiting.drain(..) {
            let _ = look.tx.send(Err(why.into()));
        }
    }

    /// [`Link::set_page`] for a page no thread's Browser tab shows.
    #[cfg(test)]
    pub fn set_state(&self, page: u64, url: Option<String>, viewport: String, opened: bool) {
        self.set_page(page, url, viewport, opened, None);
    }

    /// The preview the host shows now, as its page `page`, and the thread whose Browser tab shows it; `None` when it
    /// closed. A look asked on another page or thread fails: its answer would be of a page nobody asked about. Requests
    /// arrive concurrently, so an update about an older page than the one recorded changes nothing.
    pub fn set_page(
        &self,
        page: u64,
        url: Option<String>,
        viewport: String,
        opened: bool,
        thread: Option<i64>,
    ) {
        let Ok(mut s) = self.0.lock() else { return };
        if page < s.page {
            return;
        }
        if url.is_none() {
            Self::fail_waiting(&mut s, "The preview closed");
        } else if page != s.page || url != s.url || thread != s.thread {
            Self::fail_waiting(&mut s, "The preview moved to another page");
        }
        s.page = page;
        s.url = url;
        s.thread = thread;
        s.viewport = viewport;
        s.opened = opened;
    }

    /// The preview ended (Stop): forget the page and fail what is waiting.
    pub fn clear(&self, why: &str) {
        let Ok(mut s) = self.0.lock() else { return };
        s.url = None;
        s.opened = false;
        s.thread = None;
        Self::fail_waiting(&mut s, why);
    }

    /// The person lets agents inspect the preview, or stops them; stopping fails what is waiting at once.
    pub fn share(&self, on: bool) {
        let Ok(mut s) = self.0.lock() else { return };
        s.shared = on;
        if !on {
            Self::fail_waiting(&mut s, "The person stopped agents inspecting the preview");
        }
    }

    pub fn status(&self) -> Value {
        let Ok(s) = self.0.lock() else {
            return Value::Null;
        };
        json!({"shared":s.shared,"url":s.url,"viewport":s.viewport,"opened":s.opened})
    }

    /// Ask the host for `what` of the preview (a `preview.inspect` event) and wait at most `wait` for its answer.
    pub fn inspect(&self, what: &str, events: &dyn Events, wait: Duration) -> R<Value> {
        self.inspect_as(what, Asker::Agent, events, wait)
    }

    /// [`Link::inspect`] for `asker`.
    pub fn inspect_as(
        &self,
        what: &str,
        asker: Asker,
        events: &dyn Events,
        wait: Duration,
    ) -> R<Value> {
        if !ASKS.contains(&what) {
            return Err("Ask for the preview's state, console, screenshot or dom".into());
        }
        let (id, page, answer) = {
            let mut s = self.0.lock().map_err(e)?;
            let url = eligible(&s, asker)?.to_owned();
            if s.waiting.len() >= WAITING {
                return Err("The preview is busy. Try again in a moment.".into());
            }
            s.next += 1;
            let (id, page) = (s.next, s.page);
            let (tx, rx) = mpsc::sync_channel(1);
            s.waiting.push(Look {
                id,
                page,
                url,
                asker,
                tx,
            });
            (id, page, rx)
        };
        events.emit("preview.inspect", json!({"id":id,"what":what,"gen":page}));
        answer.recv_timeout(wait).unwrap_or_else(|_| {
            if let Ok(mut s) = self.0.lock() {
                s.waiting.retain(|l| l.id != id);
            }
            Err("The preview did not answer".into())
        })
    }

    /// The host's answer to inspection `id` about its page `page`, taken only when that is the page it was asked on and
    /// it still shows and may still be inspected; otherwise the agent is refused.
    pub fn answer(&self, id: u64, page: u64, result: R<Value>) -> R<()> {
        let mut s = self.0.lock().map_err(e)?;
        let at = s
            .waiting
            .iter()
            .position(|l| l.id == id)
            .ok_or("No inspection is waiting")?;
        let look = s.waiting.swap_remove(at);
        if page != look.page
            || s.page != look.page
            || eligible(&s, look.asker).ok() != Some(look.url.as_str())
        {
            let why = "The preview changed while it was inspected";
            let _ = look.tx.send(Err(why.into()));
            return Err(why.into());
        }
        let _ = look.tx.send(result);
        Ok(())
    }
}

static LINK: Link = Link::new();

/// The build preview as agents inspect it (the `preview_inspect` tool, through the app's harness): `link`'s refusals,
/// then the host's answer within `wait`.
pub fn inspector(
    link: &'static Link,
    events: Arc<dyn Events>,
    wait: Duration,
) -> seq_shell::live::PreviewInspect {
    Arc::new(move |what| link.inspect(what, &*events, wait))
}

/// The build preview as a live coding thread's guests see it: only while it shows their thread, answered within `wait`
/// so the reply fits the session's own deadline.
pub fn guest_inspector(
    link: &'static Link,
    events: Arc<dyn Events>,
    wait: Duration,
) -> seq_shell::live::GuestPreview {
    Arc::new(move |what, thread| link.inspect_as(what, Asker::Guest(thread), &*events, wait))
}

/// Give the engine's agents the shared preview: `preview_inspect` asks [`LINK`], as the host's own calls do.
pub fn serve(api: &Api) {
    if let Some(live) = api.live.get() {
        let _ = live.preview.set(inspector(
            &LINK,
            api.events.clone(),
            Duration::from_secs(10),
        ));
        let _ = live.guest_preview.set(guest_inspector(
            &LINK,
            api.events.clone(),
            Duration::from_secs(3),
        ));
    }
}

/// The `preview.*` calls of the desktop bridge.
pub fn dispatch(api: &Api, method: &str, p: &Value) -> R<Value> {
    Ok(match method {
        "preview.detect" => {
            let (root, _) = crate::files::command_scope(api, p)?;
            json!({"dev":detect(&root).map(|d| d.json()),"server":server_status(),"link":LINK.status()})
        }
        "preview.run" => {
            let (root, _) = crate::files::command_scope(api, p)?;
            let dev = detect(&root).ok_or("This project has no dev script to run")?;
            start(&root, &dev, api.events.clone())?
        }
        "preview.stop" => {
            LINK.clear("The preview was stopped");
            if stop() {
                api.events
                    .emit("preview.server", json!({"state":"stopped"}));
            }
            Value::Null
        }
        "preview.state" => {
            let gen = p["gen"].as_u64().ok_or("Missing gen")?;
            let url = p["url"].as_str().map(str::to_owned);
            let viewport = p["viewport"].as_str().unwrap_or("desktop").to_owned();
            let thread = p["thread"].as_str().and_then(|t| t.parse().ok());
            LINK.set_page(
                gen,
                url,
                viewport,
                p["opened"].as_bool().unwrap_or(false),
                thread,
            );
            Value::Null
        }
        "preview.share" => {
            LINK.share(p["on"].as_bool().ok_or("Missing on")?);
            LINK.status()
        }
        "preview.inspect" => LINK.inspect(
            p["what"].as_str().unwrap_or_default(),
            &*api.events,
            Duration::from_secs(10),
        )?,
        "preview.answer" => {
            let id = p["id"].as_u64().ok_or("Missing id")?;
            let gen = p["gen"].as_u64().ok_or("Missing gen")?;
            let result = match p["error"].as_str() {
                Some(why) => Err(why.chars().take(500).collect()),
                None => Ok(p["result"].clone()),
            };
            LINK.answer(id, gen, result)?;
            Value::Null
        }
        _ => return Err("Unknown preview method".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    /// A throwaway project folder, removed when the test ends.
    struct TestDir(std::path::PathBuf);
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    impl std::ops::Deref for TestDir {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    fn project(files: &[(&str, &str)]) -> TestDir {
        let dir = TestDir(std::env::temp_dir().join(format!(
            "seq-bridge-preview-{}",
            getrandom::u64().expect("random")
        )));
        for (name, body) in files {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, body).expect("write");
        }
        std::fs::create_dir_all(&dir.0).expect("dir");
        dir
    }

    #[test]
    fn a_dev_script_is_found_with_its_package_manager_and_framework() {
        let vite = project(&[
            (
                "package.json",
                r#"{"scripts":{"build":"vite build","dev":"vite --port 5173"}}"#,
            ),
            ("pnpm-lock.yaml", ""),
        ]);
        assert_eq!(
            detect(&vite),
            Some(DevServer {
                manager: "pnpm",
                script: Some("dev".into()),
                framework: Some("Vite"),
                url: None
            })
        );
        let next = project(&[
            (
                "package.json",
                r#"{"scripts":{"preview":"next start","start":"node x"}}"#,
            ),
            ("yarn.lock", ""),
        ]);
        let found = detect(&next).expect("next");
        assert_eq!(
            (found.manager, found.script.as_deref(), found.framework),
            ("yarn", Some("preview"), Some("Next.js"))
        );
        let astro = project(&[("package.json", r#"{"scripts":{"dev":"astro dev"}}"#)]);
        let found = detect(&astro).expect("astro");
        assert_eq!((found.manager, found.framework), ("npm", Some("Astro")));
        // Nothing to run: no package.json, no script, or a script name that is not a plain word.
        assert_eq!(detect(&project(&[])), None);
        assert_eq!(
            detect(&project(&[("package.json", r#"{"scripts":{"test":"x"}}"#)])),
            None
        );
        assert_eq!(detect(&project(&[("package.json", "not json")])), None);
    }

    #[test]
    fn the_projects_own_preview_settings_win_and_stay_local() {
        let set = project(&[
            (
                "package.json",
                r#"{"scripts":{"dev":"vite","serve":"node serve.js"}}"#,
            ),
            (
                ".nova/preview.json",
                r#"{"script":"serve","url":"http://localhost:8080/app"}"#,
            ),
        ]);
        let found = detect(&set).expect("configured");
        assert_eq!(found.script.as_deref(), Some("serve"));
        assert_eq!(found.url.as_deref(), Some("http://localhost:8080/app"));
        // A remote address or a script the project does not have is ignored, never run or opened.
        let bad = project(&[
            ("package.json", r#"{"scripts":{"dev":"vite"}}"#),
            (
                ".nova/preview.json",
                r#"{"script":"rm -rf /","url":"https://example.com"}"#,
            ),
        ]);
        let found = detect(&bad).expect("dev");
        assert_eq!((found.script.as_deref(), found.url), (Some("dev"), None));
        // An address alone opens with nothing to run.
        let url_only = project(&[(".nova/preview.json", r#"{"url":"http://127.0.0.1:4000"}"#)]);
        let found = detect(&url_only).expect("url");
        assert_eq!(
            (found.script, found.url.as_deref()),
            (None, Some("http://127.0.0.1:4000"))
        );
    }

    #[test]
    fn only_loopback_pages_count_as_local() {
        for url in [
            "http://localhost:5173/",
            "http://localhost:5173",
            "https://127.0.0.1:8443/x?y#z",
            "http://127.4.5.6/",
            "http://[::1]:3000/",
            "http://LOCALHOST:3000",
        ] {
            assert!(loopback(url), "{url}");
        }
        for url in [
            "http://example.com",
            "http://localhost.example.com:3000",
            "http://localhost@evil.test/",
            "http://evil.test#@localhost",
            "file:///etc/passwd",
            "ws://localhost:3000",
            "data:text/html,hi",
            "http://localhost:abc/",
            "http://10.0.0.1:3000",
            "",
        ] {
            assert!(!loopback(url), "{url}");
        }
    }

    #[test]
    fn the_address_a_dev_server_prints_is_read_from_its_output() {
        for (line, url) in [
            ("  \u{1b}[32m➜\u{1b}[39m  \u{1b}[1mLocal\u{1b}[22m:   \u{1b}[36mhttp://localhost:\u{1b}[1m5173\u{1b}[22m/\u{1b}[39m", "http://localhost:5173/"),
            ("   - Local:        http://localhost:3000", "http://localhost:3000"),
            ("┃ Local    http://localhost:4321/", "http://localhost:4321/"),
            ("Listening on http://0.0.0.0:8080.", "http://localhost:8080"),
            ("ready at http://[::]:9000/,", "http://localhost:9000/"),
        ] {
            assert_eq!(url_in(line).as_deref(), Some(url), "{line}");
        }
        assert_eq!(url_in("  ➜  Network: http://192.168.1.4:5173/"), None);
        assert_eq!(url_in("see https://vitejs.dev/config"), None);
        assert_eq!(url_in("compiled in 300ms"), None);
    }

    #[derive(Default)]
    struct Heard(Mutex<Vec<(String, Value)>>);
    impl Events for Heard {
        fn emit(&self, topic: &str, payload: Value) {
            self.0.lock().expect("heard").push((topic.into(), payload));
        }
    }

    #[test]
    fn a_guest_sees_only_the_preview_of_its_own_thread() {
        let link = Arc::new(Link::new());
        let events = Arc::new(Heard::default());
        let quick = Duration::from_millis(50);
        let site = || Some("http://localhost:5173/".to_owned());
        let guest = |l: &Link| l.inspect_as("screenshot", Asker::Guest(7), &*events, quick);
        assert!(guest(&link).is_err(), "nothing open");
        // Another thread's page, or one no thread shows, is refused before the host is asked for anything.
        for other in [Some(8), None] {
            link.set_page(1, site(), "desktop".into(), false, other);
            assert!(guest(&link).is_err(), "{other:?}");
        }
        assert!(events.0.lock().expect("heard").is_empty());
        // Its own thread's page is asked for, whether or not agents may inspect it; agents still may not.
        link.set_page(2, site(), "desktop".into(), false, Some(7));
        assert!(link.inspect("state", &*events, quick).is_err());
        let ask = || {
            let (l, e) = (link.clone(), events.clone());
            let before = e.0.lock().expect("heard").len();
            let look = std::thread::spawn(move || {
                l.inspect_as("state", Asker::Guest(7), &*e, Duration::from_secs(10))
            });
            let id = loop {
                if let Some((_, v)) = events.0.lock().expect("heard").get(before) {
                    break v["id"].as_u64().expect("id");
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            (look, id)
        };
        let (look, id) = ask();
        link.answer(id, 2, Ok(json!({"title":"Sample"})))
            .expect("answered");
        assert_eq!(
            look.join().expect("joined").expect("state")["title"],
            "Sample"
        );
        // The Browser tab moves to another thread while a look waits: it fails, and so does its late answer.
        let (look, id) = ask();
        link.set_page(2, site(), "desktop".into(), false, Some(8));
        assert!(look.join().expect("joined").is_err());
        assert!(link.answer(id, 2, Ok(json!({}))).is_err());
    }

    #[test]
    fn an_agent_inspects_only_a_local_or_person_opened_preview_the_person_shares() {
        let link = Link::new();
        // Changed contract: sharing starts off (fail closed); this test is about what a shared preview allows.
        link.share(true);
        let events = Heard::default();
        let quick = Duration::from_millis(50);
        // Nothing open.
        assert!(link.inspect("dom", &events, quick).is_err());
        // A page the preview went to on its own, off this computer.
        link.set_state(
            1,
            Some("https://accounts.example.com/login".into()),
            "desktop".into(),
            false,
        );
        assert!(link.inspect("dom", &events, quick).is_err());
        // An artifact frame is no build preview.
        link.set_state(2, Some("data:text/html,hi".into()), "desktop".into(), true);
        assert!(link.inspect("screenshot", &events, quick).is_err());
        // An unknown request.
        link.set_state(
            3,
            Some("http://localhost:5173/".into()),
            "phone".into(),
            false,
        );
        assert!(link.inspect("cookies", &events, quick).is_err());
        assert!(
            events.0.lock().expect("heard").is_empty(),
            "nothing reached the host"
        );
        // A local build the host does not answer in time: refused, and the late answer finds nothing.
        assert!(link.inspect("dom", &events, quick).is_err());
        let asked = events.0.lock().expect("heard").clone();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].0, "preview.inspect");
        assert_eq!(asked[0].1["what"], "dom");
        let id = asked[0].1["id"].as_u64().expect("id");
        assert!(link.answer(id, 3, Ok(json!({"text":"late"}))).is_err());
        // The person turns sharing off: refused before the host is asked.
        link.share(false);
        assert_eq!(link.status()["shared"], false);
        assert!(link.inspect("console", &events, quick).is_err());
        assert_eq!(events.0.lock().expect("heard").len(), 1);
        // A page the person opened elsewhere, once shared again.
        link.share(true);
        link.set_state(
            4,
            Some("https://example.com/".into()),
            "tablet".into(),
            true,
        );
        assert_eq!(link.status()["url"], "https://example.com/");
        assert_eq!(link.status()["viewport"], "tablet");
        let _ = link.inspect("state", &events, quick);
        assert_eq!(events.0.lock().expect("heard").len(), 2);
    }

    /// Fail closed: a preview nobody has shared yet is no agent's to inspect. The engine starts with sharing off, says so,
    /// and refuses before the host is asked, however local the page.
    #[test]
    fn sharing_starts_off_and_nothing_is_inspected_until_the_person_turns_it_on() {
        let link = Link::new();
        let events = Heard::default();
        assert_eq!(link.status()["shared"], false);
        link.set_state(
            1,
            Some("http://localhost:5173/".into()),
            "desktop".into(),
            true,
        );
        let refused = link
            .inspect("dom", &events, Duration::from_millis(50))
            .expect_err("not shared yet");
        assert!(refused.contains("not shared"), "{refused}");
        assert!(events.0.lock().expect("heard").is_empty());
        // Once the person shares it, the host is asked (positive control).
        link.share(true);
        let _ = link.inspect("dom", &events, Duration::from_millis(50));
        assert_eq!(events.0.lock().expect("heard").len(), 1);
    }

    /// The agents' side of the link (the `preview_inspect` tool): what it answers is the shared preview's, through the
    /// same refusals, and every look it takes reaches the host as the `preview.inspect` event that lights the Browser's
    /// "Agent inspecting" badge.
    #[test]
    fn the_agents_inspector_asks_the_host_only_while_the_preview_is_shared() {
        let link: &'static Link = Box::leak(Box::new(Link::new()));
        let events = Arc::new(Heard::default());
        let inspect = inspector(link, events.clone(), Duration::from_secs(10));
        // Nothing open, then open but not shared: refused, the host never asked.
        assert!(inspect("dom").is_err());
        link.set_state(
            1,
            Some("http://127.0.0.1:3000/".into()),
            "desktop".into(),
            true,
        );
        assert!(inspect("dom")
            .expect_err("not shared")
            .contains("not shared"));
        assert!(events.0.lock().expect("heard").is_empty());
        // Shared: the host is asked and its answer is the tool's.
        link.share(true);
        let waiting = {
            let inspect = inspect.clone();
            std::thread::spawn(move || inspect("state"))
        };
        let id = loop {
            if let Some((topic, p)) = events.0.lock().expect("heard").last() {
                assert_eq!(topic, "preview.inspect");
                assert_eq!(p["what"], "state");
                break p["id"].as_u64().expect("id");
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        link.answer(id, 1, Ok(json!({"title":"App"})))
            .expect("answered");
        assert_eq!(
            waiting.join().expect("joined").expect("state")["title"],
            "App"
        );
        // Stopped again: refused at once.
        link.share(false);
        assert!(inspect("console").is_err());
        assert_eq!(events.0.lock().expect("heard").len(), 1);
    }

    /// An inspection waiting on the host, from another thread, and its id once the host was asked.
    fn waiting(
        link: &Arc<Link>,
        events: &Arc<Heard>,
        what: &'static str,
    ) -> (std::thread::JoinHandle<R<Value>>, u64) {
        let before = events.0.lock().expect("heard").len();
        let (l, e) = (link.clone(), events.clone());
        let handle = std::thread::spawn(move || l.inspect(what, &*e, Duration::from_secs(10)));
        let id = loop {
            let heard = events.0.lock().expect("heard");
            if heard.len() > before {
                break heard.last().expect("asked").1["id"].as_u64().expect("id");
            }
            drop(heard);
            std::thread::sleep(Duration::from_millis(5));
        };
        (handle, id)
    }

    /// Stop ends the preview for agents too: the link forgets the page and every inspection still waiting fails at
    /// once, so nothing of the stopped page reaches an agent afterwards.
    #[test]
    fn stopping_the_preview_clears_the_link_and_fails_what_waits() {
        let link = Arc::new(Link::new());
        let events = Arc::new(Heard::default());
        link.share(true);
        link.set_state(
            1,
            Some("http://localhost:5173/".into()),
            "desktop".into(),
            true,
        );
        let (look, id) = waiting(&link, &events, "dom");
        let started = std::time::Instant::now();
        link.clear("The preview was stopped");
        assert!(look.join().expect("joined").is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(link.status()["url"].is_null());
        assert!(link.answer(id, 1, Ok(json!({"text": "late"}))).is_err());
        assert!(link
            .inspect("dom", &*events, Duration::from_millis(50))
            .is_err());
        // The bridge's Stop clears the link.
        let source = include_str!("preview.rs");
        let stop = &source[source.find("\"preview.stop\" => {").expect("stop")..];
        assert!(stop[..stop.find("\"preview.state\"").expect("next")].contains("LINK.clear("));
    }

    /// A look belongs to the page it was asked on: the page changing fails it at once, and an answer is taken only
    /// while that page still shows and may still be shared.
    #[test]
    fn a_look_is_answered_only_for_the_page_it_was_asked_on() {
        let link = Arc::new(Link::new());
        let events = Arc::new(Heard::default());
        link.share(true);
        link.set_state(
            1,
            Some("http://localhost:5173/a".into()),
            "desktop".into(),
            false,
        );
        // Another page: the look fails, and its late answer is refused.
        let (look, id) = waiting(&link, &events, "dom");
        link.set_state(
            2,
            Some("http://localhost:5173/b".into()),
            "desktop".into(),
            false,
        );
        assert!(look.join().expect("joined").is_err());
        assert!(link.answer(id, 2, Ok(json!({"text": "a"}))).is_err());
        // The same page at another width keeps the look (negative control).
        let (look, id) = waiting(&link, &events, "state");
        link.set_state(
            2,
            Some("http://localhost:5173/b".into()),
            "phone".into(),
            false,
        );
        link.answer(id, 2, Ok(json!({"title": "B"})))
            .expect("answered");
        assert_eq!(look.join().expect("joined").expect("state")["title"], "B");
        // A page the person opened that walks off their site loses its right to be inspected: the answer is refused.
        link.set_state(
            3,
            Some("https://app.example.com/".into()),
            "desktop".into(),
            true,
        );
        let (look, id) = waiting(&link, &events, "dom");
        link.set_state(
            3,
            Some("https://app.example.com/".into()),
            "desktop".into(),
            false,
        );
        assert!(link.answer(id, 3, Ok(json!({"text": "secret"}))).is_err());
        assert!(look.join().expect("joined").is_err());
    }

    /// A look belongs to the host's page generation it was asked on, which moves on with every navigation, reload and
    /// close: a newer page fails it even at the same address, a state update arriving late for an older page is ignored,
    /// and an answer is taken only with the generation it was asked on. Requests reach the engine concurrently, so the
    /// address alone cannot say which page an answer is about.
    #[test]
    fn a_look_belongs_to_the_host_page_generation_it_was_asked_on() {
        let link = Arc::new(Link::new());
        let events = Arc::new(Heard::default());
        link.share(true);
        let a = || Some("http://localhost:5173/".to_string());
        link.set_state(7, a(), "desktop".into(), false);
        // The host is told which page it is asked about.
        let (look, id) = waiting(&link, &events, "dom");
        assert_eq!(
            events.0.lock().expect("heard").last().expect("asked").1["gen"],
            7
        );
        // The page reloads: same address, a newer page. The look fails, and its late answer is refused.
        link.set_state(8, a(), "desktop".into(), false);
        assert!(look.join().expect("joined").is_err());
        assert!(link.answer(id, 7, Ok(json!({"text": "old"}))).is_err());
        // A state update for an older page arriving after a newer one changes nothing.
        link.set_state(
            7,
            Some("http://localhost:5173/old".into()),
            "desktop".into(),
            false,
        );
        assert_eq!(link.status()["url"], "http://localhost:5173/");
        // An answer naming another page than the one asked about is refused, and fails the look.
        let (look, id) = waiting(&link, &events, "dom");
        assert!(link.answer(id, 9, Ok(json!({"text": "next"}))).is_err());
        assert!(look.join().expect("joined").is_err());
        // The page asked about answers (negative control), at another width too.
        let (look, id) = waiting(&link, &events, "state");
        link.set_state(8, a(), "phone".into(), false);
        link.answer(id, 8, Ok(json!({"title": "A"})))
            .expect("answered");
        assert_eq!(look.join().expect("joined").expect("state")["title"], "A");
        // The bridge takes a state or an answer only with the page it is about.
        let source = include_str!("preview.rs");
        let state = &source[source.find("\"preview.state\" => {").expect("state")..];
        assert!(state[..400].contains("p[\"gen\"].as_u64().ok_or(\"Missing gen\")?"));
        let answer = &source[source.find("\"preview.answer\" => {").expect("answer")..];
        assert!(answer[..400].contains("p[\"gen\"].as_u64().ok_or(\"Missing gen\")?"));
    }

    #[test]
    fn the_hosts_answer_reaches_the_waiting_agent_and_stop_fails_it_closed() {
        let link = Arc::new(Link::new());
        // Changed contract: sharing starts off (fail closed); this test is about what a shared preview allows.
        link.share(true);
        link.set_state(
            1,
            Some("http://127.0.0.1:3000/".into()),
            "desktop".into(),
            true,
        );
        let events = Arc::new(Heard::default());
        let ask = |link: Arc<Link>, events: Arc<Heard>| {
            std::thread::spawn(move || link.inspect("dom", &*events, Duration::from_secs(10)))
        };
        let waiting = ask(link.clone(), events.clone());
        let id = loop {
            if let Some((_, p)) = events.0.lock().expect("heard").last() {
                break p["id"].as_u64().expect("id");
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        link.answer(id, 1, Ok(json!({"title":"App"})))
            .expect("answered");
        assert_eq!(
            waiting.join().expect("joined").expect("dom")["title"],
            "App"
        );
        // An answer is taken once.
        assert!(link.answer(id, 1, Ok(json!({}))).is_err());
        // Stop while an agent waits: it is refused at once, not left to time out.
        let waiting = ask(link.clone(), events.clone());
        while events.0.lock().expect("heard").len() < 2 {
            std::thread::sleep(Duration::from_millis(5));
        }
        let started = std::time::Instant::now();
        link.share(false);
        assert!(waiting.join().expect("joined").is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
