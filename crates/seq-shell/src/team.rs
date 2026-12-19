//! Backend round 2 in the app: project members (D2), the AI teammates they share, group chats with AI teammates, and
//! where a session runs. Thin wrappers over `sequence_core::{members, groupchat, location}`; the `*_in` functions take
//! the store so tests drive them with fakes. A refusal is the core error as JSON text (`{"code":...}`), so the page can
//! tell "coming soon" or "last owner" from a failure.
use crate::{Api, R};
use sequence_core::approval::Mode;
use sequence_core::chatinvites::ChatInvite;
use sequence_core::group::ChatMember;
use sequence_core::groupchat::{self as gc, Reply};
use sequence_core::members::{
    Invite, Loopback, Member, MemberError, MemberTransport, NotSent, Role, SharedAgent,
};
use sequence_core::sync::Mutex;
use sequence_core::teammates::Teammate;
use sequence_core::{AgentSpec, Store};
use serde_json::{json, Value};
use std::sync::LazyLock;

/// Accepts with no relay set are delivered on this machine (TODO(D2-net) in `sequence_core::members`). An invite never
/// takes it: one that stays here reaches nobody (`Api::members_invite`).
pub static NET: LazyLock<Loopback> = LazyLock::new(Loopback::default);

fn coded(x: impl serde::Serialize + std::fmt::Display) -> String {
    crate::json_to_string(&x).unwrap_or_else(|_| x.to_string())
}

pub fn members_list_in(s: &Store, project: &str) -> R<Vec<Member>> {
    s.members(project).map_err(coded)
}

pub fn members_invite_in(
    s: &Store,
    t: &dyn MemberTransport,
    project: &str,
    by: &str,
    invitee: &str,
    role: Option<&str>,
) -> R<Invite> {
    let role = Role::parse(role.unwrap_or("member")).map_err(coded)?;
    // The first person to invite into a project with no members owns it.
    if s.members(project).map_err(coded)?.is_empty() {
        s.ensure_owner(project, by, by).map_err(coded)?;
    }
    s.invite(t, project, by, invitee, role).map_err(coded)
}

/// An invite that never left this computer: `{"code":"not_sent","detail":{"reason":..}}`.
pub fn not_sent(why: NotSent) -> String {
    coded(MemberError::NotSent(why))
}

pub fn members_accept_in(
    s: &Store,
    t: &dyn MemberTransport,
    code: &str,
    me: &str,
    name: Option<&str>,
    share: &[String],
) -> R<Value> {
    let mut agents: Vec<Teammate> = vec![];
    for id in share {
        match s.teammate(id) {
            Ok(Some(a)) => agents.push(a),
            _ => return Err(coded(json!({"code": "no_such_teammate", "detail": id}))),
        }
    }
    let (m, shared) = s
        .accept_invite(t, code, me, name.unwrap_or(me), &agents)
        .map_err(coded)?;
    Ok(json!({ "member": m, "shared": shared }))
}

/// `*_in` with the app's store lock, for the commands below.
fn with<T>(app: &Api, f: impl FnOnce(&Store) -> R<T>) -> R<T> {
    f(&app.store.lock().unwrap())
}

impl Api {
    pub fn members_list(&self, project: String) -> R<Vec<Member>> {
        with(self, |s| members_list_in(s, &project))
    }

    pub fn members_accept(
        &self,
        code: String,
        me: String,
        name: Option<String>,
        share: Option<Vec<String>>,
    ) -> R<Value> {
        with(self, |s| {
            members_accept_in(
                s,
                &*NET,
                &code,
                &me,
                name.as_deref(),
                &share.unwrap_or_default(),
            )
        })
    }

    pub fn members_remove(&self, project: String, by: String, member_id: String) -> R<Member> {
        with(self, |s| {
            s.remove_member(&project, &by, &member_id).map_err(coded)
        })
    }

    pub fn teammates_agents_list(&self, project: String) -> R<Vec<SharedAgent>> {
        with(self, |s| s.shared_agents(&project).map_err(coded))
    }

    pub fn group_add_teammate(
        &self,
        thread_id: i64,
        teammate_id: String,
        by: String,
    ) -> R<Option<ChatMember>> {
        with(self, |s| {
            s.add_thread_teammate(thread_id, &teammate_id, &by)
                .map_err(|x| x.to_string())
        })
    }
    /// Adds Pilot `teammate_id` to chat `chat_id` (a channel) and logs the join in the chat's room
    /// (`Store::add_chat_teammate`). `None` when the store holds no such teammate.
    pub fn chat_add_teammate(
        &self,
        chat_id: String,
        teammate_id: String,
        by: Option<String>,
    ) -> R<Option<ChatMember>> {
        with(self, |s| {
            s.add_chat_teammate(&chat_id, &teammate_id, by.as_deref().unwrap_or("me"))
                .map_err(|x| x.to_string())
        })
    }
}

/// UI wave 3 slice 1: adding a person to a chat invites them (`sequence_core::chatinvites`). They show as invited and
/// are not a member (nothing from the chat reaches them) until they accept. Every change tells the page
/// (`chats://invites` `{ chat_id }`), so the roster and the invites page follow it.
fn invites_changed(app: &Api, chat_id: &str) {
    if let Some(lv) = app.live.get() {
        let _ = lv
            .events
            .send("chats://invites", json!({ "chat_id": chat_id }));
    }
}

impl Api {
    pub fn chat_invite_person(
        &self,
        chat_id: String,
        member: ChatMember,
        by: Option<String>,
    ) -> R<ChatInvite> {
        let inv = with(self, |s| {
            s.invite_chat_person(&chat_id, &member, by.as_deref().unwrap_or("me"))
                .map_err(coded)
        })?;
        invites_changed(self, &chat_id);
        Ok(inv)
    }

