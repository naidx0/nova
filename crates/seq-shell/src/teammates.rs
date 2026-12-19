//! AI teammates in the app (wave 28, `sequence_core::teammates`): the People page's commands, a person's message to a
//! teammate (a side thread of the chat that asked, on the teammate's agent and model, in the person's mode), and the
//! lines a lead's prompt and a teammate's own prompt carry.
use crate::live::{Judge, SideSpawn};
use crate::{Api, R};
use seq_mcp::TeammateMemoryArgs;
use sequence_core::approval::Mode;
use sequence_core::matememory::{self as mm, MateMemory};
use sequence_core::sync::Mutex;
use sequence_core::teammates::{self as tm, Draft, Routine, RoutineRun, Teammate};
use sequence_core::Store;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::LazyLock;

pub use tm::marker;

fn e<E: std::fmt::Display>(x: E) -> String {
    x.to_string()
}

/// What the UI draws a teammate with: in `thread://spawned` and the People list.
pub fn view(t: &Teammate) -> Value {
    json!({ "id": t.id, "name": t.name, "role": t.role, "color": t.color, "head": t.head })
}

/// A Pilot's own `<sequence>` lines: the canonical 8-section template (`sequence_core::pilots::pilot_brief`) of its
/// profile (with the project's skills it names), the other Pilots it may hand work to, the connectors its run gets and
/// those it still needs. No memory: [`brief_with_memory`] adds it.
pub fn brief(t: &Teammate, roster: &[Teammate], project: Option<&str>) -> String {
    assemble(None, t, roster, project, &[], false, None)
}

/// A teammate's turn's `<sequence>` lines with its own memory (wave 43): [`brief`] with the entries it is given (its
/// global ones and this workspace's, ranked and capped by `sequence_core::matememory`) and how to keep new ones, in
/// section 5. A peer's prompt (someone else's, in a peer chat) gets no memory, it is this person's: a guest run.
pub fn brief_with_memory(
    s: &Store,
    t: &Teammate,
    roster: &[Teammate],
    project: Option<&str>,
    peer: bool,
) -> String {
    with_memory(s, t, roster, project, peer, None)
}

/// [`brief_with_memory`] naming the computer the run is on and what of it the run reaches (`host`, from
/// `live::host_of`); a delegated child's brief names none, its reach being its own.
fn with_memory(
    s: &Store,
    t: &Teammate,
    roster: &[Teammate],
    project: Option<&str>,
    peer: bool,
    host: Option<sequence_core::pilot_prompt::PromptHost>,
) -> String {
    let given = match peer {
        true => vec![],
        false => s
            .mate_recall_in(&t.id, project, mm::PROMPT_TOKENS)
            .unwrap_or_default(),
    };
    assemble(Some(s), t, roster, project, &given, peer, host)
}

/// [`brief`] and [`brief_with_memory`]: with a store, the connectors this Pilot's run gets (`connectors::for_run`)
/// and the ones it declared it needs and lacks (`connectors::pilot_missing_connectors`), which section 4 names so it
/// shows a Setup Card instead of guessing.
fn assemble(
    s: Option<&Store>,
    t: &Teammate,
    roster: &[Teammate],
    project: Option<&str>,
    memories: &[MateMemory],
    guest: bool,
    host: Option<sequence_core::pilot_prompt::PromptHost>,
) -> String {
    use sequence_core::connectors as cx;
    let skills = match t.pilot.skills.is_empty() {
        true => vec![],
        false => sequence_core::skills::list_with_builtins(
            project.map(std::path::Path::new),
            sequence_core::skills::home_dir().as_deref(),
        ),
    };
    let (connected, missing) = match s {
        Some(s) => {
            let all = s.connectors().unwrap_or_default();
            let on = cx::for_run(&all, &t.agent, Some(&t.id), 0);
            let connected = on.iter().map(|c| c.name.clone()).collect();
            // A connector it needs and is not switched on for names every scope it asked for.
            let asked = cx::pilot_required_connectors(t);
            let missing = cx::pilot_missing_connectors(s, &t.id)
                .unwrap_or_default()
                .into_iter()
                .map(|m| {
                    let scopes = match m.missing_scopes.is_empty() {
                        true => asked
                            .iter()
                            .find(|r| r.slug == m.slug)
                            .map(|r| r.scopes.clone())
                            .unwrap_or_default(),
                        false => m.missing_scopes,
                    };
                    sequence_core::pilot_prompt::PromptMissingConnector {
                        slug: m.slug,
                        scopes: scopes.iter().map(|sc| sc.as_str().to_string()).collect(),
                    }
                })
                .collect();
            (connected, missing)
        }
        None => (vec![], vec![]),
    };
    sequence_core::pilots::pilot_brief(
        t,
        &skills,
        memories,
        roster,
        connected,
        missing,
        project.map(String::from),
        guest,
        host,
    )
}

/// Whose run this is, for a direct turn of a teammate in a chat (wave 43): the harness's `teammate_memory` tool reads it to
/// know whose memory a call is. A side thread's run is found by its thread's `teammate` marker instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MateRun {
    pub teammate: String,
    /// The workspace folder of the turn.
    pub project: Option<String>,
    /// The chat the turn runs in (an entry's source).
    pub chat: Option<i64>,
}

static RUN_MATES: LazyLock<Mutex<HashMap<String, MateRun>>> = LazyLock::new(Mutex::default);

pub fn bind_run(run_id: &str, m: MateRun) {
    RUN_MATES.lock().unwrap().insert(run_id.to_string(), m);
}

pub fn unbind_run(run_id: &str) {
    RUN_MATES.lock().unwrap().remove(run_id);
}

pub fn run_mate(run_id: &str) -> Option<MateRun> {
    RUN_MATES.lock().unwrap().get(run_id).cloned()
}

/// Whose run `run_id` is on `thread`: a direct turn bound by its run id, a teammate's side thread by its marker, a bot's
/// chat by its proposal, a DM by its thread (a CLI lists its tools before the turn binds its run).
pub fn mate_of_run(s: &Store, run_id: &str, thread: i64) -> Option<MateRun> {
    let project = || s.thread(thread).ok().flatten().and_then(|x| x.project);
    run_mate(run_id)
        .or_else(|| {
            Some(MateRun {
                teammate: s.thread_teammate(thread)?.id,
                project: project(),
                chat: Some(thread),
            })
        })
        .or_else(|| {
            let (bot, _) = s.bot_of_thread(thread)?;
            Some(MateRun {
                teammate: format!("bot:{bot}"),
                project: project(),
                chat: Some(thread),
            })
        })
        .or_else(|| {
            Some(MateRun {
                teammate: crate::dm::teammate_of(s, thread)?,
                project: project(),
                chat: Some(thread),
            })
        })
}

/// What People and the tool show for a scope: "global", or the workspace's folder.
fn scope_view(m: &MateMemory) -> Value {
    json!({ "id": m.id, "scope": if m.scope == mm::GLOBAL { "global" } else { "project" }, "text": m.text })
}

/// One `teammate_memory` call of the teammate `m` is: add (scope global, or project: this turn's workspace, the
/// default), list (its global entries and this workspace's) or remove (one of its own, by id). Never another teammate's.
pub fn memory_call(s: &Store, m: &MateRun, a: &TeammateMemoryArgs) -> Result<Value, String> {
    let here = mm::project_scope(m.project.as_deref());
    match a.action.trim().to_lowercase().as_str() {
        "add" => {
            let scope = match a.scope.as_deref().map(str::trim).unwrap_or_default() {
                "global" => mm::GLOBAL.to_string(),
                "" | "project" | "workspace" => {
                    here.ok_or("This chat has no workspace folder: keep it with scope global.")?
                }
                x => return Err(format!("scope is global or project, not {x}.")),
            };
            let e = s.mate_remember(
                &m.teammate,
                &scope,
                a.text.as_deref().unwrap_or_default(),
                m.chat,
            )?;
            Ok(scope_view(&e))
        }
        "list" => {
            let mut all = s.mate_memories(&m.teammate, Some(mm::GLOBAL)).map_err(e)?;
            if let Some(h) = &here {
                all.extend(s.mate_memories(&m.teammate, Some(h)).map_err(e)?);
            }
            let want = a.scope.as_deref().map(str::trim).unwrap_or_default();
            Ok(Value::Array(
                all.iter()
                    .map(scope_view)
                    .filter(|v| want.is_empty() || v["scope"] == want)
                    .collect(),
            ))
        }
        "remove" => {
            let id = a.id.ok_or("Say which one: the id list returns.")?;
            Ok(json!({ "removed": s.mate_forget(&m.teammate, id).map_err(e)? }))
        }
        x => Err(format!("action is add, list or remove, not {x}.")),
    }
}

impl Api {
    /// The teammate memory of `id`, newest first (People > the teammate).
    pub fn teammate_memory_list(&self, id: String) -> R<Vec<MateMemory>> {
        self.store
            .lock()
            .unwrap()
            .mate_memories(&id, None)
            .map_err(e)
    }

