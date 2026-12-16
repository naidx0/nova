//! Live coding invitations. Only the signing key from the room transport identifies the caller.
//! Guest requests never carry a host thread number, provider, permission mode or working directory.
use super::{
    commands::{now_ms, Peers},
    git::{Git, SystemGit},
    machine::Machine,
    sanitize::Hide,
};
use crate::{e, Api, R};
use seq_peer::id::{sha256_hex, KeyId};
use sequence_core::{
    approval::{Decision, Mode},
    ids::new_id,
    proof::redact_secrets,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::Path,
    sync::{mpsc, Arc},
    time::Duration,
};
use tokio::sync::mpsc as queue;

const CLOSED: &str = "This shared thread is unavailable.";
const DENIED: &str = "The host has not granted this access.";
const EXPIRED: &str = "This run or question has ended.";
type Pending = HashMap<(String, String), mpsc::Sender<R<Value>>>;
#[derive(Default)]
pub(super) struct Sessions {
    pub inbox: Vec<(String, KeyId, String)>,
    pending: Pending,
    rooms: HashMap<String, Room>,
    last: i64,
}
#[derive(Default)]
struct Room {
    grants: HashMap<KeyId, String>,
    presence: HashMap<KeyId, (i64, String)>,
    sender: Option<queue::Sender<Prompt>>,
    transcript: String,
    git: Option<(String, String)>,
}
struct Prompt {
    by: KeyId,
    text: String,
    provider: Option<String>,
    model: Option<String>,
    effort: Option<String>,
}

pub(super) fn present(at: i64, now: i64) -> bool {
    now.saturating_sub(at) < 6000
}

impl Sessions {
    pub fn roster_changed(&mut self, chat: &str, people: &[KeyId]) {
        if let Some(room) = self.rooms.get_mut(chat) {
            room.grants.retain(|key, _| people.contains(key));
            room.presence.retain(|key, _| people.contains(key));
        }
    }
    pub fn reply(&mut self, chat: &str, raw: &str) {
        if let Ok((id, result)) = serde_json::from_str::<(String, R<Value>)>(raw) {
            if let Some(tx) = self.pending.remove(&(chat.into(), id)) {
                let _ = tx.send(result);
            }
        }
    }
}

pub fn binding(api: &Api, tid: i64) -> R<Option<String>> {
    Ok(api
        .store
        .lock()
        .map_err(e)?
        .shared_session_for(tid)
        .map_err(e)?
        .filter(|id| id.starts_with("r:s")))
}

pub fn dispatch(api: &Arc<Api>, tid: i64, method: &str, mut args: Value) -> R<Value> {
    let chat = binding(api, tid)?.ok_or(CLOSED)?;
    let peers = api.peers()?;
    let host = peers.with_quiet(|m| Ok(m.hosted(&chat).is_some()))?;
    if host {
        return peers.with(|m| host_call(api, m, &chat, m.key(), method, &args));
    }
    if !matches!(
        method,
        "session.snapshot"
            | "session.presence"
            | "session.stop"
            | "session.send"
            | "session.answer"
    ) {
        return Err(DENIED.into());
    }
    args.as_object_mut().ok_or(CLOSED)?.remove("thread");
    let mut text = peers.with_quiet(|m| {
        if !matches!(method, "session.presence" | "session.snapshot") {
            return Ok(String::new());
        }
        Ok(m.sessions
            .rooms
            .entry(chat.clone())
            .or_default()
            .transcript
            .clone())
    })?;
    loop {
        // Text is serialized with the growing last body at the end. Keep its stable prefix.
        let n = text.floor_char_boundary(text.len().saturating_sub(4));
        args["offset"] = json!(n);
        args["digest"] = json!(sha256_hex(&[&text.as_bytes()[..n]]));
        let id = new_id().to_hyphenated();
        let request = json!([id, method, args]).to_string();
        if request.len() > 32768 {
            return Err("Prompt too large.".into());
        }
        let (tx, rx) = mpsc::channel();
        let key = (chat.clone(), id);
        peers.with(|m| {
            let j = m.joined_session(&chat).ok_or(CLOSED)?;
            if j.ended().is_some() || j.roster().and_then(|r| r.person_by_key(&m.key())).is_none() {
                return Err(CLOSED.into());
            }
            let stamp = now_ms().max(m.sessions.last + 1);
            m.sessions.last = stamp;
            m.sessions.pending.insert(key.clone(), tx);
            m.with_member(&chat, |j| j.session_request(request, stamp))
        })?;
        let mut result = rx.recv_timeout(Duration::from_secs(4)).map_err(|_| {
            let _ = peers.with_quiet(|m| Ok(m.sessions.pending.remove(&key)));
            "Host did not respond.".to_owned()
        })??;
        let Some(delta) = result["delta"].as_str() else {
            return Ok(result);
        };
        text.truncate(if result["offset"] == n { n } else { 0 });
        text.push_str(delta);
        if text.len() > 8 * 1024 * 1024 {
            return Err("Shared history is too large.".into());
        }
        if result["more"] == true {
            continue;
        }
        result["messages"] = serde_json::from_str(&text).map_err(e)?;
        result.as_object_mut().ok_or(CLOSED)?.remove("delta");
        peers.with_quiet(|m| {
            m.sessions.rooms.entry(chat.clone()).or_default().transcript = text;
            Ok(())
        })?;
        return Ok(result);
    }
}

