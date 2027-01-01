//! What the engine takes of a processor while agents work. They are programs that only speak like Claude Code: they think, write files,
//! run commands that print, and answer, as fast as a real one does, and all of it is made up. The rest is what people get.
//!
//!     cargo build --release -p nova-host --bin nova-host
//!     cargo run --release -p nova-host --example works 60 6 target/release/nova-host [another nova-host ...]
//!
//! So many seconds and so many agents. With several engines each gets such a time by turns, `WORKS_ROUNDS` times, so that two versions
//! are compared on one computer. It says what the engine alone took of one core, without its agents and without the window that looks
//! on. What it went into: `tools/works.py`. An engine with `pretend` in it is slower: that looks for files of a test at each word.
//!
//!     cargo run --release -p nova-host --example works day 60 target/release/nova-host [another nova-host ...]
//!
//! What it holds: after its start, and after a whole day and so many seconds of rest. Thirty sessions, ten of them with 400 steps that
//! print 5 to 50 KB, and somebody who opens them, looks for words and goes away again. All as fast as it goes.
//!
//!     cargo run --release -p nova-host --example works all 60 target/release/nova-host [another nova-host ...]
//!
//! What all of it holds together: the engine and every program that it started, by kind, on a day of so many minutes by the clock on
//! the wall. Thirty sessions of which up to ten are at work, and one person who goes from one to the next. Each agent has a program of
//! its own that holds as much as a real one (`WORKS_HOLDS`, in MB) and starts Nova's tools as a real one does. They read and write for
//! half a minute each time, or so many times longer (`WORKS_SLOW`). Several engines have the same day at the same time. Linux.
#![allow(clippy::unwrap_used, unused_imports)]

#[path = "../tests/desk/mod.rs"]
mod desk;

use desk::*;
use nova_model::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::{BufRead, Write},
    path::Path,
    process::{Child, Command, ExitCode, Stdio},
    sync::mpsc,
    thread::sleep,
    time::{Duration, Instant},
};

fn send(line: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(format!("{line}\n").as_bytes()).and_then(|()| out.flush());
}

/// It speaks like `claude -p` with lines of JSON both ways. The numbers are those of a real one: tests/seen/claude.jsonl of
/// nova-agents.
struct Speaks {
    message: u32,
    index: u32,
    call: u32,
    luck: u32,
    /// A real one needs a while between two pieces.
    apart: bool,
}

const WORDS: &str = "The words come in through one door and leave through another, so the order is kept in one place and nowhere \
else. When a window opens late it asks for what it has missed, and the engine knows where to begin.\n\n- the reader takes a piece as \
soon as it is there\n- the row is found once\n\n```rust\nfn gather(down: &mut Receiver<Down>) -> Option<Vec<Down>> {\n    let all = \
down.try_iter().collect();\n    Some(all)\n}\n```\n\n";

impl Speaks {
    fn event(&self, event: &Value) {
        send(&json!({"api_message_id": format!("msg_{}", self.message), "type": "stream_event", "event": event,
            "parent_tool_use_id": null, "session_id": "s1", "uuid": format!("{:08x}-0000-4000-8000-{:012x}", self.message, self.index)}));
    }

    fn message(&mut self) {
        self.message += 1;
        self.index = 0;
        self.event(&json!({"type": "message_start", "message": {"id": format!("msg_{}", self.message), "role": "assistant",
            "content": [], "model": "big", "usage": {"input_tokens": 2, "cache_read_input_tokens": 19111, "output_tokens": 2}}}));
    }

    /// One block in pieces of so many letters, one each so many milliseconds.
    fn streams(&mut self, block: &Value, kind: &str, name: &str, all: &str, each: usize, apart: u64) {
        self.event(&json!({"type": "content_block_start", "index": self.index, "content_block": block}));
        let mut rest = all;
        while !rest.is_empty() {
            let (one, more) = rest.split_at(rest.floor_char_boundary(each.min(rest.len()).max(4)));
            self.event(
                &json!({"type": "content_block_delta", "index": self.index, "delta": {"type": kind, name: one}}),
            );
            rest = more;
            self.luck = self.luck.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            if apart > 0 && self.apart {
                sleep(Duration::from_millis(apart / 2 + u64::from(self.luck >> 16) % apart));
            }
        }
        self.event(&json!({"type": "content_block_stop", "index": self.index}));
    }

