//! The programs of agents, kept up to date: a made-up registry on this computer, a made-up npm and a made-up agent of which
//! there are several versions. The agent speaks as a real one does, so a turn, a run and the first words after a change are
//! what they are for a real one.
#![allow(clippy::unwrap_used)]

use crate::desk::{Window, puppet::pick_of};
use nova_agents::{Acp, Agent, Later, Session, Start, process};
use nova_host::{Limits, Options, Renews, Within};
use nova_model::*;
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};
use tokio::time::sleep;

const HOUR: i64 = 3_600_000;

/// Says its version, and speaks the protocol of agents. What a version does otherwise stands in `HOW`.
const AGENT: &str = r#"#!/usr/bin/env node
const { version } = require("./package.json"), how = HOW;
if (process.argv.includes("--version")) { console.log(how === "dead" || (how === "moved" && !__dirname.includes(".nova-")) ? "oh no" : "made " + version); process.exit(0); }
const say = (it) => console.log(JSON.stringify({ jsonrpc: "2.0", ...it }));
require("readline").createInterface({ input: process.stdin }).on("line", async (line) => {
  const { id, method, params } = JSON.parse(line);
  if (how === "dumb") return;
  if (method === "initialize") say({ id, result: { protocolVersion: 1, agentInfo: { version }, agentCapabilities: {} } });
  if (method === "session/new") say({ id, result: { sessionId: "s" } });
  if (method !== "session/prompt") return;
  const text = params.prompt.at(-1).text;
  if (how === "old" && !text.startsWith("hold ")) return say({ id, error: { code: 1, message: "The 'x' model requires a newer version of Made. Please upgrade to the latest version and try again." } });
  const reply = version + " heard " + text + (process.argv[2] ? " as " + process.argv[2] : "");
  say({ method: "session/update", params: { sessionId: "s", update: { sessionUpdate: "agent_message_chunk", content: { type: "text", text: reply } } } });
  while (text.startsWith("hold ") && !require("fs").existsSync(text.slice(5))) await new Promise(resolve => setTimeout(resolve, 20));
  say({ id, result: { stopReason: "end_turn" } });
});
"#;

/// Puts one version into the folder that it is told, as npm lays it out. It asks nobody.
const NPM: &str = r#"#!/usr/bin/env node
const fs = require("fs"), path = require("path"), args = process.argv.slice(2);
fs.appendFileSync(path.join(__dirname, "asked"), args.at(-1) + "\n");
const how = JSON.parse(fs.readFileSync(path.join(__dirname, "how")));
if (how.npm) { console.error("npm error code " + how.npm); process.exit(1); }
const version = args.at(-1).split("@").at(-1), stage = args[args.indexOf("--prefix") + 1];
const to = path.join(stage, process.platform === "win32" ? "" : "lib", "node_modules/@made/up");
fs.mkdirSync(to, { recursive: true });
fs.writeFileSync(path.join(to, "package.json"), JSON.stringify({ name: "@made/up", version, bin: { made: "run.js" } }));
fs.writeFileSync(path.join(to, "run.js"), fs.readFileSync(path.join(__dirname, "agent.js"), "utf8").replace("HOW", JSON.stringify(how[version] ?? "")), { mode: 0o755 });
"#;

/// Homebrew and scoop in one: each keeps versions side by side, and one name leads to the one that counts. Brew throws the one
/// before away. What it is told to break stands in `how`.
const MANAGER: &str = r#"#!/usr/bin/env node
const fs = require("fs"), path = require("path"), args = process.argv.slice(2), brew = path.basename(__filename) === "brew.js";
fs.appendFileSync(path.join(__dirname, "asked"), args.join(" ") + "\n");
const how = JSON.parse(fs.readFileSync(path.join(__dirname, "how"))), offers = how.offers;
const all = path.join(__dirname, brew ? "root/Caskroom/codex" : "scoop/apps/gh"), name = path.join(__dirname, brew ? "root/bin/codex" : "scoop/apps/gh/current");
const has = fs.readdirSync(all).find((it) => /^\d/.test(it));
const leads = (version) => {
  try { fs.unlinkSync(name); } catch {}
  if (brew) fs.symlinkSync(path.join(all, version, "run.js"), name); else fs.symlinkSync(path.join(all, version), name, "junction");
};
if (args[0] === "outdated") { console.log(JSON.stringify({ casks: has === offers ? [] : [{ name: "codex", current_version: offers }] })); process.exit(has === offers ? 0 : 1); }
if (args[0] === "reset" && how.locked) process.exit(1);
if (args[0] === "reset") leads(args[1].split("@")[1]);
if (args[0] !== (brew ? "upgrade" : "update") || !args[1]) process.exit(0);
if (brew) fs.rmSync(path.join(all, has), { recursive: true });
if (how.pause) {
  fs.writeFileSync(path.join(__dirname, "swapping"), "");
  const end = Date.now() + 20000;
  while (fs.existsSync(how.pause) && Date.now() < end) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 20);
}
if (how.manager) { console.error(how.manager); process.exit(1); }
fs.cpSync(path.join(all, "../../../versions", offers), path.join(all, offers), { recursive: true });
leads(offers);
"#;

/// npx and uvx: it runs the version that it is told, or the newest, and is that server itself. `less` lacks a tool.
const LAUNCHES: &str = r#"#!/usr/bin/env node
const fs = require("fs"), path = require("path"), args = process.argv.slice(2), how = JSON.parse(fs.readFileSync(path.join(__dirname, "how")));
fs.appendFileSync(path.join(__dirname, "asked"), args.join(" ") + "\n");
const is = how[args.at(-1).split("@")[1] ?? how.newest];
if (is === "dead") process.exit(1);
const tools = (is === "less" ? ["find"] : ["find", "order"]).map((name) => ({ name, inputSchema: { type: "object" } }));
require("readline").createInterface({ input: process.stdin }).on("line", (line) => {
  const { id, method, params } = JSON.parse(line);
  const result = method === "initialize" ? { protocolVersion: params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: "shop", version: "1" } } : { tools };
  if (id !== undefined) console.log(JSON.stringify({ jsonrpc: "2.0", id, result }));
});
"#;

