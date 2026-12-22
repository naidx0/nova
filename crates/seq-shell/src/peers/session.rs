//! Live coding invitations. Only the signing key from the room transport identifies the caller.
//! Guest requests never carry a host thread number, provider, permission mode or working directory.
use super::{
    commands::{now_ms, Peers},
    git::{Git, SystemGit},
    machine::Machine,
    sanitize::Hide,
};
use crate::{e, Api, R};
use seq_peer::id::KeyId;
use sequence_core::{
    approval::{Decision, Mode},
    ids::new_id,
    proof::redact_secrets,
    sync::Mutex,
    threadstatus::ThreadStatus,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::Path,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

const CLOSED: &str = "This shared thread is unavailable.";
const DENIED: &str = "The host has not granted this access.";
const EXPIRED: &str = "This run or question has ended.";
type Pending = HashMap<(String, String), mpsc::Sender<R<Value>>>;
#[derive(Default)]
pub(super) struct Sessions {
    pub inbox: Vec<(String, KeyId, String, Instant)>,
    loading: HashSet<(String, KeyId)>,
    pending: Pending,
    rooms: HashMap<String, Room>,
    last: i64,
    pub(super) views: HashMap<String, HashMap<KeyId, super::session_bench::View>>,
    pub(super) busy: HashMap<(String, KeyId), usize>,
    pub(super) shares: HashMap<String, super::session_bench::Shares>,
}
#[derive(Default)]
struct Room {
    grants: HashMap<KeyId, String>,
    presence: HashMap<KeyId, (i64, String)>,
    queue: VecDeque<Prompt>,
    draining: bool,
    receipts: HashMap<KeyId, VecDeque<(String, String)>>,
    download: Arc<Mutex<Download>>,
    histories: HashMap<KeyId, Arc<Mutex<History>>>,
    git: Arc<Mutex<Option<(String, String)>>>,
    wake: Arc<tokio::sync::Notify>,
}
struct Prompt {
    mentions: Vec<sequence_core::store::ThreadMention>,
    id: String,
    client_id: String,
    by: KeyId,
    author: String,
    tid: i64,
    text: String,
    provider: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    project: Option<String>,
    permission_mode: Option<String>,
}
impl Room {
    fn receipt(&mut self, p: &Prompt, state: &str) {
        if let Some((_, status)) = self
            .receipts
            .entry(p.by)
            .or_default()
            .iter_mut()
            .find(|(id, _)| id == &p.client_id)
        {
            *status = state.into();
        }
    }
    fn cancel(&mut self, api: &Api, matches: impl Fn(&Prompt) -> bool) -> R<()> {
        while let Some(i) = self.queue.iter().position(&matches) {
            let p = &self.queue[i];
            api.store
                .lock()
                .map_err(e)?
                .remove_session_prompt(p.tid, &p.id)
                .map_err(e)?;
            let p = self.queue.remove(i).ok_or(CLOSED)?;
            self.receipt(&p, "cancelled");
        }
        Ok(())
    }
}

pub(super) fn present(at: i64, now: i64) -> bool {
    now.saturating_sub(at) < 6000
}

impl Sessions {
    pub fn roster_changed(&mut self, chat: &str, people: &[KeyId]) {
        if let Some(room) = self.rooms.get_mut(chat) {
            room.histories.retain(|key, _| people.contains(key));
            room.grants.retain(|key, _| people.contains(key));
            room.presence.retain(|key, _| people.contains(key));
        }
        super::session_bench::roster_changed(&mut self.views, chat, people);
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

fn local(api: &Api, tid: i64) -> R<bool> {
    Ok(api
        .store
        .lock()
        .map_err(e)?
        .thread(tid)
        .map_err(e)?
        .ok_or(CLOSED)?
        .agent
        != "shared")
}

fn unbind(api: &Api, tid: i64, chat: &str) -> R<Value> {
    let s = api.store.lock().map_err(e)?;
    if s.shared_session_for(tid).map_err(e)?.as_deref() == Some(chat) {
        let uid = s.room_by_thread_id(tid).map_err(e)?.ok_or(CLOSED)?.room_uid;
        s.delete_kv(&format!("room:session:{uid}")).map_err(e)?;
        s.delete_kv(&format!("room:local:{chat}")).map_err(e)?;
    }
    Ok(json!(true))
}

/// A guest copy never falls back to running a prompt on its own computer.
pub fn send_if_shared(
    api: &Arc<Api>,
    tid: i64,
    req: &crate::v2_bridge::V2PromptRequest,
    operation: Option<&crate::v2_bridge::operation::Operation>,
) -> R<bool> {
    let Some(chat) = binding(api, tid)? else {
        return Ok(false);
    };
    if !local(api, tid)? {
        return Err(DENIED.into());
    }
    let Ok(peers) = api.peers() else {
        return Ok(false);
    };
    if !peers.running() {
        return Ok(false);
    }
    peers.with(|m| {
        if m.hosted(&chat)
            .is_none_or(|h| h.state() != &seq_peer::HostState::Active)
        {
            return Ok(false);
        }
        let mut send = || {
            host_call(
                api,
                m,
                &chat,
                m.key(),
                "session.send",
                &json!(req),
                None,
                &req.mentions,
            )
        };
        if let Some(op) = operation {
            op.deliver(api, tid, &json!(req.text), || {
                send()?;
                Ok(json!(tid.to_string()))
            })?;
        } else {
            send()?;
        }
        Ok(true)
    })
}

pub fn dispatch(api: &Arc<Api>, tid: i64, method: &str, mut args: Value) -> R<Value> {
    super::check_remote_method(method)?;
    let chat = binding(api, tid)?.ok_or(CLOSED)?;
    if method == "session.unshare" && local(api, tid)? {
        if let Ok(peers) = api.peers() {
            if peers.running() {
                peers.with(|m| {
                    let now = now_ms();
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
                    if m.hosted(&chat).is_some() {
                        m.delete_chat(&chat, now)?;
                    }
                    m.sessions.views.remove(&chat);
                    m.sessions.shares.remove(&chat);
                    if let Some(mut room) = m.sessions.rooms.remove(&chat) {
                        room.cancel(api, |_| true)?;
                    }
                    Ok(())
                })?;
            }
        }
        return unbind(api, tid, &chat);
    }
    let bench = super::session_bench::is_bench(method);
    let peers = match api.peers() {
        Ok(p) if bench && !p.running() => return Err(super::session_bench::HOST_OFFLINE.into()),
        Err(_) if bench => return Err(super::session_bench::HOST_OFFLINE.into()),
        peers => peers?,
    };
    let host = peers.with_quiet(|m| Ok(m.hosted(&chat).is_some().then(|| m.key())))?;
    if let Some(key) = host {
        return handle(api, &peers, &chat, key, method, &args);
    }
    let snapshot = matches!(method, "session.presence" | "session.snapshot");
    if !snapshot && !bench && !matches!(method, "session.stop" | "session.send" | "session.answer")
    {
        return Err(DENIED.into());
    }
    args.as_object_mut().ok_or(CLOSED)?.remove("thread");
    if method == "session.send" && args.get("client_id").is_none() {
        args["client_id"] = json!(new_id().to_hyphenated());
    }
    if !snapshot {
        args["ttl_ms"] = json!(CONTROL_TTL_MS);
    }
    let frame = Duration::from_millis(seq_peer::host::SESSION_TIMEOUT_MS);
    let exchange = |args: &Value, timeout: Duration| -> R<Value> {
        let id = new_id().to_hyphenated();
        let request = json!([id, method, args]).to_string();
        if request.len() > 32768 {
            return Err("Prompt too large.".into());
        }
        let (tx, rx) = mpsc::channel();
        let key = (chat.clone(), id);
        let started = Instant::now();
        let send = |m: &mut Machine| {
            let j = m.joined_session(&chat).ok_or(CLOSED)?;
            if j.ended().is_some() || j.roster().and_then(|r| r.person_by_key(&m.key())).is_none() {
                return Err(CLOSED.into());
            }
            let stamp = now_ms().max(m.sessions.last + 1);
            m.sessions.last = stamp;
            m.with_member(&chat, |j| j.session_request(request.clone(), stamp))
        };
        peers.with(|m| {
            send(m)?;
            m.sessions.pending.insert(key.clone(), tx);
            Ok(())
        })?;
        // Reconnecting can discard an unsent read. Keep its ID and receiver so a slow
        // in-flight build can still answer while the host coalesces duplicate reads.
        let error = loop {
            let left = timeout.saturating_sub(started.elapsed());
            match rx.recv_timeout(frame.min(left)) {
                Ok(result) => return result,
                Err(mpsc::RecvTimeoutError::Timeout) if snapshot && started.elapsed() < timeout => {
                    if let Err(why) = peers.with(|m| {
                        if started.elapsed() >= timeout {
                            return Err("Host did not respond.".into());
                        }
                        if m.sessions.pending.contains_key(&key) {
                            send(m)?;
                        }
                        Ok(())
                    }) {
                        break why;
                    }
                }
                Err(_) => break "Host did not respond.".to_owned(),
            }
        };
        let _ = peers.with_quiet(|m| Ok(m.sessions.pending.remove(&key)));
        Err(error)
    };
    if bench {
        return super::session_bench::guest(method, &args, |a| exchange(a, frame));
    }
    if !snapshot {
        return exchange(&args, frame);
    }
    // Share the retry budget across all pages. Mutating controls get one frame only.
    let timeout = frame * 3;
    let state = peers.with_quiet(|m| {
        Ok(m.sessions
            .rooms
            .entry(chat.clone())
            .or_default()
            .download
            .clone())
    })?;
    let mut guest = state
        .try_lock()
        .map_err(|_| "Already syncing this thread.")?;
    let start = Instant::now();
    for _ in 0..32 {
        let left = timeout.saturating_sub(start.elapsed());
        if left.is_zero() {
            break;
        }
        args["page"] = guest.request();
        let mut result = match exchange(&args, left) {
            Ok(r) => r,
            Err(why) => {
                if why == CLOSED {
                    *guest = Download::default();
                }
                return Err(why);
            }
        };
        let page = result
            .as_object_mut()
            .and_then(|v| v.remove("page"))
            .ok_or(INVALID)?;
        match guest.apply(&page) {
            Ok(Some(messages)) => {
                result["messages"] = messages;
                if guest.omitted > 0 {
                    result["omitted"] = json!(guest.omitted);
                }
                return Ok(result);
            }
            Ok(None) => (),
            Err(why) => {
                *guest = Download::default();
                return Err(why);
            }
        }
    }
    // Retain the verified cursor. The next heartbeat continues here, even on a slow link.
    Err("Still loading shared history.".into())
}

pub(super) fn receive(
    api: &Arc<Api>,
    peers: &Peers,
    chat: &str,
    key: KeyId,
    raw: &str,
    received: Instant,
) {
    let Ok((id, method, args)) = serde_json::from_str::<(String, String, Value)>(raw) else {
        return;
    };
    let deadline = expiry(&args, received);
    if id.len() > 64 || !chat.starts_with("r:s") {
        return;
    }
    if super::session_bench::is_bench(&method) {
        return super::session_bench::receive(api, peers, chat, key, (id, method, args), deadline);
    }
    let snapshot = matches!(method.as_str(), "session.presence" | "session.snapshot");
    let Ok(true) = peers.with_quiet(|m| {
        Ok(key != m.key() && (!snapshot || m.sessions.loading.insert((chat.to_owned(), key))))
    }) else {
        return;
    };
    let (api, peers, chat) = (api.clone(), peers.clone(), chat.to_owned());
    let work = move || {
        let result = if snapshot {
            handle(&api, &peers, &chat, key, &method, &args)
        } else {
            peers.with(|m| host_call(&api, m, &chat, key, &method, &args, Some(deadline), &[]))
        }
        .map_err(|why| match why.as_str() {
            DENIED | EXPIRED => why,
            _ => CLOSED.into(),
        });
        let reply = json!([id, result]).to_string();
        let _ = peers.with(|m| {
            if snapshot {
                m.sessions.loading.remove(&(chat.clone(), key));
                if let Ok(v) = &result {
                    let room = m.sessions.rooms.get(&chat).ok_or(CLOSED)?;
                    if v["access"] != access(room, m.key(), key) {
                        return Err(DENIED.into());
                    }
                }
            }
            m.with_host(&chat, |h, _| h.session_reply(key, reply, now_ms()))
        });
    };
    if snapshot {
        crate::rt::spawn_blocking(work);
    } else {
        work();
    }
}

/// Guests ask for less than the signed frame's four seconds, leaving room for the trip there and back.
const CONTROL_TTL_MS: u64 = 3000;

/// When a guest's control request stops being worth acting on: counted on this computer's clock from its arrival,
/// so a guest clock that runs ahead or behind can neither stretch nor shorten it.
pub(super) fn expiry(args: &Value, received: Instant) -> Instant {
    let ttl = args["ttl_ms"]
        .as_u64()
        .unwrap_or(CONTROL_TTL_MS)
        .min(seq_peer::host::SESSION_TIMEOUT_MS);
    received + Duration::from_millis(ttl)
}

fn expired(deadline: Option<Instant>) -> bool {
    deadline.is_some_and(|end| Instant::now() >= end)
}

fn access(room: &Room, owner: KeyId, key: KeyId) -> &str {
    if key == owner {
        "control"
    } else {
        room.grants.get(&key).map_or("view", String::as_str)
    }
}

#[allow(clippy::too_many_arguments)]
fn host_call(
    api: &Arc<Api>,
    m: &mut Machine,
    chat: &str,
    key: KeyId,
    method: &str,
    p: &Value,
    deadline: Option<Instant>,
    chips: &[sequence_core::store::ThreadMention],
) -> R<Value> {
    super::check_remote_method(method)?;
    if expired(deadline) {
        return Err(EXPIRED.into());
    }
    let owner = m.key();
    let h = m.hosted(chat).ok_or(CLOSED)?;
    if h.state() != &seq_peer::HostState::Active {
        return Err(CLOSED.into());
    }
    let mut people = h.roster().people.clone();
    for a in &mut people {
        a.name = m
            .current_name(&a.key)
            .unwrap_or(std::mem::take(&mut a.name));
    }
    let member = |k| people.iter().find(|a| a.key == k).ok_or(CLOSED);
    member(key)?;
    let tid = api
        .store
        .lock()
        .map_err(e)?
        .shared_thread(chat)
        .map_err(e)?
        .ok_or(CLOSED)?;
    if method == "session.workspace.set" {
        if owner != key {
            return Err(DENIED.into());
        }
        return Ok(super::session_bench::set_shares(m, chat, p).json());
    }
    if method == "session.member.remove" {
        let target = (p["member"].as_str().and_then(KeyId::from_hex))
            .filter(|k| *k != owner && owner == key)
            .ok_or(DENIED)?;
        let id = member(target)?.id.clone();
        m.member_op(chat, seq_peer::MemberOp::Remove { member_id: id }, now_ms())?;
        // Their terminal and preview views close now, not when the roster change comes around.
        if let Some(views) = m.sessions.views.get_mut(chat) {
            views.remove(&target);
        }
        if let Some(room) = m.sessions.rooms.get_mut(chat) {
            room.cancel(api, |q| q.by == target)?;
            room.grants.remove(&target);
        }
        return Ok(json!(true));
    }
    let machine = m.device_name();
    let connected = m.net.peers();
    let workspace = m
        .sessions
        .shares
        .get(chat)
        .copied()
        .unwrap_or_default()
        .json();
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
    if expired(deadline) {
        return Err(EXPIRED.into());
    }
    let active = || {
        run.as_deref()
            .filter(|id| p["run_id"] == *id)
            .ok_or(EXPIRED)
    };
    match method {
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
            if value == "view" {
                room.cancel(api, |q| q.by == target)?;
            }
            room.grants.insert(target, value.into());
        }
        "session.cancel" if owner == key => {
            let id = p["id"].as_str().ok_or(CLOSED)?;
            if !room.queue.iter().any(|q| q.id == id) {
                return Err(EXPIRED.into());
            }
            room.cancel(api, |q| q.id == id)?;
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
            let id = format!("live-session:{}", new_id().to_hyphenated());
            let client_id = if key == owner {
                id.clone()
            } else {
                p["client_id"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 64)
                    .ok_or(DENIED)?
                    .to_owned()
            };
            let receipts = room.receipts.entry(key).or_default();
            if let Some((_, state)) = receipts.iter().find(|(k, _)| k == &client_id) {
                return if state == "cancelled" {
                    Err(EXPIRED.into())
                } else {
                    Ok(json!(true))
                };
            }
            if room.queue.len() >= 32 {
                return Err("The prompt queue is full.".into());
            }
            let prompt = Prompt {
                mentions: if key == owner {
                    chips.to_vec()
                } else {
                    Vec::new()
                },
                by: key,
                id,
                client_id,
                tid,
                author: member(key)?.name.clone(),
                text: text.into(),
                provider: pick("provider"),
                model: pick("model"),
                effort: pick("effort"),
                permission_mode: pick("permission_mode"),
                project: pick("project"),
            };
            api.store
                .lock()
                .map_err(e)?
                .queue_add_as(tid, text, Some(&prompt.id))
                .map_err(|e| e.message)?;
            if receipts.len() >= 64 {
                if let Some(i) = receipts.iter().position(|(_, v)| v != "queued") {
                    receipts.remove(i);
                }
            }
            receipts.push_back((prompt.client_id.clone(), "queued".into()));
            room.queue.push_back(prompt);
            if room.draining {
                room.wake.notify_one();
            } else {
                room.draining = true;
                let wake = room.wake.clone();
                crate::rt::spawn(consume(Arc::downgrade(api), chat.into(), tid, wake));
            }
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
            let mut result = json!({"shared":true, "host":host, "members":members, "presence":presence,
                "access":grant, "me":key.to_hex(), "run_id":run, "workspace":workspace});
            if grant != "view" {
                result["machine"] = json!(redact_secrets(&machine));
            }
            if owner == key {
                result["queue"] = json!(room
                    .queue
                    .iter()
                    .map(|p| json!({"id":p.id,"text":p.text,"author":p.author}))
                    .collect::<Vec<_>>());
            } else {
                result["receipts"] = json!(room
                    .receipts
                    .get(&key)
                    .into_iter()
                    .flatten()
                    .map(|(k, v)| (k, v))
                    .collect::<HashMap<_, _>>());
            }
            return Ok(result);
        }
        _ => return Err(DENIED.into()),
    }
    Ok(json!(true))
}

fn handle(
    api: &Arc<Api>,
    peers: &Peers,
    chat: &str,
    key: KeyId,
    method: &str,
    p: &Value,
) -> R<Value> {
    if !matches!(method, "session.snapshot" | "session.presence") {
        return peers.with(|m| host_call(api, m, chat, key, method, p, None, &[]));
    }
    let (mut result, owner, history, git) = peers.with_quiet(|m| {
        let result = host_call(api, m, chat, key, method, p, None, &[])?;
        let owner = m.key() == key;
        let room = m.sessions.rooms.get_mut(chat).ok_or(CLOSED)?;
        Ok((
            result,
            owner,
            room.histories.entry(key).or_default().clone(),
            room.git.clone(),
        ))
    })?;
    let live = api.live.get().ok_or(CLOSED)?;
    let can_send = matches!(result["access"].as_str(), Some("control" | "send"));
    let (tid, t, latest, connectors) = {
        let s = api.store.lock().map_err(e)?;
        let tid = s.shared_thread(chat).map_err(e)?.ok_or(CLOSED)?;
        let mut t = s.thread(tid).map_err(e)?.ok_or(CLOSED)?;
        if let Some((agent, _)) = s.last_turn_identity(tid) {
            t.agent = agent;
        }
        let latest = if owner {
            0
        } else {
            s.text_messages(tid, 1)
                .map_err(e)?
                .last()
                .map_or(0, |m| m.id)
        };
        let connectors = if can_send {
            s.connectors()
                .map_err(e)?
                .into_iter()
                .filter(|c| sequence_core::connectors::enabled_for(c, &t.agent, None, 0))
                .map(|c| redact_secrets(&c.name))
                .collect::<Vec<_>>()
        } else {
            vec![]
        };
        (tid, t, latest, connectors)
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
    let host = result["host"].as_str().ok_or(CLOSED)?.to_owned();
    let mut execution = json!({"folder":redact_secrets(label),"provider":t.agent,"billing":host});
    if can_send {
        let mut cache = git.lock().map_err(e)?;
        let path = folder.unwrap_or(Path::new("")).to_string_lossy();
        if cache.as_ref().is_none_or(|(at, _)| *at != path) {
            let name = folder
                .and_then(|d| SystemGit.run(d, &["config", "--get", "user.name"]).ok())
                .filter(|(ok, _)| *ok)
                .map(|(_, n)| redact_secrets(n.trim()))
                .unwrap_or_else(|| "unset".into());
            *cache = Some((path.into_owned(), name));
        }
        execution["git"] = json!(cache.as_ref().map(|(_, name)| name));
        execution["machine"] = result["machine"].take();
        execution["connectors"] = json!(connectors);
    }
    result.as_object_mut().ok_or(CLOSED)?.remove("machine");
    result["execution"] = execution;
    let mut hide = Hide::new(folder, label, Some(&live.home));
    let (paths, ids) = live.account_protection(&t.agent);
    hide.protect_accounts(&paths, &ids);
    let clean = |s: &str| redact_secrets(&hide.scrub(s));
    let approvals = api
        .hub
        .pending_requests()
        .into_iter()
        .filter(|q| {
            result["run_id"] == q.run_id
                && !sequence_core::asks::VENDOR_ASK_TOOLS.contains(&q.tool.as_str())
        })
        .map(|q| json!({"id":q.id,"label":clean(&q.label)}))
        .collect::<Vec<_>>();
    result["approvals"] = json!(approvals);
    let build = || -> R<Vec<Line>> {
        let rows = api
            .store
            .lock()
            .map_err(e)?
            .transcript(tid, 10000)
            .map_err(e)?;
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
            let from_host = row.role == "user" && row.author.is_none();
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
                host: from_host,
                body: row.body,
            });
        }
        for line in &mut lines {
            line.body = clean(&line.body);
        }
        Ok(lines)
    };
    if owner {
        result["messages"] = if method == "session.presence" {
            json!([])
        } else {
            json!(build()?)
        };
    } else {
        result["page"] = history.lock().map_err(e)?.page(&p["page"], latest, || {
            build()?
                .iter()
                .map(|l| Ok((l.id, serde_json::to_string(l).map_err(e)?)))
                .collect()
        })?;
    }
    Ok(result)
}

