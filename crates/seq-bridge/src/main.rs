//! Authenticated desktop connections. Only --persist owns a runtime beyond the launcher.
mod actions;
mod boot;
mod connect;
#[cfg(test)]
mod device_tests;
mod endpoint;
mod engine;
mod files;
mod host;
mod phone;
mod preview;
mod project_history;
#[cfg(test)]
mod room_tests;
mod rpc;
#[cfg(test)]
mod session_bench_tests;
mod teach;
mod teach_fs;
mod terminal;
pub mod usage_watch;
mod views;
use futures_util::{SinkExt, StreamExt};
use seq_shell::{e, R};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    net::TcpListener,
    task::spawn_blocking,
};
use tokio_tungstenite::{
    accept_hdr_async,
    tungstenite::{
        handshake::server::{ErrorResponse, Request, Response},
        Message,
    },
};

fn event_frame(api: &seq_shell::Api, topic: &str, mut payload: Value) -> Value {
    // A window dismisses a particular failure, never the next failure with the same wording.
    if topic == "store://failed" {
        payload["notice_id"] = json!(sequence_core::ids::new_id().to_hyphenated());
    }
    // A managed install finishes after the request returns.
    if topic == seq_shell::provider_install::INSTALL_PROGRESS_TOPIC
        && payload["phase"] == "succeeded"
    {
        if let Some(live) = api.live.get().filter(|live| live.peers.get().is_some()) {
            let live = live.clone();
            seq_shell::rt::spawn_blocking(move || views::refresh_offers(&live));
        }
    }
    json!({"jsonrpc":"2.0","method":"event","params":{"topic":topic,"payload":payload}})
}

fn allowed(value: Option<&str>, origin: bool, expected: &str) -> bool {
    !origin && !expected.is_empty() && value == Some(expected)
}

// A shipped build never has seq-vault's test switch, which keeps secrets in a throwaway store (CONTRIBUTING.md).
#[cfg(not(debug_assertions))]
const _: () = assert!(
    !seq_vault::TEST_SWITCH,
    "a release build linked seq-vault's test switch (`testing`, a dev-dependency feature)"
);
// Nor trusts a run's own relay root (seq-peer's `local-relay-ca`, debug builds only).
#[cfg(not(debug_assertions))]
const _: () = assert!(
    !seq_shell::LOCAL_RELAY_CA,
    "a release build linked seq-peer's `local-relay-ca`"
);

fn main() {
    let result = match std::env::args().nth(1).as_deref() {
        Some("connect") => connect::headless(),
        _ => seq_shell::rt::block_on(run()),
    };
    if let Err(why) = result {
        eprintln!("{why}");
        std::process::exit(1);
    }
}
/// The calls that unblock others: stopping a turn, answering a question, cancelling a sign-in, stopping an agent that
/// inspects the preview, closing Add a device. They have permits of their own, so slow calls holding every shared
/// permit never keep a stop or a deny waiting.
const CONTROL: &[&str] = &[
    "stop",
    "session.stop",
    "session.answer",
    "stopChild",
    "answer",
    "device_question_answer",
    "provider_code_cancel",
    "preview.share",
    "actions.stop",
    "connect.invite_cancel",
    "connect.signin_cancel",
    "github_sign_in_cancel",
];
/// The JSON-RPC error code of a call refused because the engine is full; nothing ran, so it may be sent again.
const BUSY: i64 = -32001;

