//! The host owns the runtime, PTYs and a single event pump. Each socket owns only its window state.
use crate::{
    actions, authenticate, boot, boot_app, endpoint, event_frame, preview, request, response,
    terminal, Admission, Socket, Window,
};
use futures_util::{stream::FuturesUnordered, SinkExt, StreamExt};
use seq_shell::{e, R};
use serde_json::{json, Value};
use std::{sync::atomic::Ordering, time::Duration};
use tokio::{
    net::TcpListener,
    sync::{broadcast, mpsc},
    time::timeout,
};
use tokio_tungstenite::tungstenite::Message;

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
    let admission = Admission::new();
    let (events, _) = broadcast::channel(128);
    {
        let mut clients = FuturesUnordered::new();
        let mut upgrades = FuturesUnordered::new();
        let mut transient = None;
        loop {
            tokio::select! {
                next = listener.accept(), if upgrades.len() < 16 && clients.len() < 8 => {
                    upgrades.push(authenticate(next.map_err(e)?.0, &bearer));
                }
                Some(result) = upgrades.next(), if !upgrades.is_empty() => {
                    if let Ok(ws) = result {
                        if clients.len() >= 8 { continue; }
                        if clients.is_empty() {
                            // Cover questions already registered but still in transit to the offline drain.
                            deny_pending(&app);
                            app.detached.store(false, Ordering::Release);
                            transient = Some((preview::Teardown, seq_shell::github_app::here::closes()));
                        }
                        clients.push(window(ws, &app, &admission, &terminals, events.subscribe(), &endpoint.hello));
                    }
                }
                Some(shutdown) = clients.next(), if !clients.is_empty() => {
                    if shutdown { break; }
                    if clients.is_empty() {
                        app.detached.store(true, Ordering::Release);
                        deny_pending(&app);
                        transient.take();
                    }
                }
                Ok((topic, payload)) = app.events.recv() => {
                    let watched = if topic == "thread://event" && payload["watched"] == true {
                        let Some(thread) = payload["thread_id"].as_i64() else { continue };
                        Some(thread)
                    } else { None };
                    let frame = event_frame(&app.api, &topic, payload);
                    let _ = events.send((watched, Message::Text(frame.to_string().into())));
                }
                Some(frame) = output.recv() => {
                    let _ = events.send((None, Message::Text(frame.to_string().into())));
                }
            }
        }
    }
    drop(listener);
    drop(endpoint);
    drop(output);
    drop(terminals);
    stop(&app).await;
    Ok(())
}

// A stalled writer or a missed broadcast disconnects only that window. A fresh attach reads snapshots.
async fn window(
    mut ws: Socket,
    app: &boot::Booted,
    admission: &Admission,
    terminals: &terminal::Terminals,
    mut events: broadcast::Receiver<(Option<i64>, Message)>,
    hello: &Value,
) -> bool {
    let (tx, mut rx) = mpsc::channel::<Value>(128);
    let mut window = Window::default();
    loop {
        let mut shutdown = false;
        let frame = tokio::select! {
            event = events.recv() => match event {
                Ok((Some(thread), _)) if !window.watches.0.contains_key(&thread) => continue,
                Ok((_, frame)) => frame,
                Err(_) => break,
            },
            Some(reply) = rx.recv() => Message::Text(reply.to_string().into()),
            packet = ws.next() => {
                let Some(Ok(frame)) = packet else { break };
                if frame.is_close() {break}
                if !frame.is_text() {continue}
                let reply = match request(frame.to_text().unwrap_or_default()) {
                    Ok((id, method, _)) if method == "host.hello" => response(id, Ok(hello.clone())),
                    Ok((id, method, _)) if method == "host.stop" => {
                        shutdown = true;
                        response(id, Ok(json!(true)))
                    }
                    Ok(req) => match window.dispatch(app,admission,terminals,&tx,req) {
                        Some(reply) => reply,
                        None => continue,
                    },
                    Err(reply) => reply,
                };
                Message::Text(reply.to_string().into())
            }
        };
        let sent = timeout(Duration::from_secs(3), ws.send(frame)).await;
        if shutdown {
            return true;
        }
        if !matches!(sent, Ok(Ok(()))) {
            break;
        }
    }
    false
}
