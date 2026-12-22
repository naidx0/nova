//! The host owns the runtime, PTYs and a single event pump. Each socket owns only its window state.
use crate::{
    actions, authenticate, boot, boot_app,
    computers::{self, Computers},
    endpoint, event_frame,
    phone::{self, Phone, Phones},
    preview, request, response, terminal, Admission, Socket, Window,
};
use futures_util::{stream::FuturesUnordered, SinkExt, StreamExt};
use seq_shell::{e, R};
use serde_json::{json, Value};
use std::{
    sync::{atomic::Ordering, Arc},
    time::Duration,
};
use tokio::{
    net::TcpListener,
    sync::{broadcast, mpsc},
    time::timeout,
};
use tokio_tungstenite::tungstenite::Message;

/// With a paired phone a person can still come back to a question after the last window goes, so questions wait this
/// long, a night's sleep. Then nobody is there and every one is denied, as at once when no phone is paired. Waiting
/// allows nothing: the agent stays stopped at its question.
const AWAY: Duration = Duration::from_secs(12 * 60 * 60);

/// The windows open at once: some of the desktop's own, whatever phones and other computers are connected.
const WINDOWS: usize = 4 + 2 * phone::MAX_LIVE;

/// One frame for every window. `thread` is set for a thread's streamed events.
#[derive(Clone)]
struct Frame {
    topic: Arc<str>,
    thread: Option<i64>,
    /// Only for windows that watch the thread.
    watched: bool,
    text: Arc<str>,
}

/// A window's transport: the desktop's loopback socket, or a paired device's stream.
enum Wire {
    Desk(Box<Socket>),
    Phone(Phone),
}

impl Wire {
    /// The next request, or `None` when the window went.
    async fn next(&mut self) -> Option<String> {
        match self {
            Wire::Desk(ws) => loop {
                let frame = ws.next().await?.ok()?;
                if frame.is_close() {
                    return None;
                }
                if frame.is_text() {
                    return Some(frame.to_text().unwrap_or_default().to_owned());
                }
            },
            Wire::Phone(p) => p.rx.recv().await,
        }
    }

    /// Whether the window took the frame. A phone's own writer drops a phone that stops taking them.
    async fn send(&mut self, text: &str) -> bool {
        match self {
            Wire::Desk(ws) => matches!(
                timeout(Duration::from_secs(3), ws.send(Message::Text(text.into()))).await,
                Ok(Ok(()))
            ),
            Wire::Phone(p) => p.line.send(text.to_owned()).await,
        }
    }

    fn phone(&self) -> Option<phone::Line> {
        match self {
            Wire::Desk(_) => None,
            Wire::Phone(p) => Some(p.line.clone()),
        }
    }
}

fn deny_pending(app: &boot::Booted) {
    for id in app.api.hub.pending_ids() {
        app.api
            .hub
            .respond(&id, sequence_core::approval::Decision::Deny);
    }
}

pub(super) async fn stop(app: &boot::Booted) {
    app.detached.store(true, Ordering::Release);
    deny_pending(app);
    if let Some(live) = app.api.live.get() {
        let runs = live
            .runs
            .lock()
            .map(|runs| runs.clone())
            .unwrap_or_default();
        let mut drains = Vec::new();
        for (run, thread) in runs {
            live.children.stop_descendants(thread);
            if let Some(done) = app.api.runs.stop_and_drain(&run) {
                drains.push(done);
            }
        }
        let _ = timeout(
            Duration::from_secs(3),
            futures_util::future::join_all(drains),
        )
        .await;
        live.close_sessions();
    }
}