    fn whole(&mut self, content: &Value) {
        send(
            &json!({"type": "assistant", "parent_tool_use_id": null, "uuid": format!("a{}-{}", self.message, self.index),
            "session_id": "s1", "message": {"id": format!("msg_{}", self.message), "role": "assistant", "content": [content]}}),
        );
        self.index += 1;
    }

    fn thinks(&mut self) {
        let text = WORDS[..190].repeat(2);
        self.streams(
            &json!({"type": "thinking", "thinking": "", "signature": ""}),
            "thinking_delta",
            "thinking",
            &text,
            9,
            50,
        );
        self.whole(&json!({"type": "thinking", "thinking": text, "signature": "x"}));
    }

    fn says(&mut self, seconds: u64) {
        // Some 30 pieces a second.
        let all = WORDS.repeat(4);
        let text = &all[..all.floor_char_boundary((seconds * 30 * 16) as usize)];
        self.streams(&json!({"type": "text", "text": ""}), "text_delta", "text", text, 16, 33);
        self.whole(&json!({"type": "text", "text": text}));
    }

    fn calls(&mut self, name: &str, input: &Value) -> String {
        self.call += 1;
        let id = format!("toolu_{}_{}", std::process::id(), self.call);
        let block = json!({"type": "tool_use", "id": id, "name": name, "input": {}});
        // A real one says where a file lies before what is in it.
        let mut rest = input.as_object().cloned().unwrap_or_default();
        let path = rest.remove("file_path").map(|it| format!("\"file_path\":{it},")).unwrap_or_default();
        let said = format!("{{{path}{}", &Value::Object(rest).to_string()[1..]);
        self.streams(&block, "input_json_delta", "partial_json", &said, 40, 33);
        self.whole(&json!({"type": "tool_use", "id": id, "name": name, "input": input}));
        self.event(&json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"},
            "usage": {"input_tokens": 2, "cache_read_input_tokens": 42000, "output_tokens": 300}}));
        self.event(&json!({"type": "message_stop"}));
        id
    }

    fn result(&self, id: &str, content: &str, more: &Value) {
        send(
            &json!({"type": "user", "parent_tool_use_id": null, "uuid": format!("r{id}"), "session_id": "s1", "tool_use_result": more,
            "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": content, "is_error": false}]}}),
        );
    }

    /// So many steps right one after the other, as in a long talk.
    fn day(&mut self, steps: usize) {
        for n in 0..steps {
            self.message();
            let text = &WORDS[..200 + n * 37 % 180];
            self.streams(&json!({"type": "text", "text": ""}), "text_delta", "text", text, 40, 0);
            self.whole(&json!({"type": "text", "text": text}));
            let id = self.calls("Bash", &json!({"command": format!("cat part{n}.txt"), "description": "Read it"}));
            let out = WORDS.repeat((5 + n * 7 % 46) * 1_000 / WORDS.len() + 1);
            self.result(&id, &out, &json!({"stdout": out, "stderr": "", "interrupted": false, "isImage": false}));
        }
    }

    fn turn(&mut self, until: Instant) {
        while Instant::now() < until {
            self.message();
            self.thinks();
            let file =
                std::env::current_dir().unwrap().join(format!("src/part{}-{}.rs", std::process::id(), self.call % 7));
            let text = format!("// {}\n{}", self.call, "fn one() -> usize {\n    1\n}\n".repeat(60));
            let id = self.calls("Write", &json!({"file_path": file, "content": text}));
            std::fs::write(&file, &text).unwrap();
            let lines: Vec<_> = text.lines().map(|it| format!("+{it}")).collect();
            self.result(&id, "The file was written.", &json!({"type": "create", "filePath": file, "content": text,
                "structuredPatch": [{"oldStart": 1, "oldLines": 0, "newStart": 1, "newLines": lines.len(), "lines": lines}]}));
            self.message();
            let command = "for n in 1 2 3 4 5 6 7 8 9 10; do echo test part::$n ... ok; sleep 0.3; done";
            let id = self.calls("Bash", &json!({"command": command, "description": "Run the tests"}));
            // Windows has no `sh` where nobody brought one.
            let ran = if cfg!(windows) {
                Command::new("ping").args(["-n", "4", "127.0.0.1"]).output()
            } else {
                Command::new("sh").args(["-c", command]).output()
            };
            let out = String::from_utf8_lossy(&ran.unwrap().stdout).repeat(20);
            self.result(&id, &out, &json!({"stdout": out, "stderr": "", "interrupted": false, "isImage": false}));
            self.message();
            self.says(8);
            self.event(&json!({"type": "message_stop"}));
        }
    }
}

