//! The code facts docs/formal/BridgeSession.tla assumes, with the HeldQuit and Biased its configs set. Change one and
//! the model must change with it.
fn read(path: &str) -> String {
    std::fs::read_to_string(seq_guards::repo_root().join(path))
        .unwrap_or_else(|err| panic!("{path}: {err}"))
}
fn compact(text: &str) -> String {
    text.split_whitespace().collect()
}
/// Each fact must appear exactly once in the file, whitespace ignored.
fn broken<'a>(src: &str, facts: &[&'a str]) -> Vec<&'a str> {
    let src = compact(src);
    facts
        .iter()
        .copied()
        .filter(|f| src.matches(&compact(f)).count() != 1)
        .collect()
}

const BRIDGE: &str = "crates/seq-bridge/src/main.rs";
const BRIDGE_FACTS: &[&str] = &[
    // Listen: loopback only, a fresh port.
    "TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))",
    // The credential is one 64-hex line on stdin; anything else ends the bridge (NoLauncher).
    ".filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))",
    // Connect: the bearer must match and no Origin may be sent.
    "!origin && !expected.is_empty() && value == Some(expected)",
    "h.contains_key(\"origin\")",
    // ConnectTimeout, then ListenerOneShot.
    "tokio::time::timeout(Duration::from_secs(15), connect)",
    "drop(listener);",
    // Notice: stdin EOF, a dead socket or a close frame ends the loop.
    "_=parent.next_line()=>break,",
    "let Some(Ok(frame))=packet else{break};",
    "if frame.is_close(){break}",
    // Teardown: the reply receiver drops before the terminals, so a blocked PTY reader finishes.
    "let terminals = terminal::Terminals::start(",
    // Biased: the select! polls its arms in order (events_before_replies checks the order).
    "biased;",
];
const TERMINAL: &str = "crates/seq-bridge/src/terminal.rs";
const TERMINAL_FACTS: &[&str] = &[
    // Reap: every shell is killed and waited for when its session drops.
    "impl Drop for Session",
    "let _ = self.child.kill();",
    "impl Drop for Terminals",
    // Reap on Windows: the ConPTY shell sits in a kill-on-close job before it reads a keystroke, so whatever it
    // starts, detached or not, ends when the session drops; a shell that cannot be contained is refused.
    "info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;",
    "AssignProcessToJobObject(job.0, HANDLE(process))?;",
    "match child.as_raw_handle().map(job::Job::holding) {",
    "return Err(\"Terminal could not be contained\".into());",
    "_job: job::Job,",
    "_job: job,",
];
const RUNNER: &str = "crates/core/src/runner.rs";
// Reap: an agent run lives in a job object that dies with the engine.
const RUNNER_FACTS: &[&str] = &["wrap.wrap(JobObject);"];
const ELECTRON: &str = "desktop/main.cjs";
/// What a window calls over, main.cjs's own and one onto another computer.
const CONNECTION: &str = "desktop/connection.cjs";
const CONNECTION_FACTS: &[&str] = &[
    // stop() ends it: pending calls fail and the socket closes.
    "for (const call of calls) call.reject(new Error(why));",
    "line.drop(\"Engine disconnected\"); socket?.terminate();",
    // request() refuses a closed socket: no answer travels after the loss.
    "if (socket.readyState !== WebSocket.OPEN) throw Error(\"Engine unavailable\");",
];
const TEACH_PRELOAD: &str = "desktop/teach_preload.ts";
const TEACH_REGISTRATION: &str = r#"if (teachView) teachPreload = sandbox.registerPreloadScript({
  type: "frame",
  filePath: join(__dirname, "dist", "teach_preload.cjs"),
});"#;

fn only_recorder_preload(src: &str) -> bool {
    let registration = compact(TEACH_REGISTRATION);
    let code = compact(src);
    code.matches(&registration).count() == 1
        && !code
            .replacen(&registration, "", 1)
            .to_ascii_lowercase()
            .contains("preload")
}

fn recorder_has_only_trace_ipc(src: &str) -> bool {
    let code = compact(src);
    let channels = [
        "ipcRenderer.send(\"teach.step\",",
        "ipcRenderer.send(\"teach.ready\")",
        "ipcRenderer.send(\"teach.stopped\",",
        "ipcRenderer.on(\"teach.state\",",
        "ipcRenderer.on(\"teach.navigate\",",
        "ipcRenderer.on(\"teach.stop\",",
    ];
    code.matches("ipcRenderer.").count() == channels.len()
        && channels.iter().all(|site| code.matches(*site).count() == 1)
        && code.contains("import{ipcRenderer}from\"electron\"")
        && !code.contains("contextBridge")
}