/// The made-up agent, with as many accounts as one wants. Its one program stands behind all of them.
/// `1`: how long it takes to say how it is.
struct Several(Acp, Duration);

impl Agent for Several {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn label(&self) -> String {
        self.0.label()
    }

    fn program(&self) -> Option<&Path> {
        self.0.program()
    }

    fn at(&self, home: &Path) -> Option<Arc<dyn Agent>> {
        let mut agent = self.0.clone();
        agent.args.push(home.file_name().unwrap_or_default().to_string_lossy().into_owned());
        Some(Arc::new(agent))
    }

    fn look(&self) -> Later<'_, AgentInfo> {
        Box::pin(async {
            let info = self.0.look().await;
            sleep(self.1).await;
            info
        })
    }

    fn opens(&self, folder: PathBuf, slashes: bool) -> Later<'_, Option<nova_agents::Opened>> {
        self.0.opens(folder, slashes)
    }

    fn start(&self, start: Start) -> Later<'_, Session> {
        self.0.start(start)
    }
}

/// Whatever is asked for a package, this is what the registry has.
type Offers = Arc<Mutex<Value>>;

struct There {
    home: tempfile::TempDir,
    offers: Offers,
    registry: &'static str,
    /// How often anybody asked it for anything.
    looks: Arc<AtomicUsize>,
    /// How long its agent takes to say how it is.
    slow: Duration,
    agent: &'static str,
    /// Its agents have Nova's tools, as in the app. By them it knows which program belongs to which session.
    tools: bool,
    runs: Vec<Within>,
}

impl Drop for There {
    fn drop(&mut self) {
        self.runs.clear();
    }
}

fn ago(ms: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::milliseconds(ms)).to_rfc3339()
}

/// Version, how many hours ago, and what it does otherwise.
type One<'a> = (&'a str, i64, &'a str);

impl There {
    /// Version 1.0.0 is on this computer, and the registry has those too.
    fn new(first: &str, more: &[One]) -> Self {
        let home = tempfile::tempdir().unwrap();
        let at = nova_model::files::real(home.path()).unwrap();
        fs::write(at.join("agent.js"), AGENT).unwrap();
        fs::write(at.join("npm.js"), NPM).unwrap();
        let offers = Offers::default();
        let site = TcpListener::bind("127.0.0.1:0").unwrap();
        let registry = format!("http://{}", site.local_addr().unwrap()).leak();
        let has = offers.clone();
        let looks = Arc::new(AtomicUsize::new(0));
        let looked = looks.clone();
        std::thread::spawn(move || {
            for mut line in site.incoming().flatten() {
                looked.fetch_add(1, SeqCst);
                let mut asked = [0; 4096];
                let many = line.read(&mut asked).unwrap_or(0);
                let asked = String::from_utf8_lossy(&asked[..many]).into_owned();
                let doc = has.lock().unwrap().clone();
                let (status, said) = match asked.split(' ').nth(1) {
                    _ if doc.is_null() => (500, String::new()),
                    Some("/-/package/@made%2fup/dist-tags" | "/-/package/shop-mcp/dist-tags") => {
                        (200, doc["dist-tags"].to_string())
                    }
                    Some("/@made%2fup" | "/@openai%2fcodex" | "/shop-mcp") => (200, doc.to_string()),
                    Some("/pypi/shop-mcp/json") => {
                        let all = doc["time"].as_object().unwrap().iter();
                        let all: serde_json::Map<_, _> = all
                            .map(|(version, at)| {
                                (version.clone(), json!([{"upload_time_iso_8601": at, "yanked": false}]))
                            })
                            .collect();
                        (200, json!({"info": {"version": doc["dist-tags"]["latest"]}, "releases": all}).to_string())
                    }
                    Some(at) if at.starts_with("/repos/cli/cli/releases/tags/v") => {
                        (200, json!({"published_at": doc["time"][at.rsplit('v').next().unwrap()]}).to_string())
                    }
                    _ => (404, String::new()),
                };
                let _ = write!(
                    line,
                    "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{said}",
                    said.len()
                );
            }
        });
        let it =
            Self { home, offers, registry, looks, slow: Duration::ZERO, agent: "made", tools: false, runs: vec![] };
        let mut all = vec![("1.0.0", 900, first)];
        all.extend(more);
        it.offers(&all);
        let done = Command::new("node")
            .args([
                &*it.at("npm.js").display().to_string(),
                "--prefix",
                &it.at("all").display().to_string(),
                "@made/up@1.0.0",
            ])
            .status();
        assert!(done.unwrap().success());
        fs::remove_file(it.at("asked")).unwrap();
        process::choose(Path::new("made"), Some(it.starts("made", &it.folder().join("run.js"))));
        process::choose(Path::new("npm"), Some(it.starts("npm", &it.at("npm.js"))));
        it
    }

    fn at(&self, below: &str) -> PathBuf {
        nova_model::files::real(self.home.path()).unwrap().join(below)
    }