/// A paused or busy thread is looked at again after 80, 160 and 320 ms, then every 500 ms.
#[derive(Default)]
struct Backoff(u32);
impl Backoff {
    fn next(&mut self) -> Duration {
        let ms = (80 << self.0.min(3)).min(500);
        self.0 = self.0.saturating_add(1);
        Duration::from_millis(ms)
    }
}

/// Waits out the next step, or less when a new prompt arrives, which starts the steps over.
async fn pause(wake: &tokio::sync::Notify, backoff: &mut Backoff) {
    if tokio::time::timeout(backoff.next(), wake.notified())
        .await
        .is_ok()
    {
        *backoff = Backoff::default();
    }
}

async fn consume(
    weak: std::sync::Weak<Api>,
    chat: String,
    tid: i64,
    wake: Arc<tokio::sync::Notify>,
) {
    let mut backoff = Backoff::default();
    loop {
        let Some(api) = weak.upgrade() else { return };
        let Ok(peers) = api.peers() else { return };
        let next = peers.with_quiet(|m| {
            let owner = m.key();
            let room = m.sessions.rooms.get_mut(&chat).ok_or(CLOSED)?;
            let Some(p) = room.queue.front() else {
                room.draining = false;
                return Ok(None);
            };
            if access(room, owner, p.by) == "view" {
                let by = p.by;
                room.cancel(&api, |q| q.by == by)?;
                return Ok(Some(None));
            }
            if api
                .live
                .get()
                .ok_or(CLOSED)?
                .runs
                .lock()
                .map_err(e)?
                .values()
                .any(|t| *t == tid)
            {
                return Ok(Some(None));
            }
            let s = api.store.lock().map_err(e)?;
            let rows = s.queue_list(tid).map_err(|e| e.message)?;
            if !rows.iter().any(|r| r.who.as_ref() == Some(&p.id)) {
                let gone = room.queue.pop_front().ok_or(CLOSED)?;
                room.receipt(&gone, "cancelled");
                return Ok(Some(None));
            }
            if !s.claim_session_prompt(tid, &p.id).map_err(e)? {
                return Ok(Some(None));
            }
            Ok(Some(room.queue.pop_front()))
        });
        let Ok(Some(prompt)) = next else { return };
        let Some(prompt) = prompt else {
            drop(api);
            pause(&wake, &mut backoff).await;
            continue;
        };
        backoff = Backoff::default();
        let result = start(&api, &chat, tid, &prompt).await;
        let _ = peers.with_quiet(|m| {
            if let Some(room) = m.sessions.rooms.get_mut(&chat) {
                room.receipt(&prompt, if result.is_ok() { "sent" } else { "cancelled" });
            }
            Ok(())
        });
        if let Err(why) = result {
            if let Ok(s) = api.store.lock() {
                if s.thread(tid)
                    .ok()
                    .flatten()
                    .is_some_and(|t| ThreadStatus::Queued.is(&t.status))
                {
                    let _ = s.set_status(tid, "failed");
                }
            }
            let _ = api.events.send(
                "thread://event",
                json!({"thread_id":tid,"event":{"type":"error","message":why}}),
            );
        }
    }
}