/// What a real one holds for itself alone after an hour of work, in MB: Claude Code 2.1, read from `smaps_rollup` on Linux. What its
/// own file takes besides is there once for all of them.
const HOLDS: usize = 150;

/// The programs with tools that it is given, started and asked what they can do, as a real one does it.
fn servers(args: &[String]) -> Vec<Child> {
    let config = args.iter().position(|it| it == "--mcp-config").and_then(|at| args.get(at + 1));
    let config: Value = config.and_then(|it| serde_json::from_str(it).ok()).unwrap_or_default();
    let Some(all) = config["mcpServers"].as_object() else { return vec![] };
    let starts = |it: &Value| {
        let words = it["args"].as_array().into_iter().flatten().filter_map(Value::as_str);
        // The value of what it is to know stands in its own environment already, under the same name.
        let mut run = Command::new(it["command"].as_str()?);
        let mut run = run.args(words).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
        let mut asks = run.stdin.take()?;
        for ask in [
            json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": {"name": "works", "version": "1"}}}),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        ] {
            writeln!(asks, "{ask}").ok()?;
        }
        let mut says = std::io::BufReader::new(run.stdout.take()?).lines();
        says.by_ref().take(2).for_each(drop);
        // It ends when nobody speaks with it any more, and that is when this program ends.
        std::mem::forget((asks, says));
        Some(run)
    };
    all.values().filter_map(starts).collect()
}

fn speaks(args: &[String]) {
    if args.first().is_some_and(|it| it == "auth") {
        return println!("{{\"loggedIn\": true, \"email\": \"someone@example.com\"}}");
    }
    if args.iter().any(|it| it == "--version") {
        return println!("2.1.354 (Claude Code)");
    }
    if !args.iter().any(|it| it == "--input-format") {
        return println!("Pear");
    }
    let holds = std::env::var("WORKS_HOLDS").ok().and_then(|it| it.parse().ok()).unwrap_or(0usize);
    // Written, so it is there and not only promised.
    let _holds = std::hint::black_box(vec![7u8; holds << 20]);
    let _servers = if holds > 0 { servers(args) } else { vec![] };
    let (says, hears) = mpsc::channel::<(Value, u64, usize)>();
    std::thread::spawn(move || {
        let mut one = Speaks { message: 0, index: 0, call: 0, luck: std::process::id(), apart: true };
        for (prompt, seconds, steps) in hears {
            send(
                &json!({"type": "system", "subtype": "init", "session_id": "s1", "model": "big", "permissionMode": "auto",
                "user_message_uuids": [prompt]}),
            );
            send(
                &json!({"type": "user", "isReplay": true, "uuid": prompt, "message": {"role": "user", "content": []}}),
            );
            one.apart = steps == 0;
            one.day(steps);
            one.turn(Instant::now() + Duration::from_secs(seconds));
            send(
                &json!({"type": "result", "subtype": "success", "is_error": false, "result": "", "terminal_reason": "completed",
                "total_cost_usd": 0.1, "usage": {"input_tokens": 6, "output_tokens": 5},
                "modelUsage": {"big": {"contextWindow": 200000}}, "user_message_uuids": [prompt]}),
            );
        }
    });
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(line) = serde_json::from_str::<Value>(&line) else { continue };
        let what = &line["request"]["subtype"];
        let answer = match (line["type"].as_str().unwrap_or(""), what.as_str().unwrap_or("")) {
            ("user", _) => {
                let text = line["message"]["content"][0]["text"].as_str().unwrap_or("");
                let number = |of: &str| {
                    let said = text.split_once(of).and_then(|it| it.1.split_whitespace().next());
                    said.and_then(|it| it.parse().ok()).unwrap_or(0)
                };
                let _ = says.send((line["uuid"].clone(), number("seconds: "), number("steps: ") as usize));
                continue;
            }
            ("control_request", "initialize") => {
                json!({"claude_code_version": "2.1.354", "commands": [], "account": {"email": "someone@example.com"},
                "models": [{"value": "big", "displayName": "Big", "resolvedModel": "big-1"}]})
            }
            ("control_request", "get_context_usage") => {
                json!({"totalTokens": 42000, "maxTokens": 180000, "rawMaxTokens": 200000,
                "autoCompactThreshold": 170000, "isAutoCompactEnabled": true, "categories": [], "messageBreakdown": {"toolCallsByType": []}})
            }
            ("control_request", "get_usage") => {
                json!({"session": {"total_cost_usd": 0.1}, "rate_limits_available": true, "subscription_type": "max",
                "rate_limits": {"five_hour": {"utilization": 34, "resets_at": "2030-01-15T08:00:00+00:00"}}})
            }
            ("control_request", _) => json!({"title": "Work"}),
            _ => continue,
        };
        send(
            &json!({"type": "control_response", "response": {"subtype": "success", "request_id": line["request_id"], "response": answer}}),
        );
    }
}