pub(super) fn receive(api: &Arc<Api>, peers: &Peers, chat: &str, key: KeyId, raw: &str) {
    let Ok((id, method, args)) = serde_json::from_str::<(String, String, Value)>(raw) else {
        return;
    };
    if id.len() > 64 || !chat.starts_with("r:s") {
        return;
    }
    let _ = peers.with(|m| {
        if key == m.key() {
            return Err(DENIED.into());
        }
        let result =
            host_call(api, m, chat, key, &method, &args).map_err(|why| match why.as_str() {
                DENIED | EXPIRED => why,
                _ => CLOSED.into(),
            });
        let reply = json!([id, result]).to_string();
        m.with_host(chat, |h, _| h.session_reply(key, reply, now_ms()))
    });
}

fn access(room: &Room, owner: KeyId, key: KeyId) -> &str {
    if key == owner {
        "control"
    } else {
        room.grants.get(&key).map_or("view", String::as_str)
    }
}

fn host_call(
    api: &Arc<Api>,
    m: &mut Machine,
    chat: &str,
    key: KeyId,
    method: &str,
    p: &Value,
) -> R<Value> {
    let owner = m.key();
    let h = m.hosted(chat).ok_or(CLOSED)?;
    if h.state() != &seq_peer::HostState::Active {
        return Err(CLOSED.into());
    }
    let people = h.roster().people.clone();
    let member = |k| people.iter().find(|a| a.key == k).ok_or(CLOSED);
    member(key)?;
    let tid = api
        .store
        .lock()
        .map_err(e)?
        .shared_thread(chat)
        .map_err(e)?
        .ok_or(CLOSED)?;
    let machine = m.device_name();
    let connected = m.net.peers();
    let room = m.sessions.rooms.entry(chat.into()).or_default();
    let grant = access(room, owner, key).to_owned();
    let now = now_ms();
    let live = api.live.get().ok_or(CLOSED)?;
    let run = live
        .runs
        .lock()
        .map_err(e)?
        .iter()
        .find(|(_, t)| **t == tid)
        .map(|(id, _)| id.clone());
    let active = || {
        run.as_deref()
            .filter(|id| p["run_id"] == *id)
            .ok_or(EXPIRED)
    };
    match method {
        "session.unshare" if owner == key => {
            let codes = m
                .book
                .codes()
                .iter()
                .filter(|c| super::views::target(&c.target)["chat_id"] == chat)
                .map(|c| c.id.clone())
                .collect::<Vec<_>>();
            for id in codes {
                m.revoke_invite(&id, now);
            }
            m.delete_chat(chat, now)?;
            m.sessions.rooms.remove(chat);
            let s = api.store.lock().map_err(e)?;
            let uid = s.room_by_thread_id(tid).map_err(e)?.ok_or(CLOSED)?.room_uid;
            s.delete_kv(&format!("room:session:{uid}")).map_err(e)?;
            s.delete_kv(&format!("room:local:{chat}")).map_err(e)?;
        }
        "session.member.set_access" if owner == key => {
            let target = p["member"]
                .as_str()
                .and_then(KeyId::from_hex)
                .filter(|k| *k != owner)
                .ok_or(CLOSED)?;
            member(target)?;
            let value = p["access"]
                .as_str()
                .filter(|a| matches!(*a, "view" | "send" | "control"))
                .ok_or(DENIED)?;
            room.grants.insert(target, value.into());
        }
        "session.send" if grant != "view" => {
            let text = p["text"]
                .as_str()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .ok_or("Empty prompt")?;
            let pick = |k: &str| {
                if key == owner {
                    p[k].as_str().filter(|s| !s.is_empty()).map(str::to_owned)
                } else {
                    None
                }
            };
            let sender = room.sender.get_or_insert_with(|| {
                let (tx, rx) = queue::channel(32);
                crate::rt::spawn(consume(Arc::downgrade(api), chat.into(), tid, rx));
                tx
            });
            sender
                .try_send(Prompt {
                    by: key,
                    text: text.into(),
                    provider: pick("provider"),
                    model: pick("model"),
                    effort: pick("effort"),
                })
                .map_err(|_| "The prompt queue is full.")?;
        }
        "session.stop" if grant == "control" => {
            if !api.runs.stop_run(active()?) {
                return Err(EXPIRED.into());
            }
        }
        "session.answer" if grant == "control" => {
            let id = active()?;
            let q = api
                .hub
                .pending_requests()
                .into_iter()
                .find(|q| {
                    q.run_id == id
                        && p["approval_id"] == q.id
                        && !sequence_core::asks::VENDOR_ASK_TOOLS.contains(&q.tool.as_str())
                })
                .ok_or(EXPIRED)?;
            let decision = match p["decision"].as_str() {
                Some("allow") => Decision::Allow,
                Some("deny") => Decision::Deny,
                _ => return Err(DENIED.into()),
            };
            if !api.respond_approval(q.id, decision) {
                return Err(EXPIRED.into());
            }
        }
        "session.presence" | "session.snapshot" => {
            if method == "session.presence" {
                match p["state"].as_str() {
                    Some(state @ ("typing" | "viewing")) => {
                        room.presence.insert(key, (now, state.into()));
                    }
                    _ => {
                        room.presence.remove(&key);
                    }
                }
            }
            room.presence.retain(|k, (at, _)| {
                present(*at, now)
                    && member(*k).is_ok()
                    && (*k == owner || connected.iter().any(|link| link.key == *k))
            });
            let presence = room
                .presence
                .iter()
                .map(|(k, (_, v))| (k.to_hex(), v))
                .collect::<HashMap<_, _>>();
            let host = redact_secrets(&member(owner)?.name);
            let members=people.iter().map(|a|{
                json!({"name":redact_secrets(&a.name),"key":a.key.to_hex(),"access":access(room,owner,a.key)})
            }).collect::<Vec<_>>();
            let (t, rows, connectors) = {
                let s = api.store.lock().map_err(e)?;
                let mut t = s.thread(tid).map_err(e)?.ok_or(CLOSED)?;
                if let Some((agent, _)) = s.last_turn_identity(tid) {
                    t.agent = agent;
                }
                let connectors = s
                    .connectors()
                    .map_err(e)?
                    .into_iter()
                    .filter(|c| sequence_core::connectors::enabled_for(c, &t.agent, None, 0))
                    .map(|c| redact_secrets(&c.name))
                    .collect::<Vec<_>>();
                // The host already renders its own transcript while advertising presence.
                let rows = if key == owner && method == "session.presence" {
                    vec![]
                } else {
                    s.transcript(tid, 10000).map_err(e)?
                };
                (t, rows, connectors)
            };
            let folder = t
                .worktree
                .as_ref()
                .map(|w| &w.path)
                .or(t.project.as_ref())
                .map(Path::new);
            let label = folder
                .and_then(Path::file_name)
                .and_then(|n| n.to_str())
                .unwrap_or("No folder");
            let path = folder
                .unwrap_or(Path::new(""))
                .to_string_lossy()
                .into_owned();
            if room.git.as_ref().is_none_or(|(at, _)| *at != path) {
                let name = folder
                    .and_then(|d| SystemGit.run(d, &["config", "--get", "user.name"]).ok())
                    .filter(|(ok, _)| *ok)
                    .map(|(_, n)| redact_secrets(n.trim()))
                    .unwrap_or_else(|| "unset".into());
                room.git = Some((path, name));
            }
            let mut hide = Hide::new(folder, label, Some(&live.home));
            let (paths, ids) = live.account_protection(&t.agent);
            hide.protect_accounts(&paths, &ids);
            let clean = |s: &str| redact_secrets(&hide.scrub(s));
            let approvals = api
                .hub
                .pending_requests()
                .into_iter()
                .filter(|q| {
                    Some(&q.run_id) == run.as_ref()
                        && !sequence_core::asks::VENDOR_ASK_TOOLS.contains(&q.tool.as_str())
                })
                .map(|q| json!({"id":q.id,"label":clean(&q.label)}))
                .collect::<Vec<_>>();
            let mut result = json!({
                "shared":true, "host":host, "members":members, "presence":presence,
                "access":grant, "me":key.to_hex(), "run_id":run, "approvals":approvals,
                "execution":{"machine":redact_secrets(&machine),"folder":redact_secrets(label),"provider":t.agent,"billing":host,"git":room.git.as_ref().map(|(_,n)|n),"connectors":connectors}});
            #[derive(serde::Serialize)]
            struct Line {
                id: i64,
                role: String,
                author: String,
                body: String,
            }
            let mut lines: Vec<Line> = vec![];
            for row in rows {
                if row.role == "agent" {
                    if let Some(last) = lines.last_mut().filter(|l| l.role == "agent") {
                        last.body.push_str(&row.body);
                        continue;
                    }
                } else if row.role != "user" {
                    continue;
                }
                let author = if row.role == "agent" {
                    t.agent.clone()
                } else {
                    row.author
                        .map(|a| clean(&a))
                        .unwrap_or_else(|| host.clone())
                };
                lines.push(Line {
                    id: row.id,
                    role: row.role,
                    author,
                    body: row.body,
                });
            }
            for line in &mut lines {
                line.body = clean(&line.body);
            }
            if key == owner {
                result["messages"] = json!(lines);
            } else {
                let text = serde_json::to_string(&lines).map_err(e)?;
                let offset = p["offset"]
                    .as_u64()
                    .and_then(|v| usize::try_from(v).ok())
                    .filter(|n| {
                        text.get(..*n)
                            .is_some_and(|s| p["digest"] == sha256_hex(&[s.as_bytes()]))
                    })
                    .unwrap_or(0);
                let end = text.floor_char_boundary((offset + 24576).min(text.len()));
                result["offset"] = json!(offset);
                result["delta"] = json!(&text[offset..end]);
                result["more"] = json!(end < text.len());
            }
            return Ok(result);
        }
        _ => return Err(DENIED.into()),
    }
    Ok(json!(true))
}

