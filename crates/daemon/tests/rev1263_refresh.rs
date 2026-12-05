//! Reviewer's tests for PR 1263 (#1051), written from the done-when before reading the builder's tests: seqd
//! connector-run refreshes a Google sign-in's token. An expired token is refreshed before the call and the server sees
//! the new one; a refused refresh says "sign in to Google again", never crashes, never leaks a token; Google out of reach
//! keeps the old token. Fixtures only: a throwaway debug profile (never the OS store), a fake curl as the profile's
//! `debug-curl` (builder: curl is never looked up on PATH since the review), a fake stdio server (python3) and a fake
//! approval socket.
#![cfg(unix)]
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const ID: &str = "c-gmail";
const VAR: &str = "GOOGLE_OAUTH_ACCESS_TOKEN";
const REFRESH: &str = "Authorization-refresh";
const OLD: &str = "oldtok1263AAAA";
const NEW: &str = "newtok1263BBBB";
const RT: &str = "rtok1263CCCC";
const SECRET: &str = "csecret1263DDDD";
const EXTRA: &str = "REV_EXTRA_KEY";
const RUN: &str = "runtok1263FFFF";

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

const SERVER: &str = r#"
import json, os, sys, time
log = open(os.environ["REV_LOG"], "a")
def say(s):
    log.write(s + "\n"); log.flush()
tok = os.environ.get("GOOGLE_OAUTH_ACCESS_TOKEN", "")
say("start %d %s" % (os.getpid(), tok))
if os.environ.get("REV_DIE_WITH") == tok:
    sys.exit(1)
ready = False
for line in sys.stdin:
    m = json.loads(line)
    meth = m.get("method")
    if meth == "initialize":
        say("initialize")
        out = {"jsonrpc": "2.0", "id": m["id"], "result": {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "fake-google"}}}
    elif meth == "notifications/initialized":
        ready = True
        say("initialized")
        continue
    elif meth == "tools/list":
        if os.environ.get("REV_SLOW_LIST"):
            time.sleep(1.0)
        out = {"jsonrpc": "2.0", "id": m["id"], "result": {"tools": [{"name": "read_email", "inputSchema": {"type": "object"}}]}}
    elif meth == "tools/call":
        if not ready:
            out = {"jsonrpc": "2.0", "id": m["id"], "error": {"code": -32002, "message": "not initialized"}}
        else:
            say("call " + tok)
            out = {"jsonrpc": "2.0", "id": m["id"], "result": {"content": [{"type": "text", "text": "done with " + tok}]}}
    else:
        if "id" not in m:
            continue
        out = {"jsonrpc": "2.0", "id": m["id"], "result": {}}
    sys.stdout.write(json.dumps(out) + "\n"); sys.stdout.flush()
"#;

// The fake curl: argv and stdin recorded; the mode file says what Google does.
const CURL: &str = r#"#!/bin/sh
d=$(dirname "$0")
printf '%s\n' "$*" >> "$d/curl-argv.txt"
cat >> "$d/curl-stdin.txt"
printf '\n' >> "$d/curl-stdin.txt"
if [ -n "$SEQ_RUN_TOKEN" ]; then echo run_token=present; else echo run_token=absent; fi >> "$d/curl-env.txt"
printf 'proxy=%s\n' "$HTTPS_PROXY" >> "$d/curl-env.txt"
mode=$(cat "$d/curl-mode")
case "$mode" in
  ok:*) printf '{"access_token":"%s","expires_in":3600,"token_type":"Bearer"}\n200' "${mode#ok:}"; exit 0;;
  refuse) printf '{"error":"invalid_grant"}\n400'; exit 22;;
  *) exit 6;;
esac
"#;

struct Lane {
    dir: PathBuf,
    child: Child,
    lines: mpsc::Receiver<Value>,
    /// Lines read while waiting for another id, kept for their own wait (builder: answers come in any order).
    early: std::cell::RefCell<Vec<Value>>,
    err: std::sync::Arc<sequence_core::sync::Mutex<String>>,
}