pub async fn run(listener: TcpListener) -> R<()> {
    let paths = boot::Paths::app()?;
    // Two different stores can be pointed at one data folder.
    let _data = seq_shell::instance::claim(&paths.data.join("host"), None)
        .map_err(e)?
        .ok_or("Host already running")?;
    let app = boot_app(boot::open_store(paths).map_err(e)?, true).await?;
    let _actions = actions::Teardown;
    let (tx, receiver) = mpsc::channel(128);
    let terminals = terminal::Terminals::start(app.api.clone(), tx)?;
    let mut output = receiver;
    let key = endpoint::nonce::<32>().map_err(e)?;
    let bearer = format!("Bearer {key}");
    let endpoint =
        endpoint::Endpoint::publish(&app.paths, listener.local_addr().map_err(e)?.port(), &key)
            .map_err(e)?;
    let events_out = app.api.events.clone();
    let (phones, joined) = Phones::new(
        app.paths.data.join("phone.json"),
        Box::new(seq_shell::peers::devices::default_device_name),
        phone::app_bind(phone::LABEL, seq_remote::host),
        Box::new(move || events_out.emit("phone://changed", Value::Null)),
    );
    let events_out = app.api.events.clone();
    let computers = Computers::new(
        app.paths.data.join("computers.json"),
        Box::new(seq_shell::peers::devices::default_device_name),
        phone::app_bind(computers::LABEL, seq_remote::client),
        Box::new(move || events_out.emit("computers://changed", Value::Null)),
    );
    {
        // The credential store may ask the person first; the desktop never waits for it.
        let phones = phones.clone();
        tokio::spawn(async move { phones.resume().await });
    }
    let host = Host {
        app: &app,
        terminals: &terminals,
        phones: &phones,
        computers: &computers,
        hello: &endpoint.hello,
    };
    host.serve(&listener, &bearer, &mut output, joined).await?;
    phones.flush();
    drop(listener);
    drop(endpoint);
    drop(output);
    drop(terminals);
    stop(&app).await;
    Ok(())
}

/// What every window of the host shares.
pub(crate) struct Host<'a> {
    pub app: &'a boot::Booted,
    pub terminals: &'a terminal::Terminals,
    pub phones: &'a Arc<Phones>,
    pub computers: &'a Arc<Computers>,
    pub hello: &'a Value,
}

impl Host<'_> {
    /// Serve windows until one of them stops the host.
    pub(crate) async fn serve(
        &self,
        listener: &TcpListener,
        bearer: &str,
        output: &mut mpsc::Receiver<Value>,
        mut joined: mpsc::Receiver<Phone>,
    ) -> R<()> {
        let admission = Admission::new();
        let (events, _) = broadcast::channel(128);
        {
            let mut clients = FuturesUnordered::new();
            let mut upgrades = FuturesUnordered::new();
            let mut transient = None;
            let mut grace = None;
            loop {
                tokio::select! {
                    next = listener.accept(), if upgrades.len() < 16 && clients.len() < WINDOWS => {
                        upgrades.push(authenticate(next.map_err(e)?.0, bearer));
                    }
                    Some(result) = upgrades.next(), if !upgrades.is_empty() => {
                        if let Ok((ws, Some(key))) = result {
                            // A window onto another computer has a task of its own: however slow that computer is, this loop
                            // never waits for it. Nobody in it can answer this computer's questions either.
                            tokio::spawn(self.computers.clone().window(ws, key));
                        } else if let Ok((ws, None)) = result {
                            if clients.len() >= WINDOWS { continue; }
                            if clients.is_empty() && grace.take().is_none() {
                                attach(self.app, &mut transient);
                            }
                            clients.push(window(Wire::Desk(Box::new(ws)), self, &admission, events.subscribe()));
                        }
                    }
                    Some(phone) = joined.recv() => {
                        if clients.is_empty() && grace.take().is_none() {
                            attach(self.app, &mut transient);
                        }
                        clients.push(window(Wire::Phone(phone), self, &admission, events.subscribe()));
                    }
                    Some(end) = clients.next(), if !clients.is_empty() => {
                        if end == End::Shutdown { break; }
                        if clients.is_empty() {
                            if self.phones.paired() {
                                grace = Some(Box::pin(tokio::time::sleep(AWAY)));
                            } else {
                                detach(self.app, &mut transient);
                            }
                        }
                    }
                    () = async { match grace.as_mut() { Some(g) => g.await, None => std::future::pending().await } } => {
                        grace = None;
                        detach(self.app, &mut transient);
                    }
                    Ok((topic, payload)) = self.app.events.recv() => {
                        let thread = (topic == "thread://event").then(|| payload["thread_id"].as_i64()).flatten();
                        let watched = topic == "thread://event" && payload["watched"] == true;
                        if watched && thread.is_none() { continue }
                        let text = event_frame(&self.app.api, &topic, payload).to_string().into();
                        let _ = events.send(Frame { topic: topic.as_str().into(), thread, watched, text });
                    }
                    Some(frame) = output.recv() => {
                        // A terminal's output: no phone hears it, a second computer does.
                        let _ = events.send(Frame { topic: "terminal://data".into(), thread: None, watched: false, text: frame.to_string().into() });
                    }
                }
            }
        }
        Ok(())
    }
}

