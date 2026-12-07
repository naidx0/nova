//! A peer chat's thread (`Route::Channel("peer:<chat>")`): the roster, the history `peer_messages` keeps (channel
//! talk, prompts, the side threads this person is in, shared files), prompts held for this person's yes, the folder
//! prompt when an agent here has none, live agent runs (`peer://stream`, `peer://stream_reset`), waiting approvals
//! (`peer_approvals`, `peer://approval` — the decider's buttons only for a run on this machine), and a composer that
//! writes with `peer_send`.

use std::collections::{HashMap, HashSet};

use gpui::prelude::FluentBuilder;
use gpui::{div, App, AppContext, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::peers::{self, Entry, Held, Member, PeerApproval, Status};
use nova_data::sequence_core::approval::Decision;
use nova_data::seq_shell::peers::views;
use nova_data::{AppEvent, Peers};
use nova_kit::controls::text_area::{AreaStyle, TextArea, TextAreaEvent};
use nova_kit::controls::{fade_listener, ButtonKind, hover_mix, hover_state, Button, Composer, ComposerConfig, ComposerEvent, TextField};
use nova_kit::overlays::{self, Align, AnchorSlot, Lead, MenuEntry, MenuItem, Placement, Side};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{CHAT_COLUMN, sp_1, sp_2, sp_4, sp_6, sp_8};
use nova_kit::{u, ActiveTheme};
use serde_json::{json, Value};

use crate::pages::Page;

// Heights the reference fixes off the 2 px spacing scale, one name per role (#1029).
/// The chip of a file a peer shared.
/// The note field row of an approval card.
const PEER_APPROVAL_FIELD_H: f32 = 30.;
/// The bar above a peer thread (names and Done).
const PEER_THREAD_BAR_H: f32 = 30.;
/// The kit chat box's id here: its parts read `peer-chat-box`, `peer-chat-add`, `peer-chat-send`.
const BOX_ID: &str = "peer-chat";
/// How long a sent reaction shows on its own before the log must say it.
const PENDING_REACT: std::time::Duration = std::time::Duration::from_secs(30);
/// The search popover's field row.
const PEER_SEARCH_BAR_H: f32 = 30.;
/// The box's + menu.
pub const ADD_MENU: &str = "peer-add-menu";

/// The route key of peer chat `chat_id`.
pub fn key_of(chat_id: &str) -> String {
    format!("peer:{chat_id}")
}

/// The chat a route key names.
pub fn chat_of(key: &str) -> Option<&str> {
    key.strip_prefix("peer:")
}

/// The link state's one line (the plan's header words: "Hosted here", "Connected to <owner>", "Reconnecting",
/// "Host offline: messages wait").
pub fn link_label(role: &str, link: &str, host_name: &str, ended: &str) -> SharedString {
    if !ended.is_empty() {
        return match ended {
            "host_moved" => "The host moved; this chat ended here.".into(),
            "deleted" => "This chat was deleted.".into(),
            _ => "This chat ended.".into(),
        };
    }
    match (role, link) {
        ("host", _) => "Hosted here".into(),
        (_, "online") if !host_name.is_empty() => format!("Connected to {host_name}").into(),
        (_, "online") => "Connected".into(),
        (_, "connecting") => "Reconnecting".into(),
        _ => "Host offline: messages wait".into(),
    }
}

/// What the chat says once the owner moved it to another of their computers (`peer://host_moved`). On the computer it
/// moved away from (it ended here with "host_moved" for a computer in `devices`, this person's computers as key and
/// name): where it runs now, named as Devices names it. On a member's, once the host it talks to changed (`changed`):
/// that the owner moved it and it goes on. `None` otherwise, a chat that went to another person included.
pub fn moved_line(status: &Status, devices: &[(String, String)], owner: &str, changed: bool) -> Option<String> {
    if status.ended == "host_moved" {
        let (_, name) = devices.iter().find(|(k, _)| !k.is_empty() && *k == status.moved_to)?;
        return Some(format!("This chat now runs on {}. Open it there to keep going.", views::isolate(&shown_name(name))));
    }
    let owner = if owner.is_empty() { "The owner".to_string() } else { views::isolate(&shown_name(owner)) };
    (changed && status.ended.is_empty() && status.role == "member").then(|| format!("{owner} moved this chat to another of their computers. It goes on as before."))
}

/// The pills under `target`'s line (its host log entry): each emoji on it with how many put it there, this
/// person's own marked and the mark of each agent holding it — the signed log's `reaction` entries folded in
/// order; an emoji nobody holds is gone.
pub fn pills_for(entries: &[Entry], target: i64, me: &str, members: &[Member]) -> Vec<super::data::Reaction> {
    let mut order: Vec<String> = vec![];
    let mut ons: HashMap<(String, String), bool> = HashMap::new();
    for e in entries {
        let Entry::Reaction { target: t, from, emoji, on, .. } = e else {
            continue;
        };
        if *t != target {
            continue;
        }
        if !order.contains(emoji) {
            order.push(emoji.clone());
        }
        ons.insert((emoji.clone(), from.clone()), *on);
    }
    order
        .into_iter()
        .filter_map(|emoji| {
            let count = ons.iter().filter(|((em, _), on)| *em == emoji && **on).count();
            let agents = ons
                .iter()
                .filter(|((em, _), on)| *em == emoji && **on)
                .filter_map(|((_, from), _)| members.iter().find(|m| m.kind == "agent" && m.id == *from))
                .map(|m| crate::real::agent_mark(&m.agent))
                .collect();
            (count > 0).then(|| super::data::Reaction {
                emoji: emoji.clone().into(),
                count,
                mine: ons.get(&(emoji.clone(), me.to_string())).copied().unwrap_or(false),
                agents,
            })
        })
        .collect()
}

/// A person's mark: Ask's shield, whatever mode the roster keeps, because every tool call of their runs asks the owner
/// (`Seat::Peer` in crates/core/src/approval.rs).
pub(super) fn person_icon() -> &'static str {
    crate::pages::foundations::composer::access_icon(nova_data::sequence_core::approval::Mode::Ask)
}

/// What a message's kind reads as beside its author ("" for plain channel talk, and for a prompt: its highlighted
/// mention already says who was asked).
pub fn kind_tag(msg: &str) -> SharedString {
    match msg {
        "thread" => "Side thread".into(),
        "approval" => "On an approval".into(),
        _ => "".into(),
    }
}

/// A peer run as the thread shows it (`peer://stream` batches appended, `peer://stream_reset` replaced whole): the
/// agent, its calls folded to lines, the text it has streamed, what it waits on, and its end once the stream closes.
/// An outcome the wire did not bring never reads as a success (CORE-API: unknown is unverified).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunShow {
    /// The roster member id of the agent (the stream's `agent`), or "" before a batch named it.
    pub agent: String,
    /// The run happens on this machine (the stream's `local`): only its approvals may be answered here.
    pub local: bool,
    /// The calls it made, newest last ("label target"; a result replaces its call's line).
    pub steps: Vec<String>,
    /// The text it has streamed so far; the chat keeps the answer as its own message once it lands.
    pub text: String,
    /// Approvals it waits on now: approval id to what it asks.
    pub asks: Vec<(String, String)>,
    /// Errors it streamed mid-run (each event's message, kept whole: plain line, raw detail under it).
    pub errors: Vec<String>,
    /// A batch marked the stream's end (`terminal`).
    pub terminal: bool,
    /// "finished", "failed", "limited", "stopped" or "unknown"; "" while it runs.
    pub outcome: String,
    pub reason: String,
    /// The model the run reported (`session` events); "" before it says — never guessed.
    pub model: String,
    /// When this machine first heard of the run and when its stream closed: its track says how long it worked.
    pub started: Option<std::time::Instant>,
    pub ended: Option<std::time::Instant>,
}

/// What a people chat's agent runs have open on their tracks (the Assistant's track keeps the same on its view).
#[derive(Clone, Debug, Default)]
pub struct TrackOpenState {
    pub runs: HashSet<usize>,
    pub folds: HashSet<(usize, usize)>,
    pub commands: HashSet<(usize, usize)>,
}

impl TrackOpenState {
    /// The track the chat's runs draw with: it answers from this state as it stood when the chat drew (the chat is
    /// being drawn, so the view cannot be read then), and a press changes the view's own.
    fn track(&self, view: gpui::WeakEntity<PeerView>) -> super::items::Track {
        use super::items::{TrackAct, TrackOpen};
        let now = self.clone();
        super::items::Track {
            is: std::rc::Rc::new(move |q, _| match q {
                TrackOpen::Fold(ix, from) => now.folds.contains(&(ix, from)),
                TrackOpen::Command(ix, k) => now.commands.contains(&(ix, k)),
            }),
            act: std::rc::Rc::new(move |a, _, cx| {
                view.update(cx, |v, cx| {
                    let flip = |set: &mut HashSet<(usize, usize)>, key| {
                        if !set.remove(&key) {
                            set.insert(key);
                        }
                    };
                    match a {
                        TrackAct::Run(ix) => {
                            if !v.track.runs.remove(&ix) {
                                v.track.runs.insert(ix);
                            }
                        }
                        TrackAct::Fold(ix, from, open) => {
                            if open {
                                v.track.folds.insert((ix, from));
                            } else {
                                v.track.folds.remove(&(ix, from));
                            }
                        }
                        TrackAct::Command(ix, k) => flip(&mut v.track.commands, (ix, k)),
                        // A run on another machine names files and threads that are not here to open.
                        TrackAct::Open(_) => {}
                    }
                    cx.notify();
                })
                .ok();
            }),
        }
    }
}

/// How long a run has worked, as its track says it ("14s", "1m 15s"): from its first batch here to its stream's end,
/// or to now while it runs.
pub fn run_duration(r: &RunShow) -> String {
    let secs = r.started.map_or(0, |at| r.ended.unwrap_or_else(std::time::Instant::now).saturating_duration_since(at).as_secs());
    super::items::worked_for(secs as u32)
}

/// A run's call line's glyph on its track, by the verb it starts with, as the Assistant's steps wear them.
pub fn step_glyph(line: &str) -> &'static str {
    let verb = line.split_whitespace().next().unwrap_or_default().to_lowercase();
    super::real::glyph(match verb.as_str() {
        "opened" if line.contains("://") => "web",
        "read" | "opened" => "read",
        "ran" => "term",
        "searched" | "search" | "grep" | "found" => "search",
        "edited" | "wrote" | "created" | "changed" => "edit",
        "fetched" | "browsed" => "web",
        "thought" => "think",
        _ => "tool",
    })
}

/// The card's line when a remote run's stream refused events mid-run: the first line of the message the runner's
/// own card gets for it (the refusal's raw detail stays on that machine).
const STREAM_BROKE: &str = "Some of this run's events could not reach the chat.";

