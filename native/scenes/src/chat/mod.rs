//! The chat area (SCREENS.md 101 to 114): new thread, channels, DMs and search.
//!
//! Each thread is a [`ThreadView`] entity kept in a [`ChatStore`] global, so a draft, the tray and
//! the scroll position survive navigation. Scenes freeze a reference moment with [`stage`] (called
//! from the registry's route function); the running app opens the same views on fixtures.

pub mod add;
pub mod agent_menu;
mod agent_menu_tests;
mod answers_tests;
#[cfg(test)]
mod card_frame_tests;
pub mod board_pane;
pub mod bot_cards;
mod br4_shots_tests;
pub mod data;
pub mod demo;
pub mod details;
pub mod dm;
mod dm_doors_tests;
mod dm_routes_tests;
mod drafts_tests;
pub mod invite;
pub mod items;
pub mod library;
pub mod leave;
pub mod markdown;
pub mod minimap;
pub mod naming;
pub mod more;
mod overlay_open_tests;
pub mod page_panel;
mod page_panel_tests;
pub mod peer;
mod perf_tests;
mod plus_menu_tests;
pub mod products;
pub mod reactions;
pub mod real;
pub mod refs;
pub mod remote_folders;
mod rev1077_tests;
mod rev1182_tests;
mod rev1216_tests;
mod run_track_tests;
mod turn_track_tests;
mod view_cache_tests;
mod sub_thread_rows_tests;
mod thread_panel_fit_tests;
mod session_layout_tests;
mod chrome_settings_tests;
mod sub_thread_reports_tests;
mod tool_rows_tests;
mod web_search_step_tests;
mod delegation_tree_tests;
mod file_link_gap_tests;
mod run_card_tests;
mod own_picture_tests;
mod channel_reports_tests;
mod pilot_dm_details_tests;
mod pilot_talk_tests;
mod attachment_card_tests;
mod coding_routing_tests;
mod chatpage_tests;
mod coding_thread_work_tests;
mod context_panel_tests;
mod message_files_tests;
mod live_run_fold_tests;
mod live_run_stage_tests;
mod steady_run_tests;
mod turn_ids_tests;
mod side_thread_panel_tests;
mod side_list_tests;
mod spacing_tests;
mod thread_reading_tests;
mod needs_you_glyph_tests;
mod run_preview_tests;
mod run_view_tests;
mod workspace_chats_tests;
pub mod obs;
pub mod r4_scene;
pub mod gb_scene;
pub mod live_scene;
pub mod run_on;
pub mod search;
pub mod send_to;
mod send_to_tests;
mod run_line_tests;
mod run_thinking_tests;
pub mod share;
pub mod shots;
pub mod stash;
pub mod switch;
mod switch_tests;
mod share_tests;
pub mod sessions;
pub mod side_list;
pub mod side;
pub mod thread_panel;
pub mod tools;
pub mod ghost;
pub mod guest;
pub mod strip;
pub mod tray;
pub mod turn;
pub mod view;
pub mod wake;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use gpui::{
    div, prelude::FluentBuilder, AnyElement, App, AppContext, Entity, Global, InteractiveElement,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{avatar, chip, Button};
use nova_kit::icons::{icon, Mark};
use nova_kit::overlays::{Align, Placement, Side};
use nova_kit::theme::avatar as fills;
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_12, sp_14, sp_2, sp_3, sp_4, CHAT_COLUMN};
use nova_kit::{u, ActiveTheme, MarkState, Theme};
use nova_shell::HeaderTitle;

use crate::pages::Page;
use data::{Kind, ThreadModel};
pub use view::ThreadView;

/// A reference moment a scene freezes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    Thread102,
    /// 102p: the doc chip clicked open into its preview.
    Peek102,
    /// 214f: 102's thread with a file open beside it, no hover card staged.
    File214f,
    GoalQueue103,
    Handoff104,
    /// The channel with its Details open (BRAND.md 16): who is in, search and the room's menu.
    Details104d,
    Thinking105,
    Question106,
    /// #1243: a tool approval waits; the quiet line over the composer says Send declines it.
    Decline1243,
    /// 1243b (PR 1261): the approval declined by typing; the card reads Deny and the reason stands as the person's line.
    Declined1243b,
    /// 107: Lead's DM mid-run with the Pilot's status card open from its live face (its settings are Details', 107d).
    Settings107,
    Brain108,
    /// 109c: a Pilot shows a links card whose items are places in this app (docs/genui-plan.md).
    Shown109c,
    /// 109i: a Pilot shows a trend card (one number moving).
    Shown109i,
    /// 109j: a Pilot shows a compare card (one measure across a few things).
    Shown109j,
    /// 109k: a Pilot shows a rows card (a short table as a list).
    Shown109k,
    /// 109d: the other cards a thread draws on the one frame: status, denied, connect and a live setting card.
    Cards109d,
    /// 109f: a form in the dock, one field a page (docs/genui-plan.md, slice 3a).
    Form109f,
    /// 109g: a form's several-picks field in the dock with two choices on (slice 3b).
    Form109g,
    /// 109h: a form's short-text field in the dock: the chat box asks its question and takes the answer.
    Form109h,
    Voice109,
    Screenshot110,
    Attachments111,
    Search112,
    Error113,
    ErrorHover113b,
    /// 113r (462): the error node open on its retries, the one in flight shimmering.
    ErrorRetry113r,
    /// 113d (462): the reply after the error collapsed it - success reads shut and quiet.
    ErrorDone113d,
    RateLimit114,
    /// 102m: a formatted reply (Markdown), no reference PNG.
    Markdown102m,
    /// 102fl: a reply naming files in code and a web link, T3 Code's link look.
    FileLinks102fl,
    /// 102f3 and 102f6: several files dropped at once draw as one group.
    Files102f3,
    /// A person's inline mention, then a joining Pilot's shaped answer as plain text.
    GuestReply102gr,
    Files102f6,
    /// 102x: a reply in the answer shape with a long output path, and a message sent with the old
    /// "Attached files" instruction, which draws as its chips.
    Review102x,
    /// 102ma (the @ was not centred with the plus and the other icons): 102x's channel, its box at
    /// rest with a typed @mention.
    Mention102ma,
    /// 101p: a new thread with its people and agents picked, before the first message.
    People101p,
    /// 101k: a new thread with Code picked and its folder named.
    Code101k,
    /// 101c: a new thread with Channel picked.
    Channel101c,
    /// 101rc: a new thread with its computer list open: the first step to start on another computer.
    Computers101rc,
    /// 101r: a new thread on a linked computer, its folder sheet open on that computer's projects.
    Remote101r,
    /// 101rb: the same sheet browsing one of that computer's folders.
    RemoteBrowse101rb,
    /// 105w: a direct thread's work folded into one quiet line among the bubbles.
    Work105w,
    /// 105v: Gmail failed through Codex, so the same turn went on through Claude, the next agent with Gmail. Each
    /// Gmail step says which agent it went through, and the chat box carries the note (when one
    /// connector fails, people can set up more than one).
    Service105v,
    /// 105vr: the same run while it goes on through Claude: its call runs and the chat box carries the note, which goes
    /// when the run ends.
    Service105vr,
    /// 105o: the same chat with its Worked row opened: one row for the turn, every step in order, the one that opened a
    /// thread pressable.
    Work105o,
    /// 1127: a Pilot DM after `delegate` started a named coding sub-thread on the asked model.
    Delegate1127,
    /// 105l: a walk-away run's chat, ended on its result card.
    Leave105l,
    /// 212: Lead's direct thread while it drives the browser beside the chat.
    Browser212,
    /// Lead's run that drove the browser, its three steps folded into one row.
    ShotsBrowser,
    /// The same run with its fold open, the screenshot under its step.
    ShotsBrowserOpen,
    /// A run that drove the computer, its fold open on four steps and two screenshots.
    ShotsComputer,
    /// 105p: a direct thread with a person, in bubbles.
    Person105p,
    /// 105h: an empty direct thread with a Pilot: Grok Bot's hero (mark, "Message Lead", four prompts).
    Hero105h,
    /// 105m (measured against Grok Bot): a Pilot's long structured reply in its chat.
    Reply105m,
    /// 105g: a goal in a Pilot's DM, its tray over the DM composer while the Pilot works.
    Goal105g,
    /// 106c: a Pilot asks in a channel with choices: the card in the timeline, with its Send.
    QuestionChannel106c,
    /// 201k: a coding thread's Pilot asks four questions: the first in the Ask tray on the chat box.
    Ask201k,
    /// 201m: the coding thread's box with several lines: the words on top, the controls under them.
    Lines201m,
    /// 201d: the coding thread's Details: Workspace, Usage and Context.
    Details201d,
    /// 201w: the coding thread past the warning mark (172k of 200k): the mark right of the model words.
    Warn201w,
    /// 201f (Reason 03): the coding thread at rest on its first answer, Reason's status line under it.
    Done201f,
    /// 201lv (after T3 Code's work log): the coding thread's second run streaming, open:
    /// its thoughts, a read, its commands' group, the reasoning still coming. 201ld: that run just ended, folded to its
    /// line; 201lo: ended and opened again, the commands' group open.
    LiveRun201lv,
    /// 201lw: that run past its thought, a command running (the run's line says Working).
    LiveWork201lw,
    RunDone201ld,
    RunOpen201lo,
    /// 201g: the coding thread after a model change, then a handoff to another agent: one quiet divider row each.
    Handoff201g,
    /// 201go: 201g with the handoff's divider pressed open on the handed text.
    HandoffOpen201go,
    /// 201gf: a handoff that failed, its sentence and Send again; the picker still on that agent, so the composer says
    /// the next send hands the thread over.
    HandoffFailed201gf,
    /// 201gp: the send that hands the thread over, live: its divider pending while the new agent opens.
    HandoffLive201gp,
    /// j4d: the channel at work with its Details open: Workspace, Working and Usage.
    DetailsJ4d,
    /// 106g: the stack's specimen: 106c's question under a goal tray, the tray flush on the card (not a product state:
    /// #site-launch carries no goal).
    QuestionGoal106g,
    /// 106d (688): 106c answered, minimized to the question and the answer.
    QuestionAnswered106d,
    /// 106m (688): three questions, the first answered, the second shown: 2 of 3.
    Questions106m,
    /// 104r: the reporting Pilot's one report after the peer it handed work to answered.
    Report104r,
    /// 104a: the same turn while the peer works: its line shimmers, its mark moves; a team of 12 ("+9").
    Working104a,
    /// 104o: the report's Output card with its hover preview; a company of 24 ("24 people").
    Output104o,
    /// 104g: two Pilots answer in the channel, each with only its report; the run is in its own chat.
    RoomReports104g,
    /// 104w: the same channel mid-run: Shipper's report, then the one line that says Lead is working.
    RoomLive104w,
    /// 105k: Lead's own chat, opened from its report: the ask from #site-launch, its work, its handoff to Shipper,
    /// Shipper's answer and its report.
    OwnRun105k,
    /// 102a: a plain agent called on with no model: the card asks; another agent's model on its header chip.
    ModelCard102a,
    /// 102b (363): the same call on Claude Code — its card, Codex's model on the header chip.
    ModelCard102b,
    /// 102c: a plain channel's "+" menu: no Model row, and Commands open on the slash commands (ticket 1043).
    Commands102c,
    /// 102t: the "+" menu's Tools list open beside it (the old app's tools registry).
    Tools102t,
    /// 102k: the "+" menu's Skills list open beside it, long enough to scroll.
    Skills102k,
    /// 102l: the "/" list over the composer with every skill, command and built-in entry, scrolling inside its cap.
    Slash102l,
    /// 102am: New's box with a long model and the agent's long mode, at the smallest window.
    AgentMode102am,
    /// 102ac: the "/" list filtered by "sea", the agent's own commands under Nova's.
    AgentSlash102ac,
    /// 102s: /compact's line and the /status card in the channel.
    Status102s,
    /// 102h: the header's more button opens the thread's menu.
    More102h,
    /// 102p: the member list under the header cluster, plain agents (Claude Code, Codex) among the Pilots and people.
    Members102p,
    /// 102ad: the add menu under the bar's share button: the Pilots and agents not in the channel yet, and New Pilot.
    Add102ad,
    /// 102w: a Pilot's work products (a CSV, a diagram) as chips in the channel.
    Products102w,
    /// 102r: reactions under messages (the person's own highlighted) and the picker open from a hovered message.
    Reactions102r,
    Reactions105r,
    /// 102e: a channel with nothing said yet: its mark, its name and how to start.
    Empty102e,
    /// 105t: a Pilot's open run with a tool load, a long path and a failed command, one calm line each.
    Tools105t,
    /// 230r: a Pilot waiting on a sub-thread, then a report back: its summary first, its details
    /// folded, inline code (a path, a list of code only) on its quiet wash.
    Report230r,
    /// 102u: 102r's pills, the Working pill on the person's post with its tooltip open (826).
    StatusTip102u,
    /// B10: a coding thread's model chip, closed (Picker10) and pressed, its menu open with the effort flyout out
    /// (Picker10Menu). A channel has no model to pick.
    Picker10,
    Picker10Menu,
    /// New's chip pressed in a narrow window (b10e): its box nears the window's right edge, so the effort flyout has no
    /// room right of the menu and flips left.
    Picker10Edge,
    /// B10b: the open menu on a Pilot's thread, ending with "Save as this Pilot's model".
    Picker10Pilot,
    /// b10f: the coding thread's menu with its access popover out: each level's icon, word and line.
    Picker10Access,
    /// 102i: a tool, a skill and a file linked inline in a message, and a file going in at the cursor of the draft.
    Inline102i,
    /// 102y: a reply: the person's post quoting the Pilot's line, Reply beside the add-reaction button on a hovered
    /// post, and a second reply's quote above the composer.
    Reply102y,
    /// 102q: words selected in a post, the quote button under the selection's end.
    Quote102q,
    /// 102qm: 102q with the quote button pressed: this chat box, then the people, Pilots and chats Send to reaches.
    Quote102m,
    /// 102sn: Add people on a thread, before the peer-chats notice is accepted.
    Share102sn,
    /// 102sp: Add people on a thread: how their prompts run, then the friends and teammates to invite.
    Share102sp,
    /// 102sm: a shared thread: a friend's line in the owner's own thread, under their name (share-thread S3).
    Share102sm,
    /// 102so: a shared thread: what the owner can change for one person (share-thread S4).
    Share102so,
    /// 102st: two prompts set aside with Cmd+S, and their list open over the chat box's Stash tab (T3 Code's stash).
    Stash102st,
    /// 102se: a reader up the thread with nothing new below: the quiet "Scroll to end" pill (T3 Code).
    ScrollEnd102se,
    /// 102tl: a pasted log over the 120,000-character cap, its send refused: the line over the chat box says by how much
    /// (T3 Code's prompt-length validation).
    TooLong102tl,
    /// 102mm: the timeline minimap in the left gutter, a strip hovered: its prompt and the opening of its answer
    /// (T3 Code's timeline minimap).
    Minimap102mm,
    /// 102tt: a plain thread with one agent, drawn as T3 Code and Reason draw a thread:
    /// the person's bubbles on the right, each answer its closed "Worked for" line and plain words, a failed
    /// turn one notice, no summary line under the answer.
    Turns102tt,
    /// 102n: a Pilot's calls to Sequence's own tools (read the thread, posted, opened a sub-thread) as one quiet work
    /// row, and the sub-thread it opened folded under its row (Nova MCP slice 1).
    Mcp102n,
    /// J4: one session this thread started: the sessions tray's line, folded.
    Sessions1,
    /// J4: three sessions (working, needs you, PR ready) on the goal tray: the line, folded, joined to the goal's.
    Sessions3,
    /// J4: the same three, the tray open: a row each with its prompt field, Open and Stop.
    Sessions3Open,
    /// R5: a Pilot's DM with its Details pane open: computer, three sessions, two loops.
    Details107d,
    /// pages-share-plan slice 3: a Page beside a Pilot's DM.
    PagePanel221,
    /// Panes-plan: Details and a Page open beside the Lead DM together (scene 222).
    Panes222,
    /// sidebar-clean-plan slice 2: Board pressed in the Lead's Details: the Lead's tickets beside the DM (scene 223).
    Board223,
    /// S1: the channel with a message's reply thread open beside it (three replies and its composer).
    ThreadS1,
    /// A new thread on a computer with no agent program (312): the composer's connect strip.
    NoProvider,
    /// 770: the first New thread on a computer where Import finds other agents' files: the offer above the composer.
    ImportOffer,
    /// 770: the same New thread after Import everything worked, on a later visit: the offer gone.
    ImportDone,
    /// 770: the offer while the import runs, its line in the button's place.
    ImportRunning,
    /// 770: the offer as the import ends: what came in.
    ImportResult,
    /// 836: a past Claude Code session open as its thread (sample turns): read-only, the quiet line where the composer was.
    Imported836,
    /// 770: the offer after the import failed: the error and Try again.
    ImportFailed,
    /// 116 (435, 527): the demo thread after its scripted turn — the person's bubble, the work row
    /// open to its Read steps, the answered approval card and the answer, under the strip that says
    /// what the thread is.
    Demo116,
    /// 116r (527): the scripted turn mid-way, the mark reading its second page.
    Demo116r,
    /// 116a (527): the scripted turn waiting on its approval card.
    Demo116a,
    /// g01 (394): a chat of the person and its Pilots — every plain line processed, in Direct bubbles.
    GroupSolo,
    /// g02 (394): several people and the bots — an @ call routes to its Pilot, in Direct bubbles.
    GroupTeam,
    /// g03 (686): the person and six Pilots, each in its own look.
    GroupPilots,
    /// 115: a reader up the thread while a turn streams below: the "New messages" pill over the
    /// composer (motion spec 4.6).
    NewMessages115,
    /// 105f (526): the first Pilot's DM right after onboarding: empty, the composer focused.
    FirstPilot,
}

thread_local! {
    static STAGED: Cell<Option<Moment>> = const { Cell::new(None) };
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    /// 102p: the member list opens once the cluster is first drawn.
    static MEMBERS_OPEN: Cell<bool> = const { Cell::new(false) };
    /// 102ad: the add menu opens once the cluster is first drawn.
    static ADD_OPEN: Cell<bool> = const { Cell::new(false) };
    /// 102so: a shared thread's person menu opens once the cluster is first drawn.
    static PERSON_OPEN: Cell<bool> = const { Cell::new(false) };
    /// 101rc: New's computer list opens once its place line is first drawn.
    static COMPUTERS_OPEN: Cell<bool> = const { Cell::new(false) };
    /// b10b, b10c, b10e: the coding thread's model chip is pressed once it is drawn; `Some(true)` with the effort out.
    static PICKER_OPEN: Cell<Option<bool>> = const { Cell::new(None) };
}

/// b10b, b10c, b10e: whether a scene asked for the model chip to be pressed, and with the effort flyout out; once.
pub(crate) fn take_picker_open() -> Option<bool> {
    PICKER_OPEN.with(|o| o.take())
}

/// Freezes `m` for the next render: the chat store starts fresh and the view the moment belongs to
/// opens in that state.
pub fn stage(m: Moment) {
    bot_cards::reset();
    obs::stage(None);
    STAGED.with(|s| s.set(Some(m)));
    GENERATION.with(|g| g.set(g.get() + 1));
}

/// Whether a scene froze a moment (renders keep the composer unfocused, as the references draw it).
pub fn staged() -> bool {
    STAGED.with(|s| s.get()).is_some()
}

/// Whether the staged moment is one where the thread has just opened, so the composer takes the keyboard as it does
/// in the app (526: the first Pilot's DM). Every other staged moment keeps it unfocused.
pub fn staged_focus() -> bool {
    STAGED.with(|s| s.get()) == Some(Moment::FirstPilot)
}

/// How many thread views the chat store keeps alive once at rest: the threads used most recently. Every opened thread
/// was kept for the life of the app before (RAM back near its baseline after threads close).
pub(crate) const KEPT_VIEWS: usize = 8;

#[derive(Default)]
pub struct ChatStore {
    views: HashMap<SharedString, Entity<ThreadView>>,
    /// The keys of `views`, least recently used first.
    used: Vec<SharedString>,
    /// Views let go while something else still held them: reused while alive, so a thread never has two.
    resting: HashMap<SharedString, gpui::WeakEntity<ThreadView>>,
    search: Option<(SharedString, Entity<search::SearchPage>)>,
    generation: u64,
}

impl Global for ChatStore {}

thread_local! {
    static KEYS_BOUND: RefCell<bool> = const { RefCell::new(false) };
}

fn store(cx: &mut App) -> &mut ChatStore {
    if KEYS_BOUND.with(|b| !std::mem::replace(&mut *b.borrow_mut(), true)) {
        view::bind_keys(cx);
    }
    let generation = GENERATION.with(|g| g.get());
    let s = cx.default_global::<ChatStore>();
    if s.generation != generation {
        s.views.clear();
        s.used.clear();
        s.resting.clear();
        s.search = None;
        s.generation = generation;
    }
    cx.global_mut::<ChatStore>()
}

/// The view of thread `key`, created on first use (and staged when a scene asked for it).
pub fn thread(key: &str, cx: &mut App) -> Entity<ThreadView> {
    if let Some(v) = kept(key, cx) {
        return v;
    }
    // The demo thread is fixtures whatever the source (435): a send can never reach a provider.
    let model = if key == demo::VIEW_KEY {
        demo::model()
    } else {
        data::source(cx).thread(key)
    };
    let view = cx.new(|cx| ThreadView::new(model, cx));
    if let Some(m) = STAGED.with(|s| s.get()) {
        if moment_key(m) == key {
            apply(m, &view, cx);
        }
    }
    keep(key.to_string().into(), view.clone(), cx);
    // After this update: a view being drawn right now cannot be read.
    cx.defer(trim);
    view
}

/// Thread `key`'s view when the store still has it (kept, or let go but alive), now the most recently used.
fn kept(key: &str, cx: &mut App) -> Option<Entity<ThreadView>> {
    let s = store(cx);
    if let Some(v) = s.views.get(key).cloned() {
        if let Some(i) = s.used.iter().position(|k| k.as_ref() == key) {
            let k = s.used.remove(i);
            s.used.push(k);
        }
        return Some(v);
    }
    let v = s.resting.remove(key)?.upgrade()?;
    keep(key.to_string().into(), v.clone(), cx);
    Some(v)
}

fn keep(key: SharedString, view: Entity<ThreadView>, cx: &mut App) {
    let s = store(cx);
    s.used.retain(|k| *k != key);
    s.used.push(key.clone());
    s.resting.remove(&key);
    s.views.insert(key, view);
}

/// Lets go of the least recently used views at rest beyond [`KEPT_VIEWS`]; the next open reads the store again.
fn trim(cx: &mut App) {
    let s = store(cx);
    if s.views.len() <= KEPT_VIEWS {
        return;
    }
    let order = s.used.clone();
    let mut over = s.views.len() - KEPT_VIEWS;
    for k in order.iter().take(order.len().saturating_sub(1)) {
        if over == 0 {
            break;
        }
        let Some(v) = store(cx).views.get(k).cloned() else { continue };
        if !v.read(cx).at_rest() {
            continue;
        }
        let s = store(cx);
        s.views.remove(k);
        s.used.retain(|x| x != k);
        s.resting.retain(|_, w| w.upgrade().is_some());
        s.resting.insert(k.clone(), v.downgrade());
        crate::pages::chat::forget_opened(k);
        over -= 1;
    }
}

/// Whether thread `key`'s view exists (opened before, or a new thread that just became this one).
pub fn has_thread(key: &str, cx: &mut App) -> bool {
    kept(key, cx).is_some()
}

/// A new thread became a stored one: its view moves to the thread's key, and New thread starts fresh.
pub fn rekey(from: &str, to: &str, view: Entity<ThreadView>, cx: &mut App) {
    let s = store(cx);
    s.views.remove(from);
    s.used.retain(|k| k.as_ref() != from);
    s.resting.remove(from);
    keep(to.to_string().into(), view, cx);
}

fn moment_key(m: Moment) -> &'static str {
    use Moment::*;
    match m {
        Thinking105 | Question106 | Details107d | PagePanel221 | Panes222 | Board223 | Settings107
        | Brain108 | Shown109c | Shown109i | Shown109j | Shown109k | Cards109d | Form109f | Form109g | Form109h | Voice109 | Screenshot110
        | Work105w | Work105o | Service105v | Service105vr | Tools105t | Delegate1127 | Leave105l
        | Browser212 | Goal105g | Hero105h | Reply105m | Reactions105r | ShotsBrowser | ShotsBrowserOpen | ShotsComputer | OwnRun105k => "dm:Lead",
        Person105p => "dm:Priya Shah",
        People101p | Code101k | Channel101c | Computers101rc | Remote101r | RemoteBrowse101rb | NoProvider | ImportOffer | ImportDone
        | ImportRunning | ImportResult | ImportFailed | AgentMode102am => "new",
        Demo116 | Demo116r | Demo116a => "dm:demo",
        FirstPilot => "dm:Pilot",
        GroupSolo => "dm:group-solo",
        GroupTeam => "dm:group-team",
        GroupPilots => "dm:group-pilots",
        Turns102tt => "launch-email",
        Ask201k | Lines201m | Details201d | Warn201w | Done201f | LiveRun201lv | LiveWork201lw | RunDone201ld | RunOpen201lo | Picker10 | Picker10Menu | Picker10Pilot | Picker10Access => crate::pages::surfaces::SAMPLE_THREAD,
        Handoff201g | HandoffOpen201go | HandoffFailed201gf | HandoffLive201gp => crate::pages::surfaces::SAMPLE_THREAD,
        Picker10Edge => "new",
        _ => "site-launch",
    }
}

/// 201lv, 201lw, 201ld and 201lo: the run streams through the live builder, as a coding agent's events arrive.
fn live_run(m: Moment, v: &mut ThreadView, cx: &mut gpui::Context<ThreadView>) {
    use serde_json::json;
    v.coding = true;
    let mut items = v.model.items.clone();
    items.push(data::Item::message(data::Who::me(), "10:58", vec![data::t("Keep the email when the password is wrong, and show the error under the field.")]));
    items.push(data::Item::Thinking { mark: Mark::Shipper, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] });
    v.set_items(items);
    let mut b = real::Builder::new(false, Mark::Shipper);
    b.live = true;
    v.live = Some(b);
    let step = |kind: &str, label: &str, target: &str, id: &str| json!({ "type": "step", "kind": kind, "label": label, "target": target, "status": "done", "id": id });
    for e in [
        json!({ "type": "thinking", "text": "A failed sign-in clears every field. The reset is in onError, so keeping the email means clearing only the password there." }),
        json!({ "type": "text", "delta": "I'll read the form and its hook first." }),
        step("read", "Read", "src/signup/SignupForm.tsx", "r1"),
        step("read", "Read", "src/signup/useSignup.ts", "r2"),
        json!({ "type": "text", "delta": "The reset is in onError. Keeping the email and clearing only the password." }),
        json!({ "type": "step", "kind": "edit", "label": "Edited", "target": "src/signup/SignupForm.tsx", "status": "done", "id": "e1", "added": 6, "removed": 3 }),
        step("term", "Ran", "npm test -- signup", "t1"),
        step("term", "Ran", "npm run lint", "t2"),
        json!({ "type": "thinking", "text": "Both pass. The error should sit under the password field, not over the form, so a screen reader reads it with the field. Next, the field's aria-describedby." }),
    ] {
        v.demo_event(e, cx);
    }
    if m == Moment::LiveRun201lv {
        return;
    }
    if m == Moment::LiveWork201lw {
        v.demo_event(json!({ "type": "step", "kind": "term", "label": "Ran", "target": "npm test -- a11y", "status": "running", "id": "t3" }), cx);
        return;
    }
    v.end_turn(cx);
    if let (Moment::RunOpen201lo, Some(ix)) = (m, v.model.items.iter().rposition(|i| matches!(i, data::Item::Message { work: Some(_), .. }))) {
        v.run_held.insert(ix, true);
        if let Some(data::Item::Message { work: Some(w), .. }) = v.model.items.get(ix) {
            if let Some(items::Piece::Group(r)) = items::pieces(&w.steps, true).into_iter().rfind(|p| matches!(p, items::Piece::Group(_))) {
                v.fold_open.insert((ix, r.start));
            }
        }
    }
}

/// The shots' fold frames (`SEQUENCE_SHOT_RUN_FOLD`): 201lv's live run ends now.
pub fn end_staged_run(cx: &mut App) {
    if has_thread(crate::pages::surfaces::SAMPLE_THREAD, cx) {
        thread(crate::pages::surfaces::SAMPLE_THREAD, cx).update(cx, |v, cx| v.end_turn(cx));
    }
}

/// Scene 102x: attachments as tiles, then a Pilot's reply with inline code and a file link.
pub(crate) fn items_review() -> Vec<data::Item> {
    use data::{t, Item, Who};
    vec![
        Item::message(Who::me(), "10:40", vec![t("Can you look at these?\n\nAttached files, read them with your tools:\n@C:\\Users\\sam\\Desktop\\hero-final.png\n@C:/work/launch-plan.pdf")]),
        Item::message(Who::Pilot(Mark::Lead), "10:44", vec![t("The signup form is live on staging.\nDid: built the form and ran the checks.\n- C:/Users/sam/Documents/Projects/signup-form/\n- src/signup.rs\n- `cargo test -p signup`\nNext: point the main site at it.")]),
    ]
}

/// Scene 105vr's note: the driver's words when a Gmail call fails through Codex and Claude has Gmail too.
const SERVICE_NOTE: &str = "Gmail failed through Codex. Continuing on Claude.";

/// Scenes 105v and 105vr: the run's own events, worded as the driver sends them, through the live builder, so its steps
/// read as the app draws them. `retrying` stops while Claude's call runs. The work row is open to show each step.
pub(crate) fn items_service(retrying: bool) -> Vec<data::Item> {
    let mut b = real::Builder::new(true, Mark::Lead);
    b.live = retrying;
    let mut items = vec![];
    b.person(&mut items, "Find the March itinerary in my Gmail.", 0);
    let step = |label: &str, status: &str, id: &str| {
        serde_json::json!({ "type": "step", "kind": "tool", "label": label, "target": "", "status": status, "id": id })
    };
    let claude = "Searched Gmail for \"March itinerary\" through Claude";
    let mut events = vec![
        (1_000, step("Searched Gmail through Codex", "running", "mcp_g")),
        (3_000, step("Gmail search through Codex failed", "failed", "mcp_g")),
        (4_000, step(claude, "running", "tu_g")),
    ];
    if !retrying {
        events.extend([
            (6_000, step(claude, "done", "tu_g")),
            (7_000, serde_json::json!({ "type": "text", "delta": "Found it: the March itinerary from the travel desk, sent on the 4th." })),
            (8_000, serde_json::json!({ "type": "done" })),
        ]);
    }
    for (at, v) in events {
        b.event(&mut items, &v, at);
    }
    for i in &mut items {
        if let data::Item::Activity { collapsed, .. } = i {
            *collapsed = false;
        }
    }
    items
}

/// Scenes 104g and 104w: Lead and Shipper asked in #site-launch, each posting only its report; `live`, the
/// channel while Lead still works, its one line under Shipper's report.
pub(crate) fn items_room(live: bool) -> Vec<data::Item> {
    use data::{at, t, Item, Who};
    let ask = vec![at("Lead", Some(Mark::Lead)), t(" "), at("Shipper", Some(Mark::Shipper)), t(" check every link on staging and build the launch checklist.")];
    let report = |m: Mark, time: &str, words: &str, id: i64| {
        let mut post = Item::message(Who::Pilot(m), time, vec![t(words)]);
        if let Item::Message { id: at, .. } = &mut post {
            *at = Some(id);
        }
        post
    };
    let mut items = vec![data::priya_1031(), Item::message(Who::me(), "10:50", ask), report(Mark::Shipper, "10:52", "Checklist built, 14 rows, one per page.", ROOM_RUNS[0].0)];
    items.push(match live {
        true => Item::Thinking { mark: Mark::Lead, state: nova_kit::MarkState::Working, label: "Lead is working".into(), subs: vec![] },
        false => report(Mark::Lead, "10:53", "Two links broken on the signup page; noted in the checklist.", ROOM_RUNS[1].0),
    });
    items
}

/// Scenes 104g and 104w: each report's stored id and how long its Pilot worked for it in its own chat.
const ROOM_RUNS: [(i64, i64); 2] = [(9101, 31_000), (9102, 24_000)];

/// Scene 105k: Lead's own chat as the app reads it back after #site-launch's turn, through the live builder: where the
/// ask came from, the ask, its words and steps, its handoff to Shipper, Shipper's answer, and its report.
pub(crate) fn items_own_run() -> Vec<data::Item> {
    use serde_json::json;
    let mut items = vec![data::Item::Day("Today 10:50".into()), data::Item::System("#site-launch".into())];
    let mut b = real::Builder::new(true, Mark::Lead);
    b.names = vec![("Lead".into(), Some(Mark::Lead)), ("Shipper".into(), Some(Mark::Shipper))];
    b.person(&mut items, "@Lead @Shipper check every link on staging and build the launch checklist.", 0);
    let events = [
        json!({ "type": "text", "delta": "I'll crawl staging from the sitemap first; Shipper can build the checklist from what breaks." }),
        json!({ "type": "step", "kind": "read", "label": "Read", "target": "site/sitemap.xml", "status": "done" }),
        json!({ "type": "step", "kind": "term", "label": "Ran", "target": "npx linkinator https://staging.example.com --recurse", "status": "done" }),
        json!({ "type": "step", "kind": "read", "label": "Read", "target": "site/pages/signup.html", "status": "done" }),
        json!({ "type": "text", "delta": "@Shipper put the two broken signup links in the launch checklist." }),
        json!({ "type": "done" }),
    ];
    for (i, v) in events.iter().enumerate() {
        b.event(&mut items, v, 6_000 * i as i64);
    }
    b.handoff(&mut items, data::Item::Handoff { from: Mark::Lead, to: Mark::Shipper, task: "Put the two broken signup links in the launch checklist.".into(), thread: None, made: None });
    b.speak_as(Mark::Shipper);
    b.event(&mut items, &json!({ "type": "text", "delta": "Added both links to the launch checklist." }), 40_000);
    b.speak_as(Mark::Lead);
    b.event(&mut items, &json!({ "type": "text", "delta": "Two links broken on the signup page; @Shipper added both to the checklist." }), 46_000);
    for i in &mut items {
        if let data::Item::Activity { collapsed, .. } = i {
            *collapsed = false;
        }
    }
    items
}

/// Scene 107: Lead's DM mid-run as a live DM stores it (its steps on one working line, its face leading the line), so
/// the card from that face has a run to list.
pub(crate) fn items_107_live() -> Vec<data::Item> {
    let mut items = data::items_107_settings();
    let Some(data::Item::Message { work: Some(w), .. }) = items.pop() else {
        return items;
    };
    items.push(data::Item::Activity { mark: Mark::Lead, verb: "worked".into(), duration: w.duration, steps: w.steps, closing: None, collapsed: true, turn: w.turn });
    items.push(data::Item::Thinking { mark: Mark::Lead, state: nova_kit::MarkState::Working, label: "Lead is working".into(), subs: vec![] });
    items
}

fn apply(m: Moment, view: &Entity<ThreadView>, cx: &mut App) {
    use Moment::*;
    view.update(cx, |v, cx| {
        let items = match m {
            Thread102 | Peek102 | File214f | ThreadS1 | AgentSlash102ac => data::items_102(),
            GoalQueue103 => data::items_103(),
            Handoff104 | Details104d | PagePanel221 | Panes222 => data::items_104(),
            Thinking105 => data::items_105(),
            Question106 => data::items_106(),
            Decline1243 => {
                let options = vec![("Allow".into(), true), ("Always allow".into(), false), ("Deny".into(), false)];
                let q = data::Question { title: "Run psql against the production database?".into(), options, other: "ap1".into(), detail: "psql \"$PROD_DATABASE_URL\" -f migrations/0042_users.sql".into(), picked: None };
                vec![
                    data::Item::bubble("Migrate the users table."),
                    data::Item::PilotLine { mark: Mark::Lead, text: "".into(), citations: vec![], question: Some(q), id: None, reactions: vec![] },
                ]
            }
            Declined1243b => {
                let options = vec![("Allow".into(), true), ("Always allow".into(), false), ("Deny".into(), false)];
                let q = data::Question { title: "Run psql against the production database?".into(), options, other: "".into(), detail: "psql \"$PROD_DATABASE_URL\" -f migrations/0042_users.sql".into(), picked: Some(2) };
                vec![
                    data::Item::bubble("Migrate the users table."),
                    data::Item::PilotLine { mark: Mark::Lead, text: "".into(), citations: vec![], question: Some(q), id: None, reactions: vec![] },
                    data::Item::bubble("Use the staging db instead."),
                ]
            }
            // The run is live: the Pilot's face leads its working line, and the card hangs from that face.
            Settings107 => items_107_live(),
            Brain108 => data::items_108(),
            Shown109c => data::items_shown_links(),
            Shown109i => data::items_shown_trend(),
            Shown109j => data::items_shown_compare(),
            Shown109k => data::items_shown_rows(),
            Cards109d => data::items_cards(),
            Form109f => data::items_form(),
            Form109g => data::items_form_picks(),
            Form109h => data::items_form_text(),
            Voice109 => data::items_109(),
            Screenshot110 => data::items_110(),
            Attachments111 => data::items_111(),
            Search112 => data::items_112(),
            Error113 | ErrorHover113b | ErrorRetry113r | ErrorDone113d => {
                let mut items = data::items_113();
                if m == ErrorRetry113r {
                    if let data::Item::Message { error: Some(e), .. } = &mut items[1] {
                        e.attempts.push(data::Step { glyph: "refresh", text: "Retry 4".into(), meta: None, running: true, failed: false, opens: None, call: None });
                    }
                }
                if m == ErrorDone113d {
                    items.push(data::Item::message(data::Who::Pilot(Mark::Lead), "11:24", vec![data::t("Composer 2 built the form; the checklist is in the sheet.")]));
                }
                items
            }
            RateLimit114 => data::items_114(),
            Markdown102m => data::items_markdown(),
            FileLinks102fl => data::items_file_links(),
            Files102f3 => refs::items_dropped(3),
            GuestReply102gr => refs::items_guest_reply(),
            Files102f6 => refs::items_dropped(6),
            Review102x | Mention102ma => items_review(),
            Work105w | Goal105g => data::items_105w(),
            Service105v => items_service(false),
            Service105vr => items_service(true),
            Work105o => data::items_105o(),
            Delegate1127 => data::items_dm_delegate(),
            Leave105l => data::items_leave(),
            Browser212 => data::items_212(),
            ShotsBrowser | ShotsBrowserOpen => shots::scene_items(false),
            ShotsComputer => shots::scene_items(true),
            Person105p => data::items_priya(),
            Hero105h | FirstPilot | Empty102e => vec![],
            Reply105m => vec![
                data::Item::Day("Today 10:20".into()),
                data::Item::bubble("Look over the launch page and tell me what is missing."),
                data::Item::line(Mark::Lead, data::STRUCTURED_REPLY),
            ],
            Tools105t => data::items_105t(),
            QuestionChannel106c | QuestionGoal106g => data::items_question_channel(),
            Ask201k => v.model.items.iter().cloned().chain(data::items_coding_ask()).collect(),
            Lines201m | Details201d | Warn201w | Picker10 | Picker10Menu | Picker10Edge | Picker10Pilot | Picker10Access => v.model.items.clone(),
            Done201f | LiveRun201lv | LiveWork201lw | RunDone201ld | RunOpen201lo => v.model.items.iter().take(2).cloned().collect(),
            Handoff201g | HandoffOpen201go | HandoffFailed201gf | HandoffLive201gp => switch::scene_items(m, v.model.items.iter().take(2).cloned().collect()),
            QuestionAnswered106d | Questions106m => data::items_questions(m == Questions106m),
            Report104r | Output104o => data::items_report(),
            Working104a => data::items_working(),
            RoomReports104g => items_room(false),
            RoomLive104w => items_room(true),
            OwnRun105k => items_own_run(),
            ModelCard102a => data::items_model_card(),
            ModelCard102b => data::items_claude_card(),
            Share102sm => {
                let mut items = data::items_102();
                let at = items.iter().rposition(|i| matches!(i, data::Item::Message { .. })).map_or(items.len(), |ix| ix + 1);
                let who = data::Who::Person { name: "Bo Lindqvist".into(), initials: "BL".into(), fill: crate::people::fill("Bo Lindqvist") };
                items.insert(at, data::Item::message(who, "10:48", vec![data::t("I can take the docs while Claude fixes the build.")]));
                items
            }
            Turns102tt => turns_102tt(),
            Quote102q | Quote102m | Share102sn | Share102sp | Share102so | Stash102st | ScrollEnd102se | TooLong102tl | Minimap102mm | Commands102c | Tools102t | Skills102k | Slash102l | Status102s | More102h | Members102p | Add102ad => data::items_102(),
            Reactions102r | StatusTip102u => data::items_reactions(),
            Reactions105r => data::items_dm_reactions(),
            Report230r => data::items_230r(),
            Inline102i => data::items_inline(),
            Reply102y => {
                let mut items = data::items_inline();
                let quote = items.iter().rev().find_map(data::Quote::of);
                let mut reply = data::Item::message(data::Who::me(), "10:52", vec![data::t("Start with the waitlist form, then the full one.")]);
                if let data::Item::Message { quote: q, .. } = &mut reply {
                    *q = quote;
                }
                items.push(reply);
                items
            }
            Products102w => data::items_products(),
            GroupSolo => data::items_group_solo(),
            GroupTeam => data::items_group_team(),
            GroupPilots => data::items_group_pilots(),
            Mcp102n => data::items_mcp(),
            Sessions1 => data::items_sessions(1),
            Sessions3 | Sessions3Open | Details107d | Board223 | DetailsJ4d => data::items_sessions(3),
            People101p | Code101k | Channel101c | Computers101rc | Remote101r | RemoteBrowse101rb | NoProvider | ImportOffer | ImportDone | ImportRunning | ImportResult | ImportFailed | AgentMode102am => vec![],
            Imported836 => vec![
                // A long imported thread opens on its newest page under the "Load earlier" pill (1057).
                data::Item::System(real::OLDER.into()),
                data::Item::message(data::Who::me(), "Oct 28", vec![data::t("Why does the login page loop?")]),
                data::Item::message(data::Who::Pilot(crate::real::agent_mark("claude")), "Oct 28", vec![data::t("The redirect sends you back to /login. The session cookie is set for the wrong path, so the next page never sees it.")]),
                data::Item::message(data::Who::me(), "Oct 28", vec![data::t("Set it for the whole site then.")]),
                data::Item::message(data::Who::Pilot(crate::real::agent_mark("claude")), "Oct 28", vec![data::t("Done. The cookie's path is / now and the loop is gone.")]),
            ],
            NewMessages115 => data::items_scroll_tail(),
            Demo116 => {
                let (mut items, _, pick) = demo::staged(usize::MAX, Some(true));
                if let Some((ix, option)) = pick {
                    v.answers.insert(ix, option);
                }
                for i in &mut items {
                    if let data::Item::Activity { collapsed, .. } = i {
                        *collapsed = false;
                    }
                }
                items
            }
            Demo116r | Demo116a => demo::staged(if m == Demo116r { 3 } else { usize::MAX }, None).0,
        };
        if m == Imported836 {
            let mut members = data::Members::with_pilots(vec![]);
            members.agents = data::sample_agents().into_iter().take(1).map(|a| data::AgentChip { model: "".into(), ..a }).collect();
            members.count += 1;
            (v.model.name, v.model.members) = ("Why does the login page loop?".into(), Some(members));
            v.model.real = Some(data::RealRef { agent: "claude".into(), imported: true, ..Default::default() });
        }
        if m == NoProvider {
            crate::pages::settings::clis::set(cx, vec![]);
        }
        if matches!(m, ImportDone | ImportRunning | ImportResult | ImportFailed) {
            use crate::pages::settings::{import_words, real::reading, state::ImportRun};
            crate::pages::settings::state::ensure(cx);
            let u = cx.global_mut::<crate::pages::settings::state::Ui>();
            (u.import_run, u.import_line, u.import_done) = match m {
                ImportRunning => (ImportRun::Running, Some(reading("Codex", 2, 4).into()), false),
                ImportResult => (ImportRun::Done, Some(import_words(3, 2).into()), true),
                ImportFailed => (ImportRun::Failed, Some("Could not import: The working directory is not available".into()), false),
                _ => (ImportRun::Idle, None, true),
            };
        }
        if m == Members102p {
            if let Some(ms) = v.model.members.as_mut() {
                ms.agents = data::sample_agents();
                let agents: Vec<_> = ms.agents.iter().map(|a| (a.name.clone(), agent_lead(a))).collect();
                ms.count += agents.len();
                ms.everyone.extend(agents);
            }
            MEMBERS_OPEN.with(|o| o.set(true));
        }
        if m == Share102so {
            PERSON_OPEN.with(|o| o.set(true));
        }
        v.forced.scroll_end = m == ScrollEnd102se;
        // A reader really up the thread: the newest rows scrolled down under the pill's solid band.
        v.forced.scroll_up = if m == ScrollEnd102se { 160.0 } else { 0.0 };
        if m == TooLong102tl {
            let line = "12:04:31 build  ok  packages/web  dist/assets/index-4f9a2c.js  212.4 kB\n";
            let log = format!("Why does the deploy fail? Here's the log:\n{}", line.repeat(121_204 / line.len() + 1));
            v.composer.update(cx, |c, cx| {
                c.set_text(&log, cx);
                c.send(cx);
            });
        }
        if m == Turns102tt {
            // The sidebar's "Launch email" chat: one person and one agent, so no member cluster.
            v.turns = true;
            v.model.name = "Launch email".into();
            v.model.members = None;
            v.composer.update(cx, |c, cx| {
                c.config.placeholder = "Message Launch email".into();
                c.area.update(cx, |a, cx| a.set_placeholder("Message Launch email", cx));
            });
        }
        if m == Minimap102mm {
            v.minimap_hover = Some(1);
            v.minimap_over = true;
        }
        if m == Stash102st {
            let weak = v.composer.downgrade();
            v.composer.update(cx, |c, cx| stash::stage(c, weak, cx));
        }
        if m == Add102ad {
            ADD_OPEN.with(|o| o.set(true));
        }
        if m == Picker10Access {
            crate::pages::foundations::model_menu::stage_access_pop();
        }
        if m == Picker10Pilot {
            v.model.pilot = Some((Mark::Lead, MarkState::Idle, "".into()));
        }
        if matches!(m, Picker10 | Picker10Menu | Picker10Edge | Picker10Pilot | Picker10Access) {
            v.composer.update(cx, |c, _| {
                c.config.model = "Sonnet 5.5".into();
            });
            PICKER_OPEN.with(|o| o.set(match m {
                Picker10Menu | Picker10Edge => Some(true),
                Picker10Pilot | Picker10Access => Some(false),
                _ => None,
            }));
        }
        if m == ModelCard102a {
            if let Some(ms) = v.model.members.as_mut() {
                ms.agents = data::sample_agents();
            }
        }
        if m == ModelCard102b {
            if let Some(ms) = v.model.members.as_mut() {
                ms.agents = data::sample_agents_claude_waiting();
            }
        }
        if let Some(ms) = v.model.members.as_mut() {
            match m {
                Working104a => *ms = data::Members::team(&data::TEAM[..7]),
                Output104o => *ms = data::Members::team(&data::TEAM),
                _ => {}
            }
        }
        if m == Output104o {
            v.hover_at = Some((2, 4));
        }
        if m == People101p {
            let picks = ["mate:scout", "codex", "priya"];
            v.pending = add::candidates(&[], cx).into_iter().flat_map(|(_, l)| l).filter(|c| picks.contains(&c.member.id.as_str())).collect();
        }
        if m == Code101k {
            v.new_kind = add::NewKind::Code;
            v.new_folder = Some(("site".into(), "/work/site".into()));
            v.new_repo = true;
            v.new_branches = vec!["main".into()];
        }
        if m == Channel101c {
            // As picking Chat channel on New does: its name dialog opens over New once the page draws.
            ASK_CHANNEL.with(|a| a.set(true));
        }
        if m == Computers101rc {
            COMPUTERS_OPEN.with(|o| o.set(true));
        }
        if m == Remote101r {
            // As the person gets there: a folder of this computer on the line, then Studio picked, which clears it.
            v.new_kind = add::NewKind::Code;
            v.new_folder = Some(("site".into(), "/work/site".into()));
            v.set_new_computer(Some(("studio".into(), "Studio".into())), cx);
        }
        if matches!(m, Remote101r | RemoteBrowse101rb) {
            v.new_computer = Some(("studio".into(), "Studio".into()));
            let step = if m == Remote101r { remote_folders::Step::Start } else { remote_folders::Step::Browse(Some("/Users/ana/code".into())) };
            remote_folders::STAGE.with(|s| *s.borrow_mut() = Some(step));
        }
        v.set_items(items);
        if matches!(m, LiveRun201lv | LiveWork201lw | RunDone201ld | RunOpen201lo) {
            live_run(m, v, cx);
        }
        if matches!(m, Handoff201g | HandoffOpen201go | HandoffFailed201gf | HandoffLive201gp) {
            switch::stage(m, v);
            v.composer.update(cx, |c, _| c.config.model = "Gemini 3 Pro".into());
        }
        if matches!(m, RoomReports104g | RoomLive104w) {
            for (id, ms) in ROOM_RUNS {
                v.own_runs.insert(id, Some(nova_data::sequence_core::groupchat::OwnRun { thread: 0, from: 0, ms }));
            }
        }
        if matches!(m, ShotsBrowserOpen | ShotsComputer) {
            v.fold_open.insert((shots::SCENE_RUN, 0));
        }
        if m == Service105vr {
            v.failover_note = Some(SERVICE_NOTE.into());
            v.composer.update(cx, |c, cx| c.set_running(true, cx));
        }
        if matches!(m, Demo116 | Demo116r | Demo116a) {
            // The staged turn's mark, and the composer's running pill while it plays.
            let (state, playing) = match m {
                Demo116r => (MarkState::Reading, true),
                Demo116a => (MarkState::Waiting, true),
                _ => (MarkState::Done, false),
            };
            v.model.pilot = Some((demo::MARK, state, "".into()));
            v.composer.update(cx, |c, cx| c.set_running(playing, cx));
        }
        if m == NewMessages115 {
            // Up the thread while new content lands below (motion spec 4.6): the pill, no auto-scroll.
            v.list.scroll_to(gpui::ListOffset { item_ix: 0, offset_in_item: gpui::px(0.) });
            v.new_below = true;
            v.new_count = 3;
        }
        if m == Status102s {
            v.sample_compact(cx);
            v.show_status(cx);
        }
        v.model.goal = match m {
            // A channel draws no goal bar and no Queued chip. 106g keeps a goal in its thread to show
            // it, with nothing waiting.
            QuestionGoal106g => Some(data::launch_goal()),
            Goal105g => Some(data::dm_goal()),
            _ => None,
        };
        if m == QuestionGoal106g {
            if let Some(g) = v.model.goal.as_mut() {
                g.queue.clear();
            }
        }
        if let Some(c) = v.model.pilot.as_mut() {
            c.1 = MarkState::Working;
            c.2 = "Working".into();
        }
        v.tray_open = m == GoalQueue103;
        v.sessions_open = m == Sessions3Open;
        if m == Sessions3Open {
            // The sample rows have no store behind them: open the fixture sub-thread itself, so the scene shows the
            // live work beside the channel rather than a second copy of the rows.
            if let Some(row) = sessions::preferred(&v.session_rows()) {
                v.active_session = Some(row.ix);
                sessions::child_view(v, &row, cx);
            }
        }
        if matches!(m, Details104d | Details201d | DetailsJ4d) {
            v.details_open = true;
            v.details_usage = v.plan_windows(cx);
        }
        // The working sample started 2m 14s before the shot: Details counts from there.
        if m == DetailsJ4d {
            let at = nova_data::now_ms() - 134_000;
            for i in v.model.items.iter_mut() {
                if let data::Item::Session { status: Some(nova_shell::SessionStatus::Working), since, .. } = i {
                    *since = Some(at);
                }
            }
        }
        if m == Lines201m {
            v.composer.update(cx, |c, cx| c.stage("Make the signup form keep the email when the password is wrong,\nand show the error under the field\nwithout clearing it.", &[], None, cx));
        }
        if m == Done201f {
            v.model.goal = None;
        }
        if m == Warn201w {
            v.context = Some(strip::ContextUse { used: 172_000, window: 200_000 });
        }
        if m == PagePanel221 {
            v.page_panel = Some(page_panel::sample());
        }
        if m == Panes222 {
            v.details_open = true;
            v.details_loops = details::sample();
            v.details_wake = Some(wake::sample());
            v.page_panel = Some(page_panel::sample());
            v.side_order = vec![side::Side::Details, side::Side::Page];
        }
        if matches!(m, Details107d | Board223) {
            v.details_open = true;
            v.details_usage = v.plan_windows(cx);
            v.details_loops = details::sample();
            v.details_wake = Some(wake::sample());
        }
        if m == Board223 {
            v.board = Some(board_pane::Board::read(board_pane::Scope::Pilot { name: "Lead".into(), id: None }, cx));
            v.side_order = vec![side::Side::Details, side::Side::Board];
        }
        if m == ThreadS1 {
            if let Some(p) = v.model.items.iter().position(|i| matches!(i, data::Item::Message { .. })) {
                if let Some(child) = thread_panel::child_view(v, p, None, cx) {
                    child.update(cx, |c, _| c.set_items(data::thread_replies()));
                    let host = cx.entity();
                    v.reply_panel = Some(thread_panel::Panel::new(p, child, &host, cx));
                }
            }
        }
        v.forced.link_card = m == Thread102;
        v.forced.quote_menu = m == Quote102m;
        v.forced.share_sheet = match m {
            Share102sn => Some(false),
            Share102sp => Some(true),
            _ => None,
        };
        if matches!(m, Quote102q | Quote102m) {
            if let Some(ix) = v.model.items.iter().position(|i| matches!(i, data::Item::Message { .. })) {
                nova_kit::selectable::stage(&format!(":msg-{ix}.0"), 0..35, view::quote_owner(cx.entity().downgrade()), cx);
            }
        }
        v.peek_at = (m == Peek102).then_some((0, 0));
        v.forced.thread_preview = m == GoalQueue103;
        v.forced.queue_drag = (m == GoalQueue103).then_some(1);
        v.forced.queue_hover = (m == GoalQueue103).then_some(2);
        v.forced.option_hover = (m == Question106).then_some(1);
        if matches!(m, QuestionChannel106c | QuestionGoal106g) {
            v.answers.insert(3, 1);
        }
        if m == Form109g {
            v.form_said.insert(1, vec!["Home".into(), "Docs".into()]);
        }
        v.forced.error_hover = matches!(m, ErrorHover113b | ErrorRetry113r);
        v.forced.settings = m == Settings107;
        v.forced.search = (m == Search112).then_some("signup");
        v.forced.plus_menu = matches!(m, Commands102c | Tools102t | Skills102k);
        v.forced.plus_sub = match m {
            Tools102t => Some("tools"),
            Commands102c => Some("commands"),
            Skills102k => Some("skills"),
            _ => None,
        };
        v.forced.more_menu = m == More102h;
        v.forced.status_tip = (m == StatusTip102u).then_some((1, 0));
        v.forced.react_hover = match m {
            Reactions102r | Reactions105r => Some(1),
            Reply102y => Some(2),
            _ => None,
        };
        v.replying = (m == Reply102y).then(|| data::Quote { name: "Priya Shah".into(), text: "Launch plan for the new site. Email first, name optional.".into(), id: None });
        // A DM with one Pilot has no picker (686), so only the channel's opens; with no recents it shows the three statuses.
        if m == Reactions102r {
            v.reacting = Some(1);
            v.recent_reactions = vec![];
        }
        let composer = v.composer.clone();
        match m {
            Voice109 => composer.update(cx, |c, cx| c.stage("", &[], Some(14), cx)),
            Commands102c | Tools102t | Skills102k => composer.update(cx, |c, _| c.config.model = "".into()),
            Slash102l => {
                let list = tools::slash_list(&tools::skills(cx), &tools::workspace_commands(cx), data::ChatSource::commands(&data::Fixtures));
                composer.update(cx, |c, cx| {
                    c.config.model = "".into();
                    c.config.commands = std::rc::Rc::new(list);
                    c.menu = nova_kit::controls::composer::Menu::Slash { query: String::new() };
                    cx.notify();
                })
            }
            AgentMode102am => composer.update(cx, |c, cx| {
                c.config.model = "Gemini 3.1 Pro Preview".into();
                c.set_tail(nova_kit::controls::composer::Tail::Model { name: "Gemini 3.1 Pro Preview".into(), level: Some("High".into()) }, cx);
                c.set_agent_mode(Some("Architect, planning before it edits".into()), cx);
            }),
            AgentSlash102ac => {
                let nova = tools::slash_list(&tools::skills(cx), &tools::workspace_commands(cx), data::ChatSource::commands(&data::Fixtures));
                let theirs = agent_menu::rows(&data::sample_agent_commands(), &nova);
                composer.update(cx, |c, cx| {
                    c.config.commands = std::rc::Rc::new(nova.into_iter().chain(theirs).collect());
                    c.agent_group = "Gemini CLI".into();
                    c.stage("/sea", &[], None, cx);
                    c.menu = nova_kit::controls::composer::Menu::Slash { query: "sea".into() };
                    cx.notify();
                })
            }
            // Ticket 1043: chips draw their whole name, short or long.
            Mention102ma => composer.update(cx, |c, cx| c.stage("@Lead can you look at the launch copy?", &[], None, cx)),
            Inline102i => composer.update(cx, |c, cx| c.stage("With [[Research]], compare the header copy and numbers against [[+quarterly-research-findings-by-region.pdf]] today ", &[], None, cx)),
            Attachments111 => composer.update(cx, |c, cx| {
                c.stage(
                    "Compare these against the pages in checklist.csv.\nCall out any page where a link is still broken.\nFlag the header screenshot if the New label is missing.\nKeep the signup form to email and name.\nDraft a short note for Priya with the fixes.\nThen queue the copy review for Alex.",
                    &["launch-plan.pdf", "header.png", "checklist.csv"],
                    None,
                    cx,
                )
            }),
            _ => {}
        }
        // The picker's staged catalogue (372, m01): applied after the moment's own composer state, so
        // the "@…" query opens the menu on the rows the scene means to show.
        if let Some((list, query)) = refs::staged_mentions() {
            composer.update(cx, |c, cx| {
                c.config.mentions = std::rc::Rc::new(list);
                c.set_text(query, cx);
            });
        }
        cx.notify();
    });
}

/// The search page's state, kept while the query stays the same route.
pub fn search_state(query: &str, cx: &mut App) -> Entity<search::SearchPage> {
    if let Some((q, e)) = store(cx).search.clone() {
        if q.as_ref() == query {
            return e;
        }
    }
    let e = cx.new(|cx| search::SearchPage::new(query, cx));
    store(cx).search = Some((query.to_string().into(), e.clone()));
    e
}

// Pages -------------------------------------------------------------------------------------------

/// The cluster's faces and count — who is in: a channel's header cluster and a group chat's roster on its
/// Direct header (394).
fn member_faces(members: &data::Members, t: &Theme) -> gpui::Div {
    // Every face up to three, then three and "+N", past twenty "N people"; a click lists everyone.
    let (shown, more) = cluster_shape(members.count);
    let people = members.people.len().min(shown);
    let mut all: Vec<AnyElement> = members
        .people
        .iter()
        .take(people)
        .enumerate()
        .map(|(i, (initials, fill))| {
            nova_kit::marks::person_disc(
                initials.clone(),
                *fill,
                CLUSTER_FACE,
                format!("cluster-mark-{i}"),
            )
            .into_any_element()
        })
        .collect();
    for (i, m) in members.pilots.iter().take(shown - people).enumerate() {
        all.push(items::mark_tile(
            *m,
            CLUSTER_FACE,
            nova_kit::MarkState::Idle,
            format!("cluster-tile-{i}"),
            t,
        ));
    }
    member_stack(all, more, t)
}

/// The header's member stack: `all` faces side by side, then `more` ("+N"). A channel's cluster draws it, and so does
/// a group chat's name pill.
pub(super) fn member_stack(all: Vec<AnyElement>, more: Option<String>, t: &Theme) -> gpui::Div {
    // Council 104r (Nov 6 2026): every face is a 22 px disc in a 2 px ring of the page, each overlapping the next by
    // CLUSTER_OVERLAP, so initials show in full; a Pilot is its mark on the same disc (items::mark_tile).
    let ring = |face: AnyElement| div().p(u(CLUSTER_RING)).rounded_full().bg(t.bg).child(face);
    let gap = if all.is_empty() { 0. } else { 8. };
    // The first face (the person's own) draws on top of the stack, so their mark is never cut by the next one.
    let mut faces = div().flex().flex_row_reverse().items_center();
    for (i, face) in all
        .into_iter()
        .enumerate()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        faces = faces.child(if i == 0 {
            ring(face)
        } else {
            ring(face).ml(u(-CLUSTER_OVERLAP))
        });
    }
    div().flex().items_center().child(faces).children(
        more.map(|m| label(m, Role::SECONDARY, t.text3).ml(u(gap)).debug_selector(|| "cluster-more".into())),
    )
}

/// COMPONENTS A "Header member cluster" (102): avatar stack, pilot marks, count, search and more. A group chat's
/// (774) has no add: the picker joins a thread's own chat.
fn member_cluster(
    view: &Entity<ThreadView>,
    members: &data::Members,
    t: &Theme,
    add: bool,
) -> AnyElement {
    let v = view.clone();
    let who = member_faces(members, t);
    let slot = nova_kit::overlays::AnchorSlot::new();
    let (at, list) = (slot.clone(), members.clone());
    let lv = view.clone();
    let who = who
        .id("hdr-members")
        .debug_selector(|| "hdr-members".into())
        .relative()
        .h(u(28.))
        .px(u(6.))
        // One button, the kit's outline pill (Chats handoff #3): the stack reads as the control that opens the members.
        .rounded(u(14.))
        .border(nova_kit::units::hair(nova_kit::controls::OUTLINE_W))
        .border_color(t.border_card)
        .cursor_pointer()
        .hover(|d| d.bg(t.hover))
        .on_click(move |_, window, cx| {
            if let Some(rect) = at.rect(cx) {
                open_members(&lv, &list, add, rect, window, cx);
            }
        })
        .child(slot.probe())
        .when(
            MEMBERS_OPEN.with(|o| o.get())
                || PERSON_OPEN.with(|o| o.get())
                || ADD_OPEN.with(|o| o.get()),
            |d| {
                // 102p: the list opens under the cluster once it is drawn.
                let (v, list) = (view.clone(), members.clone());
                d.child(
                    gpui::canvas(
                        move |b, window, cx| {
                            if ADD_OPEN.with(|o| o.replace(false)) {
                                // 102ad: the add menu under the bar's share button, which sits one gap right of the faces.
                                let faces = nova_kit::overlays::to_layer(b, cx);
                                let rect = nova_kit::overlays::Rect::new(
                                    faces.x + faces.w + 8.,
                                    faces.y,
                                    28.,
                                    faces.h,
                                );
                                let v = v.clone();
                                window.defer(cx, move |w, cx| {
                                    open_add_at(
                                        "hdr-add-menu",
                                        rect,
                                        &v,
                                        Placement::new(Side::Bottom, Align::End).gap(6.),
                                        w,
                                        cx,
                                    )
                                });
                            }
                            if MEMBERS_OPEN.with(|o| o.replace(false)) {
                                let rect = nova_kit::overlays::to_layer(b, cx);
                                window.defer(cx, move |w, cx| {
                                    open_members(&v, &list, add, rect, w, cx);
                                });
                            }
                            if PERSON_OPEN.with(|o| o.replace(false)) {
                                let rect = nova_kit::overlays::to_layer(b, cx);
                                window.defer(cx, move |w, cx| {
                                    let bo = nova_data::peers::Member { id: "bo".into(), name: "Bo Lindqvist".into(), kind: "person".into(), role: "member".into(), mode: "auto".into(), mode_set: true, history: true, online: true, ..Default::default() };
                                    let entries = share::person_entries(0, &bo, true, false);
                                    drop(nova_kit::overlays::open_menu(share::PERSON_MENU, rect, Placement::new(Side::Bottom, Align::End).gap(6.), 240.0, entries, None, None, w, cx));
                                });
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
            },
        );
    div()
        .flex()
        .items_center()
        .child(who)
        .when(add, |d| {
            d.child(
                gpui::InteractiveElement::debug_selector(div().ml(u(8.)), || "hdr-add".into())
                    .child(add_button(
                        "hdr-add",
                        view,
                        Placement::new(Side::Bottom, Align::End).gap(6.),
                    )),
            )
        })
        // BRAND.md 16: the bar's right holds share and the pane toggle, nothing else. Search and the room's menu are
        // rows in Details, which this toggle (and the name pill) opens.
        .child(div().ml(u(if add { 4. } else { 8. })).child(pane_toggle(&v)))
        .into_any_element()
}

/// The Details toggle's glyph and the work panel's, never alike (two near-identical panel icons read as one). The
/// work panel's door is the + (the </> button is dropped, Code is in the + menu).
pub const DETAILS_GLYPH: &str = "info";
pub const WORK_PANEL_GLYPH: &str = "plus";
/// The header's icon buttons (a bit bigger, so they read as clickable): the kit's 28 round icon button
/// with its hover fill, its glyph at the chat box's 18 (the kit's default is 16; the kit has no larger icon button).
pub const HEADER_ICON: f32 = nova_kit::icons::BOX_ICON;

/// The header's Details toggle, the same on every chat surface.
pub fn pane_toggle(view: &Entity<ThreadView>) -> AnyElement {
    let v = view.clone();
    details_button(move |_, cx| v.update(cx, |v, cx| v.toggle_details(cx)))
}

/// The header's panel toggle: minimises the thread's side panel ([`side_list`]) to its column of icons or expands it
/// again, the choice kept for its kind; none where the thread has no side panel or nothing to list.
pub fn side_toggle(view: &Entity<ThreadView>, cx: &App) -> Option<AnyElement> {
    use nova_kit::overlays::KitTooltip;
    let v = view.read(cx);
    if !obs::has_side(v) || !side_list::has_rows(v) {
        return None;
    }
    let words = if obs::collapsed(v) { "Expand side panel" } else { "Minimise side panel" };
    let host = view.clone();
    let press = move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
        host.update(cx, |v, cx| {
            obs::toggle_collapsed(v);
            cx.notify();
        })
    };
    Some(
        gpui::InteractiveElement::debug_selector(div().id("hdr-side-tip"), || "hdr-side".into())
            .kit_tooltip(words)
            .child(Button::icon_only("hdr-side", side_list::GLYPH_PANEL).icon_size(HEADER_ICON).on_click(press))
            .into_any_element(),
    )
}

/// Details beside an open work panel (one side panel at a time): `shut` puts the panel away, and
/// Details opens in its place.
pub fn details_instead(view: &Entity<ThreadView>, shut: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    let v = view.clone();
    details_button(move |w, cx| {
        shut(w, cx);
        v.update(cx, |v, cx| {
            if !v.details_open {
                v.toggle_details(cx);
            }
        });
    })
}

pub(super) fn details_button(press: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    use nova_kit::overlays::KitTooltip;
    gpui::InteractiveElement::debug_selector(div().id("hdr-pane-tip"), || "hdr-pane".into())
        .kit_tooltip("Details")
        .child(Button::icon_only("hdr-pane", DETAILS_GLYPH).icon_size(HEADER_ICON).on_click(move |_, w, cx| press(w, cx)))
        .into_any_element()
}

/// Reason's "..." in a session's top bar (Reason 03): the thread's own menu, the one its sidebar row and
/// Details' More open; it names itself "Thread actions" (three buttons with distinct jobs).
pub fn more_button(view: &Entity<ThreadView>) -> AnyElement {
    use nova_kit::overlays::KitTooltip;
    let v = view.clone();
    div()
        .relative()
        .child(
            gpui::InteractiveElement::debug_selector(div().id("hdr-thread-more-tip"), || "hdr-thread-more".into())
                .kit_tooltip("Thread actions")
                .child(Button::icon_only("hdr-thread-more", "dots").icon_size(HEADER_ICON).on_click(move |e, w, cx| more::open(&v, e.position(), w, cx))),
        )
        .child(more::probe(view.entity_id()))
        .into_any_element()
}

/// The code pane's read of the thread's workspace, for its Details.
pub fn workspace(key: &str, facts: view::WorkspaceFacts, cx: &mut App) {
    let view = thread(key, cx);
    if view.read(cx).workspace != facts {
        view.update(cx, |v, cx| {
            v.workspace = facts;
            cx.notify();
        });
    }
}

/// A header cluster face's size, its ring of page around it, and how far each face overlaps the next (council 104r).
pub const CLUSTER_FACE: f32 = 22.0;
pub const CLUSTER_RING: f32 = 2.0;
/// 6 px, not the council's 8: at 8 the next ring cut 1.5 px off "PS" (the kit's initials share leaves 4.5 px each side).
pub const CLUSTER_OVERLAP: f32 = 6.0;

/// How many faces the header shows for `count` members and what follows them (a whole company can
/// be in a channel): every face up to 3, then 3 and "+N" (five faces read busy), past 20 only "N people".
pub fn cluster_shape(count: usize) -> (usize, Option<String>) {
    match count {
        0..=3 => (count, None),
        4..=20 => (3, Some(format!("+{}", count - 3))),
        n => (0, Some(format!("{n} people"))),
    }
}

/// Everyone in the thread, listed under the cluster, and every row does something (rule 8): a Pilot or a person opens
/// their direct thread, a plain agent (Codex, Claude Code) opens its model and effort (its header chip's selector),
/// and the signed-in person their own account settings.
fn open_members(
    view: &Entity<ThreadView>,
    members: &data::Members,
    add: bool,
    rect: nova_kit::overlays::Rect,
    window: &mut Window,
    cx: &mut App,
) -> Entity<nova_kit::overlays::Menu> {
    use nova_kit::overlays::{Lead, MenuEntry, MenuItem};
    let me: SharedString = nova_kit::platform::me().name.into();
    let placement = Placement::new(Side::Bottom, Align::End).gap(6.);
    // A shared thread's people are listed once, below, with what the owner can change for them.
    let shared = view.read(cx).real_thread().map(|t| (t, share::shared_people(t, cx))).filter(|(_, p)| !p.is_empty());
    let mut entries: Vec<MenuEntry> = members
        .everyone
        .iter()
        .filter(|(name, _)| !shared.as_ref().is_some_and(|(_, p)| p.iter().any(|m| m.name == *name)))
        .enumerate()
        .map(|(i, (name, lead))| {
            let mut item = MenuItem::new(format!("member-{i}"), lead.clone(), name.clone());
            if let Some((_, role)) = members.roles.iter().find(|(n, _)| n == name) {
                item = item.hint(role.clone());
            }
            let target = name.clone();
            let agent = members.agents.iter().find(|a| a.name == *name).cloned();
            MenuEntry::Item(match (agent, lead) {
                (Some(a), Lead::Icon(_)) => {
                    let v = view.clone();
                    item.on_select(move |window, cx| {
                        open_agent_model(&v, &a, rect, placement, window, cx)
                    })
                }
                _ if *name == me => item.on_select(|w, cx| {
                    crate::pages::surfaces::go(
                        nova_shell::Route::SettingsPage("account".into()),
                        w,
                        cx,
                    )
                }),
                _ => item.on_select(move |w, cx| {
                    crate::pages::surfaces::go(nova_shell::Route::Dm(target.clone()), w, cx)
                }),
            })
        })
        .collect();
    // A shared thread's people (docs/share-thread-plan.md S4): each opens what the owner can change for them.
    if let Some((thread, people)) = shared {
        {
            let owner = share::owns(thread, cx);
            let admin = !owner && nova_data::peers(cx).is_some_and(|p| nova_data::peers::member_rows(&p, &share::chat_id(thread)).iter().any(|m| m.me && m.role == "admin"));
            entries.push(MenuEntry::Divider);
            for (i, m) in people.into_iter().enumerate() {
                let lead = Lead::Avatar(crate::chat::add::initials(&m.name).into(), crate::people::fill(crate::people::member_key(&m)));
                let hint: SharedString = match m.role.as_str() {
                    "owner" => "Owner".into(),
                    "admin" => "Admin".into(),
                    _ => share::MODES.iter().find(|(md, ..)| share::mode_word(*md) == if m.mode.is_empty() { "ask" } else { m.mode.as_str() }).map_or("Ask", |x| x.1).into(),
                };
                let menu = share::person_entries(thread, &m, owner, admin);
                let mut item = MenuItem::new(format!("share-person-{i}"), lead, m.name.clone()).hint(hint);
                if !menu.is_empty() {
                    item = item.on_select(move |window, cx| {
                        let menu = share::person_entries(thread, &m, owner, admin);
                        window.defer(cx, move |window, cx| {
                            drop(nova_kit::overlays::open_menu(share::PERSON_MENU, rect, placement, 240.0, menu, None, None, window, cx));
                        });
                    });
                }
                entries.push(MenuEntry::Item(item));
            }
        }
    }
    // Who is here, then the way to bring someone in (adding a Pilot to a thread or a channel
    // is one press from the list of who is in it).
    if add {
        let v = view.clone();
        entries.push(MenuEntry::Divider);
        entries.push(MenuEntry::Item(
            MenuItem::new("member-add", Lead::Icon("plus"), ADD_SOMEONE).on_select(
                move |window, cx| {
                    let v = v.clone();
                    window.defer(cx, move |window, cx| {
                        open_add_at("hdr-add-menu", rect, &v, placement, window, cx)
                    });
                },
            ),
        ));
        // People come in on any thread (docs/share-thread-plan.md S1: this supersedes people coming in
        // through the workspace's roles for this menu). Only a thread on this computer: a peer chat has its own.
        if let Some(thread) = view.read(cx).real_thread() {
            entries.push(MenuEntry::Item(
                MenuItem::new("member-add-people", Lead::Icon("users"), share::ADD_PEOPLE).on_select(move |window, cx| {
                    window.defer(cx, move |window, cx| drop(share::open(thread, window, cx)));
                }),
            ));
        }
    }
    nova_kit::overlays::open_menu(
        "hdr-members-menu",
        rect,
        placement,
        240.0,
        entries,
        None,
        None,
        window,
        cx,
    )
}

/// The member list's last row, where the thread takes more members.
pub const ADD_SOMEONE: &str = "Add a Pilot or agent";

/// A plain agent's model and effort: the app's model selector on its chip's label ("Opus 5.5 High"; none picked yet:
/// the selector's default), a pick saved for this member.
fn open_agent_model(
    view: &Entity<ThreadView>,
    a: &data::AgentChip,
    rect: nova_kit::overlays::Rect,
    placement: Placement,
    window: &mut Window,
    cx: &mut App,
) {
    let (target, member) = (view.clone(), a.id.to_string());
    let on_pick: crate::pages::foundations::composer::OnPick =
        std::rc::Rc::new(move |name, _, effort, ids, _, cx| {
            target.update(cx, |v, cx| {
                v.set_agent_model(&member, &name, ids, effort, cx)
            })
        });
    crate::pages::foundations::composer::open_model_selector(
        rect, placement, &a.model, on_pick, None, window, cx,
    );
}

/// The logo on a plain agent's header chip (T49: a Codex logo showed beside a Claude model): the picked model's
/// provider, the agent's own only when the model names none, `None` when neither has a logo.
#[cfg(test)]
pub(crate) fn chip_icon(agent: &str, model: &str) -> Option<&'static str> {
    nova_kit::catalog::provider_of(model)
        .or_else(|| nova_kit::catalog::Provider::parse(agent))
        .map(|p| p.icon())
}

/// The member-list lead of a plain agent: its provider's logo, its monogram when it has none.
pub(crate) fn agent_lead(a: &data::AgentChip) -> nova_kit::overlays::Lead {
    nova_kit::catalog::Provider::parse(&a.agent)
        .map(|p| nova_kit::overlays::Lead::Icon(p.icon()))
        .unwrap_or_else(|| {
            nova_kit::overlays::Lead::Avatar(add::initials(&a.name).into(), fills::UNKNOWN)
        })
}


/// The Pilot whose DM thread key `name` opens (826): a kept route or a surface that reached the DM by its `t<id>` key
/// draws the DM on its own `dm:` view, so no `t<id>` view is ever made for it. A key that already has a view is a
/// thread, so the store is asked only while none does.
/// A thread drawn beside its pane is a coding thread (BRAND.md 9 and 10): its runs are one closed line until the
/// person opens them, commands in mono, and its composer names the model in plain text. A Pilot's DM reached by a
/// thread key stays a Pilot thread.
pub fn coding(
    key: &str,
    origin: Option<crate::pages::surfaces::origin::Origin>,
    beside: bool,
    cx: &mut App,
) {
    // A Pilot's thread stays a Pilot thread, but beside the code pane its own panes stand in its column, never lifted
    // into the bar over the pane's buttons (the page beside it had no close).
    if let Some(mate) = pilot_dm(key, cx) {
        let view = thread(&format!("dm:{mate}"), cx);
        if view.read(cx).beside != beside {
            view.update(cx, |v, cx| {
                v.beside = beside;
                cx.notify();
            });
        }
        return;
    }
    let view = thread(key, cx);
    // A side panel closes when any other side panel opens: a work panel opening on a
    // thread already drawn shuts its Details.
    let opening = beside && !view.read(cx).beside && view.read(cx).coding;
    if !view.read(cx).coding || view.read(cx).origin != origin || view.read(cx).beside != beside {
        view.update(cx, |v, cx| {
            if opening && v.details_open {
                v.close_side(side::Side::Details, cx);
            }
            v.coding = true;
            v.origin = origin;
            v.beside = beside;
            // A coding thread runs on a plan a plain channel does not: Details, open already, reads it again.
            if v.details_open {
                v.details_usage = v.plan_windows(cx);
            }
            // The model is in the chat box (T3 Code, Reason); the line under it says where the
            // thread runs.
            v.composer.update(cx, |c, cx| {
                c.set_model_words(true, cx);
                // A coding thread's column is wider (T3 Code's), the chat box with it.
                c.set_column(nova_kit::units::chat_column(true), cx);
            });
            cx.notify();
        });
    }
}

pub fn pilot_dm(name: &str, cx: &mut App) -> Option<String> {
    let id = crate::real::thread_id(name)?;
    if has_thread(name, cx) {
        return None;
    }
    dm_of(id, cx)
}

/// What `real::dm_pilot` said per thread, kept until the Pilots change (862: a redraw reads no store).
#[derive(Default)]
struct DmOf(HashMap<i64, Option<String>>);
impl Global for DmOf {}

fn dm_of(id: i64, cx: &mut App) -> Option<String> {
    if let Some(m) = cx.try_global::<DmOf>().and_then(|d| d.0.get(&id)) {
        return m.clone();
    }
    let m = crate::real::dm_pilot(&*nova_data::api(cx)?, id);
    cx.default_global::<DmOf>().0.insert(id, m.clone());
    m
}

/// What a route opens as on the person's data now (862): a current Pilot's DM reached by its thread key is that
/// DM's route, a DM whose Pilot is gone or on another computer is its thread's. `None` keeps the route.
pub fn canonical(route: &nova_shell::Route, cx: &mut App) -> Option<nova_shell::Route> {
    use nova_shell::Route;
    match route {
        Route::Channel(k) => dm_of(crate::real::thread_id(k)?, cx).map(|m| Route::Dm(m.into())),
        Route::Dm(m) => crate::real::gone_dm(&*nova_data::api(cx)?, m)
            .map(|id| Route::Channel(crate::real::thread_key(id).into())),
        _ => None,
    }
}

/// Whether `route` still opens a live page (Back and Forward step over one that does not, #1234 review): a stored
/// thread deleted or archived since is gone; every other route, and any route off the person's data, is live.
pub fn route_alive(route: &nova_shell::Route, cx: &App) -> bool {
    use nova_shell::Route;
    let key = match route {
        Route::Channel(k) | Route::Thread(k, _) => k,
        _ => return true,
    };
    let (Some(id), Some(api)) = (crate::real::thread_id(key), nova_data::api(cx)) else {
        return true;
    };
    let ui = api.ui_store();
    let Ok(store) = ui.lock() else {
        return true;
    };
    store.thread(id).ok().flatten().is_some_and(|t| !t.archived)
}

/// Thread `id` gained rows from outside its view (Send to): its drawn view goes, so the next open reads the store.
pub fn forget_thread(id: i64, cx: &mut App) {
    let views: Vec<(SharedString, Entity<ThreadView>)> = store(cx)
        .views
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let keys: Vec<SharedString> = views
        .into_iter()
        .filter(|(_, v)| v.read(cx).model.real.as_ref().and_then(|r| r.thread_id) == Some(id))
        .map(|(k, _)| k)
        .collect();
    for k in keys {
        forget(&k, cx);
    }
    let resting: Vec<(SharedString, Entity<ThreadView>)> =
        store(cx).resting.iter().filter_map(|(k, w)| Some((k.clone(), w.upgrade()?))).collect();
    let left: HashMap<SharedString, gpui::WeakEntity<ThreadView>> = resting
        .into_iter()
        .filter(|(_, v)| v.read(cx).model.real.as_ref().and_then(|r| r.thread_id) != Some(id))
        .map(|(k, v)| (k, v.downgrade()))
        .collect();
    store(cx).resting = left;
}

fn forget(key: &str, cx: &mut App) {
    let s = store(cx);
    s.views.remove(key);
    s.used.retain(|k| k.as_ref() != key);
    s.resting.remove(key);
}

/// The Pilots changed: forget what was read, and drop each view drawn for the old state (a DM whose Pilot is no
/// longer here, a thread view of a DM whose Pilot is back). Returns the dropped keys.
pub fn pilots_moved(cx: &mut App) -> Vec<String> {
    add::invalidate_pilot_marks();
    obs::moved();
    cx.set_global(DmOf::default());
    let Some(api) = nova_data::api(cx) else {
        return vec![];
    };
    store(cx).resting.clear();
    let keys: Vec<SharedString> = store(cx).views.keys().cloned().collect();
    let mut stale = vec![];
    for k in keys {
        let old = match k.strip_prefix("dm:") {
            Some(m) => crate::real::gone_dm(&api, m).is_some(),
            None => crate::real::thread_id(&k).is_some_and(|id| dm_of(id, cx).is_some()),
        };
        if old {
            forget(&k, cx);
            stale.push(k.to_string());
        }
    }
    stale
}

pub fn channel(name: &str, window: &mut Window, cx: &mut App) -> Page {
    if let Some(mate) = pilot_dm(name, cx) {
        return dm(&mate, window, cx);
    }
    let view = thread(name, cx);
    let t = cx.theme().clone();
    // A group chat reached on a channel key is still a Direct chat (394): its roster, never thread chrome.
    if view.read(cx).model.kind == data::Kind::Group {
        return direct_page(view, window, cx);
    }
    let members = view.read(cx).model.members.clone();
    // 836: an imported session is read-only and no channel: nobody is added to it, and its title has no "#".
    let imported = view
        .read(cx)
        .model
        .real
        .as_ref()
        .is_some_and(|r| r.imported);
    // A coding thread's panel toggle ends the row, after Details.
    let side = side_toggle(&view, cx);
    let right = members.map(|m| div().flex().items_center().child(member_cluster(&view, &m, &t, !imported)).children(side.map(|s| div().ml(u(4.)).child(s))).into_any_element());
    let title = view.read(cx).model.name.clone();
    if view.read(cx).model.real.is_some() {
        nova_shell::note_title(name, title.clone(), cx);
    }
    let rows = sessions::rows(&view.read(cx).model.items);
    // A channel's and a thread's title sits on the bar's left, discreet, as a coding
    // session's does; only a Pilot keeps the centred pill. A channel reads "#name" with no glyph (its "#" is its kind),
    // a chat its bubble (an imported session is no channel: 836), a coding thread its laptop.
    let room = view.read(cx).room_kind(cx);
    let channel = !imported && room == nova_shell::Kind::Channel;
    // A thread wears where it runs, as its sidebar row does (`crate::computers`), never a bubble.
    let place = || view.read(cx).real_thread().zip(nova_data::api(cx)).map_or("laptop", |(id, api)| crate::computers::of_thread(&api, id));
    let (lead, title) = match channel {
        true => (None, nova_kit::typeface::channel_name(&title).into()),
        false => (Some(if imported { "message-square" } else { place() }), title),
    };
    let dv = view.clone();
    let pill = dm::room_title(
        "channel-title",
        lead,
        title,
        None,
        Some(std::rc::Rc::new(move |_, cx| {
            dv.update(cx, |v, cx| v.toggle_details(cx))
        })),
        window,
        cx,
    );
    // J4: the count chip beside the pill (the most urgent state and the count); a click opens the tray.
    let pill = match rows.is_empty() || imported {
        true => pill,
        false => div()
            .flex()
            .items_center()
            .gap(u(8.))
            .child(pill)
            .child(sessions::count_chip(&rows, view.clone(), window, cx))
            .into_any_element(),
    };
    Page {
        title: over_panes(&view, HeaderTitle::Custom(dm::left_bar(pill, right)), window, cx),
        right: None,
        body: view.into_any_element(),
    }
}

/// Panes-plan slice 1: with panes open beside a room on its own page, the room's pill centres over the chat column
/// (the panes' heads take the rest of the top bar's row).
fn over_panes(view: &Entity<ThreadView>, title: HeaderTitle, window: &mut Window, cx: &mut App) -> HeaderTitle {
    let (sides, beside) = {
        let v = view.read(cx);
        (v.sides(), v.beside)
    };
    if sides.is_empty() || beside {
        return title;
    }
    let (_, widths) = side::widths(&sides, window, cx);
    let chat = side::page_w(window) - widths.iter().sum::<f32>();
    crate::pages::surfaces::over_chat(title, chat)
}

/// A direct thread's page: a Pilot's mark and name large and bold, a group chat's
/// title with its roster in the header slot (394), a person's plain name.
fn direct_page(view: Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Page {
    let (title, pilot, members, group) = {
        let v = view.read(cx);
        (
            v.model.name.clone(),
            v.model.pilot.clone(),
            v.model.members.clone(),
            v.model.kind == data::Kind::Group,
        )
    };
    // BRAND.md 10: a Pilot thread's top bar is its name in the centred pill and nothing else; the model and settings
    // live in Details, which the pill opens.
    let right = if group && pilot.is_some() {
        members
            .as_ref()
            .map(|m| member_cluster(&view, m, &cx.theme().clone(), false))
    } else {
        None
    };
    let (title, right) = match (pilot, group.then_some(members).flatten()) {
        (Some((m, state, _)), _) => (
            HeaderTitle::Custom(dm::header_title(&view, m, state, title, window, cx)),
            right,
        ),
        // DECISIONS 4 (people DMs and group chats are Instagram or X DMs): every group draws the one group bar, its
        // others' faces stacked before its name, the (i) at the right.
        (None, Some(m)) => {
            let dv = view.clone();
            let open: nova_kit::controls::Callback =
                std::rc::Rc::new(move |_, cx| dv.update(cx, |v, cx| v.toggle_details(cx)));
            let bar = peer::group_bar(&peer::group_faces(&m), title, Some(open), pane_toggle(&view), window, cx);
            (HeaderTitle::Custom(bar), None)
        }
        // BRAND.md 10: a person's DM wears their face in the same centred pill (Instagram and X DMs lead with it).
        (None, None) => match person_face(&view.read(cx).model) {
            Some((initials, fill)) => {
                let face = nova_kit::controls::avatar(initials, dm::PILL_LEAD, fill).into_any_element();
                (HeaderTitle::Custom(peer::person_bar(face, title, pane_toggle(&view), window, cx)), right)
            }
            None => (HeaderTitle::Plain(title), right),
        },
    };
    Page {
        title: over_panes(&view, title, window, cx),
        right,
        body: view.into_any_element(),
    }
}

/// The face of the person a DM is with: from their own messages in it.
fn person_face(model: &data::ThreadModel) -> Option<(SharedString, u32)> {
    model.items.iter().find_map(|i| match i {
        data::Item::Message { who: data::Who::Person { name, initials, fill }, .. } if *name == model.name => Some((initials.clone(), *fill)),
        _ => None,
    })
}

pub fn dm(name: &str, window: &mut Window, cx: &mut App) -> Page {
    direct_page(thread(&format!("dm:{name}"), cx), window, cx)
}

/// The member picker for a thread: the add menu (`add.rs`) at the trigger's anchor; a pick joins the thread.
fn open_add(
    id: &str,
    at: &nova_kit::overlays::AnchorSlot,
    view: &Entity<ThreadView>,
    placement: Placement,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(anchor) = at.rect(cx) else { return };
    open_add_at(id, anchor, view, placement, window, cx)
}

/// The add menu at `anchor`: who can join `view`'s thread, and New Pilot.
pub(super) fn open_add_at(
    id: &str,
    anchor: nova_kit::overlays::Rect,
    view: &Entity<ThreadView>,
    placement: Placement,
    window: &mut Window,
    cx: &mut App,
) {
    let have = view.read(cx).member_ids(cx);
    let target = view.clone();
    #[allow(clippy::type_complexity)] // one-off signature, an alias would not be reused
    let pick: std::rc::Rc<
        dyn Fn(nova_data::sequence_core::group::ChatMember, &mut Window, &mut App),
    > = std::rc::Rc::new(move |m, _, cx| {
        let lead = add::lead_of(&m, cx);
        target.update(cx, |v, cx| {
            v.add_member(add::Candidate { member: m, lead }, cx)
        });
    });
    add::open(id, anchor, placement, &have, pick, window, cx);
}

/// The "+" in a thread's header that adds a Pilot, an agent or a person.
fn add_button(id: &'static str, view: &Entity<ThreadView>, placement: Placement) -> AnyElement {
    let slot = nova_kit::overlays::AnchorSlot::new();
    let (at, v) = (slot.clone(), view.clone());
    div()
        .relative()
        .child(
            Button::icon_only(id, if id == "hdr-add" { "share" } else { "plus" }).on_click(
                move |_, window, cx| {
                    open_add(&format!("{id}-menu"), &at, &v, placement, window, cx)
                },
            ),
        )
        .child(slot.probe())
        .into_any_element()
}

/// A new thread starts with people: no model and no prompt chips, nothing on the header's right.
pub fn new_thread(window: &mut Window, cx: &mut App) -> Page {
    let view = thread("new", cx);
    // A section's plus in the sidebar asked for a kind: the page opens on it.
    if let Some(kind) = cx
        .try_global::<nova_shell::sidebar::NewWant>()
        .and_then(|w| w.0)
    {
        cx.set_global(nova_shell::sidebar::NewWant(None));
        let group = kind == "group";
        // A pop-up is cleaner: a channel's name is asked in its dialog
        // over New, opened once the page is up; New keeps what it was on.
        if kind == "channel" {
            let v = view.clone();
            window.defer(cx, move |w, cx| v.update(cx, |v, cx| v.ask_channel_name(w, cx)));
        }
        let kind = match kind {
            "channel" => view.read(cx).new_kind,
            "code" => add::NewKind::Code,
            _ => add::NewKind::Chat,
        };
        view.update(cx, |v, cx| {
            v.set_new_kind(kind, cx);
            // Picked on New itself the route does not change, so nothing else hands the box the keyboard (Pointcast 03).
            v.focus_again();
            v.new_group = group;
            // R10k: a group chat is a chat with its people: New opens with the picker of who joins it.
            if group {
                v.open_people = GROUP_PICKER_TRIES;
                cx.notify();
            }
        });
    }
    // LAYOUT.md call 4 (Reason 01): New's top bar is empty; the hero over the box names it.
    Page {
        title: HeaderTitle::Custom(div().debug_selector(|| "new-top-bar".into()).into_any_element()),
        right: None,
        body: view.into_any_element(),
    }
}

/// How many frames New waits for its Add chip before a group chat's picker gives up opening by itself.
const GROUP_PICKER_TRIES: u8 = 6;

/// A new thread's body, mid-page: the start block, with a channel's hint under its chat box.
/// What a send says when a new coding thread has no folder yet.
pub const NEED_FOLDER: &str = "Choose a folder for this thread first";

/// The one line the composer names when no agent program is on this computer (312): what the
/// strip shows and the toast a send then raises. `Connect a provider` opens Settings > Providers,
/// where a tile's install and sign-in live.
pub const NO_PROVIDER: &str = "No provider is connected here.";
/// The strip's button and the toast's action: the same noun as `NO_PROVIDER` (531).
pub const CONNECT_PROVIDER: &str = "Connect a provider";
/// Said on the bus when the person adds or removes a provider: open chats read again the model they start on, so the
/// box never keeps "Connect a provider" until a relaunch.
pub const PROVIDERS_CHANGED: &str = "accounts://changed";

/// Tells every open view that the person's providers changed ([`PROVIDERS_CHANGED`]).
pub fn providers_changed(cx: &mut gpui::App) {
    if let Some(bus) = nova_data::bus(cx) {
        bus.update(cx, |_, cx| cx.emit(nova_data::AppEvent { topic: PROVIDERS_CHANGED.into(), payload: nova_data::serde_json::Value::Null }));
    }
}

/// The notice's frame (685: the old strip looked square and buggy): a card of the chat's family, the card
/// language's corners on its one hairline.
const NOTICE_RADIUS: f32 = nova_kit::controls::card::RADIUS;
/// One inset on every side: the 28 px pills stand 8 from the top, the bottom and the right edge, so the notice is 44 tall.
const NOTICE_INSET: f32 = sp_4;
/// The leading glyph's box (a 16 px glyph centred in it) and the step between the glyph, the line and the actions.
const NOTICE_GLYPH: f32 = 20.;
const NOTICE_GAP: f32 = sp_4;
/// The glyph starts this far in: the tray's rows start their words on the same line.
const NOTICE_SIDE: f32 = nova_kit::units::sp_7;
/// A row of the notice: the kit's small pill (28 high), so the line and a wrapped row of actions stand on one rhythm.
const NOTICE_ROW: f32 = nova_kit::controls::PillSize::Small.height();

/// The notice's one action, at its right edge: a pill, as the onboarding provider step draws it.
fn connect_button() -> Button {
    Button::secondary_pill("composer-connect", CONNECT_PROVIDER).on_shelf()
}

/// The notice above the composer once the agent-program check has run and found nothing installed
/// (onboarding's Skip lands here, 312): what is missing, the demo (435), and the way on. `None`
/// while the check runs — a wrong warning is worse than a late one — and on samples, whose list a
/// stage sets. On the demo thread the notice is the line that says so, always. The line wraps
/// rather than run under the actions at the minimum window.
pub fn connect_strip(m: &ThreadModel, cx: &mut App) -> Option<AnyElement> {
    let is_demo = demo::is(m);
    if !strip_shown(m, cx) {
        return None;
    }
    let line = if is_demo { demo::NOTE } else { NO_PROVIDER };
    let mut actions = notice_actions();
    if !is_demo {
        let demo_go = Button::new("composer-demo", nova_kit::controls::ButtonKind::Text)
            .label("Try a demo")
            .pill()
            .on_shelf()
            .on_click(|_, w, cx| {
                crate::pages::settings::navigate(nova_shell::Route::Dm(demo::KEY.into()), w, cx);
            });
        actions = actions.child(
            div()
                .debug_selector(|| "no-provider-demo".into())
                .child(demo_go),
        );
    }
    let go = div()
        .debug_selector(|| "no-provider-connect".into())
        .child(connect_button().on_click(crate::pages::settings::go("providers")));
    let strip =
        notice("plug", line, "no-provider-line", actions.child(go), cx).debug_selector(|| {
            if is_demo {
                "composer-demo-strip".into()
            } else {
                "composer-no-provider".into()
            }
        });
    Some(strip.into_any_element())
}

/// What the chat box says when a turn fails over: the core's note ("Claude Code stopped. Continuing on Codex."), or
/// the same words from the two agents when it sent none.
pub(crate) fn failover_line(v: &serde_json::Value) -> SharedString {
    let s = |k: &str| {
        v.get(k)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let note = s("note");
    if !note.trim().is_empty() {
        return note.into();
    }
    let name = crate::pages::settings::real::agent_name;
    format!(
        "{} stopped. Continuing on {}.",
        name(&s("from")),
        name(&s("to"))
    )
    .into()
}

/// A notice in the chat box: the failover's line over the composer, as the other notices sit there, with
/// an X that puts it away. The end of the run takes it down too.
pub(crate) fn failover_strip(
    note: SharedString,
    view: gpui::Entity<ThreadView>,
    cx: &App,
) -> AnyElement {
    let x = Button::icon_only("failover-dismiss", "x")
        .icon_size(12.)
        .on_click(move |_, _, cx| {
            view.update(cx, |v, cx| {
                v.failover_note = None;
                cx.notify();
            })
        });
    let actions =
        notice_actions().child(div().debug_selector(|| "failover-dismiss".into()).child(x));
    notice("refresh", note, "failover-line", actions, cx)
        .debug_selector(|| "composer-failover".into())
        .into_any_element()
}

/// A send refused for length (T3 Code's prompt-length validation, MIT, T3 Tools Inc.): the line over the composer says
/// by how much; the draft stays in the box and the line goes once it fits.
pub(crate) fn too_long_strip(excess: usize, cx: &App) -> AnyElement {
    notice(
        "alert-circle",
        nova_kit::controls::composer::too_long_line(excess),
        "too-long-line",
        notice_actions(),
        cx,
    )
    .debug_selector(|| "composer-too-long".into())
    .into_any_element()
}

/// The access question on the chat box as the person starts typing (it asks for access when the
/// person starts typing, where it once asked mid-turn). Full access gives this chat's turns full access before
/// they run; Keep asking leaves them as they are. Either answer is kept for the thread.
pub(crate) fn access_strip(view: gpui::Entity<ThreadView>, cx: &App) -> AnyElement {
    let (keep_v, full_v) = (view.clone(), view);
    let keep = Button::new("access-keep", nova_kit::controls::ButtonKind::Text)
        .label("Keep asking")
        .pill()
        .on_shelf()
        .on_click(move |_, _, cx| keep_v.update(cx, |v, cx| v.answer_access(false, cx)));
    let full = Button::primary("access-full", crate::pages::settings::data::FULL_ACCESS_WORD)
        .pill()
        .on_click(move |_, _, cx| full_v.update(cx, |v, cx| v.answer_access(true, cx)));
    let actions = notice_actions()
        .child(div().debug_selector(|| "access-keep".into()).child(keep))
        .child(div().debug_selector(|| "access-full".into()).child(full));
    notice("zap", ACCESS_LINE, "access-line", actions, cx)
        .debug_selector(|| "access-strip".into())
        .into_any_element()
}

/// The access question's line.
pub(crate) const ACCESS_LINE: &str = "Give full access for this chat, so it never stops to ask?";

/// Whether the thread draws the notice above its composer: always on the demo, else once the check found no agent.
pub(crate) fn strip_shown(m: &ThreadModel, cx: &mut App) -> bool {
    demo::is(m) || !crate::pages::settings::clis::any_ready(cx).unwrap_or(true)
}

/// The notice's height on one row, its gap under it included: the thread's rows end above it (a direct thread is
/// anchored to the bottom, BRAND.md 10, so its newest line would sit under the notice).
pub(crate) const STRIP_H: f32 = NOTICE_ROW + 2.0 * NOTICE_INSET;

/// The notice's right side: its actions, on the content edge.
pub(crate) fn notice_actions() -> gpui::Div {
    div()
        .flex_grow_1()
        .flex_shrink_0()
        .flex()
        .justify_end()
        .items_center()
        .gap(u(NOTICE_GAP))
}

/// The notice row above the composer (685): a glyph and one line on the left, `actions` on the right edge, drawn as
/// a shelf the chat box sits on.
pub(crate) fn notice(
    glyph: &'static str,
    line: impl Into<SharedString>,
    line_id: &'static str,
    actions: gpui::Div,
    cx: &App,
) -> gpui::Div {
    let t = cx.theme();
    // The glyph and the line keep their width; when the actions do not fit beside them (the minimum window) the actions
    // wrap to a second row, still on the right edge, rather than run over the line. A line wider than the row itself
    // (836: three agents and their session counts at the minimum window) wraps inside the card, every word kept.
    let said = label(line.into(), Role::BODY, t.text1)
        .flex_shrink(1.)
        .min_w_0()
        .whitespace_normal()
        .line_height(u(STATUS_PITCH));
    let lead = div()
        .flex_grow_1()
        .flex_shrink(1.)
        .min_w_0()
        .flex()
        .items_center()
        .gap(u(NOTICE_GAP))
        .min_h(u(NOTICE_ROW))
        .child(
            nova_kit::centered(NOTICE_GLYPH, NOTICE_GLYPH)
                .flex_none()
                .debug_selector(move || format!("notice-glyph-{glyph}"))
                .child(icon(glyph, 16., t.text2)),
        )
        .child(said.debug_selector(move || line_id.into()));
    // A notice looks the same way the goal and the queued prompts look, coming out of
    // the page. It is the tray's shelf: the tray's fill and top corners, no outline, and the chat box covers its
    // bottom by the tray's overlap so the two read as one piece. It was a card of its own with a hairline and a gap.
    // Spanning the box's full width, the shelf's square foot showed around the pill's round
    // ends as a second outline. It stands in from each side as the Ask tray does, past the box's corners.
    // Transparency showed at first: the box is translucent, so a
    // foot tucked under it showed through. The shelf ends on the box's top edge.
    div()
        .mx(u(items::TRAY_INSET))
        .pt(u(NOTICE_INSET))
        .pb(u(NOTICE_INSET))
        .pl(u(NOTICE_SIDE))
        .pr(u(NOTICE_INSET))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(u(NOTICE_GAP))
        .rounded_t(u(NOTICE_RADIUS))
        .bg(t.fill_tray)
        .relative()
        .child(lead)
        .child(actions)
        .child(shelf_edge(NOTICE_RADIUS, false, t))
}

/// A shelf's edge over its top and sides, the box's hairline in dark where the shelf is the box's ground fill (the gray
/// chat box a couple of shades darker), none in light; drawn over the shelf so it moves nothing. `round` closes
/// it all the way round for a shelf standing on its own (a tray over a docked card).
pub(crate) fn shelf_edge(radius: f32, round: bool, t: &nova_kit::Theme) -> gpui::Div {
    let hair = nova_kit::units::hair(1.);
    div()
        .debug_selector(|| "shelf-edge".into())
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .rounded_t(u(radius))
        .border_t(hair)
        .border_l(hair)
        .border_r(hair)
        .when(round, |d| d.rounded_b(u(radius)).border_b(hair))
        .border_color(t.border_shelf)
}

/// What the import row last read (770): what Import finds on this computer and whether the person has sent a message
/// anywhere. Both are on disk, so they are read as a page opens, not on every frame.
struct OfferSeen(Option<(Vec<&'static str>, bool)>);

impl gpui::Global for OfferSeen {}

/// A page opened (770): the import row reads the home and the store again, and a result it showed has been seen.
pub fn page_opened(cx: &mut App) {
    cx.set_global(OfferSeen(None));
    crate::pages::settings::state::import_seen(cx);
}

fn offer_seen(cx: &mut App) -> (Vec<&'static str>, bool) {
    if let Some(OfferSeen(Some(seen))) = cx.try_global::<OfferSeen>() {
        return seen.clone();
    }
    let found = crate::pages::settings::importable(cx);
    let spoke = !found.is_empty()
        && match nova_data::api(cx) {
            Some(api) => person_spoke(&api),
            None => !matches!(
                STAGED.with(|s| s.get()),
                Some(
                    Moment::ImportOffer
                        | Moment::ImportDone
                        | Moment::ImportRunning
                        | Moment::ImportResult
                        | Moment::ImportFailed
                )
            ),
        };
    cx.set_global(OfferSeen(Some((found.clone(), spoke))));
    (found, spoke)
}

/// Whether the person has written anywhere on this computer (770): a line of theirs in any thread, the DMs included —
/// only lines they authored count, so a Pilot's delegation or a teammate's synced line does not hide the offer (853).
/// A store that cannot be read counts as written: no offer rather than a wrong one, said on stderr.
fn person_spoke(api: &nova_data::Api) -> bool {
    let s = api.store.lock().unwrap_or_else(|p| p.into_inner());
    s.person_spoke().unwrap_or_else(|e| {
        eprintln!("ERROR the import offer could not read the threads: {e}");
        true
    })
}

/// The import row's line pitch: a long error wraps to a second line that reads as body text, not crowded (14 px text).
const STATUS_PITCH: f32 = 20.;

/// First run's offer to bring the person's setup in (770): on the New thread, while Import finds an agent's own files on
/// this computer and the person has sent nothing anywhere, what it found and Import everything (Settings > Import's one
/// click). Once clicked the row stays: the import's line in the button's place while it runs, then what came in (gone
/// on the next page that opens: a timer would move the composer under the person's hands), or the error and Try again.
/// Never again once an import worked (stored); nothing while nothing is found.
pub fn import_strip(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    use crate::pages::settings::state::{self, ImportRun};
    // Once an import worked and the row is idle nothing is read at all (836: not on every New thread open).
    if state::ui(cx).import_done && state::ui(cx).import_run == ImportRun::Idle {
        return None;
    }
    let (found, spoke) = offer_seen(cx);
    let ui = state::ui(cx);
    let (run, line) = (ui.import_run, ui.import_line.clone().unwrap_or_default());
    if found.is_empty() || (run == ImportRun::Idle && (spoke || ui.import_done)) {
        return None;
    }
    let t = cx.theme().clone();
    let status = |c| {
        nova_kit::typeface::styled(Role::BODY, c)
            .flex_shrink(1.)
            .min_w_0()
            .whitespace_normal()
            .line_height(u(STATUS_PITCH))
            .debug_selector(|| "import-offer-status".into())
            .child(line.clone())
    };
    let actions = notice_actions();
    let actions = match run {
        ImportRun::Idle => {
            let all = Button::secondary_pill("import-offer-all", "Import everything")
                .on_shelf()
                .on_click(crate::pages::settings::import_all);
            actions.child(
                div()
                    .debug_selector(|| "import-offer-all".into())
                    .child(all),
            )
        }
        // Progress shows while importing: the working mark beside the line while it runs.
        ImportRun::Running => actions.child(
            div()
                .flex()
                .items_center()
                .gap(u(nova_kit::units::sp_2))
                .min_w_0()
                .flex_shrink(1.)
                .child(div().flex_none().debug_selector(|| "import-offer-busy".into()).child(nova_kit::controls::spinner(14., t.text2, window, cx)))
                .child(status(t.text2)),
        ),
        ImportRun::Done => actions.child(status(t.text2)),
        // The error in words may be long: it wraps beside Try again rather than run past the row.
        ImportRun::Failed => {
            let again = Button::secondary_pill("import-offer-retry", "Try again")
                .on_shelf()
                .on_click(crate::pages::settings::import_all);
            actions
                .flex_shrink(1.)
                .min_w_0()
                .child(status(t.text1))
                .child(
                    div()
                        .flex_none()
                        .debug_selector(|| "import-offer-retry".into())
                        .child(again),
                )
        }
    };
    Some(
        notice(
            "download",
            format!("Found {}", found.join(", ")),
            "import-offer-line",
            actions,
            cx,
        )
        .debug_selector(|| "import-offer".into())
        .into_any_element(),
    )
}

pub fn new_thread_body(
    v: &ThreadView,
    view: Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _t = cx.theme().clone();
    // People can interpret things, and the interface keeps friction minimal: nothing under New's box says what a
    // kind is for.
    let block = start_block(v, view, ("new-start", "new-composer"), None, window, cx);
    div()
        .size_full()
        .px(u(nova_kit::units::sp_12))
        .flex()
        .items_center()
        .justify_center()
        .child(block)
        .into_any_element()
}

/// The line under a start page's chat box is this tall with or without a folder on it, so choosing Channel moves nothing.
pub const START_LINE_H: f32 = 28.0;
/// A chosen folder's tile on that line, where the 14 folder glyph stood (plan section 14).
pub const FOLDER_TILE: f32 = 16.0;

thread_local! {
    /// Scene 101c: open the channel's name dialog as New first draws.
    static ASK_CHANNEL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The start block, the one Home and New both draw (they should be at least the same): the
/// chosen kind's question, a group chat's people (nothing else over the box), the chat box, a thread's line under it
/// (project, computer, worktree, branch), then what the page adds (`below`). A thread with a
/// folder is a coding thread; without one it is a chat. `sel` names the column and the chat box for the page's tests.
pub fn start_block(
    v: &ThreadView,
    view: Entity<ThreadView>,
    sel: (&'static str, &'static str),
    below: Option<AnyElement>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if ASK_CHANNEL.with(|a| a.replace(false)) {
        let v = view.clone();
        window.defer(cx, move |w, cx| v.update(cx, |v, cx| v.ask_channel_name(w, cx)));
    }
    remote_folders::open_staged(&view, window, cx);
    use nova_kit::units::sp_6;
    let t = cx.theme().clone();
    let mut who = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(u(sp_3));
    for (i, c) in v.pending.iter().enumerate() {
        let target = view.clone();
        who = who.child(
            div()
                .h(u(30.))
                .pl(u(sp_4))
                .pr(u(sp_3))
                .flex()
                .items_center()
                .gap(u(sp_4))
                .rounded_full()
                .border(nova_kit::units::hair(0.5))
                .border_color(t.border_control)
                .child(nova_kit::overlays::menu::lead(&c.lead, 16., t.text2, &t))
                .child(label(c.member.name.clone(), Role::SECONDARY, t.text1))
                .child(
                    div()
                        .id(gpui::ElementId::Name(format!("pending-x-{i}").into()))
                        .size(u(20.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|d| d.bg(t.hover))
                        .on_click(move |_, _, cx| {
                            target.update(cx, |v, cx| v.remove_pending(i, cx))
                        })
                        .child(icon("x", 10., t.text3)),
                ),
        );
    }
    let slot = v.new_add_slot.clone();
    let (at, target) = (slot.clone(), view.clone());
    who = who.child(
        div()
            .debug_selector(|| "new-add".into())
            .relative()
            .child(
                chip("new-add", "Add")
                    .icon("plus")
                    .on_click(move |_, window, cx| {
                        open_add(
                            "new-add-menu",
                            &at,
                            &target,
                            Placement::new(Side::Bottom, Align::Start).gap(6.),
                            window,
                            cx,
                        )
                    }),
            )
            .child(slot.probe()),
    );
    // Nothing over a thread's chat box (as T3 Code): what it becomes is chosen from New, and a thread invites people
    // from its header once it exists. Only a group chat starts with its people there.
    let channel = v.new_kind == add::NewKind::Channel;
    // Picking a folder moved the box sideways, wider. The New page keeps the
    // reading column whatever it becomes; the coding thread takes its own column once it exists.
    // Reason 01: New's box is Reason's small one, START_W wide, its words over a row of controls.
    let column = START_W;
    if v.composer.read(cx).column != column {
        v.composer.update(cx, |c, cx| c.set_column(column, cx));
    }
    v.composer.update(cx, |c, cx| c.set_tall(true, cx));
    // New's place picks (Fable decision, Nov 23): computer, folder, workspace and branch, one row over the box
    // (nothing under any box). A channel has none; the row keeps its height so choosing Channel moves nothing.
    let line = (!channel).then(|| {
        let press = |f: fn(nova_kit::overlays::Rect, &Entity<ThreadView>, &mut Window, &mut App)| -> Option<strip::Press> {
            let target = view.clone();
            Some(std::rc::Rc::new(move |r, w, cx| f(r, &target, w, cx)))
        };
        let facts = strip::Facts {
            away: v.new_computer.as_ref().map(|c| c.1.clone()),
            cloud: false,
            folder: v.new_folder.as_ref().map(|(name, path)| (name.clone().into(), path.clone().into(), v.new_tile.clone())),
            workspace: v.new_repo.then_some(if v.new_worktree { strip::NEW_WORKTREE } else { strip::LOCAL }),
            branch: v.new_base.clone().filter(|_| v.new_worktree).or_else(|| v.new_branches.first().cloned()).map(Into::into),
        };
        // The branch can change only on a New worktree with more than one branch to start from.
        let pick_base = v.new_worktree && v.new_branches.len() > 1;
        let presses = strip::Presses {
            locked: None,
            // There are no cloud options, only the person's computers, so what matters is the project: the computer
            // is a pick only when the person has another one to run on; the project is the pick.
            computer: if v.new_computer.is_some() || v.run_choices(cx).len() > 1 { press(add::open_computers) } else { None },
            folder: press(add::open_folders),
            workspace: press(add::open_workspaces),
            branch: if pick_base { press(add::open_bases) } else { None },
        };
        (facts, presses)
    });
    // Only a group chat starts with its people over the chat box.
    let people = (v.new_group || !v.pending.is_empty()).then(|| div().w_full().mt(u(sp_12)).flex().items_center().child(who));
    div()
        .debug_selector(move || sel.0.into())
        .relative()
        .child(items::probe(&v.anchors, items::DOCK))
        .flex_none()
        .w_full()
        .max_w(u(column))
        .flex()
        .flex_col()
        .items_center()
        .child(start_hero(v, view.clone(), window, cx))
        .children(people)
        .child(
            div()
                .debug_selector(move || sel.1.into())
                .mt(u(if v.new_group || !v.pending.is_empty() { sp_3 } else { HERO_GAP }))
                .w_full()
                .flex()
                .flex_col()
                .children(connect_strip(&v.model, cx).or_else(|| import_strip(window, cx)))
                // A channel's name is asked in its dialog, so the box always stands here.
                .child(div().w_full().relative().child(v.composer.clone()))
                // Where the box stood, for the glide to the foot once the first send makes this the thread.
                .relative()
                .child(items::probe(&v.anchors, (254, 0))),
        )
        // The computer and project picks sit under the chat box, on the box's own inset.
        // A channel has no place to pick; the row keeps its height so the box stays where it stood.
        .child(match line {
            Some((facts, presses)) => div()
                .debug_selector(|| "start-line".into())
                .w_full()
                .mt(u(sp_3))
                .px(u(sp_3))
                .h(u(strip::H))
                .relative()
                .flex()
                .items_center()
                .child(strip::coding("new-strip", facts, presses, window, cx))
                .when(COMPUTERS_OPEN.with(|o| o.get()), |d| {
                    let v = view.clone();
                    d.child(
                        gpui::canvas(
                            move |b, window, cx| {
                                if COMPUTERS_OPEN.with(|o| o.replace(false)) {
                                    // 101rc: the list under the line's first item, the computer, on the line's inset.
                                    let line = nova_kit::overlays::to_layer(b, cx);
                                    let rect = nova_kit::overlays::Rect::new(line.x + sp_3, line.y, line.h, line.h);
                                    let v = v.clone();
                                    window.defer(cx, move |w, cx| add::open_computers(rect, &v, w, cx));
                                }
                            },
                            |_, _, _, _| (),
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                }),
            None => div(),
        })
        // Why the last send made no thread (an unlinked computer, say), under the line where the choice was made.
        .children(v.new_error.clone().map(|e| {
            label(e, Role::SECONDARY, t.bad_text)
                .debug_selector(|| "new-error".into())
                .w_full()
                .mt(u(sp_3))
                .px(u(sp_4))
                .whitespace_normal()
        }))
        .children(below.map(|b| div().w_full().mt(u(sp_6)).child(b)))
        // A channel has no place line under its box: its room stays, so the box does not move.
        .children(channel.then(|| div().flex_none().h(u(sp_3 + strip::H))))
        .into_any_element()
}

/// New > Chat channel's name field (it asks for a channel name, as Discord or Slack do):
/// what it asks, and the button that makes the channel.
pub const CHANNEL_NAME_HINT: &str = "Name the channel";
pub const CREATE_CHANNEL: &str = "Create";

/// New's box width: the reading column every thread's box has (the bigger, longer box
/// read right; it was Reason's 668, NOTES.md 01-new-light).
pub const START_W: f32 = nova_kit::units::CONTENT_COLUMN;
/// Reason's hero name over the box (its 20 / 420), on our type table's largest product size: 17 / 420, the page
/// title's (BRAND 5 allows 12 to 17); its mark 20 before it, 16 over the box.
pub const HERO: Role = Role::PAGE_TITLE;
/// The hero row's height: one menu row, so the place picks on its right sit level with a Pilot's name.
pub const HERO_ROW_H: f32 = nova_kit::controls::menu::ROW_H;
pub const HERO_MARK: f32 = 20.0;
/// What New starts, in our words.
pub const START_KINDS: [&str; 2] = ["Coding thread", "Chat channel"];
pub const HERO_GAP: f32 = 16.0;

/// Reason's hero row over New's box (Reason 01), in our words and mapped to our actual
/// product: who answers on the left, the Pilot picked with its own mark and name, else nothing (no runner or provider
/// names the screen; the box's model picker chooses the model); a channel names itself. On the right, where the
/// work happens: our folder, workspace and branch picks (Reason's place switch is its own product's; a thread is a
/// coding thread and a chat is a channel, so there is no mode to pick).
fn start_hero(v: &ThreadView, view: Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let who: Option<(AnyElement, SharedString)> = match (v.pending.first(), v.new_kind) {
        (_, add::NewKind::Channel) => Some((icon(v.new_kind.icon(), HERO_MARK, t.text1).into_any_element(), v.new_kind.title().into())),
        (Some(c), _) => Some((nova_kit::overlays::menu::lead(&c.lead, HERO_MARK, t.text2, &t).into_any_element(), c.member.name.clone().into())),
        (None, _) => None,
    };
    // A selector like Reason's Cloud | Your computer that picks what
    // starts: a coding thread (in a project) or a chat channel, each with its kind's icon. Not the old Chat | Code mode
    // with a provider title.
    let at = usize::from(v.new_kind == add::NewKind::Channel);
    // Square controls are not in the brand: the kit's round pill tabs, no
    // squared track and thumb.
    let kinds = nova_kit::controls::Segmented::view("start-kind", START_KINDS, at)
        .icons(&[add::NewKind::Code.icon(), add::NewKind::Channel.icon()])
        .on_change(move |i, window, cx| {
            // A pop-up is cleaner: Chat channel asks the name in a dialog.
            view.update(cx, |v, cx| if i == 1 { v.ask_channel_name(window, cx) } else { v.set_new_kind(add::NewKind::Code, cx) });
        });
    let picks = Some(div().debug_selector(|| "start-kind".into()).flex_none().child(kinds));
    let _ = window;
    let mut question = div().debug_selector(|| "start-question".into()).flex_none().flex().items_center().gap(u(10.));
    if let Some((lead, name)) = who {
        question = question.child(lead).child(label(name, HERO, t.text1));
    }
    // Coordinator, Nov 30 (b5 at 600 high): the model picker that stands over this row, where no side of the dock has
    // its room, leaves nothing peeking past its edge; the row fades out while it is open.
    let hushed = v.picker_over == Some(nova_kit::overlays::Side::Top) && nova_kit::overlays::shows(crate::pages::foundations::composer::SELECTOR_ID, cx);
    div()
        .debug_selector(|| "start-hero".into())
        .when(hushed, |d| d.opacity(0.).child(div().absolute().size_0().debug_selector(|| "start-hero:hushed".into())))
        .w_full()
        .min_h(u(HERO_ROW_H))
        .flex()
        // At 720 and Large the name and the switch do not fit side by side; the switch goes under it.
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(u(nova_kit::units::sp_6))
        .child(question.relative().child(items::probe(&v.anchors, (253, 0))))
        .children(picks)
        .into_any_element()
}

pub fn search_page(query: &str, window: &mut Window, cx: &mut App) -> Page {
    let state = search_state(query, cx);
    let t = cx.theme().clone();
    let _ = window;
    let _ = t;
    Page {
        title: HeaderTitle::Plain("Search".into()),
        right: None,
        body: state.into_any_element(),
    }
}

/// The four prompts an empty direct thread with a Pilot offers (Grok Bot's bot view, the picked references).
pub const DM_PROMPTS: [&str; 4] = [
    "What can you help me with?",
    "Every weekday at 9, give me a plan for the day",
    "Summarise what changed in my channels today",
    "Draft a one-page brief from my notes",
];

/// An empty direct thread with a Pilot: its face, "Message <name>" and four prompt pills; a pill sends its prompt. No
/// line explains the thread (DECISIONS, Minimal text: "People aren't stupid. They can interpret things").
#[allow(clippy::too_many_arguments)]
fn dm_hero(
    model: &ThreadModel,
    m: Mark,
    state: MarkState,
    composer: Option<Entity<nova_kit::controls::Composer>>,
    owner: Option<gpui::EntityId>,
    clear: f32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    // The demo thread says what it is, and a prompt pill still sends (435).
    let is_demo = demo::is(model);
    // Only the demo says what it is: its replies are simulated, which changes what the person expects.
    let (title, sub): (SharedString, Option<SharedString>) = if is_demo {
        ("Demo thread".into(), Some(demo::SUB.into()))
    } else {
        (format!("Message {}", model.name).into(), None)
    };
    let mut pills = div()
        .mt(u(sp_14))
        // The composer's column, so the prompts share its edges.
        .max_w(u(CHAT_COLUMN))
        .flex()
        .flex_wrap()
        .justify_center()
        .gap(u(10.));
    for (i, p) in DM_PROMPTS.iter().enumerate() {
        let target = composer.clone();
        pills = pills.child(
            div()
                .id(gpui::ElementId::NamedInteger("dm-prompt".into(), i as u64))
                .h(u(36.))
                .px(u(16.))
                .flex()
                .items_center()
                .rounded_full()
                .border(nova_kit::units::hair(0.5))
                .border_color(t.border_control)
                .cursor_pointer()
                .hover(|d| d.bg(t.hover))
                .on_click(move |_, _, cx| {
                    if let Some(c) = &target {
                        c.update(cx, |c, cx| {
                            c.set_text(p, cx);
                            c.send(cx);
                        });
                    }
                })
                .child(label(*p, Role::SECONDARY, t.text1)),
        );
    }
    // What the Pilot does (Grok Bot's feature cards), under the prompts; the demo and the first Pilot's first DM
    // have done nothing yet. A card draws only with data, so on the person's data none does until its Api lands.
    let cards = (!is_demo && model.name.as_ref() != crate::fixtures::FIRST_PILOT.0)
        .then(|| {
            let slug = model
                .real
                .as_ref()
                .and_then(|r| r.teammate.clone())
                .unwrap_or_else(|| model.name.to_string());
            let data = bot_cards::cards(&slug, cx);
            let redraw: bot_cards::Redraw =
                std::rc::Rc::new(move |w: &mut Window, cx: &mut App| {
                    if let Some(id) = owner {
                        cx.notify(id);
                    }
                    w.refresh();
                });
            bot_cards::grid(&slug, &model.name, &data, redraw, cx)
        })
        .flatten();
    let hero = div()
        .debug_selector(|| "dm-hero".into())
        .flex()
        .flex_col()
        .items_center()
        .child(items::hero_mark(m, state, window, cx))
        .child(
            label(title, Role::PAGE_HEAD, t.text1)
                .mt(u(20.))
                .debug_selector(|| "dm-hero-title".into()),
        )
        .children(sub.map(|sub| {
            // With a Page open beside the chat the line wraps, centred, never cut.
            label(sub, Role::SECONDARY, t.text3)
                .mt(u(10.))
                .max_w(u(CHAT_COLUMN))
                .whitespace_normal()
                .text_center()
                .debug_selector(|| "dm-hero-sub".into())
        }))
        .child(pills);
    let Some(cards) = cards else {
        // Centred in the room above the composer (its real height, `clear`), not lifted by a fixed amount.
        return div()
            .absolute()
            .left_0()
            .right_0()
            .top_0()
            .bottom(u(clear))
            .debug_selector(|| "dm-hero-room".into())
            .px(u(24.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(hero)
            .into_any_element();
    };
    // With the cards the home scrolls when the window is short, centred while it fits.
    div()
        .id("dm-home")
        .debug_selector(|| "dm-home".into())
        .absolute()
        .left_0()
        .right_0()
        .top_0()
        // Above the composer, so the last card scrolls clear of it.
        .bottom(u(clear))
        .overflow_y_scroll()
        .child(
            div()
                .min_h_full()
                .px(u(HOME_X))
                .py(u(HOME_Y))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(hero)
                .child(
                    div()
                        .w_full()
                        .max_w(u(CHAT_COLUMN))
                        .mt(u(HOME_CARDS_GAP))
                        .child(cards),
                ),
        )
        // Where the home's scrolled content ends, so a measure cuts what scrolls under its foot (as `sidebar-scroll-end`).
        .child(div().absolute().debug_selector(|| "dm-home-end".into()))
        .into_any_element()
}

/// A Pilot's home: its side inset.
const HOME_X: f32 = sp_12;
/// A Pilot's home with its cards: the inset above and below while it scrolls.
const HOME_Y: f32 = sp_12;
/// The prompts to the cards.
const HOME_CARDS_GAP: f32 = sp_12;

/// What an empty thread shows: a Pilot's hero for a DM with one, the person's face and name for a DM with a person,
/// the channel name for a channel.
pub fn empty_state(
    model: &ThreadModel,
    composer: Option<Entity<nova_kit::controls::Composer>>,
    owner: Option<gpui::EntityId>,
    clear: f32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    match model.kind {
        // A new thread draws its own body (`new_thread_body`).
        Kind::NewThread => div().into_any_element(),
        Kind::Dm if model.pilot.is_some() => {
            let (m, state, _) =
                model
                    .pilot
                    .clone()
                    .unwrap_or((Mark::Lead, MarkState::Idle, "".into()));
            dm_hero(model, m, state, composer, owner, clear, window, cx)
        }
        Kind::Dm | Kind::Group => {
            let (m, state, _) =
                model
                    .pilot
                    .clone()
                    .unwrap_or((Mark::Lead, MarkState::Idle, "".into()));
            let face: AnyElement = if model.pilot.is_some() {
                items::hero_mark(m, state, window, cx)
            } else {
                let initials: String = model
                    .name
                    .split_whitespace()
                    .filter_map(|w| w.chars().next())
                    .collect();
                avatar(initials, 48., crate::people::fill(&model.name)).into_any_element()
            };
            div()
                .absolute()
                .left_0()
                .right_0()
                .top_0()
                .bottom(u(clear))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(face)
                .child(label(model.name.clone(), Role::PAGE_HEAD, t.text1).mt(u(20.)))
                .into_any_element()
        }
        // A reply thread's panel shows its parent on top ("# Thread" stood under it).
        Kind::Channel if model.key.starts_with(thread_panel::KEY) => div().into_any_element(),
        Kind::Channel => div()
            .absolute()
            .left_0()
            .right_0()
            .top_0()
            .bottom(u(clear))
            .flex()
            .items_center()
            .justify_center()
            .px(u(16.))
            .flex_col()
            // A small, bare empty channel was hard to start talking in: the channel's
            // mark (Details' head), its name, and one line on how to start. The name stays one line, cut with an
            // ellipsis at the column's width (T27: the wrapped giant title read as "a lot of fluff").
            .child(
                div()
                    .debug_selector(|| "channel-empty-mark".into())
                    .size(u(details::MARK))
                    .mb(u(sp_4))
                    .rounded_full()
                    .bg(t.fill)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("hashtag", 20., t.text1)),
            )
            .child(
                div()
                    .debug_selector(|| "thread-empty-title".into())
                    .w_full()
                    .max_w(u(CHAT_COLUMN))
                    .child(
                        nova_kit::typeface::clip_line(
                            label(nova_kit::typeface::channel_name(&model.name), Role::SECTION, t.text1),
                            0.,
                        )
                        .w_full()
                        .justify_center(),
                    ),
            )
            .child(
                label(CHANNEL_START, Role::SECONDARY, t.text3)
                    .debug_selector(|| "channel-empty-hint".into())
                    .mt(u(sp_2))
                    .text_center(),
            )
            .into_any_element(),
    }
}

/// An empty channel's one line: how to start.
pub const CHANNEL_START: &str = "Say hello, or type @ to call a Pilot in.";

/// 102tt's thread, replayed from stored events the way the store's rows read back.
fn turns_102tt() -> Vec<data::Item> {
    let mut b = real::Builder::new(false, Mark::Shipper);
    let mut items = vec![];
    let ev = |b: &mut real::Builder, items: &mut Vec<data::Item>, v: serde_json::Value, at: i64| b.event(items, &v, at);
    b.person(&mut items, "hi", 0);
    ev(&mut b, &mut items, serde_json::json!({"type":"text","delta":"Not logged in \u{00b7} Please run /login"}), 300);
    ev(&mut b, &mut items, serde_json::json!({"type":"error","message":"Claude is signed out. Connect it in Settings.\nNot logged in \u{00b7} Please run /login"}), 310);
    ev(&mut b, &mut items, serde_json::json!({"type":"exit","code":0}), 320);
    b.person(&mut items, "hello", 1_000);
    ev(&mut b, &mut items, serde_json::json!({"type":"text","delta":"I\u{2019}ll check the run log for prior context first."}), 2_000);
    ev(&mut b, &mut items, serde_json::json!({"type":"step","kind":"term","label":"Ran","target":"tail -n 40 runlogs/4.jsonl","status":"done","id":"exec-1"}), 2_100);
    ev(&mut b, &mut items, serde_json::json!({"type":"step","kind":"tool","label":"Used workspace","target":"","status":"failed","id":"exec-2"}), 6_100);
    ev(&mut b, &mut items, serde_json::json!({"type":"text","delta":"Hello! The earlier attempts were blocked by a login prompt. Tell me what you\u{2019}d like to work on."}), 5_500);
    ev(&mut b, &mut items, serde_json::json!({"type":"done","summary":""}), 6_000);
    items.push(data::Item::Receipt("1 tool call; denied 1; 1 provider switch".into()));
    b.person(&mut items, "hi", 10_000);
    ev(&mut b, &mut items, serde_json::json!({"type":"text","delta":"Hi! What would you like to work on?"}), 12_000);
    ev(&mut b, &mut items, serde_json::json!({"type":"done","summary":""}), 12_100);
    items.push(data::Item::Receipt("2 tool calls; denied 1; 1 provider switch".into()));
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    /// T49 (Claude Haiku 5.5 showed the Codex logo next to it): a plain agent's header chip draws the
    /// picked model's provider, whatever agent the member was added as; an unknown name draws no other provider's logo.
    #[test]
    fn the_header_chip_draws_the_picked_models_provider() {
        use nova_kit::catalog::{provider_of, Provider};
        for (name, provider) in [
            ("claude-haiku-5-5", Some(Provider::Anthropic)),
            ("claude-haiku-5-5-5", Some(Provider::Anthropic)),
            ("Haiku 5.5", Some(Provider::Anthropic)),
            ("Opus 5.5 High", Some(Provider::Anthropic)),
            ("gpt-6-luna", Some(Provider::OpenAI)),
            ("grok-4", Some(Provider::Xai)),
            ("gemini-3", Some(Provider::Google)),
            ("unknown-x", None),
        ] {
            assert_eq!(provider_of(name), provider, "{name}");
            if let Some(p) = provider {
                assert_eq!(
                    chip_icon("codex", name),
                    Some(p.icon()),
                    "{name} on a Codex member"
                );
                assert_eq!(
                    chip_icon("claude", name),
                    Some(p.icon()),
                    "{name} on a Claude member"
                );
            }
        }
        assert_eq!(
            chip_icon("claude", "unknown-x"),
            Some("logo-claude"),
            "an unknown name keeps the member's own logo"
        );
        assert_eq!(
            chip_icon("mystery", "unknown-x"),
            None,
            "no logo anywhere means no glyph"
        );
    }
    use data::ChatSource;

    /// A window that draws a stored thread view.
    struct Holder(Entity<ThreadView>);
    impl gpui::Render for Holder {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().child(self.0.clone())
        }
    }

    fn init(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
    }

    /// Contract change: a channel draws no goal bar, so the goal's tests stand on a chat of turns.
    fn with_goal(view: &Entity<ThreadView>, cx: &mut App) {
        view.update(cx, |v, cx| {
            v.turns = true;
            v.model.goal = Some(data::launch_goal());
            cx.notify();
        });
    }

    /// Contract change: the Queued chip is left on a group chat only, so its tests stand on one.
    fn with_group_goal(view: &Entity<ThreadView>, cx: &mut App) {
        view.update(cx, |v, cx| {
            v.model.kind = data::Kind::Group;
            v.model.goal = Some(data::launch_goal());
            cx.notify();
        });
    }

    /// 394: a group chat is a Direct chat — every line drawn as a DM's bubble (the person's on the right,
    /// each sender's on the left under its face), never the thread's post rows, and the roster on the
    /// header.
    #[gpui::test]
    fn a_group_chat_resolves_to_the_direct_view_never_the_thread_view(cx: &mut TestAppContext) {
        init(cx);
        for key in ["dm:group-solo", "dm:group-team", "dm:group-pilots"] {
            let model = data::Fixtures.thread(key);
            assert_eq!(
                model.kind,
                data::Kind::Group,
                "{key} is a direct group, not a channel"
            );
            let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(model, cx));
            cx.run_until_parked();
            // The contract moved back (Good Company BRAND.md 10, Nov 23 2026: a chat is "the same bubbles, with whoever
            // you call in"): a group is the Direct view and draws its posts as bubbles, a_group_chat_draws_named_bubbles.
            view.read_with(cx, |v, _| {
                assert!(v.model.kind.direct(), "{key}: the view is the direct view");
                for ix in 0..v.model.items.len() {
                    assert!(
                        v.item_ui(ix).dm && v.item_ui(ix).group,
                        "{key}: item {ix} is a group's bubble"
                    );
                }
            });
            assert!(
                cx.debug_bounds("peer-0").is_none(),
                "{key}: nothing nests as a thread's peer rows"
            );
        }
        // The group page itself: the roster in the Direct header, no thread chrome.
        crate::fixtures::stage_group_chats();
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Dm("group-team".into()),
                nova_shell::Chrome::Mac,
            )
        });
        cx.run_until_parked();
        // Contract change (DECISIONS 4, "People DMs and group chats: Instagram or X DMs"): the roster
        // is the group's stacked faces in its name pill, no longer a member cluster at the right.
        assert!(
            cx.debug_bounds("header-group-faces").is_some() && cx.debug_bounds("hdr-members").is_none(),
            "the group's roster sits in the Direct header"
        );
        // 774, rewritten for Good Company BRAND.md 16: a channel's pane toggle sits there too (search and the menu are
        // rows in Details); add is not offered (it joins a thread's own chat).
        assert!(
            cx.debug_bounds("hdr-pane").is_some()
                && cx.debug_bounds("hdr-add").is_none()
                && cx.debug_bounds("hdr-more").is_none(),
            "{:?}",
            cx.debug_bounds("hdr-pane")
        );
    }

    /// Contract change (Good Company BRAND.md 10, Nov 23 2026: a chat is "the same bubbles, with whoever you call in";
    /// Instagram and X groups): the Nov 13 triage drew a group's posts as a channel's rows. Every post is a bubble now:
    /// the person's own on the right, everyone else's on the left.
    #[gpui::test]
    fn a_group_chat_posts_bubbles_for_everyone(cx: &mut TestAppContext) {
        init(cx);
        for key in ["dm:group-solo", "dm:group-team", "dm:group-pilots"] {
            let model = data::Fixtures.thread(key);
            let model_items = model.items.clone();
            let (_view, cx) = cx.add_window_view(|_, cx| ThreadView::new(model, cx));
            cx.run_until_parked();
            for (ix, item) in model_items.iter().enumerate() {
                let person = matches!(item, data::Item::Message { who, .. } if !items::is_me(who) && matches!(who, data::Who::Person { .. }));
                let mut drawn = |s: String| cx.debug_bounds(Box::leak(s.into_boxed_str())).is_some();
                // A person's bubble sits beside their disc; the person's own and a Pilot's are reactable bubbles.
                let bubble = if person { drawn(format!("bubble-mark-{ix}")) } else { drawn(format!("bubble-{ix}")) };
                assert!(bubble, "{key}: item {ix} is a bubble");
            }
        }
    }

    /// g02's stray pill (triage, Nov 13 2026): a picked agent's model chip is a thread's header chrome, never a
    /// group's — control: a channel with a picked agent still draws it.
    #[gpui::test]
    fn a_group_header_has_no_model_chip(cx: &mut TestAppContext) {
        init(cx);
        crate::fixtures::stage_group_chats();
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Dm("group-team".into()),
                nova_shell::Chrome::Mac,
            )
        });
        cx.run_until_parked();
        // Contract change (DECISIONS 4): the roster is the stacked faces in the group's name pill.
        assert!(
            cx.debug_bounds("header-group-faces").is_some(),
            "the roster stays in the Direct header"
        );
        assert!(
            cx.debug_bounds("hdr-chips").is_none(),
            "no agent model chip in a group header"
        );
        stage(Moment::ModelCard102a);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Channel("site-launch".into()),
                nova_shell::Chrome::Mac,
            )
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("hdr-chips").is_none(),
            "a channel header has no model chip either"
        );
    }

    /// The model lives only under a coding thread's box, so no chat surface's header carries one.
    #[gpui::test]
    fn a_coding_threads_header_has_no_model_chip(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::ModelCard102a);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("site-launch".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        assert!(cx.debug_bounds("hdr-chips").is_none(), "a channel's header holds no model");
        cx.update(|_, cx| coding("site-launch", Some(crate::pages::surfaces::origin::Origin::sample()), false, cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("hdr-chips").is_none(), "a coding thread's header holds no model");
    }

    /// BRAND.md 10 (Instagram and X groups): a group chat draws everyone as bubbles, a person beside their disc and a
    /// Pilot beside its mark, each run named over its first bubble; the person's own on the right, unnamed. The same
    /// posts in a channel draw as rows, no bubble names.
    #[gpui::test]
    fn a_group_chat_draws_named_bubbles(cx: &mut TestAppContext) {
        init(cx);
        let (_view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:group-team"), cx));
        vcx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(900.)));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        // 0 Priya, 1 me, 2 Alex, 3 Shipper, 4 Alex, 5 Lead.
        for ix in [0, 2, 3, 4, 5] {
            assert!(vcx.debug_bounds(Box::leak(format!("group-name-{ix}").into_boxed_str())).is_some(), "item {ix}: its sender named over its bubble");
        }
        assert!(vcx.debug_bounds("group-name-1").is_none(), "the person's own bubble carries no name");
        assert!(vcx.debug_bounds("bubble-mark-0").is_some(), "Priya's bubble beside her disc");
        let model = data::ThreadModel { kind: data::Kind::Channel, ..data::Fixtures.thread("dm:group-team") };
        let (_view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(model, cx));
        vcx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(900.)));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(vcx.debug_bounds("group-name-0").is_none() && vcx.debug_bounds("bubble-mark-0").is_none(), "control: a channel's rows");
    }

    /// BRAND.md 10 (Instagram and X DMs): a person's DM leads its centred pill with their face, as every room's pill
    /// leads with its face or icon; a Pilot's DM keeps the Pilot's own.
    #[gpui::test]
    fn a_person_dm_wears_their_face_in_the_title_pill(cx: &mut TestAppContext) {
        init(cx);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Priya Shah".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        let face = vcx.debug_bounds("header-person-face").expect("the person's face leads the pill");
        let pill = vcx.debug_bounds("person-title").expect("the centred pill");
        assert!(pill.contains(&face.center()), "the face sits in the pill: {face:?} {pill:?}");
        assert!((f32::from(face.size.width) - f32::from(u(dm::PILL_LEAD))).abs() < 0.5, "a face 20: {face:?}");
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("header-person-face").is_none() && vcx.debug_bounds("dm-title").is_some(), "control: a Pilot's DM wears the Pilot");
    }

    /// The model control is the quiet words inside the box, on New, a coding thread and a Pilot's DM
    /// only. Contract change (DECISIONS.md, under the setup guide): the onboarding bot is not
    /// a model, and once it is a real chat it names one. The live setup guide's box names none, and once the guide is
    /// let go its chat is a real chat whose box names the model it runs on. The surfaces come from the code: an exhaustive match on `data::Kind` (a new surface fails to compile here),
    /// the Pilot's DM, and a real store thread with no folder (the planted negative control: the coding thread MUST
    /// draw it, so a pass can never be vacuous).
    #[gpui::test]
    fn the_model_is_in_the_box_only_where_a_thread_runs_one(cx: &mut TestAppContext) {
        init(cx);
        for kind in [data::Kind::NewThread, data::Kind::Channel, data::Kind::Dm, data::Kind::Group] {
            // New is where a coding thread starts (its box carries the model); a new channel's box
            // holds no model (`a_new_channels_box_holds_no_model`). The rest are never coding surfaces.
            let (key, want) = match kind {
                data::Kind::NewThread => ("new", true),
                data::Kind::Channel => ("site-launch", false),
                data::Kind::Dm => ("dm:Priya Shah", false),
                data::Kind::Group => ("dm:group-team", false),
            };
            {
                let (_view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread(key), cx));
                vcx.run_until_parked();
                for _ in 0..3 {
                    vcx.update(|window, cx| window.draw(cx).clear(cx));
                }
                assert_eq!(
                    vcx.debug_bounds(Box::leak(format!("composer-{key}-model").into_boxed_str())).is_some(),
                    want,
                    "{key} ({kind:?}) model control"
                );
            }
        }
        // Contract change ("It doesn't make sense to change or configure the agent's model and
        // effort in the chat box if you already have it set up for them by default"; it had been named there before): a
        // Pilot's DM keeps its model in Details, not in its box.
        {
            let (_view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
            vcx.run_until_parked();
            for _ in 0..3 {
                vcx.update(|window, cx| window.draw(cx).clear(cx));
            }
            assert!(vcx.debug_bounds("composer-dm:Lead-model").is_none(), "a Pilot DM names no model in its box");
        }
        // A real store thread with no folder is not a coding thread: no model control either.
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("surface-audit"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let plain = api.create_thread("Plain chat".into(), "claude".into(), None, None, None).unwrap();
        {
            let key = crate::real::thread_key(plain);
            let (_view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
            vcx.run_until_parked();
            assert!(vcx.debug_bounds(Box::leak(format!("composer-{key}-model").into_boxed_str())).is_none(), "a folderless thread draws no model control");
        }
        // Negative control: the one surface that must draw it. A real thread with a folder is a coding thread.
        let folder = std::env::temp_dir().join(format!("surface-audit-project-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let id = api.create_thread("Coding".into(), "claude".into(), None, Some(folder.to_string_lossy().into_owned()), None).unwrap();
        let key = crate::real::thread_key(id);
        let (_view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        vcx.run_until_parked();
        for _ in 0..3 {
            vcx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(vcx.debug_bounds(Box::leak(format!("composer-{key}-model").into_boxed_str())).is_some(), "control: a coding thread draws its model control");
        let _ = std::fs::remove_dir_all(&folder);
        // The setup guide while it is live names no model; its chat once the guide is let go does.
        use crate::pages::foundations::first_run;
        api.accounts_use_default("codex", "Codex", first_run::DEFAULT_MODEL).unwrap();
        let (_, guide) = first_run::open(&api, Vec::new()).unwrap();
        let key = crate::real::thread_key(guide);
        let selector = Box::leak(format!("composer-{key}-model").into_boxed_str());
        for live in [true, false] {
            if !live {
                let mut run = first_run::Run::new(Vec::new());
                run.skip_setup();
                first_run::save(&api.store.lock().unwrap(), &run).unwrap();
                assert!(first_run::retire_nova(&api), "the guide is let go");
            }
            let (_view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
            vcx.run_until_parked();
            for _ in 0..3 {
                vcx.update(|window, cx| window.draw(cx).clear(cx));
            }
            assert_eq!(vcx.debug_bounds(selector).is_some(), !live, "the guide's chat names a model only once the guide is let go (live: {live})");
        }
    }

    /// Channel model-ask card (102a, 102b): two-column Model | Reasoning layout matching ModelMenu plus equal-height
    /// Start and Cancel decision buttons. Their widths follow the shared 60/40 primary-to-quiet row.
    #[gpui::test]
    fn channel_model_card_uses_two_column_layout_and_decision_footer(cx: &mut TestAppContext) {
        init(cx);
        for moment in [Moment::ModelCard102a, Moment::ModelCard102b] {
            stage(moment);
            let (_nova, vcx) = cx.add_window_view(|_, _| {
                crate::Nova::new(
                    nova_shell::Route::Channel("site-launch".into()),
                    nova_shell::Chrome::Mac,
                )
            });
            vcx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(900.)));
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            let ix = 2usize;
            let models = vcx.debug_bounds(Box::leak(format!("mp-models-{ix}").into_boxed_str())).expect("models column");
            let reasoning = vcx.debug_bounds(Box::leak(format!("mp-reasoning-{ix}").into_boxed_str())).expect("reasoning column");
            assert!(models.right() <= reasoning.left(), "{moment:?}: models column sits left of reasoning: {models:?} vs {reasoning:?}");
            let mut prev: Option<gpui::Bounds<gpui::Pixels>> = None;
            for e in 0..10 {
                let b = vcx
                    .debug_bounds(Box::leak(format!("mp-effort-{ix}-{e}:on").into_boxed_str()))
                    .or_else(|| vcx.debug_bounds(Box::leak(format!("mp-effort-{ix}-{e}:off").into_boxed_str())));
                let Some(b) = b else { break };
                assert!(b.left() >= reasoning.left() && b.right() <= reasoning.right(), "{moment:?} effort {e} stays inside reasoning column: {b:?} in {reasoning:?}");
                if let Some(p) = prev {
                    assert!(b.top() >= p.bottom(), "{moment:?} effort {e} stacks vertically: {p:?} -> {b:?}");
                }
                prev = Some(b);
            }
            assert!(prev.is_some(), "{moment:?}: at least one effort row rendered");
            let row = vcx.debug_bounds(Box::leak(format!("mp-row-{ix}").into_boxed_str())).expect("decision footer row");
            let start = vcx.debug_bounds(Box::leak(format!("mp-start-{ix}").into_boxed_str())).expect("Start button");
            let cancel = vcx.debug_bounds(Box::leak(format!("mp-cancel-{ix}").into_boxed_str())).expect("Cancel button");
            assert!(row.top() >= models.bottom() && row.top() >= reasoning.bottom(), "{moment:?}: footer sits under both columns");
            assert!((start.size.height - cancel.size.height).abs() < gpui::px(0.5), "{moment:?}: Start and Cancel match height");
            assert!(start.right() <= cancel.left(), "{moment:?}: Start precedes Cancel: {start:?} vs {cancel:?}");
            let ratio = f32::from(start.size.width) / f32::from(start.size.width + cancel.size.width);
            assert!((ratio - 0.60).abs() <= 0.02, "{moment:?}: 60/40 Start/Cancel split (got {ratio:.3}): {start:?} vs {cancel:?}");
        }
    }

    /// 774: a group header carries a channel header's controls at the channel's places (within 1 px), its title has the
    /// group's stacked face before it on the title's line, and its more button opens a menu.
    #[gpui::test]
    fn a_group_header_has_the_channel_controls_at_the_channel_places(cx: &mut TestAppContext) {
        init(cx);
        type Drawn<'a> = (
            Vec<gpui::Bounds<gpui::Pixels>>,
            Option<gpui::Bounds<gpui::Pixels>>,
            Option<gpui::Bounds<gpui::Pixels>>,
            &'a mut gpui::VisualTestContext,
        );
        fn at(route: nova_shell::Route, cx: &mut TestAppContext) -> Drawn<'_> {
            let (_nova, vcx) =
                cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
            vcx.run_until_parked();
            nova_kit::motion::run_out();
            vcx.update(|w, cx| { w.simulate_next_frame(cx); });
            vcx.run_until_parked();
            // Contract change (Good Company BRAND.md 16): the one control both bars share is the pane toggle.
            let b: Vec<_> = ["hdr-pane"]
                .iter()
                .map(|s| {
                    vcx.debug_bounds(s)
                        .unwrap_or_else(|| panic!("{s} is drawn"))
                })
                .collect();
            (
                b,
                vcx.debug_bounds("header-group-lead"),
                vcx.debug_bounds("header-title"),
                vcx,
            )
        }
        let (channel, lead, _, _) = at(nova_shell::Route::Channel("site-launch".into()), cx);
        assert!(lead.is_none(), "a channel has its hash, no group face");
        stage(Moment::GroupSolo);
        crate::fixtures::stage_group_chats();
        let (group, lead, title, vcx) = at(nova_shell::Route::Dm("group-solo".into()), cx);
        for (c, g) in channel.iter().zip(&group) {
            assert!(
                (f32::from(c.left()) - f32::from(g.left())).abs() <= 1.0,
                "channel {c:?} vs group {g:?}"
            );
        }
        let (lead, title) = (
            lead.expect("the group's face leads its title"),
            title.expect("the title"),
        );
        assert!(
            lead.top() >= title.top() && lead.bottom() <= title.bottom(),
            "the face sits in the title's line: {lead:?} in {title:?}"
        );
        assert!(
            (f32::from(lead.center().y) - f32::from(title.center().y)).abs() <= 1.0,
            "{lead:?} centred on {title:?}"
        );
        vcx.simulate_click(group[0].center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        let more = vcx
            .debug_bounds("hdr-more")
            .expect("Details has the room's menu row")
            .center();
        vcx.simulate_click(more, gpui::Modifiers::none());
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| { w.simulate_next_frame(cx); });
        vcx.run_until_parked();
        assert!(
            vcx.update(|_, cx| nova_kit::overlays::open_id(cx))
                .is_some(),
            "the group's More row opens its menu"
        );
    }

    /// The pairs of `faces` that read as one mark at a squint (over #573's bar less the margin), worst first.
    fn one_mark_at_a_squint(
        faces: &[(String, nova_kit::marks::MarkSpec)],
        px: usize,
    ) -> Vec<(f32, String)> {
        use nova_kit::marks::squint::{iou, resting, MAX_IOU};
        let masks: Vec<Vec<bool>> = faces.iter().map(|f| resting(&f.1, px)).collect();
        let mut pairs = vec![];
        for i in 0..faces.len() {
            for j in i + 1..faces.len() {
                pairs.push((
                    iou(&masks[i], &masks[j]),
                    format!("{}/{} at {px} px", faces[i].0, faces[j].0),
                ));
            }
        }
        nova_data::sequence_core::sort::by(&mut pairs, &|a, b| b.0.total_cmp(&a.0));
        pairs
            .into_iter()
            .filter(|p| p.0 > MAX_IOU - KNOWN_MARGIN)
            .collect()
    }

    /// The margin under #573's bar two Pilots side by side keep (686): a pair exactly on 0.80 is not apart.
    const KNOWN_MARGIN: f32 = 0.03;

    /// The drawn face of `m`: its look as the chat draws it (plate, rest), by its name.
    fn face(m: Mark) -> (String, nova_kit::marks::MarkSpec) {
        (
            m.name().to_string(),
            nova_kit::icons::drawn_spec(m).expect("every Pilot draws a look"),
        )
    }

    /// 686 (every Pilot mark in a chat faced the same way): g03's six Pilots, read from its rows, are pairwise told
    /// apart at a squint at the size the chat draws them, and no two idle on one clock. Control: one Pilot twice is
    /// caught.
    #[test]
    fn pilots_side_by_side_in_a_group_chat_differ_at_a_squint() {
        let model = data::Fixtures.thread("dm:group-pilots");
        let mut pilots: Vec<Mark> = vec![];
        for i in &model.items {
            // A group's Pilots post as message rows (triage, Nov 13 2026).
            if let data::Item::Message {
                who: data::Who::Pilot(m),
                ..
            } = i
            {
                if !pilots.contains(m) {
                    pilots.push(*m);
                }
            }
        }
        assert_eq!(pilots.len(), 6, "g03 holds six Pilots: {pilots:?}");
        let faces: Vec<_> = pilots.iter().map(|m| face(*m)).collect();
        let px = items::DM_MARK as usize;
        assert_eq!(
            one_mark_at_a_squint(&[faces[0].clone(), faces[0].clone()], px).len(),
            1,
            "the control: one Pilot twice is one mark"
        );
        let alike = one_mark_at_a_squint(&faces, px);
        assert!(
            alike.is_empty(),
            "Pilots of one chat read as one mark at {px} px: {alike:?}"
        );
        let mut phases: Vec<f32> = faces.iter().map(|f| f.1.phase_ms()).collect();
        nova_data::sequence_core::sort::by(&mut phases, &f32::total_cmp);
        phases.dedup();
        assert_eq!(phases.len(), 6, "each Pilot idles on its own clock");
    }

    /// Every Pilot the app ships a face for, read from the code: the kit's presets, every agent of the provider
    /// registry and every coding agent the kit draws a logo for. One added to any of them is measured here.
    fn known_pilots() -> Vec<Mark> {
        let mut out: Vec<Mark> = nova_kit::marks::presets()
            .iter()
            .filter_map(|p| Mark::of_preset(p.id))
            .collect();
        let mut agents: Vec<&str> = nova_data::sequence_core::detect::KNOWN
            .iter()
            .map(|k| k.0)
            .collect();
        agents.extend(nova_kit::icons::CODING);
        for a in agents {
            let m = crate::real::agent_mark(a);
            if !out.contains(&m) {
                out.push(m);
            }
        }
        out
    }

    /// 686: every pair of known Pilots, resting as drawn, keeps under the squint bar less a margin at the chat's 26 px
    /// and the list's 24 px, so no two Pilots in one chat read as one mark. Controls: one face twice is caught; a face
    /// against its mirror (leaning the other way) is not.
    #[test]
    fn every_known_pilot_pair_reads_as_two_marks() {
        use nova_kit::marks::squint::{iou, resting, MAX_IOU};
        let known: Vec<_> = known_pilots().into_iter().map(face).collect();
        let names: Vec<&str> = known.iter().map(|k| k.0.as_str()).collect();
        for must in [
            "Lead",
            "Scout",
            "Shipper",
            "Reviewer",
            "Claude Code",
            "Codex",
        ] {
            assert!(
                names.contains(&must),
                "the subject set misses {must}: {names:?}"
            );
        }
        let n = 24;
        let r = resting(&known[0].1, n);
        let mirror: Vec<bool> = (0..n * n)
            .map(|i| r[(i / n) * n + (n - 1 - i % n)])
            .collect();
        assert!(
            iou(&r, &r) > MAX_IOU - KNOWN_MARGIN,
            "the control: one face twice reads as one mark"
        );
        assert!(
            iou(&r, &mirror) <= MAX_IOU - KNOWN_MARGIN,
            "the control: a face and its mirror read as two"
        );
        for px in [items::DM_MARK as usize, 24] {
            let alike = one_mark_at_a_squint(&known, px);
            assert!(
                alike.is_empty(),
                "{} known Pilots, pairs that read as one mark: {alike:?}",
                known.len()
            );
        }
    }

    /// Contract change (the new-thread plan, after T3 Code; T11 had a new thread say "Speak with your team and its
    /// Pilots"): a new thread has no hint under its box. Contract change again (people can
    /// interpret things, and the interface keeps friction minimal): a channel no longer says
    /// what it is for either ("A room for a project..."); no kind has a line under its box.
    #[gpui::test]
    fn no_new_kind_has_a_line_under_its_box(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("new"), cx));
        cx.run_until_parked();
        for kind in add::NewKind::ALL {
            view.update(cx, |v, cx| v.set_new_kind(kind, cx));
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            assert!(cx.debug_bounds("new-thread-hint").is_none(), "{kind:?} has no line under its box");
        }
    }

    /// Contract change (the new-thread plan, after T3 Code; was Add over the box at its left and Thread/Channel at its
    /// right): nothing sits over a new thread's chat box. The hint still reads under the box, and only a group chat
    /// starts with its people (and Add) over it.
    #[gpui::test]
    fn nothing_sits_over_a_new_threads_chat_box_but_a_group_chats_people(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("new"), cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let b = |cx: &mut gpui::VisualTestContext, sel: &'static str| {
            cx.debug_bounds(sel)
                .unwrap_or_else(|| panic!("{sel} is not drawn"))
        };
        assert!(cx.debug_bounds("new-add").is_none() && cx.debug_bounds("new-kind").is_none(), "no Add and no kinds");
        view.update(cx, |v, cx| {
            v.new_group = true;
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let (add, composer) = (b(cx, "new-add"), b(cx, "new-composer"));
        assert!(add.left() == composer.left() && add.bottom() <= composer.top(), "a group chat's Add over its box: {add:?} {composer:?}");
    }

    /// New shows the model it starts on inside the box, before send, never under it; a channel starts
    /// with none.
    #[gpui::test]
    fn new_shows_its_model_inside_the_box(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("new"), cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let b = |cx: &mut gpui::VisualTestContext, sel: &'static str| cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
        let (model, boxed) = (b(cx, "composer-new-model"), b(cx, "composer-new-box"));
        assert!(model.top() >= boxed.top() && model.bottom() <= boxed.bottom() && model.right() <= boxed.right(), "inside the box: {model:?} {boxed:?}");
        assert!(cx.debug_bounds("strip-model").is_none(), "nothing under the box");
        view.update(cx, |v, cx| v.set_new_kind(add::NewKind::Channel, cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("composer-new-model").is_none(), "a channel starts with no model");
    }

    // a_new_channels_name_field_has_no_empty_band_under_it went with the name row (a pop-up
    // is cleaner); the name is asked in a dialog, session_layout_tests::r6_chat_channel_asks_its_name_in_a_dialog.

    // a_new_coding_threads_line_holds_project_computer_worktree_and_branch is rewritten as
    // strip::tests::the_strip_reads_computer_folder_then_workspace_and_branch_at_the_right (Fable decision, Nov 23).

    /// A thread is a chat until it has a folder and a coding thread once it has one; the folder line says
    /// which, and choosing Channel takes the line away.
    #[gpui::test]
    fn a_threads_folder_decides_whether_it_codes(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("new"), cx));
        cx.run_until_parked();
        let kind = |cx: &mut gpui::VisualTestContext| view.read_with(cx, |v, _| v.new_kind);
        assert_eq!(
            kind(cx),
            add::NewKind::Chat,
            "a new thread starts as a chat"
        );
        assert!(
            cx.debug_bounds("strip-folder").is_some(),
            "and offers a folder"
        );
        view.update(cx, |v, cx| {
            v.set_new_folder("site".into(), "/work/site".into(), cx)
        });
        assert_eq!(
            kind(cx),
            add::NewKind::Code,
            "a folder makes it a coding thread"
        );
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("strip-folder").is_some(), "with its folder line");
        view.update(cx, |v, cx| v.clear_new_folder(cx));
        assert_eq!(
            kind(cx),
            add::NewKind::Chat,
            "no folder makes it a chat again"
        );
        view.update(cx, |v, cx| {
            v.set_new_kind(add::NewKind::Channel, cx);
            v.set_new_folder("site".into(), "/work/site".into(), cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(kind(cx), add::NewKind::Channel, "a channel stays a channel");
        assert!(
            cx.debug_bounds("strip-folder").is_none(),
            "and shows no folder line"
        );
    }

    // the_hint_line_stays_inside_the_chat_column went with the line (minimal friction in
    // the interface): no_new_kind_has_a_line_under_its_box.

    /// 531: the no-provider strip and its button name one thing by one noun, "provider".
    #[test]
    fn the_no_provider_strip_and_its_button_share_the_noun() {
        let noun = |s: &str| {
            s.split(|c: char| !c.is_ascii_alphabetic())
                .any(|w| w == "provider")
        };
        assert!(
            noun(NO_PROVIDER) && noun(CONNECT_PROVIDER),
            "{NO_PROVIDER} / {CONNECT_PROVIDER}"
        );
        assert!(
            !noun("No agent is connected on this computer."),
            "the check tells the old line apart"
        );
    }

    /// 685 (it looked square and buggy): the no-provider notice spans the composer's left and right edges, it
    /// stands on the 4 px grid, Connect a provider is a pill whose right edge is the notice's content edge and sits
    /// centred in it, and the line never runs under the actions or out of the notice, at a wide window and at the
    /// narrowest chat column the minimum window leaves.
    /// Contract change (a notice looks the same way the goal and the queued prompts
    /// look, coming out of the page): it is the tray's shelf, not a card with a hairline. The chat box covers its
    /// bottom by the tray's overlap, so what shows is measured to the chat box's top, and there is no hairline to
    /// count in the insets.
    #[gpui::test]
    fn the_no_provider_notice_is_a_card_with_its_action_on_the_content_edge(
        cx: &mut TestAppContext,
    ) {
        use gpui::{px, size};
        init(cx);
        cx.update(|cx| {
            nova_data::install(nova_data::testing::boot_fakes("chat-notice-685"), cx);
            crate::pages::settings::clis::set(cx, vec![]);
        });
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("new"), cx));
        let key = view.read_with(cx, |v, _| v.model.key.clone());
        let boxsel: &'static str = Box::leak(format!("composer-{key}-box").into_boxed_str());
        assert_eq!(
            NOTICE_RADIUS,
            nova_kit::controls::card::RADIUS,
            "the card family's corners"
        );
        assert_eq!(
            (NOTICE_INSET % 4., NOTICE_GAP % 4.),
            (0., 0.),
            "insets on the 4 px grid"
        );
        // 440 is about the minimum window's chat column (720 less the sidebar): too narrow for the line and both actions.
        for w in [1100., 440.] {
            cx.simulate_resize(size(px(w), px(800.)));
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let b = |cx: &mut gpui::VisualTestContext, s: &'static str| {
                cx.debug_bounds(s)
                    .unwrap_or_else(|| panic!("{s} drawn at {w}"))
            };
            let (n, line, demo, go, composer) = (
                b(cx, "composer-no-provider"),
                b(cx, "no-provider-line"),
                b(cx, "no-provider-demo"),
                b(cx, "no-provider-connect"),
                b(cx, boxsel),
            );
            let near = |a: gpui::Pixels, e: gpui::Pixels| (a - e).abs() <= px(1.);
            // Contract change (was the composer's full span): the shelf stands TRAY_INSET in
            // from each end, as the Ask tray does, so its square foot hides behind the pill's round ends.
            let inset = px(items::TRAY_INSET);
            assert!(
                near(n.left(), composer.left() + inset) && near(n.right(), composer.right() - inset),
                "the notice stands in from the composer's ends at {w}: {n:?} {composer:?}"
            );
            // The content edge is the inset inside the hairline: left out, the 1 px tolerance hid a 2 px wrong inset.
            let edge = px(NOTICE_INSET);
            // What shows of the shelf ends where the chat box starts. Contract change (the
            // transparency showed at first): none of it lies under the translucent box (it was the
            // tray's overlap).
            let shown = n.bottom();
            assert!(
                near(shown, composer.top()),
                "the chat box sits on the shelf at {w}: {n:?} {composer:?}"
            );
            assert!(
                near(go.right(), n.right() - edge),
                "Connect a provider on the content edge at {w}: {go:?} {n:?}"
            );
            assert!(
                near(shown - go.bottom(), edge),
                "the action on the bottom inset at {w}: {go:?} {n:?}"
            );
            assert!(
                near(
                    line.left() - n.left(),
                    px(NOTICE_SIDE + NOTICE_GLYPH + NOTICE_GAP)
                ),
                "the line after the glyph at {w}: {line:?}"
            );
            assert!(
                demo.right() <= go.left(),
                "Try a demo before the action at {w}: {demo:?} {go:?}"
            );
            // Beside the line, or (no room) wrapped to a row of their own under it: never over it.
            let wrapped = demo.top() >= line.bottom();
            assert_eq!(
                wrapped,
                w < 1000.,
                "the actions wrap only where the row has no room, at {w}: {line:?} {demo:?} {n:?}"
            );
            assert!(
                wrapped || line.right() <= demo.left(),
                "nothing runs under the actions at {w}: {line:?} {demo:?} {go:?}"
            );
            if !wrapped {
                assert!(
                    near(go.top() - n.top(), shown - go.bottom()),
                    "the action centred in a one-row notice at {w}: {go:?} {n:?}"
                );
                assert_eq!(
                    f32::from(shown - n.top()),
                    STRIP_H,
                    "one row shows the height the thread leaves for it at {w}: {n:?}"
                );
            }
            assert!(
                line.top() >= n.top() && line.bottom() <= shown,
                "the line is not clipped or covered at {w}: {line:?} {n:?}"
            );
            // What shows is the pill's row and the 8 inset twice.
            assert_eq!(
                f32::from(shown - n.top()).round() % 4.,
                0.,
                "the notice stands on the 4 px grid at {w}: {n:?}"
            );
        }
        assert_eq!(
            connect_button().corner_radius(),
            connect_button().height() / 2.,
            "a full pill (BRAND.md 16)"
        );
    }

    /// 114 (h1234): the rate limit is one notice row, a glyph, its line and the one quiet action on the
    /// right edge, not a pulled card of a 17 px title and two buttons. Contract change (BRAND.md 20: a notice is never
    /// a bordered white card; a notice looks the same way the goal and the queued
    /// prompts look, coming out of the page): the row is the shelf the chat box sits on, standing in from the box's
    /// sides by the tray's inset and ending on its top edge, not a card on the message column.
    #[gpui::test]
    fn the_rate_limit_is_one_quiet_row_on_the_column(cx: &mut TestAppContext) {
        use gpui::px;
        init(cx);
        let (_view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let boxed = cx.debug_bounds("composer-site-launch-box").expect("the chat box");
        let (n, line, act) = (
            cx.debug_bounds("rate-limit").expect("the notice row"),
            cx.debug_bounds("rate-limit-line").expect("its line"),
            // Contract change: 114's words already say the next run uses the fallback, so its one
            // action is the resume pill; a switch there repeated the line.
            cx.debug_bounds("rate-limit-resume")
                .expect("its one action"),
        );
        let near = |a: gpui::Pixels, e: gpui::Pixels| (a - e).abs() <= px(1.);
        let inset = px(items::TRAY_INSET);
        assert!(
            near(n.left(), boxed.left() + inset) && near(n.right(), boxed.right() - inset),
            "the shelf stands in from the box's sides by the tray's inset: {n:?} {boxed:?}"
        );
        assert!(near(n.bottom(), boxed.top()), "the shelf ends on the box's top edge: {n:?} {boxed:?}");
        assert!(
            near(act.right(), n.right() - px(NOTICE_INSET)),
            "the one action on the content edge: {act:?} {n:?}"
        );
        assert!(
            line.bottom() <= n.bottom(),
            "the line inside the row: {line:?} {n:?}"
        );
        assert!(
            cx.debug_bounds("rate-limit-switch").is_none(),
            "no switch beside words that already name the fallback"
        );
    }

    /// 114: a turn a usage limit ended says on the thread when it runs again, and the notice's Cancel
    /// clears the stored resume (the real thread's own back end proves it, not a fixture's).
    #[gpui::test]
    fn a_limited_turns_notice_names_the_resume_and_cancels_it(cx: &mut TestAppContext) {
        init(cx);
        cx.update(|cx| {
            nova_data::install(nova_data::testing::boot_fakes("resume-notice"), cx)
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let id = api
            .create_thread("Limited turn".into(), "claude".into(), None, None, None)
            .unwrap();
        let at = nova_data::now_ms() + 3_600_000;
        api.turn_resume_at(id, Some(at)).unwrap();
        let key = crate::real::thread_key(id);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        cx.run_until_parked();
        view.update(cx, |v, cx| v.resume_notice(at, cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("rate-limit").is_some(), "the notice row");
        let act = cx
            .debug_bounds("rate-limit-resume")
            .expect("its Cancel, no fallback named");
        assert!(cx.debug_bounds("rate-limit-switch").is_none());
        let body = view.read_with(cx, |v, _| {
            v.model
                .items
                .last()
                .and_then(|i| match i {
                    data::Item::Message { rate_limit, .. } => rate_limit.clone(),
                    _ => None,
                })
                .map(|r| r.body.to_string())
                .unwrap_or_default()
        });
        assert_eq!(
            body,
            format!("Resumes at {}.", super::real::time_label(at)),
            "the line names the resume time"
        );
        cx.simulate_click(act.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            api.turn_next_get(id).unwrap().resume_at,
            None,
            "Cancel cleared the stored resume"
        );
        assert!(
            !view.read_with(cx, |v, _| v
                .model
                .items
                .iter()
                .any(|i| matches!(i, data::Item::Message { rate_limit: Some(_), .. }))),
            "the notice is gone"
        );
    }

    /// 2c review: a Pilot's DM hero title is the hero role (BRAND 5: 26 on 28), not the 17 px page title.
    #[gpui::test]
    fn the_dm_hero_title_is_the_hero_role(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::FirstPilot);
        let (_, cx1) = cx.add_window_view(|_, cx| {
            ThreadView::new(
                data::Fixtures.thread(&format!("dm:{}", crate::fixtures::FIRST_PILOT.0)),
                cx,
            )
        });
        cx1.run_until_parked();
        let title = cx1.debug_bounds("dm-hero-title").expect("the hero title");
        assert_eq!(
            f32::from(title.size.height),
            nova_kit::typeface::line_px(Role::PAGE_HEAD),
            "the hero's line box is its role's line (26 on 28): {title:?}"
        );
    }

    /// Contract change (DECISIONS, Minimal text: "People aren't stupid. They can interpret things... minimal
    /// friction"; was 531's line that a new thread starts fresh): no DM's hero carries an explaining line, the first
    /// Pilot's first DM and a later new thread alike.
    #[gpui::test]
    fn a_dms_hero_carries_no_line_about_earlier_threads(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::FirstPilot);
        let (_, cx1) = cx.add_window_view(|_, cx| {
            ThreadView::new(
                data::Fixtures.thread(&format!("dm:{}", crate::fixtures::FIRST_PILOT.0)),
                cx,
            )
        });
        cx1.run_until_parked();
        assert!(cx1.debug_bounds("dm-hero-title").is_some(), "the first DM's hero is drawn");
        assert!(cx1.debug_bounds("dm-hero-sub").is_none(), "and says nothing about earlier threads");
        stage(Moment::Hero105h);
        let (_, cx2) = cx.add_window_view(|_, cx| {
            let mut m = data::Fixtures.thread("dm:Lead");
            m.items = vec![];
            ThreadView::new(m, cx)
        });
        cx2.run_until_parked();
        assert!(cx2.debug_bounds("dm-hero-title").is_some(), "a later new thread's hero is drawn");
        assert!(cx2.debug_bounds("dm-hero-sub").is_none(), "and has no line either");
    }

    /// A fresh DM's hero sits in the middle of the room above the composer (it was
    /// lifted a fixed 80 px from the middle of the whole pane), the face centred over the name.
    #[gpui::test]
    fn a_fresh_dms_hero_is_centred_above_the_composer(cx: &mut TestAppContext) {
        init(cx);
        // The first Pilot's first DM: no cards, so the hero alone holds the room.
        stage(Moment::FirstPilot);
        let (_, c1) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread(&format!("dm:{}", crate::fixtures::FIRST_PILOT.0)), cx));
        c1.run_until_parked();
        c1.update(|window, cx| window.draw(cx).clear(cx));
        let room = c1.debug_bounds("dm-hero-room").expect("the room above the composer");
        let hero = c1.debug_bounds("dm-hero").expect("the hero");
        let win = c1.update(|window, _| window.viewport_size());
        assert!(room.bottom() < win.height - gpui::px(40.), "the room stops above the composer: {room:?} in {win:?}");
        let off = (f32::from(hero.center().y) - f32::from(room.center().y)).abs();
        assert!(off <= 1.0, "the hero is centred in the room: {hero:?} {room:?}");
        stage(Moment::Hero105h);
        let (_, c2) = cx.add_window_view(|_, cx| {
            let mut m = data::Fixtures.thread("dm:Lead");
            m.items = vec![];
            ThreadView::new(m, cx)
        });
        c2.run_until_parked();
        c2.update(|window, cx| window.draw(cx).clear(cx));
        let (face, title) = (c2.debug_bounds("dm-hero-face-drawn-56").expect("the face"), c2.debug_bounds("dm-hero-title").expect("the name"));
        assert!((f32::from(face.center().x) - f32::from(title.center().x)).abs() <= 1.0, "the face stands centred over the name: {face:?} {title:?}");
    }

    #[gpui::test]
    fn staging_freezes_a_moment_and_resets_the_store(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::GoalQueue103);
        let v = cx.update(|cx| thread("site-launch", cx));
        cx.update(|cx| {
            let v = v.read(cx);
            assert!(v.tray_open);
            assert_eq!(v.forced.queue_drag, Some(1));
            assert_eq!(v.model.items.len(), 4);
        });
        let again = cx.update(|cx| thread("site-launch", cx));
        assert_eq!(v.entity_id(), again.entity_id(), "the store keeps the view");
        stage(Moment::Error113);
        let fresh = cx.update(|cx| thread("site-launch", cx));
        assert_ne!(v.entity_id(), fresh.entity_id(), "a new stage starts fresh");
        cx.update(|cx| assert!(!fresh.read(cx).tray_open));
    }

    #[gpui::test]
    fn tray_queue_edits_reorder_and_stop(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::GoalQueue103);
        let v = cx.update(|cx| thread("site-launch", cx));
        cx.update(|cx| {
            v.update(cx, |v, cx| {
                // Contract change: 103's channel carries no goal, so the test brings its own.
                v.model.goal = Some(data::launch_goal());
                v.move_queued(2, 0, cx);
                assert_eq!(
                    v.model.goal.as_ref().unwrap().queue[0],
                    "Draft the launch email"
                );
                v.remove_queued(1, cx);
                assert_eq!(v.model.goal.as_ref().unwrap().queue.len(), 2);
                v.toggle_pause(cx);
                assert!(v.model.goal.as_ref().unwrap().paused);
                v.toggle_tray(cx);
                assert!(!v.tray_open);
                v.stop_goal(cx);
                assert!(v.model.goal.is_none());
            })
        });
    }

    /// A team thread (#site-launch) carries no goal bar; a code chat's goal bar says what it is,
    /// a goal icon and the word "Goal" before its title.
    #[test]
    fn the_pilot_panel_lists_the_runs_newest_steps_with_the_one_in_flight() {
        let items = data::items_107_settings();
        let (running, _, steps) = dm::current_work(&items).expect("107's DM has a run");
        assert!(running, "its last step is in flight");
        assert!(
            steps.len() > dm::NOW_STEPS,
            "the sample has more steps than the card lists"
        );
        assert!(
            steps.last().is_some_and(|s| s.running),
            "the newest step is the running one"
        );
        assert!(
            dm::current_work(&data::items_107()).is_none(),
            "a DM with no run draws no Now card"
        );
    }

    /// A DM never flips a stored message of the person's to the left; everyone else's stay on the
    /// left. Contract change (Good Company BRAND.md 10, Nov 19 2026; was "a channel post is a right-hand bubble"): a
    /// channel is rows, not bubbles, so the person's own post is a row on the left with their face, like anyone's.
    #[gpui::test]
    fn my_posts_sit_on_the_right_in_a_channel_and_a_dm_and_others_on_the_left(
        cx: &mut TestAppContext,
    ) {
        init(cx);
        for key in ["site-launch", "dm:Lead"] {
            stage(Moment::Thread102);
            let view = cx.update(|cx| thread(key, cx));
            let (_root, vcx) = cx.add_window_view({
                let view = view.clone();
                move |_, _| Holder(view)
            });
            view.update(vcx, |v, cx| {
                let mut items = v.model.items.clone();
                items.insert(
                    0,
                    data::Item::message(
                        data::Who::priya(),
                        "10:40",
                        vec![data::t("Morning, all.")],
                    ),
                );
                items.insert(
                    1,
                    data::Item::message(
                        data::Who::me(),
                        "10:41",
                        vec![data::t("Morning. Shipping today.")],
                    ),
                );
                v.set_items(items);
                cx.notify();
            });
            // A direct thread is anchored to its bottom: the window stands tall enough to draw its first rows too.
            vcx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(2400.)));
            for _ in 0..3 {
                vcx.update(|window, cx| window.draw(cx).clear(cx));
            }
            let rows = vcx.debug_bounds("thread-rows").expect("the thread's body");
            assert!(
                vcx.debug_bounds("bubble-0").is_none(),
                "{key}: Priya's post is not a right-hand bubble"
            );
            if key == "site-launch" {
                let theirs = vcx.debug_bounds("msg-row-0").expect("Priya's row");
                assert!(
                    theirs.left() < rows.center().x,
                    "{key}: hers starts on the left: {theirs:?}"
                );
                assert!(
                    vcx.debug_bounds("bubble-1").is_none(),
                    "{key}: my post is not a bubble"
                );
                let mine = vcx.debug_bounds("msg-row-1").expect("my row");
                assert!(
                    mine.left() < rows.center().x
                        && (mine.left() - theirs.left()).abs() < gpui::px(0.5),
                    "{key}: my row starts where hers does: {mine:?} {theirs:?}"
                );
                assert!(
                    vcx.debug_bounds("msg-mark-1").is_some(),
                    "{key}: my row carries my face"
                );
            } else {
                let mine = vcx
                    .debug_bounds("bubble-1")
                    .unwrap_or_else(|| panic!("{key}: my post is a bubble"));
                assert!(
                    mine.left() > rows.center().x,
                    "{key}: my bubble sits on the right: {mine:?} {rows:?}"
                );
                assert!(
                    vcx.debug_bounds("msg-mark-1").is_none(),
                    "{key}: with no face"
                );
            }
        }
    }

    /// Contract change (BRAND.md 16 amended; was a grey pill 24 high with the face): a
    /// mention in a sent message is its name inline at the line's own height, no pill and no face, a Pilot's and a
    /// person's alike, in the person's post and in a Pilot's message; a Markdown body keeps the document renderer.
    #[gpui::test]
    fn a_sent_mention_is_its_name_inline_at_text_height(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Thread102);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        use data::{at, t, Item, Who};
        view.update(cx, |v, cx| {
            v.set_items(vec![
                Item::message(
                    Who::me(),
                    "10:40",
                    vec![
                        at("Lead", Some(nova_kit::icons::Mark::Lead)),
                        t(" check the plan."),
                    ],
                ),
                Item::message(
                    Who::Pilot(nova_kit::icons::Mark::Shipper),
                    "10:41",
                    vec![
                        t("Handing it to "),
                        at("Scout", Some(nova_kit::icons::Mark::Scout)),
                        t("."),
                    ],
                ),
                Item::message(
                    Who::priya(),
                    "10:42",
                    vec![at("Jordan", None), t(" thanks")],
                ),
                Item::message(
                    Who::Pilot(nova_kit::icons::Mark::Shipper),
                    "10:43",
                    vec![
                        t("**Done.** "),
                        at("Scout", Some(nova_kit::icons::Mark::Scout)),
                        t(" helped."),
                    ],
                ),
            ]);
            cx.notify();
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let line = nova_kit::typeface::MESSAGE_LINE;
        for (sel, name) in [
            ("mention-chip-0-Lead", "Lead"),
            ("mention-chip-1-Scout", "Scout"),
            ("mention-chip-2-Jordan", "Jordan"),
        ] {
            let m = cx
                .debug_bounds(sel)
                .unwrap_or_else(|| panic!("{name}: drawn inline"));
            assert!(
                f32::from(m.size.height) <= line + 0.5,
                "{name}: the line's own height, no pill: {m:?}"
            );
            let face: &'static str =
                Box::leak(format!("mention-face-{}", &sel["mention-chip-".len()..]).into_boxed_str());
            assert!(cx.debug_bounds(face).is_none(), "{name}: no face");
        }
        assert!(
            cx.debug_bounds("mention-chip-3-Scout").is_none(),
            "a Markdown body keeps the document renderer"
        );
    }

    /// Contract change (Good Company BRAND.md 9 and 16, Nov 19 2026; was an open rail): a live thinking
    /// line is closed; its chevron opens the reads as a plain list on a rule under the line, each row led by the glyph
    /// of what it names; a page reads as the globe, a file as the file, a command as the terminal. No face in a DM.
    #[gpui::test]
    fn the_thinking_stream_hangs_its_reads_on_a_rail_with_their_glyphs(cx: &mut TestAppContext) {
        assert_eq!(items::sub_glyph("staging.example.com/signup"), "globe");
        assert_eq!(items::sub_glyph("https://example.com"), "globe");
        assert_eq!(items::sub_glyph("src/parser.rs"), "file");
        assert_eq!(items::sub_glyph("cargo test -p core"), "terminal");
        init(cx);
        stage(Moment::Thinking105);
        let view = cx.update(|cx| thread("dm:Lead", cx));
        let at = cx
            .update(|cx| {
                view.read(cx)
                    .model
                    .items
                    .iter()
                    .position(|i| matches!(i, data::Item::Thinking { .. }))
            })
            .expect("the thinking line");
        let (_root, cx) = cx.add_window_view(move |_, _| Holder(view));
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(
            cx.debug_bounds("thinking-rail").is_none(),
            "closed by default"
        );
        // Contract change (a Pilot thread like Grok's and Reason's, the Pilot dancing and thinking):
        // a working Pilot's face leads its line in its own thread. It was no face at all.
        let face = cx
            .debug_bounds(Box::leak(format!("dm-thinking-face-{at}").into_boxed_str()))
            .expect("the working Pilot's face leads its line");
        assert_eq!(
            (f32::from(face.size.width), f32::from(face.size.height)),
            (items::THINKING_FACE, items::THINKING_FACE),
            "at 24"
        );
        let line = cx
            .debug_bounds(Box::leak(format!("thinking-{at}").into_boxed_str()))
            .expect("the working line");
        cx.simulate_click(line.center(), gpui::Modifiers::none());
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let rail = cx
            .debug_bounds("thinking-rail")
            .expect("the chevron opens the reads");
        // The thread is anchored to the bottom, so the line moves up as the list opens: read it again.
        let line = cx
            .debug_bounds(Box::leak(format!("thinking-{at}").into_boxed_str()))
            .expect("the working line");
        assert!(
            rail.top() >= line.bottom(),
            "the list hangs under the line: {rail:?} {line:?}"
        );
        let row = cx
            .debug_bounds("thinking-sub-0-globe")
            .expect("the first read is a page, its globe leading");
        assert!(rail.contains(&row.center()), "the row is on the rail");
    }

    /// Contract change (BRAND.md 9, Nov 19 2026; was the "+3 more" tail of audit r9): the working line itself is the
    /// disclosure. Its click opens every read, and clicking again folds them back.
    #[gpui::test]
    fn a_long_read_s_tail_opens_the_rest_of_the_rail(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Thinking105);
        let view = cx.update(|cx| thread("dm:Lead", cx));
        let at = cx
            .update(|cx| {
                view.read(cx)
                    .model
                    .items
                    .iter()
                    .position(|i| matches!(i, data::Item::Thinking { .. }))
            })
            .expect("the thinking line");
        let sel: &'static str = Box::leak(format!("thinking-{at}").into_boxed_str());
        let (_root, cx) = cx.add_window_view(move |_, _| Holder(view));
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(
            cx.debug_bounds("thinking-sub-0-globe").is_none(),
            "no read shows before the click"
        );
        let tail = cx.debug_bounds(sel).expect("the working line");
        cx.simulate_click(tail.center(), gpui::Modifiers::none());
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let opened = cx
            .debug_bounds("thinking-sub-5-globe")
            .expect("the click opens every read");
        let rail = cx.debug_bounds("thinking-rail").expect("the rail stays");
        assert!(
            rail.contains(&opened.center()),
            "the opened row sits on the rail"
        );
        let tail = cx.debug_bounds(sel).expect("the line folds back");
        cx.simulate_click(tail.center(), gpui::Modifiers::none());
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(
            cx.debug_bounds("thinking-sub-1-globe").is_none()
                && cx.debug_bounds("thinking-rail").is_none(),
            "the second click folds back"
        );
    }

    #[gpui::test]
    fn a_team_thread_has_no_goal_and_a_code_chats_goal_says_goal(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Thread102);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, vcx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            vcx.debug_bounds("tray-row").is_none(),
            "102 draws no goal bar"
        );
        stage(Moment::Sessions3);
        let view = vcx.update(|_, cx| thread("site-launch", cx));
        vcx.update(|_, cx| with_goal(&view, cx));
        let (_root, vcx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let eyebrow = vcx
            .debug_bounds("tray-eyebrow")
            .expect("the goal bar names itself");
        let row = vcx
            .debug_bounds("tray-row")
            .expect("the code chat's goal bar");
        assert!(
            eyebrow.left() < row.left() + gpui::px(40.),
            "the word leads the bar: {eyebrow:?} {row:?}"
        );
    }

    /// 106g: a channel is messaging, and agents work in its threads. With a goal and a
    /// message waiting in its thread, a channel draws no goal bar and no Queued chip and its + menu sets no goal; the
    /// message that waits is a ghost in the chat, as it is in a Pilot's chat. The same thread as a chat of turns has
    /// the bar and the menu row.
    #[gpui::test]
    fn a_channel_draws_no_goal_bar_and_no_queued_chip_and_sets_no_goal(cx: &mut TestAppContext) {
        struct Layered(Entity<ThreadView>);
        impl gpui::Render for Layered {
            fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
                div().size_full().relative().child(self.0.clone()).child(nova_kit::overlays::layer(cx))
            }
        }
        init(cx);
        stage(Moment::QuestionGoal106g);
        let view = cx.update(|cx| thread("site-launch", cx));
        view.update(cx, |v, _| v.model.goal.as_mut().expect("control: 106g's thread has a goal").queue.push("Later".into()));
        let (_root, vcx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Layered(view)
        });
        let draw = |vcx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                vcx.update(|window, cx| window.draw(cx).clear(cx));
            }
            vcx.run_until_parked();
        };
        let plus_sets_a_goal = |vcx: &mut gpui::VisualTestContext| {
            let hook = view.read_with(vcx, |v, cx| v.composer.read(cx).on_add.clone()).expect("the + hook");
            let rect = nova_kit::overlays::Rect { x: 100., y: 600., w: 28., h: 28. };
            vcx.update(|window, cx| hook(Some(rect), window, cx));
            draw(vcx);
            assert!(vcx.debug_bounds("composer-add-attach").is_some(), "control: the + menu is open");
            let goal = vcx.debug_bounds("composer-add-goal").is_some();
            vcx.update(nova_kit::overlays::close_all);
            draw(vcx);
            goal
        };
        draw(vcx);
        assert!(vcx.debug_bounds("tray-row").is_none(), "a channel draws no goal bar");
        assert!(vcx.debug_bounds("queue-chip").is_none(), "nor a Queued chip");
        assert!(vcx.debug_bounds("ghost-0").is_some(), "its message that waits is a ghost in the chat");
        assert!(!plus_sets_a_goal(vcx), "and its + menu sets no goal");
        view.update(vcx, |v, cx| {
            v.turns = true;
            cx.notify();
        });
        draw(vcx);
        assert!(vcx.debug_bounds("tray-row").is_some(), "control: the same thread as a chat of turns has the bar");
        assert!(vcx.debug_bounds("queue-chip").is_none() && vcx.debug_bounds("ghost-0").is_some(), "and its message that waits is a ghost too");
        assert!(plus_sets_a_goal(vcx), "control: its + menu sets a goal");
        stage(Moment::Goal105g);
        let dm = vcx.update(|_, cx| thread("dm:Lead", cx));
        assert!(dm.read_with(vcx, |v, _| v.pilot_dm() && v.model.goal.as_ref().is_some_and(|g| !g.queue.is_empty())), "control: a Pilot's chat with a message waiting");
        let (_root, vcx) = cx.add_window_view(move |_, _| Layered(dm));
        draw(vcx);
        assert!(vcx.debug_bounds("ghost-0").is_some() && vcx.debug_bounds("queue-chip").is_none(), "a Pilot's chat: a ghost, never the chip");
    }

    /// 102: the collapsed tray says the goal once — title, progress dashes, the running
    /// step, the queued count, its tools. The "N of M" count repeated what the dashes already show.
    #[gpui::test]
    fn the_collapsed_tray_has_no_count_beside_its_dashes(cx: &mut TestAppContext) {
        use gpui::px;
        init(cx);
        stage(Moment::Sessions3);
        let view = cx.update(|cx| thread("site-launch", cx));
        cx.update(|cx| with_goal(&view, cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let (dashes, step) = (
            cx.debug_bounds("tray-dashes")
                .expect("the progress dashes draw"),
            cx.debug_bounds("tray-step")
                .expect("the running step draws"),
        );
        let gap = step.left() - dashes.right();
        assert!(gap >= px(7.) && gap <= px(9.), "the running step sits right after the dashes — no count between them: {dashes:?} {step:?}");
    }

    /// Chats r3 (720/103-dark): at 720 the dashes ran up to pause, about 4 apart, with nothing giving way. The title
    /// and the running step give way first; the dashes and the tools always keep a gap between them.
    #[gpui::test]
    fn a_narrow_goal_bar_keeps_its_dashes_clear_of_its_tools(cx: &mut TestAppContext) {
        use gpui::{px, size};
        init(cx);
        stage(Moment::Sessions3);
        let view = cx.update(|cx| thread("site-launch", cx));
        cx.update(|cx| with_goal(&view, cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        for w in [720.0, 600.0, 520.0] {
            cx.simulate_resize(size(px(w), px(800.)));
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
            let dashes = cx.debug_bounds("tray-dashes").expect("the dashes draw");
            let pause = cx.debug_bounds("site-launch-tray-pause").expect("pause draws");
            let row = cx.debug_bounds("tray-row").expect("the bar");
            let last = cx.debug_bounds("tray-step").map_or(dashes.right(), |s| s.right().max(dashes.right()));
            assert!(pause.left() - last >= px(super::tray::TOOLS_GAP - 0.5), "{w}: the dashes and step end {:?} before pause", pause.left() - last);
            assert!(pause.right() <= row.right(), "{w}: the tools stay inside the bar");
        }
    }

    /// GenUI handoff: a Pilot's goal of eight steps at 720 draws every step's dash whole, and the dashes still end clear
    /// of the tools inside the bar.
    #[gpui::test]
    fn an_eight_step_goal_fits_the_bar_at_720(cx: &mut TestAppContext) {
        use gpui::{px, size};
        init(cx);
        stage(Moment::Sessions3);
        let view = cx.update(|cx| thread("site-launch", cx));
        cx.update(|cx| with_goal(&view, cx));
        view.update(cx, |v, cx| {
            let g = v.model.goal.as_mut().expect("the sample has a goal");
            let one = g.steps[0].clone();
            g.steps = (0..8).map(|i| super::data::GoalStep { title: format!("Step {}", i + 1).into(), ..one.clone() }).collect();
            cx.notify();
        });
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        cx.simulate_resize(size(px(720.), px(800.)));
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let dashes = cx.debug_bounds("tray-dashes").expect("the dashes draw");
        let (pause, row) = (cx.debug_bounds("site-launch-tray-pause").expect("pause draws"), cx.debug_bounds("tray-row").expect("the bar"));
        assert!((f32::from(dashes.size.width) - (8. * 10. + 7. * 4.)).abs() <= 0.5, "every one of the eight dashes is whole: {dashes:?}");
        let last = cx.debug_bounds("tray-step").map_or(dashes.right(), |s| s.right().max(dashes.right()));
        assert!(pause.left() - last >= px(super::tray::TOOLS_GAP - 0.5), "the dashes end {:?} before pause", pause.left() - last);
        assert!(pause.right() <= row.right(), "the tools stay inside the bar");
    }

    #[gpui::test]
    fn sending_in_a_dm_posts_a_bubble_and_starts_a_turn(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Brain108);
        let v = cx.update(|cx| thread("dm:Lead", cx));
        let composer = cx.update(|cx| v.read(cx).composer.clone());
        cx.update(|cx| {
            composer.update(cx, |c, cx| {
                c.set_text("Which pages are still broken?", cx);
                c.send(cx);
            })
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let v = v.read(cx);
            let n = v.model.items.len();
            assert!(matches!(v.model.items[n - 2], data::Item::Bubble { .. }));
            assert!(
                matches!(v.model.items[n - 1], data::Item::Thinking { .. }),
                "the thinking row shows while the turn runs"
            );
            assert!(v.composer.read(cx).running());
            assert!(v.composer.read(cx).text(cx).is_empty());
            // A Pilot's model is its profile's: the header and settings show it, the composer never does.
            assert!(v.composer.read(cx).config.model.is_empty() && !v.model.model.is_empty());
        });
    }

    #[gpui::test]
    fn btw_asks_on_the_side_and_stop_ends_the_turn(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Thinking105);
        let v = cx.update(|cx| thread("dm:Lead", cx));
        let composer = cx.update(|cx| v.read(cx).composer.clone());
        cx.update(|cx| {
            composer.update(cx, |c, cx| {
                c.set_text("/btw which page has the old logo?", cx);
                c.send(cx);
            })
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let v = v.read(cx);
            assert!(v
                .model
                .items
                .iter()
                .any(|i| matches!(i, data::Item::Aside { .. })));
            assert!(
                v.model
                    .items
                    .iter()
                    .any(|i| matches!(i, data::Item::Thinking { .. })),
                "the turn keeps going"
            );
        });
        cx.update(|cx| {
            composer.update(cx, |c, cx| {
                c.set_text("/stop", cx);
                c.send(cx);
            })
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(!v
                .read(cx)
                .model
                .items
                .iter()
                .any(|i| matches!(i, data::Item::Thinking { .. })))
        });
    }

    /// T14 (skills, commands and slash entries are all listed and usable): with two skills and
    /// one workspace command in the store, "/" lists them first in that order, then the built-in slash entries, each with
    /// its kind; "/pl" narrows to plan; picking a skill puts its inline token in.
    #[gpui::test]
    fn the_slash_menu_lists_skills_then_commands_then_slash_entries(cx: &mut TestAppContext) {
        use nova_kit::controls::composer::CommandKind;
        init(cx);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        let skills = vec![
            SharedString::from("code-review"),
            SharedString::from("web-research"),
        ];
        let commands = vec![(
            SharedString::from("ship"),
            SharedString::from("Run the checks, then push"),
        )];
        let list = tools::slash_list(&skills, &commands, data::Fixtures.commands());
        composer.update(cx, |c, _| c.config.commands = std::rc::Rc::new(list));
        view.update_in(cx, |v, window, cx| {
            let f = v.composer.read(cx).area.read(cx).focus_handle_ref().clone();
            window.focus(&f, cx)
        });
        cx.run_until_parked();
        cx.simulate_input("/");
        cx.run_until_parked();
        composer.read_with(cx, |c, _| {
            assert!(matches!(
                c.menu,
                nova_kit::controls::composer::Menu::Slash { .. }
            ));
            let all = c.command_matches("");
            let names: Vec<&str> = all.iter().map(|c| c.name.as_ref()).collect();
            assert_eq!(
                &names[..3],
                ["/code-review", "/web-research", "/ship"],
                "skills, then the command: {names:?}"
            );
            assert_eq!(
                all[3].name.as_ref(),
                "/btw",
                "then the built-in slash entries"
            );
            assert_eq!(
                all.iter().map(|c| c.kind).take(4).collect::<Vec<_>>(),
                [
                    CommandKind::Skill,
                    CommandKind::Skill,
                    CommandKind::Command,
                    CommandKind::Slash
                ]
            );
            assert!(names.contains(&"/plan") && names.contains(&"/btw"));
        });
        cx.simulate_input("pl");
        cx.run_until_parked();
        composer.read_with(cx, |c, _| {
            let hit: Vec<_> = c
                .command_matches("pl")
                .into_iter()
                .map(|c| c.name.to_string())
                .collect();
            // Contract change (Nov 19 2026): the chat box gained `/leave` and `/leave-plan`, so `/pl` now finds two;
            // plan stays first.
            assert_eq!(
                hit,
                ["/plan", "/leave-plan"],
                "/pl narrows to plan, then leave-plan"
            );
        });
        cx.simulate_keystrokes("escape");
        composer.update(cx, |c, cx| c.set_text("/", cx));
        composer.update(cx, |c, cx| {
            c.menu = nova_kit::controls::composer::Menu::Slash {
                query: String::new(),
            };
            c.pick(0, cx);
        });
        composer.read_with(cx, |c, cx| {
            assert_eq!(
                c.text(cx),
                "[[/code-review]] ",
                "a skill goes in as its chip token"
            )
        });
    }

    /// Drives the real input path: keystrokes through the key bindings, text through the platform
    /// input handler, the @ and / menus, Enter to send and Shift+Enter for a new line.
    #[gpui::test]
    fn typing_mentions_commands_and_enter_go_through_the_input_handler(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Brain108);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        view.update_in(cx, |v, window, cx| {
            let f = v.composer.read(cx).area.read(cx).focus_handle_ref().clone();
            window.focus(&f, cx)
        });
        cx.run_until_parked();
        cx.simulate_input("Ask @Sc");
        cx.run_until_parked();
        composer.read_with(cx, |c, _| {
            assert!(
                matches!(c.menu, nova_kit::controls::composer::Menu::Mention { .. }),
                "the @ list opens"
            )
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        composer.read_with(cx, |c, cx| {
            assert_eq!(
                c.text(cx),
                "Ask @Scout ",
                "Enter picks the highlighted mention"
            )
        });
        cx.simulate_input("about links");
        cx.simulate_keystrokes("shift-enter");
        cx.simulate_input("and pages");
        cx.run_until_parked();
        let before = view.read_with(cx, |v, _| v.model.items.len());
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        view.read_with(cx, |v, _| {
            assert_eq!(v.model.items.len(), before + 2, "the bubble and the thinking row");
            assert!(matches!(&v.model.items[before], data::Item::Bubble { text, .. } if text.as_ref() == "Ask @Scout about links
and pages"));
        });
        cx.simulate_input("/bt");
        cx.run_until_parked();
        composer.read_with(cx, |c, _| {
            assert!(matches!(
                c.menu,
                nova_kit::controls::composer::Menu::Slash { .. }
            ));
            assert_eq!(c.command_matches("bt")[0].name, "/btw");
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        composer.read_with(cx, |c, cx| assert_eq!(c.text(cx), "/btw "));
        cx.simulate_keystrokes("escape");
    }

    /// W3 ("I'll check the run log..." was a bubble before "Worked for 4s"): words
    /// said before a step fold into the work line as a step of their own; only the answer after the last step is a
    /// bubble. A line between two steps folds into the same group.
    #[test]
    fn words_before_the_work_fold_into_it_and_only_the_answer_is_a_bubble() {
        use nova_data::serde_json::json;
        let text = |d: &str| json!({ "type": "text", "delta": d });
        let step = |l: &str, t: &str| json!({ "type": "step", "kind": "command", "label": l, "target": t, "status": "done" });
        let mut b = real::Builder::new(true, Mark::Lead);
        let mut items = vec![];
        b.person(&mut items, "hello", 0);
        for (ev, at) in [
            (text("I'll check the run log for prior context, "), 1000),
            (text("then inspect the workspace tools."), 1100),
            (step("Ran", "tail -n 40 runlogs/4.jsonl"), 2000),
            (step("Used", "workspace"), 3000),
            (text("Now the chats."), 3500),
            (step("Used", "chats"), 4000),
            (text("Hello! Tell me what you'd like to work on."), 5000),
        ] {
            b.event(&mut items, &ev, at);
        }
        let shapes: Vec<&str> = items
            .iter()
            .map(|i| match i {
                data::Item::Bubble { .. } => "bubble",
                data::Item::Activity { .. } => "work",
                data::Item::PilotLine { .. } => "answer",
                _ => "other",
            })
            .collect();
        assert_eq!(shapes, ["bubble", "work", "answer"], "{items:?}");
        let data::Item::Activity { steps, duration, .. } = &items[1] else { unreachable!() };
        let words: Vec<&str> = steps.iter().map(|s| s.text.as_ref()).collect();
        assert_eq!(
            words,
            [
                "I'll check the run log for prior context, then inspect the workspace tools.",
                "Ran tail -n 40 runlogs/4.jsonl",
                "Used workspace",
                "Now the chats.",
                "Used chats",
            ]
        );
        assert_eq!(steps[0].glyph, "brain", "the thought wears the brain");
        assert_eq!(duration.as_ref(), nova_kit::platform::duration(2), "from the first step to the last");
        let data::Item::PilotLine { text, .. } = &items[2] else { unreachable!() };
        assert_eq!(text.as_ref(), "Hello! Tell me what you'd like to work on.");
    }

    /// A direct thread's work is one quiet line among the bubbles (live and read back), opened by a click; a channel's
    /// live turn shows its steps.
    /// A failed turn is one notice. No "Failed" caption over it, and words that only
    /// repeat the error's raw detail fold into it; words of the agent's own stay (the control).
    #[test]
    fn a_failed_turn_is_one_notice() {
        let err = serde_json::json!({"type":"error","message":"Claude is signed out. Connect it in Settings.\nNot logged in \u{00b7} Please run /login"});
        let run = |said: &str| {
            let mut b = real::Builder::new(false, Mark::Lead);
            let mut items = vec![];
            b.event(&mut items, &serde_json::json!({"type":"text","delta":said}), 0);
            b.event(&mut items, &err, 10);
            items
        };
        match &run("Not logged in \u{00b7} Please run /login")[..] {
            [data::Item::Message { body, error: Some(e), .. }] => {
                assert!(body.is_empty(), "the echoed detail is the notice: {body:?}");
                // Contract change: the card's sentence is "Claude is signed out." and its Sign in is the
                // way on, so "Connect it in Settings" is no longer in the notice.
                assert_eq!((e.caption().as_ref(), e.text.as_ref(), e.sign_in.as_deref()), ("", "Claude is signed out.", Some("claude")));
            }
            other => panic!("one message with its notice: {other:?}"),
        }
        match &run("Let me check the login first.")[..] {
            [data::Item::Message { body, error: Some(_), .. }] => assert!(!body.is_empty(), "its own words stay"),
            other => panic!("{other:?}"),
        }
    }

    /// The weekly limit used to read as the CLI's raw words ("You've hit your weekly limit" and a middle
    /// dot) on a banner with Retry, a toast beside it. It is one notice that says what happened, when it resets and
    /// what to do, with its Retry (no sign-in). Control: an error that is no limit keeps its own words.
    #[test]
    fn a_used_up_plan_is_one_notice_that_says_what_to_do() {
        let run = |message: &str| {
            let mut b = real::Builder::new(false, Mark::Lead);
            let mut items = vec![];
            b.event(&mut items, &serde_json::json!({"type":"error","message":message}), 10);
            items
        };
        match &run("You've hit your weekly limit \u{00b7} resets Dec 3, 7am (America/Toronto)")[..] {
            [data::Item::Message { error: Some(e), .. }] => {
                assert_eq!(e.text.as_ref(), "Out of usage: the weekly limit resets Dec 3, 7am (America/Toronto). Pick another model below to go on now, or retry then.");
                assert!(e.sign_in.is_none(), "its action is Retry");
            }
            other => panic!("one message with its notice: {other:?}"),
        }
        match &run("Claude AI usage limit reached|1764770400")[..] {
            [data::Item::Message { error: Some(e), .. }] => assert!(!e.text.contains('|') && e.text.contains("another model"), "{}", e.text),
            other => panic!("{other:?}"),
        }
        // Contract change: an error that is no limit no longer shows the CLI's own words either (the test below).
        match &run("API Error: 500 Internal server error")[..] {
            [data::Item::Message { error: Some(e), .. }] => assert!(!e.text.contains("usage") && e.sign_in.is_none(), "control: a 500 is no limit: {}", e.text),
            other => panic!("{other:?}"),
        }
    }

    /// A failed turn's row showed the CLI's own text: a status line ("API Error: 500 Internal server error"), the first
    /// line a crashed CLI left on stderr with its path, an agent's JSON. The row says what happened and what to do in
    /// plain words, and the CLI's text stays whole in the row's detail, behind its disclosure. Each retry under it
    /// reads the same way. Control: a line already written for a person is kept.
    #[test]
    fn a_failed_turn_says_what_happened_in_plain_words_and_keeps_the_raw_text_as_detail() {
        let run = |messages: &[&str]| {
            let mut b = real::Builder::new(false, Mark::Lead);
            let mut items = vec![];
            for m in messages {
                b.event(&mut items, &serde_json::json!({"type":"error","message":m}), 10);
            }
            items
        };
        let crash = "Claude stopped unexpectedly: Error: ENOENT: no such file or directory, open 'C:\\Users\\dev\\AppData\\Local\\Temp\\settings-8f3a.json'\n    at Object.openSync (node:fs:573:18)";
        let quota = r#"{"error":{"code":503,"status":"UNAVAILABLE","message":"The model is overloaded."}}"#;
        for (raw, plain) in [
            ("API Error: 500 Internal server error", "The model's service had a problem. Try again in a moment."),
            ("unexpected status 500 Internal Server Error, url: https://api.example.com/v1/responses, request id: req_0123456789abcdef", "The model's service had a problem. Try again in a moment."),
            ("API Error: 429 Rate limit reached for requests", "The model's service is busy right now. Try again in a moment."),
            (crash, "Claude stopped unexpectedly. Try again."),
            ("Codex stopped unexpectedly", "Codex stopped unexpectedly. Try again."),
            ("Request exceeds the context window of this model", "The context is full. Send your message again and it carries on in a fresh session."),
            ("error sending request for url (https://api.example.com/v1/messages): connection refused", "Couldn't reach the model's service. Check your connection and try again."),
            (quota, "The reply stopped on an error. Try again."),
            ("thread 'main' panicked at src/turn.rs:88:9", "The reply stopped on an error. Try again."),
        ] {
            match &run(&[raw])[..] {
                [data::Item::Message { error: Some(e), .. }] => {
                    assert_eq!(e.text.as_ref(), plain, "{raw}");
                    assert_eq!(e.detail.as_ref(), raw, "the CLI's own text stays whole as the detail");
                    for junk in ["Error:", "ENOENT", "://", "{", "req_", "\\", "500", "429", ".rs"] {
                        assert!(!e.text.contains(junk), "no {junk:?} in the row: {}", e.text);
                    }
                }
                other => panic!("{raw}: {other:?}"),
            }
        }
        match &run(&["API Error: 500 Internal server error", crash])[..] {
            [data::Item::Message { error: Some(e), .. }] => {
                assert_eq!(e.attempts.len(), 1, "the second failure is an attempt under the first");
                assert_eq!(e.attempts[0].text.as_ref(), "Claude stopped unexpectedly. Try again.", "an attempt reads plainly too");
            }
            other => panic!("{other:?}"),
        }
        match &run(&["This folder is read-only, so nothing was saved."])[..] {
            [data::Item::Message { error: Some(e), .. }] => assert_eq!(e.text.as_ref(), "This folder is read-only, so nothing was saved.", "control: words for a person stay"),
            other => panic!("{other:?}"),
        }
    }

    #[gpui::test]
    fn a_direct_thread_folds_work_into_one_line(cx: &mut TestAppContext) {
        init(cx);
        let step = nova_data::serde_json::json!({ "type": "step", "kind": "web", "label": "Opened", "target": "staging.example.com", "status": "running" });
        let mut b = real::Builder::new(true, Mark::Lead);
        b.live = true;
        let mut items = vec![];
        b.event(&mut items, &step, 0);
        assert!(
            matches!(
                items[0],
                data::Item::Activity {
                    collapsed: true,
                    ..
                }
            ),
            "a direct thread: one folded line: {items:?}"
        );
        // A channel's reply carries its own work row, folded (work in the same stream as the reply).
        let mut b = real::Builder::new(false, Mark::Lead);
        b.live = true;
        let mut items = vec![];
        b.event(&mut items, &step, 0);
        assert!(
            matches!(
                &items[..],
                [data::Item::Message {
                    work: Some(data::Work {
                        collapsed: true,
                        ..
                    }),
                    ..
                }]
            ),
            "a channel: {items:?}"
        );
        stage(Moment::Work105w);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
        view.update(cx, |v, _| v.set_items(data::items_105w()));
        cx.run_until_parked();
        let work = view.read_with(cx, |v, _| {
            v.model
                .items
                .iter()
                .position(|i| matches!(i, data::Item::Activity { .. }))
                .expect("the folded work")
        });
        view.update(cx, |v, cx| v.toggle_activity(work, cx));
        cx.run_until_parked();
        view.read_with(cx, |v, _| {
            assert!(
                matches!(
                    v.model.items[work],
                    data::Item::Activity {
                        collapsed: false,
                        ..
                    }
                ),
                "a click opens the steps"
            )
        });
        let priya = data::Fixtures.thread("dm:Priya Shah");
        assert!(
            priya.pilot.is_none()
                && matches!(
                    &priya.items[0],
                    data::Item::Message {
                        who: data::Who::Person { .. },
                        ..
                    }
                )
        );
        let (_, cx) = cx.add_window_view(|_, cx| ThreadView::new(priya, cx));
        cx.run_until_parked();
    }

    /// A channel can hold a whole company. Every face up to 3, then 3 and "+N", past 20 "N people";
    /// the list a click opens names everyone.
    /// Contract change (was every face up to 5): five faces read busy in the header, so the stack stops
    /// at three.
    #[test]
    fn the_member_cluster_shows_three_then_more_then_a_count() {
        let shape: Vec<(usize, Option<String>)> = [1, 3, 4, 5, 6, 12, 20, 21, 240]
            .iter()
            .map(|&n| cluster_shape(n))
            .collect();
        let want = [
            (1, None),
            (3, None),
            (3, Some("+1")),
            (3, Some("+2")),
            (3, Some("+3")),
            (3, Some("+9")),
            (3, Some("+17")),
            (0, Some("21 people")),
            (0, Some("240 people")),
        ];
        assert_eq!(shape, want.map(|(n, s)| (n, s.map(String::from))));
        for more in [&data::TEAM[..0], &data::TEAM[..7], &data::TEAM[..]] {
            let m = data::Members::team(more);
            assert_eq!(
                (m.everyone.len(), m.count),
                (m.count, 5 + more.len()),
                "the list names everyone the count counts"
            );
        }
    }

    /// T53 (how people are added, and their hierarchy): a person's row in the member list carries their role.
    #[gpui::test]
    fn a_member_row_shows_the_persons_role(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::init);
        let model = data::Fixtures.thread("site-launch");
        let members = model.members.clone().expect("the sample channel's members");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(model, cx));
        cx.run_until_parked();
        let rect = nova_kit::overlays::Rect::new(600., 10., 80., 28.);
        let menu = cx.update(|w, cx| open_members(&view, &members, false, rect, w, cx));
        let hints: Vec<(String, Option<String>)> = menu.read_with(cx, |m, _| {
            m.entries
                .iter()
                .filter_map(|e| match e {
                    nova_kit::overlays::MenuEntry::Item(it) => {
                        Some((it.text.to_string(), it.hint.as_ref().map(|h| h.to_string())))
                    }
                    _ => None,
                })
                .collect()
        });
        let me = nova_kit::platform::me().name;
        assert_eq!(
            hints[0],
            (me.to_string(), Some("Owner".into())),
            "{hints:?}"
        );
        assert!(
            hints
                .iter()
                .any(|(n, h)| n == "Priya Shah" && h.as_deref() == Some("Member")),
            "{hints:?}"
        );
        assert!(
            hints.iter().any(|(n, h)| n == "Lead" && h.is_none()),
            "a Pilot has no person role: {hints:?}"
        );
    }

    /// Rule 8 in the member list the header cluster opens: every row does something. A plain agent (Codex, Claude Code)
    /// opens its model and effort selector, not nothing; Pilots and people open their direct threads.
    #[gpui::test]
    fn every_row_in_the_member_list_does_something_and_an_agent_opens_its_model(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(nova_kit::init);
        let mut model = data::Fixtures.thread("site-launch");
        let ms = model
            .members
            .as_mut()
            .expect("the sample channel's members");
        ms.agents = data::sample_agents();
        ms.everyone
            .extend(ms.agents.iter().map(|a| (a.name.clone(), agent_lead(a))));
        let members = ms.clone();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(model, cx));
        cx.run_until_parked();
        let rect = nova_kit::overlays::Rect::new(600., 10., 80., 28.);
        let menu = cx.update(|w, cx| open_members(&view, &members, false, rect, w, cx));
        let rows: Vec<(SharedString, bool)> = menu.read_with(cx, |m, _| {
            m.entries
                .iter()
                .filter_map(|e| match e {
                    nova_kit::overlays::MenuEntry::Item(it) => Some((
                        it.text.clone(),
                        it.on_select.is_some() || it.submenu.is_some(),
                    )),
                    _ => None,
                })
                .collect()
        });
        assert_eq!(rows.len(), members.everyone.len(), "one row per member");
        for (name, acts) in &rows {
            assert!(acts, "{name}'s row does nothing");
        }
        let claude = menu.read_with(cx, |m, _| {
            m.entries.iter().find_map(|e| match e {
                nova_kit::overlays::MenuEntry::Item(it) if it.text.as_ref() == "Claude Code" => {
                    it.on_select.clone()
                }
                _ => None,
            })
        });
        let claude = claude.expect("Claude Code's row");
        cx.update(|w, cx| {
            nova_kit::overlays::close(w, cx);
            claude(w, cx);
        });
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| nova_kit::overlays::open_id(cx).map(|s| s.to_string()))
                .as_deref(),
            Some(crate::pages::foundations::composer::SELECTOR_ID),
            "an agent's row opens its model selector"
        );
    }

    /// A failure shown to a person is one plain line; the raw text is only the hover detail.
    #[test]
    fn errors_reach_people_as_one_plain_line() {
        // The chat's toasts go through `nova_data::plain_error` (`pages::home::backend::fail`).
        let (line, detail) = nova_data::plain_error(
            "store: no such column: thread_id
  at query 3",
        );
        assert_eq!(line, nova_data::PLAIN_ERROR);
        assert_eq!(
            detail.as_deref(),
            Some(
                "store: no such column: thread_id
  at query 3"
            )
        );
    }

    /// 102 draws the link card over the thread: its chips must not read the view while it draws.
    #[gpui::test]
    fn the_thread_with_its_link_card_draws(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        // The thread view draws the card inside its own render, while it is being updated.
        view.update(cx, |v, cx| {
            let chip = v.model.items.iter().find_map(|i| match i {
                data::Item::Message { chip: Some(c), .. } if c.card.is_some() => Some(c.clone()),
                _ => None,
            });
            let me = cx.entity();
            let _ = items::link_card(
                &chip.expect("102 has a doc chip with a card"),
                true,
                items::LINK_CARD_W,
                items::LINK_CARD_H,
                &me,
                cx,
            );
        });
    }

    /// R10o: a thread a channel's hand-off opened shows there with its project's tile: on the folded chain
    /// in place of "From thread", and on the open hand-off row in place of the task.
    #[gpui::test]
    fn a_handoffs_thread_shows_with_its_project_tile(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Handoff104);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(nova_shell::Route::Channel("site-launch".into()), nova_shell::Chrome::Mac)
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        draw(cx);
        let items = cx.update(|_, cx| thread("site-launch", cx).read(cx).model.items.clone());
        let r = items::chain(&items, 2).expect("104 chains its hand-offs");
        assert!(matches!(&items[2], data::Item::Handoff { made: Some(_), .. }), "control: 104's first hand-off opened a thread");
        let tr = items::trace(&items[r.clone()]);
        let k = tr.said.iter().position(|s| s.mark == nova_kit::icons::Mark::Shipper).expect("Shipper's forward");
        assert!(
            cx.debug_bounds(format!("trace-made-{}-{k}-tile", r.start).leak()).is_some(),
            "the forward names the thread with its project's tile"
        );
        cx.update(|_, cx| thread("site-launch", cx).update(cx, |v, cx| v.toggle_trace(r.start, cx)));
        draw(cx);
        assert!(cx.debug_bounds("handoff-row-2").is_some(), "the chain opens");
        assert!(cx.debug_bounds("handoff-made-2-tile").is_some(), "the hand-off row wears the thread's tile");
        let later = items[r.clone()].iter().position(|i| matches!(i, data::Item::Handoff { made: None, .. })).map(|i| i + r.start);
        if let Some(i) = later {
            assert!(cx.debug_bounds(format!("handoff-made-{i}").leak()).is_none(), "control: a hand-off that opened no thread keeps its task");
        }
    }

    /// R10f: at rest a doc chip is its glyph and name, cut to a length; its kind, pages and editor show only
    /// on hover, in the card over it.
    #[gpui::test]
    fn a_doc_chip_is_its_name_at_rest_and_its_details_on_hover(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Thread102);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        for _ in 0..8 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let chip = super::data::Item::doc_plan_sample();
        let words = super::items::chip_words(&chip);
        assert_eq!(words, vec![chip.name.clone()], "the name alone");
        assert!(words.iter().all(|w| !w.contains(chip.kind.as_ref())), "no kind word beside it: {words:?}");
        let card = chip.card.clone().expect("the sample doc has its card");
        assert!(card.meta.contains("pages") && card.edited.contains("edited"), "the hover card carries pages and editor");
        let name = cx.debug_bounds("chip-0-name").expect("the chip's name draws");
        assert!(f32::from(name.size.width) <= super::items::DOC_NAME_MAX + 0.5, "the name is cut to a length: {name:?}");
    }

    /// A ticket's foot is its status in plain words: no pill, and no "Owner" naming the Pilot whose
    /// post it is.
    #[gpui::test]
    fn a_tickets_status_is_plain_words(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Mcp102n);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        for _ in 0..4 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let status = cx.debug_bounds("ticket-status").expect("the ticket's status");
        let want = cx.update(|win, _| nova_kit::typeface::text_width("Open", nova_kit::Role::META, win));
        assert!((f32::from(status.size.width) - want).abs() < 1.0, "the word alone, no pill and no owner: {status:?} vs {want}");
    }

    /// Audit ui-r4 #11 (103): the replies row's preview opens beside the row, in the thread's right margin, not over the
    /// message above it (it covered "the signup form. Send Composer 2"), and names its way in once.
    #[gpui::test]
    fn the_replies_preview_opens_beside_its_row_not_over_the_message(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::GoalQueue103);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
        for _ in 0..4 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let preview = cx.debug_bounds("thread-preview").expect("103 shows the preview");
        let row = (0..40).find_map(|i| cx.debug_bounds(Box::leak(format!("replies-{i}").into_boxed_str()))).expect("the replies row");
        // Contract change (bottom-anchored talk): a row near the box aligns the card's foot with its own, so the
        // card stays off the box; otherwise it starts at its row's top.
        let foot = (f32::from(preview.bottom() - row.bottom())).abs() <= 1.5;
        assert!(foot || preview.top() >= row.top() - gpui::px(1.), "not above its row, over the message: {preview:?} vs {row:?}");
        assert!(preview.left() >= row.right() || preview.right() <= row.left(), "beside the row, not over it: {preview:?} vs {row:?}");
    }

    /// Audit ui-r3 #15: the doc's hover card is one card over its chip: the name, then "4 pages  Priya, edited 1h ago" on
    /// one line (the kind word is the glyph's), then Open, at the wide default and at 720.
    #[gpui::test]
    fn the_doc_card_is_one_card_with_its_meta_on_one_line(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Thread102);
        let chip = super::data::Item::doc_plan_sample();
        let card = chip.card.clone().expect("the sample doc has its card");
        assert_eq!(super::items::card_meta_line(&chip, &card), "4 pages  Priya, edited 1h ago");
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        for w in [nova_kit::units::WINDOW_W, 720.0] {
            cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(nova_kit::units::WINDOW_H)));
            for _ in 0..8 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
            let card = cx.debug_bounds("link-card").expect("102 stages the link card");
            let meta = cx.debug_bounds("link-meta").unwrap_or_else(|| panic!("at {w}: the meta is one label"));
            let open = cx.debug_bounds("link-open").expect("Open");
            let line = nova_kit::typeface::Role::META.size * 1.6;
            assert!(f32::from(meta.size.height) <= line, "at {w}: the meta is one line: {meta:?}");
            assert!(meta.right() <= open.left() && card.contains(&meta.origin) && open.right() <= card.right(), "at {w}: name, meta, then Open inside the card: {meta:?} {open:?} {card:?}");
        }
    }

    /// #389 (supersedes #313): a card's preview opens at the card — under it,
    /// or over it when the space below runs out — inside the window and clear of the composer,
    /// never parked on the chat box.
    #[gpui::test]
    fn the_link_card_anchors_at_the_chip(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Thread102);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        // The chip's anchor lands on the first paint; the card places on the next.
        for _ in 0..8 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            if cx.debug_bounds("link-card").is_some() {
                break;
            }
        }
        let card = cx
            .debug_bounds("link-card")
            .expect("102 stages the one-line link card (the tall peek is 102v's, r8)");
        let chip = cx.debug_bounds("chip-0").expect("the doc chip draws");
        // Audit r9: the card covers the chip — left edges together, centred on the chip, so the
        // doc reads as one attachment that expands, not a chip plus a duplicate card beside it.
        assert!(
            (f32::from(card.left() - chip.left())).abs() <= 1.5
                && (f32::from(card.top() + card.bottom() - chip.top() - chip.bottom())).abs()
                    <= 1.5,
            "the card covers the chip: {card:?} against {chip:?}"
        );
        // Too much shadow and too big a pill before: the card is the chip grown longer, its own height.
        assert!(
            (f32::from(card.size.height - chip.size.height)).abs() <= 0.5,
            "the card is as tall as the chip: {card:?} against {chip:?}"
        );
        let composer = cx
            .debug_bounds("composer-column")
            .expect("the composer draws");
        assert!(
            !card.intersects(&composer),
            "the card stays out of the composer: {card:?} {composer:?}"
        );
        let (w, h) = cx.update(|window, _| {
            (
                f32::from(window.viewport_size().width),
                f32::from(window.viewport_size().height),
            )
        });
        assert!(
            f32::from(card.left()) >= 0.
                && f32::from(card.top()) >= 0.
                && f32::from(card.right()) <= w
                && f32::from(card.bottom()) <= h,
            "inside the window: {card:?} in {w}x{h}"
        );
    }

    /// "From your brain" was too prominent and thick, so it folds in with the tool calls: what the turn
    /// read from memory is one step row, a step's height, under the name and ahead of the words, as the coding thread's
    /// steps are; it was a line of its own under the words.
    #[gpui::test]
    fn the_brain_line_is_a_step_ahead_of_the_words(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Thread102);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let ix = view.read_with(cx, |v, _| {
            v.model
                .items
                .iter()
                .position(|i| matches!(i, data::Item::Message { brain: Some(_), .. }))
                .expect("102's answer read a note")
        });
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let head = cx
            .debug_bounds(sel(format!("brain-head-{ix}")))
            .expect("the brain line");
        let words = cx
            .debug_bounds(sel(format!("msg-text-{ix}")))
            .expect("the answer's words");
        assert!(
            (f32::from(head.size.height) - items::WORK_LINE_H).abs() <= 0.5,
            "a step's height: {head:?}"
        );
        assert!(
            head.bottom() <= words.top(),
            "ahead of the words: {head:?} {words:?}"
        );
        assert!(
            (f32::from(head.left() - words.left())).abs() <= 0.5,
            "at the words' inset: {head:?} {words:?}"
        );
    }

    /// No step claims the brain. A recall reads "Searched notes" with the search glyph, and a
    /// thinking step has the lightbulb; the brain glyph is kept for the brain's own settings.
    #[gpui::test]
    fn a_recall_reads_as_a_search_and_thinking_is_not_the_brain(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Thread102);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let ix = view.read_with(cx, |v, _| {
            v.model
                .items
                .iter()
                .position(|i| matches!(i, data::Item::Message { brain: Some(_), .. }))
                .expect("control: 102's answer read a note")
        });
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        assert!(
            cx.debug_bounds(sel(format!("brain-words-{ix}"))).is_some()
                && cx.debug_bounds(sel(format!("brain-glyph-{ix}"))).is_some(),
            "the step is drawn"
        );
        assert_eq!(
            (items::RECALL_WORDS, items::RECALL_GLYPH),
            ("Searched notes", "search")
        );
        // No date after the words ("Searched notes Oct 23"); the chevron follows them, on
        // the steps' size and grey.
        let words = cx.debug_bounds(sel(format!("brain-words-{ix}"))).expect("the words");
        let chev = cx.debug_bounds(sel(format!("brain-chev-{ix}"))).expect("the chevron");
        assert!((f32::from(chev.left() - words.right()) - 4.0).abs() < 0.5, "nothing between the words and the chevron: {words:?} {chev:?}");
        let want = cx.update(|win, _| nova_kit::typeface::text_width(items::RECALL_WORDS, items::STEP_WORDS, win));
        assert!((f32::from(words.size.width) - want).abs() < 1.0, "at the steps' 14: {words:?} vs {want}");
        // Contract change: Reason's body is 14 too, so the ramp is by colour; the steps keep the
        // working line's size and never read bigger than the message.
        const { assert!(items::STEP_WORDS.size == items::WORK_ROLE.size && items::WORK_ROLE.size <= nova_kit::typeface::Role::MESSAGE.size, "one ramp: the steps on the working line's size, never over the message") };
        assert_eq!(real::glyph("think"), "lightbulb");
        assert_eq!(
            real::glyph("search"),
            "search",
            "control: the other kinds keep theirs"
        );
        let words = include_str!("items.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or_default();
        assert!(
            !words.contains(&["From your", " brain"].concat()),
            "nothing on screen says From your brain"
        );
    }

    /// A peer's report drops its output as a chip that says "Output" and hugs its content, not a
    /// bar as wide as the column.
    #[gpui::test]
    fn a_handoffs_output_chip_says_output_and_hugs_its_content(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Thread102);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let n = view.read_with(cx, |v, _| v.model.items.len());
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let ix = (0..n)
            .find(|&i| cx.debug_bounds(sel(format!("peer-chip-{i}"))).is_some())
            .expect("102 has a peer's output chip");
        let chip = cx.debug_bounds(sel(format!("peer-chip-{ix}"))).unwrap();
        let label = cx
            .debug_bounds(sel(format!("peer-output-label-{ix}")))
            .expect("the chip says what it is");
        assert!(
            label.right() <= chip.left(),
            "the label leads the chip: {label:?} {chip:?}"
        );
        assert!(
            f32::from(chip.size.width) < 360.,
            "the chip hugs its content, not the column: {chip:?}"
        );
        // The live line reads whole, never "Watching 4 pages for broken lin...".
        let line = "Watching 4 pages for broken links";
        let need = cx.update(|window, _| {
            crate::pages::settings::ui::text_w(line, nova_kit::typeface::Role::SECONDARY, window)
        });
        let got = cx
            .debug_bounds(sel(format!("peer-text-{ix}")))
            .expect("the peer's line");
        assert!(
            f32::from(got.size.width) + 1. >= need,
            "the line gets its whole width: {got:?} < {need}"
        );
    }

    /// The doc's preview shows the real doc (its own first lines, no skeleton) beside the chip; a click
    /// puts the doc side by side and closes the preview. Rewritten (the hover preview got in the way when
    /// hovering it): a hover no longer opens the preview; a scene's staged peek still draws it.
    #[gpui::test]
    fn a_doc_chip_hover_opens_no_preview_and_a_click_opens_it(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Thread102);
        let view = cx.update(|cx| thread("site-launch", cx));
        view.update(cx, |v, _| v.forced.link_card = false);
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("doc-peek").is_none(),
            "closed until hovered"
        );
        let chip = cx.debug_bounds("chip-0").expect("the doc chip draws");
        cx.simulate_mouse_move(chip.center(), None, gpui::Modifiers::none());
        for _ in 0..4 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(cx.debug_bounds("doc-peek").is_none(), "a hover opens no preview");
        view.update(cx, |v, cx| {
            v.peek_at = Some((0, 0));
            cx.notify();
        });
        for _ in 0..4 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let peek = cx
            .debug_bounds("doc-peek")
            .expect("the staged peek opens the preview");
        assert_eq!(
            (f32::from(peek.size.width), f32::from(peek.size.height)),
            (items::PEEK_W, items::PEEK_H)
        );
        assert!(
            !peek.intersects(&chip),
            "beside the chip, not over it: {peek:?} {chip:?}"
        );
        // docs/launch-plan.md: the title heads the well, then its paragraph, the Milestones heading and three bullets.
        let lines = (0..items::PEEK_LINES)
            .filter(|i| {
                cx.debug_bounds(Box::leak(format!("doc-peek-line-{i}").into_boxed_str()))
                    .is_some()
            })
            .count();
        assert_eq!(
            lines,
            items::PEEK_LINES - 1,
            "the doc's own lines under its title"
        );
        cx.simulate_click(chip.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            view.read_with(cx, |v, _| (v.peek_at, v.hover_at)),
            (None, None),
            "a click opens the doc and closes the preview"
        );
    }

    /// m01 (triage, Nov 13 2026): a one-line message puts its doc chip on its own line under the text, like a
    /// multi-line message does — the 30 px chip never stretches the text's 23 px line.
    #[gpui::test]
    fn a_one_line_message_puts_its_doc_chip_under_the_text(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Thread102);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view(move |_, _| Holder(view));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let (text, chip) = (
            cx.debug_bounds("msg-text-0").expect("the message text"),
            cx.debug_bounds("chip-0").expect("the doc chip"),
        );
        assert!(
            f32::from(chip.top()) >= f32::from(text.bottom()) - 0.5,
            "the chip sits under the text line: {chip:?} vs text {text:?}"
        );
    }

    /// #389 (supersedes #326): the thread preview anchors at its replies row,
    /// inside the window and clear of the composer.
    #[gpui::test]
    fn the_thread_preview_anchors_at_the_replies_row(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::GoalQueue103);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        for _ in 0..8 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            if cx.debug_bounds("thread-preview").is_some() {
                break;
            }
        }
        let card = cx
            .debug_bounds("thread-preview")
            .expect("103 stages the thread preview open");
        let ix = view.read_with(cx, |v, _| {
            v.model
                .items
                .iter()
                .position(|i| {
                    matches!(
                        i,
                        data::Item::Message {
                            replies: Some(_),
                            ..
                        }
                    )
                })
                .expect("103 has a replies row")
        });
        let row = cx
            .debug_bounds(&*Box::leak(format!("replies-{ix}").into_boxed_str()))
            .expect("the replies row draws");
        // Contract change (audit ui-r4 #11): beside the row, a 6 px gap to its right (or left with no room), its top
        // with the row's; over it, it covered the message the row hangs off.
        assert!(
            ((f32::from(card.left() - row.right()) - 6.0).abs() <= 1.5
                || (f32::from(row.left() - card.right()) - 6.0).abs() <= 1.5)
                // Contract change: or foot-aligned with the row when the box is under it.
                && (f32::from(card.top() - row.top()).abs() <= 1.5 || f32::from(card.bottom() - row.bottom()).abs() <= 1.5),
            "the preview hugs the row, a 6 px gap beside it, top-aligned: {card:?} against {row:?}"
        );
        let composer = cx
            .debug_bounds("composer-column")
            .expect("the composer draws");
        assert!(
            !card.intersects(&composer),
            "the preview stays out of the composer: {card:?} {composer:?}"
        );
        let (w, h) = cx.update(|window, _| {
            (
                f32::from(window.viewport_size().width),
                f32::from(window.viewport_size().height),
            )
        });
        assert!(
            f32::from(card.left()) >= 0.
                && f32::from(card.top()) >= 0.
                && f32::from(card.right()) <= w
                && f32::from(card.bottom()) <= h,
            "inside the window: {card:?} in {w}x{h}"
        );
    }

    /// #389 (supersedes #326): the Output preview anchors at its card (over
    /// it: the composer sits under the report), inside the window and clear of the composer.
    #[gpui::test]
    fn the_output_preview_anchors_at_the_card(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Output104o);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        for _ in 0..8 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            if cx.debug_bounds("link-card").is_some() {
                break;
            }
        }
        let card = cx
            .debug_bounds("link-card")
            .expect("104o stages the Output preview open");
        let output = cx.debug_bounds("output-4").expect("the Output card draws");
        // Audit ui-r1 #7/#26 (Nov 24, changes #389's 6 px gap): the preview opens over its own card, the card grown
        // longer as on the doc chip, so it never covers the message above it.
        let mid = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.top() + b.size.height / 2.0);
        assert!(
            (mid(card) - mid(output)).abs() <= 1.5 && f32::from(card.left() - output.left()).abs() <= 1.5,
            "the preview sits over its card, not above or under it: {card:?} against {output:?}"
        );
        let composer = cx
            .debug_bounds("composer-column")
            .expect("the composer draws");
        assert!(
            !card.intersects(&composer),
            "the preview stays out of the composer: {card:?} {composer:?}"
        );
    }

    /// Audit ui-r1 #28 (BRAND 10: never a model picker in a channel box): a new channel holds no model; a new coding
    /// thread still shows the one it starts on (the control). Contract change (a pop-up
    /// is cleaner): 101c is New with the channel's name dialog over it, so the channel is asked for here.
    #[gpui::test]
    fn a_new_channels_box_holds_no_model(cx: &mut TestAppContext) {
        init(cx);
        let model = |m: Moment, cx: &mut TestAppContext| {
            stage(m);
            let view = cx.update(|cx| thread("new", cx));
            if m == Moment::Channel101c {
                view.update(cx, |v, cx| v.set_new_kind(add::NewKind::Channel, cx));
            }
            cx.update(|cx| view.read(cx).composer.read(cx).config.model.clone())
        };
        assert_eq!(model(Moment::Channel101c, cx).as_ref(), "", "a channel's box has no model");
        assert!(!model(Moment::Code101k, cx).is_empty(), "a coding thread's box shows its model");
    }

    /// #389: Escape clears an open hover preview (the staged one is a scene freeze and stays).
    #[gpui::test]
    fn escape_closes_the_hover_preview(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        // The test owns its specimen: the sample's goal and its three queued rows take the room the first post needs
        // in this small test window, and a post out of sight has no chip to hover.
        view.update(cx, |v, _| {
            v.model.goal = None;
            v.hover_at = Some((0, 0));
        });
        for _ in 0..8 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            if cx.debug_bounds("doc-peek").is_some() {
                break;
            }
        }
        assert!(
            cx.debug_bounds("doc-peek").is_some(),
            "the hover opens the preview"
        );
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("doc-peek").is_none(), "Escape closes it");
    }

    /// #389: a work-product chip (a sheet, a diagram, an image) previews on hover like a doc chip.
    #[gpui::test]
    fn a_made_product_chip_previews_on_hover(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Products102w);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        view.update(cx, |v, _| v.hover_at = Some((3, 2)));
        for _ in 0..8 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            if cx.debug_bounds("link-card").is_some() {
                break;
            }
        }
        let card = cx
            .debug_bounds("link-card")
            .expect("a product chip previews on hover");
        let chip = cx.debug_bounds("made-2-0").expect("the product chip draws");
        let mid = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.top() + b.size.height / 2.0);
        assert!(
            (mid(card) - mid(chip)).abs() <= 1.0,
            "the preview opens over the chip itself, never a second card beside it: {card:?} against {chip:?}"
        );
    }

    #[gpui::test]
    fn plus_opens_the_shared_menu_and_its_rows_drive_the_composer(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Error113);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        assert!(
            composer.read_with(cx, |c, _| c.on_add.is_some()),
            "+ goes to the overlays menu"
        );
        let menu = view
            .update_in(cx, |_, window, cx| {
                view::open_add_menu(
                    composer.downgrade(),
                    false,
                    None,
                    Some(nova_kit::overlays::Rect::new(503., 805., 28., 28.)),
                    window,
                    cx,
                )
            })
            .expect("menu opens");
        cx.update(|_, cx| {
            assert_eq!(
                nova_kit::overlays::open_id(cx).as_deref(),
                Some(crate::pages::foundations::composer::ID)
            )
        });
        let goal = menu.read_with(cx, |m, _| {
            m.entries.iter().find_map(|e| match e {
                nova_kit::overlays::MenuEntry::Item(it) if it.id == "goal" => it.on_select.clone(),
                _ => None,
            })
        });
        composer.update(cx, |c, cx| c.set_text("Ship the welcome email", cx));
        view.update_in(cx, |_, window, cx| {
            (goal.expect("goal row runs the composer"))(window, cx)
        });
        cx.run_until_parked();
        view.read_with(cx, |v, _| {
            assert_eq!(
                v.model.goal.as_ref().map(|g| g.title.to_string()),
                Some("Ship the welcome email".to_string())
            );
            assert!(v.tray_open);
        });
    }

    /// The old app's Plus in a plain channel: no Model row (the composer shows no model there), and Commands opens the
    /// slash commands beside the menu (ticket 1043; its rows are checked in `plus_menu_tests`).
    #[gpui::test]
    fn a_plain_channels_plus_has_no_model_row_and_opens_commands(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Error113);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, _| c.config.model = "".into());
        let menu = view
            .update_in(cx, |_, window, cx| {
                view::open_add_menu(
                    composer.downgrade(),
                    false,
                    None,
                    Some(nova_kit::overlays::Rect::new(503., 805., 28., 28.)),
                    window,
                    cx,
                )
            })
            .expect("menu opens");
        let (ids, run) = menu.read_with(cx, |m, _| {
            let items = m.entries.iter().filter_map(|e| match e {
                nova_kit::overlays::MenuEntry::Item(it) => Some(it),
                _ => None,
            });
            let ids: Vec<String> = items.clone().map(|it| it.id.to_string()).collect();
            (
                ids,
                items
                    .clone()
                    .find(|it| it.id == "commands")
                    .map(|it| it.submenu.is_some()),
            )
        });
        assert!(
            !ids.contains(&"model".to_string()) && ids.contains(&"commands".to_string()),
            "{ids:?}"
        );
        assert_eq!(run, Some(true), "Commands opens its list beside the menu");
    }

    /// The old app's Plus: Tools (its tools registry) and Skills (the skills folder) open lists beside the menu, and a
    /// row puts its words at the composer's cursor as their own word.
    #[gpui::test]
    fn plus_lists_tools_and_skills_and_a_row_goes_in_at_the_cursor(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Error113);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        let menu = view
            .update_in(cx, |_, window, cx| {
                view::open_add_menu(
                    composer.downgrade(),
                    false,
                    None,
                    Some(nova_kit::overlays::Rect::new(503., 805., 28., 28.)),
                    window,
                    cx,
                )
            })
            .expect("menu opens");
        let subs: Vec<String> = menu.read_with(cx, |m, _| {
            m.entries
                .iter()
                .filter_map(|e| match e {
                    nova_kit::overlays::MenuEntry::Item(it) if it.submenu.is_some() => {
                        Some(it.id.to_string())
                    }
                    _ => None,
                })
                .collect()
        });
        assert!(
            subs.contains(&"tools".to_string()) && subs.contains(&"skills".to_string()),
            "{subs:?}"
        );
        let lists =
            cx.update(|_, cx| tools::menu_items(composer.downgrade(), &tools::skills(cx), cx));
        // Each list's rows (id, name, what a pick does), read from the pick list its menu row opens.
        let rows = |i: usize| {
            let list = lists[i].list.clone().expect("a pick list");
            (0..list.rows.len())
                .map(|r| {
                    (
                        list.rows[r].id.to_string(),
                        list.rows[r].name.to_string(),
                        list.on_pick.clone(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let tool_rows = rows(0);
        let names: Vec<&str> = tool_rows.iter().map(|r| r.1.as_str()).collect();
        assert_eq!(
            names,
            ["Security", "Routine", "Research", "Testing"],
            "the old app's tools, in its order"
        );
        assert!(
            tools::TOOLS
                .iter()
                .all(|t| nova_kit::overlays::glyphs::exists(t.icon)),
            "every tool draws its icon"
        );
        let skill_rows = rows(1);
        assert_eq!(
            skill_rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
            tools::SAMPLE_SKILLS
        );
        composer.update(cx, |c, cx| c.set_text("Before launch", cx));
        let research = tool_rows[2].2.clone();
        view.update_in(cx, |_, window, cx| research(2, window, cx));
        let skill = skill_rows[0].2.clone();
        view.update_in(cx, |_, window, cx| skill(0, window, cx));
        composer.read_with(cx, |c, cx| {
            assert_eq!(c.text(cx), "Before launch [[Research]] [[/code-review]] ")
        });
    }

    /// The old app's chat commands: /status shows a short card (thread, members, model, summary); /clear empties the draft
    /// and the goal tray and never a message; /compact leaves "Summarised up to N lines" in the chat.
    #[gpui::test]
    fn status_clear_and_compact_run_from_the_slash_list(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Sessions3);
        let v = cx.update(|cx| thread("site-launch", cx));
        cx.update(|cx| with_goal(&v, cx));
        let composer = cx.update(|cx| v.read(cx).composer.clone());
        let run = |name: &str, cx: &mut TestAppContext| {
            let q = name.trim_start_matches('/').to_string();
            composer.update(cx, |c, cx| {
                c.set_text(&format!("/{q}"), cx);
                c.menu = nova_kit::controls::composer::Menu::Slash { query: q.clone() };
                let i = c
                    .command_matches(&q)
                    .iter()
                    .position(|x| x.name.as_ref() == name)
                    .expect("listed");
                c.pick(i, cx);
            });
            cx.run_until_parked();
        };
        let before = cx.update(|cx| v.read(cx).model.items.len());
        run("/status", cx);
        cx.update(|cx| {
            let rows = match v.read(cx).model.items.last() {
                Some(data::Item::Status(rows)) => rows.clone(),
                other => panic!("a status card: {other:?}"),
            };
            let labels: Vec<&str> = rows.iter().map(|r| r.0.as_ref()).collect();
            assert_eq!(labels, ["Thread", "Members", "Model", "Summary"]);
            assert_eq!(rows[0].1.as_ref(), "#site-launch");
        });
        assert!(
            cx.update(|cx| v.read(cx).model.goal.is_some()),
            "the code chat has a goal"
        );
        composer.update(cx, |c, cx| c.set_text("half a draft", cx));
        composer.update(cx, |c, _| {
            c.attachments
                .push(nova_kit::controls::composer::Attachment::new("plan.pdf"))
        });
        run("/clear", cx);
        cx.update(|cx| {
            let v = v.read(cx);
            assert!(
                v.model.goal.is_none() && !v.tray_open,
                "the goal tray is cleared"
            );
            assert_eq!(v.model.items.len(), before + 1, "no message went");
            assert!(
                v.composer.read(cx).text(cx).is_empty()
                    && v.composer.read(cx).attachments.is_empty(),
                "the draft is gone"
            );
        });
        run("/compact", cx);
        cx.update(|cx| {
            let n = v
                .read(cx)
                .model
                .items
                .iter()
                .filter(|i| matches!(i, data::Item::Message { .. }))
                .count();
            assert_eq!(
                v.read(cx).model.items.last(),
                Some(&data::Item::System(
                    format!("Summarised up to {n} lines").into()
                ))
            );
            assert_eq!(
                v.read(cx).status_rows(cx)[3].1.to_string(),
                format!("Up to {n} lines"),
                "/status reads the summary"
            );
        });
    }

    /// The "+" on real data (it opened slowly): the skills folder is read once and again only when it
    /// changes, and the model list at most once per click (none of it for a composer that shows no model's selector).
    #[gpui::test]
    fn the_plus_reads_the_skills_folder_once_and_the_model_list_once_per_click(
        cx: &mut TestAppContext,
    ) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("plus-once"), cx));
        let home = cx.update(|cx| cx.global::<nova_data::Data>().paths.home.clone());
        let skill = |dir: &str, name: &str| {
            let d = home.join(".claude").join("skills").join(dir);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("SKILL.md"), format!("---\nname: {name}\n---\n")).unwrap();
        };
        skill("review", "code-review");
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let folder = std::env::temp_dir().join(format!("plus-once-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let id = api
            .create_thread(
                "Signup form".into(),
                "claude".into(),
                None,
                Some(folder.to_string_lossy().into_owned()),
                None,
            )
            .unwrap();
        let key = crate::real::thread_key(id);
        let opened_at = tools::skill_scans();
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        // T14: the "/" list offers the skills, so opening the thread reads the folder once.
        assert_eq!(
            tools::skill_scans() - opened_at,
            1,
            "opening the thread reads the skills folder once for the / list"
        );
        let click = |cx: &mut gpui::VisualTestContext| {
            let (scans, reads) = (
                tools::skill_scans(),
                crate::pages::foundations::composer::model_reads(),
            );
            let menu = view
                .update_in(cx, |_, window, cx| {
                    view::open_add_menu(
                        composer.downgrade(),
                        false,
                        None,
                        Some(nova_kit::overlays::Rect::new(503., 805., 28., 28.)),
                        window,
                        cx,
                    )
                })
                .expect("menu opens");
            // The menu draws a few frames while it is open.
            for _ in 0..3 {
                cx.update(|window, _| window.refresh());
                cx.run_until_parked();
            }
            let skills: Vec<String> = menu.read_with(cx, |m, _| {
                m.entries
                    .iter()
                    .filter_map(|e| match e {
                        nova_kit::overlays::MenuEntry::Item(it) => Some(it.id.to_string()),
                        _ => None,
                    })
                    .collect()
            });
            cx.update(nova_kit::overlays::close);
            (
                tools::skill_scans() - scans,
                crate::pages::foundations::composer::model_reads() - reads,
                skills,
            )
        };
        let (scans, reads, rows) = click(cx);
        assert!(rows.contains(&"skills".to_string()), "{rows:?}");
        assert_eq!(
            (scans, reads),
            (0, 1),
            "the first click finds the skills cached and reads the model list once"
        );
        let (scans, reads, _) = click(cx);
        assert_eq!(
            (scans, reads),
            (0, 1),
            "the next click reads no skill and the model list once"
        );
        // A skill added to the folder is offered on the next click.
        std::thread::sleep(std::time::Duration::from_millis(20));
        skill("notes", "release-notes");
        let (scans, _, _) = click(cx);
        assert_eq!(scans, 1, "a changed folder is read again");
        assert_eq!(
            cx.update(|_, cx| tools::skills(cx)),
            ["code-review", "release-notes"]
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The person's mark drew differently in the sidebar's foot, in the chat and in the header cluster.
    /// All three go through the kit's one call: the same initials and fill, the initials at the same share of the disc
    /// and centred on it (the glyph boxes compared through the real app root).
    #[gpui::test]
    fn the_persons_mark_is_one_mark_in_the_sidebar_a_message_and_the_header_cluster(
        cx: &mut TestAppContext,
    ) {
        init(cx);
        let (nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Channel("site-launch".into()),
                nova_shell::Chrome::Mac,
            )
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        use data::{Item, Who};
        let me = Who::me();
        let ix = cx.update(|_, cx| {
            thread("site-launch", cx)
                .read(cx)
                .model
                .items
                .iter()
                .position(|i| matches!(i, Item::Message { who, .. } if *who == me))
        });
        let ix = ix.expect("the fixture thread has a post of the person's");
        // Contract change (Good Company BRAND.md 10, Nov 19 2026; was a right-hand bubble with no face):
        // a channel is rows, so the person's own post is a row again and its face is the third place the one mark draws.
        assert!(
            cx.debug_bounds(Box::leak(format!("bubble-{ix}").into_boxed_str()))
                .is_none(),
            "the person's post is a row, not a bubble"
        );
        let geometry = |cx: &mut gpui::VisualTestContext, tag: String| {
            let disc = cx
                .debug_bounds(Box::leak(tag.clone().into_boxed_str()))
                .unwrap_or_else(|| panic!("{tag} is drawn"));
            let glyph = cx
                .debug_bounds(Box::leak(format!("{tag}-initials").into_boxed_str()))
                .unwrap_or_else(|| panic!("{tag}'s initials"));
            let d = f32::from(disc.size.height);
            let (dx, dy) = (
                f32::from(glyph.center().x - disc.center().x),
                f32::from(glyph.center().y - disc.center().y),
            );
            (d, f32::from(glyph.size.height) / d, dx, dy)
        };
        let marks = [
            ("profile-disc".to_string(), 28.0),
            ("cluster-mark-0".to_string(), 22.0),
            (format!("msg-mark-{ix}"), 32.0),
        ];
        let got: Vec<(f32, f32, f32, f32)> = marks
            .iter()
            .map(|(tag, _)| geometry(cx, tag.clone()))
            .collect();
        for ((tag, size), (d, share, dx, dy)) in marks.iter().zip(&got) {
            assert_eq!(*d, *size, "{tag}");
            assert!(
                dx.abs() <= 0.5 && dy.abs() <= 0.5,
                "{tag}: the initials sit centred on the disc ({dx}, {dy})"
            );
            let want = nova_kit::marks::Avatar {
                initials: nova_kit::platform::me().initials,
                swatch: 0,
            }
            .font_px(*size)
            .ceil()
                / size;
            assert!(
                (share - want).abs() < 0.001,
                "{tag}: the kit's share of the disc ({share} vs {want})"
            );
        }
        let shares: Vec<f32> = got.iter().map(|g| g.1).collect();
        assert!(
            shares.iter().all(|s| (s - shares[0]).abs() < 0.05),
            "one share of the disc everywhere: {shares:?}"
        );
        // The same initials and fill: the cluster and the post read the person the sidebar reads.
        let (initials, _, fill) = cx.update(|_, cx| nova.read(cx).model.user.clone());
        assert_eq!(
            me,
            Who::Person {
                name: nova_kit::platform::me().name.into(),
                initials: initials.clone(),
                fill
            }
        );
        let cluster = cx.update(|_, cx| {
            thread("site-launch", cx)
                .read(cx)
                .model
                .members
                .as_ref()
                .and_then(|m| m.people.first().cloned())
        });
        assert_eq!(cluster, Some((initials, fill)));
    }

    /// The reaction pills looked iffy. A pill is the kit's chip (the reference chips' height), its emoji
    /// and count centred in it; add-reaction shows on the hovered message only; the picker's right edge is the message's.
    #[gpui::test]
    fn reaction_pills_are_the_kits_chip_and_the_picker_sits_on_the_messages_right_edge(
        cx: &mut TestAppContext,
    ) {
        init(cx);
        stage(Moment::Reactions102r);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view(move |_, _| Holder(view));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        // Priya's post (0) has the person's own pill and another; the Pilot's (2) one.
        let pills: Vec<_> = [(0, 0, "-mine"), (0, 1, ""), (2, 0, "")]
            .iter()
            .map(|(m, i, k)| {
                (
                    *m,
                    *i,
                    cx.debug_bounds(sel(format!("reaction-{m}-{i}{k}")))
                        .unwrap_or_else(|| panic!("pill {m}-{i}{k}")),
                )
            })
            .collect();
        for (m, i, b) in &pills {
            assert_eq!(
                f32::from(b.size.height),
                refs::chip_height(refs::CHIP_TEXT),
                "pill {m}-{i} is the kit's chip height"
            );
            let count = cx
                .debug_bounds(sel(format!("reaction-{m}-{i}-count")))
                .unwrap();
            assert!(
                (f32::from(count.center().y - b.center().y)).abs() <= 0.5,
                "pill {m}-{i}: the count sits centred"
            );
        }
        assert!(
            cx.debug_bounds("react-add-1").is_some(),
            "the hovered post offers add-reaction"
        );
        assert!(
            cx.debug_bounds("react-add-0").is_none(),
            "a post nobody hovers does not"
        );
        // Contract change (Good Company BRAND.md 10, Nov 19 2026; was a right-hand bubble): the person's
        // own post (1) is a row in a channel; the picker's right edge is the row's.
        assert!(
            cx.debug_bounds("bubble-1").is_none(),
            "the person's post is a row"
        );
        let row = cx.debug_bounds("msg-row-1").unwrap();
        let picker = cx
            .debug_bounds("react-picker-1")
            .expect("the picker is open");
        assert!(
            (f32::from(picker.right() - row.right())).abs() <= 1.0,
            "the picker's right edge is the message's: {picker:?} {row:?}"
        );
    }

    /// Times beside prompts (10:44, Shipper 10:51) show only on hover:
    /// no message shows its time at rest; hovering a message's row fades its time in beside its
    /// name, and only its own.
    #[gpui::test]
    fn a_messages_time_shows_only_while_its_row_is_hovered(cx: &mut TestAppContext) {
        init(cx);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view(move |_, _| Holder(view));
        cx.simulate_mouse_move(
            gpui::point(gpui::px(1.), gpui::px(1.)),
            None,
            gpui::Modifiers::none(),
        );
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let rows: Vec<usize> = (0..40)
            .filter(|ix| cx.debug_bounds(sel(format!("msg-row-{ix}"))).is_some())
            .collect();
        assert!(rows.len() >= 2, "the channel has messages: {rows:?}");
        for ix in &rows {
            assert!(
                cx.debug_bounds(sel(format!("msg-time-{ix}"))).is_none(),
                "message {ix}: no time at rest"
            );
        }
        // The first two rows that are wholly on screen: the list sits on the chat box, so its top rows can be scrolled
        // above the window (a shorter tray or chat box moves them), and a hover there lands outside the window.
        let shown: Vec<usize> = rows
            .iter()
            .copied()
            .filter(|ix| cx.debug_bounds(sel(format!("msg-row-{ix}"))).is_some_and(|b| b.top() >= gpui::px(0.)))
            .collect();
        assert!(shown.len() >= 2, "two messages on screen: {shown:?}");
        let (first, other) = (shown[0], shown[1]);
        let row = cx.debug_bounds(sel(format!("msg-row-{first}"))).unwrap();
        cx.simulate_mouse_move(
            gpui::point(row.center().x, row.top() + gpui::px(4.)),
            None,
            gpui::Modifiers::none(),
        );
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(600));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let time = cx
            .debug_bounds(sel(format!("msg-time-{first}")))
            .expect("the hovered message shows its time");
        assert!(
            time.top() >= row.top() && time.bottom() <= row.bottom(),
            "on its row: {time:?} {row:?}"
        );
        assert!(
            cx.debug_bounds(sel(format!("msg-time-{other}"))).is_none(),
            "the others stay without"
        );
    }

    /// 826: each status pill and each status cell of the picker says its status on hover, through the kit's tooltip
    /// ("Seen", "Working", "Done": the tools glyph also means Tools elsewhere). Control: no tooltip before the hover delay.
    /// 102u holds the Pilot's Working tooltip open under its pill.
    #[gpui::test]
    fn the_status_pills_and_picker_cells_say_their_status_on_hover(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Reactions102r);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view(move |_, _| Holder(view));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        // The person's own post (1) is a bubble whose open picker hangs over its pills, so its Working pill's tooltip is
        // checked held open under 102u below (mine on the right).
        let cases = [
            ("reaction-0-0-mine", "Done"),
            ("reaction-0-1", "Seen"),
            ("reaction-2-0", "Seen"),
            ("react-pick-1-0", "Seen"),
            ("react-pick-1-1", "Working"),
            ("react-pick-1-2", "Done"),
        ];
        for (target, tip) in cases {
            cx.simulate_mouse_move(
                gpui::point(gpui::px(1.), gpui::px(1.)),
                None,
                gpui::Modifiers::none(),
            );
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(600));
            cx.run_until_parked();
            let at = cx
                .debug_bounds(target)
                .unwrap_or_else(|| panic!("{target} is drawn"));
            cx.simulate_mouse_move(at.center(), None, gpui::Modifiers::none());
            cx.update(|window, cx| window.draw(cx).clear(cx));
            assert!(
                cx.debug_bounds(sel(format!("tooltip-{tip}"))).is_none(),
                "{target}: no tooltip before the delay"
            );
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(600));
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            assert!(
                cx.debug_bounds(sel(format!("tooltip-{tip}"))).is_some(),
                "{target} says {tip} on hover"
            );
        }
        stage(Moment::StatusTip102u);
        let held = cx.update(|_, cx| thread("site-launch", cx));
        let (_r, cx) = cx.add_window_view(move |_, _| Holder(held));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let pill = cx.debug_bounds("reaction-1-0").expect("the Working pill");
        let tip = cx
            .debug_bounds("reaction-1-0-tip")
            .expect("102u holds its tooltip open");
        assert!(
            tip.top() >= pill.bottom() && (f32::from(tip.left() - pill.left())).abs() <= 1.0,
            "under the pill: {tip:?} {pill:?}"
        );
    }

    /// Whether a source line draws a status dot: the kit's dot or dot pill, or a hand-made round 6 px fill.
    fn draws_a_dot(line: &str) -> bool {
        let l = line.trim_start();
        if l.starts_with("//") || l.starts_with("use ") {
            return false;
        }
        (l.contains("dot(") && !l.contains("CHROME_DOT"))
            || (l.contains("rounded_full()") && l.contains("size(u(6.))"))
    }

    /// Good Company BRAND.md 2 (Nov 19 2026): no status dot anywhere in a thread. Every chat source is read (the set is
    /// the folder, not a hand list) up to its tests; the bot card's window lights say no state and stay.
    #[test]
    fn no_status_dot_is_drawn_in_a_thread() {
        assert!(
            draws_a_dot(&["            .child(", "controls::dot(6., s.ink(&t)))"].concat()),
            "the control: a kit dot is caught"
        );
        assert!(
            draws_a_dot(
                "        .when(working, |d| d.child(div().size(u(6.)).rounded_full().bg(t.ok)))"
            ),
            "the control: a hand-made dot"
        );
        assert!(
            draws_a_dot("    let pill = pill_dot(\"Working\", t.ok_dot, cx);"),
            "the control: a dot pill"
        );
        assert!(!draws_a_dot("    let lights = div().children((0..3).map(|_| dot(CHROME_DOT, t.border_control)));"), "window lights are no state");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/chat");
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                p.extension().is_some_and(|x| x == "rs")
                    && !p.to_string_lossy().ends_with("_tests.rs")
            })
            .collect();
        files.sort();
        assert!(files.len() > 10, "the scan reads the folder: {files:?}");
        let mut hits = Vec::new();
        for f in &files {
            let src = std::fs::read_to_string(f).unwrap();
            for (n, line) in src
                .lines()
                .take_while(|l| !l.contains("#[cfg(test)]"))
                .enumerate()
            {
                if draws_a_dot(line) {
                    hits.push(format!(
                        "{}:{}: {}",
                        f.file_name().unwrap().to_string_lossy(),
                        n + 1,
                        line.trim()
                    ));
                }
            }
        }
        assert!(
            hits.is_empty(),
            "status dots in a thread:\n{}",
            hits.join("\n")
        );
    }

    /// BRAND.md 10 (Nov 19 2026): a direct thread is anchored to the bottom, so its rows end above the notice over the
    /// composer; the demo's "Needs you" line once sat under "Demo thread. No agent runs." (116a).
    #[gpui::test]
    fn a_bottom_anchored_thread_ends_above_the_notice(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Demo116a);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Dm("demo".into()),
                nova_shell::Chrome::Mac,
            )
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let strip = cx
            .debug_bounds("composer-demo-strip")
            .expect("the demo's notice");
        let rows = cx.debug_bounds("thread-rows").expect("the thread's rows");
        assert!(
            rows.bottom() <= strip.top() + gpui::px(0.5),
            "the rows end above the notice: {rows:?} {strip:?}"
        );
    }

    /// #314: the open picker anchors above the message it reacts to (Slack-like), not over its text.
    #[gpui::test]
    fn the_reaction_picker_opens_above_the_message_it_reacts_to(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Reactions102r);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view(move |_, _| Holder(view));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        // Contract change (Good Company BRAND.md 10, Nov 19 2026; was a right-hand bubble): the reacted
        // post (1) is the person's own, a row again in a channel, so the #314 contract is back: above the row, right
        // edges matched, never over its text.
        assert!(
            cx.debug_bounds("bubble-1").is_none(),
            "the person's post is a row"
        );
        let row = cx.debug_bounds("msg-row-1").unwrap();
        let picker = cx
            .debug_bounds("react-picker-1")
            .expect("the picker is open");
        assert!(
            picker.bottom() <= row.top(),
            "the picker is above the message, not over its text: {picker:?} {row:?}"
        );
        assert!(
            (f32::from(picker.right() - row.right())).abs() <= 1.0,
            "its right edge stays the message's: {picker:?} {row:?}"
        );
    }

    /// A DM gets Reply too. A hovered bubble offers Reply, and a reply's sent bubble carries the quoted
    /// line.
    /// Changed contract (686: a DM with one Pilot takes no reactions): add-reaction sat beside Reply and
    /// the picker hung under the bubble; now Reply alone, and no picker even when one is forced open.
    #[gpui::test]
    fn a_dm_bubble_offers_reply_and_no_reactions(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Reactions105r);
        let view = cx.update(|cx| thread("dm:Lead", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        view.update(cx, |v, _| v.reacting = Some(1));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        assert!(
            cx.debug_bounds("reply-1").is_some(),
            "Reply sits beside the hovered DM bubble"
        );
        assert!(
            cx.debug_bounds("react-add-1").is_none(),
            "no add-reaction in a DM with one Pilot"
        );
        assert!(cx.debug_bounds("react-picker-1").is_none(), "and no picker");
        cx.update(|window, cx| view.update(cx, |v, cx| v.start_reply(1, window, cx)));
        let want = cx
            .update(|_, cx| view.read(cx).replying.clone())
            .expect("the quote goes above the composer");
        let composer = cx.update(|_, cx| view.read(cx).composer.clone());
        cx.update(|_, cx| {
            composer.update(cx, |c, cx| {
                c.set_text("Yes, that one", cx);
                c.send(cx);
            })
        });
        cx.run_until_parked();
        let (at, quote) = cx
            .update(|_, cx| {
                let v = view.read(cx);
                v.model
                    .items
                    .iter()
                    .enumerate()
                    .rev()
                    .find_map(|(i, it)| match it {
                        data::Item::Bubble {
                            quote: Some(q),
                            text,
                            ..
                        } if text.as_ref() == "Yes, that one" => Some((i, q.clone())),
                        _ => None,
                    })
            })
            .expect("the sent bubble keeps the quote");
        assert_eq!(quote, want);
        cx.update(|_, cx| {
            view.update(cx, |v, _| {
                v.forced.react_hover = None;
                v.reacting = None;
            })
        });
        cx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_to_end()));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            cx.debug_bounds(sel(format!("quote-{at}"))).is_some(),
            "the bubble draws its quoted line"
        );
    }

    /// 686: a DM with one Pilot draws no reactions and offers none, on its bubbles and on a post (a Pilot's plain
    /// card reads back as an `Item::Message`, drawn on the channel's post path), each hovered with the picker forced
    /// open, though its data holds three reactions; Reply stays. Control: the same view without its Pilot (a DM with a
    /// person) draws them all.
    #[gpui::test]
    fn a_dm_with_one_pilot_draws_no_reactions(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Reactions105r);
        let view = cx.update(|cx| thread("dm:Lead", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        let post = view.update(cx, |v, _| {
            let mut card = data::tool_card(
                Mark::Lead,
                "",
                "Plan checked",
                "Two pages still link to the old domain.",
                &[],
                None,
                None,
                "10:16",
            );
            match &mut card {
                data::Item::Message { reactions, .. } => {
                    *reactions = vec![data::Reaction {
                        emoji: data::REACTIONS[0].into(),
                        count: 1,
                        mine: true,
                        agents: vec![],
                    }]
                }
                other => panic!("a plain card is a post: {other:?}"),
            }
            let mut items = v.model.items.clone();
            items.push(card);
            v.set_items(items);
            v.model.items.len() - 1
        });
        let held = view.read_with(cx, |v, _| {
            assert!(
                v.model.kind == data::Kind::Dm && v.model.pilot.is_some(),
                "a DM with one Pilot"
            );
            v.model
                .items
                .iter()
                .map(|i| match i {
                    data::Item::Bubble { reactions, .. }
                    | data::Item::PilotLine { reactions, .. }
                    | data::Item::Message { reactions, .. } => reactions.len(),
                    _ => 0,
                })
                .sum::<usize>()
        });
        assert_eq!(
            held, 3,
            "the data holds the Pilot's eyes and the person's own two"
        );
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let cases = [
            (
                1,
                vec![
                    "reaction-0-0".to_string(),
                    "reaction-1-0-mine".into(),
                    "react-add-1".into(),
                    "react-picker-1".into(),
                ],
            ),
            (
                post,
                vec![
                    format!("reaction-{post}-0-mine"),
                    format!("react-add-{post}"),
                    format!("react-picker-{post}"),
                ],
            ),
        ];
        for one_pilot in [true, false] {
            if !one_pilot {
                view.update(cx, |v, _| {
                    v.model.pilot = None;
                    let items = v.model.items.clone();
                    v.set_items(items);
                });
            }
            for (ix, drawn) in &cases {
                view.update(cx, |v, _| {
                    v.forced.react_hover = Some(*ix);
                    v.reacting = Some(*ix);
                });
                cx.update(|window, cx| window.draw(cx).clear(cx));
                for s in drawn {
                    let is = cx.debug_bounds(sel(s.clone())).is_some();
                    assert_eq!(
                        is,
                        !one_pilot,
                        "{s} drawn: {is}, in a DM {}",
                        if one_pilot {
                            "with one Pilot"
                        } else {
                            "with a person (the control)"
                        }
                    );
                }
                assert!(
                    cx.debug_bounds(sel(format!("reply-{ix}"))).is_some(),
                    "Reply stays on hovered item {ix}"
                );
            }
        }
    }

    /// Where a bubble's reactions sit (moved here by 686 from the one-Pilot DM's tests): the open picker's
    /// right edge is the bubble's and it hangs under it; the add button slots out beside the bubble (left of the person's,
    /// right of a Pilot's), never over it.
    fn bubble_reactions_sit_beside_and_under(
        cx: &mut gpui::VisualTestContext,
        key: &str,
        ix: usize,
        mine: bool,
    ) {
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let at = |cx: &mut gpui::VisualTestContext, s: String| {
            cx.debug_bounds(sel(s.clone()))
                .unwrap_or_else(|| panic!("{key}: {s} is drawn"))
        };
        let bubble = at(cx, format!("bubble-{ix}"));
        let picker = at(cx, format!("react-picker-{ix}"));
        let add = at(cx, format!("react-add-{ix}"));
        assert!(
            (f32::from(picker.right() - bubble.right())).abs() <= 1.0,
            "{key}: the picker's right edge is the bubble's: {picker:?} {bubble:?}"
        );
        assert!(
            picker.top() >= bubble.bottom(),
            "{key}: it hangs under the bubble: {picker:?} {bubble:?}"
        );
        let beside = if mine {
            add.right() <= bubble.left()
        } else {
            add.left() >= bubble.right()
        };
        assert!(
            beside,
            "{key}: the add button sits beside the bubble, not over it: {add:?} {bubble:?}"
        );
    }

    /// 686: reactions stay where they were: a group chat and a DM with a person draw a bubble's pills, its add button and
    /// its open picker, placed as before (the person's bubble, and a Pilot's in the group). A status emoji draws as the
    /// kit's glyph (the chip's icon size) and any other emoji as itself (a thumbs up a peer or an older pick left is never
    /// dropped).
    #[gpui::test]
    fn reactions_stay_in_a_group_chat_and_a_dm_with_a_person(cx: &mut TestAppContext) {
        init(cx);
        for key in ["dm:group-solo", "dm:Priya Shah"] {
            let view = cx.update(|cx| thread(key, cx));
            let (_root, vcx) = cx.add_window_view({
                let view = view.clone();
                move |_, _| Holder(view)
            });
            let ix = view.update(vcx, |v, _| {
                assert!(
                    v.model.kind == data::Kind::Group || v.model.pilot.is_none(),
                    "{key}: more than one Pilot or none"
                );
                // Groups post the person's messages (triage, Nov 13); a person-DM still bubbles: plant on the first
                // own post either way (a peer's message row draws no reaction pills).
                let ix = v
                    .model
                    .items
                    .iter()
                    .position(|i| match v.model.kind {
                        data::Kind::Group => matches!(
                            i,
                            data::Item::Message {
                                who: data::Who::Person { .. },
                                ..
                            }
                        ),
                        _ => matches!(i, data::Item::Bubble { .. }),
                    })
                    .expect("the person's post");
                let mut items = v.model.items.clone();
                if let data::Item::Bubble { reactions, .. }
                | data::Item::Message { reactions, .. } = &mut items[ix]
                {
                    *reactions = vec![
                        data::Reaction {
                            emoji: "\u{1F440}".into(),
                            count: 1,
                            mine: false,
                            agents: vec![Mark::Lead],
                        },
                        data::Reaction {
                            emoji: "\u{1F44D}".into(),
                            count: 1,
                            mine: true,
                            agents: vec![],
                        },
                    ];
                }
                v.set_items(items);
                v.forced.react_hover = Some(ix);
                v.reacting = Some(ix);
                ix
            });
            vcx.update(|window, cx| window.draw(cx).clear(cx));
            let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
            for s in [
                format!("reaction-{ix}-0"),
                format!("reaction-{ix}-1-mine"),
                format!("react-add-{ix}"),
                format!("react-picker-{ix}"),
            ] {
                assert!(
                    vcx.debug_bounds(sel(s.clone())).is_some(),
                    "{key}: {s} is drawn"
                );
            }
            let eye = vcx
                .debug_bounds(sel(format!("reaction-{ix}-0-emoji")))
                .expect("the eyes' face");
            let thumbs = vcx
                .debug_bounds(sel(format!("reaction-{ix}-1-emoji")))
                .expect("the thumbs up's face");
            assert_eq!(
                f32::from(eye.size.height),
                reactions::STATUS_CHIP.0,
                "{key}: the eyes draw as the seen disc (888)"
            );
            assert!(
                thumbs.size.height > eye.size.height,
                "{key}: a thumbs up draws as itself: {thumbs:?} {eye:?}"
            );
            let mine = view.read_with(vcx, |v, _| matches!(&v.model.items[ix], data::Item::Bubble { .. } | data::Item::Message { who: data::Who::Person { .. }, .. }) && !matches!(&v.model.items[ix], data::Item::Message { who, .. } if !items::is_me(who)));
            // Contract change (BRAND.md 10, Nov 23 2026): a group is bubbles, so its reactions sit by the bubble as a DM's.
            bubble_reactions_sit_beside_and_under(vcx, key, ix, mine);
            // A Pilot's line is a bubble in a group and in a person's DM alike (BRAND.md 10, Nov 23 2026).
            let theirs = view.read_with(vcx, |v, _| {
                v.model.items.iter().position(|i| {
                    matches!(
                        i,
                        data::Item::PilotLine { .. }
                            | data::Item::Message {
                                who: data::Who::Pilot(_),
                                ..
                            }
                    )
                })
            });
            if let Some(c) = theirs {
                view.update(vcx, |v, _| {
                    v.forced.react_hover = Some(c);
                    v.reacting = Some(c);
                });
                vcx.update(|window, cx| window.draw(cx).clear(cx));
                bubble_reactions_sit_beside_and_under(vcx, key, c, false);
            }
            assert_eq!(
                theirs.is_some(),
                key == "dm:group-solo",
                "{key}: the group has a Pilot's post, the DM with a person none"
            );
        }
    }

    /// 686: the channel's picker offers exactly the three statuses Pilots set, each drawn as the kit's glyph (16 px,
    /// under the 17 px emoji's line), and 102r's pills, all three statuses, draw them as glyphs too.
    #[gpui::test]
    fn the_picker_offers_the_three_statuses_as_the_kits_glyphs(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Reactions102r);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view(move |_, _| Holder(view));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        assert!(
            cx.debug_bounds("react-picker-1").is_some(),
            "the picker is open"
        );
        let picks = (0..8)
            .filter(|i| cx.debug_bounds(sel(format!("react-pick-1-{i}"))).is_some())
            .count();
        assert_eq!(
            picks, 3,
            "the picker offers the three statuses and nothing else"
        );
        for i in 0..3 {
            let face = cx
                .debug_bounds(sel(format!("react-pick-1-{i}-emoji")))
                .unwrap_or_else(|| panic!("pick {i}'s face"));
            assert_eq!(
                f32::from(face.size.height),
                reactions::STATUS_PICK.0,
                "pick {i} is the status disc (888)"
            );
        }
        for (m, i, k) in [(0, 0, "-mine"), (0, 1, ""), (1, 0, ""), (2, 0, "")] {
            let face = cx
                .debug_bounds(sel(format!("reaction-{m}-{i}-emoji")))
                .unwrap_or_else(|| panic!("pill {m}-{i}{k}"));
            assert_eq!(
                f32::from(face.size.height),
                reactions::STATUS_CHIP.0,
                "pill {m}-{i}{k} is the status disc (888)"
            );
        }
    }

    /// 888: a Pilot's mark in a reaction pill is optically centred: its ink's centre within 0.5 device px of the pill's
    /// centre line and of the slot the pill gives it, at 1x and 2x. Each status disc sits centred in its pill and picker
    /// cell. Control: the row also holds a plain emoji, which keeps its own face.
    #[gpui::test]
    fn a_pilots_mark_and_the_status_discs_sit_centred_in_their_chips(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Reactions102r);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view(move |_, _| Holder(view));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let mut b = |s: String| {
            cx.debug_bounds(sel(s.clone()))
                .unwrap_or_else(|| panic!("{s} is drawn"))
        };
        let px = |v: gpui::Pixels| f32::from(v);
        for (m, i, who) in [(0, 1, Mark::Lead), (0, 2, Mark::Scout), (1, 0, Mark::Lead)] {
            let (pill, count, mark) = (
                b(format!("reaction-{m}-{i}")),
                b(format!("reaction-{m}-{i}-count")),
                b(format!("reaction-{m}-{i}-agent-0")),
            );
            // The kit paints a mark in a canvas of at least its 14 px floor, from the slot's top left.
            let painted = px(mark.size.height).max(nova_kit::marks::paint::MIN_PX);
            let (dx, dy) = reactions::ink_offset(who, painted);
            // Contract change (just the icon): no frame, so the slot
            // runs from the count's gap to the reaction's own right edge, with no hairline or inset to take off.
            let slot = (
                (px(count.right()) + reactions::PILL_GAP + px(pill.right()) - reactions::PILL_PAD) / 2.,
                px(pill.center().y),
            );
            let face = b(format!("reaction-{m}-{i}-emoji"));
            assert_eq!(px(face.left()), px(pill.left()) + reactions::PILL_PAD, "reaction {m}-{i}: its icon starts the reaction, no inset");
            for s in [1., 2.] {
                let ink = (
                    nova_kit::snap(px(mark.left()), s) + painted / 2. + dx,
                    nova_kit::snap(px(mark.top()), s) + painted / 2. + dy,
                );
                assert!((ink.0 - slot.0).abs() * s <= 0.5 && (ink.1 - slot.1).abs() * s <= 0.5, "pill {m}-{i} at {s}x: ink centre {ink:?}, the slot's {slot:?} (mark {mark:?}, count {count:?}, pill {pill:?}, ink offset {dx} {dy})");
            }
        }
        let cells = (0..4)
            .map(|i| (format!("reaction-0-{i}"), if i == 0 { "-mine" } else { "" }))
            .chain((0..3).map(|i| (format!("react-pick-1-{i}"), "")));
        for (cell, k) in cells {
            let (c, face) = (b(format!("{cell}{k}")), b(format!("{cell}-emoji")));
            assert!(
                (px(face.center().y) - px(c.center().y)).abs() <= 0.5,
                "{cell}: its face sits on the cell's centre line"
            );
        }
        for i in 0..3 {
            assert_eq!(
                px(b(format!("react-pick-1-{i}-emoji")).size.height),
                reactions::STATUS_PICK.0,
                "pick {i} is the status disc"
            );
        }
        assert!(
            px(b("reaction-0-3-emoji".into()).size.height) > reactions::STATUS_CHIP.0,
            "the thumbs up keeps its own face"
        );
    }

    /// A long reply read raw and unstructured, not fluid (Grok Bot's layout is
    /// the target): a Pilot's long structured reply in its chat reads as Markdown (a bold lead, a list) in a bubble no
    /// wider than the reading measure, never the 704 slab that ran across the column. Control: a short reply's bubble
    /// still hugs its words.
    #[gpui::test]
    fn a_pilots_long_reply_reads_as_markdown_at_the_reading_measure(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
        view.update(cx, |v, _| {
            v.set_items(vec![
                data::Item::bubble("Look over the launch page and tell me what is missing."),
                data::Item::line(Mark::Lead, data::STRUCTURED_REPLY),
                data::Item::line(Mark::Lead, "On it."),
            ])
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let long = cx.debug_bounds("bubble-1").expect("the long reply's bubble");
        let short = cx.debug_bounds("bubble-2").expect("the short reply's bubble");
        assert!(f32::from(long.size.width) <= 600.5, "a reading measure (Grok Bot's reads at about 560), not the 704 slab: {long:?}");
        assert!(f32::from(long.size.width) <= items::PILOT_MEASURE + 0.5, "the kit's measure: {long:?}");
        assert!(f32::from(long.size.width) > items::PILOT_MEASURE - 40., "a long reply fills its measure: {long:?}");
        assert!(f32::from(short.size.width) < 120., "control: a short reply hugs its words: {short:?}");
        assert!(cx.debug_bounds("md-list").is_some(), "its points are a list");
    }

    /// Contract change: an answer in the
    /// prompt's shape (core ANSWER_HOW) is no separate card. It drew raw backticks, ran off the column and cut chips out
    /// of its lines; now it is the reply's one Markdown body like every other, its outputs a list, and a page it names
    /// its chip under the words.
    #[gpui::test]
    fn a_pilots_answer_in_the_shape_is_the_one_markdown_body(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        let shaped = "The signup page is live on staging.\nDid: built `signup.html` and ran the checks.\n- https://staging.example.com/signup\n- `signup.html`\n- `cargo test -p signup`\nNext: point the main site at it.";
        let pilot = |text: &str| {
            data::Item::message(data::Who::Pilot(Mark::Lead), "11:42", vec![data::t(text)])
        };
        view.update(cx, |v, _| {
            v.set_items(vec![pilot("Sure, the form is next."), pilot(shaped)])
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        for ix in 0..2 {
            let sel: &'static str = Box::leak(format!("msg-text-{ix}").into_boxed_str());
            assert!(cx.debug_bounds(sel).is_some(), "reply {ix}: its body");
        }
        assert!(cx.debug_bounds("answer-verdict-1").is_none(), "no second renderer");
        assert!(cx.debug_bounds("page-ref-1-0").is_some(), "the page it names is a chip under the words");
        let doc = items::reply_doc(&[data::t(shaped)], &nova_kit::Theme::light());
        let last = |b: &nova_kit::markdown::Block| nova_kit::markdown::Doc(vec![b.clone()]).text().trim().to_string();
        assert!(matches!(doc.0.last(), Some(nova_kit::markdown::Block::Paragraph(_))), "the next step is its own paragraph: {:?}", doc.0);
        assert_eq!(doc.0.last().map(last).as_deref(), Some("Next: point the main site at it."));
    }

    /// Rewritten for the one renderer: an output path too long
    /// for its line lists its last folder, never a cut middle of the path; a short one lists whole.
    #[test]
    fn a_long_output_path_shows_its_tail_never_a_cut() {
        let long = "C:/Users/sam/OneDrive/Documents/_Organized/Projects/LAW TEST/launch-site/";
        assert_eq!(items::output_name(long), "launch-site");
        assert_eq!(items::output_name("src/app.rs"), "src/app.rs");
        let md = items::answer_markdown(&format!("Not built: the write is blocked.\nDid: tried Bash, then Write.\n- {long}\n- src/app.rs\nNext: grant write access.")).expect("the shape");
        assert!(md.contains("- `launch-site`") && md.contains("- `src/app.rs`") && !md.contains("C:/Users"), "{md}");
    }

    /// List items drawn as code. A prose line among an answer's outputs was taken
    /// for a file and wrapped in backticks whole ("Not checked: the running app..."), and a line that opened with a
    /// code word lost that backtick and ended on a stray one ("so I did not run it.`"). A note reads as written.
    #[test]
    fn a_prose_line_among_an_answers_outputs_reads_as_written() {
        let src = "Built a one-page brief.\nDid: read the docs, then built the page.\n- ~/Documents/GitHub/codeforge/README.md\n- `MISSION.md`\n- Not checked: the running app, the brand book, or the open PRs.\n- `codeforge` has its own gate (`cargo test --workspace`, clippy), but I changed nothing in it, so I did not run it.\n- /Users/sam/My Site/index.html\nNext: say so and I'll render it.";
        let doc = items::reply_doc(&[data::t(src)], &nova_kit::Theme::light());
        let list = doc.0.iter().find_map(|b| match b { nova_kit::markdown::Block::List { items, .. } => Some(items), _ => None }).expect("the outputs list");
        let item = |i: usize| match &list[i][0] { nova_kit::markdown::Block::Paragraph(r) => r.clone(), b => panic!("{b:?}") };
        assert!(item(0).iter().all(|r| r.style.code) && item(1).iter().all(|r| r.style.code), "paths stay code: {list:?}");
        let note = item(2);
        assert!(note.iter().all(|r| !r.style.code), "a note is prose, not code: {note:?}");
        let gate = item(3);
        let text: String = gate.iter().map(|r| r.text.as_str()).collect();
        assert!(!text.contains('`'), "no stray backtick: {text}");
        let code: Vec<&str> = gate.iter().filter(|r| r.style.code).map(|r| r.text.as_str()).collect();
        assert_eq!(code, ["codeforge", "cargo test --workspace"], "{gate:?}");
        assert!(item(4).iter().all(|r| r.style.code), "a path with a space is still a path: {:?}", item(4));
    }

    /// An open run's finished steps read on the working line's size (14), so "Worked for", its
    /// steps and the body are one ramp; they were 13.
    #[gpui::test]
    fn a_finished_step_reads_on_the_working_lines_size(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        let step = |text: &str, glyph: &'static str| data::Step { glyph, text: text.to_string().into(), meta: None, running: false, failed: false, opens: None, call: None };
        let run = data::Item::Activity {
            mark: Mark::Lead,
            verb: "Worked".into(),
            duration: "1m".into(),
            steps: vec![step("Read src/app.rs", "file"), step("Searched the docs", "search")],
            closing: None,
            collapsed: false,
            turn: None,
        };
        view.update(cx, |v, _| v.set_items(vec![run]));
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        for text in ["Read src/app.rs", "Searched the docs"] {
            let sel: &'static str = Box::leak(format!("step-words-{text}").into_boxed_str());
            let w = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{text}: its words are drawn"));
            let want = cx.update(|win, _| nova_kit::typeface::text_width(text, items::STEP_WORDS, win));
            assert!((f32::from(w.size.width) - want).abs() < 1.0, "{text}: at the working line's 14: {w:?} vs {want}");
        }
        assert_eq!(items::STEP_WORDS.size, items::WORK_ROLE.size, "one size with Worked for");
    }

    /// Opening a "Worked" row drew a whole HTML heredoc over the messages around it. A command
    /// step's text holds its newlines; the row is one line high, so the rest bled over what stood below. Every step is one
    /// line, in order, and the rows around the open run keep clear of it.
    #[gpui::test]
    fn an_opened_work_row_with_a_long_command_overlaps_nothing(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        let heredoc = format!(
            "Ran /bin/bash -lc \"cat > tree-drawing.html <<'EOF'\n<!doctype html>\n<html lang=\"en\">\n<head>\n{}</head>\nEOF\"",
            "  <style>\n    body { display: grid; min-height: 100vh; }\n  </style>\n".repeat(30)
        );
        let step = |text: &str, glyph: &'static str| data::Step { glyph, text: text.to_string().into(), meta: None, running: false, failed: false, opens: None, call: None };
        let items = vec![
            data::Item::message(data::Who::Pilot(Mark::Lead), "11:40", vec![data::t("The project already has a small tree drawing.")]),
            data::Item::Activity {
                mark: Mark::Lead,
                verb: "Worked".into(),
                duration: "23s".into(),
                steps: vec![step("Used thread_child", "wrench"), step(&heredoc, "play"), step("Used workspace", "wrench")],
                closing: None,
                collapsed: false,
                turn: None,
            },
            data::Item::message(data::Who::Pilot(Mark::Lead), "11:41", vec![data::t("Started a coding thread.")]),
        ];
        view.update(cx, |v, _| v.set_items(items));
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let before = cx.debug_bounds("msg-row-0").expect("the message above");
        let after = cx.debug_bounds("msg-row-2").expect("the message below");
        let mut tops = Vec::new();
        for text in ["Used thread_child", heredoc.as_str(), "Used workspace"] {
            let g = cx.debug_bounds(sel(format!("step-glyph-{text}"))).unwrap_or_else(|| panic!("{text:.20}: its icon"));
            let w = cx.debug_bounds(sel(format!("step-words-{text}"))).unwrap_or_else(|| panic!("{text:.20}: its words"));
            assert!(f32::from(w.size.height) <= items::WORK_LINE_H + 1.0, "{text:.20}: one line, not {:?}", w.size);
            assert!(w.bottom() <= g.bottom() + gpui::px(items::WORK_LINE_H), "{text:.20}: inside its row");
            assert!(g.top() >= before.bottom(), "{text:.20}: under the message above");
            assert!(w.bottom() <= after.top(), "{text:.20}: above the message below ({w:?} vs {after:?})");
            tops.push((g.top(), w.bottom()));
        }
        for pair in tops.windows(2) {
            assert!(pair[0].1 <= pair[1].0, "a step ends before the next starts: {pair:?}");
        }
    }

    /// One reader of `thread://child` feeds both the Details row and the Worked row's step that opened the thread.
    #[gpui::test]
    fn one_child_pulse_feeds_the_details_row_and_the_worked_rows_step(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        let step = data::Step { glyph: "arrow-right", text: "Opened a sub-thread".into(), meta: None, running: false, failed: false, opens: Some(7), call: None };
        view.update(cx, |v, _| {
            v.set_items(vec![data::Item::Activity { mark: Mark::Lead, verb: "worked".into(), duration: "9s".into(), steps: vec![step], closing: None, collapsed: false, turn: None }])
        });
        view.update(cx, |v, cx| v.child_pulse(&serde_json::json!({"parent": 1, "thread_id": 7, "state": "running", "step": {"kind": "term", "label": "Ran", "target": "cargo test"}}), cx));
        let (live, meta) = view.read_with(cx, |v, _| {
            let meta = match &v.model.items[0] {
                data::Item::Activity { steps, .. } => steps[0].meta.as_ref().map(|m| m.to_string()),
                _ => None,
            };
            (v.details_live.get(&7).cloned(), meta)
        });
        assert_eq!(live.map(|l| l.1.map(|s| s.to_string())), Some(Some("Ran".to_string())), "the Details row has the child's last step");
        assert_eq!(meta.as_deref(), Some("Ran cargo test"), "the Worked row's step has it too");
    }

    /// "Opened a sub-thread" sat in the Worked row with nothing to press. A step that opened a
    /// thread is a pressable row in a coding thread and in a Pilot chat alike, and it leads to that thread.
    #[gpui::test]
    fn an_opened_sub_thread_step_is_pressable_and_leads_to_its_thread(cx: &mut TestAppContext) {
        init(cx);
        for coding in [true, false] {
            let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
            let step = |text: &str, opens: Option<i64>| data::Step { glyph: "arrow-right", text: text.to_string().into(), meta: None, running: false, failed: false, opens, call: None };
            view.update(cx, |v, _| {
                v.coding = coding;
                v.set_items(vec![data::Item::Activity {
                    mark: Mark::Lead,
                    verb: "Worked".into(),
                    duration: "23s".into(),
                    steps: vec![step("Opened a sub-thread", Some(77)), step("Used workspace", None)],
                    closing: None,
                    // The run stands open in both, as the person opened it. Contract change (DECISIONS, Coding
                    // thread: "'Worked for Xs' collapsed"): a coding thread's runs start closed too, so the flag
                    // reads the other way only where the person's Steps choice opens runs (it read `coding`).
                    collapsed: crate::pages::settings::appearance::steps_open(coding),
                    turn: None,
                }])
            });
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
            // Contract change (T3 Code's work log): a coding thread's tool steps in a row are one
            // group row, "Performed 2 other actions", that opens on them; the person opens it first.
            if coding {
                let group = cx.debug_bounds("step-group-0-0").expect("coding: the two steps are one group row");
                cx.simulate_click(group.center(), gpui::Modifiers::none());
                // The run's box grows to it on the kit's size motion: one frame starts it, then it runs out.
                cx.update(|window, cx| window.draw(cx).clear(cx));
                nova_kit::motion::run_out();
                for _ in 0..2 {
                    cx.update(|window, cx| window.draw(cx).clear(cx));
                }
            }
            assert!(cx.debug_bounds("step-open-Opened a sub-thread").is_some(), "coding={coding}: the sub-thread step is a row you press");
            assert!(cx.debug_bounds("step-open-Used workspace").is_none(), "coding={coding}: a plain step is not");
        }
        let mut m = data::Fixtures.thread("site-launch");
        m.real = Some(Default::default());
        if let Some(r) = m.real.as_mut() {
            r.thread_id = Some(5);
        }
        assert!(
            matches!(items::link_route(items::Link::Replies(Some(77)), &m, false), Some(nova_shell::Route::Thread(..))),
            "it opens the sub-thread beside its parent"
        );
    }

    /// The tools chip and the attached-file clip looked iffy: one thin chip for every reference. A tool
    /// chip and a file chip in a message, the draft's chip and the same tool on a goal step are one line thin, the same
    /// height, and the same tool reads the same width in the message and on the step.
    /// A coding thread's messages and chat box take a wider column than a channel's (T3 Code's 46rem),
    /// still centred; a channel keeps the reading column.
    #[gpui::test]
    fn a_coding_threads_column_and_chat_box_are_wider_and_centred(cx: &mut TestAppContext) {
        use nova_kit::units::{CHAT_COLUMN, CODING_COLUMN};
        struct Root(Entity<ThreadView>);
        impl gpui::Render for Root {
            fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
                div().size_full().child(self.0.clone())
            }
        }
        init(cx);
        let key = crate::pages::surfaces::SAMPLE_THREAD;
        let (_root, cx) = cx.add_window_view(|_, cx| {
            let v = thread(key, cx);
            coding(key, None, false, cx);
            Root(v)
        });
        cx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let (col, boxed) = (cx.debug_bounds("composer-column").unwrap(), cx.debug_bounds(Box::leak(format!("composer-{key}-box").into_boxed_str())).unwrap());
        assert_eq!(f32::from(col.size.width), CODING_COLUMN, "the coding column: {col:?}");
        assert_eq!(f32::from(boxed.size.width), CODING_COLUMN, "the chat box fills it: {boxed:?}");
        // Contract change (the run card floats at a coding thread's right; the
        // column stays centred wherever its gutter holds the card, and moves left only as far as the card needs). At
        // 1400 the gutter is 260, short of the card's room, so the column keeps its width and stands clear of the card.
        // Contract change (the card opens from the side panel's Context row; at rest its rows stand where it stood, in
        // the same room): the column stands clear of the rows.
        let card = cx.debug_bounds("side-list").expect("the side panel's rows");
        assert!(f32::from(card.left() - col.right()) >= crate::chat::obs::CARD_GAP - 0.5, "clear of the rows: {col:?} {card:?}");
        // The card's room is read from the page beside the sidebar (`side::page_w`): at 1800 its gutter holds the card.
        cx.simulate_resize(gpui::size(gpui::px(1800.), gpui::px(900.)));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let col = cx.debug_bounds("composer-column").unwrap();
        assert_eq!(f32::from(col.size.width), CODING_COLUMN, "the coding column at 1800: {col:?}");
        assert!((f32::from(col.center().x) - 900.).abs() <= 1.0, "centred where the gutter holds the card: {col:?}");
        let (_v, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        cx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let col = cx.debug_bounds("composer-column").unwrap();
        assert_eq!(f32::from(col.size.width), CHAT_COLUMN, "a channel keeps the reading column: {col:?}");
    }

    /// With its pane shut, the sample coding thread (201) reads in the coding column, not a fixed box.
    #[gpui::test]
    fn the_sample_coding_thread_with_its_pane_shut_reads_in_the_coding_column(cx: &mut TestAppContext) {
        init(cx);
        let route = crate::pages::surfaces::scene_route("changes");
        let (_, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
        cx.run_until_parked();
        let close = cx.debug_bounds("pane-close").expect("the pane is open");
        cx.simulate_click(close.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("pane-close").is_none(), "the pane is shut");
        // Contract change (the run card floats at a coding thread's right and puts away to its rail):
        // beside the card the reference window's column gives the card its room; put away, the thread reads in the
        // coding column.
        // Contract change (the card opens from the side panel's Context row, and the header's panel toggle hides the
        // panel): the column stands clear of the rows at rest; hidden, the thread reads in the coding column.
        let (col, card) = (cx.debug_bounds("composer-column").unwrap(), cx.debug_bounds("side-list").expect("the side panel's rows"));
        assert!(f32::from(card.left() - col.right()) >= crate::chat::obs::CARD_GAP - 0.5, "the column clear of the rows: {col:?} {card:?}");
        let away = cx.debug_bounds("hdr-side").expect("the header's panel toggle");
        cx.simulate_click(away.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let col = cx.debug_bounds("composer-column").unwrap();
        assert_eq!(f32::from(col.size.width), nova_kit::units::CODING_COLUMN, "the coding column: {col:?}");
    }

    /// UI lane, Nov 23 (201): a person's long bubble, the replies' prose and their "Worked for" line start on one left
    /// edge; the bubble sat 8 px in, behind its reaction button's anchor.
    #[gpui::test]
    fn a_coding_threads_bubbles_prose_and_work_lines_share_one_left_edge(cx: &mut TestAppContext) {
        init(cx);
        let route = crate::pages::surfaces::scene_route("changes");
        let (_, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
        cx.run_until_parked();
        let mut lefts = Vec::new();
        for ix in 0..40 {
            for p in ["bubble-", "msg-text-", "work-row-"] {
                let s: &'static str = Box::leak(format!("{p}{ix}").into_boxed_str());
                if let Some(b) = cx.debug_bounds(s) {
                    lefts.push((s, f32::from(b.left()), f32::from(b.size.width)));
                }
            }
        }
        for kind in ["bubble-", "msg-text-", "work-row-"] {
            assert!(lefts.iter().any(|(s, ..)| s.starts_with(kind)), "the sample draws a {kind}: {lefts:?}");
        }
        // Every bubble wide enough to reach the left starts where the prose does; short ones sit right, as T3's do.
        let edge = lefts.iter().find(|(s, ..)| s.starts_with("msg-text-")).unwrap().1;
        let widest = lefts.iter().map(|l| l.2).fold(0.0, f32::max);
        for (s, left, w) in &lefts {
            if !s.starts_with("bubble-") || *w >= widest - 9.0 {
                assert!((left - edge).abs() < 0.5, "{s} starts at {left}, the prose at {edge}: {lefts:?}");
            }
        }
    }

    /// In a coding thread the working row wore the Pilot's face (the Pilot chat's mark), and a
    /// plain answer's hover buttons sat on its prose at the right edge. A coding thread has no Pilot face; the buttons
    /// hang under the answer's last line, never over its words.
    #[gpui::test]
    fn a_coding_thread_shows_no_pilot_face_and_its_hover_buttons_sit_under_the_answer(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread(crate::pages::surfaces::SAMPLE_THREAD), cx));
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        let answer = "The parser now reads the whole header before it decides, so a long first line no longer stops it halfway. ".repeat(4);
        let items = |thinking: bool| {
            let mut v = vec![
                data::Item::bubble("fix the parser"),
                data::Item::message(data::Who::Pilot(Mark::Lead), "11:40", vec![data::t(&answer)]),
                data::Item::bubble("thanks, and the tests?"),
            ];
            if thinking {
                v.push(data::thinking_105());
            }
            v
        };
        // Control: the Pilot chat and the channel keep the face on the live row.
        view.update(cx, |v, _| v.set_items(items(true)));
        draw(cx);
        assert!(cx.debug_bounds("live-face").is_some() || cx.debug_bounds("dm-thinking-face-3").is_some(), "control: a channel's live row has the Pilot's face");
        view.update(cx, |v, cx| {
            v.coding = true;
            v.forced.react_hover = Some(1);
            cx.notify();
        });
        draw(cx);
        assert!(cx.debug_bounds("live-face").is_none() && cx.debug_bounds("dm-thinking-face-3").is_none(), "no Pilot face in a coding thread");
        assert!(cx.debug_bounds("live-label").is_some(), "the working line itself stays");
        let text = cx.debug_bounds("msg-text-1").expect("the answer's words");
        let row = cx.debug_bounds("msg-row-1").expect("the answer's row");
        let copy = cx.debug_bounds("copy-1").expect("its copy button, hovered");
        let next = cx.debug_bounds("bubble-2").expect("the person's next message");
        assert!(copy.top() >= text.bottom(), "the buttons sit under the words, not over them: {copy:?} vs {text:?}");
        assert!(copy.bottom() <= next.top(), "and clear of the next row: {copy:?} vs {next:?}");
        assert!(copy.left() >= row.left() && copy.left() < text.left() + gpui::px(40.), "at the left, in the column: {copy:?} vs {row:?}");
    }

    /// The chip a reply's page link becomes draws in the Pilot chat under the words, and is a button.
    #[gpui::test]
    fn a_page_link_in_a_pilot_answer_draws_as_a_chip_under_its_words(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
        view.update(cx, |v, _| v.set_items(vec![data::Item::bubble("make me a page"), data::Item::line(Mark::Lead, "Open [the tree drawing](tree-drawing.html). It is in the Pages view.")]));
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let words = cx.debug_bounds("line-1").or_else(|| cx.debug_bounds("bubble-1")).expect("the answer");
        let chips = cx.debug_bounds("page-refs-1").expect("the page chip row under the words");
        assert!(chips.top() >= words.top() && f32::from(chips.size.height) > 0., "{chips:?} vs {words:?}");
        assert!(cx.debug_bounds("page-ref-1-0").is_some(), "the chip itself");
    }

    #[gpui::test]
    fn a_coding_thread_with_one_pilot_reads_as_a_one_to_one_chat(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) = cx.add_window_view(|_, cx| {
            ThreadView::new(data::Fixtures.thread(crate::pages::surfaces::SAMPLE_THREAD), cx)
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let replies: Vec<usize> = view.read_with(cx, |v, _| {
            v.model.items.iter().enumerate().filter(|(_, i)| matches!(i, data::Item::Message { who: data::Who::Pilot(_), .. })).map(|(ix, _)| ix).collect()
        });
        assert!(!replies.is_empty(), "control: the thread has the Pilot's replies");
        let named = |cx: &mut gpui::VisualTestContext| replies.iter().filter(|ix| cx.debug_bounds(sel(format!("msg-name-{ix}"))).is_some()).count();
        let shown = |cx: &mut gpui::VisualTestContext| replies.iter().filter(|ix| cx.debug_bounds(sel(format!("msg-text-{ix}"))).is_some()).count();

        // Not a coding thread: every reply keeps its name line.
        draw(cx);
        // A reply that continues its speaker's run shows no name in any thread, so the control asks only for names.
        let (n, s) = (named(cx), shown(cx));
        assert!(s > 0 && n > 0, "a channel's posts keep their names: {n} named of {s}");

        // A coding thread with one Pilot: the replies are their work and their words, no name over them.
        view.update(cx, |v, cx| {
            v.coding = true;
            cx.notify();
        });
        draw(cx);
        assert_eq!(named(cx), 0, "a 1:1 coding thread names no one");
        assert!(shown(cx) > 0, "the replies still draw their words");

        // A second Pilot speaks: every reply is named again.
        view.update(cx, |v, cx| {
            let mut other = v.model.items[replies[0]].clone();
            if let data::Item::Message { who, .. } = &mut other {
                *who = data::Who::Pilot(Mark::Scout);
            }
            v.model.items.push(other);
            cx.notify();
        });
        draw(cx);
        let (n, s) = (named(cx), shown(cx));
        assert!(s > 0 && n > 0, "two voices: names come back: {n} named of {s}");
    }

    #[gpui::test]
    fn the_tool_chip_and_the_file_chip_share_one_thin_style_in_a_message_a_step_and_the_draft(
        cx: &mut TestAppContext,
    ) {
        init(cx);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        view.update(cx, |v, cx| {
            v.set_items(data::items_inline());
            v.composer.update(cx, |c, cx| {
                c.stage(
                    "Compare the header against [[+checklist.csv]] ",
                    &[],
                    None,
                    cx,
                )
            });
        });
        let ix = view.read_with(cx, |v, _| {
            v.model.items.iter().position(|i| matches!(i, data::Item::Message { body, .. } if body.iter().any(|s| matches!(s, data::Span::Text(t) if t.contains("[[search:Research]]"))))).expect("the message with chips")
        });
        view.update(cx, |v, _| {
            v.model.goal = Some(data::Goal {
                title: "Signup flows".into(),
                steps: vec![data::GoalStep {
                    title: "[[search:Research]] the flows".into(),
                    owner: "Lead".into(),
                    face: nova_kit::controls::composer::Face::Mark(Mark::Lead),
                    state: data::StepState::Waiting,
                }],
                queue: vec![],
                paused: false,
            });
            // Contract change: a channel draws no goal bar, so the step stands on a chat of turns.
            v.turns = true;
            v.tray_open = true;
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let tool = cx
            .debug_bounds(sel(format!("ref-{ix}-0-tool")))
            .expect("the message's tool chip");
        let file = cx
            .debug_bounds(sel(format!("ref-{ix}-1-file")))
            .expect("the message's file chip");
        let step = cx
            .debug_bounds("ref-chip-Research")
            .expect("the step's tool chip");
        let draft = cx
            .debug_bounds("text-atom-0")
            .expect("the draft's file chip");
        let h = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.size.height);
        let w = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.size.width);
        assert_eq!(
            (h(tool), h(file), h(step), h(draft)),
            (22., 22., 22., 22.),
            "one line thin, one height"
        );
        assert!(
            (w(tool) - w(step)).abs() < 1.0,
            "the same tool, the same chip: {} in the message, {} on the step",
            w(tool),
            w(step)
        );
    }

    /// Pilots can be added in any thread or channel: the list of who is in a
    /// channel ends with the way to bring someone in, and pressing it opens the add menu in the list's place.
    #[gpui::test]
    fn the_member_list_ends_with_add_and_it_opens_the_add_menu(cx: &mut TestAppContext) {
        init(cx);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Channel("site-launch".into()),
                nova_shell::Chrome::Mac,
            )
        });
        cx.run_until_parked();
        let press = |cx: &mut gpui::VisualTestContext, sel: &'static str| {
            let b = cx
                .debug_bounds(sel)
                .unwrap_or_else(|| panic!("{sel} is not drawn"));
            cx.simulate_click(b.center(), gpui::Modifiers::none());
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
        };
        press(cx, "hdr-members");
        assert!(
            cx.update(|_, cx| nova_kit::overlays::is_open("hdr-members-menu", cx)),
            "the member list opens"
        );
        let (first, add) = (
            cx.debug_bounds("hdr-members-menu-member-0")
                .expect("the first member"),
            cx.debug_bounds("hdr-members-menu-member-add")
                .expect("the Add row"),
        );
        assert!(
            add.top() > first.bottom(),
            "Add comes after who is here: {add:?} {first:?}"
        );
        assert_eq!(ADD_SOMEONE, "Add a Pilot or agent");
        press(cx, "hdr-members-menu-member-add");
        assert!(
            cx.update(|_, cx| nova_kit::overlays::is_open("hdr-add-menu", cx)),
            "the add menu opens"
        );
        assert!(
            !cx.update(|_, cx| nova_kit::overlays::is_open("hdr-members-menu", cx)),
            "in the member list's place"
        );
        assert!(
            cx.debug_bounds("hdr-add-menu-add-new-pilot").is_some(),
            "and offers New Pilot"
        );
        assert!(
            cx.debug_bounds("hdr-add-menu-add-mate:scout").is_none()
                && cx.debug_bounds("hdr-add-menu-add-mate:reviewer").is_some(),
            "Scout is in the channel already; Reviewer can join"
        );
    }

    /// The skills and tools used in the chat are rounded:
    /// a chip is a full pill in a message and in the draft, as BRAND.md asks of every chip. And at any width the comma
    /// after a chip stays on the chip's line: it never starts the next line alone.
    #[gpui::test]
    fn chips_are_full_pills_and_a_comma_stays_on_its_chips_line(cx: &mut TestAppContext) {
        use gpui::{px, size};
        for (file, src, frame) in [
            (
                "chat/refs.rs",
                include_str!("refs.rs"),
                "pub(crate) fn chip_frame",
            ),
            (
                "kit text_atoms.rs",
                include_str!("../../../kit/src/controls/text_atoms.rs"),
                "pub(crate) fn chip\u{28}",
            ),
        ] {
            let body = &src[src.find(frame).unwrap_or_else(|| panic!("{file}: {frame}"))..];
            // The function's closing brace at column 0, spelled by its code so this file's braces stay balanced for the size guard.
            let end = format!("\n{}\n", '\u{7d}');
            let body = &body[..body.find(&end).expect("the function ends")];
            assert!(
                body.contains(".rounded_full()") && !body.contains(".rounded(u("),
                "{file}: the chip is a full pill, with no corner radius of its own"
            );
        }
        init(cx);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        view.update(cx, |v, _| v.set_items(data::items_inline()));
        let ix = view.read_with(cx, |v, _| {
            v.model.items.iter().position(|i| matches!(i, data::Item::Message { body, .. } if body.iter().any(|s| matches!(s, data::Span::Text(t) if t.contains("[[search:Research]]"))))).expect("the message with chips")
        });
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let mut wrapped = false;
        for w in (560..=1300).step_by(20) {
            cx.simulate_resize(size(px(w as f32), px(700.)));
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let glued = cx
                .debug_bounds(sel(format!("ref-glued-{ix}")))
                .unwrap_or_else(|| panic!("at {w} the chip before the comma has it glued on"));
            let chip = ["tool", "skill", "file", "other"]
                .iter()
                .find_map(|k| cx.debug_bounds(sel(format!("ref-{ix}-2-{k}"))))
                .expect("the chip before the comma");
            assert!(
                glued.left() <= chip.left()
                    && glued.right() > chip.right()
                    && glued.top() <= chip.top()
                    && glued.bottom() >= chip.bottom(),
                "at {w} the comma sits right of its chip on one line: {glued:?} {chip:?}"
            );
            let first = cx
                .debug_bounds(sel(format!("ref-{ix}-0-tool")))
                .expect("the first chip");
            wrapped |= chip.top() > first.top();
        }
        assert!(
            wrapped,
            "the control: some width wrapped the chip to a second line"
        );
    }

    /// Reply on the sample screens: the quote goes above the composer and the sent post carries it.
    #[gpui::test]
    fn a_reply_in_a_channel_sends_a_post_with_the_quoted_line(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        view.update(cx, |v, _| v.set_items(data::items_inline()));
        let ix = view.read_with(cx, |v, _| {
            v.model
                .items
                .iter()
                .rposition(|i| {
                    matches!(
                        i,
                        data::Item::Message {
                            who: data::Who::Pilot(_),
                            ..
                        }
                    )
                })
                .unwrap()
        });
        view.update_in(cx, |v, window, cx| v.start_reply(ix, window, cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text("Start with the waitlist", cx);
            c.send(cx);
        });
        cx.run_until_parked();
        let q = view.read_with(cx, |v, _| {
            v.model.items.iter().rev().find_map(|i| match i {
                data::Item::Message { quote: Some(q), .. } => {
                    Some((q.name.to_string(), q.text.to_string()))
                }
                _ => None,
            })
        });
        assert_eq!(
            q,
            Some(("Lead".into(), "On it. Reading the plan first.".into()))
        );
        assert!(view.read_with(cx, |v, _| v.replying.is_none()));
    }

    #[test]
    fn the_skills_list_is_the_folder_the_agents_read() {
        let home = std::env::temp_dir().join(format!("conv6-skills-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for (dir, body) in [
            (
                "review",
                "---
name: code-review
description: Read a diff
---
",
            ),
            (
                "notes", "# Notes
",
            ),
        ] {
            let d = home.join(".claude").join("skills").join(dir);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("SKILL.md"), body).unwrap();
        }
        let off = home.join(".claude").join("skills-off").join("old");
        std::fs::create_dir_all(&off).unwrap();
        std::fs::write(
            off.join("SKILL.md"),
            "---
name: old
---
",
        )
        .unwrap();
        let got = tools::skills_in(&home);
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(
            got,
            ["code-review", "notes"],
            "a skill by its name, else its folder; a switched-off one is not offered"
        );
    }

    #[gpui::test]
    fn question_card_answers_continue_the_turn(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Question106);
        let v = cx.update(|cx| thread("dm:Lead", cx));
        cx.update(|cx| {
            v.update(cx, |v, cx| {
                // The suggested option is the standing pick — Send takes it with no
                // explicit click; the empty-radio dead end is gone.
                v.send_answer(1, cx);
                assert!(matches!(&v.model.items[1], data::Item::PilotLine { question: Some(q), .. } if q.picked == Some(1)), "Send takes the suggestion");
                assert!(matches!(&v.model.items[2], data::Item::Bubble { text, .. } if text.as_ref() == "Email and name"));
                assert!(matches!(v.model.items.last(), Some(data::Item::Thinking { .. })), "the turn resumes: {:?}", v.model.items);
                // An explicit pick still wins on a fresh card — and the pick alone still sends nothing.
                v.set_items(vec![data::Item::PilotLine { mark: Mark::Lead, text: "".into(), citations: vec![], question: Some(data::question_106()), id: None, reactions: vec![] }]);
                v.answer(0, 2, cx);
                assert!(matches!(&v.model.items[0], data::Item::PilotLine { question: Some(q), .. } if q.picked.is_none()), "a pick alone sends nothing");
                v.send_answer(0, cx);
                assert!(matches!(&v.model.items[0], data::Item::PilotLine { question: Some(q), .. } if q.picked == Some(2)));
                assert!(matches!(&v.model.items[1], data::Item::Bubble { text, .. } if text.as_ref() == "Email, name and company"));
            })
        });
        // Contract change: no card offers Reply in thread (it only prefilled the chat box with the
        // Pilot's name); the message's hover has the real one, so that half of this test is gone.
    }

    /// In a DM the post that asks drew a 20 px mark in a 36 px column while the bubbles drew 26 in 40, so
    /// one speaker read as two. A DM post with a card keeps the bubbles' face and column.
    #[gpui::test]
    fn a_dm_post_with_a_card_wears_the_bubbles_face(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Question106);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Dm("Lead".into()),
                nova_shell::Chrome::Mac,
            )
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        // Changed contract (the question pops up above the chat box): the asking post's card waits in
        // the dock. Contract change (was the Pilot's 20 px face on the docked card): the Ask tray is
        // part of the chat box and draws no face; the top bar names the Pilot.
        assert!(
            cx.debug_bounds("question-dock").is_some(),
            "an open question waits in the dock"
        );
        assert!(
            cx.debug_bounds("dock-face").is_none() && cx.debug_bounds("post-face").is_none(),
            "no face on the tray or beside it"
        );
    }

    #[gpui::test]
    fn question_card_choices_take_the_keyboard(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Question106);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
        put(
            &view,
            vec![data::Item::PilotLine {
                mark: Mark::Scout,
                text: "".into(),
                citations: vec![],
                question: Some(data::question_106()),
                id: None,
                reactions: vec![],
            }],
            cx,
        );
        // #1079: Tab reaches a choice and Enter picks it like a click (the click is the key's release).
        let h = cx.update(|_, cx| items::q_opt_focus("q-0-1", cx));
        let mut tabs = 0;
        while cx.update(|window, cx| window.focused(cx)) != Some(h.clone()) && tabs < 200 {
            cx.update(|window, cx| window.focus_next(cx));
            cx.run_until_parked();
            tabs += 1;
        }
        assert!(tabs < 200, "Tab reaches a choice row");
        cx.simulate_keystrokes("enter");
        cx.update(|window, cx| {
            let enter = gpui::Keystroke::parse("enter").unwrap();
            window.dispatch_event(
                gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke: enter }),
                cx,
            );
        });
        cx.run_until_parked();
        view.update(cx, |v, _| {
            assert_eq!(
                v.answers.get(&0),
                Some(&1),
                "Enter on a focused choice picks it like a click"
            );
        });
    }

    #[gpui::test]
    fn question_card_continue_and_skip_still_post(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Question106);
        let v = cx.update(|cx| thread("dm:Lead", cx));
        cx.update(|cx| {
            v.update(cx, |v, cx| {
                v.continue_question(1, false, cx);
                assert!(matches!(&v.model.items[1], data::Item::PilotLine { question: Some(q), .. } if q.picked.is_none()), "Continue needs a choice");
                v.answer(1, 1, cx);
                v.continue_question(1, false, cx);
                assert!(matches!(&v.model.items[1], data::Item::PilotLine { question: Some(q), .. } if q.picked == Some(1)));
                assert!(matches!(&v.model.items[2], data::Item::Bubble { text, .. } if text.as_ref() == "Email and name"));
            })
        });
    }

    fn put(
        view: &gpui::Entity<ThreadView>,
        items: Vec<data::Item>,
        cx: &mut gpui::VisualTestContext,
    ) {
        view.update(cx, |v, cx| {
            v.set_items(items);
            cx.notify();
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn an_answered_question_card_minimizes_to_its_answer(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
        put(&view, data::items_106(), cx);
        cx.run_until_parked();
        // Contract change (was the card's foot with Send): the Ask tray asks with its rows alone.
        assert!(cx.debug_bounds("q-opt-1-0").is_some() && cx.debug_bounds("q-foot-1").is_none(), "the open tray asks, with no foot");
        assert!(
            cx.debug_bounds("q-answer-1").is_none(),
            "nothing answered yet"
        );
        // Changed contract: an open question waits in the dock above the composer, not the timeline.
        let dock = cx
            .debug_bounds("question-dock")
            .expect("the open card waits in the dock");
        let open = cx.debug_bounds("q-card-1").expect("the card");
        assert!(
            dock.contains(&open.origin) && open.bottom() <= dock.bottom() + gpui::px(1.),
            "the card is in the dock: {open:?} {dock:?}"
        );
        view.update(cx, |v, cx| {
            v.answer(1, 1, cx);
            v.send_answer(1, cx);
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("q-foot-1").is_none(),
            "Send is gone once answered"
        );
        view.read_with(cx, |v, _| assert!(matches!(&v.model.items[1], data::Item::PilotLine { question: Some(q), .. } if q.picked == Some(1)), "the answer is Email and name"));
        let line = cx
            .debug_bounds("q-answer-1")
            .expect("the card minimized to its answer");
        let card = cx.debug_bounds("q-card-1").unwrap();
        assert!(
            cx.debug_bounds("question-dock").is_none(),
            "answered: the dock is empty and the card folds into the timeline"
        );
        // Contract change (Good Company BRAND.md 10, Nov 19 2026): a direct thread is anchored to the bottom, so the
        // folded card sits at the timeline's tail, inside the thread's rows, no longer up the page.
        let rows = cx.debug_bounds("thread-rows").expect("the thread's rows");
        assert!(
            card.top() >= rows.top() && card.bottom() <= rows.bottom(),
            "the minimized card sits in the timeline: {card:?} {rows:?}"
        );
        assert!(
            card.size.height < open.size.height / 3. && line.size.height <= card.size.height,
            "one line: {card:?} {open:?}"
        );
        assert!(
            cx.debug_bounds("bubble-0").is_some() && cx.debug_bounds("bubble-2").is_none(),
            "the line says the answer once"
        );
        view.read_with(cx, |v, _| assert!(matches!(&v.model.items[2], data::Item::Bubble { text, .. } if text.as_ref() == "Email and name"), "the message stays the record"));
        cx.simulate_click(line.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("q-fold-1").is_some() && cx.debug_bounds("q-answer-1").is_none(),
            "the chevron opens it"
        );
        assert!(
            cx.debug_bounds("q-foot-1").is_none(),
            "opened, still nothing to send"
        );
        let (items, _, pick) = demo::staged(usize::MAX, Some(true));
        let ix = pick.expect("the answered approval card").0;
        put(&view, items, cx);
        cx.run_until_parked();
        view.read_with(cx, |v, _| {
            assert!(
                v.opened.is_empty(),
                "a new list opens nothing: {:?}",
                v.opened
            )
        });
        assert!(
            cx.debug_bounds(format!("q-answer-{ix}").leak()).is_some()
                && cx.debug_bounds(format!("q-foot-{ix}").leak()).is_none(),
            "Approve minimizes the approval card"
        );
        // Contract change (Good Company BRAND.md 12 and 16, Nov 19 2026; was a check or an x glyph on a card line): the
        // decided approval folds into one mark, a grey pill 30 high, words only.
        let mark = cx.debug_bounds(format!("q-answer-{ix}").leak()).unwrap();
        assert_eq!(
            f32::from(mark.size.height),
            items::DECIDED_H,
            "the mark is 30 high"
        );
        assert!(
            cx.debug_bounds(format!("q-decided-{ix}-approved").leak())
                .is_some(),
            "Approve reads Approved"
        );
        assert!(
            cx.debug_bounds(format!("q-mark-{ix}-check").leak())
                .is_none(),
            "words only, no glyph"
        );
        put(&view, demo::staged(usize::MAX, Some(false)).0, cx);
        assert!(
            cx.debug_bounds(format!("q-decided-{ix}-declined").leak())
                .is_some()
                && cx
                    .debug_bounds(format!("q-decided-{ix}-approved").leak())
                    .is_none(),
            "Deny reads Declined"
        );
    }

    #[gpui::test]
    fn a_turns_questions_page_one_at_a_time(cx: &mut TestAppContext) {
        init(cx);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        put(&view, data::items_question_channel(), cx);
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("q-card-3").is_some() && cx.debug_bounds("q-page-3").is_none(),
            "one question: no pager"
        );
        let mut items = data::items_questions(true);
        if let data::Item::PilotLine {
            question: Some(q), ..
        } = &mut items[3]
        {
            q.picked = None;
        }
        put(&view, items, cx);
        cx.run_until_parked();
        let shown = |cx: &mut gpui::VisualTestContext| {
            (3..6)
                .filter(|i| cx.debug_bounds(format!("q-card-{i}").leak()).is_some())
                .collect::<Vec<_>>()
        };
        let page = |ix: usize, cx: &mut gpui::VisualTestContext| {
            view.read_with(cx, |v, _| v.item_ui(ix).page)
        };
        assert_eq!((shown(cx), page(3, cx)), (vec![3], Some((1, 3))), "1 of 3");
        assert!(cx.debug_bounds("q-page-3").is_some());
        let next = cx.debug_bounds("q-next-3").expect("Next");
        cx.simulate_click(next.center(), gpui::Modifiers::none());
        assert_eq!(
            (shown(cx), page(4, cx)),
            (vec![4], Some((2, 3))),
            "Next moves to question 2"
        );
        cx.simulate_keystrokes("right");
        assert_eq!(
            (shown(cx), page(5, cx)),
            (vec![5], Some((3, 3))),
            "the right arrow moves on"
        );
        cx.simulate_keystrokes("left");
        assert_eq!(shown(cx), vec![4], "the left arrow goes back");
        let prev = cx.debug_bounds("q-prev-4").expect("Previous");
        cx.simulate_click(prev.center(), gpui::Modifiers::none());
        assert_eq!(shown(cx), vec![3]);
        view.update(cx, |v, cx| {
            v.answer(3, 0, cx);
            v.send_answer(3, cx);
        });
        cx.run_until_parked();
        assert_eq!(
            (shown(cx), page(4, cx)),
            (vec![4], Some((2, 3))),
            "the answer brings up the next question"
        );
        let prev = cx.debug_bounds("q-prev-4").expect("Previous");
        cx.simulate_click(prev.center(), gpui::Modifiers::none());
        assert!(
            cx.debug_bounds("q-answer-3").is_some() && cx.debug_bounds("q-page-3").is_some(),
            "an answered one shows its answer, still paged"
        );
        let prev = cx
            .debug_bounds("q-prev-3")
            .expect("Previous, inert on 1 of 3");
        cx.simulate_click(prev.center(), gpui::Modifiers::none());
        assert!(
            cx.debug_bounds("q-answer-3").is_some() && cx.debug_bounds("q-fold-3").is_none(),
            "an inert arrow does not open the line"
        );
        view.update(cx, |v, cx| {
            for ix in [4, 5] {
                v.answer(ix, 1, cx);
                v.send_answer(ix, cx);
            }
        });
        cx.run_until_parked();
        assert_eq!(shown(cx), vec![3, 4, 5], "all answered: one line each");
        assert!(
            (3..6).all(
                |i| cx.debug_bounds(format!("q-answer-{i}").leak()).is_some()
                    && cx.debug_bounds(format!("q-page-{i}").leak()).is_none()
            ),
            "no pager"
        );
        view.update_in(cx, |v, window, cx| v.page_card(3, true, window, cx));
        put(&view, data::items_question_channel(), cx);
        view.read_with(cx, |v, _| {
            assert!(
                v.pages.is_empty(),
                "a new list keeps no page: {:?}",
                v.pages
            )
        });
    }

    /// The thin lines a chat file draws at 0.5 css px without `units::hair` (line numbers, 1-based). A 0.5 px border
    /// is half a device pixel on a 1x window and vanishes in dark mode (visual-2 rule).
    fn thin_lines(src: &str) -> Vec<usize> {
        let calls = [
            ".border(",
            ".border_t(",
            ".border_b(",
            ".border_l(",
            ".border_r(",
            ".border_x(",
            ".border_y(",
            ".h(",
            ".w(",
        ];
        let args = ["u(0.5))", "px(0.5))", "u(0.5_f32))", "px(0.5_f32))"];
        // A border whose width picks 0.5 in a branch (`u(if mine { 1. } else { 0.5 })`) is a fine line too.
        let thin_arg = |code: &str, at: usize| {
            let (mut depth, mut end) = (1, code.len());
            for (k, ch) in code[at..].char_indices() {
                depth += match ch {
                    '(' => 1,
                    ')' => -1,
                    _ => 0,
                };
                if depth == 0 {
                    end = at + k;
                    break;
                }
            }
            let arg = &code[at..end];
            arg.contains("0.5") && !arg.contains("hair(") && !arg.contains("opacity(")
        };
        let mut hits = Vec::new();
        for (i, line) in src.lines().enumerate() {
            let code: String = line
                .split("//")
                .next()
                .unwrap_or("")
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            let branch = calls[..7].iter().any(|c| {
                code.match_indices(c)
                    .any(|(at, _)| thin_arg(&code, at + c.len()))
            });
            if branch
                || calls
                    .iter()
                    .any(|c| args.iter().any(|a| code.contains(&format!("{c}{a}"))))
            {
                hits.push(i + 1);
            }
        }
        hits
    }

    fn chat_sources() -> Vec<std::path::PathBuf> {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut out = vec![
            src.join("pages/chat.rs"),
            src.join("pages/foundations/composer.rs"),
        ];
        let mut dirs = vec![src.join("chat")];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        out
    }

    #[test]
    fn every_fine_line_in_chat_is_at_least_one_device_pixel() {
        // Positive controls: planted thin borders and a hairline rule are found; the hair helper and a margin are not.
        let planted = format!(
            "div()\n    .border({p}({h}))\n    .border_b({u}({h})).h({u}({h}))",
            p = "px",
            u = "u",
            h = "0.5"
        );
        assert_eq!(thin_lines(&planted), vec![2, 3]);
        assert!(thin_lines(&format!(
            ".border(units::hair(0.5)).{m}({u}({h}))",
            m = "mt",
            u = "u",
            h = "0.5"
        ))
        .is_empty());
        assert_eq!(
            thin_lines(&format!(
                ".border({u}(if mine {{ 1. }} else {{ {h} }}))",
                u = "u",
                h = "0.5"
            )),
            vec![1],
            "a branch that picks a half"
        );
        assert!(thin_lines(".border(if mine { u(1.) } else { units::hair(0.5) })").is_empty());
        let files = chat_sources();
        assert!(files.len() > 15, "the scan reads the chat tree: {files:?}");
        let found: Vec<String> = files
            .iter()
            .flat_map(|f| {
                let src = std::fs::read_to_string(f).unwrap();
                thin_lines(&src)
                    .into_iter()
                    .map(move |n| format!("{}:{n}", f.display()))
            })
            .collect();
        assert!(
            found.is_empty(),
            "draw these through units::hair: {found:#?}"
        );
    }

    /// Council 104r (Nov 6 2026): the header's faces overlapped about 11 px and cut the initials, and the Pilots were bare
    /// glyphs beside the people's discs. Each face is a 22 px disc in a 2 px ring overlapping the next so its initials show in full; a Pilot
    /// is its mark on the same disc. The handoff row's marks are 18 px tiles, its arrow 14 px, and the sheet it handed
    /// is named by a 16 px glyph and its kind ("Sheet").
    #[gpui::test]
    fn the_header_faces_show_whole_initials_every_pilot_sits_on_a_disc_and_the_handoff_names_its_sheet(
        cx: &mut TestAppContext,
    ) {
        init(cx);
        stage(Moment::Report104r);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Channel("site-launch".into()),
                nova_shell::Chrome::Mac,
            )
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        // Contract change: the stack stops at three faces, so the sample's five members draw its three
        // people and "+2". The Pilots' discs are checked on a channel of the person and the two Pilots.
        assert!(cx.debug_bounds("cluster-mark-2").is_some() && cx.debug_bounds("cluster-mark-3").is_none() && cx.debug_bounds("cluster-tile-0").is_none(), "five members: three faces");
        cx.update(|_, cx| {
            thread("site-launch", cx).update(cx, |v, cx| {
                let m = v.model.members.as_mut().expect("the sample channel's members");
                m.people.truncate(1);
                m.count = m.people.len() + m.pilots.len() + m.agents.len();
                cx.notify();
            })
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let mut faces = vec![];
        for kind in ["cluster-mark", "cluster-tile"] {
            let mut i = 0;
            while let Some(b) = cx.debug_bounds(sel(format!("{kind}-{i}"))) {
                faces.push((format!("{kind}-{i}"), b));
                i += 1;
            }
        }
        assert!(
            faces.iter().any(|f| f.0.starts_with("cluster-tile")),
            "the Pilots are in the stack: {faces:?}"
        );
        for (tag, b) in &faces {
            assert_eq!(
                (f32::from(b.size.width), f32::from(b.size.height)),
                (CLUSTER_FACE, CLUSTER_FACE),
                "{tag}: one disc size"
            );
        }
        let step = CLUSTER_FACE + 2. * CLUSTER_RING - CLUSTER_OVERLAP;
        for w in faces.windows(2) {
            let dx = f32::from(w[1].1.origin.x - w[0].1.origin.x);
            assert!(
                (dx - step).abs() < 0.01,
                "{} to {}: {dx} px apart, want {step}",
                w[0].0,
                w[1].0
            );
            // The ring on top of the next face stops short of its initials: they show in full.
            if let Some(glyph) = cx.debug_bounds(sel(format!("{}-initials", w[1].0))) {
                let ring_edge = f32::from(w[0].1.origin.x + w[0].1.size.width) + CLUSTER_RING;
                assert!(
                    f32::from(glyph.origin.x) >= ring_edge,
                    "{}: initials start at {} under the ring up to {ring_edge}",
                    w[1].0,
                    f32::from(glyph.origin.x)
                );
            }
        }
        let items = cx.update(|_, cx| thread("site-launch", cx).read(cx).model.items.clone());
        let ix = items
            .iter()
            .position(|i| matches!(i, data::Item::Handoff { .. }))
            .expect("104r hands off");
        let start = items::chain(&items, ix).expect("a chain").start;
        cx.update(|_, cx| thread("site-launch", cx).update(cx, |v, cx| v.toggle_trace(start, cx)));
        for _ in 0..2 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        for tag in [format!("handoff-from-{ix}"), format!("handoff-to-{ix}")] {
            let b = cx
                .debug_bounds(sel(tag.clone()))
                .unwrap_or_else(|| panic!("{tag} is a tile"));
            assert_eq!(f32::from(b.size.height), items::HANDOFF_MARK, "{tag}");
        }
        let arrow = cx
            .debug_bounds(sel(format!("handoff-arrow-{ix}")))
            .expect("the arrow");
        assert_eq!(f32::from(arrow.size.width), items::HANDOFF_ARROW);
        let glyph = cx
            .debug_bounds(sel(format!("handoff-kind-{ix}-glyph")))
            .expect("the handed sheet's glyph");
        assert_eq!(f32::from(glyph.size.height), items::HANDOFF_KIND);
        assert_eq!(
            items::handed_product(&items, ix).map(|c| c.kind.to_string()),
            Some("Sheet".into()),
            "named by its kind"
        );
    }

    /// T62 (the settings pop out on the agent rather than taking the person to Settings):
    /// the rest of a Pilot's settings pop out over the thread and the route never changes. Contract change
    /// (no second panel repeating Model and Autonomy over Details): "More settings"
    /// under Details' Autonomy opens the Pilot's own page in the Settings sheet over the thread, not a second card.
    #[gpui::test]
    fn agent_settings_pop_out_in_place_and_never_leave_the_thread(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Work105w);
        let route = nova_shell::Route::Dm("Lead".into());
        let (nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Dm("Lead".into()),
                nova_shell::Chrome::Mac,
            )
        });
        let click = |sel: &'static str, cx: &mut gpui::VisualTestContext| {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel}"));
            cx.simulate_click(b.center(), gpui::Modifiers::none());
            cx.run_until_parked();
            nova_kit::motion::run_out();
            cx.update(|w, cx| { w.simulate_next_frame(cx); });
            cx.run_until_parked();
        };
        click("dm-title", cx);
        click("dm-settings", cx);
        click("dm-autonomy-menu-dm-autonomy-more", cx);
        assert!(!cx.update(|_, cx| nova_kit::overlays::is_open(dm::ID, cx)), "no second card over Details");
        assert_eq!(cx.update(|_, cx| crate::pages::settings::sheet::shown(cx)).as_deref(), Some("pilots/lead"), "the Pilot's page pops out");
        assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), route, "and the thread stays underneath");
    }

    /// Contract change (Good Company BRAND.md 9 and 14, Nov 19 2026; was a big Pilot, hammer tile and
    /// channel tool stack): a run is one working line everywhere, a chevron and words, live or done. No Pilot on stage,
    /// no tool tile and no stack of tiles: a tool call is never a pill, a chip or a box.
    #[gpui::test]
    fn a_working_dm_floats_a_big_pilot_and_a_done_line_leads_with_the_hammer(
        cx: &mut TestAppContext,
    ) {
        init(cx);
        stage(Moment::Work105w);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Dm("Lead".into()),
                nova_shell::Chrome::Mac,
            )
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let items = cx.update(|_, cx| thread("dm:Lead", cx).read(cx).model.items.clone());
        let live = items.iter().position(|i| matches!(i, data::Item::Activity { steps, .. } if steps.iter().any(|s| s.running))).expect("the running activity");
        let done = items.iter().position(|i| matches!(i, data::Item::Activity { steps, .. } if !steps.iter().any(|s| s.running))).expect("a finished activity");
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        for ix in [live, done] {
            let line = cx
                .debug_bounds(sel(format!("work-row-{ix}")))
                .unwrap_or_else(|| panic!("{ix}: the working line"));
            assert_eq!(
                f32::from(line.size.height),
                items::WORK_LINE_H,
                "{ix}: one 18 px line"
            );
            assert!(
                cx.debug_bounds(sel(format!("work-pilot-{ix}"))).is_none(),
                "{ix}: no Pilot on stage"
            );
            assert!(
                cx.debug_bounds(sel(format!("work-tools-{ix}"))).is_none(),
                "{ix}: no tool tile"
            );
        }
        assert_eq!(items::work_summary("6 min").as_ref(), "Worked for 6 min");
        // A channel's done line is the same one line: no stack of tool tiles.
        let dup = |g| data::Step {
            glyph: g,
            text: "x".into(),
            meta: None,
            running: false,
            failed: false,
            opens: None,
            call: None,
        };
        stage(Moment::Thread102);
        let view = cx.update(|_, cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        let steps = vec![
            dup("file"),
            dup("globe"),
            dup("file"),
            dup("terminal"),
            dup("table"),
        ];
        view.update(cx, |v, cx| {
            let mut reply = data::Item::message(
                data::Who::Pilot(nova_kit::icons::Mark::Lead),
                "10:52",
                vec![data::t("Done.")],
            );
            if let data::Item::Message { work, .. } = &mut reply {
                *work = Some(data::Work {
                    duration: "14s".into(),
                    steps: steps.clone(),
                    collapsed: true,
                    turn: None,
                });
            }
            v.set_items(vec![reply]);
            cx.notify();
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(
            cx.debug_bounds("work-row-0").is_some(),
            "the channel's working line"
        );
        assert!(
            cx.debug_bounds("work-stack-0").is_none()
                && cx.debug_bounds("work-stack-0-0").is_none(),
            "no tool tiles"
        );
    }

    /// Council 105w (Nov 6 2026): the DM header's model mark read as a sync glyph at 12 px and the sliders glyph had no
    /// meaning; the activity's running row was a faint spinner. Now the provider's logo at 16 px, a labelled Settings
    /// button with a tooltip, and every activity row its 14 px icon, the running one with a pulsing status dot.
    /// Contract change (Good Company BRAND.md 10, Nov 19 2026): the logo and Settings live in Details, which the name
    /// pill opens; the logo stays 16 and Settings stays a labelled row, never a bare glyph.
    #[gpui::test]
    fn the_direct_header_shows_the_providers_logo_and_a_labelled_settings_button_and_live_rows_keep_their_icon(
        cx: &mut TestAppContext,
    ) {
        init(cx);
        stage(Moment::Work105w);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Dm("Lead".into()),
                nova_shell::Chrome::Mac,
            )
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let model = cx.update(|_, cx| thread("dm:Lead", cx).read(cx).model.model.to_string());
        assert!(
            nova_kit::catalog::model_icon(&model).is_some(),
            "{model}: a known provider's logo"
        );
        assert!(
            cx.debug_bounds("dm-model-logo").is_none(),
            "no model in the top bar"
        );
        let pill = cx.debug_bounds("dm-title").expect("the name pill");
        cx.simulate_click(pill.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let logo = cx.debug_bounds("dm-model-logo").expect("the model's logo");
        assert_eq!(f32::from(logo.size.height), dm::MODEL_LOGO);
        let settings = cx.debug_bounds("dm-settings").expect("the Settings row");
        assert!(
            f32::from(settings.size.width) > 56.,
            "a labelled row, not a 28 px glyph: {:?}",
            settings.size
        );
        let items = cx.update(|_, cx| thread("dm:Lead", cx).read(cx).model.items.clone());
        let steps: Vec<data::Step> = items
            .iter()
            .filter_map(|i| match i {
                data::Item::Activity { steps, .. } if steps.iter().any(|s| s.running) => {
                    Some(steps.clone())
                }
                _ => None,
            })
            .flatten()
            .collect();
        assert!(steps.iter().any(|s| s.running), "105w has a running step");
        // A8 (Nov 16 2026): live work folds to one line like done work; a click opens its step rows.
        let ix = items.iter().position(|i| matches!(i, data::Item::Activity { steps, .. } if steps.iter().any(|s| s.running))).expect("the running activity");
        for s in &steps {
            assert!(
                cx.debug_bounds(sel(format!("step-glyph-{}", s.text)))
                    .is_none(),
                "{}: folded while it runs",
                s.text
            );
        }
        cx.update(|_, cx| thread("dm:Lead", cx).update(cx, |v, cx| v.toggle_activity(ix, cx)));
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        for s in &steps {
            let g = cx
                .debug_bounds(sel(format!("step-glyph-{}", s.text)))
                .unwrap_or_else(|| panic!("{}: its icon", s.text));
            assert_eq!(
                f32::from(g.size.height),
                items::STEP_GLYPH,
                "{}: one icon size",
                s.text
            );
            // A step's words are on the working line's size, 14, like the body.
            if !s.running && !(s.glyph == "play") {
                let w = cx.debug_bounds(sel(format!("step-words-{}", s.text))).unwrap_or_else(|| panic!("{}: its words", s.text));
                let want = cx.update(|win, _| nova_kit::typeface::text_width(&s.text, items::STEP_WORDS, win));
                assert!((f32::from(w.size.width) - want).abs() < 1.0, "{}: at 14, {w:?} vs {want}", s.text);
            }
            // Contract change (BRAND.md 2, Nov 19 2026): no status dot in a thread, the running row included.
            assert!(
                cx.debug_bounds(sel(format!("step-live-dot-{}", s.text)))
                    .is_none(),
                "{}: no live dot",
                s.text
            );
        }
    }
    /// In the chat body a Pilot's mark is its bare glyph at its own size, never on a disc (the tile is
    /// the header cluster's only). Contract change (Good Company BRAND.md 5, 9 and 16, Nov 19 2026; was the 13/500
    /// label after a status dot beside the face): the live line is the working line, a 14 chevron, 4, then its words at
    /// 14 / 18 weight 500, with no dot. In a Pilot thread the working Pilot's own face leads it.
    #[gpui::test]
    fn body_marks_are_bare_and_the_live_label_reads_at_body_size(cx: &mut TestAppContext) {
        let src = include_str!("items.rs");
        assert_eq!(
            src.matches("mark_tile(").count(),
            1,
            "items.rs only defines the tile; the body draws bare marks"
        );
        init(cx);
        stage(Moment::Thinking105);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Dm("Lead".into()),
                nova_shell::Chrome::Mac,
            )
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let live = cx.debug_bounds("live-label").expect("the working line");
        assert_eq!(
            f32::from(live.size.height),
            items::WORK_LINE_H,
            "one 18 px line: {:?}",
            live.size
        );
        assert_eq!(
            (items::WORK_ROLE.size, items::WORK_ROLE.weight),
            (14.0, gpui::FontWeight::MEDIUM)
        );
        assert_eq!(
            (items::WORK_CHEVRON, items::WORK_GAP),
            (14.0, 4.0),
            "chevron 14, then 4"
        );
        // Contract change: the working Pilot's face leads the line; it sits before the words, on their
        // centre, and is the thread's own Pilot face, not the channel's post face.
        assert!(
            cx.debug_bounds("live-face").is_none(),
            "not the channel's post face"
        );
        let at = cx
            .update(|_, cx| {
                thread("dm:Lead", cx)
                    .read(cx)
                    .model
                    .items
                    .iter()
                    .position(|i| matches!(i, data::Item::Thinking { .. }))
            })
            .expect("the thinking line");
        let face = cx
            .debug_bounds(Box::leak(format!("dm-thinking-face-{at}").into_boxed_str()))
            .expect("the working Pilot's face");
        assert!(
            face.right() <= live.left()
                && (f32::from(face.center().y) - f32::from(live.center().y)).abs() <= 1.0,
            "before the words, on their line: {face:?} {live:?}"
        );
    }

    /// Contract change (Good Company BRAND.md 9 and 19, Nov 19 2026; was a text-2 band at 13): the
    /// working line's words are third text and shimmer up to text-1 through the kit's shimmer (which stops under
    /// reduced motion), at 14, one step under the 15 message.
    #[gpui::test]
    fn the_working_label_shimmers_visibly_and_is_one_role_smaller(cx: &mut TestAppContext) {
        init(cx);
        const { assert!(
            items::WORK_ROLE.size < nova_kit::typeface::Role::MESSAGE.size
                || nova_kit::typeface::Role::MESSAGE.size == 14.0,
            "under the message text"
        ) };
        let src = include_str!("items.rs");
        // A stage change streams in with a shimmer, not a snap: the line is drawn by
        // `staged_line`, whose shimmer can sweep a new stage word in; it still runs from third text.
        let live = src
            .split("fn staged_line")
            .nth(1)
            .and_then(|s| s.split("\n}\n").next())
            .expect("working_line");
        assert!(
            live.contains("shimmer_swept(words, WORK_ROLE, t.text3, t.text1, true,"),
            "the words run the kit shimmer from third text"
        );
        assert!(!live.contains("pulse_dot"), "no dot");
    }

    /// A file opens beside its channel's chat; in that narrow column the goal strip's step gives
    /// way with an ellipsis so its tools stay inside the strip, and the placeholder stays one line.
    /// Contract change: the strip no longer counts the queue ("3 queued"); each message that waits
    /// is its own row under the strip, so the step now has to clear only the tools.
    #[gpui::test]
    fn beside_a_file_the_goal_strip_and_the_composer_fit_the_narrow_column(
        cx: &mut TestAppContext,
    ) {
        init(cx);
        stage(Moment::File214f);
        // A file beside the chat shows one queued item.
        cx.update(|cx| {
            let view = thread("site-launch", cx);
            with_group_goal(&view, cx);
            view.update(cx, |v, _| v.model.goal.as_mut().unwrap().queue.truncate(1));
        });
        let route = nova_shell::Route::Surface(
            Box::new(nova_shell::Route::Channel("site-launch".into())),
            "file/docs/launch-plan.md".into(),
        );
        let (_nova, cx) = cx
            .add_window_view(move |_, _| crate::Nova::new(route.clone(), nova_shell::Chrome::Mac));
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let row = cx
            .debug_bounds("tray-row")
            .expect("the goal strip beside the file");
        let step = cx.debug_bounds("tray-step").expect("its running step");
        let pause = cx
            .debug_bounds("site-launch-tray-pause")
            .expect("the strip's first tool");
        assert!(
            step.right() <= pause.left(),
            "the step ends before the tools: {step:?} then {pause:?}"
        );
        assert!(
            pause.right() <= row.right(),
            "the tools stay inside the strip: {pause:?} in {row:?}"
        );
        // Contract change: the messages that wait are one chip under the strip until it is pressed.
        let chip = cx
            .debug_bounds("queue-chip")
            .expect("the messages that wait show under the strip, shut or open");
        assert!(
            chip.top() >= row.bottom() && chip.left() >= row.left() && chip.right() <= row.right(),
            "{chip:?} under {row:?}"
        );
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.simulate_click(chip.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let queued = cx
            .debug_bounds("queue-row-0")
            .expect("pressed, the chip lists the messages over it");
        assert!(
            queued.bottom() <= chip.bottom() && queued.left() >= row.left() && queued.right() <= row.right(),
            "{queued:?} over the chip, inside the strip's width {row:?}"
        );
        // Its words give way to its pill in this narrow column: they drew under it before.
        let (words, pill) = (
            cx.debug_bounds("queue-text-0").expect("the queued words"),
            cx.debug_bounds("queue-pill-Steer now").expect("its pill"),
        );
        assert!(
            words.right() <= pill.left(),
            "the words end before the pill: {words:?} then {pill:?}"
        );
        assert!(
            pill.right() <= queued.right(),
            "and the pill stays inside the row: {pill:?} in {queued:?}"
        );
        // Steer now keeps a hit box a person can hit (round 2: quiet words in it, no fill at rest).
        assert_eq!(
            f32::from(pill.size.height),
            tray::STEER_H,
            "Steer now is a box a person can hit: {pill:?}"
        );
        assert!(
            pill.top() >= queued.top() && pill.bottom() <= queued.bottom(),
            "inside its row: {pill:?} in {queued:?}"
        );
        // R10g ("the spacing looks off"): as far in from the row's right edge as from its top, the kit's equal inset.
        let (top, right) = (f32::from(pill.top() - queued.top()), f32::from(queued.right() - pill.right()));
        assert!((top - tray::STEER_INSET).abs() < 0.5 && (right - top).abs() < 0.5, "the pill's insets: top {top}, right {right}");
    }

    /// J4: sub-coding threads stay as inline cards, and the right-hand pane opens the picked sub-thread itself with
    /// a one-row switcher; the composer-docked drawer and the duplicate row list are gone.
    #[gpui::test]
    fn the_subthreads_panel_replaces_the_composer_drawer(cx: &mut TestAppContext) {
        use super::sessions as st;
        init(cx);
        let draw = |m: Moment, cx: &mut TestAppContext| {
            stage(m);
            let (_nova, vcx) = cx.add_window_view(|_, _| {
                crate::Nova::new(
                    nova_shell::Route::Channel("site-launch".into()),
                    nova_shell::Chrome::Mac,
                )
            });
            for _ in 0..3 {
                vcx.update(|window, cx| window.draw(cx).clear(cx));
            }
            vcx.clone()
        };
        let mut none = draw(Moment::Thread102, cx);
        assert!(
            none.debug_bounds("sessions-panel").is_none()
                && none.debug_bounds("sessions-chip").is_none(),
            "no session: no pane, no chip"
        );
        let mut three = draw(Moment::Sessions3, cx);
        assert!(
            three.debug_bounds("sessions-chip").is_some(),
            "the quiet count stays beside the channel title"
        );
        assert!(
            three.debug_bounds("sessions-panel").is_none()
                && three.debug_bounds("sessions-line").is_none()
                && three.debug_bounds("sessions-box").is_none(),
            "closed: no pane and no composer drawer"
        );
        let mut open = draw(Moment::Sessions3Open, cx);
        assert!(open.debug_bounds("sessions-panel").is_some(), "the right-hand pane");
        assert!(
            open.debug_bounds("sessions-line").is_none()
                && open.debug_bounds("sessions-box").is_none(),
            "the bottom drawer stays retired"
        );
        let rows = st::rows(&data::items_sessions(3));
        assert_eq!(
            st::urgent(&rows).map(st::urgent_words).as_deref(),
            Some("1 needs you")
        );
        assert_eq!(st::PANEL_W, 420.0, "the embedded thread gets the side thread's width");
        // Contract change (a Pilot told to do something does it and
        // delegates, with everything under it in order): Shipper's reply comes first and the sub-threads hang
        // under it, so their rows are items 2 to 4, not 1 to 3.
        assert!(open.debug_bounds("sessions-row-i2").is_none() && open.debug_bounds("sessions-row-i3").is_none(), "no duplicate vertical row list");
        // Needs you wins over working and PR ready, whatever order the stream started them in; the other two are one
        // click away in the switcher.
        assert!(open.debug_bounds("sessions-switcher").is_some(), "the compact switcher");
        for k in ["i2", "i3", "i4"] {
            assert!(open.debug_bounds(format!("sessions-pill-{k}").leak()).is_some(), "pill {k}");
        }
        assert!(open.debug_bounds("sessions-child-i3").is_some(), "the needs-you sub-thread itself is embedded");
        assert!(open.debug_bounds("sessions-stop").is_some() && open.debug_bounds("sessions-open-full").is_some(), "Stop and Open in the header");
        let pill = open.debug_bounds("sessions-pill-i2").expect("the working session's pill");
        // A loaded machine: the press comes a slide's length after the pane's first frames.
        nova_kit::motion::skip_ahead(nova_kit::motion::ease::DRAWER.dur);
        open.simulate_click(pill.center(), gpui::Modifiers::none());
        for _ in 0..3 {
            open.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(open.debug_bounds("sessions-child-i2").is_some(), "one click switches the embedded sub-thread");
    }

    /// j4c: the channel's box and the open sub-thread's box stand on one line; the strip under the
    /// sub-thread's box names its folder and branch before the model, and the ring is the plus button's border, not in it; that box has no mic (the channel keeps the one
    /// on screen); and the switcher's pills end inside their row.
    #[gpui::test]
    fn a_sub_thread_beside_its_channel_shares_the_baseline_and_names_its_model_in_its_box(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Sessions3Open);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("site-launch".into()), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let at = |cx: &mut gpui::VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn"));
        let child = "session:site-launch:i3";
        let (host, pane) = (at(cx, "composer-site-launch-box"), at(cx, &format!("composer-{child}-box")));
        assert!(f32::from(host.bottom() - pane.bottom()).abs() < 0.5 && f32::from(host.top() - pane.top()).abs() < 0.5, "one baseline: {host:?} {pane:?}");
        // Its model is the words inside its own box, nothing under it, and no box has a mic.
        let model = at(cx, &format!("composer-{child}-model"));
        assert!(model.left() >= pane.left() && model.right() <= pane.right() && model.top() >= pane.top() && model.bottom() <= pane.bottom(), "the model is in the pane's box: {model:?} {pane:?}");
        for gone in ["thread-strip", "strip-folder", "strip-model"] {
            assert!(cx.debug_bounds(gone).is_none(), "no {gone}");
        }
        assert!(cx.debug_bounds("composer-site-launch-mic").is_none(), "the channel has no mic");
        assert!(cx.debug_bounds(Box::leak(format!("composer-{child}-mic").into_boxed_str())).is_none(), "the pane's box has none");
        let switcher = at(cx, "sessions-switcher");
        for k in ["i2", "i3", "i4"] {
            let pill = at(cx, &format!("sessions-pill-{k}"));
            assert!(pill.left() >= switcher.left() && pill.right() <= switcher.right(), "pill {k} ends inside the row: {pill:?} {switcher:?}");
        }
    }

    /// The top of the sub-thread was a lot to read: the pane's head is the thread's mark, its
    /// whole title, one state glyph and the quiet buttons, with no words beside the title; the switcher under it is one
    /// small pill a sub-thread (its mark and state, never a cut title) and shows only with more than one. The mark is
    /// the project's tile, the one the sidebar's row wears.
    #[gpui::test]
    fn a_sub_threads_head_is_one_calm_row_and_its_switcher_is_marks(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Sessions3Open);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("site-launch".into()), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        let draw = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        draw(cx);
        let at = |cx: &mut gpui::VisualTestContext, sel: &str| cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn"));
        let (head, mark, title, state) = (at(cx, "sessions-head"), at(cx, "sessions-head-mark"), at(cx, "sessions-head-title"), at(cx, "sessions-state"));
        let (stop, open, close) = (at(cx, "sessions-stop"), at(cx, "sessions-open-full"), at(cx, "sessions-panel-close"));
        let order = [mark, title, state, stop, open, close];
        for pair in order.windows(2) {
            assert!(pair[0].right() <= pair[1].left() && head.contains(&pair[0].center()) && head.contains(&pair[1].center()), "one row in order: {pair:?}");
        }
        let whole = cx.update(|w, _| nova_kit::typeface::text_width("Rename the plans on the launch page", nova_kit::typeface::Role::SECTION, w));
        // Whole where it fits; where the pane is too narrow for it (the test's face is wider than Inter) it takes every
        // pixel up to the buttons and nothing else is written in the row.
        let slack = f32::from(stop.left() - state.right());
        assert!(f32::from(title.size.width) >= whole.floor() || slack <= 2.0 * nova_kit::units::sp_4 + 0.5, "the title is whole or fills the row: {title:?} for {whole}, {slack} spare");
        assert!((f32::from(state.left() - title.right()) - nova_kit::units::sp_4).abs() <= 0.5, "the state follows the title: {title:?} {state:?}");
        assert!(f32::from(state.size.width) <= 14.0, "the state is one small glyph, not words: {state:?}");
        let tile = crate::fixtures::sample_tile("signup-form").expect("the sidebar row's tile");
        let worn = cx.update(|_, cx| thread("session:site-launch:i3", cx).read(cx).origin.as_ref().and_then(|o| o.tile.clone()));
        assert_eq!(worn, Some(tile), "the sub-thread wears its project's tile, the sidebar row's");
        at(cx, "sessions-head-tile");
        let switcher = at(cx, "sessions-switcher");
        for k in ["i2", "i3", "i4"] {
            let pill = at(cx, &format!("sessions-pill-{k}"));
            at(cx, &format!("sessions-pill-{k}-tile"));
            assert!(switcher.contains(&pill.center()) && f32::from(pill.size.width) <= 56.0, "pill {k} is a mark and a state, no cut title: {pill:?}");
        }
        // One sub-thread: the head alone, no switcher.
        let host = cx.update(|_, cx| thread("site-launch", cx));
        host.update(cx, |v, cx| {
            let mut seen = 0;
            let items: Vec<_> = v.model.items.iter().filter(|i| !matches!(i, data::Item::Session { .. }) || { seen += 1; seen == 1 }).cloned().collect();
            v.set_items(items);
            cx.notify();
        });
        draw(cx);
        assert!(cx.debug_bounds("sessions-head").is_some() && cx.debug_bounds("sessions-switcher").is_none(), "one sub-thread draws no switcher");
    }

    /// No names in Usage (it showed an email, the plan and "56% left"): Details' Usage is one row per
    /// window of the plan the thread runs on, as T3 Code's (07): its words, a bar with the even-pace tick, the percent.
    #[gpui::test]
    fn details_usage_is_a_row_per_window_with_no_account_name(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Details201d);
        let route = crate::pages::surfaces::scene_route("changes");
        let (_, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(cx.debug_bounds("details-usage").is_some(), "control: Details shows Usage");
        let mut tops = Vec::new();
        for w in ["session", "weekly", "weekly-fable"] {
            let words = cx.debug_bounds(Box::leak(format!("details-usage-{w}-words").into_boxed_str())).unwrap_or_else(|| panic!("a row for {w}"));
            let value = cx.debug_bounds(Box::leak(format!("details-usage-{w}-value").into_boxed_str())).expect("its percent");
            assert!(value.left() > words.right(), "{w}: words, then the bar, then the percent");
            tops.push((words.left(), value.right()));
        }
        assert!(tops.windows(2).all(|p| p[0] == p[1]), "every row's words and figures on one edge: {tops:?}");
        assert!(cx.debug_bounds("details-usage-session-tick").is_some(), "the even-pace tick");
        for gone in ["usage-who-acc_claude_work", "usage-reset-acc_claude_work", "usage-row-acc_claude_work"] {
            assert!(cx.debug_bounds(gone).is_none(), "no account name or plan row: {gone}");
        }
        assert!(cx.debug_bounds("details-workspace-add").is_some(), "P2: Workspace adds project folders");
        // Contract change (Context sat under the wrong thing; earlier designs had it in
        // its own place): as DECISIONS' "One Details panel" orders it, Context is its own section after Usage, its head
        // saying "Context" once and its row not repeating the word (a heading that repeats its word reads twice).
        // Was: Context is the list's last row.
        let (usage, context) = (cx.debug_bounds("details-usage").expect("Usage"), cx.debug_bounds("details-context").expect("the Context row"));
        let head = cx.debug_bounds("details-head:Context").expect("Context's own head");
        assert!(!usage.contains(&context.center()), "Context is never a Usage row: {context:?} in {usage:?}");
        assert!(head.top() >= usage.bottom() && context.top() >= head.bottom(), "Usage, then Context's head, then its row: {usage:?} {head:?} {context:?}");
        assert!(cx.debug_bounds("details-context-words").is_none(), "the row does not say Context again");
    }

    /// Details' Context block says the count ("124k of 200k") and offers "Compact context", which runs
    /// what /compact runs: on the sample thread, the "Summarised up to" line.
    #[gpui::test]
    fn details_context_says_the_count_and_compacts(cx: &mut TestAppContext) {
        init(cx);
        let route = crate::pages::surfaces::scene_route("changes");
        let (_, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
        // Contract change (the pane took up almost 60% of the page): the pane
        // first opens at 40% of the page; this test is about the pane with the room it had, so it is widened to it
        // first.
        cx.update(crate::pages::surfaces::widen_pane);
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            nova_kit::motion::run_out();
            cx.update(|w, cx| { w.simulate_next_frame(cx); });
            cx.run_until_parked();
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        let view = cx.update(|_, cx| thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
        let lines = |v: &ThreadView, _: &App| v.model.items.iter().filter(|i| matches!(i, data::Item::System(s) if s.starts_with("Summarised up to"))).count();
        assert_eq!(view.read_with(cx, lines), 0, "control: nothing compacted yet");
        view.update(cx, |v, cx| {
            if !v.details_open {
                v.toggle_details(cx);
            }
            v.details_scroll.scroll_to_bottom();
            cx.notify();
        });
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        assert!(cx.debug_bounds("details-context").is_some(), "Details shows its Context block");
        // Contract change: the block reads the bar and the share of the room on one line, and Compact context on its
        // own line under it. It read the share, the totals under it, then the bar; the count lives on the bar's hover.
        assert!(cx.debug_bounds("details-context-totals").is_none() && cx.debug_bounds("details-context-figure").is_some(), "the share, no count");
        let compact = cx.debug_bounds("details-compact").expect("Compact context is its action");
        let row = cx.debug_bounds("details-context").expect("the Context block");
        assert!(row.contains(&compact.center()), "Compact is in the Context block: {compact:?} in {row:?}");
        assert!(compact.top() >= cx.debug_bounds("details-context-bar").expect("the bar").bottom(), "on its own line under the bar");
        cx.simulate_click(compact.center(), gpui::Modifiers::none());
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        assert_eq!(view.read_with(cx, lines), 1, "Compact context ran /compact");
    }

    /// A Pilot's chat keeps its context in Details' Context block, after its own sections, until its agent says none.
    #[gpui::test]
    fn a_pilots_context_is_its_details_context_block(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Details107d);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
        let draw = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        draw(cx);
        let view = cx.update(|_, cx| thread("dm:Lead", cx));
        assert!(cx.debug_bounds("strip-context").is_none(), "nothing under a Pilot's box");
        let (block, context) = (cx.debug_bounds("details-model").expect("the settings block"), cx.debug_bounds("details-context").expect("the Context block"));
        assert!(context.top() >= block.bottom(), "after the Pilot's own sections: {context:?} under {block:?}");
        assert!(cx.debug_bounds("details-context-ring").is_none(), "no ring");
        view.update(cx, |v, cx| {
            v.context = None;
            cx.notify();
        });
        draw(cx);
        assert!(cx.debug_bounds("details-context").is_none(), "no block until the agent says how full it is");
    }

    /// The count chip toggles the right-hand sub-threads pane; nothing ever opens above the composer.
    #[gpui::test]
    fn the_count_chip_toggles_the_subthreads_panel(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Sessions3);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Channel("site-launch".into()),
                nova_shell::Chrome::Mac,
            )
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        assert!(cx.debug_bounds("sessions-panel").is_none(), "closed at first");
        let chip = cx.debug_bounds("sessions-chip").expect("the count chip");
        cx.simulate_click(chip.center(), gpui::Modifiers::none());
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        assert!(cx.debug_bounds("sessions-panel").is_some(), "one click opens the pane");
        assert!(cx.debug_bounds("sessions-line").is_none() && cx.debug_bounds("sessions-box").is_none(), "never the composer drawer");
        let chip = cx.debug_bounds("sessions-chip").expect("the chip stays");
        cx.simulate_click(chip.center(), gpui::Modifiers::none());
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        assert!(cx.debug_bounds("sessions-panel").is_none(), "the next click closes it");
    }

    /// S1b: a handoff's talk and a `/btw` answer open in the reply panel beside the channel, under the row they came
    /// from (its who-to-whom and task, its Pilot and question), when their thread is stored.
    #[gpui::test]
    fn side_threads_open_in_the_reply_panel(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Handoff104);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Channel("site-launch".into()),
                nova_shell::Chrome::Mac,
            )
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        let view = cx.update(|_, cx| thread("site-launch", cx));
        let ix = view.update(cx, |v, cx| {
            let ix = v
                .model
                .items
                .iter()
                .position(|i| matches!(i, data::Item::Handoff { .. }))
                .unwrap();
            if let data::Item::Handoff { thread, .. } = &mut v.model.items[ix] {
                *thread = Some(9);
            }
            v.model.items.push(data::Item::Aside {
                mark: Mark::Lead,
                question: "Which pages does Scout watch?".into(),
                answer: Some("Four: home, plans, signup, docs.".into()),
                thread: Some(10),
            });
            let items = v.model.items.clone();
            v.set_items(items);
            // A chain is folded until its line is pressed: open it to reach the hand-off's expander.
            let start = items::chain(&v.model.items, ix)
                .expect("the hand-off is in a chain")
                .start;
            v.toggle_trace(start, cx);
            cx.notify();
            ix
        });
        draw(cx);
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let open = cx
            .debug_bounds(sel(format!("handoff-open-{ix}")))
            .expect("the handoff's expander");
        cx.simulate_click(open.center(), gpui::Modifiers::none());
        draw(cx);
        assert!(
            cx.debug_bounds("thread-panel").is_some(),
            "the handoff's talk opens beside the channel"
        );
        let p = cx.update(|_, cx| view.read(cx).reply_panel.clone().unwrap());
        assert_eq!(
            (
                p.parent,
                cx.update(|_, cx| p.view.read(cx).model.key.to_string())
            ),
            (ix, crate::real::thread_key(9))
        );
        let (who, _) = cx.update(|_, cx| {
            super::thread_panel::parent_line(&view.read(cx).model.items[ix]).unwrap()
        });
        assert_eq!(who.as_ref(), "Lead to Shipper");
        let aside = cx.update(|_, cx| view.read(cx).model.items.len() - 1);
        let q = cx
            .debug_bounds(sel(format!("aside-open-{aside}")))
            .expect("the /btw question");
        cx.simulate_click(q.center(), gpui::Modifiers::none());
        draw(cx);
        let p = cx.update(|_, cx| view.read(cx).reply_panel.clone().unwrap());
        assert_eq!(
            (
                p.parent,
                cx.update(|_, cx| p.view.read(cx).model.key.to_string())
            ),
            (aside, crate::real::thread_key(10)),
            "the /btw's thread replaces it"
        );
    }

    /// Multiplayer slice 1 (quote a highlight): a drag across a post's words selects them without building the page, the
    /// quote button at the selection's end puts exactly those words in the chat box as a reply's quote (the post's
    /// author and a link back to it), and the selection clears.
    #[gpui::test]
    fn a_highlight_quoted_lands_in_the_chat_box_as_a_reply_quote(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Thread102);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("site-launch".into()), nova_shell::Chrome::Mac));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        let draw = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        draw(cx);
        let view = cx.update(|_, cx| thread("site-launch", cx));
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let vid = view.entity_id();
        // The first post drawn whole as one run of words.
        let posts: Vec<usize> = cx.update(|_, cx| {
            view.read(cx).model.items.iter().enumerate().filter(|(_, i)| matches!(i, data::Item::Message { .. })).map(|(ix, _)| ix).collect()
        });
        let (ix, key, run) = posts
            .into_iter()
            .find_map(|ix| {
                let key = format!("{vid}:msg-{ix}.0");
                cx.debug_bounds(sel(format!("sel:{key}"))).map(|b| (ix, key, b))
            })
            .expect("a post's words are a selectable run");
        let words = cx.update(|_, cx| data::Quote::words(&view.read(cx).model.items[ix])).expect("the post's words");
        let y = run.top() + gpui::px(8.);
        let (from, to) = (gpui::point(run.left() + gpui::px(1.), y), gpui::point(run.left() + gpui::px(60.), y));
        draw(cx);
        let pages = crate::page_renders();
        cx.simulate_mouse_down(from, gpui::MouseButton::Left, gpui::Modifiers::none());
        draw(cx);
        let pressed = crate::page_renders();
        for i in 1..=6 {
            let x = from.x + (to.x - from.x) * (i as f32 / 6.);
            cx.simulate_mouse_move(gpui::point(x, y), Some(gpui::MouseButton::Left), gpui::Modifiers::none());
            draw(cx);
        }
        assert_eq!(crate::page_renders(), pressed, "each step of the drag builds no page");
        cx.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none());
        draw(cx);
        let selecting = crate::page_renders() - pages;
        let picked = cx.update(|_, cx| nova_kit::selectable::selected_text(cx)).expect("the drag selected words");
        assert!(!picked.trim().is_empty() && words.starts_with(picked.trim_start()), "the start of the post: {picked:?} in {words:?}");
        assert_eq!(cx.update(|_, cx| nova_kit::selectable::selected_key(cx)).as_deref(), Some(key.as_str()));
        let quote = cx.debug_bounds("selection-quote").expect("the quote button at the selection's end");
        cx.simulate_mouse_move(quote.center(), None, gpui::Modifiers::none());
        draw(cx);
        cx.simulate_mouse_down(quote.center(), gpui::MouseButton::Left, gpui::Modifiers::none());
        cx.simulate_mouse_up(quote.center(), gpui::MouseButton::Left, gpui::Modifiers::none());
        draw(cx);
        // The button offers its targets, this chat box first.
        let here = cx.debug_bounds("quote-menu-here").expect("the quote menu offers this chat box");
        cx.simulate_click(here.center(), gpui::Modifiers::none());
        draw(cx);
        let (got, whole) = cx.update(|_, cx| {
            let v = view.read(cx);
            (v.replying.clone(), data::Quote::of(&v.model.items[ix]))
        });
        let got = got.expect("the chat box holds the quote");
        let whole = whole.unwrap();
        assert_eq!(got.text.as_ref(), picked.trim(), "exactly the highlighted words");
        assert_eq!((got.name.clone(), got.id), (whole.name, whole.id), "under the post's author, linked back to it");
        assert_eq!(cx.update(|_, cx| nova_kit::selectable::selected_text(cx)), None, "the selection is taken");
        assert!(cx.debug_bounds("selection-quote").is_none());
        // The yardstick: a plain click on the same words (the row's own press and release) costs what selecting did.
        let p0 = crate::page_renders();
        cx.simulate_mouse_down(from, gpui::MouseButton::Left, gpui::Modifiers::none());
        draw(cx);
        cx.simulate_mouse_up(from, gpui::MouseButton::Left, gpui::Modifiers::none());
        draw(cx);
        let click = crate::page_renders() - p0;
        assert!(selecting <= click, "a selection costs no more page builds than a plain click: {selecting} > {click}");
        assert_eq!(cx.update(|_, cx| nova_kit::selectable::selected_text(cx)), None, "a plain click selects nothing");
    }

    /// S1: a message's hover has Reply in thread; it opens the message's thread beside the channel (the message on top,
    /// the thread's composer under it), a reply there lands in the thread and not the channel, and the close button
    /// closes it. A reply thread offers no thread of its own (one level, as in Slack).
    #[gpui::test]
    fn reply_in_thread_opens_the_thread_beside_the_channel(cx: &mut TestAppContext) {
        use super::thread_panel as tp;
        init(cx);
        stage(Moment::Thread102);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Channel("site-launch".into()),
                nova_shell::Chrome::Mac,
            )
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        let view = cx.update(|_, cx| thread("site-launch", cx));
        let ix = cx.update(|_, cx| {
            view.read(cx)
                .model
                .items
                .iter()
                .position(|i| matches!(i, data::Item::Message { .. }))
                .unwrap()
        });
        view.update(cx, |v, cx| {
            v.forced.react_hover = Some(ix);
            cx.notify();
        });
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let button = cx
            .debug_bounds(sel(format!("thread-reply-{ix}")))
            .expect("Reply in thread on the hovered message");
        assert!(
            cx.debug_bounds("thread-panel").is_none(),
            "closed before the click"
        );
        cx.simulate_click(button.center(), gpui::Modifiers::none());
        view.update(cx, |v, cx| {
            v.forced.react_hover = None;
            cx.notify();
        });
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        // Panes-plan: the pane's column (hairline and all) is its width; the body sits inside the hairline.
        assert!(cx.debug_bounds("thread-panel").is_some(), "the click opens the thread beside the channel");
        let panel = cx.debug_bounds("side-thread").expect("its column");
        assert!(
            (f32::from(panel.size.width) - tp::PANEL_W).abs() < 0.5,
            "{panel:?}"
        );
        let win = cx.update(|window, _| window.viewport_size());
        assert!(
            panel.right() <= win.width + gpui::px(0.5),
            "inside the window: {panel:?}"
        );
        let parent = cx
            .debug_bounds("thread-panel-parent")
            .expect("the message on top");
        assert!(parent.left() >= panel.left() && parent.right() <= panel.right());
        // The line under the parent has the same air on both sides: the first reply does not sit on it.
        let replies = cx.debug_bounds("thread-panel-replies").expect("the replies under the line");
        assert!(replies.top() - parent.bottom() >= nova_kit::u(nova_kit::units::sp_6), "air under the line: {replies:?} under {parent:?}");
        let child = cx.update(|_, cx| view.read(cx).reply_panel.clone().unwrap().view);
        assert_eq!(
            cx.update(|_, cx| child.read(cx).model.key.to_string()),
            tp::key("site-launch", ix)
        );
        // A reply lands in the thread, never the channel.
        let before = cx.update(|_, cx| view.read(cx).model.items.len());
        child.update(cx, |c, cx| {
            c.on_composer(
                &nova_kit::controls::ComposerEvent::Send {
                    text: "Ship it after the copy pass.".into(),
                    attachments: vec![],
                },
                cx,
            )
        });
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        assert!(
            cx.update(|_, cx| child
                .read(cx)
                .model
                .items
                .iter()
                .any(|i| super::data::Quote::of(i).is_some_and(|q| q.text.contains("copy pass")))),
            "the reply is in the thread"
        );
        assert_eq!(
            cx.update(|_, cx| view.read(cx).model.items.len()),
            before,
            "the channel is untouched"
        );
        assert!(
            !cx.update(|_, cx| <ThreadView as super::reactions::Reacts>::threads(child.read(cx))),
            "a reply thread is one level"
        );
        let close = cx.debug_bounds("thread-panel-close").unwrap();
        cx.simulate_click(close.center(), gpui::Modifiers::none());
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        assert!(cx.debug_bounds("thread-panel").is_none(), "close closes it");
    }

    /// R5: the DM header's Details opens the Pilot's pane beside the conversation (mark, name, Settings, then
    /// Computer, Sessions and Loops); its Settings opens the Pilot's settings, a loop's toggle flips it, and the toggle
    /// closes it again.
    #[gpui::test]
    fn details_lists_three_routines_then_show_all(cx: &mut TestAppContext) {
        use super::details as d;
        init(cx);
        // The motion clock is pinned and every motion runs out after the first frame: on the real clock how far they had
        // run depended on the machine's speed, and at 20-way load a click went unanswered in 40 of 60 runs.
        nova_kit::motion::set_virtual_now(Some(std::time::Instant::now()));
        stage(Moment::Details107d);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac)
        });
        // Tall enough that the open list's Show fewer is on screen under the Details and Library tabs (it sat at
        // y 1101 in the default 1080 window, so its click hit nothing).
        cx.simulate_resize(gpui::size(gpui::px(1920.), gpui::px(1400.)));
        let draw = |cx: &mut gpui::VisualTestContext| {
            for i in 0..3 {
                if i == 1 {
                    nova_kit::motion::run_out();
                }
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        draw(cx);
        let view = cx.update(|_, cx| thread("dm:Lead", cx));
        cx.update(|_, cx| view.update(cx, |v, cx| if !v.details_open { v.toggle_details(cx) }));
        draw(cx);
        assert!(cx.debug_bounds("details-pane").is_some());
        assert_eq!(d::sample().len(), 2, "control: the sample's two routines");
        assert!(cx.debug_bounds("details-loops-more-button").is_none(), "two routines: no Show all");
        // Five routines: three rows, then Show all.
        let five: Vec<d::Loop> = (0..5)
            .map(|i| d::Loop { id: format!("r{i}").into(), name: format!("Routine {i}").into(), ..d::sample()[0].clone() })
            .collect();
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.details_loops = five.clone();
                cx.notify();
            })
        });
        draw(cx);
        let drawn = |cx: &mut gpui::VisualTestContext| {
            (0..5).filter(|i| cx.debug_bounds(format!("details-loop-r{i}").leak()).is_some()).count()
        };
        assert_eq!(drawn(cx), d::LOOPS_SHOWN, "three at a time");
        let more = cx.debug_bounds("details-loops-more-button").expect("Show all under the three");
        cx.simulate_click(more.center(), gpui::Modifiers::none());
        draw(cx);
        assert_eq!(drawn(cx), 5, "Show all lists every routine");
        let fewer = cx.debug_bounds("details-loops-more-button").expect("Show fewer folds them again");
        cx.simulate_click(fewer.center(), gpui::Modifiers::none());
        draw(cx);
        assert_eq!(drawn(cx), d::LOOPS_SHOWN);
        assert!(cx.debug_bounds("details-create-button").is_some(), "New routine stays the last row");
    }

    /// The Model row opens one picker, in place, and it holds every connected agent's
    /// models under their names, not the thread's agent's alone; no second panel opens over it.
    #[gpui::test]
    fn the_details_model_row_opens_one_picker_with_every_connected_model(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Details107d);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
        // A closed popover fades for 80 ms on the real clock, and its ghost takes clicks inside its old place (the selector
        // sat over the Autonomy row): at rest (this thread's, so no other test inherits it) a close is immediate, so the
        // next click reaches the row whatever the timing. Reduce-motion would not hold: the first frame reads the OS's.
        nova_kit::motion::set_rest(true);
        let draw = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        let row = cx.debug_bounds("dm-model").expect("the Model row");
        cx.simulate_click(row.center(), gpui::Modifiers::none());
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        // Orchestrator, Nov 22 (one model picker everywhere): the row opens the chat box's own selector, so a Pilot DM's
        // choice is the chat box's; it lists every connected agent (its provider rail), not the thread's alone.
        assert_eq!(cx.update(|_, cx| nova_kit::overlays::open_id(cx)).as_deref(), Some(crate::pages::foundations::composer::SELECTOR_ID), "the app's one model selector is on top");
        assert!(!cx.update(|_, cx| nova_kit::overlays::is_open(super::dm::ID, cx)), "the settings panel stays shut: one surface");
        let rail = crate::pages::foundations::data::model_providers(gpui::black());
        assert!(rail.len() >= 2, "every connected agent has its own models: {}", rail.len());
        cx.update(nova_kit::overlays::close);
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        // The Autonomy row: a short menu in place, never the panel that repeats Model and Autonomy.
        let row = cx.debug_bounds("dm-settings").expect("the Autonomy row");
        cx.simulate_click(row.center(), gpui::Modifiers::none());
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        assert_eq!(cx.update(|_, cx| nova_kit::overlays::open_id(cx)).as_deref(), Some(super::details::AUTONOMY_MENU), "the autonomy menu is on top");
        assert!(!cx.update(|_, cx| nova_kit::overlays::is_open(super::dm::ID, cx)), "no panel under it");
        let more = cx.debug_bounds("dm-autonomy-menu-dm-autonomy-more").expect("More settings is its last row");
        cx.simulate_click(more.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        // Contract change (no second panel repeating Model and Autonomy over
        // Details): the rest is the Pilot's own page in the Settings sheet over the thread, not a card.
        assert!(!cx.update(|_, cx| nova_kit::overlays::is_open(super::dm::ID, cx)), "More settings opens no card");
        assert_eq!(cx.update(|_, cx| crate::pages::settings::sheet::shown(cx)).as_deref(), Some("pilots/lead"), "More settings opens the Pilot's page");
    }

    #[gpui::test]
    fn the_details_toggle_opens_the_pilots_pane(cx: &mut TestAppContext) {
        use super::details as d;
        init(cx);
        stage(Moment::Details107d);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Dm("Lead".into()),
                nova_shell::Chrome::Mac,
            )
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        let view = cx.update(|_, cx| thread("dm:Lead", cx));
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                if v.details_open {
                    v.toggle_details(cx)
                }
            })
        });
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        assert!(cx.debug_bounds("details-pane").is_none(), "closed: no pane");
        let toggle = cx
            .debug_bounds("dm-title")
            .expect("the Pilot's face and name open Details");
        cx.simulate_click(toggle.center(), gpui::Modifiers::none());
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        assert!(cx.debug_bounds("details-pane").is_some(), "the toggle opens the pane");
        let pane = cx.debug_bounds("side-details").expect("its column");
        assert!(
            (f32::from(pane.size.width) - d::PANE_W).abs() < 0.5,
            "{pane:?}"
        );
        let win = cx.update(|window, _| window.viewport_size());
        assert!(
            pane.right() <= win.width + gpui::px(0.5),
            "the pane is inside the window: {pane:?}"
        );
        for sel in ["details-name", "details-computer", "details-create-loop"] {
            let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel}"));
            assert!(
                b.left() >= pane.left() && b.right() <= pane.right(),
                "{sel} inside the pane"
            );
        }
        // Contract change (removing the clutter): no "Details" line under the name, and the
        // computer is the settings block's third row, read as label and value like the model and autonomy over it.
        assert!(
            cx.debug_bounds("details-sub").is_none(),
            "nothing under the name"
        );
        let (block, model, computer) = (
            cx.debug_bounds("details-model")
                .expect("the settings block"),
            cx.debug_bounds("dm-model").expect("the model row"),
            cx.debug_bounds("details-computer")
                .expect("the computer row"),
        );
        assert!(
            block.contains(&computer.center()) && computer.top() >= model.bottom(),
            "one block: {block:?} {model:?} {computer:?}"
        );
        assert!(
            f32::from(computer.size.height) == d::ROW_H
                && model.size.height == computer.size.height,
            "one row height: {model:?} {computer:?}"
        );
        // More room between a row's words and its control: the model's value sits on the right, its name on the left.
        let (logo, value) = (
            cx.debug_bounds("dm-model-logo").expect("the model's logo"),
            cx.debug_bounds("dm-model-label").expect("the model's name"),
        );
        assert!(
            f32::from(logo.left() - model.left()) >= f32::from(model.size.width) / 2.,
            "the value stands on the right: {logo:?} in {model:?}"
        );
        assert!(
            f32::from(model.right() - value.right()) >= d::ROW_PAD,
            "and keeps its inset: {value:?} in {model:?}"
        );
        // New routine's plus stands on the routines' words, not 12 in from them.
        let (button, routine) = (
            cx.debug_bounds("details-create-button")
                .expect("New routine"),
            cx.debug_bounds("details-loop-brief")
                .expect("a routine row"),
        );
        let pad = nova_kit::controls::ButtonRole::Frequent.padding();
        assert!(
            (f32::from(button.left()) + pad - (f32::from(routine.left()) + d::ROW_PAD)).abs()
                <= 0.5,
            "the plus on the words' edge: {button:?} {routine:?}"
        );
        let rows = super::sessions::rows(&data::items_sessions(3));
        for r in &rows {
            // The row itself is the way into its session thread (audit r4): a needs-you session is
            // actionable from the pane, and its title keeps the width the arrow used to take.
            let row = cx
                .debug_bounds(format!("details-session-{}", r.ix).leak())
                .unwrap_or_else(|| panic!("session {}", r.ix));
            assert!(
                cx.debug_bounds(format!("details-session-{}-open", r.key()).leak())
                    .is_none(),
                "no arrow steals the title's width: {row:?}"
            );
        }
        // A session's state is an icon in its status colour, not only a word; a loop's last run
        // reads as its words (audit r9: the glyph beside the time read as a second schedule glyph).
        let t = cx.update(|_, cx| nova_kit::ActiveTheme::theme(cx).clone());
        // Contract change (the little blue eye read as noise): a sub-thread at work wears no state
        // glyph (no sky eyes); its face leads and its second line shimmers, as a working thread's row does (DECISIONS,
        // Sidebar). Every other state keeps its icon.
        for r in &rows {
            let (glyph, _) = d::state_glyph(r.status, &t);
            let drawn = cx.debug_bounds(format!("details-session-state-{}-{glyph}", r.ix).leak()).is_some();
            if r.status == Some(nova_shell::SessionStatus::Working) {
                assert!(!drawn, "session {} at work wears no {glyph}", r.ix);
                assert!(
                    cx.debug_bounds(format!("details-session-working-{}", r.ix).leak()).is_some(),
                    "session {} at work shimmers its line",
                    r.ix
                );
            } else {
                assert!(drawn, "session {} wears its {glyph} icon", r.ix);
            }
        }
        assert!(
            rows.iter()
                .any(|r| r.status == Some(nova_shell::SessionStatus::Working)),
            "control: the sample has a sub-agent at work"
        );
        assert_eq!(d::last_run("Running now").0, nova_kit::controls::WORKING);
        for (file, code) in [
            ("details.rs", include_str!("details.rs")),
            ("wake.rs", include_str!("wake.rs")),
        ] {
            let drawn = code.split("#[cfg(test)]").next().unwrap_or_default();
            assert!(
                drawn.contains("state_icon(glyph"),
                "control: {file} draws its state glyphs"
            );
            assert!(
                !drawn.contains("icons::icon(glyph"),
                "{file}: a state glyph goes through state_icon"
            );
        }
        // The block lists the Pilot's work, each with its state in words under its title.
        // Contract change: it is named "Sub-threads" and lists the threads the Pilot opened.
        assert_eq!(d::SUBAGENTS, "Sub-threads");
        assert_eq!(
            d::session_line(Some(nova_shell::SessionStatus::NeedsYou)).0,
            nova_shell::SessionStatus::NeedsYou.word()
        );
        assert_eq!(
            super::sessions::PANEL_TITLE,
            d::SUBAGENTS,
            "the right-hand pane names the same sub-threads"
        );
        // A loop's last run wears its state glyph beside its words — the selector
        // carries `details-loop-last-{id}-{glyph}`, so read both from the same sample the pane draws.
        for l in d::sample() {
            let (glyph, _) = d::last_run(&l.last);
            let sel = format!("details-loop-last-{}-{glyph}", l.id);
            assert!(
                cx.debug_bounds(sel.leak()).is_some(),
                "loop {}'s last run reads as {glyph} + words",
                l.id
            );
        }
        // Loading the loops with no store gives the sample's.
        let loops = cx.update(|_, cx| view.read(cx).details_loops.clone());
        assert_eq!(loops, d::sample());
        for l in &loops {
            assert!(
                cx.debug_bounds(format!("details-loop-{}", l.id).leak())
                    .is_some(),
                "loop {}",
                l.id
            );
        }
        // Contract change (T3 Code's switch): a loop row says how often it runs and carries an
        // on/off switch, not play or pause; the row click is the way to edit, so no pencil (audit r9).
        assert!(
            cx.debug_bounds("details-loop-every-triage").is_some(),
            "the row says how often it runs"
        );
        assert!(
            cx.debug_bounds("details-loop-edit-brief").is_none()
                && cx.debug_bounds("details-loop-switch-on-brief").is_some(),
            "a running loop carries only its switch"
        );
        assert!(
            cx.debug_bounds("details-loop-pause-brief").is_none()
                && cx.debug_bounds("details-loop-play-triage").is_none(),
            "no play or pause buttons"
        );
        let off = cx
            .debug_bounds("details-loop-switch-off-triage")
            .expect("a paused loop's switch is off");
        cx.simulate_click(off.center(), gpui::Modifiers::none());
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        assert!(
            cx.update(|_, cx| view
                .read(cx)
                .details_loops
                .iter()
                .find(|l| l.id.as_ref() == "triage")
                .unwrap()
                .enabled),
            "the switch turns a loop on"
        );
        assert!(
            cx.debug_bounds("details-loop-switch-on-triage").is_some(),
            "and it now reads on"
        );
        // A session row says whose it is: the Pilot's own or a sub-agent, with the doer's face.
        let pilot = cx.update(|_, cx| view.read(cx).model.pilot.clone().unwrap().0);
        for r in &rows {
            let (_, sel) = d::session_line(r.status);
            assert_eq!(
                sel, "sub",
                "a spawned session remains a sub-agent even when its mark matches the Pilot"
            );
            assert!(
                cx.debug_bounds(format!("details-session-{sel}-{}", r.ix).leak())
                    .is_some(),
                "session {} shows its {sel} face",
                r.ix
            );
        }
        assert!(
            rows.iter().any(|r| r.who != pilot),
            "the sample has a sub-agent session"
        );
        // Good Company BRAND.md 10 (Nov 19 2026): Settings and the model moved from the header into this pane's Model
        // rows (covered by the dm-settings pop-out test above); the line under the name is the quiet "Details" caption.
        let toggle = cx.debug_bounds("dm-title").unwrap();
        cx.simulate_click(toggle.center(), gpui::Modifiers::none());
        draw(cx);
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        draw(cx);
        assert!(
            cx.debug_bounds("details-pane").is_none(),
            "the toggle closes it"
        );
    }

    /// J3: a session this thread started draws as one session line: at most 520 wide, its mark, title, the state's
    /// word, "3 files" and the chevron, all inside the line. Contract change (everything
    /// under it reads in order): the line is a compact row on its Pilot's tree, a peer line's height, no
    /// longer a 40-tall card.
    #[gpui::test]
    fn a_started_session_draws_as_one_session_line(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Mcp102n);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Channel("site-launch".into()),
                nova_shell::Chrome::Mac,
            )
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let items = cx.update(|_, cx| thread("site-launch", cx).read(cx).model.items.clone());
        let ix = items
            .iter()
            .position(|i| matches!(i, data::Item::Session { .. }))
            .expect("102n starts a session");
        let line = cx
            .debug_bounds(format!("session-line-{ix}").leak())
            .expect("the session line draws");
        assert_eq!(f32::from(line.size.height), items::SESSION_LINE_H);
        assert!(
            f32::from(line.size.width) <= items::SESSION_LINE_MAX_W + 0.01,
            "{line:?}"
        );
        let status = cx
            .debug_bounds(format!("session-line-{ix}-status").leak())
            .expect("the Working dot and word");
        assert!(
            status.left() > line.left() && status.right() < line.right(),
            "{status:?} sits inside {line:?}"
        );
        cx.simulate_click(line.center(), gpui::Modifiers::none());
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(cx.debug_bounds("sessions-panel").is_some(), "the row opens its sub-thread beside the channel");
        let open_ix = cx.update(|_, cx| thread("site-launch", cx).read(cx).active_session);
        assert_eq!(open_ix, Some(ix), "and it is the row's own session, not a duplicate list");
    }

    /// Contract change (a channel is clean, mostly people's text; this replaces the earlier call that it read too
    /// condensed): a chain is folded, running or done, to its one line and what each Pilot reported. A press on the
    /// line opens the hand-offs and working rows; a second press folds them.
    #[gpui::test]
    fn a_running_chain_is_one_line_and_its_results_until_pressed(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Handoff104);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Channel("site-launch".into()),
                nova_shell::Chrome::Mac,
            )
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let items = cx.update(|_, cx| thread("site-launch", cx).read(cx).model.items.clone());
        let r = items::chain(&items, 2).expect("104 chains its hand-offs");
        assert!(items::chain_live(&items[r.clone()]), "Scout still watches");
        let line = cx
            .debug_bounds(format!("trace-{}", r.start).leak())
            .expect("the line heads the chain");
        assert!(
            cx.debug_bounds("handoff-row-2").is_none(),
            "running, and still folded: no hand-off rows"
        );
        // Contract change: one Pilot leads. The lead posts at a person's size and the others'
        // results are forwarded inside its post from the side thread; the line that opens the steps sits under them.
        // It once had one full post per Pilot; before that it was the line first with small result rows under it.
        let said = cx
            .debug_bounds(format!("trace-said-{}", r.start).leak())
            .expect("what the Pilots reported stays in view");
        assert!(
            line.top() >= said.bottom(),
            "the steps line sits under the post: {line:?} under {said:?}"
        );
        let tr = items::trace(&items[r.clone()]);
        assert_eq!(
            tr.lead().map(|m| m.name().to_string()).as_deref(),
            Some("Lead"),
            "the first Pilot called leads"
        );
        let face = cx
            .debug_bounds(format!("trace-face-{}-lead", r.start).leak())
            .expect("the lead posts with its face");
        let person = cx.debug_bounds("msg-mark-0").expect("the person's disc");
        assert_eq!(
            (f32::from(face.size.width), f32::from(face.left())),
            (f32::from(person.size.width), f32::from(person.left())),
            "the lead's face is a person's size, on the same column"
        );
        let posts = tr.said;
        assert_eq!(
            posts
                .iter()
                .map(|s| s.mark.name().to_string())
                .collect::<Vec<_>>(),
            ["Lead", "Shipper", "Scout"],
            "what each Pilot said, in order"
        );
        assert!(
            cx.debug_bounds(format!("trace-fwd-{}-0", r.start).leak())
                .is_none(),
            "the lead's own words are not a forward"
        );
        for k in [1, 2] {
            let fwd = cx
                .debug_bounds(format!("trace-fwd-{}-{k}", r.start).leak())
                .expect("the other Pilots are forwarded");
            assert!(
                fwd.left() > face.right()
                    && fwd.top() > face.top()
                    && fwd.bottom() <= said.bottom(),
                "forward {k} sits inside the lead's post: {fwd:?}"
            );
            let small = cx
                .debug_bounds(format!("trace-fwd-face-{}-{k}", r.start).leak())
                .expect("with its own face");
            assert_eq!(
                f32::from(small.size.width),
                items::FORWARD_FACE,
                "smaller than the lead's"
            );
            // The hand-off arrow, not a rule, says the forward answers to the lead.
            let arrow = cx
                .debug_bounds(format!("trace-fwd-arrow-{}-{k}", r.start).leak())
                .expect("a forward hangs off the arrow");
            assert!(
                arrow.left() >= fwd.left()
                    && arrow.right() <= small.left()
                    && (f32::from(arrow.center().y) - f32::from(small.center().y)).abs() <= 1.0,
                "the arrow leads the forward's face on its line: {arrow:?} {small:?}"
            );
        }
        assert!(
            posts[1].chip.is_some()
                && cx
                    .debug_bounds(format!("trace-made-{}-1", r.start).leak())
                    .is_some(),
            "Shipper's sheet sits in Shipper's forward"
        );
        assert!(
            posts[2].text.is_none()
                && cx
                    .debug_bounds(format!("trace-doing-{}-2", r.start).leak())
                    .is_some(),
            "Scout, still working, says what it is doing in a quiet line"
        );
        assert_eq!(items::sentence("watching"), "Watching");
        // A forward says where it came from beside its name, and the words open that thread.
        let from = cx
            .debug_bounds(format!("trace-from-{}-1", r.start).leak())
            .expect("Shipper's forward says where it came from");
        assert!(
            cx.debug_bounds(format!("trace-from-{}-0", r.start).leak())
                .is_none(),
            "the lead speaks for itself"
        );
        cx.simulate_click(from.center(), gpui::Modifiers::none());
        for _ in 0..2 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(
            cx.debug_bounds("handoff-row-2").is_some(),
            "a press on From thread opens the Pilots' work"
        );
        cx.update(|_, cx| {
            thread("site-launch", cx).update(cx, |v, cx| v.toggle_trace(r.start, cx))
        });
        for _ in 0..2 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let press = |cx: &mut gpui::VisualTestContext| {
            cx.update(|_, cx| {
                thread("site-launch", cx).update(cx, |v, cx| v.toggle_trace(r.start, cx))
            });
            for _ in 0..2 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        press(cx);
        assert!(
            cx.debug_bounds("handoff-row-2").is_some(),
            "a press opens the hand-offs"
        );
        assert!(
            cx.debug_bounds(format!("trace-said-{}", r.start).leak())
                .is_none(),
            "open: the rows say it themselves"
        );
        press(cx);
        assert!(
            cx.debug_bounds("handoff-row-2").is_none(),
            "a second press folds it"
        );
    }

    /// Council 104r (Nov 6 2026): the handoff block's row is 32 tall, the block sits 8 px under the post above it and
    /// 8 px over the report after it.
    /// Contract change (the hierarchy lines take arrows): the block no
    /// longer sits behind a hairline 12 px out. Its rows start one arrow column in from the post's words; a peer's
    /// row draws the hand-off arrow in that column, and a hand-off row, which has its own arrow, leaves it empty.
    #[gpui::test]
    fn the_handoff_block_has_32_px_rows_8_px_around_it_and_hangs_one_arrow_column_in(
        cx: &mut TestAppContext,
    ) {
        init(cx);
        stage(Moment::Report104r);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                nova_shell::Route::Channel("site-launch".into()),
                nova_shell::Chrome::Mac,
            )
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        // The chain is one trace line until it is opened; its rows draw under the line.
        assert!(
            cx.debug_bounds("trace-2").is_some() && cx.debug_bounds("nested-3").is_none(),
            "the chain folds to its line"
        );
        cx.update(|_, cx| thread("site-launch", cx).update(cx, |v, cx| v.toggle_trace(2, cx)));
        for _ in 0..2 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let mut b = |s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s}"));
        let (row, block, peer) = (b("handoff-row-2"), b("nested-2"), b("nested-3"));
        let (above, below, from, line) = (
            b("msg-row-1"),
            b("msg-row-4"),
            b("handoff-from-2"),
            b("trace-2"),
        );
        assert_eq!(
            f32::from(row.size.height),
            items::HANDOFF_ROW,
            "the handoff row's height"
        );
        assert_eq!(
            f32::from(line.top() - above.bottom()),
            items::HANDOFF_GAP,
            "above the block"
        );
        assert_eq!(
            f32::from(below.top() - peer.bottom()),
            items::HANDOFF_GAP,
            "below the block"
        );
        assert_eq!(
            f32::from(from.left() - block.left()),
            items::HANG_W + items::HANDOFF_MARK_PULL,
            "one arrow column in"
        );
        let arrow = b("nested-arrow-3");
        assert!(
            arrow.left() >= peer.left() && f32::from(arrow.right() - peer.left()) <= items::HANG_W,
            "the peer's row hangs off the arrow: {arrow:?} {peer:?}"
        );
        assert!(
            cx.debug_bounds("nested-arrow-2").is_none(),
            "a hand-off row has its own arrow, so its column is empty"
        );
    }

    /// Channels like Slack: a Pilot called into a channel carries a "Pilot" tag after its name, as
    /// Slack tags an app; a person never does, and a DM, a group chat, a coding thread or a nested peer stays bare.
    #[gpui::test]
    fn a_pilot_in_a_channel_is_tagged_beside_its_name(cx: &mut TestAppContext) {
        let pilot = data::Who::Pilot(nova_kit::icons::Mark::Lead);
        let channel = items::ItemUi::default();
        assert!(items::tags_pilot(&pilot, &channel, false), "a channel tags a Pilot");
        let person = data::Who::Person { name: "Priya Shah".into(), initials: "PS".into(), fill: 0 };
        assert!(!items::tags_pilot(&person, &channel, false), "a person is never tagged");
        assert!(!items::tags_pilot(&pilot, &channel, true), "a coding thread's lean reply stays bare");
        for (what, ui) in [
            ("a DM", items::ItemUi { dm: true, ..Default::default() }),
            ("a group chat", items::ItemUi { group: true, ..Default::default() }),
            ("a nested peer", items::ItemUi { nested: true, ..Default::default() }),
            ("a coding thread", items::ItemUi { coding: true, ..Default::default() }),
            ("a thread of turns", items::ItemUi { turns: true, ..Default::default() }),
        ] {
            assert!(!items::tags_pilot(&pilot, &ui, false), "{what} stays bare");
        }
        init(cx);
        stage(Moment::Thread102);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let speakers: Vec<(usize, bool)> = view.read_with(cx, |v, _| {
            v.model
                .items
                .iter()
                .enumerate()
                .filter_map(|(i, it)| match it {
                    data::Item::Message { who, .. } => Some((i, matches!(who, data::Who::Pilot(_)))),
                    _ => None,
                })
                .collect()
        });
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let mut tagged = 0;
        for (ix, is_pilot) in speakers {
            let (Some(name), tag) = (cx.debug_bounds(sel(format!("msg-name-{ix}"))), cx.debug_bounds(sel(format!("msg-pilot-tag-{ix}")))) else {
                continue;
            };
            if !is_pilot {
                assert!(tag.is_none(), "message {ix}: a person's name carries no tag");
                continue;
            }
            let tag = tag.unwrap_or_else(|| panic!("message {ix}: a Pilot's name carries its tag"));
            assert!(name.contains(&tag.center()), "message {ix}: the tag sits in the name row");
            tagged += 1;
        }
        assert!(tagged > 0, "control: 102 names a Pilot");
    }

    /// Channels like Slack (BRAND 2): a mention's name and a replies row's count draw in the link
    /// colour, deep sky on light and sky on dark; the replies row rests with no box and takes it under the pointer.
    #[test]
    fn mentions_and_reply_counts_take_the_link_colour_and_replies_box_only_on_hover() {
        for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
            assert_eq!(refs::mention_ink(&t), t.primary);
            let (rest_fill, rest_line) = items::replies_frame(&t, 0.);
            assert_eq!((rest_fill, rest_line.a), (t.bg, 0.), "at rest the row is a plain line");
            let (hover_fill, hover_line) = items::replies_frame(&t, 1.);
            assert_eq!((hover_fill, hover_line), (t.hover, t.border_card), "under the pointer it takes its box");
        }
    }

    /// What a channel post starts hangs off it, not beside a rule. The side thread's card and the
    /// peer's line each draw the hand-off line (a fluid elbow, once an arrow glyph), in one column that starts at the post's words, so the card and the
    /// peer's face line up; the brain line starts at the words too, with no rule beside it.
    #[gpui::test]
    fn a_posts_side_thread_and_peers_hang_off_arrows_in_one_column(cx: &mut TestAppContext) {
        init(cx);
        stage(Moment::Thread102);
        let view = cx.update(|cx| thread("site-launch", cx));
        let (_root, cx) = cx.add_window_view({
            let view = view.clone();
            move |_, _| Holder(view)
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let ix = view.read_with(cx, |v, _| {
            v.model
                .items
                .iter()
                .position(|i| {
                    matches!(
                        i,
                        data::Item::Message {
                            replies: Some(_),
                            ..
                        }
                    )
                })
                .expect("102 has a side thread")
        });
        let b = |cx: &mut gpui::VisualTestContext, s: String| {
            cx.debug_bounds(sel(s.clone()))
                .unwrap_or_else(|| panic!("{s} is not drawn"))
        };
        let (brain, card, card_arrow) = (
            b(cx, format!("brain-head-{ix}")),
            b(cx, format!("replies-{ix}")),
            b(cx, format!("replies-arrow-{ix}")),
        );
        let (peer, peer_arrow) = (
            b(cx, format!("peer-{}", ix + 1)),
            b(cx, format!("nested-arrow-{}", ix + 1)),
        );
        assert_eq!(
            card_arrow.left(),
            peer_arrow.left(),
            "the two arrows share a column: {card_arrow:?} {peer_arrow:?}"
        );
        assert_eq!(
            card.left(),
            peer.left(),
            "the card and the peer's line start together: {card:?} {peer:?}"
        );
        assert_eq!(
            f32::from(card.left() - brain.left()),
            items::HANG_W,
            "the column starts at the post's words, where the brain line starts"
        );
        assert!(
            card_arrow.top() >= card.top() && card_arrow.bottom() <= card.bottom(),
            "the card's column sits beside the card, not over it"
        );
        // The line was better, made more fluid. Contract change: the corner-arrow glyph is one
        // line now. It rises out of the gap under the post, turns on a round corner into the card's middle, and stops
        // short of the card; the peer's line draws the same stroke from the same column.
        let line = b(cx, format!("replies-arrow-{ix}-line"));
        assert!(
            line.top() < card.top() && line.right() <= card.left(),
            "the line comes down from above the card and stops before it: {line:?} {card:?}"
        );
        assert!(
            (f32::from(line.bottom()) - f32::from(card.center().y)).abs() <= items::ELBOW_STROKE,
            "it turns into the card's middle: {line:?} {card:?}"
        );
        let peer_line = b(cx, format!("nested-arrow-{}-line", ix + 1));
        assert_eq!(
            (peer_line.left(), peer_line.size.width),
            (line.left(), line.size.width),
            "one stroke for both: {peer_line:?} {line:?}"
        );
        // The card says what it opens and who works in it: a tile, the thread's title, the count and the last reply.
        let (tile, last) = (
            b(cx, format!("replies-tile-{ix}")),
            b(cx, format!("replies-last-{ix}")),
        );
        assert!(
            tile.left() > card.left() && last.right() < card.right() && last.top() > tile.top(),
            "{tile:?} {last:?} {card:?}"
        );
        let title = view.read_with(cx, |v, _| match &v.model.items[ix] {
            data::Item::Message {
                replies: Some(r), ..
            } => r.title.clone(),
            _ => unreachable!(),
        });
        assert_eq!(
            title.as_ref(),
            "Signup form",
            "the thread's own title, as the sidebar names it, not a slug"
        );
    }

    /// Contract change (Good Company BRAND.md 1, 3 and 16, Nov 19 2026; was council 105w's two fills and edition 3's
    /// peach): a direct thread's Pilot side is the one grey, told apart by side and corner, and there is no peach in the
    /// product. The secondary words still read at 4.5:1 or more on the grey, the tint and the page, in both themes.
    #[test]
    fn direct_bubbles_take_the_raised_grey_and_the_card_and_secondary_words_hold_4_5_to_1() {
        let hex = |c: gpui::Hsla| {
            let r = c.to_rgb();
            let ch = |v: f32| (v * 255.0).round() as u32;
            (ch(r.r) << 16) | (ch(r.g) << 8) | ch(r.b)
        };
        let light = nova_kit::Theme::light();
        let ink = items::dm_ink(&light);
        assert_ne!(hex(ink.mine), 0xffe6d6, "no peach in the product");
        assert_eq!(
            hex(ink.pilot),
            hex(light.fill),
            "the Pilot's bubble is the grey"
        );
        for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
            let ink = items::dm_ink(&t);
            assert_eq!(
                (hex(ink.mine), hex(ink.pilot), hex(ink.text)),
                (hex(t.fill), hex(t.fill), hex(t.text1)),
                "{:?}: the kit's grey on both sides",
                t.mode
            );
            for (name, fill) in [("mine", ink.mine), ("pilot", ink.pilot), ("page", t.bg)] {
                let words = nova_kit::marks::palette::contrast(hex(ink.text), hex(fill));
                let quiet = nova_kit::marks::palette::contrast(hex(ink.secondary), hex(fill));
                assert!(
                    words >= 4.5 && quiet >= 4.5,
                    "{:?} {name}: words {words:.2}, secondary {quiet:.2}",
                    t.mode
                );
            }
            // Contract change (DECISIONS, Pilot chat: "the user's bubble tinted in the Pilot's colour"; BRAND.md
            // 3: 10%): in a Pilot's own DM the person's bubble takes a tenth of that Pilot's ink, the hue's dark step in
            // dark, and stays the grey elsewhere. Every swatch a Pilot can wear keeps both inks at 4.5:1 on its tint.
            assert_eq!(hex(items::mine_fill(None, &t)), hex(t.fill), "{:?}: no host, the grey", t.mode);
            for sw in nova_kit::marks::palette::all() {
                let tint = items::bubble_tint(gpui::rgb(sw.ink(t.mode)).into(), &t);
                assert_ne!(hex(tint), hex(t.fill), "{:?} {}: tinted, not the grey", t.mode, sw.name);
                let words = nova_kit::marks::palette::contrast(hex(ink.text), hex(tint));
                let quiet = nova_kit::marks::palette::contrast(hex(ink.secondary), hex(tint));
                assert!(words >= 4.5 && quiet >= 4.5, "{:?} {}: words {words:.2}, secondary {quiet:.2}", t.mode, sw.name);
            }
            let lead = items::mine_fill(Some(nova_kit::icons::Mark::Lead), &t);
            assert_eq!(hex(lead), hex(items::bubble_tint(nova_kit::icons::Mark::Lead.color(&t), &t)), "{:?}: Lead's DM wears Lead's ink", t.mode);
        }
    }

    /// b10b and b10e: the effort flyout stood beside the model menu, never over it, on every frame it was drawn (the
    /// frame after the menu was first measured once drew it from the menu's earlier place, over its names). Contract
    /// change (provider, favorites, models, reasoning levels, and at the bottom the Permission
    /// access modes): the levels are the menu's own column. Over a coding thread's box and over New's box in a
    /// 1000-wide window, with the keys staged in the levels, the column is right of the list and inside the menu on
    /// every frame it is drawn, and the menu is whole in the window.
    #[gpui::test]
    fn the_reasoning_column_stands_inside_the_picker_whole_in_the_window(cx: &mut TestAppContext) {
        init(cx);
        for (route, key, w) in [
            (crate::pages::surfaces::scene_route("changes"), crate::pages::surfaces::SAMPLE_THREAD, nova_kit::units::WINDOW_W),
            (nova_shell::Route::NewThread, "new", 1000.),
        ] {
            stage(Moment::Picker10);
            let (_nova, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
            cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(nova_kit::units::WINDOW_H)));
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
                cx.run_until_parked();
            }
            let composer = cx.update(|_, cx| thread(key, cx).read(cx).composer.clone());
            assert!(cx.debug_bounds(format!("composer-{key}-model").leak()).is_some(), "{key} at {w}: the box shows its model");
            cx.update(|window, cx| {
                crate::pages::foundations::model_menu::stage_effort_flyout();
                nova_kit::controls::composer::Composer::open_model(&composer, window, cx);
            });
            let mut drawn = 0;
            for frame in 0..6 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
                let (Some(menu), Some(list), Some(col)) = (cx.debug_bounds("model-menu"), cx.debug_bounds("model-menu-list"), cx.debug_bounds("model-menu-effort")) else {
                    cx.run_until_parked();
                    continue;
                };
                drawn += 1;
                let edge = gpui::px(0.5);
                assert!(col.left() >= list.right() - edge, "{w} frame {frame}: the column is right of the list: {col:?} {list:?}");
                assert!(col.left() >= menu.left() && col.right() <= menu.right() + edge && col.top() >= menu.top() - edge && col.bottom() <= menu.bottom() + edge, "{w} frame {frame}: inside the menu: {col:?} {menu:?}");
                assert!(cx.debug_bounds("model-menu-zone:reasoning").is_some(), "{w} frame {frame}: the keys are in the levels");
                let win = cx.update(|w, _| w.viewport_size());
                assert!(menu.left() >= gpui::px(0.) && menu.right() <= win.width && menu.top() >= gpui::px(0.) && menu.bottom() <= win.height, "{w} frame {frame}: whole in the window: {menu:?} {win:?}");
                cx.run_until_parked();
            }
            assert!(drawn > 0, "{w}: the column was drawn");
            cx.update(nova_kit::overlays::close);
        }
    }

    /// The picker opens beside the box, never on it (as T3 Code's): its foot stands a gap above the box's top edge, its
    /// right edge on the model button's, in a coding thread and on New at the default window, 720 high and the
    /// smallest window. On New it covers neither the box nor, where its dock has the room (the default window and 720
    /// high), the Coding thread | Chat channel switch over it; at the smallest window it stands over the switch rather
    /// than shorter (contract change, coordinator Nov 30: "overlap the coding/chat toggle rather than shrink further").
    #[gpui::test]
    fn the_picker_stands_clear_of_the_box_right_on_the_model_button(cx: &mut TestAppContext) {
        init(cx);
        let sizes = [(nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H), (nova_kit::units::WINDOW_W, 720.), (nova_kit::units::WINDOW_MIN_W, 480.)];
        for (route, key) in [(crate::pages::surfaces::scene_route("changes"), crate::pages::surfaces::SAMPLE_THREAD), (nova_shell::Route::NewThread, "new")] {
            for (w, h) in sizes {
                stage(Moment::Picker10);
                let r = route.clone();
                let (_nova, cx) = cx.add_window_view(move |_, _| crate::Nova::new(r, nova_shell::Chrome::Mac));
                cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(h)));
                for _ in 0..3 {
                    cx.update(|window, cx| window.draw(cx).clear(cx));
                    cx.run_until_parked();
                }
                // The smallest window folds a thread's box beside its pane: the pane closed, the box stands.
                if w < 1000. && key != "new" {
                    let close = cx.debug_bounds("pane-close").unwrap_or_else(|| panic!("{key} at {w}x{h}: the pane's close"));
                    cx.simulate_click(close.center(), gpui::Modifiers::none());
                    for _ in 0..3 {
                        cx.update(|window, cx| window.draw(cx).clear(cx));
                        cx.run_until_parked();
                    }
                }
                let composer = cx.update(|_, cx| thread(key, cx).read(cx).composer.clone());
                cx.update(|window, cx| nova_kit::controls::composer::Composer::open_model(&composer, window, cx));
                for _ in 0..3 {
                    cx.update(|window, cx| window.draw(cx).clear(cx));
                    cx.run_until_parked();
                }
                let tag = format!("{key} at {w}x{h}");
                let menu = cx.debug_bounds("model-menu").unwrap_or_else(|| panic!("{tag}: the menu is drawn"));
                let boxed = cx.debug_bounds(format!("composer-{key}-box").leak()).unwrap_or_else(|| panic!("{tag}: the box is drawn"));
                let chip = cx.debug_bounds(format!("composer-{key}-model").leak()).unwrap_or_else(|| panic!("{tag}: the model button is drawn"));
                assert!(!menu.intersects(&boxed), "{tag}: the menu stands clear of the box: {menu:?} {boxed:?}");
                if key == "new" && h >= 720. {
                    let kinds = cx.debug_bounds("start-kind").unwrap_or_else(|| panic!("{tag}: the switch is drawn"));
                    assert!(!menu.intersects(&kinds), "{tag}: the menu stands clear of the switch over the box: {menu:?} {kinds:?}");
                }
                if menu.bottom() <= boxed.top() {
                    assert!(boxed.top() - menu.bottom() >= gpui::px(8. - 0.5), "{tag}: a gap over the box: {menu:?} {boxed:?}");
                }
                let win = cx.update(|w, _| w.viewport_size());
                assert!(menu.left() >= gpui::px(0.) && menu.right() <= win.width && menu.top() >= gpui::px(0.) && menu.bottom() <= win.height, "{tag}: whole in the window: {menu:?} {win:?}");
                if w == nova_kit::units::WINDOW_W {
                    assert!((menu.right() - chip.right()).abs() <= gpui::px(0.5), "{tag}: right on the model button: {menu:?} {chip:?}");
                    assert!(menu.bottom() <= boxed.top(), "{tag}: over the box, as T3 Code's: {menu:?} {boxed:?}");
                }
                // The access list over the bar's button stands clear of them too: shorter where the room is short.
                let access = cx.debug_bounds("model-menu-access").unwrap_or_else(|| panic!("{tag}: the access button"));
                cx.simulate_click(access.center(), gpui::Modifiers::none());
                for _ in 0..3 {
                    cx.update(|window, cx| window.draw(cx).clear(cx));
                    cx.run_until_parked();
                }
                let pop = cx.debug_bounds("model-menu-access-pop").unwrap_or_else(|| panic!("{tag}: the access list opens"));
                assert!(!pop.intersects(&boxed), "{tag}: the access list stands clear of the box: {pop:?} {boxed:?} (menu {menu:?}, button {access:?})");
                if key == "new" && h >= 720. {
                    let kinds = cx.debug_bounds("start-kind").unwrap_or_else(|| panic!("{tag}: the switch is drawn"));
                    assert!(!pop.intersects(&kinds), "{tag}: the access list stands clear of the switch: {pop:?} {kinds:?}");
                }
                assert!(pop.bottom() <= access.top(), "{tag}: the access list opens up from its button: {pop:?} {access:?}");
                // Its levels whole or not shown, its fold faded where more are under it.
                let words: Vec<String> = ["claude", "codex", "pi", "gemini"].iter().flat_map(|k| nova_data::seq_shell::agents::levels_of(k).iter().map(|l| format!("model-menu-access-{}", l.word))).collect();
                let scroll = cx.debug_bounds("model-menu-access-scroll").unwrap_or_else(|| panic!("{tag}: the access list's levels"));
                let mut under = false;
                for (name, b) in cx.debug_selectors() {
                    if !words.contains(&name) {
                        continue;
                    }
                    let cut = |edge: gpui::Pixels| b.top() < edge - gpui::px(0.5) && b.bottom() > edge + gpui::px(0.5);
                    assert!(!cut(scroll.bottom()), "{tag}: {name} {b:?} is cut by the access list {scroll:?}");
                    under |= b.top() >= scroll.bottom() - gpui::px(0.5);
                }
                assert_eq!(under, cx.debug_bounds("model-menu-more-fade:access").is_some(), "{tag}: the access list fades its fold exactly when more is under");
                cx.update(nova_kit::overlays::close);
                // The layer's size is the app's: a window left open would lend the next one its own.
                cx.update(|w, _| w.remove_window());
                cx.run_until_parked();
            }
        }
    }

    /// The picker's place, the standard popover placement (coordinator, Nov 30): on the roomier side of the box's dock
    /// where that side holds MIN_ROWS rows; else on the roomier side of the box alone (over New's switch rather than
    /// shorter); never on the box. It shows MIN_ROWS whole rows wherever a side of the box has the room; no column cuts a
    /// row (each row the list, the levels column or the rail draws is inside it whole, or not in it), a column with more
    /// under its fold fades there, and the rail's gear stands in its own slot under its icons, never on one. New at 600 high is the fallback (its dock has the room on neither side); the smallest window
    /// has the room on neither side of the box, so the menu is shorter there, its rows whole.
    #[gpui::test]
    fn the_picker_holds_five_whole_rows_where_a_side_of_the_box_has_the_room(cx: &mut TestAppContext) {
        use crate::pages::foundations::model_menu::{min_h, MIN_ROWS};
        init(cx);
        let row_h = nova_kit::controls::menu::ROW_H;
        let thread_key = crate::pages::surfaces::SAMPLE_THREAD;
        // The agents on the rail: three connected (b5's Claude, Cursor and xAI), or every one the catalog has.
        let three = Some(["claude", "cursor", "grok"]);
        let cases = [
            ("new", (nova_kit::units::WINDOW_W, 600.), "new-start", three),
            ("new", (nova_kit::units::WINDOW_W, 600.), "new-start", None),
            ("new", (nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H), "new-start", three),
            ("new", (nova_kit::units::WINDOW_MIN_W, 480.), "new-start", three),
            (thread_key, (nova_kit::units::WINDOW_W, 600.), "composer-column", three),
            (thread_key, (nova_kit::units::WINDOW_MIN_W, 480.), "composer-column", three),
        ];
        for (key, (w, h), dock_sel, kinds) in cases {
            stage(Moment::Picker10);
            let route = if key == "new" { nova_shell::Route::NewThread } else { crate::pages::surfaces::scene_route("changes") };
            let (_nova, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
            cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(h)));
            let settle = |cx: &mut gpui::VisualTestContext| {
                for _ in 0..3 {
                    cx.update(|window, cx| window.draw(cx).clear(cx));
                    cx.run_until_parked();
                }
            };
            settle(cx);
            if w < 1000. && key != "new" {
                let close = cx.debug_bounds("pane-close").expect("the pane's close");
                cx.simulate_click(close.center(), gpui::Modifiers::none());
                settle(cx);
            }
            let tag = format!("{key} at {w}x{h}");
            let input = cx.debug_bounds(format!("composer-{key}-box").leak()).unwrap_or_else(|| panic!("{tag}: the box"));
            let dock = cx.debug_bounds(dock_sel).unwrap_or_else(|| panic!("{tag}: the dock"));
            let composer = cx.update(|_, cx| thread(key, cx).read(cx).composer.clone());
            cx.update(|window, cx| nova_kit::controls::composer::Composer::open_model(&composer, window, cx));
            cx.update(|_, cx| {
                let connected = kinds.map(|k| k.iter().map(|k| k.to_string()).collect());
                crate::pages::foundations::composer::shared_picker(cx).update(cx, |p, _| p.connected = connected);
            });
            settle(cx);
            let tag = format!("{tag} with {}", kinds.map_or("every agent".to_string(), |k| k.join(", ")));
            let menu = cx.debug_bounds("model-menu").unwrap_or_else(|| panic!("{tag}: the menu"));
            assert!(!menu.intersects(&input), "{tag}: never on the box: {menu:?} {input:?}");
            // The rule, from what is drawn: the roomier side of the dock where it holds MIN_ROWS rows, else of the box.
            let room = |s: gpui::Bounds<gpui::Pixels>| (f32::from(s.top()) - 16., h - f32::from(s.bottom()) - 16.);
            let (dock_up, dock_down) = room(dock);
            let (box_up, box_down) = room(input);
            let (span, up) = if dock_up.max(dock_down) >= min_h() { (dock, dock_up >= dock_down) } else { (input, box_up >= box_down) };
            if up {
                assert!(menu.bottom() <= span.top(), "{tag}: over its span, the roomier side: {menu:?} {span:?}");
            } else {
                assert!(menu.top() >= span.bottom(), "{tag}: under its span, the roomier side: {menu:?} {span:?}");
            }
            if key == "new" && h == 600. {
                assert!(dock_up.max(dock_down) < min_h(), "{tag}: control: the dock has the room on neither side ({dock_up} {dock_down})");
            }
            // Whole rows only, MIN_ROWS of them where a side of the box has the room, the fade where more is under.
            let list = cx.debug_bounds("model-menu-list").unwrap_or_else(|| panic!("{tag}: the list"));
            let levels = cx.debug_bounds("model-menu-levels");
            let rail = cx.debug_bounds("model-menu-rail-list").unwrap_or_else(|| panic!("{tag}: the rail"));
            let gear = cx.debug_bounds("model-menu-manage").unwrap_or_else(|| panic!("{tag}: the rail's gear"));
            let mut shown = 0;
            let (mut list_more, mut levels_more) = (false, false);
            for (name, b) in cx.debug_selectors() {
                let col = if (name.starts_with("model-menu-row-") && !name.contains(':')) || name == "model-menu-older" {
                    Some((list, &mut list_more, true))
                } else if name.starts_with("model-menu-level-") && !name.contains(':') && !name.starts_with("model-menu-level-default-") {
                    levels.map(|l| (l, &mut levels_more, false))
                } else {
                    None
                };
                let Some((col, below, is_list)) = col else { continue };
                let cut = |edge: gpui::Pixels| b.top() < edge - gpui::px(0.5) && b.bottom() > edge + gpui::px(0.5);
                assert!(!cut(col.bottom()) && !cut(col.top()), "{tag}: {name} {b:?} is cut by its column {col:?}");
                if b.top() >= col.bottom() - gpui::px(0.5) {
                    *below = true;
                } else if is_list && b.bottom() <= col.bottom() + gpui::px(0.5) && b.top() >= col.top() - gpui::px(0.5) {
                    shown += 1;
                }
            }
            assert_eq!(list_more, cx.debug_bounds("model-menu-more-fade:list").is_some(), "{tag}: the list fades its fold exactly when more is under it");
            assert_eq!(levels_more, cx.debug_bounds("model-menu-more-fade:levels").is_some(), "{tag}: the levels fade their fold exactly when more is under");
            // The rail (coordinator, Nov 30, b6): whole icons over its fold. Where more are under, the fold is the room
            // under the last whole icon: the fade there, never on that icon, and the next icon's top peeking out under it.
            let fold = cx.debug_bounds("model-menu-more-fade:rail");
            let whole_end = fold.map_or(rail.bottom(), |f| f.top());
            let tabs: Vec<_> = cx.debug_selectors().into_iter().filter(|(n, _)| n.starts_with("model-menu-tab-") && !n.contains(':')).collect();
            let whole = |b: &gpui::Bounds<gpui::Pixels>| b.top() >= rail.top() - gpui::px(0.5) && b.bottom() <= whole_end + gpui::px(0.5);
            for (name, b) in &tabs {
                if b.bottom() <= rail.top() + gpui::px(0.5) || b.top() >= rail.bottom() - gpui::px(0.5) {
                    continue;
                }
                // What is drawn of it (the rail clips it) never meets the gear.
                let seen = gpui::Bounds::from_corners(gpui::point(b.left(), b.top().max(rail.top())), gpui::point(b.right(), b.bottom().min(rail.bottom())));
                assert!(!seen.intersects(&gear), "{tag}: {name} {seen:?} under the gear {gear:?}");
                let peeks = fold.is_some_and(|f| b.top() >= f.top() - gpui::px(0.5) && b.top() < f.bottom() - gpui::px(0.5));
                assert!(whole(b) || peeks, "{tag}: {name} {b:?} is whole over the fold or peeks out under its fade {fold:?} on {rail:?}");
            }
            let rail_more = tabs.iter().any(|(_, b)| b.bottom() > rail.bottom() + gpui::px(0.5));
            assert_eq!(rail_more, fold.is_some(), "{tag}: the rail fades its fold exactly when more icons are under: {tabs:?} {rail:?}");
            if let Some(f) = fold {
                let by_bottom = |a: &&(String, gpui::Bounds<gpui::Pixels>), b: &&(String, gpui::Bounds<gpui::Pixels>)| a.1.bottom().partial_cmp(&b.1.bottom()).unwrap();
                let last = tabs.iter().filter(|(_, b)| whole(b)).max_by(by_bottom).unwrap_or_else(|| panic!("{tag}: a whole icon over the fold"));
                assert!(f.top() >= last.1.bottom() - gpui::px(0.5), "{tag}: the fade starts under the last whole icon {}, never on it: {f:?} {:?}", last.0, last.1);
                let next = tabs.iter().filter(|(_, b)| b.top() >= last.1.bottom() - gpui::px(0.5)).min_by(by_bottom).unwrap_or_else(|| panic!("{tag}: an icon under the fold"));
                assert!(next.1.top() >= f.top() && next.1.top() < f.bottom() - gpui::px(0.5), "{tag}: the next icon {} peeks out under the fade: {:?} {f:?}", next.0, next.1);
                // The fold costs no slot it does not need: the next icon with a fold under it would not fit over the gear.
                assert!(next.1.bottom() + f.size.height > gear.top() + gpui::px(0.5), "{tag}: {} would stand whole over a fold: {:?} {f:?} {gear:?}", next.0, next.1);
            }
            assert!(gear.top() >= rail.bottom() - gpui::px(0.5), "{tag}: the gear in its own slot under the rail's icons: {gear:?} {rail:?}");
            let on = cx.debug_selectors().into_iter().find(|(n, _)| n.starts_with("model-menu-tab-") && n.ends_with(":on")).unwrap_or_else(|| panic!("{tag}: a tab is on"));
            assert!(whole(&on.1), "{tag}: the open tab {} is shown whole over the rail's fold: {:?} {rail:?} {fold:?}", on.0, on.1);
            // Every agent that fits over the gear's slot is on the rail where none is under its fold.
            let agents: Vec<_> = tabs.iter().filter(|(n, _)| n != "model-menu-tab-Favourites").collect();
            for (name, b) in &agents {
                let fits = b.top() >= rail.top() - gpui::px(0.5) && b.bottom() <= gear.top() + gpui::px(0.5);
                assert!(fold.is_some() || !fits || whole(b), "{tag}: {name} {b:?} fits over the gear {gear:?} but the rail {rail:?} stops short of it");
            }
            let on_rail = agents.iter().filter(|(_, b)| whole(b)).count();
            assert!(on_rail >= 1, "{tag}: an agent on the rail: {agents:?} {rail:?}");
            if key == "new" && h == 600. && kinds.is_some() {
                // Coordinator, Nov 30 (b5-new-600): three agents, room for three over the gear: all three, no fold.
                assert_eq!(agents.len(), 3, "{tag}: control: three agents offered: {agents:?}");
                assert!(on_rail == 3 && !rail_more, "{tag}: every agent is on the rail, no fold: {on_rail} of {agents:?} in {rail:?}");
            }
            if kinds.is_none() || (key == "new" && w < 1000.) {
                // The overflow: more agents than slots, the last on the rail whole (above), the fade on.
                assert!(on_rail < agents.len() && rail_more, "{tag}: control: the rail overflows here: {on_rail} of {}", agents.len());
            }
            // New's row under the picker fades out while it stands over it, and only then.
            if key == "new" {
                let hero = cx.debug_bounds("start-hero").unwrap_or_else(|| panic!("{tag}: the hero row"));
                assert_eq!(cx.debug_bounds("start-hero:hushed").is_some(), menu.intersects(&hero), "{tag}: the hero row fades exactly when the picker stands over it: {menu:?} {hero:?}");
            }
            if box_up.max(box_down) >= min_h() {
                assert!(shown >= MIN_ROWS || !list_more, "{tag}: at least {MIN_ROWS} whole rows where a side has the room (or every row), {shown} shown in {list:?}");
                assert!(list.size.height >= gpui::px(MIN_ROWS as f32 * row_h), "{tag}: the list holds {MIN_ROWS} rows: {list:?}");
            } else {
                let rows = (f32::from(list.size.height) - 6.) / row_h;
                assert!(shown >= 1 && (rows - rows.round()).abs() < 0.05, "{tag}: no side has the room: the list is shorter, in whole rows: {shown} {list:?}");
            }
            cx.update(nova_kit::overlays::close);
            settle(cx);
            assert!(cx.debug_bounds("start-hero:hushed").is_none(), "{tag}: the hero row is back once the picker closes");
            // The layer's size is the app's: a window left open would lend the next one its own.
            cx.update(|w, _| w.remove_window());
            cx.run_until_parked();
        }
    }

    /// B10b: the menu on a Pilot's thread ends with a divider and "Save as this Pilot's model"; a thread with no
    /// Pilot has no such row.
    #[gpui::test]
    fn the_model_menu_ends_with_save_as_the_pilots_model_only_on_a_pilots_thread(
        cx: &mut TestAppContext,
    ) {
        init(cx);
        for (m, saves) in [(Moment::Picker10Pilot, true), (Moment::Picker10Menu, false)] {
            stage(m);
            // The picker is a coding thread's: a channel has no model to pick.
            let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(crate::pages::surfaces::scene_route("changes"), nova_shell::Chrome::Mac));
            for _ in 0..4 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
                cx.run_until_parked();
            }
            assert!(
                cx.debug_bounds("model-menu").is_some(),
                "{m:?}: the menu is open"
            );
            assert_eq!(cx.debug_bounds("model-menu-save").is_some(), saves, "{m:?}");
            if saves {
                // Contract change (the Permission access modes at the bottom): Save
                // stands in the bar under the list, beside the access button.
                let (save, list) = (
                    cx.debug_bounds("model-menu-save").unwrap(),
                    cx.debug_bounds("model-menu-list").unwrap(),
                );
                assert!(
                    save.origin.y >= list.origin.y + list.size.height,
                    "the last row, below the models"
                );
            }
            cx.update(nova_kit::overlays::close);
        }
    }

    /// A channel has no model to pick: its box shows no model and Ctrl+Shift+M opens no model menu there (a Pilot, or
    /// a model whose provider is added, is @-mentioned instead). Control: the same keys open it in a coding thread.
    #[gpui::test]
    fn a_channel_composer_has_no_model_picker(cx: &mut TestAppContext) {
        init(cx);
        cx.update(nova_kit::controls::composer::bind_keys);
        for (route, key, picks) in [
            (nova_shell::Route::Channel("site-launch".into()), "site-launch", false),
            (crate::pages::surfaces::scene_route("changes"), crate::pages::surfaces::SAMPLE_THREAD, true),
        ] {
            let (_nova, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
                cx.run_until_parked();
            }
            assert_eq!(cx.debug_bounds(format!("composer-{key}-model").leak()).is_some(), picks, "{key}: the model in the box");
            let composer = cx.update(|_, cx| thread(key, cx).read(cx).composer.clone());
            // A stored channel's box carries its thread's model name (`ThreadView::new`), as the sample's coding box does.
            composer.update(cx, |c, _| c.config.model = "Sonnet 5.5".into());
            let focus = cx.update(|_, cx| composer.read(cx).text_focus(cx));
            cx.update(|w, cx| w.focus(&focus, cx));
            cx.simulate_keystrokes("ctrl-shift-m");
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
                cx.run_until_parked();
            }
            assert_eq!(cx.debug_bounds("model-menu").is_some(), picks, "{key}: Ctrl+Shift+M opens the model menu");
            cx.update(nova_kit::overlays::close);
        }
    }

    /// No scene shows the model chip or its menu over a channel's box (a channel has no model to pick): every chip and
    /// menu scene in the registry stands in a coding thread.
    #[test]
    fn the_model_picker_scenes_stand_in_a_coding_thread() {
        let picker: Vec<_> = crate::registry::SCENES.iter().filter(|s| s.name.starts_with("model-chip") || s.name.starts_with("model-menu")).collect();
        assert!(picker.len() >= 4, "the chip and menu scenes: {:?}", picker.iter().map(|s| s.id).collect::<Vec<_>>());
        for s in picker {
            let route = (s.route)();
            assert!(!matches!(route, nova_shell::Route::Channel(_)), "{}: {route:?} is a channel", s.id);
        }
    }

    /// B10b: Ctrl+Shift+M opens the model menu while the composer has focus.
    #[gpui::test]
    fn ctrl_shift_m_opens_the_model_menu_from_the_composer(cx: &mut TestAppContext) {
        init(cx);
        cx.update(nova_kit::controls::composer::bind_keys);
        stage(Moment::Picker10);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                // Only a coding box holds a model (Fable decision, Nov 23): New's, not a channel's.
                nova_shell::Route::NewThread,
                nova_shell::Chrome::Mac,
            )
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
        }
        assert!(
            cx.debug_bounds("model-menu").is_none(),
            "closed to begin with"
        );
        let composer = cx.update(|_, cx| thread("new", cx).read(cx).composer.clone());
        let focus = cx.update(|_, cx| composer.read(cx).text_focus(cx));
        cx.update(|w, cx| w.focus(&focus, cx));
        cx.simulate_keystrokes("ctrl-shift-m");
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
        }
        assert!(
            cx.debug_bounds("model-menu").is_some(),
            "the binding opens the menu"
        );
        cx.update(nova_kit::overlays::close);
    }
}
