//! seqd: headless Sequence daemon. Runs agents without the window.
//! Usage:
//!   seqd detect                         list agent CLIs on PATH
//!   seqd run [--mode ask|auto|skip] [--rpc] <program> [args...]   run a CLI, print events as JSON lines, persist to the store
//!                                       (refused past the spend cap or parallel runs; held to the run timeout, retries, internet)
//!   seqd threads | memory [query] | usage <agent>
//!   seqd mcp-approve --socket <path> --run <id>   stdio MCP server for Claude's --permission-prompt-tool
//!   seqd accounts|usage|clis ...               JSON over seq-accounts, seq-usage, seq-clis (docs/CORE-API.md)
//!   seqd usage habits [--days 7] [--json]       the habits that burned the most tokens, read-only (weekly habit review)
//!   seqd watch [--interval MS] [--once]         live event lines (accounts://, usage://)
//!   seqd statusline --account ID               Claude statusLine command: stores rate_limits
//!   seqd mcp --socket <path> --run <id> [--depth N]   harness MCP server (approve, delegate, await, memory)
//!   seqd mcp thread                     Sequence's own MCP server for a Pilot in one thread (env SEQUENCE_THREAD_ID, SEQUENCE_PILOT_ID)
//!   seqd gate-hook --project <dir> --gate <id> --event push|merge --branch <name> --sha <commit>
//!   seqd demo delegation --bins <dir>          fake lead delegates to a fake sub-agent through seq-mcp
//!   seqd connector-run --id <id> ... (-- <command> | --url <url>)   one of the person's MCP servers (connector.rs)
//!   seqd members <init|invite|accept|list|invites|remove|agents> ...   D2 project members (invite needs --relay; accept also on this computer)
//!   seqd session location <thread> [local|cloud]   where a session runs (cloud: coming_soon)
//!   seqd chat <command> ['<json args>']        one chat back-end command (pilots, unread, goals, queue, /btw)
//!   seqd home <command> ['<json args>']        one Home or Factory back-end command (overview, waiting, control, tickets)
//!   seqd settings <command> ['<json args>']    one settings, search or notifications command (settingsapi)
//!   seqd memory <memory_*|session_*> ['<json args>']   one memory back-end command (otherwise the legacy note list)
//!   seqd ticket <new|list|show|move|fail> ... [--json]   software factory tickets (`seqd ticket` prints the usage)
//!   seqd factory <use <path>|use --clear|show|profiles> [--json]   the database the app reads the factory's tickets in (default: the store); the agent profiles
//!   seqd brain <import [--from DIR]|query --question TEXT [--keyword W]...> [--json]   the person's imported history (brain.db)
//!   seqd corpus <add|list|sync|search|read|remove> ... [--json]   the company corpus (corpus.db): Zoom/Teams transcripts, Slack exports, folders
//!   seqd import setup --from claude|codex --workspace ID|NAME [--sections ...] [--dry-run] | --scan | --history | --undo ID
//!                                      bring a Claude Code or Codex setup into a workspace (ticket 143; `seqd import` prints the usage)
//! Store path: $SEQUENCE_DB, else <data dir>/sequence.db (--data, $SEQUENCE_DATA or ~/.sequence)
mod brief;
mod cli;
mod connector;
use sequence_core::approval::{ApprovalHub, Decision, Mode};
use sequence_core::{AgentEvent, AgentRun, AgentSpec, Store};

fn day() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("d{}", secs / 86_400) // epoch-day key; formatting into a date is a UI concern
}