/// Seconds of a processor that this program took until now, as the system counts them.
fn took(of: &Child) -> f64 {
    #[cfg(target_os = "linux")]
    {
        let all = std::fs::read_to_string(format!("/proc/{}/stat", of.id())).unwrap();
        let mut after = all.rsplit(')').next().unwrap().split_whitespace().skip(11);
        let mut next = || after.next().unwrap().parse::<f64>().unwrap();
        (next() + next()) / 100.0
    }
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("ps").args(["-o", "time=", "-p", &of.id().to_string()]).output().unwrap();
        let parts = String::from_utf8(out.stdout).unwrap();
        parts.trim().split(':').fold(0.0, |all, part| all * 60.0 + part.parse::<f64>().unwrap())
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{Foundation::FILETIME, System::Threading::GetProcessTimes};
        let mut all = [FILETIME::default(); 4];
        let [made, gone, kernel, user] = &mut all;
        // SAFETY: the child is there until it is waited for, and all four live until the call returns.
        unsafe { GetProcessTimes(of.as_raw_handle(), made, gone, kernel, user) };
        let of = |it: &FILETIME| (u64::from(it.dwHighDateTime) << 32 | u64::from(it.dwLowDateTime)) as f64 / 1e7;
        of(kernel) + of(user)
    }
}

/// Programs that end with it, whatever goes wrong here.
struct Runs(Vec<Child>);

impl Runs {
    /// What else runs on the computer of a person. Whoever looks at all programs looks at these too, and here there are few.
    fn others() -> Self {
        let many = if cfg!(target_os = "linux") { 500 } else { 0 };
        let one = |_| Command::new("sleep").arg("1000000").stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap();
        Self((0..many).map(one).collect())
    }
}

impl Drop for Runs {
    fn drop(&mut self) {
        for one in &mut self.0 {
            let _ = one.kill();
            let _ = one.wait();
        }
    }
}

/// An engine that runs for a person who has one project.
struct Engine {
    host: Runs,
    folder: std::path::PathBuf,
    space: WorkspaceId,
    w: Window,
    _dir: tempfile::TempDir,
}

