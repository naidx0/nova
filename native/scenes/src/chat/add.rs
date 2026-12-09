//! Adding to a thread: one menu of who can join it (people in the workspace, its Pilots, and the agents on this
//! computer), the same for a new thread's first members and the "+" in a thread's header. A person added to a stored
//! thread is invited (`Store::invite_chat_person`) and is not a member until they accept. An agent posts one quiet
//! joined line and reads the conversation when it is first called on (`turn.rs`). A guest cannot invite, add, or approve.

use std::rc::Rc;

use super::data::Kind;
use super::view::ThreadView;

use gpui::{App, SharedString, Window};
use nova_data::sequence_core::group::{AgentOrigin, ChatMember, MemberKind};
use nova_data::sequence_core::groupchat::mate_member_id;
use nova_kit::icons::Mark;
use nova_kit::overlays::{menu::Lead, MenuEntry, MenuItem, Placement, Rect};
use nova_kit::ActiveTheme;

/// Someone who can join a thread, and how the menu and the member row draw them.
#[derive(Clone)]
pub struct Candidate {
    pub member: ChatMember,
    pub lead: Lead,
}

/// What a new thread becomes on its first message (BRAND 10: a chat, code on this computer, a channel). Code in the
/// cloud joins when a thread can run on a cloud computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NewKind {
    #[default]
    Chat,
    Code,
    Channel,
}

impl NewKind {
    pub const ALL: [Self; 3] = [Self::Chat, Self::Code, Self::Channel];
    pub fn label(self) -> &'static str {
        match self {
            Self::Chat => "Chat",
            Self::Code => "Code",
            Self::Channel => "Channel",
        }
    }
    /// The page's title while this kind is picked.
    pub fn title(self) -> &'static str {
        match self {
            Self::Chat | Self::Code => "New thread",
            Self::Channel => "New channel",
        }
    }
    /// The start page's headline while this kind is chosen.
    pub fn question(self) -> &'static str {
        match self {
            Self::Chat | Self::Code => "What should we work on?",
            Self::Channel => "What is this channel for?",
        }
    }
    /// The sidebar's glyph for the row it becomes.
    pub fn icon(self) -> &'static str {
        match self {
            Self::Chat => nova_shell::Kind::Chat.icon(),
            Self::Code => nova_shell::Kind::Code.icon(),
            Self::Channel => nova_shell::Kind::Channel.icon(),
        }
    }
    /// The store's thread kind: a channel is a lead that starts side threads.
    pub fn store_kind(self) -> &'static str {
        match self {
            Self::Channel => "project",
            _ => "chat",
        }
    }
}

/// The two kinds a start page offers: a new thread or a new channel, and the person chooses one.
/// A thread is a chat until it has a folder, and a coding thread once it has one.
pub const START_KINDS: [&str; 2] = ["Thread", "Channel"];
/// What a new thread's folder line says while it has none: the project it works on (the person just
/// picks what they are working on; was "Work in a folder"). Its menu lists the workspace's projects first.
pub const NO_FOLDER: &str = "Choose a project";
/// Where a coding thread in a git repository writes: the folder itself, or a fresh worktree on its own `seq/<id>`
/// branch (the T3 Code thread-start choice).
pub const WORK_IN: [&str; 2] = ["This computer", "New worktree"];

/// The `app_kv` key a folder's Local / New worktree pick is remembered under.
pub fn start_worktree_key(path: &str) -> String {
    format!("start.worktree.{path}")
}

/// The `app_kv` key a folder's computer pick is remembered under: the linked computer's key and name, tab-separated.
pub fn start_computer_key(path: &str) -> String {
    format!("start.computer.{path}")
}

/// The name dialog Chat channel opens over New.
pub const NEW_CHANNEL_DIALOG: &str = "new-channel";
/// Why the name dialog stays open: the name could not make a channel.
const NO_CHANNEL: &str = "That name can't make a channel. Try letters and numbers.";

/// A new thread's computer menu (after T3 Code's environment picker): this computer, then the linked ones; one that is
/// offline is named with nothing to pick, and the way to link another closes the list.
pub fn open_computers(anchor: nova_kit::overlays::Rect, view: &gpui::Entity<ThreadView>, window: &mut Window, cx: &mut App) {
    use super::run_on::{choices, sample, LINK, OFFLINE};
    use nova_data::seq_shell::peers::devices::DeviceList;
    let all = match nova_data::api(cx) {
        Some(api) => choices(&api.devices_list().unwrap_or(DeviceList { devices: vec![], waiting: vec![], confirm: vec![], ended: vec![], ended_there: vec![] })),
        None => sample(),
    };
    let now = view.read(cx).new_computer.as_ref().map(|(k, _)| k.clone());
    let mut entries: Vec<MenuEntry> = all
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let on = if c.this { now.is_none() } else { now.as_deref() == Some(c.key.as_str()) };
            let item = MenuItem::new(format!("computer-{i}"), Lead::Icon(if on { "check" } else { "laptop" }), c.name.clone());
            if !c.online {
                return MenuEntry::Item(item.hint(OFFLINE));
            }
            let (target, to) = (view.clone(), (!c.this).then(|| (c.key.clone(), c.name.clone())));
            MenuEntry::Item(item.on_select(move |_, cx| target.update(cx, |v, cx| v.set_new_computer(to.clone(), cx))))
        })
        .collect();
    entries.push(MenuEntry::Divider);
    entries.push(MenuEntry::Item(MenuItem::new("computer-link", Lead::Icon("plus"), LINK).on_select(|w, cx| {
        crate::pages::settings::navigate(nova_shell::Route::SettingsPage("devices".into()), w, cx);
    })));
    nova_kit::overlays::open_menu("new-computer-menu", anchor, Placement::new(nova_kit::overlays::Side::Bottom, nova_kit::overlays::Align::Start).gap(6.), 240., entries, None, None, window, cx);
}

/// The work folder the linked computer `key` told this one, named by its last part (a Windows path too).
pub(super) fn device_folder(key: &str, cx: &App) -> Option<(String, String)> {
    let rows = nova_data::api(cx)?.devices_list().ok()?.devices;
    let path = rows.into_iter().find(|d| !d.this && d.key == key)?.folder?;
    let name = path.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or(&path).to_string();
    Some((name, path))
}

/// Whether New browses the linked computer `key`'s folders: one of the person's own computers, which the env channel
/// answers; a server linked over SSH (`remote`) is not, and runs in its own work folder. A key not listed browses, and
/// the sheet says why not.
fn browses(rows: &[nova_data::seq_shell::peers::devices::DeviceRow], key: &str) -> bool {
    !rows.iter().any(|d| d.key == key && d.remote)
}

/// A new thread's folder menu: no folder (a chat), the person's folders, then the OS picker for another.
pub fn open_folders(anchor: nova_kit::overlays::Rect, view: &gpui::Entity<ThreadView>, window: &mut Window, cx: &mut App) {
    // On a linked computer the folder is one of that computer's, never this Mac's: its work folder and projects, then
    // its folders, asked over the env channel.
    if let Some((key, name)) = view.read(cx).new_computer.clone() {
        let rows = nova_data::api(cx).and_then(|api| api.devices_list().ok()).map(|l| l.devices).unwrap_or_default();
        if browses(&rows, &key) {
            super::remote_folders::open(key, name, super::remote_folders::Step::Start, view, window, cx);
            return;
        }
        // A server linked over SSH runs in its own work folder (538): it is the one pick.
        let now = view.read(cx).new_folder.as_ref().map(|(_, path)| path.clone());
        let item = match device_folder(&key, cx) {
            Some((label, path)) => {
                let target = view.clone();
                let lead = Lead::Icon(if now.as_deref() == Some(path.as_str()) { "check" } else { "folder" });
                MenuItem::new("folder-0", lead, label.clone()).on_select(move |_, cx| target.update(cx, |v, cx| v.use_device_folder(label.clone(), path.clone(), cx)))
            }
            None => MenuItem::new("folder-0", Lead::Icon("folder"), format!("{name} has no work folder yet")),
        };
        nova_kit::overlays::open_menu("new-folder-menu", anchor, Placement::new(nova_kit::overlays::Side::Bottom, nova_kit::overlays::Align::Start).gap(6.), 240., vec![MenuEntry::Item(item)], None, None, window, cx);
        return;
    }
    // Plan section 14: each project leads with its tile, the one its coding threads wear.
    let folders: Vec<(String, String, nova_kit::project_tile::ProjectTile)> = ThreadView::api(cx)
        .and_then(|api| api.projects_list().ok())
        .unwrap_or_default()
        .into_iter()
        .map(|p| {
            let tile = crate::project::tile(&nova_data::sequence_core::project_look::look(&p));
            (p.name, p.path, tile)
        })
        .collect();
    let now = view.read(cx).new_folder.as_ref().map(|(_, path)| path.clone());
    let mut entries: Vec<MenuEntry> = folders
        .into_iter()
        .enumerate()
        .map(|(i, (name, path, tile))| {
            let target = view.clone();
            let lead = if now.as_deref() == Some(path.as_str()) { Lead::Icon("check") } else { Lead::Tile(Box::new(tile)) };
            let label = name.clone();
            MenuEntry::Item(MenuItem::new(format!("folder-{i}"), lead, label).on_select(move |_, cx| target.update(cx, |v, cx| v.set_new_folder(name.clone(), path.clone(), cx))))
        })
        .collect();
    if now.is_some() {
        let target = view.clone();
        entries.insert(0, MenuEntry::Item(MenuItem::new("folder-none", Lead::Icon(NewKind::Chat.icon()), "No project").on_select(move |_, cx| target.update(cx, |v, cx| v.clear_new_folder(cx)))));
    }
    if !entries.is_empty() {
        entries.push(MenuEntry::Divider);
    }
    let target = view.clone();
    entries.push(MenuEntry::Item(MenuItem::new("folder-other", Lead::Icon("folder-open"), "Choose folder").on_select(move |_, cx| {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Choose".into()) });
        let target = target.clone();
        cx.spawn(async move |cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(p) = paths.into_iter().next() else { return };
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string());
            target.update(cx, |v, cx| v.set_new_folder(name, p.to_string_lossy().into_owned(), cx));
        })
        .detach();
    })));
    // Plan section 16, Q2: a repository cloned or a new project, kept as a project and chosen here.
    for (id, way) in [("folder-clone", crate::pages::foundations::project_new::Way::Clone), ("folder-create", crate::pages::foundations::project_new::Way::Create)] {
        let target = view.clone();
        entries.push(MenuEntry::Item(MenuItem::new(id, Lead::Icon(way.glyph()), way.title()).on_select(move |w, cx| {
            let target = target.clone();
            crate::pages::foundations::project_new::open(way, anchor, move |path, _, cx| chose_made(&target, path, cx), w, cx);
        })));
    }
    nova_kit::overlays::open_menu("new-folder-menu", anchor, Placement::new(nova_kit::overlays::Side::Bottom, nova_kit::overlays::Align::Start).gap(6.), 240., entries, None, None, window, cx);
}