    /// Delete one entry of teammate `id`'s memory. False when it is not one of its own.
    pub fn teammate_memory_remove(&self, id: String, entry: i64) -> R<bool> {
        let gone = self
            .store
            .lock()
            .unwrap()
            .mate_forget(&id, entry)
            .map_err(e)?;
        memory_changed(self, &id);
        Ok(gone)
    }

    /// Delete all of teammate `id`'s memory (the People page asks first). Returns how many went.
    pub fn teammate_memory_clear(&self, id: String) -> R<usize> {
        let n = self.store.lock().unwrap().mate_forget_all(&id).map_err(e)?;
        memory_changed(self, &id);
        Ok(n)
    }
}

fn memory_changed(app: &Api, id: &str) {
    if let Some(lv) = app.live.get() {
        let _ = lv.events.send("teammates://memory", json!({ "id": id }));
    }
}

/// The teammate whose side thread this is.
pub fn of_thread(s: &Store, thread_id: i64) -> Option<Teammate> {
    s.thread_teammate(thread_id)
}

/// A lead turn's `<sequence>` lines: its role brief (when it has one), then the workspace's teammates (when there are any).
pub fn lead_brief(s: &Store, role_brief: Option<&str>) -> Option<String> {
    let note = tm::lead_note(&s.teammates().unwrap_or_default());
    match (role_brief.map(str::trim).filter(|b| !b.is_empty()), note) {
        (Some(b), Some(n)) => Some(format!("{b}\n{n}")),
        (Some(b), None) => Some(b.to_string()),
        (None, n) => n,
    }
}

/// A direct teammate turn in a chat (wave 43): the teammate and the run its own profile starts (agent, model, effort), or
/// why not. A teammate on another of the person's computers answers there, in a side thread (`teammate_ask`).
pub fn direct_turn(
    s: &Store,
    id: &str,
) -> Result<(Teammate, sequence_core::providers::DelegateRun), String> {
    direct_turn_in(s, id, None)
}

/// [`direct_turn`] in chat `thread_id`, on [`sequence_core::groupchat::default_model`]: the model the person picked in
/// that chat's header (`turn_switch_model`; "Agent default" is the agent's first listed), else the Pilot's own, else
/// Settings' default for its agent, else the agent's first listed model.
pub fn direct_turn_in(
    s: &Store,
    id: &str,
    thread_id: Option<i64>,
) -> Result<(Teammate, sequence_core::providers::DelegateRun), String> {
    direct_turn_with(s, id, thread_id, sequence_core::providers::registry())
}

pub(crate) fn direct_turn_with(
    s: &Store,
    id: &str,
    thread_id: Option<i64>,
    reg: &sequence_core::providers::Registry,
) -> Result<(Teammate, sequence_core::providers::DelegateRun), String> {
    let t = s
        .teammate(&id.to_lowercase())
        .map_err(e)?
        .ok_or("That teammate is gone.")?;
    if t.device.is_some() {
        return Err(format!(
            "{} runs on another computer, so it answers in a side thread.",
            t.name
        ));
    }
    use sequence_core::groupchat::{default_model, settings_model, MemberModel, ModelAsk, Pinned};
    let mut t = t;
    // A pick names the agent: with a model it is that model, without one (`turn_clear_model`) the agent's default.
    let pick = thread_id
        .and_then(|id| s.turn_next_get(id).ok())
        .filter(|n| n.agent.is_some());
    let (agent, pinned) = match pick {
        Some(n) => {
            let pinned = match n.model {
                Some(model) => Pinned::Model(MemberModel {
                    model,
                    effort: n.effort,
                }),
                None => Pinned::AgentDefault,
            };
            (n.agent.unwrap_or_else(|| t.agent.clone()), pinned)
        }
        None => (t.agent.clone(), Pinned::None),
    };
    // Then the Pilot's own model, then Settings' default for its agent, then the agent's first listed: the label's order.
    let ask = ModelAsk {
        agent: Some(&agent),
        pinned,
        pilot: (t.model.clone()).map(|model| MemberModel {
            model,
            effort: t.effort.clone(),
        }),
        settings: settings_model(s, thread_id),
        kept: None,
        added: &[],
        shown: true,
    };
    let picked = default_model(&ask, reg).map(|(_, m)| m);
    let (model, effort) = picked.map_or((None, None), |m| (Some(m.model), m.effort));
    // The model decides the CLI (T50): a Claude model on a profile still saved as Codex runs Claude Code.
    t.agent = sequence_core::providers::agent_for(&agent, model.as_deref());
    let run = sequence_core::providers::delegate_args_in_registry(
        reg,
        &t.agent,
        model.as_deref(),
        effort.as_deref(),
        false,
    )?;
    Ok((t, run))
}

/// Store the person's message of a direct teammate turn, then a `who` marker that names the teammate (`agent` is its
/// logo key `tm:<id>`, which the chat draws as the teammate's avatar and name; `teammate` is its view), so a reopened chat
/// shows that turn as the teammate's. No side thread is made.
#[cfg(test)]
pub fn record_direct_turn(
    s: &Store,
    thread_id: i64,
    t: &Teammate,
    prompt: &str,
) -> sequence_core::store::Result<()> {
    record_direct_turn_inner(s, thread_id, t, prompt, None, None).map(|_| ())
}

pub fn record_direct_turn_for_run(
    s: &Store,
    thread_id: i64,
    t: &Teammate,
    prompt: &str,
    run_id: &str,
) -> sequence_core::store::Result<()> {
    record_direct_turn_inner(s, thread_id, t, prompt, Some(run_id), None).map(|_| ())
}

/// [`record_direct_turn_for_run`] for a prompt `who` sent (a friend's `@Pilot ...` in a peer chat): stored under their
/// name, as every other turn's prompt is, so it is never read as the owner's own words.
pub fn record_direct_turn_by(
    s: &Store,
    thread_id: i64,
    t: &Teammate,
    prompt: &str,
    run_id: &str,
    who: Option<&str>,
) -> sequence_core::store::Result<i64> {
    record_direct_turn_inner(s, thread_id, t, prompt, Some(run_id), who)
}

fn record_direct_turn_inner(
    s: &Store,
    thread_id: i64,
    t: &Teammate,
    prompt: &str,
    run_id: Option<&str>,
    who: Option<&str>,
) -> sequence_core::store::Result<i64> {
    let id = match (run_id, who) {
        (Some(run_id), Some(_)) => {
            s.add_run_message_by(run_id, thread_id, "user", "text", prompt, who)
        }
        (Some(run_id), None) => s.add_run_message(run_id, thread_id, "user", "text", prompt),
        (None, _) => s.add_message(thread_id, "user", "text", prompt),
    }?;
    // A new turn supersedes a resume the last one scheduled, as every turn's prompt does (`record_turn_inner`).
    let _ = s.turn_resume_at(thread_id, None);
    let who =
        json!({ "type": "who", "agent": format!("tm:{}", t.id), "teammate": view(t) }).to_string();
    s.add_message(thread_id, "agent", "who", &who)?;
    Ok(id)
}

/// The Pilot a live turn is for (named directly, or the teammate whose side thread this is); `None` for a
/// lead's turn.
pub fn turn_mate(s: &Store, mate: Option<&Teammate>, thread_id: i64) -> Option<Teammate> {
    mate.cloned().or_else(|| s.thread_teammate(thread_id))
}

/// A live turn's `<sequence>` lines: a teammate's (named directly, or the teammate whose side thread this is) are its
/// persona, the other teammates and its own memory; any other turn's are the lead's ([`lead_brief`]).
pub fn turn_brief(
    s: &Store,
    mate: Option<&Teammate>,
    thread_id: i64,
    role_brief: Option<&str>,
    project: Option<&str>,
    peer: bool,
    host: Option<sequence_core::pilot_prompt::PromptHost>,
) -> Option<String> {
    match turn_mate(s, mate, thread_id) {
        Some(t) => Some(with_memory(
            s,
            &t,
            &s.teammates().unwrap_or_default(),
            project,
            peer,
            host,
        )),
        None => lead_brief(s, role_brief),
    }
}

/// How a live turn's vendor session relates to the persona it would send ([`crate::live::OpenedSession`]): `Fresh`
/// starts empty and `Resumed` replays a transcript the vendor may have compacted — both are told the persona in
/// full — while `Warm` still holds every byte of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnSession {
    Fresh,
    Resumed,
    Warm,
}

/// Every this-many warm turns the full persona is sent again anyway: vendor compaction can drop the first send
/// from the transcript, and the resend bounds how long a session runs without it.
pub const PERSONA_RESEND_EVERY: u64 = 8;

/// Warm turns since `thread`'s vendor session last carried the full persona. Process-local, like the warm
/// sessions it counts.
static PERSONA_WARM: LazyLock<Mutex<HashMap<i64, u64>>> = LazyLock::new(Mutex::default);

/// `thread`'s turn carries the persona in full: the count of bare warm turns starts over.
fn persona_sent(thread: i64) {
    PERSONA_WARM.lock().unwrap().insert(thread, 0);
}

/// One more warm turn on `thread`'s session: `true` every [`PERSONA_RESEND_EVERY`]th, when the turn carries the
/// full persona again.
fn persona_due(thread: i64) -> bool {
    let mut m = PERSONA_WARM.lock().unwrap();
    let n = m.entry(thread).or_insert(0);
    *n += 1;
    if *n >= PERSONA_RESEND_EVERY {
        *n = 0;
        return true;
    }
    false
}

