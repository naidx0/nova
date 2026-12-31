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
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};
use tokio::time::sleep;

const HOUR: i64 = 3_600_000;
<<<<<<< the-base
/// Instead of what there is to be had: nobody answers there.
const AWAY: &str = "away";
/// Until then nobody looks for newer ones unless somebody asks for it.
const LATER: Duration = Duration::from_secs(600);
||||||| d0ad81d337
=======
/// Until then nobody looks for newer ones unless somebody asks for it.
const LATER: Duration = Duration::from_secs(600);
>>>>>>> as-it-was

/// Says its version, and speaks the protocol of agents. What a version does otherwise stands in `HOW`. Its `usage` takes until
/// a file is there. A message `ran X` is for a command that has ended, and `runs X` for one that goes on until there is that file.
const AGENT: &str = r#"#!/usr/bin/env node
const { version } = require("./package.json"), how = HOW;
const fs = require("fs"), its = process.argv[1], [word, until] = process.argv.slice(2);
const waits = (is, ms) => { for (const end = Date.now() + ms; is() && Date.now() < end;) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 20); };
if (how === "gone") process.exit(1);
if (word === "usage") { fs.writeFileSync(until + ".began", ""); waits(() => !fs.existsSync(until), 60000); fs.writeFileSync(until + ".done", ""); process.exit(0); }
if (process.argv.includes("--version")) {
  const placed = !__dirname.includes(".nova-");
  if (how === "late" && placed) waits(() => true, 10000);
  console.log(how === "dead" || (how === "moved" && placed) ? "oh no" : "made " + version);
  process.exit(0);
}
let heard = 0;
const say = (it) => console.log(JSON.stringify({ jsonrpc: "2.0", ...it }));
const runs = 'const fs = require("fs"), go = process.argv[1]; setInterval(() => { if (fs.existsSync(go)) { fs.writeFileSync(go + ".done", ""); process.exit(); } }, 50);';
require("readline").createInterface({ input: process.stdin }).on("line", async (line) => {
  const { id, method, params } = JSON.parse(line);
  if (how === "dumb") return;
<<<<<<< the-base
  // Says nothing until this file is there, as one that needs the network.
  if (how.endsWith("/far") && !fs.existsSync(how)) return;
  // It says its version, and has no talk until then. The first no waits until the test has taken the network away.
  if (how.endsWith("/talk") && method === "session/new") waits(() => !fs.existsSync(how + ".away"), 15000);
  if (how.endsWith("/talk") && method !== "initialize" && !fs.existsSync(how)) return id === undefined ? undefined : say({ id, error: { code: 1, message: "not now" } });
  if (method === "initialize") say({ id, result: { protocolVersion: 1, agentInfo: { version: how === "odd" ? how : version }, agentCapabilities: {} } });
  if (method === "session/new") say({ id, result: { sessionId: "s", configOptions: [{ id: "mode", category: "mode", currentValue: its.includes("devin") ? "accept-edits" : "default", options: [] }] } });
||||||| d0ad81d337
  if (method === "initialize") say({ id, result: { protocolVersion: 1, agentInfo: { version }, agentCapabilities: {} } });
  if (method === "session/new") say({ id, result: { sessionId: "s" } });
=======
  if (method === "initialize") say({ id, result: { protocolVersion: 1, agentInfo: { version: how === "odd" ? how : version }, agentCapabilities: {} } });
  if (method === "session/new") say({ id, result: { sessionId: "s", configOptions: [{ id: "mode", category: "mode", currentValue: its.includes("devin") ? "accept-edits" : "default", options: [] }] } });
>>>>>>> as-it-was
  if (method !== "session/prompt") return;
  const text = params.prompt.at(-1).text, [does, file] = text.split(" "), run = [process.execPath, "-e", runs, file];
  heard += 1;
  if (how === "old" && !text.startsWith("hold ")) return say({ id, error: { code: 1, message: "The 'x' model requires a newer version of Made. Please upgrade to the latest version and try again." } });
  if (does === "runs") require("child_process").spawn(run[0], run.slice(1), { detached: true, stdio: "ignore", windowsHide: true }).unref();
  if (does === "runs" || does === "ran") say({ method: "session/update", params: { sessionId: "s", update: { sessionUpdate: "tool_call", toolCallId: "c" + heard, title: "a command", kind: "execute", status: "completed", rawInput: { command: run.join(" ") } } } });
  const reply = version + " heard " + (text === "times" ? heard : text) + (word ? " as " + word : "");
  say({ method: "session/update", params: { sessionId: "s", update: { sessionUpdate: "agent_message_chunk", content: { type: "text", text: reply } } } });
  while (text.startsWith("hold ") && !fs.existsSync(text.slice(5))) await new Promise(resolve => setTimeout(resolve, 20));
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
if (how.late) require("child_process").spawn(process.execPath, ["-e", "setTimeout(() => {}, +process.argv[2])", how.late, how.lives], { detached: true, stdio: "ignore" }).unref();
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

/// One that never says anything. It leaves a sign when a session starts it.
const SILENT: &str = r#"#!/usr/bin/env node
if (process.env.NOVA_SESSION) require("fs").writeFileSync(__filename + ".began", "");
setInterval(() => {}, 1000);
"#;

/// The made-up agent, with as many accounts as one wants. Its one program stands behind all of them.
<<<<<<< the-base
struct Several {
    it: Acp,
    /// How long it takes to say how it is.
    slow: Duration,
    /// What is used of its plan its program says only once this file is there.
    usage: PathBuf,
    breaks: Arc<Breaks>,
}

/// Whoever reads what an agent says of itself breaks as long as this is so, and each time at the words `odd`.
#[derive(Default)]
struct Breaks {
    now: AtomicBool,
    times: AtomicUsize,
}

impl Breaks {
    fn at(&self, version: Option<&str>) {
        if self.now.load(SeqCst) || version == Some("odd") {
            self.times.fetch_add(1, SeqCst);
            panic!("this one breaks whoever reads it");
        }
    }
}

/// The installer and the `update` of each of the six makers in one, each with the files and links that it really has. It
/// throws the one before away at once, which the worst of them could do. What it is told to break stands in `how`.
/// Windows starts no file by its first line, so there `starts.exe` stands before each: see `desk/starts.rs`.
const MAKER: &str = r#"
const fs = require("fs"), path = require("path"), at = (it) => path.join(__dirname, "their", it), win = process.platform === "win32";
const all = win ? {
  claude: [() => ".local/bin/claude.exe"],
  codex: [(v) => `.codex/packages/standalone/releases/${v}/bin/codex.exe`, [".codex/packages/standalone/current", (v) => `releases/${v}`], ["AppData/Local/Programs/OpenAI/Codex/bin", () => "../../../../../.codex/packages/standalone/current/bin"]],
  antigravity: [() => "AppData/Local/agy/bin/agy.exe"],
  grok: [() => ".grok/bin/grok.exe"],
  devin: [() => "AppData/Local/devin/cli/bin/devin.exe"],
  omp: [() => "AppData/Local/omp/omp.exe"],
} : {
  claude: [(v) => `.local/share/claude/versions/${v}`, [".local/bin/claude", (v) => `../share/claude/versions/${v}`]],
  codex: [(v) => `.codex/packages/standalone/releases/${v}/bin/codex`, [".codex/packages/standalone/current", (v) => `releases/${v}`], [".local/bin/codex", () => "../../.codex/packages/standalone/current/bin/codex"]],
  antigravity: [() => ".local/bin/agy"],
  grok: [(v) => `.grok/downloads/agent-host-${v}`, [".grok/bin/grok", (v) => `../downloads/agent-host-${v}`]],
  devin: [(v) => `.local/share/devin/cli/_versions/${v}/bin/devin`, [".local/share/devin/cli/_versions/current", (v) => v], [".local/bin/devin", () => "../share/devin/cli/_versions/current/bin/devin"]],
  omp: [() => ".local/bin/omp"],
};
// Windows takes away none that runs, but gives it another name.
const goes = (it) => win ? fs.renameSync(it, `${it}.${Date.now()}`) : fs.rmSync(it);
exports.puts = (agent, version, before) => {
  const how = JSON.parse(fs.readFileSync(path.join(__dirname, "how"))), [file, ...links] = all[agent];
  const text = fs.readFileSync(path.join(__dirname, "agent.js"), "utf8").replace('require("./package.json")', JSON.stringify({ version })).replace("HOW", JSON.stringify(how[version] ?? ""));
  const word = `if (process.argv[2] === "update") { require(${JSON.stringify(__filename)}).update(${JSON.stringify(agent)}, version); process.exit(0); }
`;
  const notes = `fs.appendFileSync(${JSON.stringify(path.join(__dirname, "starts"))}, process.argv.slice(2).join(" ") + "\\n");`;
  const lines = text.split("\n"), its = at(file(version)), code = [...lines.slice(0, 3), notes, word, ...lines.slice(3)];
  const starts = () => Buffer.concat([fs.readFileSync(path.join(__dirname, "starts.exe")), Buffer.from("\n// starts\n" + code.slice(1).join("\n"))]);
  fs.mkdirSync(path.dirname(its), { recursive: true });
  fs.writeFileSync(its + ".new", win ? starts() : code.join("\n"), { mode: 0o755 });
  if (win && fs.existsSync(its)) goes(its);
  fs.renameSync(its + ".new", its);
  for (const [link, to] of links) {
    fs.mkdirSync(path.dirname(at(link)), { recursive: true });
    try { fs.unlinkSync(at(link)); } catch {}
    fs.symlinkSync(to(version), at(link), "junction");
  }
  if (before && before !== version && file(before) !== file(version)) goes(at(file(before)));
};
exports.update = (agent, has) => {
  fs.appendFileSync(path.join(__dirname, "asked"), `${agent} update
`);
  const how = JSON.parse(fs.readFileSync(path.join(__dirname, "how")));
  if (how.stops) {
    goes(at(all[agent][0](has)));
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 5000);
    process.exit(1);
  }
  if (how.fails) { console.error(how.fails); process.exit(1); }
  if (how.newest) exports.puts(agent, how.newest, has);
};
if (require.main === module) exports.puts(process.argv[2], process.argv[3], process.argv[4]);
"#;

/// Its name, where a shell finds it, there and on Windows, and what its maker's page says of a version.
type Six = (&'static str, [&'static str; 2], &'static str);

const SIX: [Six; 6] = [
    ("claude", [".local/bin/claude", ".local/bin/claude.exe"], "VERSION\n"),
    (
        "codex",
        [".local/bin/codex", "AppData/Local/Programs/OpenAI/Codex/bin/codex.exe"],
        r#"{"tag_name": "rust-vVERSION", "assets": []}"#,
    ),
    (
        "antigravity",
        [".local/bin/agy", "AppData/Local/agy/bin/agy.exe"],
        r#"{"version": "VERSION", "url": "https://example.com"}"#,
    ),
    ("grok", [".grok/bin/grok", ".grok/bin/grok.exe"], "VERSION"),
    (
        "devin",
        [".local/bin/devin", "AppData/Local/devin/cli/bin/devin.exe"],
        r#"{"version": "VERSION", "platforms": {}}"#,
    ),
    ("omp", [".local/bin/omp", "AppData/Local/omp/omp.exe"], r#"{"build": {"product": "omp", "version": "VERSION"}}"#),
];
||||||| d0ad81d337
/// `1`: how long it takes to say how it is.
struct Several(Acp, Duration);
=======
struct Several {
    it: Acp,
    /// How long it takes to say how it is.
    slow: Duration,
    /// What is used of its plan its program says only once this file is there.
    usage: PathBuf,
    breaks: Arc<Breaks>,
}

/// Whoever reads what an agent says of itself breaks as long as this is so, and each time at the words `odd`.
#[derive(Default)]
struct Breaks {
    now: AtomicBool,
    times: AtomicUsize,
}

impl Breaks {
    fn at(&self, version: Option<&str>) {
        if self.now.load(SeqCst) || version == Some("odd") {
            self.times.fetch_add(1, SeqCst);
            panic!("this one breaks whoever reads it");
        }
    }
}

/// The installer and the `update` of each of the six makers in one, each with the files and links that it really has. It
/// throws the one before away at once, which the worst of them could do. What it is told to break stands in `how`.
/// Windows starts no file by its first line, so there `starts.exe` stands before each: see `desk/starts.rs`.
const MAKER: &str = r#"
const fs = require("fs"), path = require("path"), at = (it) => path.join(__dirname, "their", it), win = process.platform === "win32";
const all = win ? {
  claude: [() => ".local/bin/claude.exe"],
  codex: [(v) => `.codex/packages/standalone/releases/${v}/bin/codex.exe`, [".codex/packages/standalone/current", (v) => `releases/${v}`], ["AppData/Local/Programs/OpenAI/Codex/bin", () => "../../../../../.codex/packages/standalone/current/bin"]],
  antigravity: [() => "AppData/Local/agy/bin/agy.exe"],
  grok: [() => ".grok/bin/grok.exe"],
  devin: [() => "AppData/Local/devin/cli/bin/devin.exe"],
  omp: [() => "AppData/Local/omp/omp.exe"],
} : {
  claude: [(v) => `.local/share/claude/versions/${v}`, [".local/bin/claude", (v) => `../share/claude/versions/${v}`]],
  codex: [(v) => `.codex/packages/standalone/releases/${v}/bin/codex`, [".codex/packages/standalone/current", (v) => `releases/${v}`], [".local/bin/codex", () => "../../.codex/packages/standalone/current/bin/codex"]],
  antigravity: [() => ".local/bin/agy"],
  grok: [(v) => `.grok/downloads/agent-host-${v}`, [".grok/bin/grok", (v) => `../downloads/agent-host-${v}`]],
  devin: [(v) => `.local/share/devin/cli/_versions/${v}/bin/devin`, [".local/share/devin/cli/_versions/current", (v) => v], [".local/bin/devin", () => "../share/devin/cli/_versions/current/bin/devin"]],
  omp: [() => ".local/bin/omp"],
};
// Windows takes away none that runs, but gives it another name.
const goes = (it) => win ? fs.renameSync(it, `${it}.${Date.now()}`) : fs.rmSync(it);
exports.puts = (agent, version, before) => {
  const how = JSON.parse(fs.readFileSync(path.join(__dirname, "how"))), [file, ...links] = all[agent];
  const text = fs.readFileSync(path.join(__dirname, "agent.js"), "utf8").replace('require("./package.json")', JSON.stringify({ version })).replace("HOW", JSON.stringify(how[version] ?? ""));
  const word = `if (process.argv[2] === "update") { require(${JSON.stringify(__filename)}).update(${JSON.stringify(agent)}, version); process.exit(0); }
`;
  const lines = text.split("\n"), its = at(file(version)), code = [...lines.slice(0, 2), word, ...lines.slice(2)];
  const starts = () => Buffer.concat([fs.readFileSync(path.join(__dirname, "starts.exe")), Buffer.from("\n// starts\n" + code.slice(1).join("\n"))]);
  fs.mkdirSync(path.dirname(its), { recursive: true });
  fs.writeFileSync(its + ".new", win ? starts() : code.join("\n"), { mode: 0o755 });
  if (win && fs.existsSync(its)) goes(its);
  fs.renameSync(its + ".new", its);
  for (const [link, to] of links) {
    fs.mkdirSync(path.dirname(at(link)), { recursive: true });
    try { fs.unlinkSync(at(link)); } catch {}
    fs.symlinkSync(to(version), at(link), "junction");
  }
  if (before && before !== version && file(before) !== file(version)) goes(at(file(before)));
};
exports.update = (agent, has) => {
  fs.appendFileSync(path.join(__dirname, "asked"), `${agent} update
`);
  const how = JSON.parse(fs.readFileSync(path.join(__dirname, "how")));
  if (how.stops) {
    goes(at(all[agent][0](has)));
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 5000);
    process.exit(1);
  }
  if (how.fails) { console.error(how.fails); process.exit(1); }
  if (how.newest) exports.puts(agent, how.newest, has);
  const works = 'const go = process.argv[2]; setInterval(() => { if (require("fs").existsSync(go)) process.exit(); }, 50); setTimeout(() => process.exit(), 120000);';
  if (how.until) require("child_process").spawn(process.execPath, ["-e", works, at(all[agent][0](how.newest)), how.until], { detached: true, stdio: "ignore", windowsHide: true }).unref();
};
if (require.main === module) exports.puts(process.argv[2], process.argv[3], process.argv[4]);
"#;

/// Its name, where a shell finds it, there and on Windows, and what its maker's page says of a version.
type Six = (&'static str, [&'static str; 2], &'static str);

const SIX: [Six; 6] = [
    ("claude", [".local/bin/claude", ".local/bin/claude.exe"], "VERSION\n"),
    (
        "codex",
        [".local/bin/codex", "AppData/Local/Programs/OpenAI/Codex/bin/codex.exe"],
        r#"{"tag_name": "rust-vVERSION", "assets": []}"#,
    ),
    (
        "antigravity",
        [".local/bin/agy", "AppData/Local/agy/bin/agy.exe"],
        r#"{"version": "VERSION", "url": "https://example.com"}"#,
    ),
    ("grok", [".grok/bin/grok", ".grok/bin/grok.exe"], "VERSION"),
    (
        "devin",
        [".local/bin/devin", "AppData/Local/devin/cli/bin/devin.exe"],
        r#"{"version": "VERSION", "platforms": {}}"#,
    ),
    ("omp", [".local/bin/omp", "AppData/Local/omp/omp.exe"], r#"{"build": {"product": "omp", "version": "VERSION"}}"#),
];
>>>>>>> as-it-was

impl Agent for Several {
    fn name(&self) -> &str {
<<<<<<< the-base
        self.it.name()
    }

    fn label(&self) -> String {
        self.it.label()
    }

    fn program(&self) -> Option<&Path> {
        self.it.program()
    }

    fn at(&self, home: &Path) -> Option<Arc<dyn Agent>> {
        let mut agent = self.it.clone();
        agent.args.push(home.file_name().unwrap_or_default().to_string_lossy().into_owned());
        Some(Arc::new(Second(agent)))
    }

    fn who(&self, key: nova_agents::Key) -> Later<'_, Option<health::Who>> {
        Box::pin(async move { nova_agents::who(key, &json!("ada"), &json!("one"), &Value::Null) })
    }

    fn look(&self) -> Later<'_, AgentInfo> {
        Box::pin(async {
            let mut info = self.it.look().await;
            self.breaks.at(info.version.as_deref());
            sleep(self.slow).await;
            if let Some(version) = info.version.as_ref().filter(|it| self.it.name != "made" && !it.is_empty()) {
                let id = format!("model of {version}");
                info.models = vec![ModelInfo { label: id.clone(), id, efforts: vec![], usual: None, is: None }];
            }
            info
        })
    }

    fn opens(&self, folder: PathBuf, slashes: bool) -> Later<'_, Option<nova_agents::Opened>> {
        self.it.opens(folder, slashes)
    }

    fn plan(&self) -> Later<'_, Option<health::Used>> {
        Box::pin(async {
            let (it, until) = (process::find(self.it.program()?)?, self.usage.display().to_string());
            it.prints(&["usage", &until], &std::env::temp_dir(), &[], Duration::from_secs(60)).await;
            None
        })
    }

    fn start(&self, start: Start) -> Later<'_, Session> {
        self.it.start(start)
    }
}

