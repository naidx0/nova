use crate::{files, views};
use seq_shell::{e, peers::commands as rooms, Api, R};
use sequence_core::approval::Decision;
use serde_json::{from_value, json, Value};
use std::sync::Arc;

pub type CodeLogin =
    Arc<sequence_core::sync::Mutex<Option<(String, seq_shell::providers::CodeLoginHandle)>>>;

/// Channels or Pilots as the sidebar lists them, each with `last`: its thread's newest message, null when none.
fn with_last<T: serde::Serialize>(
    rows: Vec<T>,
    thread: impl Fn(&T) -> Option<i64>,
    snap: &seq_shell::sidebar::SidebarSnapshot,
) -> Vec<Value> {
    rows.into_iter()
        .map(|row| {
            let last = thread(&row).and_then(|t| snap.last_messages.get(&t));
            let mut v = json!(row);
            v["last"] = json!(last);
            v
        })
        .collect()
}

fn thread_of(req: &seq_shell::v2_bridge::V2PromptRequest) -> Option<i64> {
    req.thread_id.as_deref()?.trim().parse().ok()
}

pub fn dispatch(
    api: &Arc<Api>,
    login: CodeLogin,
    connect: crate::connect::Client,
    peer_start: Option<crate::boot::PeerStart>,
    method: &str,
    p: Value,
) -> R<Value> {
    use seq_shell::v2_bridge::operation::Operation;
    let tracked = matches!(
        method,
        "send"
            | "answer"
            | "always_allow"
            | "thread_hotswap"
            | "session.send"
            | "session.answer"
            | "queue_add"
            | "queue_send"
            | "queue_send_queued"
            | "queue_send_unattended"
            | "thread_rename"
            | "send_held"
            | "decline_pending"
            | "device_question_answer"
            | "message"
            | "post"
            | "teammate_ask"
            | "handoff_send"
            | "session_prompt"
            | "session_start"
    ) || (method == "action" && p["action"]["Rename"].is_string());
    let mut operation = None;
    // Different sockets can retry while the original RPC is still executing.
    static WRITES: [sequence_core::sync::Mutex<()>; 64] =
        [const { sequence_core::sync::Mutex::new(()) }; 64];
    let _guard;
    if let Some(value) = p.get("operation_id").filter(|_| tracked) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let key = value.as_str().ok_or("Invalid operation_id")?;
        let op = Operation::new(key, method, &p)?;
        let mut hash = DefaultHasher::new();
        key.hash(&mut hash);
        _guard = WRITES[hash.finish() as usize % WRITES.len()]
            .lock()
            .map_err(e)?;
        if let Some(result) = op.receipt(&*api.store.lock().map_err(e)?)? {
            return Ok(result);
        }
        if !matches!(method, "send" | "action") {
            let mut params = p;
            params
                .as_object_mut()
                .ok_or("Invalid request")?
                .remove("operation_id");
            let tid = params["thread"]
                .as_str()
                .and_then(|v| v.parse().ok())
                .or_else(|| params["thread_id"].as_i64())
                .or_else(|| params["session_id"].as_i64())
                .or_else(|| params["lead"].as_i64())
                .unwrap_or_default();
            if method == "queue_add" {
                let text = params["text"].as_str().ok_or("Missing text")?;
                let db = api.store.lock().map_err(e)?;
                return Ok(json!(op.enqueue(
                    &db,
                    api.events.as_ref(),
                    tid,
                    text,
                    |row| json!(row)
                )?));
            }
            let words = match method {
                "answer" if params["decision"] == "reply" => {
                    let requests = api.approvals_pending();
                    let q = requests
                        .iter()
                        .find(|q| params["id"] == q.id() && q.thread_id() == Some(tid))
                        .ok_or("Question expired")?;
                    sequence_core::asks::vendor_answer(q.tool(), q.input(), &params["answers"])
                        .ok_or("Question expired or incomplete")?["answers"]
                        .clone()
                }
                "answer" if params["decision"] == "decline" => params["reason"].clone(),
                "thread_rename" => params["title"].clone(),
                "session_start" | "teammate_ask" => params["prompt"].clone(),
                "device_question_answer" => params["allow"].clone(),
                "session.send" | "send_held" | "message" | "post" | "session_prompt"
                | "handoff_send" | "queue_send" | "decline_pending" => params["text"].clone(),
                _ => params["decision"].clone(),
            };
            return op.deliver(api, tid, &words, || {
                dispatch(api, login, connect, peer_start, method, params)
            });
        }
        operation = Some(op);
    }
    let s = |k: &str| {
        p[k].as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("Missing {k}"))
    };
    let id = || s("thread")?.parse::<i64>().map_err(e);
    let project = p["project"].as_str().map(str::to_owned);
    let thread = p["thread"].as_str().map(str::to_owned);
    let folder = || files::folder(api, &p);
    let room_peers = |start: bool| {
        let live = api.live.get().ok_or("No peer runtime")?;
        let consent = p["consent"] == true && start;
        if live.peers.get().is_none() && consent {
            crate::boot::start_peers(
                live,
                peer_start.clone().ok_or("No peer runtime")?,
                crate::boot::PeerMode::Pairing,
            )?;
        }
        let peers = live.peers.get().ok_or("Peer consent required")?;
        if !peers.with(|m| Ok(m.consented()))? {
            if !consent {
                return Err("Peer consent required".to_string());
            }
            rooms::peer_acknowledge(peers)?;
        }
        Ok::<_, String>(peers)
    };
    // Linking the person's own computers starts the node on demand. Asking for a code or linking with one is the yes to
    // the peer notice, as a room link's `consent` is, checked first so malformed input records nothing; checking a code
    // and answering a link only need the node up.
    let device_peers = |consent: bool| {
        let live = api.live.get().ok_or("No peer runtime")?;
        if live.peers.get().is_none() {
            crate::boot::start_peers(
                live,
                peer_start.clone().ok_or("No peer runtime")?,
                crate::boot::PeerMode::Pairing,
            )?;
        }
        let peers = live.peers.get().ok_or("No peer runtime")?;
        if consent && !peers.with(|m| Ok(m.consented()))? {
            rooms::peer_acknowledge(peers)?;
        }
        Ok::<_, String>(peers)
    };
    let result = match method {
        "devices_pair" => {
            device_peers(true)?;
            crate::engine::dispatch(api, method, &p)?
        }
        "devices_link_over_ssh" => {
            seq_shell::peers::devices::validate_ssh_host(&s("host")?)?;
            device_peers(true)?;
            crate::engine::dispatch(api, method, &p)?
        }
        "devices_answer" | "devices_confirm" | "devices_link_again" => {
            device_peers(false)?;
            crate::engine::dispatch(api, method, &p)?
        }
        // Check (`submit` false) previews a device code; Link (`submit` true) asks with the one previewed, and is the yes.
        "devices_link" => {
            let code = s("code")?;
            rooms::parse_code(&code)?;
            let submit = p["submit"] == true;
            seq_shell::rt::block_on(rooms::link_device(device_peers(false)?, code, submit))?
        }
        "session.share" => rooms::share_session(api, room_peers(true)?, id()?)?,
        "session.snapshot" | "session.presence" | "session.send" | "session.cancel" => {
            seq_shell::peers::session::dispatch(api, id()?, method, p)?
        }
        "session.stop" | "session.answer" | "session.unshare" => {
            seq_shell::peers::session::dispatch(api, id()?, method, p)?
        }
        "session.member.set_access" | "session.member.remove" | "session.workspace.set" => {
            seq_shell::peers::session::dispatch(api, id()?, method, p)?
        }
        // A guest's read-only view of the host's workspace (`peers::session_bench::METHODS`).
        "session.files.list" | "session.files.read" | "session.changes" => {
            seq_shell::peers::session::dispatch(api, id()?, method, p)?
        }
        "session.terminal.open" | "session.terminal.read" | "session.terminal.close" => {
            seq_shell::peers::session::dispatch(api, id()?, method, p)?
        }
        "session.preview.open" | "session.preview.read" | "session.preview.close" => {
            seq_shell::peers::session::dispatch(api, id()?, method, p)?
        }
        "room.state" => rooms::room_state(api)?,
        "room.invite.create" => rooms::create_room_link(api, room_peers(true)?, id()?)?,
        "chat_invite_person" if p.get("member").is_none() => {
            let chat = s("chat_id")?;
            let thread = chat
                .strip_prefix('n')
                .ok_or("Invalid channel")?
                .parse()
                .map_err(e)?;
            rooms::create_room_link(api, room_peers(true)?, thread)?
        }
        "room.invite.preview" | "room.invite.redeem" => {
            seq_shell::rt::block_on(rooms::use_room_link(
                api,
                room_peers(method == "room.invite.preview")?,
                s("code")?,
                method == "room.invite.redeem",
            ))?
        }
        "room.invite.revoke" => json!(rooms::revoke_room_link(room_peers(false)?, s("id")?)?),
        "room.join.answer" => rooms::answer_room(
            room_peers(false)?,
            s("request")?,
            p["yes"].as_bool().ok_or("Missing yes")?,
        )?,
        "connect.auth" | "connect.status" | "connect.machines" => {
            crate::connect::dispatch(api, &connect, method, &p)?
        }
        "connect.signin_start" | "connect.signin_poll" | "connect.signin_cancel" => {
            crate::connect::dispatch(api, &connect, method, &p)?
        }
        "connect.admit" | "connect.allow" | "connect.revoke" => {
            crate::connect::dispatch(api, &connect, method, &p)?
        }
        "connect.port_forward" | "connect.handoff" => {
            crate::connect::dispatch(api, &connect, method, &p)?
        }
        "connect.update" => crate::connect::dispatch(api, &connect, method, &p)?,
        "connect.ping" => crate::connect::ping(api.clone(), &p)?,
        "connect.invite_start" | "connect.invite_cancel" => {
            crate::connect::invite(api, &connect, method, &p)?
        }
        "connect.invite_allow" | "connect.invite_join" => {
            crate::connect::invite(api, &connect, method, &p)?
        }
        "history.list" => crate::project_history::list(api, p)?,
        "history.batches" => json!(api.reads(|db| db.import_batches().map_err(e))?),
        "history.undo" => crate::project_history::undo(api, &s("batch")?)?,
        "history.import" => {
            crate::project_history::import(api, from_value(p["items"].clone()).map_err(e)?)?
        }
        "home" => {
            let pending = api
                .approvals_pending()
                .iter()
                .map(|q| {
                    let vendor = sequence_core::asks::VENDOR_ASK_TOOLS.contains(&q.tool());
                    let fields = sequence_core::asks::vendor_fields(q.tool(), q.input());
                    let mut item = json!(q);
                    // Vendor payloads can describe secret fields. Only send the validated public form.
                    if vendor {
                        item["input"] = Value::Null;
                    }
                    let once = api.approval_terms(q.id()).and_then(|terms| terms.once);
                    json!({"item":item,"fields":fields,"vendor":vendor,"once":once})
                })
                // A linked computer's question waits here too (B2), answered through `answer` with Approve or Deny.
                .chain(api.device_questions().iter().map(|q| {
                    json!({
                        "item":{"id":q.waiting().id,"thread_id":q.thread_id,"label":q.label,"tool":"device","input":null},
                        "fields":null,"vendor":false,
                        "once":format!("Asked on {}. Your answer covers this request only.", q.name),
                        "device":{"key":q.key,"name":q.name}
                    })
                }))
                .collect::<Vec<_>>();
            let snap = api.sidebar_summary_snapshot();
            let mut workbench = json!(&*api.v2_workbench_snapshot()?);
            let mut sessions = json!({});
            for room in rooms::room_state(api)?["rooms"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if room["shared"] == true {
                    if let Some(id) = room["thread"].as_str() {
                        sessions[id] = room["role"].clone();
                    }
                }
            }
            workbench["sessions"] = sessions;
            json!({
                "workbench":workbench,
                "projects":api.projects_list()?,
                "pilots":with_last(api.teammates_list(None)?, |p| snap.pilot_dm_ids.get(&p.id).copied(), &snap),
                "channels":with_last(api.chats_list()?, |c| c.id.strip_prefix('n')?.parse().ok(), &snap),
                "spaces":api.workspaces_list(Some("me".into()))?,
                "pending":pending
            })
        }
        "models" => views::models(api)?,
        "default" => json!(api.v2_set_default_model(s("provider")?, s("model")?, s("effort")?)?),
        "account" => {
            let a = api.accounts_use_default(&s("provider")?, &s("label")?, &s("model")?)?;
            crate::usage_watch::notify_accounts_changed();
            json!(a.id)
        }
        "project" => json!(seq_shell::rt::block_on(api.project_add(
            s("path")?,
            s("name")?,
            s("path")?
        ))?),
        "project_checkouts" => {
            let projects = api.reads(|db| sequence_core::envapi::projects_list(db).map_err(e))?;
            json!({ "projects": projects })
        }
        "thread" => json!({"row":api.store.lock().map_err(e)?.thread(id()?).map_err(e)?}),
        "detail" => {
            let pilot = {
                let db = api.store.lock().map_err(e)?;
                seq_shell::dm::teammate_of(&db, id()?)
            };
            let members = api.chat_members(sequence_core::groupchat::chat_id_of(id()?))?;
            let tid = id()?;
            // A thread another computer runs shows that computer's artifacts; one whose computer is not named, none.
            let artifacts = match files::host(api, &p) {
                // Each says the thread to ask for its content with.
                Ok(Some(h)) => (seq_shell::peers::thread_files::thread_artifacts_kept(api, &h))
                    .into_iter()
                    .map(|mut a| {
                        a["thread"] = json!(tid.to_string());
                        a
                    })
                    .collect(),
                Err(_) => vec![],
                Ok(None) => api.reads(move |db| -> R<Vec<Value>> {
                    let page = db.artifacts_meta_page(tid, None).map_err(e)?.items;
                    let (Some(first), Some(last)) = (page.first(), page.last()) else {
                        return Ok(Vec::new());
                    };
                    let owners = db.artifact_turns(tid, first.id, last.id).map_err(e)?;
                    Ok(page
                        .iter()
                        .map(|a| {
                            let mut item = json!(a);
                            item["turn_id"] = json!(owners.get(&a.id));
                            item
                        })
                        .collect())
                })?,
            };
            let mut imported = api.reads(move |db| -> R<_> {
                let Some(key) = db.imported_key(tid).map_err(e)? else {
                    return Ok(None);
                };
                let folder = db
                    .thread(tid)
                    .map_err(e)?
                    .ok_or("Thread not found")?
                    .project;
                let model = db
                    .last_turn_identity(tid)
                    .map(|(_, m)| m)
                    .unwrap_or_default();
                Ok(Some(
                    json!({"provider": key.split(':').next(), "model": model, "folder": folder}),
                ))
            })?;
            const VISIBLE: i64 = 2000;
            let identity = || -> R<_> {
                Ok(api
                    .store
                    .lock()
                    .map_err(e)?
                    .preview_route(tid)
                    .map_err(e)?
                    .and_then(|r| r.preview_uid))
            };
            let preview_uid = identity()?;
            // A phone asks for the end of a long thread, then for earlier pages.
            let page = p["limit"].as_i64().filter(|_| imported.is_none());
            let limit = imported.as_ref().map(|_| VISIBLE + 1).or(page);
            let mut rows = api.thread_messages(tid, limit, p["before"].as_i64())?;
            if preview_uid != identity()? {
                return Err("This thread changed while it was opening.".into());
            }
            if let Some(source) = &mut imported {
                if rows.len() > VISIBLE as usize {
                    rows.remove(0);
                    source["truncated"] = json!(true);
                }
            }
            // The open watch owns streamed rows until it releases them to the synced transcript.
            let channel = api
                .live
                .get()
                .and_then(|l| l.peers.get())
                .and_then(|p| p.env());
            if let Some(env) = channel {
                let uids = env.live_uids(tid);
                if !uids.is_empty() {
                    let ids = api.reads(move |db| -> R<_> {
                        let mut ids = std::collections::BTreeSet::new();
                        for uid in uids {
                            if let Some(id) = db.message_with_uid(&uid).map_err(e)? {
                                ids.insert(id);
                            }
                        }
                        Ok(ids)
                    })?;
                    rows.retain(|m| {
                        !matches!(m.kind.as_str(), "text" | "step")
                            || m.role == "user"
                            || !ids.contains(&m.id)
                    });
                }
            }
            let mut messages = json!(&rows);
            if let (Some(first), Some(last)) = (rows.first(), rows.last()) {
                let authors = api
                    .store
                    .lock()
                    .map_err(e)?
                    .message_authors_in(tid, first.id, last.id)
                    .map_err(e)?;
                for (id, name) in authors {
                    if let Ok(index) = rows.binary_search_by_key(&id, |r| r.id) {
                        messages[index]["author"] = json!(name);
                    }
                }
            }
            json!({"live_status":channel.and_then(|env| env.live_status(tid)),"preview_uid":preview_uid,"imported":imported,"checkpoint":api.continuation_pick(tid)?,"pilot":pilot,"members":members,"detail":api.v2_thread_detail(s("thread")?)?,"messages":messages,"artifacts":artifacts,"host":files::host_state(api,&p)})
        }
        "artifact" => {
            let id = p["id"].as_i64().ok_or("Missing artifact")?;
            match files::host(api, &p)? {
                Some(h) => json!(seq_shell::peers::thread_files::thread_artifact(
                    api, &h, id
                )?),
                None if !p["thread"].is_null() => {
                    let tid = s("thread")?.parse::<i64>().map_err(e)?;
                    let row = api
                        .reads(move |db| db.artifact(id).map_err(e))?
                        .filter(|a| a.thread_id == tid)
                        .ok_or("That artifact is not in this thread.")?;
                    json!(row.content)
                }
                None => json!(seq_shell::rt::block_on(api.artifact_content(id))?),
            }
        }
        "thread_hotswap" => {
            let tid = p["thread_id"].as_i64().ok_or("Missing thread_id")?;
            let prompt = p["prompt"].as_i64().ok_or("Missing prompt")?;
            let target = sequence_core::context_handoff::Side {
                agent: s("provider")?,
                model: s("model")?,
                effort: Some(s("effort")?).filter(|v| !v.is_empty()),
            };
            seq_shell::rt::block_on(api.thread_hotswap(tid, prompt, target))?;
            Value::Null
        }
        "send" => {
            let req: seq_shell::v2_bridge::V2PromptRequest = from_value(p).map_err(e)?;
            if let Some(tid) = thread_of(&req) {
                if api
                    .store
                    .lock()
                    .map_err(e)?
                    .imported_key(tid)
                    .map_err(e)?
                    .is_some()
                {
                    return Err(sequence_core::store::READ_ONLY.into());
                }
                if seq_shell::peers::session::send_if_shared(api, tid, &req, operation.as_ref())? {
                    return Ok(json!(tid.to_string()));
                }
            }
            if let Some(op) = operation {
                return Ok(json!(op.send(api, req)?));
            }
            if thread_of(&req).is_none() {
                return Ok(json!(api.v2_send_prompt(req)?));
            }
            json!(api.v2_send_prompt_with_queue(req)?.0.to_string())
        }
        m if m.starts_with("preview.") => crate::preview::dispatch(api, m, &p)?,
        m if m.starts_with("actions.") => crate::actions::dispatch(api, m, &p)?,
        "agent_commands" => {
            let tid = thread
                .as_deref()
                .map(str::parse::<i64>)
                .transpose()
                .map_err(e)?;
            let db = api.store.lock().map_err(e)?;
            let row = tid.map(|t| db.thread(t)).transpose().map_err(e)?.flatten();
            let folder = row
                .as_ref()
                .and_then(|r| r.worktree.as_ref().map(|w| &w.path).or(r.project.as_ref()))
                .or(project.as_ref());
            json!(db.agent_commands(tid, &s("provider")?, folder.map(String::as_str)))
        }
        "archived_threads" => json!(api
            .store
            .lock()
            .map_err(e)?
            .threads()
            .map_err(e)?
            .into_iter()
            .filter(|t| t.archived
                && t.parent_id.is_none()
                && !matches!(t.kind.as_str(), "member" | "handoff")
                && (t.kind != "project" || !t.agent.is_empty()))
            .map(|t| json!({"id":t.id.to_string(),"title":t.title}))
            .collect::<Vec<_>>()),
        "restore_thread" => json!(api.thread_set_archived(id()?, false)?),
        "always_allow" => {
            return dispatch(
                api,
                login,
                connect,
                peer_start,
                "answer",
                json!({"thread":s("thread")?,"id":s("id")?,"decision":"always"}),
            )
        }
        "skill_save" if p["create"] == true => crate::teach::skill(&p)?,
        "skill_text" | "skill_save" => files::skill(api, &p, method == "skill_save")?,
        // A copy of another computer's thread saves nothing here, whatever project it names.
        "rules_save" => {
            files::here(api, &p)?;
            match p["append"] == true {
                true => crate::teach::append_rule(api, &p)?,
                false => crate::engine::dispatch(api, method, &p)?,
            }
        }
        "stopChild" => json!(api.v2_stop_subagent(s("thread")?, s("id")?)?),
        "stop" => json!(api.v2_stop_thread(s("thread")?)?),
        "action" => {
            let action = from_value(p["action"].clone()).map_err(e)?;
            if let Some(op) = operation {
                op.action(api, &s("thread")?, action)?;
            } else {
                api.v2_thread_action(s("thread")?, action)?;
            }
            Value::Null
        }
        "access" => {
            let app = Arc::clone(api);
            json!(api.v2_permission_modes(
                thread,
                s("model")?,
                s("provider").ok(),
                move |agent| {
                    Ok(views::refresh_providers(&app, None)?
                        .iter()
                        .any(|id| id == agent))
                }
            )?)
        }
        "mode" => json!(api.v2_set_permission_mode(
            s("thread")?,
            s("model")?,
            s("mode")?,
            s("provider").ok()
        )?),
        "answer" => {
            let tid = id()?;
            let key = s("id")?;
            if key.starts_with("device:") {
                api.device_question_answer_in(tid, &key, &s("decision")?)?;
                return Ok(json!(true));
            }
            let q = api
                .approvals_pending()
                .into_iter()
                .find(|q| q.id() == key && q.thread_id() == Some(tid))
                .ok_or("Question expired")?;
            let sent = match s("decision")?.as_str() {
                "deny" => api.respond_approval(key, Decision::Deny),
                "allow" if !sequence_core::asks::VENDOR_ASK_TOOLS.contains(&q.tool()) => {
                    api.respond_approval(key, Decision::Allow)
                }
                "always"
                    if !sequence_core::asks::VENDOR_ASK_TOOLS.contains(&q.tool())
                        && api
                            .approval_terms(&key)
                            .is_some_and(|terms| terms.once.is_none()) =>
                {
                    api.respond_approval(key, Decision::AllowAlways)
                }
                "decline" => api.decline_pending(tid, &key, &s("reason")?).is_some(),
                "reply" => api.answer_pending(tid, &key, &p["answers"]),
                _ => false,
            };
            if !sent {
                return Err("Question expired or incomplete".into());
            }
            json!(true)
        }
        "usage" => {
            let limits = api.account_limits()?;
            json!({"summary":api.v2_usage_snapshot()?,"limits":limits,"meters":views::meters(&limits)})
        }
        "settings" => views::settings(api, None)?,
        "settings.save" => views::settings(api, Some(&p["patch"]))?,
        "search" => views::search(api, &p)?,
        "branch" => files::branch(&folder()?),
        "branches" => json!(api.repo_branches(folder()?.to_string_lossy().into_owned())?),
        "memory" => views::memory(api)?,
        "memory_recheck" => views::recheck(api, project)?,
        "idle_compact_status" => json!(api.idle_compact_status(id()?)?),
        "remote_jobs" => views::remote_jobs(api)?,
        "machine_capabilities" => json!(api.device_capabilities(&s("device")?)?),
        "job_review" => json!(api.job_review(&s("id")?)?),
        "code_review" => json!(api.code_review(id()?)?),
        "code_review.start" => {
            let pick = sequence_core::review::Reviewer {
                provider: s("provider").unwrap_or_default(),
                model: s("model").ok(),
                effort: s("effort").ok(),
            };
            json!(seq_shell::rt::block_on(api.code_review_start(id()?, pick))?)
        }
        "code_review.cancel" => json!(api.code_review_cancel(id()?)?),
        "code_review.fix" => {
            json!(api.code_review_fix(id()?, from_value(p["ids"].clone()).map_err(e)?)?)
        }
        "code_review.dismiss" => {
            json!(api.code_review_dismiss(id()?, from_value(p["ids"].clone()).map_err(e)?)?)
        }
        "job_events" => {
            let after = p["after"].as_u64().unwrap_or(0);
            json!(api.job_events(&s("id")?, usize::try_from(after).map_err(e)?)?)
        }
        "audit" => json!(api.audit_log(from_value(p["limit"].clone()).map_err(e)?)?),
        "skills" => json!(seq_shell::rt::block_on(Api::skills_list(project))?),
        "artifacts" if thread.is_some() => {
            json!(seq_shell::rt::block_on(api.list_artifacts(id()?, p["before"].as_i64()))?.items)
        }
        "artifacts" => {
            let rows = api.store.lock().map_err(e)?.outputs(200).map_err(e)?;
            json!(rows
                .into_iter()
                .map(|row| {
                    let mut v = json!(row);
                    v["id"] = json!(row.artifact_id);
                    v
                })
                .collect::<Vec<_>>())
        }
        "plugins" => json!(api
            .connectors_list(None)?
            .connectors
            .into_iter()
            .filter(|c| c.extra.get("plugin").is_some_and(|v| v["id"].is_string()))
            .collect::<Vec<_>>()),
        "routines" => {
            json!({"pilots":api.teammates_list(s("space").ok())?,"state":api.routines_state(),"approvals":api.routine_approvals()?,"runs":api.routine_runs(None,None)?,
                "rows":api.routines_overview(s("space").ok())?,"templates":sequence_core::routine_templates::all()})
        }
        "routine.toggle" => {
            let pilot = s("id")?;
            let mut r = api
                .teammates_list(None)?
                .into_iter()
                .find(|t| t.id == pilot)
                .and_then(|t| t.routine)
                .ok_or("Unknown routine")?;
            r.enabled = p["enabled"].as_bool().ok_or("Missing enabled")?;
            json!(api.teammate_routine_set(pilot, Some(r))?)
        }
        "pilot.export" => json!(api
            .pilot_export(&s("id")?, &folder()?)
            .map_err(|err| err.message)?),
        "pilot.missing" => json!(api.pilot_missing_connectors(s("id")?)?),
        "accounts_pin" | "accounts_pinned" => {
            let tid = id()?;
            api.store
                .lock()
                .map_err(e)?
                .thread(tid)
                .map_err(e)?
                .ok_or("Unknown thread")?;
            let live = api.live.get().ok_or("Accounts unavailable")?;
            let accounts =
                seq_accounts::Accounts::open(live.data.clone(), live.home.clone()).map_err(e)?;
            if method == "accounts_pin" {
                json!(accounts.pin_thread(tid, &s("account_id")?).map_err(e)?)
            } else {
                json!(accounts.pin(tid).map_err(e)?)
            }
        }
        "provider_code_login" => {
            let provider = s("provider")?;
            let rx = {
                let mut current = login.lock().map_err(e)?;
                if current.is_some() {
                    return Err("A code sign-in is already running".into());
                }
                let (handle, rx) = api.provider_code_login(&provider)?;
                *current = Some((provider.clone(), handle));
                rx
            };
            let events = api.events.clone();
            seq_shell::rt::spawn(async move {
                use seq_shell::providers::CodeLoginEvent;
                while let Ok(step) = rx.recv().await {
                    let progress = match step {
                        CodeLoginEvent::Starting => json!({"step":"starting"}),
                        CodeLoginEvent::Url(url) => json!({"step":"awaiting_code","url":url}),
                        CodeLoginEvent::Done => json!({"step":"connected"}),
                        CodeLoginEvent::Failed(_) => {
                            json!({"step":"failed","reason":"Sign-in did not finish"})
                        }
                    };
                    events.emit(
                        "accounts://connect",
                        json!({"id":provider,"progress":progress}),
                    );
                }
                if let Ok(mut current) = login.lock() {
                    current.take();
                }
                crate::usage_watch::notify_accounts_changed();
            });
            Value::Null
        }
        "provider_code_submit" | "provider_code_cancel" => {
            let current = login.lock().map_err(e)?;
            let (provider, handle) = current.as_ref().ok_or("No sign-in waiting")?;
            if provider != &s("provider")? {
                return Err("Wrong sign-in provider".into());
            }
            if method == "provider_code_submit" {
                handle.submit(&s("code")?)?;
            } else {
                handle.cancel();
            }
            Value::Null
        }
        "accounts_add" => {
            use seq_shell::accounts::NewAccount;
            let how = match s("kind")?.as_str() {
                "cli" => NewAccount::CliSignIn,
                "api_key" => NewAccount::ApiKey(s("key")?.into()),
                "proxy" => NewAccount::Proxy {
                    base_url: s("url")?,
                    key: s("key").ok().map(Into::into),
                },
                _ => return Err("Invalid account kind".into()),
            };
            let row = api.accounts_add(&s("provider")?, &s("label")?, how)?;
            crate::usage_watch::notify_accounts_changed();
            json!(row)
        }
        "accounts_connect" | "accounts_connect_own" | "accounts_sign_in_again" => {
            let key = if method == "accounts_sign_in_again" {
                s("account_id")?
            } else {
                s("provider")?
            };
            let request = s("request")?;
            if request.is_empty() || request.len() > 128 {
                return Err("Invalid sign-in request".into());
            }
            let progress = match method {
                "accounts_connect" => api.accounts_connect(&key, request.clone())?,
                "accounts_connect_own" => api.accounts_connect_own(&key, request.clone())?,
                _ => api.accounts_sign_in_again(&key)?,
            };
            let events = api.events.clone();
            seq_shell::rt::spawn(async move {
                while let Ok(step) = progress.recv().await {
                    events.emit(
                        "accounts://connect",
                        json!({"id":key,"request":request,"progress":step}),
                    );
                }
                crate::usage_watch::notify_accounts_changed();
            });
            Value::Null
        }
        "accounts_unfinished" => json!(api
            .accounts_unfinished()?
            .into_iter()
            .map(|(id, provider, name)| json!({"id":id, "provider":provider, "name":name}))
            .collect::<Vec<_>>()),
        "accounts_recover" => {
            api.accounts_recover(&s("account_id")?)?;
            crate::usage_watch::notify_accounts_changed();
            Value::Null
        }
        "accounts_confirm_login" => {
            api.accounts_confirm_login(&s("account_id")?, &s("request")?)?;
            crate::usage_watch::notify_accounts_changed();
            Value::Null
        }
        "accounts_read_plans" => json!(api.accounts_read_plans()?.recv_blocking().map_err(e)?),
        "connector_sign_in" => {
            let events = api.events.clone();
            let key = s("id")?;
            seq_shell::rt::block_on(api.connector_sign_in(key.clone(), move |step| {
                events.emit("connectors://sign_in", json!({"id":key,"progress":step}))
            }))?;
            Value::Null
        }
        "devices_list" => json!(api.devices_list()?),
        "device_questions" => json!(api.device_questions()),
        "device_question_answer" => {
            api.device_question_answer(
                &s("chat_id")?,
                &s("run")?,
                &s("id")?,
                p["allow"].as_bool().ok_or("Missing allow")?,
            )?;
            Value::Null
        }
        "machines" => views::machines(api)?,
        "runs" => json!(api.v2_runs_snapshot()?),
        "prs" => {
            if p["refresh"] == true {
                api.v2_github_forget();
            }
            json!(api.v2_github_snapshot()?)
        }
        "pilot" => json!(api.teammate_save(
            from_value(p["draft"].clone()).map_err(e)?,
            s("id").ok(),
            s("space").ok(),
            from_value(p["draft"]["mark"].clone()).map_err(e)?,
            p.get("project")
                .map(|v| from_value(v.clone()).map_err(e))
                .transpose()?
        )?),
        "activity" => {
            use sequence_core::store::PilotOutput;
            let activity = api.pilot_activity().map_err(|err| err.message)?;
            let now = seq_shell::routines::now_ms();
            let db = api.store.lock().map_err(e)?;
            let usage = db
                .pilot_usage(now - 604_800_000, now)
                .map_err(e)?
                .into_iter()
                .map(|(id, u)| {
                    (
                        id,
                        json!({"runs":u.runs,"tokens":u.tokens,"last":u.last_active}),
                    )
                })
                .collect::<serde_json::Map<_, _>>();
            let mut outputs = serde_json::Map::new();
            for t in db.teammates().map_err(e)? {
                let dm = seq_shell::dm::dm_thread(&db, &t.id);
                let rows = db
                    .recent_pilot_outputs(&t, dm, 8)
                    .map_err(e)?
                    .into_iter()
                    .map(|r| match r {
                        PilotOutput::Task {
                            thread_id,
                            title,
                            status,
                        } => json!({"thread_id":thread_id,"title":title,"status":status}),
                        PilotOutput::Artifact {
                            thread_id,
                            title,
                            key,
                            ..
                        } => json!({"thread_id":thread_id,"title":title,"key":key}),
                    })
                    .collect::<Vec<_>>();
                outputs.insert(t.id, json!(rows));
            }
            json!({"status":activity.status,"threads":activity.threads,"usage":usage,"outputs":outputs})
        }
        "message" => {
            let tid = id()?;
            let events = api.events.clone();
            let emit = Arc::new(move |event: sequence_core::AgentEvent| {
                events.emit("thread://event", json!({"thread_id":tid,"event":event}));
                true
            });
            seq_shell::rt::block_on(api.run_pilot_context(
                tid,
                &s("pilot")?,
                &s("text")?,
                vec![],
                project,
                emit,
            ))?;
            Value::Null
        }
        "dm" => api.teammate_dm(s("id")?, project)?,
        "routine" => {
            json!(api.teammate_routine_set(s("id")?, from_value(p["routine"].clone()).map_err(e)?)?)
        }
        "workspace" => json!(if let Ok(space) = s("id") {
            api.workspaces_rename(space, "me".into(), s("name")?)?
        } else {
            api.workspaces_create(s("name")?, "me".into())?
        }),
        "channel" => {
            let chat = api.v2_create_channel(&s("name")?, "You")?;
            let tid = chat
                .strip_prefix('n')
                .ok_or("Missing channel thread")?
                .parse::<i64>()
                .map_err(e)?;
            if project.is_some() {
                api.thread_set_project(tid, project)?;
            }
            if let Ok(pilot) = s("pilot") {
                api.chat_add_teammate(chat, pilot, None)?;
            }
            json!(tid.to_string())
        }
        "post" => {
            let tid = id()?;
            let events = api.events.clone();
            let emit = Arc::new(move |author: &str, event: sequence_core::AgentEvent| {
                events.emit(
                    "thread://event",
                    json!({"thread_id":tid,"author":author,"event":event}),
                );
            });
            let text = s("text")?;
            let replies = seq_shell::rt::block_on(api.group_chat_turn(
                sequence_core::groupchat::chat_id_of(tid),
                tid,
                "me".into(),
                text.clone(),
                vec![],
                emit,
                || project,
            ))?;
            rooms::share_human_message(api, tid, &text)?;
            json!(replies)
        }
        "tools" => {
            let v = api.connectors_list(None)?;
            json!({"catalog":api.tools_catalog()?,"installed":v.connectors,"states":v.states})
        }
        "connect" => json!(api.tools_connect(s("id")?, s("token").ok())?),
        "mcp" => json!(seq_shell::rt::block_on(api.connector_add(
            from_value(p.clone()).map_err(e)?,
            from_value(p["secrets"].clone()).map_err(e)?
        ))?),
        "mcp_inspect_tools" => json!(seq_shell::rt::block_on(api.mcp_inspect_tools(s("id")?))?),
        "mcp_test_tool" => json!(seq_shell::rt::block_on(api.mcp_test_tool(
            s("id")?,
            s("tool")?,
            p["arguments"].clone()
        ))?),
        "switch" => {
            json!(api.connector_set(s("id")?, s("provider")?, Some(p["enabled"] == true))?)
        }
        "remove" => json!(api.connector_remove(s("id")?)?),
        "plugin_catalog" => json!(api.plugin_catalog()),
        "review" | "install" => {
            // A catalog entry by its id, which `plugin_preview` resolves to the entry's source; else a local folder.
            let dir = match p["catalog"].as_str() {
                Some(id) => {
                    if !seq_shell::catalog::CATALOG.iter().any(|c| c.id == id) {
                        return Err(format!("\"{id}\" is not in the plugin catalog."));
                    }
                    id.to_string()
                }
                None => {
                    let dir = s("path")?;
                    let path = std::path::Path::new(&dir);
                    if !path.is_absolute() || !path.is_dir() {
                        return Err("Pick a local folder".into());
                    }
                    dir
                }
            };
            if method == "review" {
                json!(api.plugin_preview(dir)?)
            } else {
                json!(seq_shell::rt::block_on(api.plugin_install(
                    dir,
                    from_value(p["secrets"].clone()).map_err(e)?
                ))?)
            }
        }
        "uninstall" | "uninstall_plugin" => json!(api.plugin_uninstall(s("id")?)?),
        "files" => files::list(&folder()?)?,
        "turnChanges" => files::turn_changes(
            folder().ok().as_deref(),
            &api.thread_messages(id()?, None, None)?,
        ),
        "changes" => files::changes_kept(&folder()?)?,
        "patch" => files::patch(&folder()?, &s("name")?)?,
        "read" => match files::host(api, &p)? {
            Some(h) => files::read_remote(api, &h, &s("name")?)?,
            None => files::read(&folder()?, &s("name")?)?,
        },
        "owner_folder" => json!(seq_shell::peers::thread_files::owner_folder(
            api,
            id()?,
            &s("machine_key")?
        )),
        "owner_dev_actions" => json!(seq_shell::peers::thread_files::owner_dev_actions(
            api,
            id()?,
            &s("machine_key")?,
            &s("folder")?
        )),
        "machine_models" => json!(seq_shell::peers::thread_files::machine_models(
            api,
            p["thread"].as_str().map(|_| id()).transpose()?,
            &s("machine_key")?
        )),
        "owner_models" => json!(seq_shell::peers::thread_files::owner_models(
            api,
            id()?,
            &s("machine_key")?
        )),
        "thread_file" => files::thread_file(api, &p)?,
        "file_locate" => files::locate(api, &p)?,
        "output_file" => files::output(api, &p)?,
        "output_handler_roots" => {
            let (_, mut roots) = sequence_core::runfolder::own_folders()?;
            roots.extend(
                api.reads(|db| db.project_folders().map_err(e))?
                    .into_iter()
                    .map(std::path::PathBuf::from),
            );
            json!(roots)
        }
        "pasted_picture" => files::pasted_picture(
            api,
            &p,
            seq_shell::peers::thread_files::attachments_dir().as_deref(),
        )?,
        "processes" => json!(api.v2_live_processes(s("thread")?)?),
        "account_signout" | "account_set_url" => {
            connect.registry_change(|| crate::engine::dispatch(api, method, &p))?
        }
        // The background host answers these itself (host.rs); this engine ends with its window.
        m if m.starts_with("phone.") => {
            return Err("Phone access needs the installed app, which keeps Nova running.".into())
        }
        _ => {
            let result = crate::engine::dispatch(api, method, &p)?;
            if matches!(
                method,
                "accounts_set_default"
                    | "accounts_refresh"
                    | "accounts_remove"
                    | "accounts_adopt_login"
                    | "accounts_rename"
            ) {
                crate::usage_watch::notify_accounts_changed();
                api.events.emit("accounts://changed", Value::Null);
            }
            result
        }
    };
    if matches!(
        method,
        "account"
            | "accounts_add"
            | "accounts_remove"
            | "accounts_adopt_login"
            | "accounts_confirm_login"
            | "accounts_recover"
            | "oauth_finish"
            | "provider_install_remove"
            | "provider_program_set"
    ) {
        if let Some(live) = api.live.get() {
            views::refresh_offers(live);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use seq_shell::sidebar::{LastMessage, SidebarSnapshot};
    use serde_json::json;

    #[test]
    fn concurrent_start_and_answer_retries_return_only_the_original_receipts() {
        use crate::room_tests::{call, start, wait};
        let root = tempfile::tempdir().unwrap();
        let app = start(
            root.path(),
            &seq_shell::peers::net::MemNetwork::new(),
            std::sync::Arc::default(),
            "Aster",
        );
        call(&app, "settings.save", json!({"patch":{"added":["codex"]}})).unwrap();
        let request = json!({"operation_id":"start","project":root.path(),"model":"codex", "effort":"","text":"one turn"});
        let send = || call(&app, "send", request.clone()).unwrap();
        let result = std::thread::scope(|scope| {
            let first = scope.spawn(send);
            let second = send();
            assert_eq!(first.join().unwrap(), second);
            second
        });
        let tid = result.as_str().unwrap().parse().unwrap();
        let mut changed = request.clone();
        changed["text"] = json!("different");
        assert!(call(&app, "send", changed).is_err());
        wait(|| {
            app.api
                .store
                .lock()
                .unwrap()
                .messages(tid, 0, 50)
                .unwrap()
                .iter()
                .any(|m| m.role == "user")
        });
        assert_eq!(send(), result);
        let thread = {
            let db = app.api.store.lock().unwrap();
            assert_eq!(
                db.messages(tid, 0, 50)
                    .unwrap()
                    .iter()
                    .filter(|m| m.role == "user")
                    .count(),
                1
            );
            db.create_thread("question", "codex", None).unwrap()
        };
        let run = app.api.runs.run_id(thread, "codex");
        let hub = app.api.hub.clone();
        hub.set_run_mode(&run, sequence_core::approval::Mode::Ask);
        let answer = seq_shell::rt::spawn(async move {
            hub.ask_person(&run, "Write", json!({"path":"sample.txt"}))
                .await
        });
        wait(|| !app.api.approvals_pending().is_empty());
        let id = app.api.approvals_pending()[0].id().to_owned();
        let reply = |op: &str, t: i64| {
            call(
                &app,
                "answer",
                json!({"thread":t.to_string(),"id":id,
            "decision":"deny","operation_id":op}),
            )
        };
        assert!(reply("wrong", tid).is_err());
        assert_eq!(reply("reply", thread).unwrap(), true);
        assert_eq!(
            seq_shell::rt::block_on(answer).unwrap(),
            sequence_core::approval::Decision::Deny
        );
        assert_eq!(reply("reply", thread).unwrap(), true);
        assert!(reply("expired", thread).is_err());
    }

    #[test]
    fn queue_and_rename_commands_share_the_replay_rule() {
        use crate::room_tests::{call, start};
        let root = tempfile::tempdir().unwrap();
        let app = start(
            root.path(),
            &seq_shell::peers::net::MemNetwork::new(),
            std::sync::Arc::default(),
            "Aster",
        );
        let tid = app
            .api
            .store
            .lock()
            .unwrap()
            .create_thread("draft", "codex", None)
            .unwrap();
        let queue = || {
            call(
                &app,
                "queue_add",
                json!({"operation_id":"first", "thread_id":tid,"text":"again"}),
            )
            .unwrap()
        };
        let row = queue();
        assert_eq!(queue(), row);
        assert_eq!(app.api.queue_list(tid).unwrap().len(), 1);
        let name = |op: &str, title: &str| {
            call(
                &app,
                "thread_rename",
                json!({"operation_id":op,"thread_id":tid,"title":title}),
            )
            .unwrap()
        };
        assert_eq!(name("second", "a"), true);
        assert_eq!(name("third", "b"), true);
        crate::room_tests::stop(app);
        let app = start(
            root.path(),
            &seq_shell::peers::net::MemNetwork::new(),
            std::sync::Arc::default(),
            "Aster",
        );
        assert_eq!(
            call(
                &app,
                "thread_rename",
                json!({"operation_id":"second","thread_id":tid,"title":"a"})
            )
            .unwrap(),
            true
        );
        assert_eq!(
            app.api
                .store
                .lock()
                .unwrap()
                .thread(tid)
                .unwrap()
                .unwrap()
                .title,
            "b"
        );
        assert_eq!(
            call(
                &app,
                "queue_add",
                json!({"operation_id":"first","thread_id":tid,"text":"again"})
            )
            .unwrap(),
            row
        );
        assert_eq!(app.api.queue_list(tid).unwrap().len(), 1);
    }

    #[test]
    fn retry_after_lost_reply_keeps_one_steer_and_first_rename() {
        use crate::room_tests::{call, start};
        let root = tempfile::tempdir().unwrap();
        let app = start(
            root.path(),
            &seq_shell::peers::net::MemNetwork::new(),
            std::sync::Arc::default(),
            "Aster",
        );
        call(&app, "settings.save", json!({"patch":{"added":["codex"]}})).unwrap();
        let tid = {
            let db = app.api.store.lock().unwrap();
            let t = db.create_thread("draft", "codex", None).unwrap();
            db.set_status(t, "running").unwrap();
            t
        };
        let send = |op: usize| {
            call(
                &app,
                "send",
                json!({"operation_id":format!("send-{op}"),
            "thread_id":tid.to_string(),"project":root.path(),"model":"","effort":"","text":"again"}),
            )
        };
        let mut times = Vec::new();
        for n in 0..31 {
            let start = std::time::Instant::now();
            assert_eq!(send(n).unwrap(), tid.to_string());
            times.push(start.elapsed());
        }
        times.sort();
        eprintln!("31 accepted send calls, median {:?}", times[15]);
        assert_eq!(send(0).unwrap(), tid.to_string());
        assert_eq!(app.api.queue_list(tid).unwrap().len(), 31);
        let rename = |op: &str, title: &str| {
            call(
                &app,
                "action",
                json!({"operation_id":op,
            "thread":tid.to_string(),"action":{"Rename":title}}),
            )
            .unwrap()
        };
        let first = rename("one", "first");
        rename("two", "second");
        assert_eq!(rename("one", "first"), first);
        assert_eq!(
            app.api
                .store
                .lock()
                .unwrap()
                .thread(tid)
                .unwrap()
                .unwrap()
                .title,
            "second"
        );
    }

    #[test]
    fn send_steers_only_its_own_row_when_another_writer_queues_the_same_words() {
        use crate::room_tests::{call, start};
        use sequence_core::{changes::Change, store::Store};
        let root = tempfile::tempdir().unwrap();
        let app = start(
            root.path(),
            &seq_shell::peers::net::MemNetwork::new(),
            std::sync::Arc::default(),
            "Aster",
        );
        call(&app, "settings.save", json!({"patch":{"added":["codex"]}})).unwrap();
        let writer = Store::open(app.paths.store.join("sequence.db")).unwrap();
        let words = "Same words";
        let threads = ["Draft", "Review"].map(|title| {
            let tid = writer.create_thread(title, "codex", None).unwrap();
            writer.set_status(tid, "running").unwrap();
            writer.queue_add(tid, words).unwrap();
            tid
        });
        // Interleave a second connection after the insert, before send gets its receipt.
        let (tx, rx) = std::sync::mpsc::channel();
        app.api
            .store
            .lock()
            .unwrap()
            .set_change_hook(move |change| {
                let Change::Queue { thread_id } = *change else {
                    return;
                };
                let rows = writer.queue_list(thread_id).unwrap();
                if let [first, ours] = rows.as_slice() {
                    let theirs = writer.queue_add(thread_id, words).unwrap();
                    tx.send((thread_id, [ours.id, first.id, theirs.id]))
                        .unwrap();
                }
            });
        let ready = std::sync::Barrier::new(threads.len());
        let request = |tid: i64| json!({"thread_id":tid.to_string(), "project":root.path(), "model":"", "effort":"", "text":words});
        let send = |tid: i64| {
            ready.wait();
            assert_eq!(call(&app, "send", request(tid)).unwrap(), tid.to_string());
        };
        std::thread::scope(|scope| {
            scope.spawn(|| send(threads[0]));
            send(threads[1]);
        });
        app.api.store.lock().unwrap().set_change_hook(|_| {});
        let expected: std::collections::HashMap<_, _> = rx.try_iter().collect();
        for tid in threads {
            let queue = app.api.queue_list(tid).unwrap();
            assert_eq!(
                queue.iter().map(|q| q.id).collect::<Vec<_>>(),
                expected[&tid],
                "only the bridge's own row moves to the front"
            );
            // A cancelled steer must never claim an identical neighbour.
            assert!(app.api.queue_remove(queue[0].id).unwrap());
            let db = app.api.store.lock().unwrap();
            // A running turn finishes in Done before the steer retries.
            db.set_status(tid, "done").unwrap();
            // Hold the start slot exactly as a concurrent retry can after the turn finishes.
            let start = app.api.runs.reserve_start(tid).unwrap();
            drop(db);
            let retry = |id| {
                let req = serde_json::from_value(request(tid)).unwrap();
                app.api.v2_try_send_queued(req, id).unwrap()
            };
            assert!(!retry(queue[1].id), "a queued neighbour still needs a turn");
            assert!(retry(queue[0].id), "a removed row needs no turn");
            drop(start);
            let req = serde_json::from_value(request(tid)).unwrap();
            assert!(app.api.v2_try_send_queued(req, queue[0].id).unwrap());
            let left = app.api.queue_list(tid).unwrap();
            assert_eq!(
                left.iter().map(|q| q.id).collect::<Vec<_>>(),
                &expected[&tid][1..]
            );
        }
    }

    #[test]
    fn project_checkouts_reads_the_local_remote_on_demand() {
        use crate::room_tests::{call, start};
        let root = tempfile::tempdir().unwrap();
        let app = start(
            root.path(),
            &seq_shell::peers::net::MemNetwork::new(),
            std::sync::Arc::default(),
            "Aster",
        );
        let folder = root.path().join("studio");
        std::fs::create_dir(&folder).unwrap();
        let rows = call(&app, "project", json!({"name":"Studio","path":folder})).unwrap();
        let checkouts = || call(&app, "project_checkouts", json!({})).unwrap();
        assert_eq!(
            checkouts(),
            json!({"projects":[{"name":"Studio","path":folder,"remote":null}]})
        );

        std::fs::create_dir(folder.join(".git")).unwrap();
        std::fs::write(
            folder.join(".git/config"),
            "[remote \"origin\"]\n\turl = https://example.com/Team/Studio.git\n",
        )
        .unwrap();
        assert_eq!(
            checkouts(),
            json!({"projects":[{"name":"Studio","path":folder,"remote":"example.com/team/studio"}]})
        );
        let home = call(&app, "home", json!({})).unwrap();
        assert_eq!(home["projects"], rows);
        assert!(home["projects"][0].get("remote").is_none());
    }

    /// `home` gives each channel and Pilot its newest message, found by the channel's thread or the Pilot's DM.
    #[test]
    fn home_rows_carry_their_newest_message() {
        let mut snap = SidebarSnapshot::default();
        let said = |thread_id, sender_name: &str, preview: &str| LastMessage {
            thread_id,
            message_id: 40,
            sender_name: sender_name.into(),
            preview: preview.into(),
            timestamp: 1_700_000_000_000,
            unread: 2,
        };
        snap.last_messages
            .insert(7, said(7, "Maya", "hi how are you guys"));
        snap.last_messages
            .insert(9, said(9, "Ada", "Shipped the fix."));
        snap.pilot_dm_ids.insert("ada".into(), 9);
        let channels = super::with_last(
            vec![
                json!({"id": "n7", "title": "general"}),
                json!({"id": "n8", "title": "quiet"}),
            ],
            |c| c["id"].as_str()?.strip_prefix('n')?.parse().ok(),
            &snap,
        );
        assert_eq!(
            channels[0]["last"],
            json!({"thread_id": 7, "message_id": 40, "sender_name": "Maya", "preview": "hi how are you guys",
                   "timestamp": 1_700_000_000_000_i64, "unread": 2})
        );
        assert_eq!(channels[0]["title"], "general");
        assert_eq!(channels[1]["last"], json!(null), "no message yet");
        let pilots = super::with_last(
            vec![
                json!({"id": "ada", "name": "Ada"}),
                json!({"id": "wren", "name": "Wren"}),
            ],
            |p| snap.pilot_dm_ids.get(p["id"].as_str()?).copied(),
            &snap,
        );
        assert_eq!(pilots[0]["last"]["preview"], "Shipped the fix.");
        assert_eq!(pilots[1]["last"], json!(null));
    }

    #[test]
    fn inline_references_cannot_read_another_threads_artifact() {
        use crate::room_tests::{call, start};
        let root = tempfile::tempdir().unwrap();
        let app = start(
            root.path(),
            &seq_shell::peers::net::MemNetwork::new(),
            std::sync::Arc::default(),
            "Aster",
        );
        let s = app.api.store.lock().unwrap();
        let own = s.create_thread("Draft", "claude", None).unwrap();
        let other = s.create_thread("Other", "claude", None).unwrap();
        let row = s
            .add_artifact(own, "doc", "Notes", "", "markdown", "markdown", "draft")
            .unwrap();
        drop(s);
        let read = |thread: i64| {
            call(
                &app,
                "artifact",
                json!({"thread":thread.to_string(),"id":row.id}),
            )
        };
        assert_eq!(read(own).unwrap(), "draft");
        assert!(read(other).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn access_probes_a_detected_acp_cli_only_after_add() {
        use crate::{
            boot,
            room_tests::{call, fake_bin},
        };
        use std::{
            fs,
            os::unix::fs::{symlink, PermissionsExt},
        };

        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let cli = dir.join("agy");
        let log = dir.join("agy.log");
        fs::write(&log, "").unwrap();
        // Count every launch, including the version check before the ACP handshake.
        symlink(fake_bin("fake-acp"), dir.join("agy.fake")).unwrap();
        fs::write(
            &cli,
            r#"#!/bin/sh
echo "$*" >> "$0.log"
export FAKE_ACP_MODES=1 FAKE_ACP_CALLS="$0.log"
exec "$0.fake" "$@"
"#,
        )
        .unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
        let path = dir.to_str().unwrap().to_owned();
        let mut registry = sequence_core::providers::builtin_registry();
        registry.providers.retain(|p| p.id == "antigravity");
        let app = boot::boot_with_seqd(
            boot::open_store(boot::Paths {
                store: dir.join("app"),
                data: dir.join("data"),
                home: dir.to_owned(),
                guard_id: None,
            })
            .unwrap(),
            Some(Box::new(move || {
                sequence_core::detect::detect_in(&registry, &path)
            })),
            None,
            dir.join("seqd"),
            false,
        )
        .unwrap();
        let access = |args| call(&app, "access", args).unwrap();
        let save = |hidden| {
            call(
                &app,
                "settings.save",
                json!({"patch":{"added":["antigravity"],"hidden":[hidden]}}),
            )
            .unwrap()
        };
        let launches = || fs::read_to_string(&log).unwrap();
        let fresh = access(json!({"model":"antigravity"}));
        assert_eq!(launches(), "");
        assert!(fresh.is_null());
        save("removed:antigravity");
        let args = json!({"model":"auto","provider":"antigravity"});
        let removed = access(args.clone());
        assert_eq!(launches(), "");
        assert!(removed.is_null());
        // Unreadable choices fail closed without affecting static modes.
        app.api
            .store
            .lock()
            .unwrap()
            .set_kv("desktop.preferences", r#"{"added":true}"#)
            .unwrap();
        assert!(call(&app, "access", args.clone()).is_err());
        assert_eq!(access(json!({"model":"codex"}))["selected"], "full-access");
        assert_eq!(launches(), "");
        // Hiding just the picker row still permits discovery.
        save("antigravity");
        assert_eq!(access(args)["selected"], "code");
        assert_eq!(launches(), "--version\nacp\ninitialize\nsession/new\n");
    }

    /// `access` and `mode` take the composer's provider: a model id another agent also lists (`auto`) reads and keeps
    /// that provider's modes, not a guess from the model.
    #[test]
    fn access_and_mode_follow_the_composers_provider() {
        use crate::room_tests::{call, start};
        let root = tempfile::tempdir().unwrap();
        let app = start(
            root.path(),
            &seq_shell::peers::net::MemNetwork::new(),
            std::sync::Arc::default(),
            "Aster",
        );
        let access = |args| call(&app, "access", args).unwrap();
        let modes = access(json!({"model": "auto", "provider": "codex"}));
        assert_eq!(
            (&modes["provider"], &modes["selected"]),
            (&json!("codex"), &json!("full-access"))
        );
        let thread = app
            .api
            .store
            .lock()
            .unwrap()
            .create_thread("Fix the rail", "claude", None)
            .unwrap()
            .to_string();
        call(
            &app,
            "mode",
            json!({"thread": thread, "model": "auto", "provider": "codex", "mode": "read-only"}),
        )
        .unwrap();
        let picked = access(json!({"thread": thread, "model": "auto", "provider": "codex"}));
        assert_eq!(picked["selected"], "read-only");
        assert_eq!(
            access(json!({"model": "claude"}))["provider"],
            "claude",
            "an older caller names the model alone"
        );
    }
}