async fn consume(
    weak: std::sync::Weak<Api>,
    chat: String,
    tid: i64,
    mut rx: queue::Receiver<Prompt>,
) {
    while let Some(prompt) = rx.recv().await {
        let Some(api) = weak.upgrade() else { break };
        let Some(live) = api.live.get() else { break };
        while live
            .runs
            .lock()
            .is_ok_and(|runs| runs.values().any(|t| *t == tid))
        {
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
        let events = api.events.clone();
        let result = start(&api, &chat, tid, prompt).await;
        if let Err(why) = result {
            let _ = events.send(
                "thread://event",
                json!({"thread_id":tid,"event":{"type":"error","message":why}}),
            );
        }
    }
}

async fn start(api: &Arc<Api>, chat: &str, tid: i64, prompt: Prompt) -> R<()> {
    let (who, guest) = api.peers()?.with_quiet(|m| {
        let person = m
            .hosted(chat)
            .and_then(|h| h.roster().person_by_key(&prompt.by))
            .ok_or(CLOSED)?;
        let room = m.sessions.rooms.get(chat).ok_or(CLOSED)?;
        if access(room, m.key(), prompt.by) == "view" {
            return Err(DENIED.into());
        }
        Ok((person.name.clone(), prompt.by != m.key()))
    })?;
    if !matches!(api.run_route(tid), super::devices::RunRoute::Local) {
        return Err(CLOSED.into());
    }
    let (t, last) = {
        let s = api.store.lock().map_err(e)?;
        (
            s.thread(tid).map_err(e)?.ok_or(CLOSED)?,
            s.last_turn_identity(tid),
        )
    };
    let project = t.project;
    let agent = match prompt.provider {
        Some(provider) => {
            let reg = Api::models_for(api.live.get().map(Arc::as_ref));
            if reg
                .provider(&provider)
                .and_then(|a| a.model(prompt.model.as_deref()?))
                .is_none()
            {
                return Err("The selected model is unavailable.".into());
            }
            provider
        }
        None => last
            .as_ref()
            .map_or(t.agent, |(provider, _)| provider.clone()),
    };
    let model = prompt.model.or_else(|| {
        last.filter(|(provider, _)| *provider == agent)
            .map(|(_, model)| model)
    });
    let turn = crate::turn::Turn {
        thread_id: tid,
        prompt: prompt.text,
        agent,
        model,
        effort: prompt.effort,
        project,
        mode: Mode::Ask,
        unattended: false,
        role: None,
        // An explicit grant controls the existing local coding agent. Channel prompts
        // still go through the separate peer runner with its own approval policy.
        peer: false,
        device: false,
        teammate: None,
        class: seq_usage::RunClass::ChatTurn,
    };
    let events = api.events.clone();
    let emit = Arc::new(move |event| {
        let _ = events.send("thread://event", json!({"thread_id":tid,"event":event}));
        true
    });
    let (tx, done) = tokio::sync::oneshot::channel();
    let end: Box<dyn FnOnce(Option<seq_providers::failover::Outcome>) + Send> =
        Box::new(move |_| {
            let _ = tx.send(());
        });
    if guest {
        crate::turn::start_turn_by(api, turn, &who, emit, Some(end)).await?;
    } else {
        crate::turn::start_turn(api, turn, emit, Some(end)).await?;
    }
    let _ = done.await;
    Ok(())
}