async fn start(api: &Arc<Api>, chat: &str, tid: i64, prompt: &Prompt) -> R<()> {
    let guest = api.peers()?.with_quiet(|m| {
        m.hosted(chat)
            .and_then(|h| h.roster().person_by_key(&prompt.by))
            .ok_or(CLOSED)?;
        let room = m.sessions.rooms.get(chat).ok_or(CLOSED)?;
        if access(room, m.key(), prompt.by) == "view" {
            return Err(DENIED.into());
        }
        Ok(prompt.by != m.key())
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
    let project = prompt.project.clone().or(t.project);
    let agent = match prompt.provider.clone() {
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
    if let Some(mode) = &prompt.permission_mode {
        crate::v2_bridge::offered_mode(&agent, mode)?;
        api.store
            .lock()
            .map_err(e)?
            .set_thread_permission_mode(tid, &agent, mode)
            .map_err(e)?;
    }
    let model = prompt.model.clone().or_else(|| {
        last.filter(|(provider, _)| *provider == agent)
            .map(|(_, model)| model)
    });
    let turn = crate::turn::Turn {
        thread_id: tid,
        prompt: prompt.text.clone(),
        agent,
        model,
        effort: prompt.effort.clone(),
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
    use sequence_core::store::PromptOrigin;
    let guest_id;
    let source = if guest {
        guest_id = seq_peer::peer_person_id(&prompt.author);
        PromptOrigin::Guest(&guest_id)
    } else {
        PromptOrigin::Composer(&prompt.mentions)
    };
    crate::turn::start_bound_turn(api, turn, emit, Some(end), None, source, None, None, None)
        .await?;
    if guest {
        api.peers()?.with_quiet(|m| {
            if let Some(room) = m.sessions.rooms.get_mut(chat) {
                room.receipt(prompt, "sent");
            }
            Ok(())
        })?;
    }
    let _ = done.await;
    Ok(())
}

const MAX_HISTORY: usize = 8 * 1024 * 1024;
const PAGE: usize = 24576;
const INVALID: &str = "Invalid shared history page.";

#[derive(serde::Serialize)]
struct Line {
    id: i64,
    role: String,
    author: String,
    host: bool,
    body: String,
}

/// The JSON array a guest reads: the lines from `after` on when the host still has that line and they fit,
/// else the newest lines that fit [`MAX_HISTORY`], with how many older ones were left out.
fn window(lines: &[(i64, String)], after: Option<i64>) -> (String, Value) {
    let size = |part: &[(i64, String)]| part.iter().map(|(_, l)| l.len() + 1).sum::<usize>() + 1;
    let join = |part: &[(i64, String)]| {
        let rows = part.iter().map(|(_, l)| l.as_str()).collect::<Vec<_>>();
        format!("[{}]", rows.join(","))
    };
    if let Some(at) = after.and_then(|a| lines.iter().position(|(id, _)| *id == a)) {
        if size(&lines[at..]) <= MAX_HISTORY {
            return (join(&lines[at..]), json!({ "after": after }));
        }
    }
    let (mut total, mut start) = (size(lines), 0);
    while total > MAX_HISTORY && start < lines.len() {
        total -= lines[start].1.len() + 1;
        start += 1;
    }
    (join(&lines[start..]), json!({ "omitted": start }))
}

// A guest finishes the same immutable, scrubbed window even if the next row has already arrived.
#[derive(Default)]
struct History {
    anchor: Option<(i64, Option<i64>)>,
    text: String,
    meta: Value,
}
impl History {
    fn page(
        &mut self,
        p: &Value,
        latest: i64,
        build: impl FnOnce() -> R<Vec<(i64, String)>>,
    ) -> R<Value> {
        let offset = p["offset"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0);
        let after = p["after"].as_i64();
        if offset == 0 {
            if p["known"] == latest {
                return Ok(json!({"unchanged":true}));
            }
            if self.anchor != Some((latest, after)) {
                (self.text, self.meta) = window(&build()?, after);
                self.anchor = Some((latest, after));
            }
        } else if self
            .anchor
            .is_none_or(|(at, base)| p["anchor"].as_i64() != Some(at) || base != after)
        {
            return Err(INVALID.into());
        }
        let tail = self
            .text
            .get(offset..)
            .filter(|t| !t.is_empty())
            .ok_or(INVALID)?;
        let end = tail.floor_char_boundary(PAGE.min(tail.len()));
        let mut page = json!({"anchor":self.anchor.map(|(at, _)| at),"offset":offset,"delta":&tail[..end],"more":end<tail.len()});
        if let (Some(page), Some(meta)) = (page.as_object_mut(), self.meta.as_object()) {
            page.extend(meta.clone());
        }
        Ok(page)
    }
}

#[derive(Default)]
struct Download {
    anchor: Option<i64>,
    text: String,
    known: Option<i64>,
    /// Each line with its length in the JSON array, so trimming to the budget never serializes the whole copy.
    lines: VecDeque<(Value, usize)>,
    omitted: u64,
}
impl Download {
    fn request(&self) -> Value {
        // A prompt line never changes once written; the reply after it may still be growing.
        let after = self
            .known
            .and(self.lines.iter().rev().find(|(l, _)| l["role"] == "user"))
            .map(|(l, _)| l["id"].clone());
        json!({"anchor":self.anchor,"offset":self.text.len(),"known":self.known,"after":after})
    }
    fn messages(&self) -> Value {
        Value::Array(self.lines.iter().map(|(l, _)| l.clone()).collect())
    }
    fn apply(&mut self, result: &Value) -> R<Option<Value>> {
        if result["unchanged"] == true && self.known.is_some() && self.text.is_empty() {
            return Ok(Some(self.messages()));
        }
        let anchor = result["anchor"].as_i64().ok_or(INVALID)?;
        let more = result["more"].as_bool().ok_or(INVALID)?;
        let delta = result["delta"].as_str().ok_or(INVALID)?;
        if self.anchor.is_some_and(|a| a != anchor)
            || result["offset"] != self.text.len()
            || delta.is_empty()
            || delta.len() > PAGE
            || (more && delta.len() < PAGE - 3)
            || self.text.len() + delta.len() > MAX_HISTORY
        {
            return Err(INVALID.into());
        }
        self.anchor = Some(anchor);
        self.text.push_str(delta);
        if more {
            return Ok(None);
        }
        let rows: Vec<Value> = serde_json::from_str(&self.text).map_err(|_| INVALID)?;
        let known = self.anchor.take();
        self.text.clear();
        if let Some(after) = result["after"].as_i64() {
            let at = self.lines.iter().position(|(l, _)| l["id"] == after);
            match at.filter(|_| rows.first().is_some_and(|r| r["id"] == after)) {
                Some(at) => self.lines.truncate(at),
                None => {
                    // Not a continuation of this copy: start over with a whole read.
                    *self = Self::default();
                    return Ok(None);
                }
            }
        } else {
            self.lines.clear();
            self.omitted = result["omitted"].as_u64().unwrap_or(0);
        }
        for row in rows {
            let size = row.to_string().len() + 1;
            self.lines.push_back((row, size));
        }
        let mut total = self.lines.iter().map(|(_, n)| n).sum::<usize>() + 1;
        while total > MAX_HISTORY {
            let Some((_, n)) = self.lines.pop_front() else {
                break;
            };
            total -= n;
            self.omitted += 1;
        }
        self.known = known;
        Ok(Some(self.messages()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: i64, role: &str, body: &str) -> (i64, String) {
        (id, json!({"id":id,"role":role,"body":body}).to_string())
    }

    /// Runs one guest read against `lines` and returns the guest's messages and every page the host sent.
    fn read(
        history: &mut History,
        guest: &mut Download,
        latest: i64,
        lines: &[(i64, String)],
    ) -> (Value, Vec<Value>) {
        let mut sent = vec![];
        for _ in 0..512 {
            let reply = history
                .page(&guest.request(), latest, || Ok(lines.to_vec()))
                .unwrap();
            sent.push(reply.clone());
            if let Some(messages) = guest.apply(&reply).unwrap() {
                return (messages, sent);
            }
        }
        panic!("the read did not finish");
    }

    #[test]
    fn coding_history_finishes_a_growing_window() {
        let s = sequence_core::store::Store::memory_db().unwrap();
        let tid = s.create_thread("Test", "codex", None).unwrap();
        s.add_text_events(tid, &vec!["word ".into(); 10001])
            .unwrap();
        let mut history = History::default();
        let mut guest = Download::default();
        let mut builds = 0;
        for page in 0..5 {
            let args = guest.request();
            let last = s.text_messages(tid, 1).unwrap()[0].id;
            let reply = history.page(&args, last, || {
                builds += 1;
                let rows = s.transcript(tid, 10000).unwrap();
                Ok(vec![(rows[0].id, json!({"id":rows[0].id,"body":rows.iter().map(|r| r.body.as_str()).collect::<String>()}).to_string())])
            }).unwrap();
            s.add_text_events(tid, &["new".into()]).unwrap();
            if let Some(lines) = guest.apply(&reply).unwrap() {
                assert_eq!(lines[0]["id"], 2);
                assert_eq!(lines[0]["body"], "word ".repeat(10000));
                assert_eq!(page, 2);
                assert_eq!(builds, 1);
                return;
            }
        }
        panic!("sync restarted while the window grew");
    }

    #[test]
    fn coding_history_rejects_an_empty_continuation() {
        let mut guest = Download::default();
        assert!(guest
            .apply(&json!({"anchor":3,"offset":0,"delta":"","more":true}))
            .is_err());
    }

    #[test]
    fn coding_history_sends_only_what_follows_the_last_prompt() {
        let mut history = History::default();
        let mut guest = Download::default();
        let mut host = vec![
            line(1, "user", "first prompt"),
            line(2, "agent", "an old reply nobody resends"),
            line(3, "user", "second prompt"),
            line(4, "agent", "Working"),
        ];
        let (first, _) = read(&mut history, &mut guest, 4, &host);
        assert_eq!(first.as_array().unwrap().len(), 4);

        // The reply grows and a new prompt follows it.
        host[3] = line(4, "agent", "Working on it");
        host.push(line(6, "user", "third prompt"));
        let (next, sent) = read(&mut history, &mut guest, 6, &host);
        let text = sent
            .iter()
            .map(|p| p["delta"].as_str().unwrap())
            .collect::<String>();
        assert!(!text.contains("old reply"), "{text}");
        assert_eq!(sent.last().unwrap()["after"], 3);
        let whole = host
            .iter()
            .map(|(_, l)| serde_json::from_str::<Value>(l).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(next, json!(whole));

        // Nothing changed: no rows at all.
        let (same, sent) = read(&mut history, &mut guest, 6, &host);
        assert_eq!(same, json!(whole));
        assert_eq!(sent, vec![json!({"unchanged":true})]);
    }

    #[test]
    fn coding_history_falls_back_to_a_whole_read_when_the_cursor_is_gone() {
        let mut history = History::default();
        let mut guest = Download::default();
        read(
            &mut history,
            &mut guest,
            2,
            &[line(1, "user", "a"), line(2, "agent", "b")],
        );

        // The thread was reset: the guest's last prompt no longer exists on the host.
        let reset = [line(9, "user", "fresh"), line(10, "agent", "start")];
        let (messages, sent) = read(&mut history, &mut guest, 10, &reset);
        assert!(sent.last().unwrap().get("after").is_none());
        assert_eq!(messages.as_array().unwrap().len(), 2);
        assert_eq!(messages[0]["body"], "fresh");

        // A reply naming a cursor this guest never had starts over with a whole read.
        let mut guest = Download::default();
        read(&mut History::default(), &mut guest, 10, &reset);
        let stray = json!({"anchor":11,"offset":0,"delta":json!([{"id":42,"role":"user","body":"x"}]).to_string(),"more":false,"after":42});
        assert_eq!(guest.apply(&stray).unwrap(), None);
        assert_eq!(guest.request()["known"], Value::Null);
        assert_eq!(guest.request()["offset"], 0);
    }

    #[test]
    fn coding_history_over_the_budget_shows_the_newest_window() {
        let body = "x".repeat(1024 * 1024);
        let host = (1..=10)
            .map(|id| {
                line(
                    id,
                    if id % 2 == 1 { "user" } else { "agent" },
                    &format!("{id}{body}"),
                )
            })
            .collect::<Vec<_>>();
        let mut history = History::default();
        let mut guest = Download::default();
        let (messages, sent) = read(&mut history, &mut guest, 10, &host);
        let shown = messages.as_array().unwrap();
        assert!(!shown.is_empty() && shown.len() < 10);
        assert_eq!(shown.last().unwrap()["id"], 10);
        assert_eq!(guest.omitted, 10 - shown.len() as u64);
        assert_eq!(sent.last().unwrap()["omitted"], guest.omitted);
        assert!(messages.to_string().len() <= MAX_HISTORY);
    }

    #[test]
    fn coding_history_keeps_a_growing_guest_copy_under_the_budget() {
        let body = "y".repeat(3 * 1024 * 1024);
        let mut host = vec![
            line(1, "user", "one"),
            line(2, "agent", &body),
            line(3, "user", "two"),
            line(4, "agent", &body),
        ];
        let mut history = History::default();
        let mut guest = Download::default();
        read(&mut history, &mut guest, 4, &host);
        assert_eq!(guest.omitted, 0);
        // What follows the last prompt fits, but the guest's copy with it would not.
        host.push(line(5, "user", "three"));
        host.push(line(6, "agent", &body));
        let (messages, sent) = read(&mut history, &mut guest, 6, &host);
        assert_eq!(sent.last().unwrap()["after"], 3);
        let ids = messages
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_i64().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(ids, [3, 4, 5, 6]);
        assert_eq!(guest.omitted, 2);
        assert!(messages.to_string().len() <= MAX_HISTORY);
    }

    #[test]
    fn control_deadline_counts_from_arrival_on_the_host_clock() {
        let arrived = Instant::now();
        let ttl = |args: Value| expiry(&args, arrived) - arrived;
        assert_eq!(ttl(json!({"ttl_ms":1500})), Duration::from_millis(1500));
        assert_eq!(ttl(json!({})), Duration::from_millis(CONTROL_TTL_MS));
        assert_eq!(
            ttl(json!({"ttl_ms":-5})),
            Duration::from_millis(CONTROL_TTL_MS)
        );
        // A guest can never stretch its window past the signed frame's.
        assert_eq!(
            ttl(json!({"ttl_ms":600_000})),
            Duration::from_millis(seq_peer::host::SESSION_TIMEOUT_MS)
        );
        // Waiting behind the lock past the ttl expires the request.
        let waited = arrived.checked_sub(Duration::from_millis(5000)).unwrap();
        assert!(expired(Some(expiry(&json!({"ttl_ms":4000}), waited))));
        assert!(!expired(Some(expiry(&json!({"ttl_ms":4000}), arrived))));
        assert!(!expired(None));
    }

    #[test]
    fn paused_prompt_backs_off_to_a_cap() {
        let mut b = Backoff::default();
        let steps = (0..6).map(|_| b.next().as_millis()).collect::<Vec<_>>();
        assert_eq!(steps, [80, 160, 320, 500, 500, 500]);
    }

    #[tokio::test(start_paused = true)]
    async fn paused_prompt_wakes_at_once_when_poked() {
        let wake = Arc::new(tokio::sync::Notify::new());
        let mut b = Backoff::default();
        for _ in 0..4 {
            b.next();
        }
        let poke = wake.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            poke.notify_one();
        });
        let start = tokio::time::Instant::now();
        pause(&wake, &mut b).await;
        assert_eq!(start.elapsed(), Duration::from_millis(10));
        assert_eq!(b.next(), Duration::from_millis(80));
    }
}