/// The same program with another account. It says who that is, as those with several do.
struct Second(Acp);

impl Agent for Second {
    fn name(&self) -> &str {
        self.0.name()
||||||| d0ad81d337
        self.0.name()
=======
        self.it.name()
>>>>>>> as-it-was
    }

    fn label(&self) -> String {
        self.it.label()
    }

    fn program(&self) -> Option<&Path> {
        self.it.program()
    }

<<<<<<< the-base
    fn who(&self, key: nova_agents::Key) -> Later<'_, Option<health::Who>> {
        Box::pin(async move { nova_agents::who(key, &json!("kim"), &json!("two"), &Value::Null) })
||||||| d0ad81d337
    fn at(&self, home: &Path) -> Option<Arc<dyn Agent>> {
        let mut agent = self.0.clone();
        agent.args.push(home.file_name().unwrap_or_default().to_string_lossy().into_owned());
        Some(Arc::new(agent))
=======
    fn at(&self, home: &Path) -> Option<Arc<dyn Agent>> {
        let mut agent = self.it.clone();
        agent.args.push(home.file_name().unwrap_or_default().to_string_lossy().into_owned());
        Some(Arc::new(agent))
>>>>>>> as-it-was
    }

    fn look(&self) -> Later<'_, AgentInfo> {
<<<<<<< the-base
        self.0.look()
||||||| d0ad81d337
        Box::pin(async {
            let info = self.0.look().await;
            sleep(self.1).await;
            info
        })
=======
        Box::pin(async {
            let mut info = self.it.look().await;
            self.breaks.at(info.version.as_deref());
            sleep(self.slow).await;
            if let Some(version) = info.version.as_ref().filter(|it| self.it.name != "made" && !it.is_empty()) {
                let id = format!("model of {version}");
                info.models =
                    vec![ModelInfo { label: id.clone(), id, efforts: vec![], usual: None, is: None, here: None }];
            }
            info
        })
>>>>>>> as-it-was
    }

