//! `seqd accounts` for the Accounts screen: rename, defaults, remove a pinned account, the custom endpoint (key on stdin,
//! masked in every answer) and its "Test connection" against a local stand-in for the person's proxy. Runs on Windows.
//! Every seqd here runs under a debug profile (`SEQUENCE_DEBUG_PROFILE`), as the app's seqd does in a drive or verify
//! run: a key it keeps goes to the profile's test-only store, never to this machine's credential store.
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn tmp(tag: &str) -> (PathBuf, PathBuf) {
    let d = std::env::temp_dir().join(format!("seqd-pool-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("home")).unwrap();
    (d.join("home"), d.join("data"))
}
/// The debug profile of a test's seqd, beside its home.
fn profile(home: &Path) -> PathBuf {
    home.parent().unwrap().join("profile")
}
fn seqd(home: &PathBuf, data: &PathBuf, args: &[&str], stdin: Option<&str>) -> (bool, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut c);
    c.env("HOME", home)
        .env("USERPROFILE", home)
        .env("SEQUENCE_DATA", data)
        .env("SEQUENCE_DEBUG_PROFILE", profile(home))
        .args(["accounts"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    if let Some(s) = stdin {
        child.stdin.take().unwrap().write_all(s.as_bytes()).unwrap();
    }
    drop(child.stdin.take());
    let o = child.wait_with_output().unwrap();
    (
        o.status.success(),
        String::from_utf8_lossy(&o.stdout).to_string(),
    )
}
fn json(r: (bool, String)) -> Value {
    assert!(r.0, "{}", r.1);
    serde_json::from_str(&r.1).unwrap()
}

#[test]
fn rename_defaults_and_removing_a_pinned_account() {
    let (h, d) = tmp("a");
    let a = json(seqd(&h, &d, &["add", "claude", "Work"], None));
    let b = json(seqd(&h, &d, &["add", "claude", "Work"], None));
    let (a, b) = (a["id"].as_str().unwrap(), b["id"].as_str().unwrap());
    assert_ne!(a, b, "two accounts with the same name stay two");
    let r = json(seqd(&h, &d, &["rename", b, "Client", "work"], None));
    assert_eq!(r["label"], "Client work");
    json(seqd(&h, &d, &["default", "global", "claude", a], None));
    json(seqd(&h, &d, &["default", "workspace:2", "claude", b], None));
    assert_eq!(
        json(seqd(&h, &d, &["defaults"], None))
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        json(seqd(&h, &d, &["default", "workspace:2", "claude"], None)),
        Value::Bool(true)
    );
    json(seqd(&h, &d, &["pin", "42", a], None));
    assert_eq!(
        json(seqd(&h, &d, &["pin-get", "42"], None))["account_id"],
        a
    );
    let removed = json(seqd(&h, &d, &["remove", a], None));
    assert_eq!(removed["removed"], true);
    assert_eq!(removed["unpinned"], serde_json::json!([42]));
    assert_eq!(json(seqd(&h, &d, &["pin-get", "42"], None)), Value::Null);
    assert_eq!(
        json(seqd(&h, &d, &["defaults"], None)),
        serde_json::json!([])
    );
    // Refused with a reason: a default for an account of another provider.
    let c = json(seqd(&h, &d, &["add", "codex", "Work"], None));
    let (ok, out) = seqd(
        &h,
        &d,
        &["default", "global", "claude", c["id"].as_str().unwrap()],
        None,
    );
    assert!(!ok && out.contains("not claude"), "{out}");
}

/// A stand-in for the person's CLIProxyAPI: answers one GET /v1/models and hands back the request it read.
fn proxy(reply: &'static str) -> (String, std::thread::JoinHandle<String>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let t = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let mut buf = vec![0u8; 8192];
        let n = s.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let _ = s.write_all(reply.as_bytes());
        req
    });
    (url, t)
}

#[test]
fn a_custom_endpoint_keeps_its_key_off_every_command_line_and_answer() {
    let (h, d) = tmp("ep");
    let key = "sk-test-proxy-key-123";
    let (url, server) = proxy("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 49\r\nConnection: close\r\n\r\n{\"data\":[{\"id\":\"claude-x\"},{\"id\":\"gpt-x\"}],\"o\":1}");
    let raw = seqd(
        &h,
        &d,
        &[
            "add-endpoint",
            "claude",
            "My proxy",
            &format!("{url}/v1"),
            "--key-stdin",
        ],
        Some(key),
    );
    assert!(!raw.1.contains(key));
    let e = json(raw);
    assert_eq!(e["kind"], "endpoint");
    assert_eq!(e["base_url"], url.as_str());
    assert_eq!(e["has_key"], true);
    let id = e["id"].as_str().unwrap();
    let env = seqd(&h, &d, &["env", id], None);
    assert!(
        !env.1.contains(key) && env.1.contains("ANTHROPIC_BASE_URL"),
        "{}",
        env.1
    );
    let t = json(seqd(&h, &d, &["test-endpoint", id], None));
    let req = server.join().unwrap();
    assert!(req.starts_with("GET /v1/models "), "{req}");
    assert!(
        req.contains(&format!("Bearer {key}")),
        "the key went to the proxy as a bearer token"
    );
    assert_eq!(t["ok"], true, "{t}");
    assert_eq!(t["models"], 2);
    assert!(!t.to_string().contains(key));
    // seqd kept the key in the debug profile's test-only store, where test-endpoint above read it back from, and
    // removing the account removes it there.
    let vault = seq_vault::ProfileStore::new(profile(&h).join(seq_vault::PROFILE_DIR));
    assert_eq!(
        seq_vault::connector_load_from(&vault, "endpoint-1", "PROXY_KEY"),
        Ok(Some(key.to_string()))
    );
    assert_eq!(json(seqd(&h, &d, &["remove", id], None))["removed"], true);
    assert_eq!(
        seq_vault::connector_load_from(&vault, "endpoint-1", "PROXY_KEY"),
        Ok(None)
    );
    // Negative control: the proxy refuses the key; nothing listens at all.
    let (url2, server2) =
        proxy("HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    let e2 = json(seqd(
        &h,
        &d,
        &["add-endpoint", "codex", "Other", &url2],
        None,
    ));
    let t2 = json(seqd(
        &h,
        &d,
        &["test-endpoint", e2["id"].as_str().unwrap()],
        None,
    ));
    server2.join().unwrap();
    assert_eq!(t2["ok"], false);
    assert_eq!(t2["status"], 401);
    let dead = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let e3 = json(seqd(
        &h,
        &d,
        &["add-endpoint", "claude", "Gone", &format!("http://{dead}")],
        None,
    ));
    let t3 = json(seqd(
        &h,
        &d,
        &["test-endpoint", e3["id"].as_str().unwrap()],
        None,
    ));
    assert_eq!(t3["ok"], false);
    assert!(t3["status"].is_null());
}

