//! Two computers as two OS processes: this test binary is spawned again per machine, each with its own
//! `SEQUENCE_DEBUG_PROFILE` (its own peer key in the profile's test-only vault, never the OS store) and its own data
//! dir. A device code links them, the link's chat and a memory note reach both ends, everything through a local
//! relay with direct addresses off, and again after the first process is killed mid-sync. On the machine this runs
//! on the proof is loopback; `scripts/two-computers-check.mjs` drives the same node (`node_process` below) on two
//! real computers.
#![cfg(feature = "peers")]

use seq_peer::codes::RedeemReply;
use seq_peer::id::KeyId;
use seq_peer::iroh::{IrohOptions, Relays};
use seq_peer::stream::{PeerOutcome, PeerOutcomeKind};
use seq_peer::team::TeamRole;
use seq_shell::peers::commands::{now_ms, Peers, PeersApp};
use seq_shell::peers::devices::device_chat_id;
use seq_shell::peers::iroh_net::IrohNet;
use seq_shell::peers::machine::{Machine, NetFactory};
use seq_shell::peers::vault::OsVault;
use seq_shell::peers::{sync, RedeemTicket, Redeemed};
use seq_shell::Events;
use sequence_core::approval::Mode;
use sequence_core::memlayers::{Layer, MemOpts, NoteFilter, Place, Who};
use sequence_core::store::Store;
use sequence_core::sync::Mutex;
use sequence_core::AgentEvent;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn wait(secs: u64, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    false
}

// ------------------------------------------------------------------------------------------------------------
// The node: the same binary runs `node_process` under `SEQ_TWO_PC_NODE`, one per computer.