    /// Pending invites, oldest first: of one chat, or of every chat (no `chat_id`: the invites page).
    pub fn chat_invites(&self, chat_id: Option<String>) -> R<Vec<ChatInvite>> {
        with(self, |s| s.chat_invites(chat_id.as_deref()).map_err(coded))
    }

    pub fn chat_invite_resend(&self, chat_id: String, member_id: String) -> R<Option<ChatInvite>> {
        let inv = with(self, |s| {
            s.resend_chat_invite(&chat_id, &member_id).map_err(coded)
        })?;
        invites_changed(self, &chat_id);
        Ok(inv)
    }

    pub fn chat_invite_cancel(&self, chat_id: String, member_id: String) -> R<bool> {
        let done = with(self, |s| {
            s.cancel_chat_invite(&chat_id, &member_id).map_err(coded)
        })?;
        invites_changed(self, &chat_id);
        Ok(done)
    }

    /// The invited person's answer, as it reaches this machine: yes makes them a member.
    pub fn chat_invite_answer(
        &self,
        chat_id: String,
        member_id: String,
        accept: bool,
    ) -> R<Option<ChatMember>> {
        let m = with(self, |s| {
            s.answer_chat_invite(&chat_id, &member_id, accept)
                .map_err(coded)
        })?;
        invites_changed(self, &chat_id);
        Ok(m)
    }
}

/// A member run's permission mode: a Pilot on full autonomy runs like the Skip it is (T55: its
/// runs approve on their own, whatever the chat's switch), and every other member is held to the
/// chat's mode under its own setup's ceiling.
fn member_mode(hub: &sequence_core::approval::ApprovalHub, t: &Teammate) -> Mode {
    if t.pilot.permission == Some(sequence_core::pilots::Permission::FullAutonomy) {
        Mode::Skip
    } else {
        sequence_core::profiles::effective_mode(hub.mode(), t.approval)
    }
}

/// The model and effort `t` runs on in chat `chat`: a Pilot's profile's (Wren on her Codex model
/// in a channel too, not the CLI's default); a plain agent's (no profile, so no model of its own) as picked in this chat.
pub fn turn_model(s: &Store, chat: &str, t: &Teammate) -> Option<gc::MemberModel> {
    // A model asked and picked in this chat (the channel's ask card) comes before the profile's.
    for key in [format!("mate:{}", t.id), format!("tm:{}", t.id)] {
        if let Some(m) = s.member_model(chat, &key) {
            return Some(m);
        }
    }
    match &t.model {
        Some(model) => Some(gc::MemberModel {
            model: model.clone(),
            effort: t.effort.clone(),
        }),
        None => s.member_model(chat, &t.id),
    }
}

/// A group turn on a locked store; the lock is held for each store step, never while a teammate runs.
pub async fn group_turn_in(
    store: &Mutex<Store>,
    thread_id: i64,
    from: &str,
    text: &str,
    spec: impl Fn(&Teammate, &str) -> AgentSpec,
) -> R<Vec<Reply>> {
    gc::group_turn_with(|f| f(&store.lock().unwrap()), thread_id, from, text, spec)
        .await
        .map_err(|x| x.to_string())
}

/// What a group chat turn streams to the window: the member (`tm:<id>` or `mate:<id>`) and one event of its run.
pub type MemberEmit = std::sync::Arc<dyn Fn(&str, sequence_core::AgentEvent) + Send + Sync>;

/// The Pilots answering in a channel now, by store (`Arc::as_ptr` of an Api's store): pilot id, the thread the turn
/// runs in and its chat. Nothing of it is stored: a turn that ends, fails or is stopped takes its entry away.
static TURNING: LazyLock<Mutex<Vec<Answering>>> = LazyLock::new(Mutex::default);

/// One entry of [`TURNING`]: the store, the pilot, the thread and the chat.
type Answering = (usize, String, i64, String);

/// The Pilots answering in a channel of the store at `store` now: pilot id, thread id and chat id.
pub(crate) fn turning(store: usize) -> Vec<(String, i64, String)> {
    TURNING
        .lock()
        .unwrap()
        .iter()
        .filter(|e| e.0 == store)
        .map(|e| (e.1.clone(), e.2, e.3.clone()))
        .collect()
}

/// A channel turn's entry in [`TURNING`]: the Pilot answering now, gone when the turn ends however it ends, and the
/// pilots' status sent again at each change (the sidebar shows a Pilot working, then Idle).
struct Turning<'a> {
    api: &'a Api,
    thread: i64,
    chat: String,
}

impl Turning<'_> {
    fn set(&self, pilot: Option<&str>) {
        let key = std::sync::Arc::as_ptr(&self.api.store) as usize;
        {
            let mut all = TURNING.lock().unwrap();
            all.retain(|e| !(e.0 == key && e.2 == self.thread));
            if let Some(c) = pilot {
                all.push((key, c.to_string(), self.thread, self.chat.clone()));
            }
        }
        let _ = self.api.pilots_refresh();
    }
}

impl Drop for Turning<'_> {
    fn drop(&mut self) {
        self.set(None);
    }
}

/// A group chat member's reply, started the way every other turn starts (#547): on the Session engine, the run judged by
/// the hub (the member's mode, the guardrails, the Pilot's own setup), on the thread's account with the harness tools,
/// its events to the window under the member's mark. A member that cannot start there refuses in one plain line,
/// stored as its error row: never a process the hub does not see.
struct SessionRunner<'a> {
    api: &'a Api,
    live: Option<std::sync::Arc<crate::live::Live>>,
    thread: i64,
    chat: String,
    /// The thread's project folder, resolved; none when it names no folder that exists.
    folder: Option<String>,
    /// The sidebar reads the member as working from its start until the next one (or the turn's end) takes its place.
    turning: Turning<'a>,
    /// Each Pilot answering in a room this turn and its own chat, which keeps its run (`own_chat`).
    own: Mutex<Vec<(String, i64)>>,
    /// The thread's own agent's turn in its own chat: what its send planned (`Api::own_turn`), for its run.
    own_turn: Mutex<Option<crate::context_handoff::OwnRun>>,
}