const ELECTRON_FACTS: &[&str] = &[
    // A fresh credential per launch, on the bridge's stdin, never on its command line.
    "const credential = randomBytes(32).toString(\"hex\");",
    "child.stdin.write(credential + \"\\n\");",
    "new WebSocket(\"ws://127.0.0.1:\" + port,",
    // stop(): the connection and the pipe close, the kill is armed.
    "own.end();",
    "child?.stdin.end();",
    "setTimeout(() => child.kill(), 3000)",
    // Lost and Quit.
    "child.on(\"exit\", lost).on(\"error\", lost);",
    "socket.on(\"error\", lost).on(\"close\", lost);",
    "app.on(\"before-quit\", stop);",
    // HeldQuit: before-quit waits for the engine's exit, and so does lost() with no window.
    "if (!running()) return;",
    "event.preventDefault();",
    "if (!held) child.once(\"exit\", () => app.quit());",
    "else if (running()) child.once(\"exit\", () => app.exit(1));",
    "win.webContents.on(\"render-process-gone\", () => { stop(); app.quit(); });",
    "return own.request(method, params);",
    // The preview: its own session, no shell preload, nothing but web, blob and data URLs, and for a PDF only its own
    // file and Chromium's viewer (preview.cjs `admits`). Only a PDF's view has plugins: the viewer is one.
    "if (doc !== undefined && (doc !== documentUrl || html != null)) throw Error(\"No such document\");",
    "const safe = admits(d.url, target, !!doc);",
    "next({ cancel: !safe });",
    r#"contents.on("will-frame-navigate", restrict);"#,
    r#"contents.on("will-redirect", restrict);"#,
    "if (navigation.isMainFrame ? navigation.url !== target : !admits(navigation.url, target, true)) navigation.preventDefault();",
    r#"if (!doc && /^https?:\/\//.test(nextUrl)) contents.loadURL(nextUrl).catch(() => {});"#,
    "webPreferences: { ...isolated, session: sandbox, plugins: !!doc },",
    "if (teachPreload) sandbox.unregisterPreloadScript(teachPreload);",
];

/// The select! takes an event before a reply: `biased;`, then the events arm, then the reply arm.
fn events_before_replies(bridge: &str) -> bool {
    let src = compact(bridge);
    let at = |s: &str| src.find(&compact(s));
    match (
        at("tokio::select!{biased;"),
        at("Ok((topic,payload))=app.events.recv()=>"),
        at("Some(reply)=rx.recv()=>reply,"),
    ) {
        (Some(b), Some(ev), Some(reply)) => b < ev && ev < reply,
        _ => false,
    }
}

/// The checked configs assume both fixes; each constant is only true while the code above has its facts.
fn config_assumes_the_fixes(cfg: &str) -> bool {
    let cfg = compact(cfg);
    cfg.contains("HeldQuit=TRUE") && cfg.contains("Biased=TRUE")
}

#[test]
fn the_bridge_session_model_matches_the_code() {
    for (path, facts) in [
        (BRIDGE, BRIDGE_FACTS),
        (TERMINAL, TERMINAL_FACTS),
        (RUNNER, RUNNER_FACTS),
        (ELECTRON, ELECTRON_FACTS),
        (CONNECTION, CONNECTION_FACTS),
    ] {
        let off = broken(&read(path), facts);
        assert!(
            off.is_empty(),
            "{path} no longer has, exactly once: {off:?} (docs/formal/BridgeSession.tla)"
        );
    }
    assert!(
        events_before_replies(&read(BRIDGE)),
        "{BRIDGE}: select! must be biased with the events arm above the reply arm (ReplyAfterItsEvents)"
    );
    for cfg in [
        "docs/formal/BridgeSession.cfg",
        "docs/formal/BridgeSessionHung.cfg",
    ] {
        assert!(
            config_assumes_the_fixes(&read(cfg)),
            "{cfg}: HeldQuit and Biased must be TRUE, as the code is"
        );
    }
    let bridge = compact(&read(BRIDGE));
    // The reply receiver is declared after the terminals, so it drops first.
    let terminals = bridge
        .find("letterminals=terminal::Terminals::start(")
        .unwrap();
    let receiver = bridge
        .find("letmutrx=receiver;")
        .expect("letmutrx=receiver;");
    assert!(
        terminals < receiver,
        "{BRIDGE}: the reply receiver must drop before the terminals"
    );
    // One TCP listener. Persistent discovery also has a local, same-user Unix socket.
    for file in std::fs::read_dir(seq_guards::repo_root().join("crates/seq-bridge/src")).unwrap() {
        let path = file.unwrap().path();
        let src = std::fs::read_to_string(&path).unwrap();
        let binds = src.matches("::bind(").count();
        let expected = usize::from(path.ends_with("main.rs") || path.ends_with("endpoint.rs"));
        if path.ends_with("endpoint.rs") {
            assert!(src.contains("tokio::net::UnixListener::bind(&path)"));
            assert!(src.contains("peer.uid() == uid"));
            assert!(src.contains(".reject_remote_clients(true)"));
        }
        assert_eq!(
            binds,
            expected,
            "{}: unexpected listener count",
            path.display()
        );
    }
    // The preview gets the sandboxed recorder for Browser views. It cannot reach the shell's RPC.
    let electron = read(ELECTRON);
    let preview = &electron[electron.find("async function preview(").unwrap()..];
    let preview = &preview[..preview.find("\nfunction handle(").unwrap()];
    assert!(
        only_recorder_preload(preview),
        "{ELECTRON}: the preview accepts only the scoped Teach preload"
    );
    assert!(recorder_has_only_trace_ipc(&read(TEACH_PRELOAD)));
    for scheme in ["ws", "wss", "file"] {
        assert!(
            !preview.contains(&format!("{scheme}:")),
            "{ELECTRON}: the preview filter names {scheme}:"
        );
    }
}