    /// Version 1.0.0 of codex by brew, or of gh by scoop, and the manager has this one.
    fn managed(brew: bool, offers: One) -> (Self, &'static str) {
        let it = Self::new("", &[offers]);
        let (manager, name) = if brew { ("brew", "codex") } else { ("scoop", "gh") };
        fs::write(it.at(&format!("{manager}.js")), MANAGER).unwrap();
        for (version, how) in [("1.0.0", ""), (offers.0, offers.2)] {
            let folder = it.at("versions").join(version);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("package.json"), json!({"version": version}).to_string()).unwrap();
            fs::write(folder.join("run.js"), AGENT.replace("HOW", &json!(how).to_string())).unwrap();
            fs::write(folder.join("install.json"), r#"{"bucket": "main"}"#).unwrap();
            fs::write(folder.join("gh.cmd"), "@\"%_prog%\"  \"%dp0%\\run.js\" %*\r\n").unwrap();
            #[cfg(unix)]
            fs::set_permissions(folder.join("run.js"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        for below in ["root/Caskroom/codex", "root/bin", "scoop/apps/gh", "scoop/buckets/main/bucket"] {
            fs::create_dir_all(it.at(below)).unwrap();
        }
        fs::write(it.at("scoop/buckets/main/bucket/gh.json"), json!({"version": offers.0}).to_string()).unwrap();
        // It puts the first one there itself.
        fs::create_dir(it.at(if brew { "root/Caskroom/codex/0.9.0" } else { "scoop/apps/gh/0.9.0" })).unwrap();
        it.how(&json!({"offers": "1.0.0"}));
        let mut first = Command::new("node");
        first.arg(it.at(&format!("{manager}.js"))).args(if brew { ["upgrade", "codex"] } else { ["update", "gh"] });
        assert!(first.status().unwrap().success());
        if !brew {
            fs::remove_dir(it.at("scoop/apps/gh/0.9.0")).unwrap();
        }
        fs::remove_file(it.at("asked")).unwrap();
        it.how(&json!({"offers": offers.0}));
        process::choose(Path::new(manager), Some(it.starts(manager, &it.at(&format!("{manager}.js")))));
        let file = if brew {
            "root/bin/codex"
        } else if cfg!(windows) {
            "scoop/apps/gh/current/gh.cmd"
        } else {
            "scoop/apps/gh/current/run.js"
        };
        process::choose(Path::new(name), Some(it.at(file)));
        (it, name)
    }

    /// What this program says of itself, as a shell would start it.
    fn says(&self, name: &str) -> String {
        let file = self.at(if name == "gh" { "scoop/apps/gh/current/run.js" } else { "root/bin/codex" });
        let said = Command::new("node").arg(file).arg("--version").output().unwrap();
        String::from_utf8_lossy(&said.stdout).trim().into()
    }

    /// Without a look at the program itself: that is a run, and a run holds everything up.
    async fn until_asked(&self, times: usize) {
        for _ in 0..200 {
            if self.asked().len() >= times {
                return;
            }
            sleep(Duration::from_millis(50)).await;
        }
    }

    /// It looks and fetches anew while somebody uses the program. The exchange itself comes once.
    #[cfg(unix)]
    async fn until_upgraded(&self) -> usize {
        for _ in 0..400 {
            let asked = self.asked();
            if asked.last().is_some_and(|it| it == "upgrade --cask codex") {
                return asked.len();
            }
            sleep(Duration::from_millis(50)).await;
        }
        panic!("{:?}", self.asked());
    }

    async fn until_says(&self, name: &str, words: &str) {
        for _ in 0..200 {
            if self.says(name) == words {
                return;
            }
            sleep(Duration::from_millis(50)).await;
        }
        panic!("{:?}, asked {:?}", self.says(name), self.asked());
    }

    /// As npm puts it on the way of a shell: a link, and on Windows a file with a few lines.
    fn starts(&self, name: &str, script: &Path) -> PathBuf {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(script, fs::Permissions::from_mode(0o755)).unwrap();
            std::os::unix::fs::symlink(script, self.at(name)).unwrap();
            self.at(name)
        }
        #[cfg(windows)]
        {
            let (file, script) =
                (self.at(name).with_extension("cmd"), script.strip_prefix(self.at("")).unwrap().display().to_string());
            fs::write(&file, format!("@\"%_prog%\"  \"%dp0%\\{script}\" %*\r\n")).unwrap();
            file
        }
    }

    fn folder(&self) -> PathBuf {
        self.at(if cfg!(windows) { "all/node_modules/@made/up" } else { "all/lib/node_modules/@made/up" })
    }

    fn offers(&self, all: &[One]) {
        let time: Value = all
            .iter()
            .map(|(version, hours, _)| ((*version).to_owned(), json!(ago(hours * HOUR))))
            .collect::<serde_json::Map<_, _>>()
            .into();
        let versions: Value = all
            .iter()
            .map(|(version, ..)| ((*version).to_owned(), json!({})))
            .collect::<serde_json::Map<_, _>>()
            .into();
        *self.offers.lock().unwrap() =
            json!({"dist-tags": {"latest": all.last().unwrap().0}, "time": time, "versions": versions});
        self.how(
            &all.iter()
                .map(|(version, _, how)| ((*version).to_owned(), json!(how)))
                .collect::<serde_json::Map<_, _>>()
                .into(),
        );
    }

    fn how(&self, how: &Value) {
        fs::write(self.at("how"), how.to_string()).unwrap();
    }

    /// What npm was asked for.
    fn asked(&self) -> Vec<String> {
        fs::read_to_string(self.at("asked")).unwrap_or_default().lines().map(Into::into).collect()
    }

    fn version(&self) -> String {
        let about = fs::read(self.folder().join("package.json")).unwrap_or_default();
        serde_json::from_slice::<Value>(&about).unwrap_or_default()["version"].as_str().unwrap_or_default().into()
    }

    async fn until(&self, version: &str) {
        for _ in 0..600 {
            if self.version() == version {
                return;
            }
            sleep(Duration::from_millis(25)).await;
        }
        panic!("it has {} and npm was asked for {:?}", self.version(), self.asked());
    }

    /// Time for some more looks. It is as it was.
    async fn stays(&self, version: &str) {
        for _ in 0..60 {
            assert!([version, ""].contains(&&*self.version()), "it has {}", self.version());
            sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(self.version(), version);
    }

    /// A Nova with its own folder begins.
    async fn nova(&mut self, name: &str) -> Window {
        self.nova_after(name, Duration::from_millis(100)).await
    }

    async fn nova_after(&mut self, name: &str, first: Duration) -> Window {
        self.nova_with(name, first, "made", &[]).await
    }

    /// The person has switched it on.
    async fn nova_with(
        &mut self,
        name: &str,
        first: Duration,
        program: &str,
        tools: &'static [&'static str],
    ) -> Window {
        let mut w = self.fresh(name, first, program, tools).await;
        let id = w.nova.unwrap();
        w.ok(Act::Renews { id, on: true }).await;
        w
    }

    async fn fresh(&mut self, name: &str, first: Duration, program: &str, tools: &'static [&'static str]) -> Window {
        let folder = self.at(name);
        fs::create_dir_all(&folder).unwrap();
        let agent =
            Acp { name: self.agent.into(), label: "Made".into(), program: program.into(), args: vec![], held: None };
        let renews = Renews {
            registry: self.registry,
            github: self.registry,
            python: self.registry,
            tools,
            first,
            pause: Duration::from_millis(100),
        };
        let options = Options {
            folder: folder.clone(),
            name: "Here".into(),
            agents: vec![Arc::new(Several(agent, self.slow)) as Arc<dyn Agent>],
            limits: Limits { renews: Some(renews), idle: Duration::from_millis(1_500), ..Limits::default() },
            tools: self.tools.then(|| ("nova".into(), vec!["mcp".into()])),
            outside: vec![],
            keys: None,
        };
        self.runs.push(Within::new(options, None));
        let mut window = Window::open(&folder);
        window.until("its Nova", |w| w.nova.is_some()).await;
        window
    }

    async fn until_info(&self, w: &mut Window, is: impl Fn(&AgentInfo) -> bool) -> AgentInfo {
        for _ in 0..200 {
            let info = self.info(w).await;
            if is(&info) {
                return info;
            }
            sleep(Duration::from_millis(50)).await;
        }
        panic!("{:?}", self.info(w).await);
    }

    async fn info(&self, w: &mut Window) -> AgentInfo {
        w.got.clear();
        w.send(Up::Get { id: 7, get: Get::Agents });
        w.until("the agents", |w| w.got.iter().any(|it| matches!(it, Got::Agents(_)))).await;
        w.got.drain(..).find_map(|it| if let Got::Agents(all) = it { all.into_iter().next() } else { None }).unwrap()
    }
}

struct Runs(Child);

impl Drop for Runs {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[tokio::test]
async fn a_newer_one_is_taken_while_nobody_works_with_it() {
    let mut there = There::new("", &[("1.1.0", 30, ""), ("1.2.0", 1, "")]);
    let mut w = there.nova("nova").await;
    there.until("1.1.0").await;
    let info = there.until_info(&mut w, |it| it.renewed.is_some()).await;
    assert_eq!((info.version.as_deref(), &*info.stuck), (Some("1.1.0"), ""));
    there.stays("1.1.0").await;
    assert_eq!(there.asked(), ["@made/up@1.1.0"], "the one of an hour is left, and nobody asks twice a day");
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, "hi").await;
    w.ended(thread, 1).await;
    assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
}

#[tokio::test]
async fn a_session_holds_it_up_and_goes_on() {
    let mut there = There::new("", &[]);
    let mut w = there.nova("nova").await;
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, "one").await;
    w.ended(thread, 1).await;
    // Its program is still there for the next message.
    let mut second = {
        there.offers(&[("1.0.0", 900, ""), ("1.1.0", 30, "")]);
        there.nova("other").await
    };
    sleep(Duration::from_millis(700)).await;
    assert_eq!(there.version(), "1.0.0");
    w.say(thread, "two").await;
    w.ended(thread, 2).await;
    there.until("1.1.0").await;
    w.say(thread, "three").await;
    w.ended(thread, 3).await;
    assert_eq!(w.words(thread), ["1.0.0 heard one", "1.0.0 heard two", "1.1.0 heard three"]);
    second.wait(0).await;
}