impl gc::MemberRunner for SessionRunner<'_> {
    async fn run<'a>(
        &'a self,
        t: &'a Teammate,
        prompt: &'a str,
        on: &'a (dyn Fn(&sequence_core::AgentEvent) + Sync),
    ) -> Result<String, gc::TurnError> {
        self.turning.set(Some(&t.id));
        // Taken before any way out: each one settles a handoff its agent never took (dropped on a stop's abort too).
        let mut own_turn = self
            .own_turn
            .lock()
            .unwrap()
            .take_if(|o| o.own.member == t.id);
        use crate::context_handoff::{OwnRun, Unsent};
        fn unsent(o: &Option<OwnRun>, why: Unsent) {
            if let Some(o) = o {
                o.unsent(why);
            }
        }
        let own = self
            .own
            .lock()
            .unwrap()
            .iter()
            .find(|(k, _)| *k == t.id)
            .map(|x| x.1);
        let (agent, hub) = (t.agent.as_str(), &self.api.hub);
        let Some(lv) = self.live.clone() else {
            let line = "the run engine has not started. Restart the app, then send again.";
            unsent(&own_turn, Unsent::Refused(line));
            return Err(gc::TurnError::Spawn(line.into()));
        };
        let found = lv.detected().into_iter().find(|d| d.kind == agent);
        let Some(program) = found.map(|d| d.path) else {
            let missing = format!("{agent} is not installed or not signed in on this computer. Install it or sign in, then send again.");
            let line = crate::turn::not_connected(agent).unwrap_or(missing);
            unsent(&own_turn, Unsent::Refused(&line));
            return Err(gc::TurnError::Spawn(line));
        };
        if !seq_providers::chat_runnable(agent) {
            let product = sequence_core::brand::PRODUCT;
            let line = format!("{product} cannot run {agent} in a chat yet.");
            unsent(&own_turn, Unsent::Refused(&line));
            return Err(gc::TurnError::Spawn(line));
        }
        let run_id = own_turn.as_ref().map_or_else(
            || self.api.runs.run_id(self.thread, agent),
            |o| o.own.run.clone(),
        );
        // The chat's workspace policy bars this agent (lane p7); a barred teammate, and every one while
        // the policy cannot be read, refuses before its session starts.
        let barred = sequence_core::workspace_rules::agent_barred(
            &self.api.store.lock().unwrap(),
            self.thread,
            agent,
        );
        if let Some(why) = barred {
            unsent(&own_turn, Unsent::Refused(&why));
            return Err(gc::TurnError::Spawn(why));
        }
        hub.set_run_mode(&run_id, member_mode(hub, t));
        crate::live::apply_guardrails(hub, &self.api.store.lock().unwrap(), &run_id);
        crate::live::apply_setup(hub, &self.api.store.lock().unwrap(), &run_id, t);
        if let Some(dir) = &self.folder {
            hub.set_run_root(&run_id, dir.into());
            crate::live::set_run_scratch_for(hub, &run_id, agent, std::path::Path::new(dir));
        }
        let chosen = turn_model(&self.api.store.lock().unwrap(), &self.chat, t);
        let extra = chosen
            .map(|m| m.args_in(&Api::run_models_for(Some(&lv)), agent))
            .unwrap_or_default();
        let mate = crate::teammates::MateRun {
            teammate: t.id.clone(),
            project: self.folder.clone(),
            chat: Some(self.thread),
        };
        crate::teammates::bind_run(&run_id, mate);
        let _bound = Bound(self.api, run_id.clone());
        let _active = crate::live::ACTIVE.begin(agent);
        let folder = self.folder.clone().map(Into::into);
        let opened = lv
            .open_member(agent, program, self.thread, &run_id, &t.id, extra, folder)
            .await;
        match opened {
            Err(why) => {
                unsent(&own_turn, Unsent::NoStart(&why));
                Err(gc::TurnError::Spawn(crate::turn::start_failure(
                    agent, &why,
                )))
            }
            Ok(opened) => {
                let resumed = opened.resumed || opened.warm;
                let (session, prompt) = match own_turn.as_mut() {
                    Some(o) => {
                        let (session, prompt, mark) = crate::context_handoff::own_open(
                            &self.api.store,
                            self.thread,
                            &o.own,
                            opened.session,
                            resumed,
                            prompt,
                        );
                        o.mark = Some(mark);
                        (session, prompt)
                    }
                    None => (opened.session, prompt.to_string()),
                };
                // A coding thread keeps the run inline as it goes, as a one-on-one turn does (`keeps_run_here`).
                // Under its member id in this chat (`mate:<id>`), as its reply row is stored.
                let by = {
                    let s = self.api.store.lock().unwrap();
                    let here = own.is_none() && gc::keeps_run_inline(&s, self.thread);
                    let members = s.chat_members(&self.chat).unwrap_or_default();
                    let member = members.into_iter().find(|m| {
                        m.id == t.id || gc::member_teammate(&m.id) == Some(t.id.as_str())
                    });
                    here.then(|| member.map_or_else(|| t.id.clone(), |m| m.id))
                };
                let by = by.as_deref();
                let reply = self
                    .drive(&lv, session, agent, &run_id, &prompt, own, by, on)
                    .await;
                // Dropped here, `own_turn` settles a handoff the run never delivered.
                Ok(reply)
            }
        }
    }

    fn own_chat(&self, s: &Store, m: &ChatMember, t: &Teammate) -> Option<i64> {
        gc::member_teammate(&m.id)?;
        let room = s.thread(self.thread).ok().flatten()?;
        if t.device.is_some() || !gc::is_room(&room.kind) {
            return None;
        }
        let id = crate::dm::open(s, t, self.folder.as_deref()).ok()?;
        let mut own = self.own.lock().unwrap();
        own.retain(|(k, _)| *k != t.id);
        own.push((t.id.clone(), id));
        Some(id)
    }

    fn keeps_run_here(&self, s: &Store, thread_id: i64) -> bool {
        gc::keeps_run_inline(s, thread_id)
    }
}