async fn begins(engine: &Path) -> Engine {
    let dir = tempfile::tempdir().unwrap();
    let (folder, shop) = (dir.path().join("data"), dir.path().join("shop"));
    // Its programs are found where the person's are, and there is only this one.
    let (home, bin) = (dir.path().join("home"), dir.path().join("bin"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    let me = std::env::current_exe().unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(me, bin.join("claude")).unwrap();
    #[cfg(windows)]
    std::fs::copy(me, bin.join("claude.exe")).unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths([bin].into_iter().chain(std::env::split_paths(&path))).unwrap();
    std::fs::create_dir_all(shop.join("src")).unwrap();
    (0..200).for_each(|n| std::fs::write(shop.join(format!("src/{n}.rs")), WORDS.repeat(10)).unwrap());
    let git = |args: &[&str]| {
        assert!(
            Command::new("git")
                .current_dir(&shop)
                .args(["-c", "user.name=Me", "-c", "user.email=me@example.com"])
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        )
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "All"]);
    let mut host = Command::new(engine);
    // With the token of whoever runs this its `gh` would ask GitHub for their news.
    let signs_in =
        |name: &str| ["TOKEN", "SECRET", "GH_CONFIG_DIR", "XDG_CONFIG_HOME"].iter().any(|it| name.contains(it));
    for (name, _) in std::env::vars_os().filter(|it| signs_in(&it.0.to_string_lossy().to_uppercase())) {
        host.env_remove(name);
    }
    // It asks no network for anything, and no store of keys.
    let host = host
        .arg(&folder)
        .env("PATH", path)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("NOVA_SETUP_TRY", &home)
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nowhere")
        .env("SHELL", "/bin/sh")
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let host = Runs(vec![host]);
    while !folder.join("host.lock").exists() {
        sleep(Duration::from_millis(10));
    }
    let mut w = Window::open(&folder);
    let space = WorkspaceId::new();
    w.ok(Act::MakeWorkspace { id: space, name: "Shop".into(), folder: Some(shop.display().to_string()) }).await;
    Engine { host, folder, space, w, _dir: dir }
}

/// One more session, and what it is to do.
async fn session(w: &mut Window, space: WorkspaceId, name: String, words: &str) -> ThingId {
    let thing = ThingId::new();
    let kind = Kind::Thread { pick: Some(big()) };
    w.ok(Act::Make { id: thing, workspace: space, kind, name: Some(name) }).await;
    w.say(thing, words).await;
    thing
}

/// What this program holds, in MB, as the system tells it to a person.
fn holds(of: &Child) -> f64 {
    let bytes = if cfg!(target_os = "linux") {
        let all = std::fs::read_to_string(format!("/proc/{}/status", of.id())).unwrap();
        let own = all.lines().find_map(|it| it.strip_prefix("RssAnon:")).unwrap();
        own.trim().trim_end_matches(" kB").parse::<u64>().unwrap() * 1024
    } else {
        let all = (nova_host::Limits::default().programs)();
        all.iter().find(|it| it.id == of.id()).unwrap().bytes
    };
    bytes as f64 / 1e6
}

/// What it holds after its start, after the day, and after so many seconds of rest.
async fn day(engine: &Path, seconds: u64) -> [f64; 3] {
    let Engine { host, folder, space, mut w, _dir } = begins(engine).await;
    w.wait(5_000).await;
    let first = holds(&host.0[0]);
    if let Ok(at) = std::env::var("WORKS_BEGINS") {
        std::fs::write(at, host.0[0].id().to_string()).unwrap();
    }
    let mut most = first;
    for round in 0..10 {
        let mut all = vec![];
        for n in 0..3 {
            let steps = if n == 0 { 400 } else { 20 };
            let words = format!("Read all of it, so many steps: {steps}");
            all.push(session(&mut w, space, format!("Part {round}.{n}"), &words).await);
        }
        // Another window comes, looks at the talks while they go on, and leaves.
        let mut other = Window::open(&folder);
        for thing in &all {
            w.look_at(*thing).await;
            other.look_at(*thing).await;
        }
        w.send(Up::Get { id: round, get: Get::Find { text: "reader".into(), count: 100 } });
        w.until("it is found", |w| w.got.len() + w.no.len() > round as usize).await;
        w.until("all of it is done", |w| all.iter().all(|it| !w.busy(*it))).await;
        most = most.max(holds(&host.0[0]));
        // What a window keeps is not what is asked here.
        w.items.clear();
    }
    let last = holds(&host.0[0]);
    w.wait(seconds * 1_000).await;
    let rests = holds(&host.0[0]);
    eprintln!("  {first:.1} MB at first, {last:.1} after the day, {rests:.1} after {seconds} s of rest");
    drop(host);
    sleep(Duration::from_secs(1));
    [first, last.max(most), rests]
}

/// A day that is the same each time. Minutes.
struct Luck(u64);

impl Luck {
    fn of(&mut self, from: f64, to: f64) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        from + (to - from) * (self.0 >> 33) as f64 / f64::from(1u32 << 31)
    }
}

const AT_WORK: &str = "agents at work";
const AT_REST: &str = "agents that rest";

fn big() -> Pick {
    Pick { agent: "claude".into(), model: Some("big".into()), effort: None }
}