// A shipped build never has seq-vault's test switch, which keeps secrets in a throwaway store (CONTRIBUTING.md).
#[cfg(not(debug_assertions))]
const _: () = assert!(
    !seq_vault::TEST_SWITCH,
    "a release build linked seq-vault's test switch (`testing`, a dev-dependency feature)"
);

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Answered before anything opens the store (it printed the usage and exit 2 before).
    if matches!(
        args.first().map(String::as_str),
        Some("--version" | "-V" | "version")
    ) {
        println!("seqd {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.first().map(String::as_str) == Some("mcp-approve") {
        let get = |k: &str| {
            args.iter()
                .position(|a| a == k)
                .and_then(|i| args.get(i + 1))
                .cloned()
                .unwrap_or_default()
        };
        let (socket, run) = (std::path::PathBuf::from(get("--socket")), get("--run"));
        let stdin = tokio::io::BufReader::new(tokio::io::stdin());
        let r =
            sequence_core::approval::serve_mcp_stdio(stdin, tokio::io::stdout(), |tool, input| {
                let (socket, run) = (socket.clone(), run.clone());
                async move {
                    sequence_core::approval::ask_over_socket_why(&socket, &run, &tool, &input).await
                }
            })
            .await;
        if let Err(e) = r {
            eprintln!("mcp-approve: {e}");
            std::process::exit(1);
        }
        return;
    }
    let sub = args.get(1).map(String::as_str);
    match args.first().map(String::as_str) {
        Some("accounts") => return cli::accounts(&args).await,
        Some("usage") if sub == Some("habits") => return cli::usage_habits(&args),
        Some("usage") if sub == Some("check") => return cli::usage_check(&args),
        Some("usage")
            if matches!(
                sub,
                Some("summary" | "matrix" | "blocks" | "limits" | "rescan" | "hold" | "release")
            ) =>
        {
            return cli::usage(&args);
        }
        Some("clis") => return cli::clis(&args),
        Some("members") => return cli::members(&args),
        Some("contacts") => return cli::contacts(&args),
        Some("workspaces") => return cli::workspaces(&args),
        Some("member-relay") => return cli::member_relay(&args),
        Some("session") => return cli::session(&args),
        Some("chat") => return cli::chat(&args),
        Some("home") => return cli::home(&args),
        Some("settings") => return cli::settings(&args),
        Some("memory")
            if args
                .get(1)
                .is_some_and(|c| sequence_core::memapi::COMMANDS.contains(&c.as_str())) =>
        {
            return cli::memory(&args)
        }
        Some("ticket") => return cli::ticket(&args),
        Some("factory") => return cli::factory(&args),
        Some("brain") => return cli::brain(&args),
        Some("corpus") => return cli::corpus(&args),
        Some("import") => return cli::import(&args),
        Some("watch") => return cli::watch(&args),
        Some("statusline") => return cli::statusline(&args),
        Some("mcp") => return cli::mcp(&args).await,
        Some("gate-hook") => cli::gate_hook(&args),
        Some("demo") => return cli::demo(&args).await,
        Some("connector-run") => return connector::run(&args[1..]).await,
        _ => {}
    }
    // The agents the person added are read from this data folder (`--data`), never the default one (#1238).
    if let Ok(d) =
        sequence_core::fakeguard::data_dir(cli::opt(&args, "--data").map(std::path::PathBuf::from))
    {
        sequence_core::providers::set_data_dir(&d);
    }
    // Never the cwd (that put sequence.db in the repo): $SEQUENCE_DB, else the data dir.
    let db = std::env::var("SEQUENCE_DB").unwrap_or_else(|_| {
        let d = cli::data_dir(&args);
        let _ = std::fs::create_dir_all(&d);
        d.join("sequence.db").to_string_lossy().into_owned()
    });
    let store = match Store::open(&db) {
        Ok(s) => s,
        Err(e) => {
            // Usually the app holds the database for a moment: say so and exit, never panic.
            eprintln!(
                "seqd: cannot open the store at {db}: {e} (is another process writing to it? try again)"
            );
            std::process::exit(1);
        }
    };
    match args.first().map(String::as_str) {
        Some("detect") => {
            for c in seq_clis::detect() {
                println!("{}", crate::json_to_string(&c).unwrap());
            }
        }
        Some("threads") => {
            for t in store.threads().unwrap() {
                println!("{}", crate::json_to_string(&t).unwrap());
            }
        }
        Some("switches") => {
            let thread = args.get(1).and_then(|t| t.parse().ok());
            for v in store.provider_switches(thread).unwrap() {
                println!("{v}");
            }
        }
        Some("memory") => {
            // The layered engine is the note store now (ticket 1556): the flat `memory` table stays as
            // the rollback path only.
            for m in store
                .mem_notes(
                    "me",
                    &sequence_core::memlayers::NoteFilter {
                        query: args.get(1).cloned(),
                        limit: Some(100),
                        ..Default::default()
                    },
                )
                .unwrap()
            {
                println!("{}", crate::json_to_string(&m).unwrap());
            }
        }
        Some("usage") => println!(
            "{}",
            crate::json_to_string(
                &store
                    .usage(args.get(1).map(String::as_str).unwrap_or(""))
                    .unwrap()
            )
            .unwrap()
        ),
        Some("brief") if args.len() > 1 => {
            match brief::run(&args[1..], &store, std::path::Path::new(&db)).await {
                Ok(line) => println!("{line}"),
                Err(e) => {
                    eprintln!("brief: {e}");
                    std::process::exit(1);
                }
            }
        }
        Some("run") if args.len() > 1 => {
            // seqd run [--mode ask|auto|skip] [--rpc] <program> [args...]
            // Approvals arrive as {"type":"approval"} lines; answer on stdin with `<id> allow|always|deny`.
            let mut rest = &args[1..];
            let mut mode = Mode::Auto;
            let mut rpc = false;
            loop {
                match rest.first().map(String::as_str) {
                    Some("--mode") if rest.len() > 1 => {
                        mode = serde_json::from_value(serde_json::json!(rest[1]))
                            .unwrap_or(Mode::Auto);
                        rest = &rest[2..];
                    }
                    Some("--rpc") => {
                        rpc = true;
                        rest = &rest[1..];
                    }
                    _ => break,
                }
            }
            // The spend cap, parallel runs and the other runtime settings hold here as they do in the app (fail closed).
            let limits = store
                .run_start_check(|| cli::spend(&args), None)
                .unwrap_or_else(|e| {
                    println!("{}", serde_json::json!({ "error": e }));
                    std::process::exit(1)
                });
            let program = &rest[0];
            let name = std::path::Path::new(program)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("agent")
                .to_string();
            let (hub, mut asks) = ApprovalHub::new(mode);
            hub.refuse_unseated();
            // Always-allow rules are shared with the app through the same database.
            let rule_db = db.clone();
            hub.load_rules(store.rules().unwrap_or_default(), move |r| {
                if let Ok(s) = Store::open(&rule_db) {
                    let _ = s.add_rule(r);
                }
            });
            tokio::spawn(async move { while asks.recv().await.is_some() {} });
            // The run is known by the folder it runs in, so that folder's workspace (its mode, rules and admins' policy)
            // holds it.
            let folder = std::env::current_dir()
                .and_then(std::fs::canonicalize)
                .map(brief::plain)
                .ok();
            let th = store
                .create_thread_as(
                    &rest[1..].join(" "),
                    &name,
                    None,
                    "chat",
                    folder.as_deref().and_then(|f| f.to_str()),
                )
                .unwrap();
            let run_id = sequence_core::runs::RunRegistry::default().run_id(th, &name);
            hub.set_run_mode(&run_id, mode);
            sequence_core::workspace_rules::pin_workspace(&hub, &store, th, &run_id);
            if let Some(why) = sequence_core::workspace_rules::agent_barred(&store, th, &name) {
                let _ = store.set_status(th, "failed");
                println!("{}", serde_json::json!({ "error": why }));
                std::process::exit(1);
            }
            store
                .add_run_message(&run_id, th, "user", "text", &rest[1..].join(" "))
                .unwrap();
            sequence_core::limits::apply_internet(&hub, &run_id, limits.internet);
            let mut spec = AgentSpec::new(program).with_approvals(hub.clone(), &run_id);
            spec.args = rest[1..].to_vec();
            spec.rpc_stdio = rpc;
            store.set_status(th, "running").unwrap();
            let hub2 = hub.clone();
            std::thread::spawn(move || {
                for line in std::io::stdin().lines().map_while(Result::ok) {
                    let mut it = line.split_whitespace();
                    if let (Some(id), Some(d)) = (it.next(), it.next()) {
                        let d = match d {
                            "allow" => Decision::Allow,
                            "always" => Decision::AllowAlways,
                            _ => Decision::Deny,
                        };
                        hub2.respond(id, d);
                    }
                }
            });
            let d = day();
            for attempt in 0..=limits.retries {
                if attempt > 0 {
                    // The runner let go of the run's state as the last attempt ended: the retry is seated, pinned to
                    // its folder's workspace, checked against it and limited again, as the first was.
                    hub.set_run_mode(&run_id, mode);
                    sequence_core::workspace_rules::pin_workspace(&hub, &store, th, &run_id);
                    if let Some(why) =
                        sequence_core::workspace_rules::agent_barred(&store, th, &name)
                    {
                        let _ = store.set_status(th, "failed");
                        println!("{}", serde_json::json!({ "error": why }));
                        std::process::exit(1);
                    }
                    sequence_core::limits::apply_internet(&hub, &run_id, limits.internet);
                }
                let mut h = AgentRun::spawn(&spec).expect("spawn agent");
                let until = tokio::time::Instant::now()
                    + std::time::Duration::from_millis(limits.timeout_ms);
                let mut stopped = false;
                loop {
                    let e = if stopped {
                        h.events.recv().await
                    } else {
                        match tokio::time::timeout_at(until, h.events.recv()).await {
                            Ok(e) => e,
                            Err(_) => {
                                h.kill();
                                stopped = true;
                                let minutes = limits.timeout_ms / 60_000;
                                Some(AgentEvent::Error {
                                    message: format!(
                                        "Stopped after {minutes} min, the run timeout."
                                    ),
                                })
                            }
                        }
                    };
                    let Some(e) = e else { break };
                    store
                        .record_run_event_id(&run_id, th, &name, &d, &e)
                        .unwrap();
                    println!("{}", crate::json_to_string(&e).unwrap());
                }
                if store
                    .thread(th)
                    .ok()
                    .flatten()
                    .is_some_and(|t| sequence_core::store::ThreadStatus::Done.is(&t.status))
                {
                    break;
                }
            }
        }
        _ => {
            eprintln!(
                "usage: seqd detect | run <program> [args...] | threads | memory [q] | usage <agent>"
            );
            std::process::exit(2);
        }
    }
}

// serde_json instantiates each `Deserialize` impl once per deserializer type. Parsing every
// input through `serde_json::Value` keeps one copy per type: the same impl the many `from_value`
// callsites already link (the app binary's 17 MiB cap).
#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<String> {
    serde_json::to_string(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<String> {
    serde_json::to_string_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_slice<T: serde::de::DeserializeOwned>(b: &[u8]) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(b)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_str<T: serde::de::DeserializeOwned>(s: &str) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(s.as_bytes())?)
}