/// A member run's bookkeeping (its Stop handle, whose teammate it is), undone however the reply ends: also when the
/// turn is stopped by dropping it.
struct Bound<'a>(&'a Api, String);

impl Drop for Bound<'_> {
    fn drop(&mut self) {
        self.0.runs.finish(&self.1);
        crate::teammates::unbind_run(&self.1);
    }
}

impl SessionRunner<'_> {
    /// One reply on `session`: the hub hears its questions (`drive_outcome` attaches the run), each event goes to `on` as
    /// it comes (and is kept in the Pilot's `own` chat when it answers in a room, or in this thread under member `here`
    /// when it answers in a coding thread), and a Stop of the run reaches it. The reply text, however the run ended (its
    /// end event says how).
    #[allow(clippy::too_many_arguments)]
    async fn drive(
        &self,
        lv: &std::sync::Arc<crate::live::Live>,
        session: Box<dyn seq_providers::Session>,
        agent: &str,
        run_id: &str,
        prompt: &str,
        own: Option<i64>,
        here: Option<&str>,
        on: &(dyn Fn(&sequence_core::AgentEvent) + Sync),
    ) -> String {
        let guard = lv.run_guard(run_id);
        let (tx, mut rx) = tokio::sync::mpsc::channel(256);
        let (stop, stopped) = tokio::sync::oneshot::channel();
        self.api.runs.register(run_id, self.thread, stop);
        let (id, ask) = (run_id.to_string(), prompt.to_string());
        // Failover reaches a chat's agent as it does a one-to-one turn: with it on for the folder, a limit moves the reply
        // to the next agent.
        let failover_on = self
            .api
            .store
            .lock()
            .unwrap()
            .failover_enabled(&crate::project_key(self.folder.clone()))
            .unwrap_or(false);
        let failover =
            failover_on.then(|| lv.failover(self.thread, vec![], vec![], prompt.to_string()));
        let drive = lv.drive_outcome(session, agent, self.thread, id, ask, failover, tx, stopped);
        tokio::pin!(drive);
        // The reply's records, as a one-to-one turn keeps them: its usage under its session, and how it ended.
        let (mut session, mut model) = (String::new(), String::new());
        let mut seen = |ev: &sequence_core::AgentEvent| {
            if let sequence_core::AgentEvent::Session {
                session_id,
                model: m,
            } = ev
            {
                session.clone_from(session_id);
                model.clone_from(m);
            }
            lv.note_member_usage(run_id, self.thread, agent, &session, &model, ev);
            // A lost sign-in reads as on every other turn: the plain line, the provider's words under it.
            let signed = match ev {
                sequence_core::AgentEvent::Error { message } => {
                    crate::turn::auth_error(agent, message)
                        .map(|message| sequence_core::AgentEvent::Error { message })
                }
                _ => None,
            };
            let ev = signed.as_ref().unwrap_or(ev);
            // The move is said in the thread, where it stays: the agent that stopped, why, and who carries on.
            if let sequence_core::AgentEvent::Failover { to, note, .. } = ev {
                let line = if note.trim().is_empty() {
                    crate::agents::handoff_row(to)
                } else {
                    note.clone()
                };
                let kept = self.api.store.lock().unwrap().add_message(
                    self.thread,
                    "system",
                    "system",
                    &line,
                );
                if let Err(x) = kept {
                    eprintln!("[team] {agent}: the failover line was not kept: {x}");
                }
            }
            if let Some(own) = own {
                if let Err(x) = self.api.store.lock().unwrap().keep_event(own, ev) {
                    eprintln!(
                        "[team] {agent}: a step of its run was not kept in its own chat: {x}"
                    );
                }
            }
            if let Some(by) = here {
                if let Err(x) = lv.keep_member_event(self.thread, run_id, by, ev) {
                    eprintln!("[team] {agent}: a step of its run was not kept in the thread: {x}");
                }
            }
            on(ev);
        };
        let (text, outcome) = loop {
            tokio::select! {
                Some(ev) = rx.recv() => seen(&ev),
                done = &mut drive => break done,
            }
        };
        while let Ok(ev) = rx.try_recv() {
            seen(&ev);
        }
        guard.finish().await;
        if here.is_some() {
            lv.member_run_ended(self.thread, run_id);
        }
        lv.note_member_end(self.thread, &outcome);
        text
    }
}