/// What a program is, and what it holds for itself alone, in MB.
type Kinds = BTreeMap<&'static str, (usize, f64)>;

/// The engine and all below it.
#[derive(Default)]
struct Counts {
    kinds: Kinds,
    /// The programs of agents that are there, and how many seconds of a processor all of them took until now, with those that ended.
    agents: Vec<u32>,
    took: f64,
}

/// `works`: the sessions that are at work.
#[cfg(target_os = "linux")]
fn all_of(engine: u32, works: &HashSet<String>) -> Counts {
    let read = |id: u32, what: &str| std::fs::read(format!("/proc/{id}/{what}")).unwrap_or_default();
    let all = std::fs::read_dir("/proc").unwrap().filter_map(|it| it.ok()?.file_name().to_str()?.parse::<u32>().ok());
    let stat = |id: u32| {
        let all = String::from_utf8_lossy(&read(id, "stat")).into_owned();
        let all: Vec<u64> =
            all.rsplit(')').next()?.split_whitespace().skip(1).map(|it| it.parse().unwrap_or(0)).collect();
        // Its own, and that of those it waited for.
        Some((*all.first()? as u32, all.get(10..14)?.iter().sum::<u64>() as f64 / 100.0))
    };
    let stats: HashMap<u32, (u32, f64)> = all.filter_map(|id| Some((id, stat(id)?))).collect();
    let parents: HashMap<u32, u32> = stats.iter().map(|(id, it)| (*id, it.0)).collect();
    let mut counts = Counts::default();
    for &id in parents.keys() {
        let mut at = id;
        while at != engine
            && let Some(next) = parents.get(&at)
        {
            at = *next;
        }
        if at != engine {
            continue;
        }
        let words = String::from_utf8_lossy(&read(id, "cmdline")).replace('\0', " ");
        let env = String::from_utf8_lossy(&read(id, "environ")).into_owned();
        let session = env.split('\0').find_map(|it| it.strip_prefix("NOVA_SESSION=")).unwrap_or_default();
        let own = String::from_utf8_lossy(&read(id, "status")).into_owned();
        let Some(own) = own.lines().find_map(|it| it.strip_prefix("RssAnon:")) else { continue };
        let own = own.trim().trim_end_matches(" kB").parse::<f64>().unwrap_or(0.0) * 1024.0 / 1e6;
        let rests = !works.contains(session);
        let kind = match () {
            () if id == engine => "the engine",
            () if words.contains(" mcp ") && rests => "Nova's tools of an agent that rests",
            () if words.contains(" mcp ") => "Nova's tools of an agent at work",
            () if words.contains("--input-format") && rests => AT_REST,
            () if words.contains("--input-format") => AT_WORK,
            () => "what agents run, and all else",
        };
        if [AT_REST, AT_WORK].contains(&kind) {
            counts.agents.push(id);
        }
        counts.took += stats[&id].1;
        let sum = counts.kinds.entry(kind).or_default();
        *sum = (sum.0 + 1, sum.1 + own);
    }
    counts
}

#[cfg(not(target_os = "linux"))]
fn all_of(_: u32, _: &HashSet<String>) -> Counts {
    panic!("this is counted on Linux");
}

