//! #1051 PART B: `seqd connector-run` refreshes a Google sign-in's access token. An expired token is traded before the
//! server starts and before a call, the server is restarted with the new one (it sees `initialize` again, and its
//! second answer to it never reaches the agent), and a refused refresh says "sign in to Google again", at the start
//! as seqd's exit message and during a session as the call's answer, never a crash.
//!
//! Fixtures only: a throwaway debug profile holds made-up tokens (no keychain item is read or written), the token
//! endpoint is the profile's fake `debug-curl` (Google is never reached; it records only that it was called), and the
//! server is a sh script that names which fixture token it was given, never the token.
#![cfg(unix)]
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use sequence_core::accounts::GOOGLE_TOKEN_VAR as TOKEN_VAR;
use sequence_core::connectors::OAUTH_REFRESH_KEY as REFRESH_KEY;

struct Fixture {
    dir: PathBuf,
    id: &'static str,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Fixture {
    fn new(id: &'static str) -> Self {
        let tag = id.rsplit('-').next().unwrap();
        let dir = std::env::temp_dir().join(format!("seqrf-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let f = Fixture { dir, id };
        let d = f.dir.display();
        std::fs::create_dir_all(f.dir.join("bin")).unwrap();
        // The token endpoint: `mode` says answer or refuse; the token it hands out is new-<n> for its nth call.
        let curl = format!(
            "#!/bin/sh\ncat > /dev/null\necho call >> '{d}/curls'\nn=$(wc -l < '{d}/curls' | tr -d ' ')\n\
             if [ \"$(cat '{d}/mode')\" = refuse ]; then printf '%s\\n400' '{{\"error\":\"invalid_grant\"}}'; exit 22; fi\n\
             printf '{{\"access_token\":\"ya29-new-%s\",\"expires_in\":3600,\"token_type\":\"Bearer\"}}\\n200' \"$n\"\n"
        );
        // The debug profile's fake token endpoint (`oauth::curl_program`): curl is never looked up on PATH.
        std::fs::create_dir_all(f.dir.join("profile")).unwrap();
        f.script("profile/debug-curl", &curl);
        let server = format!(
            "#!/bin/sh\nwhile IFS= read -r line; do\n\
             id=$(printf '%s' \"$line\" | sed -n 's/.*\"id\":\\([0-9]*\\).*/\\1/p')\n\
             case \"$line\" in\n\
             *'\"method\":\"initialize\"'*) echo init >> '{d}/inits'\n\
               printf '{{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{{\"serverInfo\":{{\"name\":\"fake\"}}}}}}\\n' \"$id\" ;;\n\
             *'\"method\":\"tools/call\"'*) case \"${TOKEN_VAR}\" in ya29-old-fixture) t=old ;; ya29-new-1) t=first ;; \
             ya29-new-2) t=second ;; *) t=other ;; esac\n\
               printf '{{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{{\"content\":[{{\"type\":\"text\",\"text\":\"token %s\"}}]}}}}\\n' \"$id\" \"$t\" ;;\n\
             esac\ndone\n"
        );
        f.script("server.sh", &server);
        f.mode("answer");
        f
    }

    fn script(&self, rel: &str, text: &str) {
        let p = self.dir.join(rel);
        std::fs::write(&p, text).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn mode(&self, m: &str) {
        std::fs::write(self.dir.join("mode"), m).unwrap();
    }

    fn store(&self) -> seq_vault::ProfileStore {
        seq_vault::ProfileStore::new(self.dir.join("profile").join(seq_vault::PROFILE_DIR))
    }

    /// The sign-in as `google::finish` keeps it: the access token, and the refresh item with the token's end.
    fn sign_in(&self, access: &str, expires_at: u64) {
        let s = self.store();
        seq_vault::connector_store_in(&s, self.id, TOKEN_VAR, access).unwrap();
        let item = json!({"client_id": "fixture.apps.googleusercontent.com", "refresh_token": "1//rt-fixture",
            "expires_at": expires_at});
        seq_vault::connector_store_in(&s, self.id, REFRESH_KEY, &item.to_string()).unwrap();
    }

    /// Ends the refresh item's token now (an hour went by), keeping the refresh token.
    fn expire(&self) {
        let s = self.store();
        let item = seq_vault::connector_load_from(&s, self.id, REFRESH_KEY).unwrap();
        let mut v: Value = serde_json::from_str(&item.expect("a refresh item")).unwrap();
        v["expires_at"] = json!(now() - 10);
        seq_vault::connector_store_in(&s, self.id, REFRESH_KEY, &v.to_string()).unwrap();
    }

    fn kept(&self, key: &str) -> bool {
        seq_vault::connector_load_from(&self.store(), self.id, key)
            .unwrap()
            .is_some()
    }

    fn count(&self, file: &str) -> usize {
        std::fs::read_to_string(self.dir.join(file))
            .unwrap_or_default()
            .lines()
            .count()
    }

    fn sock(&self) -> PathBuf {
        self.dir.join("hub.sock")
    }

    fn seqd(&self) -> (Child, ChildStdin, BufReader<ChildStdout>) {
        let path = format!(
            "{}:{}",
            self.dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
        sequence_core::process::hide_console(&mut cmd);
        let mut c = cmd
            .args([
                "connector-run",
                "--id",
                self.id,
                "--name",
                "Gmail",
                "--run",
                "r1",
            ])
            .arg("--socket")
            .arg(self.sock())
            .args(["--env", TOKEN_VAR, "--", "sh"])
            .arg(self.dir.join("server.sh"))
            .env(seq_vault::DEBUG_PROFILE_VAR, self.dir.join("profile"))
            .env("PATH", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (i, o) = (c.stdin.take().unwrap(), c.stdout.take().unwrap());
        (c, i, BufReader::new(o))
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// A fake approval hub on `path` that allows every call, and the app that gives the stored row's grant (#1205).
fn hub(path: &Path) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let l = {
        let _g = rt.enter();
        sequence_core::ipc::bind(path).unwrap()
    };
    std::thread::spawn(move || {
        rt.block_on(async move {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
            while let Ok(conn) = l.accept().await {
                let Ok((r, mut w)) = conn.authenticate().await else {
                    continue;
                };
                let mut line = String::new();
                let _ = tokio::io::BufReader::new(r).read_line(&mut line).await;
                // #1205: the wrapper's grant is the app's stored row, asked here (not what these tests are about).
                let answer: &[u8] = if line.contains("\"connector_run_authorize\"") {
                    b"{\"ok\":true}\n"
                } else if line.contains("\"connector_grant\"") {
                    b"{\"ok\":{\"grants\":[\"read\",\"write\"],\"read_hints\":[]}}\n"
                } else {
                    b"{\"ok\":\"allow\"}\n"
                };
                let _ = w.write_all(answer).await;
            }
        });
    });
}

fn send(i: &mut ChildStdin, m: Value) {
    i.write_all(format!("{m}\n").as_bytes()).unwrap();
    i.flush().unwrap();
}

fn answer(o: &mut BufReader<ChildStdout>) -> Value {
    let mut l = String::new();
    assert!(o.read_line(&mut l).unwrap() > 0, "seqd closed its output");
    serde_json::from_str(&l).unwrap()
}

fn call(i: &mut ChildStdin, o: &mut BufReader<ChildStdout>, id: u64) -> Value {
    send(
        i,
        json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"list_files","arguments":{}}}),
    );
    let a = answer(o);
    assert_eq!(a["id"], id, "the next line answers call {id}: {a}");
    a
}

fn text(a: &Value) -> String {
    a["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

fn handshake(i: &mut ChildStdin, o: &mut BufReader<ChildStdout>) {
    send(
        i,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
    );
    assert_eq!(answer(o)["id"], 1);
    send(
        i,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    );
}

#[test]
fn an_expired_token_is_refreshed_before_the_server_starts_and_before_a_call() {
    let f = Fixture::new("c-refresh-1051b-ok");
    hub(&f.sock());
    f.sign_in("ya29-old-fixture", now() - 10);
    let (mut c, mut i, mut o) = f.seqd();
    handshake(&mut i, &mut o);
    let a = call(&mut i, &mut o, 2);
    assert!(
        text(&a).contains("token first"),
        "the server started with the refreshed token: {a}"
    );
    assert_eq!((f.count("curls"), f.count("inits")), (1, 1));
    // An hour later: the next call trades again and the restarted server has the new token.
    f.expire();
    let a = call(&mut i, &mut o, 3);
    assert!(
        text(&a).contains("token second"),
        "the call went to a server with the new token: {a}"
    );
    assert_eq!(f.count("curls"), 2, "one more trade");
    assert_eq!(f.count("inits"), 2, "the restarted server saw initialize");
    // A token with time left is not traded again.
    let a = call(&mut i, &mut o, 4);
    assert!(text(&a).contains("token second"), "{a}");
    assert_eq!((f.count("curls"), f.count("inits")), (2, 2));
    drop(i);
    assert!(c.wait().unwrap().success());
}

#[test]
fn a_refused_refresh_says_sign_in_again_at_the_start_and_during_a_session() {
    // At the start: seqd exits with the message (exit 2, not a panic), and the dead sign-in is gone.
    let f = Fixture::new("c-refresh-1051b-start");
    f.mode("refuse");
    f.sign_in("ya29-old-fixture", now() - 10);
    hub(&f.sock());
    let (c, i, _o) = f.seqd();
    drop(i);
    let done = c.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&done.stderr);
    assert_eq!(done.status.code(), Some(2), "{err}");
    assert!(err.contains("sign in to Google again"), "{err}");
    assert!(
        !f.kept(TOKEN_VAR) && !f.kept(REFRESH_KEY),
        "the refused sign-in was deleted"
    );

    // During a session: the call is answered with the message and seqd stays up.
    let f = Fixture::new("c-refresh-1051b-session");
    hub(&f.sock());
    f.sign_in("ya29-old-fixture", now() + 3600);
    let (c, mut i, mut o) = f.seqd();
    handshake(&mut i, &mut o);
    let a = call(&mut i, &mut o, 2);
    assert!(text(&a).contains("token old"), "time left, no trade: {a}");
    assert_eq!(f.count("curls"), 0);
    f.mode("refuse");
    f.expire();
    let a = call(&mut i, &mut o, 3);
    assert_eq!(a["result"]["isError"], true, "{a}");
    assert!(text(&a).contains("sign in to Google again"), "{a}");
    assert_eq!(f.count("inits"), 1, "no restart");
    drop(i);
    let done = c.wait_with_output().unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
}