/// Bounded admission for calls. It never waits: the socket loop that asks keeps reading replies, events, stops and
/// the parent's EOF however many calls are slow.
struct Admission {
    calls: std::sync::Arc<tokio::sync::Semaphore>,
    control: std::sync::Arc<tokio::sync::Semaphore>,
    sends: sequence_core::sync::Mutex<
        std::collections::HashMap<i64, tokio::sync::oneshot::Receiver<()>>,
    >,
}
impl Admission {
    fn new() -> Self {
        Self::of(16, 8)
    }
    fn of(calls: usize, control: usize) -> Self {
        Admission {
            calls: std::sync::Arc::new(tokio::sync::Semaphore::new(calls)),
            control: std::sync::Arc::new(tokio::sync::Semaphore::new(control)),
            sends: Default::default(),
        }
    }
    // Take a place before spawning. A worker only waits for acceptance, never for the run.
    fn order_send(
        &self,
        thread: i64,
    ) -> (
        Option<tokio::sync::oneshot::Receiver<()>>,
        tokio::sync::oneshot::Sender<()>,
    ) {
        let mut sends = self.sends.lock().expect("core locks do not poison");
        sends.retain(|_, rx| {
            matches!(
                rx.try_recv(),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty)
            )
        });
        let (tx, rx) = tokio::sync::oneshot::channel();
        (sends.insert(thread, rx), tx)
    }

    /// A permit for `method` now, or the busy reply for call `id`.
    fn admit(&self, id: u64, method: &str) -> Result<tokio::sync::OwnedSemaphorePermit, Value> {
        let calls = || self.calls.clone().try_acquire_owned();
        let permit = if CONTROL.contains(&method) {
            self.control
                .clone()
                .try_acquire_owned()
                .or_else(|_| calls())
        } else {
            calls()
        };
        permit.map_err(|_| {
            json!({"jsonrpc":"2.0","id":id,"error":{"code":BUSY,"message":"Nova is busy. Try again in a moment."}})
        })
    }
}
fn response(id: u64, result: R<Value>) -> Value {
    match result {
        Ok(v) => json!({"jsonrpc":"2.0","id":id,"result":v}),
        Err(msg) => json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":msg}}),
    }
}
/// A text frame's request: its id, method and params. A frame that is none gets a JSON-RPC error to send back, with its
/// id when it has a number for one (else null, which the parent drops), and the engine reads on.
fn request(text: &str) -> Result<(u64, String, Value), Value> {
    let fail = |id: Value, code: i64, message: &str| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}});
    let mut req: Value =
        serde_json::from_str(text).map_err(|_| fail(Value::Null, -32700, "Parse error"))?;
    let id = req["id"]
        .as_u64()
        .ok_or_else(|| fail(Value::Null, -32600, "Invalid id"))?;
    let method = req["method"]
        .as_str()
        .ok_or_else(|| fail(json!(id), -32600, "Missing method"))?
        .to_owned();
    Ok((id, method, req["params"].take()))
}
// Window-scoped holds. Apply these in socket order so a slow open cannot outlive a later tab switch.
#[derive(Default)]
struct Watches(std::collections::BTreeMap<i64, seq_shell::peers::env::ThreadWatch>);

