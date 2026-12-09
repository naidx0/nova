//! The frame on the person's own data (nova-data `Real`): the workspace, each project's threads, the pilots with
//! their live status, unread counts. Route keys: `t<id>` for a thread, the pilot's id for a DM.

use std::collections::HashMap;

use gpui::SharedString;
use nova_data::sequence_core::pilots::{PilotState, PilotStatus};
use nova_data::sequence_core::group::{ChatMember, MemberKind};
use nova_data::sequence_core::store::{Chat, Thread};
use nova_data::sequence_core::teammates::Teammate;
use nova_data::Api;
use nova_kit::icons::{self, Mark};
use nova_kit::marks::{palette, Family, Logo, LogoContent, MarkSpec};
use nova_kit::theme::avatar;
use nova_kit::{shortcut, MarkState};
use nova_shell::{Channel, Dm, DmWho, Kind, NavItem, Route, Section, SidebarModel};

/// The route key of thread `id`.
pub fn thread_key(id: i64) -> String {
    format!("t{id}")
}

/// The thread a route key names.
pub fn thread_id(key: &str) -> Option<i64> {
    key.strip_prefix('t')?.parse().ok()
}

#[cfg(test)]
thread_local! {
    /// How often `dm_pilot` read the store (862: a redraw must not).
    pub static DM_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The Pilot whose DM thread `id` is, while it is a current Pilot on this computer: a removed Pilot's or
/// another device's old DM is no DM here (826 review), the one rule `route_of` and the chat's `Real::thread` share.
pub fn dm_pilot(api: &Api, id: i64) -> Option<String> {
    #[cfg(test)]
    DM_READS.with(|r| r.set(r.get() + 1));
    let mate = api.ui_store().lock().ok().and_then(|s| nova_data::seq_shell::dm::teammate_of(&s, id))?;
    here(&api.teammates_list(None).ok()?, &mate).then_some(mate)
}

/// Whether teammate `id` is a current Pilot on this computer, not another computer's.
pub fn here(roster: &[Teammate], id: &str) -> bool {
    roster.iter().any(|t| t.id == id && t.device.is_none())
}

/// The thread a Pilot's DM still is once that Pilot is removed or runs on another computer (862): `None` while it
/// is here, or when `mate` never had a DM.
pub fn gone_dm(api: &Api, mate: &str) -> Option<i64> {
    let id = api.ui_store().lock().ok().and_then(|s| nova_data::seq_shell::dm::dm_thread(&s, mate))?;
    (!here(&api.teammates_list(None).ok()?, mate)).then_some(id)
}

/// Bus topics after which a Pilot may be gone, or on another computer, or back here.
pub fn moves_pilots(topic: &str) -> bool {
    matches!(topic, "teammates://changed" | "devices://changed")
}

/// The route that opens thread `id`: its Pilot's DM when it is one (so it never opens as a channel that offers
/// reactions, 826), else the thread. Every door that opens a stored thread by its id goes through here.
pub fn route_of(api: &Api, id: i64) -> Route {
    match dm_pilot(api, id) {
        Some(mate) => Route::Dm(mate.into()),
        None => Route::Channel(thread_key(id).into()),
    }
}

pub(crate) fn seed(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// A pilot's mark: the look saved on its profile (merged with locally kept colour and body), else one drawn from its id.
pub fn mark_of(t: &Teammate) -> Mark {
    let local = crate::pages::foundations::settings::get(&format!("marks.{}", t.id))
        .and_then(|v| nova_kit::marks::body::load(&v));
    let spec = match (&t.pilot.mark, local) {
        (Some(m), Some(l)) => {
            let s = MarkSpec {
                colour: l.colour.or(m.colour.map(|c| c as usize)),
                ..MarkSpec::new(Family::parse(&m.family).unwrap_or(Family::Lines), m.lines.clamp(2, 8) as u8, m.angle as f32, m.seed as u64)
            };
            nova_kit::marks::body::carry(&l, &s);
            s
        }
        (Some(m), None) => {
            let base = MarkSpec::new(Family::parse(&m.family).unwrap_or(Family::Lines), m.lines.clamp(2, 8) as u8, m.angle as f32, m.seed as u64);
            let c = nova_kit::marks::stored_colour(m.seed, m.colour);
            let s = base.colour(c);
            nova_kit::marks::body::carry(&base, &s);
            s
        }
        (None, Some(l)) => l,
        (None, None) => MarkSpec::from_seed(seed(&t.id)),
    };
    icons::pilot(&t.id, &t.name, spec)
}

/// The agent a thread runs on, drawn as a mark ("Claude Code", "Codex").
pub fn agent_mark(agent: &str) -> Mark {
    let name = match nova_data::sequence_core::detect::KNOWN.iter().find(|k| k.0 == agent) {
        Some(k) => k.1.to_string(),
        // An ACP agent the picker offers is no detected CLI: the registry names it.
        None => nova_data::sequence_core::failover::agent_label(agent),
    };
    icons::pilot(&format!("agent:{agent}"), &name, MarkSpec::from_seed(seed(agent)))
}

/// A pilot's live state, its status line and whether it is at work.
pub fn status_of(s: Option<&PilotStatus>) -> (MarkState, SharedString, bool) {
    let Some(s) = s else { return (MarkState::Idle, "Idle".into(), false) };
    let (status, label) = match s.state {
        PilotState::Thinking => ("thinking", "Thinking".to_string()),
        PilotState::Searching => ("searching", "Searching".to_string()),
        PilotState::Reading => ("reading", "Reading".to_string()),
        PilotState::Writing => ("writing", "Writing".to_string()),
        PilotState::Working => ("working", "Working".to_string()),
        PilotState::Waiting => ("waiting", "Needs you".to_string()),
        PilotState::Error => ("error", "Stopped on an error".to_string()),
        PilotState::Done => ("done", "Done".to_string()),
        PilotState::Watching => ("watching", format!("Watching {}", s.watching)),
        PilotState::Paused => ("idle", "Paused".to_string()),
        PilotState::Idle => ("idle", "Idle".to_string()),
        PilotState::HandingOff => ("handing_off", s.task.as_deref().map_or_else(|| "Handing off".to_string(), |t| format!("Handed on {t}"))),
    };
    let working = matches!(
        s.state,
        PilotState::Thinking
            | PilotState::Searching
            | PilotState::Reading
            | PilotState::Writing
            | PilotState::Working
            | PilotState::Waiting
    );
    // The kit's mark reads the core's names back; handing off is one of the two states our own (pilot-states-plan).
    let mark = if s.state == PilotState::HandingOff { MarkState::HandingOff } else { MarkState::from_status(status) };
    (mark, label.into(), working)
}

/// `threads` with the status another of the person's computers says now of each one it runs (`peers/env.rs`): what
/// the device sync stored can be old, and a thread whose computer went while it worked reads `off`, never running.
pub fn with_live_status(api: &Api, mut threads: Vec<Thread>) -> Vec<Thread> {
    let Some(env) = nova_data::peers::env(api) else { return threads };
    for t in &mut threads {
        if let Some(s) = env.live_status(t.id) {
            t.status = s;
        }
    }
    threads
}

/// The store thread whose chat `route` shows: the thread itself, one opened under another, or the host of a pane.
fn shown_thread(route: &Route) -> Option<i64> {
    match route {
        Route::Channel(k) | Route::Thread(_, k) => thread_id(k),
        Route::Surface(host, _) => shown_thread(host),
        _ => None,
    }
}

/// What a window holds while it shows `route` (`peers/env.rs`): a live watch of the thread when it is a copy of one
/// another of the person's computers runs and this computer's channel is up; `held` stays while it names that thread,
/// and goes (the watch ends) for any other route.
pub fn hold_remote(api: &Api, route: &Route, held: Option<(i64, nova_data::seq_shell::peers::env::ThreadWatch)>) -> Option<(i64, nova_data::seq_shell::peers::env::ThreadWatch)> {
    let id = shown_thread(route)?;
    if held.as_ref().is_some_and(|(h, _)| *h == id) {
        return held;
    }
    drop(held);
    let elsewhere = api.ui_store().lock().ok()?.thread_owner(id).ok().flatten().is_some();
    elsewhere.then(|| Some((id, nova_data::peers::env(api)?.watch_thread(id)))).flatten()
}

/// Whether a thread is at work now (running, waiting on the person, or queued for a slot).
pub fn busy(t: &Thread) -> bool {
    matches!(t.status.as_str(), "running" | "waiting" | "queued")
}

/// The threads the sidebar lists: top-level, not archived, pinned first, newest first.
pub fn listed(api: &Api) -> Vec<Thread> {
    listed_of(api.list_threads().unwrap_or_default())
}

/// [`listed`] of threads already read.
pub fn listed_of(threads: Vec<Thread>) -> Vec<Thread> {
    let mut threads: Vec<Thread> = threads
        .into_iter()
        .filter(|t| t.parent_id.is_none() && !t.archived && matches!(t.kind.as_str(), "chat" | "project"))
        .collect();
    nova_data::sequence_core::sort::by(&mut threads, &|a, b| b.pinned.cmp(&a.pinned).then(b.updated_at.cmp(&a.updated_at)));
    threads
}

/// The top-level threads that read "needs you" and "failed", with a child's state on its lead (#1251): a child (side
/// thread, delegate, routine run) lists no row of its own. "Needs you": the thread, or a child at any depth, waits on an
/// approval in `asking`. "Failed": the thread's own last run failed, or a child that is not archived failed at or after
/// the lead's last activity (the lead's next turn reads the child's report, so an older failure is already answered and
/// the red dot keeps meaning "its last run failed"). The walk up stops at a parent that is not in `all`, and at a cycle.
pub fn rolled_up(all: &[Thread], asking: &std::collections::HashSet<i64>) -> (std::collections::HashSet<i64>, std::collections::HashSet<i64>) {
    let by_id: HashMap<i64, &Thread> = all.iter().map(|t| (t.id, t)).collect();
    let lead = |mut id: i64| {
        let mut seen = std::collections::HashSet::new();
        while let Some(p) = by_id.get(&id).and_then(|t| t.parent_id).filter(|p| by_id.contains_key(p) && seen.insert(id)) {
            id = p;
        }
        id
    };
    let needs = asking.iter().map(|id| lead(*id)).collect();
    let failed = all
        .iter()
        .filter(|t| t.status == "failed" && !t.archived)
        .filter_map(|t| {
            let l = lead(t.id);
            // At or after: a failure in the same millisecond as the lead's last write is not yet answered (PR 1274 gate).
            let after_lead = by_id.get(&l).is_some_and(|lt| t.updated_at >= lt.updated_at);
            (l == t.id || after_lead).then_some(l)
        })
        .collect();
    (needs, failed)
}

/// A group chat and the stored thread behind it, when it has one.
#[derive(Clone)]
pub struct Group {
    pub chat: Chat,
    pub members: Vec<ChatMember>,
    pub thread: Option<Thread>,
}

/// The provider a group's first agent runs on ("claude"; a pilot's `tm:<id>` reads its pilot's agent).
fn lead_agent(api: &Api, members: &[ChatMember]) -> Option<String> {
    let lead = members.iter().find(|m| m.kind == MemberKind::Agent)?;
    let agent = lead.agent.clone().unwrap_or_else(|| lead.id.clone());
    match agent.strip_prefix("tm:") {
        Some(id) => api.teammates_list(None).ok()?.into_iter().find(|t| t.id == id).map(|t| t.agent),
        None => Some(agent),
    }
}

/// The group chats (`chats_list`), each with its members and the thread its turns run on: a chat made from a thread
/// names it (`n<id>`); an older one is the member thread with its title and lead agent (as the Tauri app finds it).
pub fn groups(api: &Api, threads: &[Thread]) -> Vec<Group> {
    api.chats_list()
        .unwrap_or_default()
        .into_iter()
        .map(|chat| {
            let members = api.chat_members(chat.id.clone()).unwrap_or_default();
            let own = chat.id.strip_prefix('n').and_then(|n| n.parse::<i64>().ok());
            let thread = match own {
                Some(id) => threads.iter().find(|t| t.id == id).cloned(),
                None => {
                    let agent = lead_agent(api, &members);
                    threads.iter().find(|t| t.kind == "member" && t.title == chat.title && Some(&t.agent) == agent.as_ref()).cloned()
                }
            };
            Group { chat, members, thread }
        })
        .collect()
}

/// The route key of a group chat with no thread yet.
pub fn group_key(chat_id: &str) -> String {
    format!("g{chat_id}")
}

/// How many things wait for the person (core `waiting`, the count the Home strip reads), with the linked computers'
/// questions and the friends' workspace invites Home's Needs you lists beside them.
pub fn waiting_count(api: &Api) -> usize {
    let invites = api.ws_invites().map(|v| crate::pages::home::real::ws_waits(&crate::pages::settings::people::ws_asks_in(&v)).len()).unwrap_or(0);
    api.ui_store().lock().map(|s| s.waiting(nova_data::now_ms()).map(|w| w.total).unwrap_or(0)).unwrap_or(0) + api.device_questions().len() + invites
}

/// A group's Direct row status (774): its people apart from its Pilots and plain agents, "1 person, 2 Pilots".
pub fn group_status(members: &[ChatMember]) -> String {
    let people = members.iter().filter(|m| m.kind == MemberKind::Person).count();
    let pilots = members.iter().filter(|m| m.kind == MemberKind::Agent && nova_data::sequence_core::groupchat::member_teammate(&m.id).is_some()).count();
    let n = |k: usize, one: &str, many: &str| (k > 0).then(|| format!("{k} {}", if k == 1 { one } else { many }));
    let parts = [n(people, "person", "people"), n(pilots, "Pilot", "Pilots"), n(members.len() - people - pilots, "agent", "agents")];
    parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// The sidebar on the person's data.
/// What a stored thread is, as the sidebar and its own header show it: a channel ("project"), a coding thread (a folder
/// and the code topic or a worktree), else a chat.
pub fn room_kind(t: &Thread) -> Kind {
    if t.kind == "project" {
        return Kind::Channel;
    }
    // A thread in a project folder is a coding thread; one filed as a chat before the namer kept the code topic
    // ("Project folder check" under Chat) reads as one too.
    let codes = t.project.as_deref().is_some_and(|p| !p.is_empty()) || t.worktree.is_some();
    if codes { Kind::Code } else { Kind::Chat }
}

pub fn sidebar(api: &Api) -> SidebarModel {
    // A row's recency past a week is a date in this computer's zone.
    nova_shell::sidebar::on_local_date(|ms| nova_data::local_time(ms).map(|(y, m, d, ..)| (y, m, d)));
    // The current workspace (kept by id; an older value by name), else the first: its projects are the sections.
    let mut list = api.workspaces_list(None).unwrap_or_default();
    let known: std::collections::HashSet<String> = list.iter().map(|w| w.id.clone()).collect();
    let key = crate::pages::foundations::workspace::current_in(api);
    let at = crate::pages::foundations::workspace::shown(&list, key.as_deref());
    // A project no workspace links belongs to Personal (spaces slice 2).
    let anywhere: std::collections::HashSet<String> = list.iter().flat_map(|w| w.projects.iter().cloned()).collect();
    let workspace = (!list.is_empty()).then(|| list.swap_remove(at.unwrap_or(0)));
    let personal = workspace.as_ref().is_none_or(|w| w.personal);
    let name: SharedString = workspace.as_ref().map(|w| w.name.clone()).unwrap_or_else(|| "Sequence".into()).into();
    let logo = Logo { content: LogoContent::Mark(MarkSpec::from_seed(seed(&name))), swatch: palette::GRAPHITE };
    let project_rows = api.projects_list().unwrap_or_default();
    let projects: HashMap<String, String> = project_rows.iter().map(|p| (p.path.clone(), p.name.clone())).collect();
    let unread: HashMap<i64, usize> = api.thread_unread(None).unwrap_or_default().into_iter().map(|u| (u.thread_id, u.unread)).collect();
    let mentions = crate::pages::activity::mentions_by_thread(api);
    let drafts: std::collections::HashSet<String> = api.drafts_list().unwrap_or_default().into_iter().collect();
    // Still-open S1: settled threads and thread colours, one read.
    let marks = api.thread_marks().unwrap_or_default();
    let all = with_live_status(api, api.list_threads().unwrap_or_default());
    // Where each thread runs, as its computer's name and icon in Settings > Where, or the cloud. New-thread plan slice
    // 4: a thread's line names its computer only when it isn't this one.
    let places = crate::computers::Places::read(api, all.iter().map(|t| t.id));
    // Threads whose run waits on an approval (held in the hub's memory, not the store): their rows read "needs you".
    let asking: std::collections::HashSet<i64> = api.approvals_pending().iter().filter_map(|q| q.thread_id()).collect();
    // #1251: a side thread or delegated child lists no row of its own, so its question and its failure show on its lead.
    let (needs, failed) = rolled_up(&all, &asking);
    // A thread's own chat (`n<id>`: its people and agents) keeps it in its project; the app's older group chats list apart.
    let groups: Vec<Group> = groups(api, &all).into_iter().filter(|g| !g.chat.id.starts_with('n')).collect();
    let grouped: std::collections::HashSet<i64> = groups.iter().filter_map(|g| g.thread.as_ref().map(|t| t.id)).collect();
    let title_of = |p: &str| projects.get(p).cloned().unwrap_or_else(|| p.replace('\\', "/").rsplit('/').next().unwrap_or(p).to_string());
    // A project Remove took out hides with its threads.
    let removed = workspace.as_ref().map(|w| crate::pages::foundations::workspace::removed(api, &w.id)).unwrap_or_default();
    // Only the current workspace's threads; a projectless one, or one no workspace links, lists under Personal only.
    let linked = |p: &String| workspace.as_ref().is_none_or(|w| w.projects.contains(p)) || (personal && !anywhere.contains(p));
    // A thread in a folder no workspace links (a chat's default folder), or in none, lists in the workspace it was made
    // in; one whose workspace this store no longer knows, under Personal.
    let homes = api.ui_store().lock().ok().and_then(|s| s.thread_workspaces().ok()).unwrap_or_default();
    let shown = |t: &Thread| match t.project.as_ref().filter(|p| !p.is_empty() && anywhere.contains(*p)) {
        Some(p) => !removed.contains(p) && linked(p),
        None => match homes.get(&t.id).filter(|w| known.contains(*w)) {
            Some(home) => workspace.as_ref().is_some_and(|w| &w.id == home),
            None => personal,
        },
    };
    // BRAND 10: channels in one flat list and threads in another, newest first; no project folders and nothing nested.
    // A lead that plans and starts side threads (kind "project") is a channel, and its row says its project. A thread
    // that writes code in a project is a coding thread; a side thread with its own worktree lists in Threads too, with
    // the channel it came from, never under it.
    let replies: HashMap<i64, String> = {
        let ui = api.ui_store();
        let s = ui.lock().ok();
        // A Pilot's sub-threads list as rows too (below), so they need their line: else an answered one read "No messages
        // yet".
        let side = all.iter().filter(|t| t.parent_id.is_some() && !t.archived && t.worktree.is_none()).cloned();
        listed_of(all.clone()).into_iter().chain(side).filter(|t| shown(t) && (room_kind(t) == Kind::Chat || t.worktree.is_none()) && !busy(t)).filter_map(|t| {
            let t = &t;
            let s = s.as_ref()?;
            // A channel's line is its newest message whoever said it ("No messages yet" after a hello); a
            // chat's is its newest answer, else its newest words ("No messages yet" beside an unread dot).
            let said = if room_kind(t) == Kind::Channel { s.last_said(t.id).ok()? } else { s.last_answer(t.id).ok()?.or(s.last_said(t.id).ok()?) };
            Some((t.id, said?))
        }).collect()
    };
    // The folder every chat starts in when the person picked none: its rows do not name it.
    let usual = nova_data::default_folder_path().map(|p| p.to_string_lossy().into_owned());
    let row_of = |t: &Thread, kind: Kind, from: Option<&Thread>| {
        let path = t.project.as_deref().or(from.and_then(|f| f.project.as_deref())).filter(|p| !p.is_empty());
        let project = path.map(title_of);
        // Plan section 14: a coding thread wears its project's tile; a chat keeps its glyph.
        let tile = kind.is_code().then(|| crate::project::thread_tile(path, &project_rows)).flatten();
        let asks = if from.is_some() { asking.contains(&t.id) } else { needs.contains(&t.id) };
        let fails = if from.is_some() { t.status == "failed" } else { failed.contains(&t.id) };
        let line = if kind.is_code() {
            // Its folder, then its branch, else its newest answer as a chat says it. The row parts a line at SEP, so an
            // answer's own stays one part.
            let said = || replies.get(&t.id).and_then(|r| preview(r)).map(|l| one_part(&l));
            let at = t.worktree.as_ref().map(|w| w.branch.clone()).or_else(said).filter(|a| Some(a) != project.as_ref());
            let state = nova_shell::SessionStatus::from_thread(&t.status, asks).map(|s| s.word().to_string());
            let on = places.elsewhere(t.id).map(String::from);
            // The folder it works in leads the line, quiet like the rest of it, so every coding row says where it works;
            // the default folder says nothing new and is left off.
            let named = project.clone().filter(|_| path != usual.as_deref());
            Some(on.into_iter().chain(named).chain(at).chain(state).collect::<Vec<_>>().join(nova_kit::typeface::SEP))
        } else {
            chat_line(t, replies.get(&t.id).map(String::as_str))
        };
        Channel {
            key: thread_key(t.id).into(),
            name: t.title.clone().into(),
            live: busy(t),
            unread: unread.get(&t.id).copied().filter(|n| *n > 0).map(|n| n as u32),
            mentions: mentions.get(&t.id).copied(),
            needs: asks,
            failed: fails,
            draft: drafts.contains(&thread_key(t.id)),
            kind,
            project: project.map(Into::into),
            line: line.filter(|l| !l.is_empty()).map(Into::into),
            from: from.map(|f| thread_key(f.id).into()),
            icon: None,
            place: (kind != Kind::Channel).then(|| places.of(t.id)),
            unbranched: kind.is_code() && t.worktree.as_ref().is_none_or(|w| w.branch.is_empty()),
            computer: Some(places.computer(t.id)).filter(|c| kind != Kind::Channel && c.editable()).map(|c| c.name.clone()),
            tile,
            settled_at: marks.get(&t.id).and_then(|m| m.settled_at),
            color: marks.get(&t.id).and_then(|m| m.color.as_deref()).and_then(nova_data::sequence_core::project_look::color_hex),
            muted: false,
            active_at: Some(t.updated_at).filter(|at| *at > 0),
        }
    };
    let listed_all = listed_of(all.clone());
    let pinned: Vec<Route> = listed_all.iter().filter(|t| t.pinned).map(|t| Route::Channel(thread_key(t.id).into())).collect();
    let tops: Vec<Thread> = listed_all.into_iter().filter(|t| !grouped.contains(&t.id) && shown(t)).collect();
    let mut channels: Vec<Channel> = Vec::new();
    let mut threads: Vec<(i64, Channel)> = Vec::new();
    for t in &tops {
        match room_kind(t) {
            Kind::Channel => channels.push(row_of(t, Kind::Channel, None)),
            k => threads.push((t.updated_at, row_of(t, k, None))),
        }
    }
    // The top-level thread a side thread hangs under, however deep (the walk stops at a missing parent or a cycle).
    let by_id: HashMap<i64, &Thread> = all.iter().map(|t| (t.id, t)).collect();
    let tops_by_id: HashMap<i64, &Thread> = tops.iter().map(|t| (t.id, t)).collect();
    // A Pilot's DM lists no row of its own (its Pilot's row opens it), so its sub-threads hang under it here.
    let pilot_dms: HashMap<i64, Thread> = {
        let mates = api.teammates_list(None).unwrap_or_default();
        let ui = api.ui_store();
        let s = ui.lock().unwrap();
        mates.iter().filter_map(|m| nova_data::seq_shell::dm::dm_thread(&s, &m.id)).filter_map(|id| s.thread(id).ok().flatten().map(|t| (id, t))).collect()
    };
    let top_of = |t: &Thread| {
        let (mut at, mut steps) = (t, 0);
        while let Some(p) = at.parent_id.and_then(|id| by_id.get(&id).copied()) {
            (at, steps) = (p, steps + 1);
            if steps > all.len() {
                return None;
            }
        }
        at.parent_id.and_then(|p| pilot_dms.get(&p)).or_else(|| tops_by_id.get(&at.id).copied())
    };
    // Every sub-thread a Pilot starts lists in Threads, live; a channel's side thread lists only with
    // its own worktree (a reply or an aside there stays in the channel).
    for t in all.iter().filter(|t| t.parent_id.is_some() && !t.archived) {
        let Some(top) = top_of(t) else { continue };
        if t.worktree.is_some() || pilot_dms.contains_key(&top.id) {
            let kind = if t.worktree.is_some() { Kind::Code } else { room_kind(t) };
            threads.push((t.updated_at, row_of(t, kind, Some(top))));
        }
    }
    // The Pilot DMs with a sub-thread at work, at any depth; that Pilot reads as working.
    let busy_dms: std::collections::HashSet<i64> = all.iter().filter(|t| t.parent_id.is_some() && !t.archived && busy(t)).filter_map(&top_of).map(|top| top.id).filter(|id| pilot_dms.contains_key(id)).collect();
    // Threads sort evenly: newest activity first, and a
    // run at work is activity now, so it never sits low however long ago it started.
    nova_data::sequence_core::sort::by_key(&mut threads, |(at, c)| (std::cmp::Reverse(c.live), std::cmp::Reverse(*at)));
    let mut threads: Vec<Channel> = threads.into_iter().map(|(_, c)| c).collect();
    // Group chats are Direct chats: a row in the Direct list under the people and
    // Pilots, with a stacked face of the group's first members, on the chat's own `g<chat>` route.
    // The workspace's people are you and the friends the peer node lists, in the order this machine first saw them: each
    // keeps a colour of their own among them, in a Direct row, a group's face stack and a chat alike.
    let friends = api.live.get().and_then(|l| l.peers.get().cloned()).map(|p| nova_data::peers::friends(&p)).unwrap_or_default();
    crate::people::set_roster(Some(crate::people::first_seen(std::iter::once(crate::people::ME.to_string()).chain(friends.iter().map(|f| f.key.clone())))));
    let mates = api.teammates_list(None).unwrap_or_default();
    // The archive box on hover gives more information. What it says of each settled thread: the Pilot whose DM it
    // came from, else its agent; the other computer it ran on; its branch; its PR's last read state, else a stopped or failed run.
    let settled: Vec<nova_shell::sidebar::Settled> = {
        use nova_kit::overlays::Lead;
        let ui = api.ui_store();
        let s = ui.lock().unwrap();
        let dm_mates: HashMap<i64, &Teammate> = mates.iter().filter_map(|m| nova_data::seq_shell::dm::dm_thread(&s, &m.id).map(|id| (id, m))).collect();
        all.iter()
            .filter(|t| marks.get(&t.id).is_some_and(|m| m.settled_at.is_some()))
            .map(|t| {
                let pilot = top_of(t).and_then(|top| dm_mates.get(&top.id));
                let by = match pilot {
                    Some(m) => Some((Lead::Mark(mark_of(m)), m.name.clone().into())),
                    None => nova_kit::catalog::Provider::parse(&t.agent).map(|p| (Lead::Icon(p.icon()), p.product().into())),
                };
                nova_shell::sidebar::Settled {
                    key: thread_key(t.id).into(),
                    by,
                    computer: places.elsewhere(t.id),
                    branch: t.worktree.as_ref().map(|w| w.branch.clone().into()),
                    end: nova_shell::sidebar::Ending::of(s.session_pr_state(t.id).ok().flatten().as_deref(), &t.status),
                }
            })
            .collect()
    };
    let face_of = |m: &ChatMember| -> nova_kit::overlays::Lead {
        use nova_kit::overlays::Lead;
        match m.kind {
            MemberKind::Person => Lead::Avatar(crate::chat::add::initials(&m.name).into(), crate::people::fill(&m.id)),
            MemberKind::Agent => match nova_data::sequence_core::groupchat::member_teammate(&m.id).and_then(|id| mates.iter().find(|t| t.id == id)) {
                Some(t) => Lead::Mark(mark_of(t)),
                None => match nova_kit::catalog::Provider::parse(m.agent.as_deref().unwrap_or("")) {
                    Some(p) => Lead::Icon(p.icon()),
                    None => Lead::Avatar(crate::chat::add::initials(&m.name).into(), avatar::UNKNOWN),
                },
            },
        }
    };
    let group_rows: Vec<Dm> = groups
        .iter()
        .map(|g| Dm {
            key: group_key(&g.chat.id).into(),
            who: DmWho::Group(g.members.iter().map(&face_of).collect()),
            name: g.chat.title.clone().into(),
            status: group_status(&g.members).into(),
            working: g.thread.as_ref().is_some_and(busy),
            live: MarkState::Idle,
            unread: None,
            presence: None,
            latest: None,
        })
        .collect();
    let mut friend_unread: HashMap<String, Option<u32>> = HashMap::new();
    // Peer chats this machine is in (the peer node's store): they open the peer thread, `peer:<chat>`.
    // Each with the messages past the person's last read (1236).
    let local: std::collections::HashSet<i64> = all.iter().map(|t| t.id).collect();
    let peer_chats: Vec<Channel> = api
        .live
        .get()
        .and_then(|l| l.peers.get().cloned().map(|p| (nova_data::peers::chats_with_unread(api, &l.data, &p), p)))
        .map(|(chats, p)| {
            // The chat that is only you and a friend lives with that friend, on their
            // People row (its unread count too), never again as a thread named after them.
            chats
                .into_iter()
                .filter(|(c, unread, _)| match nova_data::peers::dm_partner(&p, c).into_iter().find(|k| friends.iter().any(|f| &f.key == k)) {
                    Some(k) => {
                        friend_unread.insert(k, *unread);
                        false
                    }
                    None => peer_listed(&c.chat_id, &local, personal),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
        .into_iter()
        .map(|(c, unread, said)| peer_row_in(api, c, unread, said))
        .collect();
    // A chat with a friend's Pilot is a chat: it lists with the threads.
    threads.extend(peer_chats);
    let mut sections: Vec<Section> = Vec::new();
    if !channels.is_empty() {
        sections.push(Section { title: nova_shell::sidebar::CHANNELS.into(), channels });
    }
    // The Threads head always stays: it shows with no threads under it, and nothing under it says so (people can
    // tell whether something is under it).
    sections.push(Section { title: nova_shell::sidebar::THREADS.into(), channels: threads });
    // Threads pinned in the store (Pin before the sidebar was the person's) open the Pinned block; the layout's pins go first.
    let waiting = waiting_count(api);
    let status: Vec<PilotStatus> = api.pilots_status().unwrap_or_default();
    let ui = api.ui_store();
    let ui_guard = ui.lock().ok();
    let mut direct: Vec<Dm> = mates
        .iter()
        .filter(|t| t.device.is_none())
        .map(|t| {
            let st = status.iter().find(|s| s.id == t.id);
            let (live, label, working) = status_of(st);
            // 1236: its DM's unread count, and while it is idle its last line in place of "Idle" (Grok).
            // Read on the UI's own connection (1055); the reply is its streamed rows joined, decoded (review HIGH 1).
            let dm = ui_guard.as_ref().and_then(|s| nova_data::seq_shell::dm::dm_thread(s, &t.id).map(|id| (id, outcome(s, id))));
            // A sub-thread it started is at work: so is the Pilot, whatever its own turn says.
            let sub_busy = !working && dm.as_ref().is_some_and(|(id, _)| busy_dms.contains(id));
            let (live, label, working) = if sub_busy { (MarkState::Working, "Working".into(), true) } else { (live, label, working) };
            let idle = !sub_busy && st.is_none_or(|s| matches!(s.state, PilotState::Idle | PilotState::Done));
            // R2: the bot row's second line is its latest message whatever its state (Reason's teammate row).
            let latest: Option<SharedString> = dm.as_ref().and_then(|(_, r)| r.as_deref().and_then(preview)).map(Into::into);
            let last = dm.as_ref().and_then(|(_, r)| r.as_deref().and_then(preview)).filter(|_| idle);
            let unread = dm.and_then(|(id, _)| unread.get(&id).copied()).filter(|n| *n > 0).map(|n| n as u32);
            Dm { key: t.id.clone().into(), who: DmWho::Pilot(mark_of(t)), name: t.name.clone().into(), status: last.map_or(label, Into::into), working, live, unread, presence: None, latest }
        })
        .collect();
    drop(ui_guard);
    // 1239: one row per friend while the peer node runs, under the Pilots and above the groups.
    direct.extend(friends.into_iter().map(|f| {
        let unread = friend_unread.get(&f.key).copied().flatten();
        Dm { unread, ..person_row(f) }
    }));
    direct.extend(group_rows);
    SidebarModel {
        workspace: name,
        logo,
        nav: vec![
            NavItem { icon: "plus", label: "New".into(), meta: Some(shortcut("cmd-n")), route: Route::NewThread },
            // As in Reason's sidebar, Search is a row under New; it opens search, as Cmd+Shift+K does.
            NavItem { icon: "search", label: "Search".into(), meta: Some(shortcut("cmd-shift-k")), route: Route::Search(SharedString::default()) },
            // Home holds Needs you (docs/sidebar-clean-plan.md slice 1): the waiting count lights its row.
            NavItem { icon: nova_shell::sidebar::HOME_ICON, label: "Home".into(), meta: (waiting > 0).then(|| waiting.to_string().into()), route: Route::Home },
            // docs/sidebar-clean-plan.md slice 3: Activity and Mission Control leave the sidebar; the board opens beside
            // a chat (Board in Details) and Needs you is Home's.
        ],
        sections,
        direct,
        user: {
            let me = nova_kit::platform::me();
            (me.initials.into(), me.name.into(), crate::people::fill(crate::people::ME))
        },
        small_pilots: false,
        show_marks: true,
        rows_per_section: nova_shell::sidebar::FOLD_AT,
        pinned,
        direct_at: None,
        recent: recent_opened(),
        usage: crate::pages::foundations::usage_corner::marks_of(api),
        // R2: no store field says a session's PR state or file count yet; the row reads its channel's live and needs flags.
        sessions: Vec::new(),
        settled,
        // A Pilot at work in a thread: the two rows of one ask, counted once at the sidebar's foot.
        works_in: status.iter().filter_map(|s| s.thread_id.map(|t| (SharedString::from(s.id.clone()), SharedString::from(thread_key(t))))).collect(),
    }
}

/// The settings key of the places the person opened, newest first (a JSON list of row keys): what Search opens on
/// before anything is typed. Opening a place puts it on top.
pub const RECENT_OPENED: &str = "sidebar.recent.opened";
const RECENT_KEPT: usize = 24;

pub fn recent_opened() -> Vec<SharedString> {
    use crate::pages::foundations::settings;
    settings::get(RECENT_OPENED).and_then(|s| crate::json_from_str::<Vec<String>>(&s).ok()).unwrap_or_default().into_iter().map(Into::into).collect()
}

pub fn set_recent_opened(keys: &[SharedString]) {
    let keys: Vec<&str> = keys.iter().take(RECENT_KEPT).map(|k| k.as_ref()).collect();
    crate::pages::foundations::settings::set(RECENT_OPENED, &serde_json::to_string(&keys).unwrap_or_else(|_| "[]".into()));
}

/// The person opened `route`: a thread or channel goes to the top of Recent's list, in the model and the settings.
pub fn note_opened(model: &mut SidebarModel, route: &Route) {
    let key = match route {
        Route::Channel(k) | Route::Thread(_, k) => k,
        _ => return,
    };
    if model.recent.first() == Some(key) {
        return;
    }
    model.recent.retain(|k| k != key);
    model.recent.insert(0, key.clone());
    model.recent.truncate(RECENT_KEPT);
    set_recent_opened(&model.recent);
}

/// The first line of a message with words on it, as a row's status.
/// A chat row's second line ("Chat" under the name said nothing): what it is doing
/// while it works, else the first line of its newest answer, without Markdown's marks.
/// `reply`: its newest answer (`Store::last_reply`). Nothing said and nothing wrong: no line.
/// Whether peer chat `chat` gets a Threads row of its own.
/// A shared chat stays listed when its id is `n` plus an integer this machine also uses for a local thread: those
/// are different rooms. A chat joined from someone else lists only in Personal. (A chat with one friend is their
/// People row: `dm_partner`.)
pub fn peer_listed(chat: &str, local: &std::collections::HashSet<i64>, personal: bool) -> bool {
    let _ = (chat, local);
    personal
}

/// [`peer_row`] with the person's own marks on it from the store: settled.
pub fn peer_row_in(api: &Api, c: nova_data::peers::Chat, unread: Option<u32>, said: Option<String>) -> Channel {
    let settled_at = nova_data::peers::settled_at(api, &c.chat_id);
    Channel { settled_at, ..peer_row(c, unread, said) }
}

/// A peer chat's Threads row: it opens the peer thread, `peer:<chat>`, with its unread count and its newest words.
pub fn peer_row(c: nova_data::peers::Chat, unread: Option<u32>, said: Option<String>) -> Channel {
    // The link being up is no work: a row shimmers only while a run works, so an idle chat never shimmers for ever.
    let line = said.as_deref().and_then(preview).map(|l| one_part(&l).into());
    Channel { key: crate::chat::peer::key_of(&c.chat_id).into(), name: c.title.into(), live: false, unread, kind: Kind::Chat, line, ..Default::default() }
}

pub fn chat_line(t: &Thread, reply: Option<&str>) -> Option<String> {
    if busy(t) {
        return Some(nova_shell::SessionStatus::Working.word().to_string());
    }
    // Its computer went while it worked (`peers::env::OFF`): said over whatever was said in it, as Working is.
    if t.status == nova_data::seq_shell::peers::env::OFF {
        return Some(nova_shell::SessionStatus::Off.word().to_string());
    }
    // The row parts its line at SEP (a coding line's branch and count), so a sentence reads whole, never
    // "I'll read...  search the repo...".
    reply.and_then(preview).map(|l| one_part(&l)).or_else(|| nova_shell::SessionStatus::from_thread(&t.status, false).map(|s| s.word().to_string()))
}

/// Words that stand as one part of a row's line: a SEP inside them is held together, so the row never parts them.
fn one_part(words: &str) -> String {
    words.replace(nova_kit::typeface::SEP, " |\u{a0}")
}

use nova_kit::markdown::preview;

/// The first line with words on it: a rule or a table's marks alone (a row of dashes) is passed over.
/// How many of a Pilot's newest DM rows [`outcome`] reads back for its run's end.
const OUTCOME_ROWS: i64 = 40;

/// What a Pilot's DM says its newest run came to, for its sidebar line, read off its newest rows: the words it said last
/// (the newest run of its text with no step between, so an answer streamed after a handoff in the same turn is not
/// read from the turn's first words); a report a thread it handed work to sent back, when that is newer; "Done" when
/// its run went on past its last words (a step, a handoff) and ended with no report. A mid-run step ("I will hand this
/// to a coding thread...") never stays as the line once the work is done.
fn outcome(s: &nova_data::sequence_core::Store, dm: i64) -> Option<String> {
    let rows = s.messages(dm, 0, OUTCOME_ROWS).unwrap_or_default();
    let said = |m: &nova_data::sequence_core::store::Message| matches!((m.role.as_str(), m.kind.as_str()), ("agent" | "assistant", "text"));
    // Markers a turn leaves around its words, never work of its own; the person's words are not the Pilot's work.
    let marker = |m: &nova_data::sequence_core::store::Message| m.role == "user" || matches!(m.kind.as_str(), "exit" | "model" | "who" | "note" | "system" | "done" | "error" | "approval_resolved");
    let mut went_on = false;
    for (i, m) in rows.iter().enumerate().rev() {
        if m.kind == "report" {
            let text = serde_json::from_str::<serde_json::Value>(&m.body).ok().and_then(|v| v["text"].as_str().map(str::to_string));
            return Some(text.filter(|t| first_line(t).is_some()).unwrap_or_else(|| "Done".into()));
        }
        if said(m) {
            if went_on {
                return Some("Done".into());
            }
            let start = rows[..i].iter().rposition(|r| !said(r)).map_or(0, |p| p + 1);
            let words: String = rows[start..=i].iter().map(|r| text_delta(&r.body)).collect();
            return Some(words).filter(|w| first_line(w).is_some()).or_else(|| s.last_reply(dm).ok().flatten());
        }
        if !marker(m) {
            went_on = true;
        }
    }
    s.last_reply(dm).ok().flatten()
}

/// A stored text row's words: a streamed delta's text, else the body as it is (a plain line).
fn text_delta(body: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(body) {
        Ok(v) if v["type"] == "text" => v["delta"].as_str().unwrap_or_default().to_string(),
        _ => body.to_string(),
    }
}

fn first_line(s: &str) -> Option<String> {
    s.lines().map(str::trim).find(|l| l.chars().any(char::is_alphanumeric)).map(str::to_string)
}

/// The Direct row key of the friend whose machine key is `key` (1239).
pub fn person_key(key: &str) -> String {
    format!("person:{key}")
}

/// The machine key a person's Direct row key names.
pub fn person_of(key: &str) -> Option<&str> {
    key.strip_prefix("person:")
}

/// 1239: a friend's Direct row, keyed by machine key: the dot online, the ring away (the one Away look), no mark
/// offline; what they are doing is its line, else the state in a word.
pub fn person_row(f: nova_data::peers::Friend) -> Dm {
    use nova_data::peers::Here;
    let (presence, word) = match f.here {
        Here::Online => (Some(nova_shell::Presence::Online), "Online"),
        Here::Away => (Some(nova_shell::Presence::Away), "Away"),
        Here::Offline => (None, "Offline"),
    };
    let status = if f.doing.is_empty() { word.to_string() } else { f.doing };
    let who = DmWho::Person { initials: crate::chat::add::initials(&f.name).into(), fill: crate::people::fill(&f.key) };
    Dm { key: person_key(&f.key).into(), who, name: f.name.into(), status: status.into(), working: false, live: MarkState::Idle, unread: None, presence, latest: None }
}

/// Topics after which the sidebar reads the store again.
pub fn moves_sidebar(topic: &str) -> bool {
    matches!(
        topic,
        "pilots://status"
            | "thread://unread"
            | "thread://draft"
            | "thread://spawned"
            | "thread://renamed"
            // A side thread's state or last step moved while a lead's run waits on it.
            | "thread://child"
            // A sub-thread ended: its row stops saying it works.
            | "thread://report"
            | "thread://archived"
            | "thread://done"
            | "thread://settlement"
            | "settings://changed"
            // The Home count: something asked (an approval's notification), was answered, or a ticket moved.
            | "waiting://changed"
            | "notifications://new"
            | "notifications://read"
            | "factory://changed"
            // Group chats and pilots.
            | "teammates://changed"
            | "chats://invites"
            // Threads, messages or their state came from another of the person's computers.
            | "threads://synced"
            // What another of the person's computers says its threads are doing moved (`peers::env::LIVE_EVENT`).
            | "threads://live"
    ) || nova_data::peers::moves(topic)
}

/// [`moves_sidebar`], plus a run's approval asked or answered (`thread://event`): a row's "needs you" comes and goes (1235).
pub fn moves_sidebar_on(topic: &str, payload: &nova_data::serde_json::Value) -> bool {
    // A run's exit too ("running forever"): its stored status turns done with it, while `thread://settlement`
    // waits on the run's drain, which a harness call in flight holds back.
    moves_sidebar(topic) || (topic == "thread://event" && matches!(payload["event"]["type"].as_str(), Some("approval" | "approval_resolved" | "exit")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_and_pilots_keep_their_mark() {
        assert_eq!(thread_id(&thread_key(42)), Some(42));
        assert_eq!(thread_id("site-launch"), None);
        let (state, label, working) = status_of(None);
        assert_eq!((state, label.as_ref(), working), (MarkState::Idle, "Idle", false));
        let a = agent_mark("claude");
        assert_eq!(a.name(), "Claude Code");
        assert_eq!(agent_mark("claude"), a, "one mark per agent");
        assert!(icons::custom(a).is_some(), "a roster mark always draws a look");
    }

    /// An agent the picker offers that is not a detected CLI (an ACP agent such as Gemini CLI) signs its replies with
    /// the name the registry gives it, never its id.
    #[test]
    fn an_agent_off_the_detected_list_signs_with_its_registry_name() {
        assert_eq!(agent_mark("gemini").name(), "Gemini CLI");
        assert_eq!(agent_mark("codex").name(), "Codex");
        assert_eq!(agent_mark("no-such-agent").name(), "no-such-agent", "an agent nothing names reads as itself");
    }

    /// The sidebar's hand-off arrow on the person's data: the core's handing off draws the kit's own HandingOff mark
    /// (the name alone would read back as idle) and says what was handed on; it is not a working row.
    #[test]
    fn a_pilot_handing_off_draws_the_arrow_and_names_the_task() {
        let st = PilotStatus { id: "ada".into(), state: PilotState::HandingOff, watching: 0, asks: 0, task: Some("Write the launch post".into()), place: Some("n3".into()), thread_id: Some(3) };
        let (mark, label, working) = status_of(Some(&st));
        assert_eq!((mark, label.as_ref(), working), (MarkState::HandingOff, "Handed on Write the launch post", false));
        let (mark, label, _) = status_of(Some(&PilotStatus { task: None, ..st }));
        assert_eq!((mark, label.as_ref()), (MarkState::HandingOff, "Handing off"));
    }

    /// A Pilot's (shape, swatch) look rides the persisted mark's seed: the same row read back gives the same look, and
    /// a Pilot with no stored mark keeps the look its id derives.
    #[test]
    fn a_pilots_mark_is_the_same_after_reload() {
        let api = nova_data::testing::boot_temp("pilot-mark-reload").api;
        api.pilot_defaults_set(&serde_json::from_value(serde_json::json!({ "agent": "claude" })).unwrap()).unwrap();
        let draft = |name: &str| nova_data::sequence_core::teammates::Draft { name: name.into(), ..Default::default() };
        let stored = api.pilot_create(&draft("Ada")).unwrap();
        let want = nova_kit::marks::seed_with(nova_kit::marks::Shape::Star, 4);
        api.pilot_set(&stored.id, &serde_json::json!({ "mark": { "family": "lines", "lines": 3, "angle": -45, "seed": want } })).unwrap();
        let derived = api.pilot_create(&draft("Wren")).unwrap();
        let pair_of = |id: &str| {
            let t = api.store.lock().unwrap().teammate(id).unwrap().unwrap();
            nova_kit::marks::look_of(&icons::drawn_spec(mark_of(&t)).unwrap())
        };
        assert_eq!(pair_of(&stored.id), (nova_kit::marks::Shape::Star, 4), "the stored seed draws its look");
        assert_eq!(pair_of(&stored.id), pair_of(&stored.id), "read back, the pair is the same");
        assert_eq!(pair_of(&derived.id), pair_of(&derived.id), "no stored mark: the id derives a stable pair");
    }

    /// A new Pilot keeps the look it chose while it is free and takes an unused one (never the newest neighbour's
    /// swatch) when the look is taken.
    #[test]
    fn a_new_pilot_takes_an_unused_pair() {
        let api = nova_data::testing::boot_temp("pilot-pair-alloc").api;
        api.pilot_defaults_set(&serde_json::from_value(serde_json::json!({ "agent": "claude" })).unwrap()).unwrap();
        let pair_of = |id: &str| {
            let t = api.store.lock().unwrap().teammate(id).unwrap().unwrap();
            nova_kit::marks::look_of(&crate::pages::home::backend::spec_of(&t))
        };
        let mark = || nova_kit::marks::MarkSpec::from_seed(nova_kit::marks::seed_with(nova_kit::marks::Shape::Cloud, 0));
        let first = crate::pages::settings::real::hire(&api, &mark()).unwrap();
        assert_eq!(pair_of(&first), (nova_kit::marks::Shape::Cloud, 0), "a free pick is kept");
        let second = crate::pages::settings::real::hire(&api, &mark()).unwrap();
        let p = pair_of(&second);
        assert_ne!(p, (nova_kit::marks::Shape::Cloud, 0), "the taken look is not given twice");
        assert_ne!(p.1, 0, "the neighbour's swatch is not repeated");
    }

    #[test]
    fn the_sidebar_lists_the_stores_threads_by_project_with_unread_counts() {
        let api = nova_data::testing::boot_temp("sidebar").api;
        let dir = std::env::temp_dir().join(format!("sidebar-site-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = api.create_thread("Fix login".into(), "claude".into(), None, Some(dir.to_string_lossy().into_owned()), None).unwrap();
        let b = api.create_thread("Loose ends".into(), "codex".into(), None, None, None).unwrap();
        api.store.lock().unwrap().add_message(b, "agent", "text", r#"{"type":"text","delta":"Done."}"#).unwrap();
        let m = sidebar(&api);
        // BRAND 10 (contract change, Nov 19): no section per project folder. Both are rows of the one Threads list; the
        // one in a folder says its project, and nothing is a channel.
        let titles: Vec<&str> = m.sections.iter().map(|s| s.title.as_ref()).collect();
        assert_eq!(titles, ["Threads"], "one flat list, and no Channels section with no channel in it");
        let row = |id: i64| m.sections[0].channels.iter().find(|c| c.key.as_ref() == thread_key(id)).expect("listed");
        assert_eq!((row(a).name.as_ref(), row(a).project.as_deref()), ("Fix login", dir.file_name().unwrap().to_str()));
        assert_eq!((row(b).project.as_deref(), row(b).kind, row(b).from.as_deref()), (None, Kind::Chat, None), "a loose chat: no project, not from a channel");
        assert_eq!(row(b).unread, Some(1), "the agent's reply is unread");
        assert!(m.direct.is_empty(), "no pilots yet");
        assert!(moves_sidebar("pilots://status") && !moves_sidebar("thread://delta"));
        assert!(moves_sidebar("thread://child"), "a sub-agent's step repaints its row");
    }

    /// A thread renamed, settled or written on the person's other computer did not show here until something else
    /// repainted the sidebar: the store says `threads://synced` when the device sync takes threads or messages.
    #[test]
    fn threads_from_the_other_computer_repaint_the_sidebar() {
        assert_eq!(nova_data::sequence_core::changes::Change::Threads.event(), "threads://synced");
        assert!(moves_sidebar("threads://synced"));
    }

    /// A thread running on another of the person's computers, its copy here stored as running: when that computer goes
    /// off mid-run, the copy's row reads Off from what the channel says (`with_live_status`), whatever was said in it,
    /// and the store still says running. Control: a thread of this computer's, stored as running, keeps its stored
    /// status and reads Working.
    #[test]
    fn a_thread_whose_computer_went_mid_run_reads_off_in_its_row() {
        use std::time::{Duration, Instant};
        let pair = nova_data::testing::two_computers("sidebar-off").expect("two computers boot");
        let (laptop, studio) = (&pair.laptop.api, &pair.studio.api);
        let t = laptop.create_thread("Fix the form".into(), "claude".into(), None, None, None).unwrap();
        laptop.store.lock().unwrap().add_message(t, "user", "text", "fix the form").unwrap();
        laptop.store.lock().unwrap().set_status(t, "running").unwrap();
        let copy = pair.copy_of(&pair.laptop, t, Duration::from_secs(20)).expect("the studio has the laptop's thread");
        // What the device sync last stored of it: running.
        studio.store.lock().unwrap().set_status(copy, "running").unwrap();
        let mine = studio.create_thread("Mine".into(), "claude".into(), None, None, None).unwrap();
        studio.store.lock().unwrap().add_message(mine, "user", "text", "tidy the notes").unwrap();
        studio.store.lock().unwrap().set_status(mine, "running").unwrap();
        let env = nova_data::peers::env(studio).expect("the studio's channel runs");
        let stored = |id: i64| studio.store.lock().unwrap().thread(id).unwrap().map(|t| t.status).unwrap_or_default();
        let until = |what: &str, done: &dyn Fn() -> bool| {
            let end = Instant::now() + Duration::from_secs(20);
            while !done() {
                assert!(Instant::now() < end, "timed out: {what}");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        until("the studio reads the laptop's thread as running", &|| env.live_status(copy).as_deref() == Some("running"));

        nova_data::testing::Pair::stop(&pair.laptop);
        until("the studio reads the copy as off", &|| env.live_status(copy).as_deref() == Some(nova_data::seq_shell::peers::env::OFF));
        assert_eq!(stored(copy), "running", "the store still says running: Off is what the channel says");
        let m = sidebar(studio);
        let line = |id: i64| m.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == thread_key(id)).and_then(|c| m.thread_line(c)).expect("listed");
        assert_eq!(line(copy).as_ref(), "Off", "a line in it, and still Off");
        assert_eq!(line(mine).as_ref(), "Working", "control: a thread with no watch reads its stored status");
        pair.close();
    }

    /// A thread running on another of the person's computers: its row moves as that computer says its status moved, and
    /// reads Off when the link to it drops mid-run (`peers/env.rs`).
    #[test]
    fn a_thread_running_on_another_computer_repaints_its_row_live() {
        assert!(moves_sidebar(nova_data::seq_shell::peers::env::LIVE_EVENT));
        assert_eq!(nova_shell::sidebar::SessionStatus::from_thread(nova_data::seq_shell::peers::env::OFF, false), Some(nova_shell::sidebar::SessionStatus::Off));
    }

    /// Recent showed approval records (`edit`, `claude | allow_always | 2h`). A store
    /// full of answered asks gives Recent nothing: it is the places the person opened, by their row keys.
    #[test]
    fn recent_is_the_places_opened_never_the_asks_answered() {
        let api = nova_data::testing::boot_temp("sidebar-recent-opened").api;
        let chat = api.create_thread("Fix login".into(), "claude".into(), None, None, None).unwrap();
        {
            let s = api.store.lock().unwrap();
            for (id, label, decision) in [("j1", "edit", "allow"), ("j2", "execute", "allow_always"), ("a1", "Run npm test", "allow_always")] {
                s.add_message(chat, "agent", "approval", &format!(r#"{{"type":"approval","id":"{id}","label":"{label}"}}"#)).unwrap();
                s.add_message(chat, "user", "approval_resolved", &format!(r#"{{"type":"approval_resolved","id":"{id}","decision":"{decision}"}}"#)).unwrap();
            }
        }
        let mut m = sidebar(&api);
        assert!(m.recent.is_empty(), "no answered ask is a recent: {:?}", m.recent);
        note_opened(&mut m, &Route::Channel(thread_key(chat).into()));
        note_opened(&mut m, &Route::Home);
        assert_eq!(m.recent, [SharedString::from(thread_key(chat))], "the thread opened, by its row key");
    }

    /// Threads sort evenly: Threads is newest activity
    /// first, and a run at work is activity now, so it heads the list however long ago it started.
    #[test]
    fn threads_sort_by_last_activity_and_a_running_one_is_never_low() {
        use nova_data::sequence_core::store::ThreadStatus;
        let api = nova_data::testing::boot_temp("sidebar-order-r6").api;
        let mk = |title: &str| api.create_thread(title.into(), "claude".into(), None, None, None).unwrap();
        let (running, older, newer) = (mk("Long run"), mk("Older"), mk("Newer"));
        {
            let s = api.store.lock().unwrap();
            s.set_thread_status(running, ThreadStatus::Running, 1_000).unwrap();
            s.set_thread_status(older, ThreadStatus::Done, 2_000).unwrap();
            s.set_thread_status(newer, ThreadStatus::Done, 3_000).unwrap();
        }
        let m = sidebar(&api);
        let threads = m.sections.iter().find(|s| s.title.as_ref() == nova_shell::sidebar::THREADS).expect("Threads");
        let order: Vec<&str> = threads.channels.iter().map(|c| c.name.as_ref()).collect();
        assert_eq!(order, ["Long run", "Newer", "Older"], "running first, then newest activity");
    }

    /// A chat's line is one line of words. It was split at each ", " into pieces each cut on its
    /// own ("I'll read...  search the repo...  and loa..."), and a reply opening with a rule drew a row of dashes.
    #[test]
    fn a_chat_line_is_whole_words_never_pieces_or_a_rule() {
        let api = nova_data::testing::boot_temp("sidebar-line-r6").api;
        let id = api.create_thread("Scion".into(), "claude".into(), None, None, None).unwrap();
        let t = api.store.lock().unwrap().thread(id).unwrap().unwrap();
        // Contract change: the row splits a line at SEP, not at ", ", so a sentence keeps its commas as
        // written and only an answer's own " | " is held together.
        let line = chat_line(&t, Some("I'll read the notes, search the repo, and load the plan")).unwrap();
        assert_eq!(line, "I'll read the notes, search the repo, and load the plan", "the commas as written");
        let bar = chat_line(&t, Some("Pick plan A | plan B today")).unwrap();
        assert!(!bar.contains(nova_kit::typeface::SEP), "no break the row splits on: {bar:?}");
        assert_eq!(chat_line(&t, Some("---\n\u{2500}\u{2500}\u{2500}\nThe tests are green.")).as_deref(), Some("The tests are green."), "a rule is no line");
        assert_eq!(chat_line(&t, Some("| --- | --- |")), None, "a line of marks alone says nothing");
    }

    /// A coding thread's meta line joined its parts with ", " ("seq/7, Failed"). The builder joins them
    /// with SEP, which the row draws as a gap.
    #[test]
    fn a_coding_threads_line_is_parted_by_sep_never_a_comma() {
        let api = nova_data::testing::boot_temp("sidebar-sep-line").api;
        let dir = std::env::temp_dir().join(format!("sidebar-sep-line-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let lead = api.create_thread("launch".into(), "claude".into(), Some("project".into()), Some(folder.clone()), None).unwrap();
        let code = {
            let s = api.store.lock().unwrap();
            let code = s.create_thread("Pricing page", "claude", Some(lead)).unwrap();
            assert!(s.set_thread_worktree(code, Some((&folder, &folder))).unwrap());
            s.set_status(code, "failed").unwrap();
            code
        };
        let m = sidebar(&api);
        let th = m.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == thread_key(code)).expect("its row");
        // Contract change: the folder leads a coding thread's line.
        let folder_name = std::path::Path::new(&folder).file_name().unwrap().to_string_lossy().into_owned();
        let sep = nova_kit::typeface::SEP;
        assert_eq!(th.line.as_deref(), Some(format!("{folder_name}{sep}seq/{code}{sep}Failed").as_str()), "the folder, the branch, then the state, a gap apart");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "No messages yet" stood beside an unread dot. A chat whose only words are someone else's (a
    /// linked computer's, say) shows them.
    #[test]
    fn a_chat_with_words_but_no_reply_shows_its_newest_words() {
        let api = nova_data::testing::boot_temp("sidebar-said-r6").api;
        let id = api.create_thread("Start a coding thread".into(), "claude".into(), None, None, None).unwrap();
        api.store.lock().unwrap().add_message(id, "user", "text", "Inspect the workspace first.").unwrap();
        let m = sidebar(&api);
        let row = m.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == thread_key(id)).expect("its row");
        assert_eq!(row.line.as_deref(), Some("Inspect the workspace first."));
    }

    /// Channel to thread showed no hierarchy (the threads sat in a
    /// separate view), BRAND 10: a lead that starts side threads is a channel and says its project; the coding thread
    /// it started is a row of Threads with its branch, the channel it came from and that channel's project, and it
    /// opens as that channel's thread. A side thread with no worktree of its own (a reply, an aside) lists nowhere.
    #[test]
    fn a_channels_coding_thread_lists_in_threads_with_where_it_came_from() {
        let api = nova_data::testing::boot_temp("sidebar-kinds").api;
        let dir = std::env::temp_dir().join(format!("sidebar-kinds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let lead = api.create_thread("launch".into(), "claude".into(), Some("project".into()), Some(folder.clone()), None).unwrap();
        let (code, aside) = {
            let s = api.store.lock().unwrap();
            let code = s.create_thread("Pricing page", "claude", Some(lead)).unwrap();
            assert!(s.set_thread_worktree(code, Some((&folder, &folder))).unwrap());
            (code, s.create_thread("A quick question", "claude", Some(lead)).unwrap())
        };
        let m = sidebar(&api);
        let rows: Vec<(&str, Vec<&str>)> = m.sections.iter().map(|s| (s.title.as_ref(), s.channels.iter().map(|c| c.key.as_ref()).collect())).collect();
        let (lead_key, code_key) = (thread_key(lead), thread_key(code));
        assert_eq!(rows, [("Channels", vec![lead_key.as_str()]), ("Threads", vec![code_key.as_str()])], "the aside ({aside}) lists nowhere");
        let project = dir.file_name().unwrap().to_str();
        let (ch, th) = (&m.sections[0].channels[0], &m.sections[1].channels[0]);
        assert_eq!((ch.kind, ch.project.as_deref(), ch.from.as_deref(), ch.line.as_deref()), (Kind::Channel, project, None, None));
        assert_eq!((th.kind, th.project.as_deref(), th.from.as_deref(), th.line.as_deref()), (Kind::Code, project, Some(lead_key.as_str()), Some(format!("{}{}seq/{code}", project.unwrap(), nova_kit::typeface::SEP).as_str())), "its folder, then its branch, the worktree's");
        assert_eq!(th.route(), Route::Thread(lead_key.clone().into(), code_key.clone().into()), "it opens as the channel's thread");
        assert_eq!(m.lit(&th.route()).as_deref(), Some(code_key.as_str()), "and its own row lights, not the channel's");
        // Without a worktree of its own it is a side thread again.
        api.store.lock().unwrap().set_thread_worktree(code, None).unwrap();
        // Contract change: the Threads header always stays, even with none open, so the section stays with no row in
        // it; it was dropped.
        let rows: Vec<(String, usize)> = sidebar(&api).sections.iter().map(|s| (s.title.to_string(), s.channels.len())).collect();
        assert_eq!(rows, [("Channels".to_string(), 1), ("Threads".to_string(), 0)], "with no worktree of its own it is a side thread again: only the channel lists");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The sub-threads a Pilot starts from its DM list under Threads, live, each opening as
    /// that DM's thread; one it archived does not. Before, only a child with its own worktree listed, so none did.
    #[test]
    fn a_pilots_sub_threads_list_in_threads_and_open_under_its_dm() {
        let api = nova_data::testing::boot_temp("sidebar-pilot-kids").api;
        let made = api.pilot_create(&nova_data::sequence_core::teammates::Draft { name: "Ada".into(), agent: "claude".into(), ..Default::default() }).unwrap();
        let dm = api.teammate_dm(made.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
        let (kid, old) = {
            let s = api.store.lock().unwrap();
            let kid = s.create_thread("Map the docs", "claude", Some(dm)).unwrap();
            s.set_status(kid, "running").unwrap();
            let old = s.create_thread("Old look", "claude", Some(dm)).unwrap();
            s.set_archived(old, true, nova_data::sequence_core::store::ArchiveSource::Menu).unwrap();
            (kid, old)
        };
        let m = sidebar(&api);
        let threads: Vec<&Channel> = m.sections.iter().filter(|s| s.title.as_ref() == "Threads").flat_map(|s| s.channels.iter()).collect();
        let keys: Vec<&str> = threads.iter().map(|c| c.key.as_ref()).collect();
        assert_eq!(keys, [thread_key(kid).as_str()], "the working sub-thread lists; the archived one ({old}) does not");
        assert!(threads[0].live, "it shows it works");
        assert_eq!(threads[0].route(), Route::Thread(thread_key(dm).into(), thread_key(kid).into()), "it opens under the Pilot's DM");
    }

    /// A chat's row says its newest answer's first line, plain, never "Chat"; while
    /// it works it says so. A thread filed as a chat in a project folder before the namer kept the code topic is a
    /// coding thread (the old "Project folder check").
    /// Lane SB2 (RT's real run): a Pilot that said "I will hand this to a coding thread" and handed the work on kept
    /// that step as its sidebar line after the work was done. Once its run ends the line is the outcome: the report's
    /// first line when the coding thread reported back, else "Done"; never a mid-run step. Control: an answer with
    /// nothing after it is still the line.
    #[test]
    fn a_pilots_line_after_its_run_is_the_outcome_never_a_step() {
        let api = nova_data::testing::boot_temp("sidebar-pilot-outcome").api;
        let dm = {
            let s = api.store.lock().unwrap();
            let t: Teammate = serde_json::from_value(serde_json::json!({ "id": "lead", "name": "Lead", "agent": "claude" })).unwrap();
            s.put_teammate(&t).unwrap();
            let dm = nova_data::seq_shell::dm::open(&s, &t, None).unwrap();
            s.add_message(dm, "system", "system", "#site").unwrap();
            s.add_message(dm, "agent", "text", r#"{"type":"text","delta":"I will hand this to a coding thread to fix the typo."}"#).unwrap();
            s.add_message(dm, "agent", "step", r#"{"type":"step","name":"delegate","status":"done"}"#).unwrap();
            s.add_message(dm, "agent", "exit", r#"{"type":"exit","code":0}"#).unwrap();
            dm
        };
        let line = || sidebar(&api).direct.iter().find(|d| d.key.as_ref() == "lead").expect("Lead's row").second_line().to_string();
        assert_eq!(line(), "Done", "the run ended on a handoff: Done, not the step");
        api.store
            .lock()
            .unwrap()
            .add_message(dm, "agent", "report", r#"{"type":"report","thread_id":0,"agent":"claude","title":"Fix the typo","text":"Fixed the typo in README.md.\nOne word changed.","artifacts":[],"pages":[]}"#)
            .unwrap();
        assert_eq!(line(), "Fixed the typo in README.md.", "the coding thread's report is the outcome");
        {
            let s = api.store.lock().unwrap();
            s.add_message(dm, "user", "text", "Thanks, and the footer?").unwrap();
            s.add_message(dm, "agent", "text", r#"{"type":"text","delta":"The footer is fine as it is."}"#).unwrap();
            s.add_message(dm, "agent", "exit", r#"{"type":"exit","code":0}"#).unwrap();
        }
        assert_eq!(line(), "The footer is fine as it is.", "control: an answer with nothing after it is the line");
        // RT's real run, as the store holds it: the step words, the handoff's steps, the report, then the Pilot's own
        // answer streamed into the same turn (no exit between), so a reply read as the whole turn opened on the step.
        {
            let s = api.store.lock().unwrap();
            s.add_message(dm, "user", "text", "@Lead fix the typo in README of ~/tmp/demo").unwrap();
            s.add_message(dm, "agent", "text", r#"{"type":"text","delta":"I will hand this to a coding thread in ~/tmp/demo."}"#).unwrap();
            s.add_message(dm, "agent", "step", r#"{"type":"step","kind":"tool","label":"Started a thread","status":"done"}"#).unwrap();
            s.add_message(dm, "agent", "step", r#"{"type":"step","kind":"tool","label":"Waited for a thread","status":"running"}"#).unwrap();
            s.add_message(dm, "agent", "report", r#"{"type":"report","thread_id":0,"agent":"claude","title":"Fix the typo in README","text":"Fixed smal to small.","artifacts":[],"pages":[]}"#).unwrap();
            s.add_message(dm, "agent", "step", r#"{"type":"step","kind":"tool","label":"Waited for a thread","status":"done"}"#).unwrap();
            s.add_message(dm, "agent", "text", r#"{"type":"text","delta":"\n\n\n\nFixed the typo in README.md: \"smal\" is \"small\" now."}"#).unwrap();
            s.add_message(dm, "agent", "done", r#"{"type":"done","summary":"ok"}"#).unwrap();
        }
        assert_eq!(line(), "Fixed the typo in README.md: \"smal\" is \"small\" now.", "the run's last words, not its first step");
    }

    #[test]
    fn a_chat_row_says_its_latest_answer_and_a_chat_in_a_folder_is_a_coding_thread() {
        let api = nova_data::testing::boot_temp("sidebar-chat-line").api;
        let dir = std::env::temp_dir().join(format!("sidebar-chat-line-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let said = api.create_thread("Trip plan".into(), "claude".into(), None, None, None).unwrap();
        let reply = serde_json::json!({"type": "text", "delta": "**Norwegian** is the better value.\nThree more nights."}).to_string();
        api.store.lock().unwrap().add_message(said, "agent", "text", &reply).unwrap();
        let busy = api.create_thread("Flights".into(), "claude".into(), None, None, None).unwrap();
        api.store.lock().unwrap().set_status(busy, "running").unwrap();
        let old = api.create_thread("Project folder check".into(), "claude".into(), None, Some(dir.to_string_lossy().into_owned()), None).unwrap();
        assert_eq!(api.store.lock().unwrap().thread(old).unwrap().unwrap().topic, "chat", "control: filed as a chat");
        let m = sidebar(&api);
        let row = |id: i64| m.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == thread_key(id)).expect("listed");
        assert_eq!(row(said).line.as_deref(), Some("Norwegian is the better value."));
        assert_eq!(row(busy).line.as_deref(), Some("Working"));
        assert_eq!(row(old).kind, Kind::Code, "a thread in a folder is a coding thread");
        // A coding thread's line leads with its folder (contract change: the folder shows on every coding row), then its
        // newest answer, as a chat says it; before one, the folder alone.
        let folder = dir.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(row(old).line.as_deref(), Some(folder.as_str()), "nothing said yet");
        let reply = serde_json::json!({"type": "text", "delta": "Tests pass, 3 files changed.\nMore."}).to_string();
        api.store.lock().unwrap().add_message(old, "agent", "text", &reply).unwrap();
        let m = sidebar(&api);
        let row = |id: i64| m.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == thread_key(id)).expect("listed");
        assert_eq!(row(old).line.as_deref(), Some(format!("{folder}{}Tests pass, 3 files changed.", nova_kit::typeface::SEP).as_str()), "the folder, then the answer, one part: a comma is no part");
        // An imported session read as broken on load. It is
        // a chat, and its reply's commas cut the line into dotted shreds ("R... ...and..."). A chat's line is one part too.
        let imported = serde_json::json!({"type": "text", "delta": "Read the logs, the stack and the config, then fix it.\nMore."}).to_string();
        let came = api.create_thread("Imported session".into(), "claude".into(), None, None, None).unwrap();
        api.store.lock().unwrap().add_message(came, "agent", "text", &imported).unwrap();
        let m = sidebar(&api);
        let row = |id: i64| m.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == thread_key(id)).expect("listed");
        assert_eq!(row(came).line.as_deref(), Some("Read the logs, the stack and the config, then fix it."), "one part: a chat line keeps its commas as written");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A run says a line before each tool call, then answers. Its thread's row said the run's first words ("Let me look
    /// at the folder first."): the line was every text row of the turn joined. It says the answer: for a coding thread,
    /// for a chat, and for a Pilot's run kept in a coding thread under its member id.
    #[test]
    fn a_thread_row_says_its_runs_answer_not_what_it_said_on_the_way() {
        let api = nova_data::testing::boot_temp("sidebar-answer-line").api;
        let dir = std::env::temp_dir().join(format!("sidebar-answer-line-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let folder = || Some(dir.to_string_lossy().into_owned());
        let run = |id: i64, by: Option<&str>| {
            let rows = [
                ("text", serde_json::json!({"type": "text", "delta": "Let me look at the folder first."})),
                ("step", serde_json::json!({"type": "step", "kind": "term", "label": "Ran", "target": "ls -la", "status": "done"})),
                ("text", serde_json::json!({"type": "text", "delta": "Found it: the folder is empty. Checking the notes next."})),
                ("step", serde_json::json!({"type": "step", "kind": "read", "label": "Read", "target": "NOTES.md", "status": "done"})),
                ("text", serde_json::json!({"type": "text", "delta": "The research brief is ready.\nIt has three parts."})),
                ("done", serde_json::json!({"type": "done", "summary": ""})),
            ];
            let s = api.store.lock().unwrap();
            s.add_message(id, "user", "text", "Research the model factory").unwrap();
            for (kind, body) in rows {
                s.add_message_by(id, "agent", kind, &body.to_string(), by).unwrap();
            }
        };
        let code = api.create_thread("Model factory".into(), "claude".into(), None, folder(), None).unwrap();
        run(code, None);
        let chat = api.create_thread("Trip plan".into(), "claude".into(), None, None, None).unwrap();
        run(chat, None);
        let joined = api.create_thread("Launch page".into(), "claude".into(), None, folder(), None).unwrap();
        run(joined, Some("mate:atlas"));
        let m = sidebar(&api);
        // A coding row's line leads with its folder (#29), then the answer; a chat's is the answer alone.
        let folder = dir.file_name().unwrap().to_string_lossy().into_owned();
        let in_folder = format!("{folder}{}The research brief is ready.", nova_kit::typeface::SEP);
        for (id, what, want) in [(code, "a coding thread", in_folder.as_str()), (chat, "a chat", "The research brief is ready."), (joined, "a Pilot's run in a coding thread", in_folder.as_str())] {
            let row = m.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == thread_key(id)).expect("listed");
            assert_eq!(row.line.as_deref(), Some(want), "{what}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// G1 (spaces slice 1): the switcher switches the sidebar. With A{p1} and B{p2} and B current, the sections are
    /// B's project with B's thread only (a projectless one lists under Personal, slice 2). The current one is kept by id:
    /// a second workspace also called B (p3) is told apart, and a value kept by name before ids still resolves.
    #[test]
    fn the_sidebar_shows_only_the_current_workspaces_projects_and_threads() {
        use crate::pages::foundations::workspace;
        let api = nova_data::testing::boot_temp("sidebar-spaces").api;
        let root = nova_data::testing::TestDir::new(format!("sidebar-spaces-{}", std::process::id()));
        let path = |p: &std::path::Path| p.to_string_lossy().into_owned();
        let mut made = Vec::new();
        for (name, folder) in [("A", "p1"), ("B", "p2"), ("B", "p3")] {
            let dir = root.join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            let ws = api.workspaces_create(name.into(), "me".into()).unwrap();
            workspace::add_folder(&api, &ws.id, &dir).unwrap();
            let t = api.create_thread(format!("{folder}'s thread"), "claude".into(), None, Some(path(&dir)), None).unwrap();
            made.push((ws.id, t));
        }
        let _loose = thread_key(api.create_thread("Loose".into(), "claude".into(), None, None, None).unwrap());
        let rows = |api: &Api| -> Vec<(String, Vec<String>)> {
            sidebar(api).sections.iter().map(|s| (s.title.to_string(), s.channels.iter().map(|c| c.key.to_string()).collect())).collect()
        };
        // Changed contract (spaces slice 2): a projectless thread lists under Personal only, not in every workspace.
        // BRAND 10 (contract change, Nov 19): its thread is a row of Threads that says the project, not a folder section.
        let only = |folder: &str, t: i64| {
            let m = sidebar(&api);
            assert_eq!(m.sections[0].channels[0].project.as_deref(), Some(folder), "the row says its project");
            vec![("Threads".to_string(), vec![thread_key(t)])]
        };
        workspace::keep_current(&api, &made[1].0).unwrap();
        assert_eq!(rows(&api), only("p2", made[1].1), "B's sidebar");
        workspace::keep_current(&api, &made[2].0).unwrap();
        assert_eq!(rows(&api), only("p3", made[2].1), "the other B, by its id");
        workspace::keep_current(&api, "A").unwrap();
        assert_eq!(rows(&api), only("p1", made[0].1), "a value kept by name still resolves");
    }

    /// Spaces slice 2: a projectless thread, and one in a folder no workspace links, list under Personal only.
    #[test]
    fn a_projectless_thread_lists_under_personal_only() {
        use crate::pages::foundations::workspace;
        let api = nova_data::testing::boot_temp("sidebar-personal").api;
        let root = nova_data::testing::TestDir::new(format!("sidebar-personal-{}", std::process::id()));
        let path = |p: &std::path::Path| p.to_string_lossy().into_owned();
        let (linked, unlinked) = (root.join("p1"), root.join("p9"));
        for d in [&linked, &unlinked] {
            std::fs::create_dir_all(d).unwrap();
        }
        let team = api.workspaces_create("Team".into(), "me".into()).unwrap().id;
        workspace::add_folder(&api, &team, &linked).unwrap();
        let t1 = thread_key(api.create_thread("p1's thread".into(), "claude".into(), None, Some(path(&linked)), None).unwrap());
        let t9 = thread_key(api.create_thread("p9's thread".into(), "claude".into(), None, Some(path(&unlinked)), None).unwrap());
        let loose = thread_key(api.create_thread("Loose".into(), "claude".into(), None, None, None).unwrap());
        let rows = |api: &Api| -> Vec<(String, Vec<String>)> {
            sidebar(api).sections.iter().map(|s| (s.title.to_string(), s.channels.iter().map(|c| c.key.to_string()).collect())).collect()
        };
        // BRAND 10 (contract change, Nov 19): one Threads list holds both; the one in a folder says "p9".
        let mut keys = vec![loose, t9];
        keys.sort();
        let expected = vec![("Threads".to_string(), keys)];
        // Changed contract (round 2): with none kept the first other workspace opens, so Personal is kept here.
        let personal = api.workspaces_list(None).unwrap().into_iter().find(|w| w.personal).unwrap().id;
        workspace::keep_current(&api, &personal).unwrap();
        assert_eq!(sidebar(&api).workspace.as_ref(), "Personal");
        let mut got = rows(&api);
        got.iter_mut().for_each(|(_, k)| k.sort());
        assert_eq!(got, expected, "Personal's sidebar");
        workspace::keep_current(&api, &team).unwrap();
        assert_eq!(rows(&api), vec![("Threads".to_string(), vec![t1])], "Team's sidebar: no loose thread");
    }

    /// Round 2 (a), a real store: a v40 store whose one workspace is "Personal" (owner devuser, a linked
    /// folder, a thread in it) and nothing kept upgrades to that one workspace as Personal, and the sidebar still shows
    /// the thread (no second, empty "Personal").
    #[test]
    fn a_v40_store_with_one_personal_workspace_keeps_it_and_its_threads_in_the_sidebar() {
        // The booted store's folder lives as long as `booted` (the test reopens its file).
        let booted = nova_data::testing::boot_temp("sidebar-adopt");
        let api = &booted.api;
        let root = nova_data::testing::TestDir::new(format!("sidebar-adopt-{}", std::process::id()));
        let dir = root.join("p1");
        std::fs::create_dir_all(&dir).unwrap();
        let p1 = dir.to_string_lossy().into_owned();
        let t = thread_key(api.create_thread("p1's thread".into(), "claude".into(), None, Some(p1.clone()), None).unwrap());
        let db = api.store.lock().unwrap().db_path().unwrap();
        let c = rusqlite::Connection::open(&db).unwrap();
        if c.prepare("SELECT 1 FROM pragma_table_info('workspaces') WHERE name='personal_local'").unwrap().exists([]).unwrap() {
            c.execute_batch("ALTER TABLE workspaces DROP COLUMN personal_local").unwrap();
        }
        c.execute_batch(&format!(
                "DROP TRIGGER threads_workspace; DROP INDEX IF EXISTS workspaces_one_personal;
                 DELETE FROM project_members WHERE project LIKE 'workspace:%'; DELETE FROM workspaces;
                 ALTER TABLE threads DROP COLUMN workspace; ALTER TABLE workspaces DROP COLUMN personal;
                 INSERT INTO workspaces(id,name,created_at) VALUES('personal','Personal',1);
                 INSERT INTO project_members(project,member_id,name,role,invited_by,joined_at) VALUES('workspace:personal','devuser','Ana','owner',NULL,1);
                 INSERT INTO workspace_projects(workspace,project,linked_at) VALUES('personal','{p1}',1);
                 PRAGMA user_version=40;"
            ))
            .unwrap();
        drop(nova_data::sequence_core::Store::open(&db).unwrap());
        let all = api.workspaces_list(None).unwrap();
        assert_eq!(all.iter().map(|w| (w.id.as_str(), w.personal)).collect::<Vec<_>>(), [("personal", true)], "one workspace");
        let m = sidebar(api);
        assert_eq!(m.workspace.as_ref(), "Personal");
        let rows: Vec<(String, Vec<String>)> = m.sections.iter().map(|s| (s.title.to_string(), s.channels.iter().map(|c| c.key.to_string()).collect())).collect();
        assert_eq!(rows, [("Threads".to_string(), vec![t])], "the thread is still there");
        assert_eq!(m.sections[0].channels[0].project.as_deref(), Some("p1"), "and says its project");
    }

    /// Round 2 (b): Personal made beside existing workspaces (A, B) with nothing kept does not take the view: the
    /// sidebar and the switcher both show A, the first by name, with its thread.
    #[gpui::test]
    fn a_new_personal_beside_workspaces_leaves_the_sidebar_and_switcher_on_the_first(cx: &mut gpui::TestAppContext) {
        use crate::pages::foundations::workspace;
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("sidebar-first"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let root = nova_data::testing::TestDir::new(format!("sidebar-first-{}", std::process::id()));
        let mut threads = Vec::new();
        for (name, folder) in [("B", "p2"), ("A", "p1")] {
            let dir = root.join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            let ws = api.workspaces_create(name.into(), "me".into()).unwrap();
            workspace::add_folder(&api, &ws.id, &dir).unwrap();
            threads.push(thread_key(api.create_thread(format!("{folder}'s thread"), "claude".into(), None, Some(dir.to_string_lossy().into_owned()), None).unwrap()));
        }
        assert!(api.workspaces_list(None).unwrap().iter().any(|w| w.personal), "Personal exists");
        let m = sidebar(&api);
        assert_eq!(m.workspace.as_ref(), "A", "the sidebar");
        let rows: Vec<(String, Vec<String>)> = m.sections.iter().map(|s| (s.title.to_string(), s.channels.iter().map(|c| c.key.to_string()).collect())).collect();
        assert_eq!(rows, [("Threads".to_string(), vec![threads[1].clone()])]);
        let i = crate::pages::foundations::current_workspace(None, "A");
        assert_eq!(crate::pages::foundations::data::workspaces()[i].name.as_ref(), "A", "the switcher checks the shown one");
    }

    /// Switching workspaces in the running app (Cmd/Ctrl+2) redraws the sidebar from the new workspace's projects.
    #[gpui::test]
    fn switching_workspaces_redraws_the_drawn_sidebar(cx: &mut gpui::TestAppContext) {
        use crate::pages::foundations::workspace;
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(nova_data::testing::boot_temp("sidebar-switch"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let root = nova_data::testing::TestDir::new(format!("sidebar-switch-{}", std::process::id()));
        for (name, folder) in [("A", "p1"), ("B", "p2")] {
            let dir = root.join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            let ws = api.workspaces_create(name.into(), "me".into()).unwrap();
            workspace::add_folder(&api, &ws.id, &dir).unwrap();
            api.create_thread(format!("{folder}'s thread"), "claude".into(), None, Some(dir.to_string_lossy().into_owned()), None).unwrap();
        }
        // Changed contract (spaces slice 2): with none kept the sidebar opens on Personal, so A is kept first.
        let a = api.workspaces_list(None).unwrap().into_iter().find(|w| w.name == "A").unwrap().id;
        workspace::keep_current(&api, &a).unwrap();
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::NewThread, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let titles = |cx: &mut gpui::VisualTestContext| nova.read_with(cx, |n, _| n.model.sections.iter().flat_map(|s| &s.channels).filter_map(|c| c.project.as_ref().map(|p| p.to_string())).collect::<Vec<_>>());
        assert_eq!(titles(cx), ["p1"], "A, the kept workspace, before any switch");
        cx.simulate_keystrokes("secondary-2");
        cx.run_until_parked();
        assert_eq!(nova.read_with(cx, |n, _| n.model.workspace.to_string()), "B");
        assert_eq!(titles(cx), ["p2"], "the switch redraws the sidebar from B's projects");
    }

    /// The sidebar drawn on a temp store: a group chat gets a Direct row under the people and Pilots,
    /// Home shows what waits and follows the events that move it, and long names stay
    /// inside the sidebar with an ellipsis instead of running off its edge.
    #[gpui::test]
    fn group_chats_the_waiting_count_and_long_names_on_the_drawn_sidebar(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::group::AgentOrigin;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("sidebar-drawn"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let long = "Usage-aware model routing rule for every pilot that runs on this computer";
        let dir = std::env::temp_dir().join(format!("sidebar-a-project-folder-with-a-rather-long-name-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let t = api.create_thread(long.into(), "claude".into(), None, Some(dir.to_string_lossy().into_owned()), None).unwrap();
        // A group chat made from a chat thread (`n<id>`), and an older one found by its member thread.
        let made = api.create_thread("Launch review".into(), "claude".into(), None, None, None).unwrap();
        api.chat_create(format!("n{made}"), "Launch review".into()).unwrap();
        api.chat_create("c-crew".into(), "Launch crew".into()).unwrap();
        api.chat_add_member("c-crew".into(), ChatMember::agent("claude", "Claude Code", "claude", AgentOrigin::AddedBy { by: "me".into() })).unwrap();
        api.chat_add_member("c-crew".into(), ChatMember::person("me", "Jordan Lee")).unwrap();
        let _crew = api.create_thread("Launch crew".into(), "claude".into(), Some("member".into()), None, None).unwrap();
        let mate = nova_data::sequence_core::teammates::Draft { name: "Friendly Beast of the Long Name".into(), agent: "claude".into(), ..Default::default() };
        api.teammate_save(mate, None, None).unwrap();

        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::NewThread, nova_shell::Chrome::Win));
        cx.run_until_parked();
        let read = |cx: &mut gpui::VisualTestContext| {
            nova.read_with(cx, |n, _| {
                // Contract change (docs/sidebar-clean-plan.md slice 1): the waiting count is Home's.
                let home = n.model.nav.iter().find(|i| i.route == Route::Home).and_then(|i| i.meta.clone()).map(|m| m.to_string());
                let sections: Vec<(String, Vec<String>)> = n.model.sections.iter().map(|s| (s.title.to_string(), s.channels.iter().map(|c| c.key.to_string()).collect())).collect();
                let direct: Vec<String> = n.model.direct.iter().map(|d| d.key.to_string()).collect();
                (home, sections, direct)
            })
        };
        let (home, sections, direct) = read(cx);
        assert_eq!(home, None, "nothing waits yet");
        // The group chats are Direct chats: rows under Direct, no "Group chats" section,
        // on the chat's own `g<chat>` key.
        assert!(!sections.iter().any(|s| s.0 == "Group chats"), "{sections:?}");
        assert!(direct.contains(&group_key("c-crew")), "the group is a Direct row: {direct:?}");
        // Every thread is a chat among its people now: one made from a thread stays in its section.
        assert!(sections.iter().any(|s| s.1.contains(&thread_key(made))), "{sections:?}");
        let keys: Vec<&String> = sections.iter().flat_map(|s| &s.1).collect();
        assert_eq!(keys.iter().filter(|k| ***k == thread_key(made)).count(), 1, "a group's thread is listed once: {sections:?}");

        // Long names end inside the sidebar, short of the row's right edge. UX batch 3 widens it by 16.
        // Contract change (the sidebar read small beside the whole window): the
        // sidebar grows with the window, so the edge is 283 at the 280 floor plus what the drawn sidebar grew past it.
        let grown = cx.update(|_, _| nova_kit::units::sidebar_open_w()) - nova_kit::units::SIDEBAR_W;
        let edge = gpui::px(283. + grown);
        for sel in ["section-title-0", "dm-name-0"] {
            let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
            assert!(b.right() <= edge, "{sel} ends at {:?}", b.right());
        }
        let row = format!("ch-{}-label", thread_key(t));
        let b = cx.debug_bounds(Box::leak(row.into_boxed_str())).expect("the long thread's label is drawn");
        assert!(b.right() <= edge - gpui::px(10.), "the long title ends at {:?}", b.right());

        // Something starts waiting: the notification's event moves the Home count, with no polling.
        api.store.lock().unwrap().set_status(t, "waiting").unwrap();
        assert_eq!(read(cx).0, None, "the sidebar reads the store on events only");
        let (_, _, direct) = read(cx);
        assert!(direct.contains(&group_key("c-crew")), "the group stays a Direct row: {direct:?}");
        cx.update(|_, cx| {
            let bus = nova_data::bus(cx).unwrap();
            bus.update(cx, |_, cx| cx.emit(nova_data::AppEvent { topic: "notifications://new".into(), payload: nova_data::serde_json::json!({ "id": 1 }) }));
        });
        cx.run_until_parked();
        assert_eq!(read(cx).0.as_deref(), Some("1"), "Home shows the one thing waiting");
    }

    /// 1236: a Pilot's reply in its DM leaves a trace: the row reads one unread with the reply's first line in place
    /// of "Idle"; opening the DM (its items read) reads it, and the count goes while the line stays.
    #[test]
    fn a_pilots_reply_in_its_dm_is_unread_with_its_first_line_until_opened() {
        let api = nova_data::testing::boot_temp("sidebar-dm-unread").api;
        let draft = nova_data::sequence_core::teammates::Draft { name: "Ada".into(), agent: "claude".into(), ..Default::default() };
        let mate = api.teammate_save(draft, None, None).unwrap();
        let id = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().expect("the DM thread");
        let row = |api: &Api| sidebar(api).direct.into_iter().find(|d| d.key.as_ref() == mate.id).map(|d| (d.unread, d.status.to_string())).expect("the Pilot's row");
        assert_eq!(row(&api), (None, "Idle".to_string()), "nothing said yet");
        api.store.lock().unwrap().add_message(id, "agent", "text", "Found three flaky tests.\nThe list follows.").unwrap();
        assert_eq!(row(&api), (Some(1), "Found three flaky tests.".to_string()), "the reply: one unread, its first line");
        crate::chat::real::items_of(&api, id, true, Mark::Shipper);
        assert_eq!(row(&api), (None, "Found three flaky tests.".to_string()), "opened: read");
    }

    /// Review HIGH 1: a real turn stores its reply as streamed `{"type":"text","delta":..}` rows
    /// (`Store::add_text_events`); the row reads one unread with the reply's first line, decoded and joined.
    #[test]
    fn rev_a_streamed_pilot_reply_reads_one_unread_with_its_first_line() {
        let api = nova_data::testing::boot_temp("rev1262-streamed").api;
        let draft = nova_data::sequence_core::teammates::Draft { name: "Ada".into(), agent: "claude".into(), ..Default::default() };
        let mate = api.teammate_save(draft, None, None).unwrap();
        let id = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
        api.store.lock().unwrap().add_text_events(id, &["Found three ".into(), "flaky tests.\nThe list follows.".into()]).unwrap();
        let row = sidebar(&api).direct.into_iter().find(|d| d.key.as_ref() == mate.id).map(|d| (d.unread, d.status.to_string()));
        assert_eq!(row, Some((Some(1), "Found three flaky tests.".to_string())), "a real streamed reply");
    }

    /// Review HIGH 1: a reply as `coalesce_reply` (1057) leaves it, one row whose body is the text event's JSON, reads
    /// its first line, not its JSON; the person's own words after it leave the line as it was.
    #[test]
    fn rev_a_folded_pilot_reply_reads_its_first_line_not_its_json() {
        let api = nova_data::testing::boot_temp("rev1262-folded").api;
        let draft = nova_data::sequence_core::teammates::Draft { name: "Ada".into(), agent: "claude".into(), ..Default::default() };
        let mate = api.teammate_save(draft, None, None).unwrap();
        let id = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
        let body = nova_data::serde_json::json!({ "type": "text", "delta": "Found three flaky tests.\nThe list follows." }).to_string();
        api.store.lock().unwrap().add_message(id, "agent", "text", &body).unwrap();
        api.store.lock().unwrap().add_message(id, "agent", "exit", "{}").unwrap();
        api.store.lock().unwrap().add_message(id, "user", "text", "thanks").unwrap();
        let row = sidebar(&api).direct.into_iter().find(|d| d.key.as_ref() == mate.id).map(|d| (d.unread, d.status.to_string()));
        assert_eq!(row, Some((Some(1), "Found three flaky tests.".to_string())), "the first line of the reply, not its stored JSON");
    }

    /// A coding thread's row names the folder it works in, first on its second line, before its reply or branch, so
    /// the working folder shows on every coding row. A thread with no folder, or in the default folder, names none.
    #[test]
    fn a_coding_threads_row_names_its_folder_before_its_reply() {
        use crate::pages::foundations::workspace;
        let api = nova_data::testing::boot_temp("sidebar-folder-line").api;
        let root = nova_data::testing::TestDir::new(format!("sidebar-folder-line-{}", std::process::id()));
        let folder = root.join("landing-site");
        std::fs::create_dir_all(&folder).unwrap();
        let code = api.create_thread("Fix the header".into(), "claude".into(), None, Some(folder.to_string_lossy().into_owned()), None).unwrap();
        let loose = api.create_thread("Loose".into(), "claude".into(), None, None, None).unwrap();
        let default = nova_data::default_folder_path().unwrap().to_string_lossy().into_owned();
        let usual = api.create_thread("In the default folder".into(), "claude".into(), None, Some(default), None).unwrap();
        for id in [code, loose, usual] {
            api.store.lock().unwrap().add_message(id, "agent", "text", "Moved the **logo** left.").unwrap();
        }
        let personal = api.workspaces_list(None).unwrap().into_iter().find(|w| w.personal).unwrap().id;
        workspace::keep_current(&api, &personal).unwrap();
        let rows: Vec<Channel> = sidebar(&api).sections.into_iter().flat_map(|s| s.channels).collect();
        let line = |id: i64| rows.iter().find(|c| c.key.as_ref() == thread_key(id)).and_then(|c| c.line.clone()).map(|l| l.to_string());
        let sep = nova_kit::typeface::SEP;
        assert_eq!(line(code), Some(format!("landing-site{sep}Moved the logo left.")), "the folder, then the reply");
        assert!(line(loose).is_some_and(|l| !l.contains("landing-site")), "control: no folder, none named: {:?}", line(loose));
        // Only a folder the person picked is named: the default one every chat starts in says nothing new.
        assert_eq!(line(usual).as_deref(), Some("Moved the logo left."), "the default folder is not named");
    }

    /// A Pilot's row says its reply's first line as plain words, never Markdown's marks.
    #[test]
    fn a_pilots_row_says_its_reply_without_markdown_marks() {
        let api = nova_data::testing::boot_temp("pilot-row-md").api;
        let draft = nova_data::sequence_core::teammates::Draft { name: "Ada".into(), agent: "claude".into(), ..Default::default() };
        let mate = api.teammate_save(draft, None, None).unwrap();
        let id = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
        api.store.lock().unwrap().add_message(id, "agent", "text", "**Thread audit:** The workspace reports **0 threads** and `no` [runs](https://x.y).").unwrap();
        let d = sidebar(&api).direct.into_iter().find(|d| d.key.as_ref() == mate.id).expect("the Pilot's row");
        let want = "Thread audit: The workspace reports 0 threads and no runs.";
        assert_eq!((d.status.as_ref(), d.latest.as_deref()), (want, Some(want)));
    }

    /// A shared chat stays listed beside a local thread with the same integer. A friend's group chat lists in
    /// Personal only (a chat with one friend is their People row, `dm_partner`, not here).
    #[test]
    fn a_peer_chat_lists_once_in_its_own_place() {
        let local: std::collections::HashSet<i64> = [7].into();
        let listed = |chat: &str, personal: bool| peer_listed(chat, &local, personal);
        // The old hide treated `n7` as local thread 7 and dropped the shared channel.
        assert!(listed("n7", true), "shared chat n7 stays listed beside local thread 7");
        assert!(listed("c2b", true), "a friend's group chat this machine joined, in Personal");
        assert!(!listed("c2b", false), "and not in another workspace");
        assert!(listed("n9", true), "a chat named for a thread this machine does not have is a joined chat");
    }

    /// Local thread 5 and a shared chat `n5` are both listed. The integer in the shared id is not this machine's thread.
    #[test]
    fn peer_listed_lists_local_thread_5_and_shared_chat_n5() {
        let local: std::collections::HashSet<i64> = [5].into();
        let mut keys: Vec<String> = local.iter().map(|id| format!("t{id}")).collect();
        if peer_listed("n5", &local, true) {
            keys.push("n5".into());
        }
        assert_eq!(keys, ["t5", "n5"], "the local thread and the shared chat both stay");
        assert!(!peer_listed("n5", &local, false), "a joined chat still lists only in Personal");
    }

    /// A peer chat with messages never reads "No messages yet" and never shimmers while idle: its row says its newest
    /// words as plain words, and an online link is no work, so its line never shimmers.
    #[test]
    fn a_peer_chats_row_says_its_newest_words_and_never_shimmers_for_its_link() {
        let chat = |link: &str| nova_data::peers::Chat { chat_id: "c1".into(), title: "planning".into(), role: "host".into(), link: link.into(), moved_to: String::new() };
        let row = peer_row(chat("online"), Some(2), Some("**we can** brainstorm".into()));
        assert_eq!((row.line.as_deref(), row.live, row.unread, row.name.as_ref()), (Some("we can brainstorm"), false, Some(2), "planning"));
        assert_eq!(peer_row(chat("offline"), None, None).line, None, "nothing said: no line (the row says No messages yet)");
    }

    /// 1239: a friend's row is keyed by machine key; online shows the dot and what they are doing, away the ring (the
    /// one Away look, review LOW 8) and the word when they said nothing, offline no mark and never its old doing line
    /// (review LOW 7).
    #[test]
    fn a_friends_row_shows_the_dot_online_the_ring_away_and_offline_no_doing() {
        use nova_data::peers::{Friend, Here};
        use nova_shell::Presence;
        let row = |here, doing: &str| {
            let d = person_row(Friend { key: "ab12".into(), name: "Bo Lane".into(), here, doing: doing.into() });
            (d.key.to_string(), d.presence, d.status.to_string())
        };
        assert_eq!(row(Here::Online, "Reviewing PR"), ("person:ab12".into(), Some(Presence::Online), "Reviewing PR".into()));
        assert_eq!(row(Here::Away, ""), ("person:ab12".into(), Some(Presence::Away), "Away".into()));
        assert_eq!(row(Here::Offline, ""), ("person:ab12".into(), None, "Offline".into()));
        assert_eq!(person_of("person:ab12"), Some("ab12"));
        assert!(matches!(person_row(Friend { key: "k".into(), name: "Bo Lane".into(), here: Here::Online, doing: String::new() }).who, DmWho::Person { ref initials, .. } if initials.as_ref() == "BL"));
    }

    /// 1236 and 1239 on the drawn sidebar: a settled sidebar redraws when a Direct row gains an unread count or a
    /// presence (both are in its still key, PR 1246's rule), in normal and compact density.
    #[gpui::test]
    fn a_settled_sidebar_draws_a_dm_count_and_presence_when_they_change(cx: &mut gpui::TestAppContext) {
        use nova_shell::Presence;
        cx.update(nova_kit::init);
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::NewThread, nova_shell::Chrome::Mac));
        let settle = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                nova.update(cx, |_, cx| cx.notify());
                cx.run_until_parked();
            }
        };
        settle(cx);
        for sel in ["sb-dm-badge-Shipper", "sb-presence-online-Priya Shah"] {
            assert!(cx.debug_bounds(sel).is_none(), "control, before: {sel}");
        }
        // Review LOW 8: the sample's away person (her line says "Away") wears the away ring, the one Away look.
        assert!(cx.debug_bounds("sb-presence-away-Priya Shah").is_some(), "control, before: Priya away has the ring");
        let set = |cx: &mut gpui::VisualTestContext, unread: Option<u32>, presence: Option<Presence>| {
            nova.update(cx, |n, cx| {
                for d in n.model.direct.iter_mut() {
                    match d.key.as_ref() {
                        "Shipper" => d.unread = unread,
                        "Priya Shah" => d.presence = presence,
                        _ => {}
                    }
                }
                cx.notify();
            });
            cx.run_until_parked();
            settle(cx);
        };
        set(cx, Some(2), Some(Presence::Online));
        assert!(cx.debug_bounds("sb-dm-badge-Shipper").is_some(), "the count is drawn");
        assert!(cx.debug_bounds("sb-presence-online-Priya Shah").is_some(), "online: the dot");
        set(cx, None, Some(Presence::Away));
        assert!(cx.debug_bounds("sb-dm-badge-Shipper").is_none(), "read: the count goes");
        assert!(cx.debug_bounds("sb-presence-away-Priya Shah").is_some(), "away: the ring");
        assert!(cx.debug_bounds("sb-presence-online-Priya Shah").is_none(), "away: no dot");
        crate::fixtures::stage_compact();
        set(cx, Some(1), Some(Presence::Online));
        assert!(nova.read_with(cx, |n, _| n.model.small_pilots), "small Pilot rows");
        assert!(cx.debug_bounds("sb-dm-badge-Shipper").is_some(), "compact: the count is drawn");
        assert!(cx.debug_bounds("sb-presence-online-Priya Shah").is_some(), "compact: the dot");
    }

    /// 774: a group of one person and two Pilots is not "3 people": its Direct row counts people apart from
    /// Pilots (and plain agents apart from both).
    #[gpui::test]
    fn a_group_row_counts_people_apart_from_pilots(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::group::AgentOrigin;
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("group-count"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let by = || AgentOrigin::AddedBy { by: "me".into() };
        api.chat_create("focus".into(), "focus room".into()).unwrap();
        api.chat_add_member("focus".into(), ChatMember::person("me", "Jordan Lee")).unwrap();
        api.chat_add_member("focus".into(), ChatMember::agent("tm:ada", "Lead", "tm:ada", by())).unwrap();
        api.chat_add_member("focus".into(), ChatMember::agent("tm:bo", "Scout", "tm:bo", by())).unwrap();
        let status = |api: &Api| sidebar(api).direct.iter().find(|d| d.key.as_ref() == group_key("focus")).map(|d| d.status.to_string());
        assert_eq!(status(&api).as_deref(), Some("1 person, 2 Pilots"));
        api.chat_add_member("focus".into(), ChatMember::agent("claude", "Claude Code", "claude", by())).unwrap();
        api.chat_add_member("focus".into(), ChatMember::person("ps", "Priya Shah")).unwrap();
        assert_eq!(status(&api).as_deref(), Some("2 people, 2 Pilots, 1 agent"));
    }

    /// #1251: a side thread's or a delegated child's approval (its run is `t<child>-…`) marks its lead's row "needs you",
    /// through any depth, and a failed child marks the lead "failed"; the child itself lists no row of its own.
    #[test]
    fn a_child_threads_approval_and_failure_roll_up_to_its_leads_row() {
        use nova_data::sequence_core::approval::Mode;
        let api = nova_data::testing::boot_temp("sidebar-rollup").api;
        let lead = api.create_thread("Lead".into(), "claude".into(), None, None, None).unwrap();
        let other = api.create_thread("Other".into(), "claude".into(), None, None, None).unwrap();
        let (child, grandchild, broke) = {
            let s = api.store.lock().unwrap();
            let child = s.create_thread("Side", "claude", Some(lead)).unwrap();
            let grandchild = s.create_thread("Delegate", "claude", Some(child)).unwrap();
            let broke = s.create_thread("Broke", "claude", Some(other)).unwrap();
            s.set_status(broke, "failed").unwrap();
            (child, grandchild, broke)
        };
        let run = format!("t{grandchild}-claude-1");
        api.hub.set_run_mode(&run, Mode::Ask);
        let hub = api.hub.clone();
        let _asked = nova_data::seq_shell::rt::spawn(async move { hub.ask_person(&run, "Bash", nova_data::serde_json::json!({ "command": "rm -rf build" })).await });
        for _ in 0..200 {
            if api.approvals_pending().iter().any(|q| q.thread_id() == Some(grandchild)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let m = sidebar(&api);
        let row = |t: i64| m.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == thread_key(t)).map(|c| (c.needs, c.failed));
        assert_eq!(row(lead), Some((true, false)), "the grandchild's question shows on its lead");
        assert_eq!(row(other), Some((false, true)), "the failed child shows on its lead");
        assert_eq!((row(child), row(grandchild), row(broke)), (None, None, None), "children list no rows");
    }

    /// #1251 review: a child's failure reds its lead only while it is news: not archived, and later than the lead's
    /// own last activity (the lead's next turn answers it). Questions still roll up through an archived middle child;
    /// a cycle or a missing parent ends the walk.
    #[test]
    fn a_childs_failure_reds_its_lead_only_until_the_lead_moves_on() {
        use std::collections::HashSet;
        let mk = |id: i64, parent: Option<i64>, status: &str, archived: bool, updated_at: i64| Thread {
            id,
            parent_id: parent,
            status: status.into(),
            archived,
            updated_at,
            title: String::new(),
            agent: String::new(),
            kind: "chat".into(),
            project: None,
            topic: String::new(),
            pinned: false,
            preview: None,
            worktree: None,
        };
        let all = vec![
            mk(1, None, "done", false, 100),
            mk(2, Some(1), "failed", false, 200), // failed after the lead: news
            mk(10, None, "done", false, 300),
            mk(11, Some(10), "failed", false, 200), // the lead moved on after it
            mk(20, None, "done", false, 100),
            mk(21, Some(20), "failed", true, 200), // archived
            mk(30, None, "failed", false, 50), // its own run failed
            mk(40, None, "done", false, 100),
            mk(41, Some(40), "done", true, 100),
            mk(42, Some(41), "running", false, 100),
            mk(50, Some(51), "idle", false, 0),
            mk(51, Some(50), "idle", false, 0),
            mk(60, Some(99), "failed", false, 500), // its parent is gone
            mk(70, None, "done", false, 700),
            mk(71, Some(70), "failed", false, 700), // the same millisecond as the lead: not yet answered, news
        ];
        let (needs, failed) = rolled_up(&all, &HashSet::from([42, 50]));
        assert!(needs.contains(&40), "through an archived middle child: {needs:?}");
        assert_eq!(needs.len(), 2, "a two-cycle ends: {needs:?}");
        let want: HashSet<i64> = [1, 30, 60, 70].into();
        assert_eq!(failed, want, "news only: 1 (later child), 30 (own), 70 (a tie); not 10 (answered), not 20 (archived)");
    }

    /// 1235: a thread whose run waits on an approval reads "needs you" until the person answers (the answer's
    /// `thread://event` repaints the sidebar), and a thread whose run failed reads "failed".
    #[test]
    fn a_pending_approval_marks_its_row_needs_you_until_answered_and_a_failed_run_marks_failed() {
        use nova_data::sequence_core::approval::{Decision, Mode};
        let api = nova_data::testing::boot_temp("sidebar-rowstate").api;
        let asks = api.create_thread("Asks".into(), "claude".into(), None, None, None).unwrap();
        let broke = api.create_thread("Broke".into(), "claude".into(), None, None, None).unwrap();
        let calm = api.create_thread("Calm".into(), "claude".into(), None, None, None).unwrap();
        api.store.lock().unwrap().set_status(broke, "failed").unwrap();
        let run = format!("t{asks}-claude-1");
        api.hub.set_run_mode(&run, Mode::Ask);
        let hub = api.hub.clone();
        let r = run.clone();
        let asked = nova_data::seq_shell::rt::spawn(async move { hub.ask_person(&r, "Bash", nova_data::serde_json::json!({ "command": "rm -rf build" })).await });
        let mut pending = None;
        for _ in 0..200 {
            pending = api.approvals_pending().into_iter().find(|q| q.thread_id() == Some(asks)).map(|q| q.id().to_string());
            if pending.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let id = pending.expect("the run asks");
        let row = |m: &SidebarModel, t: i64| m.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == thread_key(t)).map(|c| (c.needs, c.failed)).unwrap();
        let m = sidebar(&api);
        assert_eq!(row(&m, asks), (true, false), "blocked on an approval: needs you");
        assert_eq!(row(&m, broke), (false, true), "its run failed");
        assert_eq!(row(&m, calm), (false, false), "nothing to show");
        assert!(api.respond_approval(id, Decision::Allow));
        assert_eq!(nova_data::seq_shell::rt::block_on(asked).unwrap(), Decision::Allow);
        let answered = nova_data::serde_json::json!({ "thread_id": asks, "event": { "type": "approval_resolved" } });
        assert!(moves_sidebar_on("thread://event", &answered), "the answer repaints the sidebar");
        let asked_ev = nova_data::serde_json::json!({ "thread_id": asks, "event": { "type": "approval" } });
        assert!(moves_sidebar_on("thread://event", &asked_ev), "so does a new question");
        let delta = nova_data::serde_json::json!({ "thread_id": asks, "event": { "type": "text" } });
        assert!(!moves_sidebar_on("thread://event", &delta), "a streamed token does not");
        // A finished run must not show as running forever: the run's end is stored with its exit
        // event; the row stops working then, not when the settlement comes, which a harness call in flight holds back.
        let ended = nova_data::serde_json::json!({ "thread_id": asks, "event": { "type": "exit" } });
        assert!(moves_sidebar_on("thread://event", &ended), "a run's end repaints its row");
        assert_eq!(row(&sidebar(&api), asks), (false, false), "answered: no longer needs you");
    }

    /// Burst of sidebar-relevant bus events coalesces into one deferred rebuild with the latest state.
    #[gpui::test]
    fn sidebar_bus_burst_coalesces_and_rebuilds_to_latest_state(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("sidebar-burst"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = api.create_thread("Burst thread".into(), "claude".into(), None, None, None).unwrap();
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::NewThread, nova_shell::Chrome::Mac));
        cx.run_until_parked();

        api.store.lock().unwrap().set_status(t, "waiting").unwrap();
        cx.update(|_, cx| {
            let bus = nova_data::bus(cx).unwrap();
            for topic in ["pilots://status", "thread://unread", "notifications://new", "waiting://changed"] {
                bus.update(cx, |_, cx| cx.emit(nova_data::AppEvent { topic: topic.into(), payload: nova_data::serde_json::json!({}) }));
            }
        });
        cx.run_until_parked();
        let home = nova.read_with(cx, |n, _| n.model.nav.iter().find(|i| i.route == Route::Home).and_then(|i| i.meta.clone()).map(|m| m.to_string()));
        assert_eq!(home.as_deref(), Some("1"), "coalesced burst still reflects latest waiting count");
    }

    /// A send's turn writes under the writer store (a first message can sweep the whole log first, 0.3 to 2 s on a
    /// 7,000-row store); the turn's events rebuild the sidebar on the main thread meanwhile. Its reads go to the UI
    /// reader, so the rebuild (`sidebar` and the menu's `apply`, as `follow_data` runs them) never waits on the writer.
    #[gpui::test]
    fn the_sidebar_rebuilds_while_the_writer_lock_is_held(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("sidebar-off-writer"), cx));
        cx.executor().allow_parking();
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = api.create_thread("Launch".into(), "claude".into(), None, None, None).unwrap();
        {
            let s = api.store.lock().unwrap();
            let m: Teammate = nova_data::serde_json::from_value(nova_data::serde_json::json!({ "id": "ada", "name": "Ada", "agent": "claude" })).unwrap();
            s.put_teammate(&m).unwrap();
            s.set_thread_settled(t, true, 1).unwrap();
        }
        api.teammate_dm("ada".into(), None).unwrap();
        api.chat_create("g1".into(), "Crew".into()).unwrap();
        let before = sidebar(&api);
        assert!(before.direct.iter().any(|d| d.name.as_ref() == "Ada"), "the specimen lists its Pilot");
        // The writer, held as a long write holds it, for up to 3 s; let go once the rebuild is done.
        let store = api.store.clone();
        let (held, rx) = std::sync::mpsc::channel();
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let h = std::thread::spawn(move || {
            let _s = store.lock().unwrap();
            held.send(()).unwrap();
            let _ = wait.recv_timeout(std::time::Duration::from_secs(3));
        });
        rx.recv().unwrap();
        let at = std::time::Instant::now();
        let mut model = sidebar(&api);
        let held = hold_remote(&api, &Route::Channel(thread_key(t).into()), None);
        cx.update(|cx| crate::pages::foundations::sidebar_menu::apply(&mut model, cx));
        let took = at.elapsed().as_millis();
        let _ = done.send(());
        h.join().unwrap();
        assert!(took < 1500, "the sidebar rebuild waited {took} ms on the held writer store");
        assert_eq!(model.direct.len(), before.direct.len(), "and read the same rows");
        assert!(held.is_none(), "a thread of this computer's is not watched");
    }
}