impl Lane {
    fn store(&self) -> seq_vault::ProfileStore {
        seq_vault::ProfileStore::new(self.dir.join("profile").join(seq_vault::PROFILE_DIR))
    }
    fn send(&mut self, v: Value) {
        let w = self.child.stdin.as_mut().unwrap();
        w.write_all(format!("{v}\n").as_bytes()).unwrap();
        w.flush().unwrap();
    }
    fn answer(&self, id: u64) -> Option<Value> {
        let mut early = self.early.borrow_mut();
        if let Some(i) = early.iter().position(|v| v["id"] == json!(id)) {
            return Some(early.remove(i));
        }
        let end = std::time::Instant::now() + Duration::from_secs(15);
        while std::time::Instant::now() < end {
            match self.lines.recv_timeout(Duration::from_millis(200)) {
                Ok(v) if v["id"] == json!(id) => return Some(v),
                Ok(v) => early.push(v),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return None,
            }
        }
        None
    }
    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("server.log")).unwrap_or_default()
    }
    fn curl(&self, mode: &str) {
        std::fs::write(self.dir.join("bin/curl-mode"), mode).unwrap();
    }
    /// The hour passes: the kept token's expiry moves into the past (the token itself unchanged).
    fn expire(&self) {
        expire_in(&self.dir);
    }
    fn call(&mut self, id: u64) -> Value {
        self.send(json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"read_email","arguments":{}}}));
        self.answer(id).unwrap_or_else(|| {
            panic!(
                "no answer to {id}; log {} err {}",
                self.log(),
                self.stderr()
            )
        })
    }
    fn stderr(&self) -> String {
        self.err.lock().unwrap().clone()
    }
    fn finish(mut self) -> (String, String, String, String) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
        std::thread::sleep(Duration::from_millis(200));
        let argv = std::fs::read_to_string(self.dir.join("bin/curl-argv.txt")).unwrap_or_default();
        let stdin =
            std::fs::read_to_string(self.dir.join("bin/curl-stdin.txt")).unwrap_or_default();
        let (log, err) = (self.log(), self.stderr());
        let _ = std::fs::remove_dir_all(&self.dir);
        (argv, stdin, log, err)
    }
}

/// The hour passes in the lane at `dir`: the kept token's expiry moves into the past (the token itself unchanged).
fn expire_in(dir: &Path) {
    let store = seq_vault::ProfileStore::new(dir.join("profile").join(seq_vault::PROFILE_DIR));
    let item = json!({"client_id": "cid-1263", "client_secret": SECRET, "refresh_token": RT,
        "expires_at": now() - 10});
    seq_vault::connector_store_in(&store, ID, REFRESH, &item.to_string()).unwrap();
}

/// What a lane adds to the plain one (builder).
#[derive(Default)]
struct Opts {
    slow_list: bool,
    /// A second secret in the server's environment, `EXTRA`.
    extra: bool,
    /// The server exits at its start when it is given this token.
    die_with: Option<&'static str>,
    /// Run by the approval socket (on the lane's folder) before each yes: the person takes their time.
    on_approve: Option<fn(&Path)>,
    /// A curl first on PATH that marks that it ran; seqd has a `SEQ_RUN_TOKEN` and a proxy variable.
    plant: bool,
}

/// The approval socket: every `approve` is a yes, after `hook` if there is one; `connector_grant` is read and write.
fn approver(path: &Path, hook: Option<fn(&Path)>, dir: PathBuf) {
    let l = std::os::unix::net::UnixListener::bind(path).unwrap();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut line = String::new();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let _ = r.read_line(&mut line);
            let mut s = s;
            // #1205: the wrapper asks the stored row's grant at its start (not what these tests are about): no hook.
            if line.contains("\"connector_run_authorize\"") {
                let _ = s.write_all(b"{\"ok\":true}\n");
                continue;
            }
            if line.contains("\"connector_grant\"") {
                let _ =
                    s.write_all(b"{\"ok\":{\"grants\":[\"read\",\"write\"],\"read_hints\":[]}}\n");
                continue;
            }
            if let Some(hook) = hook {
                hook(&dir);
            }
            let _ = s.write_all(b"{\"ok\":\"allow\"}\n");
        }
    });
}

/// Start seqd connector-run for a Google connector with `expires_at` kept; init the agent's session.
fn start(name: &str, expires_at: u64, curl: &str, slow_list: bool) -> Lane {
    let o = Opts {
        slow_list,
        ..Default::default()
    };
    start_with(name, expires_at, curl, o)
}