/// A stand-in that answers every request until `stop` is called, which hands back each request it read.
fn proxy_counting(reply: &'static str) -> (String, impl FnOnce() -> Vec<String>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    l.set_nonblocking(true).unwrap();
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = done.clone();
    let t = std::thread::spawn(move || {
        let mut reqs = vec![];
        loop {
            match l.accept() {
                Ok((mut s, _)) => {
                    s.set_nonblocking(false).unwrap();
                    s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
                        .unwrap();
                    let mut buf = vec![0u8; 8192];
                    let n = s.read(&mut buf).unwrap_or(0);
                    reqs.push(String::from_utf8_lossy(&buf[..n]).to_string());
                    let _ = s.write_all(reply.as_bytes());
                }
                // Checked only when nothing is waiting, so a request that came before `stop` is always counted.
                Err(_) if seen.load(std::sync::atomic::Ordering::SeqCst) => return reqs,
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
    });
    (url, move || {
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        t.join().unwrap()
    })
}

const MODELS: &str = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"data\":[]}";

/// curl would read `{a,b}` in an address as two addresses and send the key to each (#959).
#[test]
fn braces_in_the_address_make_one_request_with_the_braces_in_its_path() {
    let (h, d) = tmp("glob");
    let key = "sk-test-FAKE-959-glob";
    let (url, stop) = proxy_counting(MODELS);
    let e = json(seqd(
        &h,
        &d,
        &[
            "add-endpoint",
            "claude",
            "Braces",
            &format!("{url}/{{a,b}}"),
            "--key-stdin",
        ],
        Some(key),
    ));
    let t = json(seqd(
        &h,
        &d,
        &["test-endpoint", e["id"].as_str().unwrap()],
        None,
    ));
    let reqs = stop();
    assert_eq!(reqs.len(), 1, "the key went out once: {t}");
    assert!(reqs[0].starts_with("GET /{a,b}/v1/models "), "{}", reqs[0]);
    assert!(reqs[0].contains(&format!("Bearer {key}")));
    assert_eq!(t["ok"], true, "{t}");
}

/// The person's `.curlrc` is not read: a proxy or a header set there would see the key (#959).
#[test]
fn the_persons_curlrc_does_not_reach_the_endpoint_test() {
    let (h, d) = tmp("curlrc");
    let key = "sk-test-FAKE-959-curlrc";
    let (url, stop) = proxy_counting(MODELS);
    // A made-up header and a proxy where nothing listens (port 9, discard).
    std::fs::write(
        h.join(".curlrc"),
        "header = \"X-Made-Up-959: yes\"\nproxy = \"http://127.0.0.1:9\"\n",
    )
    .unwrap();
    let e = json(seqd(
        &h,
        &d,
        &["add-endpoint", "claude", "Rc", &url, "--key-stdin"],
        Some(key),
    ));
    let t = json(seqd(
        &h,
        &d,
        &["test-endpoint", e["id"].as_str().unwrap()],
        None,
    ));
    let reqs = stop();
    assert_eq!(reqs.len(), 1, "the request came straight here: {t}");
    assert!(reqs[0].starts_with("GET /v1/models "), "{}", reqs[0]);
    assert!(!reqs[0].contains("X-Made-Up-959"), "{}", reqs[0]);
    assert_eq!(t["ok"], true, "{t}");
}
