//! The Chrome DevTools Protocol over one WebSocket: numbered calls answered by id, and events fanned out to whoever
//! subscribed. Calls on a page carry the `sessionId` of the attached target (flat sessions), so one connection to the
//! browser serves every tab.
use super::ws::{self, Msg, WsWriter};
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, oneshot};

/// One event from the browser.
#[derive(Debug, Clone)]
pub struct Event {
    pub method: String,
    pub session: Option<String>,
    pub params: Value,
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;
/// Frames from another site that a page's session auto-attached: child session -> (the page's session, frame id).
type Frames = Arc<Mutex<HashMap<String, (String, String)>>>;

pub struct Cdp {
    w: tokio::sync::Mutex<WsWriter>,
    next: AtomicU64,
    pending: Pending,
    events: broadcast::Sender<Event>,
    closed: Arc<AtomicBool>,
    frames: Frames,
}

/// How long one call may take before it is given up on.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(30);

impl Cdp {
    /// Connect to the browser at `path` on 127.0.0.1:`port` and start reading.
    pub async fn connect(port: u16, path: &str) -> io::Result<Arc<Cdp>> {
        let (mut r, w) = ws::connect(port, path).await?;
        let (events, _) = broadcast::channel(256);
        let cdp = Arc::new(Cdp {
            w: tokio::sync::Mutex::new(w),
            next: AtomicU64::new(1),
            pending: Pending::default(),
            events,
            closed: Arc::new(AtomicBool::new(false)),
            frames: Frames::default(),
        });
        let me = Arc::downgrade(&cdp);
        let (pending, events, closed, frames) = (
            cdp.pending.clone(),
            cdp.events.clone(),
            cdp.closed.clone(),
            cdp.frames.clone(),
        );
        tokio::spawn(async move {
            loop {
                match r.recv().await {
                    Ok(Msg::Text(t)) => {
                        let Ok(v) = crate::json_from_str::<Value>(&t) else {
                            continue;
                        };
                        if let Some(id) = v["id"].as_u64() {
                            let res = match v.get("error") {
                                Some(e) => Err(e["message"]
                                    .as_str()
                                    .unwrap_or("browser error")
                                    .to_string()),
                                None => Ok(v["result"].clone()),
                            };
                            if let Some(tx) = pending.lock().unwrap().remove(&id) {
                                let _ = tx.send(res);
                            }
                        } else if let Some(m) = v["method"].as_str() {
                            note_frame(&frames, m, v["sessionId"].as_str(), &v["params"]);
                            let _ = events.send(Event {
                                method: m.into(),
                                session: v["sessionId"].as_str().map(String::from),
                                params: v["params"].clone(),
                            });
                        }
                    }
                    Ok(Msg::Ping(p)) => {
                        if let Some(c) = me.upgrade() {
                            let _ = c.w.lock().await.send_pong(&p).await;
                        }
                    }
                    Ok(Msg::Close) | Err(_) => break,
                }
            }
            closed.store(true, Ordering::SeqCst);
            for (_, tx) in pending.lock().unwrap().drain() {
                let _ = tx.send(Err("the browser closed".into()));
            }
        });
        Ok(cdp)
    }

    /// Whether the connection has ended (the browser quit or crashed).
    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// Let go of the browser (it stays running): a browser the person owns ends its "being controlled" banner.
    pub async fn disconnect(&self) {
        let _ = self.w.lock().await.close().await;
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// The frames from another site inside the page `session` (auto-attached), as (frame id, their own session).
    pub fn frames_of(&self, session: &str) -> Vec<(String, String)> {
        self.frames
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, (page, _))| page == session)
            .map(|(child, (_, frame))| (frame.clone(), child.clone()))
            .collect()
    }

    /// Call `method` on the browser, or on the page `session` is attached to.
    pub async fn call(
        &self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        if self.closed() {
            return Err("the browser closed".into());
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        let mut msg = json!({"id": id, "method": method, "params": params});
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        if let Err(e) = self.w.lock().await.send_text(&msg.to_string()).await {
            self.pending.lock().unwrap().remove(&id);
            return Err(format!("the browser connection failed: {e}"));
        }
        match tokio::time::timeout(CALL_TIMEOUT, rx).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => Err("the browser closed".into()),
            Err(_) => {
                self.pending.lock().unwrap().remove(&id);
                Err(format!(
                    "{method} did not answer in {} s",
                    CALL_TIMEOUT.as_secs()
                ))
            }
        }
    }
}

/// Keep [`Cdp::frames_of`] current: a page's session auto-attaches each frame from another site, which runs in its own
/// process with its own session, and detaches it when it goes.
fn note_frame(frames: &Frames, method: &str, session: Option<&str>, p: &Value) {
    match (method, session) {
        ("Target.attachedToTarget", Some(page)) if p["targetInfo"]["type"] == "iframe" => {
            if let (Some(child), Some(frame)) = (
                p["sessionId"].as_str(),
                p["targetInfo"]["targetId"].as_str(),
            ) {
                frames
                    .lock()
                    .unwrap()
                    .insert(child.into(), (page.into(), frame.into()));
            }
        }
        ("Target.detachedFromTarget", _) => {
            if let Some(child) = p["sessionId"].as_str() {
                frames.lock().unwrap().remove(child);
            }
        }
        _ => {}
    }
}