fn start_with(name: &str, expires_at: u64, curl: &str, o: Opts) -> Lane {
    let dir = std::env::temp_dir().join(format!("rev1263-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::create_dir_all(dir.join("profile")).unwrap();
    let curl_path = dir.join("bin/curl");
    std::fs::write(&curl_path, CURL).unwrap();
    std::fs::set_permissions(&curl_path, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("bin/curl-mode"), curl).unwrap();
    // The token endpoint seqd runs: the debug profile's `debug-curl`, which runs bin/curl (builder).
    let debug_curl = dir.join("profile").join("debug-curl");
    let wrapper = format!("#!/bin/sh\nexec /bin/sh '{}' \"$@\"\n", curl_path.display());
    std::fs::write(&debug_curl, wrapper).unwrap();
    std::fs::set_permissions(&debug_curl, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("server.py"), SERVER).unwrap();
    let store = seq_vault::ProfileStore::new(dir.join("profile").join(seq_vault::PROFILE_DIR));
    let item = json!({"client_id": "cid-1263", "client_secret": SECRET, "refresh_token": RT,
        "expires_at": expires_at});
    seq_vault::connector_store_in(&store, ID, REFRESH, &item.to_string()).unwrap();
    seq_vault::connector_store_in(&store, ID, VAR, OLD).unwrap();
    let mut env = VAR.to_string();
    if o.extra {
        seq_vault::connector_store_in(&store, ID, EXTRA, "extra1263EEEE").unwrap();
        env = format!("{VAR},{EXTRA}");
    }
    let sock = dir.join("h.sock");
    approver(&sock, o.on_approve, dir.clone());
    let mut path = format!(
        "{}:{}",
        dir.join("bin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut cmd);
    if o.plant {
        std::fs::create_dir_all(dir.join("plant")).unwrap();
        let p = dir.join("plant/curl");
        std::fs::write(&p, "#!/bin/sh\ntouch \"$(dirname \"$0\")/ran\"\nexit 6\n").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        path = format!("{}:{path}", dir.join("plant").display());
        cmd.env("SEQ_RUN_TOKEN", RUN)
            .env("HTTPS_PROXY", "proxy-fixture-1263");
    }
    if let Some(t) = o.die_with {
        cmd.env("REV_DIE_WITH", t);
    }
    cmd.args([
        "connector-run",
        "--id",
        ID,
        "--name",
        "Gmail",
        "--run",
        "r1263",
    ])
    .args([
        "--socket",
        &sock.to_string_lossy(),
        "--env",
        &env,
        "--",
        "python3",
    ])
    .arg(dir.join("server.py"))
    .env(seq_vault::DEBUG_PROFILE_VAR, dir.join("profile"))
    .env("PATH", path)
    .env("REV_LOG", dir.join("server.log"))
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    if o.slow_list {
        cmd.env("REV_SLOW_LIST", "1");
    }
    let mut child = cmd.spawn().unwrap();
    let out = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&l) {
                let _ = tx.send(v);
            }
        }
    });
    let err = std::sync::Arc::new(sequence_core::sync::Mutex::new(String::new()));
    let (e2, mut se) = (err.clone(), child.stderr.take().unwrap());
    std::thread::spawn(move || {
        let mut b = [0u8; 4096];
        while let Ok(n) = se.read(&mut b) {
            if n == 0 {
                break;
            }
            e2.lock()
                .unwrap()
                .push_str(&String::from_utf8_lossy(&b[..n]));
        }
    });
    let mut lane = Lane {
        dir,
        child,
        lines: rx,
        early: Default::default(),
        err,
    };
    lane.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"rev"}}}));
    lane
}

fn init_done(lane: &mut Lane) {
    let a = lane
        .answer(1)
        .unwrap_or_else(|| panic!("no initialize answer: {}", lane.stderr()));
    assert_eq!(a["result"]["serverInfo"]["name"], "fake-google");
    lane.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
}

fn no_leak(what: &str, text: &str) {
    for t in [OLD, NEW, RT, SECRET] {
        assert!(!text.contains(t), "{what} carries a token ({t}): {text}");
    }
}

fn starts(log: &str) -> Vec<(String, String)> {
    log.lines()
        .filter_map(|l| l.strip_prefix("start "))
        .map(|l| {
            let mut p = l.splitn(2, ' ');
            (
                p.next().unwrap().to_string(),
                p.next().unwrap_or("").to_string(),
            )
        })
        .collect()
}