/// One `peer://stream` (`reset` false) or `peer://stream_reset` (true: the events replace the run's) payload folded in.
pub fn fold_stream(run: &mut RunShow, p: &Value, reset: bool) {
    if reset {
        *run = RunShow { local: run.local, started: run.started, ..Default::default() };
    }
    run.started.get_or_insert_with(std::time::Instant::now);
    if let Some(agent) = p["agent"].as_str().filter(|a| !a.is_empty()) {
        run.agent = agent.into();
    }
    run.local |= p["local"].as_bool().unwrap_or(false);
    for ev in p["events"].as_array().into_iter().flatten() {
        let s = |k: &str| ev[k].as_str().unwrap_or_default();
        match s("type") {
            "text" => run.text.push_str(s("delta")),
            "session" => {
                let m = s("model");
                if !m.is_empty() {
                    run.model = m.into();
                }
            }
            "step" => {
                let line = [s("label"), s("target")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
                if !line.is_empty() {
                    match run.steps.iter().rposition(|x| *x == line) {
                        Some(i) => run.steps[i] = line.clone(),
                        None => run.steps.push(line),
                    }
                }
            }
            "approval" => {
                let (id, ask) = (s("id"), s("label"));
                if !id.is_empty() && !run.asks.iter().any(|(i, _)| i == id) {
                    run.asks.push((id.into(), ask.into()));
                }
            }
            "approval_resolved" => run.asks.retain(|(i, _)| i != s("id")),
            "error" => {
                let m = s("message");
                if !m.is_empty() {
                    run.errors.push(m.into());
                }
            }
            // A run on this machine ends with its Exit event (the local batch carries no `terminal` key; the
            // verified outcome still comes only as the wire's `outcome`, so an exit alone reads "Ended").
            "exit" => run.terminal = true,
            _ => {}
        }
    }
    if let Some(kind) = p["outcome"]["kind"].as_str() {
        run.outcome = kind.into();
        run.reason = p["outcome"]["reason"].as_str().unwrap_or_default().into();
    }
    // The terminal batch's `stream_broke` (absent means clean): the same line the runner's own card got when the
    // chat refused its events mid-run, folded once.
    if p["stream_broke"].as_bool().unwrap_or(false)
        && !run.errors.iter().any(|e| e == STREAM_BROKE)
    {
        run.errors.push(STREAM_BROKE.into());
    }
    run.terminal |= p["terminal"].as_bool().unwrap_or(false);
    if run.terminal && run.ended.is_none() {
        run.ended = Some(std::time::Instant::now());
    }
}

/// The card's one-word state: what the run is doing now, or how it ended.
pub fn run_state(r: &RunShow) -> SharedString {
    if !r.terminal {
        return if r.asks.is_empty() { "Working".into() } else { "Waiting for an approval".into() };
    }
    match r.outcome.as_str() {
        "finished" => "Done".into(),
        "failed" => "Failed".into(),
        "limited" => "Limited".into(),
        "stopped" => "Stopped".into(),
        _ => "Ended".into(),
    }
}

/// The caller's machine key short on a run id (`run_id` = the prompt's envelope id + "-" + the agent, and a
/// member's own run is re-streamed as `<its key short>/<that>`). The envelope id is `<signer key short>-<seq>`,
/// so the first segment after the last "/" names the caller's machine — the signed field, _box_sub: box_sub, not a guess.
pub fn caller_key(run: &str) -> &str {
    run.rsplit('/').next().unwrap_or(run).split('-').next().unwrap_or("")
}

/// The caller a run's card names, when the signed roster says they are not the agent's owner (`Roster`'s
/// `owner`): the run id's caller key resolved to a person. `None` when the caller owns the bot or the roster
/// cannot name them — a card never guesses who called.
pub fn called_by(run: &str, agent: Option<&Member>, members: &[Member]) -> Option<String> {
    let short = caller_key(run);
    if short.is_empty() {
        return None;
    }
    let caller = members.iter().find(|m| m.kind == "person" && !m.key.is_empty() && m.key.starts_with(short))?;
    if Some(caller.id.as_str()) == agent.map(|a| a.owner.as_str()) {
        return None;
    }
    Some(if caller.me { "you".into() } else { caller.name.clone() })
}

/// Who decides a run's approvals, as peerlive's `deciderOf`: a member's own run streams as `<their key short>/<run>`,
/// a host run is the chat owner's. The name and whether that person is on this machine.
pub fn decider_of(members: &[Member], run: &str) -> (String, bool) {
    let m = run
        .split_once('/')
        .and_then(|(short, _)| members.iter().find(|m| m.kind == "person" && !m.key.is_empty() && m.key.starts_with(short)))
        .or_else(|| members.iter().find(|m| m.role == "owner"));
    m.map(|m| (if m.me { "you".to_string() } else { m.name.clone() }, m.me)).unwrap_or_else(|| ("the chat's owner".into(), false))
}

/// The view: the chat's status and roster, its entries as last read, held prompts, the composer field.
/// A send this machine has no final receipt for yet (`peer://receipt` names its seq): `sending` until the host
/// answers, then `held` (stored, but nothing runs until the host says so), `declined` (stored; the host said no)
/// or `refused` (not stored — its row is the only place the ask ever shows). Held and declined sends land in the
/// chat's log, so the mark rides that line; a refused or still-flying send is a row of its own after the list.
#[derive(Clone, Debug)]
pub struct Pending {
    pub seq: u64,
    pub text: String,
    pub state: &'static str,
    /// Who it waits for (`peer://mailbox`): the host, by name, once it is `waiting` or `kept`.
    pub to: String,
}

/// The receipt's word for a pending send's line: plain, since the sender is the only one it is news to. `waiting`
/// and `kept` say whose computer is away: the message waits for it, then sits in that person's mailbox.
fn pending_tag(state: &str, to: &str) -> SharedString {
    match state {
        "waiting" => format!("Waiting for {to}").into(),
        "kept" => format!("Kept for {to}").into(),
        "held" => "Waiting for the host".into(),
        "declined" => "Declined by the host".into(),
        "refused" => "Refused by the host".into(),
        _ => "Sending".into(),
    }
}

/// The word for the host's own message while computers it is for are away (`PeerView::away`): waiting first, then
/// kept, with their names; none once every one has it.
fn away_tag(list: &[(String, &'static str, String)]) -> Option<SharedString> {
    ["waiting", "kept"].into_iter().find_map(|st| {
        let names: Vec<&str> = list.iter().filter(|w| w.1 == st).map(|w| w.2.as_str()).collect();
        (!names.is_empty()).then(|| pending_tag(st, &names.join(", ")))
    })
}

/// A scene's staged peer chat: `PeerView::new` fills itself from it instead of the live node (scenes and
/// tests run with no peer session). Each render is a process of its own, like `chat::Moment`'s stage.
#[derive(Clone, Debug, Default)]
pub struct Staged {
    pub title: &'static str,
    pub role: &'static str,
    pub link: &'static str,
    pub members: Vec<Member>,
    pub entries: Vec<Entry>,
    pub runs: Vec<(String, RunShow)>,
    /// Staged `peer://prompt_refused` cards (agent id, from member id); never persisted.
    pub refusals: Vec<(String, String)>,
    /// People invited and not in yet (the host's list).
    pub invited: Vec<peers::Invited>,
    /// The friends and teammates the Add people menu draws from.
    pub people: peers::People,
    /// Prompts held for this person's yes.
    pub held: Vec<Held>,
    /// Approvals waiting in the chat's runs.
    pub approvals: Vec<peers::PeerApproval>,
    /// This machine's sends still waiting.
    pub pending: Vec<Pending>,
    /// The host's own messages waiting for computers that are away (`PeerView::away`).
    pub away: HashMap<i64, Vec<(String, &'static str, String)>>,
    /// Why the chat ended here, as `Status::ended` reads.
    pub ended: &'static str,
    /// The line a moved chat says ([`moved_line`]).
    pub moved: Option<String>,
    /// Whose computer a move to the person's picked host waits on, as `Status::move_waiting` reads.
    pub move_waiting: &'static str,
}

/// One caption for a `peer://prompt_refused` card: who called which agent, and that it did not run.
pub fn refusal_line(agent_name: &str, from_name: &str) -> String {
    format!("{} called {}, but it did not run.", views::isolate(&shown_name(from_name)), views::isolate(&shown_name(agent_name)))
}

/// The top line while the chat waits to move to the person's picked host: the team's owner has to move their place in
/// the team first, so this computer keeps the chat until then and has to stay on.
pub fn move_waiting_line(owner: &str) -> String {
    format!("Waiting for {}'s computer to move this chat. Keep this computer on until then.", views::isolate(&shown_name(owner)))
}

/// A name another machine sent, as the card shows it: `views::clean_name` at 32 graphemes (838).
fn shown_name(s: &str) -> String {
    views::clean_name(s, "Unnamed", 32)
}

/// The caption the card draws. `from` is "You" when that member is this machine.
fn refusal_caption(members: &[Member], agent: &str, from: &str) -> String {
    let agent_name = members.iter().find(|m| m.id == agent).map(|m| m.name.as_str()).filter(|s| !s.is_empty()).unwrap_or(agent);
    let from_name = match members.iter().find(|m| m.id == from) {
        Some(m) if m.me => "You",
        Some(m) if !m.name.is_empty() => m.name.as_str(),
        _ => from,
    };
    refusal_line(agent_name, from_name)
}

/// One `peer://prompt_refused`. The host emits the same `{chat_id, agent, from}` for a grant
/// refusal, a policy refusal, a loop stop, a full hold queue, and a caller who has left.
/// Exact topic and exact chat id: a missing id, a prefix, or a non-string field adds nothing.
fn fold_prompt_refused(refusals: &mut Vec<(String, String)>, chat_id: &str, topic: &str, payload: &Value) -> bool {
    if topic != "peer://prompt_refused" {
        return false;
    }
    let Some(got) = payload.get("chat_id").and_then(Value::as_str) else {
        return false;
    };
    if got.is_empty() || got != chat_id {
        return false;
    }
    let Some(agent) = payload.get("agent").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
        return false;
    };
    let Some(from) = payload.get("from").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
        return false;
    };
    if refusals.len() >= 5 {
        refusals.remove(0);
    }
    refusals.push((agent.to_string(), from.to_string()));
    true
}

thread_local! {
    static STAGED: std::cell::RefCell<Option<Staged>> = const { std::cell::RefCell::new(None) };
    static TAB: std::cell::RefCell<HashMap<String, bool>> = std::cell::RefCell::new(HashMap::new());
    /// How many chat views have been built on this thread (tests count them).
    static BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Bumped by every `stage`: a chat staged anew builds a new view, a redraw of the same one does not.
    static STAGINGS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// Per chat: where its People button was drawn last, so the people panel hangs from it.
    static PEOPLE_AT: std::cell::RefCell<HashMap<String, AnchorSlot>> = std::cell::RefCell::new(HashMap::new());
}

/// The People button's anchor for `chat_id`.
fn people_at(chat_id: &str) -> AnchorSlot {
    PEOPLE_AT.with(|m| m.borrow_mut().entry(chat_id.to_string()).or_default().clone())
}

/// The people panel's overlay.
const PEOPLE_PANEL: &str = "peer-people-panel";

/// Opens `chat`'s people panel hung under its People button, its right edge on the button's and re-placed from the
/// button every frame. It is a card in the overlay layer, so it paints over the thread, which stays where it was; Esc or
/// a click away closes it, and the button reads closed again.
fn open_people(view: Entity<PeerView>, chat: String, window: &mut Window, cx: &mut App) {
    let button = people_at(&chat);
    let content = move |window: &mut Window, cx: &mut App| -> gpui::AnyElement {
        let (top, left) = match button.rect(cx) {
            Some(r) => (r.y + r.h + 6., (r.x + r.w - PEOPLE_PANEL_W).max(sp_4)),
            None => (56., sp_4),
        };
        let t = cx.theme().clone();
        let body = view.update(cx, |v, cx| {
            v.open_staged_add(window, cx);
            v.contacts_body(&t, cx)
        });
        div()
            .size_full()
            .relative()
            .child(
                nova_kit::controls::popover(cx)
                    .id("peer-contacts-panel")
                    .debug_selector(|| "peer-contacts-panel".into())
                    .absolute()
                    .top(u(top))
                    .left(u(left))
                    .w(u(PEOPLE_PANEL_W))
                    .max_h(u(PEOPLE_PANEL_MAX_H))
                    .overflow_y_scroll()
                    .occlude()
                    .px(u(sp_6))
                    .pb(u(sp_6))
                    .child(body),
            )
            .into_any_element()
    };
    let on_close = move |w: &mut Window, _: &mut App| {
        set_contacts(&chat, false);
        w.refresh();
    };
    let panel = overlays::Overlay {
        id: PEOPLE_PANEL.into(),
        kind: overlays::Kind::Free,
        content: std::rc::Rc::new(content),
        on_key: None,
        on_close: Some(std::rc::Rc::new(on_close)),
        on_gone: None,
        restore: None,
        on_text: None,
        follow: None,
        size: None,
    };
    overlays::open(panel, window, cx);
}

/// The people panel's width: room for a name and the word on its right.
const PEOPLE_PANEL_W: f32 = 320.0;
/// The people panel's tallest: past it the list scrolls inside the card.
const PEOPLE_PANEL_MAX_H: f32 = 480.0;

thread_local! {
    static SEARCH_AT: std::cell::RefCell<HashMap<String, AnchorSlot>> = std::cell::RefCell::new(HashMap::new());
}

/// The search glyph's anchor for `chat_id`; a people chat, whose bar has none, hangs search from its (i).
fn search_at(chat_id: &str) -> AnchorSlot {
    if bubbles_in(chat_id) {
        return people_at(chat_id);
    }
    SEARCH_AT.with(|m| m.borrow_mut().entry(chat_id.to_string()).or_default().clone())
}

/// The search popover's overlay.
pub const SEARCH_PANEL: &str = "peer-search-panel";
/// Its width: a field and a line of each hit.
pub const SEARCH_PANEL_W: f32 = 340.0;
/// The most hits it lists; the rest wait for more words.
const SEARCH_HITS: usize = 8;

/// This chat's search as a small popover hung under its search glyph, its right edge on the glyph's (a bar across the
/// chat took a row from the lines): the field, then each hit as its sender and its words on one line; a click takes the history to that line.
fn open_search_panel(view: Entity<PeerView>, chat: String, window: &mut Window, cx: &mut App) {
    let button = search_at(&chat);
    let shut = view.clone();
    let content = move |window: &mut Window, cx: &mut App| -> gpui::AnyElement {
        let (top, left) = match button.rect(cx) {
            Some(r) => (r.y + r.h + 6., (r.x + r.w - SEARCH_PANEL_W).max(sp_4)),
            None => (56., sp_4),
        };
        let t = cx.theme().clone();
        let body = view.update(cx, |v, cx| v.search_body(&t, window, cx));
        div()
            .size_full()
            .relative()
            .child(
                nova_kit::controls::popover(cx)
                    .id("peer-search")
                    .debug_selector(|| "peer-search".into())
                    .absolute()
                    .top(u(top))
                    .left(u(left))
                    .w(u(SEARCH_PANEL_W))
                    .occlude()
                    .p(u(sp_2))
                    .child(body),
            )
            .into_any_element()
    };
    let on_close = move |_: &mut Window, cx: &mut App| shut.update(cx, |v, cx| v.close_search(cx));
    let panel = overlays::Overlay {
        id: SEARCH_PANEL.into(),
        kind: overlays::Kind::Free,
        content: std::rc::Rc::new(content),
        on_key: None,
        on_close: Some(std::rc::Rc::new(on_close)),
        on_gone: None,
        restore: None,
        on_text: None,
        follow: None,
        size: None,
    };
    overlays::open(panel, window, cx);
}

/// How many chat views have been built so far on this thread (tests count them).
pub fn views_built() -> usize {
    BUILT.with(std::cell::Cell::get)
}

/// Stage the peer chat the next `page`/`PeerView::new` draws.
pub fn stage(s: Staged) {
    STAGINGS.with(|n| n.set(n.get() + 1));
    STAGED.with(|st| *st.borrow_mut() = Some(s));
    // A chat staged anew opens with its people panel shut, a popover that closes on a click away; a scene that shows
    // it open says so after staging (`peer-contacts`).
    TAB.with(|t| t.borrow_mut().clear());
}

/// Each chat's one view, kept across the page column's redraws: a view built on every redraw started its rows'
/// hover over, so a hovered message drew the column again for ever. Keyed by chat, with the staging it was built on.
#[derive(Default)]
struct PeerViews(HashMap<String, (u64, Entity<PeerView>)>);

impl gpui::Global for PeerViews {}

/// The chats whose views stay kept; past it the oldest go (a view is a chat's whole history).
const KEPT_VIEWS: usize = 8;

/// `chat_id`'s view: the kept one unless a chat was staged since it was built.
fn view_for(chat_id: &str, cx: &mut App) -> Entity<PeerView> {
    let staging = STAGINGS.with(std::cell::Cell::get);
    let kept = cx.try_global::<PeerViews>().and_then(|v| v.0.get(chat_id)).filter(|(at, _)| *at == staging).map(|(_, v)| v.clone());
    if let Some(view) = kept {
        return view;
    }
    // A staged chat outlives the view it fills (scenes re-run `page`), while a one-off `PeerView::new` still
    // consumes it once; put back as it was, it is not a new staging.
    let had = STAGED.with(|st| st.borrow().clone());
    let view = cx.new(|cx| PeerView::new(chat_id, cx));
    if let Some(s) = had {
        STAGED.with(|st| *st.borrow_mut() = Some(s));
    }
    let views = &mut cx.default_global::<PeerViews>().0;
    views.retain(|_, (at, _)| *at == staging);
    if views.len() >= KEPT_VIEWS {
        views.clear();
    }
    views.insert(chat_id.to_string(), (staging, view.clone()));
    view
}

/// The People view of `chat_id` (the top bar's People button). Cleared per test in `wire::init`.
pub fn set_contacts(chat_id: &str, on: bool) {
    TAB.with(|t| {
        t.borrow_mut().insert(chat_id.to_string(), on);
    });
}

fn contacts_on(chat_id: &str) -> bool {
    TAB.with(|t| t.borrow().get(chat_id).copied().unwrap_or(false))
}

/// The chat's "@" list: everyone in it but this machine's own person, people first, then agents. A pick writes the name
/// `send_text` resolves to the member.
pub fn member_mentions(members: &[Member]) -> Vec<nova_kit::controls::composer::Mention> {
    use nova_kit::controls::composer::{Face, Mention};
    let others = || members.iter().filter(|m| !m.me);
    let people = others().filter(|m| m.kind != "agent").map(|m| {
        let name = member_name(m);
        let face = Face::Person { initials: super::add::initials(&name).into(), fill: crate::people::fill(crate::people::member_key(m)) };
        Mention { face, name: name.into(), hint: "Person".into(), provider: "".into(), owner: "".into(), detail: "".into(), insert: None }
    });
    let agents = others().filter(|m| m.kind == "agent").map(|m| {
        let name = member_name(m);
        let face = nova_kit::logos::key(&m.agent).map_or_else(|| Face::Mark(crate::real::agent_mark(&m.agent)), Face::Icon);
        Mention { face, name: name.into(), hint: "Agent".into(), provider: m.agent.clone().into(), owner: m.owner_name.clone().into(), detail: "".into(), insert: None }
    });
    people.chain(agents).collect()
}

/// What a member is called on screen: a person by their own name; an agent the chat names only by its provider id
/// ("claude", "codex") by the provider's name ("Claude Code", "Codex"), as Settings > Agents names it (the
/// raw ids read as typos between the people).
pub fn member_name(m: &Member) -> String {
    // A "TC" (This computer's initials) meant nothing to the reader: another machine that could not read its own name
    // calls itself This computer, which is this one's word for itself; it is the person's other computer.
    if m.kind == "person" && !m.me && m.name == "This computer" {
        return "Your other computer".into();
    }
    let bare = m.name.is_empty() || m.name.eq_ignore_ascii_case(&m.agent) || m.name.eq_ignore_ascii_case(&m.id);
    if m.kind == "agent" && bare {
        if let Some(p) = nova_data::sequence_core::providers::registry().provider(&m.agent) {
            return p.name.clone();
        }
    }
    m.name.clone()
}

/// What a mention chip says for the name a line matched (a member's own word or their display name).
pub fn mention_shown(members: &[Member], name: &str) -> String {
    members.iter().find(|m| m.name.eq_ignore_ascii_case(name) || member_name(m).eq_ignore_ascii_case(name)).map_or_else(|| name.to_string(), member_name)
}

/// The entry each finished run answered with: its agent's first line after the prompt that called it (the run id's
/// middle part is that prompt's seq). Its card is drawn over that line, so an agent's reply reads header, work, answer.
pub fn run_answers(runs: &[(String, RunShow)], entries: &[Entry], members: &[Member]) -> HashMap<usize, usize> {
    let mut out = HashMap::new();
    for (ri, (rid, r)) in runs.iter().enumerate().filter(|(_, (_, r))| r.terminal) {
        let Some(seq) = rid.split('-').nth(1).and_then(|n| n.parse::<i64>().ok()) else { continue };
        let Some(agent) = members.iter().find(|m| m.kind == "agent" && (m.id == r.agent || m.agent == r.agent || m.name == r.agent)) else { continue };
        if let Some(ei) = entries.iter().position(|e| matches!(e, Entry::Message { from, host_seq, .. } if *from == agent.id && *host_seq > seq)) {
            out.entry(ei).or_insert(ri);
        }
    }
    out
}

/// What the chat calls the agent a run, card or held prompt names by `id` (its member id, provider or name): the
/// member's display name, as its messages are signed, so one chat never says "codex" on one line and "Codex" on the
/// next. An agent not on the roster yet reads by its provider's name; an unknown id stays as it is.
pub fn agent_name(members: &[Member], id: &str) -> String {
    if let Some(m) = members.iter().find(|m| m.kind == "agent" && (m.id == id || m.agent == id || m.name == id)) {
        return member_name(m);
    }
    nova_data::sequence_core::providers::registry().provider(id).map_or_else(|| id.to_string(), |p| p.name.clone())
}


/// One roster member as Contacts draws it: who they called, who called them, last call seq.
#[derive(Clone, Debug, PartialEq)]
pub struct Contact {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub called: Vec<String>,
    pub called_by: Vec<String>,
    pub last_seq: i64,
}

/// The host-log seq a run id carries (`<key>-<seq>-<agent>`, optional `<runner>/` prefix).
fn run_seq(run: &str) -> i64 {
    let tail = run.rsplit('/').next().unwrap_or(run);
    let mut parts = tail.rsplitn(3, '-');
    let _agent = parts.next();
    parts.next().and_then(|s| s.parse().ok()).unwrap_or(0)
}

/// Every roster member, newest call first; a member with no calls stays, a stranger never appears.
pub fn contact_rows(members: &[Member], runs: &[(String, RunShow)]) -> Vec<Contact> {
    let mut rows: Vec<Contact> = members
        .iter()
        .map(|m| Contact {
            id: m.id.clone(),
            name: member_name(m),
            kind: m.kind.clone(),
            called: vec![],
            called_by: vec![],
            last_seq: 0,
        })
        .collect();
    for (rid, r) in runs {
        let seq = run_seq(rid);
        let caller = members.iter().find(|m| m.kind == "person" && !m.key.is_empty() && m.key.starts_with(caller_key(rid)));
        let agent = members.iter().find(|m| m.kind == "agent" && (m.id == r.agent || m.agent == r.agent || m.name == r.agent));
        let Some(caller) = caller else { continue };
        let Some(agent) = agent else { continue };
        if let Some(row) = rows.iter_mut().find(|x| x.id == caller.id) {
            let name = member_name(agent);
            if !row.called.iter().any(|n| n == &name) {
                row.called.push(name);
            }
            row.last_seq = row.last_seq.max(seq);
        }
        if let Some(row) = rows.iter_mut().find(|x| x.id == agent.id) {
            let who = if caller.me { "you".into() } else { caller.name.clone() };
            if !row.called_by.iter().any(|n| n == &who) {
                row.called_by.push(who);
            }
            row.last_seq = row.last_seq.max(seq);
        }
    }
    nova_data::sequence_core::sort::by_key(&mut rows, |r| std::cmp::Reverse(r.last_seq));
    rows
}

/// The width of a face's gutter in Contacts; a nested agent's arrow takes one, so its face sits under the name.
const CONTACT_GUTTER: f32 = 24.;

/// Contacts' order: each person (in `rows`' order, newest call first) followed by the agents they own, nested; an
/// agent whose owner is not in the chat comes after the people, not nested. Every row once.
pub fn contact_order<'a>(rows: &'a [Contact], members: &[Member]) -> Vec<(&'a Contact, bool)> {
    let owner = |r: &Contact| members.iter().find(|m| m.id == r.id).map(|m| m.owner.clone()).unwrap_or_default();
    let people: Vec<&Contact> = rows.iter().filter(|r| r.kind != "agent").collect();
    let mut out = Vec::with_capacity(rows.len());
    for p in &people {
        out.push((*p, false));
        out.extend(rows.iter().filter(|r| r.kind == "agent" && owner(r) == p.id).map(|a| (a, true)));
    }
    out.extend(rows.iter().filter(|r| r.kind == "agent" && !people.iter().any(|p| p.id == owner(r))).map(|a| (a, false)));
    out
}

pub struct PeerView {
    pub chat_id: String,
    pub title: SharedString,
    pub status: Status,
    pub members: Vec<Member>,
    pub entries: Vec<Entry>,
    pub held: Vec<Held>,
    /// This machine's sends the host has not finally answered (`peer://receipt`), in send order.
    pub pending: Vec<Pending>,
    /// Approvals waiting in the chat's runs (`peer_approvals`), each with its discussion thread.
    pub approvals: Vec<PeerApproval>,
    /// Recent `peer://prompt_refused` cards for this chat (agent id, from member id); cap 5, newest last, never persisted.
    pub refusals: Vec<(String, String)>,
    /// The chat moved to another computer of the owner's ([`moved_line`]): said in a card until the chat is closed.
    pub moved: Option<String>,
    /// One note composer per waiting approval, keyed by approval id.
    note_fields: HashMap<String, Entity<TextField>>,
    /// member id -> (presence state, what they are doing), from `peer://presence`.
    pub presence: HashMap<String, (String, String)>,
    /// The chat's live runs, in first-seen order (`peer://stream`, `peer://stream_reset` fold into them).
    pub runs: Vec<(String, RunShow)>,
    /// What a `peer://approval` notice adds to a card, `"{run}|{id}"` -> (label, decider key); display only.
    notices: HashMap<String, (String, String)>,
    /// The host's own messages, by host seq, waiting for computers that are away (`peer://mailbox`): (key, `waiting`
    /// or `kept`, name). A computer that has it leaves the list.
    pub away: HashMap<i64, Vec<(String, &'static str, String)>>,
    /// The people a side thread goes to (the plan's "popup thread from clicking a person"): member ids, at most 7.
    pub thread_with: Vec<String>,
    /// The thread's own search (`peer_search`): a small popover under the search glyph lists the hits.
    pub search_open: bool,
    pub search: Entity<TextArea>,
    /// `peer_search`'s answer for the box's text — `None` while the box is empty or shut.
    pub hits: Option<Vec<Entry>>,
    /// A search hit picked: the line (its host seq) the history scrolls to once it is drawn, and its probe.
    pub jump: Option<i64>,
    jump_slot: AnchorSlot,
    /// The wait for the picked line's first layout: a few frames, then the jump is dropped.
    jump_wait: nova_kit::motion::LayoutWait,
    /// The history's scroll, so a picked hit can be brought into view.
    scroll: gpui::ScrollHandle,
    /// Hashes `peer_fetch` said are on their way (`peer://blob_ready` clears them): the chip reads fetching.
    pub fetching: HashSet<String>,
    /// Where each fetched file landed, by its hash: an image there draws as its thumbnail.
    files_at: HashMap<String, std::path::PathBuf>,
    /// The roster mode marks' menu anchors, one per person (`AnchorSlot::probe` under each mark).
    menu_anchors: HashMap<String, AnchorSlot>,
    /// People invited into the chat and not in yet (`peer_invited`; the host's machine only).
    pub invited: Vec<peers::Invited>,
    /// A staged sample's friends and teammates; the running app reads them when the Add people menu opens.
    pub(super) sample_people: Option<peers::People>,
    /// Where the Add people menu opens from.
    pub(super) add_slot: AnchorSlot,
    /// This person's reactions sent and not yet in the log (target host seq, emoji, on, when): the pill shows them at
    /// once, where waiting on the host's log took a round trip; the log's own row takes over.
    pub pending_reacts: Vec<(i64, String, bool, std::time::Instant)>,
    /// The entry whose reaction picker is open (its index into `shown`), as the dm thread's `reacting`.
    reacting: Option<usize>,
    /// The picker open as an overlay opened: it fades out where it stood, under the overlay.
    picker_out: Option<(usize, nova_kit::motion::present::Appear)>,
    _opened: gpui::Subscription,
    /// The person's lately used emoji — they lead the picker (the dm picker's recent row).
    recent_reactions: Vec<SharedString>,
    /// Each agent run's track: runs opened by a press, and folds, groups and commands opened in them, by run index.
    pub track: TrackOpenState,
    /// The chat's box: the kit's one chat box, its + the file dialog and its send this chat's.
    pub(super) field: Entity<Composer>,
    _box_sub: gpui::Subscription,
    /// Whether the chat's box is the real one: while the chat is being built, a rename would notify mid-render.
    box_live: bool,
    _follow: Option<gpui::Subscription>,
    _search_sub: gpui::Subscription,
}

impl PeerView {
    pub fn new(chat_id: &str, cx: &mut Context<Self>) -> Self {
        BUILT.with(|b| b.set(b.get() + 1));
        // A stand-in box until the chat is read: the real one is made with its hint at the end, below.
        let (field, box_sub) = Self::make_box(PLACEHOLDER.into(), cx);
        let sub = nova_data::bus(cx).map(|bus| {
            cx.subscribe(&bus, |this: &mut PeerView, _, ev: &AppEvent, cx| {
                let mine = ev.payload["chat_id"].as_str().is_none_or(|c| c == this.chat_id);
                // Presence is a small frame: fold it into the roster, no re-read.
                if ev.topic == "peer://presence" {
                    if mine {
                        if let Some(pr) = ev.payload.get("presence") {
                            let member = pr["member"].as_str().unwrap_or_default().to_string();
                            if !member.is_empty() {
                                this.presence.insert(member, (pr["state"].as_str().unwrap_or("offline").into(), pr["doing"].as_str().unwrap_or_default().into()));
                                cx.notify();
                            }
                        }
                    }
                    return;
                }
                // Streams fold into the run's card rather than re-reading; an approval opening or closing re-reads
                // the waiting list so its card shows.
                if mine && ev.topic.starts_with("peer://stream") {
                    let run_id = ev.payload["run"].as_str().unwrap_or_default().to_string();
                    if run_id.is_empty() {
                        return;
                    }
                    let i = match this.runs.iter().position(|(r, _)| *r == run_id) {
                        Some(i) => i,
                        None => {
                            this.runs.push((run_id, RunShow::default()));
                            this.runs.len() - 1
                        }
                    };
                    let (ended, waiting) = (this.runs[i].1.terminal, this.runs[i].1.asks.len());
                    fold_stream(&mut this.runs[i].1, &ev.payload, ev.topic.ends_with("reset"));
                    if !ended && this.runs[i].1.terminal {
                        // A run that ends on this machine posts its answer in the chat's own log — history rows
                        // land on the next pump's persist, with no `peer://message` of its own. Re-read a few
                        // beats so the answer shows beside the card that closed.
                        cx.spawn(async move |this, cx| {
                            for _ in 0..6 {
                                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                                if this.update(cx, |v: &mut PeerView, cx| { v.refresh(cx); cx.notify(); }).is_err() {
                                    break;
                                }
                            }
                        })
                        .detach();
                        this.refresh(cx);
                    } else if this.runs[i].1.asks.len() != waiting {
                        this.refresh(cx);
                    }
                    cx.notify();
                    return;
                }
                // A file the chip asked for is whole (`peer://blob_ready`): open it with the system's app; a failure
                // clears the chip's fetching and says why.
                if mine && ev.topic == "peer://blob_ready" {
                    let hash = ev.payload["hash"].as_str().unwrap_or_default().to_string();
                    if this.fetching.contains(&hash) {
                        this.open_file(&hash, cx);
                    }
                    return;
                }
                if mine && ev.topic == "peer://blob_failed" {
                    let hash = ev.payload["hash"].as_str().unwrap_or_default().to_string();
                    this.fetching.remove(&hash);
                    let detail = ev.payload["detail"].as_str().unwrap_or("the file did not arrive");
                    nova_kit::overlays::toast(nova_kit::overlays::Toast::error(nova_data::plain_error(detail).0), cx);
                    cx.notify();
                    return;
                }
                // A receipt answers a send's wait: stored/delivered ends it (the line lands plainly), held or
                // declined marks it (its words stay in the log), refused or still-deferred stays a send.
                if mine && ev.topic == "peer://receipt" {
                    let of = ev.payload["of"].as_u64().unwrap_or_default();
                    match ev.payload["state"]["state"].as_str().unwrap_or_default() {
                        "stored" | "delivered" => this.pending.retain(|p| p.seq != of),
                        s @ ("held" | "declined" | "refused") => {
                            if let Some(p) = this.pending.iter_mut().find(|p| p.seq == of) {
                                p.state = match s {
                                    "held" => "held",
                                    "declined" => "declined",
                                    _ => "refused",
                                };
                            }
                        }
                        _ => {}
                    }
                    cx.notify();
                    return;
                }
                // A message for a computer that is away: it waits, then sits in that person's mailbox; once they have
                // it the word goes. A member's own send is named by its seq, the host's own message by its host seq.
                if mine && ev.topic == "peer://mailbox" {
                    this.note_mailbox(&ev.payload);
                    cx.notify();
                    return;
                }
                // The approval notice names what is asked and who decides (`notice.decider` is the person's member
                // id); the card re-reads the waiting list for it. Display only — it never resolves anything.
                if mine && ev.topic == "peer://approval" {
                    let n = &ev.payload["notice"];
                    let key = format!("{}|{}", n["run"].as_str().unwrap_or_default(), n["id"].as_str().unwrap_or_default());
                    this.notices.insert(key, (n["label"].as_str().unwrap_or_default().into(), n["decider"].as_str().unwrap_or_default().into()));
                    this.refresh(cx);
                    cx.notify();
                    return;
                }
                // Exact topic, then exact chat id. `mine` treats a missing chat_id as this chat. It still
                // refreshes below: a refusal can drop a held prompt (full queue, a caller who left).
                if ev.topic == "peer://prompt_refused" && this.note_prompt_refused(&ev.topic, &ev.payload) {
                    cx.notify();
                }
                if mine && (ev.topic.starts_with("peer://") || ev.topic == "peers://status") {
                    this.refresh(cx);
                    cx.notify();
                }
            })
        });
        let search = cx.new(|cx| TextArea::new("Search this chat", AreaStyle::line(15., 20.), cx));
        let search_sub = cx.subscribe(&search, |this: &mut PeerView, _, ev: &TextAreaEvent, cx| match ev {
            TextAreaEvent::Escape => this.close_search(cx),
            _ => this.run_search(cx),
        });
        let mut v = PeerView { chat_id: chat_id.into(), title: chat_id.into(), status: Status::default(), members: vec![], entries: vec![], held: vec![], pending: vec![], approvals: vec![], refusals: vec![], moved: None, note_fields: HashMap::new(), presence: HashMap::new(), runs: vec![], notices: HashMap::new(), away: HashMap::new(), thread_with: vec![], search_open: false, search, hits: None, jump: None, jump_slot: AnchorSlot::new(), jump_wait: Default::default(), scroll: gpui::ScrollHandle::new(), fetching: HashSet::new(), files_at: HashMap::new(), menu_anchors: HashMap::new(), invited: vec![], sample_people: None, add_slot: super::invite::slot_for(chat_id), pending_reacts: vec![], reacting: None, picker_out: None, _opened: overlays::on_open(cx, Self::overlay_opened), recent_reactions: super::turn::recent_reactions(cx), track: TrackOpenState::default(), field, _box_sub: box_sub, box_live: false, _follow: sub, _search_sub: search_sub };
        if let Some(s) = STAGED.with(|st| st.borrow_mut().take()) {
            v.title = s.title.into();
            v.status = Status { role: s.role.into(), title: s.title.into(), link: s.link.into(), ended: s.ended.into(), move_waiting: s.move_waiting.into(), ..Default::default() };
            v.members = s.members;
            v.entries = s.entries;
            v.runs = s.runs;
            v.refusals = s.refusals;
            v.invited = s.invited;
            v.held = s.held;
            v.approvals = s.approvals;
            v.pending = s.pending;
            v.away = s.away;
            v.moved = s.moved;
            v.sample_people = Some(s.people);
        } else {
            v.refresh(cx);
        }
        // The page is rebuilt on every render, so building a chat must notify nothing: the box is made with its hint
        // already in it, and only then does the view follow it.
        let hint = v.placeholder();
        (v.field, v._box_sub) = Self::make_box(hint, cx);
        v.box_live = true;
        v
    }

    /// The kit's chat box with `hint` in it: no tail (two Pilots' room has no model of its own), its + the file
    /// dialog, its send this chat's.
    fn make_box(hint: String, cx: &mut Context<Self>) -> (Entity<Composer>, gpui::Subscription) {
        let config = ComposerConfig { placeholder: hint.into(), model_icon: "", model: "".into(), mentions: Default::default(), commands: Default::default() };
        let host = cx.weak_entity();
        let roster = host.clone();
        let field = cx.new(|cx| {
            let mut c = Composer::new(BOX_ID, config, cx);
            // "@" lists who is in the chat (the box had no list, so nothing could be mentioned), read as the menu opens, so someone who joined since the box was made is there.
            c.fresh_mentions = Some(std::rc::Rc::new(move |cx| std::rc::Rc::new(roster.upgrade().map(|v| member_mentions(&v.read(cx).members)).unwrap_or_default())));
            let menu_host = host.clone();
            c.on_add = Some(std::rc::Rc::new(move |rect, window, cx| {
                menu_host.update(cx, |v, cx| v.open_plus(rect, window, cx)).ok();
            }));
            // A file dropped on the box shares into the chat, as one picked from the + does; no words go in the box.
            let drop_host = host.clone();
            c.area.update(cx, |a, _| {
                a.set_paths(Some(std::rc::Rc::new(move |paths: &[std::path::PathBuf], cx: &mut App| {
                    let paths = paths.to_vec();
                    drop_host.update(cx, |v, cx| paths.iter().for_each(|p| v.share(p, cx))).ok();
                    String::new()
                })))
            });
            c
        });
        let sub = cx.subscribe(&field, |this: &mut PeerView, _, ev: &ComposerEvent, cx| {
            if let ComposerEvent::Send { text, .. } = ev {
                this.send_text(text.clone(), cx);
            }
        });
        (field, sub)
    }

    /// What the box says while empty: a people chat names who it goes to (Instagram and X), "Message Priya Shah" in a
    /// person's DM (their full name, as its bar says it) and "Message <name>" in a group; a shared thread's chat keeps
    /// the plain words.
    pub fn placeholder(&self) -> String {
        if !bubbles_in(&self.chat_id) {
            return PLACEHOLDER.into();
        }
        match self.one_other() {
            // The person's other computer is "your other computer", never its first word.
            Some(one) if member_name(one) != one.name => format!("Message {}", member_name(one).to_lowercase()),
            Some(one) => format!("Message {}", one.name),
            None if !self.title.trim().is_empty() => format!("Message {}", self.shown_title()),
            None => PLACEHOLDER.into(),
        }
    }

    /// The one other member of a person's DM: a people chat whose only other member is a person (a link chat's other
    /// computer counts). Anyone more, a Pilot called in too, makes it a group.
    fn one_other(&self) -> Option<&Member> {
        if !bubbles_in(&self.chat_id) {
            return None;
        }
        let mut others = self.members.iter().filter(|m| !m.me);
        match (others.next(), others.next()) {
            (Some(m), None) if m.kind == "person" => Some(m),
            _ => None,
        }
    }

    /// The name a people chat's bar says: a person's DM is their full name, a group its own.
    pub fn bar_name(&self) -> SharedString {
        self.one_other().map_or_else(|| self.shown_title(), |m| member_name(m).into())
    }

    /// A member's face as the bar's stack and the sidebar draw it: a person's disc in their own colour, the other
    /// computer's glyph, an agent's logo.
    fn lead_of(&self, m: &Member) -> Lead {
        match m.kind.as_str() {
            "agent" => nova_kit::catalog::Provider::parse(&m.agent).map_or_else(|| Lead::Mark(crate::real::agent_mark(&m.agent)), |p| Lead::Icon(p.icon())),
            _ if !m.me && self.device_chat() => Lead::Icon("laptop"),
            _ => Lead::Avatar(super::add::initials(&member_name(m)).into(), crate::people::fill(crate::people::member_key(m))),
        }
    }

    /// A line's words. One that names someone ("@Claude check the links") draws each name as a channel's mention does
    /// (`refs::mention_chip`: the name in the mention ink at 600) and wraps word by word as a channel's line does, never
    /// plain @text (BRAND 16); any other line stays selectable text.
    fn words(&self, i: usize, text: &str, role: Role, t: &nova_kit::Theme) -> gpui::AnyElement {
        use super::data::Span;
        let known: Vec<(SharedString, Option<nova_kit::icons::Mark>)> = self.members.iter().flat_map(|m| [member_name(m), m.name.clone()]).map(|n| (n.into(), None)).collect();
        let spans = super::data::spans_with(text, &known);
        if !spans.iter().any(|s| matches!(s, Span::Mention { .. })) {
            return nova_kit::typeface::styled(role, t.text1)
                .whitespace_normal()
                .child(nova_kit::selectable::selectable(format!("peer:msg-{i}"), gpui::StyledText::new(text.to_string())))
                .into_any_element();
        }
        let mut row = nova_kit::typeface::styled(role, t.text1).flex_initial().min_w_0().flex().flex_wrap().items_center();
        for s in &spans {
            match s {
                Span::Mention { name, .. } => row = row.child(super::refs::mention_chip(i, &mention_shown(&self.members, name).into(), t)),
                Span::Text(x) => {
                    for (li, line) in x.split('\n').enumerate() {
                        if li > 0 {
                            row = row.child(div().w_full());
                        }
                        // A space keeps its width at the end of a word.
                        row = row.children(line.split_inclusive(' ').map(|w| div().flex_none().whitespace_nowrap().child(w.replace(' ', "\u{00A0}"))));
                    }
                }
            }
        }
        row.into_any_element()
    }

    /// Put `placeholder` in the box, only when it changed: the view re-renders on every notify from its box, so an
    /// unchanged hint set on each refresh would never let the view settle.
    fn name_the_box(&mut self, cx: &mut Context<Self>) {
        let hint = self.placeholder();
        let area = self.field.read(cx).area.clone();
        if self.box_live && area.read(cx).placeholder().as_ref() != hint {
            area.update(cx, |a, cx| a.set_placeholder(hint, cx));
        }
    }

    /// Whether the top of the chat draws the link line: a people chat says nothing while all is well (its people are
    /// behind the people button), only when the link is down or the chat ended.
    /// The line shows only when something is wrong (the chat ended, the host is away): "Hosted here" over every line
    /// said nothing new, and who is in the chat is the People button's.
    fn shows_link(&self) -> bool {
        (!self.status.ended.is_empty() && !self.moved_away()) || (self.status.role != "host" && self.status.link != "online") || self.move_waits()
    }

    /// The chat waits here to move to the host the person picked, on the computer of whoever runs its team.
    fn move_waits(&self) -> bool {
        self.status.ended.is_empty() && !self.status.move_waiting.is_empty()
    }

    /// This computer moved the chat to another of the person's: it runs there now, so nothing here reads as ended.
    fn moved_away(&self) -> bool {
        self.status.ended == "host_moved" && self.moved.is_some()
    }

    /// The node, or why there is none.
    pub(super) fn node(cx: &App) -> Option<Peers> {
        nova_data::peers(cx)
    }

    /// A message for a computer that is away (`peer://mailbox`): it waits, then sits in that person's mailbox; once
    /// they have it the word goes. A member's own send is named by its seq, the host's own message by its host seq.
    pub fn note_mailbox(&mut self, p: &Value) {
        let state = match p["state"].as_str().unwrap_or_default() {
            "waiting" => "waiting",
            "kept" => "kept",
            _ => "read",
        };
        let (to, key) = (p["to"].as_str().unwrap_or_default().to_string(), p["key"].as_str().unwrap_or_default().to_string());
        if let Some(of) = p["of"].as_u64() {
            if let Some(w) = self.pending.iter_mut().find(|w| w.seq == of && matches!(w.state, "sending" | "waiting" | "kept")) {
                if state != "read" {
                    (w.state, w.to) = (state, to.clone());
                }
            }
        }
        if let Some(at) = p["host_seq"].as_i64() {
            let list = self.away.entry(at).or_default();
            list.retain(|w| w.0 != key);
            if state != "read" {
                list.push((key, state, to));
            }
            if list.is_empty() {
                self.away.remove(&at);
            }
        }
    }

    /// Record one `peer://prompt_refused` for this chat. Nothing is stored, so a refresh leaves it.
    fn note_prompt_refused(&mut self, topic: &str, payload: &Value) -> bool {
        fold_prompt_refused(&mut self.refusals, &self.chat_id, topic, payload)
    }

    /// Re-read the chat's status, roster, history and held prompts.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(p) = Self::node(cx) else { return };
        if let Some(s) = peers::status(&p, &self.chat_id) {
            if !s.title.is_empty() {
                self.title = s.title.clone().into();
            }
            self.status = s;
        }
        self.members = peers::member_rows(&p, &self.chat_id);
        if let Some(api) = nova_data::api(cx) {
            let changed = peers::host_changed(&api, &self.chat_id, &self.status.host_key);
            let devices: Vec<(String, String)> = if self.status.ended == "host_moved" {
                api.devices_list().map(|l| l.devices.into_iter().map(|d| (d.key, d.name)).collect()).unwrap_or_default()
            } else {
                vec![]
            };
            if let Some(line) = moved_line(&self.status, &devices, self.host_name(), changed) {
                self.moved = Some(line);
            }
        }
        self.name_the_box(cx);
        self.invited = peers::invited(&p, &self.chat_id);
        self.entries = peers::entries(&p, &self.chat_id, 500);
        self.settle_reacts();
        // 1236: the open chat is read; when that moves the mark the sidebar re-reads and its count clears.
        let newest = self.entries.iter().map(Entry::host_seq).max();
        if let (Some(api), Some(n)) = (nova_data::api(cx), newest) {
            if peers::mark_seen(&api, &self.chat_id, n) {
                if let Some(bus) = nova_data::bus(cx) {
                    let payload = json!({ "peer": self.chat_id });
                    bus.update(cx, |_, cx| cx.emit(AppEvent { topic: "thread://unread".into(), payload }));
                }
            }
        }
        self.held = peers::held(&p, &self.chat_id);
        self.approvals = peers::approvals(&p, &self.chat_id);
        // One note composer per waiting approval; drop the fields of approvals that resolved.
        let live: std::collections::HashSet<&str> = self.approvals.iter().map(|a| a.id.as_str()).collect();
        self.note_fields.retain(|k, _| live.contains(k.as_str()));
        let live_keys: std::collections::HashSet<String> = self.approvals.iter().map(|a| format!("{}|{}", a.run, a.id)).collect();
        self.notices.retain(|k, _| live_keys.contains(k));
        for a in &self.approvals {
            if !self.note_fields.contains_key(&a.id) {
                self.note_fields.insert(a.id.clone(), cx.new(|cx| TextField::new("Write on the thread", Role::BODY, cx)));
            }
        }
        // The search box's hits re-ask as the kept history grows while it stands open.
        if self.search_open {
            self.run_search(cx);
        }
    }

    /// The search row's open: the box shows and takes the focus (`open_search`, like the dm thread's).
    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = true;
        self.run_search(cx);
        // A popover hung under the search glyph, never a bar across the chat.
        open_search_panel(cx.entity(), self.chat_id.clone(), window, cx);
        let f = self.search.read(cx).focus_handle_ref().clone();
        window.focus(&f, cx);
        cx.notify();
    }

    /// Escape or a click away: the popover goes with its hits.
    pub fn close_search(&mut self, cx: &mut Context<Self>) {
        self.search_open = false;
        self.hits = None;
        cx.notify();
    }

    /// A hit's click: the popover shuts and the history scrolls to that line.
    pub fn jump_to(&mut self, host_seq: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.jump = Some(host_seq);
        self.jump_slot = AnchorSlot::new();
        self.jump_wait.reset();
        self.close_search(cx);
        // The popover's own close updates this view: it runs once this update has ended.
        window.defer(cx, |w, cx| {
            if overlays::is_open(SEARCH_PANEL, cx) {
                overlays::close(w, cx);
            }
        });
    }

    /// The box's text asks `peer_search` (this chat's kept history, never the store): hits while it has text.
    pub fn run_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).text().trim().to_string();
        if query.is_empty() {
            self.hits = None;
        } else if let Some(p) = Self::node(cx) {
            self.hits = Some(peers::search(&p, &self.chat_id, &query, 50));
        } else {
            // A staged chat (scenes, tests) has no node: its own lines answer.
            let q = query.to_lowercase();
            self.hits = Some(self.entries.iter().filter(|e| matches!(e, Entry::Message { text, .. } | Entry::Thread { text, .. } if text.to_lowercase().contains(&q))).cloned().collect());
        }
        cx.notify();
    }

    /// The chat owner's display name (for "Connected to <owner>").
    fn host_name(&self) -> &str {
        self.members.iter().find(|m| m.role == "owner").map(|m| m.name.as_str()).unwrap_or("")
    }

    /// Quote a highlight into this chat's box: the passage, quoted, with room to answer it; the box takes the keyboard.
    pub fn quote_here(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |f, cx| f.set_text(&quote_line(words), cx));
        let focus = self.field.read(cx).text_focus(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Sends what the box holds, as its send circle does.
    pub fn send(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |c, cx| c.send(cx));
    }

    /// The box's send: mentions resolve to member ids; a refusal is a toast. Words that did not go stay in the box.
    pub fn send_text(&mut self, text: String, cx: &mut Context<Self>) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let Some(p) = Self::node(cx) else {
            self.field.update(cx, |f, cx| f.set_text(&text, cx));
            return;
        };
        let lower = text.to_lowercase();
        let mentions: Vec<String> = self
            .members
            .iter()
            .filter(|m| {
                let name = m.name.to_lowercase();
                (!name.is_empty() && lower.contains(&format!("@{name}"))) || lower.contains(&format!("@{}", m.id.to_lowercase()))
            })
            .map(|m| m.id.clone())
            .collect();
        let kind = (!self.thread_with.is_empty()).then(|| json!({ "type": "thread", "with": self.thread_with }));
        match peers::send_seq(&p, &self.chat_id, &text, mentions, kind) {
            Ok(v) => {
                // A member send answers {"seq"} — the seq this host's receipts name. The send waits until a
                // stored/delivered receipt ends it or a held/declined/refused one marks its line; the host's own
                // sends land at once ({"host_seq"}) and never wait.
                if let Some(seq) = v["seq"].as_u64() {
                    self.pending.push(Pending { seq, text: text.clone(), state: "sending", to: String::new() });
                }
                self.refresh(cx);
                cx.notify();
            }
            Err(e) => {
                self.field.update(cx, |f, cx| f.set_text(&text, cx));
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error(nova_data::plain_error(&e).0), cx);
                cx.notify();
            }
        }
    }

    /// The composer's "+" (it went straight to the file dialog): a small menu over it, as the coding thread's: Photos and files (the system's picker, pictures and anything else), then Mention someone.
    pub fn open_plus(&mut self, rect: Option<overlays::Rect>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rect) = rect else { return self.attach(cx) };
        let (pick, at) = (cx.entity().downgrade(), self.field.downgrade());
        let entries = vec![
            MenuEntry::Item(MenuItem::new("attach", Lead::Icon("paperclip"), "Photos and files").on_select(move |_, cx| {
                pick.update(cx, |v, cx| v.attach(cx)).ok();
            })),
            MenuEntry::Item(MenuItem::new("mention", Lead::Icon("at"), "Mention someone").on_select(move |window, cx| {
                at.update(cx, |c, cx| c.start_mention(window, cx)).ok();
            })),
        ];
        let focus = self.field.read(cx).text_focus(cx);
        overlays::open_menu(ADD_MENU, rect, Placement::new(Side::Top, Align::Start).gap(5.5).shift(9.5), 240., entries, None, Some(focus), window, cx);
    }

    /// Photos and files: the native file dialog; each picked file shares into the chat (`share`).
    pub fn attach(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                this.update(cx, |v: &mut PeerView, cx| {
                    for p in paths {
                        v.share(&p, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// A picked file into the chat (`peer_share`, ticket 280): the artifact row lands when the signed log
    /// commits it; a refusal is a toast.
    pub fn share(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let Some(p) = Self::node(cx) else { return };
        match peers::share(&p, &self.chat_id, path) {
            Ok(_) => {
                self.refresh(cx);
                cx.notify();
            }
            Err(e) => crate::pages::home::backend::fail(e, cx),
        }
    }

    /// `emoji` on (or back off, when this person's pill already has it) the message at `ix` (`peer_react`, ticket
    /// 214). The pill moves at once (`pending_reacts`); the chat's signed log, once it commits the frame, is the truth.
    pub fn react(&mut self, ix: usize, emoji: &str, cx: &mut Context<Self>) {
        self.reacting = None;
        let shown: &[Entry] = &self.entries;
        let Some(target) = shown.get(ix).map(Entry::host_seq).filter(|s| *s > 0) else { return };
        let me_id = self.members.iter().find(|m| m.me).map(|m| m.id.clone()).unwrap_or_default();
        let on = !pills_for(&self.react_log(), target, &me_id, &self.members).iter().any(|r| r.emoji.as_ref() == emoji && r.mine);
        let Some(p) = Self::node(cx) else { return };
        match peers::react(&p, &self.chat_id, target as u64, emoji, on) {
            Ok(()) => {
                self.pending_reacts.retain(|(t, e, ..)| !(*t == target && e == emoji));
                self.pending_reacts.push((target, emoji.to_string(), on, std::time::Instant::now()));
                if on {
                    self.recent_reactions.retain(|e| e.as_ref() != emoji);
                    self.recent_reactions.insert(0, emoji.to_string().into());
                    self.recent_reactions.truncate(super::reactions::RECENT);
                }
            }
            Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error(nova_data::plain_error(&e).0), cx),
        }
        cx.notify();
    }

    /// The chat's log with this person's reactions still on their way laid after it, as the pills read it.
    pub fn react_log(&self) -> std::borrow::Cow<'_, [Entry]> {
        if self.pending_reacts.is_empty() {
            return std::borrow::Cow::Borrowed(&self.entries);
        }
        let me = self.members.iter().find(|m| m.me).map(|m| m.id.clone()).unwrap_or_default();
        let mut log = self.entries.clone();
        log.extend(self.pending_reacts.iter().map(|(target, emoji, on, _)| Entry::Reaction { host_seq: 0, from: me.clone(), target: *target, emoji: emoji.clone(), on: *on }));
        std::borrow::Cow::Owned(log)
    }

    /// Drops a sent reaction once the log says the same (its last word from this person on that emoji agrees), or
    /// after [`PENDING_REACT`] with no word (the host refused or is away: the log's state shows again).
    fn settle_reacts(&mut self) {
        let me = self.members.iter().find(|m| m.me).map(|m| m.id.as_str()).unwrap_or_default();
        let entries = &self.entries;
        self.pending_reacts.retain(|(target, emoji, on, at)| {
            let logged = entries.iter().rev().find_map(|e| match e {
                Entry::Reaction { target: t, from, emoji: em, on, .. } if t == target && from == me && em == emoji => Some(*on),
                _ => None,
            });
            logged != Some(*on) && at.elapsed() < PENDING_REACT
        });
    }

    /// A file chip's click (`peer_fetch`): opens the saved file with the system's app, or marks the chip fetching
    /// until `peer://blob_ready`/`peer://blob_failed` answers.
    pub fn open_file(&mut self, hash: &str, cx: &mut Context<Self>) {
        let Some(p) = Self::node(cx) else { return };
        match peers::fetch(&p, &self.chat_id, hash) {
            Ok(v) if v["path"].is_string() => {
                self.fetching.remove(hash);
                let path = std::path::PathBuf::from(v["path"].as_str().unwrap_or_default());
                self.files_at.insert(hash.to_string(), path.clone());
                if path.exists() {
                    // The test platform has no system opener (`unimplemented!`): a test asserts the fetch's own
                    // state and the file on disk, never the open (as `choose_folder`'s prompt is never driven).
                    #[cfg(not(test))]
                    cx.open_with_system(&path);
                }
            }
            Ok(_) => {
                self.fetching.insert(hash.to_string());
            }
            Err(e) => {
                self.fetching.remove(hash);
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error(nova_data::plain_error(&e).0), cx);
            }
        }
        cx.notify();
    }

    /// A held prompt's answer: run it on this plan or decline it.
    pub fn answer_held(&mut self, held: u64, run: bool, cx: &mut Context<Self>) {
        let Some(p) = Self::node(cx) else { return };
        match peers::answer_held(&p, &self.chat_id, held, run) {
            Ok(()) => self.refresh(cx),
            Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error(nova_data::plain_error(&e).0), cx),
        }
        cx.notify();
    }

    /// A roster person's click: they join or leave the side thread the composer writes to (the plan's popup thread;
    /// at most 7 people besides the author, never this machine's own person or an agent).
    pub fn toggle_thread(&mut self, member: String, cx: &mut Context<Self>) {
        if let Some(i) = self.thread_with.iter().position(|m| *m == member) {
            self.thread_with.remove(i);
        } else if self.thread_with.len() < 7 && !self.members.iter().any(|m| m.id == member && m.me) {
            self.thread_with.push(member);
        }
        cx.notify();
    }

    /// A side-thread line's click: the composer answers the thread's people (its author and everyone it was with),
    /// never this machine's own person or an agent — the dm reply path, scoped to the thread it answers.
    pub fn reply_thread(&mut self, from: &str, with: &[String], cx: &mut Context<Self>) {
        self.thread_with.clear();
        for id in std::iter::once(from).chain(with.iter().map(String::as_str)) {
            if self.thread_with.len() == 7 || self.thread_with.iter().any(|w| w == id) {
                continue;
            }
            if self.members.iter().any(|m| m.id == id && m.kind == "person" && !m.me) {
                self.thread_with.push(id.to_string());
            }
        }
        cx.notify();
    }

    /// A note on a waiting approval's thread (`peer_approval_note`): talk only, it never answers the approval — the
    /// decider's own click on their machine's run card does.
    pub fn send_note(&mut self, run: &str, id: &str, cx: &mut Context<Self>) {
        let Some(field) = self.note_fields.get(id) else { return };
        let text = field.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        let Some(p) = Self::node(cx) else { return };
        match peers::approval_note(&p, &self.chat_id, run, id, &text) {
            Ok(()) => {
                if let Some(f) = self.note_fields.get(id) {
                    f.update(cx, |f, cx| f.set_text("", cx));
                }
                self.refresh(cx);
            }
            Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error(nova_data::plain_error(&e).0), cx),
        }
        cx.notify();
    }

    /// The decider's click on a waiting approval of a run on this machine (`respond_approval`, like any run here):
    /// Allow or Deny. Never shown for another machine's run — nothing here answers for it.
    pub fn answer_approval(&mut self, id: &str, decision: Decision, cx: &mut Context<Self>) {
        if let Some(api) = nova_data::api(cx) {
            api.respond_approval(id.to_string(), decision);
        }
        cx.notify();
    }

    /// Reply in thread on line `ix`: the composer answers its author and everyone its thread was with; a line of this
    /// machine's person or an agent goes to the chat's other people. The box takes the focus.
    pub fn reply_in_thread(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let shown: &[Entry] = &self.entries;
        let (from, with) = match shown.get(ix) {
            Some(Entry::Message { from, .. }) => (from.clone(), vec![]),
            Some(Entry::Thread { from, with, .. }) => (from.clone(), with.clone()),
            _ => return,
        };
        self.reply_thread(&from, &with, cx);
        if self.thread_with.is_empty() {
            self.thread_with = self.members.iter().filter(|m| m.kind == "person" && !m.me).take(7).map(|m| m.id.clone()).collect();
        }
        let f = self.field.read(cx).area.read(cx).focus_handle_ref().clone();
        window.focus(&f, cx);
        cx.notify();
    }

    /// Leave the side thread: the composer writes to the whole chat again.
    pub fn exit_thread(&mut self, cx: &mut Context<Self>) {
        self.thread_with.clear();
        cx.notify();
    }

    /// The roster menu of one person on the owner's machine: the roster op the wire takes. No mode: every tool call of
    /// their runs asks the owner whatever the roster keeps.
    pub fn member_entries(&self, m: &Member, v: &Entity<PeerView>) -> Vec<MenuEntry> {
        let mut entries = Vec::new();
        // The owner is permanent; this machine's own person never removes themselves here.
        if !m.me && m.role != "owner" {
            let (v, mid, name) = (v.clone(), m.id.clone(), m.name.clone());
            entries.push(MenuEntry::Item(MenuItem::new("remove", Lead::Icon("trash"), format!("Remove {name}")).on_select(move |_, cx| v.update(cx, |v, cx| v.remove_member(&mid, cx)))));
        }
        entries
    }

    /// The owner's roster op on a person (`peer_member_op` `remove`): every machine's roster answers.
    pub fn remove_member(&mut self, member: &str, cx: &mut Context<Self>) {
        let Some(p) = Self::node(cx) else { return };
        match peers::remove_member(&p, &self.chat_id, member) {
            Ok(()) => self.refresh(cx),
            Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error(nova_data::plain_error(&e).0), cx),
        }
        cx.notify();
    }

    /// The person's mode mark's menu anchor (its probe lives under the mark).
    pub(super) fn anchor_for(&mut self, member: &str) -> AnchorSlot {
        self.menu_anchors.entry(member.to_string()).or_default().clone()
    }

    /// The folder prompt's answer: ask the OS for a folder, keep it for the chat.
    pub fn choose_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Choose".into()) });
        let chat = self.chat_id.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(folder) = paths.first().map(|p| p.display().to_string()) else { return };
            let _ = this.update(cx, |v, cx| {
                let Some(p) = Self::node(cx) else { return };
                match peers::set_folder(&p, &chat, &folder) {
                    Ok(()) => v.refresh(cx),
                    Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error(nova_data::plain_error(&e).0), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Who `from` reads as (a member id to its name).
    /// One agent run as a line in the chat: its logo in the gutter, a header (name, model, owner chip, state, who
    /// called it), its work folded on the Assistant's track and, while it runs, the words it streams.
    fn run_card(&self, i: usize, apart: bool, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = cx.theme().clone();
        let (rid, r) = (&self.runs[i].0, &self.runs[i].1);
            let member = self.members.iter().find(|m| m.kind == "agent" && (m.id == r.agent || m.agent == r.agent || m.name == r.agent));
            let (name, agent) = (agent_name(&self.members, &r.agent), member.map_or_else(|| r.agent.clone(), |m| m.agent.clone()));
            // The run reads as a line in the thread like a person's post (the
            // shared-channel look): provider logo in the avatar gutter, name with its model and the
            // owner chip, the caller's line and the run's steps as its body — no card around it.
            let logo = nova_kit::logos::logo(&agent, 18., &t)
                .map(|l| div().flex_none().size(u(18.)).child(l).into_any_element())
                .unwrap_or_else(|| crate::chat::items::mark_on(crate::real::agent_mark(&agent), 18., t.bg, &t));
            let owner_chip = member
                .filter(|m| m.owner_chip)
                .map(|m| {
                    let owner = m.owner_name.clone();
                    div()
                        .id(gpui::ElementId::Name(format!("peer-run-owner-{i}").into()))
                        .debug_selector(move || format!("peer-run-owner-{i}"))
                        .tooltip(nova_kit::overlays::Tooltip::text(format!("owned by {owner}")))
                        .child(nova_kit::marks::paint::person_disc(crate::chat::add::initials(&m.owner_name), crate::people::fill(self.members.iter().find(|o| o.id == m.owner).map_or(m.owner_name.as_str(), crate::people::member_key)), 14., format!("peer-run-owner-mark-{i}")))
                });
            let called = called_by(rid, member, &self.members);
            let state = run_state(r);
            // The run's last calls fold into one quiet line (r5: the stacked captions packed too
            // tight to read as a message).
            // The run's calls fold under one working line, the Assistant's own track; its words stand below it.
            let steps: Vec<super::data::Step> = r.steps.iter().map(|line| super::data::Step { glyph: step_glyph(line), text: line.clone().into(), meta: None, running: false, failed: false, opens: None, call: None }).collect();
            let work = (!steps.is_empty()).then(|| {
                let track = self.track.track(cx.weak_entity());
                super::items::work_row(i, &run_duration(r).into(), &steps, !self.track.runs.contains(&i), false, !r.terminal, &track, window, cx)
            });
                div()
                    .when(apart, |d| d.mt(u(super::items::TURN_GAP)))
                    .debug_selector(move || format!("peer-run-{i}"))
                    .w_full()
                    .flex()
                    .gap(u(10.))
                    .child(div().w(u(24.)).flex().justify_center().child(logo))
                    .child(
                        div()
                            .flex_1()
                            // The column takes the card's width, never its contents': at the smallest window with
                            // Large text the work row and the header otherwise push it past the card's edge.
                            .min_w_0()
                            .flex()
                            .flex_col()
                            // The rows were cramped; the name, its lines and the body breathe.
                            .gap(u(sp_2))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(u(6.))
                                    .child(label(name, Role::NAME, t.text1))
                                    .children((!r.model.is_empty()).then(|| {
                                        label(r.model.clone(), Role::META, t.text3)
                                            .debug_selector(move || format!("peer-run-model-{i}"))
                                            .into_any_element()
                                    }))
                                    .children(owner_chip)
                                    .child(label(state, Role::META, t.text3))
                                    // Who called it is a quiet word on the header, not a line between it and the work.
                                    .children(called.map(|who| {
                                        label(format!("called by {who}"), Role::META, t.text3)
                                            .debug_selector(move || format!("peer-run-called-{i}"))
                                            .into_any_element()
                                    })),
                            )
                            .children(work)
                            // A reply that is only a reaction marker lands as a pill on the line it answered (the same
                            // path as a DM's), never as the marker's raw text on the row.
                            .when(!r.terminal && !r.text.is_empty() && nova_data::sequence_core::groupchat::reaction_of(&r.text).is_none(), |d| d.child(label(r.text.clone(), Role::BODY, t.text1).debug_selector(move || format!("peer-run-text-{i}"))))
                            .children(r.errors.iter().map(|e| label(e.clone(), Role::META, t.bad_text)))
                            .when(!r.reason.is_empty() && r.outcome != "finished", |d| d.child(label(r.reason.clone(), Role::META, t.text3))),
                    )
            .into_any_element()
    }

    fn name_of(&self, from: &str) -> SharedString {
        self.members
            .iter()
            .find(|m| m.id == from)
            .map(|m| member_name(m).into())
            .unwrap_or_else(|| from.into())
    }

    /// Contacts: how many are in the chat and Add people, then each person, newest call first, with the agents they
    /// own hanging under them on an arrow, as a channel's side threads hang off its post (the names read wrong:
    /// agents read as their provider ids between the
    /// people, and every row carried "Called claude" or "Called by Bo" under it). One line a row: an agent says on its
    /// right who asked it, this machine's person says You.
    fn contacts_body(&mut self, t: &nova_kit::Theme, cx: &mut Context<Self>) -> Div {
        let rows = contact_rows(&self.members, &self.runs);
        let title = format!("{} in the chat", self.members.len());
        // A people chat's bar has no search glyph (one bar for every DM and group): its search opens from here.
        let search = bubbles_in(&self.chat_id).then(|| {
            let v = cx.entity();
            div().debug_selector(|| "peer-search-open".into()).child(Button::icon_only("peer-search-open", "search").on_click(move |_, w, cx| {
                overlays::close(w, cx);
                v.update(cx, |v, cx| v.open_search(w, cx));
            }))
        });
        let tools = div().flex().items_center().gap(u(sp_2)).children(search).child(self.add_button(cx));
        let head = div().flex().items_center().justify_between().gap(u(12.)).child(label(title, Role::SECTION, t.text1).debug_selector(|| "peer-contacts-title".into())).child(tools);
        let mut col = div()
            .debug_selector(|| "peer-contacts".into())
            .flex()
            .flex_col()
            .gap(u(12.))
            .w_full()
            .max_w(u(CHAT_COLUMN))
            .pt(u(sp_4))
            .child(head);
        for (i, (row, nested)) in contact_order(&rows, &self.members).into_iter().enumerate() {
            let member = self.members.iter().find(|m| m.id == row.id);
            let said = match member {
                Some(m) if m.kind == "agent" => (!row.called_by.is_empty()).then(|| format!("Asked by {}", row.called_by.join(", "))),
                Some(m) if m.me => Some("You".to_string()),
                _ => None,
            };
            let (id, meta_id) = (row.id.clone(), row.id.clone());
            let arrow = nested.then(|| super::items::elbow(format!("peer-contact-line-{}", row.id), CONTACT_GUTTER, 24., t));
            let member_row = member.cloned();
            let mode = member_row.as_ref().and_then(|m| self.mode_mark(i, m, t, cx));
            let member = self.members.iter().find(|m| m.id == row.id);
            col = col.child(
                div()
                    .id(gpui::ElementId::Name(format!("peer-contact-{id}").into()))
                    .debug_selector(move || format!("peer-contact-{id}"))
                    .flex()
                    .items_center()
                    .gap(u(10.))
                    .children(arrow)
                    .child(self.face(member, &row.name, i, t))
                    .child(label(row.name.clone(), Role::ROW, t.text1).flex_1().min_w_0().text_ellipsis())
                    .children(said.map(|w| label(w, Role::META, t.text3).flex_none().debug_selector(move || format!("peer-contact-meta-{meta_id}"))))
                    .children(mode),
            );
        }
        col.children(self.invited_rows(t, cx))
    }

    /// The search popover's inside: the field, then the hits (sender and words on one line), "No messages found" when
    /// the words match nothing.
    fn search_body(&mut self, t: &nova_kit::Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let field = div()
            .h(u(PEER_SEARCH_BAR_H))
            .px(u(sp_4))
            .flex()
            .items_center()
            .gap(u(8.))
            .rounded(u(nova_kit::units::radius::INPUT))
            .border(nova_kit::units::hair(0.5))
            .border_color(t.border_input)
            .child(nova_kit::icons::icon("search", 12., t.text3))
            .child(div().flex_1().min_w_0().child(self.search.clone()));
        let mut col = div().flex().flex_col().gap(u(sp_1)).child(field);
        let Some(hits) = self.hits.clone() else { return col };
        let lines: Vec<(i64, String, String)> = hits
            .iter()
            .filter_map(|e| match e {
                Entry::Message { host_seq, from, text, .. } | Entry::Thread { host_seq, from, text, .. } => Some((*host_seq, self.name_of(from).to_string(), text.replace('\n', " "))),
                _ => None,
            })
            .take(SEARCH_HITS)
            .collect();
        if lines.is_empty() {
            return col.child(div().px(u(sp_4)).py(u(sp_2)).child(label("No messages found", Role::SECONDARY, t.text3).debug_selector(|| "peer-search-none".into())));
        }
        for (k, (seq, who, text)) in lines.into_iter().enumerate() {
            let id = gpui::ElementId::Name(format!("peer-search-hit-{k}").into());
            let hs = hover_state(id.clone(), window, cx);
            let h = hover_mix(&hs, window, cx);
            let v = cx.entity();
            col = col.child(
                div()
                    .id(id)
                    .debug_selector(move || format!("peer-search-hit-{k}"))
                    .px(u(sp_4))
                    .py(u(sp_2))
                    .rounded(u(nova_kit::units::radius::ROW))
                    .bg(nova_kit::controls::mix(gpui::transparent_black(), t.hover, h))
                    .cursor_pointer()
                    .on_hover(fade_listener(hs))
                    .on_click(move |_, w, cx| v.update(cx, |v, cx| v.jump_to(seq, w, cx)))
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(label(who, Role::META, t.text3))
                    .child(label(text, Role::SECONDARY, t.text1).text_ellipsis().whitespace_nowrap().overflow_hidden()),
            );
        }
        col
    }

    /// One quiet mark after a person's name in the People list: Ask's shield ([`person_icon`]); on the owner's machine it
    /// opens the person's menu.
    fn mode_mark(&mut self, i: usize, m: &Member, t: &nova_kit::Theme, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if m.kind != "person" || m.mode.is_empty() {
            return None;
        }
        let mark = nova_kit::icons::icon(person_icon(), 12., t.text3);
        if self.status.role != "host" {
            return Some(mark.into_any_element());
        }
        let (slot, mm, v2) = (self.anchor_for(&m.id), m.clone(), cx.entity().clone());
        let probe = slot.probe();
        Some(
            div()
                .id(gpui::ElementId::Name(format!("peer-mode-{i}").into()))
                .debug_selector(move || format!("peer-mode-{i}"))
                .relative()
                .flex_none()
                .cursor_pointer()
                .on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    let Some(rect) = slot.rect(cx) else { return };
                    let entries = v2.update(cx, |v, _| v.member_entries(&mm, &v2));
                    overlays::open_menu(format!("peer-member-menu-{}", mm.id), rect, Placement::new(Side::Bottom, Align::End).gap(4.), 200., entries, None, None, w, cx);
                })
                .child(probe)
                .child(mark)
                .into_any_element(),
        )
    }

    /// The chat's name for its header: a link chat whose other computer named itself This computer is the person's
    /// other computer, as its messages are named.
    pub fn shown_title(&self) -> SharedString {
        if self.device_chat() && self.title.as_ref() == "This computer" {
            return "Your other computer".into();
        }
        self.title.clone()
    }

    /// A link chat between this person's own computers (`devices::device_chat_id`).
    fn device_chat(&self) -> bool {
        self.chat_id.starts_with("dev-")
    }

    /// The member's face: a person's initials disc, an agent's mark, the person's other computer's glyph.
    pub(super) fn face(&self, m: Option<&Member>, who: &str, i: usize, t: &nova_kit::Theme) -> Div {
        match m {
            Some(m) if m.kind == "agent" => {
                // The same glyph the run rows carry (audit r6: the mark and the logo read as two different bots).
                let mark = nova_kit::logos::logo(&m.agent, 18., t).map(|l| div().size(u(18.)).child(l).into_any_element())
                    .unwrap_or_else(|| crate::chat::items::mark_on(crate::real::agent_mark(&m.agent), 18., t.bg, t).into_any_element());
                // The 24 px gutter a person's disc fills, so an agent's line starts where a person's does.
                div().debug_selector(move || format!("peer-face-agent-{i}")).flex_none().w(u(24.)).flex().justify_center().child(mark)
            }
            // In a link chat the other side is the person's own computer, never a person's initials.
            Some(m) if m.kind == "person" && !m.me && self.device_chat() => {
                div().debug_selector(move || format!("peer-face-device-{i}")).flex_none().w(u(24.)).flex().justify_center().child(nova_kit::icons::icon("laptop", 16., t.text2))
            }
            _ => nova_kit::marks::paint::person_disc(crate::chat::add::initials(who), crate::people::fill(m.map_or(who, crate::people::member_key)), 24., SharedString::from(format!("peer-who-{i}"))),
        }
    }
}