    fn opens(&self, folder: PathBuf, slashes: bool) -> Later<'_, Option<nova_agents::Opened>> {
        self.it.opens(folder, slashes)
    }

    fn plan(&self) -> Later<'_, Option<health::Used>> {
        Box::pin(async {
            let (it, until) = (process::find(self.it.program()?)?, self.usage.display().to_string());
            it.prints(&["usage", &until], &std::env::temp_dir(), &[], Duration::from_secs(60)).await;
            None
        })
    }

    fn plan(&self) -> Later<'_, Option<health::Used>> {
        self.0.plan()
    }

    fn start(&self, start: Start) -> Later<'_, Session> {
        self.it.start(start)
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
<<<<<<< the-base
    breaks: Arc<Breaks>,
    limits: Limits,
    /// How often Nova looks whether something is due.
    pause: Duration,
    /// Another agent stands beside it, with a program of its own.
    other: Option<&'static str>,
||||||| d0ad81d337
=======
    breaks: Arc<Breaks>,
    limits: Limits,
    /// Another agent stands beside it, with a program of its own.
    other: Option<&'static str>,
>>>>>>> as-it-was
    agent: &'static str,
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
                if doc == AWAY {
                    continue;
                }
                let (status, said) = match asked.split(' ').nth(1) {
                    _ if doc.is_null() => (500, String::new()),
                    Some(at) if at.starts_with("/makers/") => {
                        (200, doc["makers"].as_str().unwrap_or_default().to_owned())
                    }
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
<<<<<<< the-base
        let limits = Limits { idle: Duration::from_millis(1_500), ..Limits::default() };
        let it = Self {
            home,
            offers,
            registry,
            looks,
            slow: Duration::ZERO,
            breaks: Arc::default(),
            limits,
            pause: Duration::from_millis(100),
            other: None,
            agent: "made",
            runs: vec![],
        };
||||||| d0ad81d337
        let it =
            Self { home, offers, registry, looks, slow: Duration::ZERO, agent: "made", tools: false, runs: vec![] };
=======
        let limits = Limits { idle: Duration::from_millis(1_500), ..Limits::default() };
        let it = Self {
            home,
            offers,
            registry,
            looks,
            slow: Duration::ZERO,
            breaks: Arc::default(),
            limits,
            other: None,
            agent: "made",
            runs: vec![],
        };
>>>>>>> as-it-was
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

    /// Version 1.0.0 of one of the six is here by the installer of its maker, whose page now says 1.1.0. Also: where it is.
    fn by_its_maker((agent, ways, page): Six, how: &Value) -> (Self, String) {
        let mut it = Self::new("", &[]);
        it.agent = agent;
        fs::write(it.at("maker.js"), MAKER).unwrap();
        #[cfg(windows)]
        fs::copy(env!("CARGO_BIN_EXE_pretend-starts"), it.at("starts.exe")).unwrap();
        it.how(&json!({}));
        it.their_maker_puts("1.0.0", "");
        it.how(how);
        *it.offers.lock().unwrap() = json!({"makers": page.replace("VERSION", "1.1.0")});
        let way: PathBuf = it.at("their").join(ways[usize::from(cfg!(windows))]).components().collect();
        (it, way.display().to_string())
    }

    /// Its maker does that by itself.
    fn their_maker_puts(&self, version: &str, before: &str) {
        let done = Command::new("node").arg(self.at("maker.js")).args([self.agent, version, before]).status();
        assert!(done.unwrap().success());
    }

    /// What this program says of itself, as a shell would start it.
    fn says(&self, name: &str) -> String {
        let file = self.at(if name == "gh" { "scoop/apps/gh/current/run.js" } else { "root/bin/codex" });
        let said = Command::new("node").arg(file).arg("--version").output().unwrap();
        String::from_utf8_lossy(&said.stdout).trim().into()
    }

    async fn until_there(&self, file: &str) {
        let file = self.at(file);
        for _ in 0..800 {
            if file.exists() {
                return;
            }
            sleep(Duration::from_millis(25)).await;
        }
        panic!("never there: {}", file.display());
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

    /// With which words the program of its maker was started so far.
    fn started(&self) -> Vec<String> {
        fs::read_to_string(self.at("starts")).unwrap_or_default().lines().map(Into::into).collect()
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
        let agent =
            || Acp { name: self.agent.into(), label: "Made".into(), program: program.into(), args: vec![], held: None };
        let (slow, usage, breaks, other) = (self.slow, self.at("usage"), self.breaks.clone(), self.other);
        let several = || {
            let first = Several { it: agent(), slow, usage: usage.clone(), breaks: breaks.clone() };
            let other = other.map(|it| Acp { name: it.into(), label: "Other".into(), program: it.into(), ..agent() });
            let mut all = vec![Arc::new(first) as Arc<dyn Agent>];
            all.extend(other.map(|it| Arc::new(it) as Arc<dyn Agent>));
            all
        };
        if !folder.exists() {
            // Somebody new has it on. They switched it off before there was anything to update.
            fs::create_dir_all(&folder).unwrap();
            let options = Options {
                folder: folder.clone(),
                name: "Here".into(),
                agents: several(),
                limits: Limits::default(),
                tools: None,
                outside: vec![],
                keys: None,
            };
            let _first = Within::new(options, None);
            let mut w = Window::open(&folder);
            w.until("its Nova", |w| w.nova.is_some_and(|id| w.things.contains_key(&id))).await;
            assert!(w.thing(w.nova.unwrap()).renews, "it is on from the start");
            w.ok(Act::Renews { id: w.nova.unwrap(), on: false }).await;
            drop(w);
        }
        let renews = Renews {
            registry: self.registry,
            github: self.registry,
            python: self.registry,
            makers: Some(self.registry),
            tools,
            first,
            pause: self.pause,
        };
        let options = Options {
            folder: folder.clone(),
            name: "Here".into(),
            agents: several(),
            limits: Limits { renews: Some(renews), ..self.limits },
            // As in the app: by them it knows which program belongs to which session.
            tools: Some(("nova".into(), vec!["mcp".into()])),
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

/// It is on for somebody new, which `fresh` looks at. Who has it off keeps it off, whatever a later Nova begins with.
#[tokio::test]
async fn who_has_updates_off_has_them_off_after_every_start() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    for start in 1..=2 {
        let mut w = there.fresh("nova", Duration::from_millis(100), "made", &[]).await;
        let nova = w.nova.unwrap();
        w.until("its row", |w| w.things.contains_key(&nova)).await;
        assert!(!w.thing(nova).renews, "start {start}");
        there.stays("1.0.0").await;
        assert_eq!(there.asked(), [""; 0], "start {start}: nothing comes by itself");
        drop(w);
        there.runs.clear();
        // As in a store from before there was such a thing: the row does not name it.
        let db = rusqlite::Connection::open(there.at("nova/nova.db")).unwrap();
        let row: String = db.query_row("SELECT json FROM rows WHERE id = ?", [nova.0], |it| it.get(0)).unwrap();
        assert!(row.contains("\"Nova\"") && !row.contains("renews"), "{row}");
    }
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
    assert_eq!(there.looks.load(SeqCst), 2, "it looked once what there is, to say so: the newest, and since when");
    assert_eq!(there.info(&mut w).await.newer, "1.1.0");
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
    let mut w = there.nova_after("nova", LATER).await;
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
    for how in ["dead", "moved", "dumb", "odd"] {
        let mut there = There::new("", &[("1.1.0", 30, how)]);
        let mut w = there.nova("nova").await;
        // It was tried, and nothing newer is left. One that is dumb is given its time to say something.
        let began = Instant::now();
        while !w.renewals.iter().any(|it| !it.renewing && it.newer.is_empty()) {
            assert!(began.elapsed() < Duration::from_secs(60), "{how} was never tried: {:?}", w.renewals);
            w.wait(50).await;
        }
        there.until("1.0.0").await;
        // Time for some more looks.
        sleep(Duration::from_millis(600)).await;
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
async fn switched_off_it_looks_once_a_day_says_what_there_is_and_touches_nothing() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    let mut w = there.fresh("nova", Duration::ZERO, "made", &["npm"]).await;
    let id = w.nova.unwrap();
    let info = there.until_info(&mut w, |it| !it.newer.is_empty()).await;
    assert_eq!((info.version.as_deref(), &*info.newer, &*info.stuck), (Some("1.0.0"), "1.1.0", ""));
    let looks = there.looks.load(SeqCst);
    there.stays("1.0.0").await;
    assert_eq!(there.looks.load(SeqCst), looks, "nobody asks twice a day");
    let room = there.folder().parent().unwrap().parent().unwrap().join(".nova-made-up");
    assert_eq!((there.asked().len(), room.exists()), (0, false));
    w.ok(Act::Renews { id, on: true }).await;
    there.until("1.1.0").await;
    // Off again, and it was looked at today.
    w.ok(Act::Renews { id, on: false }).await;
    let (id, had) = (w.nova.unwrap(), there.looks.load(SeqCst));
    there.offers(&[("1.1.0", 900, ""), ("1.2.0", 30, "")]);
    w.send(Up::Get { id: 8, get: Get::Check(health::Part::Agent("made".into())) });
    there.stays("1.1.0").await;
    assert_eq!((there.looks.load(SeqCst), w.thing(id).renews), (had, false));
}

<<<<<<< the-base
/// Each of the six by the installer of its own maker: until now Nova only looked on.
#[tokio::test]
async fn each_of_the_six_becomes_newer_by_its_own_word_and_the_windows_hear_it() {
    for one in SIX {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({"newest": "1.1.0"}));
        let mut w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        w.until("the new one", |w| w.renewals.iter().any(|it| it.version == "1.1.0" && !it.renewing)).await;
        let now = w.renewals.iter().find(|it| it.renewing).unwrap();
        assert_eq!((&*now.agent, &*now.version, &*now.newer), (agent, "1.0.0", "1.1.0"));
        let then = w.renewals.last().unwrap();
        assert_eq!((&*then.newer, &*then.stuck, then.renewed.is_some()), ("", "", true), "{agent}");
        assert_eq!(then.models[0].id, "model of 1.1.0", "{agent}: nobody has to start Nova anew for its models");
        assert_eq!(there.asked(), [format!("{agent} update")]);
        assert!(!there.at("nova/before").join(agent).exists(), "{agent}: the copy of the one before is gone");
    }
}

#[tokio::test]
async fn one_of_the_six_that_breaks_with_its_own_update_is_there_again_as_it_was() {
    for one in SIX {
        let (agent, how) = (one.0, "gone");
        let (mut there, way) = There::by_its_maker(one, &json!({"newest": "1.1.0", "1.1.0": how}));
        let mut w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        // A look at the program can be in its way for a moment, and then it is tried a little later.
        w.until("it was tried", |w| !there.asked().is_empty() && w.renewals.last().is_some_and(|it| !it.renewing))
            .await;
        let said = Command::new(&way).arg("--version").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&said.stdout).trim(), "made 1.0.0", "{agent}, {how}");
        sleep(Duration::from_millis(600)).await;
        assert_eq!(there.asked().len(), 1, "{agent}: it is not tried twice");
        assert_eq!(
            w.renewals.last().unwrap().models[0].id,
            "model of 1.0.0",
            "{agent}: and its models are the old ones"
        );
        let info = there.info(&mut w).await;
        assert_eq!((info.version.as_deref(), &*info.newer), (Some("1.0.0"), ""), "{agent}, {how}");
    }
}

fn says(way: &str) -> String {
    let said = Command::new(way).arg("--version").output().map(|it| it.stdout).unwrap_or_default();
    String::from_utf8_lossy(&said).trim().to_owned()
}

/// The new one is there. To ask the program itself would be work with it, too, and hold the update up.
async fn until_new(way: &str) {
    let is_new = || fs::read(way).is_ok_and(|it| String::from_utf8_lossy(&it).contains(r#""version":"1.1.0""#));
    let began = Instant::now();
    while !is_new() {
        assert!(began.elapsed() < Duration::from_secs(60), "the new one never came");
        sleep(Duration::from_millis(25)).await;
    }
}

/// Somebody begins to work with the new one as soon as it is there, until this file is. Nova did not start them, and so not
/// the update either: for what that leaves behind Nova waits.
async fn works_with(way: &str, until: &Path) -> std::process::Child {
    until_new(way).await;
    let file = nova_model::files::real(Path::new(way)).unwrap();
    let works = "const go = process.argv[2]; setInterval(() => { if (require('fs').existsSync(go)) process.exit(); }, 50); setTimeout(() => process.exit(), 120000);";
    Command::new("node").args(["-e", works]).arg(&*nova_model::files::bare(&file)).arg(until).spawn().unwrap()
}

/// The newer one was brought and tried, and what is known of the program is read anew. One that says nothing takes its time,
/// twice, and no window hears anything meanwhile.
async fn until_tried(there: &There, w: &mut Window) {
    for _ in 0..400 {
        // What it heard before it began is not the end of it.
        let began = w.renewals.iter().any(|it| it.renewing);
        if began && !there.asked().is_empty() && w.renewals.last().is_some_and(|it| !it.renewing) {
            return;
        }
        w.wait(250).await;
    }
    panic!("it was never tried: {:?}", w.renewals);
}

async fn until_gone(kept: &Path) {
    for _ in 0..2_400 {
        if !kept.exists() {
            return;
        }
        sleep(Duration::from_millis(25)).await;
    }
    panic!("the copy of the one before is still there");
}

/// It says its version and nothing else. Somebody began to work with it as soon as it was there: the one before comes back when
/// that is over, and until then nothing is moved under them.
#[tokio::test]
async fn a_bad_one_that_somebody_works_with_goes_back_when_they_are_done() {
    async fn goes(one: Six) {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({}));
        let done = there.at("done");
        there.how(&json!({"newest": "1.1.0", "1.1.0": "dumb"}));
        let mut w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        let mut works = works_with(&way, &done).await;
        until_tried(&there, &mut w).await;
        let kept = there.at("nova/before").join(agent);
        assert_eq!((says(&way), kept.exists()), ("made 1.1.0".into(), true), "{agent}: somebody works with it");
        let tried = there.started().into_iter().skip_while(|it| it != "update").filter(String::is_empty).count();
        assert_eq!(tried, 1, "{agent}: once, to know what it is worth");
        let had = there.started().len();
        sleep(Duration::from_secs(3)).await;
        assert_eq!(there.started().len(), had, "{agent}: Nova starts nothing beside them");
        // What was found out needs no network any more.
        *there.offers.lock().unwrap() = AWAY.into();
        fs::write(&done, "").unwrap();
        works.wait().unwrap();
        until_gone(&kept).await;
        assert_eq!((says(&way), there.asked().len()), ("made 1.0.0".into(), 1), "{agent}");
    }
    // With the first each version has a place of its own, and with the other the new one stands where the old one was.
    tokio::join!(goes(SIX[0]), goes(SIX[5]));
}

/// Nova ended before it had tried the new one, which says its version and nothing else. The next start tries it.
#[tokio::test]
async fn a_new_one_that_nobody_tried_yet_is_tried_at_the_next_start() {
    async fn goes(one: Six) {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({"newest": "1.1.0", "1.1.0": "dumb"}));
        let w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        for _ in 0..400 {
            if says(&way) == "made 1.1.0" {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        drop(w);
        there.runs.clear();
        let kept = there.at("nova/before").join(agent);
        assert_eq!((says(&way), kept.exists()), ("made 1.1.0".into(), true), "{agent}: it is in the middle of it");
        *there.offers.lock().unwrap() = json!({"makers": ""});
        let _w = there.fresh("nova", Duration::ZERO, &way, &[]).await;
        until_gone(&kept).await;
        assert_eq!(says(&way), "made 1.0.0", "{agent}");
    }
    tokio::join!(goes(SIX[0]), goes(SIX[5]));
}

/// The same without the network, where nobody can say whether that is why it says nothing. It starts, so it stays, and so does
/// the way back.
#[tokio::test]
async fn a_new_one_is_not_judged_without_the_network() {
    async fn goes(one: Six) {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({"newest": "1.1.0", "1.1.0": "dumb"}));
        let w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        for _ in 0..400 {
            if says(&way) == "made 1.1.0" {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        drop(w);
        there.runs.clear();
        let kept = there.at("nova/before").join(agent);
        // Nobody listens there.
        let there_is = std::mem::replace(&mut there.registry, "http://127.0.0.1:1");
        let tried = |there: &There| there.started().iter().filter(|it| it.is_empty()).count();
        let had = tried(&there);
        let w = there.fresh("nova", Duration::ZERO, &way, &[]).await;
        // By the third time the first two have come to an end.
        for _ in 0..4_800 {
            if tried(&there) >= had + 3 || !kept.exists() {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
        assert_eq!((says(&way), kept.exists()), ("made 1.1.0".into(), true), "{agent}");
        assert!(tried(&there) >= had + 3, "{agent}: it is tried again");
        drop(w);
        there.runs.clear();
        there.registry = there_is;
        let _w = there.fresh("nova", Duration::ZERO, &way, &[]).await;
        until_gone(&kept).await;
        assert_eq!(says(&way), "made 1.0.0", "{agent}: with the network it is");
    }
    tokio::join!(goes(SIX[0]), goes(SIX[5]));
}

/// The network goes away once the new one is brought, and comes back later. Then it says all that it has to say.
#[tokio::test]
async fn a_new_one_that_the_network_left_alone_is_no_bad_one() {
    async fn goes(one: Six) {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({}));
        let far = there.at("far").display().to_string().replace('\\', "/");
        there.how(&json!({"newest": "1.1.0", "1.1.0": far}));
        let mut w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        for _ in 0..400 {
            if says(&way) == "made 1.1.0" {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        let had = there.offers.lock().unwrap().clone();
        *there.offers.lock().unwrap() = AWAY.into();
        until_tried(&there, &mut w).await;
        let kept = there.at("nova/before").join(agent);
        assert_eq!((says(&way), kept.exists()), ("made 1.1.0".into(), true), "{agent}");
        fs::write(&far, "").unwrap();
        *there.offers.lock().unwrap() = had;
        until_gone(&kept).await;
        assert_eq!((says(&way), there.asked().len()), ("made 1.1.0".into(), 1), "{agent}");
    }
    tokio::join!(goes(SIX[0]), goes(SIX[5]));
}

/// Nova ended before it had tried the new one, and begins again before the network is there. That comes while the new one is
/// asked, and what it did not say until then counts for nothing.
#[tokio::test]
async fn a_new_one_is_not_judged_by_a_look_that_began_without_the_network() {
    async fn goes(one: Six) {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({}));
        let far = there.at("far").display().to_string().replace('\\', "/");
        there.how(&json!({"newest": "1.1.0", "1.1.0": far}));
        let w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        for _ in 0..400 {
            if says(&way) == "made 1.1.0" {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        drop(w);
        there.runs.clear();
        let kept = there.at("nova/before").join(agent);
        assert_eq!((says(&way), kept.exists()), ("made 1.1.0".into(), true), "{agent}: it is in the middle of it");
        let looks = |there: &There| there.started().iter().filter(|it| it.is_empty()).count();
        let (had, before) = (there.offers.lock().unwrap().clone(), looks(&there));
        *there.offers.lock().unwrap() = AWAY.into();
        let _w = there.fresh("nova", Duration::ZERO, &way, &[]).await;
        for _ in 0..1_200 {
            if looks(&there) > before {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
        assert!(looks(&there) > before, "{agent}: it is asked");
        sleep(Duration::from_secs(1)).await;
        fs::write(&far, "").unwrap();
        *there.offers.lock().unwrap() = had;
        until_gone(&kept).await;
        assert_eq!(says(&way), "made 1.1.0", "{agent}");
    }
    tokio::join!(goes(SIX[0]), goes(SIX[5]));
}

/// It says its version and opens no talk, first without the network and then with it. What the one before said does not count
/// for it.
#[tokio::test]
async fn a_bad_one_is_not_taken_for_good_by_what_the_one_before_said() {
    async fn goes(one: Six) {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({}));
        let never = there.at("talk").display().to_string().replace('\\', "/");
        there.how(&json!({"newest": "1.1.0", "1.1.0": never}));
        there.pause = Duration::from_secs(4);
        let mut w = there.fresh("nova", Duration::ZERO, &way, &[]).await;
        // Somebody is signed in, and only a talk says so.
        w.send(Up::Get { id: 8, get: Get::Check(health::Part::Agent(agent.into())) });
        there.until_info(&mut w, |it| it.signed_in == Some(true)).await;
        w.ok(Act::Renews { id: w.nova.unwrap(), on: true }).await;
        until_new(&way).await;
        let had = there.offers.lock().unwrap().clone();
        *there.offers.lock().unwrap() = AWAY.into();
        fs::write(format!("{never}.away"), "").unwrap();
        until_tried(&there, &mut w).await;
        let kept = there.at("nova/before").join(agent);
        assert_eq!((says(&way), kept.exists()), ("made 1.1.0".into(), true), "{agent}");
        *there.offers.lock().unwrap() = had;
        until_gone(&kept).await;
        assert_eq!((says(&way), there.asked().len()), ("made 1.0.0".into(), 1), "{agent}");
    }
    tokio::join!(goes(SIX[0]), goes(SIX[5]));
}

/// A version that did not work here stands in the number of a later one. That one is tried for itself.
#[tokio::test]
async fn one_whose_number_begins_like_that_of_a_bad_one_is_none() {
    async fn goes(one: Six) {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({"newest": "1.1.1", "1.1.1": "gone"}));
        let page = |version: &str| json!({"makers": one.2.replace("VERSION", version)});
        *there.offers.lock().unwrap() = page("1.1.1");
        let mut w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        w.until("it was tried", |w| !there.asked().is_empty() && w.renewals.last().is_some_and(|it| !it.renewing))
            .await;
        assert_eq!(says(&way), "made 1.0.0", "{agent}");
        let far = there.at("far").display().to_string().replace('\\', "/");
        there.how(&json!({"newest": "1.1.10", "1.1.10": far}));
        *there.offers.lock().unwrap() = page("1.1.10");
        w.send(Up::Get { id: 8, get: Get::Renew(agent.into()) });
        for _ in 0..1_200 {
            if says(&way) == "made 1.1.10" {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
        drop(w);
        there.runs.clear();
        let kept = there.at("nova/before").join(agent);
        assert_eq!((says(&way), kept.exists()), ("made 1.1.10".into(), true), "{agent}: it is in the middle of it");
        fs::write(&far, "").unwrap();
        let _w = there.fresh("nova", Duration::ZERO, &way, &[]).await;
        until_gone(&kept).await;
        assert_eq!(says(&way), "made 1.1.10", "{agent}");
    }
    tokio::join!(goes(SIX[0]), goes(SIX[5]));
}

/// The copy of the one before is lost, so there is no way back from the bad one.
#[tokio::test]
async fn a_bad_one_that_cannot_go_back_is_not_tried_every_few_seconds() {
    let (mut there, way) = There::by_its_maker(SIX[0], &json!({}));
    let done = there.at("done");
    there.how(&json!({"newest": "1.1.0", "1.1.0": "dumb"}));
    there.pause = Duration::from_secs(3_600);
    let mut w = there.nova_with("nova", Duration::from_secs(3), &way, &[]).await;
    let kept = there.at("nova/before/claude");
    // It was tried, and somebody works with it.
    let mut works = works_with(&way, &done).await;
    until_tried(&there, &mut w).await;
    assert!(kept.exists());
    fs::remove_dir_all(&kept).unwrap();
    let had = there.started().len();
    fs::write(&done, "").unwrap();
    works.wait().unwrap();
    // A try takes up to 15 s, and the next one would come 5 s later. After the only one nothing starts for longer than that.
    let (mut once, mut since, began) = (had, Instant::now(), Instant::now());
    while once == had || since.elapsed() < Duration::from_secs(25) {
        assert!(began.elapsed() < Duration::from_secs(90), "tried never or all the time: {:?}", there.started());
        if there.started().len() > once {
            (once, since) = (there.started().len(), Instant::now());
        }
        sleep(Duration::from_millis(100)).await;
    }
}

/// Nova ended while the program changed itself, and the program is gone.
#[tokio::test]
async fn one_of_the_six_that_was_cut_off_in_its_update_is_put_back_at_the_next_start() {
    for one in SIX {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({"newest": "1.1.0", "stops": true}));
        let w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        for _ in 0..400 {
            if !Path::new(&way).exists() {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
        assert!(!Path::new(&way).exists(), "{agent}: it is in the middle of it");
        drop(w);
        there.runs.clear();
        *there.offers.lock().unwrap() = json!({"makers": ""});
        let mut w = there.fresh("nova", Duration::ZERO, &way, &[]).await;
        there.until_info(&mut w, |it| it.version.as_deref() == Some("1.0.0")).await;
        assert!(!there.at("nova/before").join(agent).exists(), "{agent}: the copy is not needed any more");
        let said = Command::new(&way).arg("--version").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&said.stdout).trim(), "made 1.0.0", "{agent}");
    }
}

#[tokio::test]
async fn a_press_brings_the_newer_one_as_soon_as_nothing_works_with_the_program() {
    for one in SIX {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({"newest": "1.1.0"}));
        let mut w = there.fresh("nova", Duration::ZERO, &way, &[]).await;
        there.until_info(&mut w, |it| it.newer == "1.1.0").await;
        let thread = w.thread_with(pick_of(agent)).await;
        let go = there.at("go");
        w.say(thread, &format!("hold {}", go.display())).await;
        w.until("it works", |w| w.words(thread).len() == 1).await;
        w.send(Up::Get { id: 8, get: Get::Renew(agent.into()) });
        let words = "Version 1.1.0 comes as soon as nothing works with this one.";
        w.until("it says why not now", |w| w.renewals.last().is_some_and(|it| it.stuck == words)).await;
        assert!(there.asked().is_empty(), "{agent}: a program that works is left alone");
        fs::write(go, "").unwrap();
        w.ended(thread, 1).await;
        w.until("the new one", |w| w.renewals.last().is_some_and(|it| it.version == "1.1.0")).await;
        let last = w.renewals.last().unwrap();
        assert_eq!((&*last.stuck, &*last.newer), ("", ""), "{agent}");
        assert!(!w.thing(w.nova.unwrap()).renews, "it was for this once");
    }
}

#[tokio::test]
async fn where_nobody_knows_what_is_newest_nothing_is_said() {
    for page in ["<html>Sign in to this network</html>", r#"{"version": "2.0.0-beta.1"}"#, "", "1.0.0", "0.9.0"] {
        let (mut there, way) = There::by_its_maker(SIX[0], &json!({"newest": "1.1.0"}));
        *there.offers.lock().unwrap() = json!({"makers": page});
        let mut w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        sleep(Duration::from_millis(1_000)).await;
        assert!(there.looks.load(SeqCst) > 0, "it did look");
        let info = there.info(&mut w).await;
        assert_eq!((&*info.newer, &*info.stuck, there.asked().len()), ("", "", 0), "{page:?}");
    }
}

#[tokio::test]
async fn an_update_that_did_not_come_leaves_the_program_and_whoever_pressed_hears_it() {
    for (how, words) in [
        (json!({"fails": "the network is away"}), "The newer version did not come. Nova tries it again in an hour."),
        (json!({}), "The newer version did not come. Nova tries it again in an hour."),
        (json!({"fails": "Permission denied"}), "Version 1.1.0 needs an administrator."),
        (json!({"newest": "1.1.0", "1.1.0": "gone"}), "Version 1.1.0 did not work here. 1.0.0 is there again."),
    ] {
        let (mut there, way) = There::by_its_maker(SIX[2], &how);
        let mut w = there.fresh("nova", Duration::ZERO, &way, &[]).await;
        there.until_info(&mut w, |it| it.newer == "1.1.0").await;
        w.send(Up::Get { id: 8, get: Get::Renew("antigravity".into()) });
        w.until("the end of it", |w| w.renewals.last().is_some_and(|it| !it.stuck.is_empty())).await;
        assert_eq!(w.renewals.last().unwrap().stuck, words);
        assert_eq!(there.info(&mut w).await.version.as_deref(), Some("1.0.0"), "{how}");
    }
}

/// The makers of most do it by themselves, and Nova showed the models of the one before until it was started anew.
#[tokio::test]
async fn what_a_maker_brought_by_itself_reaches_the_windows_with_its_models() {
    let (mut there, way) = There::by_its_maker(SIX[1], &json!({}));
    there.offers.lock().unwrap()["makers"] = json!("");
    let mut w = there.fresh("nova", Duration::from_secs(60), &way, &[]).await;
    assert_eq!(there.info(&mut w).await.models[0].id, "model of 1.0.0");
    there.their_maker_puts("1.1.0", "1.0.0");
    let mut other = Window::open(&there.at("nova"));
    other.until("its Nova", |w| w.nova.is_some()).await;
    other.send(Up::Get { id: 8, get: Get::Check(health::Part::Agent("codex".into())) });
    w.until("it hears of it", |w| !w.renewals.is_empty()).await;
    let it = w.renewals.last().unwrap();
    assert_eq!((&*it.version, &*it.models[0].id), ("1.1.0", "model of 1.1.0"));
}

||||||| d0ad81d337
=======
/// Each of the six by the installer of its own maker: until now Nova only looked on.
#[tokio::test]
async fn each_of_the_six_becomes_newer_by_its_own_word_and_the_windows_hear_it() {
    for one in SIX {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({"newest": "1.1.0"}));
        let mut w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        w.until("the new one", |w| w.renewals.iter().any(|it| it.version == "1.1.0" && !it.renewing)).await;
        let now = w.renewals.iter().find(|it| it.renewing).unwrap();
        assert_eq!((&*now.agent, &*now.version, &*now.newer), (agent, "1.0.0", "1.1.0"));
        let then = w.renewals.last().unwrap();
        assert_eq!((&*then.newer, &*then.stuck, then.renewed.is_some()), ("", "", true), "{agent}");
        assert_eq!(then.models[0].id, "model of 1.1.0", "{agent}: nobody has to start Nova anew for its models");
        assert_eq!(there.asked(), [format!("{agent} update")]);
        assert!(!there.at("nova/before").join(agent).exists(), "{agent}: the copy of the one before is gone");
    }
}

#[tokio::test]
async fn one_of_the_six_that_breaks_with_its_own_update_is_there_again_as_it_was() {
    for one in SIX {
        let (agent, how) = (one.0, "gone");
        let (mut there, way) = There::by_its_maker(one, &json!({"newest": "1.1.0", "1.1.0": how}));
        let mut w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        // A look at the program can be in its way for a moment, and then it is tried a little later.
        w.until("it was tried", |w| !there.asked().is_empty() && w.renewals.last().is_some_and(|it| !it.renewing))
            .await;
        let said = Command::new(&way).arg("--version").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&said.stdout).trim(), "made 1.0.0", "{agent}, {how}");
        sleep(Duration::from_millis(600)).await;
        assert_eq!(there.asked().len(), 1, "{agent}: it is not tried twice");
        assert_eq!(
            w.renewals.last().unwrap().models[0].id,
            "model of 1.0.0",
            "{agent}: and its models are the old ones"
        );
        let info = there.info(&mut w).await;
        assert_eq!((info.version.as_deref(), &*info.newer), (Some("1.0.0"), ""), "{agent}, {how}");
    }
}

fn says(way: &str) -> String {
    let said = Command::new(way).arg("--version").output().map(|it| it.stdout).unwrap_or_default();
    String::from_utf8_lossy(&said).trim().to_owned()
}

async fn until_gone(kept: &Path) {
    for _ in 0..2_400 {
        if !kept.exists() {
            return;
        }
        sleep(Duration::from_millis(25)).await;
    }
    panic!("the copy of the one before is still there");
}

/// It says its version and nothing else. Somebody began to work with it as soon as it was there: the one before comes back when
/// that is over, and until then nothing is moved under them.
#[tokio::test]
async fn a_bad_one_that_somebody_works_with_goes_back_when_they_are_done() {
    async fn goes(one: Six) {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({}));
        let done = there.at("done");
        there.how(&json!({"newest": "1.1.0", "1.1.0": "dumb", "until": done}));
        let _w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        for _ in 0..400 {
            if !there.asked().is_empty() {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
        // It is given its time to say something.
        sleep(Duration::from_secs(18)).await;
        let kept = there.at("nova/before").join(agent);
        assert_eq!((says(&way), kept.exists()), ("made 1.1.0".into(), true), "{agent}: somebody works with it");
        fs::write(&done, "").unwrap();
        until_gone(&kept).await;
        assert_eq!((says(&way), there.asked().len()), ("made 1.0.0".into(), 1), "{agent}");
    }
    // With the first each version has a place of its own, and with the other the new one stands where the old one was.
    tokio::join!(goes(SIX[0]), goes(SIX[5]));
}

/// Nova ended before it had tried the new one, which says its version and nothing else. The next start tries it.
#[tokio::test]
async fn a_new_one_that_nobody_tried_yet_is_tried_at_the_next_start() {
    async fn goes(one: Six) {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({"newest": "1.1.0", "1.1.0": "dumb"}));
        let w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        for _ in 0..400 {
            if says(&way) == "made 1.1.0" {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        drop(w);
        there.runs.clear();
        let kept = there.at("nova/before").join(agent);
        assert_eq!((says(&way), kept.exists()), ("made 1.1.0".into(), true), "{agent}: it is in the middle of it");
        *there.offers.lock().unwrap() = json!({"makers": ""});
        let _w = there.fresh("nova", Duration::ZERO, &way, &[]).await;
        until_gone(&kept).await;
        assert_eq!(says(&way), "made 1.0.0", "{agent}");
    }
    tokio::join!(goes(SIX[0]), goes(SIX[5]));
}

/// Nova ended while the program changed itself, and the program is gone.
#[tokio::test]
async fn one_of_the_six_that_was_cut_off_in_its_update_is_put_back_at_the_next_start() {
    for one in SIX {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({"newest": "1.1.0", "stops": true}));
        let w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        for _ in 0..400 {
            if !Path::new(&way).exists() {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
        assert!(!Path::new(&way).exists(), "{agent}: it is in the middle of it");
        drop(w);
        there.runs.clear();
        *there.offers.lock().unwrap() = json!({"makers": ""});
        let mut w = there.fresh("nova", Duration::ZERO, &way, &[]).await;
        there.until_info(&mut w, |it| it.version.as_deref() == Some("1.0.0")).await;
        assert!(!there.at("nova/before").join(agent).exists(), "{agent}: the copy is not needed any more");
        let said = Command::new(&way).arg("--version").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&said.stdout).trim(), "made 1.0.0", "{agent}");
    }
}

#[tokio::test]
async fn a_press_brings_the_newer_one_as_soon_as_nothing_works_with_the_program() {
    for one in SIX {
        let agent = one.0;
        let (mut there, way) = There::by_its_maker(one, &json!({"newest": "1.1.0"}));
        let mut w = there.fresh("nova", Duration::ZERO, &way, &[]).await;
        there.until_info(&mut w, |it| it.newer == "1.1.0").await;
        let thread = w.thread_with(pick_of(agent)).await;
        let go = there.at("go");
        w.say(thread, &format!("hold {}", go.display())).await;
        w.until("it works", |w| w.words(thread).len() == 1).await;
        w.send(Up::Get { id: 8, get: Get::Renew(agent.into()) });
        let words = "Version 1.1.0 comes as soon as nothing works with this one.";
        w.until("it says why not now", |w| w.renewals.last().is_some_and(|it| it.stuck == words)).await;
        assert!(there.asked().is_empty(), "{agent}: a program that works is left alone");
        fs::write(go, "").unwrap();
        w.ended(thread, 1).await;
        w.until("the new one", |w| w.renewals.last().is_some_and(|it| it.version == "1.1.0")).await;
        let last = w.renewals.last().unwrap();
        assert_eq!((&*last.stuck, &*last.newer), ("", ""), "{agent}");
        assert!(!w.thing(w.nova.unwrap()).renews, "it was for this once");
    }
}

#[tokio::test]
async fn where_nobody_knows_what_is_newest_nothing_is_said() {
    for page in ["<html>Sign in to this network</html>", r#"{"version": "2.0.0-beta.1"}"#, "", "1.0.0", "0.9.0"] {
        let (mut there, way) = There::by_its_maker(SIX[0], &json!({"newest": "1.1.0"}));
        *there.offers.lock().unwrap() = json!({"makers": page});
        let mut w = there.nova_with("nova", Duration::ZERO, &way, &[]).await;
        sleep(Duration::from_millis(1_000)).await;
        assert!(there.looks.load(SeqCst) > 0, "it did look");
        let info = there.info(&mut w).await;
        assert_eq!((&*info.newer, &*info.stuck, there.asked().len()), ("", "", 0), "{page:?}");
    }
}

#[tokio::test]
async fn an_update_that_did_not_come_leaves_the_program_and_whoever_pressed_hears_it() {
    for (how, words) in [
        (json!({"fails": "the network is away"}), "The newer version did not come. Nova tries it again in an hour."),
        (json!({}), "The newer version did not come. Nova tries it again in an hour."),
        (json!({"fails": "Permission denied"}), "Version 1.1.0 needs an administrator."),
        (json!({"newest": "1.1.0", "1.1.0": "gone"}), "Version 1.1.0 did not work here. 1.0.0 is there again."),
    ] {
        let (mut there, way) = There::by_its_maker(SIX[2], &how);
        let mut w = there.fresh("nova", Duration::ZERO, &way, &[]).await;
        there.until_info(&mut w, |it| it.newer == "1.1.0").await;
        w.send(Up::Get { id: 8, get: Get::Renew("antigravity".into()) });
        w.until("the end of it", |w| w.renewals.last().is_some_and(|it| !it.stuck.is_empty())).await;
        assert_eq!(w.renewals.last().unwrap().stuck, words);
        assert_eq!(there.info(&mut w).await.version.as_deref(), Some("1.0.0"), "{how}");
    }
}

/// The makers of most do it by themselves, and Nova showed the models of the one before until it was started anew.
#[tokio::test]
async fn what_a_maker_brought_by_itself_reaches_the_windows_with_its_models() {
    let (mut there, way) = There::by_its_maker(SIX[1], &json!({}));
    there.offers.lock().unwrap()["makers"] = json!("");
    let mut w = there.fresh("nova", Duration::from_secs(60), &way, &[]).await;
    assert_eq!(there.info(&mut w).await.models[0].id, "model of 1.0.0");
    there.their_maker_puts("1.1.0", "1.0.0");
    let mut other = Window::open(&there.at("nova"));
    other.until("its Nova", |w| w.nova.is_some()).await;
    other.send(Up::Get { id: 8, get: Get::Check(health::Part::Agent("codex".into())) });
    w.until("it hears of it", |w| !w.renewals.is_empty()).await;
    let it = w.renewals.last().unwrap();
    assert_eq!((&*it.version, &*it.models[0].id), ("1.1.0", "model of 1.1.0"));
}

>>>>>>> as-it-was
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
        assert_eq!((there.asked().len(), there.version()), (0, "1.0.0".into()));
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
    let mut w = there.nova_after("nova", LATER).await;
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
    let mut w = there.nova_after("nova", LATER).await;
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, "hi").await;
    w.ended(thread, 2).await;
    assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
    assert!(w.decisions.is_empty(), "{:?}", w.decisions);
}

<<<<<<< the-base
/// While the newer one was fetched somebody started the one before. The person was asked to go on by hand, and nothing
/// brought it any more.
#[tokio::test]
async fn a_program_that_began_during_the_download_only_puts_the_newer_one_off() {
    let mut there = There::new("old", &[("1.1.0", 1, "")]);
    there.how(&json!({"1.1.0": "", "late": there.folder().join("run.js"), "lives": "6000"}));
    let mut w = there.nova_after("nova", LATER).await;
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, "hi").await;
    w.ended(thread, 2).await;
    assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
    assert_eq!(there.asked().len(), 1, "what was fetched is still there");
}

/// Whoever pressed read of a wait, and a message that needed the newer program had a card that it runs outside Nova. It was Nova
/// itself that had asked it something.
#[tokio::test]
async fn what_nova_itself_asked_has_its_answer_first_and_nobody_reads_of_a_wait() {
    for pressed in [true, false] {
        let mut there = There::new(if pressed { "" } else { "old" }, &[("1.1.0", 30, "")]);
        let mut w = there.fresh("nova", LATER, "made", &[]).await;
        w.ok(Act::Renews { id: w.nova.unwrap(), on: !pressed }).await;
        w.send(Up::Get { id: 8, get: Get::Plans });
        there.until_there("usage.began").await;
        let thread = w.thread_with(pick_of("made")).await;
        if pressed {
            w.send(Up::Get { id: 9, get: Get::Renew("made".into()) });
        } else {
            w.say(thread, "hi").await;
        }
        there.until_asked(1).await;
        for _ in 0..2 {
            there.stays("1.0.0").await;
        }
        assert!(!there.at("usage.done").exists(), "it still waits for its answer");
        fs::write(there.at("usage"), "").unwrap();
        there.until("1.1.0").await;
        assert!(there.at("usage.done").exists(), "it was not cut off");
        if pressed {
            w.until("the newer one", |w| w.renewals.last().is_some_and(|it| it.version == "1.1.0")).await;
        } else {
            w.ended(thread, 2).await;
            assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
        }
        assert!(w.renewals.iter().all(|it| it.stuck.is_empty()), "{:?}", w.renewals);
        assert!(w.decisions.is_empty(), "{:?}", w.decisions);
    }
}

/// A session that said this to an agent and now rests. It keeps its program for the next message.
async fn rests_after(there: &mut There, words: &str) -> (Window, ThingId) {
    there.limits.idle = Duration::from_secs(600);
    let mut w = there.fresh("nova", LATER, "made", &[]).await;
    assert_eq!(there.info(&mut w).await.version.as_deref(), Some("1.0.0"));
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, words).await;
    w.ended(thread, 1).await;
    w.send(Up::Get { id: 8, get: Get::Renew("made".into()) });
    (w, thread)
}

/// Of most programs nobody hears what a turn left running. So after any command a session held its program for ten minutes, and
/// whoever pressed waited for that.
#[tokio::test]
async fn a_session_that_only_rests_lets_go_of_its_program_at_a_press() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    let (mut w, thread) = rests_after(&mut there, "ran it").await;
    there.until("1.1.0").await;
    w.until("the newer one", |w| w.renewals.last().is_some_and(|it| it.version == "1.1.0")).await;
    assert!(w.renewals.iter().all(|it| it.stuck.is_empty()), "{:?}", w.renewals);
    w.say(thread, "hi").await;
    w.ended(thread, 2).await;
    assert_eq!(w.words(thread)[1], "1.1.0 heard hi");
}

/// The window showed it from the time before the engine began again. Where the folder says the version nobody asks the
/// program, and then the press had no end.
#[tokio::test]
async fn a_press_has_its_end_when_the_program_was_not_asked_yet() {
    let mut there = There::new("", &[]);
    let mut w = there.fresh("nova", LATER, "made", &[]).await;
    w.send(Up::Get { id: 8, get: Get::Renew("made".into()) });
    w.until("the end of the press", |w| !w.renewals.is_empty()).await;
    let last = w.renewals.last().unwrap();
    assert_eq!((&*last.version, &*last.stuck, last.renewing), ("1.0.0", "", false));
}

#[tokio::test]
async fn a_press_that_finds_nothing_newer_takes_no_program_from_a_session() {
    let mut there = There::new("", &[]);
    let (mut w, thread) = rests_after(&mut there, "hi").await;
    w.until("it has looked", |w| !w.renewals.is_empty()).await;
    sleep(Duration::from_millis(500)).await;
    w.say(thread, "times").await;
    w.ended(thread, 2).await;
    assert_eq!(w.words(thread)[1], "1.0.0 heard 2", "it is still the same one");
    assert!(w.renewals.iter().all(|it| it.stuck.is_empty()), "{:?}", w.renewals);
}

#[tokio::test]
async fn a_command_that_a_session_left_running_is_not_ended_for_an_update() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    let go = there.at("go").display().to_string();
    let (mut w, _) = rests_after(&mut there, &format!("runs {go}")).await;
    let words = "Version 1.1.0 comes as soon as nothing works with this one.";
    w.until("it says why not now", |w| w.renewals.last().is_some_and(|it| it.stuck == words)).await;
    there.stays("1.0.0").await;
    fs::write(go, "").unwrap();
    there.until_there("go.done").await;
    // By itself, and long before anybody looks for newer ones again.
    there.until("1.1.0").await;
}