/// The branch a New worktree starts from (T3 Code's base-branch pick): the folder's branches, its current one first and
/// checked until another is picked.
pub fn open_bases(anchor: nova_kit::overlays::Rect, view: &gpui::Entity<ThreadView>, window: &mut Window, cx: &mut App) {
    let (branches, base) = {
        let v = view.read(cx);
        (v.new_branches.clone(), v.new_base.clone())
    };
    let picked = base.or_else(|| branches.first().cloned());
    let entries: Vec<MenuEntry> = branches
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            let target = view.clone();
            let lead = if picked.as_deref() == Some(name.as_str()) { Lead::Icon("check") } else { Lead::Icon("git-branch") };
            let label = name.clone();
            MenuEntry::Item(MenuItem::new(format!("base-{i}"), lead, label).on_select(move |_, cx| target.update(cx, |v, cx| v.set_new_base(if i == 0 { None } else { Some(name.clone()) }, cx))))
        })
        .collect();
    if entries.is_empty() {
        return;
    }
    nova_kit::overlays::open_menu("new-worktree-base-menu", anchor, Placement::new(nova_kit::overlays::Side::Bottom, nova_kit::overlays::Align::End).gap(6.), 240., entries, None, None, window, cx);
}

/// Where a new coding thread works (decision change 3): the folder itself on one of the computers (this
/// one first, then the linked ones, as T3 Code's environment picker), or a fresh worktree of it; the picked row checked.
pub fn open_workspaces(anchor: nova_kit::overlays::Rect, view: &gpui::Entity<ThreadView>, window: &mut Window, cx: &mut App) {
    use super::run_on::{choices, sample, LINK, OFFLINE};
    use nova_data::seq_shell::peers::devices::DeviceList;
    let all = match nova_data::api(cx) {
        Some(api) => choices(&api.devices_list().unwrap_or(DeviceList { devices: vec![], waiting: vec![], confirm: vec![], ended: vec![], ended_there: vec![] })),
        None => sample(),
    };
    let (worktree, now) = view.read_with(cx, |v, _| (v.new_worktree, v.new_computer.as_ref().map(|(k, _)| k.clone())));
    let mut entries: Vec<MenuEntry> = all
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let here = if c.this { now.is_none() } else { now.as_deref() == Some(c.key.as_str()) };
            let lead = Lead::Icon(if here && !worktree { "check" } else { super::strip::COMPUTER_ICON });
            let item = MenuItem::new(format!("workspace-{i}"), lead, c.name.clone());
            if !c.online {
                return MenuEntry::Item(item.hint(OFFLINE));
            }
            let (target, to) = (view.clone(), (!c.this).then(|| (c.key.clone(), c.name.clone())));
            MenuEntry::Item(item.on_select(move |_, cx| {
                target.update(cx, |v, cx| {
                    v.set_new_computer(to.clone(), cx);
                    v.set_new_worktree(false, cx);
                })
            }))
        })
        .collect();
    let target = view.clone();
    let lead = Lead::Icon(if worktree { "check" } else { super::strip::WORKSPACE_ICON });
    entries.push(MenuEntry::Item(MenuItem::new("workspace-worktree", lead, WORK_IN[1]).on_select(move |_, cx| target.update(cx, |v, cx| v.set_new_worktree(true, cx)))));
    entries.push(MenuEntry::Divider);
    entries.push(MenuEntry::Item(MenuItem::new("workspace-link", Lead::Icon("plus"), LINK).on_select(|w, cx| {
        crate::pages::settings::navigate(nova_shell::Route::SettingsPage("devices".into()), w, cx);
    })));
    nova_kit::overlays::open_menu("new-workspace-menu", anchor, Placement::new(nova_kit::overlays::Side::Bottom, nova_kit::overlays::Align::End).gap(6.), 240., entries, None, None, window, cx);
}

/// A folder a clone or New project made: kept as a project (in the workspace the person is in) and chosen for the
/// new thread.
fn chose_made(view: &gpui::Entity<ThreadView>, path: String, cx: &mut App) {
    if let Some(api) = nova_data::api(cx) {
        if let Err(e) = crate::pages::foundations::project_new::keep(&api, &path) {
            nova_kit::overlays::toast(nova_kit::overlays::Toast::error(e), cx);
        }
    }
    let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
    view.update(cx, |v, cx| v.set_new_folder(name, path, cx));
}

pub(super) fn by_me() -> AgentOrigin {
    AgentOrigin::AddedBy { by: "me".into() }
}

/// A plain agent's row lead: its real logo in the theme's logo tint, else a drawn mark.
pub fn agent_lead(agent: &str, cx: &App) -> Lead {
    match nova_kit::catalog::Provider::parse(agent) {
        Some(p) => Lead::Tinted(p.icon(), p.tint(cx.theme())),
        None => Lead::Mark(crate::real::agent_mark(agent)),
    }
}

/// The add menu's second group: the coding agents found on this computer.
pub const ON_THIS_COMPUTER: &str = "On this computer";

/// Whether `role` may invite a person, add a Pilot, or decide an approval.
/// A guest (workspace Viewer) may not. No role is refused: fail closed.
pub fn may_owner_write(role: Option<nova_data::sequence_core::members::Role>) -> bool {
    role.is_some_and(|r| r.may_run())
}

/// A person the add menu can offer.
fn person_candidate(id: &str, name: &str) -> Candidate {
    Candidate { lead: Lead::Avatar(initials(name).into(), crate::people::fill(id)), member: ChatMember::person(id, name) }
}

/// People who can be invited: teammates of the workspace on screen, then friends, without this person and without duplicates.
fn people_here(api: &nova_data::Api) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let consider = |out: &mut Vec<Candidate>, seen: &mut std::collections::HashSet<String>, id: &str, name: &str| {
        if id.is_empty() || id == "me" || !seen.insert(id.to_string()) {
            return;
        }
        out.push(person_candidate(id, name));
    };
    if let Some(ws) = crate::pages::foundations::workspace::current_id(api) {
        if let Ok(mates) = api.workspace_teammates(ws, "me".into()) {
            for m in mates {
                consider(&mut out, &mut seen, &m.member_id, &m.name);
            }
        }
    }
    if let Some(peers) = api.live.get().and_then(|l| l.peers.get().cloned()) {
        for f in nova_data::peers::friends(&peers) {
            consider(&mut out, &mut seen, &f.key, &f.name);
        }
    }
    out
}

/// Everyone who can join, grouped (People, Pilots, the agents on this computer), less the members already in (`have`, member ids).
pub fn candidates(have: &[String], cx: &App) -> Vec<(&'static str, Vec<Candidate>)> {
    let fresh = |c: &Candidate| !have.contains(&c.member.id);
    let api = nova_data::api(cx);
    let people = api.as_ref().map(|a| people_here(a)).unwrap_or_default();
    let (pilots, agents): (Vec<Candidate>, Vec<Candidate>) = match api.as_ref() {
        Some(api) => {
            let pilots = api
                .teammates_list(None)
                .unwrap_or_default()
                .into_iter()
                .filter(|t| t.device.is_none())
                .map(|t| Candidate { lead: Lead::Mark(crate::real::mark_of(&t)), member: ChatMember::agent(&mate_member_id(&t.id), &t.name, &t.agent, by_me()) })
                .collect();
            let agents = nova_data::Api::detect_agents()
                .into_iter()
                .map(|d| Candidate { lead: agent_lead(&d.kind, cx), member: ChatMember::agent(&d.kind, &d.name, &d.kind, by_me()) })
                .collect();
            (pilots, agents)
        }
        None => (
            [Mark::Lead, Mark::Scout, Mark::Shipper, Mark::Reviewer]
                .into_iter()
                .map(|m| Candidate { lead: Lead::Mark(m), member: ChatMember::agent(&mate_member_id(&m.name().to_lowercase()), m.name(), "claude", by_me()) })
                .collect(),
            [("claude", "Claude Code"), ("codex", "Codex")]
                .into_iter()
                .map(|(id, name)| Candidate { lead: agent_lead(id, cx), member: ChatMember::agent(id, name, id, by_me()) })
                .collect(),
        ),
    };
    [("People", people), ("Pilots", pilots), (ON_THIS_COMPUTER, agents)]
        .into_iter()
        .map(|(g, list)| (g, list.into_iter().filter(fresh).collect::<Vec<_>>()))
        .filter(|(_, list)| !list.is_empty())
        .collect()
}

/// "PS" for "Priya Shah".
pub fn initials(name: &str) -> String {
    name.split_whitespace().take(2).filter_map(|w| w.chars().next()).flat_map(char::to_uppercase).collect()
}

static PILOT_MARKS_REV: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Clears the cached Pilot marks used by [`lead_of`] when Pilots change.
pub fn invalidate_pilot_marks() {
    PILOT_MARKS_REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

fn pilot_mark_cached(api: &std::sync::Arc<nova_data::Api>, slug: &str) -> Option<Mark> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    type Entry = (usize, usize, HashMap<String, Mark>);
    static CACHE: OnceLock<Mutex<Option<Entry>>> = OnceLock::new();
    let ptr = std::sync::Arc::as_ptr(api) as usize;
    let rev = PILOT_MARKS_REV.load(std::sync::atomic::Ordering::Relaxed);
    let slot = CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = slot.lock() {
        if let Some((p, r, ref map)) = *guard {
            if p == ptr && r == rev {
                if let Some(&m) = map.get(slug) {
                    return Some(m);
                }
            }
        }
    }
    let ui_store = api.ui_store();
    let list = ui_store.lock().ok().and_then(|s| s.teammates().ok()).unwrap_or_default();
    let map: HashMap<String, Mark> = list
        .iter()
        .filter(|t| t.device.is_none())
        .map(|t| (t.id.clone(), crate::real::mark_of(t)))
        .collect();
    let found = map.get(slug).copied();
    if let Ok(mut guard) = slot.lock() {
        *guard = Some((ptr, rev, map));
    }
    found
}

/// A member's lead in a row or chip: a Pilot's mark, an agent's logo, a person's initials.
pub fn lead_of(m: &ChatMember, cx: &App) -> Lead {
    if m.kind == MemberKind::Person {
        return Lead::Avatar(initials(&m.name).into(), crate::people::fill(&m.id));
    }
    if let Some(slug) = nova_data::sequence_core::groupchat::member_teammate(&m.id) {
        if let Some(api) = nova_data::api(cx) {
            if let Some(mark) = pilot_mark_cached(&api, slug) {
                return Lead::Mark(mark);
            }
        } else if let Some(mark) = [Mark::Lead, Mark::Scout, Mark::Shipper, Mark::Reviewer]
            .into_iter()
            .find(|mk| mk.name().eq_ignore_ascii_case(slug))
        {
            return Lead::Mark(mark);
        }
    }
    agent_lead(m.agent.as_deref().unwrap_or(&m.id), cx)
}

#[allow(clippy::type_complexity)] // one-off signature, an alias would not be reused
/// Opens the add menu at `anchor`; `on_pick` gets the member picked.
pub fn open(id: &str, anchor: Rect, placement: Placement, have: &[String], on_pick: Rc<dyn Fn(ChatMember, &mut Window, &mut App)>, window: &mut Window, cx: &mut App) -> gpui::Entity<nova_kit::overlays::Menu> {
    let mut entries = Vec::new();
    for (group, list) in candidates(have, cx) {
        if !entries.is_empty() {
            entries.push(MenuEntry::Divider);
        }
        entries.push(MenuEntry::Label(SharedString::from(group)));
        for c in list {
            let pick = on_pick.clone();
            let member = c.member.clone();
            let mut item = MenuItem::new(format!("add-{}", c.member.id), c.lead, c.member.name.clone());
            // A Pilot says what it runs on, so two Pilots with the same job are told apart before they are added.
            if let Some(on) = runs_on(&c.member) {
                item = item.hint(on);
            }
            entries.push(MenuEntry::Item(item.on_select(move |w, cx| pick(member.clone(), w, cx))));
        }
    }
    // The way out when the one wanted is not listed (or everyone is already in): make a Pilot.
    if !entries.is_empty() {
        entries.push(MenuEntry::Divider);
    }
    entries.push(MenuEntry::Item(MenuItem::new("add-new-pilot", Lead::Icon("plus"), NEW_PILOT).on_select(crate::pages::settings::open_new_pilot)));
    let first = entries.iter().position(|e| matches!(e, MenuEntry::Item(_)));
    nova_kit::overlays::open_menu(SharedString::from(id.to_string()), anchor, placement, ADD_W, entries, first, None, window, cx)
}