fn alive(pid: &str) -> bool {
    let mut kill = Command::new("kill");
    sequence_core::process::hide_console(&mut kill);
    kill.args(["-0", pid])
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

/// Whether process `pid` ends within 5 s (builder: waits on the process, not on a fixed sleep).
fn ends(pid: &str) -> bool {
    (0..100).any(|_| {
        let gone = !alive(pid);
        if !gone {
            std::thread::sleep(Duration::from_millis(50));
        }
        gone
    })
}

/// (b) An access token that ran out during the session is traded before the next call; the server that answers that
/// call has the new token, got the agent's initialize and initialized first, and the old server is gone. The refresh
/// token and client secret reach curl on stdin only, never its argv; no token is on seqd's stdout or stderr.
#[test]
fn an_expired_token_is_refreshed_before_the_call_and_the_server_sees_the_new_one() {
    let mut lane = start("renew", now() + 3600, "down", false);
    init_done(&mut lane);
    let a = lane.call(3);
    assert!(a["result"]["isError"].is_null(), "{a}");
    assert!(
        lane.log().contains(&format!("call {OLD}")),
        "{}",
        lane.log()
    );
    lane.expire();
    lane.curl(&format!("ok:{NEW}"));
    let a = lane.call(4);
    assert!(
        a["error"].is_null() && a["result"]["isError"].is_null(),
        "{a}"
    );
    no_leak("an answer", &a.to_string());
    let log = lane.log();
    let s = starts(&log);
    assert_eq!(s.len(), 2, "one restart: {log}");
    assert_eq!(s[1].1, NEW, "the restarted server's token: {log}");
    let after = log
        .split(&format!("start {} {NEW}", s[1].0))
        .nth(1)
        .unwrap();
    let order: Vec<&str> = after.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(
        order,
        ["initialize", "initialized", &format!("call {NEW}")],
        "{log}"
    );
    assert!(
        ends(&s[0].0),
        "the old server (pid {}) still runs with the old token",
        s[0].0
    );
    assert_eq!(
        seq_vault::connector_load_from(&lane.store(), ID, VAR)
            .unwrap()
            .as_deref(),
        Some(NEW)
    );
    let (argv, stdin, _, err) = lane.finish();
    assert!(
        !argv.is_empty() && stdin.contains(RT),
        "curl was not used: {argv} / {stdin}"
    );
    no_leak("curl's argv", &argv);
    no_leak("seqd's stderr", &err);
}

/// (b) Google refuses the refresh: the call is answered "sign in to Google again", no server sees it, seqd keeps
/// answering (a later list and a later call), the sign-in is gone, and nothing carries a token.
#[test]
fn a_refused_refresh_says_sign_in_to_google_again_and_seqd_keeps_going() {
    let mut lane = start("refuse", now() + 3600, "down", false);
    init_done(&mut lane);
    lane.call(3);
    lane.expire();
    lane.curl("refuse");
    let a = lane.call(4);
    let text = a.to_string();
    assert!(text.contains("sign in to Google again"), "{a}");
    assert_eq!(a["result"]["isError"], true, "{a}");
    no_leak("the refusal", &text);
    lane.send(json!({"jsonrpc":"2.0","id":5,"method":"tools/list","params":{}}));
    assert!(
        lane.answer(5).is_some(),
        "seqd stopped answering: {}",
        lane.stderr()
    );
    let a = lane.call(6);
    assert!(a.to_string().contains("sign in to Google again"), "{a}");
    assert!(
        lane.child.try_wait().unwrap().is_none(),
        "seqd exited: {}",
        lane.stderr()
    );
    assert_eq!(
        lane.log().matches("call ").count(),
        1,
        "a server saw a refused call: {}",
        lane.log()
    );
    assert_eq!(
        seq_vault::connector_load_from(&lane.store(), ID, VAR).unwrap(),
        None
    );
    let (argv, _, _, err) = lane.finish();
    no_leak("curl's argv", &argv);
    no_leak("seqd's stderr", &err);
    assert!(!err.contains("panicked"), "{err}");
}

/// (b) Google out of reach: the old token stays, the call reaches the server that has it, no restart.
#[test]
fn google_out_of_reach_keeps_the_old_token() {
    let mut lane = start("down", now() + 3600, "down", false);
    init_done(&mut lane);
    lane.call(3);
    lane.expire();
    let a = lane.call(4);
    assert!(a["result"]["isError"].is_null(), "{a}");
    let log = lane.log();
    assert_eq!(starts(&log).len(), 1, "{log}");
    assert_eq!(log.matches(&format!("call {OLD}")).count(), 2, "{log}");
    assert_eq!(
        seq_vault::connector_load_from(&lane.store(), ID, VAR)
            .unwrap()
            .as_deref(),
        Some(OLD)
    );
    let (_, _, _, err) = lane.finish();
    no_leak("seqd's stderr", &err);
}

/// (b) At start: an expired token is traded before the server starts, and the server starts with the new one.
#[test]
fn an_expired_token_at_start_is_refreshed_before_the_server_starts() {
    let mut lane = start("atstart", now() - 10, &format!("ok:{NEW}"), false);
    init_done(&mut lane);
    lane.call(3);
    let log = lane.log();
    let s = starts(&log);
    assert_eq!(s.len(), 1, "{log}");
    assert_eq!(s[0].1, NEW, "{log}");
    let (argv, _, _, err) = lane.finish();
    no_leak("curl's argv", &argv);
    no_leak("seqd's stderr", &err);
}

/// (b) At start, refused: seqd says sign in to Google again and stops, carrying no token, starting no server.
#[test]
fn a_refused_refresh_at_start_says_sign_in_again_without_a_token() {
    let lane = start("atstart-refuse", now() - 10, "refuse", false);
    let (argv, _, log, err) = lane.finish();
    assert!(err.contains("sign in to Google again"), "{err}");
    assert!(starts(&log).is_empty(), "a server started: {log}");
    assert!(!err.contains("panicked"), "{err}");
    no_leak("curl's argv", &argv);
    no_leak("seqd's stderr", &err);
}

/// Extra (reviewer): another seqd of the same connector (a second run, or the tool count) already traded the token, so
/// the kept token is new and has the hour ahead; this server still has the old one. The next call must reach a server
/// with the kept token, or this run fails once its old token ends, until the new one nears its own end.
#[test]
fn a_token_another_seqd_refreshed_reaches_this_server() {
    let mut lane = start("other", now() + 3600, "down", false);
    init_done(&mut lane);
    lane.call(3);
    let item = json!({"client_id": "cid-1263", "client_secret": SECRET, "refresh_token": RT,
        "expires_at": now() + 3600});
    seq_vault::connector_store_in(&lane.store(), ID, REFRESH, &item.to_string()).unwrap();
    seq_vault::connector_store_in(&lane.store(), ID, VAR, NEW).unwrap();
    lane.call(4);
    let log = lane.log();
    let (_, _, _, _) = lane.finish();
    assert!(
        log.contains(&format!("call {NEW}")),
        "the server kept the old token: {log}"
    );
}

/// Extra (reviewer): a request the agent sent before the call that restarts the server (a tools/list the old server
/// is still working on) is answered; the agent is never left waiting.
#[test]
fn a_request_in_flight_at_the_restart_is_still_answered() {
    let mut lane = start("inflight", now() + 3600, "down", true);
    init_done(&mut lane);
    lane.call(3);
    lane.expire();
    lane.curl(&format!("ok:{NEW}"));
    lane.send(json!({"jsonrpc":"2.0","id":4,"method":"tools/list","params":{}}));
    lane.send(json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"read_email","arguments":{}}}));
    let five = lane.answer(5);
    let four = lane.answer(4);
    let log = lane.log();
    let _ = lane.finish();
    assert!(five.is_some(), "the call was not answered: {log}");
    assert!(
        four.is_some(),
        "the tools/list in flight at the restart was never answered: {log}"
    );
}