/// The same when the disk does not give the step that says for whom the command runs.
#[tokio::test]
async fn a_command_of_which_nobody_can_read_whose_it_is_is_not_ended_for_an_update() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    let go = there.at("go").display().to_string();
    there.limits.idle = Duration::from_secs(600);
    let mut w = there.fresh("nova", LATER, "made", &[]).await;
    assert_eq!(there.info(&mut w).await.version.as_deref(), Some("1.0.0"));
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, &format!("runs {go}")).await;
    w.ended(thread, 1).await;
    let db = rusqlite::Connection::open(there.at("nova").join("nova.db")).unwrap();
    db.busy_timeout(Duration::from_secs(5)).unwrap();
    assert!(db.execute("UPDATE items SET json = 'broken'", []).unwrap() > 0);
    w.send(Up::Get { id: 8, get: Get::Renew("made".into()) });
    let words = "Version 1.1.0 comes as soon as nothing works with this one.";
    w.until("it says why not now", |w| w.renewals.last().is_some_and(|it| it.stuck == words)).await;
    assert!(!there.at("go.done").exists());
    there.stays("1.0.0").await;
}

/// The time that a program has to start began while a newer one still took its place, so the message was not sent.
#[tokio::test]
async fn a_message_that_comes_while_the_program_is_changed_is_answered_by_the_newer_one() {
    let mut there = There::new("", &[("1.1.0", 30, "late")]);
    there.limits.start = Duration::from_secs(8);
    let mut w = there.nova("nova").await;
    there.until("1.1.0").await;
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, "hi").await;
    w.ended(thread, 1).await;
    assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
}