impl Api {
    /// Person `from`'s message to group chat `chat_id`, whose turns run in `thread_id`: each agent it calls on (an
    /// @mention, or `to`: a reply to one's message, Work on this; in a direct chat its one agent) answers in turn
    /// (`groupchat::chat_turn_run`) on the Session engine ([`SessionRunner`]), in the thread's folder, and every event
    /// of their runs goes to `emit` with the member's id as it comes. A message that calls on nobody is only posted.
    /// A thread with no folder works in `default` (the app's `default_folder`) and keeps it as its project, as a
    /// one-to-one chat's turn does: never the process's working folder, which is `/` for an app opened from Finder or
    /// the Dock, where no agent may run (issue 1169).
    #[allow(clippy::too_many_arguments)]
    pub async fn group_chat_turn(
        &self,
        chat_id: String,
        thread_id: i64,
        from: String,
        text: String,
        to: Vec<String>,
        emit: MemberEmit,
        default: impl FnOnce() -> Option<String>,
    ) -> R<Vec<Reply>> {
        let store = self.store.clone();
        let project = store.lock().unwrap().thread(thread_id).ok().flatten();
        let project = project.and_then(|t| t.project).filter(|p| !p.is_empty());
        let folder = project
            .or_else(|| {
                let f = default()?;
                let _ = self.thread_set_project(thread_id, Some(f.clone()));
                Some(f)
            })
            .and_then(|p| std::fs::canonicalize(p).ok())
            .filter(|p| p.is_dir())
            .map(|p| p.to_string_lossy().into_owned());
        // The thread's own agent decides at send as a one-to-one turn does (docs/CORE-API.md "Context handoff"). When not
        // even the frame fits, the message is kept under the row that says why, and nothing runs.
        let own_turn = match self.own_turn(&chat_id, thread_id, &to, &text) {
            Ok(own) => own,
            Err(why) => {
                let _ =
                    gc::begin_chat_turn(&store.lock().unwrap(), &chat_id, thread_id, &from, &text);
                return Err(why);
            }
        };
        let runner = SessionRunner {
            api: self,
            live: self.live.get().cloned(),
            thread: thread_id,
            chat: chat_id.clone(),
            folder,
            turning: Turning {
                api: self,
                thread: thread_id,
                chat: chat_id.clone(),
            },
            own: Default::default(),
            own_turn: Mutex::new(
                own_turn
                    .zip(self.live.get().cloned())
                    .map(|(o, lv)| crate::context_handoff::OwnRun::new(o, lv, thread_id)),
            ),
        };
        let out = gc::chat_turn_run(
            |f| f(&store.lock().unwrap()),
            &chat_id,
            thread_id,
            &from,
            &text,
            &to,
            runner,
            |m, e| emit(&m.id, e.clone()),
        )
        .await
        .map_err(|x| x.to_string())?;
        self.roll_summary_later(thread_id);
        self.learn_facts_later(thread_id);
        Ok(out)
    }

    /// The person's post in a handoff thread, then the peer's answer there, now (still-open S7b,
    /// `groupchat::handoff_reply_run`): it runs on the Session engine in the channel's folder, its events go to `emit`
    /// under its member id, and its line is stored in the handoff thread. The post is refused as `handoff_post` refuses
    /// it (blank, or not a handoff's thread), and then nothing runs.
    pub async fn handoff_send(&self, thread_id: i64, text: String, emit: MemberEmit) -> R<Reply> {
        let h = self.handoff_thread(thread_id).map_err(|x| x.message)?;
        self.handoff_post(thread_id, &text).map_err(|x| x.message)?;
        let store = self.store.clone();
        let chat = gc::chat_id_of(h.parent_id);
        let folder = store
            .lock()
            .unwrap()
            .thread(h.parent_id)
            .ok()
            .flatten()
            .and_then(|t| t.project)
            .filter(|p| !p.is_empty())
            .and_then(|p| std::fs::canonicalize(p).ok())
            .filter(|p| p.is_dir())
            .map(|p| p.to_string_lossy().into_owned());
        let runner = SessionRunner {
            api: self,
            live: self.live.get().cloned(),
            thread: thread_id,
            chat: chat.clone(),
            folder,
            turning: Turning {
                api: self,
                thread: thread_id,
                chat,
            },
            own: Default::default(),
            own_turn: Default::default(),
        };
        gc::handoff_reply_run(
            |f| f(&store.lock().unwrap()),
            thread_id,
            runner,
            |m, e| emit(&m.id, e.clone()),
        )
        .await
        .map_err(|x| x.to_string())
    }

    /// After a turn, in the background: a long chat's summary rolls forward on the cheap model (the connected agents'
    /// small pick, `naming::title_run`), else on the thread's own agent. Nobody waits on it.
    fn roll_summary_later(&self, thread_id: i64) {
        let Some((program, account, args)) = self.summary_run(thread_id) else {
            return;
        };
        let store = self.store.clone();
        let live = self.live.get().cloned();
        tokio::spawn(async move {
            roll_summary(
                live.as_deref(),
                &store,
                thread_id,
                program,
                account,
                args,
                false,
            )
            .await
        });
    }

    /// After a turn, in the background: what the new exchange leaves is kept as facts (`facts::learn`), on the cheap
    /// model a dream runs on and never a costly one. Nobody waits on it; the Memory page hears when facts changed.
    fn learn_facts_later(&self, thread_id: i64) {
        let Some(lv) = self.live.get().cloned() else {
            return;
        };
        let Some(cheap) = lv.cheap() else {
            return;
        };
        let store = self.store.clone();
        tokio::spawn(async move {
            let learned =
                crate::facts::learn(&store, thread_id, cheap, crate::facts::FACTS_WAIT).await;
            if learned.is_some_and(|l| l != Default::default()) {
                lv.events.emit(
                    sequence_core::memapi::EVENT,
                    serde_json::json!({ "facts": thread_id }),
                );
            }
        });
    }

