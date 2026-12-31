//! What the engine takes of a processor while agents work. They are programs that only speak like Claude Code: they think, write files,
//! run commands that print, and answer, as fast as a real one does, and all of it is made up. The rest is what people get.
//!
//!     cargo build --release -p nova-host --bin nova-host
//!     cargo run --release -p nova-host --example works 60 6 target/release/nova-host [another nova-host ...]
//!
//! So many seconds and so many agents. With several engines each gets such a time by turns, `WORKS_ROUNDS` times, so that two versions
//! are compared on one computer. It says what the engine alone took of one core, without its agents and without the window that looks
//! on. What it went into: `tools/works.py`. An engine with `pretend` in it is slower: that looks for files of a test at each word.
#![allow(clippy::unwrap_used, unused_imports)]

#[path = "../tests/desk/mod.rs"]
mod desk;

use desk::*;
use nova_model::*;
use serde_json::{Value, json};
use std::{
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
            sleep(Duration::from_millis(apart / 2 + u64::from(self.luck >> 16) % apart));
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
        self.streams(&block, "input_json_delta", "partial_json", &input.to_string(), 40, 33);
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
    let (says, hears) = mpsc::channel::<(Value, u64)>();
    std::thread::spawn(move || {
        let mut one = Speaks { message: 0, index: 0, call: 0, luck: std::process::id() };
        for (prompt, seconds) in hears {
            send(
                &json!({"type": "system", "subtype": "init", "session_id": "s1", "model": "big", "permissionMode": "auto",
                "user_message_uuids": [prompt]}),
            );
            send(
                &json!({"type": "user", "isReplay": true, "uuid": prompt, "message": {"role": "user", "content": []}}),
            );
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
                let said = text.split_once("seconds: ").and_then(|it| it.1.split_whitespace().next());
                let seconds = said.and_then(|it| it.parse().ok()).unwrap_or(0);
                let _ = says.send((line["uuid"].clone(), seconds));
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

/// One such minute, and what the engine took of it: hundredths of one core.
async fn minute(engine: &Path, seconds: u64, agents: usize) -> f64 {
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
    // It asks no network for anything, and no store of keys.
    let host = Command::new(engine)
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
    let mut all = vec![];
    for n in 0..agents {
        let thing = ThingId::new();
        let kind =
            Kind::Thread { pick: Some(Pick { agent: "claude".into(), model: Some("big".into()), effort: None }) };
        w.ok(Act::Make { id: thing, workspace: space, kind, name: Some(format!("Part {n}")) }).await;
        w.say(thing, &format!("Work for so many seconds: {}", seconds + 15)).await;
        all.push(thing);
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

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if Path::new(&args[0]).file_stem().is_some_and(|it| it == "claude") {
        speaks(&args[1..]);
        return ExitCode::SUCCESS;
    }
    let number = |n: usize, usual| args.get(n).and_then(|it| it.parse().ok()).unwrap_or(usual);
    let (seconds, agents) = (number(1, 60), number(2, 6) as usize);
    let programs: Vec<_> = args.iter().skip(3).map(|it| std::path::absolute(it).unwrap()).collect();
    let rounds = std::env::var("WORKS_ROUNDS").ok().and_then(|it| it.parse().ok()).unwrap_or(1);
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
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