/// One gate stood before all programs, so a slow one kept every other from its update.
#[tokio::test]
async fn an_agent_that_is_just_starting_holds_up_the_update_of_no_other() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    fs::write(there.at("other.js"), SILENT).unwrap();
    process::choose(Path::new("other"), Some(there.starts("other", &there.at("other.js"))));
    there.other = Some("other");
    let mut w = there.fresh("nova", LATER, "made", &[]).await;
    let thread = w.thread_with(pick_of("other")).await;
    w.say(thread, "hi").await;
    there.until_there("other.js.began").await;
    w.send(Up::Get { id: 8, get: Get::Renew("made".into()) });
    there.until("1.1.0").await;
    w.wait(100).await;
    assert!(w.busy(thread), "the other one still waits for its program");
}

||||||| d0ad81d337
=======
/// While the newer one was fetched somebody started the one before. The person was asked to go on by hand, and nothing
/// brought it any more.
#[tokio::test]
async fn a_program_that_began_during_the_download_only_puts_the_newer_one_off() {
    let mut there = There::new("old", &[("1.1.0", 1, "")]);
    there.how(&json!({"1.1.0": "", "late": there.folder().join("run.js"), "lives": "6000"}));
    let mut w = there.nova_after("nova", LATER).await;
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, "hi").await;
    w.ended(thread, 2).await;
    assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
    assert_eq!(there.asked().len(), 1, "what was fetched is still there");
}