/// The add menu's width: a Pilot's name and what it runs on, on one line.
pub const ADD_W: f32 = 280.0;
/// The add menu's last row.
pub const NEW_PILOT: &str = "New Pilot";

/// What a Pilot runs on ("Claude"), for its row in the add menu. A plain agent is its own name already.
pub fn runs_on(m: &ChatMember) -> Option<&'static str> {
    let agent = m.agent.as_deref()?;
    (m.id != agent).then(|| nova_kit::catalog::Provider::parse(agent).map(|p| p.product())).flatten()
}

use super::data::{AgentChip, Members};
use gpui::Context;

impl ThreadView {
    /// The ids of who is in the thread now (a new thread: who was picked).
    pub fn member_ids(&self, cx: &App) -> Vec<String> {
        let mut ids: Vec<String> = self.pending.iter().map(|c| c.member.id.clone()).collect();
        match (nova_data::api(cx), self.real_thread()) {
            (Some(api), Some(id)) => ids.extend(super::real::chat_of(&api, id).into_iter().map(|m| m.id)),
            // A sample thread has no chat in a store: who its header shows is who is in it, so the add menu never
            // offers a Pilot that is already here.
            (None, _) => {
                if let Some(ms) = &self.model.members {
                    ids.extend(ms.pilots.iter().map(|m| mate_member_id(&m.name().to_lowercase())));
                    ids.extend(ms.agents.iter().map(|a| a.id.to_string()));
                }
            }
            _ => {}
        }
        ids
    }

    /// Adds `c` to the thread: before the first message it waits in the new thread's row; on a stored thread a person
    /// is invited and a Pilot joins the thread's chat (made on the first add, with the person and the agent the thread
    /// ran on so far). An agent posts its joined line. Nothing runs. A guest's invite, add, or approval is refused.
    pub fn add_member(&mut self, c: Candidate, cx: &mut Context<Self>) {
        if self.model.kind == super::data::Kind::NewThread {
            if !self.pending.iter().any(|p| p.member.id == c.member.id) {
                self.pending.push(c);
            }
            return cx.refresh_windows();
        }
        if let (Some(api), Some(id)) = (nova_data::api(cx), self.real_thread()) {
            {
                let Ok(s) = api.store.lock() else { return };
                let Some(thread) = s.thread(id).ok().flatten() else { return };
                if !may_owner_write(Some(s.role_in(thread.project.as_deref(), "me"))) {
                    return;
                }
                let Ok(chat) = s.ensure_thread_chat(id) else { return };
                if s.chat_members(&chat).unwrap_or_default().is_empty() {
                    let _ = s.add_chat_member(&chat, &ChatMember::person("me", &nova_kit::platform::me().name));
                    // A thread from before chats keeps the agent it ran on, now a member to call on by name.
                    let ran = s.messages(id, 0, 500).is_ok_and(|m| m.iter().any(|m| m.role == "assistant"));
                    if let (true, Some(t)) = (ran, s.thread(id).ok().flatten()) {
                        let name = nova_data::sequence_core::detect::KNOWN.iter().find(|k| k.0 == t.agent).map_or(t.agent.as_str(), |k| k.1);
                        let _ = s.add_chat_member(&chat, &ChatMember::agent(&t.agent, name, &t.agent, by_me()));
                        // Its chip in the header reads the model it last ran on.
                        if let Some(model) = s.turn_next_get(id).ok().and_then(|n| n.model) {
                            let _ = s.set_member_model(&chat, &t.agent, &nova_data::sequence_core::groupchat::MemberModel { model, effort: None });
                        }
                    }
                }
                if c.member.kind == MemberKind::Person {
                    let _ = s.invite_chat_person(&chat, &c.member, "me");
                } else {
                    super::turn::join(&s, &chat, id, &c.member);
                }
            }
            let members = super::real::chat_of(&api, id);
            self.model.members = Some(super::real::group_members(&api, &super::real::chat_id(id), &members));
            // The box reads the chat's one agent's model; with two agents each has its own on its header chip.
            let label: SharedString = match super::real::sole_agent(&api, id) {
                Some((_, agent, Some(m))) => m.label(&agent).into(),
                _ => "".into(),
            };
            self.model.model = label.clone();
            self.composer.update(cx, |comp, cx| {
                let words = !label.is_empty();
                comp.config.model = label;
                comp.set_model_words(words, cx);
                cx.notify();
            });
        } else if let Some(m) = self.model.members.as_mut() {
            add_sample(m, &c);
        }
        // No joined row: the header's member cluster shows who is in, and the agent's first post
        // says it joined.
        cx.notify();
    }

    /// Picks what the new thread becomes. Code starts in the folder used last (the first project the person has).
    pub fn set_new_kind(&mut self, kind: NewKind, cx: &mut Context<Self>) {
        self.new_kind = kind;
        if kind == NewKind::Code && self.new_folder.is_none() {
            self.new_folder = Self::api(cx).and_then(|api| api.projects_list().ok()).and_then(|l| l.into_iter().next()).map(|p| (p.name, p.path));
            self.new_tile = self.new_folder.as_ref().and_then(|(_, path)| Self::folder_tile(path, cx));
            self.new_repo = false;
            self.new_worktree = false;
            self.new_branches.clear();
            self.new_base = None;
            self.probe_new_folder(cx);
        }
        // A channel starts with its people only: no model in its box. A chat or a coding thread shows the one it starts on.
        if self.model.kind == Kind::NewThread {
            let shown = if kind == NewKind::Channel { SharedString::default() } else { self.model.model.clone() };
            self.composer.update(cx, |c, cx| {
                c.config.model = shown;
                c.set_model_words(true, cx);
            });
        }
        // Home draws this view's start block from outside it: the window redraws, not only this view.
        cx.refresh_windows();
    }

    /// A new channel is made in a pop-up, the cleaner way, not a create-channel page: Chat channel asks the channel's
    /// name in the kit's small name dialog, centred over New, which stays as it was under it. Enter or Create makes the
    /// channel and opens it; Esc closes it.
    pub fn ask_channel_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        let field = nova_kit::overlays::context::prompt(
            NEW_CHANNEL_DIALOG,
            "New channel",
            super::CHANNEL_NAME_HINT,
            "",
            super::CREATE_CHANNEL,
            move |_, w, cx| match me.update(cx, |v, cx| v.create_channel(w, cx)) {
                Ok(Some(_)) => Ok(()),
                _ => Err(NO_CHANNEL.into()),
            },
            window,
            cx,
        );
        // Esc in the field is the field's own Cancel: it closes the dialog too, nothing made.
        field.update(cx, |f, _| f.on_cancel(nova_kit::overlays::close));
        self.new_channel = Some(field);
    }

    /// New > Chat channel's typed name, as a channel keeps it (a typed "#" not kept); `None` while there is none.
    fn channel_name(&self, cx: &App) -> Option<String> {
        super::details::room_name(self.new_channel.as_ref()?.read(cx).text()).ok()
    }

    /// Whether Create can make the channel: it has a name.
    pub fn channel_name_ready(&self, cx: &App) -> bool {
        self.channel_name(cx).is_some()
    }

    /// A new channel asks for its name first instead of taking its first message for one: Create makes the empty
    /// channel under the typed name, with the people already picked, and opens it; the chat box takes the keys there.
    pub fn create_channel(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> Option<i64> {
        let name = self.channel_name(cx)?;
        let api = Self::api(cx)?;
        // Asked in its dialog over New, whatever New was on: what is made is a channel.
        self.set_new_kind(NewKind::Channel, cx);
        let id = self.create_thread(&api, &name, cx)?;
        // Named by the person: never named again by its first message.
        self.name_after = None;
        self.new_channel = None;
        self.composer.update(cx, |c, cx| c.focus(window, cx));
        cx.notify();
        Some(id)
    }

    /// Folder `path`'s tile: its project's look, else the default of the folder's name.
    fn folder_tile(path: &str, cx: &mut Context<Self>) -> Option<nova_kit::project_tile::ProjectTile> {
        let rows = Self::api(cx).and_then(|api| api.projects_list().ok()).unwrap_or_default();
        crate::project::tile_at(Some(path), &rows)
    }

    /// A thread with a folder is a coding thread.
    pub fn set_new_folder(&mut self, name: String, path: String, cx: &mut Context<Self>) {
        self.new_tile = Self::folder_tile(&path, cx);
        self.new_folder = Some((name, path));
        self.new_folder_there = false;
        self.new_repo = false;
        self.new_worktree = false;
        self.new_branches.clear();
        self.new_base = None;
        if self.new_kind != NewKind::Channel {
            self.new_kind = NewKind::Code;
        }
        self.probe_new_folder(cx);
        cx.notify();
        cx.refresh_windows();
    }

    /// A folder that is a git repository can start a thread in a fresh worktree; the probe (a `git` call that can
    /// stall on a network drive) and the project's remembered pick run off the window's thread.
    fn probe_new_folder(&mut self, cx: &mut Context<Self>) {
        let (Some(api), Some((_, path))) = (Self::api(cx), self.new_folder.as_ref()) else {
            return;
        };
        let probe = path.clone();
        let want = probe.clone();
        // GPUI's own background executor, not the tokio runtime: its wake comes back on the scheduler's thread, so
        // the test scheduler stays deterministic (a tokio worker waking the view fails every test that opens a folder).
        let task = cx.background_executor().spawn(async move {
                let repo = nova_data::sequence_core::worktree::is_repo(std::path::Path::new(&want));
                let saved = api
                    .store
                    .lock()
                    .ok()
                    .and_then(|s| s.kv(&start_worktree_key(&want)).ok().flatten())
                    .as_deref()
                    == Some("1");
                let computer = api
                    .store
                    .lock()
                    .ok()
                    .and_then(|s| s.kv(&start_computer_key(&want)).ok().flatten())
                    .and_then(|v| v.split_once('\t').map(|(k, n)| (k.to_string(), SharedString::from(n.to_string()))))
                    .filter(|(k, _)| !k.is_empty());
            // The branches a New worktree can start from (T3 Code's base-branch pick), current first.
            let branches = if repo { api.repo_branches(want.clone()).unwrap_or_default() } else { Vec::new() };
            (repo, saved, branches, computer)
        });
        cx.spawn(async move |this, cx| {
            let (repo, saved, branches, computer) = task.await;
            let _ = this.update(cx, |v, cx| {
                if v.new_folder.as_ref().is_some_and(|(_, p)| *p == probe) {
                    v.new_repo = repo;
                    v.new_worktree = repo && saved;
                    v.new_branches = branches;
                    v.new_base = None;
                    // The project's last computer, else this one (the new-thread plan); a linked one brings its folder.
                    match computer {
                        Some(c) => v.set_new_computer(Some(c), cx),
                        None => v.new_computer = None,
                    }
                    cx.refresh_windows();
                }
            });
        })
        .detach();
    }

    /// Local or a fresh worktree: kept on the view and remembered under the folder's path, so a new thread on the
    /// same project starts the way the last one did.
    pub fn set_new_worktree(&mut self, on: bool, cx: &mut Context<Self>) {
        self.new_worktree = on;
        if let (Some(api), Some((_, path))) = (Self::api(cx), self.new_folder.as_ref()) {
            if let Ok(s) = api.store.lock() {
                let _ = s.set_kv(&start_worktree_key(path), if on { "1" } else { "0" });
            }
        }
        cx.refresh_windows();
    }

    /// The computer the new thread is made on (`None`: this one): kept on the view and remembered under the folder's
    /// path, so the next thread on the project starts there too. A choice clears what the last send refused.
    pub fn set_new_computer(&mut self, to: Option<(String, SharedString)>, cx: &mut Context<Self>) {
        // A thread on a linked computer works in a folder of that computer's; a pick is remembered under this
        // computer's folders only.
        let on_theirs = self.new_folder_there;
        let off_another = on_theirs || self.new_computer.is_some();
        let saved = to.as_ref().map(|(k, n)| format!("{k}\t{n}")).unwrap_or_default();
        let remember = |path: &str, cx: &mut Context<Self>| {
            if let Some(api) = Self::api(cx) {
                let _ = api.store.lock().map(|s| s.set_kv(&start_computer_key(path), &saved));
            }
        };
        if let (false, Some((_, path))) = (on_theirs, self.new_folder.as_ref()) {
            remember(path, cx);
        }
        self.new_computer = to;
        self.new_error = None;
        match self.new_computer.as_ref().map(|(k, _)| device_folder(k, cx)) {
            Some(Some((name, path))) => self.use_device_folder(name, path, cx),
            // A linked computer that told no work folder: no folder of this computer's (or another's) either; the line
            // asks for a project, picked in that computer's sheet, and the thread stays the kind it was.
            Some(None) => {
                let kind = self.new_kind;
                self.clear_new_folder(cx);
                self.new_kind = kind;
            }
            // Back here off another computer (its folder, or none it told): this computer's first folder, as New
            // starts, with this pick.
            None if off_another => match Self::api(cx).and_then(|api| api.projects_list().ok()).and_then(|l| l.into_iter().next()) {
                Some(p) => {
                    remember(&p.path, cx);
                    self.set_new_folder(p.name, p.path, cx);
                }
                None => self.clear_new_folder(cx),
            },
            None => {}
        }
        cx.refresh_windows();
    }

    /// A linked computer's work folder for the new thread: its path there, never probed here, so no worktree
    /// or branch to pick.
    pub(super) fn use_device_folder(&mut self, name: String, path: String, cx: &mut Context<Self>) {
        self.new_tile = Self::folder_tile(&path, cx);
        self.new_folder = Some((name, path));
        self.new_folder_there = true;
        self.new_repo = false;
        self.new_worktree = false;
        self.new_branches.clear();
        self.new_base = None;
        if self.new_kind != NewKind::Channel {
            self.new_kind = NewKind::Code;
        }
        cx.refresh_windows();
    }

    /// The branch the New worktree starts from; `None` is the folder's current branch.
    pub fn set_new_base(&mut self, base: Option<String>, cx: &mut Context<Self>) {
        self.new_base = base;
        cx.refresh_windows();
    }

    /// A thread with no folder is a chat.
    pub fn clear_new_folder(&mut self, cx: &mut Context<Self>) {
        self.new_folder = None;
        self.new_folder_there = false;
        self.new_tile = None;
        self.new_repo = false;
        self.new_worktree = false;
        self.new_branches.clear();
        self.new_base = None;
        if self.new_kind == NewKind::Code {
            self.new_kind = NewKind::Chat;
        }
        cx.refresh_windows();
    }

    pub fn remove_pending(&mut self, i: usize, cx: &mut Context<Self>) {
        if i < self.pending.len() {
            self.pending.remove(i);
            cx.refresh_windows();
        }
    }
}