/// Two accounts work, each in its own session. The program waits for both, and then it is changed once for both.
#[tokio::test]
async fn one_program_behind_two_accounts_waits_for_both_and_is_changed_once() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    let mut w = there.fresh("nova", Duration::ZERO, "made", &[]).await;
    w.ok(Act::Account(DoAccount::New { agent: "made".into(), account: "2".into() })).await;
    let choose = |account: &str| Act::Account(DoAccount::Use { agent: "made".into(), account: account.into() });
    let first = w.thread_with(pick_of("made")).await;
    let second = w.thread_with(pick_of("made")).await;
    let sessions = [(first, "", ""), (second, "2", " as made-2")];
    let go = |account: &str| there.at(&format!("go{account}"));
    for (thread, account, suffix) in sessions {
        w.ok(choose(account)).await;
        let file = go(account);
        let prompt = format!("hold {}", file.display());
        w.say(thread, &prompt).await;
        w.until("the program answered and is still at work", |w| w.busy(thread) && !w.words(thread).is_empty()).await;
        assert_eq!(w.words(thread), [format!("1.0.0 heard {prompt}{suffix}")]);
        assert_eq!(w.thing(thread).account, Some(account_key("made", account)));
        if thread == first {
            w.ok(Act::Renews { id: w.nova.unwrap(), on: true }).await;
        }
        there.stays("1.0.0").await;
    }
    fs::write(go(""), "").unwrap();
    w.ended(first, 1).await;
    // The first program leaves after 1.5 s. The second must hold the update up on its own.
    sleep(Duration::from_secs(2)).await;
    there.stays("1.0.0").await;
    assert!(there.asked().is_empty(), "the second account still works");
    assert_eq!(there.looks.load(SeqCst), 0);
    fs::write(go("2"), "").unwrap();
    w.ended(second, 1).await;
    there.until("1.1.0").await;
    // Each message takes the account in use at send time, even on an existing thread.
    for (thread, account, suffix) in sessions {
        w.ok(choose(account)).await;
        w.say(thread, "hi").await;
        w.ended(thread, 2).await;
        let reply = format!("1.1.0 heard hi{suffix}");
        assert_eq!(w.words(thread).last(), Some(&reply.as_str()));
        assert_eq!(w.thing(thread).account, Some(account_key("made", account)));
    }
    there.stays("1.1.0").await;
    assert_eq!(there.asked(), ["@made/up@1.1.0"], "once for both");
}