/// Whoever pressed read of a wait, and a message that needed the newer program had a card that it runs outside Nova. It was Nova
/// itself that had asked it something.
#[tokio::test]
async fn what_nova_itself_asked_has_its_answer_first_and_nobody_reads_of_a_wait() {
    for pressed in [true, false] {
        let mut there = There::new(if pressed { "" } else { "old" }, &[("1.1.0", 30, "")]);
        let mut w = there.fresh("nova", LATER, "made", &[]).await;
        w.ok(Act::Renews { id: w.nova.unwrap(), on: !pressed }).await;
        w.send(Up::Get { id: 8, get: Get::Plans });
        there.until_there("usage.began").await;
        let thread = w.thread_with(pick_of("made")).await;
        if pressed {
            w.send(Up::Get { id: 9, get: Get::Renew("made".into()) });
        } else {
            w.say(thread, "hi").await;
        }
        there.until_asked(1).await;
        for _ in 0..2 {
            there.stays("1.0.0").await;
        }
        assert!(!there.at("usage.done").exists(), "it still waits for its answer");
        fs::write(there.at("usage"), "").unwrap();
        there.until("1.1.0").await;
        assert!(there.at("usage.done").exists(), "it was not cut off");
        if pressed {
            w.until("the newer one", |w| w.renewals.last().is_some_and(|it| it.version == "1.1.0")).await;
        } else {
            w.ended(thread, 2).await;
            assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
        }
        assert!(w.renewals.iter().all(|it| it.stuck.is_empty()), "{:?}", w.renewals);
        assert!(w.decisions.is_empty(), "{:?}", w.decisions);
    }
}