impl PeerView {
    /// A shared file, the receive affordance: the kit's attachment card (its kind's glyph, its name, its kind and size,
    /// "Fetching" while its blob crosses the wire; an image once fetched shows as its thumbnail); a press opens it.
    #[allow(clippy::too_many_arguments)]
    fn file_chip(&self, i: usize, name: &str, size: i64, hash: &str, grid: bool, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (glyph, word) = super::products::kind_of(name).unwrap_or(("file", "File"));
        let meta = if self.fetching.contains(hash) { "Fetching".into() } else { nova_kit::controls::attachment::meta(word, u64::try_from(size).ok()) };
        let a = nova_kit::controls::Attachment { glyph, name: name.to_string().into(), meta, thumb: self.file_thumb(name, hash, nova_kit::frame_cache::Drawer::new(window, cx)), grid };
        let fill = super::items::dm_ink(cx.theme()).pilot;
        let (v, fhash) = (cx.entity().clone(), hash.to_string());
        nova_kit::controls::attachment(format!("peer-file-chip-{i}"), &a, fill, window, cx)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                v.update(cx, |v, cx| v.open_file(&fhash, cx))
            })
            .into_any_element()
    }

    /// A shared image's picture once its blob is on this machine.
    fn file_thumb(&self, name: &str, hash: &str, by: nova_kit::frame_cache::Drawer) -> Option<std::sync::Arc<gpui::RenderImage>> {
        (super::products::kind_of(name).map(|k| k.1) == Some("Image")).then(|| self.files_at.get(hash)).flatten().and_then(|p| super::shots::file_thumb(p, by))
    }

    /// The files under message `i` (entries `ks`): the kit's arrangement, images on their own row over the cards.
    fn files_under(&self, i: usize, ks: &[usize], shown: &[Entry], window: &mut Window, cx: &mut Context<Self>) -> Div {
        let arts: Vec<(usize, &str, i64, &str)> = ks.iter().filter_map(|&k| match &shown[k] {
            Entry::Artifact { name, size, hash, .. } => Some((k, name.as_str(), *size, hash.as_str())),
            _ => None,
        }).collect();
        let by = nova_kit::frame_cache::Drawer::new(window, cx);
        let grid = arts.iter().filter(|a| self.file_thumb(a.1, a.3, by).is_some()).count() > 1;
        let items = arts.into_iter().map(|(k, name, size, hash)| (self.file_thumb(name, hash, by).is_some(), self.file_chip(k, name, size, hash, grid, window, cx))).collect();
        nova_kit::controls::attachment::arrange(format!("peer-files-{i}"), items).debug_selector(move || format!("peer-files-{i}")).mt(u(sp_2))
    }
    /// An overlay opens: an open reaction picker closes first, fading out on the menus' close curve.
    fn overlay_opened(&mut self, cx: &mut Context<Self>) {
        let Some(ix) = self.reacting.take() else { return };
        let mut pose = nova_kit::motion::present::Appear::shown(nova_kit::motion::present::POP);
        pose.hide(cx.reduce_motion());
        self.picker_out = Some((ix, pose));
        cx.notify();
    }
}

impl super::reactions::Reacts for PeerView {
    fn react(&mut self, ix: usize, emoji: &str, cx: &mut Context<Self>) {
        PeerView::react(self, ix, emoji, cx)
    }
    fn reacting(&self) -> Option<usize> {
        self.reacting
    }
    fn set_reacting(&mut self, ix: Option<usize>, cx: &mut Context<Self>) {
        self.reacting = ix;
        cx.notify();
    }
    /// A group's every line starts a side thread (there was no way to start one from a line); a person's DM is already
    /// one conversation.
    fn threads(&self) -> bool {
        self.one_other().is_none()
    }
    fn reply_in_thread(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        PeerView::reply_in_thread(self, ix, window, cx)
    }
}