type Transient = Option<(preview::Teardown, seq_shell::github_app::Closes<'static>)>;

/// The first window came: questions reach a person again.
fn attach(app: &boot::Booted, transient: &mut Transient) {
    // Cover questions already registered but still in transit to the offline drain.
    deny_pending(app);
    app.detached.store(false, Ordering::Release);
    *transient = Some((preview::Teardown, seq_shell::github_app::here::closes()));
}

/// The last window went and no phone can come back: nobody is there to approve.
fn detach(app: &boot::Booted, transient: &mut Transient) {
    app.detached.store(true, Ordering::Release);
    deny_pending(app);
    transient.take();
}

/// The pairing code a window asked for. The host outlives the window, so the code ends here when the window goes.
struct Code<'a>(&'a Phones, Option<u64>);

impl Drop for Code<'_> {
    fn drop(&mut self) {
        if let Some(turn) = self.1 {
            self.0.close_turn(turn);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Shutdown,
    Gone,
}

// A stalled writer or a missed broadcast disconnects only that window. A fresh attach reads snapshots.
async fn window(
    mut wire: Wire,
    host: &Host<'_>,
    admission: &Admission,
    mut events: broadcast::Receiver<Frame>,
) -> End {
    let Host {
        app,
        terminals,
        phones,
        computers,
        hello,
    } = *host;
    let (tx, mut rx) = mpsc::channel::<Value>(128);
    let mut window = Window::default();
    // The threads a phone shows: it hears their streams and no others.
    let mut open: Vec<i64> = Vec::new();
    let line = wire.phone();
    let is_phone = line.as_ref().is_some_and(|l| l.session.is_phone());
    let mut code = Code(phones, None);
    // Each device has calls of its own to spend: a slow one never takes the desktop's or another device's.
    let own = (line.is_some()).then(|| {
        if is_phone {
            Admission::of(6, 2)
        } else {
            Admission::new()
        }
    });
    let admission = own.as_ref().unwrap_or(admission);
    loop {
        let mut shutdown = false;
        let text: Arc<str> = tokio::select! {
            event = events.recv() => match event {
                Ok(f) if f.watched && !f.thread.is_some_and(|t| window.watches.0.contains_key(&t)) => continue,
                Ok(f) if is_phone && !phone::hears(&f.topic, f.thread, &open) => continue,
                Ok(f) => f.text,
                Err(_) => return End::Gone,
            },
            Some(reply) = rx.recv() => reply.to_string().into(),
            packet = wire.next() => {
                let Some(frame) = packet else { return End::Gone };
                if line.as_ref().is_some_and(|l| l.session.ended()) {
                    return End::Gone;
                }
                let reply = match request(&frame) {
                    Ok((id, method, params))
                        if (line.as_ref()).is_some_and(|l| !l.session.may(&method, &params)) =>
                    {
                        response(id, Err(phone::ELSEWHERE.into()))
                    }
                    Ok((id, method, _)) if method == "host.hello" => response(id, Ok(hello.clone())),
                    Ok((id, method, _)) if method == "host.stop" => {
                        shutdown = true;
                        response(id, Ok(json!(true)))
                    }
                    Ok((id, method, params)) if method.starts_with("phone.") => {
                        let (answer, tx) = (phones.call(&method, &params), tx.clone());
                        if method == "phone.code" {
                            code.1 = Some(phones.turn());
                        }
                        tokio::spawn(async move {
                            let _ = tx.send(response(id, answer.await)).await;
                        });
                        continue;
                    }
                    Ok((id, method, params)) if method.starts_with("computers.") => {
                        let (answer, tx) = (computers.clone().call(method, params, phones.address()), tx.clone());
                        tokio::spawn(async move {
                            let _ = tx.send(response(id, answer.await)).await;
                        });
                        continue;
                    }
                    Ok(req) => {
                        if is_phone && req.1 == "watch_threads" {
                            open = (req.2["threads"].as_array().into_iter().flatten())
                                .filter_map(|t| t.as_str()?.parse().ok())
                                .take(2)
                                .collect();
                        }
                        match window.dispatch(app, admission, terminals, &tx, req, line.clone()) {
                            Some(reply) => reply,
                            None => continue,
                        }
                    }
                    Err(reply) => reply,
                };
                reply.to_string().into()
            }
        };
        let sent = wire.send(&text).await;
        if shutdown {
            return End::Shutdown;
        }
        if !sent {
            return End::Gone;
        }
    }
}