/// A session that said this to an agent and now rests. It keeps its program for the next message.
async fn rests_after(there: &mut There, words: &str) -> (Window, ThingId) {
    there.limits.idle = Duration::from_secs(600);
    let mut w = there.fresh("nova", LATER, "made", &[]).await;
    assert_eq!(there.info(&mut w).await.version.as_deref(), Some("1.0.0"));
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, words).await;
    w.ended(thread, 1).await;
    w.send(Up::Get { id: 8, get: Get::Renew("made".into()) });
    (w, thread)
}

/// Of most programs nobody hears what a turn left running. So after any command a session held its program for ten minutes, and
/// whoever pressed waited for that.
#[tokio::test]
async fn a_session_that_only_rests_lets_go_of_its_program_at_a_press() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    let (mut w, thread) = rests_after(&mut there, "ran it").await;
    there.until("1.1.0").await;
    w.until("the newer one", |w| w.renewals.last().is_some_and(|it| it.version == "1.1.0")).await;
    assert!(w.renewals.iter().all(|it| it.stuck.is_empty()), "{:?}", w.renewals);
    w.say(thread, "hi").await;
    w.ended(thread, 2).await;
    assert_eq!(w.words(thread)[1], "1.1.0 heard hi");
}

/// The window showed it from the time before the engine began again. Where the folder says the version nobody asks the
/// program, and then the press had no end.
#[tokio::test]
async fn a_press_has_its_end_when_the_program_was_not_asked_yet() {
    let mut there = There::new("", &[]);
    let mut w = there.fresh("nova", LATER, "made", &[]).await;
    w.send(Up::Get { id: 8, get: Get::Renew("made".into()) });
    w.until("the end of the press", |w| !w.renewals.is_empty()).await;
    let last = w.renewals.last().unwrap();
    assert_eq!((&*last.version, &*last.stuck, last.renewing), ("1.0.0", "", false));
}