    /// The model a summary runs on: the connected agents' small pick (`naming::title_run`), else the thread's agent.
    fn summary_run(
        &self,
        thread_id: i64,
    ) -> Option<(std::path::PathBuf, seq_providers::AccountEnv, Vec<String>)> {
        let lv = self.live.get().cloned()?;
        let kinds: Vec<String> = lv.run_agents();
        let own = || {
            let t = self
                .store
                .lock()
                .unwrap()
                .thread(thread_id)
                .ok()
                .flatten()?;
            Some((t.agent, vec![]))
        };
        let (agent, args) = crate::naming::title_run(&kinds)
            .map(|(a, args)| (a.to_string(), args))
            .or_else(own)?;
        let program = lv.program_for(&agent)?;
        Some((program, lv.account_for(thread_id, &agent), args))
    }

    /// /compact: the thread's summary rolls now over every line it does not cover yet, on the summary model; the number
    /// of lines it then covers. An error is one plain line (nothing new, no agent to ask, no answer).
    pub async fn compact_chat(&self, thread_id: i64) -> Result<usize, String> {
        let (program, account, args) = self
            .summary_run(thread_id)
            .ok_or("No agent is connected to write the summary.")?;
        if !roll_summary(
            self.live.get().map(AsRef::as_ref),
            &self.store,
            thread_id,
            program,
            account,
            args,
            true,
        )
        .await
        {
            let covered = self
                .store
                .lock()
                .unwrap()
                .summary_lines(thread_id)
                .unwrap_or(0);
            return Err(if covered > 0 {
                format!("Already summarised up to {covered} lines.")
            } else {
                "Nothing to summarise yet.".into()
            });
        }
        self.store
            .lock()
            .unwrap()
            .summary_lines(thread_id)
            .map_err(|e| e.to_string())
    }

    /// G: assign an automation or research item to a teammate (`mate:<id>`) shared in the project.
    pub fn control_assign_mate(
        &self,
        project: String,
        item_id: String,
        by: String,
        mate: String,
    ) -> R<sequence_core::control::ControlItem> {
        with(self, |s| {
            s.control_assign_mate(&project, &item_id, &by, &mate)
                .map_err(|e| e.to_string())
        })
    }

    /// G: run an assigned control task as the teammate's turn in a new project thread, on the Session
    /// engine like a group chat member's reply (#595): the hub judges its tool calls under the
    /// member's mode, and no run engine started means the task refuses instead of running unjudged.
    pub async fn control_run_mate(&self, project: String, item_id: String, by: String) -> R<Value> {
        let store = self.store.clone();
        let live = self.live.get().cloned();
        let folder = std::fs::canonicalize(&project)
            .ok()
            .filter(|p| p.is_dir())
            .map(|p| p.to_string_lossy().into_owned());
        let (thread_id, reply) = sequence_core::mate_tasks::run_mate_task_run(
            |f| f(&store.lock().unwrap()),
            &project,
            &item_id,
            &by,
            |thread| SessionRunner {
                api: self,
                live: live.clone(),
                thread,
                chat: gc::chat_id_of(thread),
                folder: folder.clone(),
                turning: Turning {
                    api: self,
                    thread,
                    chat: gc::chat_id_of(thread),
                },
                own: Default::default(),
                own_turn: Default::default(),
            },
        )
        .await
        .map_err(|e| e.to_string())?;
        Ok(json!({ "thread_id": thread_id, "reply": reply }))
    }
}