/// The account that is not the first asks for a newer program. It is the same one.
#[tokio::test]
async fn a_model_of_the_second_account_gets_a_newer_program_for_all() {
    let mut there = There::new("old", &[("1.1.0", 1, "")]);
    let mut w = there.nova_after("nova", Duration::from_secs(600)).await;
    let begun = Instant::now();
    for act in [
        DoAccount::New { agent: "made".into(), account: "2".into() },
        DoAccount::Use { agent: "made".into(), account: "2".into() },
    ] {
        w.ok(Act::Account(act)).await;
    }
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, "hi").await;
    w.ended(thread, 2).await;
    assert_eq!(w.words(thread), ["1.1.0 heard hi as made-2"]);
    assert!(begun.elapsed() < Duration::from_secs(10), "each look waited for words behind `/` that nobody asked for");
    assert_eq!(w.thing(thread).account.as_deref(), Some("made@2"));
    assert!(there.until_info(&mut w, |it| it.renewed.is_some()).await.stuck.is_empty());
    w.ok(Act::Account(DoAccount::Use { agent: "made".into(), account: String::new() })).await;
    let first = w.thread_with(pick_of("made")).await;
    w.say(first, "hi").await;
    w.ended(first, 1).await;
    assert_eq!(w.words(first), ["1.1.0 heard hi"]);
    assert_eq!(there.asked(), ["@made/up@1.1.0"]);
}

#[tokio::test]
async fn a_run_in_a_terminal_holds_it_up() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    let mut run = Command::new("node");
    run.arg(there.folder().join("run.js")).stdin(Stdio::piped()).stdout(Stdio::null());
    let run = Runs(run.spawn().unwrap());
    let _w = there.nova("nova").await;
    there.stays("1.0.0").await;
    drop(run);
    there.until("1.1.0").await;
    assert_eq!(there.asked().len(), 1, "what was made for it waited");
}

#[tokio::test]
async fn one_that_breaks_goes_again_and_is_left_from_then_on() {
    for how in ["dead", "moved", "dumb"] {
        let mut there = There::new("", &[("1.1.0", 30, how)]);
        let mut w = there.nova("nova").await;
        for _ in 0..400 {
            if !there.asked().is_empty() {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
        // One that is dumb is given its time to say something.
        sleep(Duration::from_secs(if how == "dumb" { 17 } else { 1 })).await;
        there.until("1.0.0").await;
        let thread = w.thread_with(pick_of("made")).await;
        w.say(thread, "hi").await;
        w.ended(thread, 1).await;
        assert_eq!(w.words(thread), ["1.0.0 heard hi"], "{how}");
        assert_eq!(there.info(&mut w).await.stuck, "", "nobody has to do anything about it");
        assert_eq!(there.asked().len(), 1);
    }
}

#[tokio::test]
async fn the_power_goes_in_the_middle() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    let mut w = there.nova("nova").await;
    there.until_info(&mut w, |it| it.renewed.is_some()).await;
    drop(w);
    there.runs.clear();
    // As it is when it went between the two names: the place is empty, and the one before lies in the room.
    let room = there.folder().parent().unwrap().parent().unwrap().join(".nova-made-up");
    fs::rename(there.folder(), room.join("old")).unwrap();
    let file = there.at("nova").join("nova.db");
    let store = rusqlite::Connection::open(file).unwrap();
    let place = there.folder().join("package.json").display().to_string().replace('\\', "\\\\");
    let many = store
        .execute(
            "update kept set json = replace(json, '\"open\":null', '\"open\":\"' || ?1 || '\"') where kind = 'renewed'",
            [&place],
        )
        .unwrap();
    assert_eq!(many, 1);
    drop(store);
    let mut w = there.nova("nova").await;
    there.until("1.1.0").await;
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, "hi").await;
    w.ended(thread, 1).await;
    assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
}

#[tokio::test]
async fn without_the_network_or_room_it_stays_and_says_only_what_matters() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    let had = std::mem::take(&mut *there.offers.lock().unwrap());
    let mut w = there.nova("offline").await;
    there.stays("1.0.0").await;
    assert_eq!(there.info(&mut w).await.stuck, "", "no network is nothing to say");
    *there.offers.lock().unwrap() = had;
    there.how(&json!({"npm": "ENOSPC"}));
    let mut w = there.nova("full").await;
    there.stays("1.0.0").await;
    let info = there.info(&mut w).await;
    assert_eq!((&*info.stuck, &*info.renew), ("There is no room on the disk for version 1.1.0.", ""));
    // They make some, and press "Look again".
    there.how(&json!({}));
    w.send(Up::Get { id: 8, get: Get::Check(health::Part::Agent("made".into())) });
    there.until("1.1.0").await;
    there.until_info(&mut w, |it| it.stuck.is_empty()).await;
}

#[cfg(unix)]
#[tokio::test]
async fn without_rights_one_line_says_so_and_what_to_run() {
    use std::os::unix::fs::PermissionsExt;
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    let below = there.folder().parent().unwrap().parent().unwrap().to_owned();
    fs::set_permissions(&below, fs::Permissions::from_mode(0o555)).unwrap();
    let mut w = there.nova("nova").await;
    there.stays("1.0.0").await;
    let info = there.info(&mut w).await;
    fs::set_permissions(&below, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(info.stuck, "Version 1.1.0 needs an administrator.");
    assert_eq!(info.renew, "sudo npm install --global @made/up@1.1.0");
}

#[tokio::test]
async fn two_novas_at_once_take_it_once() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    let (mut one, mut two) = (there.nova("one").await, there.nova("two").await);
    there.until("1.1.0").await;
    there.stays("1.1.0").await;
    for w in [&mut one, &mut two] {
        let thread = w.thread_with(pick_of("made")).await;
        w.say(thread, "hi").await;
        w.ended(thread, 1).await;
        assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
    }
}