/// The role lines a live turn's `<sequence>` preamble carries: `full` on a fresh session, a native resume and every
/// [`PERSONA_RESEND_EVERY`]th warm turn (the compaction hedge); on any other warm turn, whose session already holds
/// the persona, only a Pilot's own @id line — the first line of its persona — or nothing for a lead's turn.
pub fn turn_persona<'a>(
    thread: i64,
    session: TurnSession,
    mate: Option<&Teammate>,
    full: Option<&'a str>,
) -> Option<&'a str> {
    if !matches!(session, TurnSession::Warm) || persona_due(thread) {
        persona_sent(thread);
        return full;
    }
    mate?;
    // The first line that is not a section heading: a Pilot's "You are ..., @id" line.
    full.and_then(|b| {
        b.lines()
            .find(|l| !l.starts_with("## ") && !l.trim().is_empty())
    })
}

fn changed(app: &Api) {
    if let Some(lv) = app.live.get() {
        let _ = lv.events.send("teammates://changed", json!({}));
    }
}

impl Api {
    pub fn teammates_list(&self, workspace: Option<String>) -> R<Vec<Teammate>> {
        self.reads(move |s| s.teammates_in_workspace(workspace.as_deref()).map_err(e))
    }

    /// Create (`id` absent) or change a teammate. The form sends name, role, colour, head and model; the routing description
    /// and the routine are kept as they were.
    pub fn teammate_save(
        &self,
        draft: Draft,
        id: Option<String>,
        workspace: Option<String>,
        mark: Option<sequence_core::pilots::Mark>,
        project: Option<Option<String>>,
    ) -> R<Teammate> {
        if let Some(folder @ Some(_)) = &project {
            let path = crate::control::project_dir(folder)?;
            sequence_core::runfolder::check(&path)?;
        }
        let reg = Self::run_models_for(self.live.get().map(std::sync::Arc::as_ref));
        let t = {
            let s = self.store.lock().unwrap();
            let all = s.teammates().map_err(e)?;
            let editing = match id.as_deref() {
                Some(i) => Some(
                    all.iter()
                        .find(|t| t.id == i)
                        .cloned()
                        .ok_or("That teammate is gone.")?,
                ),
                None => None,
            };
            let mut d = draft;
            if d.routing.is_none() {
                d.routing = editing.as_ref().and_then(|t| t.routing.clone());
            }
            let mut t = tm::validate_in(&reg, &d, editing.as_ref(), &all)?;
            if let Some(mark) = mark {
                t.pilot.mark = Some(mark);
                sequence_core::pilots::check(&t.pilot).map_err(|e| e.message)?;
            }
            s.save_teammate_profile(&t, workspace.as_deref(), || {
                if editing.is_some() && project.is_none() {
                    return Ok(());
                }
                if t.device.is_some() {
                    return Err("Choose a local Pilot to set a working folder.".into());
                }
                let dm = crate::dm::open(&s, &t, None)?;
                if let Some(folder) = project {
                    s.set_thread_project(dm, folder.as_deref()).map_err(e)?;
                }
                if editing.is_none() {
                    let hello = format!("Hi, I'm {}. What would you like to tackle first?", t.name);
                    s.add_message_by(
                        dm,
                        "agent",
                        "text",
                        &hello,
                        Some(&sequence_core::groupchat::mate_member_id(&t.id)),
                    )
                    .map_err(e)?;
                }
                Ok(())
            })?;
            t
        };
        changed(self);
        if let Some(live) = self.live.get() {
            live.teammates_wake.notify_one();
        }
        Ok(t)
    }

    pub fn teammate_remove(&self, id: String) -> R<bool> {
        let gone = {
            let s = self.store.lock().unwrap();
            let gone = s.remove_teammate(&id).map_err(e)?;
            // Its memory goes with it: a later teammate of the same name starts with none.
            if gone {
                s.mate_forget_all(&id).map_err(e)?;
            }
            gone
        };
        changed(self);
        Ok(gone)
    }

    /// Set or clear (`routine` null) a teammate's routine.
    pub fn teammate_routine_set(&self, id: String, routine: Option<Routine>) -> R<Teammate> {
        let t = {
            let s = self.store.lock().unwrap();
            let mut t = s
                .teammate(&id)
                .map_err(e)?
                .ok_or("That teammate is gone.")?;
            if routine
                .as_ref()
                .is_some_and(|r| r.enabled && tm::only_looks(&t, r))
                && t.device.is_some()
            {
                return Err(crate::routines::READ_ONLY_HERE.into());
            }
            t.routine = match routine {
                Some(r) => Some(tm::check_routine_at(
                    t.routine.as_ref(),
                    &r,
                    crate::routines::now_ms(),
                )?),
                None => None,
            };
            s.put_teammate(&t).map_err(e)?;
            t
        };
        changed(self);
        if let Some(live) = self.live.get() {
            live.teammates_wake.notify_one();
        }
        Ok(t)
    }

    pub fn routine_runs(
        &self,
        teammate: Option<String>,
        limit: Option<usize>,
    ) -> R<Vec<RoutineRun>> {
        self.store
            .lock()
            .unwrap()
            .routine_runs(teammate.as_deref(), limit.unwrap_or(20).min(200))
            .map_err(e)
    }

    /// Every routine as the Routines list shows it, oldest Pilot first ([`RoutineRow`]).
    pub fn routines_overview(&self, workspace: Option<String>) -> R<Vec<RoutineRow>> {
        self.routines_overview_at(
            workspace,
            crate::routines::now_ms(),
            &jiff::tz::TimeZone::system(),
        )
    }

    /// [`routines_overview`](Self::routines_overview) at `now_ms` on a computer in zone `machine`.
    pub(crate) fn routines_overview_at(
        &self,
        workspace: Option<String>,
        now_ms: i64,
        machine: &jiff::tz::TimeZone,
    ) -> R<Vec<RoutineRow>> {
        let s = self.store.lock().expect("core locks do not poison");
        let mut asks = Vec::new();
        let mut after = None;
        loop {
            let page = s
                .held_pending_page(after, tm::HELD_ASK_PAGE_MAX)
                .map_err(e)?;
            asks.extend(page.items);
            match page.next_after_id {
                Some(next) => after = Some(next),
                None => break,
            }
        }
        let braked = tm::braked(s.seen_at(), now_ms, s.brake_hours());
        // Resolve the roster once. Run now requires the built-in placement, even for a local sandbox.
        let mut local_by_pilot = HashMap::new();
        for sandbox in s.sandboxes_list().map_err(e)? {
            let local = sandbox.id == sequence_core::sandboxes::LOCAL;
            local_by_pilot.extend(sandbox.pilots.into_iter().map(|id| (id, local)));
        }
        let mut rows = Vec::new();
        for t in s.teammates_in_workspace(workspace.as_deref()).map_err(e)? {
            let looks = t.routine.as_ref().is_some_and(|r| tm::only_looks(&t, r));
            let pilot_reads_only =
                t.pilot.permission == Some(sequence_core::pilots::Permission::ReadOnly);
            let Some(routine) = t.routine else { continue };
            let zone = routine
                .at
                .as_ref()
                .map_or_else(|| machine.clone(), |a| tm::zone_of(a, machine));
            let needs_you = asks.iter().find(|a| a.teammate == t.id).cloned();
            let waiting_for = if !routine.enabled {
                None
            } else if needs_you.is_some() {
                Some("answer")
            } else if s.routine_running(&t.id) {
                Some("run")
            } else if braked {
                Some("activity")
            } else {
                None
            };
            let next_at = if waiting_for.is_none() {
                tm::next_run(&routine, s.last_routine_start(&t.id), now_ms, machine)
            } else {
                None
            };
            rows.push(RoutineRow {
                title: tm::routine_title(&routine),
                tz: zone.iana_name().unwrap_or_default().to_string(),
                next_at,
                waiting_for,
                runs: s.routine_runs(Some(&t.id), RUNS_SHOWN).map_err(e)?,
                needs_you,
                looks,
                pilot_reads_only,
                pilot_local: local_by_pilot.get(&t.id).copied(),
                id: t.id,
                pilot: t.name,
                agent: t.agent,
                routine,
            });
        }
        Ok(rows)
    }

    /// The inactivity brake: its hours, when the person last looked, and whether routines are paused now.
    pub fn routines_state(&self) -> Value {
        state(&self.store.lock().unwrap())
    }
}

const RUNS_SHOWN: usize = 20;