fn envv(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

/// The endpoint's options from the node's environment: which relays (public, off, or a list), loopback binding,
/// and the two test-only switches `relay_only` and `relay_tls_skip_verify`.
fn node_options() -> IrohOptions {
    let relays = match envv("SEQ_TWO_PC_RELAYS").as_deref() {
        None | Some("off") => Relays::Off,
        Some("public") => Relays::Public,
        Some(list) => Relays::Custom(list.split(',').map(|u| u.trim().to_string()).collect()),
    };
    IrohOptions {
        relays,
        bind: envv("SEQ_TWO_PC_BIND").and_then(|a| a.parse().ok()),
        lan_discovery: false,
        dns_discovery: false,
        redial_min: Duration::from_millis(100),
        redial_max: Duration::from_millis(800),
        relay_only: envv("SEQ_TWO_PC_RELAY_ONLY").is_some(),
        relay_tls_skip_verify: envv("SEQ_TWO_PC_INSECURE_TLS").is_some(),
        ..IrohOptions::default()
    }
}

fn say(v: &Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
}

fn reply(id: u64, r: Result<Value, String>) {
    let mut v = match r {
        Ok(mut v) => {
            v["ok"] = json!(true);
            v
        }
        Err(e) => json!({ "ok": false, "error": e }),
    };
    v["id"] = json!(id);
    say(&v);
}

struct Printer;
impl Events for Printer {
    fn emit(&self, topic: &str, _payload: Value) {
        say(&json!({ "ev": topic }));
    }
}

/// A redeem step in flight: the command's id, the ticket to poll, the raw code (the join phase needs it again) and
/// whether the join itself was already asked for.
type Asking = (u64, RedeemTicket, String, bool);

/// The link's chat on either computer, derived the way the app derives it.
fn link_chat(m: &Machine) -> Option<String> {
    let other = m.device_list().devices.into_iter().find(|d| !d.this)?;
    let k = KeyId::from_hex(&other.key)?;
    Some(device_chat_id(&m.key(), &k))
}

/// The chat a command names (`chat`), else the link's chat.
fn chat_of(m: &Machine, v: &Value) -> Option<String> {
    v["chat"]
        .as_str()
        .map(String::from)
        .or_else(|| link_chat(m))
}

fn handle_cmd(
    peers: &Peers,
    store: &Arc<Mutex<Store>>,
    sync: &Option<sync::SyncHandle>,
    env: &Option<seq_shell::peers::env::EnvHandle>,
    asking: &mut Vec<Asking>,
    id: u64,
    v: &Value,
) {
    let now = now_ms();
    let cmd = v["cmd"].as_str().unwrap_or_default();
    match cmd {
        // A Pilot stored as the app stores one, and read back by id (Pilots between linked computers).
        "pilot_put" => {
            let r = serde_json::from_value(v["pilot"].clone())
                .map_err(|e| e.to_string())
                .and_then(|t| {
                    store
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .put_teammate(&t)
                        .map_err(|e| e.to_string())
                })
                .map(|_| json!({}));
            reply(id, r);
        }
        "pilot" => {
            let r = store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .teammate(v["pilot_id"].as_str().unwrap_or_default())
                .map(|t| json!({ "pilot": t }))
                .map_err(|e| e.to_string());
            reply(id, r);
        }
        // Every Pilot on this computer (loopback floor: zero auto device stand-ins after a link).
        "pilots" => {
            let r = store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .teammates()
                .map(|ts| json!({ "pilots": ts }))
                .map_err(|e| e.to_string());
            reply(id, r);
        }
        // Chat owner sets a member's mode; a guest/member machine must be denied (fail-closed approve).
        "set_mode" => reply(
            id,
            peers.with(|m| {
                let chat = v["chat"].as_str().unwrap_or_default();
                let member = v["member"].as_str().unwrap_or_default();
                let changes = m.set_mode(chat, member, Mode::Auto, now)?;
                Ok(json!({ "changes": changes }))
            }),
        ),
        "key" => reply(id, peers.with(|m| Ok(json!({ "key": m.key().to_hex() })))),
        "status" => reply(id, peers.with(|m| Ok(json!({ "status": m.peers_status() })))),
        "sync" => reply(
            id,
            Ok(json!({
                "passes": sync.as_ref().map(|h| h.passes()),
                "stats": sync.as_ref().map(|h| serde_json::to_value(h.stats()).unwrap_or_default()),
            })),
        ),
        "device_code" => reply(
            id,
            peers.with(|m| {
                Ok(json!({ "code": m.device_code(now)?.code }))
            }),
        ),
        "join" => {
            let code = v["code"].as_str().unwrap_or_default().to_string();
            match peers.with(|m| m.redeem_start(&code, false, now)) {
                Ok(Redeemed::Again(t)) => asking.push((id, t, code, false)),
                Ok(Redeemed::Done(d)) => reply(id, Ok(d)),
                Err(e) => reply(id, Err(e)),
            }
        }
        "devices" => reply(
            id,
            peers.with(|m| {
                Ok(json!({ "list": serde_json::to_value(m.device_list()).map_err(|e| e.to_string())? }))
            }),
        ),
        "approve" => reply(
            id,
            peers
                .with(|m| {
                    let req = m
                        .device_list()
                        .waiting
                        .first()
                        .map(|w| w.request.clone())
                        .ok_or("nothing is waiting here")?;
                    m.approve_join(&req, true, now)
                })
                .map(|_| json!({})),
        ),
        "confirm" => reply(
            id,
            peers
                .with(|m| {
                    let key = m
                        .device_list()
                        .confirm
                        .first()
                        .map(|c| c.request.clone())
                        .ok_or("no pairing waits for a yes here")?;
                    m.confirm_pairing(&key, true, now)
                })
                .map(|_| json!({})),
        ),
        // Two people (two profiles, each its own key and name) add each other as the app's People does: a friend code
        // made here (`peers::invite_friend`), joined there with `join`, and this person's yes (`answer_join`).
        "friend_code" => reply(
            id,
            peers.with(|m| {
                let made = m.create_invite_for("friend", None, false, None, 1, now)?;
                Ok(json!({ "code": made["code"] }))
            }),
        ),
        "joins" => reply(id, peers.with(|m| Ok(json!({ "joins": m.pending_joins() })))),
        "friend_approve" => reply(
            id,
            peers
                .with(|m| {
                    let req = (m.pending_joins().first())
                        .and_then(|j| j["request"].as_str().map(String::from))
                        .ok_or("no friend request waits here")?;
                    m.approve_join_as(&req, true, None, now)
                })
                .map(|_| json!({})),
        ),
        "friends" => reply(id, peers.with(|m| Ok(m.list_friends()))),
        // A chat with the one friend (`peers::start_chat`): hosted here under their name, with them invited.
        "start_chat" => reply(
            id,
            peers.with(|m| {
                let friends = m.list_friends();
                let f = (friends["friends"].as_array().and_then(|f| f.first()))
                    .ok_or("no friend here yet")?
                    .clone();
                let key = f["key"].as_str().unwrap_or_default().to_string();
                let chat = format!("c{now:x}");
                m.host_chat(&chat, f["name"].as_str().unwrap_or("Friend"), None, &[], Mode::Ask, None, now)?;
                m.invite_to_chat_as(&chat, &key, None, now)?;
                Ok(json!({ "chat": chat }))
            }),
        ),
        "invitations" => reply(id, peers.with(|m| Ok(json!({ "list": m.invitations_view() })))),
        // The friend's yes to the invitation (`peers::answer_invitation`, no folder).
        "accept" => reply(
            id,
            peers.with(|m| {
                let list = m.invitations_view();
                let chat = (list.as_array().and_then(|l| l.first()))
                    .and_then(|i| i["chat_id"].as_str().map(String::from))
                    .ok_or("no invitation waits here")?;
                m.accept_invite(&chat, true, None, now)?;
                Ok(json!({ "chat": chat }))
            }),
        ),
        // A workspace shared with the one friend (`Api::ws_share`, `ws_invite`), and that friend's yes (`ws_join`).
        "ws_share" => reply(
            id,
            peers.with(|m| {
                let name = v["name"].as_str().unwrap_or("Studio");
                Ok(json!({ "team": m.ws_share(name, now)? }))
            }),
        ),
        "ws_invite" => reply(
            id,
            peers.with(|m| {
                let friends = m.list_friends();
                let key = friends["friends"][0]["key"].as_str().ok_or("no friend here yet")?;
                let team = v["team"].as_str().unwrap_or_default();
                m.ws_invite(team, key, TeamRole::Member, now)
            }),
        ),
        "ws_invites" => reply(id, peers.with(|m| Ok(m.ws_invites(now)))),
        "ws_join" => reply(
            id,
            peers.with(|m| {
                let got = m.ws_invites(now);
                let pending = (got["received"].as_array())
                    .and_then(|r| r.iter().find(|i| i["state"] == "pending").cloned())
                    .ok_or("no workspace invite waits here")?;
                m.ws_join(pending["id"].as_str().unwrap_or_default(), now)?;
                Ok(json!({ "team": pending["team"] }))
            }),
        ),
        "ws_people" => reply(
            id,
            peers.with(|m| {
                let ws = m.ws_workspaces();
                let w = ws.iter().find(|w| w["team"] == v["team"]);
                let n = w.and_then(|w| w["people"].as_array().map(Vec::len));
                Ok(json!({ "people": n.unwrap_or(0) }))
            }),
        ),
        "people_in" => reply(
            id,
            peers.with(|m| {
                let n = m
                    .members(v["chat"].as_str().unwrap_or_default())?
                    .iter()
                    .filter(|p| p["kind"] == "person")
                    .count();
                Ok(json!({ "people": n }))
            }),
        ),
        "chat" => reply(
            id,
            peers.with(|m| Ok(json!({ "chat": link_chat(m) }))),
        ),
        // `say` and `heard` use the chat named by `chat`, else the link's chat.
        "say" => reply(
            id,
            peers
                .with(|m| {
                    let chat = chat_of(m, v).ok_or("no computer is linked")?;
                    m.send(&chat, v["text"].as_str().unwrap_or_default(), &[], None, now)
                })
                .map(|_| json!({})),
        ),
        "heard" => reply(
            id,
            peers
                .with(|m| {
                    let chat = chat_of(m, v).ok_or("no computer is linked")?;
                    let want = v["text"].as_str().unwrap_or_default();
                    let hit = m
                        .messages(&chat, 50)?
                        .iter()
                        .any(|r| r.to_string().contains(want));
                    Ok(hit)
                })
                .map(|hit| json!({ "heard": hit })),
        ),
        "remember" => {
            let text = v["text"].as_str().unwrap_or_default().to_string();
            let r = store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .mem_remember(
                    &Who::Person("me".into()),
                    &Place::default(),
                    Layer::Person,
                    &text,
                    &MemOpts::default(),
                )
                .map(|e| json!({ "uid": e.uid }));
            reply(id, r);
        }
        "has_mem" => {
            let r = store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .mem_by_uid(v["uid"].as_str().unwrap_or_default())
                .map(|e| json!({ "has": e.is_some() }));
            reply(id, r);
        }
        "has_text" => {
            let want = v["text"].as_str().unwrap_or_default().to_string();
            let r = store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .mem_notes(
                    "me",
                    &NoteFilter {
                        limit: Some(500),
                        ..NoteFilter::default()
                    },
                )
                .map(|ns| {
                    json!({ "has": ns.iter().any(|n| serde_json::to_string(n).unwrap_or_default().contains(&want)) })
                });
            reply(id, r);
        }
        // A shared doc edit (#1677): merged into this computer's store, then sent on the link's chat, as the app does.
        "doc_edit" => {
            let uid = v["uid"].as_str().unwrap_or_default().to_string();
            let (at, del) = (v["at"].as_u64().unwrap_or(0) as u32, v["delete"].as_u64().unwrap_or(0) as u32);
            let ins = v["insert"].as_str().unwrap_or_default().to_string();
            let r = peers.with(|m| {
                let chat = link_chat(m).ok_or("no computer is linked")?;
                let update = {
                    let s = store.lock().unwrap_or_else(|e| e.into_inner());
                    seq_shell::docs::edit(&s, &uid, &chat, "Plan", at, del, &ins, now)?
                };
                m.doc_update(&chat, &uid, "Plan", &update, now).map(|_| json!({}))
            });
            reply(id, r);
        }
        "doc_text" => {
            let r = store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .doc(v["uid"].as_str().unwrap_or_default())
                .map(|d| json!({ "text": d.map(|d| d.text) }))
                .map_err(|e| e.to_string());
            reply(id, r);
        }
        // The person's thread here, pinned to the linked computer, asks it (`commands::ask_device`): a side thread
        // under it, the prompt into the link's chat.
        "ask" => {
            let text = v["text"].as_str().unwrap_or_default().to_string();
            let r = peers.with(|m| {
                let other = (m.device_list().devices.into_iter())
                    .find(|d| !d.this)
                    .ok_or("no computer is linked")?;
                let (parent, side, task) = {
                    let s = store.lock().unwrap_or_else(|e| e.into_inner());
                    let parent = s.create_thread("Pinned", AGENT, None).map_err(|e| e.to_string())?;
                    let (side, task) = s
                        .create_remote_task("Ask", AGENT, parent, None, &text, "")
                        .map_err(|e| e.to_string())?;
                    (parent, side, task)
                };
                m.device_ask(&other.key, AGENT, &text, Mode::Ask, Some((side, task)), None, now)?;
                Ok(json!({ "thread": parent }))
            });
            reply(id, r);
        }
        // The person types into the thread the linked computer's ask ran in here: their own turn there, which the app
        // taps into the chat it belongs to (`turn.rs`, `commands::share_tap`), answered by the fake agent.
        "type" => {
            let text = v["text"].as_str().unwrap_or_default().to_string();
            let r = peers.with(|m| {
                let chat = link_chat(m).ok_or("no computer is linked")?;
                let thread = m.thread_for(&chat, AGENT)?.ok_or("no ask ran here yet")?;
                let to = m.tap_chat(thread).ok_or("this thread's turn reaches no chat")?;
                let run = m
                    .own_run_started(&to, AGENT, &format!("typed-{id}"), &text, now)
                    .ok_or("the chat cannot carry the turn")?;
                answer(m, &to, &run, &format!("done: {text}"));
                Ok(json!({ "run": run }))
            });
            reply(id, r);
        }
        "thread_text" => {
            let r = store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .messages(v["thread"].as_i64().unwrap_or_default(), 0, 100)
                .map(|ms| json!({ "rows": ms.iter().map(|m| json!([m.role, m.body])).collect::<Vec<_>>() }))
                .map_err(|e| e.to_string());
            reply(id, r);
        }
        // A thread of this computer's, for the other computer to list; with `text`, a first message in it and the uid
        // that message was written under.
        "make_thread" => {
            let title = v["title"].as_str().unwrap_or("two-computers check");
            let s = store.lock().unwrap_or_else(|e| e.into_inner());
            let r = s.create_thread(title, AGENT, None).and_then(|t| {
                let Some(text) = v["text"].as_str() else {
                    return Ok(json!({ "thread": t }));
                };
                let msg = s.add_message(t, "user", "text", text)?;
                Ok(json!({ "thread": t, "uid": s.message_uid(msg)? }))
            });
            reply(id, r.map_err(|e| e.to_string()));
        }
        // This computer's copy of the other's thread titled `title`: its owner's key and its messages' uids.
        "copy_of" => {
            let title = v["title"].as_str().unwrap_or_default();
            let s = store.lock().unwrap_or_else(|e| e.into_inner());
            let copy = s.threads().map_err(|e| e.to_string()).and_then(|ts| {
                for t in ts.into_iter().filter(|t| t.title == title) {
                    if let Some(owner) = s.thread_owner(t.id)? {
                        let uids = (s.messages(t.id, 0, 100).map_err(|e| e.to_string())?.iter())
                            .map(|m| s.message_uid(m.id).map_err(|e| e.to_string()))
                            .collect::<Result<Vec<_>, _>>()?;
                        return Ok(json!({ "key": owner.key, "uids": uids }));
                    }
                }
                Ok(json!({ "key": null, "uids": [] }))
            });
            reply(id, copy);
        }
        // Ask the linked computer one env command (`method`, `args`); answered from its own thread, so the loop pumps on.
        "env" => {
            let other = peers
                .with(|m| Ok(m.device_list().devices.into_iter().find(|d| !d.this)))
                .ok()
                .flatten()
                .and_then(|d| KeyId::from_hex(&d.key));
            let (Some(env), Some(other)) = (env.clone(), other) else {
                return reply(id, Err("no linked computer or no env channel yet".into()));
            };
            let method = v["method"].as_str().unwrap_or_default().to_string();
            let args = v.get("args").cloned().unwrap_or_else(|| json!({}));
            std::thread::spawn(move || {
                let r = env.call(other, &method, args, seq_peer::env::TIMEOUT);
                reply(id, r.map(|value| json!({ "value": value })).map_err(|e| e.message));
            });
        }
        "quit" => {
            let _ = peers.with(|m| {
                m.shutdown();
                Ok(())
            });
            std::process::exit(0);
        }
        _ => reply(id, Err(format!("not a command: {cmd}"))),
    }
}

/// The agent every node offers in a link's chat.
const AGENT: &str = "claude";

/// The fake agent's whole run: `text`, then a clean finish.
fn answer(m: &mut Machine, chat: &str, run: &str, text: &str) {
    let now = now_ms();
    m.run_event(
        chat,
        run,
        AgentEvent::Text {
            delta: text.into(),
            phase: None,
        },
        now,
    );
    m.run_event(
        chat,
        run,
        AgentEvent::Done {
            summary: String::new(),
        },
        now,
    );
    m.set_run_outcome(
        chat,
        run,
        PeerOutcome {
            kind: PeerOutcomeKind::Finished,
            reason: None,
        },
    );
    m.run_event(
        chat,
        run,
        AgentEvent::Exit {
            code: Some(0),
            duration_ms: 1,
            stderr_tail: String::new(),
            termination: None,
        },
        now,
    );
}

/// A redeem step's answer came (or failed): finish it, then chain the join itself after a good preview.
fn redeem_done(
    peers: &Peers,
    asking: &mut Vec<Asking>,
    id: u64,
    t: RedeemTicket,
    r: Result<RedeemReply, String>,
    raw: String,
    join: bool,
) {
    match peers.with(|m| m.redeem_finish(t, r, now_ms())) {
        Err(e) => reply(id, Err(e)),
        Ok(Redeemed::Again(t2)) => asking.push((id, t2, raw, join)),
        Ok(Redeemed::Done(d)) => {
            if join {
                reply(id, Ok(json!({ "result": d })));
            } else if d["offer"].is_object() {
                match peers.with(|m| m.redeem_start(&raw, true, now_ms())) {
                    Ok(Redeemed::Again(t2)) => asking.push((id, t2, raw, true)),
                    Ok(Redeemed::Done(d2)) => reply(id, Ok(json!({ "result": d2 }))),
                    Err(e) => reply(id, Err(e)),
                }
            } else {
                reply(id, Err(format!("the code was refused: {d}")));
            }
        }
    }
}

fn node_main() -> ! {
    let name = envv("SEQ_TWO_PC_NODE").expect("SEQ_TWO_PC_NODE names this computer");
    let dir = PathBuf::from(
        envv("SEQUENCE_DEBUG_PROFILE").expect("SEQUENCE_DEBUG_PROFILE is the profile dir"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let o = node_options();
    let factory: NetFactory = Box::new(move |id, _| {
        Ok(Box::new(IrohNet::with_options(id, o.clone())?) as Box<dyn seq_shell::peers::net::Net>)
    });
    // `SEQ_TWO_PC_PERSON` names the person; two people (friends) are two profiles with two names.
    let person = envv("SEQ_TWO_PC_PERSON").unwrap_or_else(|| "Rae".into());
    let mut m = Machine::open(&dir, &OsVault, &person, factory, now_ms()).unwrap();
    // As the app starts it (`commands::start_with`): it runs asks, and a link's chat offers its agent.
    m.set_runner(true);
    m.set_device_agents(vec![(AGENT.into(), "Claude Code".into(), AGENT.into())]);
    m.set_device_name(&name);
    m.acknowledge(now_ms()).unwrap();
    // The link's chats run in this computer's work folder; `SEQ_TWO_PC_NO_FOLDER` starts with none, as a new install does.
    if envv("SEQ_TWO_PC_NO_FOLDER").is_none() {
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        m.choose_device_folder(work, now_ms()).unwrap();
    }
    let peers: Peers = Arc::new(PeersApp::on(m));
    // Network frames wake the same loop the commands wake, as the app's pump does.
    if let Ok(Some(w)) = peers.with(|m| Ok(m.transport_wake())) {
        let app = peers.wake();
        std::thread::spawn(move || {
            let mut seen = w.generation();
            app.notify();
            loop {
                w.wait(seen, None);
                seen = w.generation();
                app.notify();
            }
        });
    }
    let store = Arc::new(Mutex::new(Store::open(dir.join("sequence.db")).unwrap()));
    let sync = sync::spawn(store.clone(), Arc::new(Printer), peers.clone());
    // The person's other computer sees this one's threads and folders (peers/env.rs): its home with one project in it.
    let home = dir.join("home");
    let project = home.join("shared-project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("README.md"), "two-computers check\n").unwrap();
    let env = seq_shell::peers::env::spawn(
        store.clone(),
        peers.clone(),
        Box::new(move |_: &Store| {
            sequence_core::envapi::Roots::new(Some(&home), std::slice::from_ref(&project), &[])
        }),
    );
    say(&json!({ "ev": "ready" }));
    let (tx, rx) = mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                let _ = tx.send(v);
            }
        }
    });
    let mut asking: Vec<Asking> = vec![];
    loop {
        let wake = peers.wake();
        let seen = wake.generation();
        while let Ok(v) = rx.try_recv() {
            let id = v["id"].as_u64().unwrap_or(0);
            handle_cmd(&peers, &store, &sync, &env, &mut asking, id, &v);
        }
        let mut i = 0;
        while i < asking.len() {
            if let Some(r) = asking[i].1.poll() {
                let (id, t, raw, join) = asking.remove(i);
                redeem_done(&peers, &mut asking, id, t, r, raw, join);
            } else {
                i += 1;
            }
        }
        let _ = peers.with(|m| {
            let r = m.pump(now_ms());
            for run in m.take_runs() {
                // The app's runner (`commands::start_run`): the ask runs in the chat agent's own thread here, made
                // once; the fake agent answers it.
                let thread = match m.thread_for(&run.chat_id, &run.prompt.agent)? {
                    Some(t) => t,
                    None => {
                        let s = store.lock().unwrap_or_else(|e| e.into_inner());
                        let t = s
                            .create_thread_as(
                                "Link (peer chat)",
                                &run.provider,
                                None,
                                "member",
                                None,
                            )
                            .map_err(|e| e.to_string())?;
                        m.set_thread_for(&run.chat_id, &run.prompt.agent, t)?;
                        t
                    }
                };
                say(&json!({ "ev": "ran", "thread": thread, "text": run.prompt.text }));
                answer(
                    m,
                    &run.chat_id,
                    &run.run,
                    &format!("done: {}", run.prompt.text),
                );
            }
            for (t, v) in m.take_events() {
                if t == "peers://device_line" {
                    // The app's pump keeps a linked computer's own turn in the thread that asked (commands.rs).
                    let s = store.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = seq_shell::peers::commands::keep_device_line(&s, &v);
                }
                if t == "peer://doc_update" {
                    // The app's pump merges a doc edit the host ordered (commands.rs); the node does the same.
                    use base64::Engine;
                    let update = base64::engine::general_purpose::STANDARD
                        .decode(v["update"].as_str().unwrap_or_default())
                        .unwrap_or_default();
                    let s = store.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = seq_shell::docs::apply(
                        &s,
                        v["uid"].as_str().unwrap_or_default(),
                        v["chat_id"].as_str().unwrap_or_default(),
                        v["title"].as_str().unwrap_or_default(),
                        &update,
                        now_ms(),
                    );
                }
                say(&json!({ "ev": t, "value": v }));
            }
            r
        });
        wake.wait(seen, Some(Duration::from_millis(150)));
    }
}