#[test]
fn each_planted_drift_is_caught() {
    assert!(only_recorder_preload(TEACH_REGISTRATION));
    assert!(!only_recorder_preload(&format!(
        "{TEACH_REGISTRATION} preload: 'shell';"
    )));
    assert!(!only_recorder_preload(
        &TEACH_REGISTRATION.replace("\"frame\"", "\"service-worker\"")
    ));
    let recorder = read(TEACH_PRELOAD);
    assert!(recorder_has_only_trace_ipc(&recorder));
    assert!(!recorder_has_only_trace_ipc(&format!(
        "{recorder}\nipcRenderer.invoke('rpc');"
    )));
    assert!(!recorder_has_only_trace_ipc(&format!(
        "{recorder}\ncontextBridge.exposeInMainWorld('host', {{}});"
    )));

    let bridge = read(BRIDGE);
    for (from, to) in [
        ("Ipv4Addr::LOCALHOST", "Ipv4Addr::UNSPECIFIED"),
        ("!origin && ", ""),
        ("drop(listener);", ""),
        ("_=parent.next_line()=>break,", ""),
        ("biased;", ""),
    ] {
        assert!(bridge.contains(from), "control needs {from}");
        assert!(
            !broken(&bridge.replacen(from, to, 1), BRIDGE_FACTS).is_empty(),
            "missed {from}"
        );
    }
    let terminal = read(TERMINAL);
    for (from, to) in [
        (
            "LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;",
            "LimitFlags = Default::default();",
        ),
        ("AssignProcessToJobObject(job.0, HANDLE(process))?;", ""),
        ("_job: job,", ""),
        (
            "return Err(\"Terminal could not be contained\".into());",
            "",
        ),
    ] {
        assert!(terminal.contains(from), "control needs {from}");
        assert!(
            !broken(&terminal.replacen(from, to, 1), TERMINAL_FACTS).is_empty(),
            "missed {from}"
        );
    }
    let electron = read(ELECTRON);
    for (from, to) in [
        ("randomBytes(32)", "randomBytes(4)"),
        ("!doc && /^https?", "/^https?"),
        ("!admits(navigation.url, target, true)", "false"),
        ("|| html != null", ""),
        ("next({ cancel: !safe })", "next({ cancel: false })"),
        ("child?.stdin.end();", ""),
        ("event.preventDefault();", ""),
        (
            "else if (running()) child.once(\"exit\", () => app.exit(1));",
            "",
        ),
    ] {
        assert!(electron.contains(from), "control needs {from}");
        assert!(
            !broken(&electron.replacen(from, to, 1), ELECTRON_FACTS).is_empty(),
            "missed {from}"
        );
    }
    // A reply arm moved above the events arm breaks the order, though every fact is still there once.
    let events = "Ok((topic,payload))=app.events.recv()=>";
    let replies = "Some(reply)=rx.recv()=>reply,";
    assert!(
        events_before_replies(&bridge),
        "control needs the fixed order"
    );
    let swapped = bridge
        .replacen(events, "\u{0}", 1)
        .replacen(replies, events, 1)
        .replacen("\u{0}", replies, 1);
    assert!(
        !events_before_replies(&swapped),
        "missed a reply arm above the events arm"
    );
    assert!(broken(&swapped, BRIDGE_FACTS).is_empty());
    assert!(!config_assumes_the_fixes("HeldQuit = FALSE\nBiased = TRUE"));
    assert!(config_assumes_the_fixes(
        "HeldQuit = TRUE\n    Biased = TRUE"
    ));
    // A fact present twice is as wrong as one that is gone.
    assert_eq!(
        broken("drop(listener); drop(listener);", &["drop(listener);"]).len(),
        1
    );
}