/// One person and thirty sessions, so many minutes by the clock: what every program holds, on average and at most, and how many of the
/// messages to an old session found its program there.
async fn all(engine: &Path, minutes: u64) -> String {
    let Engine { host, space, mut w, _dir, .. } = begins(engine).await;
    let id = host.0[0].id();
    let (mut luck, began, end) = (Luck(7), Instant::now(), Duration::from_secs(minutes * 60));
    let slow: f64 = std::env::var("WORKS_SLOW").ok().and_then(|it| it.parse().ok()).unwrap_or(1.0);
    // Each session, and how many messages it still gets. Those that wait for the person, the one that waits longest first.
    let (mut made, mut left, mut waits) = (vec![], vec![], Vec::<usize>::new());
    let (mut sum, mut most, mut looks, mut all_most) = (Kinds::new(), Kinds::new(), 0usize, 0.0f64);
    let (mut shown, mut next, mut count) = (None::<ThingId>, Instant::now(), Instant::now());
    let (mut found, mut old, mut at_work) = (0, 0, 0usize);
    let (mut begun, mut took_all) = (HashSet::new(), 0.0);
    let mut rests = HashMap::<usize, bool>::new();
    while began.elapsed() < end {
        w.wait(200).await;
        for at in 0..made.len() {
            let busy = w.busy(made[at]);
            // It came to rest since the last look.
            if !busy && rests.insert(at, true) == Some(false) {
                waits.push(at);
            }
        }
        if count <= Instant::now() {
            count += Duration::from_secs(3);
            let works: HashSet<_> = made.iter().filter(|it| w.busy(**it)).map(|it| it.to_string()).collect();
            at_work += works.len();
            looks += 1;
            let now = all_of(id, &works);
            all_most = all_most.max(now.kinds.values().map(|it| it.1).sum());
            (begun, took_all) = (&begun | &now.agents.into_iter().collect(), now.took);
            for (kind, (many, mb)) in now.kinds {
                let all = sum.entry(kind).or_default();
                *all = (all.0 + many, all.1 + mb);
                let top = most.entry(kind).or_default();
                *top = (top.0.max(many), top.1.max(mb));
            }
        }
        if next > Instant::now() {
            continue;
        }
        // Where nobody waits for them they begin another one, and never have more than ten in hand.
        let busy = made.iter().filter(|it| w.busy(**it)).count();
        let goes_on = !waits.is_empty() && (busy + waits.len() >= 10 || made.len() == 30 || luck.of(0.0, 1.0) < 0.7);
        let at = if goes_on {
            if luck.of(0.0, 1.0) < 0.3 { waits.pop().unwrap() } else { waits.remove(0) }
        } else if made.len() < 30 && busy + waits.len() < 10 {
            let thing = ThingId::new();
            let kind = Kind::Thread { pick: Some(big()) };
            w.ok(Act::Make { id: thing, workspace: space, kind, name: Some(format!("Part {}", made.len())) }).await;
            made.push(thing);
            left.push(luck.of(2.0, 6.0) as usize);
            made.len() - 1
        } else {
            continue;
        };
        let thing = made[at];
        if let Some(last) = shown.replace(thing).filter(|it| *it != thing) {
            w.send(Up::Close { thing: last });
        }
        w.look_at(thing).await;
        w.ok(Act::Seen { id: thing }).await;
        // They read what it did, and write for a while: the window says so with the first letter.
        w.wait((slow * luck.of(8.0, 30.0) * 1_000.0) as u64).await;
        if left[at] > 0 {
            if goes_on {
                let there = all_of(id, &HashSet::from([thing.to_string()]));
                old += 1;
                found += there.kinds.get(AT_WORK).map_or(0, |it| it.0.min(1));
            }
            w.send(Up::Soon(Some(Soon { thing, workspace: space, pick: big() })));
            w.wait((slow * luck.of(4.0, 10.0) * 1_000.0) as u64).await;
        }
        next = Instant::now() + Duration::from_secs_f64(slow * luck.of(3.0, 12.0));
        if left[at] == 0 {
            continue;
        }
        left[at] -= 1;
        let steps = luck.of(1.0, 30.0) as usize;
        w.say(
            thing,
            &format!("Read so many steps: {steps} and work for so many seconds: {}", luck.of(120.0, 540.0) as u64),
        )
        .await;
        rests.insert(at, false);
        // What a window keeps is not what is asked here.
        w.items.clear();
    }
    let each = looks as f64;
    let mut says =
        format!("| Kind | Programs, on average | at most | MB, on average | at most |\n|---|---:|---:|---:|---:|\n");
    for (kind, (many, mb)) in &sum {
        let top = most[kind];
        says += &format!("| {kind} | {:.1} | {} | {:.0} | {:.0} |\n", *many as f64 / each, top.0, mb / each, top.1);
    }
    let whole: f64 = sum.values().map(|it| it.1).sum();
    says += &format!(
        "| **all of it** | {:.1} | | **{:.0}** | {all_most:.0} |\n",
        sum.values().map(|it| it.0).sum::<usize>() as f64 / each,
        whole / each
    );
    says += &format!(
        "{} sessions, {:.1} at work on average. For {found} of {old} messages to an old session its program was there with the first \
         letter. {} programs of agents began, and all together took {took_all:.0} s of a processor",
        made.len(),
        at_work as f64 / each,
        begun.len()
    );
    drop(host);
    sleep(Duration::from_secs(1));
    says
}