impl Render for PeerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.picker_out {
            Some((_, p)) if p.gone() || nova_kit::motion::resting() => self.picker_out = None,
            Some((_, p)) => p.tick(window),
            None => {}
        }
        let t = cx.theme().clone();
        // A picked hit: once its line has been drawn, the history scrolls it to the top of the view.
        if self.jump.is_some() {
            match self.jump_slot.pixels() {
                Some(row) => {
                    let (view, off, max) = (self.scroll.bounds(), self.scroll.offset(), self.scroll.max_offset());
                    let y = (off.y - (row.top() - view.top()) + u(sp_6)).min(gpui::px(0.)).max(-max.y);
                    self.scroll.set_offset(gpui::point(off.x, y));
                    self.jump = None;
                    self.jump_wait.reset();
                }
                // A line never laid out (filtered away, 0 high) drops the jump after a few frames.
                None => {
                    if !self.jump_wait.retry(window) {
                        self.jump = None;
                        self.jump_wait.reset();
                    }
                }
            }
        }
        let link = link_label(&self.status.role, &self.status.link, self.host_name(), &self.status.ended);
        let ended = !self.status.ended.is_empty() && !self.moved_away();

        let mut list = div()
            .flex()
            .flex_col()
            // A people chat spaces its own lines (8 in a run, 24 between turns); a shared thread's rows breathe at 18.
            .gap(u(if bubbles_in(&self.chat_id) { 0. } else { 18. }))
            .w_full()
            .max_w(u(CHAT_COLUMN))
            // A press in the lines makes this chat the one a quote of the selection goes to.
            .capture_any_mouse_down({
                let me = cx.entity().downgrade();
                move |_, _, cx| nova_kit::selectable::own(quote_owner(me.clone()), cx)
            });
        let shown: &[Entry] = &self.entries;
        let react_log = self.react_log();
        // Reply in thread on a group's lines; a person's DM is one conversation.
        let replies = if self.one_other().is_none() { super::reactions::Replies::Thread } else { super::reactions::Replies::Off };
        if shown.is_empty() {
            list = list.child(label("Nothing in the chat yet.", Role::SECONDARY, t.text3).debug_selector(|| "peer-empty".into()));
        }
        // A send the host has answered with held/declined/refused marks this machine's own line (the send's
        // entry — held and declined prompts are stored in the chat's log, so their mark rides their line).
        // Sends still flying, or refused ones that store nothing, get a row of their own after the list.
        let me_id = self.members.iter().find(|m| m.me).map(|m| m.id.as_str()).unwrap_or_default();
        let mut entry_marks: HashMap<usize, &'static str> = HashMap::new();
        let mut claimed: HashSet<usize> = HashSet::new();
        for (i, e) in shown.iter().enumerate() {
            let (from, text) = match e {
                Entry::Message { from, text, .. } | Entry::Thread { from, text, .. } => (from.as_str(), text.as_str()),
                _ => continue,
            };
            if from != me_id {
                continue;
            }
            if let Some(pi) = self.pending.iter().enumerate().find(|(pi, p)| !claimed.contains(pi) && p.text == text).map(|(pi, _)| pi) {
                claimed.insert(pi);
                if matches!(self.pending[pi].state, "held" | "declined" | "refused") {
                    entry_marks.insert(i, self.pending[pi].state);
                }
            }
        }
        // A chat of people (not a shared thread's) reads like Instagram and X DMs: bubbles, runs, one face per run.
        let bubbles = bubbles_in(&self.chat_id);
        let group = self.members.iter().filter(|m| m.kind == "person").count() > 2;
        // File drops always sit under their message: a file
        // sent right after its sender's message (past their other files) sits under that message, not on a row of its own.
        let mut under: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut attached: std::collections::HashSet<usize> = std::collections::HashSet::new();
        let mut last: Option<(usize, &str)> = None;
        for (k, e) in shown.iter().enumerate() {
            match e {
                Entry::Reaction { .. } => {}
                Entry::Message { from, .. } => last = Some((k, from.as_str())),
                Entry::Artifact { from, .. } if last.is_some_and(|(_, f)| f == from.as_str()) => {
                    under.entry(last.unwrap().0).or_default().push(k);
                    attached.insert(k);
                }
                _ => last = None,
            }
        }
        // The lines in order (reactions and the files under a message are not lines), each with who said it when it is
        // a message.
        let lines: Vec<(usize, Option<&str>)> = shown
            .iter()
            .enumerate()
            .filter(|(k, e)| !matches!(e, Entry::Reaction { .. }) && !attached.contains(k))
            .map(|(k, e)| (k, if let Entry::Message { from, .. } = e { Some(from.as_str()) } else { None }))
            .collect();
        // Who said the line `step` lines from entry `i` (-1 the one before, 1 the one after).
        let near = |i: usize, step: isize| -> Option<&str> {
            let at = lines.iter().position(|(k, _)| *k == i)? as isize + step;
            lines.get(usize::try_from(at).ok()?)?.1
        };
        let last_line = lines.last().map(|(k, _)| *k);
        let answers = run_answers(&self.runs, &self.entries, &self.members);
        let mut first = true;
        for (i, e) in shown.iter().enumerate() {
            if matches!(e, Entry::Reaction { .. }) || attached.contains(&i) {
                continue;
            }
            let files = under.get(&i).map(|ks| self.files_under(i, ks, shown, window, cx));
            // The reaction affordances each line gets: pills under the text, the hover add button at its top
            // right (the kit's fade in), the picker under it while open.
            let rts = pills_for(&react_log, e.host_seq(), me_id, &self.members);
            let leaving = self.picker_out.filter(|(k, _)| *k == i && self.reacting != Some(i)).map(|(_, p)| p.alpha());
            let picker = (self.reacting == Some(i) || leaving.is_some()).then(|| (self.recent_reactions.clone(), leaving.unwrap_or(1.0)));
            let row = match e {
                Entry::Message { from, text, at, .. } if bubbles => {
                    let said = Said { mine: from == me_id, head: near(i, -1) != Some(from.as_str()) && !answers.contains_key(&i), tail: near(i, 1) != Some(from.as_str()), last: last_line == Some(i) };
                    let who = self.name_of(from);
                    let member = self.members.iter().find(|m| m.id == *from);
                    let rid = gpui::ElementId::Name(format!("peer-msg-row-{i}").into());
                    let hs = hover_state(rid.clone(), window, cx);
                    let h = hover_mix(&hs, window, cx);
                    let add = super::reactions::affordance(i, h, said.mine, replies, true, picker.as_ref().map(|(p, a)| (p.as_slice(), *a)), &cx.entity(), window, cx);
                    let ink = super::items::dm_ink(&t);
                    let words = self.words(i, text, Role::MESSAGE, &t);
                    let bubble = bubble(said.mine, said.head)
                        .debug_selector(move || format!("peer-bubble-{i}"))
                        .bg(if said.mine { ink.mine } else { ink.pilot })
                        .child(words);
                    // The column may shrink under the bubble's 440, so a long line wraps in a narrow window.
                    let mut col = div().flex().flex_col().flex_initial().min_w_0().when(said.mine, |d| d.items_end());
                    if (group || self.device_chat()) && said.head && !said.mine {
                        col = col.child(label(who.clone(), Role::META, t.text3).ml(u(16.)).mb(u(sp_2)).debug_selector(move || format!("peer-name-{i}")));
                    }
                    col = col.child(bubble);
                    // The face sits beside its run's last bubble; the files, reactions and Sent
                    // under it hang from the bubble's edge, past the face's column, so they never pull the face down.
                    let face = (!said.mine).then(|| div().flex_none().w(u(PEER_FACE)).when(said.tail, |d| d.debug_selector(move || format!("peer-run-face-{i}")).child(self.face(member, &who, i, &t))));
                    // Its time beside the bubble on hover, on the side away from the sender (Instagram and X DMs).
                    let time = (h > 0.0).then(|| sent_label(*at)).flatten().map(|w| label(w, Role::META, t.text3.opacity(h)).self_center().debug_selector(move || format!("peer-time-{i}")));
                    let (before, after) = if said.mine { (time, None) } else { (None, time) };
                    let line = div().w_full().min_w_0().flex().items_end().gap(u(PEER_FACE_GAP)).when(said.mine, |d| d.justify_end()).children(face).children(before).child(col).children(after);
                    let under = |d: Div| if said.mine { d } else { d.pl(u(PEER_FACE + PEER_FACE_GAP)) };
                    let mut block = div().flex().flex_col().when(said.mine, |d| d.items_end()).child(line);
                    block = block.children(files.map(|f| under(f.when(said.mine, |d| d.items_end()))));
                    if !rts.is_empty() {
                        block = block.child(under(div().child(super::reactions::pills(i, &rts, None, &cx.entity(), window, cx))));
                    }
                    // One small word under the person's last bubble: what the host made of it, else that it went.
                    if said.mine && said.last {
                        let away = self.away.get(&e.host_seq()).and_then(|l| away_tag(l));
                        let word = entry_marks.get(&i).map(|s| pending_tag(s, "")).or(away).unwrap_or(SENT.into());
                        block = block.child(label(word, Role::META, ink.secondary).pr(u(sp_2)).mt(u(sp_1)).debug_selector(|| "peer-sent".into()));
                    }
                    div()
                        .id(rid)
                        .debug_selector(move || format!("peer-msg-{i}"))
                        .relative()
                        .on_hover(fade_listener(hs))
                        .child(block)
                        .children(add)
                        .into_any_element()
                }
                Entry::Message { from, text, msg, .. } => {
                    let who = self.name_of(from);
                    let member = self.members.iter().find(|m| m.id == *from);
                    let tag = kind_tag(msg);
                    let rid = gpui::ElementId::Name(format!("peer-msg-row-{i}").into());
                    let hs = hover_state(rid.clone(), window, cx);
                    let h = hover_mix(&hs, window, cx);
                    let add = super::reactions::affordance(i, h, false, replies, true, picker.as_ref().map(|(p, a)| (p.as_slice(), *a)), &cx.entity(), window, cx);
                    let mut content = div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        // The rows were cramped; the name, its lines and the body breathe.
                        .gap(u(sp_2))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(u(6.))
                                .child(label(who.clone(), Role::NAME, t.text1))
                                .when(!tag.is_empty(), |d| d.child(label(tag, Role::META, t.text2)))
                                .when_some(entry_marks.get(&i), |d, s| {
                                    d.child(label(pending_tag(s, ""), Role::META, if *s == "held" { t.warn } else { t.bad_text }))
                                }),
                        )
                        .child(self.words(i, text, Role::BODY, &t))
                        .children(files);
                    if !rts.is_empty() {
                        content = content.child(super::reactions::pills(i, &rts, None, &cx.entity(), window, cx));
                    }
                    div()
                        .id(rid)
                        .debug_selector(move || format!("peer-msg-{i}"))
                        .relative()
                        .flex()
                        .gap(u(10.))
                        .on_hover(fade_listener(hs))
                        .child(self.face(member, &who, i, &t))
                        .child(content)
                        .children(add)
                        .into_any_element()
                }
                Entry::Thread { from, with, text, .. } => {
                    let who = self.name_of(from);
                    let others: Vec<String> = with.iter().map(|w| self.name_of(w).to_string()).collect();
                    let (v, fid, fwith) = (cx.entity().clone(), from.clone(), with.clone());
                    let tid = gpui::ElementId::Name(format!("peer-thread-{i}").into());
                    let hs = hover_state(tid.clone(), window, cx);
                    let h = hover_mix(&hs, window, cx);
                    let add = super::reactions::affordance(i, h, false, replies, true, picker.as_ref().map(|(p, a)| (p.as_slice(), *a)), &cx.entity(), window, cx);
                    let mut content = div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        // The rows were cramped; the name, its lines and the body breathe.
                        .gap(u(sp_2))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(u(6.))
                                .child(label(who.clone(), Role::NAME, t.text1))
                                .child(label(format!("thread with {}", others.join(", ")), Role::META, t.text3))
                                .when_some(entry_marks.get(&i), |d, s| {
                                    d.child(label(pending_tag(s, ""), Role::META, if *s == "held" { t.warn } else { t.bad_text }))
                                }),
                        )
                        .child(self.words(i, text, Role::BODY, &t));
                    if !rts.is_empty() {
                        content = content.child(super::reactions::pills(i, &rts, None, &cx.entity(), window, cx));
                    }
                    div()
                        .id(tid)
                        .debug_selector(move || format!("peer-thread-{i}"))
                        .relative()
                        .flex()
                        .gap(u(10.))
                        .on_hover(fade_listener(hs))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            v.update(cx, |v, cx| v.reply_thread(&fid, &fwith, cx))
                        })
                        .child(div().w(u(24.)).flex().justify_center().child(nova_kit::icons::icon("reply", 12., t.text3)))
                        .child(content)
                        .children(add)
                        .into_any_element()
                }
                Entry::Artifact { from, name, size, hash, .. } => {
                    let who = self.name_of(from);
                    let fhash = hash.clone();
                    let v = cx.entity().clone();
                    div()
                        .id(gpui::ElementId::Name(format!("peer-file-{i}").into()))
                        .debug_selector(move || format!("peer-msg-{i}"))
                        .flex()
                        .gap(u(10.))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            v.update(cx, |v, cx| v.open_file(&fhash, cx))
                        })
                        .child(self.face(None, &who, i, &t))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                // The rows were cramped; the name, its lines and the body breathe.
                                .gap(u(sp_2))
                                .child(div().flex().items_center().gap(u(6.)).child(label(who, Role::NAME, t.text1)).child(label("shared a file", Role::META, t.text3)))
                                .child(div().flex().child(self.file_chip(i, name, *size, hash, false, window, cx))),
                        )
                        .into_any_element()
                }
                Entry::Reaction { .. } => continue,
            };
            // A people chat spaces its lines like Instagram and X: 2 inside one sender's run, 24 between turns.
            let row = match bubbles {
                true if first => row,
                true => {
                    let run = matches!(e, Entry::Message { from, .. } if near(i, -1) == Some(from.as_str()));
                    div().mt(u(if run { super::items::RUN_GAP } else { super::items::TURN_GAP })).child(row).into_any_element()
                }
                false => row,
            };
            first = false;
            let row = if self.jump == Some(e.host_seq()) { div().relative().debug_selector(|| "peer-jump".into()).child(row).child(self.jump_slot.probe()).into_any_element() } else { row };
            if let Some(&ri) = answers.get(&i) {
                list = list.child(self.run_card(ri, bubbles, window, cx));
            }
            list = list.child(row);
        }

        // A send with no line to ride — still flying, or refused so nothing of it ever stored — waits as a
        // quiet row in the sender's own voice until the host's receipt answers.
        let me = self.members.iter().find(|m| m.me);
        let me_name = me.map(|m| m.name.clone()).unwrap_or_default();
        for (pi, p) in self.pending.iter().enumerate() {
            if claimed.contains(&pi) {
                continue;
            }
            // Waiting for an away computer, or kept in its mailbox, is no trouble: the quiet ink.
            let tone = match p.state {
                "waiting" | "kept" => t.text3,
                "held" | "sending" => t.warn,
                _ => t.bad_text,
            };
            let apart = bubbles && !std::mem::take(&mut first);
            if bubbles {
                // A people chat's send waits as the person's own bubble, its state the small word under it (Chats #1).
                let ink = super::items::dm_ink(&t);
                let words = nova_kit::typeface::styled(Role::MESSAGE, t.text1).whitespace_normal().child(p.text.clone());
                let col = div()
                    .flex()
                    .flex_col()
                    .flex_initial()
                    .min_w_0()
                    .items_end()
                    .child(bubble(true, true).debug_selector(move || format!("peer-pending-bubble-{pi}")).bg(ink.mine).child(words))
                    .child(label(pending_tag(p.state, &p.to), Role::META, tone).pr(u(sp_2)).mt(u(sp_1)).debug_selector(move || format!("peer-pending-word-{pi}")));
                list = list.child(div().when(apart, |d| d.mt(u(super::items::TURN_GAP))).debug_selector(move || format!("peer-pending-{pi}")).flex().justify_end().child(col));
                continue;
            }
            list = list.child(
                div()
                    .when(apart, |d| d.mt(u(super::items::TURN_GAP)))
                    .debug_selector(move || format!("peer-pending-{pi}"))
                    .flex()
                    .gap(u(10.))
                    .child(self.face(me, &me_name, 10_000 + pi, &t))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            // The rows were cramped; the name, its lines and the body breathe.
                            .gap(u(sp_2))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(u(6.))
                                    .child(label(me_name.clone(), Role::NAME, t.text1))
                                    .child(label(pending_tag(p.state, &p.to), Role::META, tone)),
                            )
                            .child(label(p.text.clone(), Role::BODY, t.text3)),
                    ),
            );
        }

        // Live runs (`peer://stream`): a card per run the chat can see, folded to its state, its last calls and its
        // streamed text; the answer it ends with lands as the agent's own message in the list above.
        for i in (0..self.runs.len()).filter(|i| !answers.values().any(|r| r == i)) {
            let apart = bubbles && !std::mem::take(&mut first);
            list = list.child(self.run_card(i, apart, window, cx));
        }

        // Prompts held for this person's yes (the host's "Run on my plan" cards).
        let mut held_cards = div().flex().flex_col().gap(u(10.)).w_full().max_w(u(CHAT_COLUMN));
        for h in self.held.iter() {
            let agent = agent_name(&self.members, &h.agent);
            let (hid, agent_label) = (h.id, agent.clone());
            // A link guest's prompt says so: it waits because this person does not know them (guest links, Nov 24).
            let guest = self.members.iter().any(|m| m.id == h.from && m.guest);
            held_cards = held_cards.child(
                div()
                    .debug_selector(move || format!("peer-held-{hid}"))
                    .p(u(sp_6))
                    .rounded(u(nova_kit::units::radius::CARD))
                    .border(nova_kit::units::hair(0.5))
                    .border_color(t.border_card)
                    .flex()
                    .flex_col()
                    .gap(u(nova_kit::controls::card::DETAIL_GAP))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(6.))
                            .child(label(format!("{} asked {}", h.from_name, agent_label), Role::SECONDARY, t.text1))
                            .when(guest, |d| d.child(label(GUEST, Role::META, t.text3).debug_selector(move || format!("peer-held-guest-{hid}"))))
                            .children(held_why_label(&h.why).map(|w| label(w, Role::META, t.text3).debug_selector(move || format!("peer-held-why-{hid}")))),
                    )
                    .when(!h.text.is_empty(), |d| d.child(label(h.text.clone(), Role::META, t.text2)))
                    .child(nova_kit::controls::card::decision_row(
                        &format!("peer-held-row-{hid}"),
                        [
                            {
                                let v = cx.entity().clone();
                                Button::decision(gpui::ElementId::Name(format!("peer-held-run-{hid}").into()), "Run on my plan", true).on_click(move |_, _, cx| v.update(cx, |v, cx| v.answer_held(hid, true, cx)))
                            },
                            {
                                let v = cx.entity().clone();
                                Button::decision(gpui::ElementId::Name(format!("peer-held-no-{hid}").into()), "Not now", false).on_click(move |_, _, cx| v.update(cx, |v, cx| v.answer_held(hid, false, cx)))
                            },
                        ],
                    )),
            );
        }

        // Approvals waiting in the chat's runs: the agent, what it asks, its thread of notes, and a note box. On the
        // decider's own machine and run the card decides (Allow / Deny); for everyone else it says who
        // they wait for — a note never answers it.
        let mut approval_cards = div().flex().flex_col().gap(u(10.)).w_full().max_w(u(CHAT_COLUMN));
        for (ai, a) in self.approvals.iter().enumerate() {
            let agent_name = self.name_of(&a.agent);
            let notes = a.notes.clone();
            let (aid, arun) = (a.id.clone(), a.run.clone());
            let field = self.note_fields.get(&a.id).cloned();
            let v = cx.entity().clone();
            let key = format!("{}|{}", a.run, a.id);
            let notice = self.notices.get(&key).cloned();
            let run = self.runs.iter().find(|(r, _)| *r == a.run);
            let ask = run
                .and_then(|(_, r)| r.asks.iter().find(|(i, _)| *i == a.id))
                .map(|(_, l)| l.clone())
                .or_else(|| notice.as_ref().map(|(l, _)| l.clone()))
                .filter(|l| !l.is_empty());
            let (mut decider, mut me) = decider_of(&self.members, &a.run);
            if let Some((_, dk)) = &notice {
                if let Some(m) = self.members.iter().find(|m| m.kind == "person" && m.id == *dk) {
                    decider = if m.me { "you".into() } else { m.name.clone() };
                    me = m.me;
                }
            }
            // Buttons only where the run lives and its person decides; anything else waits, never answers.
            let deciding = me && run.is_some_and(|(_, r)| r.local);
            // Why a yes covers this call only, as every card reads it (docs/CORE-API.md, `approval_terms`).
            let terms = nova_data::api(cx).and_then(|api| api.approval_terms(&aid));
            // A card in a peer chat is asked for by another person's computer: with no terms to read it says so.
            let once = terms.map_or(Some(nova_data::sequence_core::approval::ONCE_REMOTE), |t| t.once);
            approval_cards = approval_cards.child(
                div()
                    .debug_selector(move || format!("peer-approval-{ai}"))
                    .p(u(sp_6))
                    .rounded(u(nova_kit::units::radius::CARD))
                    .border(nova_kit::units::hair(0.5))
                    .border_color(t.border_card)
                    .flex()
                    .flex_col()
                    .gap(u(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(6.))
                            .child(label(format!("{agent_name} asks"), Role::SECONDARY, t.text1))
                            .children(ask.map(|a| label(a, Role::META, t.text3).debug_selector(move || format!("peer-approval-ask-{ai}")))),
                    )
                    .when(deciding, |d| {
                        d.child(nova_kit::controls::card::decision_row(
                            &format!("peer-approval-row-{ai}"),
                            [("Allow", Decision::Allow, true), ("Deny", Decision::Deny, false)].into_iter().enumerate().map(|(bi, (word, decision, primary))| {
                                let v = v.clone();
                                let aid = aid.clone();
                                let b = Button::decision(gpui::ElementId::Name(format!("peer-approval-yes-{ai}-{bi}").into()), word, primary);
                                b.on_click(move |_, _, cx| v.update(cx, |v, cx| v.answer_approval(&aid, decision, cx)))
                            }),
                        ))
                    })
                    .when_some(once.filter(|_| deciding), |d, why| d.child(label(why, Role::META, t.text3).debug_selector(move || format!("peer-approval-once-{ai}:{why}"))))
                    .when(!deciding, |d| d.child(label(format!("Waiting for {decider}"), Role::META, t.text3)))
                    .children(notes.iter().map(|n| div().child(label(format!("{}: {}", n.from_name, n.text), Role::META, t.text2))))
                    .children(field.map(|f| {
                        div()
                            .flex()
                            .items_center()
                            .gap(u(8.))
                            .h(u(PEER_APPROVAL_FIELD_H))
                            .child(div().flex_1().child(f))
                            .child({
                                let v = v.clone();
                                let (r, i) = (arun.clone(), aid.clone());
                                Button::frequent(gpui::ElementId::Name(format!("peer-note-{aid}").into()), "Note", ButtonKind::Quiet).on_click(move |_, _, cx| {
                                    let (r, i) = (r.clone(), i.clone());
                                    v.update(cx, |v, cx| v.send_note(&r, &i, cx))
                                })
                            })
                    })),
            );
        }

        // Grant or policy refusals (`peer://prompt_refused`): one caption line each, kit card style.
        let mut refusal_cards = div().flex().flex_col().gap(u(10.)).w_full().max_w(u(CHAT_COLUMN));
        for (ri, (agent, from)) in self.refusals.iter().enumerate() {
            let line = refusal_caption(&self.members, agent, from);
            refusal_cards = refusal_cards.child(
                div()
                    .debug_selector(move || format!("peer-refusal-{ri}"))
                    .p(u(sp_6))
                    .rounded(u(nova_kit::units::radius::CARD))
                    .border(nova_kit::units::hair(0.5))
                    .border_color(t.border_card)
                    .child(label(line, Role::CAPTION, t.text2)),
            );
        }

        // The chat moved to another of the owner's computers: one caption, the refusal card's style.
        let moved_card = self.moved.clone().map(|line| {
            div()
                .debug_selector(|| "peer-moved".into())
                .w_full()
                .max_w(u(CHAT_COLUMN))
                .p(u(sp_6))
                .rounded(u(nova_kit::units::radius::CARD))
                .border(nova_kit::units::hair(0.5))
                .border_color(t.border_card)
                .child(label(line, Role::CAPTION, t.text2))
        });

        // The side thread the composer writes to, while people are picked.
        let thread_bar = (!self.thread_with.is_empty()).then(|| {
            let names: Vec<String> = self.thread_with.iter().map(|w| self.name_of(w).to_string()).collect();
            let v = cx.entity().clone();
            div()
                .debug_selector(|| "peer-thread-bar".into())
                .w_full()
                .max_w(u(CHAT_COLUMN))
                .h(u(PEER_THREAD_BAR_H))
                .px(u(sp_6))
                .flex()
                .items_center()
                .gap(u(8.))
                .child(label(format!("Thread with {}", names.join(", ")), Role::SECONDARY, t.text2))
                .child(div().flex_1())
                .child(Button::frequent(gpui::ElementId::Name("peer-thread-exit".into()), "Done", ButtonKind::Quiet).on_click(move |_, _, cx| v.update(cx, |v, cx| v.exit_thread(cx))))
        });

        // The kit's one chat box, as on every chat surface.
        let composer = div().debug_selector(|| "peer-composer".into()).w_full().max_w(u(CHAT_COLUMN)).child(self.field.clone());


        // The People view stays, but it no longer replaces the column: People opens in
        // place, a panel hung under its button over the thread, which stays where it was (it replaced the column).
        if contacts_on(&self.chat_id) && !overlays::is_open(PEOPLE_PANEL, cx) {
            let (me, chat) = (cx.entity(), self.chat_id.clone());
            window.defer(cx, move |w, cx| open_people(me, chat, w, cx));
        }
        let mut column = div().flex().flex_col().items_center().gap(u(10.)).min_h_full().child(div().flex_1().w_full().flex().flex_col().items_center().px(u(sp_8)).pt(u(sp_6)).child(list)).children((!self.held.is_empty()).then_some(held_cards)).children((!self.approvals.is_empty()).then_some(approval_cards));
        if ended {
            column = column.child(label(link.clone(), Role::SECONDARY, t.text3).debug_selector(|| "peer-ended".into()));
        }
        if self.status.needs_folder {
            let v = cx.entity().clone();
            column = column.child(
                div()
                    .debug_selector(|| "peer-folder".into())
                    .w_full()
                    .max_w(u(CHAT_COLUMN))
                    .p(u(sp_6))
                    .rounded(u(nova_kit::units::radius::CARD))
                    .border(nova_kit::units::hair(0.5))
                    .border_color(t.border_card)
                    .flex()
                    .items_center()
                    .gap(u(10.))
                    .child(div().flex_1().child(label("This chat's agents need a folder on this machine.", Role::SECONDARY, t.text1)))
                    .child(Button::setting(gpui::ElementId::Name("peer-folder-pick".into()), "Choose folder", ButtonKind::Secondary).on_click(move |_, _, cx| v.update(cx, |v, cx| v.choose_folder(cx)))),
            );
        }
        // The link line: a fixed row under the page header, so the roster and the history never scroll
        // under it. The search toggle sits in the header's right slot like every other thread's (528);
        // the composer pins to the window's bottom outside the scroll (459).
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .when(self.shows_link(), |d| {
                d.child(
                    div()
                        .px(u(sp_8))
                        .pt(u(sp_4))
                        .pb(u(sp_2))
                        .flex()
                        .justify_center()
                        .child(if self.move_waits() {
                            label(move_waiting_line(&self.status.move_waiting), Role::META, t.warn).debug_selector(|| "peer-move-waiting".into())
                        } else {
                            label(link, Role::META, t.text3).debug_selector(|| "peer-link".into())
                        }),
                )
            })
            .child(div().id("peer-scroll").flex_1().min_h(u(0.)).px(u(sp_8)).overflow_y_scroll().track_scroll(&self.scroll).child(column))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(u(10.))
                    .px(u(sp_8))
                    .pt(u(sp_1))
                    .pb(u(sp_8))
                    .children(moved_card)
                    .children((!self.refusals.is_empty()).then_some(refusal_cards))
                    .children(thread_bar)
                    .when(!self.moved_away(), |d| d.child(composer)),
            )
    }
}

/// The call-card scene's chat (p01): Bo's codex answering Jordan's call — provider logo, the model it
/// reported, the owner chip (a member's bot, so `owner_chip`) and "called by Bo" — beside Ana's own
/// claude she called herself, which shows none of them.
pub fn call_card_fixture() -> Staged {
    let person = |id: &'static str, name: &'static str, key: &'static str, role: &'static str, me: bool| Member { id: id.into(), name: name.into(), kind: "person".into(), role: role.into(), key: key.into(), online: true, me, ..Default::default() };
    let agent = |id: &'static str, provider: &'static str, owner: &'static str, owner_name: &'static str, chip: bool| Member {
        id: id.into(), name: id.to_string(), kind: "agent".into(), agent: provider.into(), owner: owner.into(), owner_name: owner_name.into(), owner_chip: chip, online: true, ..Default::default()
    };
    Staged {
        title: "Docs",
        role: "member",
        link: "online",
        members: vec![
            person("ana", "Ana", "aa00aa00aa00aa00", "owner", false),
            person("bo", "Bo", "bb00bb00bb00bb00", "member", false),
            person("jordan", "Jordan Lee", "dd00dd00dd00dd00", "member", true),
            agent("codex", "codex", "bo", "Bo", true),
            agent("claude", "claude", "ana", "Ana", false),
        ],
        entries: vec![
            Entry::Message { host_seq: 4, from: "ana".into(), text: "@Codex look at the parser".into(), msg: "prompt".into(), at: 0 },
            Entry::Message { host_seq: 5, from: "bo".into(), text: "@Claude read the notes too".into(), msg: "prompt".into(), at: 0 },
            // A finished run's answer lands as its own message (audit r5 — a bare "Done" showed no result).
            Entry::Message { host_seq: 6, from: "claude".into(), text: "The notes check out. Two links still point at the old domain.".into(), msg: "text".into(), at: 0 },
        ],
        runs: vec![
            ("aa00aa00-4-codex".into(), RunShow { agent: "codex".into(), model: "GPT-6 Luna High".into(), steps: vec!["Read src/parser.rs".into(), "Ran cargo test".into()], text: "Checking the parser".into(), ..Default::default() }),
            ("bb00bb00-5-claude".into(), RunShow { agent: "claude".into(), terminal: true, outcome: "finished".into(), ..Default::default() }),
        ],
        refusals: vec![],
        ..Default::default()
    }
}

/// Scene `peer-shared-hosted`: a shared chat hosted here where people call agents as a Slack thread reads. A question
/// and its short answer, then a second agent at work on its track, called by someone who does not own it.
pub fn agent_call_fixture() -> Staged {
    let mut s = call_card_fixture();
    s.title = "Upload limit";
    s.role = "host";
    s.entries = vec![
        Entry::Message { host_seq: 4, from: "ana".into(), text: "@Codex why do uploads over 2 MB fail?".into(), msg: "prompt".into(), at: 0 },
        Entry::Message { host_seq: 5, from: "codex".into(), text: "The upload handler reads the body into one 2 MB buffer and drops the rest. Streaming it to disk fixes it; the change is in upload.rs.".into(), msg: "text".into(), at: 0 },
        Entry::Message { host_seq: 6, from: "bo".into(), text: "@Claude does the help page still say 2 MB?".into(), msg: "prompt".into(), at: 0 },
    ];
    s.runs = vec![(
        "bb00bb00-6-claude".into(),
        RunShow { agent: "claude".into(), steps: vec!["Read docs/help/uploads.md".into(), "Searched for 2 MB".into()], text: "Yes, in two places: the limits table and the FAQ.".into(), ..Default::default() },
    )];
    s
}

/// Scene `peer-contacts`: the chat hosted here, with one friend invited and not in yet, and two more who can be.
pub fn contacts_fixture() -> Staged {
    let mut s = call_card_fixture();
    s.role = "host";
    for m in s.members.iter_mut().filter(|m| m.kind == "person") {
        m.role = if m.me { "owner".into() } else { "member".into() };
    }
    let person = |key: &str, name: &str, online: bool| peers::Person { key: key.into(), name: name.into(), online, status: String::new(), fingerprint: String::new() };
    s.invited = vec![peers::Invited { name: "Sam Ortiz".into(), key: "5a00".repeat(16), at: nova_data::now_ms() - 2 * 60_000 }];
    s.people = peers::People { friends: vec![person("aa00aa00aa00aa00", "Ana", true), person(&"5a00".repeat(16), "Sam Ortiz", false), person(&"ee00".repeat(16), "Priya Shah", true)], teammates: vec![person(&"ff00".repeat(16), "Noor Haddad", false)] };
    s
}

/// The word on a link guest's held prompt (BRAND: Guest, meta in third text; a word only, never a pill, colour or icon).
pub const GUEST: &str = "Guest";

/// The sample chats' first line: Nov 23 2026, 09:30 UTC.
const SAMPLE_AT: i64 = 1_795_426_200_000;

/// A held prompt's reason as shown on its card: `awaiting_owner` restates the card's own buttons and is omitted; raw
/// wire tokens are never shown.
pub fn held_why_label(why: &str) -> Option<&'static str> {
    match why {
        "sink_unavailable" => Some("Waiting for this computer"),
        _ => None,
    }
}

/// Scene `peer-cards`: the host's chat with a shared file, a guest's held prompt and a run waiting on the host's
/// approval: the file chip and both decision rows.
pub fn cards_fixture() -> Staged {
    let mut s = call_card_fixture();
    s.role = "host";
    for m in s.members.iter_mut().filter(|m| m.kind == "person") {
        m.role = if m.me { "owner".into() } else { "member".into() };
        m.guest = m.id == "bo";
    }
    s.entries.truncate(1);
    s.entries.push(Entry::Artifact { host_seq: 5, from: "ana".into(), hash: "h1".into(), name: "spec.pdf".into(), mime: "application/pdf".into(), size: 2048 });
    s.runs.truncate(1);
    s.runs[0].1.local = true;
    s.runs[0].1.asks.push(("a1".into(), "Bash: cargo test".into()));
    s.held = vec![Held { id: 1, from: "bo".into(), from_name: "Bo".into(), agent: "codex".into(), text: "check the build".into(), why: "awaiting_owner".into() }];
    s.approvals = vec![peers::PeerApproval { run: "aa00aa00-4-codex".into(), id: "a1".into(), agent: "codex".into(), notes: vec![] }];
    s
}

/// Scene `peer-dm`: a one-to-one people chat, Instagram and X style: runs of bubbles, one face per run, Sent under the
/// person's last bubble.
pub fn dm_fixture() -> Staged {
    let person = |id: &'static str, name: &'static str, key: &'static str, role: &'static str, me: bool| Member { id: id.into(), name: name.into(), kind: "person".into(), role: role.into(), key: key.into(), online: true, me, ..Default::default() };
    let line = |seq: i64, from: &str, text: &str| Entry::Message { host_seq: seq, from: from.into(), text: text.into(), msg: "text".into(), at: SAMPLE_AT + seq * 60_000 };
    Staged {
        title: "Priya Shah",
        role: "host",
        link: "online",
        members: vec![person("jordan", "Jordan Lee", "dd00dd00dd00dd00", "owner", true), person("priya", "Priya Shah", "ee00ee00ee00ee00", "member", false)],
        entries: vec![
            line(1, "priya", "Did the signup copy land?"),
            line(2, "priya", "Alex wants it on staging before lunch."),
            line(3, "jordan", "Yes, email first and name optional."),
            line(4, "jordan", "Pushing it to staging now."),
            line(5, "priya", "Great. I will tell Alex."),
            line(6, "jordan", "Thanks!"),
        ],
        ..Default::default()
    }
}

/// Scene `peer-dm-kept`: Priya's computer is off, so the person's last message sits in her mailbox.
pub fn kept_fixture() -> Staged {
    let mut s = dm_fixture();
    s.members[1].online = false;
    s.away.insert(6, vec![("ee00ee00ee00ee00".into(), "kept", "Priya Shah".into())]);
    s
}

/// Scene `peer-dm-waiting`: Priya hosts the chat and her computer is off; the person's send waits for it.
pub fn waiting_fixture() -> Staged {
    let mut s = dm_fixture();
    s.role = "member";
    s.link = "connecting";
    s.members[1].online = false;
    s.pending.push(Pending { seq: 7, text: "Running late, start without me.".into(), state: "waiting", to: "Priya Shah".into() });
    s
}

/// Scene `peer-link-chat`: a link chat with the person's other computer, which named itself This computer.
pub fn link_fixture() -> Staged {
    let mut s = dm_fixture();
    s.title = "This computer";
    s.members[1] = Member { id: "aa11".into(), name: "This computer".into(), kind: "person".into(), role: "member".into(), key: "aa11aa11aa11aa11".into(), online: true, ..Default::default() };
    let line = |seq: i64, from: &str, text: &str| Entry::Message { host_seq: seq, from: from.into(), text: text.into(), msg: "text".into(), at: SAMPLE_AT + seq * 60_000 };
    s.entries = vec![line(1, "aa11", "Linked. Threads on this side will show up here."), line(2, "jordan", "Run the signup tests over there.")];
    s
}

/// Scene `mention-picker-devices`: this computer and two linked ones, one offline.
pub fn devices_fixture() -> nova_data::seq_shell::peers::devices::DeviceList {
    use nova_data::seq_shell::peers::devices::{DeviceList, DeviceRow};
    let row = |key: &str, name: &str, this: bool, online: bool| DeviceRow {
        key: key.into(), name: name.into(), this, online, seen_at: None, path: None, memory: None, synced_at: None, folder: None, pair_number: None, agents: vec![], remote: false, account: false, form: None,
    };
    DeviceList { devices: vec![row("", "Here", true, true), row("aa11", "Studio Mac", false, true), row("bb22", "Home PC", false, false)], waiting: vec![], confirm: vec![], ended: vec![], ended_there: vec![] }
}

/// Scene `peer-group`: a group of people with a Pilot called in by @: names over each run, the Pilot's bubble with its face.
pub fn group_fixture() -> Staged {
    let mut s = dm_fixture();
    s.title = "Launch crew";
    s.members.push(Member { id: "bo".into(), name: "Bo Lindqvist".into(), kind: "person".into(), role: "member".into(), key: "bb00bb00bb00bb00".into(), online: true, ..Default::default() });
    s.members.push(Member { id: "claude".into(), name: "Claude".into(), kind: "agent".into(), agent: "claude".into(), owner: "jordan".into(), owner_name: "Jordan Lee".into(), online: true, ..Default::default() });
    let line = |seq: i64, from: &str, text: &str| Entry::Message { host_seq: seq, from: from.into(), text: text.into(), msg: "text".into(), at: SAMPLE_AT + seq * 60_000 };
    s.entries = vec![
        line(1, "priya", "Is the signup page ready for Thursday?"),
        line(2, "bo", "Copy is done. Links still need a check."),
        line(3, "jordan", "@Claude check the links on the signup page"),
        line(4, "claude", "Checked 14 links. Two still point at the old domain: Terms and Privacy."),
        line(5, "claude", "I can fix both in the footer."),
        line(6, "jordan", "Go ahead."),
    ];
    s
}

/// Scene `peer-prompt-refused`: one plain refusal card from a grant/policy refusal payload.
pub fn prompt_refused_fixture() -> Staged {
    let mut s = call_card_fixture();
    s.runs.clear();
    if let Some(m) = s.members.iter_mut().find(|m| m.id == "codex") {
        m.name = "Codex".into();
    }
    s.refusals = vec![("codex".into(), "ana".into())];
    s
}

/// Scene `peer-moved-away`: the group chat on the computer the person moved it away from, which now runs on their
/// other computer.
pub fn moved_away_fixture() -> Staged {
    let mut s = group_fixture();
    s.ended = "host_moved";
    let status = Status { role: "host".into(), ended: "host_moved".into(), moved_to: "bb22".into(), ..Default::default() };
    s.moved = moved_line(&status, &[("aa11".into(), "Desk PC".into()), ("bb22".into(), "Studio PC".into())], "", false);
    s
}

/// Scene `peer-move-waiting`: the group chat on the computer it runs on, while its move to the person's other computer
/// waits on the computer of Bo, who runs the chat's team.
pub fn move_waiting_fixture() -> Staged {
    let mut s = group_fixture();
    s.move_waiting = "Bo Lindqvist";
    s
}

/// Scene `peer-host-moved`: the same chat on a friend's computer, once the owner moved it: it goes on.
pub fn host_moved_fixture() -> Staged {
    let mut s = group_fixture();
    s.role = "member";
    for m in s.members.iter_mut().filter(|m| m.kind == "person") {
        m.me = m.id == "priya";
    }
    let status = Status { role: "member".into(), ..Default::default() };
    s.moved = moved_line(&status, &[], "Jordan Lee", true);
    s
}

/// The People button's height: a quiet pill the size of the header's icon buttons.
pub const PEOPLE_H: f32 = 32.0;
/// Its padding either side of the glyph and the count.
const PEOPLE_PAD_X: f32 = 10.0;

/// The top bar's People button: the people glyph and how many are in the chat (a "Chat | Contacts" switch
/// at the top right read as an address book). Pressing it lists who is in the chat; pressing it again goes back. While
/// the list shows, the pill keeps the selected grey.
fn people_button(chat: String, count: usize, on: bool, cx: &App) -> gpui::AnyElement {
    let t = cx.theme().clone();
    let tip = if on { "Hide people" } else { "People in this chat" };
    let at = people_at(&chat);
    let hover = t.hover;
    let ink = if on { t.text1 } else { t.text2 };
    div()
        .id("peer-people")
        .debug_selector(|| "peer-people".into())
        .h(u(PEOPLE_H))
        .px(u(PEOPLE_PAD_X))
        .flex()
        .items_center()
        .gap(u(6.))
        .rounded_full()
        .cursor_pointer()
        .when(on, |d| d.bg(t.selected))
        .when(!on, |d| d.hover(move |s| s.bg(hover)))
        .child(nova_kit::icons::icon("users", 16., ink))
        .child(label(count.to_string(), Role::META, ink).debug_selector(|| "peer-people-count".into()))
        .relative()
        .child(at.probe())
        .tooltip(overlays::Tooltip::text(tip))
        .on_click(move |_, w, _| {
            set_contacts(&chat, !on);
            w.refresh();
        })
        .into_any_element()
}

/// The box's words in a shared thread's chat, and in a people chat that has no name yet.
pub const PLACEHOLDER: &str = "Message the chat";

/// The word under the person's last bubble once the host has it (no read receipts travel, so never "Seen").
pub const SENT: &str = "Sent";

/// A line's place among its neighbours in a people chat.
struct Said {
    mine: bool,
    head: bool,
    tail: bool,
    last: bool,
}