#[tokio::test]
async fn a_press_that_finds_nothing_newer_takes_no_program_from_a_session() {
    let mut there = There::new("", &[]);
    let (mut w, thread) = rests_after(&mut there, "hi").await;
    w.until("it has looked", |w| !w.renewals.is_empty()).await;
    sleep(Duration::from_millis(500)).await;
    w.say(thread, "times").await;
    w.ended(thread, 2).await;
    assert_eq!(w.words(thread)[1], "1.0.0 heard 2", "it is still the same one");
    assert!(w.renewals.iter().all(|it| it.stuck.is_empty()), "{:?}", w.renewals);
}

#[tokio::test]
async fn a_command_that_a_session_left_running_is_not_ended_for_an_update() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    let go = there.at("go").display().to_string();
    let (mut w, _) = rests_after(&mut there, &format!("runs {go}")).await;
    let words = "Version 1.1.0 comes as soon as nothing works with this one.";
    w.until("it says why not now", |w| w.renewals.last().is_some_and(|it| it.stuck == words)).await;
    there.stays("1.0.0").await;
    fs::write(go, "").unwrap();
    there.until_there("go.done").await;
    // By itself, and long before anybody looks for newer ones again.
    there.until("1.1.0").await;
}

/// The time that a program has to start began while a newer one still took its place, so the message was not sent.
#[tokio::test]
async fn a_message_that_comes_while_the_program_is_changed_is_answered_by_the_newer_one() {
    let mut there = There::new("", &[("1.1.0", 30, "late")]);
    there.limits.start = Duration::from_secs(8);
    let mut w = there.nova("nova").await;
    there.until("1.1.0").await;
    let thread = w.thread_with(pick_of("made")).await;
    w.say(thread, "hi").await;
    w.ended(thread, 1).await;
    assert_eq!(w.words(thread), ["1.1.0 heard hi"]);
}

/// One gate stood before all programs, so a slow one kept every other from its update.
#[tokio::test]
async fn an_agent_that_is_just_starting_holds_up_the_update_of_no_other() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    fs::write(there.at("other.js"), SILENT).unwrap();
    process::choose(Path::new("other"), Some(there.starts("other", &there.at("other.js"))));
    there.other = Some("other");
    let mut w = there.fresh("nova", LATER, "made", &[]).await;
    let thread = w.thread_with(pick_of("other")).await;
    w.say(thread, "hi").await;
    there.until_there("other.js.began").await;
    w.send(Up::Get { id: 8, get: Get::Renew("made".into()) });
    there.until("1.1.0").await;
    w.wait(100).await;
    assert!(w.busy(thread), "the other one still waits for its program");
}

>>>>>>> as-it-was
#[tokio::test]
async fn when_there_is_nothing_newer_it_comes_before_the_person_once() {
    let mut there = There::new("old", &[]);
    let mut w = there.nova_after("nova", LATER).await;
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

/// Whatever breaks while Nova looks after one program costs that look. It ended the task that looks after all of them.
#[tokio::test]
async fn what_breaks_at_one_program_holds_up_no_other() {
    let mut there = There::new("", &[("1.1.0", 30, "")]);
    there.agent = "first";
    there.breaks.now.store(true, SeqCst);
    let _w = there.nova_with("nova", Duration::ZERO, "nothing", &["made"]).await;
    there.until("1.1.0").await;
    there.stays("1.1.0").await;
    let times = there.breaks.times.load(SeqCst);
    assert!((1..5).contains(&times), "it broke {times} times: it is tried again in an hour, and not at each look");
}

/// Whoever pressed heard nothing at all.
#[tokio::test]
async fn a_press_that_breaks_says_that_nothing_came_and_the_next_one_brings_it() {
    let (mut there, way) = There::by_its_maker(SIX[0], &json!({"newest": "1.1.0"}));
    let mut w = there.fresh("nova", LATER, &way, &[]).await;
    assert_eq!(there.info(&mut w).await.version.as_deref(), Some("1.0.0"));
    there.breaks.now.store(true, SeqCst);
    w.send(Up::Get { id: 8, get: Get::Renew("claude".into()) });
    w.until("the end of it", |w| w.renewals.last().is_some_and(|it| !it.stuck.is_empty())).await;
    let last = w.renewals.last().unwrap();
    let words = "The newer version did not come. Nova tries it again in an hour.";
    assert_eq!((&*last.version, &*last.stuck, last.renewing), ("1.0.0", words, false));
    there.breaks.now.store(false, SeqCst);
    w.send(Up::Get { id: 9, get: Get::Renew("claude".into()) });
    w.until("the new one", |w| w.renewals.last().is_some_and(|it| it.version == "1.1.0" && !it.renewing)).await;
    assert_eq!(w.renewals.last().unwrap().stuck, "");
}

/// Nova has no use for one whose words it cannot read, so nothing is lost with it.
#[tokio::test]
async fn one_whose_words_nobody_can_read_gets_the_newer_one() {
    let mut there = There::new("odd", &[("1.1.0", 30, "")]);
    let _w = there.nova("nova").await;
    there.until("1.1.0").await;
    there.stays("1.1.0").await;
}

/// Brew names nothing when all is new. That ended the task that looks for updates, and nothing was brought any more.
#[cfg(unix)]
#[tokio::test]
async fn one_that_brew_has_nothing_newer_for_holds_up_no_other() {
    let (mut there, name) = There::managed(true, ("1.0.0", 30, ""));
    there.offers(&[("1.1.0", 30, "")]);
    // Both read the same file, and without this brew named a newer one that had no version.
    there.how(&json!({"1.1.0": "", "offers": "1.0.0"}));
    // What is known of a program is kept under its name, and the other one is called `made`.
    there.agent = "codex";
    let mut w = there.nova_with("nova", Duration::ZERO, name, &["made"]).await;
    there.until("1.1.0").await;
    there.stays("1.1.0").await;
    let of_brew = there.asked().iter().filter(|it| it.contains("--cask")).count();
    // One look a day is also there where nobody wants updates, and it was so until this window said otherwise.
    assert!((1..=2).contains(&of_brew), "{:?}", there.asked());
    assert_eq!(there.says(name), "made 1.0.0", "it stays as it is");
    // With this answer the window has read all that was said before, and what comes now is about the press.
    assert_eq!(there.info(&mut w).await.version.as_deref(), Some("1.0.0"));
    let had = w.renewals.len();
    w.send(Up::Get { id: 8, get: Get::Renew("codex".into()) });
    w.until("the end of the press", |w| w.renewals.len() > had).await;
    assert_eq!(w.renewals.last().unwrap().stuck, "", "that nothing is newer is no failure");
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
/// is like `how`. All that was started stands in `asked`: so `often` until the newer one was tried.
async fn a_day_with(line: &str, how: &str, often: usize) -> (There, Server) {
    let mut there = There::new("", &[("1.1.0", 30, how), ("1.2.0", 1, "")]);
    there.how(&json!({"1.0.0": "", "1.1.0": how, "1.2.0": "", "newest": "1.2.0"}));
    fs::write(there.at("launches.js"), LAUNCHES).unwrap();
    for name in ["npx", "uvx"] {
        process::choose(Path::new(name), Some(there.starts(name, &there.at("launches.js"))));
    }
    let mut w = there.nova_with("nova", Duration::from_secs(3), "nothing", &[]).await;
    w.send(Up::Get { id: 9, get: Get::Server(servers::AskServer::Add { text: line.into(), mail: false }) });
    w.until("it works", |w| w.servers.values().any(|it| it.works == servers::Works::Yes)).await;
    let id = *w.servers.keys().next().unwrap();
    let rev = w.servers[&id].rev;
    there.until_asked(often).await;
    if how.is_empty() && often > 1 {
        w.until("the newer one is kept", |w| w.servers[&id].rev > rev).await;
    }
    // Nothing tells when it was looked at and left, or when the last word of it is written.
    sleep(Duration::from_millis(if often > 1 { 300 } else { 3_500 })).await;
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
        let (there, it) = a_day_with(line, "", 2).await;
        assert_eq!(there.asked(), [bare, named, named]);
        let servers::Reach::Program { command, args } = &it.reach else { panic!() };
        assert_eq!(format!("{command} {}", args.join(" ")), line, "what the person said stands as it was");
    }
}

#[tokio::test]
async fn a_server_that_lost_a_tool_or_does_not_start_is_left() {
    let (there, it) = a_day_with("npx -y shop-mcp", "less", 2).await;
    assert_eq!(there.asked(), ["-y shop-mcp", "-y shop-mcp@1.1.0", "-y shop-mcp"]);
    assert_eq!(it.tools.len(), 2);
    let (there, _) = a_day_with("npx -y shop-mcp", "dead", 3).await;
    assert_eq!(there.asked(), ["-y shop-mcp", "-y shop-mcp@1.1.0", "-y shop-mcp", "-y shop-mcp"]);
}

#[tokio::test]
async fn a_version_that_the_person_named_stays() {
    let (there, _) = a_day_with("npx -y shop-mcp@1.0.0", "", 1).await;
    assert_eq!(there.asked(), ["-y shop-mcp@1.0.0", "-y shop-mcp@1.0.0"]);
}

pub(super) fn fake_update() -> (Renews, impl Fn() -> String) {
    let there = There::new("old", &[("1.1.0", 1, "")]);
    let registry = there.registry;
    let renews = Renews {
        registry,
        github: registry,
        python: registry,
        makers: Some(registry),
        tools: &[],
        ..Renews::default()
    };
    (renews, move || there.version())
}
