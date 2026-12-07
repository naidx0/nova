//! Turns on the store: a send runs `Api::run_agent` with its events streamed into the thread, or, in a group chat with
//! Pilots, `Api::group_chat_turn` (each Pilot answers in turn, streamed under its own mark); /btw asks a side
//! thread (`turn_aside`); goals, the queue, retry and the model switch call the chat back ends.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Context, SharedString, Window};
use nova_data::serde_json::{self, Value};
use nova_data::sequence_core::approval::{Decision, Mode};
use nova_data::sequence_core::group::{ChatMember, MemberKind};
use nova_data::sequence_core::groupchat::{begin_chat_turn, callees, callees_in, has_mention, implicit_callees, member_teammate, message_author, named_model, silent_call_line, thread_owner_teammate, MemberModel};
use nova_data::sequence_core::AgentEvent;
use nova_kit::icons::Mark;
use nova_data::{async_channel, seq_shell, Api, AppEvent};
use nova_kit::MarkState;

use super::data::{Item, Kind, ModelPick, RateLimit, Who};
use super::real::{goal_of, Builder};
use super::view::{Arrival, ThreadView, TurnGo, TurnRest};

/// The emoji the person reacted with lately (the picker's recent row): the store's on the person's data, none else.
pub fn recent_reactions(cx: &App) -> Vec<SharedString> {
    match nova_data::source(cx) {
        nova_data::Source::Real(api) => api.recent_reactions(super::reactions::RECENT).unwrap_or_default().into_iter().map(SharedString::from).collect(),
        _ => Vec::new(),
    }
}

pub(crate) enum Msg {
    Ev(Value),
    Failed(String),
    /// A group chat's next Pilot speaks (its mark).
    Speaker(Mark),
}

/// A room's one live line while a Pilot works in its own chat: "Lead is working".
fn working(m: Mark) -> SharedString {
    format!("{} is working", m.name()).into()
}

/// A Pilot's member id, name, agent program, and the profile's own model and effort when it has them.
type PilotRow = (String, String, String, Option<String>, Option<String>);

/// A group chat turn: the chat, the person who speaks in it here, its agents' marks by member id (in join order), and
/// the ones the message calls on.
pub struct GroupTurn {
    chat: String,
    from: String,
    marks: Vec<(String, Mark)>,
    callees: Vec<String>,
    /// Its plain agents: member id, name and agent program.
    plain: Vec<(String, String, String)>,
    /// Its Pilots: member id, name, agent program, and the profile's own model and effort when it has them.
    pilots: Vec<PilotRow>,
    /// Why a call reached nobody ("Ada is paused.", "No one here is called @wreb."): posted as a system line.
    note: Option<SharedString>,
}

/// A turn held until a plain agent it calls on has a model (the card's Start runs it).
pub struct Held {
    thread: i64,
    turn: GroupTurn,
    prompt: String,
    text: String,
}

/// Adds `m` to thread `id`'s chat; an agent posts the one quiet line that it joined (a stored row, no model run).
pub fn join(s: &nova_data::sequence_core::Store, chat: &str, id: i64, m: &ChatMember) {
    let _ = s.join_chat(chat, id, m);
}

/// Runs `f` when dropped: a group turn's runs stop when its window task ends (Stop, or the thread closed).
struct OnDrop<F: FnMut()>(F);
impl<F: FnMut()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        (self.0)()
    }
}

/// The first row a turn's end replaces: a thinking row, a split reply's later row, a "From your brain" card (the newest
/// reply's replaces it) or any row after the person's last line (the turn's own). Above it only a row whose steps still
/// went changes (`done` finishes every step in the thread), and that row is measured again ([`EndRows::going`]).
fn end_from(items: &[Item]) -> usize {
    let turn = items.iter().rposition(|i| matches!(i, Item::Bubble { .. } | Item::Message { who: Who::Person { .. }, .. })).map_or(0, |p| p + 1);
    let first = items.iter().position(|i| matches!(i, Item::Thinking { .. } | Item::Message { brain: Some(_), .. }) || super::real::split_tail(i));
    first.map_or(turn, |k| k.min(turn))
}

/// What a turn's end reads before it changes anything ([`ThreadView::end_rows`]).
pub(super) struct EndRows {
    /// [`end_from`].
    from: usize,
    /// Where the reader's top line is once the turn's end has run ([`ThreadView::end_place`]); None on the tail.
    place: Option<gpui::ListOffset>,
    /// The rows above `from` whose steps still go: `done` finishes them, so their measured heights are stale.
    going: Vec<usize>,
    fix: Option<EndFix>,
    /// The reader's row as the turn's end leaves it (a split reply merged): the rows read again from the store find it
    /// by its words ([`same_row`]).
    key: Option<Item>,
}

/// Whether `a` and `b` are one row read twice: a message's speaker's words (a stored row has an id a live one lacks),
/// else the whole row.
fn same_row(a: &Item, b: &Item) -> bool {
    let words = |body: &[super::data::Span]| -> String {
        body.iter().map(|s| match s { super::data::Span::Text(t) => t.to_string(), super::data::Span::Mention { name, .. } => format!("@{name}") }).collect()
    };
    match (a, b) {
        (Item::Message { body: x, .. }, Item::Message { body: y, .. }) => words(x).trim() == words(y).trim(),
        _ => a == b,
    }
}

/// A reader in a split reply's later row. Their line sits in the merged reply where the reply laid out up to the end of
/// their row puts it, less the part of their row under the line: both are laid out on the next draw, before the list
/// ([`ThreadView::end_probe`]). No height the list may not have measured is read.
pub(crate) struct EndFix {
    /// Where the list waits until then: the merged reply, at the reader's offset in their row.
    pub(super) at: gpui::ListOffset,
    /// The reply's words up to the end of the reader's row, laid out in the merged reply's own row.
    upto: Vec<super::data::Span>,
    /// The reader's row, as it was drawn.
    row: (Item, super::items::ItemUi),
}

/// The last answer's text (T56: an Auto run of turns ends when it says DONE).
fn last_reply(items: &[Item]) -> String {
    items
        .iter()
        .rev()
        .find_map(|i| match i {
            Item::Message { who: super::data::Who::Pilot(_), body, .. } => Some(
                body.iter()
                    .map(|s| match s {
                        super::data::Span::Text(t) => t.to_string(),
                        super::data::Span::Mention { name, .. } => format!("@{name}"),
                    })
                    .collect::<String>(),
            ),
            Item::PilotLine { text, .. } => Some(text.to_string()),
            _ => None,
        })
        .unwrap_or_default()
}

fn ends(v: &Value) -> bool {
    matches!(v.get("type").and_then(Value::as_str), Some("done" | "exit"))
}

fn msg_ends(msg: &Msg) -> bool {
    match msg {
        Msg::Ev(v) => ends(v),
        Msg::Failed(_) => true,
        Msg::Speaker(_) => false,
    }
}

/// What one wake of a live turn shows: every event that has arrived, through the turn's end and nothing after it. Text
/// shows as it arrives, with no typewriter: a run sends a streamed reply a few words at a time (Claude's partial messages
/// coalesced by its session), so the reply grows as it is said.
fn arrived(mut batch: Vec<Msg>) -> Vec<Msg> {
    if let Some(end) = batch.iter().position(msg_ends) {
        batch.truncate(end + 1);
    }
    coalesce_stream_batch(batch)
}

/// A live turn's stream as its task reads it. The view keeps it too, so a settled run shows what had arrived and not
/// been shown yet at once (T10).
pub(crate) struct Flow {
    rx: async_channel::Receiver<Msg>,
    /// What a wake has taken from `rx` and not shown yet, in order. It lives here, not in the wake, so a run that
    /// settles while a wake waits a frame still shows it (T10).
    taken: std::cell::RefCell<Vec<Msg>>,
}

impl Flow {
    pub(crate) fn new(rx: async_channel::Receiver<Msg>) -> Self {
        Self { rx, taken: Default::default() }
    }

    /// Every event waiting, without waiting for more: what a wake had taken first, then the stream.
    fn waiting(&self) -> Vec<Msg> {
        let mut all = std::mem::take(&mut *self.taken.borrow_mut());
        all.extend(std::iter::from_fn(|| self.rx.try_recv().ok()));
        all
    }

    /// The live turn's wakes until its end: each `show`s every event that has arrived ([`arrived`]); `show` says whether
    /// the view is still there. A wake that showed only text waits one `frame` before the next takes more, so a run that
    /// sends a text event per token (Codex, ACP, Pi) wakes the window at most once a frame and what came meanwhile merges
    /// into the next wake. No wait before the first event, and anything other than text (a step, an approval, the end)
    /// cuts the wait short.
    async fn wakes<F: std::future::Future<Output = ()>>(&self, frame: impl Fn() -> F, mut show: impl FnMut(Vec<Msg>) -> bool) {
        loop {
            if self.taken.borrow().is_empty() {
                let Ok(msg) = self.rx.recv().await else { return };
                self.taken.borrow_mut().push(msg);
            }
            // What else has arrived behind it shows in the same wake.
            let shown = arrived(self.waiting());
            let end = shown.last().is_some_and(msg_ends);
            let text_only = shown.iter().all(msg_is_text);
            if !show(shown) || end {
                return;
            }
            if text_only {
                let mut frame = std::pin::pin!(frame());
                loop {
                    let mut recv = std::pin::pin!(self.rx.recv());
                    let got = std::future::poll_fn(|cx| match std::future::Future::poll(recv.as_mut(), cx) {
                        std::task::Poll::Ready(msg) => std::task::Poll::Ready(Some(msg)),
                        std::task::Poll::Pending => std::future::Future::poll(frame.as_mut(), cx).map(|()| None),
                    })
                    .await;
                    match got {
                        Some(Ok(msg)) => {
                            let more = msg_is_text(&msg);
                            self.taken.borrow_mut().push(msg);
                            if !more {
                                break;
                            }
                        }
                        // The frame is over, or the run has gone: what came shows now.
                        Some(Err(_)) | None => break,
                    }
                }
            }
        }
    }
}

fn msg_is_text(msg: &Msg) -> bool {
    matches!(msg, Msg::Ev(v) if v.get("type").and_then(Value::as_str) == Some("text"))
}

/// Merges consecutive `{"type":"text","delta":...}` events in a drained stream batch into one delta string.
fn coalesce_stream_batch(batch: Vec<Msg>) -> Vec<Msg> {
    if batch.len() <= 1 {
        return batch;
    }
    let mut out: Vec<Msg> = Vec::with_capacity(batch.len());
    for msg in batch {
        if let Msg::Ev(v) = &msg {
            if v.get("type").and_then(Value::as_str) == Some("text") {
                if let Some(delta) = v.get("delta").and_then(Value::as_str) {
                    if let Some(Msg::Ev(prev)) = out.last_mut() {
                        if prev.get("type").and_then(Value::as_str) == Some("text") {
                            if let Some(Value::String(s)) = prev.get_mut("delta") {
                                s.push_str(delta);
                                continue;
                            }
                        }
                    }
                }
            }
        }
        out.push(msg);
    }
    out
}

/// The person's saved permission mode (Settings, Agents), as the Tauri app starts chats with; the "+" menu shows it.
/// Honors an explicit `permission` saved in `app_settings` (via Settings or a Pilot's approved `settings_change`),
/// falling back to `agent-settings.json` when none is saved there.
pub fn mode(cx: &App) -> Mode {
    chosen_mode(cx).unwrap_or_else(|| nova_data::sequence_core::router::load(&agent_settings(cx)).permission)
}

/// The mode a coding thread's or New's turns start from, where the person chose none for its
/// agent (a person may put their Pilot on full access by default): the one chosen for every chat, else Full access.
pub fn box_mode(cx: &App) -> Mode {
    chosen_mode(cx).unwrap_or(Mode::Skip)
}

/// The mode the person chose for every chat: an explicit `permission` in `app_settings`, else a saved
/// `agent-settings.json`'s.
fn chosen_mode(cx: &App) -> Option<Mode> {
    if let Some(api) = nova_data::api(cx) {
        if let Ok(s) = api.store.lock() {
            if let Some(m) = s.app_settings_explicit_permission() {
                return Some(m);
            }
        }
    }
    // `router` alone says whether the person never chose: an entry that is there but cannot be read asks.
    nova_data::sequence_core::router::saved_mode(&agent_settings(cx))
}

fn agent_settings(cx: &App) -> std::path::PathBuf {
    cx.try_global::<nova_data::Data>().map(|d| d.paths.data.clone()).unwrap_or_default().join("agent-settings.json")
}

/// Tells the frame a thread changed here (a new thread, a turn that started), so the sidebar reads the store again.
pub fn announce(topic: &str, thread_id: i64, cx: &mut App) {
    if let Some(bus) = nova_data::bus(cx) {
        let ev = AppEvent { topic: topic.into(), payload: serde_json::json!({ "thread_id": thread_id }) };
        bus.update(cx, |_, cx| cx.emit(ev));
    }
}

/// Fork on stored thread `id` (the thread's menu and its sidebar row's): `thread_fork` runs off the window's thread,
/// then the branch is announced and opens as its own thread in every window; a refusal shows the back end's words.
pub fn fork_stored(api: Arc<Api>, id: i64, cx: &mut App) {
    let (tx, rx) = async_channel::unbounded();
    seq_shell::rt::spawn(async move {
        let _ = tx.try_send(api.thread_fork(id).await);
    });
    cx.spawn(async move |cx| {
        let Ok(r) = rx.recv().await else { return };
        cx.update(|cx| match r {
            Ok(new_id) => cx.defer(move |cx| {
                announce("thread://spawned", new_id, cx);
                let route = nova_shell::Route::Channel(crate::real::thread_key(new_id).into());
                for w in cx.windows() {
                    w.update(cx, |_, window, cx| nova_shell::navigate(route.clone(), window, cx)).ok();
                }
            }),
            Err(e) => crate::pages::home::backend::fail(e, cx),
        });
    })
    .detach();
}

impl ThreadView {
    pub(super) fn api(cx: &App) -> Option<Arc<Api>> {
        nova_data::api(cx)
    }

    pub(crate) fn real_thread(&self) -> Option<i64> {
        self.model.real.as_ref().and_then(|r| r.thread_id)
    }

    /// Puts the person's `emoji` on message `ix` or takes it back (a pill or a picker row), and closes the picker. On
    /// the person's data it is a `reaction` event on the thread, so it syncs like a message.
    pub fn react(&mut self, ix: usize, emoji: &str, cx: &mut Context<Self>) {
        self.reacting = None;
        let (id, reactions) = match self.model.items.get_mut(ix) {
            Some(Item::Message { id, reactions, .. } | Item::Bubble { id, reactions, .. } | Item::PilotLine { id, reactions, .. }) => (id, reactions),
            _ => return,
        };
        let on = super::data::toggle_reaction(reactions, emoji);
        let msg = *id;
        if on {
            self.recent_reactions.retain(|e| e.as_ref() != emoji);
            self.recent_reactions.insert(0, emoji.to_string().into());
            self.recent_reactions.truncate(super::reactions::RECENT);
        }
        if let (Some(api), Some(thread), Some(msg)) = (Self::api(cx), self.real_thread(), msg) {
            if let Err(e) = api.toggle_reaction(thread, msg, emoji) {
                crate::pages::home::backend::fail(e.message, cx);
            }
        }
        cx.notify();
    }

    /// Reply on message `ix` (its hover's Reply): the message is quoted above the composer and the composer takes focus;
    /// the next send replies to it.
    pub fn start_reply(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(q) = self.model.items.get(ix).and_then(super::data::Quote::of) else { return };
        self.replying = Some(q);
        self.reacting = None;
        self.composer.update(cx, |c, cx| c.focus(window, cx));
        cx.notify();
    }