/// Whether chat `id` draws bubbles: every peer chat but a shared thread's (`n<id>`), which keeps its rows.
pub fn bubbles_in(id: &str) -> bool {
    !id.strip_prefix('n').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// A line's hover time in the person's clock style, from its sender's `sent_at`; none for an item without one.
fn sent_label(at: i64) -> Option<SharedString> {
    (at > 0).then(|| super::real::time_label(at)).filter(|w| !w.is_empty())
}

/// A person's face beside their run in a people chat, and its gap to the bubbles.
const PEER_FACE: f32 = 24.0;
const PEER_FACE_GAP: f32 = 8.0;

/// A people chat's bubble: the DM's corners, joined inside a run.
fn bubble(mine: bool, head: bool) -> Div {
    use super::items::{BUBBLE_MAX, BUBBLE_PAD_X, BUBBLE_PAD_Y, BUBBLE_R, BUBBLE_TAIL_R};
    let (r, tail) = (u(BUBBLE_R), u(BUBBLE_TAIL_R));
    let d = div().max_w(u(BUBBLE_MAX)).px(u(BUBBLE_PAD_X)).py(u(BUBBLE_PAD_Y)).rounded(r);
    let d = if mine { d.rounded_br(tail) } else { d.rounded_bl(tail) };
    super::items::joined(d, mine, head)
}

/// The words a quote puts in this chat's box: the quoted passage, then room to answer it.
pub fn quote_line(words: &str) -> String {
    format!("{} ", nova_data::sequence_core::share::quoted(words, None))
}

/// Who takes a quote of a selection in this chat's lines: the menu under the quote button, this chat's box first, then
/// everyone Send to reaches but this chat.
fn quote_owner(me: gpui::WeakEntity<PeerView>) -> nova_kit::selectable::OnQuote {
    std::rc::Rc::new(move |_, words, at, window, cx| {
        let Some(view) = me.upgrade() else { return };
        let chat = view.read(cx).chat_id.clone();
        let here = {
            let (me, words) = (me.clone(), words.clone());
            MenuItem::new("here", Lead::Icon("quote"), super::view::QUOTE_HERE).on_select(move |window, cx| {
                drop(me.update(cx, |v, cx| v.quote_here(&words, window, cx)))
            })
        };
        let mut rows = vec![MenuEntry::Item(here)];
        let others: Vec<_> = super::send_to::targets(None, cx).into_iter().filter(|t| t.to != super::send_to::To::Peer(chat.clone())).collect();
        if !others.is_empty() {
            rows.push(MenuEntry::Divider);
            rows.extend(super::send_to::rows(super::send_to::Payload::Text { from: None, text: words.trim().to_string() }, others));
        }
        overlays::open_menu(super::view::QUOTE_MENU, at, Placement::new(Side::Bottom, Align::Start).gap(6.), super::send_to::MENU_W, rows, None, None, window, cx);
    })
}

/// A group's name pill's lead box: its member stack (a face in its ring) stands in it.
pub const GROUP_LEAD: f32 = 28.0;

/// A person's DM's bar (DECISIONS 4: people DMs are Instagram or X DMs): their face leads the centred name pill, their
/// full name in it, the (i) at the right, and nothing else. A sample DM and a peer chat draw this one.
pub fn person_bar(face: gpui::AnyElement, name: SharedString, info: gpui::AnyElement, window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    let lead = div().debug_selector(|| "header-person-face".into()).child(face).into_any_element();
    let pill = super::dm::title_pill("person-title", lead, name, None, window, cx);
    super::dm::top_bar(pill, Some(info), cx)
}

/// A group's bar, the same in a sample group and a peer chat: the channel header's member stack (up to three of the
/// others' faces side by side, each whole in its ring of the page, then "+N"), then its name; the (i) at the right.
/// No kind icon and no count beside the name.
pub fn group_bar(faces: &[Lead], name: SharedString, on_click: Option<nova_kit::controls::Callback>, info: gpui::AnyElement, window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    let t = cx.theme().clone();
    let side = super::CLUSTER_FACE;
    let (shown, more) = super::cluster_shape(faces.len());
    // Each face as the channel's cluster draws it: a person's disc, a Pilot's mark on its tile, an agent's logo.
    let face = |i: usize, l: &Lead| {
        let tag = format!("group-face-{i}");
        let inner = match l {
            Lead::Avatar(initials, fill) => nova_kit::marks::person_disc(initials.clone(), *fill, side, format!("{tag}-disc")).into_any_element(),
            Lead::Mark(m) => super::items::mark_tile(*m, side, nova_kit::MarkState::Idle, format!("{tag}-tile"), &t),
            l => overlays::menu::lead(l, side, t.text2, &t),
        };
        div().flex_none().size(u(side)).flex().items_center().justify_center().debug_selector(move || tag.clone()).child(inner).into_any_element()
    };
    let all = faces.iter().take(shown).enumerate().map(|(i, l)| face(i, l)).collect();
    let stack = super::member_stack(all, more, &t).debug_selector(|| "header-group-faces".into());
    let lead = div().debug_selector(|| "header-group-lead".into()).child(stack).into_any_element();
    let pill = super::dm::sized_pill("group-title", lead, GROUP_LEAD, super::dm::HEAD_TITLE, name, on_click, window, cx);
    super::dm::top_bar(pill, Some(info), cx)
}

/// A sample group's others, faces first as its members list them; the signed-in person (first) is left out.
pub fn group_faces(m: &super::data::Members) -> Vec<Lead> {
    let people = m.people.iter().skip(1).map(|(i, f)| Lead::Avatar(i.clone(), *f));
    people.chain(m.pilots.iter().map(|p| Lead::Mark(*p))).chain(m.agents.iter().map(super::agent_lead)).collect()
}

/// The (i) at the right of a people chat's bar, a person's DM's and a group's button: it hangs who is in the chat (Add
/// people, search) under it, and shuts it when pressed again.
fn info_button(chat: String, on: bool) -> gpui::AnyElement {
    let at = people_at(&chat);
    let press = move |w: &mut Window, _: &mut App| {
        set_contacts(&chat, !on);
        w.refresh();
    };
    div().relative().child(super::details_button(press)).child(at.probe()).into_any_element()
}

/// The page for `Route::Channel("peer:<chat>")`. A people chat's bar is a person's DM's or a group's; a shared
/// thread's chat keeps its name, the People button and search.
pub fn page(chat_id: &str, window: &mut Window, cx: &mut App) -> Page {
    let view = view_for(chat_id, cx);
    if bubbles_in(chat_id) {
        let t = cx.theme().clone();
        let (face, faces, name) = {
            let v = view.read(cx);
            let mut others: Vec<&Member> = v.members.iter().filter(|m| !m.me).collect();
            if others.is_empty() {
                others = v.members.iter().collect();
            }
            (v.one_other().map(|m| v.lead_of(m)), others.into_iter().map(|m| v.lead_of(m)).collect::<Vec<_>>(), v.bar_name())
        };
        let chat = chat_id.to_string();
        let info = info_button(chat.clone(), contacts_on(chat_id));
        let bar = match face {
            Some(face) => person_bar(overlays::menu::lead(&face, super::dm::PILL_LEAD, t.text2, &t), name, info, window, cx),
            None => {
                let open: nova_kit::controls::Callback = std::rc::Rc::new(move |w, _| {
                    set_contacts(&chat, true);
                    w.refresh();
                });
                group_bar(&faces, name, Some(open), info, window, cx)
            }
        };
        return Page { title: nova_shell::HeaderTitle::Custom(bar), right: None, body: view.into_any_element() };
    }
    let title = view.read(cx).shown_title();
    let chat = chat_id.to_string();
    let count = view.read(cx).members.len();
    let people = people_button(chat, count, contacts_on(chat_id), cx);
    let v = view.clone();
    let right = div()
        .flex()
        .items_center()
        .gap(u(8.))
        .child(people)
        .child(
            div()
                .debug_selector(|| "peer-search-toggle".into())
                .relative()
                .child(Button::icon_only("peer-search-toggle", "search").on_click(move |_, w, cx| v.update(cx, |v, cx| v.open_search(w, cx))))
                .child(search_at(chat_id).probe()),
        )
        .into_any_element();
    Page { title: nova_shell::HeaderTitle::Plain(title), right: Some(right), body: view.into_any_element() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fold(refusals: &mut Vec<(String, String)>, topic: &str, payload: Value) -> bool {
        fold_prompt_refused(refusals, "c2", topic, &payload)
    }

    fn roster() -> Vec<Member> {
        vec![
            Member { id: "ana".into(), name: "Ana".into(), kind: "person".into(), ..Default::default() },
            Member { id: "jordan".into(), name: "Jordan Lee".into(), kind: "person".into(), me: true, ..Default::default() },
            Member { id: "codex".into(), name: "Codex".into(), kind: "agent".into(), agent: "codex".into(), ..Default::default() },
            Member { id: "claude".into(), name: "Claude".into(), kind: "agent".into(), agent: "claude".into(), ..Default::default() },
        ]
    }

    #[test]
    fn a_refused_prompt_event_adds_one_plain_refusal_line() {
        let members = roster();
        let mut refusals = Vec::new();
        // Same payload the host emits for a grant refusal (no why on the wire).
        assert!(fold(&mut refusals, "peer://prompt_refused", json!({ "chat_id": "c2", "agent": "codex", "from": "ana" })));
        assert_eq!(refusals, vec![("codex".into(), "ana".into())]);
        assert_eq!(refusal_caption(&members, "codex", "ana"), "Ana called Codex, but it did not run.");
        assert_eq!(refusal_line("Codex", "You"), "You called Codex, but it did not run.");
        // A policy refusal, a loop stop, a full hold queue, and a caller who left: the same shape.
        // A why on the payload is not the card's words.
        assert!(fold(&mut refusals, "peer://prompt_refused", json!({ "chat_id": "c2", "agent": "claude", "from": "jordan", "why": "policy" })));
        assert_eq!(refusals.len(), 2, "a second event adds a second line");
        let you = refusal_caption(&members, "claude", "jordan");
        assert_eq!(you, "You called Claude, but it did not run.");
        assert!(!you.contains("policy") && !you.contains("grant") && !you.contains("loop"));
        for (agent, from, why) in [("a2", "ana", "loop"), ("a3", "ana", "hold"), ("a4", "ana", "left"), ("a5", "ana", "grant")] {
            assert!(fold(&mut refusals, "peer://prompt_refused", json!({ "chat_id": "c2", "agent": agent, "from": from, "why": why })));
        }
        assert_eq!(refusals.len(), 5);
        assert_eq!(refusals[0].0, "claude", "the sixth drops the oldest");
        assert_eq!(refusals[4].0, "a5");
        assert_eq!(refusal_caption(&members, "../codex", "zz"), "zz called ../codex, but it did not run.");
        // A name from the other machine is plain and bounded: one line, at most 32 characters.
        let long = "x".repeat(500);
        assert_eq!(refusal_caption(&members, &long, "a\nb\u{1b}[31m"), format!("ab[31m called {}\u{2026}, but it did not run.", "x".repeat(32)));
    }

    /// Every other door: a missing or different chat, a prefix of the topic or the chat id,
    /// or a field that is not a non-empty string. None of those may add a card or drop one.
    #[test]
    fn a_refused_prompt_lands_only_for_this_chat_and_the_exact_topic() {
        let mut refusals = vec![("codex".into(), "ana".into())];
        let keep = refusals.clone();
        let reject: Vec<(&str, Value)> = vec![
            ("peer://prompt_refused", json!({ "agent": "claude", "from": "bo" })),
            ("peer://prompt_refused", json!({ "chat_id": "", "agent": "claude", "from": "bo" })),
            ("peer://prompt_refused", json!({ "chat_id": "other", "agent": "claude", "from": "bo" })),
            ("peer://prompt_refused", json!({ "chat_id": "c2-extra", "agent": "claude", "from": "bo" })),
            ("peer://prompt_refused", json!({ "chat_id": "c", "agent": "claude", "from": "bo" })),
            ("peer://prompt_refused", json!({ "chat_id": "*", "agent": "claude", "from": "bo" })),
            ("peer://prompt_refused", json!({ "chat_id": "c2 ", "agent": "claude", "from": "bo" })),
            ("peer://prompt_refused", json!({ "chat_id": "C2", "agent": "claude", "from": "bo" })),
            ("peer://prompt_refused", json!({ "chat_id": "c2/../c2", "agent": "claude", "from": "bo" })),
            ("peer://prompt_refused", json!({ "chat_id": 2, "agent": "claude", "from": "bo" })),
            ("peer://prompt_refused", json!({ "chat_id": "c2", "agent": "", "from": "bo" })),
            ("peer://prompt_refused", json!({ "chat_id": "c2", "agent": "claude", "from": "" })),
            ("peer://prompt_refused", json!({ "chat_id": "c2", "from": "bo" })),
            ("peer://prompt_refused", json!({ "chat_id": "c2", "agent": "claude" })),
            ("peer://prompt_refused", json!({ "chat_id": "c2", "agent": 1, "from": "bo" })),
            ("peer://prompt_refused", json!({ "chat_id": "c2", "agent": "claude", "from": ["bo"] })),
            ("peer://prompt_refused-extra", json!({ "chat_id": "c2", "agent": "claude", "from": "bo" })),
            ("peer://prompt_refused/extra", json!({ "chat_id": "c2", "agent": "claude", "from": "bo" })),
            ("peer://prompt_refused ", json!({ "chat_id": "c2", "agent": "claude", "from": "bo" })),
            ("PEER://prompt_refused", json!({ "chat_id": "c2", "agent": "claude", "from": "bo" })),
        ];
        for (topic, payload) in reject {
            assert!(!fold(&mut refusals, topic, payload), "{topic} must not add a card");
            assert_eq!(refusals, keep, "a rejected event does not drop the oldest");
        }
    }

    #[test]
    fn the_link_line_says_where_the_chat_runs() {
        assert_eq!(link_label("host", "online", "Ana", ""), "Hosted here");
        assert_eq!(link_label("member", "online", "Ana", ""), "Connected to Ana");
        assert_eq!(link_label("member", "online", "", ""), "Connected");
        assert_eq!(link_label("member", "connecting", "Ana", ""), "Reconnecting");
        assert_eq!(link_label("member", "offline", "Ana", ""), "Host offline: messages wait");
        assert_eq!(link_label("member", "online", "Ana", "host_moved"), "The host moved; this chat ended here.");
        assert_eq!(link_label("host", "online", "", "deleted"), "This chat was deleted.");
    }

    /// A chat the owner moved to another of their computers says so once, by the computer's name where it left, and
    /// as the owner's move on a member's; a chat that went to another person, or did not move, says nothing.
    #[test]
    fn a_moved_chat_names_where_it_runs_now() {
        let devices = [(String::new(), "Here".to_string()), ("aa11".into(), "Studio PC".into())];
        let away = Status { role: "host".into(), ended: "host_moved".into(), moved_to: "aa11".into(), ..Default::default() };
        assert_eq!(moved_line(&away, &devices, "", false).as_deref(), Some("This chat now runs on Studio PC. Open it there to keep going."));
        let other_person = Status { moved_to: "ff99".into(), ..away.clone() };
        assert_eq!(moved_line(&other_person, &devices, "", false), None, "not one of this person's computers: it ended");
        let unnamed = Status { moved_to: String::new(), ..away.clone() };
        assert_eq!(moved_line(&unnamed, &devices, "", false), None, "this computer's own row has no key to match");
        let member = Status { role: "member".into(), ..Default::default() };
        assert_eq!(moved_line(&member, &[], "Jordan Lee", true).as_deref(), Some("Jordan Lee moved this chat to another of their computers. It goes on as before."));
        assert_eq!(moved_line(&member, &[], "", true).as_deref(), Some("The owner moved this chat to another of their computers. It goes on as before."));
        assert_eq!(moved_line(&member, &[], "Jordan Lee", false), None, "the host did not change");
        let host = Status { role: "host".into(), ..Default::default() };
        assert_eq!(moved_line(&host, &[], "Jordan Lee", true), None, "the computer it moved to hosts it: nothing to say");
    }

    #[test]
    fn reactions_fold_in_log_order_into_their_targets_pills() {
        let m = |hs: i64, text: &str| Entry::Message { host_seq: hs, from: "bo".into(), text: text.into(), msg: "channel".into(), at: 0 };
        let r = |hs: i64, from: &str, t: i64, e: &str, on: bool| Entry::Reaction { host_seq: hs, from: from.into(), target: t, emoji: e.into(), on };
        let entries = vec![
            m(3, "ship it?"),
            r(4, "ana", 3, "\u{1F44D}", true),
            r(5, "bo", 3, "\u{1F44D}", true),
            r(6, "ana", 3, "\u{1F525}", true),
            r(7, "ana", 3, "\u{1F44D}", false),
            r(8, "ana", 9, "\u{1F44D}", true),
            r(9, "codex", 3, "\u{1F440}", true),
        ];
        let members = vec![
            Member { id: "codex".into(), name: "Codex".into(), kind: "agent".into(), agent: "codex".into(), ..Default::default() },
        ];
        let pills = pills_for(&entries, 3, "bo", &members);
        assert_eq!(
            pills.iter().map(|p| (p.emoji.as_ref(), p.count, p.mine)).collect::<Vec<_>>(),
            [("\u{1F44D}", 1, true), ("\u{1F525}", 1, false), ("\u{1F440}", 1, false)],
            "last write wins per person, an emoji nobody holds is gone, order is first-seen"
        );
        assert_eq!(
            pills[2].agents.len(),
            1,
            "the agent's reaction marks its pill"
        );
        assert!(pills_for(&entries, 9, "bo", &members).iter().any(|p| p.emoji.as_ref() == "\u{1F44D}" && !p.mine));
        assert!(pills_for(&entries, 99, "bo", &members).is_empty());
    }

    #[test]
    fn a_session_event_sets_the_runs_model() {
        let mut r = RunShow::default();
        fold_stream(&mut r, &json!({ "agent": "claude", "events": [{ "type": "session", "session_id": "s1", "model": "Opus 5.5" }] }), false);
        assert_eq!(r.model, "Opus 5.5", "the run reports its model; the card never guesses one");
        fold_stream(&mut r, &json!({ "events": [{ "type": "session", "session_id": "s2", "model": "" }] }), false);
        assert_eq!(r.model, "Opus 5.5", "an empty model never clears the reported one");
    }

    #[test]
    fn the_call_card_names_the_caller_only_when_they_are_not_the_owner() {
        let person = |id: &str, key: &str, me: bool| Member { id: id.into(), name: id.to_string(), kind: "person".into(), key: key.into(), me, ..Default::default() };
        let agent = |id: &str, owner: &str| Member { id: id.into(), name: id.to_string(), kind: "agent".into(), agent: "claude".into(), owner: owner.into(), owner_name: owner.to_string(), owner_chip: true, ..Default::default() };
        let (ana, bo) = (person("ana", "aa00aa00ff", false), person("bo", "bb00bb00ff", false));
        // Ana's claude; a member calling someone else's bot is the case the card names.
        let claude = agent("claude", "ana");
        let members = vec![ana.clone(), bo.clone(), claude.clone()];
        // A host run's id is `<caller key short>-<seq>-<agent>`; a member's own run re-streams as
        // `<runner key short>/<that>` — the caller reads the same either way.
        assert_eq!(caller_key("bb00bb00-3-claude"), "bb00bb00");
        assert_eq!(caller_key("cc00cc00/bb00bb00-3-claude"), "bb00bb00");
        assert_eq!(called_by("bb00bb00-3-claude", Some(&claude), &members).as_deref(), Some("bo"), "Bo called Ana's bot");
        assert_eq!(called_by("cc00cc00/bb00bb00-3-claude", Some(&claude), &members).as_deref(), Some("bo"), "the same behind a member prefix");
        assert_eq!(called_by("aa00aa00-2-claude", Some(&claude), &members), None, "Ana called her own bot: no line");
        assert_eq!(called_by("zz00zz00-9-claude", Some(&claude), &members), None, "an unknown caller is never a guess");
        let me = person("max", "dd00dd00ff", true);
        assert_eq!(called_by("dd00dd00-5-claude", Some(&claude), &[me, claude.clone()]), Some("you".into()), "the machine's own person reads 'you'");
    }

    #[test]
    fn contacts_lists_every_roster_member_and_skips_a_stranger() {
        let mut s = call_card_fixture();
        s.members.push(Member { id: "planted".into(), name: "Planted".into(), kind: "person".into(), ..Default::default() });
        let rows = contact_rows(&s.members, &s.runs);
        let ids: std::collections::HashSet<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        for m in &s.members {
            assert!(ids.contains(m.id.as_str()), "a planted member missing from Contacts fails: {}", m.id);
        }
        assert_eq!(ids.len(), s.members.len(), "Contacts is the roster set, not a hand list");
        assert!(!ids.contains("stranger"), "a member the roster does not show is not listed");
        let ana = rows.iter().find(|r| r.id == "ana").expect("Ana");
        // Contract change: an agent named only by its provider id reads as the provider's name.
        assert_eq!(ana.called, ["Codex"], "Ana called Codex");
        let codex = rows.iter().find(|r| r.id == "codex").expect("Codex");
        assert_eq!(codex.called_by, ["Ana"], "Codex was called by Ana");
        assert!(rows[0].last_seq >= rows[rows.len() - 1].last_seq, "newest call first");
        assert_eq!(rows.iter().find(|r| r.id == "planted").unwrap().last_seq, 0);
        assert!(rows.iter().position(|r| r.id == "bo").unwrap() < rows.iter().position(|r| r.id == "planted").unwrap());
    }

    /// Contacts' names read wrong: each person comes with the agents they own
    /// hanging under them, every row once, and an agent the chat names by its provider id reads as the provider's name.
    #[test]
    fn contacts_hang_each_agent_under_its_owner_by_its_own_name() {
        let mut s = call_card_fixture();
        s.members.push(Member { id: "stray".into(), name: "gemini".into(), kind: "agent".into(), agent: "gemini".into(), owner: "gone".into(), ..Default::default() });
        let rows = contact_rows(&s.members, &s.runs);
        let order = contact_order(&rows, &s.members);
        assert_eq!(order.len(), rows.len(), "every row once");
        for (k, (r, nested)) in order.iter().enumerate() {
            let m = s.members.iter().find(|m| m.id == r.id).unwrap();
            if *nested {
                let owner = order[..k].iter().rev().find(|(p, _)| p.kind != "agent").expect("a person above it");
                assert_eq!(owner.0.id, m.owner, "{} hangs under its owner", r.name);
            }
        }
        let flat: Vec<(&str, bool)> = order.iter().map(|(r, n)| (r.name.as_str(), *n)).collect();
        let at = |n: &str| flat.iter().position(|(x, _)| *x == n).unwrap_or_else(|| panic!("{n} in {flat:?}"));
        assert_eq!(at("Codex"), at("Bo") + 1, "Bo's Codex right under Bo: {flat:?}");
        assert_eq!(at("Claude Code"), at("Ana") + 1, "Ana's Claude Code right under Ana: {flat:?}");
        let last = order.last().unwrap();
        assert!(last.0.id == "stray" && !last.1, "an agent whose owner left comes after the people, not nested: {flat:?}");
        assert_ne!(last.0.name, "gemini", "and by its provider's name, not its id");
        let named = |id: &str| member_name(s.members.iter().find(|m| m.id == id).unwrap());
        assert_eq!((named("bo"), named("codex")), ("Bo".to_string(), "Codex".to_string()));
    }

    #[test]
    fn a_messages_kind_reads_beside_its_author() {
        // Contract change: a prompt carries no "Asked ..." tag; its highlighted mention says who was asked.
        assert_eq!(kind_tag("channel"), "");
        assert_eq!(kind_tag("prompt"), "");
        assert_eq!(kind_tag("thread"), "Side thread");
        assert_eq!(kind_tag("approval"), "On an approval");
    }

    #[test]
    fn stream_batches_fold_into_a_run_card_and_a_reset_replaces_it() {
        let mut r = RunShow::default();
        fold_stream(&mut r, &json!({ "agent": "claude", "local": true, "events": [
            { "type": "text", "delta": "Checking " },
            { "type": "step", "kind": "term", "label": "Ran", "target": "ls -la", "status": "running", "id": "s1" },
        ]}), false);
        fold_stream(&mut r, &json!({ "agent": "claude", "local": true, "events": [
            { "type": "text", "delta": "the parser" },
            { "type": "approval", "id": "a1", "label": "Bash: ls -la" },
        ]}), false);
        assert_eq!(r.text, "Checking the parser");
        assert_eq!(r.steps, ["Ran ls -la"]);
        assert_eq!(r.asks, [("a1".into(), "Bash: ls -la".into())]);
        assert!(r.local && !r.terminal);
        assert_eq!(run_state(&r), "Waiting for an approval");

        fold_stream(&mut r, &json!({ "events": [ { "type": "approval_resolved", "id": "a1" } ] }), false);
        assert!(r.asks.is_empty() && run_state(&r) == "Working");
        fold_stream(&mut r, &json!({ "events": [], "outcome": { "kind": "finished" }, "terminal": true }), false);
        assert_eq!(run_state(&r), "Done");

        // A reset swaps the run's events whole (the stream restarted), never appends to what it had.
        fold_stream(&mut r, &json!({ "agent": "claude", "events": [ { "type": "text", "delta": "again" } ] }), true);
        assert_eq!((r.text.as_str(), r.steps.len(), r.terminal), ("again", 0, false));
        assert!(r.local, "a reset of the same run keeps where it runs");
    }

    /// Lane-e ticket 301: an `error` event inside a `peer://stream` batch lands on the run's card as its own
    /// line — mid-run errors stream over the wire but used to fold to nothing until the terminal outcome came.
    #[test]
    fn an_error_event_in_a_stream_batch_lands_on_the_run_card() {
        let mut r = RunShow::default();
        fold_stream(&mut r, &json!({ "agent": "claude", "events": [
            { "type": "text", "delta": "half an answer" },
            { "type": "error", "message": "the stream broke" },
        ]}), false);
        assert_eq!(r.errors, ["the stream broke"]);
        assert_eq!(run_state(&r), "Working", "a mid-run error does not end the run");

        fold_stream(&mut r, &json!({ "events": [ { "type": "error", "message": "broke again" } ] }), false);
        assert_eq!(r.errors, ["the stream broke", "broke again"]);

        // A reset swaps the run's events whole: earlier errors go with the rest.
        fold_stream(&mut r, &json!({ "events": [ { "type": "text", "delta": "again" } ] }), true);
        assert!(r.errors.is_empty());
    }

    #[test]
    fn a_terminal_outcome_that_did_not_come_through_never_reads_as_done() {
        let mut r = RunShow { terminal: true, ..Default::default() };
        assert_eq!(run_state(&r), "Ended", "unknown is unverified, never a success");
        r.outcome = "failed".into();
        r.reason = "the driver stopped".into();
        assert_eq!(run_state(&r), "Failed");
        for (kind, word) in [("finished", "Done"), ("limited", "Limited"), ("stopped", "Stopped")] {
            r.outcome = kind.into();
            assert_eq!(run_state(&r), word);
        }
    }

    #[test]
    fn the_runs_decider_is_its_owner_or_the_member_it_streams_for() {
        let members = vec![
            Member { id: "a".into(), name: "Alex".into(), kind: "person".into(), role: "owner".into(), key: "aa11bb22cc".into(), me: false, ..Default::default() },
            Member { id: "b".into(), name: "Bo".into(), kind: "person".into(), role: "member".into(), key: "bb22cc33dd".into(), me: true, ..Default::default() },
            Member { id: "claude".into(), name: "Claude".into(), kind: "agent".into(), agent: "claude".into(), ..Default::default() },
        ];
        assert_eq!(decider_of(&members, "r-9"), ("Alex".into(), false), "a host run is the owner's");
        assert_eq!(decider_of(&members, "bb22cc33/r-1"), ("you".into(), true), "a member run is decided by its own machine");
        assert_eq!(decider_of(&members, "zz99/r-1"), ("Alex".into(), false), "an unknown prefix falls back to the owner");
        assert_eq!(decider_of(&[], "r-9"), ("the chat's owner".into(), false));
    }

    /// Lane-e ticket 304: a run's stream opens with an empty batch the moment its machine takes it, so the card
    /// reads Working before the first event lands; the terminal batch still clears it.
    #[test]
    fn an_empty_opening_batch_reads_as_working_until_the_terminal_fold() {
        let mut r = RunShow::default();
        fold_stream(&mut r, &json!({ "agent": "claude", "events": [], "terminal": false }), false);
        assert_eq!(run_state(&r), "Working");
        fold_stream(&mut r, &json!({ "events": [], "outcome": { "kind": "finished" }, "terminal": true }), false);
        assert_eq!(run_state(&r), "Done", "the signal clears on the terminal fold");
    }

    /// Lane-e ticket 318: the terminal batch's `stream_broke` flag (absent means clean) puts the same line on a
    /// remote card that the runner's own card got when the chat refused its events mid-run — a Done that dropped
    /// events is not a silent success.
    #[test]
    fn a_terminal_stream_broke_flag_names_the_gap_on_the_card() {
        let mut r = RunShow::default();
        fold_stream(&mut r, &json!({ "agent": "claude", "events": [ { "type": "text", "delta": "half" } ] }), false);
        fold_stream(&mut r, &json!({ "events": [], "outcome": { "kind": "finished" }, "terminal": true, "stream_broke": true }), false);
        assert_eq!(r.errors, ["Some of this run's events could not reach the chat."]);
        assert_eq!(run_state(&r), "Done", "the flag is a note on the end, not a new verdict");

        // A resent terminal batch folds the flag once, not a line per batch.
        fold_stream(&mut r, &json!({ "events": [], "outcome": { "kind": "finished" }, "terminal": true, "stream_broke": true }), false);
        assert_eq!(r.errors.len(), 1);

        // Absent means clean: a terminal batch without the flag adds no line.
        let mut clean = RunShow::default();
        fold_stream(&mut clean, &json!({ "events": [], "outcome": { "kind": "finished" }, "terminal": true }), false);
        assert!(clean.errors.is_empty());
        assert_eq!(run_state(&clean), "Done");
    }

    mod wire {
        use super::super::*;
        use gpui::{TestAppContext, VisualTestContext};
        use nova_data::seq_shell::peers::commands::now_ms;
        use nova_data::seq_shell::peers::machine::NetFactory;
        use nova_data::seq_shell::peers::net::{MemNetwork, Net};
        use nova_data::seq_shell::peers::store::PeerDb;
        use nova_data::seq_shell::peers::testing::MemVault;
        use nova_data::seq_shell::peers::Machine;
        use nova_data::sequence_core::approval::Mode;
        use nova_data::sequence_core::event::{AgentEvent, StepKind, StepStatus};
        use nova_data::Peers;
        use std::sync::Arc;
        use std::time::Duration;

        fn init(cx: &mut TestAppContext) {
            TAB.with(|t| t.borrow_mut().clear());
            cx.update(|cx| {
                nova_kit::theme::init(cx);
                nova_kit::controls::text_area::bind_keys(cx);
            });
        }

        /// Rewritten: the room draws the kit's one chat box, whose send greys while empty (the kit's
        /// own tests hold that look); here the room's empty send sends nothing and its words stay in the box.
        #[gpui::test]
        fn an_empty_send_sends_nothing(cx: &mut TestAppContext) {
            init(cx);
            super::stage(call_card_fixture());
            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
            assert!(cx.debug_bounds("peer-chat-box").is_some(), "the kit's box");
            view.update(cx, |v, cx| v.field.update(cx, |f, cx| f.set_text("   ", cx)));
            cx.update(|w, cx| w.draw(cx).clear(cx));
            let send = cx.debug_bounds("peer-chat-send").expect("the send circle");
            cx.simulate_click(send.center(), gpui::Modifiers::none());
            cx.run_until_parked();
            view.read_with(cx, |v, cx| {
                assert_eq!(v.field.read(cx).text(cx).trim(), "", "only spaces: nothing to send");
                assert!(v.pending.is_empty(), "and nothing was sent");
            });
        }

        /// A picked hit waits a few frames for its line's first layout. A new pick while one still waited took over the
        /// frames the old one had spent; it gets every try of its own. The control: a pick that never lays out is dropped.
        #[gpui::test]
        fn a_new_jump_waits_its_own_frames(cx: &mut TestAppContext) {
            init(cx);
            super::stage(call_card_fixture());
            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            let draw = |cx: &mut gpui::VisualTestContext| {
                cx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx)
                })
            };
            let jump = |seq: i64, cx: &mut gpui::VisualTestContext| cx.update(|w, cx| view.update(cx, |v, cx| v.jump_to(seq, w, cx)));
            let max = nova_kit::motion::LAYOUT_RETRIES as usize;
            jump(999_991, cx);
            for _ in 0..max - 2 {
                draw(cx);
            }
            assert_eq!(view.read_with(cx, |v, _| v.jump), Some(999_991), "control: the first pick still waits");
            jump(999_992, cx);
            for _ in 0..max - 1 {
                draw(cx);
            }
            assert_eq!(view.read_with(cx, |v, _| v.jump), Some(999_992), "the new pick still has tries left");
            for _ in 0..3 {
                draw(cx);
            }
            assert_eq!(view.read_with(cx, |v, _| v.jump), None, "control: a line never laid out drops the pick");
        }

        /// Guest links (Nov 24): a held prompt from a link guest says Guest beside who asked; one from someone this person
        /// trusts does not (control).
        #[gpui::test]
        fn a_link_guests_held_prompt_says_guest(cx: &mut TestAppContext) {
            init(cx);
            let mut f = super::call_card_fixture();
            for m in f.members.iter_mut() {
                m.guest = m.id == "bo";
            }
            let held = |id: u64, from: &str, name: &str| Held { id, from: from.into(), from_name: name.into(), agent: "codex".into(), text: "check the build".into(), why: "awaiting_owner".into() };
            f.held = vec![held(1, "bo", "Bo"), held(2, "ana", "Ana")];
            super::stage(f);
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            assert!(cx.debug_bounds("peer-held-1").is_some() && cx.debug_bounds("peer-held-2").is_some(), "both cards");
            assert!(cx.debug_bounds("peer-held-guest-1").is_some(), "the guest's card says Guest");
            assert!(cx.debug_bounds("peer-held-guest-2").is_none(), "a trusted person's does not");
        }

        /// In a people chat the list spaces its own rows: a run's row (and one after it) keeps the turn gap from what
        /// is above it, never flush against the last bubble.
        #[gpui::test]
        fn a_people_chats_run_rows_keep_the_turn_gap(cx: &mut TestAppContext) {
            init(cx);
            super::stage(super::call_card_fixture());
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
            // Contract change: a finished run's card leads its answer (run 1 over bubble 2), so it keeps the gap from the
            // bubble above it; the live run stays at the foot, under the last bubble.
            let (above, last) = (cx.debug_bounds("peer-bubble-1").expect("Bo's bubble"), cx.debug_bounds("peer-bubble-2").expect("the last bubble"));
            let run0 = cx.debug_bounds("peer-run-0").expect("the live run");
            let run1 = cx.debug_bounds("peer-run-1").expect("the finished run");
            let want = crate::chat::items::TURN_GAP;
            for (what, gap) in [("under the last bubble", f32::from(run0.top() - last.bottom())), ("a finished run's card under the bubble before it", f32::from(run1.top() - above.bottom()))] {
                assert!(gap >= want - 0.5, "{what}: {gap}, want at least {want}");
            }
        }

        /// A narrow window wraps a long bubble inside it, from either side: no bubble runs past the window's edge.
        #[gpui::test]
        fn a_long_bubble_wraps_inside_a_narrow_window(cx: &mut TestAppContext) {
            init(cx);
            let mut f = super::group_fixture();
            let long = "Checked fourteen links on the signup page and two of them still point at the old domain, Terms and Privacy.";
            let line = |seq: i64, from: &str| Entry::Message { host_seq: seq, from: from.into(), text: long.into(), msg: "text".into(), at: 0 };
            f.entries = vec![line(1, "priya"), line(2, "jordan")];
            super::stage(f);
            let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("peer:c2".into()), nova_shell::Chrome::Mac));
            cx.simulate_resize(gpui::size(gpui::px(720.), gpui::px(800.)));
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
            for sel in ["peer-bubble-0", "peer-bubble-1"] {
                let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
                assert!(f32::from(b.right()) <= 720. - 8., "{sel} stays inside the window: {b:?}");
                assert!(f32::from(b.size.height) > 40., "{sel} wrapped to more than one line: {b:?}");
            }
        }

        /// Decision rows on peer held-prompt and approval cards fill the card's inner width at PILL_H. Nov 26 owner
        /// call: one primary is weighted 60 to each quiet action's 40.
        #[gpui::test]
        fn peer_card_decision_rows_fill_their_cards(cx: &mut TestAppContext) {
            init(cx);
            let mut f = super::call_card_fixture();
            f.role = "host";
            for m in f.members.iter_mut().filter(|m| m.kind == "person") {
                m.role = if m.me { "owner".into() } else { "member".into() };
            }
            f.runs[0].1.local = true;
            f.runs[0].1.asks.push(("a1".into(), "Bash: ls".into()));
            f.held = vec![Held { id: 1, from: "bo".into(), from_name: "Bo".into(), agent: "codex".into(), text: "check the build".into(), why: "awaiting_owner".into() }];
            super::stage(f);
            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            view.update(cx, |v, cx| {
                v.approvals.push(peers::PeerApproval { run: "aa00aa00-4-codex".into(), id: "a1".into(), agent: "codex".into(), notes: vec![] });
                cx.notify();
            });
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));

            let once: &'static str = Box::leak(format!("peer-approval-once-0:{}", nova_data::sequence_core::approval::ONCE_REMOTE).into_boxed_str());
            assert!(cx.debug_bounds(once).is_some(), "with no terms the card says a yes covers this call only");
            let pad = 2.0 * nova_kit::units::sp_6;
            let pill_h = nova_kit::controls::card::PILL_H;
            let gap = nova_kit::controls::card::PILL_GAP;
            for (card_sel, row_sel, cells) in [
                ("peer-held-1", "peer-held-row-1", vec!["peer-held-row-1-0", "peer-held-row-1-1"]),
                // Contract change (Always allow scopes): a card whose yes the hub does not keep (here no hub question
                // at all) offers Allow and Deny only.
                ("peer-approval-0", "peer-approval-row-0", vec!["peer-approval-row-0-0", "peer-approval-row-0-1"]),
            ] {
                let card = cx.debug_bounds(card_sel).unwrap_or_else(|| panic!("{card_sel} drawn"));
                let row = cx.debug_bounds(row_sel).unwrap_or_else(|| panic!("{row_sel} drawn"));
                let inner = f32::from(card.size.width) - pad;
                assert!((f32::from(row.size.width) - inner).abs() <= 2.0, "{row_sel} fills {card_sel}: row={row:?} inner={inner}");
                let bs: Vec<_> = cells.iter().map(|s| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"))).collect();
                let sum: f32 = bs.iter().map(|b| f32::from(b.size.width)).sum();
                let gaps = gap * (bs.len() - 1) as f32;
                assert!((sum + gaps - f32::from(row.size.width)).abs() <= 2.0, "{row_sel}: buttons + gaps fill row: sum={sum} gaps={gaps} row={row:?}");
                for (sel, b) in cells.iter().zip(&bs) {
                    assert!((f32::from(b.size.height) - pill_h).abs() <= 0.5, "{sel}: height {pill_h}: {b:?}");
                }
                match row_sel {
                    "peer-held-row-1" => {
                        assert!((f32::from(bs[0].size.width) / sum - 0.60).abs() <= 0.02, "peer held row splits 60/40: {bs:?}");
                    }
                    "peer-approval-row-0" => {
                        assert!((f32::from(bs[0].size.width) / sum - 0.60).abs() <= 0.02, "peer approval primary takes 60 of 100 parts: {bs:?}");
                    }
                    _ => {}
                }
            }
        }

        /// A peer chat's approval card follows the hub's terms like every other card. A run a
        /// peer asked for keeps no rule, so its card offers Allow and Deny, no Always allow, and says a yes covers this
        /// call only.
        #[gpui::test]
        fn a_peer_cards_yes_covers_this_call_only_and_it_offers_no_always_allow(cx: &mut TestAppContext) {
            use nova_data::sequence_core::approval::{Decision, Mode, ONCE_REMOTE};
            init(cx);
            cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("peer-card-once"), cx));
            let api = cx.update(|cx| nova_data::api(cx).unwrap());
            let run = "aa00aa00-4-codex".to_string();
            api.hub.set_run_peer(&run, Mode::Ask);
            let (hub, r) = (api.hub.clone(), run.clone());
            let (tx, answered) = std::sync::mpsc::channel();
            nova_data::seq_shell::rt::spawn(async move {
                let _ = tx.send(hub.request(&r, "Bash", nova_data::serde_json::json!({ "command": "rm -rf build" })).await);
            });
            let mut id = None;
            for _ in 0..500 {
                if let Some(q) = api.approvals_pending().into_iter().next() {
                    id = Some(q.id().to_string());
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let id = id.expect("the peer's question waits");
            let mut f = super::call_card_fixture();
            f.role = "host";
            for m in f.members.iter_mut().filter(|m| m.kind == "person") {
                m.role = if m.me { "owner".into() } else { "member".into() };
            }
            f.runs[0].1.local = true;
            f.runs[0].1.asks.push((id.clone(), "Bash: rm -rf build".into()));
            super::stage(f);
            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            view.update(cx, |v, cx| {
                v.approvals.push(peers::PeerApproval { run: run.clone(), id: id.clone(), agent: "codex".into(), notes: vec![] });
                cx.notify();
            });
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
            assert!(cx.debug_bounds("peer-approval-row-0-0").is_some() && cx.debug_bounds("peer-approval-row-0-1").is_some(), "Allow and Deny");
            assert!(cx.debug_bounds("peer-approval-row-0-2").is_none(), "no third button: Always allow is gone");
            let once: &'static str = Box::leak(format!("peer-approval-once-0:{ONCE_REMOTE}").into_boxed_str());
            assert!(cx.debug_bounds(once).is_some(), "the card says a yes covers this call only");
            assert!(api.respond_approval(id, Decision::Allow));
            assert_eq!(answered.recv_timeout(Duration::from_secs(5)).unwrap(), Decision::Allow);
        }

        /// A shared file in a peer chat draws as the one attachment card (not the old 30 px 8-corner box), and
        /// secondary peer actions ("Note", "Done") use the grey quiet pill rather than an outline.
        #[gpui::test]
        fn a_shared_file_uses_the_message_chip(cx: &mut TestAppContext) {
            init(cx);
            let mut f = super::call_card_fixture();
            f.entries = vec![Entry::Artifact { host_seq: 1, from: "ana".into(), hash: "h1".into(), name: "spec.pdf".into(), mime: "application/pdf".into(), size: 2048 }];
            super::stage(f);
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
            let chip = cx.debug_bounds("peer-file-chip-0").expect("shared file chip");
            // Contract change (the thin outlined pill looked wrong for an attachment):
            // a shared file is the kit's one attachment card, every chat's file height.
            let want = nova_kit::controls::attachment::ATTACH_H;
            assert!((f32::from(chip.size.height) - want).abs() <= 0.5, "uses the attachment card's height {want}: {chip:?}");
        }

        /// Held prompt and approval cards omit raw wire reasons and redundant grey labels ("awaiting_owner", "approval
        /// waiting"), while keeping real facts ("Waiting for this computer", a tool ask label).
        #[gpui::test]
        fn peer_cards_omit_redundant_grey_labels_and_raw_wire_reasons(cx: &mut TestAppContext) {
            init(cx);
            let mut f = super::call_card_fixture();
            f.role = "host";
            for m in f.members.iter_mut().filter(|m| m.kind == "person") {
                m.role = if m.me { "owner".into() } else { "member".into() };
            }
            f.runs[0].1.local = true;
            f.runs[0].1.asks.push(("a2".into(), "Bash: ls".into()));
            f.held = vec![
                Held { id: 1, from: "bo".into(), from_name: "Bo".into(), agent: "codex".into(), text: "check the build".into(), why: "awaiting_owner".into() },
                Held { id: 2, from: "ana".into(), from_name: "Ana".into(), agent: "codex".into(), text: "run tests".into(), why: "sink_unavailable".into() },
            ];
            super::stage(f);
            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            view.update(cx, |v, cx| {
                v.approvals.push(peers::PeerApproval { run: "aa00aa00-4-codex".into(), id: "a1".into(), agent: "codex".into(), notes: vec![] });
                v.approvals.push(peers::PeerApproval { run: "aa00aa00-4-codex".into(), id: "a2".into(), agent: "codex".into(), notes: vec![] });
                cx.notify();
            });
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
            assert!(cx.debug_bounds("peer-held-why-1").is_none(), "awaiting_owner is omitted, never shown raw");
            assert!(cx.debug_bounds("peer-held-why-2").is_some(), "sink_unavailable keeps its plain reason");
            assert!(cx.debug_bounds("peer-approval-ask-0").is_none(), "no redundant 'approval waiting' label");
            assert!(cx.debug_bounds("peer-approval-ask-1").is_some(), "a real tool ask label stays");
        }

        /// Another person's computer on the in-memory network (the test pumps it; the app's pump thread runs on
        /// its own). Never a real key, socket or account.
        fn raw(net: &MemNetwork, name: &str) -> Machine {
            let net = net.clone();
            let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
            Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), name, f, now_ms()).unwrap()
        }

        /// Pumps `rm` (the raw machine) until `done` holds; the app's node pumps itself on `spawn_pump`'s thread, an
        /// extra `pump` here only hurries it along (never a `take_*`: those queues are the pump thread's).
        fn wait_rm(what: &str, pa: &Peers, rm: &mut Machine, mut done: impl FnMut(&Peers, &mut Machine) -> bool) {
            let mut seen: Vec<String> = vec![];
            for _ in 0..1200 {
                rm.pump(now_ms()).unwrap();
                let _ = pa.with(|m| m.pump(now_ms()));
                seen.extend(rm.take_events().into_iter().map(|(t, _)| t));
                if done(pa, rm) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            panic!("never happened: {what}; rm heard {seen:?}");
        }

        /// `pa` and `rm` become friends: the maker side wrote a friend code, the other side redeemed it, the maker
        /// said yes, and the network carried it. `maker_is_app`: the app's machine wrote the code.
        fn friend(maker_is_app: bool, pa: &Peers, rm: &mut Machine) {
            // Backdate invite/redeem by REDEEM_RETRY_MS so the very next `now_ms()` pump retries for the approval
            // instead of idling 30 s of real wall time per test (same protocol, zero production change).
            let t0 = now_ms() - nova_data::seq_shell::peers::machine::REDEEM_RETRY_MS;
            let code = if maker_is_app {
                pa.with(|m| m.create_invite("friend", None, false, None, t0))
            } else {
                rm.create_invite("friend", None, false, None, t0)
            }
            .unwrap()["code"]
                .as_str()
                .unwrap()
                .to_string();
            let req;
            if maker_is_app {
                // `others` pumps the maker (the app's pump thread would catch up on its own; this only hurries it).
                let pa2 = pa.clone();
                rm.redeem_blocking(&code, true, t0, || {
                    let _ = pa2.with(|m| m.pump(t0));
                })
                .unwrap();
                req = pa.with(|m| Ok(m.pending_joins())).unwrap()[0]["request"].as_str().unwrap().to_string();
                pa.with(|m| m.approve_join(&req, true, t0)).unwrap();
            } else {
                // `others` pumps the maker (the raw machine), which the app's own pump never drives.
                pa.with(|m| m.redeem_blocking(&code, true, t0, || rm.pump(t0).unwrap())).unwrap();
                req = rm.pending_joins()[0]["request"].as_str().unwrap().to_string();
                rm.approve_join(&req, true, t0).unwrap();
            }
            wait_rm("the yes reaches both", pa, rm, |pa, rm| {
                rm.list_friends()["friends"].as_array().is_some_and(|f| !f.is_empty())
                    && pa.with(|m| Ok(m.list_friends())).unwrap()["friends"].as_array().is_some_and(|f| !f.is_empty())
            });
        }

        /// Pumps the foreground until the view holds `done` (the bus and the pump thread answer on their own time),
        /// at most 60 s.
        fn wait_view(cx: &mut VisualTestContext, view: &gpui::Entity<PeerView>, done: impl Fn(&PeerView) -> bool) {
            for _ in 0..600 {
                cx.run_until_parked();
                if view.read_with(cx, |v, _| done(v)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            panic!("the view never held: {:?}", view.read_with(cx, |v, _| (v.title.clone(), v.members.len(), v.entries.len(), v.runs.len(), v.runs.clone(), v.approvals.len())));
        }

        /// `wait_view` for waits whose answer only moves while `rm` pumps: a raw machine's frames go out on its
        /// `pump`, the app's machine pumps itself (an extra `pump` here only hurries it).
        fn wait_wire(cx: &mut VisualTestContext, pa: &Peers, rm: &mut Machine, view: &gpui::Entity<PeerView>, done: impl Fn(&PeerView) -> bool) {
            for _ in 0..600 {
                let _ = rm.pump(now_ms());
                let _ = pa.with(|m| m.pump(now_ms()));
                cx.run_until_parked();
                if view.read_with(cx, |v, _| done(v)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            panic!("the view never held: {:?}", view.read_with(cx, |v, _| (v.title.clone(), v.members.len(), v.entries.len(), v.runs.len(), v.runs.clone(), v.approvals.len())));
        }

        /// Ticket 371: the call card carries the facts of a call on someone else's bot — the provider's
        /// logo, the model the run reported, the owner chip (the roster's `owner_chip` rule) and a
        /// "called by" line whenever the caller is not the owner. It shows none of them for a plain call.
        #[gpui::test]
        fn the_call_card_shows_provider_model_owner_and_caller(cx: &mut TestAppContext) {
            init(cx);
            let person = |id: &str, name: &str, key: &str, role: &str, me: bool| Member { id: id.into(), name: name.into(), kind: "person".into(), role: role.into(), key: key.into(), me, ..Default::default() };
            let agent = |id: &str, provider: &str, owner: &str, chip: bool| Member {
                id: id.into(), name: id.to_string(), kind: "agent".into(), agent: provider.into(),
                owner: owner.into(), owner_name: if owner == "ana" { "Ana".into() } else { "Bo".into() }, owner_chip: chip, ..Default::default()
            };
            super::stage(Staged {
                title: "Docs",
                role: "member",
                link: "online",
                members: vec![
                    person("ana", "Ana", "aa00aa00ff", "owner", false),
                    person("bo", "Bo", "bb00bb00ff", "member", false),
                    person("max", "Kai", "dd00dd00ff", "member", true),
                    agent("codex", "codex", "bo", true),
                    agent("claude", "claude", "ana", false),
                ],
                entries: vec![],
                runs: vec![
                    // Kai (this machine) called Bo's codex: caller != owner.
                    ("dd00dd00-7-codex".into(), RunShow { agent: "codex".into(), model: "GPT-6 Luna".into(), terminal: false, ..Default::default() }),
                    // Ana called her own claude: caller is the owner, and she hosts — no chip, no line.
                    ("aa00aa00-2-claude".into(), RunShow { agent: "claude".into(), terminal: false, ..Default::default() }),
                ],
                refusals: vec![],
                ..Default::default()
            });
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            let mut b = |sel: &'static str| cx.debug_bounds(sel).is_some();
            assert!(b("peer-run-called-0"), "Kai called Bo's codex: the card says who called");
            assert!(b("peer-run-owner-0"), "Bo's codex carries the owner chip");
            assert!(b("peer-run-model-0"), "the model the run reported is on the card");
            assert!(!b("peer-run-called-1"), "Ana called her own bot: no called-by line");
            assert!(!b("peer-run-owner-1"), "the chat owner's own bot carries no chip");
            assert!(!b("peer-run-model-1"), "a run that reported no model shows none");
        }

        /// An agent's reply in a people chat draws its work as the Assistant's track does: its calls fold under one
        /// working line ("Working for", "Worked for"), shut until pressed, with the words it streams below the line
        /// (they were one comma-joined caption over the answer).
        #[gpui::test]
        fn an_agent_reply_folds_its_steps_under_the_worked_for_track(cx: &mut TestAppContext) {
            init(cx);
            let mut s = call_card_fixture();
            s.runs[1].1.steps = vec!["Read docs/notes.md".into()];
            super::stage(s);
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
            let line = cx.debug_bounds("work-row-0").expect("the live run's working line");
            assert!(cx.debug_bounds("step-row-0-0").is_none(), "its steps start folded");
            let words = cx.debug_bounds("peer-run-text-0").expect("the words it streams");
            assert!(words.top() >= line.bottom(), "the words stand below the line: {words:?} {line:?}");
            assert!(cx.debug_bounds("work-row-1").is_some(), "the finished run keeps its Worked for line");
            cx.simulate_click(line.center(), gpui::Modifiers::default());
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
            assert!(cx.debug_bounds("step-row-0-0").is_some() && cx.debug_bounds("step-row-0-1").is_some(), "a press opens its steps, one row each");
        }

        #[test]
        fn a_finished_run_says_how_long_it_worked() {
            let t0 = std::time::Instant::now();
            let r = RunShow { started: Some(t0), ended: Some(t0 + std::time::Duration::from_secs(75)), terminal: true, outcome: "finished".into(), ..Default::default() };
            assert_eq!(run_duration(&r), "1m 15s");
            assert_eq!(step_glyph("Read src/parser.rs"), "file");
            assert_eq!(step_glyph("Ran cargo test"), "play");
            assert_eq!(step_glyph("Searched for TODO"), "search");
            assert_eq!(step_glyph("Called a tool"), "wrench");
        }

        /// Multiplayer: a member reads a shared thread here, so its lines are selectable like a thread's. The quote
        /// button opens the quote menu, and "Reply here" puts the passage, quoted, in this chat's box.
        #[gpui::test]
        fn a_peer_chats_lines_are_selectable_and_quote_into_its_box(cx: &mut TestAppContext) {
            init(cx);
            super::stage(Staged {
                title: "Signup",
                role: "member",
                link: "online",
                members: vec![Member { id: "ana".into(), name: "Ana".into(), kind: "person".into(), role: "owner".into(), key: "aa00aa00ff".into(), ..Default::default() }],
                entries: vec![Entry::Message { host_seq: 1, from: "ana".into(), text: "Keep the first step to one field.".into(), msg: String::new(), at: 0 }],
                ..Default::default()
            });
            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            assert!(cx.debug_bounds("sel:peer:msg-0").is_some(), "the line is a selectable run");
            let take = quote_owner(view.downgrade());
            cx.update(|window, cx| take("peer:msg-0", "one field".into(), nova_kit::overlays::Rect::new(200., 200., 26., 26.), window, cx));
            assert!(cx.update(|_, cx| overlays::is_open(crate::chat::view::QUOTE_MENU, cx)), "the quote menu opens");
            view.update_in(cx, |v, window, cx| v.quote_here("one field", window, cx));
            assert_eq!(view.read_with(cx, |v, cx| v.field.read(cx).text(cx)), "\u{201c}one field\u{201d} ");
        }

        /// A message for a computer that is off: a member's send says "Waiting for" its host, then "Kept for" once it
        /// sits in the host's mailbox; the host's own message says the same under it per person, and nothing once read.
        /// Controls: another send's event changes nothing, and a held send keeps its own word.
        #[gpui::test]
        fn a_message_for_a_computer_that_is_off_says_waiting_then_kept_then_nothing(cx: &mut TestAppContext) {
            init(cx);
            super::stage(super::dm_fixture());
            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            view.update(cx, |v, cx| {
                v.pending.push(Pending { seq: 9, text: "On my way".into(), state: "sending", to: String::new() });
                v.pending.push(Pending { seq: 10, text: "Ask first".into(), state: "held", to: String::new() });
                v.note_mailbox(&json!({ "chat_id": "c2", "of": 9, "state": "waiting", "to": "Priya Shah", "key": "ee" }));
                v.note_mailbox(&json!({ "chat_id": "c2", "of": 10, "state": "waiting", "to": "Priya Shah", "key": "ee" }));
                cx.notify();
            });
            cx.update(|w, cx| w.draw(cx).clear(cx));
            cx.run_until_parked();
            let word = |v: &PeerView, i: usize| pending_tag(v.pending[i].state, &v.pending[i].to).to_string();
            view.read_with(cx, |v, _| {
                assert_eq!(word(v, 0), "Waiting for Priya Shah");
                assert_eq!(word(v, 1), "Waiting for the host", "a held send keeps its word");
            });
            assert!(cx.debug_bounds("peer-pending-word-0").is_some(), "the word is drawn under the send");
            view.update(cx, |v, _| v.note_mailbox(&json!({ "chat_id": "c2", "of": 9, "state": "kept", "to": "Priya Shah", "key": "ee" })));
            view.read_with(cx, |v, _| assert_eq!(word(v, 0), "Kept for Priya Shah"));
            view.update(cx, |v, _| {
                v.note_mailbox(&json!({ "chat_id": "c2", "host_seq": 6, "state": "kept", "to": "Priya Shah", "key": "ee" }));
                v.note_mailbox(&json!({ "chat_id": "c2", "host_seq": 6, "state": "waiting", "to": "Ana", "key": "aa" }));
            });
            view.read_with(cx, |v, _| assert_eq!(away_tag(&v.away[&6]).as_deref(), Some("Waiting for Ana"), "waiting first"));
            view.update(cx, |v, _| v.note_mailbox(&json!({ "chat_id": "c2", "host_seq": 6, "state": "read", "to": "Ana", "key": "aa" })));
            view.read_with(cx, |v, _| assert_eq!(away_tag(&v.away[&6]).as_deref(), Some("Kept for Priya Shah")));
            view.update(cx, |v, _| v.note_mailbox(&json!({ "chat_id": "c2", "host_seq": 6, "state": "read", "to": "Priya Shah", "key": "ee" })));
            view.read_with(cx, |v, _| assert!(v.away.is_empty(), "read: nothing"));
        }

        /// Instagram and X DMs: a people chat draws bubbles, the person's on the right. A sender's lines group into a
        /// run 2 apart, with 24 between turns; their face sits beside the last of each run only; Sent sits under the
        /// person's last bubble only. Control: a shared thread's chat (`n<id>`) keeps its rows.
        #[gpui::test]
        fn a_people_chat_draws_runs_of_bubbles_with_one_face_and_sent_under_the_last(cx: &mut TestAppContext) {
            init(cx);
            super::stage(super::dm_fixture());
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            let b = |cx: &mut VisualTestContext, i: usize| cx.debug_bounds(Box::leak(format!("peer-bubble-{i}").into_boxed_str())).unwrap_or_else(|| panic!("bubble {i}"));
            let (p0, p1, j2, j3) = (b(cx, 0), b(cx, 1), b(cx, 2), b(cx, 3));
            assert!(f32::from(j2.right()) > f32::from(p0.right()) + 100., "the person's bubbles sit on the right: {p0:?} {j2:?}");
            let gap = |a: gpui::Bounds<gpui::Pixels>, b: gpui::Bounds<gpui::Pixels>| f32::from(b.top()) - f32::from(a.bottom());
            assert!((gap(p0, p1) - 2.).abs() <= 0.5, "one run, 2 apart (BRAND People chat run): {}", gap(p0, p1));
            assert!((gap(j2, j3) - 2.).abs() <= 0.5, "the person's run, 2 apart: {}", gap(j2, j3));
            // Contract change: the kit's turn gap, Reason's 16 (was 24).
            let turn = crate::chat::items::TURN_GAP;
            assert!((gap(p1, j2) - turn).abs() <= 0.5, "{turn} between turns: {}", gap(p1, j2));
            assert!(cx.debug_bounds("peer-run-face-0").is_none() && cx.debug_bounds("peer-run-face-1").is_some(), "one face, beside the run's last bubble");
            assert!(cx.debug_bounds("peer-run-face-2").is_none() && cx.debug_bounds("peer-run-face-3").is_none(), "no face beside the person's own");
            let sent = cx.debug_bounds("peer-sent").expect("Sent under the last bubble");
            assert!(f32::from(sent.top()) >= f32::from(b(cx, 5).bottom()), "under the last bubble: {sent:?}");
            assert!(cx.debug_bounds("peer-name-0").is_none(), "a one-to-one chat names no one");
            super::stage(super::dm_fixture());
            let (_rows, cx) = cx.add_window_view(|_, cx| PeerView::new("n12", cx));
            cx.run_until_parked();
            assert!(cx.debug_bounds("peer-bubble-0").is_none() && cx.debug_bounds("peer-msg-0").is_some(), "a shared thread keeps its rows");
        }

        /// Chats handoff #1: a send still flying in a people chat waits as the person's own bubble on the right with its
        /// state under it, not the old name-and-text row; a shared thread's chat keeps the row (control).
        #[gpui::test]
        fn a_pending_send_in_a_people_chat_is_the_persons_bubble(cx: &mut TestAppContext) {
            init(cx);
            for (chat, bubble) in [("c2", true), ("n12", false)] {
                super::stage(super::dm_fixture());
                let (view, cx) = cx.add_window_view(|_, cx| PeerView::new(chat, cx));
                cx.run_until_parked();
                view.update(cx, |v, cx| {
                    v.pending.push(Pending { seq: 99, text: "On my way".into(), state: "sending", to: String::new() });
                    cx.notify();
                });
                cx.update(|w, cx| w.draw(cx).clear(cx));
                cx.run_until_parked();
                let row = cx.debug_bounds("peer-pending-0").expect("the pending send is drawn");
                assert_eq!(cx.debug_bounds("peer-pending-bubble-0").is_some(), bubble, "{chat}: a bubble only in a people chat");
                if bubble {
                    let (b, mine) = (cx.debug_bounds("peer-pending-bubble-0").unwrap(), cx.debug_bounds("peer-bubble-5").expect("the person's last bubble"));
                    assert!((f32::from(b.right()) - f32::from(mine.right())).abs() <= 0.5, "on the right, with the person's own: {b:?} {mine:?}");
                    assert!(b.top() >= mine.bottom() && b.bottom() <= row.bottom(), "after the list, its state under it: {b:?} in {row:?}");
                }
            }
        }

        /// A people chat's line shows its time on hover, from its sender's sent_at, on the side away from the
        /// sender; none at rest, and none for an item stored without a time (control).
        #[gpui::test]
        fn a_bubbles_hover_shows_the_time_it_was_sent(cx: &mut TestAppContext) {
            init(cx);
            let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
            let at = super::SAMPLE_AT + 3 * 60_000;
            assert_eq!(super::sent_label(at), Some(crate::chat::real::time_label(at)), "the label is the sender's clock");
            assert!(super::sent_label(at).is_some_and(|w| !w.is_empty()) && super::sent_label(0).is_none());
            for (timed, want) in [(true, true), (false, false)] {
                let mut f = super::dm_fixture();
                if !timed {
                    if let Entry::Message { at, .. } = &mut f.entries[3] {
                        *at = 0;
                    }
                }
                super::stage(f);
                let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
                cx.run_until_parked();
                assert!((0..6).all(|i| cx.debug_bounds(sel(format!("peer-time-{i}"))).is_none()), "no time at rest");
                let row = cx.debug_bounds("peer-msg-3").expect("Jordan's line");
                cx.simulate_mouse_move(gpui::point(row.center().x, row.center().y), None, gpui::Modifiers::none());
                cx.executor().advance_clock(std::time::Duration::from_millis(600));
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
                let time = cx.debug_bounds("peer-time-3");
                assert_eq!(time.is_some(), want, "timed {timed}");
                if let Some(time) = time {
                    let bubble = cx.debug_bounds("peer-bubble-3").unwrap();
                    assert!(time.right() <= bubble.left(), "left of the person's own bubble: {time:?} {bubble:?}");
                }
                assert!(cx.debug_bounds("peer-time-2").is_none(), "only the hovered line");
            }
        }

        /// Instagram and X DMs: a people chat's top is only the header pill (no link line, no member strip; its people
        /// are behind the (i)), and its box names who it goes to: "Message Priya Shah" one to one, "Message Launch
        /// crew" in a group. Control: a shared thread's chat keeps its link line, strip and plain words. Contract
        /// change (DECISIONS 4, "People DMs and group chats: Instagram or X DMs"): the DM's box said her
        /// first name only, where a sample DM's says the full one; every person's DM now says the full name.
        #[gpui::test]
        fn a_people_chat_has_no_roster_on_top_and_its_box_names_who_it_goes_to(cx: &mut TestAppContext) {
            init(cx);
            for (fixture, chat, want, _people) in [
                (super::dm_fixture(), "c2", "Message Priya Shah", true),
                (super::group_fixture(), "c2", "Message Launch crew", true),
                (super::dm_fixture(), "n12", super::PLACEHOLDER, false),
            ] {
                super::stage(fixture);
                let (view, cx) = cx.add_window_view(|_, cx| PeerView::new(chat, cx));
                cx.run_until_parked();
                let hint = view.read_with(cx, |v, cx| v.field.read(cx).area.read(cx).placeholder().to_string());
                assert_eq!(hint, want, "{chat}");
                let top = (cx.debug_bounds("peer-link").is_some(), cx.debug_bounds("peer-member-0").is_some());
                // Contract change: a shared thread's chat that is fine drops them too (`people` false); its people are the
                // People button's, and "Hosted here" said nothing new.
                assert_eq!(top, (false, false), "{chat}: no link line or member strip on a chat that is fine");
            }
        }

        /// A group of people names each sender over the first bubble of their run; a Pilot called in by @ answers in
        /// bubbles with its face beside the last; Sent only follows the person's own last line.
        #[gpui::test]
        fn a_group_names_each_run_and_a_pilot_answers_in_bubbles(cx: &mut TestAppContext) {
            init(cx);
            super::stage(super::group_fixture());
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            assert!(cx.debug_bounds("peer-name-0").is_some() && cx.debug_bounds("peer-name-1").is_some(), "Priya and Bo named");
            assert!(cx.debug_bounds("peer-name-2").is_none(), "never the person's own");
            assert!(cx.debug_bounds("peer-name-3").is_some() && cx.debug_bounds("peer-name-4").is_none(), "the Pilot named once over its run");
            assert!(cx.debug_bounds("peer-bubble-4").is_some(), "the Pilot answers in a bubble");
            let faces = (cx.debug_bounds("peer-run-face-3").is_some(), cx.debug_bounds("peer-run-face-4").is_some());
            assert_eq!(faces, (false, true), "its face beside its run's last");
            assert!(cx.debug_bounds("peer-sent").is_some());
        }

        #[test]
        fn a_bubble_inside_a_run_joins_on_the_senders_side() {
            use gpui::Styled;
            // Contract change: the kit's bubble tokens (Reason's 18), not BRAND's old 20.
            let (r20, r6) = (gpui::AbsoluteLength::from(u(nova_kit::units::radius::BUBBLE)), gpui::AbsoluteLength::from(u(nova_kit::units::radius::BUBBLE_TAIL)));
            let corners = |mine, head| {
                let mut d = super::bubble(mine, head);
                let r = d.style().corner_radii.clone();
                [r.top_left, r.top_right, r.bottom_right, r.bottom_left]
            };
            assert_eq!(corners(false, true), [Some(r20), Some(r20), Some(r20), Some(r6)], "a run's first: the tail at the bottom left");
            assert_eq!(corners(false, false), [Some(r6), Some(r20), Some(r20), Some(r6)], "inside a run: joined at the top left too");
            assert_eq!(corners(true, false), [Some(r20), Some(r6), Some(r6), Some(r20)], "the person's: joined on the right");
        }

        /// The refusal card is one caption above the composer, sharing its right edge.
        /// A refusal for another chat, a missing chat id, or a lookalike topic does not land here.
        #[gpui::test]
        fn the_refusal_card_sits_above_the_composer(cx: &mut TestAppContext) {
            init(cx);
            super::stage(prompt_refused_fixture());
            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            let card = cx.debug_bounds("peer-refusal-0").expect("the refusal card");
            let composer = cx.debug_bounds("peer-composer").expect("the composer");
            assert!(f32::from(card.bottom()) <= f32::from(composer.top()) + 1., "the card sits above the composer: {card:?} {composer:?}");
            assert!((f32::from(card.right()) - f32::from(composer.right())).abs() <= 1., "the card's right edge matches the composer: {card:?} {composer:?}");
            let send = cx.debug_bounds("peer-chat-send").expect("send");
            // Contract change (two layers at rest read too thick beside Reason Machines' and Grokbot's thinner boxes): the kit's one row at rest.
            assert!((f32::from(composer.size.height) - nova_kit::controls::composer::PILL_H).abs() <= 1., "the composer is the kit's one row: {composer:?}");
            // Contract change (Reason's send bar): the kit's send circle is 28.
            let d = nova_kit::controls::composer::SEND_D;
            assert!((f32::from(send.size.height) - d).abs() <= 1. && (f32::from(send.size.width) - d).abs() <= 1., "the send is the kit's send circle: {send:?}");
            view.update(cx, |v, cx| {
                assert!(!v.note_prompt_refused("peer://prompt_refused", &json!({ "chat_id": "other", "agent": "claude", "from": "bo" })));
                assert!(!v.note_prompt_refused("peer://prompt_refused", &json!({ "agent": "claude", "from": "bo" })));
                assert!(!v.note_prompt_refused("peer://prompt_refused-extra", &json!({ "chat_id": "c2", "agent": "claude", "from": "bo" })));
                assert_eq!(v.refusals.len(), 1, "another chat, a missing id, and a lookalike topic add nothing");
                assert!(v.note_prompt_refused("peer://prompt_refused", &json!({ "chat_id": "c2", "agent": "claude", "from": "jordan" })));
                assert_eq!(refusal_caption(&v.members, "claude", "jordan"), "You called claude, but it did not run.");
                v.refresh(cx);
                assert_eq!(v.refusals.len(), 2, "a refresh does not drop a refusal; nothing is stored");
            });
        }

        /// Where the chat moved away from: one card says where it runs now, nothing reads as ended, and no box asks for
        /// words this computer can no longer send. On a friend's it is the same card over the box, and the chat goes on.
        #[gpui::test]
        fn a_moved_chat_says_where_it_runs_in_one_card(cx: &mut TestAppContext) {
            init(cx);
            super::stage(moved_away_fixture());
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            assert!(cx.debug_bounds("peer-moved").is_some(), "the moved card");
            assert!(cx.debug_bounds("peer-ended").is_none() && cx.debug_bounds("peer-link").is_none(), "nothing says ended");
            assert!(cx.debug_bounds("peer-composer").is_none(), "no box where the chat cannot go on");
        }

        /// A team chat whose team someone else runs waits for that person's computer before it can move: the top line
        /// names them, so the person keeps this computer on. Nothing shows while no move waits.
        #[gpui::test]
        fn a_waiting_move_names_whose_computer_it_waits_on(cx: &mut TestAppContext) {
            init(cx);
            super::stage(move_waiting_fixture());
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            assert!(cx.debug_bounds("peer-move-waiting").is_some(), "the waiting line");
            assert!(cx.debug_bounds("peer-composer").is_some(), "the chat still runs here");
            assert!(move_waiting_line("Bo Lindqvist").contains("Bo Lindqvist's computer"), "{}", move_waiting_line("Bo Lindqvist"));
        }

        #[gpui::test]
        fn no_waiting_move_shows_no_line(cx: &mut TestAppContext) {
            init(cx);
            super::stage(group_fixture());
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            assert!(cx.debug_bounds("peer-move-waiting").is_none() && cx.debug_bounds("peer-link").is_none(), "nothing waits");
        }

        #[gpui::test]
        fn a_friends_chat_says_the_owner_moved_it_and_goes_on(cx: &mut TestAppContext) {
            init(cx);
            super::stage(host_moved_fixture());
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            let card = cx.debug_bounds("peer-moved").expect("the moved card");
            let composer = cx.debug_bounds("peer-composer").expect("the box stays");
            assert!(f32::from(card.bottom()) <= f32::from(composer.top()) + 1., "the card sits above the box: {card:?} {composer:?}");
            assert!(cx.debug_bounds("peer-ended").is_none(), "it did not end");
        }

        /// Rewritten (one box on every chat surface): the room's box is the kit's chat box itself, no
        /// longer a hand-built copy of its look (was: one `ButtonKind::Send` circle built here, a bare 28 px "+").
        /// 459's card layout fixes stay: the box stands one foot over the floor and the link line clears the roster.
        #[gpui::test]
        fn the_a2a_composer_is_the_kit_chat_box_and_stays_pinned(cx: &mut TestAppContext) {
            // Grep-derived: no send or + is built here (the patterns are built so this test's source never counts).
            const SRC: &str = include_str!("peer.rs");
            let circle = ["ButtonKind::", "Send)"].concat();
            assert_eq!(SRC.matches(&circle).count(), 0, "no send circle of its own");
            assert_eq!(SRC.matches(&["Composer::", "new(BOX_ID"].concat()).count(), 1, "the kit's box");

            init(cx);
            super::stage(call_card_fixture());
            // Changed contract (Nov 23, Instagram and X DMs): a people chat draws no link line or member strip, so the
            // layout is read on a shared thread's chat (`n7`), which keeps both.
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("n7", cx));
            cx.run_until_parked();
            let send = cx.debug_bounds("peer-chat-send").expect("the composer's send");
            // Contract change (Reason's send bar): the kit's send circle is 28.
            let d = nova_kit::controls::composer::SEND_D;
            assert!((f32::from(send.size.height) - d).abs() <= 1. && (f32::from(send.size.width) - d).abs() <= 1., "the send is the kit's 28 px circle: {send:?}");
            let add = cx.debug_bounds("peer-chat-add").expect("the kit's +");
            assert!((f32::from(add.size.height) - d).abs() <= 0.5, "the + is the kit's round button, send's size: {add:?}");
            let composer = cx.debug_bounds("peer-chat-box").expect("the kit's box");
            // Contract change (two layers at rest read too thick beside Reason Machines' and Grokbot's thinner boxes): the kit's one row at rest.
            assert!((f32::from(composer.size.height) - nova_kit::controls::composer::PILL_H).abs() <= 1., "the kit's one row: {composer:?}");
            let window_h = cx.update(|window, _| f32::from(window.viewport_size().height));
            let foot = window_h - f32::from(composer.bottom());
            assert!((foot - crate::chat::view::COMPOSER_FOOT).abs() <= 0.5, "the box stands one foot over the floor: {foot}");
            // Contract change: an online chat draws no link line or member strip over its lines.
            assert!(cx.debug_bounds("peer-link").is_none() && cx.debug_bounds("peer-member-2").is_none(), "no link line or roster over the lines");
        }

        /// An agent's line starts where a person's does (its mark sits in the
        /// 24 px gutter a person's disc fills), and the name and body no longer touch.
        #[gpui::test]
        fn an_agents_line_shares_the_person_gutter_and_rows_breathe(cx: &mut TestAppContext) {
            init(cx);
            super::stage(call_card_fixture());
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            let faces: Vec<_> = (0..40).filter_map(|i| cx.debug_bounds(Box::leak(format!("peer-face-agent-{i}").into_boxed_str()))).collect();
            assert!(!faces.is_empty(), "the fixture has an agent's message");
            for f in &faces {
                assert!((f32::from(f.size.width) - 24.).abs() <= 0.5, "the agent's mark fills the person gutter: {f:?}");
            }
            const SRC: &str = include_str!("peer.rs");
            let breathe = [".flex_col()\n", "                        // The rows were cramped"].concat();
            assert!(SRC.matches(&breathe).count() >= 2, "the message and thread rows space their lines");
        }

        /// Rewritten: the room's box is the kit's chat box itself, so its fill and hairline are the
        /// kit's own (its tests hold them); was a check that a hand-built bar copied them. The room's wrapper holds the
        /// box and nothing else.
        #[gpui::test]
        fn the_a2a_composer_box_is_the_kit_composer_box(cx: &mut TestAppContext) {
            init(cx);
            super::stage(call_card_fixture());
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.run_until_parked();
            let wrapper = cx.debug_bounds("peer-composer").expect("the room's box row");
            let boxed = cx.debug_bounds("peer-chat-box").expect("the kit's box");
            assert_eq!(wrapper, boxed, "the row is the kit's box and nothing else");
        }

        /// Ticket 528 (audit 4.3): the message list is the chat column — the first row's left edge
        /// is the composer's, at the 1404 px canvas width and at 1000 px. The centring wrapper had
        /// no width of its own, so it shrink-wrapped the list to its widest card and the rows sat
        /// 227 px right of the composer (measured on shots/504/call-card-dark.png).
        #[gpui::test]
        fn the_message_rows_start_on_the_composers_left_edge(cx: &mut TestAppContext) {
            init(cx);
            super::stage(call_card_fixture());
            let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            for w in [1404.0_f32, 1000.0] {
                cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(864.)));
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
                let row = cx.debug_bounds("peer-msg-0").expect("the first message row draws");
                let composer = cx.debug_bounds("peer-composer").expect("the composer draws");
                assert!(
                    (f32::from(row.origin.x) - f32::from(composer.origin.x)).abs() <= 1.0,
                    "{w} px wide: the first row starts on the composer's left edge: {row:?} vs {composer:?}"
                );
            }
        }

        /// Hovering a message in a peer chat drew the page for ever: the row's hover fade notified, the page column (a
        /// cached view) drew again, `page` made a new chat view, and the new view's row started unhovered again. The
        /// chat keeps one view across the column's redraws, so its rows keep their hover and the frame settles.
        #[gpui::test]
        fn a_peer_chat_keeps_one_view_while_its_page_redraws(cx: &mut TestAppContext) {
            init(cx);
            super::stage(super::link_fixture());
            let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("peer:dev-aa11".into()), nova_shell::Chrome::Mac));
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let built = super::views_built();
            for _ in 0..2 {
                cx.update(|window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                });
                cx.run_until_parked();
            }
            assert_eq!(super::views_built(), built, "the page column drew again on the chat's one view");
            let row = cx.debug_bounds("peer-msg-0").expect("the computer's message row draws");
            cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
            cx.run_until_parked();
            assert_eq!(super::views_built(), built, "a hovered message settles on the same view");
        }

        /// A "TC" bubble read as an ugly, unexplained message: a message from
        /// the person's other computer read "TC", the initials of the name it fell back to ("This computer"). It reads
        /// as that computer: a computer's glyph, and a name that says whose it is, over its first bubble.
        #[gpui::test]
        fn a_linked_computers_message_reads_as_that_computer(cx: &mut TestAppContext) {
            init(cx);
            let person = |id: &str, name: &str, key: &str, me: bool| Member { id: id.into(), name: name.into(), kind: "person".into(), key: key.into(), online: true, me, ..Default::default() };
            let link = Staged {
                title: "This computer",
                role: "member",
                link: "online",
                members: vec![person("me", "Kai", "aa00aa00aa00aa00", true), person("mac", "This computer", "bb00bb00bb00bb00", false)],
                entries: vec![Entry::Message { host_seq: 1, from: "mac".into(), text: "Start a coding thread on the Windows computer.".into(), msg: "text".into(), at: 0 }],
                ..Default::default()
            };
            super::stage(link);
            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("dev-0123456789abcdef01234567", cx));
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            assert!(cx.debug_bounds("peer-msg-0").is_some(), "the message draws");
            assert!(cx.debug_bounds("peer-face-device-0").is_some(), "a computer's glyph");
            assert!(cx.debug_bounds("peer-who-0").is_none(), "no initials disc");
            assert!(cx.debug_bounds("peer-name-0").is_some(), "its name over its first bubble");
            let name = cx.update(|_, cx| view.read(cx).name_of("mac"));
            assert_eq!(name.as_ref(), "Your other computer", "never another machine called This computer");
            // The header and the empty box say the same, never "This computer" over it or "Message This" under it.
            let hint = view.read_with(cx, |v, cx| v.field.read(cx).area.read(cx).placeholder().to_string());
            assert_eq!(hint, "Message your other computer", "the box names whose computer it goes to");
            // Contract change (DECISIONS 4): a link chat is one to one, so its bar is a person's DM's,
            // the computer's glyph and its name in the pill, no longer a plain title.
            let head = cx.update(|_, cx| view.read(cx).bar_name().to_string());
            assert_eq!(head, "Your other computer", "the header names it the same");
            // Control: a person in a people chat keeps their initials.
            assert_eq!(member_name(&person("bo", "Bo", "cc00", false)), "Bo");
        }

        /// The People button sits in the header's right slot (a "Chat | Contacts" switch read as an address
        /// book). Contract change: it replaces the switch, so `peer-view` no longer draws. Pressing it lists every member
        /// the roster shows (derive the set; a planted member missing fails, a stranger is not listed); pressing it
        /// again goes back to the chat.
        #[gpui::test]
        fn the_people_button_sits_in_the_header_and_lists_every_member(cx: &mut TestAppContext) {
            init(cx);
            let mut s = call_card_fixture();
            s.members.push(Member { id: "planted".into(), name: "Planted".into(), kind: "person".into(), ..Default::default() });
            let roster: Vec<String> = s.members.iter().map(|m| m.id.clone()).collect();
            super::stage(s);
            // Changed contract (Nov 23): only a shared thread's chat (`n7`) keeps the member strip on top; a people
            // chat's people are behind this button alone.
            let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("peer:n7".into()), nova_shell::Chrome::Mac));
            cx.run_until_parked();
            let slot = cx.debug_bounds("header-right").expect("the header's right slot draws");
            assert!(cx.debug_bounds("peer-view").is_none(), "the Chat | Contacts switch is gone");
            let sw = cx.debug_bounds("peer-people").expect("the People button draws");
            assert!(cx.debug_bounds("peer-people-count").is_some(), "the button says how many are in the chat");
            assert!(
                f32::from(sw.origin.x) >= f32::from(slot.origin.x) - 1.
                    && f32::from(sw.right()) <= f32::from(slot.right()) + 1.
                    && f32::from(sw.origin.y) >= f32::from(slot.origin.y) - 1.
                    && f32::from(sw.bottom()) <= f32::from(slot.bottom()) + 1.,
                "the button lies inside the header band: {sw:?} vs {slot:?}"
            );
            let toggle = cx.debug_bounds("peer-search-toggle").expect("search stays in the slot");
            assert!(
                f32::from(toggle.origin.x) >= f32::from(slot.origin.x) - 1. && f32::from(toggle.right()) <= f32::from(slot.right()) + 1.,
                "search stays in the header slot: {toggle:?} vs {slot:?}"
            );
            // Contract change: the chat no longer draws its members on top; the button lists them.
            for i in 0..roster.len() {
                assert!(cx.debug_bounds(Box::leak(format!("peer-member-{i}").into_boxed_str())).is_none(), "no member strip in the chat: {i}");
            }
            cx.simulate_click(sw.center(), gpui::Modifiers::none());
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            for id in &roster {
                assert!(
                    cx.debug_bounds(Box::leak(format!("peer-contact-{id}").into_boxed_str())).is_some(),
                    "a planted member missing from Contacts fails: {id}"
                );
            }
            assert!(cx.debug_bounds("peer-contact-stranger").is_none(), "a member the roster does not show is not listed");
            assert!(cx.debug_bounds("peer-composer").is_some() && cx.debug_bounds("peer-chat-send").is_some(), "the composer and send stay");
            // Contract change (the view stays, but not the way it opened):
            // the list opens in place, a panel hung under the People button over the thread, which stays where it was.
            // It replaced the whole chat column.
            assert!(cx.debug_bounds("peer-msg-0").is_some(), "the thread stays in place under the list");
            let panel = cx.debug_bounds("peer-contacts-panel").expect("the list is a panel");
            // It paints over the page, in the overlay layer, as a menu does: the thread under it is covered, not cut.
            assert_eq!(cx.update(|_, cx| nova_kit::overlays::open_id(cx)).as_deref(), Some("peer-people-panel"), "the panel is an overlay");
            let button = cx.debug_bounds("peer-people").unwrap();
            assert!(panel.top() >= button.bottom() && (f32::from(panel.right()) - f32::from(button.right())).abs() <= 24.0, "hung under the button, its right edge near the button's: {panel:?} {button:?}");
            let back = cx.debug_bounds("peer-people").expect("the People button stays while the list shows");
            cx.simulate_click(back.center(), gpui::Modifiers::none());
            cx.run_until_parked();
            assert_eq!(cx.update(|_, cx| nova_kit::overlays::open_id(cx)), None, "pressing it again closes the panel");
            // An overlay fades out as it closes; the chat is read once it has gone.
            nova_kit::motion::run_out();
            for _ in 0..2 {
                cx.update(|window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                });
                cx.run_until_parked();
            }
            assert!(cx.debug_bounds("peer-contacts").is_none() && cx.debug_bounds("peer-msg-0").is_some(), "pressing it again goes back to the chat");
            assert!(!super::contacts_on("n7"), "and the button reads closed");
        }

        /// Ticket 528 (audit 4.3): the thread's search toggle lives in the header's right slot
        /// like every other thread's (the channel's hdr-search), never drawn inside the body.
        #[gpui::test]
        fn the_search_toggle_sits_in_the_header_band(cx: &mut TestAppContext) {
            init(cx);
            super::stage(call_card_fixture());
            // Changed contract (Nov 23): the link line draws on a shared thread's chat (`n7`), not a people chat's.
            let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("peer:n7".into()), nova_shell::Chrome::Mac));
            cx.run_until_parked();
            let slot = cx.debug_bounds("header-right").expect("the header's right slot draws");
            let toggle = cx.debug_bounds("peer-search-toggle").expect("the search toggle draws");
            assert!(
                f32::from(toggle.origin.x) >= f32::from(slot.origin.x) - 1.
                    && f32::from(toggle.right()) <= f32::from(slot.right()) + 1.
                    && f32::from(toggle.origin.y) >= f32::from(slot.origin.y) - 1.
                    && f32::from(toggle.bottom()) <= f32::from(slot.bottom()) + 1.,
                "the toggle lies inside the header band: {toggle:?} vs {slot:?}"
            );
            // Contract change: an online chat has no link line; the body starts with its lines.
            let first = cx.debug_bounds("peer-msg-0").expect("the first line draws");
            assert!(f32::from(toggle.bottom()) <= f32::from(first.top()) + 1., "the toggle ends above the body: {toggle:?} vs {first:?}");
        }

        /// The host's own machine streams a member's prompt through the app's run pipeline: the chat's run card
        /// shows it working, its approval waits with the chat owner's buttons (Allow / Always allow / Deny — the
        /// decider is here), an Allow finishes the run and its answer lands in the thread.
        #[gpui::test]
        fn a_members_prompt_streams_on_the_host_and_the_owner_answers_its_approval(cx: &mut TestAppContext) {
            init(cx);
            cx.executor().allow_parking();
            let net = MemNetwork::new();
            cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_with("peer-view-host", nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default())), cx));
            let pa = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
            let mut rm = raw(&net, "Bo");
            rm.acknowledge(now_ms()).unwrap();
            friend(true, &pa, &mut rm);
            // The app hosts "Docs" with its claude, a folder, and member prompts on Ask: their calls ask.
            let dir = std::env::temp_dir().join(format!("peer-view-host-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            pa.with(|m| m.host_chat("c2", "Docs", Some(dir), &[("claude".into(), "Claude".into(), "claude".into())], Mode::Ask, None, now_ms())).unwrap();
            pa.with(|m| m.invite_to_chat("c2", &rm.key().to_hex(), now_ms())).unwrap();
            wait_rm("Bo is invited", &pa, &mut rm, |_, rm| !rm.invitations_view().as_array().is_none_or(|i| i.is_empty()));
            rm.accept_invite("c2", true, None, now_ms()).unwrap();
            wait_rm("Bo is in", &pa, &mut rm, |pa, rm| {
                rm.members("c2").is_ok_and(|ms| ms.iter().any(|p| p["id"] == "bo"))
                    && pa.with(|m| m.members("c2")).is_ok_and(|ms| ms.iter().any(|p| p["id"] == "bo"))
            });

            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            rm.send("c2", "@claude\nASK Bash git push", &["claude".into()], None, now_ms()).unwrap();
            wait_rm("the prompt reached the host's log", &pa, &mut rm, |pa, _| {
                pa.with(|m| m.messages("c2", 10)).is_ok_and(|ms| !ms.is_empty())
            });
            wait_rm("the run waits on its approval", &pa, &mut rm, |pa, _| {
                pa.with(|m| m.approvals("c2")).is_ok_and(|a| !a.is_empty())
            });
            wait_view(cx, &view, |v| !v.approvals.is_empty() && !v.runs.is_empty());
            view.read_with(cx, |v, _| {
                let (run, r) = &v.runs[0];
                assert!(r.local && r.agent == "claude", "the host's own run streams local: {run} {r:?}");
                assert_eq!(run_state(r), "Waiting for an approval");
                let a = &v.approvals[0];
                assert_eq!(a.run, *run);
                assert_eq!(decider_of(&v.members, &a.run), ("you".into(), true), "the chat owner decides it");
            });
            // The card's Allow answers what the run asks, one click per ask (the fake may raise a second one: its
            // "approve" path also fires on "approved" in the shared-project rule every peer prompt carries). An
            // empty list between two asks is not the end — the next ask can lag the last resolution — so the loop
            // watches until the run's terminal fold, answering each ask as it opens.
            for _ in 0..600 {
                let (ask, done) = view.read_with(cx, |v, _| {
                    (
                        v.approvals.first().map(|a| a.id.clone()),
                        !v.runs.is_empty() && v.runs.iter().all(|(_, r)| r.terminal),
                    )
                });
                if done {
                    break;
                }
                match ask {
                    Some(id) => {
                        view.update(cx, |v, cx| v.answer_approval(&id, Decision::Allow, cx));
                        wait_view(cx, &view, move |v| !v.approvals.iter().any(|a| a.id == id));
                    }
                    None => {
                        cx.run_until_parked();
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
            }
            // The run's end: the driver exits, the machine closes the run (`peer://message` for its answer needs
            // the host's pump to drain the session), then the card's Exit folds and the answer is a chat message.
            wait_rm("the run's answer lands in the host log", &pa, &mut rm, |pa, _| {
                pa.with(|m| m.messages("c2", 20))
                    .is_ok_and(|ms| ms.iter().any(|m| m["text"].as_str().is_some_and(|t| t.contains("tool allow") || t.contains("ask 0 Bash: allow"))))
            });
            wait_view(cx, &view, |v| {
                v.approvals.is_empty()
                    && v.runs.iter().all(|(_, r)| r.terminal)
                    && v.entries.iter().any(|e| matches!(e, Entry::Message { text, .. } if text.contains("tool allow") || text.contains("ask 0 Bash: allow")))
            });
        }

        /// A run streamed by the host's machine (`peer://stream`, `peer://stream_reset`) folds into the member's own
        /// view: the card shows its calls and words, its approval waits named for its decider with no buttons (the
        /// note thread is talk only), and its end lands as the agent's message.
        #[gpui::test]
        fn a_member_reads_the_hosts_run_stream_and_waits_for_the_hosts_decision(cx: &mut TestAppContext) {
            init(cx);
            cx.executor().allow_parking();
            let net = MemNetwork::new();
            cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_with("peer-view-member", nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default())), cx));
            let pa = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
            let mut rm = raw(&net, "Bo");
            rm.acknowledge(now_ms()).unwrap();
            friend(false, &pa, &mut rm);
            let dir = std::env::temp_dir().join(format!("peer-view-member-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            rm.set_runner(true);
            rm.host_chat("c2", "Docs", Some(dir), &[("claude".into(), "Claude".into(), "claude".into())], Mode::Ask, None, now_ms()).unwrap();
            rm.invite_to_chat("c2", &pa.with(|m| Ok(m.key().to_hex())).unwrap(), now_ms()).unwrap();
            wait_rm("the invitation reaches the app", &pa, &mut rm, |pa, _| !peers::invitations(pa).is_empty());
            peers::answer_invitation(&pa, "c2", true).unwrap();
            wait_rm("the app is in", &pa, &mut rm, |pa, rm| {
                rm.members("c2").is_ok_and(|ms| ms.iter().any(|p| p["id"] == "ana"))
                    && pa.with(|m| m.members("c2")).is_ok_and(|ms| ms.iter().any(|p| p["id"] == "ana"))
            });

            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            // The app's person asks Bo's claude; Bo's machine takes the run up and the test plays the run's events back.
            peers::send(&pa, "c2", "@claude look at the parser", vec!["claude".into()]).unwrap();
            let mut run = String::new();
            wait_rm("the prompt is a run on Bo's machine", &pa, &mut rm, |_, rm| {
                if let Some(r) = rm.take_runs().first() {
                    run = r.run.clone();
                    true
                } else {
                    false
                }
            });
            // The host streams its own run under its plain run id (`<prompt id>-<agent>`); only a member's own
            // run carries a `<their key short>/` prefix.
            let host_run = run.clone();
            let now = now_ms();
            rm.run_event("c2", &run, AgentEvent::Text { delta: "Checking the parser".into() }, now);
            rm.run_event("c2", &run, AgentEvent::Step { kind: StepKind::Term, label: "Ran".into(), target: "cargo test".into(), status: StepStatus::Done, id: None, detail: None, added: None, removed: None, patch: None, exit_code: None, output_hash: None, duration_ms: None, place: None, output: None, output_bytes: None, tool: None }, now);
            wait_wire(cx, &pa, &mut rm, &view, |v| {
                v.runs.iter().any(|(r, s)| *r == host_run && !s.local && s.agent == "claude" && s.text == "Checking the parser" && s.steps == ["Ran cargo test"] && run_state(s) == "Working")
            });
            // Its approval waits on Bo, the run's owner: the card names what it asks and who decides, no buttons.
            rm.run_event("c2", &run, AgentEvent::Approval { id: "a1".into(), label: "Bash: cargo test".into(), tool: "Bash".into(), input: json!({"command": "cargo test"}) }, now);
            wait_wire(cx, &pa, &mut rm, &view, |v| {
                v.approvals.iter().any(|a| a.id == "a1" && a.run == host_run)
                    && v.runs.iter().any(|(_, s)| run_state(s) == "Waiting for an approval")
            });
            view.read_with(cx, |v, _| {
                let a = v.approvals.iter().find(|a| a.id == "a1").unwrap();
                let (who, me) = decider_of(&v.members, &a.run);
                assert_eq!((who.as_str(), me), ("Bo", false), "the host's machine decides its own run");
            });
            // A mid-run error crosses the wire the same way and lands on the card as its own line (ticket 301).
            rm.run_event("c2", &run, AgentEvent::Error { message: "the stream hiccuped".into() }, now);
            wait_wire(cx, &pa, &mut rm, &view, |v| {
                v.runs.iter().any(|(r, s)| *r == host_run && s.errors == ["the stream hiccuped"])
            });
            // The answer: the card keeps its words until the agent's own message lands in the thread. A bare Exit
            // carries no driver outcome, so the card reads "Ended", never a success (fail closed).
            rm.run_event("c2", &run, AgentEvent::ApprovalResolved { id: "a1".into(), decision: Decision::Allow }, now);
            rm.run_event("c2", &run, AgentEvent::Text { delta: " The parser is fine.".into() }, now);
            rm.run_event("c2", &run, AgentEvent::Exit { code: Some(0), duration_ms: 1, stderr_tail: String::new(), termination: None }, now);
            wait_wire(cx, &pa, &mut rm, &view, |v| {
                v.approvals.is_empty()
                    && v.runs.iter().any(|(_, s)| s.terminal && run_state(s) == "Ended")
                    && v.entries.iter().any(|e| matches!(e, Entry::Message { text, .. } if text.contains("The parser is fine.")))
            });
        }

        /// A side thread the chat shows answers in place (dm threads' reply path): clicking its line aims the
        /// composer at the same people — the author and everyone it was with, never this machine's own person — so
        /// the next send lands in Bo's log as another entry of that thread.
        #[gpui::test]
        fn a_thread_entry_answers_through_the_composer(cx: &mut TestAppContext) {
            init(cx);
            cx.executor().allow_parking();
            let net = MemNetwork::new();
            cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_with("peer-view-reply", nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default())), cx));
            let pa = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
            let mut rm = raw(&net, "Bo");
            rm.acknowledge(now_ms()).unwrap();
            friend(false, &pa, &mut rm);
            rm.host_chat("c2", "Docs", None, &[], Mode::Ask, None, now_ms()).unwrap();
            rm.invite_to_chat("c2", &pa.with(|m| Ok(m.key().to_hex())).unwrap(), now_ms()).unwrap();
            wait_rm("the invitation reaches the app", &pa, &mut rm, |pa, _| !peers::invitations(pa).is_empty());
            peers::answer_invitation(&pa, "c2", true).unwrap();
            wait_rm("the app is in", &pa, &mut rm, |pa, rm| {
                rm.members("c2").is_ok_and(|ms| ms.iter().any(|p| p["id"] == "ana"))
                    && pa.with(|m| m.members("c2")).is_ok_and(|ms| ms.iter().any(|p| p["id"] == "ana"))
            });

            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            // Bo writes aside to the app's person: it lands as a side-thread entry, and its click aims the composer at Bo.
            rm.send("c2", "between us", &[], Some(&json!({ "type": "thread", "with": ["ana"] })), now_ms()).unwrap();
            wait_wire(cx, &pa, &mut rm, &view, |v| {
                v.entries.iter().any(|e| matches!(e, Entry::Thread { from, with, text, .. } if from == "bo" && text == "between us" && with.iter().any(|w| w == "ana")))
            });
            let bounds = cx.debug_bounds("peer-thread-0").expect("the thread's own row");
            cx.simulate_click(bounds.center(), gpui::Modifiers::none());
            cx.run_until_parked();
            view.read_with(cx, |v, _| assert_eq!(v.thread_with, vec!["bo".to_string()], "the reply goes to the thread's people"));
            view.update(cx, |v, cx| v.field.update(cx, |f, cx| f.set_text("answering aside", cx)));
            cx.update(|w, cx| view.update(cx, |v, cx| v.send(w, cx)));
            wait_rm("the reply lands in Bo's log as a thread entry", &pa, &mut rm, |_, rm| {
                rm.messages("c2", 20).is_ok_and(|ms| {
                    ms.iter().any(|m| m["kind"] == "thread" && m["text"] == "answering aside" && m["with"].as_array().is_some_and(|w| w.iter().any(|x| x == "bo")))
                })
            });
        }

        /// "Search scopes in peer threads" (#214): the thread's own search box asks the node's kept history
        /// (`peer_search` — this chat's scope, never the whole store), swaps the list to the hits while text stands,
        /// and restores the chat when it clears.
        #[gpui::test]
        fn the_thread_searches_its_kept_history(cx: &mut TestAppContext) {
            init(cx);
            cx.executor().allow_parking();
            let net = MemNetwork::new();
            cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_with("peer-view-search", nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default())), cx));
            let pa = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
            let mut rm = raw(&net, "Bo");
            rm.acknowledge(now_ms()).unwrap();
            friend(false, &pa, &mut rm);
            rm.host_chat("c2", "Docs", None, &[], Mode::Ask, None, now_ms()).unwrap();
            rm.invite_to_chat("c2", &pa.with(|m| Ok(m.key().to_hex())).unwrap(), now_ms()).unwrap();
            wait_rm("the invitation reaches the app", &pa, &mut rm, |pa, _| !peers::invitations(pa).is_empty());
            peers::answer_invitation(&pa, "c2", true).unwrap();
            wait_rm("the app is in", &pa, &mut rm, |pa, rm| {
                rm.members("c2").is_ok_and(|ms| ms.iter().any(|p| p["id"] == "ana"))
                    && pa.with(|m| m.members("c2")).is_ok_and(|ms| ms.iter().any(|p| p["id"] == "ana"))
            });

            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            rm.send("c2", "the parser is fine", &[], None, now_ms()).unwrap();
            rm.send("c2", "unrelated words", &[], None, now_ms()).unwrap();
            wait_wire(cx, &pa, &mut rm, &view, |v| v.entries.len() >= 2);
            cx.update(|w, cx| view.update(cx, |v, cx| v.open_search(w, cx)));
            view.update(cx, |v, cx| v.search.update(cx, |a, cx| a.set_text("parser", cx)));
            cx.run_until_parked();
            view.read_with(cx, |v, _| {
                let hits = v.hits.as_ref().expect("the box asks the history");
                assert_eq!(hits.len(), 1, "one hit in this chat's scope");
                assert!(matches!(&hits[0], Entry::Message { text, .. } if text == "the parser is fine"));
            });
            view.update(cx, |v, cx| v.search.update(cx, |a, cx| a.set_text("", cx)));
            cx.run_until_parked();
            view.read_with(cx, |v, _| assert!(v.hits.is_none(), "an empty box gives the chat back"));
        }

        /// A shared file's chip is its receive affordance: the click asks `peer_fetch`, the chip says it is
        /// fetching while the blob crosses the wire, and `peer://blob_ready` opens the saved file (the system's
        /// own opener, like a thread's file chip).
        #[gpui::test]
        fn a_shared_file_fetches_and_opens(cx: &mut TestAppContext) {
            init(cx);
            cx.executor().allow_parking();
            let net = MemNetwork::new();
            cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_with("peer-view-file", nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default())), cx));
            let pa = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
            let mut rm = raw(&net, "Bo");
            rm.acknowledge(now_ms()).unwrap();
            friend(false, &pa, &mut rm);
            let dir = std::env::temp_dir().join(format!("peer-view-file-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            rm.set_runner(true);
            rm.host_chat("c2", "Docs", Some(dir), &[("claude".into(), "Claude".into(), "claude".into())], Mode::Auto, None, now_ms()).unwrap();
            rm.invite_to_chat("c2", &pa.with(|m| Ok(m.key().to_hex())).unwrap(), now_ms()).unwrap();
            wait_rm("the invitation reaches the app", &pa, &mut rm, |pa, _| !peers::invitations(pa).is_empty());
            peers::answer_invitation(&pa, "c2", true).unwrap();
            wait_rm("the app is in", &pa, &mut rm, |pa, rm| {
                rm.members("c2").is_ok_and(|ms| ms.iter().any(|p| p["id"] == "ana"))
                    && pa.with(|m| m.members("c2")).is_ok_and(|ms| ms.iter().any(|p| p["id"] == "ana"))
            });

            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            // A run on Bo's machine produces a file the chat shares whole; its chip lands in the thread.
            peers::send(&pa, "c2", "@claude make a report", vec!["claude".into()]).unwrap();
            let mut run = String::new();
            wait_rm("the prompt is a run on Bo's machine", &pa, &mut rm, |_, rm| {
                if let Some(r) = rm.take_runs().first() {
                    run = r.run.clone();
                    true
                } else {
                    false
                }
            });
            rm.run_event(
                "c2",
                &run,
                AgentEvent::Artifact {
                    artifact_id: None,
                    version: None,
                    key: "report".into(),
                    title: "Report".into(),
                    path: "out/report.txt".into(),
                    kind: "doc".into(),
                    language: String::new(),
                    content: "the report body".into(),
                },
                now_ms(),
            );
            wait_wire(cx, &pa, &mut rm, &view, |v| v.entries.iter().any(|e| matches!(e, Entry::Artifact { name, .. } if name == "report.txt")));
            let hash = view.read_with(cx, |v, _| {
                v.entries.iter().find_map(|e| match e {
                    Entry::Artifact { hash, .. } => Some(hash.clone()),
                    _ => None,
                })
            })
            .expect("the artifact carries its hash");
            view.update(cx, |v, cx| v.open_file(&hash, cx));
            assert!(view.read_with(cx, |v, _| v.fetching.contains(&hash)), "the chip says it is fetching");
            wait_wire(cx, &pa, &mut rm, &view, |v| !v.fetching.iter().any(|h| h == &hash));
            // The whole file landed on this machine: a second fetch answers with the saved path at once.
            let saved = peers::fetch(&pa, "c2", &hash).unwrap()["path"].as_str().unwrap().to_string();
            assert_eq!(std::fs::read_to_string(&saved).unwrap(), "the report body");
        }

        /// A person sends a file (ticket 280): the composer's "+" opens the file dialog (never driven in a test,
        /// like `choose_folder`); the share the pick drives lands the artifact row on both machines.
        #[gpui::test]
        fn a_picked_file_is_shared_into_the_chat(cx: &mut TestAppContext) {
            init(cx);
            cx.executor().allow_parking();
            let net = MemNetwork::new();
            cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_with("peer-view-share", nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default())), cx));
            let pa = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
            let mut rm = raw(&net, "Bo");
            rm.acknowledge(now_ms()).unwrap();
            friend(false, &pa, &mut rm);
            rm.host_chat("c2", "Docs", None, &[], Mode::Ask, None, now_ms()).unwrap();
            rm.invite_to_chat("c2", &pa.with(|m| Ok(m.key().to_hex())).unwrap(), now_ms()).unwrap();
            wait_rm("the invitation reaches the app", &pa, &mut rm, |pa, _| !peers::invitations(pa).is_empty());
            peers::answer_invitation(&pa, "c2", true).unwrap();
            wait_rm("the app is in", &pa, &mut rm, |pa, rm| {
                rm.members("c2").is_ok_and(|ms| ms.iter().any(|p| p["id"] == "ana"))
                    && pa.with(|m| m.members("c2")).is_ok_and(|ms| ms.iter().any(|p| p["id"] == "ana"))
            });

            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            cx.debug_bounds("peer-chat-add").expect("the box's + (it opens the file dialog)");
            let dir = std::env::temp_dir().join(format!("peer-view-share-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let picked = dir.join("picked.txt");
            std::fs::write(&picked, "the picked body").unwrap();

            view.update(cx, |v, cx| v.share(&picked, cx));
            wait_wire(cx, &pa, &mut rm, &view, |v| {
                v.entries.iter().any(|e| matches!(e, Entry::Artifact { from, name, .. } if from == "ana" && name == "picked.txt"))
            });
            wait_rm("the artifact sits in the host's signed log", &pa, &mut rm, |_, rm| {
                rm.messages("c2", 20).is_ok_and(|ms| ms.iter().any(|m| m["kind"] == "artifact" && m["name"] == "picked.txt"))
            });
        }

        /// "Member modes and roster operations" (#214). Contract change: a friend's run asks the owner on every tool
        /// call whatever mode the roster keeps (`Seat::Peer`), so the owner's mark on a person opens a menu with no
        /// mode, only the roster op the wire supports, and it lands on both machines' rosters.
        #[gpui::test]
        fn the_owner_removes_a_member_and_is_offered_no_mode(cx: &mut TestAppContext) {
            init(cx);
            cx.executor().allow_parking();
            let net = MemNetwork::new();
            cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_with("peer-view-mode", nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default())), cx));
            let pa = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
            let mut rm = raw(&net, "Bo");
            rm.acknowledge(now_ms()).unwrap();
            friend(true, &pa, &mut rm);
            // The app hosts "Docs"; Bo joins.
            pa.with(|m| m.host_chat("c2", "Docs", None, &[], Mode::Ask, None, now_ms())).unwrap();
            pa.with(|m| m.invite_to_chat("c2", &rm.key().to_hex(), now_ms())).unwrap();
            wait_rm("Bo is invited", &pa, &mut rm, |_, rm| !rm.invitations_view().as_array().is_none_or(|i| i.is_empty()));
            rm.accept_invite("c2", true, None, now_ms()).unwrap();
            wait_rm("Bo is in", &pa, &mut rm, |pa, rm| {
                rm.members("c2").is_ok_and(|ms| ms.iter().any(|p| p["id"] == "bo"))
                    && pa.with(|m| m.members("c2")).is_ok_and(|ms| ms.iter().any(|p| p["id"] == "bo"))
            });

            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            wait_view(cx, &view, |v| v.members.iter().any(|m| m.id == "bo"));
            // The person's own menu: the roster's one op, no mode.
            let words = view.read_with(cx, |v, _| {
                let bo = v.members.iter().find(|m| m.id == "bo").unwrap();
                assert_eq!((bo.mode.as_str(), bo.mode_set), ("ask", false), "unset mode is the ask fallback");
                v.member_entries(bo, &view)
                    .iter()
                    .filter_map(|e| match e {
                        nova_kit::overlays::MenuEntry::Item(i) => Some(i.text.to_string()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            });
            assert_eq!(words, vec!["Remove Bo"]);
            view.update(cx, |v, cx| v.remove_member("bo", cx));
            wait_rm("Bo is out on both machines", &pa, &mut rm, |pa, rm| {
                pa.with(|m| m.members("c2")).is_ok_and(|ms| !ms.iter().any(|p| p["id"] == "bo"))
                    && rm.members("c2").is_ok_and(|ms| !ms.iter().any(|p| p["id"] == "bo"))
            });
        }

        struct Root(gpui::Entity<PeerView>);
        impl gpui::Render for Root {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                div().size_full().relative().child(self.0.clone()).child(overlays::layer(cx))
            }
        }

        /// A menu is measured on one frame and placed on the next.
        fn draws(cx: &mut VisualTestContext) {
            for _ in 0..3 {
                cx.update(|w, cx| w.draw(cx).clear(cx));
                cx.run_until_parked();
            }
        }

        fn click(cx: &mut VisualTestContext, sel: &'static str) {
            // A menu that is closing still takes the click that lands while it fades.
            cx.update(|_, cx| overlays::settle(cx));
            draws(cx);
            let at = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn")).center();
            cx.simulate_click(at, gpui::Modifiers::none());
            cx.run_until_parked();
        }

        /// Guest links (Nov 24): Add people's last row makes a guest link into this chat (one person, let in at once, a
        /// day) and copies it; the toast says their prompts wait. The code is the host's, an invitation into this chat.
        #[gpui::test]
        fn add_people_copies_a_guest_link_into_the_chat(cx: &mut TestAppContext) {
            init(cx);
            cx.executor().allow_parking();
            let net = MemNetwork::new();
            cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_with("peer-view-guest-link", nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default())), cx));
            let pa = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
            pa.with(|m| m.host_chat("c2", "Docs", None, &[], Mode::Ask, None, now_ms())).unwrap();
            set_contacts("c2", true);
            let (root, cx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| PeerView::new("c2", cx))));
            cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(800.)));
            let _ = root;
            click(cx, "peer-add");
            click(cx, "peer-add-guest");
            let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text())).unwrap_or_default();
            assert!(copied.starts_with("sequence://join/"), "a link is copied: {copied:?}");
            assert!(cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts()).iter().any(|t| t.as_ref() == super::super::super::invite::GUEST_COPIED));
            let codes = pa.with(|m| Ok::<_, String>(m.list_invites())).unwrap();
            let open = codes.as_array().and_then(|l| l.first().cloned()).unwrap_or_else(|| panic!("{codes}"));
            assert_eq!((open["kind"].as_str(), open["auto_accept"].as_bool(), open["uses"].as_u64()), (Some("invitation"), Some(true), Some(1)), "one guest, let in at once: {open}");
            let day = open["expires_at"].as_i64().unwrap() - open["created_at"].as_i64().unwrap();
            assert_eq!(day, nova_data::peers::GUEST_LINK_MS, "it lasts a day");
        }

        /// Contacts, on the computer that hosts the chat: Add people lists the friend who is not in it, a pick invites
        /// them and they show as invited (not as a member, and not in the menu again); the row's menu takes the
        /// invitation back; invited again, their yes makes them a member and the invited row goes.
        #[gpui::test]
        fn contacts_invites_a_friend_shows_them_invited_and_takes_it_back(cx: &mut TestAppContext) {
            init(cx);
            cx.executor().allow_parking();
            let net = MemNetwork::new();
            cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_with("peer-view-invite", nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default())), cx));
            let pa = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
            let mut rm = raw(&net, "Bo");
            rm.acknowledge(now_ms()).unwrap();
            friend(true, &pa, &mut rm);
            let bo = rm.key().to_hex();
            pa.with(|m| m.host_chat("c2", "Docs", None, &[], Mode::Ask, None, now_ms())).unwrap();
            set_contacts("c2", true);

            let (root, cx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| PeerView::new("c2", cx))));
            let view = root.read_with(cx, |r, _| r.0.clone());
            cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(800.)));
            let offered = |cx: &mut VisualTestContext| {
                view.read_with(cx, |v, cx| {
                    v.add_entries(&view, cx).iter().filter_map(|e| match e { MenuEntry::Item(i) => Some(i.text.to_string()), MenuEntry::Label(l) => Some(l.to_string()), _ => None }).collect::<Vec<_>>()
                })
            };
            // Guest links (Nov 24): the menu ends on the guest link, after the way to add a friend.
            assert_eq!(offered(cx), ["Bo", super::super::super::invite::ADD_FRIEND, super::super::super::invite::GUEST_LINK], "the friend who is not in the chat, then the way to add one, then a guest link");

            click(cx, "peer-add");
            assert!(cx.update(|_, cx| overlays::is_open(super::super::super::invite::MENU, cx)), "Add people opens its menu");
            click(cx, "peer-add-p0");
            wait_view(cx, &view, |v| v.invited.len() == 1);
            assert_eq!(pa.with(|m| m.invited("c2", now_ms())).unwrap()[0]["key"], bo.as_str(), "the invitation is the host's");
            assert!(cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts()).iter().any(|t| t.as_ref() == "Invited Bo"));
            draws(cx);
            assert!(cx.debug_bounds("peer-invited-0").is_some(), "they are a row under the roster");
            assert!(view.read_with(cx, |v, _| !v.members.iter().any(|m| m.key == bo)), "invited is not a member");
            assert_eq!(offered(cx), [super::super::super::invite::NO_ONE, super::super::super::invite::ADD_FRIEND, super::super::super::invite::GUEST_LINK], "nobody is offered twice");

            // The row's menu takes it back.
            click(cx, "peer-invited-more-0");
            assert!(cx.update(|_, cx| overlays::is_open("peer-invited-menu-0", cx)), "the invited row's menu opens: more at {:?}, toasts {:?}", cx.debug_bounds("peer-invited-more-0"), cx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts()));
            click(cx, "peer-invited-menu-0-cancel");
            wait_view(cx, &view, |v| v.invited.is_empty());
            assert!(pa.with(|m| m.invited("c2", now_ms())).unwrap().is_empty());
            draws(cx);
            assert!(cx.debug_bounds("peer-invited-0").is_none(), "the row is gone");
            assert_eq!(offered(cx)[0], "Bo", "and they can be invited again");

            // Invited again, their yes makes them a member.
            view.update(cx, |v, cx| v.invite(&bo, "Bo", cx));
            wait_rm("Bo is invited", &pa, &mut rm, |_, rm| !rm.invitations_view().as_array().is_none_or(|i| i.is_empty()));
            rm.accept_invite("c2", true, None, now_ms()).unwrap();
            wait_wire(cx, &pa, &mut rm, &view, |v| v.members.iter().any(|m| m.key == bo) && v.invited.is_empty());
            pa.shutdown();
        }

        /// "Held prompts to both sides" (#214): a member's prompt the host's app cannot take yet (no folder
        /// picked) waits on the host — the member's own line marks it Waiting rather than reading as sent and
        /// done, the host's held card answers it, and the receipt then marks the line run or declined. The
        /// words stay in the chat's log either way: held and declined prompts are stored entries, refused ones
        /// are not.
        #[gpui::test]
        fn a_members_held_prompt_marks_its_line_until_the_host_answers(cx: &mut TestAppContext) {
            init(cx);
            cx.executor().allow_parking();
            let net = MemNetwork::new();
            cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_with("peer-view-held", nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default())), cx));
            let pa = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
            let mut rm = raw(&net, "Bo");
            rm.acknowledge(now_ms()).unwrap();
            friend(false, &pa, &mut rm);
            // Bo hosts "Docs" with claude but picks no folder: a member's prompt waits on Bo's machine
            // (sink_unavailable) instead of running or being dropped.
            rm.set_runner(true);
            rm.host_chat("c2", "Docs", None, &[("claude".into(), "Claude".into(), "claude".into())], Mode::Ask, None, now_ms()).unwrap();
            rm.invite_to_chat("c2", &pa.with(|m| Ok(m.key().to_hex())).unwrap(), now_ms()).unwrap();
            wait_rm("the invitation reaches the app", &pa, &mut rm, |pa, _| !peers::invitations(pa).is_empty());
            peers::answer_invitation(&pa, "c2", true).unwrap();
            wait_rm("the app is in", &pa, &mut rm, |pa, rm| {
                rm.members("c2").is_ok_and(|ms| ms.iter().any(|p| p["id"] == "ana"))
                    && pa.with(|m| m.members("c2")).is_ok_and(|ms| ms.iter().any(|p| p["id"] == "ana"))
            });

            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            // The app's person asks twice through the composer; both prompts wait on Bo's machine and both lines mark it.
            view.update(cx, |v, cx| v.field.update(cx, |f, cx| f.set_text("@claude summarize the docs", cx)));
            cx.update(|w, cx| view.update(cx, |v, cx| v.send(w, cx)));
            view.update(cx, |v, cx| v.field.update(cx, |f, cx| f.set_text("@claude draw the plan", cx)));
            cx.update(|w, cx| view.update(cx, |v, cx| v.send(w, cx)));
            wait_wire(cx, &pa, &mut rm, &view, |v| {
                v.pending.iter().filter(|p| p.state == "held").count() == 2
                    && v.entries.iter().any(|e| matches!(e, Entry::Message { text, .. } if text.contains("summarize the docs")))
            });
            // Bo's machine lists the same waits for its yes — the hold is the chat's, not only the sender's view.
            let hid = rm
                .held("c2")
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .find(|h| h["prompt"]["text"].as_str().is_some_and(|t| t.contains("summarize")))
                .unwrap()["id"]
                .as_u64()
                .unwrap();
            // The owner declines the first: its line stops waiting and reads Declined, the words stay.
            rm.answer_held("c2", hid, false, now_ms()).unwrap();
            wait_wire(cx, &pa, &mut rm, &view, |v| v.pending.iter().any(|p| p.text.contains("summarize") && p.state == "declined"));
            // The folder is picked: the host takes the second prompt — its run receipt clears the mark.
            let dir = std::env::temp_dir().join(format!("peer-view-held-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            rm.set_folder("c2", dir, now_ms()).unwrap();
            wait_wire(cx, &pa, &mut rm, &view, |v| {
                v.pending.len() == 1 && v.pending[0].state == "declined"
            });
            assert!(
                rm.take_runs().iter().any(|r| r.chat_id == "c2" && r.prompt.text.contains("draw the plan")),
                "the released prompt runs on the host's plan"
            );
        }

        /// "Reactions on peer chats" (#214): a pill's pick writes a `reaction` frame (`peer_react`) that rides the
        /// host's signed log to every machine — never an empty message row — and each line's pills fold the log
        /// in order; taking the same emoji back rides the same frame with `on` false and the pill is gone.
        #[gpui::test]
        fn a_reaction_rides_the_log_and_fills_the_pill(cx: &mut TestAppContext) {
            init(cx);
            cx.executor().allow_parking();
            let net = MemNetwork::new();
            cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_with("peer-view-react", nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default())), cx));
            let pa = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
            let mut rm = raw(&net, "Bo");
            rm.acknowledge(now_ms()).unwrap();
            friend(false, &pa, &mut rm);
            rm.host_chat("c2", "Docs", None, &[], Mode::Ask, None, now_ms()).unwrap();
            rm.invite_to_chat("c2", &pa.with(|m| Ok(m.key().to_hex())).unwrap(), now_ms()).unwrap();
            wait_rm("the invitation reaches the app", &pa, &mut rm, |pa, _| !peers::invitations(pa).is_empty());
            peers::answer_invitation(&pa, "c2", true).unwrap();
            wait_rm("the app is in", &pa, &mut rm, |pa, rm| {
                rm.members("c2").is_ok_and(|ms| ms.iter().any(|p| p["id"] == "ana"))
                    && pa.with(|m| m.members("c2")).is_ok_and(|ms| ms.iter().any(|p| p["id"] == "ana"))
            });

            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            rm.send("c2", "ship it?", &[], None, now_ms()).unwrap();
            wait_wire(cx, &pa, &mut rm, &view, |v| {
                v.members.iter().any(|m| m.me && m.id == "ana")
                    && v.entries.iter().any(|e| matches!(e, Entry::Message { text, .. } if text == "ship it?"))
            });
            let (ix, target) = view.read_with(cx, |v, _| {
                v.entries
                    .iter()
                    .enumerate()
                    .find_map(|(i, e)| matches!(e, Entry::Message { text, .. } if text == "ship it?").then_some((i, e.host_seq())))
                    .unwrap()
            });
            // The pick sends the frame; Bo's log and the app's entries both carry it as a reaction item.
            view.update(cx, |v, cx| v.react(ix, "\u{1F44D}", cx));
            wait_rm("Bo's machine logs the app's reaction", &pa, &mut rm, move |_, rm| {
                rm.messages("c2", 50).is_ok_and(|ms| {
                    ms.iter().any(|v| {
                        v["kind"] == "reaction" && v["from"] == "ana" && v["target"] == json!(target) && v["emoji"] == "\u{1F44D}" && v["on"] == json!(true)
                    })
                })
            });
            wait_wire(cx, &pa, &mut rm, &view, move |v| {
                v.entries
                    .iter()
                    .any(|e| matches!(e, Entry::Reaction { from, emoji, on, target: t, .. } if from == "ana" && emoji == "\u{1F44D}" && *on && *t == target))
                    && pills_for(&v.entries, target, "ana", &v.members).iter().any(|r| r.emoji.as_ref() == "\u{1F44D}" && r.count == 1 && r.mine)
            });
            // Drawn (686: reactions stay in peer chats): the pill under the line, and with the picker open its add
            // button and the picker.
            view.update(cx, |v, _| v.reacting = Some(ix));
            cx.update(|window, cx| window.draw(cx).clear(cx));
            for s in [format!("reaction-{ix}-0-mine"), format!("react-add-{ix}"), format!("react-picker-{ix}")] {
                assert!(cx.debug_bounds(Box::leak(s.clone().into_boxed_str())).is_some(), "{s} is drawn in a peer chat");
            }
            view.update(cx, |v, _| v.reacting = None);
            // The same pick again rides `on` false; once the log says so the line's pills are gone.
            view.update(cx, |v, cx| v.react(ix, "\u{1F44D}", cx));
            wait_wire(cx, &pa, &mut rm, &view, move |v| {
                pills_for(&v.entries, target, "ana", &v.members).is_empty()
                    && v.entries.iter().any(|e| matches!(e, Entry::Reaction { from, on, .. } if from == "ana" && !*on))
            });
        }

        /// A member's pick waited on the host's signed log, a round trip, before its pill drew. It draws on the next frame now, before the host
        /// has seen it, stays one pill once the log carries it, and taking it back clears it at once too.
        #[gpui::test]
        fn a_reaction_draws_at_once_before_the_host_logs_it(cx: &mut TestAppContext) {
            init(cx);
            cx.executor().allow_parking();
            let net = MemNetwork::new();
            cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_with("peer-view-react-now", nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default())), cx));
            let pa = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
            let mut rm = raw(&net, "Bo");
            rm.acknowledge(now_ms()).unwrap();
            friend(false, &pa, &mut rm);
            rm.host_chat("c2", "Docs", None, &[], Mode::Ask, None, now_ms()).unwrap();
            let app_key = pa.with(|m| Ok(m.key().to_hex())).unwrap();
            rm.invite_to_chat("c2", &app_key, now_ms()).unwrap();
            wait_rm("the invitation reaches the app", &pa, &mut rm, |pa, _| !peers::invitations(pa).is_empty());
            peers::answer_invitation(&pa, "c2", true).unwrap();
            wait_rm("the app is in", &pa, &mut rm, |pa, rm| {
                rm.members("c2").is_ok_and(|ms| ms.iter().any(|p| p["key"].as_str() == Some(app_key.as_str())))
                    && pa.with(|m| m.members("c2")).is_ok_and(|ms| ms.iter().any(|p| p["key"].as_str() == Some(app_key.as_str())))
            });
            // This machine's own member id, read off the roster rather than assumed.
            let me: String = rm.members("c2").unwrap().iter().find(|p| p["key"].as_str() == Some(app_key.as_str())).and_then(|p| p["id"].as_str()).unwrap().to_string();
            let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            rm.send("c2", "ship it?", &[], None, now_ms()).unwrap();
            wait_wire(cx, &pa, &mut rm, &view, |v| v.members.iter().any(|m| m.me) && v.entries.iter().any(|e| matches!(e, Entry::Message { text, .. } if text == "ship it?")));
            let ix = view.read_with(cx, |v, _| v.entries.iter().position(|e| matches!(e, Entry::Message { text, .. } if text == "ship it?")).unwrap());
            let pill = format!("reaction-{ix}-0-mine");
            let pill: &'static str = Box::leak(pill.into_boxed_str());
            // The host (Bo's raw machine) is not pumped: nothing of the pick has reached its log.
            let picked = std::time::Instant::now();
            view.update(cx, |v, cx| v.react(ix, "\u{1F44D}", cx));
            cx.update(|window, cx| window.draw(cx).clear(cx));
            assert!(cx.debug_bounds(pill).is_some(), "the pill draws on the next frame, before the host logs it");
            eprintln!("reaction drawn {:?} after the pick, host not yet reached", picked.elapsed());
            // Once the log carries it the pill stays one, counted once.
            wait_wire(cx, &pa, &mut rm, &view, |v| v.pending_reacts.is_empty() && v.entries.iter().any(|e| matches!(e, Entry::Reaction { from, on: true, .. } if *from == me)));
            eprintln!("the host's log answered {:?} after the pick", picked.elapsed());
            let target = view.read_with(cx, |v, _| v.entries[ix].host_seq());
            view.read_with(cx, |v, _| {
                let pills = pills_for(&v.react_log(), target, &me, &v.members);
                assert_eq!(pills.len(), 1);
                assert_eq!((pills[0].count, pills[0].mine), (1, true), "one pill, counted once");
            });
            // Taking it back clears the pill at once as well.
            view.update(cx, |v, cx| v.react(ix, "\u{1F44D}", cx));
            cx.update(|window, cx| window.draw(cx).clear(cx));
            assert!(cx.debug_bounds(pill).is_none(), "the pill goes on the next frame");
            wait_wire(cx, &pa, &mut rm, &view, |v| v.pending_reacts.is_empty() && v.entries.iter().any(|e| matches!(e, Entry::Reaction { from, on: false, .. } if *from == me)));
            view.read_with(cx, |v, _| assert!(pills_for(&v.react_log(), target, &me, &v.members).is_empty(), "the log agrees"));
        }

        /// 1239 on real data (review HIGH 2): a friend made through a friend code is a Direct row keyed by their
        /// machine key while the node runs; their profile's away status and activity reach it (the ring and the
        /// line); with no 1:1 chat their row opens Settings > People, and once one is kept it opens that chat.
        #[gpui::test]
        fn a_friend_is_a_direct_row_with_their_presence_and_opens_your_one_to_one_chat(cx: &mut TestAppContext) {
            init(cx);
            cx.executor().allow_parking();
            let net = MemNetwork::new();
            cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes_with("peer-person-row", nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default())), cx));
            let pa = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
            let api = cx.update(|cx| nova_data::api(cx).unwrap());
            let mut rm = raw(&net, "Bo Lane");
            rm.acknowledge(now_ms()).unwrap();
            friend(true, &pa, &mut rm);
            let bo = rm.key().to_hex();
            rm.set_profile("Bo Lane", "away", Some("Reviewing PR"), None, now_ms()).unwrap();
            wait_rm("Bo's away profile reaches the app, online", &pa, &mut rm, |pa, _| {
                let f = pa.with(|m| Ok(m.list_friends())).unwrap();
                f["friends"][0]["profile"]["status"] == "away" && f["friends"][0]["online"] == true
            });
            let row = || crate::real::sidebar(&api).direct.into_iter().find(|d| d.key.as_ref() == crate::real::person_key(&bo)).map(|d| (d.name.to_string(), d.presence, d.status.to_string()));
            assert_eq!(row(), Some(("Bo Lane".into(), Some(nova_shell::Presence::Away), "Reviewing PR".into())), "the friend's row: the ring and their line");
            assert_eq!(cx.update(|cx| crate::pages::chat::person_chat(&bo, cx)), None, "no 1:1 chat yet: the row opens Settings > People");
            pa.with(|m| m.host_chat("c1", "Bo", None, &[], Mode::Ask, None, now_ms())).unwrap();
            pa.with(|m| m.invite_to_chat("c1", &bo, now_ms())).unwrap();
            wait_rm("Bo is invited", &pa, &mut rm, |_, rm| !rm.invitations_view().as_array().is_none_or(|i| i.is_empty()));
            rm.accept_invite("c1", true, None, now_ms()).unwrap();
            wait_rm("Bo is in", &pa, &mut rm, |pa, _| pa.with(|m| m.members("c1")).is_ok_and(|ms| ms.iter().any(|p| p["key"].as_str() == Some(bo.as_str()))));
            assert_eq!(cx.update(|cx| crate::pages::chat::person_chat(&bo, cx)).as_deref(), Some("c1"), "the 1:1 chat is what the row opens");
            pa.shutdown();
        }

        /// A people room a scene opens: its id, the route that stages it again, the full name a person's DM is with,
        /// how many others are in it, and whether the other side is this person's own computer.
        struct Room {
            id: &'static str,
            route: fn() -> nova_shell::Route,
            name: String,
            others: usize,
            device: bool,
        }

        /// Every scene that opens a person's DM or a group chat, derived from the registry: a `Route::Dm` by its view
        /// (a person's DM has no Pilot; a group is `Kind::Group`), a people chat (`peer:<chat>`, not a shared thread's)
        /// by the members it stages, one other person being a DM.
        fn rooms(cx: &mut TestAppContext) -> (Vec<Room>, Vec<Room>) {
            let (mut dms, mut groups) = (vec![], vec![]);
            for s in crate::registry::SCENES.iter().chain(crate::pages::foundations::stages::STAGES) {
                let room = |name: String, others: usize, device: bool| Room { id: s.id, route: s.route, name, others, device };
                match (s.route)() {
                    nova_shell::Route::Dm(name) => {
                        let view = cx.update(|cx| crate::chat::thread(&format!("dm:{name}"), cx));
                        let (group, person, others) = cx.update(|cx| {
                            let m = &view.read(cx).model;
                            (matches!(m.kind, crate::chat::data::Kind::Group), matches!(m.kind, crate::chat::data::Kind::Dm) && m.pilot.is_none(), m.members.as_ref().map_or(0, |m| m.count.saturating_sub(1)))
                        });
                        if group {
                            groups.push(room(name.to_string(), others, false));
                        } else if person {
                            dms.push(room(name.to_string(), 1, false));
                        }
                    }
                    nova_shell::Route::Channel(key) => {
                        let Some(chat) = chat_of(&key) else { continue };
                        let Some(staged) = STAGED.with(|st| st.borrow().clone()) else { continue };
                        if !bubbles_in(chat) {
                            continue;
                        }
                        let others: Vec<&Member> = staged.members.iter().filter(|m| !m.me).collect();
                        match others.as_slice() {
                            [one] if one.kind == "person" => dms.push(room(member_name(one), 1, chat.starts_with("dev-"))),
                            _ => groups.push(room(staged.title.to_string(), others.len(), false)),
                        }
                    }
                    _ => {}
                }
            }
            (dms, groups)
        }

        /// The app at `route` (staged again just before), drawn at the scenes' window size.
        fn open(cx: &mut TestAppContext, route: fn() -> nova_shell::Route) -> &mut VisualTestContext {
            let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route(), nova_shell::Chrome::Mac));
            vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
            vcx.run_until_parked();
            vcx.update(|window, cx| window.draw(cx).clear(cx));
            vcx
        }

        /// Whether `inner`'s centre lies in `outer`.
        fn inside(cx: &mut VisualTestContext, inner: &'static str, outer: &'static str) -> bool {
            matches!((cx.debug_bounds(inner), cx.debug_bounds(outer)), (Some(i), Some(o)) if o.contains(&i.center()))
        }

        /// What the bar carries that a people room's must not: the People count, the search glyph and the member
        /// cluster, or no (i) at its right.
        fn stray_parts(cx: &mut VisualTestContext) -> Vec<&'static str> {
            let mut bad: Vec<&'static str> = ["peer-people", "peer-people-count", "peer-search-toggle", "hdr-members"].into_iter().filter(|s| cx.debug_bounds(s).is_some()).collect();
            if !inside(cx, "hdr-pane", "header-right") {
                bad.push("no (i) at the right");
            }
            bad
        }

        /// What a person's DM bar misses: their face in the centred name pill, and nothing else (DECISIONS 4: people
        /// DMs are Instagram or X DMs; 105p's bar is the one).
        fn person_bar_problems(cx: &mut VisualTestContext) -> Vec<&'static str> {
            let mut bad = stray_parts(cx);
            if !inside(cx, "header-person-face", "person-title") {
                bad.push("no face in the name pill");
            }
            if cx.debug_bounds("header-group-lead").is_some() {
                bad.push("a group's faces");
            }
            bad
        }

        /// What a stack's drawn bounds miss against the channel header's member stack (council 104r): `others.min(3)`
        /// faces of the stack's size side by side on one row, none overlapping the next by more than the stack's
        /// overlap (so every face stays whole), and "+N" exactly past three others, inside the stack and after its
        /// last face.
        fn stack_problems(faces: &[gpui::Bounds<gpui::Pixels>], more: Option<gpui::Bounds<gpui::Pixels>>, stack: Option<gpui::Bounds<gpui::Pixels>>, others: usize) -> Vec<String> {
            let mut bad = vec![];
            if faces.len() != others.min(3) {
                bad.push(format!("{} faces for {others} others", faces.len()));
            }
            for (i, f) in faces.iter().enumerate() {
                let (w, h) = (f32::from(f.size.width), f32::from(f.size.height));
                if (w - crate::chat::CLUSTER_FACE).abs() > 0.01 || (h - crate::chat::CLUSTER_FACE).abs() > 0.01 {
                    bad.push(format!("face {i} is {w}x{h}, not the stack's {}", crate::chat::CLUSTER_FACE));
                }
            }
            for (i, w) in faces.windows(2).enumerate() {
                let over = f32::from(w[0].right() - w[1].left());
                let off = f32::from(w[1].center().y - w[0].center().y).abs();
                if off > 0.5 || over > crate::chat::CLUSTER_OVERLAP {
                    bad.push(format!("faces {i} and {}: {over} px over, {off} px off the row", i + 1));
                }
            }
            match (more, others > 3) {
                (Some(_), false) | (None, true) => bad.push("+N only past three".into()),
                (Some(m), true) => {
                    let in_stack = stack.is_some_and(|s| s.contains(&m.center()));
                    if !in_stack || faces.last().is_some_and(|l| m.left() < l.right()) {
                        bad.push("+N is not the stack's last item".into());
                    }
                }
                (None, false) => {}
            }
            bad
        }

        /// What a group's bar misses: the channel header's member stack leading its name pill (`stack_problems`), and no
        /// kind icon or count beside the name.
        fn group_bar_problems(cx: &mut VisualTestContext, others: usize) -> Vec<String> {
            let mut bad: Vec<String> = stray_parts(cx).into_iter().map(String::from).collect();
            if !inside(cx, "header-group-faces", "group-title") {
                bad.push("no stacked faces in the name pill".into());
            }
            let faces: Vec<_> = (0..).map_while(|i| cx.debug_bounds(Box::leak(format!("group-face-{i}").into_boxed_str()))).collect();
            let (more, stack) = (cx.debug_bounds("cluster-more"), cx.debug_bounds("header-group-faces"));
            bad.extend(stack_problems(&faces, more, stack, others));
            bad
        }

        /// Every person's DM draws one bar, 105p's (the gap: p05, the same kind of DM, had no face, a people count and
        /// a search glyph). The DMs come from the registry; the planted control is a shared thread's chat (`n7`),
        /// whose bar keeps the People count and search, and which the check must catch.
        #[gpui::test]
        fn every_person_dm_draws_one_bar_face_name_and_info(cx: &mut TestAppContext) {
            init(cx);
            let (dms, _) = rooms(cx);
            let ids: Vec<&str> = dms.iter().map(|r| r.id).collect();
            assert!(ids.contains(&"105p") && ids.contains(&"p05"), "the DMs are found: {ids:?}");
            for room in &dms {
                let vcx = open(cx, room.route);
                let bad = person_bar_problems(vcx);
                assert!(bad.is_empty(), "{}: {bad:?}", room.id);
            }
            let vcx = open(cx, || {
                super::stage(super::dm_fixture());
                nova_shell::Route::Channel("peer:n7".into())
            });
            assert!(!person_bar_problems(vcx).is_empty(), "control: the check catches a bar with the count and search");
        }

        /// Every person's DM box says "Message " and their full name, as 105p's "Message Priya Shah" (p05 said
        /// "Message Priya"). The other computer of a link chat is not a person and keeps "Message your other computer".
        #[gpui::test]
        fn every_person_dm_box_names_them_in_full(cx: &mut TestAppContext) {
            init(cx);
            let (dms, _) = rooms(cx);
            let mut checked = 0;
            for room in dms.iter().filter(|r| !r.device) {
                let hint = match (room.route)() {
                    nova_shell::Route::Dm(name) => {
                        let view = cx.update(|cx| crate::chat::thread(&format!("dm:{name}"), cx));
                        cx.update(|cx| view.read(cx).composer.read(cx).area.read(cx).placeholder().to_string())
                    }
                    nova_shell::Route::Channel(key) => {
                        let (view, vcx) = cx.add_window_view(|_, cx| PeerView::new(chat_of(&key).unwrap(), cx));
                        vcx.run_until_parked();
                        view.read_with(vcx, |v, cx| v.field.read(cx).area.read(cx).placeholder().to_string())
                    }
                    _ => unreachable!(),
                };
                assert_eq!(hint, format!("Message {}", room.name), "{}", room.id);
                checked += 1;
            }
            assert!(checked >= 2, "105p and p05 at least");
        }

        /// Every group chat draws one bar (the gap: g02 had the chat icon and a member stack at the right, p06 a plain
        /// pill and a count): the channel header's member stack before the name (up to three faces side by side, each
        /// whole, "+N" as the stack's last item only past three), the (i) at the right. The groups come from the
        /// registry; the controls are the shared thread's chat and a planted cluster of faces piled into one slot,
        /// which the check must catch.
        #[gpui::test]
        fn every_group_draws_one_bar_stacked_faces_name_and_info(cx: &mut TestAppContext) {
            init(cx);
            let (_, groups) = rooms(cx);
            let ids: Vec<&str> = groups.iter().map(|r| r.id).collect();
            assert!(ids.contains(&"g02") && ids.contains(&"p06"), "the groups are found: {ids:?}");
            assert!(groups.iter().any(|g| g.others > 3) && groups.iter().any(|g| g.others <= 3), "both sides of +N are covered: {ids:?}");
            for room in &groups {
                let vcx = open(cx, room.route);
                let bad = group_bar_problems(vcx, room.others);
                assert!(bad.is_empty(), "{} ({} others): {bad:?}", room.id, room.others);
            }
            let vcx = open(cx, || {
                super::stage(super::group_fixture());
                nova_shell::Route::Channel("peer:n7".into())
            });
            assert!(!group_bar_problems(vcx, 3).is_empty(), "control: the check catches a bar with the count and search");
            // Control: three faces piled into one slot (two at the top, one in front below) with "+2" beside the pile,
            // outside it, as the gap drew them.
            let b = |x: f32, y: f32, side: f32| gpui::Bounds::new(gpui::point(gpui::px(x), gpui::px(y)), gpui::size(gpui::px(side), gpui::px(side)));
            let pile = [b(0., 0., crate::chat::CLUSTER_FACE), b(8., 0., crate::chat::CLUSTER_FACE), b(4., 8., crate::chat::CLUSTER_FACE)];
            let caught = stack_problems(&pile, Some(b(40., 8., 10.)), Some(b(0., 0., 30.)), 5);
            assert!(caught.iter().any(|p| p.contains("off the row")) && caught.iter().any(|p| p.contains("last item")), "control: a pile is caught: {caught:?}");
        }

        /// BRAND 16: a mention is never plain @text. "@Claude check the links" in a group draws Claude as the
        /// channel's mention (`refs::mention_chip`), in its bubble; the line without one stays plain words.
        #[gpui::test]
        fn a_mention_in_a_people_chat_is_the_channels_mention(cx: &mut TestAppContext) {
            init(cx);
            super::stage(super::group_fixture());
            let (_view, vcx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
            vcx.run_until_parked();
            vcx.update(|window, cx| window.draw(cx).clear(cx));
            // Contract change: the chip names the member as the chat does everywhere ("Claude Code", not "Claude").
            assert!(inside(vcx, "mention-chip-2-Claude Code", "peer-bubble-2"), "the mention in its bubble");
            assert!(vcx.debug_bounds("mention-chip-0-Priya").is_none() && vcx.debug_bounds("peer-bubble-0").is_some(), "control: a line naming no one");
            // A shared thread's chat draws rows, not bubbles: its mentions read the same.
            super::stage(super::call_card_fixture());
            let (_view, vcx) = cx.add_window_view(|_, cx| PeerView::new("n7", cx));
            vcx.run_until_parked();
            vcx.update(|window, cx| window.draw(cx).clear(cx));
            assert!(inside(vcx, "mention-chip-0-Codex", "peer-msg-0"), "a row's mention");
        }
    }
}