/// How long a summary may take (in the background: nobody waits on it).
pub const SUMMARY_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// Rolls `thread_id`'s summary forward once it is due ([`Store::summary_due`]): `program`, started with `args` (the
/// cheap model's flags), is asked in an empty folder at Sequence's strictest mode (`naming::ask_raw`) and its answer is
/// stored. False when nothing was due or the model gave nothing (the next turn tries again). `force` (/compact) rolls
/// whatever is not covered yet, now ([`Store::summary_due_with`]).
pub async fn roll_summary(
    live: Option<&crate::live::Live>,
    store: &sequence_core::sync::Mutex<Store>,
    thread_id: i64,
    program: std::path::PathBuf,
    account: seq_providers::AccountEnv,
    args: Vec<String>,
    force: bool,
) -> bool {
    let due = store
        .lock()
        .unwrap()
        .summary_due_with(thread_id, force)
        .ok()
        .flatten();
    let Some((prompt, upto)) = due else {
        return false;
    };
    if !crate::naming::may_read(
        &store.lock().unwrap_or_else(|e| e.into_inner()),
        thread_id,
        &account,
    ) {
        return false;
    }
    let Some(text) =
        crate::naming::ask_on(live, program, account, args, &prompt, SUMMARY_WAIT).await
    else {
        return false;
    };
    let rolled = gc::Rolling {
        upto,
        text: text.trim().to_string(),
    };
    store
        .lock()
        .unwrap()
        .set_chat_summary(thread_id, &rolled)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(tag: &str) -> Store {
        let d = std::env::temp_dir().join(format!("seq-team-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Store::open(d.join("sequence.db")).unwrap()
    }
    /// A long thread keeps a rolling summary made by a cheap model. Nothing is asked until the lines
    /// older than the recent ones pass the threshold; then the fake Claude's answer is stored, covering up to the last
    /// older line, and the next turn has nothing more to roll.
    #[tokio::test]
    async fn a_long_chat_rolls_its_summary_on_the_cheap_model() {
        let fake = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let account = || seq_providers::AccountEnv {
            provider: "claude".into(),
            ..Default::default()
        };
        let s = store("summary");
        let t = s.create_thread("launch", "claude", None).unwrap();
        let line = |i: usize| {
            format!(
                "line {i}: {}",
                "the signup page needs a shorter form ".repeat(20)
            )
        };
        let mut ids = vec![];
        for i in 0..50 {
            ids.push(
                s.add_message_by(t, "user", "text", &line(i), Some("me"))
                    .unwrap(),
            );
        }
        let s = Mutex::new(s);
        assert!(
            !roll_summary(None, &s, t, fake.clone(), account(), vec![], false).await,
            "ten older lines are under the threshold"
        );
        assert!(s.lock().unwrap().chat_summary(t).is_none());
        for i in 50..120 {
            ids.push(
                s.lock()
                    .unwrap()
                    .add_message_by(t, "user", "text", &line(i), Some("me"))
                    .unwrap(),
            );
        }
        assert!(
            roll_summary(None, &s, t, fake.clone(), account(), vec![], false).await,
            "eighty older lines roll the summary"
        );
        let r = s.lock().unwrap().chat_summary(t).expect("stored");
        assert_eq!(
            r.upto,
            ids[120 - gc::HISTORY_LINES as usize - 1],
            "it covers up to the last line before the recent ones"
        );
        assert!(
            r.text.contains("got: Summarise this team chat"),
            "the fake model's answer: {}",
            r.text
        );
        assert!(
            !roll_summary(None, &s, t, fake.clone(), account(), vec![], false).await,
            "nothing new to roll"
        );
        // /compact: two new lines are far under the threshold, and forced they roll now, the recent ones with them.
        for i in 120..122 {
            s.lock()
                .unwrap()
                .add_message_by(t, "user", "text", &format!("short {i}"), Some("me"))
                .unwrap();
        }
        assert!(
            !roll_summary(None, &s, t, fake.clone(), account(), vec![], false).await,
            "not due on their own"
        );
        assert!(
            roll_summary(None, &s, t, fake.clone(), account(), vec![], true).await,
            "forced"
        );
        assert_eq!(
            s.lock().unwrap().summary_lines(t).unwrap(),
            122,
            "every line is covered"
        );
        let r = s.lock().unwrap().chat_summary(t).expect("stored");
        assert!(
            r.text.contains("short 121"),
            "the forced ask carried the recent lines: {}",
            r.text
        );
        assert!(
            !roll_summary(None, &s, t, fake, account(), vec![], true).await,
            "nothing new to roll, even forced"
        );
    }

    /// A chat a friend wrote in rolled its summary through whatever cheap agent was connected, in full auto with tools
    /// that read: a friend's words could steer it. Now such a chat rolls only on Claude, which runs it with no tool, and
    /// on any other agent it is not rolled. Control: the person's own chat rolls on Codex as before.
    #[tokio::test]
    async fn a_chat_with_a_friends_words_rolls_its_summary_only_on_claude() {
        let fake = |name: &str| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/fake-bins")
                .join(name)
                .with_extension(if cfg!(windows) { "cmd" } else { "" })
        };
        let account = |provider: &str| seq_providers::AccountEnv {
            provider: provider.into(),
            ..Default::default()
        };
        let line = |i: usize| {
            format!(
                "line {i}: {}",
                "the signup page needs a shorter form ".repeat(20)
            )
        };
        let s = store("summary-friend");
        let (own, shared) = (
            s.create_thread("own", "codex", None).unwrap(),
            s.create_thread("shared", "codex", None).unwrap(),
        );
        s.create_chat(&format!("n{shared}"), "shared").unwrap();
        s.add_chat_member(
            &format!("n{shared}"),
            &sequence_core::group::ChatMember::person("k-friend", "Sam"),
        )
        .unwrap();
        for i in 0..120 {
            s.add_message_by(own, "user", "text", &line(i), Some("me"))
                .unwrap();
            let who = if i == 3 { "k-friend" } else { "me" };
            s.add_message_by(shared, "user", "text", &line(i), Some(who))
                .unwrap();
        }
        let s = Mutex::new(s);
        let codex = || (fake("fake-codex"), account("codex"));
        assert!(
            roll_summary(None, &s, own, codex().0, codex().1, vec![], false).await,
            "control: the person's own chat rolls on Codex"
        );
        assert!(
            !roll_summary(None, &s, shared, codex().0, codex().1, vec![], false).await,
            "a friend's words went through Codex"
        );
        assert!(s.lock().unwrap().chat_summary(shared).is_none());
        assert!(
            roll_summary(
                None,
                &s,
                shared,
                fake("fake-claude"),
                account("claude"),
                vec![],
                false
            )
            .await,
            "Claude, with no tool, rolls it"
        );
    }

    fn mate(id: &str, name: &str) -> Teammate {
        serde_json::from_value(json!({"id": id, "name": name, "agent": "claude"})).unwrap()
    }

    /// A Pilot on full autonomy runs its member turns like the Skip it is (T55: the chat's switch
    /// never raises a card for its runs): the hub judges the run as Skip and approves on its own,
    /// so the chat never stalls on a permission prompt. Every other member is judged in the chat's
    /// mode under its own setup's ceiling (the Grokbot report, Nov 7 2026).
    #[test]
    fn a_full_autonomy_pilots_member_run_is_judged_skip_by_the_hub() {
        let (ask, _a) = sequence_core::approval::ApprovalHub::new(Mode::Ask);
        let full: Teammate = serde_json::from_value(json!({"id": "grokbot", "name": "Grokbot",
            "agent": "claude", "permission": "full_autonomy"}))
        .unwrap();
        assert_eq!(member_mode(&ask, &full), Mode::Skip);
        let plain = mate("ada", "Ada");
        assert_eq!(member_mode(&ask, &plain), Mode::Ask);
        // The person's own Skip switch carries to its members too.
        let (skip, _s) = sequence_core::approval::ApprovalHub::new(Mode::Skip);
        assert_eq!(member_mode(&skip, &plain), Mode::Skip);
        // And a pilot's own ceiling still caps the switch.
        let capped: Teammate = serde_json::from_value(json!({"id": "wren", "name": "Wren",
            "agent": "codex", "approval": "ask"}))
        .unwrap();
        assert_eq!(member_mode(&skip, &capped), Mode::Ask);
    }

    /// A Pilot in a channel runs on its own profile's model and effort (Wren is on a Codex model);
    /// a plain agent on its pick in the chat, else the CLI's default.
    #[test]
    fn a_pilot_in_a_channel_runs_on_its_profiles_model() {
        let s = store("pilot-model");
        let wren: Teammate =
            serde_json::from_value(json!({"id": "wren", "name": "Wren", "agent": "codex",
            "model": "gpt-6-luna", "effort": "high"}))
            .unwrap();
        s.put_teammate(&wren).unwrap();
        let t = s.create_thread("hi", "claude", None).unwrap();
        let chat = gc::chat_id_of(t);
        s.add_thread_person(t, "me", "Ana").unwrap();
        s.add_thread_teammate(t, "wren", "me").unwrap();
        let (_, mate) = s.chat_agents(&chat, t).unwrap().into_iter().next().unwrap();
        let m = turn_model(&s, &chat, &mate).expect("the profile's model");
        assert_eq!(
            (m.model.as_str(), m.effort.as_deref()),
            ("gpt-6-luna", Some("high"))
        );
        let codex = ChatMember::agent(
            "codex",
            "Codex",
            "codex",
            sequence_core::group::AgentOrigin::AddedBy { by: "me".into() },
        );
        s.add_chat_member(&chat, &codex).unwrap();
        let (_, plain) = s.chat_agents(&chat, t).unwrap().into_iter().nth(1).unwrap();
        assert_eq!(
            turn_model(&s, &chat, &plain),
            None,
            "a plain agent with no pick runs on its default"
        );
    }

    fn fake() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-agent")
            .with_extension(if cfg!(windows) { "cmd" } else { "" })
    }

    #[test]
    fn invite_makes_the_first_owner_accept_shares_and_refusals_are_coded() {
        let s = store("members");
        let net = Loopback::default();
        s.put_teammate(&mate("ada", "Ada")).unwrap();
        let inv = members_invite_in(&s, &net, "p", "max", "kim", None).unwrap();
        assert_eq!(members_list_in(&s, "p").unwrap()[0].role, Role::Owner);
        let ok =
            members_accept_in(&s, &net, &inv.code, "kim", Some("Kim"), &["ada".into()]).unwrap();
        assert_eq!(ok["member"]["role"], "member");
        assert_eq!(ok["shared"][0]["teammate"]["name"], "Ada");
        let err = members_accept_in(&s, &net, &inv.code, "x", None, &[]).unwrap_err();
        let v: Value = crate::json_from_str(&err).unwrap();
        assert_eq!(v["code"], "invite_closed");
        let err = members_invite_in(&s, &net, "p", "max", "z", Some("king")).unwrap_err();
        assert_eq!(
            crate::json_from_str::<Value>(&err).unwrap()["code"],
            "bad_role"
        );
        let err = members_accept_in(&s, &net, "inv_x", "x", None, &["nope".into()]).unwrap_err();
        assert_eq!(
            crate::json_from_str::<Value>(&err).unwrap()["code"],
            "no_such_teammate"
        );
    }

    #[tokio::test]
    async fn a_group_turn_on_the_locked_store_runs_fake_teammates_in_one_thread() {
        let s = store("group");
        s.put_teammate(&mate("ada", "Ada")).unwrap();
        s.put_teammate(&mate("bo", "Bo")).unwrap();
        let t = s.create_thread("x", "claude", None).unwrap();
        s.add_thread_person(t, "ana", "Ana").unwrap();
        s.add_thread_teammate(t, "ada", "ana").unwrap();
        s.add_thread_teammate(t, "bo", "ana").unwrap();
        let store = Mutex::new(s);
        // Models answer only when called on: the message names both.
        let r = group_turn_in(&store, t, "ana", "@Ada @Bo hello", |_, p| {
            AgentSpec::new(fake())
                .arg("-p")
                .arg(p)
                .env("FAKE_AGENT_DELAY", "0")
        })
        .await
        .unwrap();
        assert_eq!(
            r.iter().map(|x| x.member_id.as_str()).collect::<Vec<_>>(),
            ["mate:ada", "mate:bo"]
        );
        assert!(r[1].prompt.contains("Ada: "));
        assert_eq!(store.lock().unwrap().transcript(t, 10).unwrap().len(), 3);
        assert!(
            group_turn_in(&store, t, "nobody", "x", |_, p| AgentSpec::new(fake())
                .arg(p))
            .await
            .is_err()
        );
    }

    #[test]
    fn a_chat_invite_refusal_is_coded_json_for_the_page() {
        let s = store("invites");
        s.create_chat("c1", "Launch").unwrap();
        let ana = ChatMember::person("ana", "Ana");
        s.invite_chat_person("c1", &ana, "me").unwrap();
        s.answer_chat_invite("c1", "ana", true).unwrap();
        let err = s
            .invite_chat_person("c1", &ana, "me")
            .map_err(coded)
            .unwrap_err();
        assert_eq!(
            crate::json_from_str::<Value>(&err).unwrap(),
            json!({"code": "already_member", "detail": "ana"})
        );
    }

    #[test]
    fn cloud_is_a_coded_coming_soon() {
        let s = store("loc");
        let t = s.create_thread("x", "claude", None).unwrap();
        let err = s
            .set_session_location(t, "cloud")
            .map_err(coded)
            .unwrap_err();
        assert_eq!(
            crate::json_from_str::<Value>(&err).unwrap()["code"],
            "coming_soon"
        );
        assert_eq!(
            s.session_location(t).unwrap(),
            Some(sequence_core::location::Location::Local)
        );
    }
}