#[tokio::test]
async fn nobody_is_asked_and_nothing_touched_until_a_person_switches_it_on() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    let mut w = there.fresh("nova", Duration::ZERO, "made", &["npm"]).await;
    let id = w.nova.unwrap();
    let quiet = |there: &There| {
        (
            there.looks.load(SeqCst),
            there.asked().len(),
            there.folder().parent().unwrap().parent().unwrap().join(".nova-made-up").exists(),
        )
    };
    there.stays("1.0.0").await;
    assert_eq!(quiet(&there), (0, 0, false));
    w.ok(Act::Renews { id, on: true }).await;
    there.until("1.1.0").await;
    // Off again: what is newer by then is not even looked at.
    w.ok(Act::Renews { id, on: false }).await;
    let (id, had) = (w.nova.unwrap(), there.looks.load(SeqCst));
    there.offers(&[("1.1.0", 900, ""), ("1.2.0", 30, "")]);
    w.send(Up::Get { id: 8, get: Get::Check(health::Part::Agent("made".into())) });
    there.stays("1.1.0").await;
    assert_eq!((there.looks.load(SeqCst), w.thing(id).renews), (had, false));
}

#[tokio::test]
async fn switched_off_a_model_that_needs_a_newer_program_has_a_card_with_one_press() {
    for (more, ends) in [(&[("1.1.0", 1, "")][..], 2), (&[], 1)] {
        let mut there = There::new("old", more);
        let mut w = there.fresh("nova", Duration::ZERO, "made", &[]).await;
        let thread = w.thread_with(pick_of("made")).await;
        w.say(thread, "hi").await;
        w.until("a card", |w| w.decisions.iter().any(|it| it.state == Decided::Open)).await;
        let card = w.decisions.first().unwrap().clone();
        let labels = |card: &Decision| card.choices.iter().map(|it| it.label.clone()).collect::<Vec<_>>();
        assert_eq!(labels(&card)[0], "Update");
        assert!(card.why.contains("requires a newer version"), "{card:?}");
        sleep(Duration::from_millis(500)).await;
        assert_eq!((there.looks.load(SeqCst), there.asked().len(), there.version()), (0, 0, "1.0.0".into()));
        w.ok(card.press(0).unwrap()).await;
        if ends == 2 {
            w.ended(thread, 2).await;
            assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
        } else {
            // There is nothing newer. It says so once more, and does not offer what did not help.
            w.until("the card again", |w| {
                w.decisions.iter().any(|it| it.state == Decided::Open && it.choices.len() == 2)
            })
            .await;
            assert_eq!((w.ends(thread).len(), there.version()), (1, "1.0.0".into()));
        }
        assert!(!w.thing(w.nova.unwrap()).renews, "it was for this program and this once");
    }
}

/// The press on "Update" did nothing while another session worked with the program, and the card that came next had no
/// "Update" and no word about why.
#[tokio::test]
async fn an_update_waits_for_the_session_that_works_with_the_program_and_says_so() {
    for brew in [false, cfg!(unix)] {
        let (mut there, name) = if brew {
            let (there, name) = There::managed(true, ("1.1.0", 30, ""));
            let old = there.at("versions/1.0.0/run.js");
            let place = there.at("root/Caskroom/codex/1.0.0/run.js");
            fs::write(&old, AGENT.replace("HOW", "\"old\"")).unwrap();
            fs::copy(old, place).unwrap();
            (there, name)
        } else {
            (There::new("old", &[("1.1.0", 1, "")]), "made")
        };
        there.tools = true;
        let mut w = there.fresh("nova", Duration::ZERO, name, &[]).await;
        let other = w.thread_with(pick_of("made")).await;
        w.ok(Act::Rename { id: other, name: "The long one".into() }).await;
        let go = there.at("go");
        w.say(other, &format!("hold {}", go.display())).await;
        w.until("the other works", |w| w.busy(other) && !w.words(other).is_empty()).await;
        let thread = w.thread_with(pick_of("made")).await;
        w.say(thread, "hi").await;
        w.until("a card", |w| w.decisions.iter().any(|it| it.state == Decided::Open)).await;
        let card = w.decisions.first().unwrap().clone();
        assert_eq!(card.choices[0].label, "Update");
        w.ok(card.press(0).unwrap()).await;
        let waits = |it: &Decision| it.state == Decided::Open && it.title == "Made is at work in another session";
        w.until("who works with it", |w| w.decisions.iter().any(waits)).await;
        let card = w.decisions.iter().find(|it| waits(it)).unwrap();
        assert_eq!(card.choices[0].label, "Update");
        assert!(card.why.contains("The long one"), "{}", card.why);
        assert!(w.busy(other), "nothing of it is stopped");
        assert_eq!(w.ends(thread).len(), 1);
        fs::write(&go, "").unwrap();
        w.ended(other, 1).await;
        // By itself, without one more press.
        w.ended(thread, 2).await;
        assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
        assert!(w.decisions.iter().all(|it| it.state != Decided::Open), "{:?}", w.decisions);
    }
}

/// Somebody runs it in a terminal of their own.
#[tokio::test]
async fn an_update_waits_for_a_program_outside_nova_and_one_can_let_it_be() {
    let mut there = There::new("old", &[("1.1.0", 1, "")]);
    let mut w = there.fresh("nova", Duration::ZERO, "made", &[]).await;
    let mut run = Command::new("node");
    run.arg(there.folder().join("run.js")).stdin(Stdio::piped()).stdout(Stdio::null());
    let run = Runs(run.spawn().unwrap());
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, "hi").await;
    w.until("a card", |w| w.decisions.iter().any(|it| it.state == Decided::Open)).await;
    let card = w.decisions.first().unwrap().clone();
    w.ok(card.press(0).unwrap()).await;
    let outside = |it: &Decision| it.state == Decided::Open && it.title == "Made runs outside Nova";
    w.until("it says so", |w| w.decisions.iter().any(outside)).await;
    let card = w.decisions.iter().find(|it| outside(it)).unwrap().clone();
    let looks = nova_host::LOOKS.load(SeqCst);
    sleep(Duration::from_secs(6)).await;
    let looks = nova_host::LOOKS.load(SeqCst) - looks;
    assert!((1..=2).contains(&looks), "every 5 s, and it was {looks} times in 6");
    w.ok(card.press(1).unwrap()).await;
    drop(run);
    sleep(Duration::from_secs(7)).await;
    assert_eq!((there.version(), w.ends(thread).len()), ("1.0.0".into(), 1), "the person let it be");
}