/// Wait up to `limit` for `method` on `session`; true when it came.
pub async fn wait_event(
    rx: &mut broadcast::Receiver<Event>,
    session: &str,
    method: &str,
    limit: Duration,
) -> bool {
    let end = tokio::time::Instant::now() + limit;
    loop {
        match tokio::time::timeout_at(end, rx.recv()).await {
            Ok(Ok(e)) if e.method == method && e.session.as_deref() == Some(session) => {
                return true
            }
            Ok(Ok(_)) | Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
            _ => return false,
        }
    }
}

/// A scripted DevTools endpoint for tests: `handler(session, method, params)` gives the result of each call and the
/// events to send after it. Every call it saw is recorded as `method` (or `method@session`).
#[cfg(test)]
pub type Script = Box<dyn Fn(Option<&str>, &str, &Value) -> (Value, Vec<Value>) + Send + Sync>;

#[cfg(test)]
pub async fn fake_browser(script: Script) -> (u16, Arc<Mutex<Vec<String>>>) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = seen.clone();
    tokio::spawn(async move {
        // A connection that is not a WebSocket (a check that the port answers) is let go; the first real one is served.
        let (mut r, mut w) = loop {
            match ws::accept(&l).await {
                Ok((r, w, path)) if !path.is_empty() => break (r, w),
                _ => continue,
            }
        };
        while let Ok(Msg::Text(t)) = r.recv().await {
            let v: Value = crate::json_from_str(&t).unwrap();
            let (m, s) = (
                v["method"].as_str().unwrap_or_default(),
                v["sessionId"].as_str(),
            );
            log.lock().unwrap().push(match s {
                Some(s) => format!("{m}@{s} {}", v["params"]),
                None => format!("{m} {}", v["params"]),
            });
            let (result, events) = script(s, m, &v["params"]);
            let mut reply = json!({"id": v["id"], "result": result});
            if let Some(e) = result.get("__error") {
                reply = json!({"id": v["id"], "error": {"message": e}});
            }
            if let Some(s) = s {
                reply["sessionId"] = json!(s);
            }
            if w.send_text(&reply.to_string()).await.is_err() {
                return;
            }
            for e in events {
                if w.send_text(&e.to_string()).await.is_err() {
                    return;
                }
            }
        }
    });
    (port, seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn calls_are_answered_by_id_events_reach_subscribers_and_errors_carry_the_message() {
        let (port, seen) = fake_browser(Box::new(|_s, m, _p| match m {
            "Page.navigate" => (
                json!({"frameId": "f"}),
                vec![json!({"method": "Page.loadEventFired", "sessionId": "S1", "params": {}})],
            ),
            "Boom" => (json!({"__error": "no such thing"}), vec![]),
            _ => (json!({}), vec![]),
        }))
        .await;
        let cdp = Cdp::connect(port, "/devtools/browser/x").await.unwrap();
        let mut rx = cdp.subscribe();
        // Two calls in flight at once each get their own answer.
        let (a, b) = tokio::join!(
            cdp.call(
                Some("S1"),
                "Page.navigate",
                json!({"url": "https://a.test/"})
            ),
            cdp.call(None, "Target.getTargets", json!({}))
        );
        assert_eq!(a.unwrap()["frameId"], "f");
        assert!(b.is_ok());
        assert!(wait_event(&mut rx, "S1", "Page.loadEventFired", Duration::from_secs(2)).await);
        // An event for another session is not the one waited for.
        assert!(
            !wait_event(
                &mut rx,
                "S2",
                "Page.loadEventFired",
                Duration::from_millis(100)
            )
            .await
        );
        let e = cdp.call(None, "Boom", json!({})).await.unwrap_err();
        assert_eq!(e, "no such thing");
        let s = seen.lock().unwrap().join("\n");
        assert!(
            s.contains("Page.navigate@S1 {\"url\":\"https://a.test/\"}"),
            "{s}"
        );
    }

    #[tokio::test]
    async fn a_browser_that_goes_away_fails_the_waiting_call_and_every_later_one() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut r, w, _) = ws::accept(&l).await.unwrap();
            let _ = r.recv().await; // read the first call, never answer, hang up
            drop(w);
            drop(r);
        });
        let cdp = Cdp::connect(port, "/x").await.unwrap();
        let e = cdp.call(None, "Slow", json!({})).await.unwrap_err();
        assert!(e.contains("closed"), "{e}");
        assert!(cdp.closed());
        assert!(cdp.call(None, "Again", json!({})).await.is_err());
    }
}