/// A sample thread's member cluster with `c` in it.
fn add_sample(m: &mut Members, c: &Candidate) {
    match &c.lead {
        Lead::Mark(mark) if c.member.kind == MemberKind::Agent => m.pilots.push(*mark),
        Lead::Avatar(i, fill) => m.people.push((i.clone(), *fill)),
        _ => m.agents.push(AgentChip { id: c.member.id.clone().into(), name: c.member.name.clone().into(), agent: c.member.agent.clone().unwrap_or_default().into(), model: "".into() }),
    }
    m.count += 1;
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_kit::theme::avatar;
    use crate::chat::data::{self, Kind};
    use gpui::TestAppContext;

    fn init(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
    }

    fn agent(id: &str, name: &str) -> Candidate {
        Candidate { member: ChatMember::agent(id, name, id, by_me()), lead: Lead::Icon("agent") }
    }

    /// With nobody else in the workspace, the Add menu offers Pilots and agents only, in a sample and on the person's data.
    #[gpui::test]
    fn the_add_menu_offers_pilots_and_agents_never_people(cx: &mut TestAppContext) {
        init(cx);
        let groups = |cx: &mut TestAppContext| cx.update(|cx| candidates(&[], cx).into_iter().map(|(g, l)| (g, l.iter().map(|c| c.member.kind).collect::<Vec<_>>())).collect::<Vec<_>>());
        let sample = groups(cx);
        // Contract change (the add pop-up reads cleanly): the second group says where its
        // agents are, "On this computer", not the bare word "Agents".
        assert_eq!(sample.iter().map(|(g, _)| *g).collect::<Vec<_>>(), ["Pilots", ON_THIS_COMPUTER], "{:?}", sample.iter().map(|(g, _)| g).collect::<Vec<_>>());
        assert!(sample.iter().all(|(_, kinds)| kinds.iter().all(|k| *k == MemberKind::Agent)));
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-add-menu"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t: nova_data::sequence_core::teammates::Teammate =
            nova_data::serde_json::from_value(nova_data::serde_json::json!({ "id": "wren", "name": "Wren", "agent": "codex" })).unwrap();
        api.store.lock().unwrap().put_teammate(&t).unwrap();
        let real = groups(cx);
        assert!(real.iter().all(|(g, _)| *g != "People"), "no people group when nobody else is in the workspace: {:?}", real.iter().map(|(g, _)| g).collect::<Vec<_>>());
        let pilots = cx.update(|cx| candidates(&[], cx)).into_iter().find(|(g, _)| *g == "Pilots").map(|(_, l)| l).unwrap_or_default();
        assert_eq!(pilots.iter().map(|c| c.member.id.as_str()).collect::<Vec<_>>(), ["mate:wren"]);
    }

    /// + Add offers the workspace's people and its Pilots. Someone already in the thread is left out.
    #[gpui::test]
    fn the_add_menu_offers_people_and_pilots(cx: &mut TestAppContext) {
        use nova_data::sequence_core::members::{Loopback, Role};
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-add-people"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mine = api.workspaces_create("Mine".into(), "me".into()).unwrap().id;
        {
            let s = api.store.lock().unwrap();
            let net = Loopback::default();
            let cy = s.workspace_invite(&net, &mine, "me", "cy", Role::Member).unwrap();
            s.accept_invite(&net, &cy.code, "cy", "Cy", &[]).unwrap();
            let t: nova_data::sequence_core::teammates::Teammate =
                nova_data::serde_json::from_value(nova_data::serde_json::json!({ "id": "wren", "name": "Wren", "agent": "codex" })).unwrap();
            s.put_teammate(&t).unwrap();
        }
        let groups = cx.update(|cx| candidates(&[], cx));
        let names: Vec<&str> = groups.iter().map(|(g, _)| *g).collect();
        assert!(names.contains(&"People") && names.contains(&"Pilots"), "people and pilots: {names:?}");
        let people = groups.iter().find(|(g, _)| *g == "People").map(|(_, l)| l).expect("People");
        let ids: Vec<&str> = people.iter().map(|c| c.member.id.as_str()).collect();
        assert!(ids.contains(&"cy") && people.iter().any(|c| c.member.kind == MemberKind::Person), "Cy is offered: {ids:?}");
        let held = cx.update(|cx| candidates(&["cy".into()], cx));
        let offered_cy = held.iter().filter(|(g, _)| *g == "People").flat_map(|(_, l)| l).any(|c| c.member.id == "cy");
        assert!(!offered_cy, "Cy is already in");
        assert!(held.iter().any(|(g, _)| *g == "Pilots"), "a Pilot is still offered");
    }

    /// On a stored thread, + Add invites a person and still adds a Pilot as a member.
    #[gpui::test]
    fn adding_a_person_invites_them_and_a_pilot_joins(cx: &mut TestAppContext) {
        use nova_data::sequence_core::chatinvites::InviteState;
        use nova_data::sequence_core::groupchat::chat_id_of;
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-add-invite"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let id = api.create_thread("Launch".into(), "claude".into(), None, None, None).unwrap();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(id)), cx));
        view.update(cx, |v, cx| {
            v.add_member(Candidate { member: ChatMember::person("priya", "Priya Shah"), lead: Lead::Avatar("PS".into(), avatar::PRIYA) }, cx);
            v.add_member(agent("codex", "Codex"), cx);
        });
        let s = api.store.lock().unwrap();
        let chat = chat_id_of(id);
        let invites = s.chat_invites(Some(&chat)).unwrap();
        assert_eq!(invites.len(), 1, "one invite: {invites:?}");
        assert_eq!((invites[0].member_id.as_str(), invites[0].state), ("priya", InviteState::Pending));
        let members: Vec<String> = s.chat_members(&chat).unwrap().into_iter().map(|m| m.id).collect();
        assert!(!members.iter().any(|m| m == "priya"), "invited, not a member yet: {members:?}");
        assert!(members.iter().any(|m| m == "codex"), "the Pilot joined: {members:?}");
    }

    /// A guest cannot invite, add a Pilot, or decide an approval. An unreadable role is refused too.
    #[gpui::test]
    fn a_guest_cannot_invite_approve_or_add(cx: &mut TestAppContext) {
        use nova_data::sequence_core::groupchat::chat_id_of;
        use nova_data::sequence_core::members::{Loopback, Role};
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-add-guest"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        {
            let s = api.store.lock().unwrap();
            let net = Loopback::default();
            s.ensure_owner("site", "ana", "Ana").unwrap();
            let inv = s.invite(&net, "site", "ana", "me", Role::Viewer).unwrap();
            s.accept_invite(&net, &inv.code, "me", "Me", &[]).unwrap();
        }
        let id = api.create_thread("Launch".into(), "claude".into(), None, Some("site".into()), None).unwrap();
        assert_eq!(api.store.lock().unwrap().role_in(Some("site"), "me").label(), "Guest");
        assert!(!may_owner_write(None), "no role: the approval and the write are refused");
        assert!(!may_owner_write(Some(Role::Viewer)), "a guest cannot approve or write");
        assert!(may_owner_write(Some(Role::Owner)) && may_owner_write(Some(Role::Member)));
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(id)), cx));
        view.update(cx, |v, cx| {
            v.add_member(Candidate { member: ChatMember::person("priya", "Priya Shah"), lead: Lead::Avatar("PS".into(), avatar::PRIYA) }, cx);
            v.add_member(agent("codex", "Codex"), cx);
        });
        let s = api.store.lock().unwrap();
        let chat = chat_id_of(id);
        assert!(s.chat_invites(Some(&chat)).unwrap().is_empty(), "a guest's invite is not written");
        let members: Vec<String> = s.chat_members(&chat).unwrap().into_iter().map(|m| m.id).collect();
        assert!(members.iter().all(|m| m != "priya" && m != "codex"), "a guest adds nobody: {members:?}");
    }

    /// Pilots can be added in threads and channels alike, from a pop-up that reads cleanly: the
    /// add menu offers only who is not in the thread yet, a Pilot's row says what it runs on, and the last row makes
    /// a new Pilot, so the menu is never empty.
    #[gpui::test]
    fn the_add_menu_leaves_out_who_is_in_says_what_a_pilot_runs_on_and_ends_with_new_pilot(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("site-launch"), cx));
        cx.run_until_parked();
        let have = view.read_with(cx, |v, cx| v.member_ids(cx));
        let here: Vec<String> = view.read_with(cx, |v, _| v.model.members.as_ref().expect("the channel has members").pilots.iter().map(|m| mate_member_id(&m.name().to_lowercase())).collect());
        assert!(!here.is_empty() && here.iter().all(|id| have.contains(id)), "the Pilots in the channel count as in it: {here:?} in {have:?}");
        let offered: Vec<String> = cx.update(|_, cx| candidates(&have, cx)).into_iter().flat_map(|(_, l)| l).map(|c| c.member.id).collect();
        assert!(here.iter().all(|id| !offered.contains(id)), "none of them is offered again: {offered:?}");
        assert!(offered.contains(&mate_member_id("reviewer")), "a Pilot that is not in it is offered: {offered:?}");
        // What a Pilot runs on, and nothing for a plain agent, which is its own name.
        assert_eq!(runs_on(&ChatMember::agent(&mate_member_id("scout"), "Scout", "claude", by_me())), Some("Claude"));
        assert_eq!(runs_on(&ChatMember::agent("codex", "Codex", "codex", by_me())), None);
        // With everyone in, the menu still opens on its one way out.
        let everyone: Vec<String> = cx.update(|_, cx| candidates(&[], cx)).into_iter().flat_map(|(_, l)| l).map(|c| c.member.id).collect();
        let menu = cx.update(|window, cx| open("test-add", Rect::new(40., 40., 28., 28.), Placement::new(nova_kit::overlays::Side::Bottom, nova_kit::overlays::Align::Start), &everyone, Rc::new(|_, _, _| {}), window, cx));
        cx.run_until_parked();
        assert!(cx.update(|_, cx| nova_kit::overlays::is_open("test-add", cx)), "the menu opens with everyone in");
        let rows: Vec<String> = menu.read_with(cx, |m, _| m.entries.iter().filter_map(|e| match e { MenuEntry::Item(it) => Some(it.id.to_string()), _ => None }).collect());
        assert_eq!(rows, ["add-new-pilot"], "its one row is New Pilot");
        assert_eq!(NEW_PILOT, "New Pilot");
    }

    /// A new thread starts with people: who was picked waits in its row (removable), and the first message makes the
    /// thread with them in its chat, the person first, with no joined lines and nothing run.
    #[gpui::test]
    fn a_new_thread_starts_with_the_people_and_agents_picked(cx: &mut TestAppContext) {
        init(cx);
        // The fake agent programs answer any turn that starts (a first send goes ahead once a program checks in, 312),
        // so "nothing runs" is something this test can see; `a_new_thread_with_only_an_agent_picked_runs_it` is the control.
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_added("chat-new-people"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        view.update(cx, |v, cx| {
            v.add_member(agent("codex", "Codex"), cx);
            v.add_member(Candidate { member: ChatMember::person("priya", "Priya Shah"), lead: Lead::Avatar("PS".into(), avatar::PRIYA) }, cx);
            v.add_member(agent("claude", "Claude Code"), cx);
            v.add_member(agent("codex", "Codex"), cx);
            v.remove_pending(2, cx);
            assert_eq!(v.member_ids(cx), ["codex", "priya"], "picked once each, Claude Code removed");
            assert!(v.model.items.is_empty());
        });
        cx.run_until_parked();
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("Kickoff: signup page", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        let id = view.read_with(cx, |v, cx| {
            assert!(v.turn.is_idle() && !v.composer.read(cx).running(), "nothing runs");
            // Codex, added by hand, asks for its model before its first turn: a turn for it would wait here.
            assert!(v.held.is_none(), "no turn waits on Codex's model");
            assert!(v.pending.is_empty());
            assert_eq!(v.model.members.as_ref().map(|m| m.agents.len()), Some(1), "Codex shows in the header by its logo");
            v.real_thread().unwrap()
        });
        let members: Vec<String> = super::super::real::chat_of(&api, id).into_iter().map(|m| m.id).collect();
        assert_eq!(members, ["me", "codex", "priya"]);
        let kinds: Vec<String> = api.thread_messages(id, None, None).unwrap().into_iter().map(|m| m.kind).collect();
        assert_eq!(kinds, ["text"], "founders start in the thread: no joined lines");
    }

    /// Control for the test above: on the same back end, a new thread with only Codex picked holds its first message for
    /// Codex's model, and Start runs it to Codex's own stored answer, so the person's presence is what keeps that one from
    /// running.
    #[gpui::test]
    fn a_new_thread_with_only_an_agent_picked_runs_it(cx: &mut TestAppContext) {
        init(cx);
        // The fake's reply arrives off the window's thread.
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_added("chat-new-agent-only"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        view.update(cx, |v, cx| v.add_member(agent("codex", "Codex"), cx));
        cx.run_until_parked();
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("Kickoff: signup page", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        let id = view.read_with(cx, |v, _| v.real_thread()).expect("the thread is made");
        // Codex was added by hand, so its first turn waits on its model card; Start runs it.
        let card = view.read_with(cx, |v, _| {
            assert!(v.held.is_some(), "the first message's turn waits on Codex's model: {:?}", v.model.items);
            v.model.items.iter().position(|i| matches!(i, data::Item::ModelPick(_))).expect("the model card shows")
        });
        view.update(cx, |v, cx| v.start_card(card, cx));
        // The fake answers on its own process: wait (at most 60 s, as `turn.rs`'s `wait`) until the turn is over.
        let rows = || api.thread_messages(id, None, None).unwrap();
        for _ in 0..600 {
            cx.run_until_parked();
            if rows().len() > 1 && view.read_with(cx, |v, cx| v.turn.is_idle() && !v.composer.read(cx).running()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        // The reply itself, not any second row (a failed start stores an `event` error row): fake-codex echoes the prompt
        // after its home, stored as the agent's text.
        let stored: Vec<(String, String, String)> = rows().into_iter().map(|m| (m.role, m.kind, m.body)).collect();
        let replied = stored.iter().any(|(role, kind, body)| {
            role == "agent" && kind == "text" && body.contains("codex_home=") && body.contains("got: ") && body.contains("Kickoff: signup page")
        });
        assert!(replied, "Codex ran the first message and its reply is stored: {stored:?}");
    }

    /// The first message of a new thread makes what was picked over the composer: `kind` with `folder`, with Priya in
    /// it so nothing runs. Returns the stored thread.
    fn made(cx: &mut TestAppContext, home: &str, kind: NewKind, folder: Option<&str>) -> Option<nova_data::sequence_core::store::Thread> {
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp(home), cx));
        cx.update(|cx| crate::chat::real::add_test_provider(cx));
        cx.update(|cx| {
            crate::pages::settings::clis::set(cx, vec![crate::pages::settings::clis::Cli {
                kind: "codex".into(), name: "Codex".into(), path: Some(std::path::PathBuf::from("/x/codex")),
                version: None, sign_in: crate::pages::settings::clis::SignIn::SignedOut,
                account: None, env: vec![], cwd: None, install: None,
            }]);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        view.update(cx, |v, cx| {
            v.add_member(Candidate { member: ChatMember::person("priya", "Priya Shah"), lead: Lead::Avatar("PS".into(), avatar::PRIYA) }, cx);
            v.set_new_kind(kind, cx);
            if let Some(f) = folder {
                v.set_new_folder("site".into(), f.into(), cx);
            }
        });
        cx.run_until_parked();
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("Signup page", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        let id = view.read_with(cx, |v, _| v.real_thread())?;
        api.list_threads().unwrap().into_iter().find(|t| t.id == id)
    }

    /// The kind picked over the composer is the thread the first message makes (BRAND 10): a chat is a plain thread,
    /// a channel is a lead that starts side threads, and code works in its folder.
    #[gpui::test]
    fn a_new_thread_is_made_as_the_kind_picked(cx: &mut TestAppContext) {
        let t = made(cx, "chat-new-kind-chat", NewKind::Chat, None).expect("a chat");
        assert_eq!((t.kind.as_str(), t.topic.as_str(), t.project.as_deref()), ("chat", "chat", None));
    }

    /// A window with the page and the overlay layer over it, as the app draws them.
    struct WithLayer(gpui::Entity<ThreadView>);
    impl gpui::Render for WithLayer {
        fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            use gpui::{ParentElement, Styled};
            gpui::div().size_full().child(self.0.clone()).child(nova_kit::overlays::layer(cx))
        }
    }

    /// A new channel asks its name first, as Discord and Slack do, instead of taking its first message for one:
    /// New > Chat channel asks the name, and Enter makes the empty channel under the typed name (a typed "#" not kept)
    /// and opens it. Its first message never renames it. Contract change (a pop-up reads cleaner than the inline row):
    /// it asks in a dialog, not a row where the box stood.
    #[gpui::test]
    fn a_new_channel_asks_its_name_and_create_opens_it_empty(cx: &mut TestAppContext) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-new-channel-name"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (root, cx) = cx.add_window_view(|_, cx| WithLayer(gpui::AppContext::new(cx, |cx| ThreadView::new(data::source(cx).thread("new"), cx))));
        let view = root.read_with(cx, |r, _| r.0.clone());
        cx.update(|w, cx| w.draw(cx).clear(cx));
        view.update_in(cx, |v, window, cx| v.ask_channel_name(window, cx));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert_eq!(cx.update(|_, cx| nova_kit::overlays::open_id(cx)).as_deref(), Some("new-channel"), "a dialog asks the name");
        let field = view.read_with(cx, |v, _| v.new_channel.clone()).expect("a channel asks its name first");
        assert!(view.read_with(cx, |v, cx| !v.channel_name_ready(cx)), "no name, nothing to make");
        field.update(cx, |f, cx| f.set_text("#  launch plan", cx));
        assert!(view.read_with(cx, |v, cx| v.channel_name_ready(cx)), "a name: Create is on");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let id = view.read_with(cx, |v, _| v.real_thread()).expect("Enter makes the channel");
        assert_eq!(cx.update(|_, cx| nova_kit::overlays::open_id(cx)), None, "and closes the dialog");
        let t = api.list_threads().unwrap().into_iter().find(|t| t.id == id).expect("stored");
        assert_eq!((t.kind.as_str(), t.title.as_str()), ("project", "launch plan"), "a channel under the typed name");
        assert!(api.store.lock().unwrap().transcript(id, 10).unwrap().is_empty(), "it opens empty");
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("Can you check the signup flow?", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        assert!(view.read_with(cx, |v, _| v.name_after.is_none()), "its first message does not rename it");
        let title = api.list_threads().unwrap().into_iter().find(|t| t.id == id).map(|t| t.title);
        assert_eq!(title.as_deref(), Some("launch plan"));
    }

    #[gpui::test]
    fn a_new_channel_is_a_lead_that_starts_side_threads(cx: &mut TestAppContext) {
        let t = made(cx, "chat-new-kind-channel", NewKind::Channel, None).expect("a channel");
        assert_eq!(t.kind, "project");
    }

    #[gpui::test]
    fn a_new_coding_thread_works_in_its_folder(cx: &mut TestAppContext) {
        let t = made(cx, "chat-new-kind-code", NewKind::Code, Some("/x/site")).expect("a coding thread");
        assert_eq!((t.kind.as_str(), t.topic.as_str(), t.project.as_deref()), ("chat", "code", Some("/x/site")));
    }

    /// Plan section 14, P4 (the icon comes with a colour as well, as T3 Code does): on the
    /// New page the folder menu lists each project with its tile (a picked look as picked), and the chosen folder's
    /// line wears that tile where the folder glyph stood; with no folder, the glyph.
    #[gpui::test]
    fn the_folder_menu_wears_each_projects_tile_and_the_line_its_open_folder(cx: &mut TestAppContext) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-new-folder-tile"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let home = std::env::temp_dir().join(format!("new-folder-tile-test-{}", std::process::id()));
        let site = home.join("website");
        std::fs::create_dir_all(&site).unwrap();
        let path = site.to_string_lossy().into_owned();
        nova_data::seq_shell::rt::block_on(api.project_add("website".into(), "website".into(), path.clone())).unwrap();
        api.project_set_look("website".into(), Some("globe".into()), Some("navy".into())).unwrap();
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let view = cx.update(|_, cx| super::super::thread("new", cx));
        assert!(cx.debug_bounds("strip-folder-tile").is_none() && cx.debug_bounds("strip-folder-icon").is_some(), "no folder: the open folder glyph");
        let line = cx.debug_bounds("strip-folder").expect("the folder line");
        cx.simulate_click(line.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        // The menu at rest, so its rows are where a press lands.
        cx.update(|_, cx| nova_kit::overlays::settle(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let row = cx.debug_bounds("new-folder-menu-folder-0").expect("the project is listed");
        let tile = cx.debug_bounds("menu-tile").expect("with its tile");
        assert!(tile.left() >= row.left() && tile.right() <= row.right() && tile.top() >= row.top() && tile.bottom() <= row.bottom(), "the tile leads its row: {tile:?} in {row:?}");
        cx.simulate_click(row.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let (folder, worn) = view.read_with(cx, |v, _| (v.new_folder.clone(), v.new_tile.clone()));
        assert_eq!(folder.map(|f| f.1), Some(path.clone()), "the pick chose the folder");
        let worn = worn.expect("the chosen folder's tile");
        let navy = gpui::rgb(nova_data::sequence_core::project_look::color_hex("navy").unwrap()).into();
        assert_eq!((worn.glyph, worn.fill), (Some("globe"), navy), "its picked look");
        // One strip: the line under the box never wears a project tile, only the quiet open folder.
        assert!(cx.debug_bounds("strip-folder-tile").is_none() && cx.debug_bounds("strip-folder-icon").is_some(), "the line keeps its open folder");
        view.update(cx, |v, cx| v.clear_new_folder(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("strip-folder-tile").is_none() && cx.debug_bounds("strip-folder-icon").is_some(), "no folder again: the open folder glyph");
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Plan section 16, Q2: the New page's folder menu ends in Clone a repository and New project. New project makes
    /// the folder beside the newest project (git, a README, a first commit), keeps it as a project in the workspace the
    /// person is in, and chooses it for the new thread.
    #[gpui::test]
    fn new_project_in_the_folder_menu_makes_the_folder_keeps_it_and_chooses_it(cx: &mut TestAppContext) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-new-folder-create"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let home = std::env::temp_dir().join(format!("new-folder-create-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let site = home.join("website");
        std::fs::create_dir_all(&site).unwrap();
        nova_data::seq_shell::rt::block_on(api.project_add("website".into(), "website".into(), site.to_string_lossy().into_owned())).unwrap();
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let view = cx.update(|_, cx| super::super::thread("new", cx));
        let settle = |cx: &mut gpui::VisualTestContext| {
            cx.update(|_, cx| nova_kit::overlays::settle(cx));
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        let line = cx.debug_bounds("strip-folder").expect("the folder line");
        cx.simulate_click(line.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        settle(cx);
        let other = cx.debug_bounds("new-folder-menu-folder-other").expect("Choose folder");
        let clone = cx.debug_bounds("new-folder-menu-folder-clone").expect("Clone a repository is offered");
        let create = cx.debug_bounds("new-folder-menu-folder-create").expect("New project is offered");
        assert!(other.bottom() <= clone.top() && clone.bottom() <= create.top(), "after Choose folder: {other:?} {clone:?} {create:?}");
        cx.simulate_click(create.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        settle(cx);
        assert!(cx.debug_bounds("project-new").is_some(), "New project opens its card");
        cx.simulate_input("Field notes");
        cx.simulate_keystrokes("enter");
        let made = home.join("Field notes").to_string_lossy().into_owned();
        for _ in 0..500 {
            cx.run_until_parked();
            if view.read_with(cx, |v, _| v.new_folder.is_some()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(view.read_with(cx, |v, _| v.new_folder.clone()), Some(("Field notes".into(), made.clone())), "the new folder is chosen");
        assert!(home.join("Field notes/README.md").is_file(), "made beside the newest project, with its README");
        assert!(api.projects_list().unwrap().iter().any(|p| p.path == made), "kept as a project");
        assert!(cx.debug_bounds("project-new").is_none(), "the card closed");
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Code with no folder makes nothing: the send says to choose one and the words stay in the composer.
    #[gpui::test]
    fn a_new_coding_thread_without_a_folder_is_not_made(cx: &mut TestAppContext) {
        assert!(made(cx, "chat-new-kind-nofolder", NewKind::Code, None).is_none());
    }

    /// Back on this computer from a linked computer that told no work folder, New takes this computer's first project
    /// again, as it starts: never a coding thread with no folder.
    #[gpui::test]
    fn back_here_from_a_computer_with_no_work_folder_takes_this_computers_first_project(cx: &mut TestAppContext) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-new-back-here"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let dir = nova_data::testing::TestDir::new("new-back-here-test");
        let site = dir.path().join("website");
        std::fs::create_dir_all(&site).unwrap();
        let site = site.to_string_lossy().into_owned();
        nova_data::seq_shell::rt::block_on(api.project_add("website".into(), "website".into(), site.clone())).unwrap();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        view.update(cx, |v, cx| {
            v.set_new_kind(NewKind::Code, cx);
            v.set_new_folder("website".into(), site.clone(), cx);
        });
        cx.run_until_parked();
        view.update(cx, |v, cx| v.set_new_computer(Some(("studio".into(), "Studio".into())), cx));
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| v.new_folder.clone()), None, "Studio told no work folder");
        view.update(cx, |v, cx| v.set_new_computer(None, cx));
        cx.run_until_parked();
        let back = view.read_with(cx, |v, _| (v.new_folder.clone(), v.new_kind));
        assert_eq!(back, (Some(("website".into(), site)), NewKind::Code));
    }

    /// A create the app refuses (New worktree on a folder that is not a git repository, say if it stopped being one
    /// after it was picked; a computer with no Pilot here) says why under New's line, makes nothing, and keeps the words.
    #[gpui::test]
    fn a_refused_create_says_why_and_keeps_the_words(cx: &mut TestAppContext) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-new-refused"), cx));
        cx.update(|cx| crate::chat::real::add_test_provider(cx));
        cx.update(|cx| {
            crate::pages::settings::clis::set(cx, vec![crate::pages::settings::clis::Cli {
                kind: "codex".into(), name: "Codex".into(), path: Some(std::path::PathBuf::from("/x/codex")),
                version: None, sign_in: crate::pages::settings::clis::SignIn::SignedOut,
                account: None, env: vec![], cwd: None, install: None,
            }]);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let plain = std::env::temp_dir().join(format!("chat-new-refused-{}", std::process::id()));
        std::fs::create_dir_all(&plain).unwrap();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        view.update(cx, |v, cx| {
            v.set_new_kind(NewKind::Code, cx);
            v.set_new_folder("plain".into(), plain.to_string_lossy().into_owned(), cx);
        });
        cx.run_until_parked();
        view.update(cx, |v, cx| v.set_new_worktree(true, cx));
        let before = api.list_threads().unwrap().len();
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("Signup page", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        assert_eq!(api.list_threads().unwrap().len(), before, "nothing was made");
        assert!(view.read_with(cx, |v, _| v.real_thread()).is_none());
        // Contract change (the new-thread plan): the refusal reads under New's line, not in a toast.
        let said = |cx: &mut gpui::VisualTestContext| view.read_with(cx, |v, _| v.new_error.clone()).unwrap_or_default();
        assert!(said(cx).contains("git repository"), "the refusal is shown: {}", said(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("new-error").is_some(), "under the line");
        assert_eq!(composer.read_with(cx, |c, cx| c.text(cx)), "Signup page", "the words stay");

        // Made on the computer picked on New: one with no Pilot here is refused by the core, the same way.
        // A folder there, as its sheet picks one: a computer that told no work folder takes none of this computer's.
        view.update(cx, |v, cx| {
            v.set_new_worktree(false, cx);
            v.set_new_computer(Some(("ab".repeat(32), "Studio".into())), cx);
            v.use_device_folder("site".into(), "/srv/site".into(), cx);
        });
        assert!(said(cx).is_empty(), "a new choice clears the last refusal");
        composer.update(cx, |c, cx| c.send(cx));
        cx.run_until_parked();
        assert_eq!(api.list_threads().unwrap().len(), before, "nothing was made on an unknown computer");
        assert!(said(cx).contains("pair it again"), "the core's words: {}", said(cx));
        let _ = std::fs::remove_dir_all(&plain);
    }

    /// A server linked over SSH is no computer the env channel answers: New keeps its one work folder for it instead of
    /// browsing; the person's own computers, and a key not listed, browse.
    #[test]
    fn a_server_linked_over_ssh_keeps_its_work_folder() {
        let row = |key: &str, remote: bool| nova_data::seq_shell::peers::devices::DeviceRow {
            key: key.into(),
            name: key.into(),
            this: false,
            online: true,
            seen_at: None,
            path: None,
            memory: None,
            synced_at: None,
            folder: Some("/srv/work".into()),
            pair_number: None,
            agents: vec![],
            remote,
            account: false,
            form: None,
        };
        let rows = [row("server", true), row("studio", false)];
        assert!(!browses(&rows, "server"), "the server keeps its work folder");
        assert!(browses(&rows, "studio") && browses(&rows, "elsewhere"));
    }

    /// New on another computer, end to end on the in-memory network: with Studio picked, the folder line asks Studio
    /// over the env channel and lists its work folder and its project, nothing of this Mac's; browsing goes through
    /// Studio's own folders; the folder used there is the new thread's, and the thread is made pinned to Studio with
    /// that folder for its runs there. Back on this computer, this computer's folder again.
    #[gpui::test]
    fn the_folder_sheet_on_a_linked_computer_asks_it_and_the_thread_is_made_there(cx: &mut TestAppContext) {
        use nova_data::seq_shell::peers::machine::{Machine, NetFactory, REDEEM_RETRY_MS};
        use nova_data::seq_shell::peers::net::{MemNetwork, Net};
        use nova_data::seq_shell::peers::store::PeerDb;
        use nova_data::seq_shell::peers::testing::MemVault;
        init(cx);
        cx.executor().allow_parking();
        let net = MemNetwork::new();
        let booted = nova_data::testing::boot_temp_with("chat-new-folder-remote", nova_data::testing::mem_peers(&net, Default::default(), Default::default()));
        cx.update(|cx| nova_data::install(booted, cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let app = cx.update(|cx| nova_data::accept_peers(cx)).expect("the node starts");
        let dir = nova_data::testing::TestDir::new("new-folder-remote-test");
        let root = dir.path().to_path_buf();
        let studio_home = root.join("studio-home");
        let (site, work, theirs_app) = (root.join("website"), studio_home.join("studio-work"), studio_home.join("app"));
        for d in [&site, &work, &theirs_app] {
            std::fs::create_dir_all(d).unwrap();
        }
        let site = site.to_string_lossy().into_owned();
        nova_data::seq_shell::rt::block_on(api.project_add("website".into(), "website".into(), site.clone())).unwrap();

        // Studio: a linked computer with its own work folder, on the in-memory network.
        let mut clock = nova_data::now_ms();
        let joins = net.clone();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(joins.join(id.key())) as Box<dyn Net>));
        let mut studio = Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), "Ana", f, clock).unwrap();
        studio.acknowledge(clock).unwrap();
        studio.set_runner(true);
        studio.set_device_name("Studio");
        studio.choose_device_folder(work.clone(), clock).unwrap();
        let theirs = studio.device_list().devices[0].folder.clone().expect("Studio's work folder");
        let link = studio.device_code(clock).unwrap().link;
        let now = clock;
        let r = app.with(|m| m.redeem_blocking(&link, true, now, || studio.pump(now).unwrap())).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        let hk = studio.key().to_hex();
        let told = |api: &nova_data::Api| api.devices_list().is_ok_and(|l| l.devices.iter().any(|d| d.key == hk && d.folder.as_deref() == Some(theirs.as_str())));
        for _ in 0..1500 {
            if told(&api) {
                break;
            }
            clock += 20;
            studio.pump(clock).unwrap();
            for j in studio.pending_joins() {
                studio.approve_join_as(j["request"].as_str().unwrap(), true, None, clock).unwrap();
                // This computer asks again a retry later and hears the yes.
                clock += REDEEM_RETRY_MS;
            }
            studio.take_events();
            let now = clock;
            let _ = app.with(|m| {
                for c in m.device_list().confirm {
                    m.confirm_pairing(&c.request, true, now)?;
                }
                Ok(())
            });
            let _ = app.with(|m| m.pump(now));
        }
        assert!(told(&api), "Studio told this computer its work folder: {:?}", api.devices_list().map(|l| l.devices));
        // Studio answers its person's other computers about its folders: its home and its project there.
        let studio = std::sync::Arc::new(nova_data::seq_shell::peers::commands::PeersApp::on(studio));
        let studio_db = nova_data::sequence_core::Store::memory_db().unwrap();
        assert!(studio_db.add_project("app", "app", &theirs_app.to_string_lossy()).unwrap());
        // The lock type is the one `env::spawn` takes (seq-shell's store lock).
        let studio_store = std::sync::Arc::new(studio_db.into());
        let home = studio_home.clone();
        let roots: nova_data::seq_shell::peers::env::RootsOf = Box::new(move |s: &nova_data::sequence_core::Store| {
            let projects: Vec<std::path::PathBuf> = s.projects().unwrap_or_default().into_iter().map(|p| p.path.into()).collect();
            nova_data::sequence_core::envapi::Roots::new(Some(&home), &projects, &[])
        });
        nova_data::seq_shell::peers::env::spawn(studio_store, studio.clone(), roots).expect("Studio's node runs");

        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let view = cx.update(|_, cx| super::super::thread("new", cx));
        view.update(cx, |v, cx| v.set_new_folder("website".into(), site.clone(), cx));
        cx.run_until_parked();
        view.update(cx, |v, cx| v.set_new_computer(Some((hk.clone(), "Studio".into())), cx));
        cx.run_until_parked();
        let folder = |cx: &mut gpui::VisualTestContext| view.read_with(cx, |v, _| v.new_folder.clone());
        assert_eq!(folder(cx), Some(("studio-work".into(), theirs.clone())), "the thread names Studio's own folder");

        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|_, cx| nova_kit::overlays::settle(cx));
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        // Studio answers on its own thread: draw until the answer is on screen.
        let answered = |sel: &'static str, cx: &mut gpui::VisualTestContext| {
            for _ in 0..500 {
                draw(cx);
                if cx.debug_bounds(sel).is_some() {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            false
        };
        let click = |sel: &'static str, cx: &mut gpui::VisualTestContext| {
            let at = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
            cx.simulate_click(at.center(), gpui::Modifiers::none());
            draw(cx);
        };
        click("strip-folder", cx);
        assert!(answered("remote-folders-row-1", cx), "Studio answered with its work folder and its project");
        assert!(cx.debug_bounds("remote-folders-row-2").is_none(), "nothing of this Mac's: Studio's two folders only");
        click("remote-folders-browse", cx);
        assert!(answered("remote-folders-row-0", cx), "Studio's home");
        click("remote-folders-row-0", cx);
        assert!(answered("remote-folders-use", cx), "inside Studio's home");
        click("remote-folders-row-0", cx);
        assert!(answered("remote-folders-use", cx), "inside its app folder");
        click("remote-folders-use", cx);
        // The computer that answers lists its folders without the verbatim prefix Windows' canonicalize adds (envapi `plain`).
        let app_there = nova_data::seq_clis::strip_verbatim(&std::fs::canonicalize(&theirs_app).unwrap()).to_string_lossy().into_owned();
        assert_eq!(folder(cx), Some(("app".into(), app_there.clone())), "the folder used on Studio");

        // What New makes on the first message (turn.rs: `create_thread_on` with New's folder and computer).
        nova_data::seq_shell::peers::commands::device_teammate(&api.store.lock().unwrap(), &hk, "Studio").unwrap();
        let (path, key) = view.read_with(cx, |v, _| (v.new_folder.clone().map(|f| f.1), v.new_computer.clone().map(|c| c.0)));
        let id = api.create_thread_on("Fix the app".into(), "claude".into(), Some("chat".into()), path, None, key).unwrap();
        let placed = api.store.lock().unwrap().kv(&format!("run_on_folder:{id}")).unwrap();
        assert_eq!(placed, Some(format!("{hk}\t{app_there}")), "its runs on Studio work in the folder picked there");

        view.update(cx, |v, cx| v.set_new_computer(None, cx));
        cx.run_until_parked();
        assert_eq!(folder(cx), Some(("website".into(), site.clone())), "back on this computer, its folder");
        app.shutdown();
    }

    /// The new-thread plan: the computer picked on New is the project's from then on. A New page opened again on the
    /// same folder starts on that computer; another folder starts on this one.
    #[gpui::test]
    fn a_projects_computer_survives_reopening_new(cx: &mut TestAppContext) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-new-computer"), cx));
        let root = std::env::temp_dir().join(format!("new-computer-test-{}", std::process::id()));
        let (site, other) = (root.join("site"), root.join("other"));
        std::fs::create_dir_all(&site).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let (site, other) = (site.to_string_lossy().into_owned(), other.to_string_lossy().into_owned());
        // A stale pick planted before the folder's probe runs shows its answer arrived, "this computer" included.
        let open = |path: &str, cx: &mut TestAppContext| {
            let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
            view.update(cx, |v, cx| {
                v.set_new_folder("f".into(), path.to_string(), cx);
                v.new_computer = Some(("cd".repeat(32), "Stale".into()));
            });
            cx.run_until_parked();
            view.read_with(cx, |v, _| v.new_computer.clone())
        };
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        view.update(vcx, |v, cx| {
            v.set_new_folder("site".into(), site.clone(), cx);
            v.set_new_computer(Some(("ab".repeat(32), "Studio".into())), cx);
        });
        assert_eq!(open(&site, cx), Some(("ab".repeat(32), "Studio".into())), "the project's computer on reopening");
        assert_eq!(open(&other, cx), None, "another project starts on this computer");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Round 3 (T3 Code's base-branch pick): a New worktree on a repository with more than one branch shows the branch it
    /// starts from, the current one until another is picked, and a picked branch reaches the thread before its first turn.
    #[gpui::test]
    fn a_new_worktree_starts_from_the_branch_the_person_picks(cx: &mut TestAppContext) {
        fn git(dir: &std::path::Path, args: &[&str]) {
            let mut c = std::process::Command::new("git");
            for k in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
                c.env_remove(k);
            }
            c.arg("-C")
                .arg(dir)
                .args(["-c", "user.name=Tester", "-c", "user.email=tester@example.invalid", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"]);
            assert!(c.args(args).status().unwrap().success(), "git {args:?}");
        }
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-worktree-base"), cx));
        cx.update(|cx| crate::chat::real::add_test_provider(cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let repo = std::env::temp_dir().join(format!("chat-worktree-base-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(repo.join("README.md"), "# Site\n").unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["add", "README.md"]);
        git(&repo, &["commit", "-q", "-m", "base"]);
        git(&repo, &["branch", "feature"]);
        let path = repo.to_string_lossy().into_owned();

        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        view.update(cx, |v, cx| v.set_new_folder("site".into(), path.clone(), cx));
        for _ in 0..200 {
            cx.run_until_parked();
            if view.read_with(cx, |v, _| !v.new_branches.is_empty()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert_eq!(view.read_with(cx, |v, _| v.new_branches.clone()), ["main", "feature"], "the current branch first");
        cx.update(|w, cx| w.draw(cx).clear(cx));
        // Working in the folder here, the workspace item names this computer; no separate computer item.
        assert!(cx.debug_bounds("strip-workspace").is_some() && cx.debug_bounds("strip-computer").is_none(), "this computer is named once, by the workspace");
        // Contract change (the new-thread plan): Local names the folder's branch on the line, with nothing to pick.
        assert!(cx.debug_bounds("strip-branch").is_some() && cx.debug_bounds("strip-branch-chevron").is_none(), "Local works in the folder: its branch, no base to pick");

        view.update(cx, |v, cx| v.set_new_worktree(true, cx));
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("strip-branch-chevron").is_some(), "New worktree picks the branch it starts from");

        view.update(cx, |v, cx| v.set_new_base(Some("feature".into()), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("start from feature", cx);
            c.send(cx);
        });
        let id = view.read_with(cx, |v, _| v.real_thread()).expect("the send made the thread");
        assert_eq!(
            api.store.lock().unwrap().kv(&format!("worktree_base.{id}")).unwrap().as_deref(),
            Some("feature"),
            "the picked branch reached the thread before its first turn"
        );
        let _ = std::fs::remove_dir_all(&repo);
    }

    /// The start line's Local / New worktree choice shows only when the picked folder is a git repository, is
    /// remembered under the folder, and reaches the create call: a New worktree send records the thread's worktree
    /// (seq-shell's `a_new_worktree_thread_...` proves the first turn then runs in it); Local records none.
    #[gpui::test]
    fn the_worktree_choice_shows_only_for_a_repository_and_reaches_the_create_call(cx: &mut TestAppContext) {
        fn git(dir: &std::path::Path, args: &[&str]) {
            let mut c = std::process::Command::new("git");
            for k in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
                c.env_remove(k);
            }
            c.arg("-C")
                .arg(dir)
                .args(["-c", "user.name=Tester", "-c", "user.email=tester@example.invalid", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"]);
            assert!(c.args(args).status().unwrap().success(), "git {args:?}");
        }
        init(cx);
        // The folder's repository probe answers off the window's thread.
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-worktree-start"), cx));
        cx.update(|cx| crate::chat::real::add_test_provider(cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let root = std::env::temp_dir().join(format!("chat-worktree-start-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("repo");
        let plain = root.join("plain");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(repo.join("README.md"), "# Site\n").unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["add", "README.md"]);
        git(&repo, &["commit", "-q", "-m", "base"]);
        let repo_path = repo.to_string_lossy().into_owned();
        let plain_path = plain.to_string_lossy().into_owned();

        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        // The probe runs `git` on GPUI's background executor, which the test scheduler runs to its end: parking is the
        // whole wait, with no real time in it.
        // A plain folder is no repository: nothing to choose, and a send records no worktree. A stale yes planted
        // before the probe runs shows its answer arrived, and was no.
        view.update(cx, |v, cx| {
            v.set_new_folder("plain".into(), plain_path.clone(), cx);
            v.new_repo = true;
        });
        cx.run_until_parked();
        assert!(!view.read_with(cx, |v, _| v.new_repo), "the probe answered: no repository");
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("strip-workspace").is_none(), "a plain folder shows no Local / New worktree");

        // A repository folder offers it, Local picked by default.
        view.update(cx, |v, cx| v.set_new_folder("site".into(), repo_path.clone(), cx));
        cx.run_until_parked();
        assert!(view.read_with(cx, |v, _| v.new_repo), "the repository probe answered");
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("strip-workspace").is_some(), "a repository shows Local / New worktree");
        assert!(!view.read_with(cx, |v, _| v.new_worktree), "Local is the default");

        // Picking New worktree reaches the create call: the thread's worktree is recorded from the folder.
        // One plain item and a two-row menu (Fable decision, Nov 23), not a filled segment.
        let item = cx.debug_bounds("strip-workspace").unwrap();
        cx.simulate_click(item.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(cx.update(|_, cx| nova_kit::overlays::is_open("new-workspace-menu", cx)), "the item opens its two-row menu");
        // The menu's New worktree row (this bare window draws no overlay layer to press it in).
        cx.update(nova_kit::overlays::close_all);
        view.update(cx, |v, cx| v.set_new_worktree(true, cx));
        assert!(view.read_with(cx, |v, _| v.new_worktree), "New worktree is picked");
        assert_eq!(
            api.store
                .lock()
                .unwrap()
                .kv(&start_worktree_key(&repo_path))
                .unwrap()
                .as_deref(),
            Some("1"),
            "and is remembered under the folder"
        );
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("save notes", cx);
            c.send(cx);
        });
        let id = view.read_with(cx, |v, _| v.real_thread()).expect("the send made the thread");
        let (_, made_from) = api
            .store
            .lock()
            .unwrap()
            .thread_worktree(id)
            .unwrap()
            .expect("a New worktree thread records its worktree");
        assert_eq!(made_from, repo_path, "the picked choice reached the create call");

        // A fresh new thread on the same folder starts the remembered way; Local records no worktree.
        cx.run_until_parked();
        let next = cx.update(|_, cx| crate::chat::thread("new", cx));
        next.update(cx, |v, cx| v.set_new_folder("site".into(), repo_path.clone(), cx));
        cx.run_until_parked();
        assert!(next.read_with(cx, |v, _| v.new_repo && v.new_worktree), "the remembered pick is New worktree");
        next.update(cx, |v, cx| {
            v.set_new_worktree(false, cx);
            let api = ThreadView::api(cx).unwrap();
            let _ = v.create_thread(&api, "notes in the folder", cx);
        });
        let id = next.read_with(cx, |v, _| v.real_thread()).expect("the send made the thread");
        assert!(
            api.store.lock().unwrap().thread_worktree(id).unwrap().is_none(),
            "a Local thread records no worktree"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The "+" on a thread from before chats: the thread becomes a chat of the person and the agent it ran on. The added
    /// agent shows in the header, its join is stored once, and no joined row lands between posts.
    /// Nothing runs, and the composer loses its model chip.
    #[gpui::test]
    fn adding_an_agent_to_a_thread_shows_it_in_the_header_not_as_a_row(cx: &mut TestAppContext) {
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-add"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let id = api.create_thread("Parser".into(), "claude".into(), None, None, None).unwrap();
        api.store.lock().unwrap().add_message(id, "assistant", "text", "Fixed the parser.").unwrap();
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        // The agent it ran on is a chip in the header with its model; its model also reads in the chat box (a thread
        // always shows its model).
        view.read_with(cx, |v, cx| {
            assert!(!v.composer.read(cx).config.model.is_empty(), "the thread's model in its chat box");
            let chips: Vec<(String, String)> = v.model.members.as_ref().map(|m| m.agents.iter().map(|a| (a.agent.to_string(), a.model.to_string())).collect()).unwrap_or_default();
            assert!(matches!(chips.as_slice(), [(agent, model)] if agent == "claude" && !model.is_empty()), "the agent it ran on is its header chip: {chips:?}");
        });
        let before = view.read_with(cx, |v, _| v.model.items.clone());
        view.update(cx, |v, cx| v.add_member(agent("codex", "Codex"), cx));
        view.read_with(cx, |v, cx| {
            assert_eq!(v.model.items, before, "no row between posts");
            assert!(v.model.members.as_ref().is_some_and(|m| m.agents.iter().any(|a| a.agent.as_ref() == "codex")), "Codex is in the header");
            assert!(v.composer.read(cx).config.model.is_empty(), "two agents: each model on its own header chip, none in the box");
            assert!(v.turn.is_idle());
            assert_eq!(v.model.kind, Kind::Channel);
        });
        let members: Vec<String> = super::super::real::chat_of(&api, id).into_iter().map(|m| m.id).collect();
        assert_eq!(members, ["me", "claude", "codex"], "the agent it ran on stays, to call on by name");
        view.update(cx, |v, cx| v.add_member(agent("codex", "Codex"), cx));
        let joins = api.thread_messages(id, None, None).unwrap().into_iter().filter(|m| m.kind == "joined").count();
        assert_eq!(joins, 1, "its join is stored once");
        let again = cx.update(|_, cx| data::source(cx).thread(&key));
        assert_eq!(again.items, before, "the thread reads back with no joined row: {:?}", again.items);
    }

    /// New never sticks on "Add an agent to choose its model": New starts on a model, shown as words in
    /// the chat box, and the one picked there is the next New's (T3 Code's sticky composer model).
    #[gpui::test]
    fn new_starts_on_a_model_shown_in_the_box_and_keeps_the_pick(cx: &mut TestAppContext) {
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-new-model-sticky"), cx));
        let reg = crate::pages::foundations::model_menu::list_models();
        let first = reg.providers.iter().find_map(|p| p.models.first().map(|m| (p.id.clone(), m.id.clone()))).expect("a connected model");
        // New starts on a provider the person added, so this person has added the two the test picks.
        let last = reg.providers.iter().rev().find_map(|p| p.models.last().map(|_| p.id.clone())).unwrap();
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        for p in api.accounts_list().unwrap() {
            for a in p.accounts {
                api.accounts_remove(&a.id).unwrap();
            }
        }
        for provider in [&first.0, &last] {
            api.accounts_add(provider, "Work", nova_data::seq_shell::accounts::NewAccount::CliSignIn).unwrap();
        }
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        let (words, shown, real) = view.read_with(cx, |v, cx| {
            let c = v.composer.read(cx);
            (c.model_words, c.config.model.to_string(), v.model.real.clone().unwrap())
        });
        assert!(words && !shown.is_empty(), "the model reads inside the box: {shown:?}");
        assert_eq!((real.agent.as_str(), real.model.as_deref()), (first.0.as_str(), Some(first.1.as_str())), "the first connected model");
        // Another provider's model picked in the box: the next New starts on it.
        let (agent, model) = reg.providers.iter().rev().find_map(|p| p.models.last().map(|m| (p.id.clone(), m.id.clone()))).unwrap();
        assert_ne!((agent.as_str(), model.as_str()), (first.0.as_str(), first.1.as_str()), "the pick differs from the default");
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| c.set_model_ids("Picked".into(), "", 0, Some((agent.clone(), model.clone())), cx));
        cx.run_until_parked();
        let again = cx.update(|_, cx| data::source(cx).thread("new"));
        let r = again.real.unwrap();
        assert_eq!((r.agent.as_str(), r.model.as_deref()), (agent.as_str(), Some(model.as_str())), "the pick is sticky");
        assert!(!again.model.is_empty(), "and shown");
    }

    /// The first message makes the thread with the box's model as its agent, kept as that agent's model in the chat;
    /// a channel starts with its people only.
    #[gpui::test]
    fn the_first_message_brings_the_box_model_in_as_the_agent(cx: &mut TestAppContext) {
        let t = made(cx, "chat-new-model-agent", NewKind::Chat, None).expect("a chat");
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let s = api.store.lock().unwrap();
        let chat = crate::chat::real::chat_id(t.id);
        let members = s.chat_members(&chat).unwrap();
        let agent = members.iter().find(|m| m.kind == MemberKind::Agent).expect("the box's model joined as an agent");
        let m = s.member_model(&chat, &agent.id).expect("on the box's model");
        assert!(!m.model.is_empty());
        assert!(members.iter().any(|m| m.id == "priya"), "with the people added by hand");
    }

    #[gpui::test]
    fn a_new_channel_starts_with_no_agent(cx: &mut TestAppContext) {
        let t = made(cx, "chat-new-model-channel", NewKind::Channel, None).expect("a channel");
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let members = api.chat_members(crate::chat::real::chat_id(t.id)).unwrap();
        assert!(!members.iter().any(|m| m.kind == MemberKind::Agent), "people only: {members:?}");
    }

    /// /model in a thread with no agent brings one in on the named model (it used to say "Add an agent").
    #[gpui::test]
    fn model_command_with_no_agent_brings_one_in(cx: &mut TestAppContext) {
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-new-model-command"), cx));
        cx.update(|cx| {
            crate::pages::settings::clis::set(cx, vec![crate::pages::settings::clis::Cli {
                kind: "codex".into(), name: "Codex".into(), path: Some(std::path::PathBuf::from("/x/codex")),
                version: None, sign_in: crate::pages::settings::clis::SignIn::SignedOut,
                account: None, env: vec![], cwd: None, install: None,
            }]);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        view.update(cx, |v, cx| {
            v.add_member(Candidate { member: ChatMember::person("priya", "Priya Shah"), lead: Lead::Avatar("PS".into(), avatar::PRIYA) }, cx);
            v.set_new_kind(NewKind::Channel, cx);
        });
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("Launch", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        let id = view.read_with(cx, |v, _| v.real_thread()).expect("a channel");
        let reg = crate::pages::foundations::model_menu::list_models();
        let (agent, name) = reg.providers.iter().find_map(|p| p.models.first().map(|m| (p.id.clone(), m.name.clone()))).unwrap();
        view.update(cx, |v, cx| v.real_model_command(&name, cx));
        cx.run_until_parked();
        let chat = crate::chat::real::chat_id(id);
        let members = api.chat_members(chat.clone()).unwrap();
        assert!(members.iter().any(|m| m.kind == MemberKind::Agent && m.id == agent), "{agent} joined: {members:?}");
        assert!(api.store.lock().unwrap().member_model(&chat, &agent).is_some(), "on the named model");
        let (words, shown) = view.read_with(cx, |v, cx| (v.composer.read(cx).model_words, v.composer.read(cx).config.model.to_string()));
        assert!(words && !shown.is_empty(), "the box shows it: {shown:?}");
    }

    /// A chat reads as a chat, not a channel ("# hello"), in its header and Details.
    #[gpui::test]
    fn a_chat_is_no_channel_in_its_header(cx: &mut TestAppContext) {
        let chat = made(cx, "chat-room-kind-chat", NewKind::Chat, None).expect("a chat");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(chat.id)), cx));
        assert_eq!(view.read_with(cx, |v, cx| v.room_kind(cx)), nova_shell::Kind::Chat);
    }

    #[gpui::test]
    fn a_channel_is_one(cx: &mut TestAppContext) {
        let room = made(cx, "chat-room-kind-channel", NewKind::Channel, None).expect("a channel");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(room.id)), cx));
        assert_eq!(view.read_with(cx, |v, cx| v.room_kind(cx)), nova_shell::Kind::Channel);
    }
}