#[tokio::test]
async fn a_model_that_needs_a_newer_program_gets_it_and_the_message_goes_again() {
    // The new one is of an hour ago, and Nova would not look before tomorrow.
    let mut there = There::new("old", &[("1.1.0", 1, "")]);
    let mut w = there.nova_after("nova", Duration::from_secs(600)).await;
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, "hi").await;
    w.ended(thread, 2).await;
    assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
    assert!(w.decisions.is_empty(), "{:?}", w.decisions);
}

/// The first turn of a program begins with a look at it, and that is no work of anybody.
#[tokio::test]
async fn a_look_that_is_still_at_work_does_not_keep_the_newer_program_away() {
    let mut there = There::new("old", &[("1.1.0", 1, "")]);
    there.slow = Duration::from_secs(1);
    let mut w = there.nova_after("nova", Duration::from_secs(600)).await;
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, "hi").await;
    w.ended(thread, 2).await;
    assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
    assert!(w.decisions.is_empty(), "{:?}", w.decisions);
}

#[tokio::test]
async fn when_there_is_nothing_newer_it_comes_before_the_person_once() {
    let mut there = There::new("old", &[]);
    let mut w = there.nova_after("nova", Duration::from_secs(600)).await;
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, "hi").await;
    w.until("a card", |w| !w.decisions.is_empty()).await;
    assert_eq!(w.ends(thread).len(), 1);
}

#[cfg(unix)]
#[tokio::test]
async fn handover_waits_for_a_live_cli_exchange() {
    let (mut there, name) = There::managed(true, ("1.1.0", 30, ""));
    let pause = there.at("pause");
    fs::write(&pause, "").unwrap();
    there.how(&json!({"offers": "1.1.0", "pause": pause}));
    let _w = there.nova_with("nova", Duration::ZERO, name, &[]).await;
    tokio::time::timeout(crate::desk::LONG_ENOUGH, async {
        while !there.at("swapping").exists() {
            sleep(Duration::from_millis(20)).await
        }
    })
    .await
    .unwrap();
    assert!(!there.at(name).exists());
    let mut asks = crate::leave::Asks::of(&there.at("nova"), &there.at("agent.js")).await;
    let answer = asks.hears().await;
    fs::remove_file(pause).unwrap();
    assert_eq!(answer, Stays::Until { threads: 1, terminals: 0 });
    asks.until(Stays::Leaves).await;
    assert_eq!(there.says(name), "made 1.1.0");
    assert!(!there.at("nova/before/made").exists());
}

/// Brew names nothing when all is new. That ended the task that looks for updates, and nothing was brought any more.
#[cfg(unix)]
#[tokio::test]
async fn one_that_brew_has_nothing_newer_for_holds_up_no_other() {
    let (mut there, name) = There::managed(true, ("1.0.0", 30, ""));
    there.offers(&[("1.1.0", 30, "")]);
    // What is known of a program is kept under its name, and the other one is called `made`.
    there.agent = "codex";
    let _w = there.nova_with("nova", Duration::ZERO, name, &["made"]).await;
    there.until("1.1.0").await;
    there.stays("1.1.0").await;
    let of_brew = there.asked().iter().filter(|it| it.contains("--cask")).count();
    // One look a day is also there where nobody wants updates, and it was so until this window said otherwise.
    assert!((1..=2).contains(&of_brew), "{:?}", there.asked());
    assert_eq!(there.says(name), "made 1.0.0", "it stays as it is");
}

