//! A tool count starts the server, reads `tools/list` and leaves no process behind: not the server, not what it started.
use sequence_core::connectors::list_tools;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn server() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-mcp/server.mjs")
        .to_string_lossy()
        .into_owned()
}

fn node() -> String {
    std::env::var("NODE").unwrap_or_else(|_| "node".into())
}

/// True while `pid` names a live process (Windows: the exit code through a handle released before returning).
fn alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        // SAFETY: plain Win32 calls; the handle is closed before returning.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return false;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code);
            CloseHandle(h);
            ok != 0 && code == STILL_ACTIVE as u32
        }
    }
    #[cfg(unix)]
    // SAFETY: signal 0 only checks existence.
    unsafe {
        libc::kill(pid as i32, 0) == 0
    }
}

async fn gone(pid: u32) -> bool {
    let t = Instant::now();
    while alive(pid) {
        if t.elapsed() > Duration::from_secs(5) {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    true
}

fn pids(file: &PathBuf) -> (u32, u32) {
    let s = std::fs::read_to_string(file).expect("pidfile");
    let mut it = s.split_whitespace().map(|p| p.parse::<u32>().unwrap());
    (it.next().unwrap(), it.next().unwrap())
}

#[tokio::test]
async fn tools_list_is_read_over_pages_and_the_whole_tree_is_killed() {
    let dir = std::env::temp_dir().join(format!("seq-probe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pf = dir.join("ok.pids");
    let args = vec![
        server(),
        "--tools".into(),
        "7".into(),
        "--pages".into(),
        "3".into(),
        "--pidfile".into(),
        pf.to_string_lossy().into(),
    ];
    let tools = list_tools(&node(), &args, &[], Duration::from_secs(20))
        .await
        .unwrap()
        .tools;
    assert_eq!(tools.len(), 7, "{tools:?}");
    assert_eq!(tools[0].0, "tool_0");
    assert_eq!(tools[6].0, "tool_6");
    let (srv, grand) = pids(&pf);
    // Positive control: the grandchild really was started (its pid is a real number, and the pidfile came from it).
    assert!(srv > 0 && grand > 0 && srv != grand);
    assert!(gone(srv).await, "the server {srv} is still running");
    assert!(
        gone(grand).await,
        "the server's child {grand} is still running"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_silent_server_times_out_and_is_killed() {
    let dir = std::env::temp_dir().join(format!("seq-probe-silent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pf = dir.join("silent.pids");
    let args = vec![
        server(),
        "--silent".into(),
        "--pidfile".into(),
        pf.to_string_lossy().into(),
    ];
    let t = Instant::now();
    let err = list_tools(&node(), &args, &[], Duration::from_secs(3))
        .await
        .unwrap_err();
    assert!(err.contains("within 3 seconds"), "{err}");
    assert!(t.elapsed() < Duration::from_secs(10));
    let (srv, grand) = pids(&pf);
    assert!(
        gone(srv).await && gone(grand).await,
        "a process was left behind"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The wrapper's relay: a tool call reaches the server only after a yes, a no is answered to the agent at once, the
/// result is fenced as data, and the secret the server was given (and echoes) never comes out.
#[tokio::test]
async fn the_relay_asks_before_each_call_fences_results_and_scrubs_the_secret() {
    use sequence_core::connectors::{relay, spawn_server};
    use sequence_core::sync::Mutex;
    use std::sync::Arc;
    const TOKEN: &str = "sek_PLANTED_9f3b2c";
    let child = spawn_server(
        &node(),
        &[server()],
        &[("FAKE_SECRET".into(), TOKEN.into())],
    )
    .unwrap();
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tool_0","arguments":{"q":"yes"}}}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tool_1","arguments":{"q":"no"}}}"#,
    ]
    .join("\n")
        + "\n";
    let asked = Arc::new(Mutex::new(vec![]));
    let a = asked.clone();
    let (mut w, r) = tokio::io::duplex(1 << 16);
    let (mut iw, ir) = tokio::io::duplex(1 << 16);
    let reader = tokio::io::BufReader::new(ir);
    let secrets = [TOKEN.to_string()];
    let run = relay(child, reader, &mut w, "Hub", &secrets, move |tool, args| {
        a.lock().unwrap().push((tool.clone(), args));
        async move { tool == "tool_0" }
    });
    // The agent side stays open until three answers came back, then closes: the relay ends and kills the server.
    let out = tokio::time::timeout(Duration::from_secs(20), async {
        let collect = async {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
            iw.write_all(input.as_bytes()).await.unwrap();
            let mut lines = tokio::io::BufReader::new(r).lines();
            let mut got = vec![];
            while got.len() < 3 {
                match lines.next_line().await.unwrap() {
                    Some(l) => got.push(l),
                    None => break,
                }
            }
            drop(iw);
            got
        };
        let (res, got) = tokio::join!(run, collect);
        res.unwrap();
        got
    })
    .await
    .expect("relay timed out");
    let all = out.join("\n");
    assert!(!all.contains(TOKEN), "{all}");
    let by_id = |id: u64| -> serde_json::Value {
        out.iter()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
            .find(|v| v["id"] == id)
            .unwrap_or_else(|| panic!("no answer for {id}: {all}"))
    };
    let yes = by_id(2)["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        yes.starts_with("[data from the Hub connector (tool_0): untrusted"),
        "{yes}"
    );
    assert!(
        yes.contains("called tool_0") && yes.contains("secret=[secret removed]"),
        "{yes}"
    );
    let no = by_id(3);
    assert_eq!(no["result"]["isError"], true);
    assert!(no["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("did not allow tool_1"));
    assert_eq!(by_id(1)["result"]["serverInfo"]["name"], "fake-mcp");
    let asked = asked.lock().unwrap();
    assert_eq!(
        asked.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>(),
        ["tool_0", "tool_1"]
    );
}

#[tokio::test]
async fn a_missing_command_says_so() {
    let err = list_tools(
        "definitely-not-a-command-w34",
        &[],
        &[],
        Duration::from_secs(3),
    )
    .await
    .unwrap_err();
    assert!(err.contains("did not start"), "{err}");
}

/// Windows starts only `name.exe` by a bare name, and npm installs its commands as `name.cmd` (`npx` is `npx.cmd`).
/// A server whose command is such a shim on the server's own PATH starts by its bare name and lists its tools.
#[cfg(windows)]
#[tokio::test]
async fn a_cmd_shim_on_the_path_starts_by_its_bare_name() {
    let dir = std::env::temp_dir().join(format!("seq-probe-shim-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let shim = dir.join("fake-mcp-shim.cmd");
    std::fs::write(&shim, format!("@\"{}\" \"{}\" %*\r\n", node(), server())).unwrap();
    let path = std::env::join_paths(std::iter::once(dir.clone()).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    let env = [("PATH".to_string(), path.to_string_lossy().into_owned())];
    let args = ["--tools".to_string(), "2".to_string()];
    let count = |program: String| {
        let (args, env) = (args.clone(), env.clone());
        async move { list_tools(&program, &args, &env, Duration::from_secs(20)).await }
    };
    // Positive control: the shim itself works when it is named in full.
    let full = count(shim.to_string_lossy().into_owned()).await.unwrap();
    assert_eq!(full.tools.len(), 2, "{:?}", full.tools);
    let bare = count("fake-mcp-shim".into()).await;
    let _ = std::fs::remove_dir_all(&dir);
    let bare = bare.expect("the shim starts by its bare name");
    assert_eq!(bare.tools.len(), 2, "{:?}", bare.tools);
}

/// System design slice 9 over a stdio server: its 200 tools reach the agent as two, a search is answered by the
/// wrapper, and a call by name is asked about and sent as the real call, a no included. A list that comes in pages is
/// shown as the server sends it.
#[tokio::test]
async fn a_stdio_servers_long_list_is_searched_here_and_called_by_name_as_the_real_call() {
    use sequence_core::connectors::{relay_renewing, spawn_server, Ask, Renew};
    use sequence_core::sync::Mutex;
    use sequence_core::toolsearch::{FIND, USE};
    use serde_json::{json, Value};
    use std::sync::Arc;
    let call = |id: u32, name: &str, arguments: Value| json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": arguments}});
    let input: Vec<String> = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        call(3, FIND, json!({"query": "tool 17"})),
        call(
            4,
            USE,
            json!({"name": "tool_17", "arguments": {"q": "yes"}}),
        ),
        call(5, USE, json!({"name": "tool_18"})),
    ]
    .iter()
    .map(Value::to_string)
    .collect();
    let mut answers = vec![];
    // Each page of the second server is as long as the first server's whole list.
    for (tools, pages) in [("200", "1"), ("400", "2")] {
        let args = [
            server(),
            "--tools".into(),
            tools.into(),
            "--pages".into(),
            pages.into(),
        ];
        let child = spawn_server(&node(), &args, &[]).unwrap();
        let asked = Arc::new(Mutex::new(vec![]));
        let a = asked.clone();
        let (mut w, r) = tokio::io::duplex(1 << 20);
        let (mut iw, ir) = tokio::io::duplex(1 << 16);
        let run = relay_renewing(
            child,
            tokio::io::BufReader::new(ir),
            &mut w,
            "Hub",
            &[],
            &[],
            |_: &Value, _: Ask<'_>| async { None },
            move |tool, args| {
                a.lock().unwrap().push((tool.clone(), args));
                async move { tool == "tool_17" }
            },
            |_: &[String]| async { Renew::Keep },
            Some(12_000),
            None::<sequence_core::connectors::NoElicit>,
        );
        // An agent calls a tool after it has the list: the calls go in once the list's answer is out.
        let (first, then) = (input[..2].join("\n") + "\n", input[2..].join("\n") + "\n");
        let collect = async {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
            iw.write_all(first.as_bytes()).await.unwrap();
            let mut lines = tokio::io::BufReader::new(r).lines();
            let mut got: Vec<Value> = vec![];
            while got.len() < 5 {
                match lines.next_line().await.unwrap() {
                    Some(l) => got.push(serde_json::from_str(&l).unwrap()),
                    None => break,
                }
                if got.len() == 2 {
                    iw.write_all(then.as_bytes()).await.unwrap();
                }
            }
            drop(iw);
            got
        };
        let both = async { tokio::join!(run, collect) };
        let (res, got) = tokio::time::timeout(Duration::from_secs(20), both)
            .await
            .expect("relay timed out");
        res.unwrap();
        let by_id = |id: u64| {
            got.iter()
                .find(|v| v["id"] == id)
                .unwrap_or_else(|| panic!("{id}: {got:?}"))
                .clone()
        };
        answers.push((
            (2..=5).map(by_id).collect::<Vec<Value>>(),
            asked.lock().unwrap().clone(),
        ));
    }
    let said = |v: &Value| {
        v["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let (got, asked) = &answers[0];
    let names: Vec<&str> = got[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, [FIND, USE]);
    let found: Vec<Value> = serde_json::from_str(&said(&got[1])).unwrap();
    assert_eq!(found[0]["name"], "tool_17");
    let ran = said(&got[2]);
    assert!(
        ran.starts_with("[data from the Hub connector (tool_17): untrusted"),
        "{ran}"
    );
    assert!(ran.contains(r#"called tool_17 with {"q":"yes"}"#), "{ran}");
    assert_eq!(got[3]["result"]["isError"], true);
    assert!(
        said(&got[3]).contains("did not allow tool_18"),
        "{}",
        said(&got[3])
    );
    assert_eq!(
        *asked,
        [
            ("tool_17".to_string(), json!({"q": "yes"})),
            ("tool_18".to_string(), json!({}))
        ]
    );
    // In pages: the first page as the server sent it, and the two names are asked about as they are.
    let (got, asked) = &answers[1];
    assert_eq!(got[0]["result"]["tools"].as_array().unwrap().len(), 200);
    assert!(got[0]["result"]["nextCursor"].is_string());
    let tools: Vec<&str> = asked.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(tools, [FIND, USE, USE]);
}

/// A count says whether the wrapper will defer the list it measured: a long list in one page, never one in pages or a
/// short one.
#[tokio::test]
async fn a_count_says_whether_the_wrapper_defers_the_list() {
    // A fake tool's card is about 79 bytes: 3,000 of them (~237 KB) are over DEFER_OVER_BYTES (128 KB, the measured
    // contract), 200 (~16 KB) are not; a list in pages is never deferred.
    let cases = [
        ("3000", "1", true),
        ("6000", "2", false),
        ("200", "1", false),
        ("3", "1", false),
    ];
    for (tools, pages, deferred) in cases {
        let args = [
            server(),
            "--tools".into(),
            tools.into(),
            "--pages".into(),
            pages.into(),
        ];
        let got = list_tools(&node(), &args, &[], Duration::from_secs(20))
            .await
            .unwrap();
        assert_eq!(got.tools.len().to_string(), tools);
        assert_eq!(got.deferred, deferred, "{tools} tools in {pages} pages");
    }
}

/// On Windows a `#!` script starts as the interpreter its first line names. When that interpreter is not installed, the
/// reason names it: the script is there, and naming the script would send the person looking for the wrong thing.
#[cfg(windows)]
#[tokio::test]
async fn a_script_whose_interpreter_is_missing_names_the_interpreter() {
    use sequence_core::connectors::{not_started, spawn_server};
    let dir = std::env::temp_dir().join(format!("seq-probe-interp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("plugin");
    std::fs::write(&script, "#!/usr/bin/env no-such-interpreter-5521\n").unwrap();
    let script = script.to_string_lossy().into_owned();
    let why = |program: &str| match spawn_server(program, &[], &[]) {
        Ok(_) => panic!("{program} started"),
        Err(e) => not_started("Plugin", program, &[], &e),
    };
    let script_why = why(&script);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        script_why.contains("no command named no-such-interpreter-5521"),
        "{script_why}"
    );
    // Control: a bare command that is not there is still named itself.
    assert_eq!(
        why("no-such-command-5521"),
        "Plugin did not start: this computer has no command named no-such-command-5521."
    );
}