/// One routine as the Routines list shows it (docs/CORE-API.md, "AI teammates and routines").
#[derive(Debug, Clone, serde::Serialize)]
pub struct RoutineRow {
    /// The Pilot's id: what `teammate_routine_set`, `routine_run_now` and `routine.toggle` take.
    pub id: String,
    /// The Pilot's name, and the agent it runs on.
    pub pilot: String,
    pub agent: String,
    /// What the list calls it ([`tm::routine_title`]).
    pub title: String,
    pub routine: Routine,
    /// The IANA zone its time of day is read in (this computer's when it names none); empty when unnamed.
    pub tz: String,
    /// When the clock can start it next. Off, event-only and blocked routines have no next time.
    pub next_at: Option<i64>,
    /// What has to finish or resume before the clock can start it.
    pub waiting_for: Option<&'static str>,
    /// Its newest runs, newest first.
    pub runs: Vec<RoutineRun>,
    /// The oldest question one of its runs waits on ("needs you").
    pub needs_you: Option<tm::HeldAskSummary>,
    /// What a run may really do: true when it only looks, by its own access or because its Pilot is Read only
    /// ([`tm::only_looks`]).
    pub looks: bool,
    /// Its Pilot is Read only, so the routine cannot make changes whatever it was saved with.
    pub pilot_reads_only: bool,
    pub pilot_local: Option<bool>,
}

pub fn state(s: &Store) -> Value {
    let (h, seen) = (s.brake_hours(), s.seen_at());
    json!({ "brake_hours": h, "seen_at": seen, "braked": tm::braked(seen, crate::routines::now_ms(), h), "hold_hours": s.hold_hours() })
}

impl Api {
    /// How long a routine's question waits for the person before it is declined (1 to 168 hours, default 4).
    pub fn routines_set_hold(&self, hours: u32) -> R<Value> {
        let s = self.store.lock().unwrap();
        s.set_hold_hours(hours).map_err(e)?;
        Ok(state(&s))
    }

    /// The routines' questions waiting for the person ("Waiting on you"), oldest first, including ones an earlier run of the
    /// app asked.
    pub fn routine_approvals(&self) -> R<Vec<tm::HeldAsk>> {
        // Compatibility API: preserve its full HeldAsk array and snapshot semantics. New inbox UI uses
        // routine_approval_page, which is bounded and omits arguments and internal run identifiers.
        self.store.lock().unwrap().held_pending().map_err(e)
    }

    /// A safe bounded page for the routine inbox; it never returns tool arguments or internal run identifiers.
    pub fn routine_approval_page(
        &self,
        after_id: Option<i64>,
        limit: Option<usize>,
    ) -> R<tm::HeldAskPage> {
        self.store
            .lock()
            .unwrap()
            .held_pending_page(after_id, limit.unwrap_or(50))
            .map_err(e)
    }

    /// Answer one of them (`id` from [`routine_approvals`]). Returns its new state: "allowed" or "denied".
    pub fn routine_approval_answer(&self, id: i64, allow: bool) -> R<String> {
        let lv = self
            .live
            .get()
            .cloned()
            .ok_or("Routines need an agent CLI on this computer.")?;
        crate::routines::answer(&lv, id, allow)
    }

    pub fn routines_set_brake(&self, hours: u32) -> R<Value> {
        let s = self.store.lock().unwrap();
        s.set_brake_hours(hours).map_err(e)?;
        Ok(state(&s))
    }

    /// The person looked at the app: the brake's clock starts again.
    pub fn routines_seen(&self) -> R<()> {
        self.store
            .lock()
            .unwrap()
            .mark_seen(crate::routines::now_ms())
            .map_err(e)
    }