impl Watches {
    fn set(&mut self, api: &seq_shell::Api, params: &Value) -> R<Value> {
        let threads = params["threads"]
            .as_array()
            .filter(|v| v.len() <= 2)
            .ok_or("Expected up to two threads")?;
        let ids = threads
            .iter()
            .map(|id| {
                id.as_str()
                    .and_then(|s| s.parse::<i64>().ok())
                    .filter(|n| *n > 0)
                    .ok_or("Invalid thread")
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.0.retain(|id, _| ids.contains(id));
        if !ids.is_empty() {
            let Some(env) = api
                .live
                .get()
                .and_then(|l| l.peers.get())
                .and_then(|p| p.env())
            else {
                return Ok(json!(false));
            };
            for id in ids {
                self.0
                    .entry(id)
                    .and_modify(|hold| hold.check())
                    .or_insert_with(|| env.watch_thread(id));
            }
        }
        Ok(json!(true))
    }
}

type Socket = tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>;

async fn authenticate(tcp: tokio::net::TcpStream, bearer: &str) -> R<Socket> {
    tcp.set_nodelay(true).map_err(e)?;
    #[allow(clippy::result_large_err)]
    let auth = |req: &Request, res: Response| -> Result<Response, ErrorResponse> {
        let h = req.headers();
        if req.uri().path() == "/"
            && allowed(
                h.get("authorization").and_then(|v| v.to_str().ok()),
                h.contains_key("origin"),
                bearer,
            )
        {
            Ok(res)
        } else {
            let mut r = ErrorResponse::new(None);
            *r.status_mut() = tokio_tungstenite::tungstenite::http::StatusCode::FORBIDDEN;
            Err(r)
        }
    };

    tokio::time::timeout(Duration::from_secs(2), accept_hdr_async(tcp, auth))
        .await
        .map_err(e)?
        .map_err(e)
}

async fn boot_app(opened: boot::Opened, persistent: bool) -> R<boot::Booted> {
    let app = tokio::task::spawn_blocking(move || {
        let real = opened.paths.guard_id.is_some();
        let account = real && seq_shell::account::signed_in(&opened.db);
        let b = boot::boot_with(opened, None, boot::app_peers(), account).map_err(e)?;
        b.detached
            .store(persistent, std::sync::atomic::Ordering::Release);
        boot::start_services(&b, real);
        Ok::<_, String>(b)
    })
    .await
    .map_err(e)??;

    connect::monitor(&app.api);
    preview::serve(&app.api);
    actions::serve(&app.api);
    Ok(app)
}

#[derive(Default)]
struct Window {
    watches: Watches,
    login: rpc::CodeLogin,
    connect: connect::Client,
}

impl Drop for Window {
    fn drop(&mut self) {
        if let Ok(mut login) = self.login.lock() {
            if let Some((_, handle)) = login.take() {
                handle.cancel();
            }
        }
    }
}

impl Window {
    fn dispatch(
        &mut self,
        app: &boot::Booted,
        admission: &Admission,
        terminals: &terminal::Terminals,
        tx: &tokio::sync::mpsc::Sender<Value>,
        req: (u64, String, Value),
        phone: Option<phone::Line>,
    ) -> Option<Value> {
        let (id, method, params) = req;
        if method == "watch_threads" {
            return Some(response(id, self.watches.set(&app.api, &params)));
        }
        if method.starts_with("terminal.") {
            return terminals
                .submit(id, method, params, tx.clone())
                .err()
                .map(|msg| response(id, Err(msg)));
        }
        let permit = match admission.admit(id, &method) {
            Ok(permit) => permit,
            Err(busy) => return Some(busy),
        };
        let order = match method.as_str() {
            "send" => params["thread_id"]
                .as_str()
                .and_then(|s| s.trim().parse().ok()),
            "session.send" | "action" | "message" | "post" => {
                params["thread"].as_str().and_then(|s| s.parse().ok())
            }
            "thread_hotswap"
            | "thread_rename"
            | "queue_add"
            | "queue_send"
            | "queue_send_queued"
            | "queue_send_unattended"
            | "send_held"
            | "teammate_ask"
            | "handoff_send" => params["thread_id"].as_i64(),
            "session_prompt" => params["session_id"].as_i64(),
            _ => None,
        }
        .map(|thread| admission.order_send(thread));
        let login = self.login.clone();
        let connect = self.connect.clone();
        let tx = tx.clone();
        let api = app.api.clone();
        let peers = app.peer_start.clone();
        tokio::spawn(async move {
            let next_send = if let Some((prior, next)) = order {
                if let Some(prior) = prior {
                    let _ = prior.await;
                }
                Some(next)
            } else {
                None
            };
            let job = if let Some(line) = &phone {
                let session = line.session.clone();
                spawn_blocking(move || {
                    session.run(&api, &method, params, |p| {
                        rpc::dispatch(&api, login, connect, peers, &method, p)
                    })
                })
            } else {
                spawn_blocking(move || rpc::dispatch(&api, login, connect, peers, &method, params))
            };
            let result = job.await.unwrap_or_else(|_| Err("Command failed".into()));
            drop(next_send);
            let reply = response(id, result);
            match phone {
                Some(line) => _ = line.send(phone::frame(reply)).await,
                None => _ = tx.send(reply).await,
            }
            drop(permit);
        });
        None
    }
}

async fn run() -> R<()> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(e)?;
    if std::env::args().nth(1).as_deref() == Some("--persist") {
        return host::run(listener).await;
    }
    let mut parent = BufReader::new(tokio::io::stdin()).lines();
    let key = parent
        .next_line()
        .await
        .map_err(e)?
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("Missing launcher")?;
    let bearer = format!("Bearer {key}");
    let opening = tokio::task::spawn_blocking(|| boot::open_store(boot::Paths::app()?).map_err(e));

    println!("{}", listener.local_addr().map_err(e)?.port());
    let connect = async {
        loop {
            let (tcp, _) = listener.accept().await.map_err(e)?;
            if let Ok(ws) = authenticate(tcp, &bearer).await {
                return Ok::<_, String>(ws);
            }
        }
    };
    let ws = tokio::time::timeout(Duration::from_secs(15), connect)
        .await
        .map_err(e)??;
    drop(listener);
    let app = boot_app(opening.await.map_err(e)??, false).await?;
    let (mut send, mut receive) = ws.split();
    // Drop the receiver first so a blocked PTY reader can always finish.
    let (tx, receiver) = tokio::sync::mpsc::channel::<Value>(128);
    let terminals = terminal::Terminals::start(app.api.clone(), tx.clone())?;
    let mut rx = receiver;
    let mut window = Window::default();
    let admission = Admission::new();
    // The person's dev server ends with the bridge, however the loop below ends.
    let _previews = preview::Teardown;
    // And so does every project action still running.
    let _actions = actions::Teardown;
    // So does a GitHub sign-in the window left waiting: its wait ends at once and keeps nothing.
    let _github = seq_shell::github_app::here::closes();
    loop {
        // In this order: a call's reply waits for the events it emitted, so a turn's events land before its answer.
        let out = tokio::select! {
            biased;
            _=parent.next_line()=>break,
            Ok((topic,payload))=app.events.recv()=>event_frame(&app.api, &topic, payload),
            Some(reply)=rx.recv()=>reply,
            packet=receive.next()=>{
                let Some(Ok(frame))=packet else{break};
                if frame.is_close(){break}
                if !frame.is_text(){continue}

                match request(frame.to_text().unwrap_or_default()) {
                    Ok(req)=>match window.dispatch(&app,&admission,&terminals,&tx,req,None) {
                        Some(reply)=>reply,
                        None=>continue,
                    },
                    Err(reply)=>reply,
                }
            }
        };
        if send
            .send(Message::Text(out.to_string().into()))
            .await
            .is_err()
        {
            break;
        }
    }
    drop(rx);
    drop(terminals);
    host::stop(&app).await;
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn ipc_requires_credential_and_no_web_origin() {
        let nonce = getrandom::u64().unwrap().to_string();
        assert!(super::allowed(Some(&nonce), false, &nonce));
        assert!(!super::allowed(None, false, &nonce));
        assert!(!super::allowed(Some(""), false, &nonce));
        assert!(!super::allowed(Some(&nonce), true, &nonce));
    }
    /// A frame that is no request is answered, with its id when it has one; the engine reads on.
    #[test]
    fn a_frame_that_is_no_request_gets_an_error_back() {
        use serde_json::json;
        let error = |text: &str| super::request(text).unwrap_err();
        for (text, id, code) in [
            ("not json", json!(null), -32700),
            (r#"{"method":"home"}"#, json!(null), -32600),
            (r#"{"id":-1,"method":"home"}"#, json!(null), -32600),
            (r#"{"id":7}"#, json!(7), -32600),
        ] {
            let reply = error(text);
            assert_eq!(
                (&reply["id"], &reply["error"]["code"]),
                (&id, &json!(code)),
                "{text}"
            );
        }
        assert_eq!(
            super::request(r#"{"id":3,"method":"home","params":{"a":1}}"#).unwrap(),
            (3, "home".to_owned(), json!({"a":1}))
        );
    }
    #[tokio::test]
    async fn sends_wait_only_for_their_own_threads_prior_acceptance() {
        let a = super::Admission::new();
        let (none, first) = a.order_send(7);
        assert!(none.is_none());
        let (prior, _second) = a.order_send(7);
        assert!(a.order_send(8).0.is_none());
        let mut prior = prior.unwrap();
        assert!(matches!(
            prior.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ));
        drop(first);
        assert!(prior.await.is_err());
    }

    /// Slow calls holding every shared permit get a stop, a deny and the rest of the control calls through; another
    /// call is answered busy at once, never queued in front of the loop. A freed permit admits calls again.
    #[test]
    fn a_full_engine_answers_busy_and_still_admits_control_calls() {
        use serde_json::json;
        let a = super::Admission::new();
        let mut slow: Vec<_> = (0..16).map(|n| a.admit(n, "send").unwrap()).collect();
        let busy = a.admit(17, "send").unwrap_err();
        assert_eq!(
            (&busy["id"], &busy["error"]["code"]),
            (&json!(17), &json!(super::BUSY))
        );
        let control: Vec<_> = super::CONTROL
            .iter()
            .cycle()
            .take(8)
            .map(|m| a.admit(1, m).expect(m))
            .collect();
        assert!(
            a.admit(18, "stop").is_err(),
            "control permits are bounded too"
        );
        drop(control);
        assert!(a.admit(19, "answer").is_ok());
        assert!(
            a.admit(19, "connect.invite_cancel").is_ok(),
            "closing Add a device drops its secret at once"
        );
        assert!(
            a.admit(19, "github_sign_in_cancel").is_ok(),
            "closing a GitHub sign-in ends its wait at once"
        );
        assert!(a.admit(19, "connect.signin_cancel").is_ok());
        slow.pop();
        assert!(a.admit(20, "send").is_ok());
    }
    /// The window going (EOF, a dropped socket) ends a GitHub sign-in it left waiting: `run` holds the guard for its
    /// whole loop, as it holds the previews' teardown.
    #[test]
    fn the_window_going_ends_its_github_sign_in() {
        let src = include_str!("main.rs");
        let start = src.find("async fn run()").unwrap();
        let run = &src[start..start + src[start..].find("#[cfg(test)]").unwrap()];
        assert!(
            run.contains("let _previews = preview::Teardown;"),
            "control: the scan reads run"
        );
        assert!(run.contains("let _github = seq_shell::github_app::here::closes();"));
    }
}

#[cfg(test)]
#[test]
fn headless_connect_waits_for_an_admitted_bound_identity() {
    let mut replies = std::collections::VecDeque::from([
        ("connect.status", json!({"signed_in":false})),
        (
            "connect.signin_start",
            json!({"attempt":"first","verification_uri":"https://github.com/login/device","user_code":"ABCD-EFGH","interval":5}),
        ),
        ("connect.signin_poll", json!({"pending":true,"interval":10})),
        (
            "connect.signin_poll",
            json!({"pending":false,"status":{"signed_in":true,"bound":false,"machine":{"state":"Pending","fingerprint":"3f2a 9c01 77de 0b4e 51aa c2f0"}}}),
        ),
        (
            "connect.status",
            json!({"signed_in":true,"bound":true,"machine":{"state":"Active","fingerprint":"3f2a 9c01 77de 0b4e 51aa c2f0"}}),
        ),
    ]);
    let mut out = Vec::new();
    let mut waits = Vec::new();
    connect::enroll(
        |method, params| {
            if method == "connect.signin_poll" {
                assert_eq!(params, json!({"attempt":"first"}));
            }
            let (want, response) = replies.pop_front().unwrap();
            assert_eq!(method, want);
            Ok(response)
        },
        |n| waits.push(n),
        &mut out,
    )
    .unwrap();
    assert!(replies.is_empty());
    assert_eq!(waits, [5, 10, 2]);
    let text = String::from_utf8(out).unwrap();
    assert!(
        text.contains("https://github.com/login/device")
            && text.contains("ABCD-EFGH")
            && text.contains("Verification code: 3f2a 9c01 77de 0b4e 51aa c2f0\n")
            && text.contains("type this code on a computer this account already trusts"),
        "{text}"
    );
    for state in ["Revoked", "Active"] {
        assert!(connect::enroll(|_,_|Ok(json!({"signed_in":true,"bound":false,"machine":{"state":state,"fingerprint":"3f2a 9c01 77de 0b4e 51aa c2f0"}})),|_|panic!(),&mut Vec::new()).is_err());
    }
}