/// Builder (review item 2): seqd runs no `curl` found on PATH, where a planted one would get the refresh token and the
/// client secret, and curl's environment is cleared but for the proxy and CA variables: no `SEQ_RUN_TOKEN`.
#[test]
fn a_curl_planted_first_on_path_is_never_run_and_curl_gets_no_run_token() {
    let o = Opts {
        plant: true,
        ..Default::default()
    };
    let mut lane = start_with("plant", now() - 10, &format!("ok:{NEW}"), o);
    init_done(&mut lane);
    lane.call(3);
    let planted = lane.dir.join("plant/ran").exists();
    let env = std::fs::read_to_string(lane.dir.join("bin/curl-env.txt")).unwrap_or_default();
    let (argv, stdin, log, err) = lane.finish();
    assert!(!planted, "the curl first on PATH ran");
    assert!(
        stdin.contains(RT),
        "control: the profile's fake endpoint was not used: {argv}"
    );
    assert_eq!(starts(&log)[0].1, NEW, "{log}");
    assert_eq!(env, "run_token=absent\nproxy=proxy-fixture-1263\n");
    no_leak("seqd's stderr", &err);
    assert!(!err.contains(RUN), "{err}");
}

/// Builder (#1051, noticed in review): the key check, `seqd accounts test-endpoint`, runs no `curl` found on PATH
/// either, where a planted one would get the key from its stdin config: it runs the sign-in's system curl (here the
/// debug profile's `debug-curl`) with the environment cleared, so no `SEQ_RUN_TOKEN`. The fakes record labels only.
#[test]
fn the_key_check_never_runs_a_curl_planted_first_on_path() {
    let dir = std::env::temp_dir().join(format!("rev1263-keycheck-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["home", "data", "profile", "plant"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    let script = |p: PathBuf, body: &str| {
        std::fs::write(&p, body).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    script(
        dir.join("plant/curl"),
        "#!/bin/sh\n: > \"$(dirname \"$0\")/ran\"\nexit 7\n",
    );
    script(
        dir.join("profile/debug-curl"),
        r#"#!/bin/sh
d=$(dirname "$0")
if [ -n "$SEQ_RUN_TOKEN" ]; then echo run_token=present; else echo run_token=absent; fi > "$d/keycheck.txt"
if grep -q '^header = "Authorization: Bearer '; then echo bearer=yes; else echo bearer=no; fi >> "$d/keycheck.txt"
printf '{"data":[{"id":"m1"},{"id":"m2"}]}\n200'
"#,
    );
    let path = format!(
        "{}:{}",
        dir.join("plant").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let seqd = |args: &[&str], stdin: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
        sequence_core::process::hide_console(&mut c);
        c.env("HOME", dir.join("home"))
            .env("SEQUENCE_DATA", dir.join("data"))
            .env("SEQUENCE_DEBUG_PROFILE", dir.join("profile"))
            .env("SEQ_RUN_TOKEN", RUN)
            .env("PATH", &path)
            .arg("accounts")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = c.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice::<Value>(&o.stdout).unwrap()
    };
    let key = "key1263GGGG";
    let e = seqd(
        &[
            "add-endpoint",
            "claude",
            "Proxy",
            "http://127.0.0.1:9/v1",
            "--key-stdin",
        ],
        key,
    );
    let t = seqd(&["test-endpoint", e["id"].as_str().unwrap()], "");
    let planted = dir.join("plant/ran").exists();
    let seen = std::fs::read_to_string(dir.join("profile/keycheck.txt")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!planted, "the key check ran the curl first on PATH");
    assert_eq!(seen, "run_token=absent\nbearer=yes\n", "{t}");
    assert_eq!(t["ok"], true, "{t}");
    assert!(!t.to_string().contains(key));
}

/// Builder (review item 5): a restarted server that ends before it answers `initialize` refuses that call; seqd keeps
/// going and the old server keeps answering.
#[test]
fn a_restart_that_fails_its_handshake_refuses_the_call_and_keeps_the_old_server() {
    let o = Opts {
        die_with: Some(NEW),
        ..Default::default()
    };
    let mut lane = start_with("nohand", now() + 3600, "down", o);
    init_done(&mut lane);
    lane.call(3);
    lane.expire();
    lane.curl(&format!("ok:{NEW}"));
    let a = lane.call(4);
    assert_eq!(a["result"]["isError"], true, "{a}");
    assert!(a.to_string().contains("did not start again"), "{a}");
    no_leak("the refusal", &a.to_string());
    old_server_still_answers(lane);
}

/// Builder (review item 5): a secret that is gone when the server is started again refuses that call; seqd keeps going
/// and the old server keeps answering.
#[test]
fn a_secret_gone_at_the_restart_refuses_the_call_and_keeps_the_old_server() {
    let o = Opts {
        extra: true,
        ..Default::default()
    };
    let mut lane = start_with("gone", now() + 3600, "down", o);
    init_done(&mut lane);
    lane.call(3);
    seq_vault::connector_delete_in(&lane.store(), ID, EXTRA).unwrap();
    lane.expire();
    lane.curl(&format!("ok:{NEW}"));
    let a = lane.call(4);
    assert_eq!(a["result"]["isError"], true, "{a}");
    // W3: the missing-secret refusal names the key and says where to add it.
    assert!(
        a.to_string()
            .contains("REV_EXTRA_KEY of the Gmail connector is not in the credential store"),
        "{a}"
    );
    assert!(
        a.to_string()
            .contains("Add it again in Settings > Connectors"),
        "{a}"
    );
    no_leak("the refusal", &a.to_string());
    old_server_still_answers(lane);
}

fn old_server_still_answers(mut lane: Lane) {
    lane.send(json!({"jsonrpc":"2.0","id":5,"method":"tools/list","params":{}}));
    let l = lane
        .answer(5)
        .unwrap_or_else(|| panic!("seqd stopped answering: {}", lane.stderr()));
    assert_eq!(l["result"]["tools"][0]["name"], "read_email", "{l}");
    assert!(
        lane.child.try_wait().unwrap().is_none(),
        "seqd exited: {}",
        lane.stderr()
    );
    let s = starts(&lane.log());
    assert!(alive(&s[0].0), "the old server was stopped: {}", lane.log());
    let (_, _, log, err) = lane.finish();
    assert_eq!(log.matches("call ").count(), 1, "{log}");
    no_leak("seqd's stderr", &err);
}

/// Builder (review item 6): the token is checked after the person answers the card, not before: one that ended while
/// the card was open is traded and the call goes out with the new one.
#[test]
fn a_token_that_ends_while_the_card_is_open_is_renewed_after_the_answer() {
    let o = Opts {
        on_approve: Some(|dir: &Path| {
            expire_in(dir);
            std::fs::write(dir.join("bin/curl-mode"), format!("ok:{NEW}")).unwrap();
        }),
        ..Default::default()
    };
    let mut lane = start_with("card", now() + 3600, "down", o);
    init_done(&mut lane);
    let a = lane.call(3);
    assert!(a["result"]["isError"].is_null(), "{a}");
    no_leak("an answer", &a.to_string());
    let (_, _, log, err) = lane.finish();
    assert!(
        log.contains(&format!("call {NEW}")),
        "the call went out with the ended token: {log}"
    );
    no_leak("seqd's stderr", &err);
}

/// Builder (review, the old server): after a refused refresh, or once the connector was removed (its secrets deleted),
/// the old server is stopped, so its token, which may still have time, answers nothing more: a `resources/read` is
/// answered "sign in to Google again" by seqd, which keeps going.
#[test]
fn a_refused_refresh_or_a_removed_connector_stops_the_old_server() {
    for removed in [false, true] {
        let mut lane = start(
            if removed { "removed" } else { "stopped" },
            now() + 3600,
            "down",
            false,
        );
        init_done(&mut lane);
        lane.call(3);
        let pid = starts(&lane.log())[0].0.clone();
        if removed {
            seq_vault::connector_delete_in(&lane.store(), ID, VAR).unwrap();
            seq_vault::connector_delete_in(&lane.store(), ID, REFRESH).unwrap();
        } else {
            lane.expire();
            lane.curl("refuse");
        }
        let a = lane.call(4);
        assert!(
            a.to_string().contains("sign in to Google again"),
            "{removed}: {a}"
        );
        assert!(
            ends(&pid),
            "{removed}: the old server (pid {pid}) still runs"
        );
        lane.send(
            json!({"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"inbox"}}),
        );
        let r = lane
            .answer(5)
            .unwrap_or_else(|| panic!("{removed}: no answer: {}", lane.stderr()));
        let said = r["error"]["message"].as_str().unwrap_or_default();
        assert!(said.contains("sign in to Google again"), "{removed}: {r}");
        assert!(
            lane.child.try_wait().unwrap().is_none(),
            "seqd exited: {}",
            lane.stderr()
        );
        let (_, _, log, err) = lane.finish();
        assert_eq!(log.matches("call ").count(), 1, "{removed}: {log}");
        no_leak("seqd's stderr", &err);
    }
}