    /// A person's message to a teammate in a chat: stored in the chat, then a side thread of it runs the teammate on its own
    /// agent and model, judged in the person's mode. Returns `{ thread_id, task_id }`.
    pub fn teammate_ask(
        &self,
        thread_id: i64,
        teammate: String,
        prompt: String,
        mode: Mode,
    ) -> R<Value> {
        let lv = self
            .live
            .get()
            .cloned()
            .ok_or("Teammates need an agent CLI on this computer.")?;
        let prompt = prompt.trim().to_string();
        if prompt.is_empty() {
            return Err("Say what it should do.".into());
        }
        let (t, placed, project) = {
            let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
            let chat = s
                .thread(thread_id)
                .map_err(e)?
                .ok_or("That chat is gone.")?;
            let t = s
                .teammate(&teammate.to_lowercase())
                .map_err(e)?
                .ok_or("That teammate is gone.")?;
            s.sandbox_allows(&t.id).map_err(|e| e.message)?;
            // Where a teammate runs is one fact (541): its place — itself a linked computer (docs/PEER-CHATS-PLAN.md
            // 17d) or a sandbox naming one — sends the turn to that computer's Pilot, never running here instead.
            let placed = s.pilot_place(&t).map_err(|e| e.message)?;
            (t, placed, chat.project)
        };
        // Auto asks the router outside the store's lock (item 4); none qualifies refuses before anything is made.
        let placed = crate::peers::commands::resolve_place(&lv, &t, placed, project.as_deref())?;
        let reg = Self::run_models_for(Some(&lv));
        let (t, on_device, run) = {
            let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
            let on_device = placed
                .strip_prefix("device:")
                .map(|k| {
                    crate::peers::devices::placement(&s, k).ok_or("That computer is unlinked.")
                })
                .transpose()?;
            let run = match on_device.is_some() {
                true => None,
                false => Some(sequence_core::groupchat::spawn_run_in(
                    &reg,
                    &s,
                    thread_id,
                    &t.agent,
                    Some(&t),
                )?),
            };
            // The chat keeps what was asked, so the lead's next turn reads it with the teammate's report.
            s.add_message(thread_id, "user", "text", &prompt)
                .map_err(e)?;
            (t, on_device, run)
        };
        if let Some(d) = on_device {
            // Runs there in the mode this person is in here, made no looser by the other computer's own rule for it.
            let (tid, task_id) = crate::peers::commands::ask_pilot_on(
                &lv, thread_id, &d, &t, &prompt, mode, None, None,
            )?;
            return Ok(json!({ "thread_id": tid, "task_id": task_id }));
        }
        let run = run.expect("a teammate placed here builds a run");
        let (tid, task_id) = lv.spawn_side(SideSpawn {
            parent: thread_id,
            agent: t.agent.clone(),
            run,
            prompt,
            title: None,
            depth: 1,
            judge: Judge::Mode(mode),
            teammate: Some(t),
            capped: false,
        })?;
        Ok(json!({ "thread_id": tid, "task_id": task_id }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mate(name: &str, role: &str, routing: Option<&str>) -> Teammate {
        let mut t = tm::validate(
            &Draft {
                name: name.into(),
                role: role.into(),
                agent: "claude".into(),
                ..Default::default()
            },
            None,
            &[],
        )
        .unwrap();
        t.routing = routing.map(String::from);
        t
    }

    /// The contract (wave 28): a lead's turn names every teammate with its id and its routing description, after its role
    /// brief; with no teammates the lead's block is what it was.
    #[test]
    fn a_leads_brief_carries_the_teammates_routing_after_its_role() {
        let s = Store::memory_db().unwrap();
        assert_eq!(lead_brief(&s, None), None);
        assert_eq!(lead_brief(&s, Some("Lead it.")), Some("Lead it.".into()));
        s.put_teammate(&mate(
            "Juniper",
            "Release manager",
            Some("Releases, tags and changelogs"),
        ))
        .unwrap();
        let b = lead_brief(&s, Some("Lead it.")).unwrap();
        assert!(b.starts_with("Lead it.\n"), "{b}");
        assert!(b.contains("teammate \"juniper\""), "{b}");
        assert!(b.contains("Releases, tags and changelogs"), "{b}");
        let p = sequence_core::context::with_preamble(Some(&b), "Ship it");
        assert!(
            p.contains("Releases, tags and changelogs\n</sequence>\nShip it"),
            "{p}"
        );
    }

    /// Changed contract (item 6): a Pilot's brief is the canonical 8-section template (`pilots::pilot_brief`): its
    /// done_when, instructions and the project's skills it names (by name and description) in their sections, the
    /// turn's folder, then the others but not itself as section 6. It was the loose profile lines and the lead note.
    #[test]
    fn a_pilots_brief_is_the_8_section_template_with_the_others_but_not_itself() {
        let (mut a, b) = (
            mate("Juniper", "Review", None),
            mate("Miso", "Design", None),
        );
        a.pilot.done_when = Some("every finding names a file and line.".into());
        a.pilot.instructions = Some("Read the diff cold.".into());
        a.pilot.skills = vec!["diff-lens".into()];
        let project = std::env::temp_dir().join(format!("seq-brief-skills-{}", std::process::id()));
        let skill = project.join(".claude").join("skills").join("diff-lens");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(
            skill.join("SKILL.md"),
            "---\nname: diff-lens\ndescription: reads a diff for risky edits\n---\nBody text.\n",
        )
        .unwrap();
        let folder = project.to_string_lossy().into_owned();
        let x = brief(&a, &[a.clone(), b.clone()], Some(&folder));
        assert!(
            x.starts_with("## 1. Identity & Role\nYou are Juniper, a Pilot"),
            "{x}"
        );
        assert!(
            x.contains("Done means: every finding names a file and line."),
            "{x}"
        );
        assert!(
            x.contains("## 3. Instructions & Workspace Rules\nRead the diff cold.\n"),
            "{x}"
        );
        assert!(x.contains(&format!("Repo/Folder: {folder}")), "{x}");
        assert!(
            x.contains("- diff-lens: reads a diff for risky edits\n"),
            "{x}"
        );
        assert!(!x.contains("Body text"), "{x}");
        assert!(x.contains("- Miso (id \"miso\", @miso): Design"), "{x}");
        assert!(!x.contains("(id \"juniper\""), "{x}");
        let alone = brief(&a, std::slice::from_ref(&a), Some(&folder));
        assert!(!alone.contains("## 6."), "{alone}");
        // The warm turn's line is the identity line, not a section heading.
        assert_eq!(
            turn_persona(7_001, TurnSession::Warm, Some(&a), Some(&x)),
            Some("You are Juniper, a Pilot in Sequence Nova. People and other Pilots call you @juniper.")
        );
        let _ = std::fs::remove_dir_all(&project);
    }

    fn run(mate: &str, chat: i64, project: &str) -> MateRun {
        MateRun {
            teammate: mate.into(),
            project: Some(project.into()),
            chat: Some(chat),
        }
    }

    fn add(text: &str, scope: &str) -> TeammateMemoryArgs {
        TeammateMemoryArgs {
            action: "add".into(),
            text: Some(text.into()),
            scope: Some(scope.into()),
            id: None,
        }
    }

    /// Wave 43, the owner's case: a fact Juniper is taught in chat A (workspace A) is in its prompt in chat B (workspace
    /// B) when it is global; a project fact stays in workspace A; Miso's prompt has neither, and Miso can neither list nor
    /// delete them. A peer's prompt carries none.
    #[test]
    fn a_fact_taught_in_one_chat_reaches_the_teammate_in_another_workspace_and_no_one_else() {
        let s = Store::memory_db().unwrap();
        let (j, m) = (
            mate("Juniper", "Release manager", None),
            mate("Miso", "Design", None),
        );
        s.put_teammate(&j).unwrap();
        s.put_teammate(&m).unwrap();
        let (pa, pb) = ("C:/src/app", "D:/work/site");
        let chat_a = s
            .create_thread_as("A", "claude", None, "chat", Some(pa))
            .unwrap();
        let chat_b = s
            .create_thread_as("B", "codex", None, "chat", Some(pb))
            .unwrap();
        let ja = run("juniper", chat_a, pa);
        let g = memory_call(
            &s,
            &ja,
            &add("Rae wants release notes in plain words", "global"),
        )
        .unwrap();
        assert_eq!(g["scope"], "global");
        memory_call(&s, &ja, &add("Tags here are vN.N.N", "project")).unwrap();
        let in_b = turn_brief(&s, Some(&j), chat_b, None, Some(pb), false, None).unwrap();
        // Changed contract (item 6): section 1's heading, then who it is.
        assert!(
            in_b.starts_with("## 1. Identity & Role\nYou are Juniper"),
            "{in_b}"
        );
        assert!(
            in_b.contains("[everywhere] Rae wants release notes in plain words"),
            "{in_b}"
        );
        assert!(
            !in_b.contains("vN.N.N"),
            "a project fact stays in its workspace: {in_b}"
        );
        // Backslashes and a trailing slash are one spelling of the folder on every OS; a case difference is
        // another folder off Windows ([`project_scope`], same contract as `project_key`).
        let in_a = turn_brief(
            &s,
            Some(&j),
            chat_a,
            None,
            Some("C:\\src\\app\\"),
            false,
            None,
        )
        .unwrap();
        assert!(
            in_a.contains("[this workspace] Tags here are vN.N.N"),
            "{in_a}"
        );
        // Another teammate.
        let miso = turn_brief(&s, Some(&m), chat_a, None, Some(pa), false, None).unwrap();
        assert!(
            !miso.contains("plain words") && !miso.contains("vN.N.N"),
            "{miso}"
        );
        let mb = run("miso", chat_b, pa);
        let list = memory_call(
            &s,
            &mb,
            &TeammateMemoryArgs {
                action: "list".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(list, json!([]));
        let id = g["id"].as_i64().unwrap();
        let no = memory_call(
            &s,
            &mb,
            &TeammateMemoryArgs {
                action: "remove".into(),
                id: Some(id),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(no["removed"], false);
        // A lead's prompt is not the teammate's: it carries no memory.
        let lead = turn_brief(&s, None, chat_b, None, Some(pb), false, None).unwrap_or_default();
        assert!(!lead.contains("plain words"), "{lead}");
        // Someone else's prompt in a peer chat gets none of it.
        let peer = turn_brief(&s, Some(&j), chat_b, None, Some(pb), true, None).unwrap();
        assert!(
            !peer.contains("plain words") && !peer.contains("teammate_memory"),
            "{peer}"
        );
        // Its own list, and its own delete.
        let mine = memory_call(
            &s,
            &run("juniper", chat_b, pb),
            &TeammateMemoryArgs {
                action: "list".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            mine.as_array().unwrap().len(),
            1,
            "global only outside workspace A: {mine}"
        );
        let yes = memory_call(
            &s,
            &ja,
            &TeammateMemoryArgs {
                action: "remove".into(),
                id: Some(id),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(yes["removed"], true);
        let after = turn_brief(&s, Some(&j), chat_b, None, Some(pb), false, None).unwrap();
        assert!(!after.contains("plain words"), "deleted: {after}");
    }

    #[test]
    fn the_tool_scrubs_secrets_and_refuses_what_it_cannot_keep() {
        let s = Store::memory_db().unwrap();
        let chat = s.create_thread("A", "claude", None).unwrap();
        let ja = run("juniper", chat, "C:/src/app");
        let key = format!("ghp_{}", "A1b2C3d4E5".repeat(4));
        let v = memory_call(&s, &ja, &add(&format!("CI token is {key}"), "global")).unwrap();
        assert!(!v["text"].as_str().unwrap().contains(&key), "{v}");
        assert!(memory_call(&s, &ja, &add(&"x".repeat(501), "global")).is_err());
        assert!(memory_call(&s, &ja, &add("x", "team")).is_err());
        assert!(memory_call(
            &s,
            &ja,
            &TeammateMemoryArgs {
                action: "forget".into(),
                ..Default::default()
            }
        )
        .is_err());
        // No folder: a project entry has nowhere to go, a global one does.
        let nowhere = MateRun {
            teammate: "juniper".into(),
            project: None,
            chat: None,
        };
        assert!(memory_call(&s, &nowhere, &add("x", "project"))
            .unwrap_err()
            .contains("global"));
        assert!(memory_call(&s, &nowhere, &add("x", "global")).is_ok());
    }

    /// CM3: the chat's own model pick is the model a direct turn passes to the CLI; without a pick the Pilot's; with
    /// neither (and no Settings default for its agent), the agent's first listed model.
    #[test]
    fn a_direct_turn_runs_on_the_chats_pick_then_the_pilots_model_then_the_default() {
        let s = Store::memory_db().unwrap();
        let mut j = mate("Juniper", "Review", None);
        j.agent = "claude".into();
        s.put_teammate(&j).unwrap();
        let chat = s.create_thread("Chat", "claude", None).unwrap();
        // Neither: the agent's first listed model, the one the DM's label names, not the CLI's unnamed pick (the
        // default-model order agreed Dec 3: what a label says is what runs; it used to pass no model argument).
        let (_, none) = direct_turn_in(&s, "juniper", Some(chat)).unwrap();
        assert_eq!(
            none.model.as_deref(),
            Some("default"),
            "neither: the agent's default"
        );
        assert!(!none.args.is_empty(), "named on the command line");
        j.model = Some("haiku".into());
        s.put_teammate(&j).unwrap();
        let (_, own) = direct_turn_in(&s, "juniper", Some(chat)).unwrap();
        assert_eq!(own.model.as_deref(), Some("haiku"));
        assert!(!own.args.is_empty(), "the Pilot's model reaches the CLI");
        s.turn_switch_model(chat, "claude", "opus", None).unwrap();
        let (_, picked) = direct_turn_in(&s, "juniper", Some(chat)).unwrap();
        assert_eq!(picked.model.as_deref(), Some("opus"));
        assert!(
            !picked.args.is_empty() && picked.args != own.args,
            "the pick reaches the CLI"
        );
        let (_, other) = direct_turn_in(&s, "juniper", None).unwrap();
        assert_eq!(
            other.model.as_deref(),
            Some("haiku"),
            "no chat: the Pilot's"
        );
        let c2 = s.create_thread("Chat2", "claude", None).unwrap();
        s.put_teammate(&{
            let mut k = j.clone();
            k.model = None;
            k
        })
        .unwrap();
        s.turn_switch_model(c2, "claude", "opus", None).unwrap();
        let (_, thread_only) = direct_turn_in(&s, "juniper", Some(c2)).unwrap();
        assert_eq!(
            thread_only.model.as_deref(),
            Some("opus"),
            "a thread-only pick"
        );
    }

    /// A Pilot's DM with nothing picked and no model of its own runs Settings' default model when it is the Pilot's
    /// agent's: the model its label names, never the CLI's own pick. Settings' default on another agent leaves the
    /// agent's first listed model. Control: the Pilot's own model wins over Settings'.
    #[test]
    fn a_pilot_with_no_model_runs_settings_default_for_its_agent() {
        let s = Store::memory_db().unwrap();
        let mut j = mate("Juniper", "Review", None);
        j.agent = "claude".into();
        s.put_teammate(&j).unwrap();
        let chat = s.create_thread("Chat", "claude", None).unwrap();
        let set = |p: &str, m: &str| {
            s.app_settings_set(
                None,
                &serde_json::json!({ "default_model": { "provider": p, "model": m } }),
            )
            .unwrap();
        };
        set("claude", "sonnet");
        let (_, run) = direct_turn_in(&s, "juniper", Some(chat)).unwrap();
        assert_eq!(
            run.model.as_deref(),
            Some("sonnet"),
            "Settings' default for its agent"
        );
        set("codex", "gpt-6-sol");
        let (_, run) = direct_turn_in(&s, "juniper", Some(chat)).unwrap();
        assert_eq!(
            run.model.as_deref(),
            Some("default"),
            "another agent's: the agent's first listed"
        );
        set("claude", "sonnet");
        j.model = Some("haiku".into());
        s.put_teammate(&j).unwrap();
        let (_, own) = direct_turn_in(&s, "juniper", Some(chat)).unwrap();
        assert_eq!(
            own.model.as_deref(),
            Some("haiku"),
            "control: the Pilot's own first"
        );
    }

    /// B10b: "Agent default" in a chat clears its pick; the direct turn then runs the agent's first listed model, even
    /// when the Pilot has one, and another chat keeps the Pilot's.
    #[test]
    fn a_cleared_pick_runs_the_agents_default_not_the_pilots_model() {
        let s = Store::memory_db().unwrap();
        let mut j = mate("Juniper", "Review", None);
        j.agent = "claude".into();
        j.model = Some("haiku".into());
        s.put_teammate(&j).unwrap();
        let chat = s.create_thread("Chat", "claude", None).unwrap();
        let other = s.create_thread("Other", "claude", None).unwrap();
        s.turn_switch_model(chat, "claude", "opus", None).unwrap();
        let (_, picked) = direct_turn_in(&s, "juniper", Some(chat)).unwrap();
        assert_eq!(picked.model.as_deref(), Some("opus"));
        let n = s.turn_clear_model(chat, "claude").unwrap();
        assert_eq!(
            (n.agent.as_deref(), n.model, n.effort),
            (Some("claude"), None, None)
        );
        // "Agent default" is the agent's first listed model, named as its label names it (it used to pass no model
        // argument, so the label and the run could differ).
        let (_, cleared) = direct_turn_in(&s, "juniper", Some(chat)).unwrap();
        assert_eq!(
            cleared.model.as_deref(),
            Some("default"),
            "the agent's default, not the Pilot's"
        );
        let (_, kept) = direct_turn_in(&s, "juniper", Some(other)).unwrap();
        assert_eq!(
            kept.model.as_deref(),
            Some("haiku"),
            "another chat keeps the Pilot's"
        );
    }

    /// Wave 43: "@juniper ..." in the main chat is the teammate's own turn in that chat: the person's message, then a `who`
    /// marker with the teammate's logo key, and no side thread. A device teammate is refused (it answers in a side thread).
    #[test]
    fn a_direct_turn_is_the_teammates_own_turn_in_the_chat_with_no_side_thread() {
        let s = Store::memory_db().unwrap();
        let mut j = mate("Juniper", "Review", None);
        j.model = Some("haiku".into());
        s.put_teammate(&j).unwrap();
        let chat = s.create_thread("Chat", "codex", None).unwrap();
        let (t, run) = direct_turn(&s, "Juniper").unwrap();
        assert_eq!((t.id.as_str(), t.agent.as_str()), ("juniper", "claude"));
        // Changed contract: a family alone is its registry alias (`haiku`), not a versioned id (providers::claude_versioned_id).
        assert_eq!(run.model.as_deref(), Some("haiku"));
        record_direct_turn(&s, chat, &t, "@juniper check the tag").unwrap();
        let msgs = s.messages(chat, 0, 50).unwrap();
        assert_eq!(
            (msgs[0].role.as_str(), msgs[0].body.as_str()),
            ("user", "@juniper check the tag")
        );
        let who: Value = crate::json_from_str(&msgs[1].body).unwrap();
        assert_eq!(
            (msgs[1].kind.as_str(), who["agent"].as_str()),
            ("who", Some("tm:juniper"))
        );
        assert_eq!(who["teammate"]["name"], "Juniper");
        assert!(
            s.threads()
                .unwrap()
                .iter()
                .all(|x| x.parent_id != Some(chat)),
            "no side thread"
        );
        assert!(direct_turn(&s, "nobody").is_err());
        let mut d = mate("Homer", "", None);
        d.device = Some(tm::Device {
            key: "ab".repeat(32),
            name: "Home PC".into(),
        });
        s.put_teammate(&d).unwrap();
        assert!(direct_turn(&s, "homer")
            .unwrap_err()
            .contains("another computer"));
    }

    /// A Pilot on a Mac said it could not see or use anything on the desktop: its turn never said which computer it ran
    /// on. A Pilot's turn names this computer and what of it the run reaches, from what its harness lists
    /// (`live::host_reach`): a full working run its files, shell, browser and what request_tools can turn on; a run in
    /// its direct message (outside a coding thread) its files and a delegated thread that works; a read-only Pilot's run
    /// its files and a delegated thread that only reads. A peer's prompt (a guest) gets none.
    #[test]
    fn a_pilots_turn_names_this_computer_and_only_what_its_run_reaches() {
        use sequence_core::pilot_prompt::PromptHost;
        let s = Store::memory_db().unwrap();
        let j = mate("Juniper", "Review", None);
        s.put_teammate(&j).unwrap();
        let folder = std::env::temp_dir().to_string_lossy().into_owned();
        let chat = s
            .create_thread_as("Chat", "claude", None, "chat", Some(&folder))
            .unwrap();
        let dm = crate::dm::open(&s, &j, None).unwrap();
        let host = |read_only: bool, thread: i64| PromptHost {
            machine: "Studio".into(),
            os: "macos".into(),
            reach: crate::live::host_reach(
                read_only,
                sequence_core::groupchat::routes_code(&s, thread, true),
                seq_mcp::ToolSwitches {
                    browser: true,
                    computer: false,
                },
                (false, false),
                (true, true),
                None,
            ),
        };
        let brief = |thread: i64, read_only: bool, peer: bool| {
            turn_brief(
                &s,
                Some(&j),
                thread,
                None,
                None,
                peer,
                Some(host(read_only, thread)),
            )
            .unwrap()
        };
        let working = brief(chat, false, false);
        assert!(
            working.contains(
                "This computer: Studio (macOS). You run on it: its files and shell through your own tools and a \
                 browser through the browser tools. request_tools turns on the computer tool when you need it."
            ),
            "{working}"
        );
        let in_dm = brief(dm, false, false);
        assert!(
            in_dm.contains("Here you only read its files; a thread you delegate runs on this computer and can change files"),
            "{in_dm}"
        );
        let read_only = brief(chat, true, false);
        assert!(read_only
            .contains("Here you only read its files, and a thread you delegate only reads too."));
        for restricted in [&in_dm, &read_only] {
            assert!(!restricted.contains("request_tools") && !restricted.contains("browser tools"));
        }
        assert!(
            !brief(chat, false, true).contains("This computer:"),
            "a guest"
        );
        assert!(
            !turn_brief(&s, Some(&j), chat, None, None, false, None)
                .unwrap()
                .contains("This computer:"),
            "a child's brief names none"
        );
    }

    /// Persona once (lane A): a Pilot's full block is sent on a fresh vendor session and on a native
    /// resume; a warm turn's session already holds it and pays only the @id line; every
    /// [`PERSONA_RESEND_EVERY`]th warm turn resends the block as a hedge against vendor compaction.
    /// The literal thread ids keep each test's counter apart (the count is process state).
    #[test]
    fn warm_pilot_turn_omits_the_persona_block() {
        let s = Store::memory_db().unwrap();
        let j = mate("Juniper", "Review", None);
        s.put_teammate(&j).unwrap();
        s.mate_remember("juniper", mm::GLOBAL, "Tags are vN.N.N", None)
            .unwrap();
        let chat = s.create_thread("Chat", "claude", None).unwrap();
        let full = turn_brief(&s, Some(&j), chat, None, None, false, None).unwrap();
        assert!(
            full.contains("You are Juniper") && full.contains("vN.N.N") && full.contains('\n'),
            "the fixture has a persona to lose: {full}"
        );
        let lead = turn_persona(chat, TurnSession::Warm, Some(&j), Some(&full)).unwrap();
        // Changed contract (item 6): the brief opens with the section heading; the warm line is the identity line under it.
        assert_eq!(lead, full.lines().nth(1).unwrap(), "{lead}");
        assert!(lead.starts_with("You are Juniper"), "{lead}");
        let p = sequence_core::context::preamble(Some(&sequence_core::context::brief_in(
            sequence_core::context::Setting::Chat,
            Some(lead),
        )));
        assert!(p.contains("@juniper"), "{p}");
        for dropped in [
            "You work in the chat's project folder",
            "teammate \"",
            "teammate_memory",
            "vN.N.N",
        ] {
            assert!(!p.contains(dropped), "{dropped} reached a warm turn: {p}");
        }
        assert!(p.len() < 400, "a warm preamble stays a few lines: {p}");
        // A lead's warm turn carries no role line at all: the setting stands alone.
        assert_eq!(
            turn_persona(781, TurnSession::Warm, None, Some("Lead it.")),
            None
        );
    }

    #[test]
    fn fresh_and_resumed_turns_carry_the_persona() {
        let j = mate("Juniper", "Review", None);
        let full = "You are Juniper, a Pilot in Sequence Nova. People and other Pilots call you @juniper.\nDone means: every finding names a file.";
        for session in [TurnSession::Fresh, TurnSession::Resumed] {
            assert_eq!(
                turn_persona(782, session, Some(&j), Some(full)),
                Some(full),
                "{session:?} carries the whole persona"
            );
        }
        // A send restarts the count: seven bare warm turns make the next one due, but a resumed
        // session sends the persona anyway and the warm turn after it is bare again.
        for _ in 0..PERSONA_RESEND_EVERY - 1 {
            turn_persona(782, TurnSession::Warm, Some(&j), Some(full));
        }
        assert_eq!(
            turn_persona(782, TurnSession::Resumed, Some(&j), Some(full)),
            Some(full)
        );
        assert_eq!(
            turn_persona(782, TurnSession::Warm, Some(&j), Some(full)),
            Some(full.lines().next().unwrap())
        );
    }

    #[test]
    fn every_eighth_warm_turn_resends_the_persona() {
        let j = mate("Juniper", "Review", None);
        let full = "You are Juniper, a Pilot in Sequence Nova. People and other Pilots call you @juniper.\nDone means: every finding names a file.";
        let first = full.lines().next().unwrap();
        for n in 1..PERSONA_RESEND_EVERY {
            assert_eq!(
                turn_persona(783, TurnSession::Warm, Some(&j), Some(full)),
                Some(first),
                "warm turn {n} stays bare"
            );
        }
        assert_eq!(
            turn_persona(783, TurnSession::Warm, Some(&j), Some(full)),
            Some(full),
            "the eighth warm turn carries the persona again"
        );
        assert_eq!(
            turn_persona(783, TurnSession::Warm, Some(&j), Some(full)),
            Some(first),
            "and the ninth is bare again"
        );
    }

    #[test]
    fn the_identity_line_names_the_pilot() {
        let j = mate("Juniper", "Review", None);
        let full = "You are Juniper, a Pilot in Sequence Nova. People and other Pilots call you @juniper.\nDone means: every finding names a file.";
        let lead = turn_persona(784, TurnSession::Warm, Some(&j), Some(full)).unwrap();
        assert!(!lead.contains('\n'), "one line: {lead}");
        assert!(lead.contains("You are Juniper"), "{lead}");
        assert!(lead.contains("@juniper"), "{lead}");
    }
}

#[cfg(test)]
mod turn_tests {
    use crate::{start_turn, Api, Turn};
    use sequence_core::approval::{ApprovalHub, Mode};
    use sequence_core::sync::Mutex;
    use sequence_core::teammates::Teammate;
    use sequence_core::{AgentEvent, Store};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// Wave 43, end to end through the app's turn path (the development agent stands in for the CLI): a turn sent with
    /// `teammate` runs in the chat itself on the teammate's agent, stores the teammate's `who` marker, and makes no side
    /// thread; the lead's agent never runs.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_direct_teammate_turn_runs_in_the_chat_on_the_teammates_agent() {
        // The stand-in agent asks to run `git fetch`; Auto asks for network commands (no one answers here), so the turn runs in Skip.
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        let dir = std::env::temp_dir().join(format!("seq-w43-direct-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let chat = {
            let s = store.lock().unwrap();
            // Stored as is: its agent is the development stand-in, which no CLI on this machine answers to.
            let t: Teammate = serde_json::from_value(
                serde_json::json!({ "id": "juniper", "name": "Juniper", "agent": "fakemate" }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
            s.mate_remember(
                "juniper",
                sequence_core::matememory::GLOBAL,
                "Short answers",
                None,
            )
            .unwrap();
            s.create_thread_as("Chat", "codex", None, "chat", Some(&folder))
                .unwrap()
        };
        let app = Api {
            store: store.clone(),
            trace_db_path: None,
            hub,
            socket: dir.join("approvals.sock"),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        };
        let seen: Arc<Mutex<Vec<AgentEvent>>> = Arc::default();
        let sink = seen.clone();
        let turn = Turn {
            thread_id: chat,
            prompt: "@juniper check the tag".into(),
            agent: "codex".into(),
            mode: Mode::Skip,
            model: Some("gpt-6-luna".into()),
            effort: None,
            project: Some(folder.clone()),
            unattended: false,
            role: Some("lead".into()),
            peer: false,
            device: false,
            teammate: Some("juniper".into()),
            class: seq_usage::RunClass::ChatTurn,
        };
        start_turn(
            &app,
            turn,
            Arc::new(move |e| {
                sink.lock().unwrap().push(e);
                true
            }),
            None,
        )
        .await
        .unwrap();
        let t0 = Instant::now();
        while !seen
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, AgentEvent::Exit { .. }))
        {
            assert!(
                t0.elapsed() < Duration::from_secs(30),
                "the turn never ended; events so far: {:?}",
                seen.lock().unwrap()
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let s = store.lock().unwrap();
        let msgs = s.messages(chat, 0, 200).unwrap();
        let who: Vec<String> = msgs
            .iter()
            .filter(|m| m.kind == "who")
            .map(|m| m.body.clone())
            .collect();
        assert_eq!(who.len(), 1, "{who:?}");
        assert!(who[0].contains("\"agent\":\"tm:juniper\""), "{who:?}");
        assert!(
            msgs.iter().any(|m| m.role == "agent" && m.kind != "who"),
            "the teammate answered in the chat"
        );
        assert!(
            s.threads()
                .unwrap()
                .iter()
                .all(|x| x.parent_id != Some(chat)),
            "no side thread"
        );
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod overview_tests {
    use crate::{Api, Events};
    use sequence_core::approval::{ApprovalHub, Mode};
    use sequence_core::sync::Mutex;
    use sequence_core::teammates::{self as tm, Routine, Teammate};
    use sequence_core::Store;
    use serde_json::{json, Value};
    use std::path::PathBuf;
    use std::sync::Arc;

    struct Sink;
    impl Events for Sink {
        fn emit(&self, _: &str, _: Value) {}
    }

    fn api() -> Api {
        let (hub, _) = ApprovalHub::new(Mode::Ask);
        Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(Sink),
            live: Default::default(),
        }
    }

    fn ms(t: &str) -> i64 {
        t.parse::<jiff::Timestamp>().unwrap().as_millisecond()
    }

    fn pilot(s: &Store, id: &str, name: &str, routine: Option<Routine>) -> Teammate {
        let mut t: Teammate =
            serde_json::from_value(json!({ "id": id, "name": name, "agent": "claude" })).unwrap();
        t.routine = routine;
        s.put_teammate(&t).unwrap();
        t
    }

    #[test]
    fn the_routines_list_says_who_when_next_what_ran_and_what_needs_you() {
        let api = api();
        {
            let s = api.store.lock().unwrap();
            let routine = Routine {
                name: Some("Morning triage".into()),
                prompt: "Sort the inbox".into(),
                enabled: true,
                access: Some(tm::Access::Read),
                at: Some(tm::At {
                    time: "09:00".into(),
                    weekdays: vec![1, 2, 3, 4, 5],
                    since: Some(ms("2026-10-01T00:00:00Z")),
                    tz: Some("America/New_York".into()),
                }),
                ..Default::default()
            };
            pilot(&s, "juniper", "Juniper", Some(routine));
            pilot(&s, "miso", "Miso", None);
            let done = s
                .begin_routine_run("juniper", "every", "running", "")
                .unwrap();
            s.set_routine_thread(done, 41).unwrap();
            s.end_routine_run(done, "done", "All good").unwrap();
            let failed = s
                .begin_routine_run("juniper", "late", "running", "")
                .unwrap();
            s.set_routine_thread(failed, 42).unwrap();
            s.end_routine_run(failed, "failed", "Build broke").unwrap();
            s.put_held(
                "a1",
                "run",
                Some(42),
                "juniper",
                "Bash",
                "git push",
                &Value::Null,
                i64::MAX,
            )
            .unwrap();
        }
        // Friday 10:00 in New York, after that morning's run.
        let now = ms("2026-10-30T14:00:00Z");
        let rows = api
            .routines_overview_at(None, now, &jiff::tz::TimeZone::UTC)
            .unwrap();
        assert_eq!(rows.len(), 1, "a Pilot with no routine has no row");
        let row = &rows[0];
        assert_eq!(row.id, "juniper");
        assert_eq!(row.pilot, "Juniper");
        assert_eq!(row.agent, "claude");
        assert_eq!(row.title, "Morning triage");
        assert_eq!(row.tz, "America/New_York");
        let started = row.runs[0].started_at;
        assert!(started > 0);
        let expect = tm::next_run(&row.routine, Some(started), now, &jiff::tz::TimeZone::UTC);
        // The pending question now takes precedence. The same next slot returns once the question is settled.
        assert_eq!(row.next_at, None);
        assert_eq!(row.waiting_for, Some("answer"));
        api.store
            .lock()
            .unwrap()
            .settle_live_held("a1", tm::HeldState::Denied)
            .unwrap();
        let ready = api
            .routines_overview_at(None, now, &jiff::tz::TimeZone::UTC)
            .unwrap();
        assert_eq!(ready[0].waiting_for, None);
        assert_eq!(ready[0].next_at, expect);
        assert_eq!(
            [row.runs[0].status.as_str(), row.runs[0].trigger.as_str()],
            ["failed", "late"]
        );
        assert_eq!(row.runs[1].status, "done");
        let ask = row.needs_you.as_ref().unwrap();
        assert_eq!((ask.label.as_str(), ask.thread_id), ("git push", Some(42)));
        {
            let s = api.store.lock().unwrap();
            let mut t = s.teammate("juniper").unwrap().unwrap();
            t.routine.as_mut().unwrap().enabled = false;
            s.put_teammate(&t).unwrap();
        }
        let off = api
            .routines_overview_at(None, now, &jiff::tz::TimeZone::UTC)
            .unwrap();
        assert_eq!(off[0].next_at, None);
    }

    #[test]
    fn routine_rows_report_the_local_placement_required_for_run_now() {
        let api = api();
        let routine = Routine {
            prompt: "Check CI".into(),
            enabled: true,
            every_minutes: Some(30),
            ..Default::default()
        };
        {
            let s = api.store.lock().unwrap();
            let mut defaults = s.pilot_defaults().unwrap();
            defaults.sandbox = Some("auto".into());
            s.set_pilot_defaults(&defaults).unwrap();
            pilot(&s, "atlas", "Atlas", Some(routine.clone()));
            let mut local = pilot(&s, "fern", "Fern", Some(routine.clone()));
            local.pilot.sandbox = Some("This computer".into());
            s.put_teammate(&local).unwrap();
            let mut linked = pilot(&s, "tide", "Tide", Some(routine));
            linked.pilot.sandbox = Some("local".into());
            linked.device = Some(tm::Device {
                key: "a".repeat(64),
                name: "Desk".into(),
            });
            s.put_teammate(&linked).unwrap();
        }
        let rows = api.routines_overview(None).unwrap();
        assert_eq!(rows.len(), 3);
        for row in rows {
            let value = serde_json::to_value(&row).unwrap();
            assert_eq!(value["pilot_local"], row.id == "fern", "{}", row.id);
        }
    }

    /// A row says what a run may really do: a routine saved to make changes only looks once its Pilot is Read only.
    #[test]
    fn a_read_only_pilots_routine_row_says_it_only_looks() {
        let api = api();
        let routine = |access| Routine {
            prompt: "Check CI".into(),
            enabled: true,
            every_minutes: Some(30),
            access: Some(access),
            ..Default::default()
        };
        let row = |api: &Api| {
            let rows = api
                .routines_overview_at(None, 0, &jiff::tz::TimeZone::UTC)
                .unwrap();
            (rows[0].looks, rows[0].pilot_reads_only)
        };
        let mut t = pilot(
            &api.store.lock().unwrap(),
            "atlas",
            "Atlas",
            Some(routine(tm::Access::Read)),
        );
        assert_eq!(row(&api), (true, false));
        t.routine = Some(routine(tm::Access::Work));
        api.store.lock().unwrap().put_teammate(&t).unwrap();
        assert_eq!(row(&api), (false, false));
        t.pilot.permission = Some(sequence_core::pilots::Permission::ReadOnly);
        api.store.lock().unwrap().put_teammate(&t).unwrap();
        assert_eq!(row(&api), (true, true));
    }

    #[test]
    fn a_migrated_remote_routine_can_be_switched_off_and_edited() {
        let api = api();
        let mut r = Routine {
            enabled: true,
            prompt: "Check CI".into(),
            every_minutes: Some(30),
            access: Some(tm::Access::Read),
            notice: Some(tm::ACCESS_NOTICE.into()),
            ..Default::default()
        };
        {
            let s = api.store.lock().unwrap();
            let mut t = pilot(&s, "atlas", "Atlas", Some(r.clone()));
            t.device = Some(tm::Device {
                key: "a".repeat(64),
                name: String::new(),
            });
            s.put_teammate(&t).unwrap();
        }
        let save = |r| api.teammate_routine_set("atlas".into(), Some(r));
        r.enabled = false;
        assert!(!save(r.clone()).unwrap().routine.unwrap().enabled);
        r.name = Some("Test results".into());
        assert_eq!(save(r.clone()).unwrap().routine.unwrap().name, r.name);
        r.enabled = true;
        assert_eq!(save(r).unwrap_err(), crate::routines::READ_ONLY_HERE);
        assert!(!api.routines_overview(None).unwrap()[0].routine.enabled);
    }

    #[tokio::test]
    async fn a_thread_cannot_allow_a_live_question_after_the_routine_is_turned_off() {
        use sequence_core::approval::Decision;
        let api = api();
        api.hub.set_run_held("r", 60_000);
        let hub = api.hub.clone();
        let question = tokio::spawn(async move { hub.ask_person("r", "Bash", Value::Null).await });
        tokio::task::yield_now().await;
        let id = api.hub.pending_ids().remove(0);
        {
            let s = api.store.lock().unwrap();
            let t = pilot(&s, "atlas", "Atlas", Some(Routine::default()));
            let run = s
                .start_routine_run(&t.id, "every", tm::routine_rev(&t).as_deref())
                .unwrap();
            let thread = s.create_thread("Routine", "claude", None).unwrap();
            s.set_routine_thread(run, thread).unwrap();
            s.put_held(
                &id,
                "r",
                Some(thread),
                &t.id,
                "Bash",
                "npm test",
                &Value::Null,
                i64::MAX,
            )
            .unwrap();
        }
        assert!(!api.respond_approval(id.clone(), Decision::Allow));
        assert!(api.respond_approval(id, Decision::Deny));
        assert_eq!(question.await.unwrap(), Decision::Deny);
    }

    #[test]
    fn a_busy_or_braked_routine_has_no_next_time() {
        let api = api();
        pilot(
            &api.store.lock().unwrap(),
            "atlas",
            "Atlas",
            Some(Routine {
                enabled: true,
                prompt: "Check CI".into(),
                every_minutes: Some(30),
                since: Some(0),
                ..Default::default()
            }),
        );
        let next = || {
            api.routines_overview_at(None, 86_400_000, &jiff::tz::TimeZone::UTC)
                .unwrap()
                .remove(0)
        };
        assert!(next().next_at.is_some());
        api.store.lock().unwrap().mark_seen(1).unwrap();
        assert_eq!(next().next_at, None, "paused for inactivity");
        assert_eq!(next().waiting_for, Some("activity"));
        {
            let s = api.store.lock().unwrap();
            s.set_brake_hours(0).unwrap();
            s.start_routine_run("atlas", "every", None).unwrap();
        }
        assert_eq!(next().next_at, None, "still running");
        assert_eq!(next().waiting_for, Some("run"));
    }
    /// A Pilot on another computer cannot take a routine that only looks: the wire to it cannot carry a read-only seat,
    /// so the save fails closed rather than running it with the Pilot's full access there.
    #[test]
    fn a_pilot_on_another_computer_cannot_take_a_routine_that_only_looks() {
        let api = api();
        {
            let s = api.store.lock().unwrap();
            let mut t = pilot(&s, "atlas", "Atlas", None);
            t.device = Some(tm::Device {
                key: "a".repeat(64),
                name: "Desk".into(),
            });
            s.put_teammate(&t).unwrap();
        }
        let routine = |access| Routine {
            prompt: "Check CI".into(),
            enabled: true,
            every_minutes: Some(30),
            access,
            ..Default::default()
        };
        let refused = api
            .teammate_routine_set("atlas".into(), Some(routine(Some(tm::Access::Read))))
            .unwrap_err();
        assert!(refused.contains("this computer"), "{refused}");
        let unsaid = api
            .teammate_routine_set("atlas".into(), Some(routine(None)))
            .unwrap_err();
        assert!(
            unsaid.contains("this computer"),
            "no access only looks: {unsaid}"
        );
        assert!(api
            .teammate_routine_set("atlas".into(), Some(routine(Some(tm::Access::Work))))
            .is_ok());
        // A Read only Pilot's routine only looks whatever it was saved with, so its computer cannot take it either.
        {
            let s = api.store.lock().unwrap();
            let mut t = s.teammate("atlas").unwrap().unwrap();
            t.pilot.permission = Some(sequence_core::pilots::Permission::ReadOnly);
            s.put_teammate(&t).unwrap();
        }
        let reads = api
            .teammate_routine_set("atlas".into(), Some(routine(Some(tm::Access::Work))))
            .unwrap_err();
        assert!(
            reads.contains("this computer"),
            "a Read only Pilot: {reads}"
        );
    }
}