/// One such minute, and what the engine took of it: hundredths of one core.
async fn minute(engine: &Path, seconds: u64, agents: usize) -> f64 {
    let Engine { host, space, mut w, _dir, .. } = begins(engine).await;
    let mut all = vec![];
    for n in 0..agents {
        let words = format!("Work for so many seconds: {}", seconds + 15);
        all.push(session(&mut w, space, format!("Part {n}"), &words).await);
    }
    // As with a person: one of them is looked at, the others stand in the list.
    w.look_at(all[0]).await;
    w.until("all of them work", |w| all.iter().all(|it| w.busy(*it))).await;
    w.wait(5_000).await;
    if let Ok(at) = std::env::var("WORKS_BEGINS") {
        std::fs::write(at, host.0[0].id().to_string()).unwrap();
    }
    let (was, came, began) = (took(&host.0[0]), w.came, Instant::now());
    w.wait(seconds * 1_000).await;
    let (now, over) = (took(&host.0[0]), began.elapsed().as_secs_f64());
    let ended = all.iter().filter(|it| !w.busy(**it)).map(|it| w.thing(*it).line.clone()).collect::<Vec<_>>();
    assert!(ended.is_empty(), "ended too soon: {ended:?}");
    eprintln!("  {:.2} s of a processor in {over:.1} s, and {} things told to the window", now - was, w.came - came);
    drop(host);
    // Its agents end when nobody hears them.
    sleep(Duration::from_secs(1));
    (now - was) / over * 100.0
}

fn number_of(n: usize, usual: u64) -> u64 {
    std::env::args().nth(n).and_then(|it| it.parse().ok()).unwrap_or(usual)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if Path::new(&args[0]).file_stem().is_some_and(|it| it == "claude") {
        speaks(&args[1..]);
        return ExitCode::SUCCESS;
    }
    let whole = args.get(1).is_some_and(|it| it == "day");
    let number = |n: usize, usual| number_of(n, usual);
    let (seconds, agents) = (number(1, 60), number(2, 6) as usize);
    let programs: Vec<_> = args.iter().skip(3).map(|it| std::path::absolute(it).unwrap()).collect();
    let rounds = std::env::var("WORKS_ROUNDS").ok().and_then(|it| it.parse().ok()).unwrap_or(1);
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    if whole {
        for program in args.iter().skip(3).map(|it| std::path::absolute(it).unwrap()) {
            let [first, most, rests] = runtime.block_on(day(&program, number(2, 60)));
            println!(
                "{}: {first:.1} MB after its start, {most:.1} at most, {rests:.1} at rest after a day: {:.1} more",
                program.display(),
                rests - first
            );
        }
        return ExitCode::SUCCESS;
    }
    if args.get(1).is_some_and(|it| it == "all") {
        if std::env::var_os("WORKS_HOLDS").is_none() {
            // SAFETY: no other thread of this program reads it yet.
            unsafe { std::env::set_var("WORKS_HOLDS", HOLDS.to_string()) };
        }
        // The same day at the same time, each on a thread of its own.
        let days: Vec<_> = programs
            .into_iter()
            .map(|it| {
                std::thread::spawn(move || {
                    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
                    let says = runtime.block_on(all(&it, number_of(2, 60)));
                    (it, says)
                })
            })
            .collect();
        for day in days {
            let (program, says) = day.join().unwrap();
            println!("\n{}\n\n{says}", program.display());
        }
        return ExitCode::SUCCESS;
    }
    let _others = Runs::others();
    let mut all = vec![vec![]; programs.len()];
    for n in 0..rounds {
        for at in 0..programs.len() {
            // Who begins changes.
            let at = if n % 2 == 1 { programs.len() - 1 - at } else { at };
            all[at].push(runtime.block_on(minute(&programs[at], seconds, agents)));
        }
    }
    for (program, mut cpu) in programs.iter().zip(all) {
        cpu.sort_by(f64::total_cmp);
        println!(
            "{}: {:.2} % of one core with {agents} agents at work, the middle of {rounds} ({:.2} to {:.2})",
            program.display(),
            cpu[cpu.len() / 2],
            cpu[0],
            cpu[cpu.len() - 1]
        );
    }
    ExitCode::SUCCESS
}