    /// Quote a highlight: the selected `words` of message `ix` go into the chat box as a quoted block (its name and a
    /// link back to the message, as a reply's quote), the box takes the keyboard.
    pub fn quote_words(&mut self, ix: usize, words: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut q) = self.model.items.get(ix).and_then(super::data::Quote::of) else { return };
        q.text = words.trim().to_string().into();
        self.replying = Some(q);
        self.reacting = None;
        self.composer.update(cx, |c, cx| c.focus(window, cx));
        cx.notify();
    }

    /// Reads the goal and the queue again (after a change here or a `goal://changed` / `queue://changed`).
    pub fn reload_goal(&mut self, cx: &mut Context<Self>) {
        let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) else { return };
        let (goal, goal_id, queue_ids) = goal_of(&api, id);
        self.model.goal = goal;
        if let Some(r) = self.model.real.as_mut() {
            r.goal_id = goal_id;
            r.queue_ids = queue_ids;
        }
        cx.notify();
    }

    /// The store's thread for a new thread's first message: created, keyed under its route, and opened.
    pub(super) fn create_thread(&mut self, api: &Api, text: &str, cx: &mut Context<Self>) -> Option<i64> {
        let mut r = self.model.real.clone()?;
        if r.agent.is_empty() && r.thread_id.is_none() {
            r.agent = self.picked_agent(api);
        }
        // A group chat's first message starts the member thread its turns run on (found again by its title and agent).
        let (title, kind): (String, &str) = match r.group.clone() {
            Some(group) => (group, "member"),
            // A title is words: a linked tool, skill or file reads as its name, never its token.
            None => (nova_data::sequence_core::groupchat::plain_refs(text.lines().next().unwrap_or("New thread")).chars().take(60).collect(), self.new_kind.store_kind()),
        };
        // A new coding thread works in its folder; without one there is nothing to work on.
        let codes = r.group.is_none() && r.parent.is_none() && self.new_kind == super::add::NewKind::Code;
        let project = if codes { self.new_folder.as_ref().map(|(_, path)| path.clone()) } else { r.project.clone() };
        let in_linked = project.as_deref().is_some_and(|p| api.workspaces_list(None).unwrap_or_default().iter().any(|w| w.projects.iter().any(|x| x == p)));
        if codes && project.is_none() {
            // The words go back in the composer: nothing was made, so nothing is lost.
            self.composer.update(cx, |c, cx| c.set_text(text, cx));
            nova_kit::overlays::toast(nova_kit::overlays::Toast::error(super::NEED_FOLDER), cx);
            return None;
        }
        // S1: a reply thread starts under its parent and stays in the panel beside it (no route of its own).
        let worktree = (codes && self.new_worktree).then_some(true);
        let id = match r.parent {
            Some(parent) => {
                let id = api.store.lock().ok()?.create_thread_as(&title, &r.agent, Some(parent), "chat", r.project.as_deref()).ok()?;
                // A reply thread opened on a Pilot's post is that Pilot's thread: carry the parent
                // channel's speaker into it, then mark the Pilot as its owner before the first turn.
                if let Some(reply_to) = r.reply_to {
                    let s = api.store.lock().ok()?;
                    let parent_chat = nova_data::sequence_core::groupchat::chat_id_of(parent);
                    let person_id = s
                        .chat_members(&parent_chat)
                        .ok()
                        .and_then(|ms| ms.into_iter().find(|m| m.kind == MemberKind::Person).map(|p| p.id))
                        .unwrap_or_else(|| "me".into());
                    let _ = s.add_thread_person(id, &person_id, "You");
                    if let Ok(Some(author)) = message_author(&s, parent, reply_to) {
                        if let Some(teammate_id) = member_teammate(&author) {
                            if let Ok(Some(_)) = s.add_thread_teammate(id, teammate_id, &person_id) {
                                if let Some(t) = s.find_teammate_for(parent, teammate_id) {
                                    let _ = s.add_message(id, "agent", "teammate", &nova_data::sequence_core::teammates::marker(&t));
                                }
                            }
                        }
                    }
                }
                id
            }
            // Made on the computer picked on New, or under the box (`None`: this one): the pin holds from the first turn.
            None => match api.create_thread_on(title.clone(), r.agent.clone(), Some(kind.into()), project, worktree, self.new_computer.as_ref().or(self.run_on.as_ref()).map(|c| c.0.clone())) {
                Ok(id) => id,
                // Refused (an unlinked computer, a New worktree on a folder that is not a repository): it says why under
                // New's line, nothing was made, and the words go back in the composer.
                Err(e) => {
                    self.composer.update(cx, |c, cx| c.set_text(text, cx));
                    self.new_error = Some(e.to_string().into());
                    cx.refresh_windows();
                    return None;
                }
            },
        };
        if codes {
            let _ = api.thread_set_topic(id, "code".into());
        }
        // A thread in no workspace's folder belongs to the workspace it was made in (a folder a workspace links places it
        // by that link).
        if r.parent.is_none() && !in_linked {
            if let Some(ws) = crate::pages::foundations::workspace::current_id(api) {
                let _ = api.store.lock().ok()?.set_thread_workspace(id, &ws);
            }
        }
        // A New worktree from another branch: set before the first turn makes the worktree.
        if let (Some(true), Some(base)) = (worktree, self.new_base.clone()) {
            if let Err(e) = api.thread_set_worktree_base(id, Some(base)) {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error(e.to_string()), cx);
            }
        }
        if r.group.is_none() && r.parent.is_none() {
            self.name_after = Some((id, text.to_string(), title.clone()));
        }
        if r.group.is_none() {
            // A new thread is a chat among its people from the first message: the person, then whoever they added (who
            // start in it, so no joined lines).
            {
                let s = api.store.lock().ok()?;
                let chat = s.ensure_thread_chat(id).ok()?;
                let _ = s.add_chat_member(&chat, &ChatMember::person("me", &nova_kit::platform::me().name));
                let pending = std::mem::take(&mut self.pending);
                // New starts an agent thread, as a T3 Code chat does. With no agent added by
                // hand, the model in the chat box joins on it, so the first line has someone to answer it. A channel
                // starts with its people only.
                let agentless = !pending.iter().any(|c| c.member.kind == MemberKind::Agent);
                if agentless && r.parent.is_none() && self.new_kind != super::add::NewKind::Channel {
                    if let Some(model) = r.model.clone() {
                        let name = nova_data::sequence_core::detect::KNOWN.iter().find(|k| k.0 == r.agent).map_or(r.agent.as_str(), |k| k.1);
                        let _ = s.add_chat_member(&chat, &ChatMember::agent(&r.agent, name, &r.agent, super::add::by_me()));
                        let _ = s.set_member_model(&chat, &r.agent, &MemberModel { model, effort: r.effort.clone() });
                    }
                }
                for c in pending {
                    let _ = s.add_chat_member(&chat, &c.member);
                }
            }
            self.model.members = Some(super::real::group_members(api, &super::real::chat_id(id), &super::real::chat_of(api, id)));
        }
        // The box and strip glide from New to the foot (chat lane, Fable decision Nov 23).
        if r.parent.is_none() && self.model.kind == Kind::NewThread {
            self.begin_glide(cx.reduce_motion());
        }
        let key = crate::real::thread_key(id);
        let old = std::mem::replace(&mut self.model.key, key.clone().into());
        // A group chat stays a direct thread (394): its member thread is the store behind it, never its chrome.
        self.model.kind = if r.group.is_some() { Kind::Group } else { Kind::Channel };
        // A new chat or coding thread draws as turns from its first line; a channel stays rows.
        self.turns = r.group.is_none() && self.new_kind != super::add::NewKind::Channel;
        self.model.name = title.clone().into();
        // Only a channel's name takes "#" (as `thread_model` reads a stored one back).
        let channel = r.group.is_none() && self.new_kind == super::add::NewKind::Channel;
        self.model.placeholder = super::real::room_placeholder(channel, &title, self.model.members.as_ref()).into();
        let was_group = r.group.is_some();
        if let Some(r) = self.model.real.as_mut() {
            r.thread_id = Some(id);
            r.group = None;
        }
        let me = cx.entity();
        if r.parent.is_some() {
            cx.defer(move |cx| {
                super::rekey(&old, &key, me, cx);
                announce("thread://spawned", id, cx);
            });
            return Some(id);
        }
        cx.defer(move |cx| {
            super::rekey(&old, &key, me, cx);
            announce("thread://spawned", id, cx);
            // The group keeps its Direct route (`g<chat>` found again by the member thread), a thread its channel's.
            let route = if was_group {
                nova_data::api(cx)
                    .and_then(|api| super::real::group_for_thread(&api, id))
                    .map(|g| nova_shell::Route::Dm(crate::real::group_key(&g.chat.id).into()))
            } else {
                None
            };
            let route = route.unwrap_or_else(|| nova_shell::Route::Channel(key.clone().into()));
            for w in cx.windows() {
                w.update(cx, |_, window, cx| nova_shell::navigate(route.clone(), window, cx)).ok();
            }
        });
        Some(id)
    }

    /// The thread menu's Fork: `thread_fork` branches the stored thread's session; the new thread opens as its own.
    /// On the sample there is no store, so the drawn sidebar gets the branch the same way its other rows edit it.
    pub fn fork(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) {
            return fork_stored(api, id, cx);
        }
        let Some(nova) = window.root::<crate::Nova>().flatten() else { return };
        crate::pages::foundations::sidebar_menu::fork(&nova.downgrade(), None, self.model.key.clone(), self.model.name.clone(), cx);
    }

    /// Cmd+Enter (Round 3, T3 Code's steer): while a turn runs, the message goes in first and the turn stops, as the
    /// queued row's Steer now does; with files, or with no turn running, it is a plain send.
    pub fn real_steer(&mut self, text: String, files: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) else { return self.real_send(text, files, cx) };
        if !self.running() || !files.is_empty() {
            return self.real_send(text, files, cx);
        }
        if let Err(e) = api.queue_send(id, &text, seq_shell::chat::SendVerb::Steer) {
            self.composer.update(cx, |c, cx| c.set_text(&text, cx));
            nova_kit::overlays::toast(nova_kit::overlays::Toast::error(e.to_string()), cx);
            return;
        }
        self.reload_goal(cx);
        self.end_turn(cx);
    }

    /// New, about to start a chat or a coding thread, with no provider added: there is no agent to start it on.
    /// New with no thread yet starts on a provider the person added: after one is added or removed, it reads that again
    /// (its box named "Connect a provider" until a relaunch). A start on a provider still added is kept.
    /// The setup guide's chat once the guide is let go is a real chat: it starts its next turn the same way.
    pub(crate) fn reread_start_model(&mut self, cx: &mut Context<Self>) {
        let new_open = self.model.kind == super::data::Kind::NewThread && self.real_thread().is_none();
        if !new_open && !self.retired_guide {
            return;
        }
        let Some(api) = Self::api(cx) else { return };
        let agent = self.model.real.as_ref().map(|r| r.agent.clone()).unwrap_or_default();
        let still = !agent.is_empty() && api.accounts_list().unwrap_or_default().iter().any(|p| p.provider == agent && !p.accounts.is_empty());
        if still {
            return;
        }
        let fresh = super::data::source(cx).thread("new");
        let words = fresh.real.as_ref().and_then(|r| r.model.as_deref()).and_then(crate::pages::foundations::model_menu::model_label).unwrap_or_else(|| fresh.model.clone());
        let icon = fresh.model_icon;
        self.model.model = fresh.model;
        self.model.model_icon = icon;
        match (new_open, self.model.real.as_mut(), fresh.real) {
            (true, _, f) => self.model.real = f,
            (false, Some(r), Some(f)) => (r.agent, r.model) = (f.agent, f.model),
            (false, Some(r), None) => (r.agent, r.model) = (String::new(), None),
            (false, None, _) => {}
        }
        self.composer.update(cx, |c, cx| {
            c.config.model = words.clone();
            c.config.model_icon = icon;
            c.set_model_words(!words.is_empty(), cx);
        });
        cx.notify();
    }

    pub(crate) fn no_provider_added(&self) -> bool {
        if self.retired_guide {
            return self.model.real.as_ref().is_some_and(|r| r.agent.is_empty());
        }
        self.model.kind == super::data::Kind::NewThread
            && self.new_kind != super::add::NewKind::Channel
            && self.model.real.as_ref().is_some_and(|r| r.thread_id.is_none() && r.group.is_none() && r.parent.is_none() && r.agent.is_empty())
            && !self.pending.iter().any(|c| c.member.kind == MemberKind::Agent)
    }

    /// A thread made by New gets its folder with its first turn (the default one). With a folder it is the
    /// coding thread a reopened view reads (`ThreadView::new`), so the box names its model from that turn on, not only
    /// after a relaunch.
    pub(super) fn adopt_folder(&mut self, cx: &mut Context<Self>) {
        if self.coding || !self.turns || self.model.kind != Kind::Channel {
            return;
        }
        let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) else { return };
        let Some(project) = super::real::ui_read(&api, |s| s.thread(id).ok().flatten()).and_then(|t| t.project).filter(|p| !p.is_empty()) else { return };
        if let Some(r) = self.model.real.as_mut() {
            r.project = Some(project);
        }
        self.coding = true;
        self.composer.update(cx, |c, cx| {
            c.set_model_words(true, cx);
            c.set_column(nova_kit::units::chat_column(true), cx);
        });
        cx.notify();
    }

    /// The agent New's thread is stored under when the box holds none: the first one the person added by hand (a
    /// Pilot's own agent), so no provider stands in for it.
    fn picked_agent(&self, api: &Api) -> String {
        let picked = self.pending.iter().find(|c| c.member.kind == MemberKind::Agent).map(|c| c.member.agent.clone().unwrap_or_else(|| c.member.id.clone()));
        match picked.as_deref().and_then(|a| a.strip_prefix("tm:")) {
            Some(id) => api.teammates_list(None).ok().and_then(|l| l.into_iter().find(|t| t.id == id)).map(|t| t.agent).unwrap_or_default(),
            None => picked.unwrap_or_default(),
        }
    }

    /// The person's message: posted, then run as a turn (queued while a turn runs).
    pub fn real_send(&mut self, text: String, files: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        let Some(api) = Self::api(cx) else { return };
        if self.running() {
            if let Some(id) = self.real_thread() {
                // T56: queued by default; its row's pills steer it in now or let the Pilot go on (Auto).
                if let Err(e) = api.queue_send(id, &text, seq_shell::chat::SendVerb::Queue) {
                    // Refused (over the queue's length, say): it says why and the words go back in the composer.
                    self.composer.update(cx, |c, cx| c.set_text(&text, cx));
                    nova_kit::overlays::toast(nova_kit::overlays::Toast::error(e.to_string()), cx);
                }
                self.reload_goal(cx);
            }
            return;
        }
        // 312: nothing on this computer can answer (onboarding's Skip lands here). The draft stays
        // and the send names the way on, never a stored message behind a turn that cannot start.
        // 1031: a thread of people only needs no program; a line that names someone may call an agent in, so it asks.
        // New with no provider added has no agent, and a program that happens to be on this computer never
        // stands in for one.
        if self.cannot_answer(&api, &text, cx) {
            self.composer.update(cx, |c, cx| c.set_text(&text, cx));
            // 1248: the text is back, so its draft is kept again now, not after the pause (a crash here loses nothing).
            self.write_draft(cx);
            nova_kit::overlays::toast(
                nova_kit::overlays::Toast::error(super::NO_PROVIDER).action(super::CONNECT_PROVIDER, None, |w, cx| {
                    crate::pages::settings::navigate(nova_shell::Route::SettingsPage("providers".into()), w, cx);
                }),
                cx,
            );
            return;
        }
        let existing = self.real_thread();
        let Some(id) = existing.or_else(|| self.create_thread(&api, &text, cx)) else { return };
        if existing.is_some() && self.name_after.is_none() {
            // A channel keeps the name it was given: only a chat or a coding thread names itself again.
            let title = api.store.lock().ok().and_then(|s| s.thread(id).ok().flatten()).filter(|t| t.kind != "project").map(|t| t.title);
            // Named from the real ask now, on the cheap namer, not when its turn ends; the run can take
            // minutes and the thread read "hi" all the while.
            if let Some(title) = title.filter(|t| super::naming::names_again(t, &text)) {
                self.name_thread(api.clone(), id, text.clone(), String::new(), title, cx);
            }
        }
        // A reply: its reference goes in just before the line the turn stores (core `note_reply`).
        let quote = self.replying.take();
        if let Some(to) = quote.as_ref().and_then(|q| q.id) {
            if let Err(e) = api.note_reply(id, to) {
                crate::pages::home::backend::fail(e.message, cx);
            }
        }
        // A handoff's thread (still-open S7b): the post shows at once, and the peer answers it here now.
        if api.handoff_thread(id).is_ok() {
            self.run_handoff(api, id, text, cx);
            return;
        }
        // A thread pinned to another computer runs every turn there through `run_agent`'s route,
        // never the chat's local run here.
        let here = matches!(api.run_route(id), nova_data::seq_shell::peers::devices::RunRoute::Local);
        let group = if here { self.group_turn(&api, id, &text, &[], quote.as_ref().and_then(|q| q.id)) } else { None };
        let mut prompt = text.clone();
        for f in &files {
            prompt.push_str(&format!("\n\nAttached file: {}", f.display()));
        }
        // The files are inline in the text already (their chips); the paths ride in the prompt for the agent.
        let shown = text;
        let (dm, base) = (self.model.kind.direct(), self.base_mark());
        let mut b = Builder::of_thread(&api, id, dm, base);
        let before = self.model.items.len();
        // A model answers: a send that calls nobody (a line to a person) runs no agent, so it hands nothing over.
        let calls = here && group.as_ref().is_none_or(|g| !g.callees.is_empty());
        if calls {
            self.push_switch(&shown, cx);
        }
        b.person(&mut self.model.items, shown.trim(), nova_data::now_ms());
        let sent = self.model.items.len() - 1;
        if let (Some(Item::Message { quote: at, .. }), Some(q)) = (self.model.items.last_mut(), quote) {
            *at = Some(q);
        }
        b.live = true;
        self.live = Some(b);
        self.sent_arrival(sent, cx.reduce_motion());
        // When the app's tools program is missing, the turn says so once (B6). The line is about this computer's
        // app, so only a turn that runs here says it (a turn sent to Studio did).
        if let Some(line) = super::real::tools_missing_on(&api).filter(|l| calls && !self.model.items.contains(&Item::System(l.clone()))) {
            self.model.items.push(Item::System(line));
        }
        if self.list.item_count() == before {
            self.list.splice(before..before, self.model.items.len() - before);
        } else {
            self.list.reset(self.model.items.len());
        }
        self.list.scroll_to_end();
        match group {
            // Talk among people: the line is posted for everyone to read, and no model runs.
            Some(g) if g.callees.is_empty() => {
                let _ = begin_chat_turn(&api.store.lock().unwrap(), &g.chat, id, &g.from, &prompt);
                if let Some(note) = &g.note {
                    // Stored as a system row so reopening still says why nobody answered (the transient push is lost).
                    let _ = api.store.lock().unwrap().add_message_by(id, "system", "system", note.as_str(), None);
                    let at = self.model.items.len();
                    self.model.items.push(Item::System(note.clone()));
                    if self.list.item_count() == at {
                        self.list.splice(at..at, 1);
                    } else {
                        self.list.reset(self.model.items.len());
                    }
                    self.list.scroll_to_end();
                }
                self.live = None;
                cx.defer(move |cx| announce("thread://spawned", id, cx));
                cx.notify();
            }
            Some(g) => self.run_or_hold(api, id, g, prompt, shown, cx),
            None => self.run_turn(api, id, prompt, None, cx),
        }
    }

    /// A send of `text` that nothing on this computer can answer: it is refused before it posts anything.
    pub(crate) fn cannot_answer(&self, api: &Api, text: &str, cx: &mut App) -> bool {
        self.no_provider_added() || crate::pages::settings::clis::any_ready(cx) == Some(false) && !(self.people_only(api) && !has_mention(text))
    }

    /// The open thread is a group chat with no agent in it: only people read what is posted, no model answers.
    fn people_only(&self, api: &Api) -> bool {
        let Some(id) = self.real_thread() else { return false };
        let Some(g) = super::real::group_for_thread(api, id) else { return false };
        api.store.lock().ok().and_then(|s| s.chat_agents(&g.chat.id, id).ok()).is_some_and(|a| a.is_empty())
    }

    /// Runs the group turn, unless a plain agent it calls on has no model yet: one the message names ("use Opus 5.5
    /// medium") or Settings' default is kept for it; else a small card asks, and the turn waits for its Start.
    fn run_or_hold(&mut self, api: Arc<Api>, id: i64, g: GroupTurn, prompt: String, text: String, cx: &mut Context<Self>) {
        let card = self.asks_model().then(|| missing_model(&api, id, &g, &text)).flatten();
        self.hold_or_run(card, api, id, g, prompt, text, cx)
    }

    /// The model ask belongs to channels and group chats; a coding thread and a Pilot chat never
    /// show it.
    fn asks_model(&self) -> bool {
        !self.coding && !self.pilot_dm()
    }

    /// The group turn waits on `card` when there is one, else it runs.
    #[allow(clippy::too_many_arguments)]
    fn hold_or_run(&mut self, card: Option<ModelPick>, api: Arc<Api>, id: i64, g: GroupTurn, prompt: String, text: String, cx: &mut Context<Self>) {
        match card {
            Some(card) => {
                self.push(Item::ModelPick(card), cx);
                self.held = Some(Held { thread: id, turn: g, prompt, text });
            }
            None => {
                // The model it runs on reads on its chip and its reply's header (T60).
                if !g.plain.is_empty() {
                    let members = api.chat_members(g.chat.clone()).unwrap_or_default();
                    self.model.members = Some(super::real::group_members(&api, &g.chat, &members));
                }
                self.run_group_turn(api, id, g, prompt, cx)
            }
        }
    }

    /// The card's model or effort picked.
    pub fn pick_card(&mut self, ix: usize, model: Option<usize>, effort: Option<usize>, cx: &mut Context<Self>) {
        let Some(Item::ModelPick(mut c)) = self.model.items.get(ix).cloned() else { return };
        if let Some(m) = model.filter(|m| *m < c.models.len()) {
            let prev_effort = c.efforts.get(c.effort).map(|e| e.1.clone());
            c.model = m;
            let (efforts, rec) = efforts_of(&c.agent, &c.models[m].1);
            c.effort = prev_effort
                .and_then(|id| efforts.iter().position(|e| e.1 == id))
                .unwrap_or(rec);
            c.efforts = efforts;
        }
        if let Some(e) = effort.filter(|e| *e < c.efforts.len()) {
            c.effort = e;
        }
        self.replace(ix, Item::ModelPick(c), cx);
    }

    /// Cancel: dismisses the model-ask card without keeping a pick or running the held turn.
    pub fn cancel_card(&mut self, ix: usize, cx: &mut Context<Self>) {
        if !matches!(self.model.items.get(ix), Some(Item::ModelPick(_))) {
            return;
        }
        self.held = None;
        self.card_leaves(ix);
        self.cut_drawn(ix);
        self.model.items.remove(ix);
        self.list.splice(ix..ix + 1, 0);
        cx.notify();
    }

    /// Start: the card goes with the click. Off the UI thread the picked model is kept for the agent in this chat,
    /// then the held turn runs. A pick that names no model keeps the card and its turn; a pick that could not be kept
    /// puts both back and says why.
    pub fn start_card(&mut self, ix: usize, cx: &mut Context<Self>) {
        let (Some(api), Some(Item::ModelPick(c))) = (Self::api(cx), self.model.items.get(ix).cloned()) else { return };
        let Some((_, model)) = c.models.get(c.model) else { return };
        let pick = MemberModel { model: model.to_string(), effort: c.efforts.get(c.effort).map(|e| e.1.to_string()) };
        let Some(held) = self.held.take() else { return };
        self.card_leaves(ix);
        self.cut_drawn(ix);
        self.model.items.remove(ix);
        self.list.splice(ix..ix + 1, 0);
        self.show_agent_model(&c.member, pick.label(&c.agent));
        cx.notify();
        let (ask, store) = (self.asks_model(), api.clone());
        let work = cx.background_executor().spawn(async move {
            let kept = store.store.lock().map_err(|e| e.to_string()).and_then(|s| s.set_member_model(&held.turn.chat, &c.member, &pick).map_err(|e| e.to_string()));
            let next = if kept.is_ok() && ask { missing_model(&store, held.thread, &held.turn, &held.text) } else { None };
            (kept, next, held, c)
        });
        cx.spawn(async move |this, cx| {
            let (kept, next, held, c) = work.await;
            let _ = this.update(cx, |v, cx| match kept {
                Ok(()) => {
                    if v.live.is_none() {
                        let mut b = Builder::new(v.model.kind.direct(), v.base_mark());
                        b.live = true;
                        v.live = Some(b);
                    }
                    v.hold_or_run(next, api, held.thread, held.turn, held.prompt, held.text, cx)
                }
                Err(e) => {
                    let members = api.chat_members(held.turn.chat.clone()).unwrap_or_default();
                    v.model.members = Some(super::real::group_members(&api, &held.turn.chat, &members));
                    v.held = Some(held);
                    v.push(Item::ModelPick(c), cx);
                    crate::pages::home::backend::fail(e, cx);
                }
            });
        })
        .detach();
    }

    fn show_agent_model(&mut self, member: &str, label: String) {
        if let Some(m) = self.model.members.as_mut() {
            for a in m.agents.iter_mut().filter(|a| a.id.as_ref() == member) {
                a.model = label.clone().into();
            }
        }
    }

    /// A plain agent's model picked from its header chip (the selector's name and effort): kept for this chat; its next
    /// runs use it.
    pub fn set_agent_model(&mut self, member: &str, name: &str, ids: Option<(String, String)>, effort: usize, cx: &mut Context<Self>) {
        let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) else { return };
        let sole = || {
            super::real::sole_agent(&api, id).filter(|(m, ..)| m == member).map(|(m, agent, _)| super::data::AgentChip {
                id: m.into(),
                name: nova_data::sequence_core::detect::KNOWN.iter().find(|k| k.0 == agent).map_or(agent.clone(), |k| k.1.to_string()).into(),
                agent: agent.into(),
                model: SharedString::default(),
            })
        };
        let Some(a) = self.model.members.as_ref().and_then(|m| m.agents.iter().find(|a| a.id.as_ref() == member)).cloned().or_else(sole) else { return };
        // A thread from before chats runs its own agent: the chip's pick is the thread's switch.
        if api.chat_members(super::real::chat_id(id)).is_ok_and(|m| m.is_empty()) {
            self.real_switch(name, ids, effort, cx);
            self.show_agent_model(member, name.to_string());
            return cx.notify();
        }
        // The selector's effort is an index into the picked model's own levels.
        let want = crate::pages::foundations::composer::levels_of(name).get(effort).map(|l| l.id.to_string()).unwrap_or_default();
        let level = |agent: &str, model: &str| efforts_of(agent, model).0.into_iter().find(|e| e.1.as_ref() == want).map(|e| e.1.to_string());
        let picked = ids.or_else(|| model_ids(name));
        let pick = picked.clone().filter(|(p, _)| *p == a.agent.as_ref()).map(|(_, model)| {
            let effort = level(&a.agent, &model);
            MemberModel { model, effort }
        });
        let Some(pick) = pick else {
            // Agent first: another agent's model moves the chat to that agent, so its next run is
            // on it. Refused only when that agent is in the chat already, or the member is a Pilot.
            if let Some((agent, model)) = picked {
                let effort = level(&agent, &model);
                if self.move_agent(&api, id, member, &agent, MemberModel { model, effort }, cx) {
                    return;
                }
            }
            return nova_kit::overlays::toast(nova_kit::overlays::Toast::error(format!("{} cannot run {name}.", a.name)), cx);
        };
        if let Ok(s) = api.store.lock() {
            let _ = s.set_member_model(&super::real::chat_id(id), member, &pick);
        }
        // A thread from New runs this one agent: its own record follows, as when the pick moves the agent, so the next
        // send's divider and a reopened box read this pick.
        if super::real::sole_agent(&api, id).is_some_and(|(m, ..)| m == member) {
            if let Err(e) = api.turn_switch_model(id, &a.agent, &pick.model, pick.effort.as_deref()) {
                crate::pages::home::backend::fail(e.message, cx);
            }
            if let Some(r) = self.model.real.as_mut() {
                r.model = Some(pick.model.clone());
                r.effort = pick.effort.clone();
            }
        }
        self.show_agent_model(member, pick.label(&a.agent));
        cx.notify();
    }

    /// The chat's plain agent `member` gives its place to `agent` on `pick`: the same seat, the new agent's model, and
    /// the thread's own agent with it. False (nothing changed) when `agent` is in the chat already or `member` is a Pilot.
    fn move_agent(&mut self, api: &Api, id: i64, member: &str, agent: &str, pick: MemberModel, cx: &mut Context<Self>) -> bool {
        let chat = super::real::chat_id(id);
        {
            let Ok(s) = api.store.lock() else { return false };
            let members = s.chat_members(&chat).unwrap_or_default();
            let Some(old) = members.iter().find(|m| m.id == member && m.kind == MemberKind::Agent) else { return false };
            let taken = members.iter().any(|m| m.kind == MemberKind::Agent && m.id != member && (m.id == agent || m.agent.as_deref() == Some(agent)));
            if taken || member_teammate(&old.id).is_some() || old.agent.as_deref().is_some_and(|a| a.starts_with("tm:")) {
                return false;
            }
            let name = nova_data::sequence_core::detect::KNOWN.iter().find(|k| k.0 == agent).map_or(agent, |k| k.1);
            let mut next = ChatMember::agent(agent, name, agent, super::add::by_me());
            next.origin = old.origin.clone();
            if s.remove_chat_member(&chat, member).is_err() || s.add_chat_member(&chat, &next).is_err() || s.set_member_model(&chat, agent, &pick).is_err() {
                return false;
            }
        }
        // The thread's own record follows, so every reader of its agent (the box on reopen, a run outside the chat) agrees.
        if let Err(e) = api.turn_switch_model(id, agent, &pick.model, pick.effort.as_deref()) {
            crate::pages::home::backend::fail(e.message, cx);
        }
        if let Some(r) = self.model.real.as_mut() {
            r.agent = agent.to_string();
            r.model = Some(pick.model.clone());
            r.effort = pick.effort.clone();
        }
        self.model.members = Some(super::real::group_members(api, &chat, &super::real::chat_of(api, id)));
        cx.notify();
        true
    }

    /// An agent joins this chat on the model `arg` names, or, with no name, on the one the selector picks.
    fn bring_agent(&mut self, arg: &str, cx: &mut Context<Self>) {
        let reg = crate::pages::foundations::model_menu::list_models();
        let named = (!arg.trim().is_empty()).then(|| reg.providers.iter().find_map(|p| named_model(&p.id, arg).map(|m| (p.id.clone(), m)))).flatten();
        if let Some((agent, pick)) = named {
            return self.join_agent(&agent, pick, cx);
        }
        if !arg.trim().is_empty() {
            return nova_kit::overlays::toast(nova_kit::overlays::Toast::error(format!("No connected provider runs {}.", arg.trim())), cx);
        }
        let me = cx.entity();
        cx.defer(move |cx| {
            let Some(w) = cx.active_window() else { return };
            w.update(cx, |_, window, cx| {
                let size = window.viewport_size();
                let at = crate::pages::foundations::composer::composer_rect(f32::from(size.width), f32::from(size.height));
                let target = me.clone();
                let on_pick: crate::pages::foundations::composer::OnPick = Rc::new(move |name, _, effort, ids, _, cx| {
                    target.update(cx, |v, cx| {
                        let Some((agent, model)) = ids.or_else(|| model_ids(&name)) else { return };
                        let effort = effort_id(&name, effort);
                        v.join_agent(&agent, MemberModel { model, effort }, cx)
                    })
                });
                let placement = nova_kit::overlays::Placement::new(nova_kit::overlays::Side::Top, nova_kit::overlays::Align::Start).gap(8.0);
                crate::pages::foundations::composer::open_model_selector(at, placement, "", on_pick, None, window, cx);
            })
            .ok();
        });
    }

    fn join_agent(&mut self, agent: &str, pick: MemberModel, cx: &mut Context<Self>) {
        let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) else { return };
        let chat = super::real::chat_id(id);
        let name = nova_data::sequence_core::detect::KNOWN.iter().find(|k| k.0 == agent).map_or(agent, |k| k.1);
        if let Ok(s) = api.store.lock() {
            let _ = s.add_chat_member(&chat, &ChatMember::agent(agent, name, agent, super::add::by_me()));
            let _ = s.set_member_model(&chat, agent, &pick);
        }
        self.model.members = Some(super::real::group_members(&api, &chat, &super::real::chat_of(&api, id)));
        let label = pick.label(agent);
        self.model.model = label.clone().into();
        let icon = nova_kit::catalog::Provider::parse(agent).map(|p| p.icon()).unwrap_or("");
        self.composer.update(cx, |c, cx| {
            c.config.model = label.into();
            c.config.model_icon = icon;
            c.set_model_words(true, cx);
        });
        cx.notify();
    }

    /// /model (the old app's command): "/model Sonnet high" sets the model of the agent here that runs it; bare, the app's
    /// model selector opens above the composer for the thread's first agent.
    pub fn real_model_command(&mut self, arg: &str, cx: &mut Context<Self>) {
        let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) else { return };
        let agents = self.model.members.as_ref().map(|m| m.agents.clone()).unwrap_or_default();
        let Some(first) = agents.first().cloned() else {
            // /model in a thread with no agent picks one, and it joins on that model.
            return self.bring_agent(arg, cx);
        };
        match agents.iter().find_map(|a| named_model(&a.agent, arg).map(|m| (a, m))) {
            Some((a, pick)) => {
                if let Ok(s) = api.store.lock() {
                    let _ = s.set_member_model(&super::real::chat_id(id), &a.id, &pick);
                }
                self.show_agent_model(&a.id, pick.label(&a.agent));
                cx.notify();
            }
            None if arg.trim().is_empty() => {
                let me = cx.entity();
                cx.defer(move |cx| {
                    let Some(w) = cx.active_window() else { return };
                    w.update(cx, |_, window, cx| {
                        let size = window.viewport_size();
                        let at = crate::pages::foundations::composer::composer_rect(f32::from(size.width), f32::from(size.height));
                        let (target, member) = (me.clone(), first.id.to_string());
                        let on_pick: crate::pages::foundations::composer::OnPick =
                            Rc::new(move |name, _, effort, ids, _, cx| target.update(cx, |v, cx| v.set_agent_model(&member, &name, ids, effort, cx)));
                        let placement = nova_kit::overlays::Placement::new(nova_kit::overlays::Side::Top, nova_kit::overlays::Align::Start).gap(8.0);
                        crate::pages::foundations::composer::open_model_selector(at, placement, "", on_pick, None, window, cx);
                    })
                    .ok();
                });
            }
            None => nova_kit::overlays::toast(nova_kit::overlays::Toast::error(format!("No agent here runs {}.", arg.trim())), cx),
        }
    }

    /// Thread `id`'s chat, when it has one (a thread from before chats is a direct thread with its own agent), with the
    /// agents `text` calls on (`to`: the ones the person picked). A Pilot or agent the text @mentions that is not in
    /// the chat yet joins it first ("@wren" brings Wren in), and the header shows it.
    fn group_turn(&mut self, api: &Api, id: i64, text: &str, to: &[String], replying_to: Option<i64>) -> Option<GroupTurn> {
        let g = super::real::group_for_thread(api, id)?;
        let people = || g.members.iter().filter(|m| m.kind == MemberKind::Person);
        let from = people().find(|m| m.id == "me").or_else(|| people().next())?.id.clone();
        let (agents, joined) = {
            let s = api.store.lock().ok()?;
            let joined = s.join_mentioned(&g.chat.id, id, text, &from).unwrap_or_default();
            (s.chat_agents(&g.chat.id, id).ok()?, joined)
        };
        if !joined.is_empty() {
            let members = api.chat_members(g.chat.id.clone()).unwrap_or_default();
            self.model.members = Some(super::real::group_members(api, &g.chat.id, &members));
        }
        let marks: Vec<(String, Mark)> = agents.iter().map(|(m, t)| (m.id.clone(), super::real::member_mark(m, t))).collect();
        // Who the message calls: the same resolution `chat_turn_with` runs — channel calls (@all, @here with the
        // thread's day-active agents), names and picks — or the page and the backend disagree on who answers.
        let (active, reply_to, owner) = {
            let s = api.store.lock().ok()?;
            (
                s.active_members(id, nova_data::now_ms() - nova_data::sequence_core::groupchat::HERE_WINDOW_MS).unwrap_or_default(),
                replying_to.and_then(|line| message_author(&s, id, line).ok().flatten()),
                thread_owner_teammate(&s, id).ok().flatten(),
            )
        };
        let asked = callees_in(&agents, text, to, &active);
        // The same rule `chat_turn_with` applies, so the page and the backend agree on who answers.
        let asked = if asked.is_empty() && !has_mention(text) {
            let kind = g.thread.as_ref().map(|t| t.kind.as_str()).unwrap_or_default();
            implicit_callees(&agents, kind, reply_to.as_deref(), owner.as_deref(), people().count())
        } else {
            asked
        };
        // A paused Pilot cannot answer: dropped from the call and named in the line, the way core does.
        let mut paused = Vec::new();
        let callees: Vec<String> = agents
            .iter()
            .filter(|(m, _)| asked.contains(&m.id))
            .filter(|(_, t)| match nova_data::sequence_core::pilots::may_start(t) {
                Ok(()) => true,
                Err(why) => {
                    paused.push(why.clone());
                    false
                }
            })
            .map(|(m, _)| m.id.clone())
            .collect();
        let plain = agents.iter().filter(|(m, _)| member_teammate(&m.id).is_none()).map(|(m, t)| (m.id.clone(), m.name.clone(), t.agent.clone())).collect();
        let pilots = agents.iter().filter(|(m, _)| member_teammate(&m.id).is_some()).map(|(m, t)| (m.id.clone(), t.name.clone(), t.agent.clone(), t.model.clone(), t.effort.clone())).collect();
        // A call that reached nobody says why on one system line, else the post looks ignored.
        let note: Option<SharedString> = if !paused.is_empty() {
            Some(paused.join(" ").into())
        } else if callees.is_empty() {
            let names = g.members.iter().map(|m| m.name.clone()).chain(agents.iter().map(|(_, t)| t.id.clone())).collect::<Vec<_>>();
            silent_call_line(text, &names, agents.len()).map(Into::into)
        } else {
            None
        };
        Some(GroupTurn { chat: g.chat.id.clone(), from, marks, callees, plain, pilots, note })
    }

    /// A post in a handoff's thread (still-open S7b, `Api::handoff_send`): the person's line shows, the peer runs off the
    /// UI thread, and the thread is read again from the store when it has answered (or why it could not).
    fn run_handoff(&mut self, api: Arc<Api>, id: i64, text: String, cx: &mut Context<Self>) {
        let (dm, base) = (self.model.kind.direct(), self.base_mark());
        let mut b = Builder::new(dm, base);
        b.person(&mut self.model.items, text.trim(), nova_data::now_ms());
        self.model.items.push(Item::Thinking { mark: base, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] });
        cx.notify();
        let emit: seq_shell::team::MemberEmit = Arc::new(|_, _| {});
        let ui = api.clone();
        let run = seq_shell::rt::spawn(async move { ui.handoff_send(id, text, emit).await });
        cx.spawn(async move |this, cx| {
            let done = run.await.unwrap_or_else(|e| Err(e.to_string()));
            let _ = this.update(cx, |v, cx| {
                v.set_items(super::real::items_range(&api, id, dm, base, None, v.from, super::real::PAGE).map(|x| x.0).unwrap_or_default());
                if let Err(e) = done {
                    crate::pages::home::backend::fail(e, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A group chat turn: each Pilot answers in turn, its reply streamed into the thread under its own mark.
    fn run_group_turn(&mut self, api: Arc<Api>, id: i64, g: GroupTurn, text: String, cx: &mut Context<Self>) {
        let first = g.marks.iter().find(|(m, _)| g.callees.first() == Some(m)).map_or(self.base_mark(), |x| x.1);
        let label = if self.room() { working(first) } else { "Thinking".into() };
        let thinking = Item::Thinking { mark: first, state: MarkState::Thinking, label, subs: vec![] };
        let (tx, rx) = async_channel::unbounded::<(Option<String>, Msg)>();
        let sink = tx.clone();
        let last = std::sync::Mutex::new(String::new());
        // Each run's own end is not the turn's: the turn ends once every Pilot has answered.
        let emit: seq_shell::team::MemberEmit = Arc::new(move |member, ev| {
            if matches!(ev, AgentEvent::Done { .. } | AgentEvent::Exit { .. }) {
                return;
            }
            let mut last = last.lock().unwrap();
            let next = (*last != member).then(|| member.to_string());
            *last = member.to_string();
            let _ = sink.try_send((next, Msg::Ev(serde_json::to_value(&ev).unwrap_or_default())));
        });
        // A group thread with no folder works in the default one, as `run_turn` does: never in `/` (1169).
        let run = seq_shell::rt::spawn(async move {
            let end = match api.group_chat_turn(g.chat, id, g.from, text, g.callees, emit, nova_data::default_folder).await {
                Ok(_) => Msg::Ev(serde_json::json!({ "type": "done" })),
                Err(e) => Msg::Failed(e),
            };
            let _ = tx.try_send((None, end));
        });
        let stop = OnDrop(move || run.abort());
        let marks = g.marks;
        cx.defer(move |cx| announce("thread://spawned", id, cx));
        let task = cx.spawn(async move |this, cx| {
            let _stop = stop;
            // Why the turn could not run, kept over the stored reload below (a Pilot that could not start says so).
            let mut failed: Option<String> = None;
            let mut adopted = false;
            while let Ok((member, msg)) = rx.recv().await {
                if let Msg::Failed(e) = &msg {
                    failed = Some(e.clone());
                }
                if let Some(mark) = member.and_then(|m| marks.iter().find(|(id, _)| *id == m).map(|(_, mark)| *mark)) {
                    if this.update(cx, |v, cx| v.on_turn(Msg::Speaker(mark), cx)).is_err() {
                        break;
                    }
                }
                let end = match &msg {
                    Msg::Ev(v) => ends(v),
                    _ => true,
                };
                if this.update(cx, |v, cx| v.on_turn(msg, cx)).is_err() || end {
                    break;
                }
                if !adopted {
                    adopted = this.update(cx, |v, cx| v.adopt_folder(cx)).is_ok();
                }
            }
            // The channel as stored: a handoff row where a Pilot handed work on, each reply under its author. Only the
            // rows after what the thread drew are read, off the UI thread (1056); the whole thread when that is unknown.
            let read = this.update(cx, |v, cx| Self::api(cx).map(|api| (api, v.model.kind.direct(), v.base_mark(), v.model.real.as_ref().and_then(|r| r.drawn), v.from)));
            let stored = match read {
                Ok(Some((api, dm, base, drawn, from))) => {
                    let ui = api.clone();
                    cx.background_executor()
                        .spawn(async move {
                            let more = drawn.and_then(|d| super::real::items_drawn(&ui, id, dm, base, Some(d)).map(|m| (Some(d), m)));
                            // A full read draws the range "Load earlier" widened, never only the newest page (1057).
                            more.or_else(|| super::real::items_range(&ui, id, dm, base, None, from, super::real::PAGE).map(|m| (None, m)))
                        })
                        .await
                        .map(|got| (api, base, got))
                }
                _ => None,
            };
            this.update(cx, |v, cx| {
                // Where the reader is, read before the stored rows take the live ones' place.
                let at = v.end_rows();
                let mut same = None;
                if let Some((api, base, (drawn, (mut items, mut now)))) = stored {
                    let mut kept = 0;
                    let dm = v.model.kind.direct();
                    // A /btw asked live keeps its row (its question and side thread) over the stored answer's.
                    let asking: Vec<Item> = v.model.items.iter().filter(|i| matches!(i, Item::Aside { .. })).cloned().collect();
                    let answers: Vec<SharedString> = asking.iter().filter_map(|i| if let Item::Aside { answer: Some(a), .. } = i { Some(a.clone()) } else { None }).collect();
                    if let Some(d) = drawn {
                        // The list still holds what the cursor drew: nothing redrew it or took a kept item out while the
                        // rows were read (1198). Else the whole thread is read again.
                        if v.model.real.as_ref().and_then(|r| r.drawn) == Some(d) && v.model.items.len() >= d.kept() {
                            kept = d.kept();
                            let mut all = std::mem::take(&mut v.model.items);
                            now = super::real::append_drawn(&mut all, d, (items, now));
                            items = all;
                        } else {
                            (items, now) = super::real::items_range(&api, id, dm, base, None, v.from, super::real::PAGE).unwrap_or_default();
                        }
                    }
                    let plain = asking.is_empty() && failed.is_none();
                    items.retain(|i| !matches!(i, Item::Aside { thread: None, answer: Some(a), .. } if answers.iter().any(|b| b.trim() == a.trim())));
                    items.extend(asking);
                    if let Some(e) = failed.take() {
                        let mut b = Builder::new(dm, first);
                        b.event(&mut items, &serde_json::json!({ "type": "error", "message": e }), nova_data::now_ms());
                    }
                    // The rows the cursor kept are the list's own: the list hears only the rows after them change.
                    same = Some(v.swap_items(items).max(kept));
                    // What was drawn holds while nothing was added after it.
                    if let Some(r) = v.model.real.as_mut().filter(|_| plain) {
                        r.drawn = Some(now);
                    }
                }
                v.end_turn_read(at, same, cx);
            })
            .ok();
        });
        let _ = self.turn_move(TurnGo::Start { task, thinking }, cx);
    }

    pub(crate) fn base_mark(&self) -> nova_kit::icons::Mark {
        match (&self.model.pilot, &self.model.real) {
            (Some(c), _) => c.0,
            (None, Some(r)) => crate::real::agent_mark(&r.agent),
            _ => nova_kit::icons::Mark::Lead,
        }
    }

    /// Starts a turn on the thread and streams its events in (`agent`: a retry's or a switch's agent and model).
    fn run_turn(&mut self, api: Arc<Api>, id: i64, prompt: String, agent: Option<(String, Option<String>)>, cx: &mut Context<Self>) {
        let Some(r) = self.model.real.clone() else { return };
        // A retry's or a switch's agent runs at its own default effort; the thread's own model at the picked one.
        let (agent, model, effort) = match agent {
            Some((a, m)) => (a, m, None),
            None => (r.agent.clone(), r.model.clone(), self.thread_effort(cx)),
        };
        if self.live.is_none() {
            let mut b = Builder::new(self.model.kind.direct(), self.base_mark());
            b.live = true;
            self.live = Some(b);
        }
        let mark = self.base_mark();
        let thinking = Item::Thinking { mark, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] };
        let (tx, rx) = async_channel::unbounded::<Msg>();
        let sink = tx.clone();
        let emit: seq_shell::Emit = Arc::new(move |ev| sink.try_send(Msg::Ev(serde_json::to_value(&ev).unwrap_or_default())).is_ok());
        // A coding thread's or New's box runs in the box's mode.
        let mode = if self.picks_access() { box_mode(cx) } else { mode(cx) };
        // A thread with no folder works in the default one, as a first chat does in the Tauri app.
        let project = r.project.clone().or_else(|| {
            let f = nova_data::default_folder()?;
            let _ = api.thread_set_project(id, Some(f.clone()));
            Some(f)
        });
        if let Some(rr) = self.model.real.as_mut() {
            rr.project = project.clone();
        }
        self.adopt_folder(cx);
        let teammate = if self.model.kind.direct() || r.thread_id.is_none() { r.teammate.clone() } else { None };
        let open = std::sync::Arc::downgrade(&self.attached);
        seq_shell::rt::spawn(async move {
            if let Err(e) = api.run_agent(id, prompt, agent.clone(), mode, model.clone(), effort.clone(), project.clone(), None, None, teammate.clone(), emit).await {
                let _ = tx.try_send(Msg::Failed(e));
            }
            // Gap 5: this chat sends its queue when the turn ends (`end_turn`), a failed one's too; if it is
            // closed first, the back end sends it once the turn has ended, so a queued message never waits for its
            // window.
            let _ = api.queue_send_unattended(id, agent, mode, model, effort, project, teammate, move || open.strong_count() > 0).await;
        });
        cx.defer(move |cx| announce("thread://spawned", id, cx));
        let task = self.follow_flow(rx, id, cx);
        let _ = self.turn_move(TurnGo::Start { task, thinking }, cx);
    }

    /// Shows thread `id`'s live turn as its events arrive ([`Flow::wakes`]) and ends the turn after its end. The view
    /// keeps the stream too, so a run that settles first still shows what had arrived (T10).
    pub(crate) fn follow_flow(&mut self, rx: async_channel::Receiver<Msg>, id: i64, cx: &mut Context<Self>) -> gpui::Task<()> {
        let flow = Rc::new(Flow::new(rx));
        self.flow = Some(flow.clone());
        cx.spawn(async move |this, cx| {
            let exec = cx.background_executor().clone();
            let mut first = true;
            flow.wakes(|| exec.timer(nova_kit::motion::FRAME), |shown| {
                // The thread runs now: the sidebar reads its Pilot as working (B6; the start's own announce can come
                // before the run is stored as running).
                if std::mem::take(&mut first) {
                    cx.update(|cx| announce("pilots://status", id, cx));
                }
                this.update(cx, |v, cx| v.on_turn_batch(shown, cx)).is_ok()
            })
            .await;
            this.update(cx, |v, cx| v.end_turn(cx)).ok();
        })
    }

    /// One event of the demo's scripted turn (527), drawn exactly as a live event is.
    pub(super) fn demo_event(&mut self, v: Value, cx: &mut Context<Self>) {
        self.on_turn(Msg::Ev(v), cx);
    }

    /// The UI bench's stream (`--bench-ui`): `delta` takes the live turn's own path, as a provider's text does.
    pub fn bench_text(&mut self, delta: &str, cx: &mut Context<Self>) {
        if self.live.is_none() {
            let mut b = Builder::new(self.model.kind.direct(), self.base_mark());
            b.live = true;
            self.live = Some(b);
        }
        self.on_turn_batch(vec![Msg::Ev(serde_json::json!({ "type": "text", "delta": delta }))], cx);
    }

    /// A run's `usage` event says how full the context is now: the ring under a coding thread's box and in a Pilot's
    /// Details reads it. A channel's turn runs several Pilots on their own sessions, so it keeps none.
    fn note_context(&mut self, v: &serde_json::Value) {
        if self.coding || self.pilot_dm() {
            if let Some(c) = super::strip::ContextUse::of(v) {
                self.context = Some(c);
            }
        }
    }

    /// The live turn's time: its start's wall time moved on by the executor's clock, the one its wakes wait on. Its
    /// events and its wakes read one clock, so the seconds a wake shows never lag the timer that woke it (a test's
    /// clock moves both). The wall's time when no turn runs.
    pub(super) fn run_now(&self, cx: &App) -> i64 {
        match self.run_from {
            Some((at, ms)) => ms + cx.background_executor().now().saturating_duration_since(at).as_millis() as i64,
            None => nova_data::now_ms(),
        }
    }

    /// A wake of the live turn's clock: the run's work row shows the second it is in, drawn again only when its words
    /// changed. How long until its next second; `None` once no turn runs, which ends the clock.
    pub(crate) fn tick_run(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        if !self.turn.is_running() {
            return None;
        }
        let now = self.run_now(cx);
        let Some(b) = self.live.as_ref() else { return Some(Duration::from_secs(1)) };
        // A held clock (a scene render) draws the run as its events left it.
        if !nova_kit::motion::fixed_clock() {
            if let Some(ix) = b.clock(&mut self.model.items, now) {
                self.list.splice(ix..ix + 1, 1);
                cx.notify();
            }
        }
        Some(b.next_second(now))
    }

    /// Applies a drained batch of streamed events with one list splice and one `cx.notify()`.
    fn on_turn_batch(&mut self, batch: Vec<Msg>, cx: &mut Context<Self>) {
        if batch.len() == 1 {
            self.on_turn(batch.into_iter().next().unwrap(), cx);
            return;
        }
        let at = self.run_now(cx);
        let (thinking, moved) = self.take_live_row();
        let before = self.model.items.len();
        for msg in &batch {
            if let Msg::Ev(v) = msg {
                self.note_context(v);
                super::agent_menu::note(self, v, cx);
            }
        }
        let Some(mut b) = self.live.take() else { return };
        b.thinks = self.coding && !self.model.kind.direct();
        let mut speaker = None;
        let mut last_msg: Option<Msg> = None;
        for msg in batch {
            if let Msg::Ev(v) = &msg {
                if v["type"] == "failover" {
                    self.failover_note = Some(super::failover_line(v));
                }
            }
            match &msg {
                Msg::Ev(v) => b.event(&mut self.model.items, v, at),
                Msg::Failed(e) => b.event(&mut self.model.items, &serde_json::json!({ "type": "error", "message": e }), at),
                Msg::Speaker(m) => {
                    b.speak_as(*m);
                    speaker = Some(*m);
                }
            }
            last_msg = Some(msg);
        }
        self.live = Some(b);
        if let Some(last) = last_msg {
            self.finish_turn_step(thinking, speaker, &last, before, moved, cx);
        }
    }

    /// The turn's live row, taken to be put back under the turn's newest rows, and where it stood. A row drawn under it
    /// while the run went on (Nova's own thread tools write theirs as they happen) left it above them: taken only when
    /// it was last, it was never put back, and the run's line went quiet for the rest of the run.
    fn take_live_row(&mut self) -> (Option<Item>, usize) {
        match self.thinking_ix() {
            Some(ix) => (Some(self.model.items.remove(ix)), ix),
            None => (None, self.model.items.len()),
        }
    }

    fn on_turn(&mut self, msg: Msg, cx: &mut Context<Self>) {
        // The turn went on with another agent; the chat box says which (the core's own line).
        if let Msg::Ev(v) = &msg {
            if v["type"] == "failover" {
                self.failover_note = Some(super::failover_line(v));
                cx.notify();
            }
            self.note_context(v);
            super::agent_menu::note(self, v, cx);
        }
        let at = self.run_now(cx);
        let (thinking, moved) = self.take_live_row();
        let before = self.model.items.len();
        let Some(mut b) = self.live.take() else { return };
        b.thinks = self.coding && !self.model.kind.direct();
        let mut speaker = None;
        match &msg {
            Msg::Ev(v) => b.event(&mut self.model.items, v, at),
            Msg::Failed(e) => b.event(&mut self.model.items, &serde_json::json!({ "type": "error", "message": e }), at),
            Msg::Speaker(m) => {
                b.speak_as(*m);
                speaker = Some(*m);
            }
        }
        self.live = Some(b);
        self.finish_turn_step(thinking, speaker, &msg, before, moved, cx);
    }

    fn finish_turn_step(&mut self, thinking: Option<Item>, speaker: Option<nova_kit::icons::Mark>, msg: &Msg, before: usize, moved: usize, cx: &mut Context<Self>) {
        // A room hears only each Pilot's report: one quiet line at its foot says who is working. Under a report it folds
        // away (`items::trails_reply`), and it comes back for the next Pilot that works.
        let room = self.room();
        let thinking = match (room, thinking, speaker) {
            (true, None, Some(m)) => Some(Item::Thinking { mark: m, state: MarkState::Working, label: working(m), subs: vec![] }),
            (_, t, _) => t,
        };
        if let Some(Item::Thinking { mark, state, subs, .. }) = thinking {
            let mark = speaker.unwrap_or(mark);
            // #388: the mark transforms with the turn — a running step's kind is its mode, an
            // approval it waits on is waiting, an error the wince.
            let mode = match msg {
                Msg::Ev(v) => match v["type"].as_str() {
                    Some("step") if v["status"] == "running" => Some(match v["kind"].as_str() {
                        Some("search" | "web") => MarkState::Searching,
                        Some("read") => MarkState::Reading,
                        Some("edit") => MarkState::Writing,
                        Some("think") => MarkState::Thinking,
                        _ => MarkState::Working,
                    }),
                    Some("approval") => Some(MarkState::Waiting),
                    Some("error") => Some(MarkState::Error),
                    _ => None,
                },
                Msg::Failed(_) => Some(MarkState::Error),
                _ => None,
            };
            let state = mode.unwrap_or(state);
            if let (Some(mode), Some(c)) = (mode, self.model.pilot.as_mut()) {
                c.1 = mode;
            }
            // The label once repeated the step the Worked row holds, raw command and all.
            let label: SharedString = match msg {
                _ if room => working(mark),
                Msg::Ev(v) if v["type"] == "step" => "Working".into(),
                _ => "Thinking".into(),
            };
            self.model.items.push(Item::Thinking { mark, state, label, subs });
        }
        self.message_arrivals(before, cx.reduce_motion());
        // A split reply's head took work or a product: it is measured again with the newest rows.
        let touched = self.live.as_mut().and_then(|b| b.touched.take()).unwrap_or(usize::MAX);
        let from = before.saturating_sub(1).min(touched).min(moved);
        let old = (before + 1).min(self.list.item_count()) - from.min(self.list.item_count());
        // Motion spec 4.6: the tail is followed only while the reader is on it; a turn's new content
        // below a reader up the thread raises the "New messages" pill instead of a yank to the end.
        let at_end = self.follows_tail();
        self.list.splice(from..from + old, self.model.items.len() - from);
        if at_end {
            self.list.scroll_to_end();
        } else {
            self.new_below = true;
            // A reply said after a question can have gone into the turn's work, leaving fewer rows than before.
            self.new_count += self.model.items[before.min(self.model.items.len())..].iter().filter(|i| Arrival::of(i) == Arrival::Agent).count();
        }
        cx.notify();
        self.settle_switch(false, cx);
    }

    /// T10 (a reply stopped at "Hi! You're in the Personal workspace, in the Shipper c"): the run settled
    /// while its text had arrived but was not shown yet, and ending the turn there dropped the rest. The rest shows at once.
    pub(crate) fn settle_stream(&mut self, cx: &mut Context<Self>) {
        let Some(flow) = self.flow.take() else { return };
        let rest = arrived(flow.waiting());
        if !rest.is_empty() {
            self.on_turn_batch(rest, cx);
        }
    }

    /// A turn whose stream still holds `held`, arrived and not shown yet (a test standing in for a run that settled
    /// before its last events were shown).
    #[cfg(test)]
    pub(crate) fn hold_flow(&mut self, held: Vec<Value>) {
        let (tx, rx) = async_channel::unbounded::<Msg>();
        for v in held {
            let _ = tx.try_send(Msg::Ev(v));
        }
        self.flow = Some(Rc::new(Flow::new(rx)));
    }

    /// The "From your brain" card at `ix` folds or unfolds (T51: folded by default).
    pub fn toggle_brain(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(Item::Message { brain: Some(b), .. }) = self.model.items.get_mut(ix) {
            b.open = !b.open;
            self.list.splice(ix..ix + 1, 1);
            cx.notify();
        }
    }

    /// What the list needs to hear a turn's end, read before it changes anything ([`EndRows`]).
    pub(super) fn end_rows(&self) -> EndRows {
        let items = &self.model.items;
        let from = end_from(items);
        let (place, fix, key) = self.end_place();
        EndRows { from, place, going: (0..from).filter(|&i| super::items::working(&items[i])).collect(), fix, key }
    }

    /// Where the reader's top line is once the turn's end drops its thinking rows and folds a split reply's later rows
    /// into its first: the same line of the same row, its index moved up past the rows that go. A reader in a later
    /// row is left at their offset in the merged reply until the next draw measures their line ([`EndFix`]).
    fn end_place(&self) -> (Option<gpui::ListOffset>, Option<EndFix>, Option<Item>) {
        if self.follows_tail() {
            return (None, None, None);
        }
        let items = &self.model.items;
        let top = self.list.logical_scroll_top();
        let gone = |i: &Item| matches!(i, Item::Thinking { .. }) || super::real::split_tail(i);
        let (mut ix, mut offset, mut fix) = (top.item_ix.min(items.len()), top.offset_in_item, None);
        match items.get(ix) {
            Some(Item::Thinking { .. }) => offset = gpui::px(0.),
            Some(i) if super::real::split_tail(i) => {
                if let Some(head) = items[..ix].iter().rposition(|i| matches!(i, Item::Message { .. }) && !gone(i)) {
                    let mut upto: Vec<Item> = items[head..=ix].iter().filter(|i| matches!(i, Item::Message { .. })).cloned().collect();
                    super::real::merge_tails(&mut upto);
                    let ui = self.item_ui_with(ix, self.docked_question(), super::items::one_voice(items));
                    fix = upto.pop().and_then(|i| match i { Item::Message { body, .. } => Some(body), _ => None }).map(|upto| (upto, (items[ix].clone(), ui)));
                    ix = head;
                }
            }
            _ => {}
        }
        // The row the reader is on once the turn ends: past a thinking row, a reply with its split rows merged in.
        let k = (ix..items.len()).find(|&k| !matches!(items[k], Item::Thinking { .. }));
        let key = k.map(|k| {
            let mut row: Vec<Item> = std::iter::once(items[k].clone()).chain(items[k + 1..].iter().take_while(|i| super::real::split_tail(i)).cloned()).collect();
            super::real::merge_tails(&mut row);
            row.swap_remove(0)
        });
        let at = gpui::ListOffset { item_ix: ix - items[..ix].iter().filter(|i| gone(i)).count(), offset_in_item: offset };
        (Some(at), fix.map(|(upto, row)| EndFix { at, upto, row }), key)
    }

    /// The list hears a turn's end once: the rows from `from` on are replaced and the row before is measured again (its
    /// look can hang on the one after it), as are the rows `done` finished. The rows above keep their measured heights,
    /// and the reader keeps their place ([`Self::end_place`]), where a reset would forget every height and the replaced
    /// rows would take a reader in them to the range's top. A reader on the tail stays on it. `fresh` is the thread read
    /// again ([`Self::relist_from`]). The tests' way in; the app reads the rows itself (`end_turn_read`).
    #[cfg(test)]
    pub(super) fn relist(&mut self, rows: EndRows, fresh: Option<Vec<Item>>) {
        let same = fresh.map(|items| self.swap_items(items));
        self.relist_from(rows, same)
    }

    /// [`Self::relist`] once the rows were read again from the store, their first `same` the rows the list holds. A
    /// reader at or past them stays on their row found again among the new rows (by its words, [`same_row`]); one whose
    /// row is gone (a step folded into the reply) goes to the end.
    fn relist_from(&mut self, rows: EndRows, same: Option<usize>) {
        let EndRows { mut from, mut place, going, mut fix, key } = rows;
        if let Some(same) = same {
            from = from.min(same);
            if let Some(p) = place.filter(|p| p.item_ix >= same) {
                let found = key.and_then(|key| self.model.items.iter().skip(same).position(|i| same_row(&key, i))).map(|j| same + j);
                place = found.map(|j| gpui::ListOffset { item_ix: j, ..p });
                fix = fix.filter(|_| found.is_some()).map(|f| EndFix { at: gpui::ListOffset { item_ix: found.unwrap_or_default(), ..f.at }, ..f });
            }
        }
        let (now, old) = (self.model.items.len(), self.list.item_count());
        let from = from.min(now).min(old);
        // A row still arriving from `from` on is not the row there now (the merged reply would fade in again).
        self.settle_arrivals(from);
        if from < old || now > old {
            self.list.splice(from..old, now - from);
            if from > 0 {
                self.list.remeasure_items(from - 1..from);
            }
        }
        for ix in going.into_iter().filter(|&ix| ix < from) {
            self.list.remeasure_items(ix..ix + 1);
        }
        match place {
            Some(p) => self.list.scroll_to(p),
            None => self.list.scroll_to_end(),
        }
        // A second turn end before the draw leaves the reader where the first put them: its measure still stands.
        let kept = self.end_fix.take().filter(|f| place == Some(f.at));
        self.end_fix = fix.or(kept);
    }

    /// The draw after a turn's end that left a reader in a split reply's later row ([`EndFix`]): laid out ahead of the
    /// list and as wide (no height, in the list's column), it measures where their line sits in the merged reply and puts the list there before the list is drawn.
    /// Nothing moves when the list has moved since.
    pub(super) fn end_probe(&self, cx: &mut Context<Self>) -> Option<impl gpui::IntoElement> {
        use gpui::Styled;
        let fix = self.end_fix.as_ref()?;
        // The merged reply as it is now, cut to the words up to the end of the reader's row (no "From your brain" card).
        let mut upto = self.model.items.get(fix.at.item_ix).filter(|i| matches!(i, Item::Message { .. }))?.clone();
        if let Item::Message { body, brain, .. } = &mut upto {
            (*body, *brain) = (fix.upto.clone(), None);
        }
        let ui = self.item_ui_with(fix.at.item_ix, self.docked_question(), super::items::one_voice(&self.model.items));
        let (at, (row, row_ui)) = (fix.at, fix.row.clone());
        let (view, list) = (cx.entity(), self.list.clone());
        let probe = gpui::canvas(
            move |bounds, window, cx| {
                view.update(cx, |v, _| v.end_fix = None);
                // The probe is as wide as the list this draw, so a resize since the turn's end is measured at the new
                // width.
                let w = bounds.size.width;
                if list.logical_scroll_top() != at || w <= gpui::px(0.) {
                    return;
                }
                // As the list lays out its rows: its width, as tall as they are.
                let space = gpui::size(gpui::AvailableSpace::Definite(w), gpui::AvailableSpace::MinContent);
                let tall = |n: u64, item: &Item, ui: &super::items::ItemUi, window: &mut Window, cx: &mut App| {
                    window.with_id(gpui::ElementId::NamedInteger("turn-end-probe".into(), n), |window| super::items::render(item, ui, &view, window, cx).layout_as_root(space, window, cx).height)
                };
                let y = tall(0, &upto, &ui, window, cx) - tall(1, &row, &row_ui, window, cx) + at.offset_in_item;
                list.scroll_to(gpui::ListOffset { item_ix: at.item_ix, offset_in_item: y.max(gpui::px(0.)) });
            },
            |_, _, _, _| {},
        );
        Some(probe.w_full().h(gpui::px(0.)))
    }

    /// The turn ended: the thinking row goes, running steps stop, and the next queued message is sent.
    pub(crate) fn end_turn(&mut self, cx: &mut Context<Self>) {
        let at = self.end_rows();
        self.end_turn_read(at, None, cx)
    }

    /// [`Self::end_turn`] with `at` read before the turn's rows changed: `same` when the rows were already read again
    /// from the store (a group turn's end), their first `same` the rows the list holds.
    fn end_turn_read(&mut self, at: EndRows, same: Option<usize>, cx: &mut Context<Self>) {
        if self.turn_move(TurnGo::End(TurnRest::Done), cx).is_err() {
            if same.is_some() {
                self.relist_from(at, same);
            }
            return;
        }
        // The streamed reply's rows are one message again (copy, quote and reactions take all of it).
        super::real::merge_tails(&mut self.model.items);
        self.adopt_folder(cx);
        let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) else { return self.relist_from(at, same) };
        if let Some((_, prompt, made)) = self.name_after.take().filter(|n| n.0 == id) {
            self.name_thread(api.clone(), id, prompt, last_reply(&self.model.items), made, cx);
        }
        // What the turn recalled shows on its last reply ("From your brain"), and the ask it confirmed in the tray.
        super::real::attach_brain(&mut self.model.items, super::real::brain_of(&api, id));
        // The setup thread (T44): the picked agent's setup is brought, then the next step's card.
        let data = nova_data::data_dir(cx).unwrap_or_else(std::env::temp_dir);
        let fresh = crate::pages::settings::setup::after_turn(&api, id, &crate::pages::settings::setup::home(cx), &data, crate::pages::settings::setup::folder(cx).as_deref()).then(|| {
            let (dm, base) = (self.model.kind.direct(), self.base_mark());
            super::real::items_range(&api, id, dm, base, None, self.from, super::real::PAGE).map(|x| x.0).unwrap_or_default()
        });
        let same = match fresh {
            Some(items) => Some(same.unwrap_or(usize::MAX).min(self.swap_items(items))),
            None => same,
        };
        self.relist_from(at, same);
        self.reload_goal(cx);
        // The store settles the thread just after the last event: take the next queued message once it is idle.
        cx.spawn(async move |this, cx| {
            let mut settled = false;
            // A stopped run (Steer) can take seconds to settle: poll while it is busy, then 8 more ticks once idle.
            let mut idle = 0;
            // The settle writes a limited turn's resume_at a tick after its status flips: read until it lands (114).
            let mut resume_noted = false;
            for _ in 0..240 {
                if idle >= 8 {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(250)).await;
                // Settled: the sidebar reads its Pilot as Idle again (B6).
                let busy = api.store.lock().ok().and_then(|s| s.thread(id).ok().flatten()).is_some_and(|t| crate::real::busy(&t));
                if !busy && !std::mem::replace(&mut settled, true) {
                    cx.update(|cx| announce("pilots://status", id, cx));
                }
                this.update(cx, |v, cx| v.settle_switch(!busy, cx)).ok();
                if !busy {
                    idle += 1;
                    if !resume_noted {
                        let at = api.turn_next_get(id).ok().and_then(|n| n.resume_at);
                        if let Some(at) = at {
                            resume_noted = true;
                            this.update(cx, |v, cx| v.resume_notice(at, cx)).ok();
                        }
                    }
                }
                // A chat closed meanwhile takes nothing from the queue: the back end sends it (gap 5), where a message
                // taken here would have nowhere to go.
                let Ok(reply) = this.update(cx, |v, _| last_reply(&v.model.items)) else { continue };
                if let Ok(Some(next)) = api.queue_after_turn(id, &reply) {
                    // A message the app queued (a fix turn, a lead's wake) is sent held, never as the person's.
                    if let (false, Some(who)) = (next.auto, next.who.clone()) {
                        let _ = api.send_held(id, next.text, who, next.origin);
                        return;
                    }
                    this.update(cx, |v, cx| if next.auto { v.auto_continue(next.turn, cx) } else { v.real_send(next.text, vec![], cx) }).ok();
                    return;
                }
            }
        })
        .detach();
    }

    /// T56: a queued message's pill: Steer now puts it first and stops the turn (its end sends it), Auto sends it after
    /// the turn and lets the Pilot go on; Queue keeps it as it is.
    pub fn send_queued(&mut self, i: usize, verb: seq_shell::chat::SendVerb, cx: &mut Context<Self>) {
        let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) else { return };
        let Some(q) = self.model.real.as_ref().and_then(|r| r.queue_ids.get(i).copied()) else { return };
        if verb == seq_shell::chat::SendVerb::Queue {
            return;
        }
        // The row itself goes first, so a message the app queued (a lead's wake) keeps who queued it and its run.
        if let Err(e) = api.queue_send_queued(id, q, verb) {
            nova_kit::overlays::toast(nova_kit::overlays::Toast::error(e.to_string()), cx);
            return;
        }
        self.reload_goal(cx);
        if verb == seq_shell::chat::SendVerb::Steer {
            self.end_turn(cx);
        }
    }

    /// An Auto turn (autonomy-2): the continue prompt runs as the Pilot's own, shown as one quiet row, never as the
    /// person's message.
    pub(crate) fn auto_continue(&mut self, n: u32, cx: &mut Context<Self>) {
        let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) else { return };
        let mut b = Builder::of_thread(&api, id, self.model.kind.direct(), self.base_mark());
        b.continuing(&mut self.model.items, n);
        b.live = true;
        self.live = Some(b);
        self.list.reset(self.model.items.len());
        self.run_turn(api, id, seq_shell::chat::AUTO_CONTINUE.into(), None, cx);
    }

    /// A turn the usage limit ended runs again at `at` (114): one notice row under the thread, drawn
    /// by the same notice a pause shows, whose Cancel clears the stored resume (its switch is none).
    pub(crate) fn resume_notice(&mut self, at: i64, cx: &mut Context<Self>) {
        let Some(agent) = self.model.real.as_ref().map(|r| r.agent.clone()) else {
            return;
        };
        self.push(
            Item::Message {
                who: Who::Pilot(crate::real::agent_mark(&agent)),
                time: super::real::time_label(nova_data::now_ms()),
                body: vec![],
                chip: None,
                brain: None,
                replies: None,
                error: None,
                rate_limit: Some(RateLimit {
                    title: format!(
                        "{} hit its usage limit",
                        nova_data::sequence_core::failover::agent_label(&agent)
                    )
                    .into(),
                    body: format!("Resumes at {}.", super::real::time_label(at)).into(),
                    resume: "Cancel".into(),
                    switch_to: "".into(),
                }),
                work: None,
                products: vec![],
                joined: false,
                id: None,
                reactions: vec![],
                quote: None,
            },
            cx,
        );
    }

    /// Stop: the thread's run ends where it is.
    pub fn real_stop(&mut self, cx: &mut Context<Self>) {
        if let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) {
            let _ = api.auto_stop(id);
            api.stop_agent(id, None);
        }
        self.end_turn(cx);
    }

    /// /btw: a side thread answers from the conversation so far, read-only (it researches, it does not build); the
    /// running turn keeps going. In a channel the Pilot it names answers, and its answer is posted for the people there.
    pub fn real_aside(&mut self, question: String, cx: &mut Context<Self>) {
        let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) else { return };
        let agents = api.store.lock().ok().and_then(|s| s.chat_agents(&nova_data::sequence_core::groupchat::chat_id_of(id), id).ok()).unwrap_or_default();
        let named = callees(&agents, &question, &[]).into_iter().next().and_then(|m| agents.iter().find(|(x, _)| x.id == m).cloned());
        let mark = named.as_ref().map_or(self.base_mark(), |(m, t)| super::real::member_mark(m, t));
        let mate = named.as_ref().and_then(|(m, t)| member_teammate(&m.id).map(|_| t.id.clone()));
        let author = named.map(|(m, _)| m.id);
        let aside = match api.turn_aside(id, &question) {
            Ok(a) => a,
            Err(e) => {
                self.push(Item::Aside { mark, question: question.into(), answer: Some(e.message.into()), thread: None }, cx);
                return;
            }
        };
        self.push(Item::Aside { mark, question: question.clone().into(), answer: None, thread: Some(aside.side_thread_id) }, cx);
        let (tx, rx) = async_channel::unbounded::<Value>();
        let emit: seq_shell::Emit = Arc::new(move |ev| tx.try_send(serde_json::to_value(&ev).unwrap_or_default()).is_ok());
        let side = aside.side_thread_id;
        let role = aside.readonly.then(|| "research".to_string());
        let runner = api.clone();
        seq_shell::rt::spawn(async move {
            let _ = runner.run_agent(side, aside.prompt, aside.agent, Mode::Ask, aside.model, None, None, Some(true), role, mate, emit).await;
        });
        cx.spawn(async move |this, cx| {
            let mut answer = String::new();
            while let Ok(v) = rx.recv().await {
                if v["type"] == "text" {
                    answer.push_str(v["delta"].as_str().unwrap_or_default());
                } else if ends(&v) {
                    break;
                }
            }
            let answer = answer.trim().to_string();
            if author.is_some() && !answer.is_empty() {
                if let Ok(s) = api.store.lock() {
                    let _ = s.add_message_by(id, "assistant", "aside", &answer, author.as_deref());
                }
            }
            this.update(cx, |v, cx| {
                // Found by its side thread: the channel may have been read back since it was asked.
                let item = Item::Aside { mark, question: question.into(), answer: Some(answer.into()), thread: Some(side) };
                match v.model.items.iter().position(|i| matches!(i, Item::Aside { thread: Some(t), .. } if *t == side)) {
                    Some(ix) => v.replace(ix, item, cx),
                    None => v.push(item, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// A form field's question at `ix`: its card id, its type and its id (`data::FORM_TAG`).
    pub(super) fn form_field(&self, ix: usize) -> Option<(String, String, String)> {
        let Some(Item::PilotLine { question: Some(q), .. }) = self.model.items.get(ix) else { return None };
        let mut p = q.other.strip_prefix(super::data::FORM_TAG)?.splitn(3, ':');
        Some((p.next()?.into(), p.next()?.into(), p.next()?.into()))
    }

    /// A several-picks field's choice, on or off.
    pub fn form_toggle(&mut self, ix: usize, choice: String, cx: &mut Context<Self>) {
        let said = self.form_said.entry(ix).or_default();
        match said.iter().position(|c| *c == choice) {
            Some(at) => drop(said.remove(at)),
            None => said.push(choice),
        }
        cx.notify();
    }

    /// Send on a form's page: a short-text field takes the chat box's words; the next field with no answer shows; with
    /// every field answered the form is stored as one answer and said as the person's message, so the turn goes on.
    pub fn form_send(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some((ask, kind, _)) = self.form_field(ix) else { return };
        if kind == "text" && self.form_said.get(&ix).is_none_or(|s| s.is_empty()) {
            let typed = self.composer.read(cx).text(cx).trim().to_string();
            self.form_said.insert(ix, vec![typed]);
            self.composer.update(cx, |c, cx| c.set_text("", cx));
        }
        self.form_said.retain(|_, said| said.iter().any(|s| !s.is_empty()));
        let answered = |v: &Self, i: usize| v.answers.contains_key(&i) || v.form_said.contains_key(&i);
        if !answered(self, ix) {
            return;
        }
        let run = super::items::questions(&self.model.items, ix).unwrap_or(ix..ix + 1);
        let fields: Vec<usize> = run.clone().filter(|&i| self.form_field(i).is_some_and(|f| f.0 == ask)).collect();
        if let Some(&next) = fields.iter().find(|&&i| !answered(self, i)) {
            self.pages.insert(run.start, next);
            self.refresh_questions(ix);
            return cx.notify();
        }
        let (mut answers, mut said) = (serde_json::Map::new(), vec![]);
        for &i in &fields {
            let (Some(Item::PilotLine { question: Some(q), .. }), Some((_, kind, id))) = (self.model.items.get(i), self.form_field(i)) else { return };
            let own = self.form_said.get(&i).cloned().unwrap_or_default();
            let pick = self.answers.get(&i).and_then(|&at| q.options.get(at)).map(|o| o.0.to_string()).unwrap_or_default();
            let (value, text) = match kind.as_str() {
                "toggle" => (Value::Bool(self.answers.get(&i) == Some(&0)), pick),
                "picks" => {
                    let on: Vec<String> = q.options.iter().map(|o| o.0.to_string()).filter(|o| own.contains(o)).collect();
                    (serde_json::json!(on), on.join(", "))
                }
                "text" => (Value::String(own.concat()), own.concat()),
                // A pick answered in the person's own words (the Ask tray's chat box) takes them in place of a choice.
                _ if !own.is_empty() => (Value::String(own.concat()), own.concat()),
                _ => (Value::String(pick.clone()), pick),
            };
            answers.insert(id, value);
            said.push((i, format!("{}: {text}", q.title), text));
        }
        let (Some(api), Some(thread)) = (Self::api(cx), self.real_thread()) else { return };
        // A stored form's card is a message id. A vendor CLI's own question waits as an approval: its answers go back
        // to the CLI as the tool's result and nothing is said as the person.
        let card = ask.parse::<i64>();
        let stored = match card {
            Ok(card) => api.store.lock().map_err(|e| e.to_string()).and_then(|s| s.form_answer(thread, card, &Value::Object(answers), "me")),
            Err(_) if api.answer_pending(thread, &ask, &Value::Object(answers)) => Ok(0),
            Err(_) => Err("That question is no longer open: its run ended.".to_string()),
        };
        if let Err(e) = stored {
            return crate::pages::home::backend::fail(e, cx);
        }
        for (i, _, text) in &said {
            let (pick, own) = (self.answers.remove(i), self.form_said.remove(i));
            if let Some(Item::PilotLine { question: Some(q), .. }) = self.model.items.get_mut(*i) {
                if own.is_some() {
                    q.options = vec![(text.clone().into(), false)];
                }
                q.picked = pick.or(Some(0));
            }
        }
        self.pages.remove(&run.start);
        self.refresh_questions(ix);
        if card.is_ok() {
            self.real_send(said.into_iter().map(|s| s.1).collect::<Vec<_>>().join("\n"), vec![], cx);
        } else {
            cx.notify();
        }
    }

    /// An approval asked during the turn, answered from its card: Allow, Always allow or Deny.
    pub fn real_approve(&mut self, ix: usize, option: usize, cx: &mut Context<Self>) -> bool {
        // A walk-away run's plan or result card: Build it, Open diff, Merge, Discard.
        if let Some(done) = self.leave_pick(ix, option, cx) {
            return done;
        }
        let Some(Item::PilotLine { question: Some(q), .. }) = self.model.items.get(ix) else { return false };
        let Some(api) = Self::api(cx) else { return false };
        // A Pilot's `approval_ask` or `settings_change` card: store the pick, and if it is a guarded settings card
        // approved by the person, apply it immediately (so it still works even after the MCP tool's wait timed out).
        if let Some(ask) = q.other.strip_prefix(nova_data::sequence_core::threadtools::ASK_TAG).and_then(|a| a.parse::<i64>().ok()) {
            let (Some(id), Some(pick)) = (self.real_thread(), q.options.get(option).map(|o| o.0.to_string())) else { return false };
            let (stored, applied_ws) = api
                .store
                .lock()
                .map(|s| {
                    let ok = s.card_answer(id, ask, &pick, "me").is_ok();
                    let applied = if ok {
                        s.apply_approved_settings_card(id, ask).ok().flatten()
                    } else {
                        None
                    };
                    (ok, applied)
                })
                .unwrap_or((false, None));
            if let Some(applied) = applied_ws {
                if let Some(live) = api.live.get() {
                    live.settings_changed_elsewhere(applied["workspace"].as_str());
                }
            }
            if stored {
                if let Some(Item::PilotLine { question: Some(q), .. }) = self.model.items.get_mut(ix) {
                    for (i, o) in q.options.iter_mut().enumerate() {
                        o.1 = i == option;
                    }
                    q.other = "".into();
                    q.picked = Some(option);
                }
                self.refresh_questions(ix);
                cx.notify();
            }
            return stored;
        }
        // A stored card (setup's steps, a failed bring's Retry) is answered as a message, not an approval.
        if q.other.is_empty() || q.other.starts_with(crate::pages::settings::setup::TAG) || q.other.as_ref() == crate::pages::settings::setup::RETRY {
            return false;
        }
        // By the pill's word, never its place: a word the hub does not know is a Deny (full auto keeps no rule, so no
        // card offers Always allow).
        let decision = match q.options.get(option).map(|o| o.0.as_ref()) {
            Some("Allow" | "Approve") => Decision::Allow,
            _ => Decision::Deny,
        };
        if !api.respond_approval(q.other.to_string(), decision) {
            let run = super::items::questions(&self.model.items, ix).unwrap_or(ix..ix + 1);
            self.cut_drawn(ix);
            self.model.items.remove(ix);
            self.list.splice(run.clone(), run.len() - 1);
            crate::pages::home::backend::fail("That question is no longer open: its run ended.", cx);
            cx.notify();
            return true;
        }
        if let Some(Item::PilotLine { question: Some(q), .. }) = self.model.items.get_mut(ix) {
            q.other = "".into();
            q.picked = Some(option);
        }
        self.refresh_questions(ix);
        // T11: the answer is a quiet line in the turn's track.
        if super::real::fold_work(&mut self.model.items) {
            self.list.reset(self.model.items.len());
        }
        cx.notify();
        true
    }

    /// Retry a failed turn as the person sent it, on the switched model if one was picked.
    pub fn real_retry(&mut self, cx: &mut Context<Self>) {
        let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) else { return };
        match api.turn_retry(id) {
            Ok(r) => {
                let mut b = Builder::new(self.model.kind.direct(), self.base_mark());
                b.live = true;
                self.live = Some(b);
                self.run_turn(api, id, r.prompt, Some((r.agent, r.model)), cx);
            }
            Err(e) => crate::pages::home::backend::fail(e.message, cx),
        }
    }

    /// The model and effort picked in the composer: the thread's next turns run on them (`turn_switch_model`; the
    /// effort rides with each turn's run).
    /// "Agent default" from the model menu (`model`: the name of the model it runs): the thread's pick is
    /// cleared, so its turns pass no model argument, and the icon shows that model muted.
    pub fn pick_agent_default(&mut self, _agent: SharedString, model: SharedString, cx: &mut Context<Self>) {
        let id = model_ids(&model).map(|i| i.0).or_else(|| self.model.real.as_ref().map(|r| r.agent.clone()));
        let icon = nova_kit::catalog::model_icon(&model).unwrap_or("");
        self.model.model = model.clone();
        self.model.model_icon = icon;
        if let Some(r) = self.model.real.as_mut() {
            if let Some(a) = &id {
                r.agent = a.clone();
            }
            r.model = None;
            r.effort = None;
        }
        self.composer.update(cx, |c, cx| {
            c.config.model = model.clone();
            c.config.model_icon = icon;
            c.set_chip_muted(true, cx);
        });
        if let (Some(api), Some(thread), Some(agent)) = (Self::api(cx), self.real_thread(), id) {
            if let Err(e) = api.turn_clear_model(thread, &agent) {
                crate::pages::home::backend::fail(e.message, cx);
            }
        }
        cx.notify();
    }

    /// `ids`: the picked row's own agent and model id; `None` (a name typed or kept) maps `name` to one.
    pub fn real_switch(&mut self, name: &str, ids: Option<(String, String)>, effort: usize, cx: &mut Context<Self>) {
        let current = self.model.real.as_ref().and_then(|r| r.model.as_deref().map(|m| (r.agent.as_str(), m)));
        // A custom model (Settings > Providers) re-picked without its ids: the current one when it reads `name`.
        let custom = || {
            use crate::pages::settings::providers::{custom_model, custom_named};
            current.and_then(|(a, m)| custom_model(a, m)).filter(|c| c.name == name).or_else(|| custom_named(name)).map(|c| (c.kind, c.id))
        };
        let Some((agent, model)) = ids.clone().or_else(|| model_ids_from(name, current)).or_else(custom) else { return };
        let effort = effort_id(name, effort);
        // A Pilot's direct thread runs on the Pilot's own model and effort (seq-shell `direct_turn`), so the
        // composer's pick saves to its profile, as the header's Runs on chip does.
        let pilot = self.model.real.as_ref().filter(|_| self.model.kind.direct()).and_then(|r| r.teammate.clone().map(|t| (t, r.thread_id)));
        if let (Some(api), Some((pilot, thread))) = (Self::api(cx), pilot) {
            if let Err(e) = super::dm::save(&api, &pilot, thread, &ids.map_or_else(|| super::dm::Change::Model(name.to_string().into(), effort.clone()), |ids| super::dm::Change::ModelIds(name.to_string().into(), ids, effort.clone()))) {
                crate::pages::home::backend::fail(e, cx);
            }
            // The view takes the saved ids (the store's own resolution), so its menus never open on stale ones.
            let saved = api.teammates_list(None).ok().and_then(|ts| ts.into_iter().find(|t| t.id == pilot));
            if let (Some(t), Some(r)) = (saved, self.model.real.as_mut()) {
                if let Some(m) = t.model {
                    r.agent = t.agent;
                    r.model = Some(m);
                    r.effort = effort;
                }
            }
            return;
        }
        if let Some(r) = self.model.real.as_mut() {
            r.agent = agent.clone();
            r.model = Some(model.clone());
            r.effort = effort.clone();
        }
        if let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) {
            if let Err(e) = api.turn_switch_model(id, &agent, &model, effort.as_deref()) {
                crate::pages::home::backend::fail(e.message, cx);
            }
        }
    }

    /// The effort the thread's own turns run at: the one picked in this session, else the one stored with the thread's
    /// model switch (`turn_next`), so a reopened thread keeps it.
    pub(crate) fn thread_effort(&self, cx: &App) -> Option<String> {
        let r = self.model.real.as_ref()?;
        r.effort.clone().or_else(|| {
            let (api, id) = (Self::api(cx)?, r.thread_id?);
            super::switch::read();
            api.turn_next_get(id).ok().filter(|n| n.model == r.model).and_then(|n| n.effort)
        })
    }

    /// Goal and queue edits from the tray and the composer.
    pub fn real_goal(&mut self, op: GoalOp, cx: &mut Context<Self>) {
        let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) else { return };
        let r = self.model.real.clone().unwrap_or_else(|| unreachable!());
        let res = match op {
            GoalOp::Set(title) => api.goal_set(id, &title, vec![]).map(|_| ()),
            GoalOp::Pause(p) => r.goal_id.map(|g| api.goal_pause(g, p).map(|_| ())).unwrap_or(Ok(())),
            GoalOp::Stop => r.goal_id.map(|g| api.goal_stop(g).map(|_| ())).unwrap_or(Ok(())),
            GoalOp::Queue(text) => api.queue_add(id, &text).map(|_| ()),
            GoalOp::Edit(i, text) => r.queue_ids.get(i).map(|q| if text.is_empty() { api.queue_remove(*q).map(|_| ()) } else { api.queue_edit(*q, &text).map(|_| ()) }).unwrap_or(Ok(())),
            GoalOp::Remove(i) => r.queue_ids.get(i).map(|q| api.queue_remove(*q).map(|_| ())).unwrap_or(Ok(())),
            GoalOp::Move(from, to) => {
                let mut ids = r.queue_ids.clone();
                if from < ids.len() {
                    let x = ids.remove(from);
                    ids.insert(to.min(ids.len()), x);
                }
                api.queue_reorder(id, &ids).map(|_| ())
            }
        };
        if let Err(e) = res {
            crate::pages::home::backend::fail(e.message, cx);
        }
        self.reload_goal(cx);
    }

    /// Back-end events for this thread: its goal or queue changed, or its run settled.
    /// F7 (no thinking showed inside the sub-thread): a run this view did not start (a
    /// sub-thread's agent, `seq-shell` live) streams on the bus. The view draws it on the live track its own turns use,
    /// and the stored thread once it ends. Events that show nothing start nothing.
    fn follow(&mut self, v: &Value, cx: &mut Context<Self>) {
        let shows = |k: &str| v[k].as_str().is_some_and(|x| !x.trim().is_empty());
        // A thread another of the person's computers runs: its channel's end makes the window read the thread again
        // even before anything showed, so the rows of a run it shows next wait for that run's end (`peers/env.rs`).
        match v["type"].as_str() {
            Some("done" | "exit") if self.following || Self::api(cx).zip(self.real_thread()).is_some_and(|(api, id)| super::real::ui_read(&api, |s| s.thread_owner(id).ok().flatten().is_some())) => {
                self.following = false;
                self.live = None;
                self.reload_items(cx);
            }
            Some("text") if shows("delta") => self.follow_event(v, cx),
            Some("step") if shows("label") || shows("target") => self.follow_event(v, cx),
            Some("artifact" | "error") => self.follow_event(v, cx),
            _ => {}
        }
    }

    fn follow_event(&mut self, v: &Value, cx: &mut Context<Self>) {
        if !self.following || self.live.is_none() {
            self.following = true;
            let base = self.base_mark();
            let mut b = Builder::new(self.model.kind.direct(), base);
            b.live = true;
            self.live = Some(b);
            self.model.items.push(Item::Thinking { mark: base, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] });
            self.list.reset(self.model.items.len());
        }
        self.on_turn(Msg::Ev(v.clone()), cx);
    }

    /// A thread another of the person's computers runs, shown live here, whose computer went off (`peers/env.rs`):
    /// what its run showed stays, and the live row under it says so in one line.
    fn off_line(&mut self, id: i64, cx: &mut Context<Self>) {
        let (Some(api), Some(ix)) = (Self::api(cx), self.thinking_ix().filter(|_| self.following)) else { return };
        let Some(t) = super::real::ui_read(&api, |s| s.thread(id).ok().flatten()) else { return };
        if crate::real::with_live_status(&api, vec![t]).first().is_none_or(|t| t.status != seq_shell::peers::env::OFF) {
            return;
        }
        let name = crate::computers::elsewhere_of_thread(&api, id).unwrap_or_else(|| "That computer".into());
        self.model.items[ix] = Item::System(format!("{name} is off.").into());
        cx.notify();
    }

    pub(crate) fn on_app_event(&mut self, ev: &AppEvent, cx: &mut Context<Self>) {
        if ev.topic == super::PROVIDERS_CHANGED {
            return self.reread_start_model(cx);
        }
        let Some(id) = self.real_thread() else { return };
        // A walk-away run's plan card names its chat one level down.
        if ev.topic == "leave://plan" && ev.payload["leave_plan"]["thread_id"].as_i64() == Some(id) {
            return self.reload_items(cx);
        }
        // A sub-thread of this Pilot's moved (`thread://child`) or ended: the Details block and the Worked row's step show it live
        // (`child_pulse` is the one reader).
        if ev.topic == "thread://child" && ev.payload["parent"].as_i64() == Some(id) {
            return self.child_pulse(&ev.payload, cx);
        }
        if ev.topic == "thread://report" {
            if let Some(child) = ev.payload["thread_id"].as_i64().filter(|c| *c != id) {
                if super::real::child_ended(&mut self.model.items, child) {
                    cx.notify();
                }
                if self.details_live.remove(&child).is_some() || self.details_subthreads.iter().any(|r| r.thread == Some(child)) {
                    return self.refresh_subthreads(cx);
                }
            }
        }
        if ev.topic == seq_shell::peers::env::LIVE_EVENT {
            return self.off_line(id, cx);
        }
        if ev.payload["thread_id"].as_i64() != Some(id) {
            return;
        }
        match ev.topic.as_str() {
            // Its result card landed: the thread is read again, so the card and its pills are drawn.
            "bots://result" => self.reload_items(cx),
            "goal://changed" | "queue://changed" => self.reload_goal(cx),
            "thread://renamed" => {
                if let Some(title) = ev.payload["title"].as_str() {
                    self.rename_room(title, cx);
                }
            }
            // A run this view is not streaming (a guest's Pilot on the owner's open thread, peers/commands.rs) asked
            // an approval: the hub holds it, and the thread is read again so its card is drawn now, not on reopen. This
            // view's own run draws its approvals from its stream.
            "thread://event" if ev.payload["event"]["type"].as_str() == Some("approval") && !self.turn.is_running() => self.reload_items(cx),
            "thread://event" if !self.turn.is_running() => self.follow(&ev.payload["event"], cx),
            // Sequence's own thread tools wrote rows (`seqd mcp thread`, Nova MCP slice 2): drawn now, no reopen.
            "thread://tools" => {
                let Some(api) = Self::api(cx) else { return };
                let (after, upto) = (ev.payload["after"].as_i64().unwrap_or_default(), ev.payload["upto"].as_i64().unwrap_or_default());
                let base = self.base_mark();
                super::real::tool_rows_after(&api, id, &mut self.model.items, base, after, upto);
                // A tool may have set the thread's goal (`goal_set`): the tray reads it again.
                self.reload_goal(cx);
                // A live reply's next words start a line of their own after the rows.
                if let Some(b) = self.live.as_mut() {
                    let speaker = b.speaker;
                    b.speak_as(speaker);
                }
                self.list.reset(self.model.items.len());
                cx.notify();
            }
            "thread://settlement" => {
                if self.turn.is_running() {
                    self.settle_stream(cx);
                    self.end_turn(cx);
                }
                if let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) {
                    if let Some(item) = super::real::receipt_item(&api, id) {
                        // The receipt sums the whole log: the one under an older turn goes. The list hears only that
                        // row leave, so the reader keeps their place (and a turn end's pending measure, `end_probe`).
                        while let Some(ix) = self.model.items.iter().rposition(|i| matches!(i, Item::Receipt(_))) {
                            self.model.items.remove(ix);
                            self.list.splice(ix..ix + 1, 0);
                            if let Some(f) = self.end_fix.as_mut().filter(|f| f.at.item_ix > ix) {
                                f.at.item_ix -= 1;
                            }
                        }
                        self.push(item, cx);
                    }
                }
            }
            _ => {}
        }
    }
}

/// The first plain agent `g` calls on that has no model in its chat, as the card asking one; on the way, every member it
/// calls gets the model the default-model order picks (`default_model`) kept in the store: one `text` names, a Pilot's
/// own, Settings' default for its agent (thread `thread`'s workspace's, else Main's). `text` is the sender's own words
/// only, never the room's history or a reply's quote. No label shows a room member's model before the send, so a plain agent with
/// none of these gets the card; a Pilot starts on its agent's first model (it knows what it runs on). It takes the store,
/// so Start runs it off the UI thread.
fn missing_model(api: &Api, thread: i64, g: &GroupTurn, text: &str) -> Option<ModelPick> {
    use nova_data::sequence_core::groupchat::{default_model, settings_model, ModelAsk, Pinned};
    let s = api.store.lock().ok()?;
    let reg = Api::list_models();
    let settings = settings_model(&s, Some(thread));
    let pick = |agent: &str, own: Option<MemberModel>| {
        let pinned = named_model(agent, text).map_or(Pinned::None, Pinned::Model);
        let ask = ModelAsk { agent: Some(agent), pinned, pilot: own, settings: settings.clone(), kept: None, added: &[], shown: false };
        default_model(&ask, &reg).map(|(_, m)| m)
    };
    for (member, name, agent) in g.plain.iter().filter(|(m, ..)| g.callees.contains(m)) {
        if s.member_model(&g.chat, member).is_some() {
            continue;
        }
        // 363: a real provider called with no model gets the card (which model and effort, then Start), never a silent
        // default; a cell of the router's table is not one either.
        match pick(agent, None) {
            Some(m) => {
                let _ = s.set_member_model(&g.chat, member, &m);
            }
            None => return Some(card(member, name, agent)),
        }
    }
    // A Pilot keeps what it starts on in the chat, so later calls start at once.
    for (member, name, agent, own, effort) in g.pilots.iter().filter(|(m, ..)| g.callees.contains(m)) {
        if s.member_model(&g.chat, member).is_some() {
            continue;
        }
        let own = own.clone().map(|model| MemberModel { model, effort: effort.clone() });
        if let Some(m) = pick(agent, own) {
            let _ = s.set_member_model(&g.chat, member, &m);
            continue;
        }
        // A Pilot already knows what it runs on: no card, its agent's default (the first listed).
        match pilot_card(member, name, agent, None, None) {
            PilotAsk::Card(c) => {
                let (Some(model), effort) = (c.models.get(c.model), c.efforts.get(c.effort)) else { return Some(c) };
                let _ = s.set_member_model(&g.chat, member, &MemberModel { model: model.1.to_string(), effort: effort.map(|e| e.1.to_string()) });
            }
            PilotAsk::Only(m) => {
                let _ = s.set_member_model(&g.chat, member, &m);
            }
            PilotAsk::None => return Some(empty_card(member, name, agent)),
        }
    }
    None
}

/// What a first call on a Pilot does about a model: asks (2 or more to pick from), starts on the one there is, or
/// fails closed when its provider lists none.
pub(crate) enum PilotAsk {
    Card(ModelPick),
    Only(MemberModel),
    None,
}

/// The ask for a Pilot called in a chat the first time: its provider's models, its own first and preselected.
pub(crate) fn pilot_card(member: &str, name: &str, agent: &str, own: Option<&str>, effort: Option<&str>) -> PilotAsk {
    let reg = Api::list_models();
    let mut models: Vec<(SharedString, SharedString)> = reg
        .provider(agent)
        .map(|p| p.models.iter().filter(|m| m.id != "default").map(|m| (m.label.clone().unwrap_or(m.name.clone()).into(), m.id.clone().into())).collect())
        .unwrap_or_default();
    if models.is_empty() {
        return PilotAsk::None;
    }
    if let Some(own) = own {
        if let Some(at) = models.iter().position(|(_, id)| id.as_ref() == own) {
            let picked = models.remove(at);
            models.insert(0, picked);
        }
    }
    if models.len() == 1 {
        let only = models[0].1.to_string();
        let rec = reg.provider(agent).and_then(|p| p.model(&only)).and_then(|m| m.recommended.clone());
        return PilotAsk::Only(MemberModel { model: only, effort: effort.map(str::to_string).or(rec) });
    }
    let (efforts, effort_ix) = models.first().map(|m| efforts_of(agent, &m.1)).unwrap_or_default();
    let effort_ix = effort.and_then(|e| efforts.iter().position(|x| x.1.as_ref() == e)).unwrap_or(effort_ix);
    PilotAsk::Card(ModelPick { member: member.to_string().into(), name: name.to_string().into(), agent: agent.to_string().into(), models, model: 0, efforts, effort: effort_ix })
}

/// Fail closed: nothing to run on, said in one plain sentence; the one action opens Settings > Models.
fn empty_card(member: &str, name: &str, agent: &str) -> ModelPick {
    ModelPick { member: member.to_string().into(), name: name.to_string().into(), agent: agent.to_string().into(), models: vec![], model: 0, efforts: vec![], effort: 0 }
}

/// The model `agent` runs on when nothing picked one: its registry's first model at its recommended effort.
/// Only tests compare the card's first row to it (363: a call now asks the card, never defaults silently).
#[cfg(test)]
pub(crate) fn provider_default(agent: &str) -> Option<MemberModel> {
    let reg = Api::list_models();
    let m = reg.provider(agent)?.models.iter().find(|m| m.id != "default")?.clone();
    Some(MemberModel { model: m.id, effort: m.recommended })
}

/// The card for `agent`: its registry's first models, the first picked at its recommended effort.
pub(crate) fn card(member: &str, name: &str, agent: &str) -> ModelPick {
    let reg = Api::list_models();
    let models: Vec<(SharedString, SharedString)> = reg
        .provider(agent)
        .map(|p| p.models.iter().filter(|m| m.id != "default").take(4).map(|m| (m.label.clone().unwrap_or(m.name.clone()).into(), m.id.clone().into())).collect())
        .unwrap_or_default();
    let (efforts, effort) = models.first().map(|m| efforts_of(agent, &m.1)).unwrap_or_default();
    ModelPick { member: member.to_string().into(), name: name.to_string().into(), agent: agent.to_string().into(), models, model: 0, efforts, effort }
}

/// Model `model`'s efforts for `agent` (label, id), and where its recommended one is.
fn efforts_of(agent: &str, model: &str) -> (Vec<(SharedString, SharedString)>, usize) {
    let reg = Api::list_models();
    let Some(m) = reg.provider(agent).and_then(|p| p.model(model)) else { return Default::default() };
    let out = m.efforts.iter().map(|e| (reg.effort_labels.get(e).cloned().unwrap_or(e.clone()).into(), e.clone().into())).collect();
    let at = m.recommended.as_ref().and_then(|r| m.efforts.iter().position(|e| e == r)).unwrap_or(0);
    (out, at)
}

/// The registry effort id of level `ix` in the selector's levels for model `name`, when that model takes it.
pub fn effort_id(name: &str, ix: usize) -> Option<String> {
    let want = crate::pages::foundations::composer::levels_of(name).get(ix)?.id.to_string();
    // A custom model (Settings > Providers) runs at one of the levels it was given.
    let Some((agent, model)) = model_ids(name) else {
        return crate::pages::settings::providers::custom_named(name).filter(|c| c.efforts.contains(&want)).map(|_| want);
    };
    efforts_of(&agent, &model).0.into_iter().find(|e| e.1.as_ref() == want).map(|e| e.1.to_string())
}

/// A model picked by its catalogue name ("Sonnet 5.5"): the provider that runs it and its id there.
pub fn model_ids(name: &str) -> Option<(String, String)> {
    let reg = Api::list_models();
    // The model's own provider first (T49/T50): a label another CLI also lists never routes a Claude model to Codex.
    let own = nova_data::sequence_core::providers::agent_of_model(name);
    let hit = |p: &&nova_data::sequence_core::providers::Provider| p.models.iter().find(|m| m.label.as_deref() == Some(name) || m.name == name).map(|m| (p.id.clone(), m.id.clone()));
    reg.providers.iter().filter(|p| Some(p.id.as_str()) == own).find_map(|p| hit(&p)).or_else(|| reg.providers.iter().find_map(|p| hit(&p)))
}

/// [`model_ids`], except a name the current model (`agent`, `model`) already reads as keeps that model: an alias and
/// the model it names can share one exact name ("Opus 5.5" for `opus` and `default`), and re-saving never swaps them.
pub fn model_ids_from(name: &str, current: Option<(&str, &str)>) -> Option<(String, String)> {
    let reg = Api::list_models();
    let same = |(a, id): (&str, &str)| reg.provider(a).and_then(|p| p.model(id)).is_some_and(|m| m.label.as_deref().unwrap_or(&m.name) == name);
    current.filter(|c| same(*c)).map(|(a, id)| (a.to_string(), id.to_string())).or_else(|| model_ids(name))
}

/// A goal or queue change.
pub enum GoalOp {
    Set(String),
    Pause(bool),
    Stop,
    Queue(String),
    Edit(usize, String),
    Remove(usize),
    Move(usize, usize),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::data;
    use gpui::{TestAppContext, VisualTestContext};
    use nova_data::sequence_core::group::AgentOrigin;

    fn init(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
    }

    /// A profile that never chose (no agent settings file, nothing saved for every chat) runs on Full access, the mode its
    /// Settings shows: a chat's turns and the approval hub's own default (a fork, Ship, a sandbox's setup) both start
    /// there. They started on Auto under a Settings row that said Full access.
    #[gpui::test]
    fn a_profile_that_never_chose_runs_on_full_access(cx: &mut TestAppContext) {
        use nova_data::sequence_core::approval::Mode;
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("never-chose"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let data = cx.update(|cx| cx.global::<nova_data::Data>().paths.data.clone());
        assert!(!data.join("agent-settings.json").exists(), "control: nothing saved");
        assert_eq!(api.store.lock().unwrap().app_settings_explicit_permission(), None, "control: nothing chosen");
        assert_eq!(cx.update(|cx| mode(cx)), Mode::Skip, "a chat's turns");
        assert_eq!(api.hub.mode(), Mode::Skip, "the hub's default");
    }

    /// A settings entry that is there but cannot be read (a dangling symlink a dotfiles tool left) is not "never chose":
    /// a coding thread's, New's and a chat's turns all ask, as the hub does. Controls: no entry is Full access, and a
    /// saved Auto is Auto, for both.
    #[cfg(unix)]
    #[gpui::test]
    fn a_settings_entry_that_cannot_be_read_asks_in_every_box(cx: &mut TestAppContext) {
        use nova_data::sequence_core::approval::Mode;
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("unreadable-entry"), cx));
        let file = cx.update(|cx| cx.global::<nova_data::Data>().paths.data.join("agent-settings.json"));
        let both = |cx: &mut TestAppContext| cx.update(|cx| (box_mode(cx), mode(cx)));
        assert_eq!(both(cx), (Mode::Skip, Mode::Skip), "control: no entry is Full access");
        std::os::unix::fs::symlink(file.with_extension("gone"), &file).unwrap();
        assert_eq!(both(cx), (Mode::Ask, Mode::Ask), "a dangling symlink asks");
        std::fs::remove_file(&file).unwrap();
        std::fs::write(&file, r#"{"permission":"auto"}"#).unwrap();
        assert_eq!(both(cx), (Mode::Auto, Mode::Auto), "control: a saved Auto");
    }

    /// Rewritten (there is no plan mode, so a Plan control had no reason to be there): a
    /// coding thread's box has no Plan control, on or off, and its words reach the tail. Was
    /// a_coding_threads_plan_switch_keeps_plan_on_that_thread (gap 5). Control: the box and its tail are drawn.
    #[gpui::test]
    fn a_coding_threads_box_has_no_plan_control(cx: &mut TestAppContext) {
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("cx-no-plan"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let code = api.store.lock().unwrap().create_thread_as("Fix the typo", "claude", None, "chat", Some("/tmp/demo")).unwrap();
        // A switch an earlier build kept on this thread is never read again.
        api.store.lock().unwrap().set_kv(&format!("thread.plan.{code}"), "1").unwrap();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(code)), cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let key = crate::real::thread_key(code);
        let at = |cx: &mut VisualTestContext, s: String| cx.debug_bounds(Box::leak(s.into_boxed_str()));
        assert!(view.read_with(cx, |v, _| v.coding), "control: a coding thread");
        assert!(at(cx, format!("composer-{key}-box")).is_some(), "control: its box is drawn");
        assert!(at(cx, format!("composer-{key}-plan")).is_none(), "no Plan control in a coding thread's box");
        assert!(at(cx, format!("composer-{key}-plan-on")).is_none(), "and nothing says plan is on");
        let shown = view.read_with(cx, |v, cx| v.composer.read(cx).area.read(cx).placeholder().to_string());
        assert!(!shown.to_lowercase().contains("plan"), "the box never asks for a plan: {shown}");
    }

    /// A thread that began with "hi" still read "hi" all through the run of the real ask that followed: a greeting's
    /// thread was named again only when that turn ended.
    /// It is named from the real ask as soon as it is sent, by the cheap namer, while the turn still runs (fake-claude
    /// holds it). Control: the turn is still running when the name lands.
    #[cfg(unix)]
    #[gpui::test]
    fn a_greetings_thread_is_named_from_the_real_ask_while_it_runs(cx: &mut TestAppContext) {
        use std::os::unix::fs::PermissionsExt;
        init(cx);
        cx.executor().allow_parking();
        let bin = std::env::temp_dir().join(format!("greet-name-bin-{}", std::process::id()));
        std::fs::create_dir_all(&bin).unwrap();
        let script = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins/fake-claude");
        let held = bin.join("fake-claude");
        std::fs::write(&held, format!("#!/bin/sh\nexport FAKE_HOLD=1\nexec python3 '{}' \"$@\"\n", script.display())).unwrap();
        std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o755)).unwrap();
        let clis = vec![nova_data::sequence_core::detect::DetectedCli { kind: "claude".into(), name: "Claude Code".into(), path: held }];
        let booted = nova_data::testing::boot_with_clis("greet-name", clis);
        std::fs::create_dir_all(booted.paths.home.join(".claude")).unwrap();
        std::fs::write(booted.paths.home.join(".signed-in"), "").unwrap();
        std::fs::write(booted.paths.home.join(".claude/.signed-in"), "").unwrap();
        booted.api.accounts_use_default("claude", "Claude Code", "default").unwrap();
        cx.update(|cx| nova_data::install(booted, cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let folder = std::env::temp_dir().join(format!("greet-name-project-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let id = api.create_thread("hi".into(), "claude".into(), None, Some(folder.to_string_lossy().into_owned()), None).unwrap();
        api.store.lock().unwrap().add_message(id, "user", "text", "hi").unwrap();
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("research a model factory product for the grid platform", cx);
            c.send(cx);
        });
        let title = |api: &Api| api.store.lock().unwrap().thread(id).unwrap().unwrap().title;
        for _ in 0..300 {
            cx.run_until_parked();
            if title(&api) != "hi" {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_ne!(title(&api), "hi", "named from the real ask while it runs");
        assert!(!view.read_with(cx, |v, _| v.turn.is_idle()), "control: the turn is still running");
        api.stop_agent(id, None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A coding thread New started with Atlas added labelled Atlas's first reply "Scout" (the person's other Pilot)
    /// and the next one "Atlas". Every reply is labelled with the Pilot that wrote it, live and as
    /// stored. Control: the person has another Pilot, made first.
    #[gpui::test]
    fn every_reply_in_a_new_thread_is_labelled_with_the_pilot_that_wrote_it(cx: &mut TestAppContext) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_added("label-pilot"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        for (id, name) in [("scout", "Scout"), ("atlas", "Atlas")] {
            let t: nova_data::sequence_core::teammates::Teammate = serde_json::from_value(serde_json::json!({ "id": id, "name": name, "agent": "claude" })).unwrap();
            api.store.lock().unwrap().put_teammate(&t).unwrap();
        }
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        cx.run_until_parked();
        let atlas = cx.update(|_, cx| super::super::add::candidates(&[], cx)).into_iter().flat_map(|(_, l)| l).find(|c| c.member.name == "Atlas").expect("Atlas is offered");
        view.update(cx, |v, cx| v.add_member(atlas, cx));
        let names = |items: &[Item]| -> Vec<String> {
            items.iter().filter_map(|i| match i {
                Item::Message { who: Who::Pilot(m), .. } => Some(m.name().to_string()),
                Item::PilotLine { mark, .. } => Some(mark.name().to_string()),
                _ => None,
            }).collect()
        };
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        for line in ["hi", "research a model factory for the grid platform"] {
            composer.update(cx, |c, cx| {
                c.set_text(line, cx);
                c.send(cx);
            });
            cx.run_until_parked();
            wait(cx, &view, |v| v.turn.is_idle());
        }
        let live = view.read_with(cx, |v, _| names(&v.model.items));
        assert!(!live.is_empty() && live.iter().all(|n| n == "Atlas"), "live: {live:?}");
        let key = view.read_with(cx, |v, _| v.model.key.clone());
        let stored = names(&cx.update(|_, cx| data::source(cx).thread(&key)).items);
        assert!(!stored.is_empty() && stored.iter().all(|n| n == "Atlas"), "stored: {stored:?}");
    }

    /// A coding thread New made on Claude Code, then GPT-6 Luna (a
    /// Codex model) picked in its box. The chat's agent moves to Codex on Luna, no "cannot run" toast, and the next send
    /// runs on Codex (fake-codex's reply names its home). Control: the thread starts with Claude as its one agent.
    #[gpui::test]
    fn another_agents_model_picked_in_a_coding_thread_moves_the_thread_to_that_agent(cx: &mut TestAppContext) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_added("pick-moves"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let folder = std::env::temp_dir().join(format!("pick-moves-project-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let id = api.create_thread("hi".into(), "claude".into(), None, Some(folder.to_string_lossy().into_owned()), None).unwrap();
        let opus = Api::list_models().provider("claude").and_then(|p| p.models.first()).map(|m| m.id.clone()).unwrap();
        {
            // As New leaves it (`create_thread`): the person, and the box's agent on its model.
            let s = api.store.lock().unwrap();
            let chat = s.ensure_thread_chat(id).unwrap();
            s.add_chat_member(&chat, &ChatMember::person("me", "Me")).unwrap();
            s.add_chat_member(&chat, &ChatMember::agent("claude", "Claude Code", "claude", AgentOrigin::AddedBy { by: "me".into() })).unwrap();
            s.set_member_model(&chat, "claude", &MemberModel { model: opus, effort: None }).unwrap();
        }
        let agents = |api: &Api| super::super::real::sole_agent(api, id).map(|(m, a, model)| (m, a, model.map(|x| x.model)));
        assert_eq!(agents(&api).map(|x| x.1).as_deref(), Some("claude"), "control: the thread starts on Claude Code");
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        cx.run_until_parked();
        view.update(cx, |v, cx| {
            v.on_composer(&nova_kit::controls::ComposerEvent::ModelPicked { model: "GPT-6 Luna".into(), effort: 0, ids: Some(("codex".into(), "gpt-6-luna".into())) }, cx)
        });
        cx.run_until_parked();
        assert_eq!(agents(&api), Some(("codex".into(), "codex".into(), Some("gpt-6-luna".into()))), "the thread's one agent is Codex on Luna now");
        // "Every time I go back to switch it kind of goes back": the thread opened again reads Codex on Luna.
        let again = cx.update(|_, cx| data::source(cx).thread(&key));
        assert_eq!(again.real.as_ref().map(|r| (r.agent.clone(), r.model.clone())), Some(("codex".into(), Some("gpt-6-luna".into()))), "reopened");
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("hello there", cx);
            c.send(cx);
        });
        wait(cx, &view, |v| v.turn.is_idle());
        let said = api.store.lock().unwrap().messages(id, 0, 100).unwrap().into_iter().map(|m| m.body).collect::<Vec<_>>().join("\n");
        assert!(said.contains("codex_home="), "the next run is on Codex: {said}");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Runs the foreground until `done` holds (the fake CLI answers on its own process), at most 60 s.
    fn wait(cx: &mut VisualTestContext, view: &gpui::Entity<ThreadView>, done: impl Fn(&ThreadView) -> bool) {
        for _ in 0..600 {
            cx.run_until_parked();
            if view.read_with(cx, |v, _| done(v)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("the turn did not finish: {:?}", view.read_with(cx, |v, _| v.model.items.clone()));
    }

    fn text_of(i: &Item) -> String {
        match i {
            Item::Message { body, .. } => body.iter().map(|s| match s { data::Span::Text(t) => t.to_string(), data::Span::Mention { name, .. } => format!("@{name}") }).collect(),
            Item::PilotLine { text, .. } | Item::Bubble { text, .. } => text.to_string(),
            _ => String::new(),
        }
    }

    /// T51: the "From your brain" card goes once, folded, on the answer after the person's last line; never on an
    /// earlier reply, never while the turn is still thinking, and not at all when the turn read no note.
    #[test]
    fn the_brain_card_is_once_on_the_answer_and_only_when_memory_was_read() {
        use nova_kit::icons::Mark;
        let me = || Item::message(data::Who::me(), "9:00", vec![data::Span::Text("deploy it".into())]);
        let reply = || Item::message(data::Who::Pilot(Mark::Lead), "9:01", vec![data::Span::Text("done".into())]);
        let note = || Some(data::Brain { date: "Nov 6".into(), quote: "deploy runs on fly.io".into(), open: false });
        let cards = |items: &[Item]| -> Vec<usize> {
            items.iter().enumerate().filter(|(_, i)| matches!(i, Item::Message { brain: Some(_), .. })).map(|(n, _)| n).collect()
        };
        // An earlier turn's card, then a turn that read nothing: no card at all.
        let mut items = vec![me(), reply(), me(), reply()];
        super::super::real::attach_brain(&mut items, note());
        assert_eq!(cards(&items), [3], "one card, on the answer after the last ask");
        assert!(matches!(&items[3], Item::Message { brain: Some(b), .. } if !b.open), "folded by default");
        super::super::real::attach_brain(&mut items, None);
        assert!(cards(&items).is_empty(), "no memory read, no card");
        // Still thinking: no answer yet, so no card, and the earlier reply never takes it.
        let mut running = vec![me(), reply(), me(), Item::Thinking { mark: Mark::Lead, state: nova_kit::MarkState::Thinking, label: "Thinking".into(), subs: vec![] }];
        super::super::real::attach_brain(&mut running, note());
        assert!(cards(&running).is_empty(), "never inside the streaming turn: {running:?}");
    }

    #[gpui::test]
    fn a_send_runs_a_turn_on_the_store_and_streams_it_into_the_thread(cx: &mut TestAppContext) {
        init(cx);
        // The fake CLI answers from its own process, through seq-shell's runtime threads.
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-turn"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let folder = std::env::temp_dir().join(format!("chat-turn-project-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let id = api.create_thread("Signup form".into(), "claude".into(), None, Some(folder.to_string_lossy().into_owned()), None).unwrap();
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        view.read_with(cx, |v, _| {
            assert_eq!(v.model.name.as_ref(), "Signup form");
            assert!(v.model.items.is_empty() && v.model.real.as_ref().unwrap().thread_id == Some(id));
        });
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("Draft the signup copy", cx);
            c.send(cx);
        });
        // Read before the foreground runs: the fake CLI can finish the turn inside `run_until_parked` (ticket 757).
        view.read_with(cx, |v, cx| {
            assert!(matches!(v.model.items.last(), Some(Item::Thinking { .. })), "the thinking row shows while the turn runs: {:?}", v.model.items);
            assert!(v.composer.read(cx).running());
        });
        wait(cx, &view, |v| v.turn.is_idle());
        view.read_with(cx, |v, cx| {
            assert_eq!(text_of(&v.model.items[0]), "Draft the signup copy");
            let reply = v.model.items.iter().skip(1).map(text_of).collect::<String>();
            assert!(reply.contains("Draft the signup copy"), "the fake agent's answer streamed in: {:?}", v.model.items);
            assert!(!v.model.items.iter().any(|i| matches!(i, Item::Thinking { .. })));
            assert!(!v.composer.read(cx).running());
        });
        // The store kept the turn: a reopened thread reads the same conversation.
        let again = cx.update(|_, cx| data::source(cx).thread(&key));
        assert_eq!(again.items.first().map(text_of).as_deref(), Some("Draft the signup copy"));
        assert!(again.items.len() >= 2);
    }

    /// Reply (reply in the chat box): a post's Reply quotes it above the composer; the send runs the turn,
    /// the line draws with the quoted line over it, and the store keeps the reference, so a reopened thread reads the
    /// same quote.
    #[gpui::test]
    fn a_reply_quotes_the_message_above_the_composer_and_the_sent_line_keeps_the_quote(cx: &mut TestAppContext) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-reply"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let folder = std::env::temp_dir().join(format!("chat-reply-project-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let id = api.create_thread("Signup".into(), "claude".into(), None, Some(folder.to_string_lossy().into_owned()), None).unwrap();
        let asked = api.store.lock().unwrap().add_message_by(id, "assistant", "text", "Which form first?\n\nI can start on either.", None).unwrap();
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let ix = view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Message { id: Some(k), .. } if *k == asked)).expect("the stored question"));
        view.update(cx, |v, _cx| v.forced.react_hover = Some(ix));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        assert!(cx.debug_bounds(sel(format!("reply-{ix}"))).is_some(), "a hovered post offers Reply beside its reaction button");
        assert!(cx.debug_bounds(sel(format!("react-add-{ix}"))).is_some());
        view.update_in(cx, |v, window, cx| v.start_reply(ix, window, cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("reply-quote").is_some(), "the quote sits above the composer");
        assert_eq!(view.read_with(cx, |v, _| v.replying.as_ref().map(|q| q.text.to_string())).as_deref(), Some("Which form first?"));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("The signup form", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        assert!(view.read_with(cx, |v, _| v.replying.is_none()), "the send takes the quote");
        wait(cx, &view, |v| v.turn.is_idle());
        let quoted = |items: &[Item]| {
            items.iter().find_map(|i| match i {
                Item::Message { quote: Some(q), body, .. } => Some((q.text.to_string(), q.id, body.iter().map(|s| match s { data::Span::Text(t) => t.to_string(), _ => String::new() }).collect::<String>())),
                _ => None,
            })
        };
        let want = Some(("Which form first?".to_string(), Some(asked), "The signup form".to_string()));
        assert_eq!(view.read_with(cx, |v, _| quoted(&v.model.items)), want, "live");
        let again = cx.update(|_, cx| data::source(cx).thread(&key));
        assert_eq!(quoted(&again.items), want, "read back from the store");
        let lines = api.store.lock().unwrap().thread_replies(id).unwrap();
        assert_eq!(lines.values().copied().collect::<Vec<_>>(), [asked]);
        let at = again.items.iter().position(|i| matches!(i, Item::Message { quote: Some(_), .. })).unwrap();
        view.update(cx, |v, _| {
            v.forced.react_hover = None;
            v.set_items(again.items.clone());
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds(sel(format!("quote-{at}"))).is_some(), "the reply draws its quoted line");
    }

    /// Reactions on the person's data: a click stores a `reaction` event on the message, a reopened
    /// thread draws it as the person's own pill, a second click takes it back, and the thread never counts as unread.
    #[gpui::test]
    fn a_reaction_is_stored_on_the_message_and_reads_back_as_the_persons_own(cx: &mut TestAppContext) {
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-react"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let id = api.create_thread("Launch".into(), "claude".into(), None, None, None).unwrap();
        api.store.lock().unwrap().add_message_by(id, "user", "text", "Launch plan is up", Some("me")).unwrap();
        api.thread_mark_seen(id, None).unwrap();
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        assert!(view.read_with(cx, |v, _| matches!(v.model.items.first(), Some(Item::Message { id: Some(_), .. }))), "a stored post knows its message");
        let eyes = data::REACTIONS[0];
        view.update(cx, |v, cx| v.react(0, eyes, cx));
        let mine = |items: &[Item]| match items.first() {
            Some(Item::Message { reactions, .. }) => reactions.iter().map(|r| (r.emoji.to_string(), r.count, r.mine)).collect::<Vec<_>>(),
            _ => vec![],
        };
        let again = cx.update(|_, cx| data::source(cx).thread(&key));
        assert_eq!(mine(&again.items), [(eyes.to_string(), 1, true)], "read back from the store");
        assert_eq!(api.thread_unread(Some(&[id])).unwrap()[0].unread, 0, "a reaction is not unread");
        assert_eq!(view.read_with(cx, |v, _| v.recent_reactions.clone()), [SharedString::from(eyes)], "it leads the picker now");
        view.update(cx, |v, cx| v.react(0, eyes, cx));
        let again = cx.update(|_, cx| data::source(cx).thread(&key));
        assert!(mine(&again.items).is_empty(), "a second click took it back");
    }

    /// A "Not verified. The Pilot edited files 1 times and never ran the project's tests
    /// or build." row is never shown. A turn that edits without a check (the fake CLI's
    /// TOOL line; the gate still sends it back once) ends with no verdict row, live or when the thread opens again.
    #[gpui::test]
    fn a_turn_that_edits_without_a_check_shows_no_verdict_row(cx: &mut TestAppContext) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-verified"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let folder = std::env::temp_dir().join(format!("chat-verified-project-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let id = api.create_thread("Parser".into(), "claude".into(), None, Some(folder.to_string_lossy().into_owned()), None).unwrap();
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("fix the parser\nTOOL Edit {\"file_path\": \"src/a.rs\", \"old_string\": \"a\", \"new_string\": \"b\"}", cx);
            c.send(cx);
        });
        let verdict = |items: &[Item]| items.iter().any(|i| matches!(i, Item::Verified { .. }));
        // The run's receipt comes with its settlement: once it is there, no verdict came with it.
        wait(cx, &view, |v| v.model.items.iter().any(|i| matches!(i, Item::Receipt(_))));
        view.read_with(cx, |v, _| assert!(!verdict(&v.model.items), "live: {:?}", v.model.items));
        let again = cx.update(|_, cx| data::source(cx).thread(&key));
        assert!(!verdict(&again.items), "reopened: {:?}", again.items);
        assert!(matches!(again.items.last(), Some(Item::Receipt(_))), "{:?}", again.items);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// 1056: a group turn's end on a thread of many rows reads only the rows the turn wrote, and draws them after the
    /// rows already on screen.
    #[gpui::test]
    fn a_group_turn_end_reads_only_the_rows_after_the_ones_drawn(cx: &mut TestAppContext) {
        use nova_data::sequence_core::group::{AgentOrigin, ChatMember};
        use nova_data::sequence_core::teammates::Teammate;
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-group-incr"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t: Teammate = serde_json::from_value(serde_json::json!({ "id": "ada", "name": "Ada", "agent": "claude" })).unwrap();
        api.store.lock().unwrap().put_teammate(&t).unwrap();
        api.chat_create("g1".into(), "Launch".into()).unwrap();
        api.chat_add_member("g1".into(), ChatMember::person("me", "Jordan Lee")).unwrap();
        api.chat_add_member("g1".into(), ChatMember::agent("tm:ada", "Ada", "tm:ada", AgentOrigin::AddedBy { by: "me".into() })).unwrap();
        // A first call asks the model card; these turns are past it, the choice remembered.
        api.store.lock().unwrap().set_member_model("g1", "tm:ada", &MemberModel { model: "sonnet".into(), effort: None }).unwrap();
        let key = crate::real::group_key("g1");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let send = |text: &str, view: &gpui::Entity<ThreadView>, cx: &mut VisualTestContext| {
            let composer = view.read_with(cx, |v, _| v.composer.clone());
            composer.update(cx, |c, cx| {
                c.set_text(text, cx);
                c.send(cx);
            });
            wait(cx, view, |v| v.turn.is_idle());
        };
        send("@Ada start", &view, cx);
        let id = view.read_with(cx, |v, _| v.real_thread().expect("the member thread"));
        for n in 0..40 {
            api.store.lock().unwrap().add_message(id, "user", "text", &format!("old line {n}")).unwrap();
        }
        // Opened again: the 40 rows are drawn, and the next turn's end reads only what it wrote.
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let before = api.thread_messages(id, Some(4000), None).unwrap().iter().map(|m| m.id).max().unwrap();
        send("@Ada again", &view, cx);
        let wrote = api.thread_messages(id, Some(4000), None).unwrap().into_iter().filter(|m| m.id > before).count();
        assert!(wrote >= 2, "the turn stored the person's line and Ada's reply: {wrote}");
        let read = view.read_with(cx, |v, _| v.model.real.as_ref().and_then(|r| r.drawn).map(|d| d.read));
        assert_eq!(read, Some(wrote), "the turn's end read only the new rows");
        let shown: Vec<String> = view.read_with(cx, |v, _| v.model.items.iter().map(text_of).collect());
        let ix = |needle: &str| shown.iter().position(|t| t.as_str() == needle || t.contains(needle));
        assert!(ix("old line 39").is_some() && ix("old line 39") < ix("@Ada again"), "{shown:?}");
        assert!(shown.iter().filter(|t| t.as_str() == "@Ada again").count() == 1, "the person's line once: {shown:?}");
    }

    /// rev1198 review (reviewer-written): a spawned member's Working row is drawn by a turn's end, then `end_turn`
    /// drops every Thinking item, so the view holds one item fewer than the `drawn` cursor counts. The next turn's end
    /// must still draw the thread as stored: the member's folded row, the person's line once.
    #[gpui::test]
    fn rev1198_a_group_turn_end_after_a_spawned_member_matches_the_stored_thread(cx: &mut TestAppContext) {
        use nova_data::sequence_core::group::{AgentOrigin, ChatMember};
        use nova_data::sequence_core::teammates::Teammate;
        use nova_data::sequence_core::threadtools::{Scope, Spawned};
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("rev1198-group-spawn"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t: Teammate = serde_json::from_value(serde_json::json!({ "id": "ada", "name": "Ada", "agent": "claude" })).unwrap();
        api.store.lock().unwrap().put_teammate(&t).unwrap();
        api.chat_create("g1".into(), "Launch".into()).unwrap();
        api.chat_add_member("g1".into(), ChatMember::person("me", "Jordan Lee")).unwrap();
        api.chat_add_member("g1".into(), ChatMember::agent("tm:ada", "Ada", "tm:ada", AgentOrigin::AddedBy { by: "me".into() })).unwrap();
        // A first call asks the model card; these turns are past it, the choice remembered.
        api.store.lock().unwrap().set_member_model("g1", "tm:ada", &MemberModel { model: "sonnet".into(), effort: None }).unwrap();
        let key = crate::real::group_key("g1");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let send = |text: &str, view: &gpui::Entity<ThreadView>, cx: &mut VisualTestContext| {
            let composer = view.read_with(cx, |v, _| v.composer.clone());
            composer.update(cx, |c, cx| {
                c.set_text(text, cx);
                c.send(cx);
            });
            wait(cx, view, |v| v.turn.is_idle());
        };
        send("@Ada start", &view, cx);
        let id = view.read_with(cx, |v, _| v.real_thread().expect("the member thread"));
        let sub = {
            let s = api.store.lock().unwrap();
            let sub = s.create_thread_as("Compare plans", "codex", Some(id), "chat", None).unwrap();
            s.set_status(sub, "running").unwrap();
            let scope = Scope { thread_id: id, pilot: "tm:ada".into(), read_only: false, on_its_own: false };
            s.note_spawned(&scope, &Spawned { pilot: "tm:ada".into(), name: "Scout".into(), agent: "claude".into(), task: "look around".into(), thread_id: sub, handle: "s-1".into() }).unwrap();
            sub
        };
        send("@Ada again", &view, cx);
        api.store.lock().unwrap().set_status(sub, "done").unwrap();
        send("@Ada third", &view, cx);
        let shown: Vec<String> = view.read_with(cx, |v, _| v.model.items.iter().map(text_of).collect());
        let (dm, base) = view.read_with(cx, |v, _| (v.model.kind.direct(), v.base_mark()));
        let stored: Vec<String> = super::super::real::items_of(&api, id, dm, base).iter().filter(|i| !matches!(i, Item::Thinking { .. })).map(text_of).collect();
        assert_eq!(shown.iter().filter(|t| t.as_str() == "@Ada third").count(), 1, "the person's line once: {shown:?}");
        let kinds = |items: &[Item]| items.iter().map(|i| format!("{i:?}").split([' ', '(', '{']).next().unwrap_or_default().to_string()).collect::<Vec<_>>();
        let shown_kinds = view.read_with(cx, |v, _| kinds(&v.model.items));
        let stored_kinds = kinds(&super::super::real::items_of(&api, id, dm, base));
        assert_eq!(shown, stored, "the view after the turn's end is the thread as stored: view {shown_kinds:?} stored {stored_kinds:?}");
    }

    /// 1198 review: items set from anywhere but a turn's stored read drop what the view drew, so the next turn's end
    /// draws the thread as stored instead of keeping items no read of the store made.
    #[gpui::test]
    fn items_set_between_turns_give_way_to_the_stored_thread_at_the_next_turn_end(cx: &mut TestAppContext) {
        use nova_data::sequence_core::group::{AgentOrigin, ChatMember};
        use nova_data::sequence_core::teammates::Teammate;
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-incr-set-items"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t: Teammate = serde_json::from_value(serde_json::json!({ "id": "ada", "name": "Ada", "agent": "claude" })).unwrap();
        api.store.lock().unwrap().put_teammate(&t).unwrap();
        api.chat_create("g1".into(), "Launch".into()).unwrap();
        api.chat_add_member("g1".into(), ChatMember::person("me", "Jordan Lee")).unwrap();
        api.chat_add_member("g1".into(), ChatMember::agent("tm:ada", "Ada", "tm:ada", AgentOrigin::AddedBy { by: "me".into() })).unwrap();
        // A first call asks the model card; these turns are past it, the choice remembered.
        api.store.lock().unwrap().set_member_model("g1", "tm:ada", &MemberModel { model: "sonnet".into(), effort: None }).unwrap();
        let key = crate::real::group_key("g1");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let send = |text: &str, view: &gpui::Entity<ThreadView>, cx: &mut VisualTestContext| {
            let composer = view.read_with(cx, |v, _| v.composer.clone());
            composer.update(cx, |c, cx| {
                c.set_text(text, cx);
                c.send(cx);
            });
            wait(cx, view, |v| v.turn.is_idle());
        };
        send("@Ada start", &view, cx);
        let id = view.read_with(cx, |v, _| v.real_thread().expect("the member thread"));
        api.store.lock().unwrap().add_message(id, "user", "text", "old line").unwrap();
        // Opened again, drawn through the person's last line: the next turn's end may keep what this drew.
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        view.update(cx, |v, _| {
            let mut items = v.model.items.clone();
            let ix = items.iter().position(|i| text_of(i) == "@Ada start").expect("the person's first line");
            items[ix] = Item::message(data::Who::me(), "9:00", vec![data::Span::Text("Not from the store".into())]);
            v.set_items(items);
        });
        send("@Ada again", &view, cx);
        let shown: Vec<String> = view.read_with(cx, |v, _| v.model.items.iter().map(text_of).collect());
        let (dm, base) = view.read_with(cx, |v, _| (v.model.kind.direct(), v.base_mark()));
        let stored: Vec<String> = super::super::real::items_of(&api, id, dm, base).iter().filter(|i| !matches!(i, Item::Thinking { .. })).map(text_of).collect();
        assert!(!shown.iter().any(|t| t == "Not from the store"), "an item set between turns outlived the turn's end: {shown:?}");
        assert_eq!(shown, stored);
    }

    /// The page decides a channel call from the message being sent, never from the thread's last stored
    /// reply. Plain channel talk runs nobody; this message's own quote, mention or owned reply thread calls Lead.
    #[gpui::test]
    fn a_channel_send_calls_only_who_that_message_calls(cx: &mut TestAppContext) {
        use nova_data::sequence_core::teammates::Teammate;
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("channel-send-routing"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let folder = std::env::temp_dir().join(format!("channel-send-routing-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let t: Teammate = serde_json::from_value(serde_json::json!({ "id": "lead", "name": "Lead", "agent": "claude", "model": "sonnet" })).unwrap();
        api.store.lock().unwrap().put_teammate(&t).unwrap();
        let (id, lead_line) = {
            let s = api.store.lock().unwrap();
            let id = s.create_thread_as("Launch", "claude", None, "project", Some(folder.to_string_lossy().as_ref())).unwrap();
            s.add_thread_person(id, "me", "Jordan Lee").unwrap();
            s.add_thread_teammate(id, "lead", "me").unwrap();
            let chat = nova_data::sequence_core::groupchat::chat_id_of(id);
            s.set_member_model(&chat, "mate:lead", &MemberModel { model: "sonnet".into(), effort: None }).unwrap();
            let lead_line = s.add_message_by(id, "assistant", "text", "Lead here.", Some("mate:lead")).unwrap();
            (id, lead_line)
        };
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let answers = |thread: i64| api.store.lock().unwrap().transcript(thread, 100).unwrap().into_iter().filter(|m| m.role == "assistant").count();
        assert_eq!(answers(id), 1, "only the seeded Lead post");
        let post = |text: &str, cx: &mut VisualTestContext| {
            let composer = view.read_with(cx, |v, _| v.composer.clone());
            composer.update(cx, |c, cx| {
                c.set_text(text, cx);
                c.send(cx);
            });
        };
        // (a) Two plain messages in a channel with one Pilot member start no run.
        post("hi", cx);
        view.read_with(cx, |v, cx| assert!(!v.composer.read(cx).running(), "plain channel talk runs nobody: {:?}", v.model.items));
        cx.run_until_parked();
        post("hows it going", cx);
        view.read_with(cx, |v, cx| assert!(!v.composer.read(cx).running(), "still plain channel talk: {:?}", v.model.items));
        cx.run_until_parked();
        assert_eq!(answers(id), 1, "plain messages added no answer");
        // (b) This message quotes Lead, so Lead answers even without an @.
        let ix = view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Message { id: Some(k), .. } if *k == lead_line)).expect("Lead's stored post"));
        view.update_in(cx, |v, window, cx| v.start_reply(ix, window, cx));
        post("tell me more", cx);
        wait(cx, &view, |v| v.turn.is_idle());
        assert_eq!(answers(id), 2, "a reply to Lead calls Lead");
        // (c) The next plain message carries no quote, so the reply just sent must not make Lead answer again.
        post("ok thanks", cx);
        cx.run_until_parked();
        assert_eq!(answers(id), 2, "a plain follow-up is not a reply call");
        // (d) The message's own mention calls Lead.
        post("@Lead are you there?", cx);
        wait(cx, &view, |v| v.turn.is_idle());
        assert_eq!(answers(id), 3, "@Lead calls Lead");
        // (e) A reply thread opened on Lead's post belongs to Lead, so a plain reply in it calls Lead.
        view.update_in(cx, |v, window, cx| v.open_thread_panel(ix, None, window, cx));
        let child = view.read_with(cx, |v, _| v.reply_panel.clone().expect("the reply thread panel").view);
        let child_composer = child.read_with(cx, |v, _| v.composer.clone());
        child_composer.update(cx, |c, cx| {
            c.set_text("inside the thread", cx);
            c.send(cx);
        });
        wait(cx, &child, |v| v.turn.is_idle());
        let side = child.read_with(cx, |v, _| v.real_thread().expect("the first reply made the thread"));
        assert_eq!(answers(side), 1, "Lead owns the reply thread opened on its post");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A message in a group chat with two Pilots runs a group turn: each answers in turn under its own mark, its reply
    /// streamed into the thread, and the stored thread reads back the same way.
    #[gpui::test]
    fn a_group_chat_message_runs_each_pilot_in_turn_and_streams_their_replies(cx: &mut TestAppContext) {
        use nova_data::sequence_core::group::{AgentOrigin, ChatMember};
        use nova_data::sequence_core::teammates::Teammate;
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-group"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        for (id, name) in [("ada", "Ada"), ("bo", "Bo")] {
            let t: Teammate = serde_json::from_value(serde_json::json!({ "id": id, "name": name, "agent": "claude" })).unwrap();
            api.store.lock().unwrap().put_teammate(&t).unwrap();
        }
        let by = || AgentOrigin::AddedBy { by: "me".into() };
        api.chat_create("g1".into(), "Launch".into()).unwrap();
        api.chat_add_member("g1".into(), ChatMember::person("me", "Jordan Lee")).unwrap();
        api.chat_add_member("g1".into(), ChatMember::agent("tm:ada", "Ada", "tm:ada", by())).unwrap();
        // A first call asks the model card; these turns are past it, the choice remembered.
        api.store.lock().unwrap().set_member_model("g1", "tm:ada", &MemberModel { model: "sonnet".into(), effort: None }).unwrap();
        api.chat_add_member("g1".into(), ChatMember::agent("tm:bo", "Bo", "tm:bo", by())).unwrap();
        // A first call asks the model card; these turns are past it, the choice remembered.
        api.store.lock().unwrap().set_member_model("g1", "tm:bo", &MemberModel { model: "sonnet".into(), effort: None }).unwrap();
        let key = crate::real::group_key("g1");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        // Models answer only when called on: the message names both Pilots.
        composer.update(cx, |c, cx| {
            c.set_text("@Ada @Bo Plan the launch", cx);
            c.send(cx);
        });
        // Read before the foreground runs: the fake CLI can finish the turn inside `run_until_parked` (ticket 757).
        view.read_with(cx, |v, cx| assert!(v.composer.read(cx).running(), "the group turn runs"));
        wait(cx, &view, |v| v.turn.is_idle());
        // A group chat is a Direct chat (394): the person's line is a bubble after the day divider, and each
        // Pilot answers as a pilot line under its mark — never a thread's posts.
        let said = |items: &[Item]| -> Vec<(String, String)> {
            items
                .iter()
                .filter_map(|i| match i {
                    Item::Message { who: data::Who::Pilot(m), .. } | Item::PilotLine { mark: m, .. } => Some((m.name().to_string(), text_of(i))),
                    _ => None,
                })
                .collect()
        };
        let (live, id) = view.read_with(cx, |v, _| (v.model.items.clone(), v.real_thread().expect("the member thread")));
        let sent: Vec<String> = live.iter().filter_map(|i| match i { Item::Bubble { text, .. } => Some(text.to_string()), _ => None }).collect();
        assert_eq!(sent, ["@Ada @Bo Plan the launch"], "{live:?}");
        let replies = said(&live);
        assert_eq!(replies.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["Ada", "Bo"], "{live:?}");
        assert!(replies[0].1.contains("Reply once, as Ada.") && replies[1].1.contains("Reply once, as Bo."), "{replies:?}");
        assert!(replies[1].1.contains("Ada: "), "Bo saw Ada's reply: {replies:?}");
        let authors: Vec<Option<String>> = api.store.lock().unwrap().transcript(id, 10).unwrap().into_iter().map(|m| m.author).collect();
        assert_eq!(authors, [Some("me".to_string()), Some("tm:ada".into()), Some("tm:bo".into())]);
        // Opened again, the thread reads the same: each Pilot's reply under its own name.
        let again = cx.update(|_, cx| data::source(cx).thread(&crate::real::thread_key(id)));
        assert_eq!(said(&again.items), replies);
    }

    /// The Slack model: a new thread has no model; its first message makes the thread and its chat
    /// and is posted for everyone to read, and nothing runs. While a second person is in the room, a Pilot answers
    /// only when it is called on — alone with the Pilots every line is for them.
    #[gpui::test]
    fn a_message_is_posted_and_only_a_called_on_pilot_answers(cx: &mut TestAppContext) {
        use nova_data::sequence_core::teammates::Teammate;
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-slack"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t: Teammate = serde_json::from_value(serde_json::json!({ "id": "ada", "name": "Ada", "agent": "claude" })).unwrap();
        api.store.lock().unwrap().put_teammate(&t).unwrap();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        // New starts an agent thread on a model; the Slack model is a channel's, people only.
        view.read_with(cx, |v, cx| assert!(!v.composer.read(cx).config.model.is_empty(), "New starts on a model"));
        view.update(cx, |v, cx| v.set_new_kind(super::super::add::NewKind::Channel, cx));
        view.read_with(cx, |v, cx| {
            assert!(v.model.pilot.is_none(), "no Pilot yet");
            assert!(v.composer.read(cx).config.model.is_empty(), "a channel's box shows no model");
        });
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        // A send starts its turn at once; the fake CLI can finish it while the foreground runs, so whether a turn runs
        // is read right after the send, before `run_until_parked` (ticket 757).
        let post = |text: &str, cx: &mut VisualTestContext| {
            composer.update(cx, |c, cx| {
                c.set_text(text, cx);
                c.send(cx);
            });
        };
        let send = |text: &str, cx: &mut VisualTestContext| {
            post(text, cx);
            cx.run_until_parked();
        };
        send("Morning all, the signup draft is up", cx);
        let id = view.read_with(cx, |v, cx| {
            assert!(v.turn.is_idle() && !v.composer.read(cx).running(), "nothing runs: {:?}", v.model.items);
            assert!(!v.model.items.iter().any(|i| matches!(i, Item::Thinking { .. })));
            v.real_thread().expect("the first message made the thread")
        });
        let chat = nova_data::sequence_core::groupchat::chat_id_of(id);
        assert_eq!(api.chat_members(chat.clone()).unwrap().iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["me"]);
        // Ada joins: one quiet line, and still no run while a second person is in the room.
        super::join(&api.store.lock().unwrap(), &chat, id, &ChatMember::agent("mate:ada", "Ada", "claude", AgentOrigin::AddedBy { by: "me".into() }));
        // A first call asks the model card; Ada was asked here before, the choice remembered.
        api.store.lock().unwrap().set_member_model(&chat, "mate:ada", &MemberModel { model: "sonnet".into(), effort: None }).unwrap();
        api.store.lock().unwrap().add_chat_member(&chat, &ChatMember::person("kim", "Kim")).unwrap();
        send("Ada can read along now", cx);
        view.read_with(cx, |v, _| assert!(v.turn.is_idle(), "people talking: a Pilot does not answer on its own"));
        post("@Ada what do you make of it?", cx);
        view.read_with(cx, |v, cx| assert!(v.composer.read(cx).running(), "the called-on Pilot answers"));
        wait(cx, &view, |v| v.turn.is_idle());
        let said: Vec<(String, Option<String>)> =
            api.store.lock().unwrap().transcript(id, 20).unwrap().into_iter().map(|m| (m.role, m.author)).collect();
        assert_eq!(
            said,
            [("user".into(), Some("me".into())), ("user".into(), Some("me".into())), ("user".into(), Some("me".into())), ("assistant".into(), Some("mate:ada".into()))]
        );
        view.read_with(cx, |v, _| {
            let brain = v.model.items.iter().rev().find_map(|i| match i {
                Item::Message { who: data::Who::Pilot(_), brain, .. } => brain.clone(),
                _ => None,
            });
            // Contract change (T51: the brain card showed every time): the thread's own lines are the
            // transcript, not memory; a turn that read no note shows no card.
            assert!(brain.is_none(), "no memory read, no card: {:?}", v.model.items);
            assert!(!v.model.items.iter().any(|i| matches!(i, Item::Message { brain: Some(_), .. })), "no card anywhere");
        });
        // Contract change (T59: a turn should not always make a plan): a plain mention makes no plan.
        assert!(api.goal_get(id).unwrap().is_none(), "a plain mention makes no plan");
        // "@all" calls all the agents: the page resolves channel calls the way
        // `chat_turn_with` does — "@all" runs every Pilot instead of posting for nobody.
        post("@all one more pass?", cx);
        view.read_with(cx, |v, cx| assert!(v.composer.read(cx).running(), "@all runs the Pilots: {:?}", v.model.items));
        wait(cx, &view, |v| v.turn.is_idle());
        assert_eq!(
            api.store.lock().unwrap().transcript(id, 20).unwrap().into_iter().filter(|m| m.role == "assistant").count(),
            2,
            "Ada answered the mention and the channel call"
        );
        let again = cx.update(|_, cx| data::source(cx).thread(&crate::real::thread_key(id)));
        // No joined row between posts: Ada's first post says she joined, once.
        let joined: Vec<bool> = again.items.iter().filter_map(|i| match i {
            Item::Message { who: data::Who::Pilot(_), joined, .. } => Some(*joined),
            _ => None,
        }).collect();
        assert_eq!(joined, [true, false], "Ada's first post carries her join, once: {:?}", again.items);
        assert!(matches!(again.items[1], Item::Message { who: data::Who::Person { .. }, .. }), "the next row is the person's: {:?}", again.items);
        // The channel remembers Ada's model now, so the data can carry it; what the composer
        // draws is the contract, and a channel's box draws no model.
        let (_reloaded, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(id)), cx));
        vcx.run_until_parked();
        let words = _reloaded.read_with(vcx, |v, cx| (v.composer.read(cx).model_words, v.coding));
        assert_eq!(words, (false, false), "a channel's composer draws no model");
    }

    /// In a channel with only the person, "@" offers every Pilot and every
    /// agent (Pilots by their marks, agents by their logos); "@wreb" names no one and nothing runs; picking Wren puts a
    /// real mention in, and sending it brings her into the thread (the header shows her) and she answers through her
    /// own provider (Codex, on her profile's model) in the channel; her name reads back as one mention in her colour.
    #[gpui::test]
    fn an_at_mention_brings_a_pilot_into_the_channel_and_it_answers(cx: &mut TestAppContext) {
        use nova_data::sequence_core::teammates::Teammate;
        use nova_kit::controls::composer::{Face, Menu};
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-mention"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        for (kind, name) in [("claude", "Claude Code"), ("codex", "Codex")] {
            api.accounts_use_default(kind, name, "default").expect("the mention fixture's providers are connected");
        }
        for (id, name, agent) in [("bot", "Bot", "codex"), ("wren", "Wren", "codex"), ("friendly", "Friendly Beast", "claude")] {
            let t: Teammate = serde_json::from_value(serde_json::json!({ "id": id, "name": name, "agent": agent, "model": "gpt-6-luna", "effort": "high" })).unwrap();
            api.store.lock().unwrap().put_teammate(&t).unwrap();
        }
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        // A channel: people only until someone is called (a chat would start on its model's agent).
        view.update(cx, |v, cx| v.set_new_kind(super::super::add::NewKind::Channel, cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        let offered: Vec<(String, String)> = composer.read_with(cx, |c, _| c.config.mentions.iter().map(|m| (m.name.to_string(), m.hint.to_string())).collect());
        for name in ["Bot", "Wren", "Friendly Beast", "Claude Code", "Codex"] {
            assert!(offered.iter().any(|(n, _)| n == name), "@ offers {name}: {offered:?}");
        }
        composer.read_with(cx, |c, _| {
            let codex = c.config.mentions.iter().find(|m| m.name.as_ref() == "Codex").unwrap();
            assert!(matches!(codex.face, Face::Icon(g) if g == "codex"), "an agent by its own logo key, never the provider's old OpenAI mark: {:?}", codex.face);
            assert!(c.config.mentions.iter().filter(|m| m.hint.as_ref() == "Pilot").all(|m| matches!(m.face, Face::Mark(_))), "Pilots by their marks");
        });
        let send = |text: &str, cx: &mut VisualTestContext| {
            composer.update(cx, |c, cx| {
                c.set_text(text, cx);
                c.send(cx);
            });
            cx.run_until_parked();
        };
        send("hi", cx);
        send("@wreb", cx);
        let id = view.read_with(cx, |v, cx| {
            assert!(v.turn.is_idle() && !v.composer.read(cx).running(), "a typo names no one: nothing runs");
            assert!(v.model.items.iter().any(|i| matches!(i, Item::System(t) if t.contains("@wreb"))), "the page says why nobody answered");
            v.real_thread().expect("the first message made the thread")
        });
        let chat = nova_data::sequence_core::groupchat::chat_id_of(id);
        assert_eq!(api.chat_members(chat.clone()).unwrap().iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["me"]);
        // A first call asks the model card; Wren was asked here before, the choice remembered.
        api.store.lock().unwrap().set_member_model(&chat, "mate:wren", &MemberModel { model: "gpt-6-luna".into(), effort: Some("high".into()) }).unwrap();
        // Picking Wren from the "@" list puts her name in.
        composer.update(cx, |c, cx| c.set_text("@wr", cx));
        cx.run_until_parked();
        composer.update(cx, |c, cx| {
            assert!(matches!(&c.menu, Menu::Mention { query, .. } if query == "wr"), "the list is open: {:?}", c.menu);
            assert_eq!(c.mention_matches("wr").iter().map(|m| m.name.to_string()).collect::<Vec<_>>(), ["Wren"]);
            c.pick(0, cx);
            assert_eq!(c.text(cx), "@Wren ");
            c.set_text("@Wren what can I build here?", cx);
            c.send(cx);
        });
        // Read before the foreground runs: the fake CLI can finish the turn inside `run_until_parked` (ticket 757).
        view.read_with(cx, |v, cx| {
            assert!(v.composer.read(cx).running(), "Wren is called on: {:?}", v.model.items);
            assert!(v.model.members.as_ref().is_some_and(|m| m.everyone.iter().any(|(n, _)| n.as_ref() == "Wren")), "the header shows her");
        });
        wait(cx, &view, |v| v.turn.is_idle());
        let members: Vec<String> = api.chat_members(chat).unwrap().into_iter().map(|m| m.id).collect();
        assert_eq!(members, ["me", "mate:wren"], "Wren joined the channel");
        let said: Vec<(String, Option<String>, String)> =
            api.store.lock().unwrap().transcript(id, 20).unwrap().into_iter().map(|m| (m.role, m.author, m.body)).collect();
        let reply = said.iter().find(|(r, a, _)| r == "assistant" && a.as_deref() == Some("mate:wren")).expect("Wren answered in the channel");
        assert!(reply.2.contains("got:") && reply.2.contains("what can I build here?"), "through Codex: {reply:?}");
        let again = cx.update(|_, cx| data::source(cx).thread(&crate::real::thread_key(id)));
        let mention = again.items.iter().find_map(|i| match i {
            Item::Message { who: data::Who::Person { .. }, body, .. } => body.iter().find_map(|s| match s {
                data::Span::Mention { name, pilot } if name.as_ref() == "Wren" => Some(*pilot),
                _ => None,
            }),
            _ => None,
        });
        assert!(matches!(mention, Some(Some(_))), "her name reads back as one mention with her mark: {:?}", again.items);
        assert!(again.items.iter().any(|i| matches!(i, Item::Message { who: data::Who::Pilot(_), joined: true, .. })), "her first post says she joined");
    }

    /// Owner 23:30Z: a Pilot may react instead of answering. "@Wren thanks, just react" in a channel: the fake Codex
    /// answers with the reaction marker its prompt defines, and the person's line shows Wren's emoji as a pill, live
    /// and read back, with no post from her.
    #[gpui::test]
    fn a_pilot_that_reacts_shows_its_pill_on_the_line_and_no_bubble(cx: &mut TestAppContext) {
        use nova_data::sequence_core::teammates::Teammate;
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-pilot-reacts"), cx));
        cx.update(|cx| crate::chat::real::add_test_provider(cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let wren: Teammate = serde_json::from_value(serde_json::json!({ "id": "wren", "name": "Wren", "agent": "codex", "model": "gpt-6-luna", "effort": "high" })).unwrap();
        api.store.lock().unwrap().put_teammate(&wren).unwrap();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("@Wren thanks, just react", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        // The first call asks which model she starts with; Start answers it.
        if let Some(ix) = view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::ModelPick(_)))) {
            view.update(cx, |v, cx| v.start_card(ix, cx));
        }
        wait(cx, &view, |v| v.turn.is_idle());
        let id = view.read_with(cx, |v, _| v.real_thread().expect("the thread"));
        let check = |items: &[Item], when: &str| {
            let pills: Vec<(String, usize, bool, usize)> = items
                .iter()
                .find_map(|i| match i {
                    Item::Message { who: data::Who::Person { .. }, reactions, .. } => Some(reactions.iter().map(|r| (r.emoji.to_string(), r.count, r.mine, r.agents.len())).collect()),
                    _ => None,
                })
                .unwrap_or_default();
            assert_eq!(pills, [("👍".to_string(), 1, false, 1)], "{when}: Wren's pill on the line, marked hers: {items:?}");
            assert!(
                !items.iter().any(|i| matches!(i, Item::Message { who: data::Who::Pilot(_), body, .. } if body.iter().any(|s| matches!(s, data::Span::Text(t) if t.contains("[[react:"))))),
                "{when}: no bubble with the marker: {items:?}"
            );
        };
        view.read_with(cx, |v, _| check(&v.model.items, "live"));
        let again = cx.update(|_, cx| data::source(cx).thread(&crate::real::thread_key(id)));
        check(&again.items, "read back");
        let posts = api.store.lock().unwrap().transcript(id, 20).unwrap();
        assert!(posts.iter().all(|m| m.role == "user"), "Wren posted nothing: {posts:?}");
    }

    /// 1031: with no agent program on this computer, a post in a thread of people only goes out without the "No
    /// provider" toast; a thread with a Pilot in it still raises it.
    #[gpui::test]
    fn a_people_only_thread_posts_without_the_no_provider_toast(cx: &mut TestAppContext) {
        use nova_data::sequence_core::teammates::Teammate;
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-1031-people"), cx));
        cx.update(|cx| {
            crate::pages::settings::clis::set(cx, vec![]);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let people = api.create_thread("hallway".into(), "claude".into(), None, None, None).unwrap();
        let crew = api.create_thread("crew".into(), "claude".into(), None, None, None).unwrap();
        {
            let s = api.store.lock().unwrap();
            for id in [people, crew] {
                s.add_thread_person(id, "me", "Jordan Lee").unwrap();
                s.add_thread_person(id, "priya", "Priya Shah").unwrap();
            }
            let t: Teammate = serde_json::from_value(serde_json::json!({ "id": "ada", "name": "Ada", "agent": "claude" })).unwrap();
            s.put_teammate(&t).unwrap();
            s.add_thread_teammate(crew, "ada", "me").unwrap();
        }
        let toasts = |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts());
        fn send(id: i64, cx: &mut TestAppContext) -> &mut VisualTestContext {
            let key = crate::real::thread_key(id);
            let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
            let composer = view.read_with(vcx, |v, _| v.composer.clone());
            composer.update(vcx, |c, cx| {
                c.set_text("Lunch at noon?", cx);
                c.send(cx);
            });
            vcx.run_until_parked();
            vcx
        }
        let vcx = send(people, cx);
        assert!(!toasts(vcx).iter().any(|t| t.as_ref() == super::super::NO_PROVIDER), "no provider toast among people: {:?}", toasts(vcx));
        let posts = api.thread_messages(people, None, None).unwrap();
        assert!(posts.iter().any(|m| m.body.contains("Lunch at noon?")), "the line is posted: {posts:?}");
        let vcx = send(crew, cx);
        assert!(toasts(vcx).iter().any(|t| t.as_ref() == super::super::NO_PROVIDER), "a thread with a Pilot still names it");
    }

    /// A program is on this computer and signed in, but no provider was added. A message sent from New
    /// starts nothing on it: no thread is made, the words stay in the box and the toast names the way on.
    #[gpui::test]
    fn a_send_with_no_provider_added_starts_nothing(cx: &mut TestAppContext) {
        use crate::pages::settings::clis;
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-k10-send"), cx));
        cx.update(|cx| {
            clis::set(cx, vec![clis::Cli { kind: "claude".into(), name: "Claude Code".into(), path: Some("/x/claude".into()), version: None, sign_in: clis::SignIn::SignedIn, account: None, env: vec![], cwd: None, install: None }]);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        for p in api.accounts_list().unwrap() {
            for a in p.accounts {
                api.accounts_remove(&a.id).unwrap();
            }
        }
        assert_eq!(cx.update(clis::any_ready), Some(true), "control: the old rule saw a ready program");
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        let composer = view.read_with(vcx, |v, _| v.composer.clone());
        composer.update(vcx, |c, cx| {
            c.set_text("Plan the week", cx);
            c.send(cx);
        });
        vcx.run_until_parked();
        assert!(api.list_threads().unwrap().is_empty(), "no thread is made");
        let toasts = vcx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts());
        assert!(toasts.iter().any(|t| t.as_ref() == super::super::NO_PROVIDER), "{toasts:?}");
        assert_eq!(composer.read_with(vcx, |c, cx| c.text(cx)), "Plan the week", "the words stay");
        let tail = view.update_in(vcx, |v, _, cx| v.tail(cx));
        assert_eq!(tail, nova_kit::controls::composer::Tail::Model { name: super::super::CONNECT_PROVIDER.into(), level: None }, "the box says the way on");
    }

    /// With New open and nothing added, adding a provider names a model in its box at once; it said "Connect a
    /// provider" until a relaunch. Removing it again brings the way on back.
    #[gpui::test]
    fn adding_a_provider_with_new_open_names_a_model_without_a_relaunch(cx: &mut TestAppContext) {
        use nova_kit::controls::composer::Tail;
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_signed_in("chat-r3-add-live"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        for p in api.accounts_list().unwrap() {
            for a in p.accounts {
                api.accounts_remove(&a.id).unwrap();
            }
        }
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        let tail = |vcx: &mut gpui::VisualTestContext| view.update_in(vcx, |v, _, cx| v.tail(cx));
        let connect = Tail::Model { name: super::super::CONNECT_PROVIDER.into(), level: None };
        assert_eq!(tail(vcx), connect, "precondition: nothing added, the box says the way on");
        assert!(vcx.update(|_, cx| crate::pages::settings::providers::save_probed_default("codex", cx)), "Add provider saves Codex");
        vcx.run_until_parked();
        let named = tail(vcx);
        assert!(matches!(&named, Tail::Model { name, .. } if !name.is_empty() && name.as_ref() != super::super::CONNECT_PROVIDER), "the box names a model now: {named:?}");
        assert_eq!(view.read_with(vcx, |v, _| v.model.real.as_ref().map(|r| r.agent.clone())).as_deref(), Some("codex"), "New starts on the added provider");
        for p in api.accounts_list().unwrap() {
            for a in p.accounts {
                api.accounts_remove(&a.id).unwrap();
            }
        }
        vcx.update(|_, cx| super::super::providers_changed(cx));
        vcx.run_until_parked();
        assert_eq!(tail(vcx), connect, "removed again, the way on is back");
    }

    /// A thread made by New showed no model words until a relaunch. Its first turn gives it the default
    /// folder, which a reopened thread reads as a coding thread with its model in the box; the live view says the same.
    #[gpui::test]
    fn a_thread_made_by_new_shows_its_model_from_the_first_send(cx: &mut TestAppContext) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_data::install(nova_data::testing::boot_fakes("chat-k4-model-words"), cx);
            crate::chat::real::add_test_provider(cx);
        });
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        let before = view.update_in(cx, |v, _, cx| v.tail(cx));
        assert!(matches!(&before, nova_kit::controls::composer::Tail::Model { name, .. } if !name.is_empty()), "control: New shows its model: {before:?}");
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("hello", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        if let Some(ix) = view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::ModelPick(_)))) {
            view.update(cx, |v, cx| v.start_card(ix, cx));
        }
        wait(cx, &view, |v| v.turn.is_idle());
        let id = view.read_with(cx, |v, _| v.real_thread().expect("the thread"));
        let live = view.update_in(cx, |v, _, cx| (v.coding, v.tail(cx)));
        let key = crate::real::thread_key(id);
        let (again, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let reopened = again.update_in(cx, |v, _, cx| (v.coding, v.tail(cx)));
        assert!(matches!(&reopened.1, nova_kit::controls::composer::Tail::Model { name, .. } if !name.is_empty()), "control: reopened, it shows its model: {reopened:?}");
        assert_eq!(live, reopened, "the live view says what a reopened one does");
    }

    /// A channel reads back as it was said: another person's line under their name, and a Pilot handing work to a
    /// peer as one quiet handoff row in the same channel (the golden fixture's rule: no agent-only thread).
    #[gpui::test]
    fn a_channel_reads_back_people_by_name_and_handoffs_as_one_row(cx: &mut TestAppContext) {
        use nova_data::sequence_core::teammates::Teammate;
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-handoff-row"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let id = api.create_thread("launch-room".into(), "claude".into(), None, None, None).unwrap();
        {
            let s = api.store.lock().unwrap();
            for (tid, name) in [("ux", "UX King"), ("xa", "X Assistant")] {
                let t: Teammate = serde_json::from_value(serde_json::json!({ "id": tid, "name": name, "agent": "claude" })).unwrap();
                s.put_teammate(&t).unwrap();
                s.add_thread_teammate(id, tid, "me").unwrap();
            }
            s.add_thread_person(id, "priya", "Priya Shah").unwrap();
            s.add_thread_person(id, "me", "Jordan Lee").unwrap();
            s.add_message_by(id, "user", "text", "Free tier stays small.", Some("priya")).unwrap();
            let row = serde_json::json!({ "type": "handoff", "from": "mate:ux", "to": "mate:xa", "task": "Merge status" }).to_string();
            s.add_message_by(id, "assistant", "handoff", &row, Some("mate:ux")).unwrap();
        }
        let m = cx.update(|cx| data::source(cx).thread(&crate::real::thread_key(id)));
        assert!(matches!(&m.items[0], Item::Message { who: data::Who::Person { name, .. }, .. } if name.as_ref() == "Priya Shah"), "{:?}", m.items);
        assert!(matches!(&m.items[1], Item::Handoff { from, to, task, .. } if from.name() == "UX King" && to.name() == "X Assistant" && task.as_ref() == "Merge status"), "{:?}", m.items);
        assert_eq!(m.items.len(), 2);
    }

    /// /btw in a channel while a Pilot works: the Pilot it names answers on the side, read-only (it does not build),
    /// the running turn keeps going, and the answer is posted in the channel for its people.
    #[gpui::test]
    fn btw_asks_a_named_pilot_read_only_without_ending_the_turn(cx: &mut TestAppContext) {
        use nova_data::sequence_core::teammates::Teammate;
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-btw"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let id = api.create_thread("signup".into(), "claude".into(), None, None, None).unwrap();
        {
            let s = api.store.lock().unwrap();
            let t: Teammate = serde_json::from_value(serde_json::json!({ "id": "ada", "name": "Ada", "agent": "claude" })).unwrap();
            s.put_teammate(&t).unwrap();
            s.add_thread_person(id, "me", "Jordan Lee").unwrap();
            s.add_thread_teammate(id, "ada", "me").unwrap();
            // A first call asks the model card; Ada was asked here before, the choice remembered.
            let chat = s.ensure_thread_chat(id).unwrap();
            s.set_member_model(&chat, "mate:ada", &MemberModel { model: "sonnet".into(), effort: None }).unwrap();
        }
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("@Ada draft the tiers", cx);
            c.send(cx);
        });
        // Asked while Ada's turn runs (it started on send).
        view.update(cx, |v, cx| v.real_aside("@Ada which tier is cheapest?".into(), cx));
        view.read_with(cx, |v, _| {
            assert!(v.turn.is_running(), "the turn keeps going");
            assert!(v.model.items.iter().any(|i| matches!(i, Item::Aside { .. })));
        });
        let answered = |v: &ThreadView| v.model.items.iter().any(|i| matches!(i, Item::Aside { answer: Some(_), .. }));
        wait(cx, &view, |v| answered(v) && v.turn.is_idle());
        let answer = view.read_with(cx, |v, _| {
            v.model.items.iter().find_map(|i| match i {
                Item::Aside { answer: Some(a), .. } => Some(a.to_string()),
                _ => None,
            })
        });
        // Ada herself answers, asked not to change anything (and run in Ask with no one to approve: it cannot act).
        assert!(answer.as_deref().is_some_and(|a| a.contains("You are Ada") && a.contains("do not change anything")), "{answer:?}");
        let posted = api.store.lock().unwrap().messages(id, 0, 100).unwrap().into_iter().filter(|m| m.kind == "aside").count();
        assert_eq!(posted, 1, "the answer is posted in the channel for its people");
    }

    /// Wait (at most 20 s) until `done` holds of the thread view, the app's events handled on the way.
    fn until_view(view: &gpui::Entity<ThreadView>, vcx: &mut VisualTestContext, what: &str, done: impl Fn(&ThreadView) -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            vcx.run_until_parked();
            if view.read_with(vcx, |v, _| done(v)) {
                return;
            }
            assert!(std::time::Instant::now() < end, "timed out: {what}: {:?}", view.read_with(vcx, |v, _| v.model.items.clone()));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Laptop's thread `t` with `status` and its copy on Studio, Studio's app installed: Laptop's booted app, Studio's
    /// api, `t` and the copy.
    fn a_thread_from_the_laptop(tag: &str, status: &str, cx: &mut TestAppContext) -> (nova_data::Booted, Arc<Api>, i64, i64) {
        init(cx);
        let pair = nova_data::testing::two_computers(tag).expect("two computers boot");
        let t = pair.laptop.api.create_thread("Fix the form".into(), "claude".into(), None, None, None).unwrap();
        pair.laptop.api.store.lock().unwrap().add_message(t, "user", "text", "fix the form").unwrap();
        pair.laptop.api.store.lock().unwrap().set_status(t, status).unwrap();
        let copy = pair.copy_of(&pair.laptop, t, Duration::from_secs(20)).expect("the studio has the laptop's thread");
        let nova_data::testing::Pair { laptop, studio, .. } = pair;
        let api = studio.api.clone();
        cx.update(|cx| nova_data::install(studio, cx));
        (laptop, api, t, copy)
    }

    /// A thread another of the person's computers runs, its run streaming into the window here when that computer goes
    /// off: what the run showed stays, and the thread says in one line that the computer is off. Control: no such line
    /// while it is on.
    #[gpui::test]
    fn a_thread_whose_computer_goes_off_mid_run_keeps_its_words_and_says_so(cx: &mut TestAppContext) {
        use std::sync::atomic::Ordering::SeqCst;
        let (laptop, api, t, copy) = a_thread_from_the_laptop("chat-off-line", "running", cx);
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(copy)), cx));
        let env = nova_data::peers::env(&api).expect("the studio's channel runs");
        let _held = env.watch_thread(copy);
        let there = nova_data::peers::env(&laptop.api).expect("the laptop's channel runs");
        until_view(&view, vcx, "the laptop serves the studio's watch", |_| there.watched.load(SeqCst) > 0);
        // The run's first event comes first: it rereads the laptop's shell, where a status set straight in the store
        // waits for the next reread otherwise.
        laptop.api.live.get().unwrap().taps.tell(t, &AgentEvent::Text { delta: "Reading the form.".into() }, None, Some("run-1"));
        until_view(&view, vcx, "the studio reads the thread as running", |_| env.live_status(copy).as_deref() == Some("running"));
        let said = |v: &ThreadView| v.model.items.iter().map(text_of).collect::<String>();
        let off = |v: &ThreadView| v.model.items.iter().filter(|i| matches!(i, Item::System(s) if s.as_ref() == "Laptop is off.")).count();
        until_view(&view, vcx, "the run's words show", |v| said(v).contains("Reading the form."));
        assert_eq!(view.read_with(vcx, |v, _| off(v)), 0, "control: no off line while the laptop is on");

        nova_data::testing::Pair::stop(&laptop);
        until_view(&view, vcx, "the thread says the laptop is off", |v| off(v) == 1);
        view.read_with(vcx, |v, _| {
            assert!(said(v).contains("Reading the form."), "what the run showed stays: {:?}", v.model.items);
            assert!(!v.model.items.iter().any(|i| matches!(i, Item::Thinking { .. })), "nothing says it is still at work: {:?}", v.model.items);
        });
        api.live.get().unwrap().peers.get().unwrap().shutdown();
    }

    /// The same when the laptop's shell still calls the thread done as it goes off (its run began with words and moved no
    /// status): the thread says the laptop is off all the same. Control: the studio read the thread as done while the
    /// words showed.
    #[gpui::test]
    fn a_thread_whose_computer_goes_off_while_its_shell_says_done_says_so(cx: &mut TestAppContext) {
        use std::sync::atomic::Ordering::SeqCst;
        let (laptop, api, t, copy) = a_thread_from_the_laptop("chat-off-done", "done", cx);
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(copy)), cx));
        let env = nova_data::peers::env(&api).expect("the studio's channel runs");
        let _held = env.watch_thread(copy);
        let there = nova_data::peers::env(&laptop.api).expect("the laptop's channel runs");
        until_view(&view, vcx, "the laptop serves the studio's watch", |_| there.watched.load(SeqCst) > 0);
        // The run's first event comes first, as above.
        laptop.api.live.get().unwrap().taps.tell(t, &AgentEvent::Text { delta: "Reading the form.".into() }, None, Some("run-1"));
        until_view(&view, vcx, "the studio reads the thread as done", |_| env.live_status(copy).as_deref() == Some("done"));
        let said = |v: &ThreadView| v.model.items.iter().map(text_of).collect::<String>();
        let off = |v: &ThreadView| v.model.items.iter().filter(|i| matches!(i, Item::System(s) if s.as_ref() == "Laptop is off.")).count();
        until_view(&view, vcx, "the run's words show", |v| said(v).contains("Reading the form."));
        assert_eq!(env.live_status(copy).as_deref(), Some("done"), "control: the shell still calls the thread done");

        nova_data::testing::Pair::stop(&laptop);
        until_view(&view, vcx, "the thread says the laptop is off", |v| off(v) == 1);
        view.read_with(vcx, |v, _| assert!(said(v).contains("Reading the form."), "what the run showed stays: {:?}", v.model.items));
        api.live.get().unwrap().peers.get().unwrap().shutdown();
    }

    /// A thread another of the person's computers runs, opened here mid-turn when the device sync has already brought
    /// the words and a step of its run, then shown again from the run so far (another hold, as when the link comes
    /// back): each shows once each time. The run shows live, so its stored rows wait for the run's end. Control: before
    /// the watch, the stored rows show. The step has no tool-call id, so nothing else can join it to its stored row.
    #[gpui::test]
    fn a_run_from_another_computer_shows_what_the_sync_brought_once(cx: &mut TestAppContext) {
        let (laptop, api, t, copy) = a_thread_from_the_laptop("chat-live-once", "running", cx);
        let live = laptop.api.live.get().unwrap();
        live.keep_member_event(t, "run-1", "claude", &AgentEvent::Text { delta: "Reading the form.".into() }).unwrap();
        let step: AgentEvent = serde_json::from_value(serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": "form.tsx", "status": "done" })).unwrap();
        live.keep_member_event(t, "run-1", "claude", &step).unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(20);
        let synced = |kind: &str| api.store.lock().unwrap().messages(copy, 0, 100).unwrap().iter().any(|m| m.kind == kind);
        while !(synced("step") && synced("text")) {
            assert!(std::time::Instant::now() < end, "timed out: the device sync brings the words and the step");
            std::thread::sleep(Duration::from_millis(10));
        }
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(copy)), cx));
        // The words before a step fold into the work as a line of it.
        let lines = |v: &ThreadView| {
            (v.model.items.iter())
                .flat_map(|i| match i {
                    Item::Activity { steps, .. } => steps.clone(),
                    Item::Message { work: Some(w), .. } => w.steps.clone(),
                    _ => vec![],
                })
                .map(|s| format!("{} {}\n", s.text, s.meta.unwrap_or_default()))
                .collect::<String>()
        };
        let steps = |v: &ThreadView| lines(v).matches("form.tsx").count();
        let words = |v: &ThreadView| (v.model.items.iter().map(text_of).collect::<String>() + &lines(v)).matches("Reading the form.").count();
        let once = |v: &ThreadView| (steps(v), words(v));
        vcx.run_until_parked();
        assert_eq!(view.read_with(vcx, |v, _| once(v)), (1, 1), "control: the stored rows show: {:?}", view.read_with(vcx, |v, _| v.model.items.clone()));

        let env = nova_data::peers::env(&api).expect("the studio's channel runs");
        let _held = env.watch_thread(copy);
        until_view(&view, vcx, "the run so far shows live", |v| v.following);
        vcx.run_until_parked();
        view.read_with(vcx, |v, _| assert_eq!(once(v), (1, 1), "opened mid-turn: each once: {:?}", v.model.items));

        // Shown again from the run so far: the window reads the thread again, then the run.
        view.update(vcx, |v, _| v.model.items.push(Item::System("before".into())));
        let _again = env.watch_thread(copy);
        until_view(&view, vcx, "the run shows again", |v| v.following && !v.model.items.iter().any(|i| matches!(i, Item::System(s) if s.as_ref() == "before")));
        vcx.run_until_parked();
        view.read_with(vcx, |v, _| assert_eq!(once(v), (1, 1), "shown again: each once: {:?}", v.model.items));
        api.live.get().unwrap().peers.get().unwrap().shutdown();
        nova_data::testing::Pair::stop(&laptop);
    }

    /// A thread with the person and Claude Code, a plain agent with no model picked in it yet.
    fn plain_agent_thread(tag: &str, cx: &mut TestAppContext) -> (Arc<Api>, i64) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes(tag), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let id = api.create_thread("tiers".into(), "claude".into(), None, None, None).unwrap();
        {
            let s = api.store.lock().unwrap();
            let chat = s.ensure_thread_chat(id).unwrap();
            s.add_chat_member(&chat, &ChatMember::person("me", "Jordan Lee")).unwrap();
            s.add_chat_member(&chat, &ChatMember::agent("claude", "Claude Code", "claude", AgentOrigin::AddedBy { by: "me".into() })).unwrap();
        }
        (api, id)
    }

    /// A room's members start on the default-model order: a model the message names, then a Pilot's own, then Settings'
    /// default for its agent, then the card. A cell of the router's table is no default (it answered before when nothing
    /// was set), and a model the message names comes before a Pilot's own (it came after).
    #[gpui::test]
    fn a_rooms_members_start_on_the_named_then_the_pilots_then_settings_then_the_card(cx: &mut TestAppContext) {
        use nova_data::sequence_core::router::{AgentSettings, Target, TaskClass};
        let (api, id) = plain_agent_thread("c1b-room", cx);
        let data = cx.update(|cx| cx.global::<nova_data::Data>().paths.data.clone());
        let mut table = AgentSettings::default();
        let cell = Target { provider: "codex".into(), model: "gpt-6-sol".into(), effort: Some("high".into()) };
        table.table.entry(Default::default()).or_default().insert(TaskClass::Basic, cell);
        nova_data::sequence_core::router::save(&data.join("agent-settings.json"), &table).unwrap();
        let chat = super::super::real::chat_id(id);
        let turn = |plain: Vec<(String, String, String)>, pilots: Vec<PilotRow>| {
            let callees = plain.iter().map(|p| p.0.clone()).chain(pilots.iter().map(|p| p.0.clone())).collect();
            GroupTurn { chat: chat.clone(), from: "me".into(), marks: vec![], callees, plain, pilots, note: None }
        };
        let codex = || vec![("codex".to_string(), "Codex".to_string(), "codex".to_string())];
        assert!(missing_model(&api, id, &turn(codex(), vec![]), "hi").is_some(), "a router cell is no default: the card asks");
        let ada = vec![("ada".to_string(), "Ada".to_string(), "claude".to_string(), Some("haiku".to_string()), None)];
        assert!(missing_model(&api, id, &turn(vec![], ada), "use Sonnet please").is_none());
        let kept = |m: &str| api.store.lock().unwrap().member_model(&chat, m).map(|m| m.model);
        assert_eq!(kept("ada").as_deref(), Some("sonnet"), "the model named before the Pilot's own");
        api.store.lock().unwrap().app_settings_set(None, &serde_json::json!({ "default_model": { "provider": "codex", "model": "gpt-6-luna" } })).unwrap();
        assert!(missing_model(&api, id, &turn(codex(), vec![]), "hi").is_none());
        assert_eq!(kept("codex").as_deref(), Some("gpt-6-luna"), "control: Settings' default for its agent");
    }

    /// Contract change (T59 and T60, revised by 363: calling @codex or
    /// @claude opens an approval-style card to choose model and effort): a plain call on an agent
    /// with no model posts the card and holds the turn; the card's Start keeps the pick (its own
    /// first row is the provider's default) and the held turn runs once: one reply, no plan.
    /// Asking for a plan makes the plan.
    #[gpui::test]
    fn a_plain_call_asks_the_model_card_then_runs(cx: &mut TestAppContext) {
        let (api, id) = plain_agent_thread("chat-model-default", cx);
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        let send = |text: &str, cx: &mut VisualTestContext| {
            composer.update(cx, |c, cx| {
                c.set_text(text, cx);
                c.send(cx);
            });
            cx.run_until_parked();
        };
        send("@Claude hi", cx);
        let ix = view.read_with(cx, |v, _| {
            assert!(v.held.is_some(), "the turn waits on the card");
            v.model.items.iter().position(|i| matches!(i, Item::ModelPick(_))).expect("the call card asks model and effort")
        });
        assert!(api.store.lock().unwrap().member_model(&super::super::real::chat_id(id), "claude").is_none(), "no silent default: the person picks");
        view.update(cx, |v, cx| v.start_card(ix, cx));
        wait(cx, &view, |v| v.turn.is_idle());
        let picked = api.store.lock().unwrap().member_model(&super::super::real::chat_id(id), "claude").expect("the card's pick is kept");
        assert_eq!(Some(picked.clone()), provider_default("claude"), "the card opens on the provider's own default");
        let said: Vec<Option<String>> = api.store.lock().unwrap().transcript(id, 10).unwrap().into_iter().map(|m| m.author).collect();
        assert_eq!(said, [Some("me".to_string()), Some("claude".into())], "one agent reply");
        assert!(api.goal_get(id).unwrap().is_none(), "no plan card for a plain mention");
        view.read_with(cx, |v, _| {
            // Ticket 363: the reply header names the agent only; the model it ran on
            // lives on the member's header chip (picked.label) and in the model menu.
            let ix = v.model.items.iter().rposition(|i| matches!(i, Item::Message { who: data::Who::Pilot(_), .. })).expect("the reply");
            let Item::Message { who, .. } = &v.model.items[ix] else { unreachable!() };
            assert_eq!(who.name(), "Claude Code");
            let chip = v.model.members.as_ref().and_then(|m| m.agents.iter().find(|a| a.id.as_ref() == "claude")).expect("claude's chip");
            assert_eq!(chip.model.as_ref(), picked.label("claude"), "the model reads on the member's chip");
        });
        send("@Claude plan the launch", cx);
        wait(cx, &view, |v| v.turn.is_idle());
        let g = api.goal_get(id).unwrap().expect("an asked plan makes the plan card");
        assert_eq!((g.title.as_str(), g.steps.len()), ("Plan the launch", 1));
    }

    /// The card lingered after Start, so the click removes the card and takes the held turn at once;
    /// the pick is written and the turn started after, off the UI thread. A pick that names no model starts nothing
    /// and keeps both the card and the turn it holds (the control).
    #[gpui::test]
    fn start_removes_the_model_card_at_once_and_a_bad_pick_keeps_it(cx: &mut TestAppContext) {
        let (api, id) = plain_agent_thread("chat-model-start", cx);
        let key = crate::real::thread_key(id);
        let chat = super::super::real::chat_id(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("@Claude hi", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        let card = |v: &ThreadView| v.model.items.iter().position(|i| matches!(i, Item::ModelPick(_)));
        let ix = view.read_with(cx, |v, _| card(v)).expect("the call card asks");
        // A pick past the card's models: nothing is taken, nothing is lost.
        let good = view.update(cx, |v, cx| {
            let Some(Item::ModelPick(c)) = v.model.items.get_mut(ix) else { unreachable!() };
            let good = std::mem::replace(&mut c.model, c.models.len());
            v.start_card(ix, cx);
            good
        });
        cx.run_until_parked();
        view.update(cx, |v, _| {
            assert!(card(v) == Some(ix) && v.held.is_some() && v.turn.is_idle(), "a bad pick keeps the card and the held turn");
            let Some(Item::ModelPick(c)) = v.model.items.get_mut(ix) else { unreachable!() };
            c.model = good;
        });
        assert!(api.store.lock().unwrap().member_model(&chat, "claude").is_none(), "and keeps no model");
        // Start: before anything else runs, the card is gone and the turn is taken, so a second Start (Enter fires from
        // two places) finds nothing to start.
        view.update(cx, |v, cx| {
            v.start_card(ix, cx);
            assert!(card(v).is_none() && v.held.is_none(), "the card goes with the click");
            v.start_card(ix, cx);
        });
        assert!(api.store.lock().unwrap().member_model(&chat, "claude").is_none(), "the write waits for the executor, off the click");
        wait(cx, &view, |v| v.turn.is_idle() && v.model.items.iter().any(|i| matches!(i, Item::Message { who: data::Who::Pilot(_), .. })));
        assert!(api.store.lock().unwrap().member_model(&chat, "claude").is_some(), "then the pick is kept");
        let said: Vec<Option<String>> = api.store.lock().unwrap().transcript(id, 10).unwrap().into_iter().map(|m| m.author).collect();
        assert_eq!(said, [Some("me".to_string()), Some("claude".into())], "and the held turn ran once");
    }

    /// A channel with a Pilot in it: the store thread, the person, and the Pilot (joined by the first @).
    fn pilot_channel_thread(tag: &str, cx: &mut TestAppContext, model: Option<&str>) -> (Arc<Api>, i64, String) {
        use nova_data::sequence_core::teammates::Draft;
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes(tag), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let id = api.create_thread("launch".into(), "claude".into(), None, None, None).unwrap();
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), model: model.map(str::to_string), ..Draft::default() }, None, None).expect("a pilot");
        {
            let s = api.store.lock().unwrap();
            let chat = s.ensure_thread_chat(id).unwrap();
            s.add_chat_member(&chat, &ChatMember::person("me", "Jordan Lee")).unwrap();
        }
        (api, id, mate.id)
    }

    /// A Pilot whose profile already has a model starts on it when mentioned in a channel; the
    /// model-ask card is only for a bare provider or a Pilot with no model chosen.
    #[gpui::test]
    fn a_pilot_with_a_model_starts_without_the_model_card(cx: &mut TestAppContext) {
        let (api, id, mate) = pilot_channel_thread("chat-pilot-own-model", cx, Some("opus"));
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("@Scout hi", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        view.read_with(cx, |v, _| {
            assert!(!v.model.items.iter().any(|i| matches!(i, Item::ModelPick(_))), "no model ask");
            assert!(v.held.is_none(), "nothing waits on a card");
        });
        wait(cx, &view, |v| v.turn.is_idle());
        let member = format!("mate:{mate}");
        let kept = api.store.lock().unwrap().member_model(&super::super::real::chat_id(id), &member).expect("the Pilot's own model is kept for this channel");
        assert_eq!(kept.model, "opus");
        assert!(view.read_with(cx, |v, _| v.model.items.iter().any(|i| matches!(i, Item::Message { who: data::Who::Pilot(_), .. } | Item::PilotLine { .. }))), "the turn ran at once");
    }

    /// Contract change: a Pilot already knows what it runs on, so summoning one shows no
    /// model picker. A Pilot with no model of its own starts at once on its agent's default,
    /// the first model its provider lists, and keeps it for this channel. Replaces the Nov 26 ask-once test.
    #[gpui::test]
    fn a_pilot_with_no_model_starts_on_its_agents_default_without_a_card(cx: &mut TestAppContext) {
        let (api, id, mate) = pilot_channel_thread("chat-pilot-ask", cx, None);
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("@Scout hi", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        view.read_with(cx, |v, _| {
            assert!(!v.model.items.iter().any(|i| matches!(i, Item::ModelPick(_))), "no model picker on a mention");
            assert!(v.held.is_none(), "nothing waits");
        });
        wait(cx, &view, |v| v.turn.is_idle());
        let kept = api.store.lock().unwrap().member_model(&super::super::real::chat_id(id), &format!("mate:{mate}")).expect("the Pilot starts on a model");
        assert_eq!(Some(kept.model), provider_default("claude").map(|m| m.model), "its agent's default");
        assert!(view.read_with(cx, |v, _| v.model.items.iter().any(|i| matches!(i, Item::Message { who: data::Who::Pilot(_), .. } | Item::PilotLine { .. }))), "the turn ran at once");
    }

    /// Start by hand. A real press on the card's Start takes the card off inside that press,
    /// before the pick is kept or the agent has answered, and the held turn then runs to its answer. Rewritten when
    /// a Pilot stopped asking, so the card is a plain agent's.
    #[gpui::test]
    fn a_press_on_start_takes_the_card_off_at_once_and_the_turn_runs(cx: &mut TestAppContext) {
        let (api, id) = plain_agent_thread("chat-start-press", cx);
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("@Claude hi", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let ix = view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::ModelPick(_))).expect("the ask card"));
        let at = cx.debug_bounds(Box::leak(format!("mp-start-{ix}").into_boxed_str())).expect("the card's Start").center();
        let (chat, member) = (super::super::real::chat_id(id), "claude".to_string());
        let carded = |v: &ThreadView| v.model.items.iter().any(|i| matches!(i, Item::ModelPick(_)));
        let answered = |v: &ThreadView| v.model.items.iter().any(|i| matches!(i, Item::Message { who: data::Who::Pilot(_), .. } | Item::PilotLine { .. }));
        assert!(view.read_with(cx, |v, _| carded(v) && v.held.is_some() && !answered(v)), "control: the card holds the turn");
        // The press and what it left, in one update: nothing off the UI thread has run yet.
        cx.update(|window, cx| {
            let (position, modifiers, button) = (at, gpui::Modifiers::none(), gpui::MouseButton::Left);
            window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent { position, modifiers, button, click_count: 1, first_mouse: false }), cx);
            window.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { position, modifiers, button, click_count: 1 }), cx);
            let v = view.read(cx);
            assert!(!carded(v) && v.held.is_none(), "the card went with the press");
            assert!(api.store.lock().unwrap().member_model(&chat, &member).is_none(), "before the pick was kept");
        });
        wait(cx, &view, |v| v.turn.is_idle() && answered(v));
        assert!(api.store.lock().unwrap().member_model(&chat, &member).is_some(), "the pick is kept for the Pilot in this channel");
        assert!(view.read_with(cx, |v, _| !carded(v)), "and the card stays gone");
    }

    /// Contract change: a Pilot's own model is never asked again, so the card opens on the
    /// provider's first model and only when a Pilot with no model has a choice. One model starts it at once.
    #[test]
    fn the_pilot_card_opens_on_the_providers_first_model() {
        let reg = Api::list_models();
        let Some(p) = reg.provider("claude") else { return };
        let ids: Vec<&str> = p.models.iter().filter(|m| m.id != "default").map(|m| m.id.as_str()).collect();
        if ids.len() < 2 {
            return;
        }
        let PilotAsk::Card(c) = pilot_card("mate:x", "Scout", "claude", None, None) else { panic!("two or more models ask") };
        assert_eq!(c.models[0].1.as_ref(), ids[0], "the provider's first model leads and is preselected");
        assert_eq!(c.model, 0);
        assert!(matches!(pilot_card("mate:x", "Scout", "no-such-provider", None, None), PilotAsk::None));
    }

    /// Switching models on the ask card keeps the chosen effort id when the new model supports it, and the card lists
    /// the provider's models in registry order. Rewritten when a Pilot stopped asking, so the card is a
    /// plain agent's.
    #[gpui::test]
    fn switching_model_on_card_preserves_effort_and_keeps_registry_order(cx: &mut TestAppContext) {
        let (api, id) = plain_agent_thread("chat-card-effort-keep", cx);
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("@Claude check this", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        let ix = view.read_with(cx, |v, _| {
            v.model.items.iter().position(|i| matches!(i, Item::ModelPick(_))).expect("ask card")
        });
        // Check order: the provider's first ("opus") is at 0, the rest stay in registry order.
        let reg = Api::list_models();
        let reg_ids: Vec<String> = reg
            .provider("claude")
            .unwrap()
            .models
            .iter()
            .filter(|m| m.id != "default" && m.id != "opus")
            .map(|m| m.id.clone())
            .collect();
        let (card_rest, high_ix, target_m) = view.read_with(cx, |v, _| {
            let Item::ModelPick(c) = &v.model.items[ix] else { panic!() };
            assert_eq!(c.models[0].1.as_ref(), "opus");
            let rest: Vec<String> = c.models.iter().skip(1).map(|m| m.1.to_string()).collect();
            let high = c.efforts.iter().position(|e| e.1.as_ref() == "high").expect("opus has high");
            let next_m = c
                .models
                .iter()
                .enumerate()
                .skip(1)
                .find(|(_, m)| efforts_of("claude", &m.1).0.iter().any(|e| e.1.as_ref() == "high"))
                .map(|(i, _)| i)
                .expect("another claude model supports high");
            (rest, high, next_m)
        });
        assert_eq!(card_rest, reg_ids[..card_rest.len()], "non-default models stay in registry order");
        view.update(cx, |v, cx| {
            v.pick_card(ix, None, Some(high_ix), cx);
            v.pick_card(ix, Some(target_m), None, cx);
        });
        view.read_with(cx, |v, _| {
            let Item::ModelPick(c) = &v.model.items[ix] else { panic!() };
            assert_eq!(c.efforts[c.effort].1.as_ref(), "high", "effort id kept across model switch");
        });
        let _ = api;
    }

    /// Esc cancels the held model-ask card without saving or running; Enter starts with the preselected model.
    /// Rewritten when a Pilot stopped asking, so the card is a plain agent's.
    #[gpui::test]
    fn channel_model_card_escape_cancels_and_enter_starts(cx: &mut TestAppContext) {
        let (api, id) = plain_agent_thread("chat-card-keys", cx);
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        let chat = super::super::real::chat_id(id);
        let member = "claude".to_string();

        composer.update(cx, |c, cx| {
            c.set_text("@Claude first", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        assert!(view.read_with(cx, |v, _| v.held.is_some()), "first ask holds turn");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        view.read_with(cx, |v, _| {
            assert!(v.held.is_none(), "Esc clears held turn");
            assert!(!v.model.items.iter().any(|i| matches!(i, Item::ModelPick(_))), "Esc removes card");
        });
        assert!(api.store.lock().unwrap().member_model(&chat, &member).is_none(), "Esc saves nothing");

        // Second call asks again; pressing Enter with empty composer starts the turn.
        composer.update(cx, |c, cx| {
            c.set_text("@Claude second", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        assert!(view.read_with(cx, |v, _| v.held.is_some()), "cancelled call asks again");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        wait(cx, &view, |v| v.turn.is_idle());
        assert!(api.store.lock().unwrap().member_model(&chat, &member).is_some(), "Enter keeps picked model");
        assert!(
            view.read_with(cx, |v, _| v.model.items.iter().any(|i| matches!(i, Item::Message { who: data::Who::Pilot(_), .. } | Item::PilotLine { .. }))),
            "Enter runs the held turn"
        );
    }

    /// /model, ported from the old app: "/model Sonnet high" sets the model of the agent here that runs it (no turn runs),
    /// and its header chip reads it.
    #[gpui::test]
    fn slash_model_sets_the_agents_model(cx: &mut TestAppContext) {
        let (api, id) = plain_agent_thread("chat-slash-model", cx);
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.read_with(cx, |c, _| assert!(c.command_matches("mo").iter().any(|c| c.name == "/model"), "the / list offers /model"));
        composer.update(cx, |c, cx| {
            c.set_text("/model Sonnet high", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        let m = api.store.lock().unwrap().member_model(&super::super::real::chat_id(id), "claude").unwrap();
        assert_eq!((m.model.as_str(), m.effort.as_deref()), ("sonnet", Some("high")));
        view.read_with(cx, |v, _| {
            assert!(v.turn.is_idle() && v.model.items.is_empty(), "a command runs nothing and posts nothing");
            // 1035: the chip reads the exact name, never the bare family.
            assert_eq!(v.model.members.as_ref().unwrap().agents[0].model.as_ref(), "Sonnet 5.5 High");
        });
    }

    /// A room's member starts on Settings' default of its thread's workspace: one that sets its own gives that model
    /// while Main holds another, and a thread in no such workspace gives Main's.
    #[gpui::test]
    fn a_rooms_member_starts_on_its_threads_workspace_default(cx: &mut TestAppContext) {
        let (api, id) = plain_agent_thread("c1b-room-workspace", cx);
        let main = api.create_thread("main tiers".into(), "claude".into(), None, None, None).unwrap();
        let own = api.workspaces_create("Studio".into(), "me".into()).unwrap().id;
        {
            let s = api.store.lock().unwrap();
            let chat = s.ensure_thread_chat(main).unwrap();
            s.add_chat_member(&chat, &ChatMember::person("me", "Jordan Lee")).unwrap();
            s.add_chat_member(&chat, &ChatMember::agent("claude", "Claude Code", "claude", AgentOrigin::AddedBy { by: "me".into() })).unwrap();
            s.set_thread_workspace(id, &own).unwrap();
            s.app_settings_set(None, &serde_json::json!({ "default_model": { "provider": "claude", "model": "opus" } })).unwrap();
            s.app_settings_set(Some(&own), &serde_json::json!({ "default_model": { "provider": "claude", "model": "sonnet" } })).unwrap();
        }
        let started = |thread: i64, cx: &mut TestAppContext| {
            let key = crate::real::thread_key(thread);
            let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
            let composer = view.read_with(cx, |v, _| v.composer.clone());
            composer.update(cx, |c, cx| {
                c.set_text("@Claude draft the tiers", cx);
                c.send(cx);
            });
            cx.run_until_parked();
            assert!(view.read_with(cx, |v, _| v.held.is_none()), "a default applies: no card");
            wait(cx, &view, |v| v.turn.is_idle());
            api.store.lock().unwrap().member_model(&super::super::real::chat_id(thread), "claude").map(|m| m.model)
        };
        assert_eq!(started(id, cx).as_deref(), Some("sonnet"), "the workspace's own default");
        assert_eq!(started(main, cx).as_deref(), Some("opus"), "Main's");
    }

    /// Only the sender's own words pick a member's model: a model another person named in the room, even in the message
    /// the send replies to, is not taken, so the card asks. (`real_send`'s text is the composer's; a reply's quote rides
    /// apart from it.)
    #[gpui::test]
    fn a_model_someone_else_named_does_not_pick_the_members(cx: &mut TestAppContext) {
        let (api, id) = plain_agent_thread("c1b-room-others", cx);
        let said = {
            let s = api.store.lock().unwrap();
            let chat = s.ensure_thread_chat(id).unwrap();
            s.add_chat_member(&chat, &ChatMember::person("priya", "Priya Shah")).unwrap();
            s.add_message_by(id, "user", "text", "@Claude use Sonnet high and draft the tiers", Some("priya")).unwrap()
        };
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let ix = view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Message { id: Some(k), .. } if *k == said)).expect("Priya's line"));
        view.update_in(cx, |v, window, cx| v.start_reply(ix, window, cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("@Claude go ahead", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        assert!(view.read_with(cx, |v, _| v.held.is_some()), "the card asks: {:?}", view.read_with(cx, |v, _| v.model.items.clone()));
        assert_eq!(api.store.lock().unwrap().member_model(&super::super::real::chat_id(id), "claude"), None, "Priya's Sonnet is not kept");
    }

    /// "use Sonnet high" in the message picks the model: no card, and the turn starts at once.
    #[gpui::test]
    fn a_message_that_names_a_model_starts_the_plain_agent_at_once(cx: &mut TestAppContext) {
        let (api, id) = plain_agent_thread("chat-model-named", cx);
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("@Claude use Sonnet high and draft the tiers", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        // No card held the turn: it runs, or under load the fake Pilot has already answered (the flake was asserting
        // "running" after the answer landed).
        view.read_with(cx, |v, _| {
            let answered = v.model.items.iter().any(|i| matches!(i, Item::Message { who: data::Who::Pilot(_), .. } | Item::PilotLine { .. }));
            assert!(v.held.is_none() && (v.turn.is_running() || answered), "{:?}", v.model.items);
        });
        wait(cx, &view, |v| v.turn.is_idle());
        let m = api.store.lock().unwrap().member_model(&super::super::real::chat_id(id), "claude").unwrap();
        assert_eq!((m.model.as_str(), m.effort.as_deref()), ("sonnet", Some("high")));
    }

    /// Replaces the earlier "in its chat box": no box holds a model; a chat thread has no line under its
    /// box, so its model is not drawn there either.
    #[gpui::test]
    fn a_chat_threads_box_holds_no_model(cx: &mut TestAppContext) {
        let (api, id) = plain_agent_thread("chat-model-in-box", cx);
        {
            let s = api.store.lock().unwrap();
            let chat = s.ensure_thread_chat(id).unwrap();
            s.set_member_model(&chat, "claude", &MemberModel { model: "sonnet".into(), effort: None }).unwrap();
        }
        let key = crate::real::thread_key(id);
        let (_view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let cid = format!("composer-{key}");
        assert!(cx.debug_bounds(Box::leak(format!("{cid}-send-slot").into_boxed_str())).is_some(), "control: the box is drawn");
        assert!(cx.debug_bounds(Box::leak(format!("{cid}-model").into_boxed_str())).is_none(), "no model in the box");
        assert!(cx.debug_bounds("origin-line").is_none(), "no line under a chat thread's box");
    }

    /// Contract change (was T58's 24 px "joined the thread" meta row): a join draws no line
    /// of its own, since the name row already says who speaks; the joining speaker's group keeps the gap between groups.
    #[gpui::test]
    fn a_join_draws_no_line_of_its_own_and_groups_keep_their_gap(cx: &mut TestAppContext) {
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-spacing"), cx));
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        let person = data::Who::Person { name: "Bank".into(), initials: "BA".into(), fill: 0x5b7cfa };
        let mut joined = Item::message(data::Who::Pilot(nova_kit::icons::Mark::Scout), "12:07 AM", vec![data::Span::Text("Here is the tree.".into())]);
        if let Item::Message { joined: j, .. } = &mut joined {
            *j = true;
        }
        let items = vec![
            Item::message(person.clone(), "12:06 AM", vec![data::Span::Text("hi".into())]),
            joined,
            Item::message(person, "12:40 AM", vec![data::Span::Text("thanks".into())]),
        ];
        view.update(cx, |v, cx| {
            v.set_items(items);
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let at = |s: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s}"));
        let (a, b, c) = (at("msg-row-0", cx), at("msg-row-1", cx), at("msg-row-2", cx));
        let bottom = |r: gpui::Bounds<gpui::Pixels>| f32::from(r.origin.y + r.size.height);
        assert!(cx.debug_bounds("joined-1").is_none(), "no joined line of its own: the name row says who");
        assert!((f32::from(b.origin.y) - bottom(a) - super::super::items::MESSAGE_GAP).abs() < 0.5, "the joining speaker's group keeps the gap: {a:?} {b:?}");
        assert!((f32::from(c.origin.y) - bottom(b) - super::super::items::MESSAGE_GAP).abs() < 0.5, "16 between groups: {b:?} {c:?}");
    }

    #[gpui::test]
    fn goals_and_the_queue_go_to_the_store(cx: &mut TestAppContext) {
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-goal"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let id = api.create_thread("Launch".into(), "claude".into(), None, None, None).unwrap();
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        view.update(cx, |v, cx| {
            v.real_goal(GoalOp::Set("Ship the signup form".into()), cx);
            v.real_goal(GoalOp::Queue("Ask for final copy".into()), cx);
            v.real_goal(GoalOp::Queue("Draft the launch email".into()), cx);
            v.move_queued(1, 0, cx);
            v.toggle_pause(cx);
        });
        cx.run_until_parked();
        view.read_with(cx, |v, _| {
            let g = v.model.goal.as_ref().expect("the goal from goal_get");
            assert_eq!(g.title.as_ref(), "Ship the signup form");
            assert_eq!(g.queue, vec![SharedString::from("Draft the launch email"), "Ask for final copy".into()]);
            assert!(g.paused);
        });
        assert_eq!(api.queue_list(id).unwrap()[0].text, "Draft the launch email");
        view.update(cx, |v, cx| {
            v.remove_queued(0, cx);
            v.stop_goal(cx);
        });
        assert_eq!(api.queue_list(id).unwrap().len(), 1);
        // Contract change: the message still waiting used to vanish with the goal's bar, though the
        // store kept it and would send it. Now the bar goes and the queue stays in sight by itself.
        view.read_with(cx, |v, _| {
            let g = v.model.goal.as_ref().expect("the message that still waits keeps the tray");
            assert!(g.bare(), "a stopped goal leaves the tray: no title and no steps, {g:?}");
            assert_eq!(g.queue, vec![SharedString::from("Ask for final copy")]);
            // SURFACES: a coding thread draws it as a ghost, not a tray of its own.
            assert!(v.bare_tray(g) && v.ghosts() && v.shown_goal().is_none(), "drawn as a ghost alone");
        });
        view.update(cx, |v, cx| v.remove_queued(0, cx));
        view.read_with(cx, |v, _| assert!(v.model.goal.is_none(), "nothing waits and no goal: no tray"));
    }

    /// The sidebar's row for Pilot `id`: its status line and whether it is at work (its mark moving).
    fn sidebar_row(api: &nova_data::Api, id: &str) -> Option<(String, bool)> {
        crate::real::sidebar(api).direct.into_iter().find(|d| d.key.as_ref() == id).map(|d| (d.status.to_string(), d.working))
    }

    /// B6 (it kept saying Idle): a Pilot answering in a channel reads Working
    /// in the sidebar for as long as its run goes, and Idle once the turn is over. Red before: a channel turn runs no
    /// thread of the Pilot's own, so the status never left Idle.
    #[gpui::test]
    fn a_pilot_reads_working_in_the_sidebar_while_it_answers_in_a_channel(cx: &mut TestAppContext) {
        use nova_data::sequence_core::teammates::Teammate;
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-working"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let wren: Teammate = serde_json::from_value(serde_json::json!({ "id": "wren", "name": "Wren", "agent": "codex" })).unwrap();
        let id = {
            let s = api.store.lock().unwrap();
            s.put_teammate(&wren).unwrap();
            let id = s.create_thread("hi", "claude", None).unwrap();
            s.add_thread_person(id, "me", "Ana Ruiz").unwrap();
            s.add_thread_teammate(id, "wren", "me").unwrap();
            id
        };
        assert_eq!(sidebar_row(&api, "wren"), Some(("Idle".into(), false)));
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (a2, s2) = (api.clone(), seen.clone());
        let emit: seq_shell::team::MemberEmit = Arc::new(move |_, _| s2.lock().unwrap().push(sidebar_row(&a2, "wren")));
        let chat = nova_data::sequence_core::groupchat::chat_id_of(id);
        let replies = seq_shell::rt::block_on(api.group_chat_turn(chat, id, "me".into(), "@Wren what can I build here?".into(), vec![], emit, || None)).unwrap();
        assert_eq!(replies.len(), 1, "Wren answered");
        let seen = seen.lock().unwrap().clone();
        assert!(!seen.is_empty() && seen.iter().all(|r| *r == Some(("Working".into(), true))), "Working while her run goes: {seen:?}");
        assert_eq!(sidebar_row(&api, "wren"), Some(("Idle".into(), false)), "Idle once the turn is over");
    }

    /// A lost sign-in on the real app's path: a thread made by New runs its agent as a group-chat member, and a signed-out
    /// Codex there handed the card the provider's raw 401 (a URL, header names, a request id) as its first line. The
    /// member's error is worded as every other turn's is, so the card can say the plain sentence and offer Sign in.
    #[gpui::test]
    fn a_signed_out_member_turn_is_worded_before_the_card(cx: &mut TestAppContext) {
        use nova_data::sequence_core::teammates::Teammate;
        init(cx);
        cx.executor().allow_parking();
        // nextest runs this test in a process of its own: the fake Codex of this process answers with a 401.
        std::env::set_var("FAKE_AUTH", "1");
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-signed-out-member"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let wren: Teammate = serde_json::from_value(serde_json::json!({ "id": "wren", "name": "Wren", "agent": "codex" })).unwrap();
        let id = {
            let s = api.store.lock().unwrap();
            s.put_teammate(&wren).unwrap();
            let id = s.create_thread("hi", "codex", None).unwrap();
            s.add_thread_person(id, "me", "Ana Ruiz").unwrap();
            s.add_thread_teammate(id, "wren", "me").unwrap();
            id
        };
        let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
        let h = heard.clone();
        let emit: seq_shell::team::MemberEmit = Arc::new(move |_, ev| {
            if let nova_data::sequence_core::AgentEvent::Error { message } = ev {
                h.lock().unwrap().push(message);
            }
        });
        let chat = nova_data::sequence_core::groupchat::chat_id_of(id);
        let _ = seq_shell::rt::block_on(api.group_chat_turn(chat, id, "me".into(), "@Wren hello".into(), vec![], emit, || None));
        std::env::remove_var("FAKE_AUTH");
        let heard = heard.lock().unwrap().clone();
        assert!(heard.iter().any(|m| m.contains("401")), "control: the fake's 401 reached the view: {heard:?}");
        for m in &heard {
            assert_eq!(m.lines().next(), Some("Codex is signed out. Connect it in Settings."), "the first line is the plain one: {m}");
            assert!(m.contains("request id"), "the provider's text stays under it: {m}");
        }
    }

    /// B6 in a direct message: while the Pilot's DM thread runs, the sidebar reads it Working; settled, Idle. Red
    /// before: a DM is no side thread, so the core's status never saw it.
    #[gpui::test]
    fn a_pilot_reads_working_in_the_sidebar_while_its_direct_message_runs(cx: &mut TestAppContext) {
        use nova_data::sequence_core::teammates::Teammate;
        init(cx);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-dm-working"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let wren: Teammate = serde_json::from_value(serde_json::json!({ "id": "wren", "name": "Wren", "agent": "codex" })).unwrap();
        api.store.lock().unwrap().put_teammate(&wren).unwrap();
        let dm = api.teammate_dm("wren".into(), None).unwrap()["thread_id"].as_i64().unwrap();
        assert_eq!(sidebar_row(&api, "wren"), Some(("Idle".into(), false)));
        api.store.lock().unwrap().set_status(dm, "running").unwrap();
        assert_eq!(sidebar_row(&api, "wren"), Some(("Working".into(), true)));
        api.store.lock().unwrap().set_status(dm, "done").unwrap();
        assert_eq!(sidebar_row(&api, "wren"), Some(("Idle".into(), false)));
    }

    /// B6 (a session's tool list lacked the Sequence workspace tools): a build with no seqd.exe beside the app gave no
    /// agent Sequence's tools. A turn says so
    /// in one plain line, once; with the program there, nothing is said.
    #[gpui::test]
    fn a_turn_says_in_one_line_when_sequences_tools_program_is_missing(cx: &mut TestAppContext) {
        use nova_data::sequence_core::teammates::Teammate;
        let dir = std::env::temp_dir().join(format!("chat-seqd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let there = dir.join("seqd.exe");
        std::fs::write(&there, b"").unwrap();
        assert_eq!(super::super::real::tools_missing(&there), None, "the program is there: nothing to say");
        let missing = dir.join("gone").join("seqd.exe");
        let line = super::super::real::tools_missing(&missing).expect("missing");
        assert_eq!(line.as_ref(), "Pilots can't use Sequence's tools: seqd.exe is missing next to the app.");
        init(cx);
        cx.executor().allow_parking();
        // The run engine's seqd is a path this test owns, never the shared build's deps dir (ticket 256).
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_seqd("chat-seqd", missing.clone()), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        assert_eq!(api.live.get().unwrap().seqd, missing);
        assert!(!api.live.get().unwrap().seqd.is_file(), "like the owner's build, seqd is missing");
        let wren: Teammate = serde_json::from_value(serde_json::json!({ "id": "wren", "name": "Wren", "agent": "claude" })).unwrap();
        api.store.lock().unwrap().put_teammate(&wren).unwrap();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("dm:wren"), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        for ask in ["show me our tools", "set up a sample routine"] {
            composer.update(cx, |c, cx| {
                c.set_text(ask, cx);
                c.send(cx);
            });
            cx.run_until_parked();
            wait(cx, &view, |v| v.turn.is_idle());
        }
        let want = super::super::real::tools_missing_on(&api).expect("seqd is missing here");
        let lines = view.read_with(cx, |v, _| v.model.items.iter().filter(|i| matches!(i, Item::System(t) if t == &want)).count());
        assert_eq!(lines, 1, "said once, in one plain line");
    }

    /// T56 pills (autonomy-2 item 3): a thread on the fake CLI whose first turn streams `first` (a running turn), with
    /// `queued` sent while it runs, so it waits in the queue.
    fn queued_thread<'a>(cx: &'a mut TestAppContext, tag: &str, first: &str, queued: &str) -> (gpui::Entity<ThreadView>, &'a mut VisualTestContext, i64) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes(tag), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let folder = std::env::temp_dir().join(format!("{tag}-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let id = api.create_thread("Pills".into(), "claude".into(), None, Some(folder.to_string_lossy().into_owned()), None).unwrap();
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        for text in [first, queued] {
            composer.update(cx, |c, cx| {
                c.set_text(text, cx);
                c.send(cx);
            });
            cx.run_until_parked();
        }
        view.update(cx, |v, cx| v.reload_goal(cx));
        cx.run_until_parked();
        view.read_with(cx, |v, _| {
            assert!(v.turn.is_running(), "the first turn still runs");
            assert_eq!(v.model.real.as_ref().unwrap().queue_ids.len(), 1, "the message waits in the queue");
        });
        (view, cx, id)
    }

    fn texts(v: &ThreadView) -> Vec<String> {
        v.model.items.iter().map(|i| match i { Item::System(t) => format!("[{t}]"), i => text_of(i) }).collect()
    }

    fn mine(v: &ThreadView) -> Vec<String> {
        v.model.items.iter().filter(|i| matches!(i, Item::Message { who: data::Who::Person { .. }, .. } | Item::Bubble { .. })).map(text_of).collect()
    }

    /// Waits past the after-turn poll (8 x 250 ms) so a turn that should not come has had its chance.
    /// Lets the app's timers run 7.5 s of test time (a next turn the after-turn poll would start has started by then),
    /// in lockstep with a short real nap for the fake back end's thread: about 1 s of real time, not 3 (Speed's
    /// profile, Nov 24: these tests sat idle on real-time waits).
    fn settle(cx: &mut VisualTestContext) {
        for _ in 0..100 {
            cx.executor().advance_clock(Duration::from_millis(75));
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Steps test time and real time together, 10 ms each, until `done` holds. The deadline is real time and only a
    /// stuck back end reaches it; a loaded machine just takes more steps.
    fn step_until(cx: &mut VisualTestContext, what: &str, done: impl Fn(&mut VisualTestContext) -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(120);
        loop {
            cx.executor().advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
            if done(cx) {
                return;
            }
            assert!(std::time::Instant::now() < end, "never happened: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// [`wait`], with the test clock moving: the after-turn poll that sends the queue runs on timers.
    fn wait_ticking(cx: &mut VisualTestContext, view: &gpui::Entity<ThreadView>, done: impl Fn(&ThreadView) -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(120);
        loop {
            cx.executor().advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
            if view.read_with(cx, |v, _| done(v)) {
                return;
            }
            if std::time::Instant::now() >= end {
                panic!("not reached: {:?}", view.read_with(cx, |v, _| v.model.items.clone()));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The stored conversation's lines (a reopened thread), for what a turn answered.
    fn stored(cx: &mut VisualTestContext, id: i64) -> Vec<String> {
        let t = cx.update(|_, cx| data::source(cx).thread(&crate::real::thread_key(id)));
        t.items.iter().map(text_of).collect()
    }

    /// The stored line `text`, then an answer that echoes it.
    fn stored_answer(cx: &mut VisualTestContext, id: i64, text: &str) -> bool {
        let all = stored(cx, id);
        all.iter().position(|t| t == text).is_some_and(|at| all[at + 1..].iter().any(|t| t.contains(text)))
    }

    /// A message the queue refuses (over its 20,000 characters, say) while a turn runs says why and stays in the
    /// composer: it was silently lost.
    #[gpui::test]
    fn a_message_the_queue_refuses_says_why_and_stays(cx: &mut TestAppContext) {
        let (view, cx, _id) = queued_thread(cx, "queue-refused", "STREAM 40 50", "then the docs");
        let long = "x".repeat(20_001);
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text(&long, cx);
            c.send(cx);
        });
        cx.run_until_parked();
        view.update(cx, |v, cx| v.reload_goal(cx));
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| v.model.real.as_ref().unwrap().queue_ids.len()), 1, "nothing more was queued");
        let toasts = cx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts());
        assert!(toasts.iter().any(|t| t.contains("queued message")), "the refusal is shown: {toasts:?}");
        assert_eq!(composer.read_with(cx, |c, cx| c.text(cx)), long, "the words stay");
    }

    /// Gap 5: a message queued in a chat that is then closed is still sent. The back end takes
    /// the queue once the running turn ends and the thread is idle; the answer is stored for when the chat opens again.
    #[gpui::test]
    fn a_queued_message_is_sent_after_its_chat_is_closed(cx: &mut TestAppContext) {
        let (view, cx, id) = queued_thread(cx, "queue-closed", "STREAM 20 50", "then the docs");
        let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
        // The chat goes while the first turn still runs: its window, and with it the view.
        cx.update(|window, _| window.remove_window());
        drop(view);
        cx.run_until_parked();
        let sent = || {
            let s = api.store.lock().unwrap();
            s.queue_list(id).is_ok_and(|q| q.is_empty()) && s.last_reply(id).ok().flatten().is_some_and(|r| r.contains("then the docs"))
        };
        for _ in 0..120 {
            if sent() {
                break;
            }
            cx.executor().advance_clock(Duration::from_millis(250));
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(250));
        }
        assert!(sent(), "the queued message ran with no chat open: {:?}", api.store.lock().unwrap().last_reply(id));
    }

    /// Gap 5, review: the back end's sender starts with the turn, before anything is queued; it waits out the turn,
    /// so a message queued a while into it is still sent once the chat is closed. It looked once, found the queue
    /// empty and went.
    #[gpui::test]
    fn a_message_queued_well_into_the_turn_is_sent_after_its_chat_is_closed(cx: &mut TestAppContext) {
        let (view, cx, id) = closing_thread(cx, "queue-late", "STREAM 30 50");
        let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
        // Well into the turn, long after its sender began, the message is queued.
        std::thread::sleep(Duration::from_millis(600));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("then the docs", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        assert_eq!(api.queue_list(id).unwrap().len(), 1, "the message waits while the turn runs");
        cx.update(|window, _| window.remove_window());
        drop(view);
        assert!(wait_sent(cx, &api, id, "then the docs"), "the queued message ran with no chat open: {:?}", api.store.lock().unwrap().last_reply(id));
    }

    /// Gap 5, review: a chat closed just as its turn ends, while its `end_turn` still waits for the thread to settle,
    /// takes nothing from the queue; the back end sends it. That wait took the message and had nowhere to send it.
    #[gpui::test]
    fn a_chat_closed_as_its_turn_ends_leaves_the_queue_to_the_back_end(cx: &mut TestAppContext) {
        let (view, cx, id) = queued_thread(cx, "queue-ending", "STREAM 20 50", "then the docs");
        let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
        // The turn's end reaches the view, with no clock advanced: `end_turn`'s settle wait is spawned, not yet run.
        // It waits on the turn's end itself, not on a count of naps: under a loaded gate the fake agent's 1 s stream
        // outran a 4 s budget (Nov 24).
        until(cx, "the first turn ended", |cx| view.read_with(cx, |v, _| v.turn.is_idle()));
        cx.update(|window, _| window.remove_window());
        drop(view);
        // The closed chat's wait runs first and often, as it would if the back end were slow to look.
        for _ in 0..40 {
            cx.executor().advance_clock(Duration::from_millis(250));
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(wait_sent(cx, &api, id, "then the docs"), "the queued message was dropped: queue {:?}, last reply {:?}", api.queue_list(id).map(|q| q.len()), api.store.lock().unwrap().last_reply(id));
    }

    /// A notice in the chat box: when a turn fails over, the core's line shows over the chat
    /// box; its X puts it away, another failover brings it back, and the next turn takes it down. Without a note the
    /// line is made from the two agents.
    #[gpui::test]
    fn a_failover_says_so_over_the_chat_box_until_put_away_or_the_next_turn(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("dm:Scout"), cx));
        let frame = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
        frame(cx);
        assert!(cx.debug_bounds("composer-failover").is_none(), "control: no notice before a failover");
        let failover = |note: &str| Msg::Ev(serde_json::json!({ "type": "failover", "from": "claude", "to": "codex", "note": note }));
        view.update(cx, |v, cx| v.on_turn(failover("Claude Code stopped. Continuing on Codex."), cx));
        frame(cx);
        let (line, composer) = (cx.debug_bounds("failover-line").expect("the line"), cx.debug_bounds("composer-column").expect("the chat box's column"));
        assert!(composer.contains(&line.center()), "over the chat box: {line:?} {composer:?}");
        assert_eq!(view.read_with(cx, |v, _| v.failover_note.clone()).as_deref(), Some("Claude Code stopped. Continuing on Codex."));
        let x = cx.debug_bounds("failover-dismiss").expect("its X").center();
        cx.simulate_click(x, gpui::Modifiers::none());
        frame(cx);
        assert!(cx.debug_bounds("composer-failover").is_none(), "the X puts it away");
        view.update(cx, |v, cx| v.on_turn(failover(""), cx));
        frame(cx);
        assert_eq!(view.read_with(cx, |v, _| v.failover_note.clone()).as_deref(), Some("Claude Code stopped. Continuing on Codex."), "the same words without a note");
        view.update(cx, |v, cx| {
            let thinking = Item::Thinking { mark: Mark::Scout, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] };
            v.turn_move(TurnGo::Start { task: cx.spawn(async move |_, _| ()), thinking }, cx).unwrap();
        });
        frame(cx);
        assert!(cx.debug_bounds("composer-failover").is_none(), "the next turn takes it down");
    }

    /// Claude had said half a sentence when its limit moved the turn to Codex. In the live chat Codex's words start a
    /// paragraph of their own (a line of their own in a Pilot's chat), never glued on ("...the configSure, I'll...") and
    /// never after blank lines, whether or not the run sent a break before them. The batch goes through [`arrived`], as a
    /// wake's does, so a break and the words after it come merged.
    #[gpui::test]
    fn the_next_agents_words_after_a_failover_start_their_own_line_live(cx: &mut TestAppContext) {
        init(cx);
        let text = |d: &str| Msg::Ev(serde_json::json!({ "type": "text", "delta": d }));
        let (mut got, mut want) = (vec![], vec![]);
        for (key, said) in [
            ("dm:Scout", vec!["I'll start by checking the config", "Sure, I'll look at it."]),
            ("site-launch", vec!["I'll start by checking the config\n\nSure, I'll look at it."]),
        ] {
            for gap in [false, true] {
                want.push((key, gap, said.iter().map(|s| s.to_string()).collect::<Vec<_>>()));
                let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(key), cx));
                let before = view.read_with(cx, |v, _| v.model.items.len());
                view.update(cx, |v, cx| {
                    let mut b = super::super::real::Builder::new(v.model.kind.direct(), Mark::Scout);
                    b.live = true;
                    v.live = Some(b);
                    let thinking = Item::Thinking { mark: Mark::Scout, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] };
                    v.turn_move(TurnGo::Start { task: cx.spawn(async move |_, _| ()), thinking }, cx).unwrap();
                });
                let mut batch = vec![
                    text("I'll start by checking the config"),
                    Msg::Ev(serde_json::json!({ "type": "failover", "from": "claude", "to": "codex", "note": "Claude hit its limit. Continuing on Codex." })),
                    Msg::Ev(serde_json::json!({ "type": "provider_switch", "from": "claude", "to": "codex", "reason": "limit" })),
                ];
                if gap {
                    batch.push(text("\n\n"));
                }
                batch.push(text("Sure, I'll look at it."));
                view.update(cx, |v, cx| v.on_turn_batch(arrived(batch), cx));
                let said: Vec<String> = view.read_with(cx, |v, _| {
                    v.model.items.iter().skip(before).filter_map(|i| match i {
                        Item::PilotLine { text, question: None, .. } => Some(text.to_string()),
                        Item::Message { who: Who::Pilot(_), body, .. } => Some(body.iter().map(|s| match s { super::super::data::Span::Text(t) => t.to_string(), _ => String::new() }).collect()),
                        _ => None,
                    }).collect()
                });
                got.push((key, gap, said));
            }
        }
        assert_eq!(got, want);
    }

    /// Review of the service fallback shots (Nov 29): "The banner outlives the work... A spinner never stays up after
    /// the run ends", and a failed call says so in words. Gmail fails through Codex and the run goes on through Claude:
    /// the note sits over the chat box while it runs, and once the run ends it is gone and the Worked row tells it, one
    /// row per call, the failed one saying "failed", nothing left running.
    #[gpui::test]
    fn a_service_fallback_tells_it_in_its_rows_and_its_note_goes_with_the_run(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("dm:Scout"), cx));
        let frame = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
        view.update(cx, |v, cx| {
            let mut b = super::super::real::Builder::new(true, Mark::Scout);
            b.live = true;
            v.live = Some(b);
            let thinking = Item::Thinking { mark: Mark::Scout, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] };
            v.turn_move(TurnGo::Start { task: cx.spawn(async move |_, _| ()), thinking }, cx).unwrap();
        });
        let step = |label: &str, status: &str, id: &str| Msg::Ev(serde_json::json!({ "type": "step", "kind": "tool", "label": label, "target": "", "status": status, "id": id }));
        let (codex, codex_failed) = ("Searched Gmail through Codex", "Gmail search through Codex failed");
        let claude = "Searched Gmail for \"March itinerary\" through Claude";
        let note = Msg::Ev(serde_json::json!({ "type": "failover", "from": "codex", "to": "claude", "note": "Gmail failed through Codex. Continuing on Claude." }));
        for msg in [step(codex, "running", "mcp_g"), step(codex_failed, "failed", "mcp_g"), note, step(claude, "running", "tu_g")] {
            view.update(cx, |v, cx| v.on_turn(msg, cx));
        }
        frame(cx);
        assert!(cx.debug_bounds("composer-failover").is_some(), "control: the note shows while the run goes on through Claude");
        let said = |v: &ThreadView| -> Vec<String> {
            v.model.items.iter().find_map(|i| match i {
                Item::Activity { steps, .. } => Some(steps.iter().map(|s| super::super::items::step_said(s).to_string()).collect()),
                _ => None,
            }).unwrap_or_default()
        };
        // The live/done pair every step has (the coordinator's review of after7): present while it runs.
        assert_eq!(view.read_with(cx, |v, _| said(v)), [codex_failed, "Searching Gmail for \"March itinerary\" through Claude"], "Claude's call says what it is doing");
        for msg in [step(claude, "done", "tu_g"), Msg::Ev(serde_json::json!({ "type": "text", "delta": "Found it." }))] {
            view.update(cx, |v, cx| v.on_turn(msg, cx));
        }
        view.update(cx, |v, cx| v.end_turn(cx));
        frame(cx);
        assert!(cx.debug_bounds("composer-failover").is_none(), "no note once the run has ended");
        assert!(view.read_with(cx, |v, _| v.failover_note.is_none()));
        let rows = view.read_with(cx, |v, _| {
            v.model.items.iter().find_map(|i| match i {
                Item::Activity { steps, .. } => Some(steps.iter().map(|s| (s.text.to_string(), s.failed, s.running)).collect::<Vec<_>>()),
                _ => None,
            })
        });
        let rows = rows.expect("the Worked row");
        assert_eq!(rows, [(codex_failed.to_string(), true, false), (claude.to_string(), false, false)], "one row per call, nothing left running");
        assert!(rows[0].0.contains("failed"), "the failed call says so in words");
        assert_eq!(view.read_with(cx, |v, _| said(v)), [codex_failed, claude], "past once done");
    }

    /// A thread whose first turn runs in an open chat, nothing queued yet.
    fn closing_thread<'a>(cx: &'a mut TestAppContext, tag: &str, first: &str) -> (gpui::Entity<ThreadView>, &'a mut VisualTestContext, i64) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes(tag), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let folder = std::env::temp_dir().join(format!("{tag}-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let id = api.create_thread("Pills".into(), "claude".into(), None, Some(folder.to_string_lossy().into_owned()), None).unwrap();
        let key = crate::real::thread_key(id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text(first, cx);
            c.send(cx);
        });
        cx.run_until_parked();
        view.read_with(cx, |v, _| assert!(v.turn.is_running(), "the first turn runs"));
        (view, cx, id)
    }

    /// Whether `text`'s answer is stored and the queue is empty, waiting up to half a minute.
    /// Runs the foreground until `done` holds. Only a stuck back end reaches the deadline: it is far beyond any load,
    /// so a slow machine waits longer and never fails.
    fn until(cx: &mut VisualTestContext, what: &str, done: impl Fn(&mut VisualTestContext) -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(120);
        while !done(cx) {
            assert!(std::time::Instant::now() < end, "never happened: {what}");
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn wait_sent(cx: &mut VisualTestContext, api: &seq_shell::Api, id: i64, text: &str) -> bool {
        let sent = || {
            let s = api.store.lock().unwrap();
            s.queue_list(id).is_ok_and(|q| q.is_empty()) && s.last_reply(id).ok().flatten().is_some_and(|r| r.contains(text))
        };
        // A deadline, not a count of naps: a loaded machine only takes longer.
        let end = std::time::Instant::now() + Duration::from_secs(120);
        while std::time::Instant::now() < end {
            if sent() {
                return true;
            }
            cx.executor().advance_clock(Duration::from_millis(250));
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(250));
        }
        sent()
    }

    /// Round 3 (T3 Code's steer): Cmd+Enter while the turn runs sends the words ahead of the queue and stops the turn,
    /// with nothing to press; Enter still queues.
    #[gpui::test]
    fn cmd_enter_steers_the_running_turn_without_a_queued_row(cx: &mut TestAppContext) {
        let (view, cx, id) = queued_thread(cx, "cmd-enter-steer", "STREAM 40 50", "then the docs");
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("use the v2 API instead", cx);
            c.send_now(cx);
        });
        view.read_with(cx, |v, _| assert!(v.turn.is_idle(), "Cmd+Enter ends the running turn in the view"));
        assert_eq!(composer.read_with(cx, |c, cx| c.text(cx)), "", "the box is empty");
        wait_ticking(cx, &view, |v| mine(v).len() >= 2);
        view.read_with(cx, |v, _| assert_eq!(mine(v)[1], "use the v2 API instead", "the steered message goes first: {:?}", texts(v)));
        let _ = id;
    }

    #[gpui::test]
    fn steer_now_interrupts_the_running_turn_and_sends_the_message(cx: &mut TestAppContext) {
        let (view, cx, id) = queued_thread(cx, "pill-steer", "STREAM 40 50", "then the docs");
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("use the v2 API instead", cx);
            c.send(cx);
        });
        view.update(cx, |v, cx| v.reload_goal(cx));
        cx.run_until_parked();
        view.update(cx, |v, cx| v.send_queued(1, seq_shell::chat::SendVerb::Steer, cx));
        view.read_with(cx, |v, _| assert!(v.turn.is_idle(), "Steer ends the running turn in the view"));
        wait_ticking(cx, &view, |v| mine(v).len() >= 2);
        view.read_with(cx, |v, _| assert_eq!(mine(v)[1], "use the v2 API instead", "the steered message goes first: {:?}", texts(v)));
        wait_ticking(cx, &view, |_| true);
        step_until(cx, "use the v2 API instead answered", |cx| stored_answer(cx, id, "use the v2 API instead"));
        assert!(stored_answer(cx, id, "use the v2 API instead"), "{:?}", stored(cx, id));
    }

    /// Steer now on a message the app queued (a lead's wake) sends that row as it is: who queued it and the run it was
    /// sent for go with it, never sent again as the person's own message on the person's seat.
    #[gpui::test]
    fn steer_on_a_wake_keeps_it_the_apps_never_the_persons(cx: &mut TestAppContext) {
        let (view, cx, id) = queued_thread(cx, "pill-steer-wake", "STREAM 40 50", "then the docs");
        let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
        {
            let s = api.store.lock().unwrap();
            let mine = s.queue_list(id).unwrap()[0].id;
            assert!(s.queue_remove(mine).unwrap());
            let own = nova_data::sequence_core::approval::Origin::default();
            s.queue_add_in(id, "the tasks ended", Some("Sub-threads"), None, Some(&own)).unwrap();
        }
        view.update(cx, |v, cx| v.reload_goal(cx));
        cx.run_until_parked();
        view.update(cx, |v, cx| v.send_queued(0, seq_shell::chat::SendVerb::Steer, cx));
        step_until(cx, "the wake was sent", |_| api.store.lock().unwrap().queue_list(id).unwrap().is_empty() && api.store.lock().unwrap().last_prompt_author(id).unwrap().is_some_and(|(_, at)| at > 0) && stored_has(&api, id, "the tasks ended"));
        let who = api.store.lock().unwrap().last_prompt_author(id).unwrap().and_then(|(w, _)| w);
        assert_eq!(who.as_deref(), Some("Sub-threads"), "the wake went as the app's, not the person's");
    }

    fn stored_has(api: &seq_shell::Api, id: i64, text: &str) -> bool {
        api.store.lock().unwrap().messages(id, 0, 1_000).unwrap().iter().any(|m| m.role == "user" && m.body == text)
    }

    /// Steer shows on the queued ghost at rest and one click, with no hover first, sends it into the
    /// running turn.
    #[gpui::test]
    fn one_click_on_the_ghosts_steer_at_rest_steers(cx: &mut TestAppContext) {
        let (view, cx, _id) = queued_thread(cx, "ghost-steer", "STREAM 40 50", "then the docs");
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let steer = cx.debug_bounds("queue-pill-Steer now").expect("the ghost's Steer, at rest");
        cx.simulate_click(steer.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        view.read_with(cx, |v, _| assert!(v.turn.is_idle(), "Steer ended the running turn"));
        wait_ticking(cx, &view, |v| mine(v).len() >= 2);
        view.read_with(cx, |v, _| assert_eq!(mine(v)[1], "then the docs", "the steered message went: {:?}", texts(v)));
    }

    /// A message sent while a turn runs waited in the store with nothing on screen unless the thread
    /// had a goal (the queue drew only inside the goal's tray). It shows over the chat box by itself, with its one
    /// pill, and no goal bar is invented for it.
    #[gpui::test]
    fn a_message_that_waits_with_no_goal_shows_over_the_chat_box(cx: &mut TestAppContext) {
        let (view, cx, id) = queued_thread(cx, "queue-bare", "STREAM 20 50", "then the docs");
        view.read_with(cx, |v, _| {
            let g = v.model.goal.as_ref().expect("the message that waits is kept");
            assert!(g.bare() && g.queue == vec![SharedString::from("then the docs")], "the queue alone: {g:?}");
            // SURFACES: a coding thread draws it as a ghost, so there is no tray for it.
            assert!(v.shown_goal().is_none(), "no tray: the ghost shows it");
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        // Contract change (as T3 Code draws it): the message that waits is a ghost bubble at the thread's foot,
        // over the chat box, with its Steer now; the Queued chip is gone.
        let ghost = cx.debug_bounds("ghost-0").expect("the queued message is on screen as a ghost");
        let boxed = cx.debug_bounds("composer-column").expect("the chat box's column");
        assert!(ghost.right() <= boxed.right() && ghost.bottom() <= boxed.top(), "over the chat box: {ghost:?} over {boxed:?}");
        assert!(cx.debug_bounds("queue-chip").is_none(), "no Queued chip");
        assert!(cx.debug_bounds("queue-pill-Steer now").is_some(), "the message with its Steer now");
        assert!(cx.debug_bounds("tray-row").is_none(), "and no goal bar: the thread has no goal");
        // It still goes once the turn ends, and the tray goes with it.
        view.update(cx, |v, cx| v.send_queued(0, seq_shell::chat::SendVerb::Queue, cx));
        wait_ticking(cx, &view, |v| mine(v).len() == 2);
        step_until(cx, "then the docs answered", |cx| stored_answer(cx, id, "then the docs"));
        assert!(stored_answer(cx, id, "then the docs"), "{:?}", stored(cx, id));
        view.update(cx, |v, cx| v.reload_goal(cx));
        view.read_with(cx, |v, _| assert!(v.shown_goal().is_none(), "nothing waits: no tray"));
    }

    #[gpui::test]
    fn queue_sends_the_message_after_the_turn_ends(cx: &mut TestAppContext) {
        let (view, cx, id) = queued_thread(cx, "pill-queue", "STREAM 20 50", "then the docs");
        view.read_with(cx, |v, _| assert_eq!(mine(v), ["STREAM 20 50"], "not sent while the turn runs"));
        view.update(cx, |v, cx| v.send_queued(0, seq_shell::chat::SendVerb::Queue, cx));
        wait_ticking(cx, &view, |v| mine(v).len() == 2);
        step_until(cx, "then the docs answered", |cx| stored_answer(cx, id, "then the docs"));
        assert!(stored_answer(cx, id, "then the docs"), "the queued message ran as a turn: {:?}", stored(cx, id));
        view.read_with(cx, |v, _| {
            let all = texts(v);
            let sent = all.iter().position(|t| t == "then the docs").unwrap();
            assert!(all[..sent].iter().any(|t| t.contains("STREAM-END")), "after the first turn's answer: {all:?}");
            assert_eq!(mine(v), ["STREAM 20 50", "then the docs"]);
        });
    }

    fn rows(v: &ThreadView) -> Vec<String> {
        v.model.items.iter().filter_map(|i| match i { Item::System(t) if t.starts_with("Continuing") => Some(t.to_string()), _ => None }).collect()
    }

    /// Auto runs until the cap: four continue turns after the person's own (five in all), each one quiet row and never
    /// the person's message (autonomy-2 items 2 and 3); a reopened thread reads the same.
    #[gpui::test]
    fn auto_runs_until_the_cap_with_one_quiet_row_per_turn_and_no_person_message(cx: &mut TestAppContext) {
        let (view, cx, id) = queued_thread(cx, "pill-auto-cap", "STREAM 20 50", "build the page");
        view.update(cx, |v, cx| v.send_queued(0, seq_shell::chat::SendVerb::Auto, cx));
        wait_ticking(cx, &view, |v| v.turn.is_idle() && texts(v).iter().any(|t| t.contains("step 4")));
        settle(cx);
        let want = ["Continuing (2 of 5)", "Continuing (3 of 5)", "Continuing (4 of 5)", "Continuing (5 of 5)"];
        view.read_with(cx, |v, _| {
            assert_eq!(rows(v), want, "{:?}", texts(v));
            assert!(!texts(v).iter().any(|t| t.contains("step 5")), "stopped at the cap: {:?}", texts(v));
            assert_eq!(mine(v), ["STREAM 20 50", "build the page"], "the continue prompt is never the person's: {:?}", texts(v));
        });
        let again = cx.update(|_, cx| data::source(cx).thread(&crate::real::thread_key(id)));
        let shown: Vec<String> = again.items.iter().map(|i| match i { Item::System(t) => t.to_string(), i => text_of(i) }).collect();
        assert!(!shown.iter().any(|t| t.contains("Continue on your own")), "{shown:?}");
        assert_eq!(shown.iter().filter(|t| t.starts_with("Continuing")).cloned().collect::<Vec<_>>(), want, "{shown:?}");
    }

    #[gpui::test]
    fn auto_stops_when_the_reply_ends_with_done(cx: &mut TestAppContext) {
        let (view, cx, _) = queued_thread(cx, "pill-auto-done", "STREAM 20 50", "build the page DONEAFTER 2");
        view.update(cx, |v, cx| v.send_queued(0, seq_shell::chat::SendVerb::Auto, cx));
        wait_ticking(cx, &view, |v| v.turn.is_idle() && texts(v).iter().any(|t| t.contains("step 2 DONE")));
        settle(cx);
        view.read_with(cx, |v, _| {
            assert_eq!(rows(v), ["Continuing (2 of 5)", "Continuing (3 of 5)"], "{:?}", texts(v));
            assert!(!texts(v).iter().any(|t| t.contains("step 3")), "DONE ended it: {:?}", texts(v));
        });
    }

    /// 312: onboarding's Skip lands on a first send with no agent program on this computer. The
    /// composer's strip says what is missing and offers Connect a provider; a send keeps its draft
    /// and names the way on instead of a thread and a turn nothing can run.
    #[gpui::test]
    fn a_first_send_with_no_agent_on_the_computer_keeps_its_draft_and_names_the_way_on(cx: &mut TestAppContext) {
        use crate::pages::settings::clis;
        init(cx);
        cx.update(|cx| {
            nova_data::install(nova_data::testing::boot_fakes("chat-no-provider"), cx);
            clis::set(cx, vec![]);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let threads = api.list_threads().unwrap().len();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("composer-no-provider").is_some(), "the strip says what is missing");
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("ship the signup page", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        view.read_with(cx, |v, cx| {
            assert!(v.turn.is_idle() && v.model.items.is_empty(), "no turn and nothing posted: {:?}", v.model.items);
            assert_eq!(v.composer.read(cx).text(cx).trim(), "ship the signup page", "the draft stays");
        });
        assert_eq!(api.list_threads().unwrap().len(), threads, "no thread was made");
        let toasts = cx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts());
        // 531: the way on is "provider", the one noun the strip, the toast and its action all share.
        assert!(toasts.iter().any(|t| t.contains("provider")), "the send names the way on: {toasts:?}");
        // With a program installed the strip is gone and the send runs as before.
        let claude = clis::Cli {
            kind: "claude".into(),
            name: "Claude Code".into(),
            path: Some(std::path::PathBuf::from("/x/claude")),
            version: None,
            sign_in: clis::SignIn::SignedOut,
            account: None,
            env: vec![],
            cwd: None,
            install: None,
        };
        cx.update(|_, cx| {
            clis::set(cx, vec![claude]);
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("composer-no-provider").is_none(), "gone once a program is installed");
    }

    /// Contract change: the window used to drip a burst a slice per frame (the pacer). A run now sends a streamed reply a few
    /// words at a time, so each wake shows everything that has arrived, merged, and the turn's end comes last.
    #[test]
    fn a_burst_shows_at_once_merged_in_order_and_ends_last() {
        let text = |s: &str| Msg::Ev(serde_json::json!({"type":"text","delta":s}));
        let long = "word ".repeat(400);
        let shown = arrived(vec![text(&long[..900]), text(&long[900..]), Msg::Ev(serde_json::json!({"type":"step","text":"ls"})), text("Done."), Msg::Ev(serde_json::json!({"type":"done"})), text("after the end")]);
        let kinds: Vec<&str> = shown.iter().map(|m| match m { Msg::Ev(v) => v["type"].as_str().unwrap_or_default(), _ => "" }).collect();
        assert_eq!(kinds, ["text", "step", "text", "done"], "everything that arrived shows in one wake, through the end and nothing after it");
        let Msg::Ev(first) = &shown[0] else { panic!() };
        assert_eq!(first["delta"].as_str(), Some(long.as_str()), "the reply's words show as they arrived, merged, never dripped");
    }

    /// Codex, ACP and Pi send a text event per token, and with the pacer gone each was a wake of its
    /// own (a copy of the growing text, a splice, a notify). A wake that showed only text now waits one frame before it
    /// takes more: 500 one-token events arriving faster than a frame show in far fewer wakes, in order and whole. The
    /// first event shows with no wait, and the end as soon as it comes.
    #[gpui::test]
    fn one_token_text_events_wake_the_window_at_most_once_a_frame(cx: &mut TestAppContext) {
        let text = |s: &str| Msg::Ev(serde_json::json!({ "type": "text", "delta": s }));
        let (tx, rx) = async_channel::unbounded::<Msg>();
        let flow = Rc::new(Flow::new(rx));
        let wakes: Rc<std::cell::RefCell<Vec<Vec<Msg>>>> = Rc::default();
        let exec = cx.executor();
        let (f, w) = (flow.clone(), wakes.clone());
        let _task = cx.foreground_executor().spawn(async move {
            f.wakes(|| exec.timer(nova_kit::motion::FRAME), |shown| {
                w.borrow_mut().push(shown);
                true
            })
            .await;
        });
        tx.try_send(text("w0 ")).unwrap();
        cx.run_until_parked();
        assert_eq!(wakes.borrow().len(), 1, "the first event shows with no wait");
        for k in 1..500 {
            tx.try_send(text(&format!("w{k} "))).unwrap();
            cx.executor().advance_clock(Duration::from_micros(100));
            cx.run_until_parked();
        }
        tx.try_send(Msg::Ev(serde_json::json!({ "type": "done" }))).unwrap();
        cx.run_until_parked();
        let wakes = wakes.borrow();
        assert!(matches!(wakes.last().and_then(|w| w.last()), Some(m) if msg_ends(m)), "the end shows as soon as it comes, with no clock moved");
        assert!(wakes.len() <= 10, "500 one-token events over 50 ms showed in {} wakes", wakes.len());
        let said: String = wakes.iter().flatten().filter_map(|m| match m { Msg::Ev(v) => v["delta"].as_str().map(String::from), _ => None }).collect();
        assert_eq!(said, (0..500).map(|k| format!("w{k} ")).collect::<String>(), "in order and whole");
    }

    /// T10 with the frame wait: text the live turn's wake took from the stream while it waited a frame is still the
    /// view's to show, so a run that settles inside that frame shows it. Through the turn's own wake task.
    #[gpui::test]
    fn a_run_that_settles_inside_a_frame_wait_shows_the_text_the_wait_took(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("dm:Scout"), cx));
        let text = |d: &str| Msg::Ev(serde_json::json!({ "type": "text", "delta": d }));
        let (tx, rx) = async_channel::unbounded::<Msg>();
        view.update(cx, |v, cx| {
            let mut b = super::super::real::Builder::new(true, Mark::Scout);
            b.live = true;
            v.live = Some(b);
            let task = v.follow_flow(rx, 0, cx);
            let thinking = Item::Thinking { mark: Mark::Scout, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] };
            v.turn_move(TurnGo::Start { task, thinking }, cx).unwrap();
        });
        tx.try_send(text("Hi! You're in the Personal workspace, in the Shipper c")).unwrap();
        cx.run_until_parked();
        // The first wake showed it and now waits a frame; what comes next is taken into that wait.
        tx.try_send(text("hat Harbor set up.")).unwrap();
        cx.run_until_parked();
        view.update(cx, |v, cx| {
            assert!(v.turn.is_running(), "control: the run has not ended");
            v.settle_stream(cx);
            v.end_turn(cx);
        });
        let said: String = view.read_with(cx, |v, _| {
            v.model.items.iter().filter_map(|i| match i { Item::PilotLine { text, question: None, .. } => Some(text.to_string()), _ => None }).collect()
        });
        assert!(said.ends_with("in the Shipper chat Harbor set up."), "{said:?}");
    }

    #[test]
    fn coalesce_stream_batch_merges_adjacent_text_deltas_only() {
        let batch = vec![
            Msg::Ev(serde_json::json!({ "type": "text", "delta": "Hel" })),
            Msg::Ev(serde_json::json!({ "type": "text", "delta": "lo " })),
            Msg::Ev(serde_json::json!({ "type": "text", "delta": "world" })),
            Msg::Ev(serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "status": "running" })),
            Msg::Ev(serde_json::json!({ "type": "text", "delta": "A" })),
            Msg::Ev(serde_json::json!({ "type": "text", "delta": "B" })),
        ];
        let merged = coalesce_stream_batch(batch);
        assert_eq!(merged.len(), 3);
        match &merged[0] {
            Msg::Ev(v) => assert_eq!(v["delta"].as_str(), Some("Hello world")),
            _ => panic!("expected merged text event"),
        }
        match &merged[2] {
            Msg::Ev(v) => assert_eq!(v["delta"].as_str(), Some("AB")),
            _ => panic!("expected second merged text event"),
        }
    }

    /// The context ring's number comes from the run: a `usage` event with a known window sets it where one session
    /// answers (a Pilot's chat, a coding thread). A channel's turn runs several, so it keeps none; an unknown window
    /// changes nothing.
    #[gpui::test]
    fn a_usage_event_sets_the_context_only_where_one_session_answers(cx: &mut TestAppContext) {
        init(cx);
        let usage = |used: u64, window: u64| Msg::Ev(serde_json::json!({ "type": "usage", "input_tokens": 10, "output_tokens": 5, "context_tokens": used, "context_window": window }));
        let said = Some(crate::chat::strip::ContextUse { used: 150_000, window: 200_000 });
        let (dm, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("dm:Scout"), cx));
        assert_eq!(dm.read_with(vcx, |v, _| v.context), None, "control: nothing until a run says");
        dm.update(vcx, |v, cx| v.on_turn(usage(150_000, 0), cx));
        assert_eq!(dm.read_with(vcx, |v, _| v.context), None, "an unknown window says nothing");
        dm.update(vcx, |v, cx| v.on_turn(usage(150_000, 200_000), cx));
        assert_eq!(dm.read_with(vcx, |v, _| v.context), said, "a Pilot's chat keeps it");
        dm.update(vcx, |v, cx| v.on_turn_batch(vec![usage(160_000, 200_000), usage(170_000, 200_000)], cx));
        assert_eq!(dm.read_with(vcx, |v, _| v.context.map(|c| c.used)), Some(170_000), "a batch leaves the last one said");
        let (channel, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("site-launch"), cx));
        channel.update(vcx, |v, cx| v.on_turn(usage(150_000, 200_000), cx));
        assert_eq!(channel.read_with(vcx, |v, _| v.context), None, "a channel keeps none");
        let (coding, vcx) = cx.add_window_view(|_, cx| {
            let mut v = ThreadView::new(data::source(cx).thread("site-launch"), cx);
            v.coding = true;
            v
        });
        coding.update(vcx, |v, cx| v.on_turn(usage(150_000, 200_000), cx));
        assert_eq!(coding.read_with(vcx, |v, _| v.context), said, "a coding thread keeps it");
    }

    /// A 120-row thread of short posts in a window of its own, drawn twice, every arrival drawn at rest.
    fn posts(cx: &mut TestAppContext) -> (gpui::Entity<ThreadView>, &mut VisualTestContext) {
        let (view, vcx, _) = posts_in(false, cx);
        (view, vcx)
    }

    /// [`posts`], on a stored thread when `real`: its run log holds a call, so its settlement brings a receipt row, and
    /// row 100 is an older turn's receipt, which that one replaces. The thread's id when `real`.
    fn posts_in(real: bool, cx: &mut TestAppContext) -> (gpui::Entity<ThreadView>, &mut VisualTestContext, Option<i64>) {
        use nova_data::sequence_core::event::{StepKind, StepStatus};
        use nova_data::sequence_core::runlog::{self, RunLog};
        init(cx);
        nova_kit::motion::set_rest(true);
        let id = real.then(|| {
            cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("turn-end-settles"), cx));
            let api = cx.update(|cx| nova_data::api(cx).unwrap());
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Run", "claude", None).unwrap();
            let step = AgentEvent::Step { place: None, kind: StepKind::Tool, label: "Wrote".into(), target: "a.rs".into(), status: StepStatus::Running, id: None, detail: None, added: None, removed: None, patch: None, exit_code: None, output_hash: None, duration_ms: None, output: None, output_bytes: None, tool: None };
            RunLog::at(s.runlog_root().expect("the store keeps run logs")).append(t, runlog::from_event("claude", &step).unwrap()).unwrap();
            t
        });
        let (view, vcx) = cx.add_window_view(|_, cx| {
            let key = id.map_or_else(|| "site-launch".to_string(), crate::real::thread_key);
            let mut v = ThreadView::new(data::source(cx).thread(&key), cx);
            v.set_items(
                (0..120)
                    .map(|i| match i {
                        100 if real => Item::Receipt("1 tool call".into()),
                        _ => Item::message(if i % 2 == 0 { Who::priya() } else { Who::me() }, "11:42", data::spans(&format!("Message {i}"))),
                    })
                    .collect(),
            );
            v
        });
        draw(vcx);
        draw(vcx);
        (view, vcx, id)
    }

    /// How a test's turn ends: `end_turn` alone, the run's settlement event (which ends the turn, then brings the run's
    /// receipt), or two turns ending before the window draws again.
    #[derive(Clone, Copy, PartialEq)]
    enum End {
        Turn,
        Settled,
        Twice,
    }

    /// The turn ends as `end` says.
    fn end(view: &gpui::Entity<ThreadView>, end: End, id: Option<i64>, vcx: &mut VisualTestContext) {
        vcx.update(|_, cx| {
            view.update(cx, |v, cx| match end {
                End::Turn => v.end_turn(cx),
                End::Settled => v.on_app_event(&AppEvent { topic: "thread://settlement".into(), payload: serde_json::json!({ "thread_id": id }) }, cx),
                End::Twice => {
                    v.end_turn(cx);
                    start(v, cx);
                    v.end_turn(cx);
                }
            })
        });
    }

    fn draw(vcx: &mut VisualTestContext) {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn start(v: &mut ThreadView, cx: &mut Context<ThreadView>) {
        let thinking = Item::Thinking { mark: Mark::Lead, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] };
        let task = cx.spawn(async move |_, _| ());
        assert!(v.turn_move(TurnGo::Start { task, thinking }, cx).is_ok());
    }

    /// A live reply's later row, split off the row before it.
    fn split(mut item: Item) -> Item {
        if let Item::Message { id, .. } = &mut item {
            *id = Some(i64::MIN);
        }
        item
    }

    /// A thread drawn as turns, mid-turn: its thinking row (120), a long reply's head (121) and the two rows split off it (122 and
    /// 123), 32 paragraphs each, with the reply's one heading 8 paragraphs into row `row`. The reader's top line is 10 px
    /// into row `row` (after a window resize when `resize`, which forgets every measured height). The turn ends as `ending`
    /// says: where the heading was on screen before and after.
    fn heading_over_turn_end(row: usize, resize: bool, ending: End, cx: &mut TestAppContext) -> (f32, f32) {
        let (view, vcx, id) = posts_in(ending == End::Settled, cx);
        vcx.update(|_, cx| {
            view.update(cx, |v, cx| {
                // A thread drawn as turns: the rows of one reply stand a turn's gap apart, wider than a paragraph's.
                v.turns = true;
                start(v, cx);
                for k in 0..3 {
                    let text: String = (0..32).map(|p| if 121 + k == row && p == 8 { "## The line read\n\n".to_string() } else { format!("Paragraph {p} of part {k}.\n\n") }).collect();
                    let part = Item::message(Who::Pilot(Mark::Lead), "11:44", data::spans(&text));
                    v.push(if k == 0 { part } else { split(part) }, cx);
                }
            })
        });
        draw(vcx);
        if resize {
            let was = vcx.update(|_, cx| view.read(cx).list.viewport_bounds().size.width);
            vcx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(900.)));
            draw(vcx);
            let now = vcx.update(|_, cx| view.read(cx).list.viewport_bounds().size.width);
            assert_ne!(was, now, "control: the list's width changed");
        }
        let at = gpui::ListOffset { item_ix: row, offset_in_item: gpui::px(10.) };
        vcx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_to(at)));
        draw(vcx);
        assert_eq!(vcx.update(|_, cx| view.read(cx).list.logical_scroll_top()), at, "control: the reader is 10 px into row {row}");
        let before = vcx.debug_bounds("md-heading").map(|b| f32::from(b.top())).expect("control: the heading is on screen");
        end(&view, ending, id, vcx);
        draw(vcx);
        draw(vcx);
        let items = vcx.update(|_, cx| view.read(cx).model.items.clone());
        let receipts = items.iter().filter(|i| matches!(i, Item::Receipt(_))).count();
        assert_eq!((items.len(), receipts), (121, usize::from(ending == End::Settled)), "the thinking row goes, the reply is one message again and one receipt stands");
        let after = vcx.debug_bounds("md-heading").map(|b| f32::from(b.top())).expect("the heading is still on screen");
        (before, after)
    }

    /// A reader in a split reply's second row stays on their line (within 1 px) when the turn ends and the rows become
    /// one message, whose paragraphs sit closer than the rows did.
    #[gpui::test]
    fn a_turn_end_keeps_a_reader_in_a_replys_second_row_on_their_line(cx: &mut TestAppContext) {
        let (before, after) = heading_over_turn_end(122, false, End::Turn, cx);
        assert!((after - before).abs() <= 1.0, "the line read stays put: {before} to {after}");
    }

    /// A reader in a split reply's third row stays on their line (within 1 px), though the reply's first row is too far
    /// above to have been measured.
    #[gpui::test]
    fn a_turn_end_keeps_a_reader_in_a_replys_third_row_on_their_line(cx: &mut TestAppContext) {
        let (before, after) = heading_over_turn_end(123, false, End::Turn, cx);
        assert!((after - before).abs() <= 1.0, "the line read stays put: {before} to {after}");
    }

    /// After a window resize, which forgets every row's measured height, a reader in a split reply's later row still
    /// stays on their line (within 1 px) when the turn ends.
    #[gpui::test]
    fn a_turn_end_after_a_resize_keeps_a_reader_in_a_split_reply_on_their_line(cx: &mut TestAppContext) {
        let (before, after) = heading_over_turn_end(123, true, End::Turn, cx);
        assert!((after - before).abs() <= 1.0, "the line read stays put: {before} to {after}");
    }

    /// The setup thread mid-turn (rows 120 to 122: the thinking row, a step and a long reply) with the reader `at` row
    /// 121 or 122, `offset` px in. The turn ends and the store's read folds the step into the reply, with the next step's
    /// card and a line under it: where the list puts the reader, and the rows' count.
    fn setup_read_again(at: usize, offset: f32, cx: &mut TestAppContext) -> (gpui::ListOffset, usize) {
        let (view, vcx) = posts(cx);
        let reply = || Item::message(Who::Pilot(Mark::Lead), "11:44", data::spans(&(0..40).map(|p| format!("Paragraph {p} of the reply.\n\n")).collect::<String>()));
        vcx.update(|_, cx| {
            view.update(cx, |v, cx| {
                start(v, cx);
                v.push(Item::System("Read the setup guide".into()), cx);
                v.push(reply(), cx);
            })
        });
        draw(vcx);
        let at = gpui::ListOffset { item_ix: at, offset_in_item: gpui::px(offset) };
        vcx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_to(at)));
        draw(vcx);
        assert_eq!(vcx.update(|_, cx| view.read(cx).list.logical_scroll_top()), at, "control: the reader is placed");
        let top = vcx.update(|_, cx| {
            view.update(cx, |v, cx| {
                let rows = v.end_rows();
                assert!(v.turn_move(TurnGo::End(TurnRest::Done), cx).is_ok());
                super::super::real::merge_tails(&mut v.model.items);
                let mut fresh = v.model.items[..120].to_vec();
                fresh.push(reply());
                fresh.push(Item::message(Who::Pilot(Mark::Lead), "11:45", data::spans("Next, pick a folder to work in.")));
                fresh.push(Item::message(Who::Pilot(Mark::Lead), "11:45", data::spans("Or skip it for now.")));
                v.relist(rows, Some(fresh));
                (v.list.logical_scroll_top(), v.model.items.len())
            })
        });
        draw(vcx);
        top
    }

    /// Contract change: a reader in the turn's reply was taken to the end when the
    /// store's read changed the rows from theirs on. The reply is found again among the new rows (row 120, the step
    /// folded into it), and the reader stays on it at their offset, not on row 121 (the next step's card).
    #[gpui::test]
    fn a_setup_turn_end_read_again_keeps_a_reader_on_their_reply_in_the_new_rows(cx: &mut TestAppContext) {
        let (top, _) = setup_read_again(122, 300., cx);
        assert_eq!(top, gpui::ListOffset { item_ix: 120, offset_in_item: gpui::px(300.) }, "the reader stays on their reply");
    }

    /// A reader on a row the store's read no longer has (the step it folded into the reply) goes to the thread's end,
    /// never to that row's index in the new rows.
    #[gpui::test]
    fn a_setup_turn_end_read_again_takes_a_reader_on_a_folded_row_to_the_end(cx: &mut TestAppContext) {
        let (top, len) = setup_read_again(121, 0., cx);
        assert_eq!(top, gpui::ListOffset { item_ix: len, offset_in_item: gpui::px(0.) }, "the reader goes to the end");
    }

    /// The turn's end finishes every running step in the thread (`done`), so a coding thread's run from an earlier turn
    /// that still went folds. Its row is above the rows the end replaces, yet its height is measured again: a row in the
    /// list's leading overdraw keeps no stale height.
    #[gpui::test]
    fn a_turn_end_measures_again_an_earlier_run_it_finishes(cx: &mut TestAppContext) {
        let (view, vcx) = posts(cx);
        let step = |text: &str| data::Step { glyph: "terminal", text: text.to_string().into(), meta: None, running: true, failed: false, opens: None, call: None };
        let r = 90;
        vcx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.coding = true;
                // Row 90: an earlier answer whose run never heard its end, its steps open; 119 is the person's last line.
                let mut item = Item::message(Who::Pilot(Mark::Lead), "11:40", data::spans("Ran the checks."));
                if let Item::Message { work, .. } = &mut item {
                    *work = Some(data::Work { duration: "4s".into(), steps: (0..8).map(|i| step(&format!("Ran check {i}"))).collect(), collapsed: true, turn: None });
                }
                v.model.items[r] = item;
                v.list.splice(r..r + 1, 1);
                start(v, cx);
                v.push(Item::message(Who::Pilot(Mark::Lead), "11:44", data::spans("Done.")), cx);
            })
        });
        draw(vcx);
        // The run's row in the leading overdraw, just above the reader's top row.
        let at = gpui::ListOffset { item_ix: r + 1, offset_in_item: gpui::px(0.) };
        vcx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_to(at)));
        draw(vcx);
        // The run's height as the list holds it: the scroll distance between its top and the next row's.
        let held = |vcx: &mut VisualTestContext| {
            vcx.update(|_, cx| {
                let v = view.read(cx);
                let keep = v.list.logical_scroll_top();
                let y = |ix| {
                    v.list.scroll_to(gpui::ListOffset { item_ix: ix, offset_in_item: gpui::px(0.) });
                    -f32::from(v.list.scroll_px_offset_for_scrollbar().y)
                };
                let h = y(r + 1) - y(r);
                v.list.scroll_to(keep);
                h
            })
        };
        let open = held(vcx);
        vcx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.live = Some(super::super::real::Builder::new(false, Mark::Lead));
                v.end_turn(cx);
            })
        });
        draw(vcx);
        let kept = held(vcx);
        vcx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_to(gpui::ListOffset { item_ix: r, offset_in_item: gpui::px(0.) })));
        draw(vcx);
        let folded = vcx.update(|_, cx| view.read(cx).list.bounds_for_item(r).map(|b| f32::from(b.size.height))).expect("the run is drawn");
        assert!(open - folded > 1.0, "control: the finished run folds ({open} to {folded})");
        assert!((kept - folded).abs() <= 1.0, "the list measured the run again: it held {kept}, the run is {folded}");
    }

    /// The run's settlement ends the turn and brings its receipt, which replaces an older turn's above the reader: a
    /// reader in a split reply's later row still stays on their line (within 1 px).
    #[gpui::test]
    fn a_settlement_keeps_a_reader_in_a_split_reply_on_their_line(cx: &mut TestAppContext) {
        let (before, after) = heading_over_turn_end(123, false, End::Settled, cx);
        assert!((after - before).abs() <= 1.0, "the line read stays put: {before} to {after}");
    }

    /// A second turn that ends before the window draws again keeps the first one's measure of a reader's line.
    #[gpui::test]
    fn a_second_turn_end_before_a_draw_keeps_a_reader_in_a_split_reply_on_their_line(cx: &mut TestAppContext) {
        let (before, after) = heading_over_turn_end(123, false, End::Twice, cx);
        assert!((after - before).abs() <= 1.0, "the line read stays put: {before} to {after}");
    }

    /// The run's settlement leaves a reader up the thread where they are, and one on the tail on it, with the run's
    /// receipt under the turn.
    #[gpui::test]
    fn a_settlement_keeps_a_reader_up_the_thread_and_one_on_the_tail(cx: &mut TestAppContext) {
        let (view, vcx, id) = posts_in(true, cx);
        let run = |vcx: &mut VisualTestContext| {
            vcx.update(|_, cx| {
                view.update(cx, |v, cx| {
                    start(v, cx);
                    v.push(Item::message(Who::Pilot(Mark::Lead), "11:44", data::spans("Done.")), cx);
                })
            });
            draw(vcx);
        };
        run(vcx);
        vcx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_by(gpui::px(-2000.))));
        draw(vcx);
        let at = vcx.update(|_, cx| view.read(cx).list.logical_scroll_top().item_ix);
        assert!(at < 100, "control: the reader is above the older receipt, row {at}");
        let y = |vcx: &mut VisualTestContext| vcx.update(|_, cx| view.read(cx).list.bounds_for_item(at).map(|b| f32::from(b.top())));
        let before = y(vcx).expect("control: the reader's row is drawn");
        end(&view, End::Settled, id, vcx);
        draw(vcx);
        draw(vcx);
        let last = vcx.update(|_, cx| view.read(cx).model.items.last().cloned());
        assert!(matches!(last, Some(Item::Receipt(_))), "the run's receipt is under the turn: {last:?}");
        assert_eq!(vcx.update(|_, cx| view.read(cx).list.logical_scroll_top().item_ix), at, "the reader's row is still the top one");
        let after = y(vcx).expect("the reader's row is drawn");
        assert!((after - before).abs() <= 1.0, "the reader's row stays put: {before} to {after}");
        vcx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_to_end()));
        draw(vcx);
        run(vcx);
        assert!(vcx.update(|_, cx| view.read(cx).follows_tail()), "control: the reader is on the tail");
        end(&view, End::Settled, id, vcx);
        draw(vcx);
        draw(vcx);
        assert!(vcx.update(|_, cx| view.read(cx).follows_tail()), "a reader on the tail stays on it");
    }

    /// With motion on, a turn that ends while its rows still arrive leaves no arrival on the rows its end replaced: the
    /// merged reply is drawn whole, never faded in again on another row's arrival.
    #[gpui::test]
    fn a_turn_end_while_rows_arrive_leaves_the_merged_reply_still(cx: &mut TestAppContext) {
        let (view, vcx) = posts(cx);
        nova_kit::motion::set_rest(false);
        nova_kit::motion::set_virtual_now(Some(std::time::Instant::now()));
        vcx.update(|_, cx| {
            view.update(cx, |v, cx| {
                start(v, cx);
                for k in 0..3 {
                    let part = Item::message(Who::Pilot(Mark::Lead), "11:44", data::spans(&format!("Part {k} of the reply.\n\n")));
                    v.push(if k == 0 { part } else { split(part) }, cx);
                }
            })
        });
        draw(vcx);
        let arriving = |vcx: &mut VisualTestContext| vcx.debug_selectors().iter().filter(|(s, _)| s == "arriving").count();
        assert!(arriving(vcx) > 0, "control: the turn's rows are still arriving");
        end(&view, End::Turn, None, vcx);
        draw(vcx);
        assert_eq!(arriving(vcx), 0, "no row arrives once the turn has ended");
        nova_kit::motion::set_virtual_now(None);
    }

    /// A coding thread with a Pilot on the fake Claude, `rows` stored lines in it, open in its own window with every
    /// arrival drawn at rest: its turns are group turns, which read the thread from the store when they end. The view,
    /// and the file that lets a held stream run out.
    fn coding_with_pilot<'a>(tag: &str, rows: usize, cx: &'a mut TestAppContext) -> (gpui::Entity<ThreadView>, &'a mut VisualTestContext, std::path::PathBuf) {
        use nova_data::sequence_core::teammates::Draft;
        init(cx);
        cx.executor().allow_parking();
        nova_kit::motion::set_rest(true);
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes(tag), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let dir = std::env::temp_dir().join(format!("{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("code")).unwrap();
        let mate = api.pilot_create(&Draft { name: "Ada".into(), agent: "claude".into(), ..Default::default() }).unwrap().id;
        let id = {
            let s = api.store.lock().unwrap();
            let c = s.create_thread_as("Header fix", "claude", None, "chat", Some(&dir.join("code").to_string_lossy())).unwrap();
            s.add_thread_person(c, "me", "Jordan Lee").unwrap();
            s.add_thread_teammate(c, &mate, "me").unwrap().expect("the Pilot joins");
            for n in 0..rows {
                s.add_message(c, "user", "text", &format!("Earlier line {n}")).unwrap();
            }
            c
        };
        let key = crate::real::thread_key(id);
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        draw(vcx);
        draw(vcx);
        (view, vcx, dir.join("release"))
    }

    /// Sends a turn whose reply streams a long answer (a heading per section) until `release` exists, and draws until the
    /// reply has `tails` rows split off it.
    fn stream_held(view: &gpui::Entity<ThreadView>, release: &std::path::Path, tails: usize, vcx: &mut VisualTestContext) {
        let composer = view.read_with(vcx, |v, _| v.composer.clone());
        composer.update(vcx, |c, cx| {
            c.set_text(&format!("Fix the header\nSTREAM 4000 10 UNTIL {}", release.display()), cx);
            c.send(cx);
        });
        for _ in 0..600 {
            vcx.run_until_parked();
            draw(vcx);
            if view.read_with(vcx, |v, _| v.model.items.iter().filter(|i| super::super::real::split_tail(i)).count()) >= tails {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("the reply did not split: {:?}", view.read_with(vcx, |v, _| v.model.items.clone()));
    }

    /// Lets the held stream run out and draws until the turn has ended, stored rows read again.
    fn release_and_end(view: &gpui::Entity<ThreadView>, release: &std::path::Path, vcx: &mut VisualTestContext) {
        std::fs::write(release, "").unwrap();
        wait(vcx, view, |v| v.turn.is_idle());
        draw(vcx);
        draw(vcx);
    }

    /// The top of the first section heading drawn on screen.
    fn first_heading(vcx: &mut VisualTestContext) -> Option<f32> {
        vcx.debug_selectors().into_iter().filter(|(s, b)| s == "md-heading" && f32::from(b.top()) >= 0.0).map(|(_, b)| f32::from(b.top())).reduce(f32::min)
    }

    /// A group turn (a coding thread with its Pilot) reads the thread from the store at its end. A reader in a later
    /// row of its split reply stays on their line (within 1 px), the reply found again among the stored rows.
    #[gpui::test]
    fn a_group_turn_end_keeps_a_reader_in_its_split_reply_on_their_line(cx: &mut TestAppContext) {
        let (view, vcx, release) = coding_with_pilot("group-end-split", 0, cx);
        stream_held(&view, &release, 4, vcx);
        let tail = view.read_with(vcx, |v, _| v.model.items.iter().position(super::super::real::split_tail).expect("a split row"));
        vcx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_to(gpui::ListOffset { item_ix: tail, offset_in_item: gpui::px(10.) })));
        draw(vcx);
        let before = first_heading(vcx).expect("control: a heading is on screen");
        release_and_end(&view, &release, vcx);
        assert!(!view.read_with(vcx, |v, _| v.model.items.iter().any(super::super::real::split_tail)), "the reply is one message again");
        let after = first_heading(vcx).expect("a heading is still on screen");
        assert!((after - before).abs() <= 1.0, "the line read stays put: {before} to {after}");
    }

    /// A group turn's end leaves a reader up the thread on their row, where they were on screen (within 1 px).
    #[gpui::test]
    fn a_group_turn_end_keeps_a_reader_up_the_thread(cx: &mut TestAppContext) {
        let (view, vcx, release) = coding_with_pilot("group-end-up", 60, cx);
        stream_held(&view, &release, 1, vcx);
        let at = 20;
        vcx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_to(gpui::ListOffset { item_ix: at, offset_in_item: gpui::px(0.) })));
        draw(vcx);
        let y = |vcx: &mut VisualTestContext| vcx.update(|_, cx| view.read(cx).list.bounds_for_item(at).map(|b| f32::from(b.top())));
        let before = y(vcx).expect("control: the reader's row is drawn");
        release_and_end(&view, &release, vcx);
        assert_eq!(vcx.update(|_, cx| view.read(cx).list.logical_scroll_top().item_ix), at, "the reader's row is still the top one");
        let after = y(vcx).expect("the reader's row is drawn");
        assert!((after - before).abs() <= 1.0, "the reader's row stays put: {before} to {after}");
    }

    /// A reader on the tail of a group turn stays on it when the turn ends.
    #[gpui::test]
    fn a_group_turn_end_keeps_a_reader_on_the_tail(cx: &mut TestAppContext) {
        let (view, vcx, release) = coding_with_pilot("group-end-tail", 60, cx);
        stream_held(&view, &release, 1, vcx);
        assert!(view.read_with(vcx, |v, _| v.follows_tail()), "control: the reader is on the tail");
        release_and_end(&view, &release, vcx);
        assert!(view.read_with(vcx, |v, _| v.follows_tail()), "a reader on the tail stays on it");
    }
}