#[test]
fn node_process() {
    // A run of this binary under SEQ_TWO_PC_NODE is one computer; in the suite it does nothing.
    if envv("SEQ_TWO_PC_NODE").is_none() {
        return;
    }
    node_main();
}

/// The one-paste setup: the laptop makes a code (Devices, Link a server), the server runs `seq-node --join <code>
/// --until-linked` (what install-node.sh runs), the laptop's person says yes, the server's person compares the
/// pairing number and types yes, and the server exits linked; the laptop lists it.
#[test]
fn a_server_joins_with_the_laptops_code_and_stops_once_linked() {
    let _one = serial();
    let dir = root("seqnode-join");
    let (sdir, work) = (dir.join("server"), dir.join("server-work"));
    std::fs::create_dir_all(&sdir).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let (relay, _keep) = relay();
    let env = relay_env(&relay);
    let laptop = Proc::spawn("Laptop", &dir.join("laptop"), &refs(&env));
    assert!(
        wait(60, || laptop.cmd(json!({ "cmd": "status" }))["status"]
            ["relay_list"]
            .as_array()
            .is_some_and(|l| l.iter().any(|r| r["state"] == "connected"))),
        "the laptop never reached the relay:\n{}",
        laptop.tail()
    );
    let code = laptop.json(json!({ "cmd": "device_code" }))["code"]
        .as_str()
        .unwrap()
        .to_string();
    let args = [
        "--work",
        work.to_str().unwrap(),
        "--name",
        "build-box",
        "--relays",
        &relay,
        "--join",
        &code,
        "--until-linked",
        "--accept-notice",
    ];
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["server_process", "--exact", "server_process", "--nocapture"])
        .env("SEQ_TWO_PC_SERVER", args.join("\n"))
        .env("SEQUENCE_DEBUG_PROFILE", &sdir)
        .env("SEQUENCE_DATA", sdir.join("data"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    sequence_core::process::hide_console(&mut c);
    let mut server = c.spawn().unwrap();
    let mut said = server.stdin.take().unwrap();
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    {
        let (out, lines) = (BufReader::new(server.stdout.take().unwrap()), lines.clone());
        std::thread::spawn(move || {
            for l in out.lines().map_while(Result::ok) {
                lines.lock().unwrap().push(l);
            }
        });
    }
    let shown = |want: &str| lines.lock().unwrap().iter().any(|l| l.contains(want));
    assert!(
        wait(60, || shown("Asked to link")),
        "the server did not join: {:?}",
        lines.lock().unwrap()
    );
    assert!(
        !shown("sequence://join/"),
        "a server that joined shows no code of its own"
    );
    assert!(
        wait(60, || laptop
            .cmd(json!({ "cmd": "approve" }))
            .get("error")
            .is_none()),
        "the join never reached the laptop:\n{}",
        laptop.tail()
    );
    assert!(
        wait(150, || shown("said yes to linking this computer")),
        "the server was never asked for its yes: {:?}",
        lines.lock().unwrap()
    );
    writeln!(said, "yes").unwrap();
    said.flush().unwrap();
    assert!(
        wait(60, || shown("Linked.")),
        "not linked: {:?}",
        lines.lock().unwrap()
    );
    assert!(
        wait(60, || laptop.cmd(json!({ "cmd": "devices" }))["list"]
            ["devices"]
            .as_array()
            .is_some_and(|d| d.iter().any(|x| x["name"] == "build-box"))),
        "the laptop does not list it:\n{}",
        laptop.tail()
    );
    // `--until-linked` ends on its own, and says Linked once.
    let end = Instant::now();
    let done = loop {
        match server.try_wait().unwrap() {
            Some(s) => break Some(s),
            None if end.elapsed() > Duration::from_secs(30) => break None,
            None => std::thread::sleep(Duration::from_millis(200)),
        }
    };
    let _ = server.kill();
    assert!(
        done.is_some_and(|s| s.success()),
        "the server did not stop linked: {done:?}"
    );
    let said = lines
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.trim() == "Linked.")
        .count();
    assert_eq!(said, 1, "{:?}", lines.lock().unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A run of this binary under SEQ_TWO_PC_SERVER is a `seq-node` server (its arguments one per line) that trusts the
/// local relay's self-signed certificate; in the suite it does nothing.
#[test]
fn server_process() {
    let Some(args) = envv("SEQ_TWO_PC_SERVER") else {
        return;
    };
    let args: Vec<String> = args.lines().map(String::from).collect();
    let r = seq_shell::node::run(&args, |o| o.relay_tls_skip_verify = true);
    // `--until-linked` ends on its own once linked; anything else ending is a failure.
    assert!(
        r.is_ok() && args.iter().any(|a| a == "--until-linked"),
        "seq-node stopped: {r:?}"
    );
}

// ------------------------------------------------------------------------------------------------------------
// The parent: one child process per computer, JSON lines on its stdin/stdout.

struct Proc {
    name: String,
    child: Child,
    stdin: Mutex<std::process::ChildStdin>,
    answers: Arc<Mutex<HashMap<u64, mpsc::Sender<Value>>>>,
    transcript: Arc<Mutex<Vec<String>>>,
    next: AtomicU64,
}

impl Proc {
    fn spawn(name: &str, dir: &Path, env: &[(&str, &str)]) -> Proc {
        std::fs::create_dir_all(dir).unwrap();
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args(["node_process", "--exact", "node_process", "--nocapture"])
            .env("SEQ_TWO_PC_NODE", name)
            .env("SEQUENCE_DEBUG_PROFILE", dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        for (k, v) in env {
            c.env(k, v);
        }
        sequence_core::process::hide_console(&mut c);
        let mut child = c.spawn().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let stdin = child.stdin.take().unwrap();
        let answers: Arc<Mutex<HashMap<u64, mpsc::Sender<Value>>>> = Arc::default();
        let transcript: Arc<Mutex<Vec<String>>> = Arc::default();
        {
            let (answers, transcript, name) =
                (answers.clone(), transcript.clone(), name.to_string());
            std::thread::spawn(move || {
                for line in stdout.lines() {
                    let Ok(line) = line else { break };
                    transcript.lock().unwrap().push(line.clone());
                    if !line.starts_with('{') {
                        continue;
                    }
                    let Ok(v) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    if v["ev"].is_string() {
                        continue;
                    }
                    if let Some(id) = v["id"].as_u64() {
                        if let Some(tx) = answers.lock().unwrap().remove(&id) {
                            let _ = tx.send(v);
                        }
                    }
                }
                eprintln!("{name}: stdout closed");
            });
        }
        Proc {
            name: name.into(),
            child,
            stdin: Mutex::new(stdin),
            answers,
            transcript,
            next: AtomicU64::new(1),
        }
    }

    fn tail(&self) -> String {
        let t = self.transcript.lock().unwrap();
        t.iter()
            .rev()
            .take(25)
            .rev()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Whether the node said event `ev` yet.
    fn saw(&self, ev: &str) -> bool {
        let want = format!("\"ev\":\"{ev}\"");
        self.transcript
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.contains(&want))
    }

    fn cmd(&self, mut v: Value) -> Value {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        self.answers.lock().unwrap().insert(id, tx);
        v["id"] = json!(id);
        let mut stdin = self.stdin.lock().unwrap();
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
        drop(stdin);
        match rx.recv_timeout(Duration::from_secs(90)) {
            Ok(v) => v,
            Err(_) => panic!(
                "{}: no answer to {v}; transcript:\n{}",
                self.name,
                self.tail()
            ),
        }
    }

    fn json(&self, v: Value) -> Value {
        let v = self.cmd(v);
        assert_eq!(v["ok"], true, "{}: {v}", self.name);
        v
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        self.kill();
    }
}

// ------------------------------------------------------------------------------------------------------------
// A local relay both processes meet on (iroh's own test relay, self-signed; the node skips relay TLS checks).

fn relay() -> (String, Box<dyn std::any::Any>) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (_map, url, server) = rt.block_on(::iroh::test_utils::run_relay_server()).unwrap();
    (url.to_string(), Box::new((server, rt)))
}

fn relay_env(url: &str) -> Vec<(String, String)> {
    [
        ("SEQ_TWO_PC_RELAYS", url),
        ("SEQ_TWO_PC_INSECURE_TLS", "1"),
        ("SEQ_TWO_PC_RELAY_ONLY", "1"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

fn root(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seq-two-pc-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// One real-network check at a time: a relay and two pumping processes each starve the others under parallel load.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    // Nextest runs each case in its own process, outside the reach of the libtest mutex.
    if envv("NEXTEST_RUN_ID").is_some() {
        assert_eq!(
            envv("NEXTEST_TEST_GROUP_SLOT").as_deref(),
            Some("0"),
            "relay tests must share a single nextest group slot"
        );
    }
    static S: Mutex<()> = Mutex::new(());
    S.lock().unwrap_or_else(|e| e.into_inner())
}

/// Both processes are up and listening on the relay (a code's rendezvous needs the maker's relay hint).
fn ready(p: &Proc) {
    assert!(
        wait(30, || p.cmd(json!({ "cmd": "status" }))["status"]["link"]
            == "online"
            && p.cmd(json!({ "cmd": "status" }))["status"]["relay"]
                .is_string()),
        "{} never came up on the relay:\n{}",
        p.name,
        p.tail()
    );
    // The relay list names the one relay the test listed, the one this computer listens on, as connected.
    let listed = |st: &Value| {
        let l = &st["relay_list"];
        l.as_array().is_some_and(|l| l.len() == 1)
            && json!([l[0]["url"], l[0]["state"]]) == json!([st["relay"], "connected"])
    };
    assert!(
        wait(10, || listed(&p.cmd(json!({ "cmd": "status" }))["status"])),
        "{}: {}",
        p.name,
        p.cmd(json!({ "cmd": "status" }))["status"]["relay_list"]
    );
}

/// A device code from `a`, joined by `b`, approved on `a`, confirmed on `b`: both linked.
fn link(a: &Proc, b: &Proc) {
    let code = a.json(json!({ "cmd": "device_code" }))["code"]
        .as_str()
        .unwrap()
        .to_string();
    let joined = b.json(json!({ "cmd": "join", "code": code }));
    assert!(
        joined["result"]["reply"] == "pending",
        "{}: the join did not wait for the always-on side's yes: {joined}",
        b.name
    );
    assert!(
        wait(30, || a.cmd(json!({ "cmd": "devices" }))["list"]["waiting"]
            .as_array()
            .is_some_and(|w| !w.is_empty())),
        "{}: the join request never arrived:\n{}",
        a.name,
        a.tail()
    );
    a.json(json!({ "cmd": "approve" }));
    // The asker's own yes, then both are linked. The yes reaches it on the join's 30 s re-ask only (a redeem by hand
    // answers "someone else"), so this covers a few cycles of the re-ask and the relay's dial.
    assert!(
        wait(150, || b.cmd(json!({ "cmd": "devices" }))["list"]
            ["confirm"]
            .as_array()
            .is_some_and(|c| !c.is_empty())),
        "{}: the always-on side's yes never arrived:\n{}\nmaker:\n{}",
        b.name,
        b.tail(),
        a.tail()
    );
    b.json(json!({ "cmd": "confirm" }));
    for p in [a, b] {
        assert!(
            wait(60, || p.cmd(json!({ "cmd": "devices" }))["list"]["devices"]
                .as_array()
                .is_some_and(|d| d.len() == 2)),
            "{}: not linked:\n{}",
            p.name,
            p.tail()
        );
    }
}

/// The link's chat carries a message each way.
fn chat_both_ways(a: &Proc, b: &Proc) {
    for (from, to, text) in [
        (a, b, "hello from the always-on side"),
        (b, a, "hello back from the laptop"),
    ] {
        from.json(json!({ "cmd": "say", "text": text }));
        assert!(
            wait(60, || to.cmd(json!({ "cmd": "heard", "text": text }))
                ["heard"]
                == true),
            "{} never heard {:?} from {}:\n{}",
            to.name,
            text,
            from.name,
            to.tail()
        );
    }
}

/// The sync engine's own numbers: passes made, frames each way, errors.
fn sync_of(p: &Proc) -> Value {
    p.cmd(json!({ "cmd": "sync" }))
}

/// A memory note on either side lands on the other.
fn memory_both_ways(a: &Proc, b: &Proc) {
    for (from, to, text) in [
        (a, b, "the spare key is in the shed"),
        (b, a, "the water meter is behind the sink"),
    ] {
        let uid = from.json(json!({ "cmd": "remember", "text": text }))["uid"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            wait(90, || to.cmd(json!({ "cmd": "has_mem", "uid": uid }))
                ["has"]
                == true),
            "{} never got {:?} from {}:\nto sync: {}\nfrom sync: {}\n{}",
            to.name,
            text,
            from.name,
            sync_of(to),
            sync_of(from),
            to.tail()
        );
    }
}

/// Each computer sees the thread the other makes, and the other's shared folders, over the sealed env channel.
fn env_both_ways(a: &Proc, b: &Proc) {
    for (from, to) in [(a, b), (b, a)] {
        let title = format!("a thread on {}", from.name);
        from.json(json!({ "cmd": "make_thread", "title": title }));
        let listed = |p: &Proc| {
            let v = p.cmd(json!({ "cmd": "env", "method": "threads_list" }));
            (v["value"]["threads"].as_array())
                .is_some_and(|t| t.iter().any(|x| x["title"] == title.as_str()))
        };
        assert!(
            wait(60, || listed(to)),
            "{} never saw {title:?}:\n{}",
            to.name,
            to.tail()
        );
        let roots = to.json(json!({ "cmd": "env", "method": "dir_list" }));
        assert_eq!(roots["value"]["entries"][0]["name"], "home", "{roots}");
    }
}

/// A thread made on either computer reaches the other as a copy that names its owner by key, and its message keeps the
/// uid it was written under there.
fn copies_both_ways(a: &Proc, b: &Proc) {
    for (from, to) in [(a, b), (b, a)] {
        let title = format!("a copy from {}", from.name);
        let made = from.json(
            json!({ "cmd": "make_thread", "title": title, "text": "one uid on both computers" }),
        );
        let uid = made["uid"].clone();
        assert!(uid.is_string(), "{made}");
        let key = from.json(json!({ "cmd": "key" }))["key"].clone();
        assert!(
            wait(90, || {
                let copy = to.cmd(json!({ "cmd": "copy_of", "title": title }));
                copy["key"] == key && copy["uids"].as_array().is_some_and(|u| u.contains(&uid))
            }),
            "{} never held {title:?} as {}'s, with its message's uid: {}\n{}",
            to.name,
            from.name,
            to.cmd(json!({ "cmd": "copy_of", "title": title })),
            to.tail()
        );
    }
}

/// A shared doc edited on both computers, one after the other and then at the same moment, reads the same on both.
fn doc_both_ways(a: &Proc, b: &Proc) {
    let text = |p: &Proc| p.cmd(json!({ "cmd": "doc_text", "uid": "doc-net" }))["text"].clone();
    a.json(json!({ "cmd": "doc_edit", "uid": "doc-net", "at": 0, "insert": "plan" }));
    assert!(
        wait(60, || text(b) == "plan"),
        "{} never got the doc:\n{}",
        b.name,
        b.tail()
    );
    b.json(json!({ "cmd": "doc_edit", "uid": "doc-net", "at": 4, "insert": " v2" }));
    assert!(
        wait(60, || text(a) == "plan v2"),
        "{} never got the edit:\n{}",
        a.name,
        a.tail()
    );
    // Both type at the start at once: each keeps the other's text, and both end the same.
    a.json(json!({ "cmd": "doc_edit", "uid": "doc-net", "at": 0, "insert": "A:" }));
    b.json(json!({ "cmd": "doc_edit", "uid": "doc-net", "at": 0, "insert": "B:" }));
    assert!(
        wait(60, || {
            let (x, y) = (text(a), text(b));
            x == y
                && x.as_str()
                    .is_some_and(|t| t.contains("A:") && t.contains("B:") && t.ends_with("plan v2"))
        }),
        "the doc did not converge: {} has {}, {} has {}",
        a.name,
        text(a),
        b.name,
        text(b)
    );
}

/// Every connected path to the linked computer goes through the relay the test listed: none direct.
fn only_relay(p: &Proc) {
    assert!(
        wait(60, || {
            let peers = p.cmd(json!({ "cmd": "status" }))["status"]["peers"].clone();
            peers.as_array().is_some_and(|v| {
                !v.is_empty()
                    && v.iter()
                        .all(|x| x["direct"] == false && x["rung"] == "own_relay")
            })
        }),
        "{}: a path other than the listed relay is in use:\n{}",
        p.name,
        p.tail()
    );
}

#[test]
fn two_processes_link_and_sync_both_ways() {
    let _one = serial();
    let (relay, _keep) = relay();
    let env = relay_env(&relay);
    let dir = root("link");
    let (home, laptop) = (
        Proc::spawn("Home", &dir.join("home"), &refs(&env)),
        Proc::spawn("Laptop", &dir.join("laptop"), &refs(&env)),
    );
    ready(&home);
    ready(&laptop);
    link(&home, &laptop);
    only_relay(&home);
    only_relay(&laptop);
    chat_both_ways(&home, &laptop);
    memory_both_ways(&home, &laptop);
    env_both_ways(&home, &laptop);
    copies_both_ways(&home, &laptop);
    doc_both_ways(&home, &laptop);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two people, not one person's two computers: each process is its own profile with its own name and key. A friend
/// code made by one is joined by the other and said yes to, both list each other as a friend, and a chat started with
/// the friend carries a message each way, relay only. `scripts/two-friends-check.mjs` drives the same commands on two
/// real computers.
#[test]
fn two_people_add_each_other_by_friend_code_and_chat() {
    let _one = serial();
    let (relay, _keep) = relay();
    let env = relay_env(&relay);
    let dir = root("friends");
    let person = |name: &str| {
        let mut e = env.clone();
        e.push(("SEQ_TWO_PC_PERSON".into(), name.into()));
        e
    };
    let (rae, sam) = (person("Rae"), person("Sam"));
    let (a, b) = (
        Proc::spawn("Rae-mac", &dir.join("rae"), &refs(&rae)),
        Proc::spawn("Sam-pc", &dir.join("sam"), &refs(&sam)),
    );
    ready(&a);
    ready(&b);
    let code = a.json(json!({ "cmd": "friend_code" }))["code"]
        .as_str()
        .unwrap()
        .to_string();
    let joined = b.json(json!({ "cmd": "join", "code": code }));
    assert_eq!(joined["result"]["reply"], "pending", "{joined}");
    assert!(
        wait(30, || a.cmd(json!({ "cmd": "joins" }))["joins"]
            .as_array()
            .is_some_and(|j| !j.is_empty())),
        "the friend request never arrived:\n{}",
        a.tail()
    );
    a.json(json!({ "cmd": "friend_approve" }));
    let friend_of = |p: &Proc| p.cmd(json!({ "cmd": "friends" }))["friends"].clone();
    for (p, other) in [(&a, "Sam"), (&b, "Rae")] {
        assert!(
            wait(150, || friend_of(p)
                .as_array()
                .is_some_and(|f| f.len() == 1 && f[0]["name"] == other)),
            "{}: {other} is not a friend: {}\n{}",
            p.name,
            friend_of(p),
            p.tail()
        );
    }
    let chat = a.json(json!({ "cmd": "start_chat" }))["chat"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        wait(60, || b.cmd(json!({ "cmd": "invitations" }))["list"]
            .as_array()
            .is_some_and(|l| !l.is_empty())),
        "the chat's invitation never arrived:\n{}",
        b.tail()
    );
    assert_eq!(b.json(json!({ "cmd": "accept" }))["chat"], chat.as_str());
    for p in [&a, &b] {
        assert!(
            wait(60, || p.cmd(json!({ "cmd": "people_in", "chat": chat }))
                ["people"]
                == 2),
            "{}: both people are not in the chat:\n{}",
            p.name,
            p.tail()
        );
    }
    for (from, to, text) in [(&a, &b, "hi Sam, from Rae"), (&b, &a, "hi Rae, from Sam")] {
        from.json(json!({ "cmd": "say", "chat": chat, "text": text }));
        assert!(
            wait(60, || to
                .cmd(json!({ "cmd": "heard", "chat": chat, "text": text }))
                ["heard"]
                == true),
            "{}: never heard {text:?}:\n{}",
            to.name,
            to.tail()
        );
    }
    // A workspace shared with the friend: Rae's computer hosts it, Sam's says yes, and both list the same two people.
    let team = a.json(json!({ "cmd": "ws_share", "name": "Studio" }))["team"]
        .as_str()
        .unwrap()
        .to_string();
    a.json(json!({ "cmd": "ws_invite", "team": team }));
    assert!(
        wait(60, || b.cmd(json!({ "cmd": "ws_invites" }))["received"]
            .as_array()
            .is_some_and(|r| r.iter().any(|i| i["state"] == "pending"))),
        "the workspace invite never arrived:\n{}",
        b.tail()
    );
    assert_eq!(b.json(json!({ "cmd": "ws_join" }))["team"], team.as_str());
    for p in [&a, &b] {
        assert!(
            wait(60, || p.cmd(json!({ "cmd": "ws_people", "team": team }))
                ["people"]
                == 2),
            "{}: both people are not in the workspace:\n{}",
            p.name,
            p.tail()
        );
    }
    only_relay(&a);
    only_relay(&b);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The computer that shows the code has no work folder yet (a new install). Its yes still links both,
/// and both list each other; the folder is chosen afterwards.
#[test]
fn a_computer_with_no_work_folder_still_links() {
    let _one = serial();
    let (relay, _keep) = relay();
    let env = relay_env(&relay);
    let mut bare = env.clone();
    bare.push(("SEQ_TWO_PC_NO_FOLDER".into(), "1".into()));
    let dir = root("nofolder");
    let (home, laptop) = (
        Proc::spawn("Home", &dir.join("home"), &refs(&bare)),
        Proc::spawn("Laptop", &dir.join("laptop"), &refs(&bare)),
    );
    ready(&home);
    ready(&laptop);
    link(&home, &laptop);
    chat_both_ways(&home, &laptop);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Mac asks the PC from its thread pinned there, and the ask runs in the PC's thread for the link.
/// The person at the PC then types a second line into that same thread: the line and its reply reach the Mac's pinned
/// thread, once each, and the Mac's own ask is not echoed back into it.
#[test]
fn a_second_line_typed_on_the_host_reaches_the_asker() {
    let _one = serial();
    let (relay, _keep) = relay();
    let env = relay_env(&relay);
    let dir = root("typed");
    let (pc, mac) = (
        Proc::spawn("PC", &dir.join("pc"), &refs(&env)),
        Proc::spawn("Mac", &dir.join("mac"), &refs(&env)),
    );
    ready(&pc);
    ready(&mac);
    link(&pc, &mac);
    // Linked first, then let into the link's chat: the ask goes once the PC's agent is offered there (one try, as each
    // makes its threads).
    let offered = || {
        mac.cmd(json!({ "cmd": "devices" }))["list"]["devices"]
            .as_array()
            .is_some_and(|ds| {
                (ds.iter()).any(|d| {
                    d["this"] == false && d["agents"].as_array().is_some_and(|a| !a.is_empty())
                })
            })
    };
    assert!(
        wait(60, offered),
        "the PC's agent never reached the Mac's link:\n{}",
        mac.tail()
    );
    let asked = mac.cmd(json!({ "cmd": "ask", "text": "check the nightly build" }));
    let thread = asked["thread"]
        .as_i64()
        .unwrap_or_else(|| panic!("the Mac could not ask the PC: {asked}\n{}", mac.tail()));
    assert!(
        wait(90, || pc.saw("ran")),
        "the ask never ran on the PC:\n{}",
        pc.tail()
    );
    assert!(
        wait(60, || mac.saw("peers://device_done")),
        "the ask's answer never reached the Mac:\n{}",
        mac.tail()
    );
    let typed = pc.cmd(json!({ "cmd": "type", "text": "and the release notes too" }));
    assert_eq!(
        typed["ok"], true,
        "the line typed on the PC went nowhere: {typed}"
    );
    let rows = || mac.cmd(json!({ "cmd": "thread_text", "thread": thread }))["rows"].clone();
    let want = json!([
        ["user", "and the release notes too"],
        ["agent", "done: and the release notes too"]
    ]);
    assert!(
        wait(60, || rows() == want),
        "the Mac's pinned thread has {} instead of the PC's line and its reply:\n{}",
        rows(),
        mac.tail()
    );
    // A replayed log or stream adds nothing: by the time a later line and its reply arrive, a replay of the first would
    // have too, and the thread holds each once.
    let next = pc.cmd(json!({ "cmd": "type", "text": "and the changelog" }));
    assert_eq!(next["ok"], true, "the second line went nowhere: {next}");
    let both = json!([
        ["user", "and the release notes too"],
        ["agent", "done: and the release notes too"],
        ["user", "and the changelog"],
        ["agent", "done: and the changelog"]
    ]);
    assert!(
        wait(60, || rows() == both),
        "once each, in order: {}\n{}",
        rows(),
        mac.tail()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn relay_only_path_converges() {
    let _one = serial();
    let (relay, _keep) = relay();
    let env = relay_env(&relay);
    let dir = root("relay");
    let (home, laptop) = (
        Proc::spawn("Home", &dir.join("home"), &refs(&env)),
        Proc::spawn("Laptop", &dir.join("laptop"), &refs(&env)),
    );
    ready(&home);
    ready(&laptop);
    link(&home, &laptop);
    // Forced: no direct addresses were ever advertised, so the connected path can only be the relay.
    only_relay(&home);
    only_relay(&laptop);
    memory_both_ways(&home, &laptop);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_restart_mid_sync_converges() {
    let _one = serial();
    let (relay, _keep) = relay();
    let env = relay_env(&relay);
    let dir = root("restart");
    let (home_dir, laptop_dir) = (dir.join("home"), dir.join("laptop"));
    let mut home = Proc::spawn("Home", &home_dir, &refs(&env));
    let laptop = Proc::spawn("Laptop", &laptop_dir, &refs(&env));
    ready(&home);
    ready(&laptop);
    link(&home, &laptop);
    // Mid-sync: a burst on the laptop, and the always-on side goes away before it can land.
    let uids: Vec<String> = (0..5)
        .map(|i| {
            laptop.json(json!({ "cmd": "remember", "text": format!("mid-sync note {i}") }))["uid"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    home.kill();
    // Back with the same profile: the same key, the same peers and memory stores.
    home = Proc::spawn("Home", &home_dir, &refs(&env));
    ready(&home);
    only_relay(&home);
    for uid in &uids {
        assert!(
            wait(90, || home.cmd(json!({ "cmd": "has_mem", "uid": uid }))
                ["has"]
                == true),
            "the restarted side never got {uid}:\nhome sync: {}\nlaptop sync: {}\n{}",
            sync_of(&home),
            sync_of(&laptop),
            home.tail()
        );
    }
    let back = laptop.json(json!({ "cmd": "remember", "text": "written after the restart" }))
        ["uid"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        wait(90, || home.cmd(json!({ "cmd": "has_mem", "uid": back }))
            ["has"]
            == true),
        "the restarted side never got the note written after:\n{}",
        home.tail()
    );
    chat_both_ways(&home, &laptop);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Both computers quit and come back with their own profiles: each reaches the other again with no code typed, and
/// the link's chat carries a message each way. Neither process was left running to remember where the other is.
#[test]
fn a_link_survives_both_computers_restarting() {
    let _one = serial();
    let (relay, _keep) = relay();
    let env = relay_env(&relay);
    let dir = root("both-restart");
    let (home_dir, laptop_dir) = (dir.join("home"), dir.join("laptop"));
    let mut home = Proc::spawn("Home", &home_dir, &refs(&env));
    let mut laptop = Proc::spawn("Laptop", &laptop_dir, &refs(&env));
    ready(&home);
    ready(&laptop);
    link(&home, &laptop);
    chat_both_ways(&home, &laptop);
    home.kill();
    laptop.kill();
    home = Proc::spawn("Home", &home_dir, &refs(&env));
    laptop = Proc::spawn("Laptop", &laptop_dir, &refs(&env));
    ready(&home);
    ready(&laptop);
    for (from, to, text) in [
        (&home, &laptop, "the always-on side, after both restarted"),
        (&laptop, &home, "the laptop, after both restarted"),
    ] {
        from.json(json!({ "cmd": "say", "text": text }));
        assert!(
            wait(90, || to.cmd(json!({ "cmd": "heard", "text": text }))
                ["heard"]
                == true),
            "{} never heard {:?} from {} after both restarted:
{}
sender:
{}",
            to.name,
            text,
            from.name,
            to.tail(),
            from.tail()
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn refs(env: &[(String, String)]) -> Vec<(&str, &str)> {
    env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
}

/// A server with no window: the real `seq-node` binary shows a device code, the laptop (a node process) enters it, the
/// server asks for the typed yes with the pairing number, the laptop's person says yes too, and both are linked and
/// are linked, through the test's local relay. The server is this binary running `seq_shell::node::run`, the
/// `seq-node` binary's whole body, with only the local relay's certificate trusted (`server_process`).
#[test]
fn a_server_with_no_window_links_with_seq_node() {
    let _one = serial();
    let dir = root("seqnode");
    let (sdir, work) = (dir.join("server"), dir.join("server-work"));
    std::fs::create_dir_all(&sdir).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let (relay, _keep) = relay();
    let args = [
        "--work",
        work.to_str().unwrap(),
        "--name",
        "build-box",
        "--relays",
        &relay,
        "--accept-notice",
    ];
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["server_process", "--exact", "server_process", "--nocapture"])
        .env("SEQ_TWO_PC_SERVER", args.join("\n"))
        .env("SEQUENCE_DEBUG_PROFILE", &sdir)
        .env("SEQUENCE_DATA", sdir.join("data"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    sequence_core::process::hide_console(&mut c);
    let mut server = c.spawn().unwrap();
    let mut said = server.stdin.take().unwrap();
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    {
        let (out, lines) = (BufReader::new(server.stdout.take().unwrap()), lines.clone());
        std::thread::spawn(move || {
            for l in out.lines().map_while(Result::ok) {
                lines.lock().unwrap().push(l);
            }
        });
    }
    let shown = |want: &str| lines.lock().unwrap().iter().any(|l| l.contains(want));
    assert!(
        wait(30, || shown("sequence://join/")),
        "no code: {:?}",
        lines.lock().unwrap()
    );
    let code = lines
        .lock()
        .unwrap()
        .iter()
        .find_map(|l| {
            l.split("sequence://join/")
                .nth(1)
                .map(|c| c.trim().to_string())
        })
        .unwrap();
    let env = relay_env(&relay);
    let laptop = Proc::spawn("Laptop", &dir.join("laptop"), &refs(&env));
    // A code is redeemed through the relay: the laptop must be on it first, or the server cannot be reached yet.
    assert!(
        wait(60, || laptop.cmd(json!({ "cmd": "status" }))["status"]
            ["relay_list"]
            .as_array()
            .is_some_and(|l| l.iter().any(|r| r["state"] == "connected"))),
        "the laptop never reached the relay:\n{}",
        laptop.tail()
    );
    let joined = laptop.json(json!({ "cmd": "join", "code": code }));
    assert_eq!(joined["result"]["reply"], "pending", "{joined}");
    assert!(
        wait(60, || shown("asks to link")),
        "the server never asked: {:?}",
        lines.lock().unwrap()
    );
    writeln!(said, "yes").unwrap();
    said.flush().unwrap();
    assert!(
        wait(150, || laptop.cmd(json!({ "cmd": "devices" }))["list"]
            ["confirm"]
            .as_array()
            .is_some_and(|c| !c.is_empty())),
        "the server's yes never reached the laptop:\n{}",
        laptop.tail()
    );
    laptop.json(json!({ "cmd": "confirm" }));
    assert!(
        wait(60, || laptop.cmd(json!({ "cmd": "devices" }))["list"]
            ["devices"]
            .as_array()
            .is_some_and(|d| d.iter().any(|x| x["name"] == "build-box"))),
        "not linked:\n{}",
        laptop.tail()
    );
    let _ = server.kill();
    let _ = server.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A Pilot made on one computer shows on the other and an edit there comes back, each keeping its own
/// sandbox; a device stand-in stays on the computer that made it.
#[test]
fn pilots_reach_the_other_computer_and_edits_come_back() {
    let _one = serial();
    let (relay, _keep) = relay();
    let env = relay_env(&relay);
    let dir = root("pilots");
    let (home, laptop) = (
        Proc::spawn("Home", &dir.join("home"), &refs(&env)),
        Proc::spawn("Laptop", &dir.join("laptop"), &refs(&env)),
    );
    ready(&home);
    ready(&laptop);
    link(&home, &laptop);
    // `id` is the request's own key (Proc::cmd), so the Pilot goes by `pilot_id`.
    let get =
        |p: &Proc, id: &str| p.cmd(json!({ "cmd": "pilot", "pilot_id": id }))["pilot"].clone();
    let key = "ab".repeat(32);
    home.json(json!({ "cmd": "pilot_put", "pilot":
        {"id":"desk","name":"Desk","agent":"claude","device":{"key":key,"name":"Desk"}} }));
    home.json(json!({ "cmd": "pilot_put", "pilot":
        {"id":"ada","name":"Ada","agent":"claude","role":"Writer","sandbox":"home-box"} }));
    assert!(
        wait(90, || get(&laptop, "ada")["role"] == "Writer"),
        "the laptop never got the Pilot:\nlaptop sync: {}\nhome sync: {}\n{}",
        sync_of(&laptop),
        sync_of(&home),
        laptop.tail()
    );
    let mut ada = get(&laptop, "ada");
    assert!(
        ada.get("sandbox").is_none(),
        "home's sandbox stays home: {ada}"
    );
    assert!(
        get(&laptop, "desk").is_null(),
        "a device stand-in never travels"
    );
    ada["role"] = json!("Editor");
    ada["sandbox"] = json!("laptop-box");
    laptop.json(json!({ "cmd": "pilot_put", "pilot": ada }));
    assert!(
        wait(90, || get(&home, "ada")["role"] == "Editor"),
        "home never got the laptop's edit:\nhome sync: {}\n{}",
        sync_of(&home),
        home.tail()
    );
    assert_eq!(get(&home, "ada")["sandbox"], "home-box");
    assert_eq!(get(&laptop, "ada")["sandbox"], "laptop-box");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Loopback floor (CK6 / T8): after a device link there are zero synthetic device Pilot rows; Scout keeps
/// `pilot_uid`, instructions and model across computers; a guest/member cannot set an owner-scoped approve mode.
#[test]
fn loopback_floor_zero_device_pilots_scout_identity_guest_approve_denied() {
    let _one = serial();
    let (relay, _keep) = relay();
    let env = relay_env(&relay);
    let dir = root("v2-floor");

    // --- zero fake device Pilot rows after link ---
    let (mut home, mut laptop) = (
        Proc::spawn("Home", &dir.join("home"), &refs(&env)),
        Proc::spawn("Laptop", &dir.join("laptop"), &refs(&env)),
    );
    ready(&home);
    ready(&laptop);
    link(&home, &laptop);
    let pilots_of = |p: &Proc| p.cmd(json!({ "cmd": "pilots" }))["pilots"].clone();
    for p in [&home, &laptop] {
        let list = pilots_of(p);
        let rows = list.as_array().cloned().unwrap_or_default();
        let device_rows: Vec<_> = rows
            .iter()
            .filter(|t| t.get("device").is_some_and(|d| !d.is_null()))
            .cloned()
            .collect();
        assert!(
            device_rows.is_empty(),
            "{}: zero device Pilot rows after link, got {device_rows:?}\n{}",
            p.name,
            p.tail()
        );
    }

    // --- Scout identity preserved across the link ---
    const SCOUT_UID: &str = "0193a8b2-0000-7000-8000-0000000000a1";
    home.json(json!({ "cmd": "pilot_put", "pilot": {
        "id": "scout",
        "name": "Scout",
        "agent": "claude",
        "model": "haiku",
        "role": "watch",
        "pilot_uid": SCOUT_UID,
        "instructions": "Prefer loopback proofs over theater."
    }}));
    let get = |p: &Proc| p.cmd(json!({ "cmd": "pilot", "pilot_id": "scout" }))["pilot"].clone();
    assert!(
        wait(90, || get(&laptop)["name"] == "Scout"),
        "laptop never got Scout:\nlaptop sync: {}\nhome sync: {}\n{}",
        sync_of(&laptop),
        sync_of(&home),
        laptop.tail()
    );
    let remote = get(&laptop);
    assert_eq!(
        remote["pilot_uid"], SCOUT_UID,
        "Scout pilot_uid must travel: {remote}"
    );
    assert_eq!(
        remote["model"], "haiku",
        "Scout model must travel: {remote}"
    );
    assert_eq!(
        remote["instructions"], "Prefer loopback proofs over theater.",
        "Scout instructions must travel: {remote}"
    );
    assert!(
        remote.get("device").map(|d| d.is_null()).unwrap_or(true),
        "Scout is not a device stand-in: {remote}"
    );
    home.kill();
    laptop.kill();

    // --- guest / non-owner approve denied (set_mode is owner-scoped) ---
    let person = |name: &str| {
        let mut e = env.clone();
        e.push(("SEQ_TWO_PC_PERSON".into(), name.into()));
        e
    };
    let (rae_env, sam_env) = (person("Rae"), person("Sam"));
    let (rae, sam) = (
        Proc::spawn("Rae-mac", &dir.join("rae"), &refs(&rae_env)),
        Proc::spawn("Sam-pc", &dir.join("sam"), &refs(&sam_env)),
    );
    ready(&rae);
    ready(&sam);
    let code = rae.json(json!({ "cmd": "friend_code" }))["code"]
        .as_str()
        .unwrap()
        .to_string();
    let joined = sam.json(json!({ "cmd": "join", "code": code }));
    assert_eq!(joined["result"]["reply"], "pending", "{joined}");
    assert!(
        wait(30, || rae.cmd(json!({ "cmd": "joins" }))["joins"]
            .as_array()
            .is_some_and(|j| !j.is_empty())),
        "friend request never arrived:\n{}",
        rae.tail()
    );
    rae.json(json!({ "cmd": "friend_approve" }));
    let friend_of = |p: &Proc| p.cmd(json!({ "cmd": "friends" }))["friends"].clone();
    for (p, other) in [(&rae, "Sam"), (&sam, "Rae")] {
        assert!(
            wait(150, || friend_of(p)
                .as_array()
                .is_some_and(|f| f.len() == 1 && f[0]["name"] == other)),
            "{}: {other} is not a friend yet: {}\n{}",
            p.name,
            friend_of(p),
            p.tail()
        );
    }
    let chat = rae.json(json!({ "cmd": "start_chat" }))["chat"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        wait(60, || sam.cmd(json!({ "cmd": "invitations" }))["list"]
            .as_array()
            .is_some_and(|l| !l.is_empty())),
        "chat invitation never arrived:\n{}",
        sam.tail()
    );
    assert_eq!(sam.json(json!({ "cmd": "accept" }))["chat"], chat.as_str());
    for p in [&rae, &sam] {
        assert!(
            wait(60, || p.cmd(json!({ "cmd": "people_in", "chat": chat }))
                ["people"]
                == 2),
            "{}: both people are not in the chat:\n{}",
            p.name,
            p.tail()
        );
    }
    // Sam is a member (guest for owner-scoped writes): set_mode must fail closed on Sam's machine.
    let denied = sam.cmd(json!({
        "cmd": "set_mode",
        "chat": chat,
        "member": "rae"
    }));
    assert_eq!(
        denied["ok"], false,
        "guest/member set_mode must not succeed: {denied}"
    );
    let err = denied["error"].as_str().unwrap_or_default();
    assert!(
        err.contains("only the chat's owner"),
        "guest approve deny must name the owner rule, got {err:?}"
    );
    // Positive control: the owner can set the mode.
    rae.json(json!({ "cmd": "set_mode", "chat": chat, "member": "sam" }));

    let _ = std::fs::remove_dir_all(&dir);
}