#[cfg(unix)]
#[tokio::test]
async fn brew_brings_a_newer_one_itself() {
    let (mut there, name) = There::managed(true, ("1.1.0", 30, ""));
    let mut w = there.nova_with("nova", Duration::ZERO, name, &[]).await;
    let asked = there.until_upgraded().await;
    there.until_says(name, "made 1.1.0").await;
    there.until_info(&mut w, |it| it.renewed.is_some()).await;
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, "hi").await;
    w.ended(thread, 1).await;
    assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
    assert_eq!(there.asked().len(), asked, "once");
    assert_eq!(
        there.asked()[asked - 3..],
        ["outdated --cask --greedy --json=v2 codex", "fetch --cask codex", "upgrade --cask codex"]
    );
    assert!(!there.at("nova/before/made").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn what_brew_threw_away_comes_back_when_the_new_one_is_bad_or_it_stops_halfway() {
    for (how, manager) in [("dead", Value::Null), ("", json!("Error: it broke in the middle"))] {
        let (mut there, name) = There::managed(true, ("1.1.0", 30, how));
        there.how(&json!({"offers": "1.1.0", "manager": manager}));
        let mut w = there.nova_with("nova", Duration::ZERO, name, &[]).await;
        let asked = there.until_upgraded().await;
        there.until_says(name, "made 1.0.0").await;
        sleep(Duration::from_millis(1_000)).await;
        assert_eq!((there.says(name), there.asked().len()), ("made 1.0.0".into(), asked), "not again and again");
        let thread = w.thread_with(pick_of("made")).await;
        w.say(thread, "hi").await;
        w.ended(thread, 1).await;
        assert_eq!(w.words(thread), ["1.0.0 heard hi"]);
    }
}

#[cfg(windows)]
#[tokio::test]
async fn scoop_brings_a_newer_gh_when_nobody_runs_it() {
    let (mut there, name) = There::managed(false, ("1.1.0", 30, ""));
    let mut run = Command::new("node");
    run.arg(there.at("scoop/apps/gh/current/run.js")).stdin(Stdio::piped()).stdout(Stdio::null());
    let run = Runs(run.spawn().unwrap());
    let _w = there.nova_with("nova", Duration::ZERO, "nothing", &["gh"]).await;
    sleep(Duration::from_millis(1_500)).await;
    assert_eq!((there.says(name), there.asked()), ("made 1.0.0".into(), vec![]), "nobody even asks for it");
    drop(run);
    there.until_asked(3).await;
    there.until_says(name, "made 1.1.0").await;
    assert_eq!(there.asked(), ["update", "download gh", "update gh"]);
}

#[cfg(windows)]
#[tokio::test]
async fn a_reset_that_failed_at_start_is_tried_again_until_the_program_works() {
    let (mut there, name) = There::managed(false, ("1.1.0", 30, ""));
    fs::write(there.at("versions/1.1.0/run.js"), "process.exit(1)").unwrap();
    there.how(&json!({"offers": "1.1.0", "locked": true}));
    let mut w = there.nova_with("nova", Duration::ZERO, "nothing", &["gh"]).await;
    let reset = "reset gh@1.0.0";
    there.until_asked(4).await;
    assert_eq!(there.asked(), ["update", "download gh", "update gh", reset]);
    // Finishing this exchange must not need another update or another visit to the registry.
    w.ok(Act::Renews { id: w.nova.unwrap(), on: false }).await;
    drop(w);
    there.runs.clear();
    let looks = there.looks.load(SeqCst);
    let mut w = there.fresh("nova", Duration::from_secs(60), "made", &["gh"]).await;
    there.until_asked(5).await;
    // Looking at the agent takes the read lock after the failed exchange.
    assert_eq!(there.info(&mut w).await.version.as_deref(), Some("1.0.0"));
    assert_eq!(there.asked()[4..], [reset]);
    assert_eq!(there.says(name), "");
    drop(w);
    there.runs.clear();

    let mut w = there.fresh("nova", Duration::from_secs(3), "made", &["gh"]).await;
    there.until_asked(6).await;
    assert_eq!(there.info(&mut w).await.version.as_deref(), Some("1.0.0"));
    assert_eq!(there.asked()[5..], [reset], "the first failed repair forgot what it had to restore");
    there.how(&json!({"offers": "1.1.0"}));
    there.until_asked(7).await;
    there.until_says(name, "made 1.0.0").await;
    assert_eq!(there.asked()[6..], [reset]);
    assert_eq!(there.looks.load(SeqCst), looks);
    assert!(!w.thing(w.nova.unwrap()).renews);
}

#[cfg(windows)]
#[tokio::test]
async fn a_bad_gh_goes_back_and_one_of_an_hour_is_left() {
    let (mut there, name) = There::managed(false, ("1.1.0", 30, "dead"));
    let _w = there.nova_with("nova", Duration::ZERO, "nothing", &["gh"]).await;
    there.until_asked(4).await;
    assert_eq!(there.asked(), ["update", "download gh", "update gh", "reset gh@1.0.0"]);
    there.until_says(name, "made 1.0.0").await;

    let (mut there, name) = There::managed(false, ("1.1.0", 1, ""));
    let _w = there.nova_with("nova", Duration::ZERO, "nothing", &["gh"]).await;
    sleep(Duration::from_millis(2_000)).await;
    assert_eq!((there.says(name), there.asked()), ("made 1.0.0".into(), vec!["update".into()]));
}

/// How a server is started after a day, that the person added with `line`. The newest is of an hour ago, and the one before it
/// is like `how`. All that was started stands in `asked`.
async fn a_day_with(line: &str, how: &str) -> (There, Server) {
    let mut there = There::new("", &[("1.1.0", 30, how), ("1.2.0", 1, "")]);
    there.how(&json!({"1.0.0": "", "1.1.0": how, "1.2.0": "", "newest": "1.2.0"}));
    fs::write(there.at("launches.js"), LAUNCHES).unwrap();
    for name in ["npx", "uvx"] {
        process::choose(Path::new(name), Some(there.starts(name, &there.at("launches.js"))));
    }
    let mut w = there.nova_with("nova", Duration::from_secs(3), "nothing", &[]).await;
    w.send(Up::Get { id: 9, get: Get::Server(servers::AskServer::Add { text: line.into(), mail: false }) });
    w.until("it works", |w| w.servers.values().any(|it| it.works == servers::Works::Yes)).await;
    sleep(Duration::from_millis(3_500)).await;
    let id = *w.servers.keys().next().unwrap();
    let rev = w.servers[&id].rev;
    w.ok(Act::Server(servers::DoServer::Try { id })).await;
    w.until("it works again", |w| w.servers[&id].rev > rev && w.servers[&id].works == servers::Works::Yes).await;
    let it = w.servers[&id].clone();
    (there, it)
}

#[tokio::test]
async fn a_server_gets_a_version_that_is_public_for_a_day() {
    for (line, bare, named) in
        [("npx -y shop-mcp", "-y shop-mcp", "-y shop-mcp@1.1.0"), ("uvx shop-mcp", "shop-mcp", "shop-mcp@1.1.0")]
    {
        let (there, it) = a_day_with(line, "").await;
        assert_eq!(there.asked(), [bare, named, named]);
        let servers::Reach::Program { command, args } = &it.reach else { panic!() };
        assert_eq!(format!("{command} {}", args.join(" ")), line, "what the person said stands as it was");
    }
}

#[tokio::test]
async fn a_server_that_lost_a_tool_or_does_not_start_is_left() {
    let (there, it) = a_day_with("npx -y shop-mcp", "less").await;
    assert_eq!(there.asked(), ["-y shop-mcp", "-y shop-mcp@1.1.0", "-y shop-mcp"]);
    assert_eq!(it.tools.len(), 2);
    let (there, _) = a_day_with("npx -y shop-mcp", "dead").await;
    assert_eq!(there.asked(), ["-y shop-mcp", "-y shop-mcp@1.1.0", "-y shop-mcp", "-y shop-mcp"]);
}

#[tokio::test]
async fn a_version_that_the_person_named_stays() {
    let (there, _) = a_day_with("npx -y shop-mcp@1.0.0", "").await;
    assert_eq!(there.asked(), ["-y shop-mcp@1.0.0", "-y shop-mcp@1.0.0"]);
}

pub(super) fn fake_update() -> (Renews, impl Fn() -> String) {
    let there = There::new("old", &[("1.1.0", 1, "")]);
    let registry = there.registry;
    let renews = Renews { registry, github: registry, python: registry, tools: &[], ..Renews::default() };
    (renews, move || there.version())
}
