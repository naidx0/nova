//! The thread view: one per channel, DM or new thread. It owns the thread's model, the virtualised
//! message list (bottom-aligned, so the newest message sits above the composer), the composer, the
//! goal tray and the overlays (link card, thread preview, DM settings, scoped search).
//!
//! Turns are simulated on fixtures: a send in a DM (or a channel message that @mentions a pilot)
//! shows the thinking row with the live mark, then a reply. `/btw` asks a side question that is
//! answered while the turn keeps going (back end: `turn_aside` on feat/chat-backends).

use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    actions, canvas, div, list, prelude::*, px, AnyElement, App, Context, DispatchPhase, Entity,
    FocusHandle, Focusable, HitboxBehavior, KeyBinding, ListAlignment, ListSizingBehavior,
    ListState, ScrollDelta, ScrollEvent, SharedString, Subscription, Task, Window,
};
use nova_kit::controls::composer::{Face, Tail};
use nova_kit::controls::{
    AreaStyle, Composer, ComposerConfig, ComposerEvent, TextArea, TextAreaEvent,
};
use nova_kit::icons::Mark;
use nova_kit::motion::{self, ease, present, Glide, Transition, Tween};
use nova_kit::units::radius;
use nova_kit::{u, ActiveTheme, MarkState};

use super::data::{self, spans, Goal, Item, Kind, Step, StepState, ThreadModel, Who};
use nova_data::sequence_core::groupchat::OwnRun;
use super::items::{self, ItemUi};
use super::tray;

actions!(nova_chat, [EditLastQueued]);

/// The key context of a thread view.
pub const CONTEXT: &str = "ChatThread";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("alt-up", EditLastQueued, Some(CONTEXT))]);
}

/// States a scene freezes (the reference draws a hover or a drag mid-way).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Forced {
    pub link_card: bool,
    pub thread_preview: bool,
    pub option_hover: Option<usize>,
    pub error_hover: bool,
    /// 103: the queue item lifted mid-drag, with the drop line above it.
    pub queue_drag: Option<usize>,
    pub queue_hover: Option<usize>,
    /// The queue chip's popover held open.
    pub queue_open: bool,
    pub settings: bool,
    pub search: Option<&'static str>,
    /// 102c: the composer's "+" menu opened once (a plain channel's: no Model row, Commands).
    pub plus_menu: bool,
    /// 102t: the "+" menu's list that opens beside it ("tools", "skills").
    pub plus_sub: Option<&'static str>,
    /// 102h: the header's more menu opened once (the thread's menu).
    pub more_menu: bool,
    /// 102qm: the quote button under the staged selection pressed once (its menu of targets open).
    pub quote_menu: bool,
    /// 102sn, 102sp: the Add people sheet opened once: the notice (false) or the people (true).
    pub share_sheet: Option<bool>,
    /// 102r: this message held hovered, its add-reaction button out.
    pub react_hover: Option<usize>,
    /// A scene holds the reader up the thread: the "Scroll to end" pill shows.
    pub scroll_end: bool,
    /// 102se: how far the scene's reader is scrolled up the thread, applied once its rows are laid out.
    pub scroll_up: f32,
    /// 102u: this pill (item, pill) held with its tooltip open.
    pub status_tip: Option<(usize, usize)>,
}

/// What an inline editor is editing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditTarget {
    Queue(usize),
    GoalTitle,
}

/// Where the thread view's turn stands (ticket 486): the one field that owns the lifecycle the
/// audit found spread across four - the task, the composer's stop pill, the `Item::Thinking` row
/// and the Pilot's mark. The audit's "thinking" and "streaming" are one `Running` (the mark
/// transforms within it); done, failed and stopped are [`TurnRest`], moves back to `Idle`, never
/// states the view dwells in.
pub enum TurnUi {
    /// No turn: the composer sends, nothing thinks.
    Idle,
    /// A turn is in flight; the task streams it (dropping it cancels the stream).
    Running(Task<()>),
}

impl TurnUi {
    /// A turn's task drives it.
    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running(_))
    }

    /// No turn.
    pub fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }
}

/// The moves a turn knows (ticket 486). `ThreadView::turn_move` is the only writer of the
/// lifecycle's fields, so they move together or not at all; a move the machine does not know is
/// refused with a plain error.
pub(crate) enum TurnGo {
    /// A turn starts: `task` drives it and `thinking` is the row it opens with.
    Start { task: Task<()>, thinking: Item },
    /// The turn rests.
    End(TurnRest),
}

/// How a running turn rests (the audit's done/failed/stopped).
#[allow(clippy::large_enum_variant)] // Replied(Item) is the rare variant; boxing it touches the 2 private construction sites for no gain
pub(crate) enum TurnRest {
    /// The sample's answer takes the thinking row's place; the Pilot works on.
    Replied(Item),
    /// A turn on the store ended: its builder hears done, every thinking row is spent, the list
    /// re-seats on the tail, and the Pilot settles - Done, or the sag on an error reply.
    Done,
    /// The person stopped it: the thinking row goes where it stands, running steps settle (a folded
    /// activity's `closing` line keeps no live dot), and the Pilot idles.
    Stopped,
}

/// The first message's distance under the header's divider, and the composer's above the window's bottom (council
/// 102w and 104r, Nov 6 2026).
pub const FIRST_GAP: f32 = 48.0;
/// The one inset every chat box keeps above the window's floor (nothing hangs under the box; it was
/// 36, the strip's 6 / 24 / 6).
pub const COMPOSER_FOOT: f32 = nova_kit::units::sp_8;
/// The plain inset a focus card's answer bar keeps above its floor (the first run, New Pilot). Every chat surface
/// keeps [`COMPOSER_FOOT`], so the inset is one line everywhere.
pub const CHAT_FOOT: f32 = nova_kit::units::sp_8;
/// The first run's talk sits this far in from its card's edges, rows and answer bar alike (it sat too near
/// the edges at the thread's gutter); a thread's own gutter is `sp_8`.
pub const SETUP_GUTTER: f32 = nova_kit::units::sp_12;
/// Beside its open pane a thread stands the kit's 24 in from each side (16 elsewhere), so its words do not run up to
/// the divider; the rows carry 16 of it themselves.
pub const BESIDE_GUTTER: f32 = nova_kit::units::sp_12;
/// The row a card's key names ([`items::card_key`]: `<row>:<what>`).
fn card_row(key: &str) -> Option<usize> {
    key.split(':').next()?.parse().ok()
}

/// The store a thread's draft is kept in: the person's data only (scenes and fixtures keep none), and never the demo.
fn draft_api(key: &str, cx: &App) -> Option<std::sync::Arc<nova_data::Api>> {
    (key != super::demo::VIEW_KEY)
        .then(|| nova_data::api(cx))
        .flatten()
}

/// How long the typing pauses before the composer's text is kept as the thread's draft (1242): one write per pause,
/// not one per keystroke.
pub const DRAFT_PAUSE: Duration = Duration::from_millis(400);

/// How long a widened chat rests on its tail before it goes back to its newest page of rows (A2).
pub const TRIM_AFTER: Duration = Duration::from_secs(30);

/// Said when a search result picked while a turn runs can only open once the turn ends.
pub const OPENS_AFTER_TURN: &str = "This result opens when the turn ends.";

/// A hand scroll that leaves fewer items than this above the top of the view loads the page before (A2).
const EARLY_AT: usize = 10;
/// The person's own seat, as the back end names it (`role_in`: the owner where no member row says otherwise).
pub const ME: &str = "me";

/// A Pilot's own chat to open at a run (a room report's name or face): the chat's view scrolls to the run's
/// first row the next time it draws, then lets go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landing {
    pub thread: i64,
    pub from: i64,
}

impl gpui::Global for Landing {}

/// The thread's own popovers open as an overlay (a sheet, search, a menu, a picker) opened. They close
/// first, so nothing the thread draws stands over the overlay, and fade out from where they stood on the menus' close
/// curve (`present::POP`), under the overlay, taking no pointer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Closing {
    /// The hover card anchors that were open: the hovered one, the preview the pointer was on, the clicked-open peek.
    pub cards: [Option<(u8, usize)>; 3],
    /// The message whose reaction picker was open.
    pub reacting: Option<usize>,
    /// The minimap strip whose prompt card was open.
    pub minimap: Option<usize>,
    pub pose: nova_kit::motion::present::Appear,
}

/// A popover on its way out at opacity `a`: under a cover that takes the pointer, so nothing on it answers
/// while it goes. `el` is the positioned box that is the popover; at 1 it is returned as it was.
pub(crate) fn fade_out<E: Styled + ParentElement>(el: E, a: f32) -> E {
    if a >= 1.0 {
        return el;
    }
    el.opacity(a).child(div().absolute().left_0().top_0().size_full().occlude())
}

/// The coding pane's view of a thread's workspace, for its Details.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceFacts {
    pub diff: Option<(usize, usize)>,
    pub pr: Option<(SharedString, SharedString)>,
}

/// A model window as read ([`ThreadView::fill`] before a run reported): the agent, model and models cache save count it
/// was read for, and the window when the registry knows it.
type WindowRead = Option<((String, Option<String>, u64), Option<u64>)>;

pub struct ThreadView {
    pub model: ThreadModel,
    /// The live first run is this thread: it starts at the top and its lines take no hover actions.
    setup: bool,
    /// The setup guide's chat after the guide was let go: a real chat, its box naming the model New starts on.
    pub(crate) retired_guide: bool,
    /// The first project on this computer, for a Pilot's thread with no folder of its own yet.
    default_project: std::cell::OnceCell<Option<(SharedString, SharedString)>>,
    pub list: ListState,
    pub composer: Entity<Composer>,
    pub tray_open: bool,
    /// Height an ask a page hangs over this thread's stack takes (the tickets proposal): the rows end above it.
    pub ask_over: f32,
    /// How much taller than [`items::dock_height`] the Ask tray of item `.0` drew (its question wrapped), so the rows
    /// end above it.
    dock_over: std::rc::Rc<std::cell::Cell<(usize, f32)>>,
    /// The strips over the box as drawn (reply bar, notices, the decline hint): their text grows at Large, so the talk's
    /// foot reads their drawn height, not their resting one.
    strips_drawn: std::rc::Rc<std::cell::Cell<f32>>,
    /// Frames a scene's scroll up the thread has waited for rows to scroll (102se).
    scroll_tries: u8,
    /// The queue chip's popover is open (the queue is one chip until pressed).
    pub queue_open: bool,
    /// J4: the sub-threads pane is open beside the channel.
    pub sessions_open: bool,
    /// The item index of the sub-thread the pane shows (`sessions::Row::ix`).
    pub active_session: Option<usize>,
    /// The person put the sessions tray away; the + menu's "Show sessions" brings it back.
    /// J5: the session handles the composer's `@` list was last given.
    session_handles: Vec<String>,
    /// J1: the files each session's worktree changed, by the session's thread, as `thread_sessions` last said (a git
    /// read, so it is asked off the window's thread while the tray is open), and the sessions it was asked for.
    session_files: HashMap<i64, u32>,
    session_read: Vec<(i64, Option<nova_shell::SessionStatus>)>,
    /// J7: the linked computer the next message starts a session on (its key and name); `None`: the thread runs here.
    pub run_on: Option<(String, SharedString)>,
    /// Where the line under the chat box drew its place, for the menu it opens.
    pub(super) run_slot: nova_kit::overlays::AnchorSlot,
    /// R5: the Pilot's Details pane is open beside the DM, and the loops it lists (read when it opens).
    pub details_open: bool,
    /// A repaint is due for Details' working times; armed only while Details draws a running row.
    pub details_tick: std::cell::Cell<bool>,
    /// The windows of the plan the thread runs on, which Details shows under Usage, read when it opens
    /// ([`super::details::plan_windows`]).
    pub details_usage: Vec<crate::pages::home::limits::LimitWindow>,
    pub details_scroll: gpui::ScrollHandle,
    /// What the coding pane knows of the workspace: the diff's lines added and removed, and the pull request with its
    /// state. Set by the coding page each frame it draws.
    pub workspace: WorkspaceFacts,
    /// Still New: its first send makes this view the thread, and the header's title then fades to the thread's.
    title_was_new: bool,
    /// A coding thread (BRAND.md 10): its runs are one closed line until the person opens them (Steps in Appearance),
    /// and the composer names its model.
    pub coding: bool,
    /// A stored thread that is not a channel (BRAND.md 16): one person and the agents they
    /// call, drawn as T3 Code and Reason draw a thread. The person's words are a grey bubble on the right; the answer is
    /// its closed "Worked for" line and plain words, with no face or name per turn.
    pub turns: bool,
    /// Where a coding thread runs (computer, channel, branch): the line under its chat box.
    pub origin: Option<crate::pages::surfaces::origin::Origin>,
    /// How full the thread's context is, as its agent last said (a run's `usage` event); `None` until one says.
    pub context: Option<super::strip::ContextUse>,
    /// The thread sits beside its open pane, in the narrow column.
    pub beside: bool,
    pub details_loops: Vec<super::details::Loop>,
    /// R10k: New opened as a group chat: its people picker opens once the Add chip is drawn (a few frames at most).
    pub open_people: u8,
    /// New opened as a group chat: the only start page with people over its chat box (a thread invites from its
    /// header once it exists).
    pub new_group: bool,
    /// Where New's Add chip was drawn, kept across frames so the picker can open at it.
    pub new_add_slot: nova_kit::overlays::AnchorSlot,
    /// R10h: Details lists every routine, not the first [`super::details::LOOPS_SHOWN`] (Show all pressed).
    pub details_loops_all: bool,
    /// The Pilot's own schedule, when it wakes on a clock (`wake.rs`).
    pub details_wake: Option<super::wake::Wake>,
    /// The threads this Pilot opened (its child threads in the store), read when Details opens: the Sub-threads block lists them.
    pub details_subthreads: Vec<super::sessions::Row>,
    /// The Details pane's tab: 0 its details, 1 the Pilot's Library ([`super::library::TABS`]).
    pub details_tab: usize,
    /// The Pilot's Library, read when Details opens.
    pub details_library: Vec<super::library::Row>,
    /// What a working sub-thread is doing now, by its thread (`thread://child`: its state and last step), until it ends.
    pub details_live: std::collections::HashMap<i64, (nova_shell::SessionStatus, Option<SharedString>)>,
    /// A run this view did not start (a sub-thread's agent) is streaming into it from the bus (`ThreadView::follow`).
    pub following: bool,
    /// The reports back whose details the person opened, by item.
    pub reports_open: std::collections::HashSet<usize>,
    /// S1: the reply thread open beside the conversation: the message it answers and the thread's own view.
    pub reply_panel: Option<super::thread_panel::Panel>,
    /// A Page open beside a DM or a group chat (pages-share-plan slice 3).
    pub page_panel: Option<super::page_panel::PagePanel>,
    /// The ticket board beside the conversation, scoped to what it is about (docs/sidebar-clean-plan.md slice 2).
    pub board: Option<super::board_pane::Board>,
    /// The panes beside the conversation in the order they opened, oldest first (panes-plan slice 2).
    pub side_order: Vec<super::side::Side>,
    /// Panes sliding in and out, and whether the view has drawn its panes yet (its first ones are already in place).
    pub(crate) side_moves: Vec<super::side::Move>,
    side_drawn: bool,
    pub forced: Forced,
    /// The card anchor the pointer is on (`(slot, item)` in `anchors`: 0 the doc chip, 1 the
    /// replies row, 2 the Output card, 3+i a made-product chip, 8 a peer line's chip, 9 an
    /// activity's closing chip).
    pub hover_at: Option<(u8, usize)>,
    /// The pointer is over the open preview itself: it stays open off the card it came from.
    pub hover_pop: bool,
    /// The model picker opened over the box's dock, not beside it (no side of the dock had its room): the side of the
    /// box it stands on. While it is open New's row on that side fades out under it.
    pub picker_over: Option<nova_kit::overlays::Side>,
    /// The doc chip clicked open into its preview (a click on the launch plan opens its preview right away; Open
    /// in it puts the doc side by side). Same `(slot, item)`
    /// as `hover_at`; Escape or a click off it closes it.
    pub peek_at: Option<(u8, usize)>,
    /// The anchor the open preview belongs to while the pointer is on the preview.
    pub last_at: Option<(u8, usize)>,
    pub hover_queue: Option<usize>,
    pub answers: HashMap<usize, usize>,
    /// A form's several-picks or short-text field at a row: the choices picked so far, or the words typed.
    pub form_said: HashMap<usize, Vec<String>>,
    /// A form's short-text field waits: the chat box asks its question (its placeholder), and whether the box is empty.
    pub(crate) box_asks: bool,
    pub(crate) box_empty: bool,
    pub opened: std::collections::HashSet<usize>,
    /// Channel hand-off chains opened under their trace line, by the chain's first row ([`items::chain`]).
    pub trace_open: std::collections::HashSet<usize>,
    /// Thinking rails whose "+n more" tail was opened, by the thinking row's index.
    pub rail_open: std::collections::HashSet<usize>,
    /// The command steps whose raw text is shown: (item, step).
    pub cmd_open: std::collections::HashSet<(usize, usize)>,
    /// The open "Used the computer, 3 steps" rows: (item, its first step).
    pub fold_open: std::collections::HashSet<(usize, usize)>,
    /// A coding thread's runs the person opened (`true`) or closed by hand, by item: that choice stands over the run's
    /// own open-while-live, folded-when-done ([`items::run_open`]).
    pub run_held: HashMap<usize, bool>,
    pub pages: HashMap<usize, usize>,
    pub pager: FocusHandle,
    focus_before_click: Option<FocusHandle>,
    pub editing: Option<(EditTarget, Entity<TextArea>)>,
    /// The Pilot's status card is open.
    pub settings_open: bool,
    /// The scene's status card was opened (staged once).
    pub settings_staged: bool,
    /// DM settings: permissions, sandbox, spend limit and memory (the pilot's, on the store).
    pub prefs: super::dm::Prefs,
    pub search_open: bool,
    pub search: Entity<TextArea>,
    pub search_hl: usize,
    /// The turn's lifecycle (ticket 486): written only by `turn_move`.
    pub turn: TurnUi,
    pub anchors: items::Anchors,
    /// New turning into a thread (Fable decision, Nov 23): when it began, the box and strip's distance over the
    /// window's foot on New, and the question's rect and words, which fade out.
    pub(crate) glide: Option<NewGlide>,
    /// The model item's facts for (model, runner, effort): its levels come from the model registry, read once per pick,
    /// never per frame (interaction_budget).
    model_facts: std::cell::RefCell<Option<(ModelKey, super::strip::ModelFacts)>>,
    /// The live turn's item builder (real data).
    pub live: Option<super::real::Builder>,
    /// Held while this chat is open: a turn it started sends the thread's queue from the back end only once it is
    /// gone (`Api::queue_send_unattended`, gap 5).
    pub(crate) attached: std::sync::Arc<()>,
    /// The demo turn waiting on its approval card (527): Approve or Deny goes here, never to the core.
    pub demo_pick: Option<nova_data::async_channel::Sender<bool>>,
    /// Where the running turn's loops (live marks, spinners, the shimmer) draw while the page is a
    /// cached view (`pages::chat`): a loop frame re-renders the loop, not the thread.
    pub stage: nova_kit::motion::Stage,
    /// The list's motion: the wheel's smooth scroll, arriving items and the tray's height.
    rows: Rows,
    /// A new thread's people and agents, picked before its first message makes the thread.
    pub pending: Vec<super::add::Candidate>,
    /// A new thread's first message and the title it was made with: named by a model once its first reply ends.
    pub name_after: Option<(i64, String, String)>,
    /// A turn's end left a reader in a split reply's later row: the next draw measures their line (`end_probe`).
    pub(super) end_fix: Option<super::turn::EndFix>,
    /// What a new thread becomes on its first message, picked over the composer (BRAND 10).
    pub new_kind: super::add::NewKind,
    /// New > Chat channel's name field: a channel is named before it is made.
    pub new_channel: Option<Entity<nova_kit::controls::TextField>>,
    /// A new coding thread's folder: its name and its path.
    pub new_folder: Option<(String, String)>,
    /// That folder's project tile, drawn on the folder line (plan section 14); `None` draws the folder glyph.
    pub new_tile: Option<nova_kit::project_tile::ProjectTile>,
    /// That folder is a git repository: the start line then offers Local / New worktree (probed off the window's
    /// thread, add.rs `probe_new_folder`).
    pub new_repo: bool,
    /// A new coding thread on a repository starts in a fresh worktree when set, in the folder itself when not.
    pub new_worktree: bool,
    /// The picked folder's branches a New worktree can start from, its current branch first (empty until probed).
    pub new_branches: Vec<String>,
    /// The branch the New worktree starts from; `None` is the folder's current branch.
    pub new_base: Option<String>,
    /// The computer a new thread will be made on (the new-thread plan): a linked one's key and name; `None` is this one.
    pub new_computer: Option<(String, SharedString)>,
    /// New's folder is one on the linked computer picked (its work folder or one picked there), not this one's.
    pub new_folder_there: bool,
    /// Why New could not make the thread, said under its line instead of a toast (an unlinked computer, say).
    pub new_error: Option<SharedString>,
    /// A turn waiting on a plain agent's model card.
    pub held: Option<super::turn::Held>,
    /// The message whose reaction picker is open.
    pub reacting: Option<usize>,
    /// The message the next send replies to, quoted above the composer (reply in the chat box).
    pub replying: Option<data::Quote>,
    /// The line the core sent when this thread's turn failed over to another agent, shown over the chat box
    /// while that turn runs, until the person puts it away.
    pub failover_note: Option<SharedString>,
    /// The picker's next send as last read ([`super::switch`]): the pick and the divider that send draws.
    pub(crate) switch_next: std::cell::RefCell<super::switch::Next>,
    /// The window of the model the thread runs on, as last read, with the agent and model it was read for: what Context
    /// reads before a run said how full it is.
    window_read: std::cell::RefCell<WindowRead>,
    /// A divider a send drew that its stored rows have not settled yet: its row and the thread's newest message then.
    pub(crate) switch_live: Option<(usize, i64)>,
    /// Where each handoff divider drew its line, for the popover a press opens.
    pub(crate) switch_anchors: std::cell::RefCell<std::collections::HashMap<usize, nova_kit::overlays::AnchorSlot>>,
    /// A scene's opened handoff (201go): its popover opens at the next draw.
    pub(crate) switch_pop: Option<usize>,
    /// Where the thread's rows draw, under its header: a handoff's popover keeps inside it.
    pub(crate) switch_area: nova_kit::overlays::AnchorSlot,
    /// The live turn's stream (T10): a settled run shows what had arrived and was not shown yet.
    pub(crate) flow: Option<std::rc::Rc<super::turn::Flow>>,
    /// The live turn's clock: one wake a second while the turn runs ([`Self::tick_run`]), none at rest.
    run_clock: Option<Task<()>>,
    /// When the live turn began, on the executor's clock and the wall's: its time reads from here ([`Self::run_now`]).
    pub(super) run_from: Option<(std::time::Instant, i64)>,
    /// The emoji the person reacted with lately, newest first (the picker's first row).
    pub recent_reactions: Vec<SharedString>,
    /// In a room, each report's run in its Pilot's own chat, read once per stored report (`None`: it has none).
    pub own_runs: HashMap<i64, Option<OwnRun>>,
    /// In a room, the coding threads each report's run handed work to, read with its run.
    pub coding_rows: HashMap<i64, Vec<nova_data::sequence_core::sessions::SessionRow>>,
    /// The first row of the range "Load earlier" widened (1057): every full read draws from it on, never only the
    /// newest page again. `None`: the newest page.
    pub from: Option<i64>,
    /// After "Load earlier" (1057): the stored id of the row that was first on screen, the y it had, and the frames left
    /// to put it back there once the list has measured it; with `true`, the y of its bottom edge (a run that grew over
    /// it, whose words end where they did).
    keep_top: Option<(i64, gpui::Pixels, u8, bool)>,
    /// The reader scrolled the list by hand since the last frame (A2): near the top, that loads the page before.
    moved: std::rc::Rc<std::cell::Cell<bool>>,
    /// A widened view resting on its tail: the wait before it trims to its newest page ([`TRIM_AFTER`]).
    trim_wait: Option<Task<()>>,
    /// A load asked for while a turn runs that only a whole read would fit: it lands at the turn's end if the reader is
    /// still near the top.
    earlier_wait: bool,
    /// A stored search result picked while a turn runs that only a whole read could reach: it opens at the turn's end.
    pub(crate) reveal_wait: Option<i64>,
    /// The last search of rows not drawn yet: its query, the oldest drawn row then, and what it found.
    pub(crate) search_rows: std::cell::RefCell<Option<(String, i64, Vec<super::search::Result>)>>,
    /// Cards the person toggled or closed (gone for them; the stored event stays), by card key (`items::card_key`): a
    /// code card in the set is folded to one line, an error card in the set has its raw detail pinned open (ux-08).
    pub folded_cards: std::collections::HashSet<SharedString>,
    pub closed_cards: std::collections::HashSet<SharedString>,
    /// The scroll state of each open code card's body (by card key): the list's wheel leaves a notch to a card that can
    /// still scroll that way (a long output could not be scrolled).
    pub card_scrolls:
        std::cell::RefCell<std::collections::HashMap<SharedString, gpui::ScrollHandle>>,
    /// New content landed below a reader who is up the thread: the "New messages" pill is up (motion
    /// spec 4.6 — auto-scroll rides the tail only while the reader is on it). `new_count` is the
    /// message rows (`Arrival::Agent`) among it, for the pill's count (ticket 464).
    pub new_below: bool,
    pub new_count: usize,
    /// The reader is more than [`SCROLL_END_SLACK`] up from the end with nothing new below: the quiet "Scroll to end"
    /// pill is up (T3 Code's ScrollToEndButton). Read from the list's offset each render (a wheel notch eases through
    /// `scroll_by`, which raises no list scroll event).
    pub scrolled_up: bool,
    /// Whether the box was last folded for a reader up the thread: going up and coming back are what move it.
    box_up: bool,
    /// The minimap strip under the pointer (T3 Code's timeline minimap): it widens and shows its prompt.
    pub minimap_hover: Option<usize>,
    /// The pointer is on the minimap: its previous and next chevrons show.
    pub minimap_over: bool,
    /// The thread's own popovers that were open as an overlay opened, fading out under it.
    pub(crate) closing: Option<Closing>,
    autofocused: bool,
    focus: FocusHandle,
    /// The draft write waiting for the typing to pause ([`DRAFT_PAUSE`]); a keystroke replaces it.
    draft_write: Option<gpui::Task<()>>,
    /// The text last kept as this thread's draft (1242), so an unchanged composer writes nothing.
    draft_kept: String,
    _subs: Vec<Subscription>,
}

impl Focusable for ThreadView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

#[cfg(test)]
thread_local! {
    /// Tests stand in for a core that offers the cloud.
    static CLOUD_FLIP: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Pretend the core offers (or refuses) the cloud on this test's thread; `None` reads the core again.
#[cfg(test)]
pub fn flip_cloud(on: Option<bool>) {
    CLOUD_FLIP.with(|c| c.set(on));
}

/// Whether the cloud is offered anywhere: the core's answer, so a `coming_soon` place is listed nowhere (ticket 1044).
pub fn cloud_offered() -> bool {
    #[cfg(test)]
    if let Some(on) = CLOUD_FLIP.with(|c| c.get()) {
        return on;
    }
    use nova_data::sequence_core::location::{check, Location};
    check(Location::Cloud).is_ok()
}

/// Where work runs: this computer ("This PC" or "This Mac"), and the cloud once the core offers it.
pub fn sandboxes() -> Vec<&'static str> {
    let mut v = vec![nova_kit::platform::this_device()];
    if cloud_offered() {
        v.push("Cloud");
    }
    v
}

/// The composer's run-location choice, each with its one plain line: only places the core's Location backs.
pub fn run_places() -> Vec<String> {
    let mut v = vec![format!(
        "{}: runs here with your files",
        nova_kit::platform::this_device()
    )];
    if cloud_offered() {
        v.push("Cloud: runs on a server, not on this computer".into());
    }
    v
}

/// J5: the `@` list with this thread's sessions first (the Sessions group), then everyone the list already offers
/// (excluding this thread's own lane chip so you only `@`-tag other lanes).
/// Out of line: it is called from three closures, and inlined it cost the app 10 KB (size cap, scripts/check-footprint.mjs).
#[inline(never)]
fn with_sessions(
    base: std::rc::Rc<Vec<nova_kit::controls::composer::Mention>>,
    items: &[Item],
    self_thread: Option<i64>,
) -> std::rc::Rc<Vec<nova_kit::controls::composer::Mention>> {
    let rows = super::sessions::rows(items);
    let self_prefix = self_thread.map(|id| format!("[[lane:{}|", crate::real::thread_key(id)));
    if rows.is_empty() && self_prefix.is_none() {
        return base;
    }
    std::rc::Rc::new(
        super::sessions::mentions(&rows)
            .into_iter()
            .chain(base.iter().filter(|m| {
                !self_prefix.as_deref().is_some_and(|p| {
                    m.insert.as_deref().is_some_and(|ins| ins.starts_with(p))
                })
            }).cloned())
            .collect(),
    )
}

/// What the model item's facts are read for: the model's name, its runner, its effort.
type ModelKey = (String, Option<String>, Option<usize>);

/// New turning into its thread (Fable decision, Nov 23): the box and strip's travel to the foot (DEEPER), the
/// question's and locked chevrons' fade (POP_OUT), where the stack stood over the foot, and the question's rect and
/// words.
#[derive(Clone)]
pub(crate) struct NewGlide {
    travel: nova_kit::motion::Transition,
    out: nova_kit::motion::Transition,
    from: f32,
    question: Option<(gpui::Bounds<gpui::Pixels>, SharedString)>,
}

impl ThreadView {
    /// The room's new name everywhere this cached view says it (`thread://renamed`).
    pub(crate) fn rename_room(&mut self, name: &str, cx: &mut Context<Self>) {
        self.model.name = name.into();
        let placeholder = super::real::room_placeholder(self.channel(), name, self.model.members.as_ref());
        self.model.placeholder = placeholder.clone().into();
        self.composer.update(cx, |c, cx| {
            c.config.placeholder = placeholder.clone().into();
            if c.area.read(cx).placeholder().starts_with("Message ") {
                c.area.update(cx, |a, cx| a.set_placeholder(placeholder, cx));
            }
        });
        cx.notify();
    }

    /// What this room is (`crate::real::room_kind`): its stored thread's kind; a new thread is the kind picked over its
    /// composer; the sample's rooms are channels.
    pub fn room_kind(&self, cx: &App) -> nova_shell::Kind {
        if self.model.kind == Kind::NewThread {
            return match self.new_kind {
                super::add::NewKind::Channel => nova_shell::Kind::Channel,
                super::add::NewKind::Code => nova_shell::Kind::Code,
                super::add::NewKind::Chat => nova_shell::Kind::Chat,
            };
        }
        let stored = self.real_thread().zip(nova_data::api(cx)).and_then(|(id, api)| super::real::ui_read(&api, |s| s.thread(id).ok().flatten()));
        // A thread drawn as turns is a chat, never a channel (a sample has no stored kind to read).
        let fallback = if self.turns { nova_shell::Kind::Chat } else { nova_shell::Kind::Channel };
        stored.map_or(fallback, |t| crate::real::room_kind(&t))
    }

    pub fn new(model: ThreadModel, cx: &mut Context<Self>) -> Self {
        let (mentions, commands) = data::shared(cx);
        let real_model = model
            .real
            .as_ref()
            .filter(|_| !model.kind.direct())
            .and_then(|r| r.model.as_deref())
            .and_then(crate::pages::foundations::model_menu::model_label);
        let config = ComposerConfig {
            placeholder: model.placeholder.clone(),
            model_icon: model.model_icon,
            // A Pilot's model is in its profile (the DM header and settings show it), never in the composer; on the
            // person's data a thread is a thread: an agent's model is on its chip in the header only.
            model: if model.kind.direct() {
                "".into()
            } else if model.real.is_some() {
                // A thread always shows its model; a chat's is its agent's (`thread_model`).
                real_model.unwrap_or_else(|| model.model.clone())
            } else {
                model.model.clone()
            },
            mentions: with_sessions(mentions, &model.items, model.real.as_ref().and_then(|r| r.thread_id)),
            commands,
        };
        // A thread pinned to a linked computer opens on it (its pin, not this view, is the truth).
        let run_on = model.real.as_ref().and_then(|r| r.thread_id).zip(nova_data::api(cx)).and_then(|(id, api)| super::run_on::pinned(&api, id));
        let key = model.key.clone();
        // Every real thread that has a model shows it in its chat box, as T3 Code and Reason do,
        // before the mic; the line under the box says where the thread runs.
        // New shows the model it starts on there too, the sample's as the person's (the new-thread plan).
        let words = (model.real.is_some() || model.kind == Kind::NewThread) && !model.kind.direct() && !config.model.is_empty();
        let composer = cx.new(|cx| {
            let mut c = Composer::new(format!("composer-{key}"), config, cx);
            if words {
                c.set_model_words(true, cx);
            }
            // New starts at the level its model was last picked at (or the lead Pilot's): its box and picker say it.
            let kept = model.real.as_ref().filter(|_| model.kind == Kind::NewThread).and_then(|r| r.effort.as_deref());
            if let Some(ix) = kept.and_then(|id| crate::pages::foundations::composer::levels_of(&c.config.model).iter().position(|l| l.id.as_ref() == id)) {
                c.effort = Some(ix);
            }
            c
        });
        let dm = model.kind.direct();
        let pilot = model.real.as_ref().and_then(|r| r.teammate.clone());
        // a Pilot chat opens on the Pilot's own access, not the sample's Auto.
        let prefs = pilot
            .as_ref()
            .zip(nova_data::api(cx))
            .and_then(|(id, api)| {
                let mate = api.teammates_list(None).ok()?.into_iter().find(|t| &t.id == id)?;
                Some(super::dm::load_prefs(&api, &mate, model.real.as_ref().and_then(|r| r.thread_id)))
            })
            .unwrap_or_default();
        let weak = composer.downgrade();
        let weak_model = composer.downgrade();
        let weak_view = cx.weak_entity();
        let on_data = nova_data::api(cx).is_some();
        let stash_to = composer.downgrade();
        composer.update(cx, |c, cx| super::stash::install(c, stash_to, cx));
        let mode = super::agent_menu::opened_mode(&model, run_on.is_some(), cx);
        composer.update(cx, |c, cx| {
            c.set_agent_mode_of(mode, cx);
            if on_data {
                let view = weak_view.clone();
                c.fresh_commands = Some(std::rc::Rc::new(move |cx| super::agent_menu::fresh(&view, cx)));
            }
            if on_data {
                let view = weak_view.clone();
                c.fresh_mentions = Some(std::rc::Rc::new(move |cx| {
                    let base = data::shared_mentions(cx);
                    match view.upgrade() {
                        Some(v) => {
                            let m = &v.read(cx).model;
                            with_sessions(base, &m.items, m.real.as_ref().and_then(|r| r.thread_id))
                        }
                        None => base,
                    }
                }));
            }
            if on_data {
                // Up in an empty box: this thread's own earlier prompts (T3 Code's prompt history), read on the key.
                let view = weak_view.clone();
                c.history = Some(std::rc::Rc::new(move |cx| {
                    let id = view.upgrade().and_then(|v| v.read(cx).real_thread());
                    match (id, nova_data::api(cx)) {
                        (Some(id), Some(api)) => super::real::own_prompts(&api, id),
                        _ => Vec::new(),
                    }
                }));
            }
            let shower = weak_view.clone();
            c.on_add = Some(std::rc::Rc::new(move |rect, window, cx| {
                let menu = open_add_menu(weak.clone(), dm, pilot.as_deref(), rect, window, cx);
                if let (Some(menu), Some(v)) = (menu, shower.upgrade()) {
                    project_row(&menu, &v, rect, cx);
                    if v.read(cx).channel() {
                        no_goal_row(&menu, cx);
                    }
                }
            }));
            // "2 working" opens the running sub-threads.
            let work_view = weak_view.clone();
            c.on_working = Some(std::rc::Rc::new(move |_, _, cx| {
                if let Some(view) = work_view.upgrade() {
                    view.update(cx, |v, cx| {
                        if !v.sessions_open {
                            v.toggle_sessions(cx);
                        }
                    });
                }
            }));
            // The model chip opens the app's one model selector above the chip.
            c.on_model = Some(std::rc::Rc::new(move |rect, window, cx| {
                // No provider added: the words in the box are the way to add one, not a list of models to pick from.
                if weak_view.upgrade().is_some_and(|v| v.read(cx).no_provider_added()) {
                    crate::pages::settings::navigate(nova_shell::Route::SettingsPage("providers".into()), window, cx);
                    return;
                }
                let Some(rect) = rect else { return };
                // It opens beside the box, never on it: the button's own span across the box's dock, on the roomier side.
                let gap = nova_kit::overlays::Placement::new(nova_kit::overlays::Side::Top, nova_kit::overlays::Align::End).gap(8.0);
                let (rect, side) = weak_view.upgrade().map_or((rect, gap.side), |v| Self::picker_place(&v, rect, gap, cx));
                let placement = nova_kit::overlays::Placement { side, ..gap };
                // A Pilot chat's model is the Pilot's: the same picker as its Details row, so the two never disagree.
                if let Some(view) = weak_view.upgrade().filter(|v| v.read(cx).pilot_dm()) {
                    let (current, on_pick, hooks) = super::dm::model_picker(&view, cx);
                    crate::pages::foundations::model_menu::open_with(rect, placement, &current, on_pick, hooks, None, window, cx);
                    return;
                }
                let Some(comp) = weak_model.upgrade() else {
                    return;
                };
                let (current, focus) = {
                    let c = comp.read(cx);
                    (c.config.model.to_string(), c.text_focus(cx))
                };
                let target = weak_model.clone();
                let on_pick: crate::pages::foundations::composer::OnPick =
                    std::rc::Rc::new(move |name, icon, effort, ids, _, cx| {
                        target
                            .update(cx, |c, cx| c.set_model_ids(name, icon, effort, ids, cx))
                            .ok();
                    });
                let mut hooks = Self::model_hooks(&weak_view, cx);
                // The Reasoning column checks the effort the tail names (or names in its tooltip where it dropped it).
                hooks.level = weak_view.upgrade().and_then(|v| v.update(cx, |v, cx| v.strip_model(cx))).and_then(|f| f.level_id);
                crate::pages::foundations::model_menu::open_with(
                    rect,
                    placement,
                    &current,
                    on_pick,
                    hooks,
                    Some(focus),
                    window,
                    cx,
                );
            }));
        });
        let search =
            cx.new(|cx| TextArea::new("Search this channel", AreaStyle::line(15., 20.), cx));
        let list = ListState::new(model.items.len(), ListAlignment::Bottom, px(600.));
        let moved = std::rc::Rc::new(std::cell::Cell::new(false));
        list.set_scroll_handler({
            let moved = moved.clone();
            move |_, _, _| moved.set(true)
        });
        // Escape in the composer (the focus a hover leaves on) clears an open preview.
        let esc_sub = composer.read(cx).area.clone();
        let mut subs = vec![
            cx.subscribe(&esc_sub, |this: &mut Self, _, ev: &TextAreaEvent, cx| match ev {
                TextAreaEvent::Escape => {
                    if this.hover_at.is_some() || this.hover_pop {
                        this.hover_at = None;
                        this.hover_pop = false;
                        this.last_at = None;
                        cx.notify();
                    } else if this.held.is_some() {
                        if let Some(ix) = this
                            .model
                            .items
                            .iter()
                            .position(|i| matches!(i, Item::ModelPick(_)))
                        {
                            this.cancel_card(ix, cx);
                        }
                    } else if this.replying.is_none()
                        && this.editing.is_none()
                        && this.composer.read(cx).text(cx).trim().is_empty()
                    {
                        // Panes-plan slice 2: with nothing else to dismiss and an empty draft, Escape closes the newest
                        // pane beside the conversation.
                        this.close_newest_side(cx);
                    }
                }
                TextAreaEvent::Submit
                    if nova_kit::overlays::open_id(cx).is_none()
                        && this.editing.is_none()
                        && !this.search_open
                        && this.held.is_some()
                        && this.composer.read(cx).text(cx).trim().is_empty()
                        && matches!(
                            this.composer.read(cx).menu,
                            nova_kit::controls::composer::Menu::None
                        )
                    => {
                        if let Some(ix) = this
                            .model
                            .items
                            .iter()
                            .position(|i| matches!(i, Item::ModelPick(c) if !c.models.is_empty()))
                        {
                            this.start_card(ix, cx);
                        }
                    }
                _ => {}
            }),
            cx.subscribe(&composer, |this: &mut Self, _, ev: &ComposerEvent, cx| {
                this.on_composer(ev, cx)
            }),
            // A text field's Next follows the box: the thread redraws only when the box turns empty or not while it waits.
            {
                let area = composer.read(cx).area.clone();
                cx.observe(&area, |this: &mut Self, area, cx| {
                    let empty = area.read(cx).is_empty();
                    if std::mem::replace(&mut this.box_empty, empty) != empty && this.box_asks {
                        cx.notify();
                    }
                })
            },
            cx.subscribe(
                &search,
                |this: &mut Self, _, ev: &TextAreaEvent, cx| match ev {
                    TextAreaEvent::Escape => {
                        this.search_open = false;
                        cx.notify();
                    }
                    _ => {
                        this.search_hl = 0;
                        cx.notify();
                    }
                },
            ),
        ];
        // The draft's references draw as chips inside the composer's text.
        super::refs::install(&composer, cx);
        // 1242: the unsent text kept for this thread comes back, and the composer's text is kept as the person types.
        let draft_kept = draft_api(&key, cx)
            .and_then(|api| api.draft_get(&key).ok().flatten())
            .unwrap_or_default();
        if !draft_kept.is_empty() {
            composer.update(cx, |c, cx| c.set_text(&draft_kept, cx));
        }
        subs.push(
            cx.subscribe(&esc_sub, |this: &mut Self, _, ev: &TextAreaEvent, cx| {
                if matches!(ev, TextAreaEvent::Changed) {
                    this.draft_changed(cx);
                }
            }),
        );
        subs.push(cx.on_app_quit(|this: &mut Self, cx| {
            this.write_draft(cx);
            async {}
        }));
        subs.push(nova_kit::overlays::on_open(cx, Self::overlay_opened));
        if let Some(bus) = nova_data::bus(cx) {
            subs.push(
                cx.subscribe(&bus, |this: &mut Self, _, ev: &nova_data::AppEvent, cx| {
                    this.on_app_event(ev, cx)
                }),
            );
        }
        // A stored chat or coding thread, not a channel (`crate::real::room_kind`), draws as turns.
        let turns = model.kind == Kind::Channel
            && model
                .real
                .as_ref()
                .and_then(|r| r.thread_id)
                .zip(nova_data::api(cx))
                .and_then(|(id, api)| super::real::ui_read(&api, |s| s.thread(id).ok().flatten()))
                .is_some_and(|t| crate::real::room_kind(&t) != nova_shell::Kind::Channel);
        // A thread with a folder is a coding thread from the start, as wide as one before any pane frames it
        // (what `super::coding` sets when its pane does).
        let coding = turns && model.real.as_ref().and_then(|r| r.project.as_deref()).is_some_and(|p| !p.is_empty());
        // A stored thread shows how full its context was at its last run's usage, though that run streamed elsewhere.
        let context = data::sample_context(&model).or_else(|| {
            let id = model.real.as_ref().and_then(|r| r.thread_id)?;
            let api = nova_data::api(cx)?;
            let (used, window) = super::real::ui_read(&api, |s| s.thread_context(id))?;
            Some(super::strip::ContextUse { used, window })
        });
        if coding {
            composer.update(cx, |c, cx| {
                c.set_model_words(true, cx);
                c.set_column(nova_kit::units::chat_column(true), cx);
            });
        }
        // Fable decision, Nov 23: only a coding box holds a model; a channel's box has none (a coding thread framed
        // beside its pane gets its model back in `chat::coding`).
        if model.kind == Kind::Channel && !turns && !coding {
            composer.update(cx, |c, cx| c.set_no_model(cx));
        }
        let title_was_new = model.kind == Kind::NewThread;
        let retired_guide = crate::pages::foundations::first_run::retired_on_thread(model.real.as_ref().and_then(|r| r.thread_id), cx);
        let mut this = Self {
            model,
            setup: false,
            retired_guide,
            default_project: Default::default(),
            list,
            composer,
            tray_open: false,
            ask_over: 0.0,
            dock_over: Default::default(),
            strips_drawn: Default::default(),
            scroll_tries: 0,
            queue_open: false,
            sessions_open: false,
            active_session: None,
            session_handles: Vec::new(),
            session_files: HashMap::new(),
            session_read: Vec::new(),
            run_on,
            run_slot: nova_kit::overlays::AnchorSlot::new(),
            details_open: false,
            details_tick: Default::default(),
            details_usage: Vec::new(),
            details_scroll: gpui::ScrollHandle::new(),
            workspace: WorkspaceFacts::default(),
            title_was_new,
            coding,
            turns,
            origin: None,
            context,
            beside: false,
            details_loops: Vec::new(),
            open_people: 0,
            new_group: false,
            new_add_slot: Default::default(),
            details_loops_all: false,
            details_wake: None,
            details_subthreads: Vec::new(),
            details_tab: 0,
            details_library: Vec::new(),
            details_live: std::collections::HashMap::new(),
            following: false,
            reports_open: std::collections::HashSet::new(),
            reply_panel: None,
            page_panel: None,
            board: None,
            side_order: Vec::new(),
            side_moves: Vec::new(),
            side_drawn: false,
            forced: Forced::default(),
            hover_at: None,
            hover_pop: false,
            picker_over: None,
            peek_at: None,
            last_at: None,
            hover_queue: None,
            answers: HashMap::new(),
            form_said: HashMap::new(),
            box_asks: false,
            box_empty: true,
            opened: Default::default(),
            trace_open: Default::default(),
            rail_open: Default::default(),
            cmd_open: Default::default(),
            fold_open: Default::default(),
            run_held: HashMap::new(),
            pages: HashMap::new(),
            pager: cx.focus_handle(),
            focus_before_click: None,
            editing: None,
            settings_open: false,
            settings_staged: false,
            prefs,
            search_open: false,
            search,
            search_hl: 0,
            turn: TurnUi::Idle,
            anchors: Default::default(),
            glide: None,
            model_facts: Default::default(),
            live: None,
            attached: std::sync::Arc::new(()),
            demo_pick: None,
            stage: Default::default(),
            rows: Rows::default(),
            pending: Vec::new(),
            name_after: None,
            end_fix: None,
            new_kind: Default::default(),
            new_channel: None,
            new_folder: None,
            new_tile: None,
            new_repo: false,
            new_worktree: false,
            new_branches: Vec::new(),
            new_base: None,
            new_computer: None,
            new_folder_there: false,
            new_error: None,
            held: None,
            reacting: None,
            replying: None,
            failover_note: None,
            switch_next: Default::default(),
            window_read: Default::default(),
            switch_live: None,
            switch_anchors: Default::default(),
            switch_pop: None,
            switch_area: Default::default(),
            flow: None,
            run_clock: None,
            run_from: None,
            recent_reactions: super::turn::recent_reactions(cx),
            own_runs: HashMap::new(),
            coding_rows: HashMap::new(),
            from: None,
            keep_top: None,
            moved,
            trim_wait: None,
            earlier_wait: false,
            reveal_wait: None,
            search_rows: Default::default(),
            folded_cards: Default::default(),
            closed_cards: Default::default(),
            card_scrolls: Default::default(),
            new_below: false,
            new_count: 0,
            scrolled_up: false,
            box_up: false,
            minimap_hover: None,
            minimap_over: false,
            closing: None,
            autofocused: false,
            focus: cx.focus_handle(),
            draft_write: None,
            draft_kept,
            _subs: subs,
        };
        if this.retired_guide {
            this.reread_start_model(cx);
        }
        this
    }

    /// The composer's text changed: keep it once the typing pauses for [`DRAFT_PAUSE`].
    fn draft_changed(&mut self, cx: &mut Context<Self>) {
        // The first run's bar is never kept: what is typed there may be a sign-in code.
        if self.setup || draft_api(&self.model.key, cx).is_none() {
            return;
        }
        self.draft_write = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DRAFT_PAUSE).await;
            this.update(cx, |v, cx| v.write_draft(cx)).ok();
        }));
    }

    /// Keeps the composer's text as this thread's draft now (blank removes it).
    pub(super) fn write_draft(&mut self, cx: &mut Context<Self>) {
        self.draft_write = None;
        if self.setup {
            return;
        }
        let Some(api) = draft_api(&self.model.key, cx) else {
            return;
        };
        let text = self.composer.read(cx).text(cx);
        if text != self.draft_kept && api.draft_set(&self.model.key, &text).is_ok() {
            self.draft_kept = text;
        }
    }

    /// Whether a Pilot runs this thread (a DM with one, or the Pilot a thread addresses).
    pub fn has_pilot(&self) -> bool {
        self.model.pilot.is_some()
            || self
                .model
                .real
                .as_ref()
                .is_some_and(|r| r.teammate.is_some())
    }

    /// The model menu's extra rows for this thread: a Pilot's thread can save its model on the Pilot.
    pub(crate) fn model_hooks(
        view: &gpui::WeakEntity<Self>,
        cx: &App,
    ) -> crate::pages::foundations::model_menu::Hooks {
        let on_save = view.upgrade().filter(|v| v.read(cx).has_pilot()).map(|v| {
            #[allow(clippy::type_complexity)] // one-off signature, an alias would not be reused
            let save: std::rc::Rc<dyn Fn(&mut gpui::Window, &mut App)> =
                std::rc::Rc::new(move |_, cx| super::dm::save_to_pilot(&v, cx));
            save
        });
        let at_default = view
            .upgrade()
            .is_some_and(|v| v.read(cx).composer.read(cx).chip_muted);
        let target = view.clone();
        #[allow(clippy::type_complexity)] // one-off signature, an alias would not be reused
        let on_default: std::rc::Rc<
            dyn Fn(SharedString, SharedString, &mut gpui::Window, &mut App),
        > = std::rc::Rc::new(move |agent, model, _, cx| {
            target
                .update(cx, |v, cx| v.pick_agent_default(agent, model, cx))
                .ok();
        });
        let ids = view
            .upgrade()
            .and_then(|v| super::dm::thread_ids(&v.read(cx).model));
        crate::pages::foundations::model_menu::Hooks {
            on_save,
            on_default: Some(on_default),
            at_default,
            ids,
            level: None,
            offer: None,
        }
    }

    /// A box whose turns run in the box's mode (`turn::box_mode`): a coding thread's and New's (the boxes that name
    /// their model), never a Pilot's chat, which runs in the Pilot's.
    pub(crate) fn picks_access(&self) -> bool {
        let new_code = self.model.kind == Kind::NewThread && self.new_kind != super::add::NewKind::Channel;
        !self.pilot_dm() && (self.coding || new_code || self.retired_guide)
    }

    /// "Load earlier" (1057): the page before the loaded range is drawn over it, and the row on top stays on top.
    pub fn load_earlier(&mut self, cx: &mut Context<Self>) {
        self.load_once(None, cx);
    }

    /// [`Self::load_earlier`]; whether a page landed. A running turn's rows are never read over: where only a whole
    /// read would fit, the load waits for the turn's end (`earlier_wait`).
    /// With `to`, every row from that one on lands in the same read (a search result).
    fn load_once(&mut self, to: Option<i64>, cx: &mut Context<Self>) -> bool {
        let (Some(api), Some(id)) = (nova_data::api(cx), self.model.real.as_ref().and_then(|r| r.thread_id)) else {
            return false;
        };
        let (dm, base) = (self.model.kind == Kind::Dm, self.base_mark());
        let drawn = self.model.real.as_ref().and_then(|r| r.drawn);
        // The oldest drawn row: a turn's end keeps the cursor, and the range "Load earlier" widened keeps its start.
        let Some(first) = drawn.and_then(|d| d.older).or(self.from).or_else(|| super::real::thread_page(&api, id, None, super::real::PAGE).ok()?.1) else {
            return false;
        };
        // The first stored row on screen and its y: the pill and a Day divider differ in height from the rows that land
        // where they were, so an item count from the end does not keep it in place.
        let top = self.list.logical_scroll_top();
        let kept = (top.item_ix..self.model.items.len()).find_map(|i| Some((row_id(&self.model.items[i])?, self.list.bounds_for_item(i)?)));
        if let Some((cut, added, from, read)) = super::real::prepend(&api, id, dm, base, &mut self.model.items, first, drawn, to) {
            self.list.splice(0..cut, added);
            self.shift_rows(cut, added);
            self.from = Some(from);
            // The cursor's items moved by what landed; a running turn's rows after them are still not its own.
            if let Some(r) = self.model.real.as_mut() {
                r.drawn = r.drawn.map(|d| super::real::Drawn { len: d.len + added - cut, older: read.older, read: read.read, side: read.side, ..d });
            }
            self.keep(kept, gpui::ListOffset { item_ix: (top.item_ix + added).saturating_sub(cut), offset_in_item: top.offset_in_item });
            cx.notify();
            return true;
        }
        if self.running() {
            self.earlier_wait = true;
            return false;
        }
        let Some((mut items, drawn, from)) = super::real::widen(&api, id, dm, base, first, to) else {
            return false;
        };
        // As opening a thread and a turn's end do: the answer keeps its "From your brain" card (T51).
        let busy = api.ui_store().lock().ok().and_then(|s| s.thread(id).ok().flatten()).is_some_and(|t| crate::real::busy(&t));
        if !busy {
            super::real::attach_brain(&mut items, super::real::brain_of(&api, id));
        }
        let below = self.model.items.len().saturating_sub(top.item_ix);
        let ix = items.len().saturating_sub(below);
        self.from = Some(from);
        self.set_items(items);
        if let Some(r) = self.model.real.as_mut() {
            r.drawn = Some(drawn);
        }
        self.keep(kept, gpui::ListOffset { item_ix: ix, offset_in_item: top.offset_in_item });
        cx.notify();
        true
    }

    /// The item that holds stored row `k`: its own, or the one a later fold drew it into (the run it belongs to).
    fn item_of_row(&self, k: i64) -> Option<usize> {
        let items = &self.model.items;
        items.iter().position(|i| row_id(i) == Some(k)).or_else(|| items.iter().enumerate().filter_map(|(i, it)| Some((i, row_id(it)?))).take_while(|(_, r)| *r <= k).last().map(|(i, _)| i))
    }

    /// After rows landed over the drawn ones: the row that was first on screen goes back to the y it had (1057), else
    /// the list stands at `fallback`.
    fn keep(&mut self, kept: Option<(i64, gpui::Bounds<gpui::Pixels>)>, fallback: gpui::ListOffset) {
        match kept.and_then(|(k, b)| Some((k, b, self.item_of_row(k)?))) {
            Some((k, b, g)) => {
                // A page that fit the window was on its tail: the rows that land over it must not pull it to the end.
                self.list.pause_following_tail();
                self.list.scroll_to(gpui::ListOffset { item_ix: g, offset_in_item: px(0.) });
                // The row itself keeps its top; a run it was the tail of, now whole, keeps its bottom (its words).
                self.keep_top = row_id(&self.model.items[g]).map(|now| if now == k { (now, b.origin.y, 4, false) } else { (now, b.bottom(), 4, true) });
            }
            None => self.list.scroll_to(fallback),
        }
    }

    /// Items `0..cut` gave way to `added` others (A2's earlier page, its trim): what the view holds by item moves with
    /// its item, and what it held on the items that went goes.
    fn shift_rows(&mut self, cut: usize, added: usize) {
        let at = |i: usize| (i >= cut).then(|| i - cut + added);
        let set = |s: &mut std::collections::HashSet<usize>| *s = std::mem::take(s).into_iter().filter_map(at).collect();
        set(&mut self.opened);
        set(&mut self.trace_open);
        set(&mut self.rail_open);
        set(&mut self.reports_open);
        let pair = |s: &mut std::collections::HashSet<(usize, usize)>| *s = std::mem::take(s).into_iter().filter_map(|(i, j)| Some((at(i)?, j))).collect();
        pair(&mut self.cmd_open);
        pair(&mut self.fold_open);
        self.run_held = std::mem::take(&mut self.run_held).into_iter().filter_map(|(i, v)| Some((at(i)?, v))).collect();
        self.pages = std::mem::take(&mut self.pages).into_iter().filter_map(|(i, v)| Some((at(i)?, v))).collect();
        self.answers = std::mem::take(&mut self.answers).into_iter().filter_map(|(i, v)| Some((at(i)?, v))).collect();
        self.form_said = std::mem::take(&mut self.form_said).into_iter().filter_map(|(i, v)| Some((at(i)?, v))).collect();
        let slot = |s: Option<(u8, usize)>| s.and_then(|(k, i)| Some((k, at(i)?)));
        (self.hover_at, self.peek_at, self.last_at) = (slot(self.hover_at), slot(self.peek_at), slot(self.last_at));
        (self.reacting, self.active_session) = (self.reacting.and_then(at), self.active_session.and_then(at));
        self.switch_live = self.switch_live.and_then(|(i, m)| Some((at(i)?, m)));
        self.switch_pop = self.switch_pop.and_then(at);
        self.switch_anchors.borrow_mut().clear();
        {
            let mut anchors = self.anchors.borrow_mut();
            *anchors = std::mem::take(&mut *anchors).into_iter().filter_map(|((k, i), b)| Some(((k, at(i)?), b))).collect();
        }
        let (dock, over) = self.dock_over.get();
        self.dock_over.set(at(dock).map_or((0, 0.0), |d| (d, over)));
        if let Some(c) = self.closing.as_mut() {
            c.cards = c.cards.map(slot);
            c.reacting = c.reacting.and_then(at);
            // A minimap strip counts prompts, not items: the prompts that landed renumber it.
            c.minimap = None;
        }
        self.minimap_hover = None;
        if let Some(f) = self.end_fix.as_mut() {
            match at(f.at.item_ix) {
                Some(i) => f.at.item_ix = i,
                None => self.end_fix = None,
            }
        }
        if let Some(b) = self.live.as_mut() {
            b.shift(cut, added);
        }
        self.rows.entering.clear();
    }

    /// Nothing the reader has open over the rows (a hover card, a preview, a picker, a menu, an edit, search): a trim
    /// would pull the rows from under it.
    fn nothing_open(&self) -> bool {
        self.hover_at.is_none() && !self.hover_pop && self.peek_at.is_none() && self.reacting.is_none() && self.minimap_hover.is_none() && self.switch_pop.is_none() && self.editing.is_none() && !self.search_open && !self.settings_open
    }

    /// A widened view back to its newest page of rows (A2): the rows before the first message the person sent among
    /// them go under the pill. It rests on its tail ([`TRIM_AFTER`]) or the chat store let it go.
    pub(crate) fn trim_to_page(&mut self, cx: &mut Context<Self>) {
        self.trim_wait = None;
        let (Some(api), Some(id)) = (nova_data::api(cx), self.model.real.as_ref().and_then(|r| r.thread_id)) else {
            return;
        };
        if self.from.is_none() || !self.at_rest() || !self.nothing_open() {
            return;
        }
        let Some((cut, head, first)) = super::real::trim_at(&api, id, self.model.kind == Kind::Dm, &self.model.items) else {
            return;
        };
        let added = head.len();
        self.model.items.splice(0..cut, head);
        self.list.splice(0..cut, added);
        self.shift_rows(cut, added);
        self.from = None;
        if let Some(r) = self.model.real.as_mut() {
            r.drawn = r.drawn.map(|d| super::real::Drawn { len: d.len + added - cut, older: Some(first), ..d });
        }
        cx.notify();
    }

    /// A search result in view: the list scrolls to its item; a stored row not drawn yet has the pages up to it loaded
    /// first.
    pub fn reveal(&mut self, r: &super::search::Result, cx: &mut Context<Self>) {
        match r.row {
            Some(row) => self.reveal_row(row, cx),
            None => {
                if let Some(ix) = r.item {
                    self.list.scroll_to_reveal_item(ix);
                }
            }
        }
        cx.notify();
    }

    /// Stored row `row` on screen: the rows from it to the drawn ones land in one read first. A running turn that only
    /// a whole read could load under keeps it for its end, and a toast says so.
    fn reveal_row(&mut self, row: i64, cx: &mut Context<Self>) {
        let drawn = |v: &Self| v.model.items.iter().any(|i| row_id(i).is_some_and(|k| k <= row));
        if !drawn(self) && !self.load_once(Some(row), cx) && self.earlier_wait {
            self.earlier_wait = false;
            self.reveal_wait = Some(row);
            nova_kit::overlays::toast(nova_kit::overlays::Toast::info(OPENS_AFTER_TURN), cx);
            return;
        }
        if let Some(ix) = self.item_of_row(row) {
            // The result is the place now, not the row that was on top.
            self.keep_top = None;
            self.list.scroll_to_reveal_item(ix);
        }
    }

    /// Replaces the items (scene staging) and resets the list.
    pub fn set_items(&mut self, items: Vec<Item>) {
        self.swap_items(items);
        self.list.reset(self.model.items.len());
    }

    /// Replaces the items, leaving the list to its caller: how many leading rows are the same as before.
    pub(super) fn swap_items(&mut self, mut items: Vec<Item>) -> usize {
        items::settle_waits(&mut items);
        let same = self.model.items.iter().zip(&items).take_while(|(a, b)| a == b).count();
        self.model.items = items;
        // Items from anywhere but a turn's stored read: the next turn's end reads the whole thread again (1056).
        if let Some(r) = self.model.real.as_mut() {
            r.drawn = None;
        }
        self.rows.entering.clear();
        self.end_fix = None;
        self.new_below = false;
        self.new_count = 0;
        self.scrolled_up = false;
        self.opened.clear();
        self.run_held.clear();
        self.pages.clear();
        same
    }

    /// The rows from `from` on were replaced: none of them is still arriving.
    pub(super) fn settle_arrivals(&mut self, from: usize) {
        self.rows.entering.retain(|e| e.0 < from);
    }

    /// Item `ix` leaves the list outside [`Self::set_items`]. When the view's cursor keeps it, the cursor no longer
    /// matches the list and goes: the next turn's end reads the whole thread (1198).
    pub(super) fn cut_drawn(&mut self, ix: usize) {
        if let Some(r) = self.model.real.as_mut() {
            r.drawn = r.drawn.filter(|d| ix >= d.kept());
        }
    }

    pub fn push(&mut self, item: Item, cx: &mut Context<Self>) {
        let n = self.model.items.len();
        let class = Arrival::of(&item);
        self.model.items.push(item);
        self.rows.arrive(n, class, true, cx.reduce_motion());
        // Motion spec 4.6: the tail is followed only while the reader is on it; a row landing below a
        // reader up the thread raises the "New messages" pill. Their own send lands them below.
        let at_end = self.follows_tail();
        self.list.splice(n..n, 1);
        if at_end || class == Arrival::Sent {
            self.list.scroll_to_end();
            self.new_below = false;
            self.new_count = 0;
            self.scrolled_up = false;
        } else {
            self.new_below = true;
            self.new_count += usize::from(class == Arrival::Agent);
        }
        cx.notify();
    }

    /// The model-ask card at `ix` is about to leave the list: it fades out where it was drawn ([`Self::leaving_card`]).
    pub(crate) fn card_leaves(&mut self, ix: usize) {
        let painted = self.rows.card_at.get().filter(|c| c.0 == ix).map(|c| c.1);
        if let (Some(item @ Item::ModelPick(_)), Some(b)) = (self.model.items.get(ix), painted) {
            let ui = self.item_ui_with(ix, self.docked_question(), items::one_voice(&self.model.items));
            self.rows.leaving = Some((item.clone(), ui, b, Transition::start(ease::POP_OUT)));
        }
    }

    /// The leaving card's ghost over the list, taking no pointer, until its fade is done.
    fn leaving_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (item, ui, b, tr) = self.rows.leaving.clone()?;
        if !tr.active() || motion::resting() {
            self.rows.leaving = None;
            return None;
        }
        window.request_animation_frame();
        let k = tr.progress().clamp(0.0, 1.0);
        let card = items::render(&item, &ui, &cx.entity(), window, cx);
        Some(
            gpui::deferred(
                gpui::anchored().position(b.origin).child(
                    div()
                        .id("mp-leaving")
                        .debug_selector(|| "mp-leaving".into())
                        .relative()
                        .w(b.size.width)
                        .opacity(1.0 - k)
                        .child(card)
                        .child(div().absolute().left_0().top_0().size_full().occlude()),
                ),
            )
            .into_any_element(),
        )
    }

    /// Whether the list rides its tail (motion spec 4.6: auto-scroll only while the reader is at the
    /// bottom). When the list cannot say yet (no layout, or rows still unmeasured) the anchor answers
    /// instead: pinned past the last item follows, an anchor mid-list does not.
    /// The chat box takes the keyboard again on the next draw, as when the thread first opened.
    pub(crate) fn focus_again(&mut self) {
        self.autofocused = false;
    }

    /// A pill's press: the thread glides down to its newest line on `ease::JUMP` and follows its tail once it lands. A long
    /// way is cut to the last screen first, so the glide never shows more than a screen going by; under reduced motion it
    /// lands at once.
    pub(crate) fn jump_to_end(&mut self, cx: &mut Context<Self>) {
        self.new_below = false;
        self.new_count = 0;
        self.scrolled_up = false;
        self.rows.glide = Glide::default();
        let off = f32::from(self.list.scroll_px_offset_for_scrollbar().y).abs();
        let max = f32::from(self.list.max_offset_for_scrollbar().y);
        let screen = f32::from(self.list.viewport_bounds().size.height);
        let left = max - off;
        if cx.reduce_motion() || motion::resting() || left <= 1.0 || screen <= 0.0 {
            self.rows.jumping = false;
            self.list.scroll_to_end();
        } else {
            if left > screen {
                self.list.set_offset_from_scrollbar(gpui::point(px(0.), -px(max - screen)));
            }
            self.rows.glide.push_on(left.min(screen), ease::JUMP, false);
            self.rows.jumping = true;
        }
        cx.notify();
    }

    pub(crate) fn follows_tail(&self) -> bool {
        self.list
            .is_scrolled_to_end()
            .unwrap_or_else(|| self.list.logical_scroll_top().item_ix >= self.list.item_count())
    }

    /// A real send appends the person's line through the builder, not `push`: its optimistic-sent rise.
    pub(crate) fn sent_arrival(&mut self, ix: usize, reduce: bool) {
        self.rows.arrive(ix, Arrival::Sent, true, reduce);
    }

    /// Message-class arrivals on rows a live turn appended (it splices items in without `push`).
    pub(crate) fn message_arrivals(&mut self, from: usize, reduce: bool) {
        for ix in from..self.model.items.len() {
            if Arrival::of(&self.model.items[ix]) == Arrival::Agent {
                self.rows.arrive(ix, Arrival::Agent, true, reduce);
            }
        }
    }

    pub(crate) fn replace(&mut self, ix: usize, item: Item, cx: &mut Context<Self>) {
        if ix < self.model.items.len() {
            // A reply taking the thinking row's place fades in (a streamed update to the same item does not).
            if matches!(self.model.items[ix], Item::Thinking { .. })
                && !matches!(item, Item::Thinking { .. })
            {
                self.rows
                    .arrive(ix, Arrival::of(&item), false, cx.reduce_motion());
            }
            self.model.items[ix] = item;
            // The same row, new words (a streamed reply): measured again where it stands, so the list keeps its place
            // (a splice would reset a row scrolled part way to its top and jump).
            self.list.remeasure_items(ix..ix + 1);
            cx.notify();
        }
    }

    pub(super) fn thinking_ix(&self) -> Option<usize> {
        self.model
            .items
            .iter()
            .rposition(|i| matches!(i, Item::Thinking { .. }))
    }

    pub fn running(&self) -> bool {
        self.turn.is_running() || self.thinking_ix().is_some()
    }

    /// Nothing in flight: no turn, no run followed, no draft waiting to be kept. The chat store may let it go.
    pub(super) fn at_rest(&self) -> bool {
        !self.running() && self.live.is_none() && !self.following && self.draft_write.is_none()
    }

    fn now_label() -> SharedString {
        // TODO real data: message times come from the shell API; fixtures use the next reference time.
        "11:42".into()
    }

    pub(crate) fn on_composer(&mut self, ev: &ComposerEvent, cx: &mut Context<Self>) {
        // The first run's thread takes no turn while its steps are open (nothing is signed in yet).
        if let (true, ComposerEvent::Send { .. }) = (self.setup, ev) {
            return;
        }
        // A send refused for length: the line over the box comes or goes, nothing is sent.
        if let ComposerEvent::TooLong(_) = ev {
            return cx.notify();
        }
        // A form's short-text field waits: what the chat box sends is its answer, not a message.
        if let (ComposerEvent::Send { text, .. }, Some(ix)) = (ev, self.open_question().filter(|&i| self.form_field(i).is_some_and(|f| f.1 == "text"))) {
            self.form_said.insert(ix, vec![text.trim().to_string()]);
            return self.form_send(ix, cx);
        }
        // A send takes the draft with it at once (the composer clears after this event).
        if matches!(ev, ComposerEvent::Send { .. } | ComposerEvent::Steer { .. } | ComposerEvent::Voice { .. }) {
            if let Some(api) = draft_api(&self.model.key, cx) {
                self.draft_write = None;
                if api.draft_set(&self.model.key, "").is_ok() {
                    self.draft_kept.clear();
                }
            }
        }
        // The Ask tray's question takes the chat box's send: blank, the picked choice; words, the person's own answer.
        if let (ComposerEvent::Send { text, attachments }, Some(ix)) = (ev, self.docked_question()) {
            if attachments.is_empty() && !text.contains("[[file:") && self.answer_from_box(ix, text.trim(), cx) {
                return;
            }
        }
        if self.model.real.is_some() {
            use super::turn::GoalOp;
            match ev {
                ComposerEvent::Send { text, attachments } => {
                    let (text, files) = super::refs::outgoing(text, attachments, cx);
                    // A blank send says nothing: no turn starts (it ran one with an empty prompt, on a real agent).
                    if files.is_empty() && text.trim().is_empty() {
                        return;
                    }
                    if files.is_empty() && self.route_to_session(&text, cx) {
                        return;
                    }
                    // Plain text is the denial's reason (PR 1261); a send with attachments or file chips denies too and
                    // goes out as the message it is. A thread pinned to another computer declines the same way: the
                    // approval waits here either way.
                    let plain = files.is_empty() && !text.contains("[[file:");
                    if self.decline_on_send(&text, plain, cx) {
                        return;
                    }
                    // J7: a linked computer is chosen under the chat box, so the message is a session there.
                    if let Some((key, name)) = self.run_on.clone() {
                        return self.start_session_on(key, name, text, !files.is_empty(), cx);
                    }
                    self.real_send(text, files, cx)
                }
                // Cmd+Enter while the turn runs: the words go in now and stop the turn (a send with files queues).
                ComposerEvent::Steer { text, attachments } => {
                    let (text, files) = super::refs::outgoing(text, attachments, cx);
                    // A steer never leaves an approval hanging: the card takes the Deny, then the words go in.
                    if !(files.is_empty() && text.trim().is_empty()) {
                        self.decline_on_send(&text, false, cx);
                    }
                    self.real_steer(text, files, cx)
                }
                ComposerEvent::Command { name, arg } => match name.as_ref() {
                    "/btw" if !arg.is_empty() => self.real_aside(arg.clone(), cx),
                    "/queue" if !arg.is_empty() => self.real_goal(GoalOp::Queue(arg.clone()), cx),
                    "/stop" => self.real_stop(cx),
                    "/model" => self.real_model_command(arg, cx),
                    "/status" => self.show_status(cx),
                    "/clear" => self.clear_draft(cx),
                    "/compact" => self.compact(cx),
                    "/plan" => {
                        self.real_send(format!("/plan {arg}").trim().to_string(), Vec::new(), cx)
                    }
                    super::leave::LEAVE if !arg.is_empty() => {
                        self.real_leave(arg.clone(), false, cx)
                    }
                    super::leave::LEAVE_PLAN if !arg.is_empty() => {
                        self.real_leave(arg.clone(), true, cx)
                    }
                    _ => {}
                },
                ComposerEvent::Stop => self.real_stop(cx),
                ComposerEvent::Voice { .. } => {}
                // Handled at the top.
                ComposerEvent::TooLong(_) => {}
                ComposerEvent::SetGoal(text) => {
                    let title = if text.trim().is_empty() {
                        "New goal".to_string()
                    } else {
                        text.trim().to_string()
                    };
                    self.composer.update(cx, |c, cx| c.set_text("", cx));
                    self.tray_open = true;
                    self.real_goal(GoalOp::Set(title), cx);
                }
                ComposerEvent::ModelPicked { model, effort, ids } => {
                    self.model.model = model.clone();
                    self.model.model_icon = nova_kit::catalog::model_icon(model).unwrap_or("");
                    // A chat's one agent takes the pick as its model here; anything else switches the thread's own.
                    let sole = match (Self::api(cx), self.real_thread()) {
                        (Some(api), Some(id)) => super::real::sole_agent(&api, id).map(|(member, ..)| member),
                        _ => None,
                    };
                    match sole {
                        Some(member) => self.set_agent_model(&member, model, ids.clone(), *effort, cx),
                        None => self.real_switch(model, ids.clone(), *effort, cx),
                    }
                    // The next New starts on it (T3 Code keeps the composer's model sticky the same way).
                    if let (Some(api), Some(r)) = (Self::api(cx), self.model.real.as_ref().filter(|_| self.model.kind == Kind::NewThread)) {
                        if let Some(m) = r.model.as_deref() {
                            super::real::keep_new_thread_model(&api, &r.agent, m, r.effort.as_deref());
                        }
                    }
                    cx.notify();
                }
            }
            return;
        }
        // The sample has no queue to pass: a steer is a send.
        if let ComposerEvent::Steer { text, attachments } = ev {
            return self.on_composer(&ComposerEvent::Send { text: text.clone(), attachments: attachments.clone() }, cx);
        }
        match ev {
            // Handled above: a steer as a send, a length refusal at the top.
            ComposerEvent::Steer { .. } | ComposerEvent::TooLong(_) => {}
            ComposerEvent::Send { text, .. } if super::demo::is(&self.model) && self.running() => {
                // 527: one demo turn at a time; the draft waits in the composer.
                self.composer.update(cx, |c, cx| c.set_text(text, cx));
            }
            ComposerEvent::Send { text, .. } if self.route_to_session(text, cx) => {}
            ComposerEvent::Send { text, attachments } => {
                let attachment = attachments.first().map(|a| a.name.clone());
                let text = &super::refs::shown(text);
                let mut item = match self.model.kind {
                    Kind::Dm => {
                        // The names "@" offers read back as mentions, as the stored line reads them.
                        let known: Vec<(SharedString, Option<Mark>)> = self.composer.read(cx).config.mentions.iter().map(|m| (m.name.clone(), match m.face { Face::Mark(k) => Some(k), _ => None })).collect();
                        match Item::bubble_with(text, &known) {
                            Item::Bubble { spans, .. } => Item::Bubble { text: text.clone().into(), attachment, screenshot: false, id: None, reactions: vec![], quote: None, spans },
                            other => other,
                        }
                    }
                    _ => Item::message(Who::me(), &Self::now_label(), spans(text)),
                };
                if let (Item::Message { quote, .. } | Item::Bubble { quote, .. }, Some(q)) =
                    (&mut item, self.replying.take())
                {
                    *quote = Some(q);
                }
                self.push(item, cx);
                let mentioned = spans(text).iter().find_map(|s| match s {
                    data::Span::Mention { pilot: Some(m), .. } => Some(*m),
                    _ => None,
                });
                let pilot = self.model.pilot.as_ref().map(|c| c.0).or(mentioned);
                if let Some(m) = pilot {
                    self.start_turn(m, text.clone(), cx);
                }
            }
            ComposerEvent::Command { name, arg } => match name.as_ref() {
                "/btw" if !arg.is_empty() => {
                    let m = self.model.pilot.as_ref().map(|c| c.0).unwrap_or(Mark::Lead);
                    let question: SharedString = arg.clone().into();
                    self.push(
                        Item::Aside {
                            mark: m,
                            question: question.clone(),
                            answer: None,
                            thread: None,
                        },
                        cx,
                    );
                    let ix = self.model.items.len() - 1;
                    // TODO real data: turn_aside(thread_id, prompt) on feat/chat-backends answers it.
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(1600))
                            .await;
                        this.update(cx, |v, cx| {
                            let item = Item::Aside {
                                mark: m,
                                question,
                                answer: Some("The About page still has the old logo.".into()),
                                thread: None,
                            };
                            v.replace(ix, item, cx);
                        })
                        .ok();
                    })
                    .detach();
                }
                "/queue" if !arg.is_empty() => {
                    // TODO real data: queue_add.
                    if let Some(g) = self.model.goal.as_mut() {
                        g.queue.push(arg.clone().into());
                        self.tray_open = true;
                        cx.notify();
                    } else {
                        self.push(Item::message(Who::me(), &Self::now_label(), spans(arg)), cx);
                    }
                }
                "/stop" => self.stop_turn(cx),
                "/status" => self.show_status(cx),
                "/clear" => self.clear_draft(cx),
                "/compact" => self.sample_compact(cx),
                "/plan" => self.push(
                    Item::message(
                        Who::me(),
                        &Self::now_label(),
                        spans(&format!("/plan {arg}")),
                    ),
                    cx,
                ),
                _ => {}
            },
            ComposerEvent::Stop => self.stop_turn(cx),
            ComposerEvent::Voice { seconds } => {
                let text: SharedString =
                    format!("Voice note, {}:{:02}", seconds / 60, seconds % 60).into();
                let item = match self.model.kind {
                    Kind::Dm => Item::bubble(&text),
                    _ => Item::message(
                        Who::me(),
                        &Self::now_label(),
                        vec![data::Span::Text(text.clone())],
                    ),
                };
                self.push(item, cx);
                if let Some((m, ..)) = self.model.pilot {
                    self.start_turn(m, text.to_string(), cx);
                }
            }
            ComposerEvent::SetGoal(text) => {
                // TODO real data: goal_set.
                let title = if text.trim().is_empty() {
                    "New goal".to_string()
                } else {
                    text.trim().to_string()
                };
                self.model.goal = Some(Goal {
                    title: title.into(),
                    steps: vec![],
                    queue: vec![],
                    paused: false,
                });
                self.tray_open = true;
                self.composer.update(cx, |c, cx| c.set_text("", cx));
                cx.notify();
            }
            ComposerEvent::ModelPicked { model, .. } => {
                // TODO real data: turn_switch_model.
                self.model.model = model.clone();
                self.model.model_icon = nova_kit::catalog::model_icon(model).unwrap_or("");
                cx.notify();
            }
        }
    }

    /// The turn's only writer (ticket 486): `turn`, the composer's `running` pill, the thinking row
    /// and the Pilot's mark move together through `turn_move`, or not at all. A move the machine
    /// does not know - a start while work is in flight, a rest with none - is refused and changes
    /// nothing. `running()` is the legality check, so a rest also takes down a thinking row no task
    /// owns (staged rows, a task the store lost).
    pub(crate) fn turn_move(
        &mut self,
        go: TurnGo,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        match go {
            TurnGo::Start { task, thinking } => {
                if self.running() {
                    return Err("a turn is already running");
                }
                self.failover_note = None;
                self.push(thinking, cx);
                self.composer.update(cx, |c, cx| {
                    c.set_running(true, cx);
                    cx.notify();
                });
                self.set_pilot_state(MarkState::Thinking, "Thinking", cx);
                self.turn = TurnUi::Running(task);
                self.run_from = Some((cx.background_executor().now(), nova_data::now_ms()));
                // The run's time moves on by the clock too, not only when an event comes.
                self.run_clock = Some(cx.spawn(async move |this, cx| {
                    let mut wait = Duration::from_secs(1);
                    loop {
                        cx.background_executor().timer(wait).await;
                        match this.update(cx, |v, cx| v.tick_run(cx)) {
                            Ok(Some(next)) => wait = next,
                            _ => break,
                        }
                    }
                }));
            }
            TurnGo::End(rest) => {
                if !self.running() {
                    return Err("no turn is running");
                }
                self.turn = TurnUi::Idle;
                self.run_clock = None;
                // The failover's note lasts while the run goes on elsewhere; once it ends, its rows tell it (review of
                // the service fallback, Nov 29: "A spinner never stays up after the run ends").
                self.failover_note = None;
                let at = self.run_now(cx);
                self.run_from = None;
                if let Some(mut b) = self.live.take() {
                    b.event(
                        &mut self.model.items,
                        &nova_data::serde_json::json!({ "type": "done" }),
                        at,
                    );
                }
                match rest {
                    TurnRest::Replied(reply) => {
                        if let Some(ix) = self.thinking_ix() {
                            self.replace(ix, reply, cx);
                        }
                        self.set_pilot_state(MarkState::Working, "Working", cx);
                    }
                    TurnRest::Done => {
                        // No kept item is a Thinking row (`Drawn::live`): the cursor still matches the list. The list
                        // hears of it once, with the rest of the turn's end (`end_turn`).
                        self.model
                            .items
                            .retain(|i| !matches!(i, Item::Thinking { .. }));
                        // #388: a turn whose last reply failed keeps the sag; a clean end settles into done.
                        let failed = self
                            .model
                            .items
                            .iter()
                            .rev()
                            .find_map(|i| match i {
                                Item::Message { error, .. } => Some(error.is_some()),
                                _ => None,
                            })
                            .unwrap_or(false);
                        let rest = if failed {
                            (MarkState::Error, "Stopped on an error")
                        } else {
                            (MarkState::Done, "Done")
                        };
                        self.set_pilot_state(rest.0, rest.1, cx);
                    }
                    TurnRest::Stopped => {
                        if let Some(ix) = self.thinking_ix() {
                            self.model.items.remove(ix);
                            self.list.splice(ix..ix + 1, 0);
                        }
                        for item in &mut self.model.items {
                            if let Item::Activity { steps, .. } = item {
                                finish_steps(steps);
                            }
                        }
                        self.set_pilot_state(MarkState::Idle, "Idle", cx);
                    }
                }
                self.composer.update(cx, |c, cx| {
                    c.set_running(false, cx);
                    cx.notify();
                });
                cx.notify();
            }
        }
        Ok(())
    }

    /// Shows the thinking row with the live mark, then the pilot's reply.
    fn start_turn(&mut self, m: Mark, prompt: String, cx: &mut Context<Self>) {
        if super::demo::is(&self.model) {
            // 527: the demo plays its scripted turn, never a provider.
            return self.demo_turn(cx);
        }
        let label: SharedString = if prompt.to_lowercase().contains("page") {
            "Reading 6 pages".into()
        } else {
            "Thinking".into()
        };
        let subs = if label.starts_with("Reading") {
            vec![
                "staging.example.com/signup".into(),
                "staging.example.com/about".into(),
            ]
        } else {
            vec![]
        };
        let thinking = Item::Thinking {
            mark: m,
            state: MarkState::Thinking,
            label,
            subs,
        };
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2600))
                .await;
            this.update(cx, |v, cx| v.finish_turn(m, cx)).ok();
        });
        let _ = self.turn_move(TurnGo::Start { task, thinking }, cx);
    }

    fn finish_turn(&mut self, m: Mark, cx: &mut Context<Self>) {
        let reply = match self.model.kind {
            Kind::Dm => Item::line(m, "Two pages still link to the old domain: About and Blog."),
            _ => Item::message(
                Who::Pilot(m),
                &Self::now_label(),
                vec![data::t("On it. I will post here when it is done.")],
            ),
        };
        let _ = self.turn_move(TurnGo::End(TurnRest::Replied(reply)), cx);
    }

    fn stop_turn(&mut self, cx: &mut Context<Self>) {
        let _ = self.turn_move(TurnGo::End(TurnRest::Stopped), cx);
    }

    /// Stops the running turn, as the chat box's Stop does: the store's turn on the person's data, else the sample's.
    pub(crate) fn stop_now(&mut self, cx: &mut Context<Self>) {
        if self.model.real.is_some() {
            self.real_stop(cx)
        } else {
            self.stop_turn(cx)
        }
    }

    pub(super) fn set_pilot_state(
        &mut self,
        state: MarkState,
        status: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(c) = self.model.pilot.as_mut() {
            c.1 = state;
            c.2 = status.to_string().into();
            cx.notify();
        }
    }

    // Goal tray --------------------------------------------------------------------------------

    pub fn toggle_tray(&mut self, cx: &mut Context<Self>) {
        self.tray_open = !self.tray_open;
        cx.notify();
    }

    /// The queue chip: open or close the list of messages that wait.
    pub fn toggle_queue(&mut self, cx: &mut Context<Self>) {
        self.queue_open = !self.queue_open;
        cx.notify();
    }

    /// Whether the queue's popover shows (opened, or held open by a scene).
    pub fn queue_shown(&self) -> bool {
        self.queue_open || self.forced.queue_open
    }

    /// J4: open or close the sub-threads pane (the header's count chip). Opening picks the row that most needs the
    /// person: needs-you first, then working, then a ready PR.
    pub fn toggle_sessions(&mut self, cx: &mut Context<Self>) {
        self.sessions_open = !self.sessions_open;
        if self.sessions_open {
            if let Some(row) = super::sessions::preferred(&self.session_rows()) {
                self.active_session = Some(row.ix);
                super::sessions::child_view(self, &row, cx);
            }
            self.opened(super::side::Side::Sessions);
        } else {
            self.side_order.retain(|s| *s != super::side::Side::Sessions);
        }
        cx.notify();
    }

    /// Open session item `ix` itself beside the channel: its live messages, steps, approvals and composer, not another
    /// copy of the channel's session list.
    pub fn open_session_panel(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.session_rows().into_iter().find(|r| r.ix == ix) else {
            return;
        };
        self.sessions_open = true;
        self.active_session = Some(ix);
        self.opened(super::side::Side::Sessions);
        if let Some(view) = super::sessions::child_view(self, &row, cx) {
            view.update(cx, |child, cx| {
                child.composer.update(cx, |c, cx| c.focus(window, cx));
            });
        }
        cx.notify();
    }

    /// R5: open or close the Pilot's Details pane; opening reads the loops it lists.
    pub fn toggle_details(&mut self, cx: &mut Context<Self>) {
        self.details_open = !self.details_open;
        if self.details_open {
            self.opened(super::side::Side::Details);
            self.details_loops = super::details::load(self, cx);
            self.details_wake = super::wake::load(self, cx);
            self.details_subthreads = super::details::subthreads(self, cx);
            self.details_library = super::library::load(self, cx);
            self.details_usage = self.plan_windows(cx);
        }
        cx.notify();
    }

    /// Details shows tab `tab` ([`super::library::TABS`]); the Library is read again as it opens.
    pub fn details_show(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.details_tab = tab.min(super::library::TABS.len() - 1);
        if self.details_tab == 1 {
            self.details_library = super::library::load(self, cx);
        }
        cx.notify();
    }

    /// A sub-thread's state or last step moved (`thread://child` `{parent, thread_id, state, step}`): its row shows it at
    /// once, and the list is read again so a thread the Pilot just opened is there. The one reader of the event: the
    /// Details row and the "Opened a sub-thread" step in the Worked row both take it from here.
    pub(crate) fn child_pulse(&mut self, p: &serde_json::Value, cx: &mut Context<Self>) {
        let Some(child) = p["thread_id"].as_i64() else { return };
        if super::real::child_pulse(&mut self.model.items, p) {
            cx.notify();
        }
        let state = if p["state"].as_str() == Some("waiting") { nova_shell::SessionStatus::NeedsYou } else { nova_shell::SessionStatus::Working };
        let step = p["step"]["label"].as_str().filter(|l| !l.is_empty()).map(|l| SharedString::from(l.to_string()));
        self.details_live.insert(child, (state, step));
        self.refresh_subthreads(cx);
    }

    /// The Sub-threads block reads the store again while Details is open.
    pub(crate) fn refresh_subthreads(&mut self, cx: &mut Context<Self>) {
        if self.details_open {
            self.details_subthreads = super::details::subthreads(self, cx);
        }
        cx.notify();
    }

    /// R5: a loop's toggle in the Details pane: the row flips at once and the store's automation is enabled or paused.
    pub fn set_loop(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        let Some(l) = self.details_loops.iter_mut().find(|l| l.id.as_ref() == id) else {
            return;
        };
        l.enabled = on;
        if let (Some(a), Some(b)) = (l.stored.as_mut(), crate::pages::home::backend::back(cx)) {
            match crate::pages::automations::real::set_enabled(&b, a, on) {
                Ok(()) => a.enabled = on,
                Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error(e), cx),
            }
            *l = super::details::Loop::of(a);
        } else if !on {
            l.last = "Paused".into();
        }
        cx.notify();
    }

    /// S1: open message `ix`'s reply thread beside the conversation (its hover's Reply in thread), Slack's way: its
    /// stored side thread when it has one (`child`), else a new one the first reply starts under this thread.
    pub fn open_thread_panel(
        &mut self,
        ix: usize,
        child: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = super::thread_panel::child_view(self, ix, child, cx) else {
            return;
        };
        view.update(cx, |c, cx| {
            c.composer.update(cx, |k, cx| k.focus(window, cx))
        });
        let host = cx.entity();
        self.reply_panel = Some(super::thread_panel::Panel::new(ix, view, &host, cx));
        self.replying = None;
        self.opened(super::side::Side::Thread);
        self.reacting = None;
        cx.notify();
    }

    /// A face on Pilot-to-Pilot line `ix` was pressed (its `k`th Pilot): their talk opens beside the conversation,
    /// read-only, where a reply thread opens.
    pub fn open_pair(&mut self, ix: usize, k: usize, cx: &mut Context<Self>) {
        let Some(Item::Relay { by, pilots, .. }) = self.model.items.get(ix).cloned() else { return };
        let Some(&(other, Some(child))) = pilots.get(k) else { return };
        let Some(w) = super::thread_panel::watch(&self.model, by, other, child, cx) else { return };
        let host = cx.entity();
        let view = w.talk.read(cx).host();
        let mut panel = super::thread_panel::Panel::new(ix, view, &host, cx);
        panel.watch = Some(w);
        self.reply_panel = Some(panel);
        self.replying = None;
        self.opened(super::side::Side::Thread);
        cx.notify();
    }

    /// A Page beside the conversation, newest on the right; Details and a reply thread stay open beside it.
    pub fn open_page_panel(&mut self, p: super::page_panel::PagePanel, cx: &mut Context<Self>) {
        self.page_panel = Some(p);
        self.opened(super::side::Side::Page);
        cx.notify();
    }

    /// The ticket board beside the conversation, newest on the right (Board in Details): this Pilot's tickets beside
    /// its DM, the channel's project's board beside a channel, else every ticket.
    pub fn open_board(&mut self, window: &Window, cx: &mut Context<Self>) {
        let scope = super::board_pane::scope_of(&self.model, window, cx);
        self.board = Some(super::board_pane::Board::read(scope, cx));
        self.opened(super::side::Side::Board);
        cx.notify();
    }

    /// Pane `side` just opened: it is the newest.
    fn opened(&mut self, side: super::side::Side) {
        self.side_order.retain(|s| *s != side);
        self.side_order.push(side);
    }

    /// The panes open beside the conversation, oldest first (one opened by a scene without [`Self::opened`] counts
    /// as the oldest).
    pub fn sides(&self) -> Vec<super::side::Side> {
        use super::side::Side;
        let open = |s: &Side| match s {
            Side::Details => self.details_open,
            Side::Thread => self.reply_panel.is_some(),
            Side::Sessions => self.sessions_open && !self.session_rows().is_empty(),
            Side::Page => self.page_panel.is_some(),
            Side::Board => self.board.is_some(),
        };
        let mut out: Vec<Side> = [Side::Details, Side::Thread, Side::Sessions, Side::Page, Side::Board]
            .into_iter()
            .filter(|s| open(s) && !self.side_order.contains(s))
            .collect();
        out.extend(self.side_order.iter().copied().filter(open));
        out
    }

    /// Pane `side`'s parts; a pane that already closed (`leaving`) is drawn from what it showed (`kept`) as it slides out.
    fn leaving_pane(&mut self, side: super::side::Side, leaving: bool, kept: &super::side::Kept, host: &Entity<Self>, window: &mut Window, cx: &mut App) -> Option<super::side::Pane> {
        use super::side::{Kept, Side};
        let build = |v: &ThreadView, window: &mut Window, cx: &mut App| match side {
            Side::Details => super::details::pane(v, host, window, cx),
            Side::Thread => super::thread_panel::pane(v, host, window, cx),
            Side::Sessions => super::sessions::pane(v, host, window, cx),
            Side::Page => super::page_panel::pane(v, host, window, cx),
            Side::Board => super::board_pane::pane(v, host, window, cx),
        };
        if !leaving {
            return build(self, window, cx);
        }
        let saved = (self.sessions_open, self.reply_panel.take(), self.page_panel.take(), self.board.take());
        self.sessions_open |= side == Side::Sessions;
        match kept {
            Kept::Thread(p) => self.reply_panel = Some(p.clone()),
            Kept::Page(p) => self.page_panel = Some(p.clone()),
            Kept::Board(b) => self.board = Some(b.clone()),
            Kept::Flag => {}
        }
        let pane = build(self, window, cx);
        (self.sessions_open, self.reply_panel, self.page_panel, self.board) = saved;
        pane
    }

    /// The thread stands the beside gutter in from a divider: a coding thread beside its pane, or any thread with a pane
    /// open (a Pilot DM's words ran up to Details).
    fn gutter_beside(&self) -> bool {
        self.beside || !self.sides().is_empty()
    }

    /// Closes the newest pane beside the conversation; `false` when there is none.
    pub fn close_newest_side(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(side) = self.sides().last().copied() else { return false };
        self.close_side(side, cx);
        true
    }

    pub fn close_side(&mut self, side: super::side::Side, cx: &mut Context<Self>) {
        use super::side::Side;
        match side {
            Side::Details => self.details_open = false,
            Side::Thread => self.reply_panel = None,
            Side::Sessions => self.sessions_open = false,
            Side::Page => self.page_panel = None,
            Side::Board => self.board = None,
        }
        self.side_order.retain(|s| *s != side);
        cx.notify();
    }

    pub fn close_details(&mut self, cx: &mut Context<Self>) {
        self.close_side(super::side::Side::Details, cx)
    }

    pub fn close_page_panel(&mut self, cx: &mut Context<Self>) {
        self.close_side(super::side::Side::Page, cx)
    }

    pub fn close_thread_panel(&mut self, cx: &mut Context<Self>) {
        self.close_side(super::side::Side::Thread, cx)
    }

    /// The composer's session mentions follow the sessions the thread has started.
    pub fn sync_sessions(&mut self, cx: &mut Context<Self>) {
        let rows = super::sessions::rows(&self.model.items);
        self.sync_sessions_with(&rows, cx);
    }

    fn sync_sessions_with(&mut self, rows: &[super::sessions::Row], cx: &mut Context<Self>) {
        if rows.is_empty() && self.session_handles.is_empty() {
            return;
        }
        let handles: Vec<String> = rows
            .iter()
            .map(|r| super::sessions::handle(&r.title))
            .collect();
        if handles != self.session_handles {
            self.session_handles = handles;
            let list = with_sessions(data::shared_mentions(cx), &self.model.items, self.model.real.as_ref().and_then(|r| r.thread_id));
            self.composer.update(cx, |c, _| c.config.mentions = list);
        }
        self.read_session_files_with(rows, cx);
    }

    /// J1: while the tray is open, ask what each session's worktree changed, once per set of sessions and states (a
    /// session that ends is asked again). The answer lands on the rows that carry no count of their own.
    fn read_session_files_with(&mut self, rows: &[super::sessions::Row], cx: &mut Context<Self>) {
        if !self.sessions_open {
            return;
        }
        let (Some(api), Some(id)) = (
            nova_data::api(cx),
            self.model.real.as_ref().and_then(|r| r.thread_id),
        ) else {
            return;
        };
        let asked: Vec<(i64, Option<nova_shell::SessionStatus>)> = rows
            .iter()
            .filter_map(|r| Some((r.thread?, r.status)))
            .collect();
        if asked.is_empty() || asked == self.session_read {
            return;
        }
        self.session_read = asked;
        let job = nova_data::seq_shell::rt::spawn_blocking(move || api.thread_sessions(id));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(rows)) = job.await else { return };
            this.update(cx, |v, cx| {
                v.session_files = rows
                    .into_iter()
                    .filter(|r| r.files > 0)
                    .map(|r| (r.id, r.files as u32))
                    .collect();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The tray's rows: the thread's sessions, each with the files its worktree changed where the line says none.
    pub fn session_rows(&self) -> Vec<super::sessions::Row> {
        let mut rows = super::sessions::rows(&self.model.items);
        for r in &mut rows {
            if r.files.is_none() {
                r.files = r.thread.and_then(|t| self.session_files.get(&t).copied());
            }
        }
        rows
    }

    /// J4, J1: `text` goes to the session on `thread` as the person's own prompt (`Api::session_prompt`): behind a
    /// working session it waits in the session's queue, on an idle one it is the next turn. A refusal is said. The
    /// samples keep it on the row's field only.
    pub fn prompt_session(&mut self, thread: Option<i64>, text: &str, cx: &mut Context<Self>) {
        let (Some(thread), Some(api)) = (thread, nova_data::api(cx)) else {
            return;
        };
        let text = text.to_string();
        let job = nova_data::seq_shell::rt::spawn(async move {
            api.session_prompt(thread, &text, ME)
                .await
                .map_err(|e| e.message)
        });
        cx.spawn(async move |this, cx| {
            let sent = job.await.unwrap_or_else(|e| Err(e.to_string()));
            this.update(cx, |_, cx| {
                if let Err(why) = sent {
                    eprintln!("ERROR the prompt for session {thread} was not sent: {why}");
                    nova_kit::overlays::toast(nova_kit::overlays::Toast::error(why), cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// J5: a draft that opens with a session's `@handle` goes to that session's next turn, not to the thread or its
    /// Pilot; a toast says where it went. False when the draft names no session.
    pub fn route_to_session(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let rows = super::sessions::rows(&self.model.items);
        let Some((row, rest)) = super::sessions::route(text, &rows) else {
            return false;
        };
        if rest.is_empty() {
            return false;
        }
        let (thread, title) = (row.thread, row.title.clone());
        self.prompt_session(thread, &rest, cx);
        nova_kit::overlays::toast(
            nova_kit::overlays::Toast::done(format!("Sent to {title}")),
            cx,
        );
        true
    }

    /// J4: the row's Stop ends the session's run.
    pub fn stop_session(&mut self, thread: Option<i64>, cx: &mut Context<Self>) {
        let (Some(thread), Some(api)) = (thread, nova_data::api(cx)) else {
            return;
        };
        api.stop_agent(thread, None);
        cx.notify();
    }

    pub fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        if self.model.real.is_some() {
            let paused = self.model.goal.as_ref().is_some_and(|g| g.paused);
            return self.real_goal(super::turn::GoalOp::Pause(!paused), cx);
        }
        if let Some(g) = self.model.goal.as_mut() {
            g.paused = !g.paused;
            cx.notify();
        }
    }

    pub fn stop_goal(&mut self, cx: &mut Context<Self>) {
        if self.model.real.is_some() {
            self.tray_open = false;
            self.editing = None;
            return self.real_goal(super::turn::GoalOp::Stop, cx);
        }
        self.model.goal = None;
        self.tray_open = false;
        self.editing = None;
        cx.notify();
    }

    pub fn remove_queued(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.model.real.is_some() {
            self.editing = None;
            return self.real_goal(super::turn::GoalOp::Remove(i), cx);
        }
        if let Some(g) = self.model.goal.as_mut() {
            if i < g.queue.len() {
                g.queue.remove(i);
            }
        }
        self.editing = None;
        cx.notify();
    }

    pub fn move_queued(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if self.model.real.is_some() {
            return self.real_goal(super::turn::GoalOp::Move(from, to), cx);
        }
        if let Some(g) = self.model.goal.as_mut() {
            if from < g.queue.len() {
                let item = g.queue.remove(from);
                let to = to.min(g.queue.len());
                g.queue.insert(to, item);
            }
        }
        cx.notify();
    }

    pub fn edit(&mut self, target: EditTarget, window: &mut Window, cx: &mut Context<Self>) {
        let text = match (target, self.model.goal.as_ref()) {
            (EditTarget::Queue(i), Some(g)) => g.queue.get(i).cloned(),
            (EditTarget::GoalTitle, Some(g)) => Some(g.title.clone()),
            _ => None,
        };
        let Some(text) = text else { return };
        let area = cx.new(|cx| {
            let mut a = TextArea::new("", AreaStyle::line(14., 20.), cx);
            a.set_text(text.to_string(), cx);
            a
        });
        let sub = cx.subscribe(
            &area,
            move |this: &mut Self, area, ev: &TextAreaEvent, cx| match ev {
                TextAreaEvent::Submit => {
                    let text = area.read(cx).text().trim().to_string();
                    if this.model.real.is_some() {
                        this.editing = None;
                        match target {
                            EditTarget::Queue(i) => {
                                this.real_goal(super::turn::GoalOp::Edit(i, text), cx)
                            }
                            EditTarget::GoalTitle if !text.is_empty() => {
                                this.real_goal(super::turn::GoalOp::Set(text), cx)
                            }
                            EditTarget::GoalTitle => cx.notify(),
                        }
                        return;
                    }
                    if let Some(g) = this.model.goal.as_mut() {
                        match target {
                            // TODO real data: queue_edit.
                            EditTarget::Queue(i) if !text.is_empty() => {
                                if let Some(q) = g.queue.get_mut(i) {
                                    *q = text.into()
                                }
                            }
                            EditTarget::Queue(i) => {
                                if i < g.queue.len() {
                                    g.queue.remove(i);
                                }
                            }
                            EditTarget::GoalTitle if !text.is_empty() => g.title = text.into(),
                            EditTarget::GoalTitle => {}
                        }
                    }
                    this.editing = None;
                    cx.notify();
                }
                TextAreaEvent::Escape => {
                    this.editing = None;
                    cx.notify();
                }
                _ => {}
            },
        );
        self._subs.push(sub);
        let f = area.read(cx).focus_handle_ref().clone();
        window.focus(&f, cx);
        self.editing = Some((target, area));
        self.tray_open = true;
        cx.notify();
    }

    fn edit_last(&mut self, _: &EditLastQueued, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(n) = self
            .model
            .goal
            .as_ref()
            .map(|g| g.queue.len())
            .filter(|n| *n > 0)
        {
            self.edit(EditTarget::Queue(n - 1), window, cx);
        } else {
            // #1240: with nothing queued the key steps the sidebar's rows (the root's Alt+Up).
            cx.propagate();
        }
    }

    // Messages ---------------------------------------------------------------------------------

    /// Toggles a card's chevron state: folds a code card to one line or opens it again; pins an error card's raw
    /// detail open or shut (ux-08).
    pub fn toggle_card(&mut self, key: SharedString, cx: &mut Context<Self>) {
        let ix = card_row(&key);
        if !self.folded_cards.remove(&key) {
            self.folded_cards.insert(key);
        }
        self.changed_in_place(ix);
        cx.notify();
    }

    /// Closes an error or code card for this person (the thread's stored event stays).
    pub fn close_card(&mut self, key: SharedString, cx: &mut Context<Self>) {
        let ix = card_row(&key);
        self.closed_cards.insert(key);
        self.changed_in_place(ix);
        cx.notify();
    }

    /// Row `ix` changed where it stands (a fold, a card, a command shown whole): the list measures that row again and the
    /// reader stays where they were, part way down it included. A splice told the list the row was new, which put the
    /// reader back at its top; measuring every row again cost the whole thread. `None`: a row it cannot name.
    fn changed_in_place(&self, ix: Option<usize>) {
        match ix {
            Some(ix) if ix < self.list.item_count() => self.list.remeasure_items(ix..ix + 1),
            Some(_) => {}
            None => self.list.remeasure(),
        }
    }

    /// Opens or folds a report back's details.
    pub fn toggle_report(&mut self, ix: usize, cx: &mut Context<Self>) {
        if !self.reports_open.remove(&ix) {
            self.reports_open.insert(ix);
        }
        self.changed_in_place(Some(ix));
        cx.notify();
    }

    /// Whether item `ix`'s run still goes: a step of it runs, or the turn's live row below is its own.
    pub(crate) fn run_going(&self, ix: usize) -> bool {
        self.model.items.get(ix).is_some_and(items::working) || self.thinking_ix().is_some_and(|k| k > ix && items::run_of(&self.model.items, k) == Some(ix))
    }

    pub fn toggle_activity(&mut self, ix: usize, cx: &mut Context<Self>) {
        // A coding thread's run is open while it goes and folded once it ends; a press holds the other way for good.
        if self.coding && !self.model.kind.direct() {
            if let Some(Item::Message { work: Some(super::data::Work { collapsed, .. }), .. }) = self.model.items.get(ix) {
                let open = items::run_open(*collapsed, self.run_held.get(&ix).copied(), true, self.run_going(ix));
                self.run_held.insert(ix, !open);
                self.changed_in_place(Some(ix));
                cx.notify();
                return;
            }
        }
        if let Some(
            Item::Activity { collapsed, .. }
            | Item::Message {
                work: Some(super::data::Work { collapsed, .. }),
                ..
            },
        ) = self.model.items.get_mut(ix)
        {
            *collapsed = !*collapsed;
            self.changed_in_place(Some(ix));
            cx.notify();
        }
    }

    /// #1243: an approval card of a real turn waits in this thread: a tool approval (its id is the hub's `ap<n>`) or
    /// a Pilot's own ask (`ask:<id>`).
    pub(crate) fn approval_open(&self) -> bool {
        self.shown_approval().is_some()
    }

    /// The waiting approval card the person is looking at, and its tag: the newest, nearest the composer (PR 1261:
    /// never an older Ship card above it). It reads the whole thread: a send declines only the newest of two waiting
    /// cards, so an older one can sit above the person's line.
    fn shown_approval(&self) -> Option<(usize, SharedString)> {
        let ask = nova_data::sequence_core::threadtools::ASK_TAG;
        self.model.items.iter().enumerate().rev().find_map(|(ix, i)| match i {
            Item::PilotLine {
                question: Some(q), ..
            } if q.picked.is_none() && (is_approval_id(&q.other) || (q.other.starts_with(ask) && items::is_approval(q))) => Some((ix, q.other.clone())),
            _ => None,
        })
    }

    /// #1243 decline on send: while an approval waits, a send answers the card shown as Deny. Plain text on a tool
    /// approval of this thread's own run goes to the agent as the reason and stays in the thread as the person's own
    /// message: true, and the text is not also sent as a message. Every other send (one with files, a steer, a Pilot's
    /// own ask card, a sub-agent's ask shown in its lead's chat) denies the card and returns false, so the words go out
    /// as the message they are. Nothing waiting declines nothing.
    fn decline_on_send(&mut self, text: &str, plain: bool, cx: &mut Context<Self>) -> bool {
        let Some((at, shown)) = self.shown_approval() else {
            return false;
        };
        let (Some(api), Some(thread)) = (draft_api(&self.model.key, cx), self.real_thread()) else {
            return false;
        };
        let declined = (plain && is_approval_id(&shown)).then(|| api.decline_pending(thread, &shown, text)).flatten();
        let Some(declined) = declined else {
            // A sub-agent's run is another thread's, so the shell declines nothing for this one: the hub still takes
            // the Deny while the question waits. An answered one is left alone.
            let waits = !is_approval_id(&shown) || api.approvals_pending().iter().any(|q| q.id() == shown.as_ref());
            let deny = match self.model.items.get(at) {
                Some(Item::PilotLine { question: Some(q), .. }) if waits => q.options.len() - 1,
                _ => return false,
            };
            self.real_approve(at, deny, cx);
            return false;
        };
        let card = self.model.items.iter().position(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.other.as_ref() == declined));
        if let Some(ix) = card {
            if let Some(Item::PilotLine {
                question: Some(q), ..
            }) = self.model.items.get_mut(ix)
            {
                q.picked = q.options.iter().position(|o| o.0.as_ref() == "Deny");
                q.other = "".into();
            }
            self.refresh_questions(ix);
        }
        // PR 1261: the reason shows as the person's line (the shell stored it, so a reload shows it too).
        let (dm, base) = (self.model.kind == Kind::Dm, self.base_mark());
        let mut fresh = super::real::Builder::new(dm, base);
        self.live.as_mut().unwrap_or(&mut fresh).person(
            &mut self.model.items,
            text.trim(),
            nova_data::now_ms(),
        );
        self.list.reset(self.model.items.len());
        cx.notify();
        true
    }

    /// A choice picked on a question card; Send answers with it.
    pub fn answer(&mut self, ix: usize, option: usize, cx: &mut Context<Self>) {
        self.answers.insert(ix, option);
        cx.notify();
    }

    /// Send on a question card (the picked references): a tool approval asked during a real turn is answered with the picked
    /// choice; any other question's answer posts as the person's message and the turn resumes. A suggested option is
    /// the standing pick — Send takes it as if clicked; an approval never falls back: nothing runs until a pill is
    /// clicked. Nothing picked and nothing suggested: nothing.
    pub fn send_answer(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.form_field(ix).is_some() {
            return self.form_send(ix, cx);
        }
        let option = match self.answers.get(&ix).copied() {
            Some(o) => o,
            None => match self.model.items.get(ix) {
                Some(Item::PilotLine {
                    question: Some(q), ..
                }) if q.picked.is_none() && !items::is_approval(q) => {
                    let Some(o) = items::suggested(q) else { return };
                    self.answers.insert(ix, o);
                    o
                }
                _ => return,
            },
        };
        if let Some(run) = items::questions(&self.model.items, ix) {
            self.pages.remove(&run.start);
        }
        if super::demo::is(&self.model) {
            return self.demo_answer(ix, option, cx);
        }
        if self.model.real.is_some() && self.real_approve(ix, option, cx) {
            self.answers.remove(&ix);
            return;
        }
        self.continue_question(ix, false, cx);
    }

    pub fn open_answer(&mut self, ix: usize, cx: &mut Context<Self>) {
        if !self.opened.remove(&ix) {
            self.opened.insert(ix);
        }
        self.changed_in_place(Some(ix));
        cx.notify();
    }

    pub fn page_card(
        &mut self,
        ix: usize,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(run) = items::questions(&self.model.items, ix) else {
            return;
        };
        let at = self.shown_question(&run).unwrap_or(run.start);
        let to = if forward {
            (at + 1).min(run.end - 1)
        } else {
            at.max(run.start + 1) - 1
        };
        self.pages.insert(run.start, to);
        self.refresh_questions(ix);
        window.focus(&self.pager, cx);
        cx.notify();
    }

    pub fn shown_question(&self, run: &std::ops::Range<usize>) -> Option<usize> {
        let open = |i: usize| matches!(&self.model.items[i], Item::PilotLine { question: Some(q), .. } if q.picked.is_none());
        let first = run.clone().find(|&i| open(i))?;
        Some(
            self.pages
                .get(&run.start)
                .copied()
                .filter(|i| run.contains(i))
                .unwrap_or(first),
        )
    }

    /// Where the model picker opens ([`crate::pages::foundations::model_menu::place_over`]): the model button's own span
    /// across its box's dock ([`items::DOCK`]) or, where neither side of that has the room, across the box alone, on the
    /// roomier side; its right edge on the button's. Before either is drawn, the button.
    pub(crate) fn picker_place(view: &Entity<Self>, button: nova_kit::overlays::Rect, p: nova_kit::overlays::Placement, cx: &mut App) -> (nova_kit::overlays::Rect, nova_kit::overlays::Side) {
        let (dock, input) = {
            let v = view.read(cx);
            (v.anchors.borrow().get(&items::DOCK).copied(), v.composer.read(cx).box_slot())
        };
        let dock = dock.map(|b| nova_kit::overlays::to_layer(b, cx));
        let input = input.rect(cx);
        let (at, side) = crate::pages::foundations::model_menu::place_over(button, dock, input, nova_kit::overlays::layer_size(cx), p);
        // Across the box alone: it stands over the dock's row on that side.
        let over = dock.filter(|d| (d.y, d.h) != (at.y, at.h)).map(|_| side);
        view.update(cx, |v, cx| {
            if v.picker_over != over {
                v.picker_over = over;
                cx.notify();
            }
        });
        (at, side)
    }

    /// The Ask tray's question: only a Pilot chat and a coding thread dock the open question on the
    /// chat box. A channel, a group chat and a DM with a person keep it as a card in the timeline.
    pub(crate) fn docked_question(&self) -> Option<usize> {
        (self.pilot_dm() || self.coding).then(|| self.open_question()).flatten()
    }

    /// The open question the person is asked now (approvals and walk-away cards keep their pills in the timeline): the
    /// newest unanswered one of the last turn (a send answers the docked one), the paged one when a turn asked several.
    pub(crate) fn open_question(&self) -> Option<usize> {
        let open = |i: usize| matches!(&self.model.items[i], Item::PilotLine { question: Some(q), .. } if q.picked.is_none() && !items::is_approval(q) && !super::leave::is_card(q));
        let last = items::last_turn(&self.model.items).map(|(i, _)| i).find(|&i| open(i))?;
        Some(
            items::questions(&self.model.items, last)
                .and_then(|r| self.shown_question(&r))
                .filter(|&i| open(i))
                .unwrap_or(last),
        )
    }

    /// Another of the turn's questions is shown, or the card's line already says this answer (688).
    #[cfg(test)]
    pub(crate) fn hidden(&self, ix: usize) -> bool {
        self.hidden_with(ix, self.docked_question())
    }

    pub(crate) fn hidden_with(&self, ix: usize, docked: Option<usize>) -> bool {
        docked == Some(ix)
            || items::questions(&self.model.items, ix)
                .and_then(|r| self.shown_question(&r))
                .is_some_and(|s| s != ix)
            || items::echoes_answer(&self.model.items, ix)
            || self.folded(ix)
            || items::track_of(&self.model.items, ix).is_some()
            || items::trails_reply(&self.model.items, ix)
            // No run summary line ("2 tool calls; denied 1") under an answer in a one-on-one
            // thread; its closed "Worked for" line holds the run.
            || (matches!(self.model.items.get(ix), Some(Item::Receipt(_))) && (self.model.kind == Kind::Dm || self.turns))
    }

    /// A row of a channel's hand-off chain under its closed trace line ([`items::chain`]): only the line draws.
    pub(crate) fn folded(&self, ix: usize) -> bool {
        !self.model.kind.direct()
            && items::chain(&self.model.items, ix)
                .is_some_and(|r| r.start != ix && !self.chain_open(&r))
    }

    /// A chain is folded to its one line, running or done, until the line is pressed (a channel is
    /// mostly people's text; a called Pilot shows one brief line, and the steps are a press away). The line itself
    /// says what runs now, so a running chain loses nothing by staying folded.
    pub(crate) fn chain_open(&self, r: &std::ops::Range<usize>) -> bool {
        self.trace_open.contains(&r.start)
    }

    /// The trace line's click: the chain opens under it, or folds back.
    pub fn toggle_trace(&mut self, start: usize, cx: &mut Context<Self>) {
        let Some(r) = items::chain(&self.model.items, start) else {
            return;
        };
        if !self.trace_open.remove(&r.start) {
            self.trace_open.insert(r.start);
        }
        self.list.splice(r.clone(), r.len());
        cx.notify();
    }

    /// The "+n more" tail of a thinking rail: opens the rest of the reads, or folds them back.
    pub fn toggle_command(&mut self, ix: usize, k: usize, cx: &mut Context<Self>) {
        if !self.cmd_open.remove(&(ix, k)) {
            self.cmd_open.insert((ix, k));
        }
        self.changed_in_place(Some(ix));
        cx.notify();
    }

    /// A "Used the computer, 3 steps" or "Ran 2 commands" row's click: its steps open under it, or fold back, and stay
    /// as the person left them.
    pub fn set_fold(&mut self, ix: usize, from: usize, open: bool, cx: &mut Context<Self>) {
        if open {
            self.fold_open.insert((ix, from));
        } else {
            self.fold_open.remove(&(ix, from));
        }
        self.changed_in_place(Some(ix));
        cx.notify();
    }

    pub fn toggle_rail(&mut self, ix: usize, cx: &mut Context<Self>) {
        if !self.rail_open.remove(&ix) {
            self.rail_open.insert(ix);
        }
        self.changed_in_place(Some(ix));
        cx.notify();
    }

    pub(super) fn refresh_questions(&mut self, ix: usize) {
        let run = items::questions(&self.model.items, ix).unwrap_or(ix..ix + 1);
        self.list.splice(run.clone(), run.len());
    }

    /// A choice row of the Ask tray pressed: a several-picks field toggles it; one pick takes it, or clears it when it
    /// is pressed again (#1045).
    pub fn pick_option(&mut self, ix: usize, option: usize, cx: &mut Context<Self>) {
        let Some(Item::PilotLine { question: Some(q), .. }) = self.model.items.get(ix) else { return };
        let Some(choice) = q.options.get(option).map(|o| o.0.to_string()) else { return };
        if self.form_field(ix).is_some_and(|f| f.1 == "picks") {
            return self.form_toggle(ix, choice, cx);
        }
        if self.answers.get(&ix) == Some(&option) {
            self.answers.remove(&ix);
            cx.notify();
        } else {
            self.answer(ix, option, cx);
        }
    }

    /// The Ask tray's number keys: 1 to 9 pick that row while the chat box is empty (a several-picks field toggles
    /// it). False when the key is no row's, so it types as it would.
    pub(crate) fn pick_by_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(ix) = self.docked_question() else { return false };
        let Some(Item::PilotLine { question: Some(q), .. }) = self.model.items.get(ix) else { return false };
        let Some(option) = key.parse::<usize>().ok().filter(|n| (1..=q.options.len().min(9)).contains(n)).map(|n| n - 1) else { return false };
        let choice = q.options[option].0.to_string();
        if self.form_field(ix).is_some_and(|f| f.1 == "picks") {
            self.form_toggle(ix, choice, cx);
        } else {
            self.answer(ix, option, cx);
        }
        true
    }

    /// The chat box's send while question `ix` waits in the Ask tray. Blank: the picked choice answers. Words: the
    /// person's own answer, where the question takes one (a several-picks field and a toggle do not: false, and the
    /// words go out as a message).
    fn answer_from_box(&mut self, ix: usize, words: &str, cx: &mut Context<Self>) -> bool {
        if words.is_empty() {
            self.send_answer(ix, cx);
            return true;
        }
        match self.form_field(ix).map(|f| f.1) {
            Some(kind) if kind == "pick" => {
                self.answers.remove(&ix);
                self.form_said.insert(ix, vec![words.to_string()]);
                self.form_send(ix, cx);
            }
            Some(_) => return false,
            // Any other question is answered by the words of a choice: these are its one choice now.
            None => {
                if let Some(Item::PilotLine { question: Some(q), .. }) = self.model.items.get_mut(ix) {
                    q.options = vec![(words.to_string().into(), false)];
                }
                self.answers.insert(ix, 0);
                self.send_answer(ix, cx);
            }
        }
        true
    }

    /// Continue on a question card: the answer posts as the person's bubble and the turn resumes.
    pub fn continue_question(&mut self, ix: usize, skip: bool, cx: &mut Context<Self>) {
        let Some(Item::PilotLine {
            mark,
            question: Some(q),
            id,
            ..
        }) = self.model.items.get(ix).cloned()
        else {
            return;
        };
        let text = if skip {
            "Skip for now.".to_string()
        } else {
            match self.answers.get(&ix) {
                Some(i) if *i < q.options.len() => q.options[*i].0.to_string(),
                _ => return,
            }
        };
        if let Some(Item::PilotLine { question, .. }) = self.model.items.get_mut(ix) {
            match (skip, question.as_mut()) {
                (false, Some(q)) => q.picked = self.answers.get(&ix).copied(),
                _ => *question = None,
            }
            self.refresh_questions(ix);
        }
        // On the person's data the answer is the person's message and runs a real turn; a setup card records its
        // choice first (T44), and Retry on a failed bring brings the same agent again (T85).
        if self.model.real.is_some() {
            if let Some(api) = nova_data::api(cx) {
                if let Ok(s) = api.store.lock() {
                    if let (false, Some(card), Some(thread)) = (skip, id, self.real_thread()) {
                        if let Err(e) = s.card_answer(thread, card, &text, "me") {
                            crate::pages::home::backend::fail(e.to_string(), cx);
                        }
                    }
                    if crate::pages::settings::setup::answered(&s, &q.other, &text)
                        && q.other.as_ref() == crate::pages::settings::setup::RETRY
                    {
                        crate::pages::settings::setup::retry(&s);
                    }
                }
            }
            self.answers.remove(&ix);
            return self.real_send(text, vec![], cx);
        }
        self.push(Item::bubble(&text), cx);
        self.start_turn(mark, text, cx);
    }

    /// Retry a failed turn (462): the click nests its attempt under the error - a running child row
    /// - and the error stays as the turn's record. A reply after it collapses the node.
    pub fn retry(&mut self, ix: usize, cx: &mut Context<Self>) {
        let m = match self.model.items.get_mut(ix) {
            Some(Item::Message {
                error: Some(e),
                who,
                ..
            }) => {
                e.attempts.push(Step {
                    glyph: "refresh",
                    text: format!("Retry {}", e.attempts.len() + 1).into(),
                    meta: None,
                    running: true,
                    failed: false,
                    opens: None,
                    call: None,
                });
                self.list.splice(ix..ix + 1, 1);
                match who {
                    Who::Pilot(m) => *m,
                    _ => Mark::Lead,
                }
            }
            _ => return,
        };
        if self.model.real.is_some() {
            return self.real_retry(cx);
        }
        self.start_turn(m, "retry".into(), cx);
    }

    pub fn resolve_rate_limit(&mut self, ix: usize, switch: bool, cx: &mut Context<Self>) {
        if self.model.real.is_some() {
            // The thread resumes by itself when the limit resets; Switch continues now on the agent the notice named.
            // Either answer ends the stored resume too (114): the person answered, nothing fires later.
            let to = match self.model.items.get_mut(ix) {
                Some(Item::Message { rate_limit, .. }) => {
                    rate_limit.take().map(|r| r.switch_to.to_string())
                }
                _ => None,
            };
            self.list.splice(ix..ix + 1, 1);
            if let (Some(api), Some(id)) = (Self::api(cx), self.real_thread()) {
                let _ = api.turn_resume_at(id, None);
            }
            if let (true, Some(to), Some(id)) =
                (switch, to.filter(|t| !t.is_empty()), self.real_thread())
            {
                if let Some(r) = self.model.real.as_mut() {
                    r.agent = to;
                    r.model = None;
                }
                nova_data::Api::thread_switch_now(id);
            }
            cx.notify();
            return;
        }
        if let Some(Item::Message {
            rate_limit, who, ..
        }) = self.model.items.get_mut(ix)
        {
            let target = rate_limit.as_ref().map(|r| r.switch_to.clone());
            *rate_limit = None;
            let m = match who {
                Who::Pilot(m) => *m,
                _ => Mark::Lead,
            };
            self.list.splice(ix..ix + 1, 1);
            if switch {
                if let Some(model) = target {
                    self.model.model = model.clone();
                    self.composer.update(cx, |c, _| c.config.model = model);
                }
                self.start_turn(m, "switch".into(), cx);
            }
            cx.notify();
        }
    }

    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = true;
        let f = self.search.read(cx).focus_handle_ref().clone();
        window.focus(&f, cx);
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn item_ui(&self, ix: usize) -> ItemUi {
        self.item_ui_with(ix, self.docked_question(), items::one_voice(&self.model.items))
    }

    pub(crate) fn item_ui_with(&self, ix: usize, docked: Option<usize>, solo: bool) -> ItemUi {
        let dm = self.model.kind.direct();
        // Posts draw flat (channel-style) in every thread but a one-on-one DM: a group takes the message row too.
        let posts = self.model.kind != Kind::Dm;
        let prev = (0..ix).rev().find(|&p| !self.hidden_with(p, docked));
        // A DM's sub-thread hangs on its Pilot's tree as a channel's does; a DM's peers stay bubbles.
        // In a room each Pilot posts its own report: one hangs under another only where its turn handed work on (rows
        // kept from before Pilots worked in their own chats).
        let room = self.room();
        let peer = |k: usize| !room || !matches!(self.model.items[k], data::Item::Message { .. } | data::Item::Thinking { .. }) || items::handed(&self.model.items, k);
        let hangs = |k: usize| (!dm || matches!(self.model.items[k], data::Item::Session { .. })) && items::nested(&self.model.items, k) && peer(k);
        let is_nested = hangs(ix);
        let prev_nested = ix > 0 && hangs(ix - 1);
        let gap = match (
            ix,
            prev.and_then(|p| self.model.items.get(p)),
            &self.model.items[ix],
        ) {
            (0, ..) => FIRST_GAP,
            // The first run is Nova's lines and her step cards, each card closing on the person's answer: her lines
            // in a row sit a bubble gap apart, and she speaks again a turn under an answer (any more read as
            // unnecessary spacing).
            (_, Some(Item::PilotLine { .. }), Item::PilotLine { .. } | Item::Card { .. }) if self.setup => items::BUBBLE_GAP,
            (_, Some(Item::Card { .. }), Item::PilotLine { .. } | Item::Card { .. }) if self.setup => items::TURN_GAP,
            // BRAND.md 6 and 9: a direct thread's run is one working line above the answer it led to, 12 over it;
            // it opens a turn 24 under the person's bubble, or sits a run's 8 under the Pilot's own bubble.
            (_, Some(Item::PilotLine { .. }), Item::Activity { .. }) if dm => items::BUBBLE_GAP,
            (_, _, Item::Activity { .. }) if dm => items::TURN_GAP,
            (_, Some(Item::Activity { .. }), Item::PilotLine { .. }) if dm => items::WORK_TO_ANSWER,
            (_, Some(Item::Activity { .. }), _) if dm => items::TURN_GAP,
            // A thread drawn as turns (BRAND.md 6): 24 between turns, the bubble and the answer under it alike.
            (_, Some(Item::Message { .. }), Item::Message { .. }) if self.turns => items::TURN_GAP,
            // A post that continues its speaker's run sits close under it.
            (_, Some(prev), next) if posts && items::continues(prev, next) => 4.0,
            (_, Some(Item::Message { .. }), Item::Message { .. }) if !posts => 8.0,
            // A run of bubbles from one side sits close together.
            (
                _,
                Some(Item::PilotLine { question: None, .. }),
                Item::PilotLine { question: None, .. },
            ) if dm => items::BUBBLE_GAP,
            (_, Some(Item::Bubble { .. }), Item::Bubble { .. }) if dm => items::BUBBLE_GAP,
            // A peer's work sits close under the reporting Pilot's message.
            _ if is_nested => {
                if prev_nested {
                    14.0
                } else {
                    items::HANDOFF_GAP
                }
            }
            // The handoff block ends HANDOFF_GAP above the post after it (council 104r).
            _ if prev_nested => items::HANDOFF_GAP,
            _ => items::gap(
                &self.model.items[prev.unwrap_or(ix - 1)],
                &self.model.items[ix],
            ),
        };
        let page =
            items::questions(&self.model.items, ix).filter(|r| self.shown_question(r) == Some(ix));
        let gap = page
            .as_ref()
            .filter(|r| r.start != ix)
            .map_or(gap, |r| self.item_ui_with(r.start, docked, solo).gap);
        // A plain answer keeps its hover buttons' row at its foot (`items::message`): that row stands in for the air
        // under it, so the rows' spacing is what it was.
        let gap = match prev.and_then(|p| self.model.items.get(p)) {
            Some(Item::Message { who: super::data::Who::Pilot(_), .. }) if (self.coding || self.turns) && !is_nested => (gap - super::reactions::ACTION_STRIP).max(0.0),
            _ => gap,
        };
        ItemUi {
            anchors: self.anchors.clone(),
            pager: None,
            said: self.form_said.get(&ix).cloned().unwrap_or_default(),
            box_empty: self.box_empty,
            ix,
            gap,
            option_hover: self.forced.option_hover,
            answer: self.answers.get(&ix).copied(),
            open: self.opened.contains(&ix),
            report_open: self.reports_open.contains(&ix),
            page: page.map(|r| (ix - r.start + 1, r.len())),
            error_hover: self.forced.error_hover,
            recovered: items::recovered(&self.model.items, ix),
            dm: self.model.kind.direct(),
            // A group chat names each sender over their first bubble of a run (394): a DM has one other face, a
            // group has many.
            group: self.model.kind == Kind::Group,
            watch: self.model.key.starts_with("watch:"),
            coding: self.coding,
            turns: self.turns,
            solo,
            nested: is_nested,
            under_post: matches!((prev.map(|p| &self.model.items[p]), &self.model.items[ix]), (Some(Item::Message { who: Who::Pilot(a), .. }), Item::PilotLine { mark: b, .. } | Item::Thinking { mark: b, .. }) if a == b),
            pilot_chat: self.pilot_dm(),
            room: self.room(),
            host: self.model.pilot.as_ref().filter(|_| self.model.kind == Kind::Dm).map(|p| p.0),
            own_run: match &self.model.items[ix] {
                Item::Message { who: Who::Pilot(_), id: Some(k), .. } if self.room() => self.own_runs.get(k).copied().flatten(),
                _ => None,
            },
            coding_rows: match &self.model.items[ix] {
                Item::Message { who: Who::Pilot(_), id: Some(k), .. } if self.room() => self.coding_rows.get(k).cloned().unwrap_or_default(),
                _ => vec![],
            },
            tail: match (&self.model.items[ix], self.model.items.get(ix + 1)) {
                (
                    Item::PilotLine { mark: a, .. },
                    Some(Item::PilotLine {
                        mark: b,
                        question: None,
                        citations,
                        ..
                    }),
                ) => a != b || !citations.is_empty(),
                (a, b) => b.is_none_or(|b| !items::same_speaker(a, b)),
            },
            head: prev
                .is_none_or(|p| !items::same_speaker(&self.model.items[p], &self.model.items[ix])),
            outputs: if dm {
                vec![]
            } else {
                items::outputs(&self.model.items, ix)
            },
            reported: !dm && items::reported(&self.model.items, ix),
            react_hover: self.forced.react_hover == Some(ix),
            // A DM with one Pilot takes no reactions (686): it answers every line, so there is nobody
            // to signal to; a group, a channel and a DM with a person keep them.
            reacts: self.model.kind != Kind::Dm || self.model.pilot.is_none(),
            setup: self.setup,
            status_tip: self.forced.status_tip.filter(|t| t.0 == ix).map(|t| t.1),
            picker: (self.reacting == Some(ix) || self.closing.is_some_and(|c| c.reacting == Some(ix))).then(|| self.recent_reactions.clone()),
            picker_out: self.closing.filter(|c| c.reacting == Some(ix) && self.reacting != Some(ix)).map(|c| c.pose.alpha()),
            thread_open: is_nested && !prev_nested,
            continued: posts
                && prev
                    .is_some_and(|p| items::continues(&self.model.items[p], &self.model.items[ix])),
            handed: if dm {
                None
            } else {
                items::handed_product(&self.model.items, ix)
            },
            trace: if dm {
                None
            } else {
                items::chain(&self.model.items, ix)
                    .filter(|r| r.start == ix)
                    .map(|r| {
                        (
                            items::trace(&self.model.items[r.clone()]),
                            self.chain_open(&r),
                        )
                    })
            },
            running: self.run_going(ix),
            held: self.run_held.get(&ix).copied(),
            live: self
                .thinking_ix()
                .filter(|&k| k > ix && items::track_of(&self.model.items, k) == Some(ix))
                .and_then(|k| match &self.model.items[k] {
                    Item::Thinking { mark, state, .. } => Some((*mark, *state)),
                    _ => None,
                }),
        }
    }

    /// The chat box's inset above the window's floor: one line on every chat surface (one inset, consistent
    /// across the whole app), the strip's own stack, so a strip hangs inside it and a box with none
    /// stands where a coding thread's does. The first run's focus card keeps the plain inset.
    pub(crate) fn foot(&self, _cx: &App) -> f32 {
        if let Some(f) = super::obs::foot(self) {
            return f;
        }
        if self.setup {
            CHAT_FOOT
        } else {
            COMPOSER_FOOT
        }
    }

    /// The bottom stack's distance over the window's foot: its rest, or on the way there from New.
    fn glide_bottom(&self, window: &mut Window, cx: &App) -> f32 {
        let rest = self.foot(cx);
        match self.glide.as_ref() {
            Some(g) => {
                if g.travel.active() {
                    window.request_animation_frame();
                }
                rest + (g.from - rest) * (1.0 - g.travel.progress())
            }
            None => rest,
        }
    }

    /// How far through POP_OUT the glide is (1: done, or no glide): the question and locked chevrons fade on it.
    pub(crate) fn glide_out(&self) -> f32 {
        self.glide.as_ref().map_or(1.0, |g| g.out.progress())
    }

    /// New's first send made this view the thread: the box and strip glide from where they stood to the foot as one
    /// piece on DEEPER, the question fades on POP_OUT. Reduced motion: it all lands at once.
    pub(crate) fn begin_glide(&mut self, reduce: bool) {
        if reduce {
            return;
        }
        let a = self.anchors.borrow();
        let (Some(root), Some(boxed)) = (a.get(&(255, 0)).copied(), a.get(&(254, 0)).copied()) else { return };
        let from = f32::from(root.bottom()) - f32::from(boxed.bottom());
        let question = a.get(&(253, 0)).copied().map(|b| (gpui::Bounds { origin: b.origin - root.origin, size: b.size }, SharedString::from(self.new_kind.question())));
        drop(a);
        self.glide = Some(NewGlide { travel: nova_kit::motion::Transition::start(nova_kit::motion::ease::DEEPER), out: nova_kit::motion::Transition::start(nova_kit::motion::ease::POP_OUT), from, question });
    }

    /// The model the box's tail names, once the box has a model.
    pub(crate) fn strip_model(&self, cx: &mut App) -> Option<super::strip::ModelFacts> {
        let (mut name, runner, effort) = {
            let c = self.composer.read(cx);
            (c.config.model.to_string(), c.runner.clone(), c.effort)
        };
        // A sub-thread a Pilot opened has no pick in its box; it shows the model its turns
        // run on, the thread's own, else its agent's default.
        if name.is_empty() && (self.coding || self.retired_guide) {
            name = self.model.real.as_ref().and_then(Self::run_model).unwrap_or_default();
        }
        if name.is_empty() {
            return None;
        }
        let agent = runner.map(|r| r.to_string()).or_else(|| self.model.real.as_ref().map(|r| r.agent.clone()).filter(|a| !a.is_empty()));
        let key = (name, agent, effort);
        let mut cache = self.model_facts.borrow_mut();
        if cache.as_ref().is_none_or(|(k, _)| *k != key) {
            let facts = super::strip::ModelFacts::of(&key.0, key.1.as_deref(), key.2);
            *cache = Some((key, facts));
        }
        cache.as_ref().map(|(_, f)| f.clone())
    }

    /// The windows of the plan this thread runs on, for Details' Usage: the account its next turn runs on
    /// (`Live::account_for`, its pin, else the default) as `Api::account_limits` read it; the scenes' sample plan off the
    /// person's data. A surface that runs no model of its own (a channel, a group chat, a person's DM) has none.
    pub(crate) fn plan_windows(&self, cx: &App) -> Vec<crate::pages::home::limits::LimitWindow> {
        if (self.model.kind == super::data::Kind::Channel && !self.coding) || self.model.kind == super::data::Kind::Group || (self.model.kind == super::data::Kind::Dm && self.model.pilot.is_none()) {
            return Vec::new();
        }
        let (Some(api), Some(r)) = (nova_data::api(cx), self.model.real.as_ref()) else {
            // A scene's thread is not stored: it draws the sample plan.
            let now = nova_data::now_ms();
            return crate::pages::home::limits::sample(now).into_iter().find(|a| a.provider == "claude").map(|a| a.windows).unwrap_or_default();
        };
        let Some(live) = api.live.get() else { return Vec::new() };
        let account = live.account_for(r.thread_id.unwrap_or(0), &r.agent).account_id;
        super::details::plan_windows(&api.account_limits().unwrap_or_default(), &account, Self::run_model(r).as_deref())
    }

    /// The name of the model a stored thread's turns run on: its own pick, else its agent's default.
    fn run_model(r: &super::data::RealRef) -> Option<String> {
        let list = nova_data::Api::list_models();
        let p = list.provider(&r.agent)?;
        let m = r.model.as_deref().and_then(|id| p.model(id)).or_else(|| p.models.first())?;
        Some(m.label.clone().unwrap_or(m.name.clone()))
    }

    /// How full the context is against the room before the thread's CLI compacts by itself ([`super::obs::Fill`]).
    /// A scene's thread reads Claude Code's default; a thread on a linked computer its CLI's default, since that
    /// computer's settings are not read from here.
    pub(crate) fn fill(&self, cx: &App) -> Option<super::obs::Fill> {
        let c = self.context.or_else(|| self.known_window())?;
        let default = |agent: &str| seq_providers::compact_at(agent, c.window, &|_| None);
        let compact_at = match self.model.real.as_ref() {
            None => default("claude"),
            Some(r) => match r.thread_id.filter(|_| self.place_name(cx).is_none()) {
                Some(id) => super::obs::compact_at(id, &r.agent, c.window, cx),
                None => default(&r.agent),
            },
        };
        Some(super::obs::Fill { used: c.used, window: c.window, compact_at })
    }

    /// Before a run said how full the context is: the window of the model the thread runs on, nothing used. A room and a
    /// person's DM have no one model, so no window. Read once per agent and model and again when an agent reports its
    /// models, never per frame.
    fn known_window(&self) -> Option<super::strip::ContextUse> {
        if self.room() || (self.model.kind == Kind::Dm && self.model.pilot.is_none()) {
            return None;
        }
        let r = self.model.real.as_ref().filter(|r| !r.agent.is_empty())?;
        let pick = (r.agent.clone(), r.model.clone(), seq_providers::models::saves());
        let mut kept = self.window_read.borrow_mut();
        if kept.as_ref().is_none_or(|(at, _)| *at != pick) {
            let list = crate::pages::foundations::model_menu::list_models();
            let window = list.provider(&r.agent).and_then(|p| r.model.as_deref().and_then(|id| p.model(id)).or_else(|| p.models.first())).map(|m| m.context).filter(|w| *w > 0);
            *kept = Some((pick, window));
        }
        kept.as_ref().and_then(|(_, w)| *w).map(|window| super::strip::ContextUse { used: 0, window })
    }

    /// The linked computer this thread runs on, by name; `None` is this one.
    pub(crate) fn place_name(&self, _cx: &App) -> Option<SharedString> {
        self.run_on.as_ref().map(|r| r.1.clone())
    }

    /// Whether this is a Pilot's DM.
    pub(crate) fn pilot_dm(&self) -> bool {
        self.model.kind == Kind::Dm && self.model.pilot.is_some()
    }

    /// A channel or a group chat (core `groupchat::is_room`), not a chat or a coding thread: its Pilots work in their
    /// own chats and post their reports here.
    pub(crate) fn room(&self) -> bool {
        self.model.kind == Kind::Group || (self.model.kind == Kind::Channel && !self.turns && !self.coding)
    }

    pub(crate) fn strip_folder(&self, cx: &App) -> Option<(SharedString, SharedString)> {
        if let Some(o) = self.origin.as_ref() {
            return o.folder.clone();
        }
        if let Some(path) = self.model.real.as_ref().and_then(|r| r.project.as_deref()).filter(|p| !p.is_empty()) {
            let name = std::path::Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path);
            return Some((name.into(), path.into()));
        }
        // A Pilot's thread showed no folder until its first turn named one. Until then it
        // shows the folder New starts in, the first project on this computer.
        if self.pilot_dm() && self.model.real.is_some() {
            if let Some(p) = self.default_project(cx) {
                return Some(p);
            }
        }
        let folder = match self.model.key.as_ref() {
            "site-launch" | "launch-film" => Some(crate::fixtures::SAMPLE_SITE_FOLDER),
            "factory-rules" | "release-notes" => Some(crate::fixtures::SAMPLE_APP_FOLDER),
            _ => None,
        }?;
        let name = std::path::Path::new(folder).file_name().and_then(|n| n.to_str()).unwrap_or(folder);
        Some((name.into(), folder.into()))
    }

    /// The most urgent live work under this thread and how much of it there is.
    /// The Pilot's own turn counts as working (it read "0 working" beside its stop button).
    fn live_now(&self) -> Option<(nova_shell::SessionStatus, usize)> {
        use nova_shell::SessionStatus::{Failed, NeedsYou, Working};
        let rows = self.session_rows();
        let urgent = super::sessions::urgent(&rows);
        if urgent.is_some_and(|(s, _)| matches!(s, NeedsYou | Failed)) {
            return urgent;
        }
        let working = rows.iter().filter(|r| r.status == Some(Working)).count() + usize::from(self.running());
        if working > 0 {
            return Some((Working, working));
        }
        urgent
    }

    /// What the line under the box says at its right end: "2 working", "1 needs you", "0 working".
    pub fn live_word(&self) -> SharedString {
        self.live_now().map(super::sessions::urgent_words).unwrap_or_else(|| "0 working".to_string()).into()
    }

    /// The first project on this computer, read once per view (the strip draws every frame).
    fn default_project(&self, cx: &App) -> Option<(SharedString, SharedString)> {
        self.default_project
            .get_or_init(|| {
                let api = nova_data::api(cx)?;
                let p = api.projects_list().ok()?.into_iter().next()?;
                Some((p.name.into(), p.path.into()))
            })
            .clone()
    }

    /// What the box holds before send: a coding thread's and New's model and effort as quiet words, a
    /// channel's running sub-threads; nothing on the first run, in a Pilot chat, a people DM or a group chat. A Pilot
    /// chat's model is the Pilot's, set in Details ("It doesn't make sense to change or
    /// configure the agent's model and effort in the chat box if you already have it set up for them by default").
    pub(crate) fn tail(&self, cx: &mut App) -> Tail {
        if self.setup || (self.pilot_dm() && !self.coding) {
            return Tail::None;
        }
        let new_code = self.model.kind == Kind::NewThread && self.new_kind != super::add::NewKind::Channel;
        if self.no_provider_added() {
            return Tail::Model { name: super::CONNECT_PROVIDER.into(), level: None };
        }
        if self.coding || new_code || self.retired_guide {
            return match self.strip_model(cx) {
                Some(f) => Tail::Model { name: f.name, level: f.level },
                None => Tail::None,
            };
        }
        if self.channel() {
            let working = self.session_rows().iter().filter(|r| r.status == Some(nova_shell::SessionStatus::Working)).count();
            return Tail::Working(working);
        }
        Tail::None
    }

    /// The box's tail, from this thread. The box says nothing about the thread's context.
    pub(crate) fn sync_tail(&self, cx: &mut Context<Self>) {
        let tail = self.tail(cx);
        let tall = self.two_layer();
        self.composer.update(cx, |c, cx| {
            c.set_tail(tail, cx);
            c.set_tall(tall, cx);
        });
    }

    /// The two-layer box at rest ("I said I want to migrate to the Reason Machines one where it's double lined... for every type of messaging format... except for pilots and DMs"): a coding thread
    /// and every channel and thread; a direct chat (a Pilot's DM, a person's, a group chat) keeps the one row.
    pub(crate) fn two_layer(&self) -> bool {
        self.coding || !self.model.kind.direct()
    }

    /// Height the bottom stack takes above the body's bottom edge (composer, tray at `tray_h`, gaps).
    fn bottom_inset_with(
        &self,
        tray_h: Option<f32>,
        docked: Option<usize>,
        approval_open: bool,
        cx: &mut App,
    ) -> f32 {
        // The notice and the decline hint over the composer take their rows too: the newest line ends above them.
        let strip = if super::strip_shown(&self.model, cx) {
            super::STRIP_H
        } else {
            0.0
        } + if self.failover_note.is_some() {
            super::STRIP_H
        } else {
            0.0
        } + if self.composer.read(cx).too_long().is_some() {
            super::STRIP_H
        } else {
            0.0
        } + if approval_open { HINT_H } else { 0.0 }
            + if self.switch_hint(cx).is_some() { HINT_H } else { 0.0 };
        let c = self.composer.read(cx);
        // The reply's quote over the composer takes its row too.
        let dock = docked
            .and_then(|i| match &self.model.items[i] {
                Item::PilotLine {
                    question: Some(q), ..
                } => Some(items::dock_height(q.options.len()) + Some(self.dock_over.get()).filter(|o| o.0 == i).map_or(0.0, |o| o.1)),
                _ => None,
            })
            .unwrap_or(0.0);
        let rest = strip
            + if self.replying.is_some() {
                super::reactions::REPLY_BAR_H
            } else {
                0.0
            };
        let base = self.foot(cx) + c.height(cx) + dock + rest.max(self.strips_drawn.get());
        match tray_h {
            // Over a docked card the tray is a card of the stack, its gap under it.
            Some(h) if dock > 0.0 => base + h + items::DOCK_GAP + Self::stack_gap(),
            Some(h) => base + h + Self::stack_gap(),
            None => base + Self::stack_gap(),
        }
    }

    /// The air between the thread's last row and the stack over the chat box, with a tray on it or not.
    /// Bubbles stay close to the chat box instead of floating high above it.
    pub(crate) fn stack_gap() -> f32 {
        // The last answer sat 10 over the box; the end of the talk takes the kit's gap.
        nova_kit::units::sp_12
    }

    /// While a question waits on the chat box, the box is its answer. A form's short-text field asks its question
    /// there (the field's label is the placeholder, no new words). The Ask tray's question offers the person's own
    /// words, sends the picked choice blank, and its send says Next while the form has more to ask. Answered or gone,
    /// the box says its own again.
    fn sync_box_ask(&mut self, docked: Option<usize>, cx: &mut Context<Self>) {
        let text = |v: &Self, i: usize| v.form_field(i).is_some_and(|f| f.1 == "text");
        let ask = docked.or_else(|| self.open_question().filter(|&i| text(self, i))).filter(|_| !self.setup);
        let Some((i, Item::PilotLine { question: Some(q), .. })) = ask.map(|i| (i, &self.model.items[i])) else {
            if std::mem::take(&mut self.box_asks) {
                self.set_box_ask(self.model.placeholder.clone(), false, None, cx);
            }
            return;
        };
        let kind = self.form_field(i).map(|f| f.1);
        let picked = match kind.as_deref() {
            Some("text") => false,
            Some("picks") => self.form_said.get(&i).is_some_and(|s| !s.is_empty()),
            _ => self.answers.contains_key(&i) || items::suggested(q).is_some(),
        };
        let want = match kind.as_deref() {
            Some("text") => q.title.clone(),
            // TODO: a several-picks field and a toggle take no own words, so the tray's sentence would be wrong
            // there; they keep the box's own placeholder until the copy is given.
            Some("picks" | "toggle") => self.model.placeholder.clone(),
            _ => OWN_ANSWER.into(),
        };
        let more = kind.is_some() && items::questions(&self.model.items, i).is_some_and(|r| i + 1 < r.end);
        let tip = (docked == Some(i)).then(|| SharedString::from(if more { "Next" } else { "Send" }));
        self.box_asks = true;
        self.set_box_ask(want, docked == Some(i) && picked, tip, cx);
    }

    fn set_box_ask(&mut self, placeholder: SharedString, blank_sends: bool, tip: Option<SharedString>, cx: &mut Context<Self>) {
        let area = self.composer.read(cx).area.clone();
        self.box_empty = area.read(cx).is_empty();
        let short = (placeholder.as_ref() == OWN_ANSWER).then(|| SharedString::from(OWN_ANSWER_SHORT));
        area.update(cx, |a, cx| a.set_placeholder_short(short, cx));
        if area.read(cx).placeholder() != &placeholder {
            area.update(cx, |a, cx| a.set_placeholder(placeholder, cx));
        }
        let c = self.composer.read(cx);
        if c.blank_sends != blank_sends || c.send_tip != tip {
            self.composer.update(cx, |c, cx| {
                c.blank_sends = blank_sends;
                c.send_tip = tip;
                cx.notify();
            });
        }
    }

    /// Height of everything of the thread's own that waits over the body's bottom edge, at rest (its top edge): an ask
    /// a page hangs over the thread ([`Self::ask_over`]) sits on it, so each takes its own space.
    pub(crate) fn stack_height(&self, cx: &mut App) -> f32 {
        let tray = self.shown_goal().map(|g| tray::visible_height(&g, false, self.bare_tray(&g), false));
        self.bottom_inset_with(tray, self.docked_question(), self.approval_open(), cx) - Self::stack_gap()
    }

    /// The goal the tray draws. The goal bar belongs in code chats only, never over a one-Pilot DM,
    /// nor over a channel, where a Pilot works in a sub-thread and answers in the channel.
    /// A group chat's message that waits shows there too, as the queue alone ([`Self::bare_tray`]).
    pub(crate) fn shown_goal(&self) -> Option<Goal> {
        let mut g = self.model.goal.clone().filter(|_| !self.channel())?;
        // SURFACES: a coding thread's queued messages are ghost bubbles at the thread's foot, as T3
        // Code draws them, not a "Queued" chip on the tray.
        if self.ghosts() {
            g.queue.clear();
        }
        (!self.bare_tray(&g) || !g.queue.is_empty()).then_some(g)
    }

    /// A queued message is a ghost bubble under the live work (T3 Code), never a "Queued" chip: in a coding thread, a
    /// chat, a Pilot's DM and a channel.
    pub(crate) fn ghosts(&self) -> bool {
        self.coding || self.turns || self.pilot_dm() || self.channel()
    }

    /// A channel (Slack): people's posts in rows, never a chat or coding thread's turns.
    pub(crate) fn channel(&self) -> bool {
        self.model.kind == Kind::Channel && !self.coding && !self.turns
    }

    /// Whether the tray is the queue with no goal bar over it: the thread has no goal, or it is a Pilot's own thread.
    pub(crate) fn bare_tray(&self, g: &Goal) -> bool {
        g.bare() || (self.model.kind == data::Kind::Dm && self.model.pilot.is_some())
    }

    /// The goal tray's visible height now, eased towards its open or closed height (a tray that appears rises from the
    /// composer), and whether it draws its open layout (it keeps it while closing, until it is down to its header).
    fn tray_motion(
        &mut self,
        first: bool,
        reduce: bool,
        window: &mut Window,
    ) -> Option<(f32, bool)> {
        let Some(g) = self.shown_goal() else {
            self.rows.tray = None;
            return None;
        };
        let bare = self.bare_tray(&g);
        let target = tray::visible_height(&g, self.tray_open, bare, self.queue_shown());
        let tw = self
            .rows
            .tray
            .get_or_insert_with(|| Tween::new(if first { target } else { 0.0 }));
        if tw.target() != target || (reduce && tw.active()) {
            tw.to(
                target,
                motion::dur(ease::DRAWER.dur, motion::resting() || reduce),
                ease::DRAWER.curve,
            );
        }
        if tw.active() {
            window.request_animation_frame();
        }
        self.tray_now()
    }

    fn tray_now(&self) -> Option<(f32, bool)> {
        let (g, tw) = (self.shown_goal()?, self.rows.tray?);
        let h = tw.value();
        Some((
            h,
            self.tray_open || h > tray::visible_height(&g, false, self.bare_tray(&g), self.queue_shown()) + 0.5,
        ))
    }
}

#[cfg(test)]
thread_local! {
    static RENDERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Each row the list built since the last take, by index, as often as it built it.
    static ROW_BUILDS: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The rows the list built since the last call, in build order.
#[cfg(test)]
pub(crate) fn take_row_builds() -> Vec<usize> {
    ROW_BUILDS.with(|b| std::mem::take(&mut *b.borrow_mut()))
}

/// The "Load earlier" pill over a long thread's drawn rows (1057): small, centred, on a hairline.
fn earlier_pill(view: Entity<ThreadView>, window: &mut gpui::Window, cx: &mut App) -> AnyElement {
    use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix};
    let t = cx.theme().clone();
    let hs = hover_state("load-earlier", window, cx);
    let h = hover_mix(&hs, window, cx);
    let pill = div()
        .id("load-earlier")
        .debug_selector(|| "load-earlier-pill".into())
        .h(u(24.))
        .px(u(12.))
        .flex()
        .items_center()
        .rounded(u(radius::PILL))
        .border_1()
        .border_color(t.hairline)
        .bg(mix(t.bg, t.text1, 0.04 * h))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, _, cx| view.update(cx, |v, cx| v.load_earlier(cx)))
        .child(nova_kit::label(
            super::real::OLDER,
            nova_kit::Role::META,
            t.text2,
        ));
    div()
        .w_full()
        .py(u(8.))
        .flex()
        .justify_center()
        .child(pill)
        .into_any_element()
}

/// The stored message a row draws, if any.
impl ThreadView {
    /// A room's reports read their runs ([`OwnRun`]) once each, as they come in.
    fn read_own_runs(&mut self, cx: &mut Context<Self>) {
        if !self.room() {
            return;
        }
        let new: Vec<i64> = self
            .model
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Message { who: Who::Pilot(_), id: Some(k), .. } if !self.own_runs.contains_key(k) => Some(*k),
                _ => None,
            })
            .collect();
        let Some(api) = nova_data::api(cx).filter(|_| !new.is_empty()) else {
            return;
        };
        let data = nova_data::data_dir(cx);
        let store = api.ui_store();
        let Ok(s) = store.lock() else {
            return;
        };
        for k in new {
            self.own_runs.insert(k, nova_data::sequence_core::groupchat::own_run(&s, k));
            let handed: Vec<_> = nova_data::sequence_core::groupchat::room_coding(&s, k)
                .into_iter()
                .filter_map(|id| nova_data::sequence_core::sessions::row(&s, data.as_deref(), id))
                .collect();
            if !handed.is_empty() {
                self.coding_rows.insert(k, handed);
            }
        }
    }

    /// Opened from a room report's "Worked for" line ([`Landing`]): the run's first row at the top, its rows read in
    /// from there when the newest page does not reach back to it, and the run unfolded: its chain and its steps open,
    /// since the line was pressed to see that work.
    fn land(&mut self, cx: &mut Context<Self>) {
        let Some(l) = cx.try_global::<Landing>().copied().filter(|l| Some(l.thread) == self.real_thread()) else {
            return;
        };
        cx.remove_global::<Landing>();
        let at = |items: &[Item]| items::run_start(items, l.from);
        if at(&self.model.items).is_none() {
            if let Some(api) = nova_data::api(cx) {
                let page = super::real::PAGE;
                if let Some((items, drawn)) = super::real::items_range(&api, l.thread, self.model.kind == Kind::Dm, self.base_mark(), None, Some(l.from), page) {
                    self.from = Some(l.from);
                    self.set_items(items);
                    if let Some(r) = self.model.real.as_mut() {
                        r.drawn = Some(drawn);
                    }
                }
            }
        }
        if let Some(ix) = at(&self.model.items) {
            self.open_run(ix);
            self.list.scroll_to(gpui::ListOffset { item_ix: ix, offset_in_item: px(0.) });
        }
    }

    /// The run that starts at `start` stands open: from its first row that is not the person's (nor the room line)
    /// to the person's next line, a folded chain opens and every folded step list shows its steps.
    fn open_run(&mut self, start: usize) {
        let person = |i: &Item| matches!(i, Item::Bubble { .. } | Item::Message { who: Who::Person { .. }, .. });
        let n = self.model.items.len();
        let first = (start..n).find(|&i| !person(&self.model.items[i]) && !matches!(self.model.items[i], Item::System(_))).unwrap_or(n);
        let end = (first..n).find(|&i| person(&self.model.items[i])).unwrap_or(n);
        for ix in first..end {
            if let Some(r) = items::chain(&self.model.items, ix).filter(|r| !self.chain_open(r)) {
                self.trace_open.insert(r.start);
                self.list.splice(r.clone(), r.len());
            }
            let open = self.item_ui_with(ix, None, false).steps_open();
            if let Some(Item::Activity { collapsed, .. } | Item::Message { work: Some(super::data::Work { collapsed, .. }), .. }) = self.model.items.get_mut(ix) {
                if *collapsed != open {
                    *collapsed = open;
                    self.list.splice(ix..ix + 1, 1);
                }
            }
        }
    }
}

/// The chat box's "+" in the overlay layer's own units: the window's size is in window px, which the app's zoom scales
/// (`u`), and the layer places menus in unzoomed px; at any zoom but 1 the staged "+" menu hung off its button.
pub(crate) fn plus_at(w: f32, h: f32, zoom: f32) -> nova_kit::overlays::Rect {
    crate::pages::foundations::composer::plus_rect(w / zoom, h / zoom)
}

fn row_id(item: &Item) -> Option<i64> {
    match item {
        Item::Message { id, .. } | Item::Bubble { id, .. } => *id,
        _ => None,
    }
}

impl Render for ThreadView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        RENDERS.with(|r| r.set(r.get() + 1));
        self.sync_tail(cx);
        self.read_own_runs(cx);
        self.land(cx);
        match self.closing {
            Some(c) if c.pose.gone() || motion::resting() => self.closing = None,
            Some(c) => c.pose.tick(window),
            None => {}
        }
        // Fable decision, Nov 23: New became this thread, so the header's title pill fades to the thread's on PAGE
        // (reduced motion: at once).
        if self.title_was_new && self.model.kind != Kind::NewThread {
            self.title_was_new = false;
            // The box takes the thread's own column, which it is centred on (a channel made
            // from New kept New's narrower box, "left centred instead of middle centred").
            let column = nova_kit::units::chat_column(self.coding);
            self.composer.update(cx, |c, cx| c.set_column(column, cx));
            if !cx.reduce_motion() {
                nova_shell::header::fade_title();
            }
        }
        // R10k: a group chat's New opens its people picker at the Add chip once the chip has been drawn.
        if self.open_people > 0 {
            match self.new_add_slot.rect(cx) {
                Some(at) => {
                    self.open_people = 0;
                    let me = cx.entity();
                    window.defer(cx, move |w, cx| super::open_add_at("new-add-menu", at, &me, nova_kit::overlays::Placement::new(nova_kit::overlays::Side::Bottom, nova_kit::overlays::Align::Start).gap(6.), w, cx));
                }
                None => {
                    self.open_people -= 1;
                    cx.notify();
                }
            }
        }
        self.stage.clear();
        let stage = self.stage.clone();
        let t = cx.theme().clone();
        let first = !self.autofocused;
        if !self.autofocused {
            // The composer takes the keyboard when a thread opens (not in frozen scene renders).
            self.autofocused = true;
            if !super::staged() || super::staged_focus() {
                // New > Chat channel asks its name first: the name field takes the keyboard.
                let f = match self.new_channel.as_ref().filter(|_| self.new_kind == super::add::NewKind::Channel) {
                    Some(field) => gpui::Focusable::focus_handle(field.read(cx), cx),
                    None => self.composer.read(cx).area.read(cx).focus_handle_ref().clone(),
                };
                window.focus(&f, cx);
            }
        }
        let view = cx.entity().downgrade();
        let esc = view.clone();
        let empty = self.model.items.is_empty();
        let tray_now = self.tray_motion(first, cx.reduce_motion(), window);
        let session_rows = self.session_rows();
        self.sync_sessions_with(&session_rows, cx);
        self.open_staged_run_on(window, cx);
        let docked = self.docked_question();
        self.sync_box_ask(docked, cx);
        let approval_open = self.approval_open();
        // Only a coding thread or one drawn as turns reads `solo` (a lean reply's name line).
        let solo = (self.coding || self.turns) && items::one_voice(&self.model.items);
        let first_run_live = crate::pages::foundations::first_run::active_on_thread(self.real_thread(), cx);
        // The run ended with this chat open: the guide is let go, and its chat is a real chat from here.
        if self.setup && !first_run_live && crate::pages::foundations::first_run::retired_on_thread(self.real_thread(), cx) {
            self.retired_guide = true;
            self.reread_start_model(cx);
        }
        self.setup = first_run_live;
        // Audit r2 #54: the rows end over the goal tray at rest; opened (and while it moves) it rises over them, so the
        // thread never moves.
        let tray_rest = self.shown_goal().map(|g| tray::visible_height(&g, false, self.bare_tray(&g), false));
        let inset = self.bottom_inset_with(tray_now.and(tray_rest), docked, approval_open, cx) + self.ask_over;
        // The list extends down to the top edge of the chat box / tray stack and pads its tail item by `stack_gap` so
        // resting bubbles sit close to the box while scrolled/streaming lines fade smoothly into it (no hard cut-off).
        let stack_top = (inset - Self::stack_gap()).max(0.0);
        let tail_gap = Self::stack_gap();
        let item_count = self.model.items.len();
        // The wheel's smooth scroll moves the list by this frame's share of the notches still to go.
        let (d, more) = self.rows.glide.step();
        if d != 0.0 {
            // From the list's real top (at the tail of a bottom-aligned list, `scroll_by` would start from its end).
            let top = -self.list.scroll_px_offset_for_scrollbar().y;
            self.list
                .set_offset_from_scrollbar(gpui::point(px(0.), -(top + px(d))));
        }
        if more {
            window.request_animation_frame();
        } else if std::mem::take(&mut self.rows.jumping) {
            // The jump landed: exactly on the tail, following it from here.
            self.list.scroll_to_end();
        }
        // "Load earlier": once the list has measured the kept row, it goes back to the y it had (1057).
        if let Some((k, y, left, bottom)) = self.keep_top.take() {
            let at = self
                .model
                .items
                .iter()
                .position(|i| row_id(i) == Some(k))
                .and_then(|g| self.list.bounds_for_item(g));
            match at {
                Some(b) => self.list.scroll_by(if bottom { b.bottom() } else { b.origin.y } - y),
                None if left > 0 => {
                    self.keep_top = Some((k, y, left - 1, bottom));
                    window.request_animation_frame();
                }
                None => {}
            }
        }
        // A reader who scrolled near the top by hand gets the page before, drawn over the rows they read (A2).
        let older = matches!(self.model.items.first(), Some(Item::System(s)) if s.as_ref() == super::real::OLDER);
        let near_top = self.list.logical_scroll_top().item_ix < EARLY_AT;
        let waited = self.earlier_wait && !self.running();
        if waited {
            self.earlier_wait = false;
        }
        let idle = !self.running();
        if let Some(row) = self.reveal_wait.take_if(|_| idle) {
            cx.defer_in(window, move |v, _, cx| {
                v.reveal_row(row, cx);
                cx.notify();
            });
        }
        if (self.moved.take() || waited) && older && near_top {
            cx.defer_in(window, |v, _, cx| v.load_earlier(cx));
        }
        // A widened view resting on its tail goes back to its newest page; leaving the tail, a turn or anything open
        // over the rows cancels the wait.
        if self.from.is_none() || !self.follows_tail() || !self.at_rest() || !self.nothing_open() {
            self.trim_wait = None;
        } else if self.trim_wait.is_none() {
            self.trim_wait = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(TRIM_AFTER).await;
                this.update(cx, |v, cx| v.trim_to_page(cx)).ok();
            }));
        }
        self.rows.entering.retain(|(_, tr, _)| tr.active());
        // Back on the tail (scrolled down, a send, the pill's own jump): its reason is gone.
        if self.new_below && self.follows_tail() {
            self.new_below = false;
            self.new_count = 0;
        }
        // A scene's reader up the thread, scrolled for real once the rows are laid out (102se).
        if self.forced.scroll_up > 0.0 {
            let max = f32::from(self.list.max_offset_for_scrollbar().y);
            self.scroll_tries += 1;
            if max > 0.0 {
                self.list.pause_following_tail();
                self.list.scroll_by(px(-self.forced.scroll_up.min(max)));
                self.forced.scroll_up = 0.0;
            } else if self.scroll_tries > 6 {
                // A thread that fits its window has no up to scroll to.
                self.forced.scroll_up = 0.0;
            }
            window.request_animation_frame();
        }
        // A pill's jump on its way down is already back on the tail: the box opens and the pills go as it starts.
        self.scrolled_up = !self.rows.jumping && (self.forced.scroll_end || {
            let off = f32::from(self.list.scroll_px_offset_for_scrollbar().y).abs();
            let max = f32::from(self.list.max_offset_for_scrollbar().y);
            max - off > SCROLL_END_SLACK && !self.follows_tail()
        });
        // Scrolling up minimizes the chat box to its one-line pill: going
        // up the thread folds the box to its pill and coming back to the end opens it; focus and typing open it too.
        if self.scrolled_up != self.box_up {
            let up = self.scrolled_up;
            self.box_up = up;
            self.composer.update(cx, |c, cx| c.set_folded(up, cx));
        }
        let list_el = list(self.list.clone(), move |ix, window, cx| {
            #[cfg(test)]
            ROW_BUILDS.with(|b| b.borrow_mut().push(ix));
            let Some(view) = view.upgrade() else {
                return div().into_any_element();
            };
            let card_at = view.read(cx).rows.card_at.clone();
            let (item, ui, arriving) = {
                let v = view.read(cx);
                match v.model.items.get(ix) {
                    Some(i) if !v.hidden_with(ix, docked) => (
                        i.clone(),
                        v.item_ui_with(ix, docked, solo),
                        v.rows
                            .entering
                            .iter()
                            .find(|e| e.0 == ix)
                            .map(|e| (e.1, e.2)),
                    ),
                    // The row the Ask tray stands in for still keeps the talk its gap over the stack.
                    _ => return div().when(ix + 1 == item_count, |d| d.h(u(tail_gap))).into_any_element(),
                }
            };
            let el = match &item {
                Item::System(s) if s.as_ref() == super::real::OLDER => {
                    earlier_pill(view, window, cx)
                }
                _ => stage.scope(
                    gpui::ElementId::NamedInteger("item".into(), ix as u64),
                    || items::render(&item, &ui, &view, window, cx),
                ),
            };
            let el = match arriving {
                Some((tr, rise)) => arrive(el, tr, rise, window, cx),
                None => el,
            };
            let el = match &item {
                Item::ModelPick(_) => {
                    let at = card_at;
                    div()
                        .relative()
                        .child(el)
                        .child(gpui::canvas(move |b, _, _| at.set(Some((ix, b))), |_, _, _, _| {}).absolute().left_0().top_0().size_full())
                        .into_any_element()
                }
                _ => el,
            };
            if tail_gap > 0.0 && ix + 1 == item_count {
                div().w_full().pb(u(tail_gap)).child(el).into_any_element()
            } else {
                el
            }
        })
        // Council 102w and 104r (Nov 6 2026): the list is as tall as its rows, up to the body, so a short thread reads
        // from the top under the header; a long one fills the body and keeps its bottom alignment (opens on the tail).
        .with_sizing_behavior(ListSizingBehavior::Infer)
        .w_full()
        .min_h(px(0.))
        .flex_shrink(1.);
        let bottom = {
            let tray_el: Option<AnyElement> =
                self.shown_goal()
                    .zip(tray_now)
                    .map(|(g, (h, open))| {
                        let bare = self.bare_tray(&g);
                        let el = self.stage.scope("tray", || {
                            tray::render(&g, open, bare, self, cx.entity(), window, cx)
                        });
                        if (h - tray::visible_height(&g, self.tray_open, bare, self.queue_shown())).abs() < 0.01 {
                            return el;
                        }
                        // Moving, the tray shows through a clip as tall as its height now; the clip's foot sits under the
                        // composer like the tray's own.
                        // Over a docked card the tray has no foot to tuck: the clip ends at its height, its gap under it.
                        let (foot, under) = if docked.is_some() { (0.0, items::DOCK_GAP) } else { (tray::OVERLAP, -tray::OVERLAP) };
                        div()
                            .flex_none()
                            .h(u(h + foot))
                            .mb(u(under))
                            .overflow_hidden()
                            .child(el)
                            .into_any_element()
                    })
                    .map(|el| {
                        // Over the Ask tray it stands in as far as the tray does.
                        if docked.is_some() {
                            div()
                                .w_full()
                                .px(u(items::TRAY_INSET))
                                .child(el)
                                .into_any_element()
                        } else {
                            el
                        }
                    });
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(u(self.glide_bottom(window, cx)))
                .flex()
                .justify_center()
                .px(u(if self.setup { SETUP_GUTTER } else if self.gutter_beside() { BESIDE_GUTTER } else { 16. }))
                .child(
                    div()
                        .debug_selector(|| "composer-column".into())
                        .relative()
                        .child(items::probe(&self.anchors, items::DOCK))
                        .w_full()
                        .max_w(u(nova_kit::units::chat_column(self.coding)))
                        .flex()
                        .flex_col()
                        .children(tray_el)
                        .child({
                            let drawn = self.strips_drawn.clone();
                            div()
                                .relative()
                                .flex()
                                .flex_col()
                                .child(
                                    canvas(
                                        move |bounds, window, _| {
                                            let h = f32::from(bounds.size.height) / nova_kit::units::zoom();
                                            if (h - drawn.get()).abs() > 0.5 {
                                                drawn.set(h);
                                                window.request_animation_frame();
                                            }
                                        },
                                        |_, _, _, _| {},
                                    )
                                    .absolute()
                                    .size_full(),
                                )
                                .children(
                                    self.replying
                                        .as_ref()
                                        .map(|q| super::reactions::reply_bar(q, cx.entity(), window, cx)),
                                )
                                .children(super::connect_strip(&self.model, cx))
                                .children(
                                    self.failover_note
                                        .clone()
                                        .map(|n| super::failover_strip(n, cx.entity(), cx)),
                                )
                                .children(
                                    items::waiting_limit(&self.model.items)
                                        .map(|(ix, r)| items::rate_limit_shelf(ix, r, &cx.entity(), cx)),
                                )
                                .children(
                                    self.composer
                                        .read(cx)
                                        .too_long()
                                        .map(|n| super::too_long_strip(n, cx)),
                                )
                                .children(self.switch_hint(cx).map(|h| {
                                    div()
                                        .debug_selector(|| "switch-hint".into())
                                        .h(u(HINT_H))
                                        .px(u(HINT_INSET))
                                        .flex()
                                        .items_center()
                                        .child(nova_kit::label(h, nova_kit::Role::SECONDARY, t.text3))
                                }))
                                .children(approval_open.then(|| {
                                    div()
                                        .debug_selector(|| "decline-hint".into())
                                        .h(u(HINT_H))
                                        .px(u(HINT_INSET))
                                        .flex()
                                        .items_center()
                                        .child(nova_kit::label(
                                            DECLINE_HINT,
                                            nova_kit::Role::SECONDARY,
                                            t.text3,
                                        ))
                                }))
                        })
                        // The Ask tray is flush on the chat box: its foot tucks under the box's top line, so the two
                        // hairlines are one.
                        .children(docked.and_then(|i| match &self.model.items[i] {
                            Item::PilotLine { question: Some(q), .. } => {
                                let ui = ItemUi { pager: Some(self.pager.clone()), ..self.item_ui_with(i, docked, solo) };
                                let (over, rise) = (self.dock_over.clone(), items::dock_height(q.options.len()));
                                let measure = canvas(
                                    move |bounds, window, _| {
                                        let more = Some(f32::from(bounds.size.height - nova_kit::units::hair(1.)) / nova_kit::units::zoom() - rise).filter(|m| *m > 0.5).unwrap_or(0.0);
                                        let was = Some(over.get()).filter(|o| o.0 == i).map_or(0.0, |o| o.1);
                                        if (more - was).abs() > 0.5 {
                                            over.set((i, more));
                                            window.request_animation_frame();
                                        }
                                    },
                                    |_, _, _, _| (),
                                )
                                .absolute()
                                .size_full();
                                Some(
                                    div()
                                        .debug_selector(|| "question-dock".into())
                                        .relative()
                                        .mx(u(items::TRAY_INSET))
                                        .mb(-nova_kit::units::hair(1.))
                                        .child(items::ask_tray(q, &ui, &cx.entity(), window, cx))
                                        .child(measure),
                                )
                            }
                            _ => None,
                        }))
                        // 836: an imported session is read-only (the store refuses a message), so one quiet line stands
                        // where its composer would.
                        .child(match self.model.real.as_ref().filter(|r| r.imported) {
                            Some(r) => div()
                                .debug_selector(|| "imported-read-only".into())
                                .h(u(40.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(nova_kit::label(
                                    imported_words(&r.agent),
                                    nova_kit::Role::SECONDARY,
                                    t.text3,
                                ))
                                .into_any_element(),
                            None => self.composer.clone().into_any_element(),
                        })
                        // b10b, b10c, b10e: the scene presses the model chip once the box is drawn, as a press does.
                        .children((self.coding || self.model.kind == Kind::NewThread).then(super::take_picker_open).flatten().map(|flyout| {
                            let comp = self.composer.clone();
                            gpui::canvas(
                                move |_, window, cx| {
                                    window.defer(cx, move |w, cx| {
                                        if flyout {
                                            crate::pages::foundations::model_menu::stage_effort_flyout();
                                        }
                                        nova_kit::controls::composer::Composer::open_model(&comp, w, cx);
                                    })
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .size_0()
                        })),
                )
        };
        let mut root = div()
            .id(gpui::ElementId::Name(
                format!("thread-{}", self.model.key).into(),
            ))
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                if ev.button == gpui::MouseButton::Left {
                    this.focus_before_click = window.focused(cx);
                }
            }))
            .on_mouse_up(gpui::MouseButton::Left, cx.listener(|this, _, window, cx| {
                let before = this.focus_before_click.take();
                if nova_kit::overlays::open_id(cx).is_some()
                    || nova_kit::selectable::dragging(cx)
                    || nova_kit::selectable::selected_text(cx).is_some()
                {
                    return;
                }
                if this.search_open || this.editing.is_some() || this.model.real.as_ref().is_some_and(|r| r.imported) {
                    return;
                }
                let now = window.focused(cx);
                // If an interactive child (Details rename field, another input, composer) just took focus, keep it.
                if now != before && now.is_some() && now.as_ref() != Some(&this.focus) {
                    return;
                }
                // If focus is already on a descendant control inside this chat view (e.g. Details rename field), keep it.
                if this.focus.contains_focused(window, cx) && now.as_ref() != Some(&this.focus) {
                    return;
                }
                // A plain click on non-interactive chat space returns focus to this surface's composer.
                let comp = this.composer.clone();
                let f = comp.read(cx).text_focus(cx);
                window.focus(&f, cx);
                comp.update(cx, |_, cx| cx.notify());
                cx.stop_propagation();
            }))
            .on_action(cx.listener(Self::edit_last))
            // Escape closes an open hover preview (or cancels a held model card); Enter starts a held model card.
            // Capture phase: the composer (or a menu it opened) swallows a bubble-phase Escape or Enter.
            .capture_key_down({
                move |ev: &gpui::KeyDownEvent, _, cx| {
                    let Some(v) = esc.upgrade() else { return };
                    if ev.keystroke.key == "escape" {
                        let dismissed_hover = {
                            let r = v.read(cx);
                            r.hover_at.is_some() || r.hover_pop || r.peek_at.is_some()
                        };
                        if dismissed_hover {
                            v.update(cx, |v, cx| {
                                v.hover_at = None;
                                v.hover_pop = false;
                                v.peek_at = None;
                                v.last_at = None;
                                cx.notify();
                            });
                            cx.stop_propagation();
                            return;
                        }
                        if nova_kit::overlays::open_id(cx).is_none()
                            && v.read(cx).editing.is_none()
                            && !v.read(cx).search_open
                            && v.read(cx).held.is_some()
                        {
                            if let Some(ix) = v
                                .read(cx)
                                .model
                                .items
                                .iter()
                                .position(|i| matches!(i, Item::ModelPick(_)))
                            {
                                v.update(cx, |v, cx| v.cancel_card(ix, cx));
                                cx.stop_propagation();
                            }
                        }
                        return;
                    }
                    // The Ask tray's number keys pick a row while the chat box holds no words (an own answer that starts
                    // with a digit is typed after its first letter, or pasted).
                    if ev.keystroke.key.len() == 1
                        && !ev.keystroke.modifiers.modified()
                        && !ev.keystroke.modifiers.shift
                        && nova_kit::overlays::open_id(cx).is_none()
                        && v.read(cx).editing.is_none()
                        && !v.read(cx).search_open
                        && v.read(cx).composer.read(cx).text(cx).is_empty()
                        && v.update(cx, |v, cx| v.pick_by_key(&ev.keystroke.key, cx))
                    {
                        cx.stop_propagation();
                        return;
                    }
                    if ev.keystroke.key == "enter"
                        && !ev.keystroke.modifiers.modified()
                        && nova_kit::overlays::open_id(cx).is_none()
                        && v.read(cx).editing.is_none()
                        && !v.read(cx).search_open
                        && v.read(cx).held.is_some()
                        && v.read(cx).composer.read(cx).text(cx).trim().is_empty()
                    {
                        if let Some(ix) = v
                            .read(cx)
                            .model
                            .items
                            .iter()
                            .position(|i| matches!(i, Item::ModelPick(c) if !c.models.is_empty()))
                        {
                            v.update(cx, |v, cx| v.start_card(ix, cx));
                            cx.stop_propagation();
                        }
                    }
                }
            })
            .relative()
            .size_full()
            .bg(t.bg)
            .child(items::probe(&self.anchors, (255, 0)));
        if empty && self.model.kind == Kind::NewThread {
            // A new thread: who is in it, and the composer, mid-page.
            let body = self.stage.scope("empty", || {
                super::new_thread_body(self, cx.entity(), window, cx)
            });
            return root.child(body).into_any_element();
        }
        if empty {
            let owner = Some(cx.entity_id());
            let el = self.stage.scope("empty", || {
                super::empty_state(
                    &self.model,
                    Some(self.composer.clone()),
                    owner,
                    inset,
                    window,
                    cx,
                )
            });
            root = root.child(match self.rows.empty_reveal(cx.reduce_motion()) {
                Some(tr) => arrive_filled(el, tr, RISE, window, cx),
                None => el,
            });
        } else {
            root = root.child(
                // Every chat starts at the top and grows down, as a Discord thread does, not bottom up (was a bottom
                // anchoring). Once the talk overflows, the list's Bottom alignment
                // follows the newest post at the foot.
                div()
                    .debug_selector(|| "thread-rows".into())
                    .absolute()
                    .left_0()
                    .right_0()
                    .top_0()
                    .bottom(u(stack_top))
                    .flex()
                    .flex_col()
                    // The rows carry a thread's gutter themselves; the first run adds the rest of its own.
                    .when(self.setup, |d| d.px(u(SETUP_GUTTER - nova_kit::units::sp_8)))
                    .when(self.gutter_beside() && !self.setup, |d| d.px(u(BESIDE_GUTTER - nova_kit::units::sp_8)))
                    // A press in the messages makes this thread the one a quote of the selection goes to.
                    .capture_any_mouse_down({
                        let me = cx.entity().downgrade();
                        move |_, _, cx| {
                            let me = me.clone();
                            nova_kit::selectable::own(quote_owner(me), cx);
                        }
                    })
                    .child(self.switch_area.probe())
                    .child(self.wheel(cx))
                    .children(self.end_probe(cx))
                    .child(list_el)
                    // A coding thread's queued messages: ghosts under the live work (T3 Code).
                    .children(super::ghost::ghosts(self, cx.entity(), window, cx)),
            );
            // Lines scrolled up under the header leave through a soft fade on the page's fill, not a hard cut.
            let up = (-f32::from(self.list.scroll_px_offset_for_scrollbar().y)).max(0.0);
            if up > 0.0 {
                let edge = gpui::Hsla {
                    a: t.bg.a * (up / TOP_FADE).min(1.0),
                    ..t.bg
                };
                let clear = gpui::Hsla { a: 0.0, ..t.bg };
                root = root.child(
                    div()
                        .debug_selector(|| "chat-top-fade".into())
                        .absolute()
                        .left_0()
                        .right_0()
                        .top_0()
                        .h(u(TOP_FADE))
                        .bg(gpui::linear_gradient(
                            180.,
                            gpui::linear_color_stop(edge, 0.),
                            gpui::linear_color_stop(clear, 1.),
                        )),
                );
            }
            // Only a reader up the thread needs the soft bottom edge: at the tail the last bubble rests in the air
            // over the box, never under a veil.
            if self.scrolled_up {
                let clear = gpui::Hsla { a: 0.0, ..t.bg };
                // The pill floats on its own surface over the words (a solid band under it took the same room as a row
                // and cut the words off), which fade out across its band and the token's step, never cut.
                let band = if self.new_below { 0.0 } else { tail_gap + nova_kit::units::sp_4 + SCROLL_PILL_H };
                let h = band + BOTTOM_FADE;
                root = root.child(
                    div()
                        .debug_selector(|| "chat-bottom-fade".into())
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(u(stack_top))
                        .h(u(h))
                        .bg(gpui::linear_gradient(
                            0.,
                            gpui::linear_color_stop(t.bg, 0.),
                            gpui::linear_color_stop(clear, 1.),
                        )),
                );
            }
        }
        // T3 Code's timeline minimap in the left gutter: drawn from the thread's bounds as last laid out.
        let body = (!empty).then(|| self.anchors.borrow().get(&(255, 0)).copied()).flatten();
        if let Some(rail) = body.and_then(|b| self.minimap(b, inset, cx)) {
            root = root.child(rail);
        }
        // The first run answers through the real chat box, so its send button is the same one.
        root = root.child(bottom);
        // Run details sit under the chat box, where the person chose it in Settings.
        if super::obs::line_on(self) {
            let gutter = if self.setup { SETUP_GUTTER } else if self.gutter_beside() { BESIDE_GUTTER } else { 16. };
            let me = cx.entity();
            root = root.children(super::obs::line(self, &me, gutter, window, cx));
        }
        // New's question fades out where it stood as the thread takes the page (POP_OUT).
        if let Some((rect, words)) = self.glide.as_ref().and_then(|g| g.question.clone()).filter(|_| self.glide_out() < 1.0) {
            window.request_animation_frame();
            root = root.child(
                div()
                    .debug_selector(|| "glide-question".into())
                    .absolute()
                    .left(rect.origin.x)
                    .top(rect.origin.y)
                    .w(rect.size.width)
                    .opacity(1.0 - self.glide_out())
                    .child(nova_kit::label(words, nova_kit::Role::QUESTION, t.text1).text_center()),
            );
        }
        // The pills over the composer: the quiet Scroll to end for a reader up the thread, the "New messages" pill when
        // new content lands below them (spec 4.6). Each rises in as it fades in and drops back as it fades out
        // ([`present::PILL`]); one taking the other's place swaps at once, never both. A press glides the thread to its
        // newest line ([`Self::jump_to_end`]) as the pill goes.
        let reduce = cx.reduce_motion() || motion::resting();
        let jumping = self.rows.jumping;
        let want_end = self.scrolled_up && !self.new_below && !empty && !jumping;
        let want_new = self.new_below && !empty && !jumping;
        // Going, the pill keeps the words it showed: the count is already nothing once pressed or caught up.
        if want_new {
            self.rows.new_words = self.new_count;
        }
        let end_pose = pill_pose(&mut self.rows.end_pill, want_end, want_new, reduce, window);
        let new_pose = pill_pose(&mut self.rows.new_pill, want_new, want_end, reduce, window);
        let pill_at = |sel: &'static str, pose: present::Presence, pill: AnyElement| {
            div()
                .debug_selector(move || sel.into())
                .absolute()
                .left_0()
                .right_0()
                .bottom(u(inset + nova_kit::units::sp_4))
                .flex()
                .justify_center()
                .child(div().relative().top(u(pose.dy)).opacity(pose.alpha).child(pill))
        };
        if let Some(pose) = end_pose {
            let jump = cx.entity().downgrade();
            let pill = scroll_end_pill(
                move |_, _, cx| {
                    jump.update(cx, |v, cx| v.jump_to_end(cx)).ok();
                },
                window,
                cx,
            );
            root = root.child(pill_at("scroll-to-end", pose, pill.into_any_element()));
        }
        if let Some(pose) = new_pose {
            let jump = cx.entity().downgrade();
            let pill = new_messages_pill(
                self.rows.new_words,
                move |_, _, cx| {
                    jump.update(cx, |v, cx| v.jump_to_end(cx)).ok();
                },
                window,
                cx,
            );
            root = root.child(pill_at("new-messages", pose, pill.into_any_element()));
        }
        // Hover popovers draw once, above the list, at the bounds the item recorded when it painted.
        if let Some(el) = self.popovers(cx.entity(), cx) {
            root = root.child(el);
        }
        if self.forced.settings && !self.settings_staged {
            // A scene's status card (107): open on the overlay layer once, like the app does.
            self.settings_staged = true;
            self.settings_open = true;
            super::dm::open_overlay(cx.entity(), window, cx);
        }
        if let Some(ix) = self.switch_pop.take() {
            if let Some(Item::Switch(super::switch::Switch { handed: Some(super::switch::Handed { delivered: Some(b), .. }), .. })) = self.model.items.get(ix) {
                super::switch::open_handed(cx.entity(), ix, b, self.switch_anchor(ix), window, cx);
            }
        }
        if std::mem::take(&mut self.forced.plus_menu) {
            let size = window.viewport_size();
            let plus = plus_at(f32::from(size.width), f32::from(size.height), nova_kit::units::zoom());
            let menu = open_add_menu(
                self.composer.downgrade(),
                false,
                None,
                Some(plus),
                window,
                cx,
            );
            if let (Some(menu), true) = (&menu, self.channel()) {
                no_goal_row(menu, cx);
            }
            if let (Some(menu), Some(sub)) = (menu, self.forced.plus_sub) {
                menu.update(cx, |m, _| {
                    let at = m.entries.iter().position(|e| matches!(e, nova_kit::overlays::MenuEntry::Item(it) if it.id.as_ref() == sub));
                    m.highlighted = at;
                    m.sub_open = at;
                });
            }
        }
        if let Some(accepted) = self.forced.share_sheet.take() {
            let thread = self.real_thread().unwrap_or(0);
            window.defer(cx, move |window, cx| {
                let person = |key: &str, name: &str, online: bool| nova_data::peers::Person { key: key.into(), name: name.into(), online, status: String::new(), fingerprint: String::new() };
                let people = nova_data::peers::People {
                    friends: vec![person("aa00aa00aa00aa00", "Ana", true), person(&"ee00".repeat(16), "Priya Shah", true), person(&"5a00".repeat(16), "Sam Ortiz", false)],
                    teammates: vec![person(&"ff00".repeat(16), "Noor Haddad", false)],
                };
                drop(super::share::open_staged(thread, accepted, people, window, cx));
            });
        }
        if self.forced.quote_menu {
            // The selection layer draws the button after this view, so the press waits for a frame that has it.
            let me = cx.entity().downgrade();
            window.defer(cx, move |window, cx| {
                if nova_kit::selectable::press_quote(window, cx) {
                    me.update(cx, |v, _| v.forced.quote_menu = false).ok();
                } else {
                    window.refresh();
                }
            });
        }
        if std::mem::take(&mut self.forced.more_menu) {
            let w = f32::from(window.viewport_size().width);
            let (me, at) = (cx.entity(), gpui::point(gpui::px(w - 34.), gpui::px(26.)));
            window.defer(cx, move |window, cx| super::more::open(&me, at, window, cx));
        }
        if let Some(ghost) = self.leaving_card(window, cx) {
            root = root.child(ghost);
        }
        if self.search_open || self.forced.search.is_some() {
            root = root.child(gpui::deferred(super::search::scoped(
                self,
                cx.entity(),
                window,
                cx,
            )));
        }
        // Panes beside the conversation (panes-plan): Details, a reply thread and a Page stand open together, newest
        // on the right; the oldest gives way when the page has no room for all of them. Beside its own page (a DM, a
        // group chat, a channel) each pane's head sits in the top bar's row, beside the room's pill.
        use super::side::{Kept, Side};
        let sides = self.sides();
        if sides.is_empty() && self.side_moves.is_empty() {
            self.side_drawn = true;
            // A coding thread's run card floats at the chat's right (observability first).
            if super::obs::card_on(self) {
                let area = if self.beside { crate::pages::surfaces::chat_w(window, cx) } else { super::side::page_w(window) };
                return super::obs::wrap(self, &cx.entity(), root.into_any_element(), area, false, window, cx);
            }
            return root.into_any_element();
        }
        // Beside the code pane the chat has only its share of the page: Details covers it there rather than leave a sliver.
        let (drop, widths) = if self.beside {
            let wants: Vec<f32> = sides.iter().map(|s| super::side::stored(*s, cx)).collect();
            super::side::fit(&wants, crate::pages::surfaces::chat_w(window, cx))
        } else {
            super::side::widths(&sides, window, cx)
        };
        // The oldest give way while there is no room, never closed by a draw (a pane that closed on every click
        // could not be opened): they are back once there is room.
        let sides: Vec<Side> = sides[drop..].to_vec();
        let host = cx.entity();
        let lift = !self.beside;
        let total: f32 = widths.iter().sum();
        let open: Vec<(Side, f32, Kept)> = sides
            .iter()
            .zip(widths.iter())
            .map(|(s, w)| {
                let kept = match s {
                    Side::Thread => self.reply_panel.clone().map_or(Kept::Flag, Kept::Thread),
                    Side::Page => self.page_panel.clone().map_or(Kept::Flag, Kept::Page),
                    Side::Board => self.board.clone().map_or(Kept::Flag, Kept::Board),
                    Side::Details | Side::Sessions => Kept::Flag,
                };
                (*s, *w, kept)
            })
            .collect();
        let first = !std::mem::replace(&mut self.side_drawn, true);
        let mut moves = std::mem::take(&mut self.side_moves);
        super::side::plan(&mut moves, &open, first, cx.reduce_motion());
        // Open panes in their order, then any still leaving.
        let order: Vec<(Side, f32)> = open
            .iter()
            .map(|o| (o.0, o.1))
            .chain(moves.iter().filter(|m| !sides.contains(&m.side)).map(|m| (m.side, m.w)))
            .collect();
        let blur = nova_kit::motion::blur::on(cx);
        let chat = if super::obs::card_on(self) {
            let area = if self.beside { crate::pages::surfaces::chat_w(window, cx) } else { super::side::page_w(window) } - total;
            super::obs::wrap(self, &cx.entity(), root.into_any_element(), area, true, window, cx)
        } else {
            root.flex_1().min_w_0().h_full().into_any_element()
        };
        let mut row = super::side::track(div().flex().size_full()).child(chat);
        for (i, (side, w)) in order.iter().enumerate() {
            let mv = moves.iter().find(|m| m.side == *side);
            let k = mv.map_or(1.0, |m| m.k.value());
            let moving = mv.is_some_and(|m| m.k.active());
            if moving {
                window.request_animation_frame();
            }
            let right_of: f32 = order[i + 1..].iter().map(|o| o.1).sum();
            let kept = mv.map(|m| m.kept.clone()).unwrap_or(Kept::Flag);
            let shares: Vec<(f32, f32)> = match (moving, blur, mv) {
                (true, true, Some(m)) => nova_kit::motion::blur::layers(nova_kit::motion::blur::moments(nova_kit::motion::now()).map(|t| m.k.value_at(t) * w)).to_vec(),
                _ => vec![(k * w, 1.0)],
            };
            let mut cols = Vec::new();
            for (c, a) in shares {
                let leaving = !sides.contains(side);
                let Some(pane) = super::side::drawing_slide(moving || k < 1.0, || self.leaving_pane(*side, leaving, &kept, &host, window, cx)) else { continue };
                cols.push((c, a, super::side::column(*side, pane, *w, lift, right_of, total - w, window, cx)));
            }
            if cols.is_empty() {
                continue;
            }
            row = row.child(if moving || k < 1.0 { super::side::slide(*w, k, cols) } else { cols.remove(0).2 });
        }
        self.side_moves = moves;
        row.into_any_element()
    }
}

/// How a new row arrives (motion spec 4.6): the person's own send is optimistic (`pop` 120, a 4 px
/// rise); an agent's or another person's message rides the `arrive` spring (about 420 ms, opacity 0,
/// an 8 px rise — GPUI has no element transform, so the spec's scale .98 to 1 is carried by the
/// spring's overshoot on the rise); every other row keeps the `INSERT` 150 insert.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Arrival {
    Row,
    Sent,
    Agent,
}

impl Arrival {
    pub(crate) fn of(item: &Item) -> Self {
        match item {
            Item::Bubble { .. } => Arrival::Sent,
            Item::Message { who, .. } if items::is_me(who) => Arrival::Sent,
            // The model ask is the Pilot's own question: it comes in as its lines do.
            Item::Message { .. } | Item::PilotLine { .. } | Item::ModelPick(_) => Arrival::Agent,
            _ => Arrival::Row,
        }
    }
    /// Under reduced motion there is no movement and the fade is the short `pop` one (spec 6).
    fn transition(self, reduce: bool) -> Transition {
        match (self, reduce) {
            (_, true) | (Arrival::Sent, false) => Transition::start(ease::POP_IN),
            (Arrival::Row, false) => Transition::start(ease::INSERT),
            (Arrival::Agent, false) => Transition::spring(motion::spring::ARRIVE),
        }
    }
    /// The px a new row settles up from; a row replacing another fades where it stood (0).
    fn rise(self, new_row: bool) -> f32 {
        if !new_row {
            0.0
        } else if self == Arrival::Sent {
            SENT_RISE
        } else {
            RISE
        }
    }
}

/// A model-ask card's index and the bounds it was last painted in.
type CardAt = (usize, gpui::Bounds<gpui::Pixels>);

/// The list's motion state (motion lane).
#[derive(Default)]
struct Rows {
    glide: Glide,
    /// Items arriving: index, transition, and the px it settles up from (0: it only fades in, like a
    /// reply standing where its thinking row stood).
    entering: Vec<(usize, Transition, f32)>,
    /// The empty state's reveal, armed on its first draw (the `arrive` spring, spec 4.6).
    empty: Option<Transition>,
    /// The goal tray's visible height.
    tray: Option<Tween>,
    /// The Scroll to end and New messages pills coming in and going ([`present::PILL`]); `None` until first drawn.
    end_pill: Option<present::Appear>,
    new_pill: Option<present::Appear>,
    /// The count the New messages pill reads: the last it showed while wanted, kept as it fades out.
    new_words: usize,
    /// A pill's jump is gliding the thread down ([`ThreadView::jump_to_end`]): it follows the tail once it lands.
    jumping: bool,
    /// A model-ask card Start or Cancel took away, fading out where it stood as a closed popover does.
    leaving: Option<(Item, ItemUi, gpui::Bounds<gpui::Pixels>, Transition)>,
    /// Where the model-ask card was last painted (its index and bounds): the list cannot say once it follows its tail.
    card_at: std::rc::Rc<std::cell::Cell<Option<CardAt>>>,
}

impl Rows {
    fn arrive(&mut self, ix: usize, class: Arrival, new_row: bool, reduce: bool) {
        self.entering.retain(|e| e.0 != ix);
        self.entering
            .push((ix, class.transition(reduce), class.rise(new_row)));
    }
    /// The empty state's reveal: armed on its first draw, `None` once it has settled.
    fn empty_reveal(&mut self, reduce: bool) -> Option<Transition> {
        let tr = *self
            .empty
            .get_or_insert_with(|| Arrival::Agent.transition(reduce));
        tr.active().then_some(tr)
    }
}

/// How far (CSS px) a new message-class row rises into place (spec 4.6), as the pills over the chat box do.
const RISE: f32 = present::ARRIVE_RISE;
/// The person's own send rises less (spec 4.6: optimistic).
const SENT_RISE: f32 = 4.0;
/// The soft edge where the list meets the header once lines scroll up under it.
pub const TOP_FADE: f32 = 12.0;
/// The soft edge where scrolled or streaming lines fade into the chat box: just above it, no taller than the air the
/// last bubble rests in (at 24 the fading started too early).
pub const BOTTOM_FADE: f32 = nova_kit::units::sp_6;

/// An arriving row fades in over its transition, settling up the px it was given (the spring's
/// overshoot carries through the rise). It keeps its size and its place from the first frame, so it
/// takes the pointer at once (an item grown through a clip would be out of reach until its frames ran).
fn arrive(el: AnyElement, tr: Transition, rise: f32, window: &mut Window, cx: &App) -> AnyElement {
    let p = tr.tick(window, cx);
    let el = div()
        .w_full()
        .opacity(p.clamp(0.0, 1.0))
        .debug_selector(|| "arriving".into())
        .child(el);
    let rise = tr.offset(rise, cx);
    if rise != 0.0 {
        el.relative().top(u(rise)).into_any_element()
    } else {
        el.into_any_element()
    }
}

/// The empty thread's reveal: the same arrival on the whole state, which fills the page.
fn arrive_filled(
    el: AnyElement,
    tr: Transition,
    rise: f32,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    let p = tr.tick(window, cx);
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(u(tr.offset(rise, cx)))
        .bottom_0()
        .opacity(p.clamp(0.0, 1.0))
        .debug_selector(|| "arriving".into())
        .child(el)
        .into_any_element()
}

/// Words on the quiet pill a reader up the thread gets when nothing new waits below (T3 Code's "Scroll to end").
pub const SCROLL_TO_END: &str = "Scroll to end";
/// How far up from the end (CSS px) the reader is before the pill offers the way back: a few lines' nudge is not
/// "up the thread".
pub const SCROLL_END_SLACK: f32 = 160.0;
/// The quiet pill's height and side inset: a step under the New messages pill (36 and 16), so the filled one reads first.
const SCROLL_PILL_H: f32 = 32.0;
const SCROLL_PILL_X: f32 = 14.0;

/// A pill's pose this frame on [`present::PILL`]: coming in while `want`, cut at once when the `other` pill takes its
/// place, else going; `None` once it has gone. Asks for frames only while it moves.
fn pill_pose(slot: &mut Option<present::Appear>, want: bool, other: bool, reduce: bool, window: &mut Window) -> Option<present::Presence> {
    let a = slot.get_or_insert_with(|| present::Appear::hidden(present::PILL));
    if want {
        if !a.is_shown() {
            a.show(reduce);
        }
    } else if other {
        if !a.gone() {
            *a = present::Appear::hidden(present::PILL);
        }
    } else if a.is_shown() {
        a.hide(reduce);
    }
    // Faded out, nothing of it shows: its drop's spring runs on unseen and asks for no frame.
    if a.gone() {
        return None;
    }
    a.tick(window);
    Some(a.presence())
}

/// The quiet pill over the composer for a reader up the thread with nothing new below (T3 Code's ScrollToEndButton,
/// MIT, T3 Tools Inc.): the composer's surface and hairline, secondary words, a down chevron. The ink pill stays the
/// one filled action, for new messages (BRAND.md 2).
fn scroll_end_pill(
    jump: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    use nova_kit::controls::{fade_listener, focus::KeyRing, hover_mix, hover_state, mix};
    let t = cx.theme().clone();
    let hs = hover_state("scroll-to-end-pill", window, cx);
    let h = hover_mix(&hs, window, cx);
    div()
        .id("scroll-to-end-pill")
        .debug_selector(|| "scroll-to-end-pill".into())
        .flex_none()
        .h(u(SCROLL_PILL_H))
        .px(u(SCROLL_PILL_X))
        .gap(u(6.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(radius::PILL))
        .bg(mix(t.composer, t.hover, h))
        .border(nova_kit::units::hair(1.))
        .border_color(t.border_composer)
        .shadow(t.shadow_composer())
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .map(|d| KeyRing::new(&"scroll-to-end-pill".into(), None, window, cx).on(d, 16., gpui::px(0.), &t))
        .on_click(move |e, w, cx| jump(e, w, cx))
        .child(nova_kit::centered(14., 14.).child(nova_kit::icon("chevron-down", 14., mix(t.text2, t.text1, h))))
        .child(nova_kit::label(SCROLL_TO_END, nova_kit::Role::CONTROL, mix(t.text2, t.text1, h)))
}

/// The "New messages" pill (ticket 464: bigger and more distinct — accent fill, the
/// count, a down chevron, clear contrast in light and dark). It keeps the kit primary button's
/// pairing and hover; the `arrive` spring and reduced-motion fade are the caller's.
fn new_messages_pill(
    count: usize,
    jump: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    use nova_kit::controls::{fade_listener, focus::KeyRing, hover_mix, hover_state};
    let t = cx.theme().clone();
    let hs = hover_state("jump-to-latest", window, cx);
    let h = hover_mix(&hs, window, cx);
    // The label on the ink fill: the page's ground, light on light themes' ink and dark on dark themes'.
    let ink = t.bg;
    let text: SharedString = match count {
        0 => "New messages".into(),
        1 => "1 new message".into(),
        n => format!("{n} new messages").into(),
    };
    div()
        .id("jump-to-latest")
        .debug_selector(|| "new-messages-pill".into())
        .flex_none()
        .h(u(36.))
        .px(u(16.))
        .gap(u(8.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(radius::PILL))
        // BRAND.md 2: no sky fill in a thread; the pill is the ink, as the area's one filled action.
        .bg(gpui::Hsla {
            a: t.text1.a * (1.0 - 0.15 * h),
            ..t.text1
        })
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .map(|d| {
            KeyRing::new(&"jump-to-latest".into(), None, window, cx).on(d, 18., gpui::px(0.), &t)
        })
        .on_click(move |e, w, cx| jump(e, w, cx))
        .child(nova_kit::centered(14., 14.).child(nova_kit::icon("chevron-down", 14., ink)))
        .child(
            nova_kit::label(text, nova_kit::Role::CONTROL, ink)
                .debug_selector(|| format!("new-messages-count-{count}")),
        )
}

impl ThreadView {
    /// Whether a code card under `at` can still scroll the way a wheel notch of `lines` (positive: up) goes; the list
    /// then lets the notch through to the card.
    fn card_takes(&self, at: gpui::Point<gpui::Pixels>, lines: f32) -> bool {
        self.card_scrolls.borrow().values().any(|h| {
            let (max, y) = (h.max_offset().y, h.offset().y);
            h.bounds().contains(&at)
                && if lines > 0.0 {
                    y < px(-0.5)
                } else {
                    y > -max + px(0.5)
                }
        })
    }

    /// Catches mouse wheel notches over the list before the list does and eases them ([`Glide`]); touchpads scroll by
    /// pixels with the platform's inertia and pass through.
    fn wheel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                let view = view.clone();
                window.on_mouse_event(move |ev: &ScrollEvent, phase, window, cx| {
                    // Any scroll of the reader's own during a pill's jump, a trackpad's included, stands: the jump and
                    // the rest of its glide stop, so it neither lands them on the tail nor carries a notch on down.
                    if phase == DispatchPhase::Capture && hitbox.should_handle_scroll(window) {
                        view.update(cx, |v, _| {
                            if std::mem::take(&mut v.rows.jumping) {
                                v.rows.glide = Glide::default();
                            }
                        })
                        .ok();
                    }
                    let ScrollDelta::Lines(l) = ev.delta else {
                        return;
                    };
                    if phase != DispatchPhase::Capture
                        || l.y == 0.0
                        || l.x != 0.0
                        || !hitbox.should_handle_scroll(window)
                    {
                        return;
                    }
                    if view
                        .upgrade()
                        .is_some_and(|v| v.read(cx).card_takes(ev.position, l.y))
                    {
                        return;
                    }
                    let reduce = cx.reduce_motion();
                    // The list's own step: 20 px a line.
                    view.update(cx, |v, cx| {
                        v.rows.glide.push(-l.y * 20.0, reduce);
                        v.moved.set(true);
                        cx.notify();
                    })
                    .ok();
                    cx.stop_propagation();
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// An overlay opens: the hover cards, the reaction picker and the minimap's prompt card that are open close
    /// first, so none stands over it, and fade out from where they stood on the menus' close curve.
    fn overlay_opened(&mut self, cx: &mut Context<Self>) {
        let cards = [self.hover_at, self.last_at.filter(|_| self.hover_pop), self.peek_at];
        let (reacting, minimap) = (self.reacting, self.minimap_hover);
        if cards.iter().all(Option::is_none) && reacting.is_none() && minimap.is_none() {
            return;
        }
        let mut pose = nova_kit::motion::present::Appear::shown(nova_kit::motion::present::POP);
        pose.hide(cx.reduce_motion());
        self.closing = Some(Closing { cards, reacting, minimap, pose });
        self.hover_at = None;
        self.hover_pop = false;
        self.last_at = None;
        self.peek_at = None;
        self.reacting = None;
        self.minimap_hover = None;
        cx.notify();
    }

    fn popovers(&self, view: Entity<Self>, cx: &App) -> Option<AnyElement> {
        // Root-local placement (not `anchored`): an anchored overlay flips into view when it would be
        // off-window, which duplicates it across the tiles of an offscreen render.
        let anchors = self.anchors.borrow();
        let root_b = anchors.get(&(255, 0))?;
        let root = root_b.origin;
        // #389: the preview opens at the card through the kit's one `place`
        // (under it, or over it when the space below runs out, a margin inside the window), never
        // parked on the chat box or the composer.
        use nova_kit::overlays::place::{place, Rect};
        use nova_kit::overlays::{Align, Placement, Side};
        let layer = Rect::new(
            0.,
            0.,
            f32::from(root_b.size.width),
            f32::from(root_b.size.height),
        );
        // Bottom-anchored talk brings a row near the box: a preview stays above the box, never on it.
        let over_box = Rect::new(
            0.,
            0.,
            layer.w,
            (layer.h - self.composer.read(cx).height(cx) - COMPOSER_FOOT - 6.).max(0.),
        );
        let at = |b: gpui::Bounds<gpui::Pixels>| {
            Rect::new(
                f32::from(b.left() - root.x),
                f32::from(b.top() - root.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            )
        };
        // The doc card opens beside the chip, top-aligned with it, in the thread's right margin — centred it
        // still reaches into the line above, under it there is always a next line to cover (audit r3); no
        // room right, it flips left over the face column.
        let doc = Placement::new(Side::Right, Align::Start).gap(6.);
        let chip = Placement::new(Side::Bottom, Align::Start).gap(6.);
        let above = Placement::new(Side::Top, Align::Start).gap(6.);
        let mut out = Vec::new();
        // Only the anchors a card or a preview can be open on (hovered, or forced by a scene), not
        // every item: this runs on every frame the thread draws, scroll frames included.
        let mut open: Vec<(u8, usize)> = [
            self.hover_at,
            self.last_at.filter(|_| self.hover_pop),
            self.peek_at,
        ]
        .into_iter()
        .flatten()
        .collect();
        // The cards open as an overlay opened, fading out where they stood (one open again is drawn whole).
        let leaving: Vec<(u8, usize)> = self.closing.map(|c| c.cards.into_iter().flatten().collect()).unwrap_or_default();
        let fade = self.closing.map_or(1.0, |c| c.pose.alpha());
        if self.forced.link_card {
            open.push((0, 0));
        }
        if self.forced.thread_preview {
            open.extend(
                self.model
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, i)| {
                        matches!(
                            i,
                            Item::Message {
                                replies: Some(_),
                                ..
                            }
                        )
                    })
                    .map(|(ix, _)| (1, ix)),
            );
        }
        open.sort_unstable();
        open.dedup();
        let mut open: Vec<((u8, usize), f32)> = open.into_iter().map(|k| (k, 1.0)).collect();
        for k in leaving {
            if !open.iter().any(|(o, _)| *o == k) {
                open.push((k, fade));
            }
        }
        let folder = if open.is_empty() {
            None
        } else {
            items::doc_folder(&self.model, cx)
        };
        for ((slot, ix), a) in open {
            let Some(item) = self.model.items.get(ix) else {
                continue;
            };
            let Some(&b) = anchors.get(&(slot, ix)) else {
                continue;
            };
            if slot == 1 {
                let Item::Message {
                    replies: Some(r), ..
                } = item
                else {
                    continue;
                };
                // Audit ui-r4 #11: beside the row, top-aligned, in the thread's right margin, as the doc card opens;
                // above it, it covered the message the row hangs off.
                let h = items::thread_preview_h(r.entries.len());
                // Top-aligned with its row; a row near the box (bottom-anchored talk) aligns the card's foot with its own.
                let fits = at(b).y + h <= over_box.bottom();
                let (p, _) = place(at(b), items::THREAD_PREVIEW_W, h, over_box, if fits { doc } else { Placement::new(Side::Right, Align::End).gap(6.) });
                out.push(
                    gpui::deferred(fade_out(
                        div()
                            .absolute()
                            .left(px(p.x))
                            .top(px(p.y))
                            .child(items::thread_preview(r, ix, &view, cx)),
                        a,
                    ))
                    .with_priority(1)
                    .into_any_element(),
                );
                continue;
            }
            let chip_of = match (item, slot) {
                (Item::Message { chip: Some(c), .. }, 0) => Some(c),
                (Item::Message { products, .. }, 2) => items::outputs(&self.model.items, ix)
                    .first()
                    .and_then(|&p| products.get(p)),
                (Item::Message { products, chip, .. }, 8) => products.first().or(chip.as_ref()),
                (Item::Message { products, .. }, s) if (3..8).contains(&s) => {
                    products.get((s - 3) as usize)
                }
                (
                    Item::Activity {
                        closing: Some((_, Some(c))),
                        ..
                    },
                    9,
                ) => Some(c),
                _ => None,
            };
            // A chip whose doc reads as text previews it on hover or a scene's staged peek; a scene that stages the
            // card itself (102) keeps the one-line card — the peek is 102v's, and the card must not cover the reply.
            if let Some(c) = chip_of {
                let lines = folder
                    .clone()
                    .map(|f| crate::pages::surfaces::doc_preview(&c.open, f, items::PEEK_LINES))
                    .unwrap_or_default();
                let staged_card = self.forced.link_card
                    && (slot, ix) == (0, 0)
                    && self.hover_at != Some((slot, ix))
                    && !(self.last_at == Some((slot, ix)) && self.hover_pop)
                    && self.peek_at != Some((slot, ix));
                // A clicked-open peek stays a peek while it fades out.
                let peeked = self.peek_at == Some((slot, ix)) || (a < 1.0 && self.closing.is_some_and(|c| c.cards[2] == Some((slot, ix))));
                if !staged_card && (!lines.is_empty() || peeked) {
                    let c = items::output_preview(c);
                    let (p, _) = place(
                        at(b),
                        items::PEEK_W,
                        items::PEEK_H,
                        layer,
                        if slot == 2 {
                            above
                        } else if slot == 0 {
                            doc
                        } else {
                            chip
                        },
                    );
                    out.push(
                        gpui::deferred(fade_out(
                            div()
                                .absolute()
                                .left(px(p.x))
                                .top(px(p.y))
                                .child(items::doc_peek(&c, &lines, &view, cx)),
                            a,
                        ))
                        .with_priority(1)
                        .into_any_element(),
                    );
                    continue;
                }
            }
            if let Some(c) = chip_of {
                let c = items::output_preview(c);
                // On the doc chip and the Output card the card opens over the chip itself, at
                // its height — it reads as the chip expanded, never as a second attachment
                // beside it (audit r9), and never over the message above it (ui-r1 #7/#26).
                // Elsewhere it keeps its anchor's side.
                // A product chip's card under it read as a second chip over the live line.
                let over = !matches!(item, Item::Activity { .. });
                let p = if over {
                    let ab = at(b);
                    let h = if slot == 0 { items::LINK_CARD_H } else { ab.h };
                    // In a narrow window it stays over its chip and keeps the page's margin, narrower.
                    let w = items::LINK_CARD_W.min(layer.w - items::LINK_CARD_MARGIN - ab.x.max(8.0)).max(ab.w);
                    let x =
                        ab.x.clamp(8.0, (layer.w - w - items::LINK_CARD_MARGIN).max(8.0));
                    let y = (ab.y + ab.h / 2.0 - h / 2.0)
                        .clamp(8.0, (layer.h - h - 8.0).max(8.0));
                    Rect::new(x, y, w, h)
                } else {
                    place(
                        at(b),
                        items::LINK_CARD_W,
                        items::LINK_CARD_H,
                        layer,
                        chip,
                    )
                    .0
                };
                out.push(
                    gpui::deferred(fade_out(
                        div()
                            .absolute()
                            .left(px(p.x))
                            .top(px(p.y))
                            .child(items::link_card(&c, over, p.w, p.h, &view, cx)),
                        a,
                    ))
                    .with_priority(1)
                    .into_any_element(),
                );
            }
        }
        (!out.is_empty()).then(|| {
            div()
                .absolute()
                .left_0()
                .top_0()
                .size_full()
                .children(out)
                .into_any_element()
        })
    }
}

/// The composer's "+" opens the shared overlay menu (foundations 002 in DMs, 013 with the model and
/// goal rows in channels); its rows run the composer's actions.
/// An imported session's one line (836): the agent it came from, by the name the app shows for it (the thread's
/// recorded agent is the import's source), and that it is read-only.
/// The hub's approval id (`ap<n>`), as a real tool approval card keeps it.
fn is_approval_id(other: &str) -> bool {
    other
        .strip_prefix("ap")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The chat box's placeholder while the Ask tray's question waits on it.
pub const OWN_ANSWER: &str = "Type your own answer, or leave this blank to use the selected option";
/// The same in a box too narrow for the sentence (a thread beside its open pane): its first clause, whole.
pub const OWN_ANSWER_SHORT: &str = "Type your own answer";

/// #1243: the quiet line over the composer while an approval waits in the thread.
pub const DECLINE_HINT: &str = "Sending declines the pending request";
/// The hint line's height and its inset, level with the composer's text.
const HINT_H: f32 = 24.;
const HINT_INSET: f32 = 16.;

pub fn imported_words(agent: &str) -> String {
    match nova_data::sequence_core::detect::KNOWN
        .iter()
        .find(|k| k.0 == agent)
    {
        Some(k) => format!("Imported from {}. Read-only.", k.1),
        None => "Imported session. Read-only.".into(),
    }
}

/// What + Make a page puts in the composer: the person finishes the sentence.
pub const PAGE_ASK: &str = "Make a page showing";

pub fn open_add_menu(
    composer: gpui::WeakEntity<Composer>,
    dm: bool,
    _pilot: Option<&str>,
    rect: Option<nova_kit::overlays::Rect>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Entity<nova_kit::overlays::Menu>> {
    use crate::pages::foundations::composer::{open_menu_at, Variant};
    use nova_kit::overlays::{Align, MenuEntry, Placement, Side};
    let rect = rect?;
    // No model row in either: it is under the box.
    let variant = if dm { Variant::Add } else { Variant::Thread };
    let placement = Placement::new(Side::Top, Align::Start).gap(5.5).shift(9.5);
    // Focus goes back to the composer's text when the menu closes.
    let comp = composer.upgrade()?;
    let focus = comp.read(cx).text_focus(cx);
    let menu = open_menu_at(
        variant,
        rect,
        placement,
        nova_kit::keys::is_mac(),
        Some(focus),
        window,
        cx,
    );
    // The old app's Tools and Skills submenus: each row puts its words in the composer.
    let skills = super::tools::skills(cx);
    let lists = super::tools::menu_items(composer.clone(), &skills, cx);
    // The slash commands the composer knows (its skills have their own row), each row putting its name in the text.
    let commands =
        (!dm).then(|| super::tools::commands_item(composer.clone(), &data::shared_commands(cx), cx));
    menu.update(cx, |m, _| {
        // Make a page: asks the Pilot for a Page (the `show` tool's page), which opens beside the chat.
        let at = m
            .entries
            .iter()
            .position(|e| matches!(e, MenuEntry::Item(it) if it.id == "attach"))
            .map_or(0, |i| i + 1);
        m.entries.insert(
            at,
            MenuEntry::Item(nova_kit::overlays::MenuItem::new(
                "page",
                nova_kit::overlays::Lead::Icon("layout"),
                "Make a page",
            )),
        );
        // Commands, Tools and Skills follow Set a goal, at the menu's end.
        let rest = m.entries.iter().position(|e| matches!(e, MenuEntry::Divider)).unwrap_or(m.entries.len());
        let more: Vec<MenuEntry> = commands.into_iter().chain(lists).map(MenuEntry::Item).collect();
        m.entries.splice(rest..rest, more);
        for e in m.entries.iter_mut() {
            let MenuEntry::Item(it) = e else { continue };
            let c = composer.clone();
            let run: Option<nova_kit::overlays::menu::Select> = match it.id.as_ref() {
                // A picked file goes in at the cursor as an inline link, not a chip over the box.
                "attach" => Some(std::rc::Rc::new(move |_, cx| {
                    super::refs::attach_inline(c.clone(), cx)
                })),
                "mention" => Some(std::rc::Rc::new(move |window, cx| {
                    c.update(cx, |c, cx| c.start_mention(window, cx)).ok();
                })),
                "goal" => Some(std::rc::Rc::new(move |_, cx| {
                    c.update(cx, |c, cx| c.set_goal(cx)).ok();
                })),
                "page" => Some(std::rc::Rc::new(move |window, cx| {
                    if let Some(c) = c.upgrade() {
                        super::tools::insert(&c, PAGE_ASK, window, cx);
                    }
                })),
                _ => None,
            };
            if run.is_some() {
                it.on_select = run;
            }
        }
    });
    Some(menu)
}

/// A channel sets no goal (it draws no goal bar), so its + menu has no Set a goal.
pub(crate) fn no_goal_row(menu: &Entity<nova_kit::overlays::Menu>, cx: &mut App) {
    menu.update(cx, |m, cx| {
        m.entries.retain(|e| !matches!(e, nova_kit::overlays::MenuEntry::Item(it) if it.id == "goal"));
        cx.notify();
    });
}

/// Once a coding thread has started its project is not under the box; it is the + menu's Project row, its
/// name as the hint. A pick opens the projects, where choosing one (or adding one) starts a new thread there.
pub(crate) const PROJECT_ROW: &str = "Project";
pub(crate) fn project_row(menu: &Entity<nova_kit::overlays::Menu>, view: &Entity<ThreadView>, rect: Option<nova_kit::overlays::Rect>, cx: &mut App) {
    use nova_kit::overlays::{Lead, MenuEntry, MenuItem};
    let v = view.read(cx);
    if !v.coding {
        return;
    }
    let o = v.origin.clone().unwrap_or_default();
    let lead = o.tile.clone().map(|t| Lead::Tile(Box::new(t))).unwrap_or(Lead::Icon(super::strip::FOLDER_ICON));
    let name = o.folder.as_ref().map(|f| f.0.clone());
    let Some(anchor) = rect else { return };
    let row = MenuItem::new("project", lead, PROJECT_ROW).on_select(move |w, cx| {
        // The folders open over the box and the chat stays; a folder chosen opens the new thread there.
        let new = super::thread("new", cx);
        let before = new.read(cx).new_folder.clone();
        let watch: std::rc::Rc<std::cell::RefCell<Option<gpui::Subscription>>> = Default::default();
        let done = watch.clone();
        let sub = w.observe(&new, cx, move |v, w, cx| {
            if v.read(cx).new_folder != before {
                done.borrow_mut().take();
                nova_shell::navigate(nova_shell::Route::NewThread, w, cx);
            }
        });
        *watch.borrow_mut() = Some(sub);
        super::add::open_folders(anchor, &new, w, cx);
    });
    let row = match name {
        Some(n) => row.hint(n.to_string()),
        None => row,
    };
    menu.update(cx, |m, cx| {
        // After Make a page, which sits right under Attach.
        let at = m.entries.iter().position(|e| matches!(e, MenuEntry::Item(it) if it.id == "page" || it.id == "attach")).map_or(0, |i| i + 1);
        let at = if matches!(m.entries.get(at), Some(MenuEntry::Item(it)) if it.id == "page") { at + 1 } else { at };
        m.entries.insert(at, MenuEntry::Item(row));
        cx.notify();
    });
}

/// Steps finishing: a running step's spinner and shimmer stop the moment it is done.
pub fn finish_steps(steps: &mut [Step]) {
    for s in steps {
        s.running = false;
    }
}

/// Owner faces in the goal tray use the composer's face type.
pub fn face_of(step: &data::GoalStep) -> &Face {
    &step.face
}

pub fn step_done(s: &data::GoalStep) -> bool {
    s.state == StepState::Done
}

/// The quote button's menu id and its first row, which quotes into this thread's own chat box.
pub const QUOTE_MENU: &str = "quote-menu";
pub const QUOTE_HERE: &str = "Reply here";

/// Who takes a quote of a selection in this thread's messages: a menu under the quote button, this chat box first,
/// then everyone Send to reaches (Pilots, group chats, friends on other computers) with the selected words.
pub(super) fn quote_owner(me: gpui::WeakEntity<ThreadView>) -> nova_kit::selectable::OnQuote {
    use nova_kit::overlays::{Align, Lead, MenuEntry, MenuItem, Placement, Side};
    std::rc::Rc::new(move |key, words, at, window, cx| {
        let Some(ix) = items::message_ix(key) else { return };
        let Some(view) = me.upgrade() else { return };
        let from = view.read(cx).real_thread();
        let here = {
            let (me, words) = (me.clone(), words.clone());
            MenuItem::new("here", Lead::Icon("quote"), QUOTE_HERE)
                .on_select(move |window, cx| drop(me.update(cx, |v, cx| v.quote_words(ix, words.clone(), window, cx))))
        };
        let mut rows = vec![MenuEntry::Item(here)];
        let sends = super::send_to::entries(super::send_to::Payload::Text { from, text: words.trim().to_string() }, from, cx);
        // Only "No one to send to yet" comes back when there is no one: this chat box is then the only row.
        if sends.len() > 1 {
            rows.push(MenuEntry::Divider);
            rows.extend(sends);
        }
        nova_kit::overlays::open_menu(
            QUOTE_MENU,
            at,
            Placement::new(Side::Bottom, Align::Start).gap(6.),
            super::send_to::MENU_W,
            rows,
            None,
            None,
            window,
            cx,
        );
    })
}

#[cfg(test)]
#[path = "render_cost_tests.rs"]
mod render_cost_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};
    use nova_shell::{Chrome, Route};

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    /// Fable decision, Nov 23: when New's first send makes it the thread, the header's title pill fades to the thread's
    /// on PAGE: at nothing the frame it changes, whole PAGE later; and only that change fades, not every draw.
    #[gpui::test]
    fn new_becoming_its_thread_fades_the_title_in_on_page(cx: &mut TestAppContext) {
        use super::super::data::ChatSource;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let t0 = std::time::Instant::now();
        nova_kit::motion::set_virtual_now(Some(t0));
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(super::super::data::Fixtures.thread("new"), cx));
        frame(cx);
        assert_eq!(nova_shell::header::title_fade(), 1.0, "New's own title at rest");
        view.update(cx, |v, cx| {
            v.model.kind = Kind::Channel;
            cx.notify();
        });
        frame(cx);
        assert!(nova_shell::header::title_fade() < 0.05, "the thread's title starts to fade in");
        nova_kit::motion::set_virtual_now(Some(t0 + nova_kit::motion::ease::PAGE.dur));
        assert_eq!(nova_shell::header::title_fade(), 1.0, "and is whole after PAGE");
        nova_kit::motion::set_virtual_now(Some(t0 + std::time::Duration::from_secs(5)));
        frame(cx);
        assert_eq!(nova_shell::header::title_fade(), 1.0, "a later draw starts no fade");
        nova_kit::motion::set_virtual_now(None);
    }

    /// Backend audit (live since #2230): a guest's Pilot asks an approval on the owner's open coding thread
    /// (`thread://event`, peers/commands.rs). The open thread draws its card at once; it waited for a reopen.
    #[gpui::test]
    fn a_guests_approval_draws_on_the_open_thread_without_a_reopen(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-guest-approval"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = api.store.lock().unwrap().create_thread("Launch", "claude", None).unwrap();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(t)), cx));
        cx.run_until_parked();
        frame(cx);
        let card = |id: &str, view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
            view.read_with(cx, |v, _| {
                v.model.items.iter().any(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.other.as_ref() == id))
            })
        };
        // The guest's run waits on the owner's hub, as a peer run does.
        let (run, hub) = (format!("t{t}-guest-1"), api.hub.clone());
        hub.set_run_peer(&run, nova_data::sequence_core::approval::Mode::Ask);
        nova_data::seq_shell::rt::spawn(async move {
            let _ = hub.request(&run, "Bash", nova_data::serde_json::json!({ "command": "rm -rf build" })).await;
        });
        for _ in 0..500 {
            if !api.approvals_pending().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let id = api.approvals_pending().first().expect("the question waits").id().to_string();
        cx.run_until_parked();
        assert!(!card(&id, &view, cx), "control: nothing told the open thread yet");
        let ask = nova_data::serde_json::json!({ "type": "approval", "id": id, "label": "Run rm -rf build", "tool": "Bash", "input": { "command": "rm -rf build" } });
        api.events.emit("thread://event", nova_data::serde_json::json!({ "thread_id": t, "event": ask }));
        cx.run_until_parked();
        frame(cx);
        assert!(card(&id, &view, cx), "the guest's approval is drawn on the open thread, no reopen");
        // A streamed step from that run redraws nothing.
        let n = view.read_with(cx, |v, _| v.model.items.len());
        api.events.emit("thread://event", nova_data::serde_json::json!({ "thread_id": t, "event": { "type": "step" } }));
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| v.model.items.len()), n, "a step does not read the thread again");
    }

    /// #1243: while an approval waits in a real thread one quiet line says Send declines it; a blank send declines
    /// nothing, and a send declines it (its card reads Deny) instead of queueing the text as a message.
    #[gpui::test]
    fn sending_while_an_approval_waits_declines_it(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-1243-decline"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = api
            .store
            .lock()
            .unwrap()
            .create_thread("Launch", "claude", None)
            .unwrap();
        let (run, hub) = (format!("t{t}-claude-1"), api.hub.clone());
        hub.set_run_mode(&run, nova_data::sequence_core::approval::Mode::Ask);
        let (tx, answered) = std::sync::mpsc::channel();
        // A step only the person can take: the person's own run asks for nothing else.
        nova_data::seq_shell::rt::spawn(async move {
            let _ = tx.send(
                hub.ask_person(
                    &run,
                    "Bash",
                    nova_data::serde_json::json!({ "command": "rm -rf build" }),
                )
                .await,
            );
        });
        for _ in 0..500 {
            if !api.approvals_pending().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let id = api
            .approvals_pending()
            .first()
            .expect("the question waits")
            .id()
            .to_string();
        let (view, cx) = cx.add_window_view(|_, cx| {
            ThreadView::new(data::source(cx).thread(&crate::real::thread_key(t)), cx)
        });
        cx.run_until_parked();
        frame(cx);
        assert!(
            cx.debug_bounds("decline-hint").is_some(),
            "the hint shows while the approval waits"
        );
        let send = |text: &str, view: &Entity<ThreadView>, cx: &mut VisualTestContext| {
            view.update(cx, |v, cx| {
                v.on_composer(
                    &ComposerEvent::Send {
                        text: text.into(),
                        attachments: vec![],
                    },
                    cx,
                )
            });
            cx.run_until_parked();
        };
        let before = (view.read_with(cx, |v, _| v.model.items.len()), api.store.lock().unwrap().transcript(t, 50).unwrap().len());
        send("   ", &view, cx);
        // A blank send starts no turn: it started a real one with an empty prompt, whose events came back on the
        // runtime's thread (the test scheduler's "not deterministic" flake under load). Nothing is added or stored.
        let after = (view.read_with(cx, |v, _| v.model.items.len()), api.store.lock().unwrap().transcript(t, 50).unwrap().len());
        assert_eq!(after, before, "a blank send adds nothing to the thread and runs nothing");
        assert_eq!(
            api.approvals_pending().first().map(|q| q.id().to_string()),
            Some(id.clone()),
            "blank declines nothing"
        );
        // Contract change (was PR 1261 finding 2, "a file send declines nothing"): a send that carries
        // a file denies the card too, so it has its own test below with the steer.
        // #2108 review: a thread pinned to another computer declines the same way (the approval waits here).
        view.update(cx, |v, _| v.run_on = Some(("ab".repeat(32), "Studio".into())));
        send("use the staging db", &view, cx);
        assert_eq!(
            answered.recv_timeout(Duration::from_secs(5)).unwrap(),
            nova_data::sequence_core::approval::Decision::Deny
        );
        assert!(api.approvals_pending().is_empty());
        assert!(
            api.queue_list(t).unwrap().is_empty(),
            "the text is the reason, not a queued message"
        );
        let shows_reason = |items: &[Item]| {
            items.iter().any(|i| {
                matches!(i, Item::Message { .. } | Item::Bubble { .. })
                    && format!("{i:?}").contains("use the staging db")
            })
        };
        view.read_with(cx, |v, _| {
            assert!(!v.approval_open());
            assert!(v.model.items.iter().any(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.picked == Some(2))), "the card reads Deny");
            assert!(shows_reason(&v.model.items), "finding 4: the reason shows as the person's line");
        });
        frame(cx);
        assert!(
            cx.debug_bounds("decline-hint").is_none(),
            "the hint goes with the question"
        );
        // Finding 4: stored, so a reload shows it too.
        let again = cx.update(|_, cx| {
            cx.new(|cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(t)), cx))
        });
        cx.run_until_parked();
        again.read_with(cx, |v, _| {
            assert!(shows_reason(&v.model.items), "the reason survives a reload")
        });
    }

    /// A question waiting on run `run` (a step only the person can take, which the person's own run still asks), as its
    /// id and the channel its answer comes back on.
    fn waiting_approval(api: &std::sync::Arc<nova_data::Api>, run: String) -> (String, std::sync::mpsc::Receiver<nova_data::sequence_core::approval::Decision>) {
        let before: Vec<String> = api.approvals_pending().iter().map(|q| q.id().to_string()).collect();
        let hub = api.hub.clone();
        hub.set_run_mode(&run, nova_data::sequence_core::approval::Mode::Ask);
        let (tx, answered) = std::sync::mpsc::channel();
        nova_data::seq_shell::rt::spawn(async move {
            let _ = tx.send(hub.ask_person(&run, "Bash", nova_data::serde_json::json!({ "command": "rm -rf build" })).await);
        });
        for _ in 0..500 {
            if let Some(q) = api.approvals_pending().iter().find(|q| !before.iter().any(|b| b == q.id())) {
                return (q.id().to_string(), answered);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the question never waited");
    }

    /// No send leaves an approval hanging. A send that carries a file, a steer, and a send while a
    /// sub-agent's ask shows in its lead's chat (its run is another thread's, so the shell declines nothing for this
    /// one) each deny the card shown, and the words still go out as the message they are. The control is the card
    /// that waits before each.
    #[gpui::test]
    fn a_send_with_a_file_a_steer_and_a_sub_agents_ask_each_deny_the_waiting_approval(cx: &mut TestAppContext) {
        use nova_data::sequence_core::approval::Decision;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-decline-gaps"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (t, sub) = {
            let s = api.store.lock().unwrap();
            (s.create_thread("Launch", "claude", None).unwrap(), s.create_thread("Compare plans", "codex", None).unwrap())
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(t)), cx));
        cx.run_until_parked();
        frame(cx);
        // The turn runs, so a message that goes out is queued behind it.
        view.update(cx, |v, _| v.model.items.push(Item::Thinking { mark: Mark::Lead, state: MarkState::Working, label: "Working".into(), subs: vec![] }));
        let files = || vec![nova_kit::controls::composer::Attachment::new("plan.pdf")];
        let sends: [(&str, i64, ComposerEvent); 3] = [
            ("a send with a file", t, ComposerEvent::Send { text: "see the plan".into(), attachments: files() }),
            ("a steer", t, ComposerEvent::Steer { text: "use the staging db".into(), attachments: vec![] }),
            ("a send under a sub-agent's ask", sub, ComposerEvent::Send { text: "not that folder".into(), attachments: vec![] }),
        ];
        for (n, (what, runs_in, send)) in sends.into_iter().enumerate() {
            let (id, answered) = waiting_approval(&api, format!("t{runs_in}-claude-{}", n + 1));
            if runs_in == t {
                let ask = nova_data::serde_json::json!({ "type": "approval", "id": id, "label": "Run rm -rf build", "tool": "Bash", "input": { "command": "rm -rf build" } });
                api.events.emit("thread://event", nova_data::serde_json::json!({ "thread_id": t, "event": ask }));
                cx.run_until_parked();
            } else {
                // A sub-agent's ask reaches its lead's chat on the lead's own stream, as this card.
                let options = vec![("Allow".into(), true), ("Always allow".into(), false), ("Deny".into(), false)];
                let q = data::Question { title: "Run rm -rf build".into(), options, other: id.clone().into(), detail: "".into(), picked: None };
                view.update(cx, |v, cx| v.push(Item::PilotLine { mark: Mark::Lead, text: "".into(), citations: vec![], question: Some(q), id: None, reactions: vec![] }, cx));
            }
            view.update(cx, |v, _| {
                if !v.running() {
                    v.model.items.push(Item::Thinking { mark: Mark::Lead, state: MarkState::Working, label: "Working".into(), subs: vec![] });
                }
            });
            assert!(view.read_with(cx, |v, _| v.approval_open()), "control, {what}: the card waits");
            assert!(answered.try_recv().is_err(), "control, {what}: nothing answered it yet");
            let queued = api.queue_list(t).unwrap().len();
            view.update(cx, |v, cx| v.on_composer(&send, cx));
            cx.run_until_parked();
            assert_eq!(answered.recv_timeout(Duration::from_secs(5)).unwrap(), Decision::Deny, "{what} denies the card");
            assert!(!api.approvals_pending().iter().any(|q| q.id() == id), "{what}: nothing waits");
            view.read_with(cx, |v, _| {
                assert!(!v.approval_open(), "{what}: no card waits in the thread");
                let read = v.model.items.iter().any(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.picked == Some(2)));
                assert!(read, "{what}: its card reads Deny");
            });
            assert_eq!(api.queue_list(t).unwrap().len(), queued + 1, "{what}: the words still go out as a message");
        }
    }

    /// Replaces `an_approval_card_picks_whom_always_allow_covers_and_a_peers_card_offers_none`: the person's own run no
    /// longer asks, so no card of theirs offers Always allow or whom it covers. A card asked for from another computer
    /// offers no "Always allow" and says a yes covers that call only.
    #[gpui::test]
    fn a_peers_approval_card_offers_no_always_allow_and_says_a_yes_covers_that_call(cx: &mut TestAppContext) {
        use nova_data::sequence_core::approval::{Mode, ONCE_REMOTE};
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-always-scope"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let t = api.store.lock().unwrap().create_thread("Launch", "claude", None).unwrap();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(t)), cx));
        cx.run_until_parked();
        frame(cx);
        let (run, hub) = (format!("t{t}-claude-2"), api.hub.clone());
        hub.set_run_peer(&run, Mode::Ask);
        nova_data::seq_shell::rt::spawn(async move {
            let _ = hub.request(&run, "Bash", nova_data::serde_json::json!({ "command": "rm -rf build" })).await;
        });
        for _ in 0..500 {
            if !api.approvals_pending().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let id = api.approvals_pending().first().expect("the peer's question waits").id().to_string();
        let ev = nova_data::serde_json::json!({ "type": "approval", "id": id, "label": "Run rm -rf build", "tool": "Bash", "input": { "command": "rm -rf build" } });
        api.events.emit("thread://event", nova_data::serde_json::json!({ "thread_id": t, "event": ev }));
        cx.run_until_parked();
        frame(cx);
        frame(cx);
        let ix = view.read_with(cx, |v, _| v.model.items.iter().rposition(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.other.as_ref() == id)).expect("its card"));
        assert_eq!(api.approval_terms(&id).unwrap().once, Some(ONCE_REMOTE));
        assert!(cx.debug_bounds(sel(format!("q-third-{ix}"))).is_none(), "a peer's card offers no Always allow");
        assert!(cx.debug_bounds(sel(format!("q-scope-{ix}"))).is_none(), "nor whom it covers");
        assert!(cx.debug_bounds(sel(format!("q-once-{ix}"))).is_some(), "it says a yes covers that call only");
    }

    /// A Pilot's own ask card (`ask:<id>`, Approve or Deny) is declined by a send too: its Deny is
    /// stored for the waiting Pilot and the words go out as a message.
    #[gpui::test]
    fn sending_while_a_pilots_own_ask_waits_declines_it(cx: &mut TestAppContext) {
        use nova_data::sequence_core::threadtools::Scope;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-decline-ask"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (t, ask) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            let scope = Scope { thread_id: t, pilot: "mate:ada".into(), read_only: false, on_its_own: false };
            (t, s.tool_approval_ask(&scope, "Email the launch list?", &[]).unwrap()["ask_id"].as_i64().unwrap())
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(t)), cx));
        cx.run_until_parked();
        view.update(cx, |v, _| v.model.items.push(Item::Thinking { mark: Mark::Lead, state: MarkState::Working, label: "Working".into(), subs: vec![] }));
        frame(cx);
        assert!(view.read_with(cx, |v, _| v.approval_open()) && cx.debug_bounds("decline-hint").is_some(), "the hint shows while the Pilot's ask waits");
        assert_eq!(api.store.lock().unwrap().card_answer_of(t, ask).unwrap(), None, "control: nothing answered it yet");
        view.update(cx, |v, cx| v.on_composer(&ComposerEvent::Send { text: "not before Friday".into(), attachments: vec![] }, cx));
        cx.run_until_parked();
        assert_eq!(api.store.lock().unwrap().card_answer_of(t, ask).unwrap().as_deref(), Some("Deny"), "the Deny is stored for the Pilot");
        assert!(!view.read_with(cx, |v, _| v.approval_open()), "nothing waits");
        let queued: Vec<String> = api.queue_list(t).unwrap().into_iter().map(|q| q.text).collect();
        assert_eq!(queued, ["not before Friday"], "the words go out as a message");
    }

    /// The Ask tray's number keys: 1 to 9 pick that row while the chat box holds no words. With
    /// words in the box the key types, and a number past the last row is no row's.
    #[gpui::test]
    fn a_digit_picks_a_tray_row_only_while_the_chat_box_is_empty(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::ChatSource::thread(&data::Fixtures, "dm:Lead"), cx));
        view.update_in(cx, |v, window, cx| {
            v.set_items(data::items_106());
            v.composer.update(cx, |c, cx| c.focus(window, cx));
            cx.notify();
        });
        cx.run_until_parked();
        let text = |cx: &mut VisualTestContext| view.read_with(cx, |v, cx| v.composer.read(cx).text(cx));
        let picked = |cx: &mut VisualTestContext| view.read_with(cx, |v, _| v.answers.get(&1).copied());
        assert_eq!(picked(cx), None, "control: nothing picked yet");
        cx.simulate_keystrokes("3");
        cx.run_until_parked();
        assert_eq!((picked(cx), text(cx)), (Some(2), String::new()), "3 picks the third row and types nothing");
        frame(cx);
        assert!(cx.debug_bounds("q-on-1-2").is_some(), "the row reads picked");
        cx.simulate_keystrokes("4");
        cx.run_until_parked();
        assert_eq!((picked(cx), text(cx)), (Some(2), "4".to_string()), "4 is no row's: it types");
        cx.simulate_keystrokes("1");
        cx.run_until_parked();
        assert_eq!((picked(cx), text(cx)), (Some(2), "41".to_string()), "with words in the box a digit types");
    }

    /// Beside an open pane the Ask box is too narrow for its sentence, which ran on behind
    /// the mic. There it reads the sentence's first clause; a wide box reads the whole sentence, and a box under no
    /// question keeps its own words at any width.
    #[gpui::test]
    fn a_narrow_ask_box_reads_the_short_words(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::ChatSource::thread(&data::Fixtures, "dm:Lead"), cx));
        let shown = |w: f32, cx: &mut VisualTestContext| {
            cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(800.)));
            cx.run_until_parked();
            frame(cx);
            frame(cx);
            view.read_with(cx, |v, cx| v.composer.read(cx).area.read(cx).placeholder_shown().to_string())
        };
        let own = view.read_with(cx, |v, _| v.model.placeholder.to_string());
        view.update(cx, |v, cx| {
            v.set_items(vec![Item::bubble("Draft the signup form.")]);
            cx.notify();
        });
        assert_eq!(shown(360., cx), own, "control: no question, the box's own words even when narrow");
        view.update(cx, |v, cx| {
            v.set_items(vec![Item::PilotLine { mark: Mark::Lead, text: "".into(), citations: vec![], question: Some(data::question_106()), id: None, reactions: vec![] }]);
            cx.notify();
        });
        assert_eq!(shown(1200., cx), OWN_ANSWER, "a wide box reads the whole sentence");
        assert_eq!(shown(360., cx), OWN_ANSWER_SHORT, "a narrow box reads its first clause");
    }

    /// The Ask tray's chat box: it offers the person's own words, sends the picked choice blank,
    /// and typed words answer in place of a choice. The control is the box before the question and after it.
    #[gpui::test]
    fn the_chat_box_answers_the_tray_blank_or_in_the_persons_own_words(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::ChatSource::thread(&data::Fixtures, "dm:Lead"), cx));
        let says = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            frame(cx);
            view.read_with(cx, |v, cx| {
                let c = v.composer.read(cx);
                (c.area.read(cx).placeholder().to_string(), c.blank_sends, c.send_tip.as_ref().map(|t| t.to_string()))
            })
        };
        let own = view.read_with(cx, |v, _| v.model.placeholder.to_string());
        view.update(cx, |v, cx| {
            v.set_items(vec![Item::bubble("Draft the signup form.")]);
            cx.notify();
        });
        assert_eq!(says(cx), (own.clone(), false, None), "control: no question, the box's own words");
        let ask = |suggests: bool| {
            let mut q = data::question_106();
            q.options.iter_mut().for_each(|o| o.1 &= suggests);
            vec![Item::PilotLine { mark: Mark::Lead, text: "".into(), citations: vec![], question: Some(q), id: None, reactions: vec![] }]
        };
        view.update(cx, |v, cx| {
            v.set_items(ask(false));
            cx.notify();
        });
        assert_eq!(says(cx), (OWN_ANSWER.to_string(), false, Some("Send".to_string())), "nothing picked: a blank send sends nothing");
        view.update(cx, |v, cx| v.answer(0, 0, cx));
        assert!(says(cx).1, "a pick arms the blank send");
        view.update(cx, |v, cx| v.composer.update(cx, |c, cx| c.send(cx)));
        cx.run_until_parked();
        view.read_with(cx, |v, _| assert!(matches!(&v.model.items[0], Item::PilotLine { question: Some(q), .. } if q.picked == Some(0)), "blank: the picked choice answers"));
        assert_eq!(says(cx), (own.clone(), false, None), "answered: the box says its own words again");
        // The person's own words answer in place of a choice.
        view.update(cx, |v, cx| {
            v.set_items(ask(true));
            cx.notify();
        });
        assert!(says(cx).1, "the suggestion arms the blank send");
        view.update(cx, |v, cx| v.on_composer(&ComposerEvent::Send { text: " Email and phone ".into(), attachments: vec![] }, cx));
        cx.run_until_parked();
        view.read_with(cx, |v, _| {
            assert!(matches!(&v.model.items[0], Item::PilotLine { question: Some(q), .. } if q.picked == Some(0) && q.options.len() == 1 && q.options[0].0.as_ref() == "Email and phone"), "the words are the answer: {:?}", v.model.items[0]);
            assert!(matches!(&v.model.items[1], Item::Bubble { text, .. } if text.as_ref() == "Email and phone"), "said once, as the person's message: {:?}", v.model.items);
        });
    }

    /// Every place list the app shows, by surface (ticket 1044): the composer's, the DM's, automations', home's.
    fn cloud_listed() -> Vec<(&'static str, bool)> {
        use crate::pages::home::data::{Fixtures, HomeSource};
        vec![
            (
                "composer",
                run_places().iter().any(|p| p.starts_with("Cloud")),
            ),
            ("dm", sandboxes().contains(&"Cloud")),
            (
                "automations",
                crate::pages::automations::data::sandboxes().contains(&"Cloud"),
            ),
            (
                "home",
                Fixtures
                    .sandboxes()
                    .iter()
                    .any(|s| s.name.as_ref() == "Cloud"),
            ),
        ]
    }

    /// The core says cloud is coming soon, so no surface lists it; the composer's places each carry one plain line.
    #[test]
    fn no_surface_lists_the_cloud_while_the_core_says_coming_soon() {
        use nova_data::sequence_core::location::{check, Location};
        flip_cloud(None);
        assert_eq!(check(Location::Cloud).unwrap_err().code, "coming_soon");
        assert!(!cloud_offered());
        for (surface, listed) in cloud_listed() {
            assert!(
                !listed,
                "{surface} lists Cloud while the core says coming_soon"
            );
        }
        let this = nova_kit::platform::this_device();
        assert_eq!(
            run_places(),
            vec![format!("{this}: runs here with your files")]
        );
    }

    /// The day the core offers the cloud, every surface lists it.
    #[test]
    fn the_cloud_is_offered_everywhere_once_the_core_offers_it() {
        flip_cloud(Some(true));
        let listed = cloud_listed();
        flip_cloud(None);
        for (surface, listed) in listed {
            assert!(
                listed,
                "{surface} does not list Cloud though the core offers it"
            );
        }
    }

    /// A file dropped anywhere on the composer box (beside the +, on the padding, not only on the text's lines) goes in at
    /// the caret as its inline reference, the same as a drop on the text (the window's real drop events).
    #[gpui::test]
    fn a_file_dropped_anywhere_on_the_composer_goes_in_as_its_reference(cx: &mut TestAppContext) {
        cx.update(nova_kit::init);
        let model =
            super::super::data::ChatSource::thread(&super::super::data::Fixtures, "site-launch");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(model, cx));
        cx.run_until_parked();
        frame(cx);
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        let id = view.read_with(cx, |v, _| format!("composer-{}", v.model.key));
        let sel: &'static str = Box::leak(format!("{id}-box").into_boxed_str());
        let b = cx.debug_bounds(sel).expect("the composer box");
        let at = gpui::point(b.origin.x + gpui::px(3.), b.origin.y + b.size.height / 2.);
        let paths = gpui::ExternalPaths(vec![std::path::PathBuf::from("C:/w/notes.txt")].into());
        cx.simulate_event(gpui::FileDropEvent::Entered {
            position: at,
            paths,
        });
        cx.simulate_event(gpui::FileDropEvent::Submit { position: at });
        cx.run_until_parked();
        let text = composer.read_with(cx, |c, cx| c.text(cx));
        assert!(
            text.contains("[[+notes.txt]]"),
            "the drop went in as its reference: {text:?}"
        );
    }

    /// T3 Code's prompt-length validation: a send over the cap is refused with a line over the box saying by how much,
    /// the draft stays; the count follows the edit, the line goes once it fits, and then it sends.
    #[gpui::test]
    fn a_prompt_over_the_cap_is_kept_and_says_by_how_much(cx: &mut TestAppContext) {
        use nova_kit::controls::composer::MAX_PROMPT_CHARS;
        cx.update(nova_kit::init);
        let model =
            super::super::data::ChatSource::thread(&super::super::data::Fixtures, "site-launch");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(model, cx));
        cx.run_until_parked();
        frame(cx);
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        let before = view.read_with(cx, |v, _| v.model.items.len());
        let long = "a".repeat(MAX_PROMPT_CHARS + 1204);
        composer.update(cx, |c, cx| {
            c.set_text(&long, cx);
            c.send(cx);
        });
        cx.run_until_parked();
        frame(cx);
        assert!(cx.debug_bounds("composer-too-long").is_some(), "the line shows over the box");
        assert_eq!(view.read_with(cx, |v, _| v.model.items.len()), before, "nothing was sent");
        assert_eq!(composer.read_with(cx, |c, cx| c.text(cx).len()), long.len(), "the draft stays");
        assert_eq!(composer.read_with(cx, |c, _| c.too_long()), Some(1204));
        composer.update(cx, |c, cx| c.set_text(&long[..MAX_PROMPT_CHARS + 5], cx));
        cx.run_until_parked();
        assert_eq!(composer.read_with(cx, |c, _| c.too_long()), Some(5), "the count follows the edit");
        composer.update(cx, |c, cx| c.set_text(&long[..MAX_PROMPT_CHARS], cx));
        cx.run_until_parked();
        frame(cx);
        assert!(cx.debug_bounds("composer-too-long").is_none(), "it fits: the line goes");
        composer.update(cx, |c, cx| c.send(cx));
        cx.run_until_parked();
        assert!(composer.read_with(cx, |c, cx| c.text(cx).is_empty()), "a prompt at the cap sends");
    }

    /// Ticket 363: a reply header names its speaker only. The model a called agent ran
    /// on lives on its header chip and inside the model menu; nothing in the composer or a message
    /// header prints provider, model or effort.
    #[gpui::test]
    fn a_reply_header_prints_no_model(cx: &mut TestAppContext) {
        cx.update(nova_kit::init);
        let mut model =
            super::super::data::ChatSource::thread(&super::super::data::Fixtures, "site-launch");
        let mut ms = model.members.take().expect("a channel has members");
        ms.agents = super::super::data::sample_agents();
        model.members = Some(ms);
        model.items = vec![Item::message(
            Who::Pilot(crate::real::agent_mark("claude")),
            "10:52",
            vec![data::t("On it.")],
        )];
        let (_view, cx) = cx.add_window_view(|_, cx| ThreadView::new(model, cx));
        cx.run_until_parked();
        frame(cx);
        assert!(
            cx.debug_bounds("msg-model-0").is_none(),
            "the header names the agent, never the model it ran on"
        );
    }

    /// A working pilot in view (105: the sidebar's live marks, the thinking row's mark and shimmer): a second
    /// of its decorative frames redraws those loops, and the thread page and the sidebar are reused as drawn.
    #[gpui::test]
    fn a_working_pilot_redraws_its_loops_not_the_page(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        super::super::stage(super::super::Moment::Thinking105);
        let (_nova, cx) =
            cx.add_window_view(|_, _| crate::Nova::new(Route::Dm("Lead".into()), Chrome::Mac));
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        for _ in 0..3 {
            frame(cx);
        }
        let (pages, loops) = (
            RENDERS.with(|r| r.get()),
            nova_kit::motion::decorative_asks(),
        );
        let (draws, stills) = nova_kit::motion::renders();
        for _ in 0..30 {
            cx.executor()
                .advance_clock(nova_kit::motion::DECORATIVE_FRAME + Duration::from_millis(1));
            cx.run_until_parked();
            frame(cx);
        }
        let pages = RENDERS.with(|r| r.get()) - pages;
        let loops = nova_kit::motion::decorative_asks() - loops;
        let (draws, stills) = (
            nova_kit::motion::renders().0 - draws,
            nova_kit::motion::renders().1 - stills,
        );
        assert!(
            loops >= 60,
            "the loops in view redraw about 30 times a second: {loops}"
        );
        assert!(
            draws >= 60,
            "each loop is a view of its own that renders by itself: {draws}"
        );
        assert_eq!(
            pages, 0,
            "the thread page renders again on none of the {loops} loop frames"
        );
        assert_eq!(stills, 0, "nor does the sidebar");
    }

    /// 786: an idle pilot's mark in the sidebar blinks every few seconds and wakes itself for the next blink. The
    /// wake and the blink's frames redraw the mark on its stage: the sidebar and the thread page are reused as drawn.
    /// (In place, the wake notified the sidebar's cached part, which told Nova, which drew the page again.) Six seconds
    /// is past the longest rest between two blinks, so every idle mark in view has woken at least once.
    #[gpui::test]
    fn an_idle_pilots_blink_redraws_its_mark_not_the_page(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        super::super::stage(super::super::Moment::Thinking105);
        let (_nova, cx) =
            cx.add_window_view(|_, _| crate::Nova::new(Route::Dm("Lead".into()), Chrome::Mac));
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        for _ in 0..3 {
            frame(cx);
        }
        let (pages, stills) = (RENDERS.with(|r| r.get()), nova_kit::motion::renders().1);
        for _ in 0..3 {
            cx.executor().advance_clock(Duration::from_secs(2));
            cx.run_until_parked();
            frame(cx);
        }
        assert_eq!(
            RENDERS.with(|r| r.get()) - pages,
            0,
            "a blink's wake draws the thread page again"
        );
        assert_eq!(nova_kit::motion::renders().1 - stills, 0, "nor the sidebar");
    }

    fn at(t0: std::time::Instant, ms: u64) {
        motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
    }

    /// A pill over the chat box going away fades on TOAST_OUT (100 ms) while its drop rides the POP_OUT spring (about
    /// 235 ms): it asked for frames until the spring settled, with nothing of it on screen. Faded out, it asks for none.
    #[gpui::test]
    fn a_pill_faded_out_asks_for_no_frame(cx: &mut TestAppContext) {
        struct Pill(Option<present::Appear>, bool);
        impl Render for Pill {
            fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let pose = pill_pose(&mut self.0, self.1, false, false, window);
                div().size_full().children(pose.map(|p| div().debug_selector(|| "pill".into()).size(u(10.)).opacity(p.alpha)))
            }
        }
        cx.update(nova_kit::theme::init);
        let t0 = std::time::Instant::now();
        at(t0, 0);
        let (view, cx) = cx.add_window_view(|_, _| Pill(Some(present::Appear::shown(present::PILL)), true));
        let asked = |cx: &mut VisualTestContext| cx.update(|w, cx| w.simulate_next_frame(cx));
        frame(cx);
        assert_eq!(asked(cx), 0, "control: in place, it asks for no frame");
        view.update(cx, |p, cx| {
            p.1 = false;
            cx.notify();
        });
        frame(cx);
        at(t0, 40);
        frame(cx);
        assert!(cx.debug_bounds("pill").is_some(), "control: part way out it is drawn");
        assert!(asked(cx) > 0, "control: fading, it asks for frames");
        at(t0, ease::TOAST_OUT.dur.as_millis() as u64 + 10);
        frame(cx);
        assert!(cx.debug_bounds("pill").is_none(), "faded out, it is not drawn");
        // The frame the last moving draw asked for, delivered; then this draw's own ask is read.
        asked(cx);
        frame(cx);
        assert_eq!(asked(cx), 0, "and asks for no frame while its drop's spring runs on unseen");
        motion::set_virtual_now(None);
    }

    /// A frame the platform delivers for a view that asked for one (`request_animation_frame` notifies it).
    fn tick(view: &Entity<ThreadView>, cx: &mut VisualTestContext) {
        cx.update(|_, cx| view.update(cx, |_, cx| cx.notify()));
        frame(cx);
    }

    /// A thread of `n` short messages (and the launch goal when `goal`) in a window of its own.
    fn thread_of(
        n: usize,
        goal: bool,
        cx: &mut TestAppContext,
    ) -> (Entity<ThreadView>, &mut VisualTestContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        cx.add_window_view(move |_, cx| {
            let mut v = ThreadView::new(data::source(cx).thread("site-launch"), cx);
            v.model.goal = goal.then(data::launch_goal);
            // Contract change: a channel draws no goal bar, so the goal stands on a chat of turns.
            v.turns = goal;
            // Two people take turns, so every post keeps its name row (a run of one speaker's posts groups under one). Priya
            // goes first: the person's own posts are right-hand bubbles with no face.
            v.set_items(
                (0..n)
                    .map(|i| {
                        Item::message(
                            if i % 2 == 0 { Who::priya() } else { Who::me() },
                            "11:42",
                            spans(&format!("Message {i}")),
                        )
                    })
                    .collect(),
            );
            v
        })
    }

    /// Contract change (Good Company BRAND.md 6 and 9, Nov 19 2026; was the earlier layout): a direct thread's
    /// run is one working line above the answer it led to, 12 over it; it sits a run's 8 under the Pilot's own bubble,
    /// and opens a turn 24 under the person's question.
    #[gpui::test]
    fn a_dm_work_line_sits_under_the_pilots_bubble_it_follows(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(0, false, cx);
        let work = || Item::Activity {
            mark: Mark::Scout,
            verb: "Worked".into(),
            duration: "4s".into(),
            steps: vec![],
            closing: None,
            collapsed: true,
            turn: None,
        };
        let gaps = |items: Vec<Item>, cx: &mut VisualTestContext| {
            view.update(cx, |v, _| {
                v.model.kind = Kind::Dm;
                v.set_items(items);
                (1..v.model.items.len())
                    .map(|i| v.item_ui(i).gap)
                    .collect::<Vec<f32>>()
            })
        };
        let after_bubble = gaps(
            vec![
                Item::bubble("Can you see my folders?"),
                Item::line(Mark::Scout, "I'll check."),
                work(),
                Item::line(Mark::Scout, "It is empty."),
            ],
            cx,
        );
        assert_eq!(
            after_bubble[1..],
            [8.0, 12.0],
            "a run's 8 under the Pilot's bubble, 12 over the answer: {after_bubble:?}"
        );
        let before_any = gaps(
            vec![
                Item::bubble("Which pages?"),
                work(),
                Item::line(Mark::Scout, "Two pages."),
            ],
            cx,
        );
        assert_eq!(
            before_any,
            // Contract change: the kit's turn gap (Reason's 16, was 24) under the question.
            [items::TURN_GAP, 12.0],
            "a turn's gap under the question, 12 over the answer: {before_any:?}"
        );
    }

    /// A mouse wheel notch over the thread eases over about 140 ms instead of jumping a notch in one frame, lands
    /// exactly a notch away, and then nothing moves.
    #[gpui::test]
    fn a_wheel_notch_scrolls_smoothly_then_rests(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(80, false, cx);
        let t0 = std::time::Instant::now();
        at(t0, 0);
        frame(cx);
        frame(cx);
        // The last row's place on screen, not the list's pixel offset: that offset counts only the rows measured so far,
        // so it jumps by a row's height when the scroll brings one more row into the overdraw while nothing moves on
        // screen (chat-real-6: the composer's 2 px move put a row on that edge and read -46 for a 30 px step).
        // T58 (16 px groups): the last row sits on the list's bottom edge and a notch moves it out of the drawn area, so
        // the specimen is a row that stays on screen through the notch.
        let top = |cx: &mut VisualTestContext| f32::from(cx.debug_bounds("msg-row-70").expect("a row on screen").top());
        let start = top(cx);
        let at_list = cx.update(|_, cx| view.read(cx).list.viewport_bounds().center());
        cx.simulate_event(ScrollEvent {
            position: at_list,
            delta: ScrollDelta::Lines(gpui::point(0., 3.)),
            modifiers: Default::default(),
            touch_phase: gpui::TouchPhase::Moved,
            source: Default::default(),
        });
        tick(&view, cx);
        at(t0, 35);
        tick(&view, cx);
        let part = top(cx) - start;
        assert!(part > 1.0 && part < 59.0, "one frame moves part of the 60 px notch, not all of it: {part}");
        at(t0, 300);
        tick(&view, cx);
        tick(&view, cx);
        let all = top(cx) - start;
        assert!((all - 60.0).abs() < 0.5, "it lands a whole notch up: {all}");
        assert!(cx.update(|_, cx| !view.read(cx).rows.glide.active()), "and rests, asking for no more frames");
        motion::set_virtual_now(None);
    }

    /// UI-RULES section 7: the goal tray is a drawer off the composer's top edge, so it opens on `Curve::Drawer`
    /// (.32, .72, 0, 1) and settles within 200 ms.
    #[gpui::test]
    fn the_goal_tray_opens_on_the_drawer_curve_within_200ms(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(2, true, cx);
        let t0 = std::time::Instant::now();
        at(t0, 0);
        frame(cx);
        let height = |cx: &mut VisualTestContext| cx.update(|_, cx| view.read(cx).rows.tray.map(|t| (t.value(), t.target(), t.active())));
        let (from, _, _) = height(cx).expect("the goal tray");
        view.update(cx, |v, cx| v.toggle_tray(cx));
        tick(&view, cx);
        let (_, to, _) = height(cx).unwrap();
        assert!((to - from).abs() > 10.0, "opening the tray changes its height: {from} to {to}");
        at(t0, 100);
        tick(&view, cx);
        let (mid, _, moving) = height(cx).unwrap();
        let want = from + (to - from) * motion::Curve::Drawer.apply(0.5);
        assert!(moving && (mid - want).abs() < 0.5, "half time sits on the drawer curve: {mid}, want {want}");
        at(t0, 200);
        tick(&view, cx);
        let (end, _, moving) = height(cx).unwrap();
        assert!(!moving && (end - to).abs() < 0.01, "it has landed by 200 ms: {end} of {to}");
        motion::set_virtual_now(None);
    }

    /// Contract change (a thread should start at the top of the page, as a Discord thread does, not bottom up; was every
    /// chat anchored to the bottom): a short thread starts at the top of the page and grows down, the empty room under
    /// the talk; once it overflows, the list follows the newest post at the foot (ListAlignment::Bottom).
    /// Contract change (one foot, consistent across the whole app; was CHAT_FOOT on a
    /// surface with no strip): the composer sits the one COMPOSER_FOOT above the window's bottom.
    #[gpui::test]
    fn a_short_thread_starts_at_the_top_and_the_composer_sits_at_the_one_foot(cx: &mut TestAppContext) {
        let (_view, cx) = thread_of(2, false, cx);
        for _ in 0..3 {
            frame(cx);
        }
        let rows = cx.debug_bounds("thread-rows").expect("the thread's body");
        let first = cx
            .debug_bounds("msg-mark-0")
            .expect("the first post's face");
        let last = cx.debug_bounds("msg-row-1").expect("the last post");
        let below = f32::from(rows.bottom() - last.bottom());
        assert!(below > 200.0, "the page's empty room is under the talk: {below} px between the last post and the body's foot");
        assert!(
            // Under the header's room only (the face stood ~900 px down when the talk was anchored to the foot).
            f32::from(first.top() - rows.top()) <= 64.0,
            "the first post starts at the top of the page: {first:?} in {rows:?}"
        );
        let composer = cx.debug_bounds("composer-column").expect("the composer");
        let window_h = cx.update(|window, _| f32::from(window.viewport_size().height));
        let foot = window_h - f32::from(composer.bottom());
        assert!(
            (foot - COMPOSER_FOOT).abs() <= 0.5,
            "the composer {foot} px above the bottom"
        );
    }

    /// The other half of the top-anchored thread: once the talk overflows the page, the view follows
    /// the newest post, which sits on the box.
    #[gpui::test]
    fn a_long_thread_follows_its_newest_post_at_the_foot(cx: &mut TestAppContext) {
        let (_view, cx) = thread_of(40, false, cx);
        for _ in 0..3 {
            frame(cx);
        }
        let rows = cx.debug_bounds("thread-rows").expect("the thread's body");
        let last = cx.debug_bounds("msg-row-39").expect("the newest post is drawn");
        let above = f32::from(rows.bottom() - last.bottom());
        assert!(above <= 48.0, "the newest post sits on the box: {above} px above the body's foot");
        assert!(cx.debug_bounds("msg-row-0").is_none(), "the oldest post has scrolled off the top");
    }

    /// The chat box is one column wide and nothing stands under it.
    /// Contract change (one foot, consistent across the whole app; a surface with
    /// no strip kept CHAT_FOOT before): every surface's box stands the one COMPOSER_FOOT over the floor.
    #[gpui::test]
    fn the_chat_box_has_one_foot_and_one_column_on_every_surface(cx: &mut TestAppContext) {
        use super::super::data::Kind;
        let (view, cx) = thread_of(2, false, cx);
        let surfaces: [(&str, bool, bool, bool, f32); 5] = [
            ("channel", false, false, false, COMPOSER_FOOT),
            ("pilot chat", false, true, false, COMPOSER_FOOT),
            ("pilot chat on another computer", false, true, true, COMPOSER_FOOT),
            ("coding thread", true, false, false, COMPOSER_FOOT),
            ("coding thread on another computer", true, false, true, COMPOSER_FOOT),
        ];
        for narrow in [false, true] {
            cx.simulate_resize(gpui::size(gpui::px(if narrow { 480. } else { 1200. }), gpui::px(800.)));
            for (name, coding, pilot, away, wanted_foot) in surfaces {
                view.update(cx, |v, cx| {
                    v.coding = coding;
                    v.model.kind = if pilot { Kind::Dm } else { Kind::Channel };
                    v.model.pilot = pilot.then(|| (nova_kit::icons::Mark::Lead, nova_kit::MarkState::Idle, "".into()));
                    v.origin = coding.then(crate::pages::surfaces::origin::Origin::sample);
                    v.run_on = away.then(|| ("studio".into(), "studio".into()));
                    v.composer.update(cx, |c, cx| c.set_column(nova_kit::units::chat_column(coding), cx));
                });
                for _ in 0..3 {
                    frame(cx);
                }
                let column = cx.debug_bounds("composer-column").expect("the composer column");
                let window = cx.update(|window, _| window.viewport_size());
                let foot = f32::from(window.height) - f32::from(column.bottom());
                assert!((foot - wanted_foot).abs() <= 0.5, "{name} (narrow {narrow}): the box is {foot} over the floor, not {wanted_foot}");
                // Contract change (a coding thread too narrow for its run card keeps the card's rail at
                // its right edge): there the column gives the rail its width.
                let rail = if coding && !crate::chat::obs::fits(f32::from(window.width)) { crate::chat::obs::RAIL_W } else { 0.0 };
                let want = nova_kit::units::chat_column(coding).min(f32::from(window.width) - 32.0 - rail);
                assert!((f32::from(column.size.width) - want).abs() <= 0.5, "{name} (narrow {narrow}): {} wide, not {want}", column.size.width);
                assert!(cx.debug_bounds("thread-strip").is_none(), "{name}: nothing under the box");
            }
        }
    }

    /// Lines scrolled up under the header leave through a soft fade on the page's fill that
    /// starts at the list's top edge; a list at its top draws none, so nothing veils the first line.
    #[gpui::test]
    fn lines_scrolled_under_the_header_fade_out_at_the_lists_top_edge(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(80, false, cx);
        frame(cx);
        frame(cx);
        let fade = cx
            .debug_bounds("chat-top-fade")
            .expect("a long thread at its end has lines above: the fade is drawn");
        let list = cx.update(|_, cx| view.read(cx).list.viewport_bounds());
        assert_eq!(
            fade.origin.y, list.origin.y,
            "it starts at the list's top edge"
        );
        assert_eq!(fade.size.width, list.size.width, "across the whole list");
        assert_eq!(f32::from(fade.size.height), TOP_FADE);
        cx.update(|_, cx| {
            view.read(cx).list.scroll_to(gpui::ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            })
        });
        frame(cx);
        assert!(
            cx.debug_bounds("chat-top-fade").is_none(),
            "at the top nothing is under the header"
        );
    }

    /// T57 (a long output could not be scrolled): a long output scrolls inside its card, which is
    /// never taller than 60% of the thread's body; a wheel notch over it moves the code, not the page.
    #[gpui::test]
    fn a_long_output_scrolls_inside_a_card_capped_at_sixty_percent(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(0, false, cx);
        let lines: Vec<String> = (0..200).map(|i| format!("line {i}")).collect();
        let body = format!(
            "Output:

```
{}
```",
            lines.join(
                "
"
            )
        );
        view.update(cx, |v, _| {
            v.set_items(vec![Item::message(
                Who::Pilot(Mark::Lead),
                "11:42",
                vec![data::t(&body)],
            )])
        });
        for _ in 0..3 {
            frame(cx);
        }
        let cap = items::code_cap(cx.update(|w, _| f32::from(w.viewport_size().height)));
        let scroll = cx
            .debug_bounds("code-scroll-0-0")
            .expect("the output's scroll area");
        assert!(
            f32::from(scroll.size.height) <= cap + 0.5,
            "the output is at most {cap} px tall, not {:?}",
            scroll.size.height
        );
        assert!(
            f32::from(scroll.size.height) > cap - 40.0,
            "a 200 line output fills its cap"
        );
        assert!(
            cx.debug_bounds("card-fold-0:code0").is_some()
                && cx.debug_bounds("card-close-0:code0").is_some(),
            "fold and close stay"
        );
        let before = cx.debug_bounds("md-code").expect("the code").top();
        cx.simulate_event(gpui::ScrollEvent {
            position: scroll.center(),
            delta: gpui::ScrollDelta::Lines(gpui::point(0.0, -3.0)),
            modifiers: gpui::Modifiers::none(),
            ..Default::default()
        });
        for _ in 0..2 {
            frame(cx);
        }
        let after = cx.debug_bounds("md-code").expect("the code").top();
        assert!(
            after < before - px(20.),
            "a wheel notch moved the code inside its card: {before:?} -> {after:?}"
        );
        assert!(
            cx.debug_bounds("code-bar-0-0").is_some(),
            "with its own scrollbar"
        );
    }

    /// T16 (the three dots sat too close together): the three-dot glyph (`more-h`) holds 3 px
    /// between its dots at 14 px, and a message's hover actions sit 8 px apart.
    #[gpui::test]
    fn the_three_dots_and_the_hover_actions_are_spaced(cx: &mut TestAppContext) {
        let svg = include_str!("../../../../assets/icons/more-h.svg");
        assert!(svg.contains("0 0 14 14"), "drawn on the 14 px grid");
        let num = |attr: &str| -> Vec<f32> {
            svg.split(attr)
                .skip(1)
                .map(|r| {
                    r[1..]
                        .split(char::from(34u8))
                        .next()
                        .unwrap()
                        .parse()
                        .unwrap()
                })
                .collect()
        };
        let (xs, rs) = (num(" cx="), num(" r="));
        assert_eq!(xs.len(), 3);
        for w in xs.windows(2) {
            assert_eq!(w[1] - w[0] - rs[0] * 2.0, 3.0, "3 px between the dots");
        }
        assert!(
            nova_kit::icons::path("dots").is_some_and(|p| p.ends_with("more-h.svg")),
            "every three-dot button draws it"
        );
        assert_eq!(crate::chat::reactions::ACTION_GAP, 8.0);
        let (view, cx) = thread_of(2, false, cx);
        // Priya's post (0): a message row's actions (the person's own posts are bubbles).
        view.update(cx, |v, _| v.reacting = Some(0));
        for _ in 0..3 {
            frame(cx);
        }
        let reply = cx.debug_bounds("reply-0").expect("the reply action");
        let react = cx.debug_bounds("react-add-0").expect("the react action");
        assert_eq!(
            f32::from(react.left() - reply.right()),
            8.0,
            "8 px between the hover actions"
        );
        // S1: Reply in thread comes last, the same 8 px on.
        let thread = cx
            .debug_bounds("thread-reply-0")
            .expect("the reply-in-thread action");
        assert_eq!(
            f32::from(thread.left() - react.right()),
            8.0,
            "8 px before Reply in thread"
        );
    }

    /// A personal DM is already one conversation, so a message there offers no side thread; the
    /// quote reply and the reaction stay.
    #[gpui::test]
    fn a_personal_dm_offers_no_reply_in_thread(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(0, false, cx);
        view.update(cx, |v, _| {
            v.model.kind = data::Kind::Dm;
            v.set_items(vec![Item::line(nova_kit::icons::Mark::Shipper, "Hi! What would you like to work on?"), Item::bubble("Fix the login page.")]);
            v.forced.react_hover = Some(0);
        });
        for _ in 0..3 {
            frame(cx);
        }
        assert!(cx.debug_bounds("reply-0").is_some() && cx.debug_bounds("react-add-0").is_some(), "the quote reply and the reaction stay");
        assert!(cx.debug_bounds("thread-reply-0").is_none(), "no Reply in thread in a personal DM");
        view.update(cx, |v, _| v.forced.react_hover = Some(1));
        for _ in 0..3 {
            frame(cx);
        }
        assert!(cx.debug_bounds("reply-1").is_some() && cx.debug_bounds("thread-reply-1").is_none(), "nor on the person's own bubble");
        view.update(cx, |v, _| v.model.kind = data::Kind::Group);
        for _ in 0..3 {
            frame(cx);
        }
        assert!(cx.debug_bounds("thread-reply-1").is_some(), "the same bubble in a group chat still threads");
    }

    /// No run summary line ("2 tool calls; denied 1; 1 provider switch") under an
    /// answer in a one-on-one thread, a Pilot's DM or a thread drawn as turns; a channel keeps it (the control).
    #[gpui::test]
    fn a_one_on_one_thread_draws_no_run_summary_line(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(0, false, cx);
        let receipt = |view: &Entity<ThreadView>, cx: &mut VisualTestContext, kind: data::Kind, turns: bool| {
            view.update(cx, |v, _| {
                v.model.kind = kind;
                v.turns = turns;
                v.set_items(vec![
                    Item::line(nova_kit::icons::Mark::Shipper, "Hi! What would you like to work on?"),
                    Item::Receipt("2 tool calls; denied 1; 1 provider switch".into()),
                ]);
            });
            for _ in 0..3 {
                frame(cx);
            }
            cx.debug_bounds("run-receipt").is_some()
        };
        assert!(receipt(&view, cx, data::Kind::Channel, false), "a channel keeps the line");
        assert!(!receipt(&view, cx, data::Kind::Dm, false), "a Pilot's DM has none");
        assert!(!receipt(&view, cx, data::Kind::Channel, true), "nor a thread drawn as turns");
    }

    /// As T3 Code and Reason draw it, a chat thread is turns, not a channel's
    /// posts. The person's words are a bubble on the right and the answer has no face or name over it; the same items in
    /// a channel keep the sender's name row (the control).
    #[gpui::test]
    fn a_thread_drawn_as_turns_bubbles_the_person_and_leaves_the_answer_unnamed(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(0, false, cx);
        let draw = |view: &Entity<ThreadView>, cx: &mut VisualTestContext, turns: bool| {
            view.update(cx, |v, _| {
                v.model.kind = data::Kind::Channel;
                v.turns = turns;
                v.set_items(vec![
                    Item::message(data::Who::me(), "10:50", vec![data::t("hello")]),
                    Item::message(data::Who::Pilot(nova_kit::icons::Mark::Shipper), "10:50", vec![data::t("Hello! What would you like to work on?")]),
                ]);
            });
            for _ in 0..3 {
                frame(cx);
            }
            (cx.debug_bounds("bubble-0"), cx.debug_bounds("msg-name-1"))
        };
        let (bubble, name) = draw(&view, cx, false);
        assert!(bubble.is_none() && name.is_some(), "a channel: posts with names");
        let (bubble, name) = draw(&view, cx, true);
        let bubble = bubble.expect("the person's words are a bubble");
        let window = cx.update(|w, _| w.viewport_size());
        assert!(f32::from(bubble.right()) > f32::from(window.width) / 2.0, "on the right");
        assert!(name.is_none(), "the answer has no name over it");
    }

    /// Code cards fold to one line under their chevron and close with their x (gone for the person, the
    /// message stays); an error card's chevron instead pins its raw detail open (ux-08, its own test below).
    /// T3 Code's code-block Copy: a code card's header copies its code (no trailing newline) and shows a check.
    #[gpui::test]
    fn a_code_cards_copy_puts_its_code_on_the_clipboard(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(0, false, cx);
        let body = "Here is the fix:\n\n```rust\nfn a() {}\nfn b() {}\n```\n\nRun it again.";
        view.update(cx, |v, _| v.set_items(vec![Item::message(Who::Pilot(Mark::Lead), "11:42", vec![data::t(body)])]));
        frame(cx);
        let at = cx.debug_bounds("card-copy-0:code0").expect("the card offers Copy").center();
        assert!(!super::super::items::code_just_copied("0:code0"));
        cx.simulate_mouse_move(at, None, gpui::Modifiers::none());
        cx.simulate_click(at, gpui::Modifiers::none());
        frame(cx);
        let pasted = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(pasted.as_deref(), Some("fn a() {}\nfn b() {}"), "the code, not the prose around it");
        assert!(super::super::items::code_just_copied("0:code0"), "the button shows the check");
        assert!(cx.debug_bounds("md-code").is_some(), "copying leaves the card open");
    }

    #[gpui::test]
    fn code_and_error_cards_fold_to_one_line_and_close(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(0, false, cx);
        let body =
            "Here is the fix:\n\n```rust\nfn a() {}\nfn b() {}\nfn c() {}\n```\n\nRun it again.";
        view.update(cx, |v, _| {
            v.set_items(vec![Item::message(
                Who::Pilot(Mark::Lead),
                "11:42",
                vec![data::t(body)],
            )])
        });
        frame(cx);
        let card = cx
            .debug_bounds("code-card-0-0")
            .expect("the code block draws as a card");
        assert!(cx.debug_bounds("md-code").is_some(), "with its code");
        let click = |cx: &mut VisualTestContext, sel: &'static str| {
            let at = cx
                .debug_bounds(sel)
                .unwrap_or_else(|| panic!("{sel}"))
                .center();
            cx.simulate_click(at, gpui::Modifiers::none());
            frame(cx);
        };
        click(cx, "card-fold-0:code0");
        let folded = cx
            .debug_bounds("code-card-0-0")
            .expect("folded, still there");
        assert!(
            cx.debug_bounds("md-code").is_none(),
            "folded: the code goes"
        );
        assert_eq!(f32::from(folded.size.height), 32.0, "one line");
        assert!(folded.size.height < card.size.height);
        click(cx, "card-fold-0:code0");
        assert!(
            cx.debug_bounds("md-code").is_some(),
            "the chevron opens it again"
        );
        click(cx, "card-close-0:code0");
        assert!(cx.debug_bounds("code-card-0-0").is_none(), "closed");
        assert_eq!(
            view.read_with(cx, |v, _| v.model.items.len()),
            1,
            "the message stays"
        );
    }

    /// ux-08 (the fold contract): an error card's chevron pins its raw detail open — the
    /// look its hover gives — instead of folding the card away. The old fold dropped only the caption while the raw
    /// error stayed hover-only, so the card's one collapse direction now opens the detail, matching the Worked row's
    /// chevron; code cards keep the fold contract. The x still closes the card for the person (the stored error stays).
    #[gpui::test]
    fn an_error_card_expands_its_raw_detail_and_closes(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(0, false, cx);
        view.update(cx, |v, _| v.set_items(data::items_113()));
        frame(cx);
        let ix = view
            .read_with(cx, |v, _| {
                v.model
                    .items
                    .iter()
                    .position(|i| matches!(i, Item::Message { error: Some(_), .. }))
            })
            .expect("113 has an error");
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        cx.debug_bounds(sel(format!("error-card-{ix}")))
            .expect("the error card");
        assert!(
            cx.debug_bounds(sel(format!("error-detail-{ix}"))).is_none(),
            "the raw detail starts shut, no hover"
        );
        let at = cx
            .debug_bounds(sel(format!("card-fold-{ix}:error")))
            .unwrap()
            .center();
        cx.simulate_click(at, gpui::Modifiers::none());
        frame(cx);
        assert!(
            cx.debug_bounds(sel(format!("error-detail-{ix}"))).is_some(),
            "the chevron pins the raw detail open without a hover"
        );
        let at = cx
            .debug_bounds(sel(format!("card-fold-{ix}:error")))
            .unwrap()
            .center();
        cx.simulate_click(at, gpui::Modifiers::none());
        frame(cx);
        assert!(
            cx.debug_bounds(sel(format!("error-detail-{ix}"))).is_none(),
            "and puts it away again"
        );
        let at = cx
            .debug_bounds(sel(format!("card-close-{ix}:error")))
            .unwrap()
            .center();
        cx.simulate_click(at, gpui::Modifiers::none());
        frame(cx);
        assert!(
            cx.debug_bounds(sel(format!("error-card-{ix}"))).is_none(),
            "closed for the person"
        );
        assert!(
            view.read_with(cx, |v, _| matches!(
                &v.model.items[ix],
                Item::Message { error: Some(_), .. }
            )),
            "the stored error stays"
        );
    }

    /// 462: an error is the same expandable hierarchy as the Worked row - its header
    /// drops the retry attempts and the raw detail under one hairline, never a card of its own.
    #[gpui::test]
    fn an_errors_retries_and_detail_nest_under_its_header(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(0, false, cx);
        view.update(cx, |v, _| v.set_items(data::items_113()));
        frame(cx);
        let ix = view
            .read_with(cx, |v, _| {
                v.model
                    .items
                    .iter()
                    .position(|i| matches!(i, Item::Message { error: Some(_), .. }))
            })
            .expect("113 has an error");
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        cx.debug_bounds(sel(format!("error-card-{ix}")))
            .expect("the error node");
        assert!(
            cx.debug_bounds(sel(format!("error-attempt-{ix}-0")))
                .is_none(),
            "shut: no attempt rows"
        );
        let at = cx
            .debug_bounds(sel(format!("card-fold-{ix}:error")))
            .unwrap()
            .center();
        cx.simulate_click(at, gpui::Modifiers::none());
        frame(cx);
        assert!(
            cx.debug_bounds(sel(format!("error-attempt-{ix}-0")))
                .is_some(),
            "the retries nest as children"
        );
        assert!(
            cx.debug_bounds(sel(format!("error-attempt-{ix}-2")))
                .is_some(),
            "all three retries of 113"
        );
        assert!(
            cx.debug_bounds(sel(format!("error-detail-{ix}"))).is_some(),
            "and the raw detail last"
        );
    }

    /// 462: a Retry click nests its attempt under the error as a running row (the error stays: it is
    /// the turn's record), and a reply after it collapses the node - success reads shut and quiet.
    #[gpui::test]
    fn a_retry_nests_its_attempt_and_success_collapses_the_error(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(0, false, cx);
        view.update(cx, |v, _| v.set_items(data::items_113()));
        frame(cx);
        let ix = view
            .read_with(cx, |v, _| {
                v.model
                    .items
                    .iter()
                    .position(|i| matches!(i, Item::Message { error: Some(_), .. }))
            })
            .expect("113 has an error");
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let at = cx
            .debug_bounds(sel(format!("retry-{ix}")))
            .expect("the Retry action")
            .center();
        cx.simulate_click(at, gpui::Modifiers::none());
        view.update(cx, |v, _| {
            let Some(Item::Message { error: Some(e), .. }) = v.model.items.get(ix) else {
                panic!("the error stays while it retries")
            };
            let last = e.attempts.last().expect("the click nests its attempt");
            assert!(last.running, "the new attempt is the retry in flight");
        });
        // The retried turn answers: the reply after the error collapses the node.
        view.update(cx, |v, cx| {
            v.push(
                Item::message(
                    Who::Pilot(Mark::Lead),
                    "11:26",
                    vec![data::t("Done this time.")],
                ),
                cx,
            )
        });
        frame(cx);
        assert!(
            cx.debug_bounds(sel(format!("error-recovered-{ix}")))
                .is_some(),
            "the reply after it collapsed the node"
        );
        assert!(
            cx.debug_bounds(sel(format!("retry-{ix}"))).is_none(),
            "a recovered error offers no Retry"
        );
    }

    /// A turn that failed on a lost sign-in showed the provider's words (a URL, header names, a request id)
    /// or "Connect it in Settings" with Retry, which only fails again. The card says the plain sentence, its action is
    /// Sign in (that provider's own page in Settings), and the provider's text stays folded under the chevron. Every
    /// provider; a failure that is no sign-in keeps Retry.
    #[gpui::test]
    fn a_signed_out_turn_says_so_and_offers_sign_in(cx: &mut TestAppContext) {
        let raw = "unexpected status 401 Unauthorized: Missing bearer or basic authentication in header, url: https://api.openai.com/v1/responses, cf-ray: 9a1b2c3d4e5f-EWR, request id: req_0123456789abcdef";
        let (view, cx) = thread_of(0, false, cx);
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        for (kind, name) in [("codex", "Codex"), ("claude", "Claude"), ("grok", "Grok Build")] {
            let message = nova_data::seq_shell::turn::start_failure(kind, raw);
            let mut items = Vec::new();
            super::super::real::Builder::new(false, Mark::Lead).event(&mut items, &serde_json::json!({ "type": "error", "message": message }), 0);
            view.update(cx, |v, _| v.set_items(items));
            frame(cx);
            let (ix, text, detail) = view.read_with(cx, |v, _| {
                v.model.items.iter().enumerate().find_map(|(ix, i)| match i {
                    Item::Message { error: Some(e), .. } => Some((ix, e.text.to_string(), e.detail.to_string())),
                    _ => None,
                })
            }).expect("an error card");
            assert_eq!(text, format!("{name} is signed out."), "{kind}: the plain sentence");
            assert!(detail.contains("request id"), "{kind}: the provider's text stays under the chevron");
            assert!(cx.debug_bounds(sel(format!("sign-in-{ix}"))).is_some(), "{kind}: the card offers Sign in");
            assert!(cx.debug_bounds(sel(format!("retry-{ix}"))).is_none(), "{kind}: not a Retry that fails again");
        }
        // Control: a failure that is no sign-in keeps its Retry.
        let mut items = Vec::new();
        super::super::real::Builder::new(false, Mark::Lead).event(&mut items, &serde_json::json!({ "type": "error", "message": nova_data::seq_shell::turn::start_failure("codex", "protocol error") }), 0);
        view.update(cx, |v, _| v.set_items(items));
        frame(cx);
        let ix = view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Message { error: Some(_), .. }))).unwrap();
        assert!(cx.debug_bounds(sel(format!("retry-{ix}"))).is_some() && cx.debug_bounds(sel(format!("sign-in-{ix}"))).is_none());
    }

    /// A streamed reply grows the row it is in, measured where it stands: a reader scrolled part way into that row stays
    /// on the same line (a splice reset the row to its top and the list jumped).
    #[gpui::test]
    fn a_streamed_append_grows_its_row_in_place_without_a_jump(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(40, false, cx);
        let long = |n: usize| {
            Item::message(
                Who::Pilot(Mark::Lead),
                "11:43",
                vec![data::t(
                    &(0..n)
                        .map(|i| format!("Line {i}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                )],
            )
        };
        view.update(cx, |v, cx| v.push(long(120), cx));
        frame(cx);
        frame(cx);
        let last = view.read_with(cx, |v, _| v.model.items.len() - 1);
        view.update(cx, |v, _| {
            v.list.scroll_to(gpui::ListOffset {
                item_ix: last,
                offset_in_item: px(120.),
            })
        });
        frame(cx);
        let top = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| f32::from(view.read(cx).list.scroll_px_offset_for_scrollbar().y))
        };
        let before = top(cx);
        let below = cx.update(|_, cx| view.read(cx).list.viewport_bounds().size.height);
        assert!(
            f32::from(below) < 120.0 * 20.0 - 120.0,
            "the row runs past the window, so the list is not following its end"
        );
        view.update(cx, |v, cx| v.replace(last, long(126), cx));
        frame(cx);
        frame(cx);
        assert_eq!(
            top(cx),
            before,
            "the reader's line stays put across the streamed append"
        );
    }

    /// T3 Code's "Scroll to end": a reader who scrolls up past the last row gets the quiet pill; a click lands them on the
    /// tail and it goes; new content below swaps it for the "New messages" pill, never both.
    #[gpui::test]
    fn scrolling_up_offers_scroll_to_end_and_it_lands_on_the_tail(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(80, false, cx);
        frame(cx);
        frame(cx);
        assert!(cx.debug_bounds("scroll-to-end-pill").is_none(), "on the tail: no pill");
        let at = cx.update(|_, cx| view.read(cx).list.viewport_bounds().center());
        cx.simulate_event(gpui::ScrollEvent {
            position: at,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(1600.))),
            ..Default::default()
        });
        frame(cx);
        frame(cx);
        assert!(!view.read_with(cx, |v, _| v.follows_tail()), "the scroll took the reader up the thread");
        let pill = cx.debug_bounds("scroll-to-end-pill").expect("up the thread: the Scroll to end pill");
        assert!(cx.debug_bounds("new-messages").is_none(), "nothing new: not the New messages pill");
        cx.update(|_, cx| {
            view.update(cx, |v, cx| v.push(Item::message(Who::Pilot(Mark::Lead), "11:44", spans("below the fold")), cx))
        });
        frame(cx);
        assert!(cx.debug_bounds("new-messages").is_some() && cx.debug_bounds("scroll-to-end-pill").is_none(), "new content swaps the pills");
        cx.update(|_, cx| view.update(cx, |v, cx| {
            v.new_below = false;
            cx.notify();
        }));
        frame(cx);
        let pill = cx.debug_bounds("scroll-to-end-pill").unwrap_or(pill);
        cx.simulate_mouse_move(pill.center(), None, gpui::Modifiers::none());
        cx.simulate_click(pill.center(), gpui::Modifiers::none());
        frame(cx);
        // Contract change (B1 fluid motion): the pill fades out on the kit's motion and its jump glides down on
        // ease::JUMP, where both were cut in one frame; the motion runs out before what it leaves is read.
        nova_kit::motion::run_out();
        frame(cx);
        frame(cx);
        assert!(view.read_with(cx, |v, _| v.follows_tail()), "the pill lands the reader on the tail");
        assert!(cx.debug_bounds("scroll-to-end-pill").is_none(), "and goes");
    }

    /// Scrolling up minimizes the chat box to its one line: the
    /// two-layer box folds to the one-line pill when the reader scrolls up the thread, and the way back to the end (the
    /// Scroll to end pill here) opens it again. Contract change (the box was too thick; Reason
    /// Machines' and Grokbot's are much thinner): at rest the box is already the one row, so the two layers here are a
    /// draft of two lines. Contract change (every messaging surface but Pilots and DMs takes Reason Machines'
    /// double-lined box): a channel's box rests as the two layers again.
    #[gpui::test]
    fn going_up_the_thread_folds_the_box_and_the_end_opens_it(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(80, false, cx);
        frame(cx);
        frame(cx);
        assert_eq!(f32::from(cx.debug_bounds("composer-site-launch-box").expect("the box").size.height), nova_kit::controls::composer::ONE_LINE_H, "at rest: a channel's two layers");
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| c.set_text("first line\nsecond line", cx));
        frame(cx);
        let height = |cx: &mut VisualTestContext| {
            nova_kit::motion::skip_ahead(nova_kit::motion::spring::GROW.settle * 2);
            frame(cx);
            frame(cx);
            f32::from(cx.debug_bounds("composer-site-launch-box").expect("the box").size.height)
        };
        let open = height(cx);
        assert!(open > nova_kit::controls::composer::PILL_H + 30.0, "on the tail: the two-layer box ({open})");
        let at = cx.update(|_, cx| view.read(cx).list.viewport_bounds().center());
        cx.simulate_event(gpui::ScrollEvent {
            position: at,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(1600.))),
            ..Default::default()
        });
        assert_eq!(height(cx), nova_kit::controls::composer::PILL_H, "up the thread: the one-line pill");
        let pill = cx.debug_bounds("scroll-to-end-pill").expect("the Scroll to end pill");
        cx.simulate_mouse_move(pill.center(), None, gpui::Modifiers::none());
        cx.simulate_click(pill.center(), gpui::Modifiers::none());
        assert_eq!(height(cx), open, "back at the end: the two-layer box again");
    }

    /// The box follows Reason Machines' double-lined one on every messaging surface except Pilots and DMs, and stays
    /// consistent across them:
    /// every chat surface draws the kit's one box, at rest two layers in a coding thread, New and a channel, and the one
    /// row in a Pilot's chat, a person's and a group chat.
    #[gpui::test]
    fn every_chat_box_rests_as_max_chose(cx: &mut TestAppContext) {
        use nova_kit::controls::composer::{ONE_LINE_H, PILL_H};
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let surfaces = [
            (crate::pages::surfaces::SAMPLE_THREAD, true),
            ("new", true),
            ("site-launch", true),
            ("dm:Lead", false),
            ("dm:Priya Shah", false),
            ("dm:group-team", false),
        ];
        for (key, two) in surfaces {
            let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(key), cx));
            frame(vcx);
            frame(vcx);
            let sel: &'static str = Box::leak(format!("composer-{key}-box").into_boxed_str());
            let h = f32::from(vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{key}: the kit's box")).size.height);
            assert_eq!(view.read_with(vcx, |v, _| v.two_layer()), two, "{key}");
            if two {
                assert_eq!(h, ONE_LINE_H, "{key}: two layers at rest");
            } else {
                assert_eq!(h, PILL_H, "{key}: the one row");
            }
        }
    }

    /// The chat box stood left of centre instead of in the middle: a
    /// thread made on New takes its own column for its box, and a box narrower than the column it sits in stands in its
    /// middle.
    #[gpui::test]
    fn a_thread_made_on_new_centres_its_box_on_its_own_column(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::ChatSource::thread(&data::Fixtures, "new"), cx));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        frame(cx);
        view.update(cx, |v, cx| {
            v.composer.update(cx, |c, cx| c.set_column(500., cx));
            v.model.kind = Kind::Channel;
            cx.notify();
        });
        frame(cx);
        frame(cx);
        let want = nova_kit::units::chat_column(false);
        assert_eq!(view.read_with(cx, |v, cx| v.composer.read(cx).column), want, "the thread's own column");
        let (column, boxed) = (cx.debug_bounds("composer-column").expect("the column"), cx.debug_bounds("composer-new-box").expect("the box"));
        assert!((f32::from(boxed.center().x) - f32::from(column.center().x)).abs() < 0.5, "centred on its column: {boxed:?} {column:?}");
        view.update(cx, |v, cx| v.composer.update(cx, |c, cx| c.set_column(500., cx)));
        frame(cx);
        frame(cx);
        let (column, boxed) = (cx.debug_bounds("composer-column").expect("the column"), cx.debug_bounds("composer-new-box").expect("the box"));
        assert!(f32::from(boxed.size.width) < f32::from(column.size.width) - 100.0, "control: the box is narrower than its column");
        assert!((f32::from(boxed.center().x) - f32::from(column.center().x)).abs() < 0.5, "a narrower box stands in its column's middle: {boxed:?} {column:?}");
    }

    /// Motion spec 4.6: a reader up the thread while content streams gets the "New messages" pill,
    /// not a yank to the tail; the pill jumps them to the newest and dismisses itself, and scrolling
    /// back down dismisses it too.
    #[gpui::test]
    fn scrolled_up_streaming_raises_the_new_messages_pill(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(80, false, cx);
        frame(cx);
        frame(cx);
        // On the tail a streamed row lands in view: no pill.
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.push(
                    Item::message(Who::Pilot(Mark::Lead), "11:43", spans("tail one")),
                    cx,
                )
            })
        });
        frame(cx);
        assert!(
            cx.debug_bounds("new-messages").is_none(),
            "on the tail there is nothing to jump to"
        );
        // Up the thread; a streamed row raises the pill and leaves the reader where they are.
        cx.update(|_, cx| {
            view.update(cx, |v, _| {
                v.list.scroll_to(gpui::ListOffset {
                    item_ix: 0,
                    offset_in_item: px(0.),
                })
            })
        });
        frame(cx);
        let top = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| f32::from(view.read(cx).list.scroll_px_offset_for_scrollbar().y))
        };
        let before = top(cx);
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.push(
                    Item::message(Who::Pilot(Mark::Lead), "11:44", spans("below the fold")),
                    cx,
                )
            })
        });
        frame(cx);
        assert!(
            cx.debug_bounds("new-messages").is_some(),
            "new content below a reader up the thread raises the pill"
        );
        assert_eq!(top(cx), before, "auto-scroll stays off until then");
        // A scroll back to the tail dismisses it.
        cx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_to_end()));
        frame(cx);
        // Contract change (B1 fluid motion): the pill fades out on the kit's motion and its jump glides down on
        // ease::JUMP, where both were cut in one frame; the motion runs out before what it leaves is read.
        nova_kit::motion::run_out();
        frame(cx);
        assert!(
            cx.debug_bounds("new-messages").is_none(),
            "caught up: it dismisses itself"
        );
        // Again, then the click path: it jumps to the newest and goes away.
        cx.update(|_, cx| {
            view.update(cx, |v, _| {
                v.list.scroll_to(gpui::ListOffset {
                    item_ix: 0,
                    offset_in_item: px(0.),
                })
            })
        });
        frame(cx);
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.push(
                    Item::message(Who::Pilot(Mark::Lead), "11:45", spans("more below")),
                    cx,
                )
            })
        });
        frame(cx);
        let at = cx
            .debug_bounds("new-messages")
            .expect("the pill is back")
            .center();
        cx.simulate_click(at, gpui::Modifiers::none());
        frame(cx);
        // Contract change (B1 fluid motion): the pill fades out on the kit's motion and its jump glides down on
        // ease::JUMP, where both were cut in one frame; the motion runs out before what it leaves is read.
        nova_kit::motion::run_out();
        frame(cx);
        frame(cx);
        assert!(
            cx.debug_bounds("new-messages").is_none(),
            "the jump dismisses it"
        );
        assert!(
            cx.update(|_, cx| view.read(cx).follows_tail()),
            "back on the tail"
        );
    }

    /// A turn's end leaves a reader up the thread where they are: no yank to the tail, and the rows above the turn keep
    /// their measured heights (the list hears one splice from the first changed row, never a reset). A reader on the
    /// tail stays on it.
    #[gpui::test]
    fn a_turn_end_keeps_a_reader_up_the_thread_in_place(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(120, false, cx);
        frame(cx);
        frame(cx);
        // A live turn: its thinking row, a streamed reply and the reply's split later row (merged at the end).
        let run = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                view.update(cx, |v, cx| {
                    let thinking = Item::Thinking {
                        mark: Mark::Lead,
                        state: MarkState::Thinking,
                        label: "Thinking".into(),
                        subs: vec![],
                    };
                    let task = cx.spawn(async move |_, _| ());
                    assert!(v.turn_move(TurnGo::Start { task, thinking }, cx).is_ok());
                    v.push(Item::message(Who::Pilot(Mark::Lead), "11:44", spans("The reply's head. ")), cx);
                    let mut tail = Item::message(Who::Pilot(Mark::Lead), "11:44", spans("Its later paragraph."));
                    if let Item::Message { id, .. } = &mut tail {
                        *id = Some(i64::MIN);
                    }
                    v.push(tail, cx);
                })
            });
            frame(cx);
        };
        run(cx);
        // About 2000 px up from the tail, a scroll the list measures as it goes.
        cx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_by(px(-2000.))));
        frame(cx);
        let at = cx.update(|_, cx| view.read(cx).list.logical_scroll_top().item_ix);
        let read = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let v = view.read(cx);
                let y = v.list.bounds_for_item(at).map(|b| f32::from(b.top()));
                (v.follows_tail(), v.list.logical_scroll_top().item_ix, y, v.model.items.len())
            })
        };
        let (follows, top, y, n) = read(cx);
        assert!(!follows && top + 20 < n, "the reader is up the thread: row {top} of {n}");
        let y = y.expect("the reader's row is measured");
        cx.update(|_, cx| view.update(cx, |v, cx| v.end_turn(cx)));
        // Before any draw: the rows above the turn keep their measured heights (a reset forgets every one).
        let (_, top, kept, len) = read(cx);
        assert_eq!(len, n - 2, "the thinking row goes and the split reply is one message again");
        assert_eq!(top, at, "the reader's row is still the top one");
        assert!(kept.is_some(), "the rows above the turn's end keep their measured heights");
        frame(cx);
        let (follows, top, after, _) = read(cx);
        assert!(!follows, "a reader up the thread is not taken to the tail");
        assert_eq!(top, at);
        let after = after.expect("the reader's row is drawn");
        assert!((after - y).abs() <= 1.0, "the reader's row stays put: {y} to {after}");
        // On the tail: the turn's end keeps the reader there.
        cx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_to_end()));
        frame(cx);
        run(cx);
        assert!(cx.update(|_, cx| view.read(cx).follows_tail()), "the reader is on the tail");
        cx.update(|_, cx| view.update(cx, |v, cx| v.end_turn(cx)));
        frame(cx);
        frame(cx);
        let (follows, ..) = read(cx);
        assert!(follows, "a reader on the tail stays on it");
        let (pin, count, len) = cx.update(|_, cx| {
            let v = view.read(cx);
            (v.list.logical_scroll_top(), v.list.item_count(), v.model.items.len())
        });
        assert_eq!(count, len, "the list matches the rows");
        assert_eq!((pin.item_ix, f32::from(pin.offset_in_item)), (len, 0.0), "pinned past the newest row");
    }

    /// A reader in the middle of the turn's own long reply stays on the line they read when the turn
    /// ends. The thinking row above them goes and the reply's split later row folds in, yet the reply keeps its place
    /// on screen and the reader keeps their offset in it (within 1 px), where the list once took them to the row
    /// before the turn at offset 0.
    #[gpui::test]
    fn a_turn_end_keeps_a_reader_mid_reply_on_their_line(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(120, false, cx);
        frame(cx);
        frame(cx);
        let head: String = (0..40).map(|i| format!("Paragraph {i} of the reply's head.\n\n")).collect();
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                let thinking = Item::Thinking { mark: Mark::Lead, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] };
                let task = cx.spawn(async move |_, _| ());
                assert!(v.turn_move(TurnGo::Start { task, thinking }, cx).is_ok());
                v.push(Item::message(Who::Pilot(Mark::Lead), "11:44", spans(&head)), cx);
                let mut tail = Item::message(Who::Pilot(Mark::Lead), "11:44", spans("Its later paragraph."));
                if let Item::Message { id, .. } = &mut tail {
                    *id = Some(i64::MIN);
                }
                v.push(tail, cx);
            })
        });
        frame(cx);
        // Rows 0 to 119 are the thread, 120 the thinking row, 121 the reply's head and 122 its later row.
        let reply = 121;
        cx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_to(gpui::ListOffset { item_ix: reply, offset_in_item: px(300.) })));
        frame(cx);
        let read = |ix: usize, cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let v = view.read(cx);
                let top = v.list.logical_scroll_top();
                (top.item_ix, f32::from(top.offset_in_item), v.list.bounds_for_item(ix).map(|b| f32::from(b.top())))
            })
        };
        let (top, offset, y) = read(reply, cx);
        assert_eq!((top, offset), (reply, 300.0), "the reader is 300 px into the reply");
        let y = y.expect("the reply is drawn");
        cx.update(|_, cx| view.update(cx, |v, cx| v.end_turn(cx)));
        frame(cx);
        frame(cx);
        // The thinking row above the reply is gone, so the reply is row 120 now.
        let (top, offset, after) = read(reply - 1, cx);
        assert!(matches!(cx.update(|_, cx| view.read(cx).model.items[reply - 1].clone()), Item::Message { .. }), "row 120 is the reply");
        assert_eq!(top, reply - 1, "the reply is still the top row");
        assert!((offset - 300.0).abs() <= 1.0, "the reader keeps their offset in the reply: 300 to {offset}");
        let after = after.expect("the reply is drawn");
        assert!((after - y).abs() <= 1.0, "the reply stays put on screen: {y} to {after}");
    }

    /// On the setup thread a turn's end reads the thread again (the next step's card comes with it). The
    /// list hears that once, from the first row that changed: a reader up the thread keeps their row, its measured
    /// height and its place on screen, where a reset forgot every height and sent them to the tail.
    #[gpui::test]
    fn a_setup_turn_end_read_again_keeps_a_reader_up_the_thread(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(120, false, cx);
        frame(cx);
        frame(cx);
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                let thinking = Item::Thinking { mark: Mark::Lead, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] };
                let task = cx.spawn(async move |_, _| ());
                assert!(v.turn_move(TurnGo::Start { task, thinking }, cx).is_ok());
                v.push(Item::message(Who::Pilot(Mark::Lead), "11:44", spans("Claude Code is set up.")), cx);
            })
        });
        frame(cx);
        cx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_by(px(-2000.))));
        frame(cx);
        let at = cx.update(|_, cx| view.read(cx).list.logical_scroll_top());
        let read = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let v = view.read(cx);
                let top = v.list.logical_scroll_top();
                (v.follows_tail(), top.item_ix, f32::from(top.offset_in_item), v.list.bounds_for_item(at.item_ix).map(|b| f32::from(b.top())))
            })
        };
        let (follows, _, _, y) = read(cx);
        assert!(!follows && at.item_ix + 20 < 120, "the reader is up the thread: row {}", at.item_ix);
        let y = y.expect("the reader's row is measured");
        // What `end_turn` does on the setup thread, with the store's read standing in: the turn ends, then the thread
        // is read again with the next step's card under the reply. The heights are read in the same update, before the
        // window draws again.
        let kept = cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                let rows = v.end_rows();
                assert!(v.turn_move(TurnGo::End(TurnRest::Done), cx).is_ok());
                super::super::real::merge_tails(&mut v.model.items);
                let mut fresh = v.model.items.clone();
                fresh.push(Item::message(Who::Pilot(Mark::Lead), "11:45", spans("Next, pick a folder to work in.")));
                v.relist(rows, Some(fresh));
                v.list.bounds_for_item(at.item_ix)
            })
        });
        let (_, top, offset, _) = read(cx);
        assert_eq!((top, offset), (at.item_ix, f32::from(at.offset_in_item)), "the reader's row is still the top one");
        assert!(kept.is_some(), "the rows above the turn keep their measured heights (no reset)");
        frame(cx);
        let (follows, top, _, after) = read(cx);
        assert!(!follows, "a reader up the thread is not sent to the tail");
        assert_eq!(top, at.item_ix);
        let after = after.expect("the reader's row is drawn");
        assert!((after - y).abs() <= 1.0, "the reader's row stays put: {y} to {after}");
        let (count, len) = cx.update(|_, cx| (view.read(cx).list.item_count(), view.read(cx).model.items.len()));
        assert_eq!((count, len), (122, 122), "the list matches the rows read again, the card among them");
    }

    /// Ticket 464: the pill does not have to be small — it is taller than a bar
    /// button, and it counts the messages that landed below (a system row is not one). Caught up,
    /// the count goes with it.
    #[gpui::test]
    fn the_new_messages_pill_is_big_and_counts_what_landed(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(80, false, cx);
        frame(cx);
        frame(cx);
        cx.update(|_, cx| {
            view.update(cx, |v, _| {
                v.list.scroll_to(gpui::ListOffset {
                    item_ix: 0,
                    offset_in_item: px(0.),
                })
            })
        });
        frame(cx);
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.push(
                    Item::message(Who::Pilot(Mark::Lead), "11:44", spans("first below")),
                    cx,
                );
                v.push(Item::System("a quiet note".into()), cx);
                v.push(
                    Item::message(Who::Pilot(Mark::Lead), "11:45", spans("second below")),
                    cx,
                );
            })
        });
        frame(cx);
        let pill = cx
            .debug_bounds("new-messages-pill")
            .expect("the pill draws");
        assert!(
            f32::from(pill.size.height) > 30.0,
            "it does not have to be small: {}",
            f32::from(pill.size.height)
        );
        assert!(
            cx.debug_bounds("new-messages-count-2").is_some(),
            "two messages below, the system row is not one"
        );
        cx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_to_end()));
        frame(cx);
        // Contract change (B1 fluid motion): the pill fades out on the kit's motion and its jump glides down on
        // ease::JUMP, where both were cut in one frame; the motion runs out before what it leaves is read.
        nova_kit::motion::run_out();
        frame(cx);
        assert!(
            cx.debug_bounds("new-messages").is_none(),
            "caught up: it dismisses itself"
        );
    }

    /// The person's own send is optimistic (spec 4.6): a 4 px rise over `pop` 120 ms, at its full
    /// size from the first frame so it can be clicked at once; then it draws as any other message.
    #[gpui::test]
    fn a_new_message_rises_into_place(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(3, false, cx);
        let t0 = std::time::Instant::now();
        at(t0, 0);
        frame(cx);
        cx.update(|_, cx| view.update(cx, |v, cx| v.push(Item::message(Who::me(), "11:42", spans("A new one")), cx)));
        let top = |cx: &mut VisualTestContext| cx.debug_bounds("arriving").map(|b| (f32::from(b.origin.y), f32::from(b.size.height)));
        let row = |cx: &mut VisualTestContext| cx.debug_bounds("msg-row-3").map(|b| f32::from(b.origin.y));
        tick(&view, cx);
        let (start, h) = top(cx).expect("it arrives");
        let start_row = row(cx).expect("its row draws");
        assert!(h > 20.0, "at its full height from the first frame: {h}");
        at(t0, 75);
        tick(&view, cx);
        let (mid, _) = top(cx).expect("still arriving");
        assert!(mid < start && start - mid < RISE, "half way it has risen part of the way: {start} to {mid}");
        at(t0, 140);
        tick(&view, cx);
        tick(&view, cx);
        assert_eq!(top(cx), None, "the send settles inside `pop` 120, not the insert's 150");
        assert!(cx.update(|_, cx| view.read(cx).rows.entering.is_empty()), "an ordinary row again");
        let rest = row(cx).expect("the settled row");
        assert!((start_row - rest - SENT_RISE).abs() < 0.6, "the sent rise is 4 px: {start_row} to {rest}");
        motion::set_virtual_now(None);
    }

    /// A Pilot's message rides the `arrive` spring (spec 4.6: about 420 ms, opacity 0, an 8 px
    /// rise): still arriving past a plain insert's 150 ms, on the spring's own curve mid-flight,
    /// settled by its settle time, never more than 4% past its seat.
    #[gpui::test]
    fn an_agent_message_arrives_on_the_spring(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(3, false, cx);
        let t0 = std::time::Instant::now();
        at(t0, 0);
        frame(cx);
        cx.update(|_, cx| view.update(cx, |v, cx| v.push(Item::message(Who::Pilot(Mark::Lead), "11:42", spans("On it.")), cx)));
        let top = |cx: &mut VisualTestContext| cx.debug_bounds("arriving").map(|b| f32::from(b.origin.y));
        tick(&view, cx);
        let start = top(cx).expect("it arrives");
        at(t0, 200);
        tick(&view, cx);
        let mid = top(cx).expect("still arriving at 200 ms, past a plain insert's 150");
        let rest = start - RISE;
        let left = RISE * (1.0 - motion::spring::ARRIVE.at(0.2));
        assert!((mid - rest - left).abs() < 0.8, "the spring's curve mid-flight: {mid} vs {left} above {rest}");
        at(t0, 500);
        tick(&view, cx);
        tick(&view, cx);
        assert_eq!(top(cx), None, "settled by the spring's ~420 ms");
        // The arrive spring itself: rest at both ends, one overshoot of 4% or less (spec 2.2).
        let s = motion::spring::ARRIVE;
        let top_out = (0..=100).map(|i| s.at(i as f32 / 100.0)).fold(0.0f32, f32::max);
        assert!(top_out > 1.0 && top_out <= 1.04, "one overshoot of 4% or less: {top_out}");
        assert!((s.at(-1.0)).abs() < 1e-6 && (s.at(2.0) - 1.0).abs() < 0.01, "rest at both ends");
        motion::set_virtual_now(None);
    }

    /// The model ask came in as a hard pop, with no motion: the card comes in on the
    /// `arrive` spring a Pilot's line rides, and Cancel takes it off as a closed popover goes, fading out where it stood
    /// over `POP_OUT` while taking no pointer; then nothing of it is left.
    #[gpui::test]
    fn the_model_ask_card_springs_in_and_fades_out_where_it_stood(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(3, false, cx);
        let t0 = std::time::Instant::now();
        at(t0, 0);
        frame(cx);
        let card = Item::ModelPick(super::super::turn::card("codex", "Codex", "codex"));
        cx.update(|_, cx| view.update(cx, |v, cx| v.push(card, cx)));
        let ix = view.read_with(cx, |v, _| v.model.items.len() - 1);
        tick(&view, cx);
        assert!(cx.debug_bounds(Box::leak(format!("mp-card-{ix}").into_boxed_str())).is_some(), "control: the card draws");
        at(t0, 200);
        tick(&view, cx);
        assert!(cx.debug_bounds("arriving").is_some(), "still coming in at 200 ms: the spring, not the 150 insert");
        at(t0, 600);
        tick(&view, cx);
        tick(&view, cx);
        assert!(cx.debug_bounds("arriving").is_none(), "settled");
        let stood = cx.debug_bounds(Box::leak(format!("mp-card-{ix}").into_boxed_str())).expect("the card at rest");
        cx.update(|_, cx| view.update(cx, |v, cx| v.cancel_card(ix, cx)));
        assert!(view.read_with(cx, |v, _| !v.model.items.iter().any(|i| matches!(i, Item::ModelPick(_)))), "Cancel took it off the list at once");
        tick(&view, cx);
        assert!(cx.debug_bounds("mp-leaving").is_some(), "it fades out");
        let ghost = cx.debug_bounds(Box::leak(format!("mp-card-{ix}").into_boxed_str())).expect("its card in the fading ghost");
        assert!((ghost.origin.y - stood.origin.y).abs() < gpui::px(1.0) && (ghost.origin.x - stood.origin.x).abs() < gpui::px(1.0) && ghost.size == stood.size, "where it stood: {ghost:?} vs {stood:?}");
        at(t0, 600 + ease::POP_OUT.dur.as_millis() as u64 + 16);
        tick(&view, cx);
        tick(&view, cx);
        assert!(cx.debug_bounds("mp-leaving").is_none(), "gone after POP_OUT");
        motion::set_virtual_now(None);
    }

    /// A row that is not a message (a tool or step row) keeps the `INSERT` 150 insert (spec 4.6's
    /// split rule).
    #[gpui::test]
    fn a_work_row_keeps_the_150_insert(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(3, false, cx);
        let t0 = std::time::Instant::now();
        at(t0, 0);
        frame(cx);
        cx.update(|_, cx| view.update(cx, |v, cx| v.push(Item::Thinking { mark: Mark::Scout, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] }, cx)));
        tick(&view, cx);
        assert!(cx.debug_bounds("arriving").is_some(), "it inserts");
        at(t0, 170);
        tick(&view, cx);
        tick(&view, cx);
        assert!(cx.debug_bounds("arriving").is_none(), "settled at the insert's 150 ms");
        motion::set_virtual_now(None);
    }

    /// Reduced motion: no rise at all, just the short `pop` fade (spec 6).
    #[gpui::test]
    fn arrivals_fade_without_moving_under_reduced_motion(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let (view, cx) = thread_of(3, false, cx);
        let t0 = std::time::Instant::now();
        at(t0, 0);
        frame(cx);
        cx.update(|_, cx| view.update(cx, |v, cx| v.push(Item::message(Who::Pilot(Mark::Lead), "11:42", spans("On it.")), cx)));
        let top = |cx: &mut VisualTestContext| cx.debug_bounds("arriving").map(|b| f32::from(b.origin.y));
        tick(&view, cx);
        let start = top(cx).expect("it arrives");
        tick(&view, cx);
        let again = top(cx).expect("still fading in");
        assert_eq!(again, start, "nothing moves under reduced motion");
        at(t0, 200);
        tick(&view, cx);
        tick(&view, cx);
        assert_eq!(top(cx), None, "settled by the short fade");
        cx.update(|_, cx| cx.set_reduce_motion(false));
        motion::set_virtual_now(None);
    }

    /// An empty thread's state reveals itself on the same `arrive` spring (spec 4.6's empty-state
    /// reveal), then draws as plain content.
    #[gpui::test]
    fn an_empty_thread_reveals_its_state_on_the_spring(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(0, false, cx);
        let t0 = std::time::Instant::now();
        at(t0, 0);
        frame(cx);
        assert!(cx.debug_bounds("arriving").is_some(), "the empty state reveals itself");
        at(t0, 200);
        tick(&view, cx);
        assert!(cx.debug_bounds("arriving").is_some(), "still revealing at 200 ms");
        at(t0, 500);
        tick(&view, cx);
        tick(&view, cx);
        assert!(cx.debug_bounds("arriving").is_none(), "then it is plain content");
        motion::set_virtual_now(None);
    }

    #[gpui::test]
    fn a_tray_over_a_docked_card_is_a_card_and_tucks_only_under_the_chat_box(cx: &mut TestAppContext) {
        // Orchestrator, Nov 24 2026 (after Coding thread 2's decision): a tray tucks its 20 px foot only under the chat
        // box. Over a docked question it is a card of the stack: its own height, the stack's 8 gap over the card, the
        // card's width and edges, and the thread's rows end above the taller stack.
        // Contract change: only a Pilot chat and a coding thread dock a question, so this is a coding
        // thread; the docked card is the Ask tray, flush on the chat box, so the stack grows by its rise and one gap.
        let (view, cx) = thread_of(3, true, cx);
        let t0 = std::time::Instant::now();
        at(t0, 0);
        view.update(cx, |v, cx| {
            v.coding = true;
            cx.notify();
        });
        frame(cx);
        // A coding thread's queue is ghost bubbles, so the tray settles to its goal bar first.
        at(t0, 2000);
        tick(&view, cx);
        tick(&view, cx);
        let at = |cx: &mut VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
        let stack = |cx: &mut VisualTestContext| cx.update(|_, cx| view.update(cx, |v, cx| v.stack_height(cx)));
        let own = |cx: &mut VisualTestContext| cx.update(|_, cx| tray::visible_height(&view.read(cx).shown_goal().unwrap(), false, false, false));
        // The control: no card, so the tray's box is its height and the 20 foot under the chat box.
        assert!(cx.debug_bounds("question-dock").is_none());
        let (alone, alone_stack, tucked) = (at(cx, "composer-column").size.height, stack(cx), at(cx, "tray-box"));
        assert!((f32::from(tucked.size.height) - own(cx) - tray::OVERLAP).abs() < 0.5, "under the chat box it keeps its foot: {tucked:?}");
        view.update(cx, |v, cx| {
            let mut items = v.model.items.clone();
            items.extend(data::items_106().into_iter().skip(1));
            v.set_items(items);
            cx.notify();
        });
        frame(cx);
        let (tray, dock, column) = (at(cx, "tray-box"), at(cx, "question-dock"), at(cx, "composer-column"));
        assert!((f32::from(tray.size.height) - own(cx)).abs() < 0.5, "over a card it has no foot: {tray:?}");
        assert!((f32::from(dock.top() - tray.bottom()) - items::DOCK_GAP).abs() < 0.5, "the stack's gap over the card: {tray:?} {dock:?}");
        assert!(tray.left() == dock.left() && tray.size.width == dock.size.width, "one width, one edge: {tray:?} {dock:?}");
        let grew = f32::from(column.size.height - alone);
        let want = items::dock_height(3) + items::DOCK_GAP;
        assert!((grew - want).abs() < 0.5, "the column grows by the tray's rise and the gap over it: {grew} against {want}");
        let rows = stack(cx) - alone_stack;
        assert!((rows - want).abs() < 0.5, "the rows end above the taller stack: {rows}");
        motion::set_virtual_now(None);
    }

    #[gpui::test]
    fn the_goal_tray_is_the_composers_width_and_attached(cx: &mut TestAppContext) {
        // The goal card popped out; it is as wide as the composer, its fill runs into the
        // composer's rounded corners (the overlap covers the radius), and its whole row opens it.
        let (_view, cx) = thread_of(3, true, cx);
        frame(cx);
        let tray = cx.debug_bounds("tray-box").expect("the tray draws");
        let column = cx
            .debug_bounds("composer-column")
            .expect("the composer column");
        assert!(
            (tray.size.width - column.size.width).abs() < px(0.5),
            "{tray:?} against {column:?}"
        );
        const { assert!(
            tray::OVERLAP >= 20.0,
            "the composer's corners sit on the tray's fill"
        ) };
        let row = cx.debug_bounds("tray-row").expect("the row");
        assert_eq!(
            row.size.width, tray.size.width,
            "the whole row is the click target"
        );
    }

    /// The draft's `[[...]]` references draw as chips inside the composer's text (kit text-area atoms), not in a strip
    /// above it: the list does not rise for them; a chip's x takes its token out of the draft, wherever typing has
    /// moved it; the draft keeps the tokens for the send.
    #[gpui::test]
    fn the_drafts_references_show_as_chips_inside_the_composer(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(3, false, cx);
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        let area = composer.read_with(cx, |c, _| c.area.clone());
        frame(cx);
        let before = cx.debug_bounds("msg-row-2").expect("the last message");
        area.update(cx, |a, cx| {
            a.set_text("Compare [[+checklist.csv]] with [[Research]] ", cx)
        });
        frame(cx);
        assert!(
            cx.debug_bounds("draft-refs").is_none(),
            "no strip above the composer"
        );
        let column = cx
            .debug_bounds("composer-column")
            .expect("the composer column");
        let (a, b) = (
            cx.debug_bounds("text-atom-0").expect("the file's chip"),
            cx.debug_bounds("text-atom-1").expect("the tool's chip"),
        );
        assert!(
            cx.debug_bounds("text-atom-2").is_none(),
            "one chip per reference"
        );
        assert!(
            column.contains(&a.center()) && column.contains(&b.center()),
            "in the composer's field: {a:?} {b:?} {column:?}"
        );
        assert!(
            a.right() < b.left() && (a.center().y - b.center().y).abs() < px(1.),
            "in the text's order, on its line"
        );
        let last = cx.debug_bounds("msg-row-2").expect("the last message");
        assert_eq!(
            last.bottom(),
            before.bottom(),
            "the list does not rise for the references"
        );
        area.update(cx, |a, cx| a.set_text(format!("Now: {}", a.text()), cx));
        frame(cx);
        // The longer draft grows the one row (at rest it is as thin as Reason Machines' and Grokbot's) into the two layers on the spring; the chip
        // is pressed where it rests.
        nova_kit::motion::skip_ahead(nova_kit::motion::spring::GROW.settle * 2);
        frame(cx);
        frame(cx);
        let x = cx
            .debug_bounds("text-atom-x-0")
            .expect("the first chip's x");
        cx.simulate_click(x.center(), gpui::Modifiers::none());
        assert_eq!(
            area.read_with(cx, |a, _| a.text().to_string()),
            "Now: Compare with [[Research]] "
        );
        frame(cx);
        assert!(cx.debug_bounds("text-atom-1").is_none(), "one chip left");
    }

    #[gpui::test]
    fn a_mark_on_the_goal_tray_paints_its_eyes_against_the_trays_fill(cx: &mut TestAppContext) {
        // A Pilot's mark on a fill reads its eyes against that fill, not the page.
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (_view, cx) = cx.add_window_view(move |_, cx| {
            let mut v = ThreadView::new(data::source(cx).thread("site-launch"), cx);
            let mut g = data::launch_goal();
            g.steps[0].face = nova_kit::controls::composer::Face::Mark(Mark::Scout);
            v.model.goal = Some(g);
            // Contract change: a channel draws no goal bar, so the goal stands on a chat of turns.
            v.turns = true;
            v.tray_open = true;
            v
        });
        super::items::DRAWN_ON.with(|d| d.borrow_mut().clear());
        frame(cx);
        let t = cx.update(|_, cx| cx.theme().clone());
        let drawn = super::items::DRAWN_ON.with(|d| d.borrow().clone());
        assert!(
            drawn.contains(&(Mark::Scout, t.fill_tray)),
            "Scout's step face sits on the tray's fill: {drawn:?}"
        );
        assert!(
            !drawn.iter().any(|(m, s)| *m == Mark::Scout && *s == t.bg),
            "never against the page: {drawn:?}"
        );
    }

    /// The goal tray eases open and closed over 200 ms (README: it rises from the composer), keeping its open layout
    /// while it closes, and rests at each end.
    #[gpui::test]
    fn the_goal_tray_eases_open_and_closed(cx: &mut TestAppContext) {
        let t0 = std::time::Instant::now();
        at(t0, 0);
        let (view, cx) = thread_of(3, true, cx);
        frame(cx);
        // Contract change: the goal stands on a chat of turns, whose messages that wait are ghosts
        // in the chat, so the tray's height counts no chip.
        let mut g = data::launch_goal();
        g.queue.clear();
        let (closed, open) = (tray::visible_height(&g, false, false, false), tray::visible_height(&g, true, false, false));
        let tray_h = |cx: &mut VisualTestContext| cx.update(|_, cx| view.read(cx).rows.tray.map(|t| (t.value(), t.active())));
        assert_eq!(tray_h(cx), Some((closed, false)), "a goal there when the thread opens is drawn at rest");
        cx.update(|_, cx| view.update(cx, |v, cx| v.toggle_tray(cx)));
        tick(&view, cx);
        at(t0, 100);
        tick(&view, cx);
        let (h, moving) = tray_h(cx).unwrap();
        assert!(moving && h > closed && h < open, "opening: {h} between {closed} and {open}");
        at(t0, 300);
        tick(&view, cx);
        assert_eq!(tray_h(cx), Some((open, false)));
        cx.update(|_, cx| view.update(cx, |v, cx| v.toggle_tray(cx)));
        tick(&view, cx);
        at(t0, 400);
        tick(&view, cx);
        let (h, open_layout) = cx.update(|_, cx| view.read(cx).tray_now()).unwrap();
        assert!(h > closed && h < open && open_layout, "closing keeps the open layout until it is down: {h}");
        at(t0, 600);
        tick(&view, cx);
        assert_eq!(tray_h(cx), Some((closed, false)));
        motion::set_virtual_now(None);
    }

    /// Audit r2 #54: the goal tray opens upward over the thread, so the thread never moves. Its scroll offset and every
    /// drawn row's place stay the same mid-tween and at rest, across the tray's open and close.
    /// Contract change (j4c; was "sessions never moves the thread" too): sub-threads open as a pane beside
    /// the channel, no longer a tray over it. Since the Nov 26 review every box keeps the one foot, so the pane's box
    /// and the channel's already stand on one line and opening the pane moves nothing either (the thread rose by the
    /// two feet's difference before).
    #[gpui::test]
    fn opening_a_tray_never_moves_the_thread(cx: &mut TestAppContext) {
        let t0 = std::time::Instant::now();
        at(t0, 0);
        let (view, cx) = thread_of(30, true, cx);
        cx.update(|_, cx| {
            view.update(cx, |v, _| {
                let mut items = v.model.items.clone();
                for (i, task) in ["Fix signup", "Write the docs"].into_iter().enumerate() {
                    items.push(data::spawned_item(Mark::Scout, Mark::Shipper, task, Some(40 + i as i64), Some(nova_shell::SessionStatus::Working), None));
                }
                v.set_items(items);
            })
        });
        frame(cx);
        frame(cx);
        let n = cx.update(|_, cx| view.read(cx).model.items.len());
        // Each drawn row's place on screen (a probe of the rows the frame drew), and the list's scroll offset.
        let place = |cx: &mut VisualTestContext| {
            let rows: Vec<_> = (0..n).map(|i| cx.debug_bounds(Box::leak(format!("msg-row-{i}").into_boxed_str())).map(|b| (f32::from(b.top()), f32::from(b.size.height)))).collect();
            (cx.update(|_, cx| f32::from(view.read(cx).list.scroll_px_offset_for_scrollbar().y)), rows)
        };
        let rest = place(cx);
        assert!(rest.1.iter().filter(|r| r.is_some()).count() > 3, "the thread draws its rows: {:?}", rest.1);
        let lifted = rest.clone();
        let mut ms = 0;
        let mut pane = false;
        let mut toggle = |which: &str, cx: &mut VisualTestContext, ms: &mut u64| {
            cx.update(|_, cx| view.update(cx, |v, cx| if which == "tray" { v.toggle_tray(cx) } else { v.toggle_sessions(cx) }));
            pane ^= which == "sessions";
            for step in [0, 60, 120, 400] {
                at(t0, *ms + step);
                tick(&view, cx);
                assert_eq!(place(cx), if pane { lifted.clone() } else { rest.clone() }, "{which} at {step} ms moved the thread");
            }
            *ms += 1000;
        };
        for which in ["sessions", "sessions", "tray", "tray"] {
            toggle(which, cx, &mut ms);
        }
        motion::set_virtual_now(None);
    }

    /// 486: the turn's lifecycle is one machine (`turn_move`). Every legal move keeps the task,
    /// the composer's stop pill, the thinking row and the Pilot's mark in agreement; every move
    /// the machine does not know is refused and changes nothing - no orphan thinking row, no stuck
    /// running flag.
    #[gpui::test]
    fn the_turn_lifecycle_moves_as_one_and_refuses_what_it_does_not_know(cx: &mut TestAppContext) {
        cx.update(nova_kit::init);
        let (view, cx) =
            cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("dm:Scout"), cx));
        let thinking = |label: &str| Item::Thinking {
            mark: Mark::Scout,
            state: MarkState::Thinking,
            label: label.into(),
            subs: vec![],
        };
        // The machine's invariant: the task, the stop pill and the thinking row always agree.
        let agree = |v: &ThreadView, cx: &App| {
            let running = v.turn.is_running();
            assert_eq!(
                running,
                v.composer.read(cx).running(),
                "the stop pill follows the task"
            );
            assert_eq!(
                running,
                v.model
                    .items
                    .iter()
                    .any(|i| matches!(i, Item::Thinking { .. })),
                "the thinking row follows the task: {:?}",
                v.model.items
            );
        };
        view.read_with(cx, |v, cx| {
            assert!(v.turn.is_idle());
            agree(v, cx);
        });
        // Idle -> Running: the thinking row rides the tail, the pill is up, the mark thinks.
        view.update(cx, |v, cx| {
            v.start_turn(Mark::Scout, "draft it".into(), cx);
            agree(v, cx);
            assert!(matches!(v.model.items.last(), Some(Item::Thinking { .. })));
            assert_eq!(
                v.model.pilot.as_ref().map(|c| c.1),
                Some(MarkState::Thinking)
            );
            // Running -> Running is refused and changes nothing (no second thinking row).
            let refused = v.turn_move(
                TurnGo::Start {
                    task: cx.spawn(async move |_, _| ()),
                    thinking: thinking("Thinking"),
                },
                cx,
            );
            assert_eq!(refused, Err("a turn is already running"));
            assert_eq!(
                v.model
                    .items
                    .iter()
                    .filter(|i| matches!(i, Item::Thinking { .. }))
                    .count(),
                1
            );
            agree(v, cx);
        });
        // Running -> Idle, finished: the reply takes the thinking row's place.
        view.update(cx, |v, cx| {
            v.finish_turn(Mark::Scout, cx);
            agree(v, cx);
            assert!(
                !v.model
                    .items
                    .iter()
                    .any(|i| matches!(i, Item::Thinking { .. })),
                "no orphan thinking row"
            );
            assert_eq!(
                v.model.pilot.as_ref().map(|c| c.1),
                Some(MarkState::Working)
            );
            // A rest with nothing running is refused and changes nothing.
            assert_eq!(
                v.turn_move(TurnGo::End(TurnRest::Stopped), cx),
                Err("no turn is running")
            );
            assert_eq!(
                v.turn_move(TurnGo::End(TurnRest::Done), cx),
                Err("no turn is running")
            );
            agree(v, cx);
        });
        // Running -> Idle, stopped: the row goes where it stands, running steps settle (a folded
        // activity's closing line keeps no live dot), and the Pilot idles.
        view.update(cx, |v, cx| {
            v.push(
                Item::Activity {
                    mark: Mark::Scout,
                    verb: "worked".into(),
                    duration: "2s".into(),
                    steps: vec![Step {
                        glyph: "read",
                        text: "Read About".into(),
                        meta: None,
                        running: true,
                        failed: false,
                        opens: None,
                        call: None,
                    }],
                    closing: Some(("Done.".into(), None)),
                    collapsed: true,
                    turn: None,
                },
                cx,
            );
            v.start_turn(Mark::Scout, "again".into(), cx);
            v.stop_turn(cx);
            agree(v, cx);
            let Some(Item::Activity { steps, closing, .. }) = v
                .model
                .items
                .iter()
                .find(|i| matches!(i, Item::Activity { .. }))
            else {
                panic!("the activity row stands")
            };
            assert!(
                !steps.iter().any(|s| s.running),
                "a stopped turn leaves no running step"
            );
            assert!(closing.is_some(), "the card's closing line stands");
            assert_eq!(v.model.pilot.as_ref().map(|c| c.1), Some(MarkState::Idle));
        });
        // A thinking row no task owns (staged rows, a lost task): a start over it is refused, and a
        // rest still takes it down through the same move.
        view.update(cx, |v, cx| {
            v.push(thinking("Thinking"), cx);
            let refused = v.turn_move(
                TurnGo::Start {
                    task: cx.spawn(async move |_, _| ()),
                    thinking: thinking("Thinking"),
                },
                cx,
            );
            assert_eq!(refused, Err("a turn is already running"));
            assert!(v.turn_move(TurnGo::End(TurnRest::Stopped), cx).is_ok());
            agree(v, cx);
        });
    }

    /// A thread at its tail draws no bottom veil at all, so the last bubble keeps its
    /// ink. Once the reader is up the thread the fade is one short step (12), just above the box.
    #[gpui::test]
    fn the_bottom_fade_waits_until_the_reader_is_up_the_thread(cx: &mut TestAppContext) {
        assert_eq!(BOTTOM_FADE, nova_kit::units::sp_6, "one short step, a token");
        let (view, cx) = thread_of(6, false, cx);
        for _ in 0..4 {
            frame(cx);
        }
        assert!(cx.debug_bounds("chat-bottom-fade").is_none(), "at rest there is no bottom veil");
        view.update(cx, |v, _| v.forced.scroll_end = true);
        for _ in 0..4 {
            frame(cx);
        }
        let fade = cx.debug_bounds("chat-bottom-fade").expect("scrolled up, the fade");
        // Contract change ("Scroll to end" sat on the words; was the token tall): scrolled up
        // with that pill out, the fade spans the pill's band and the token's step (a fade, no solid foot).
        let band = ThreadView::stack_gap() + nova_kit::units::sp_4 + SCROLL_PILL_H;
        assert_eq!(f32::from(fade.size.height), band + BOTTOM_FADE, "scrolled up it covers the pill's band and the token: {fade:?}");
        assert!(BOTTOM_FADE - ThreadView::stack_gap() <= nova_kit::units::sp_1, "and dims at most 2 px of the last bubble");
    }

    /// The "Scroll to end" pill, measured on the newest words. Contract change: the solid band under the pill cut the
    /// words off as a fixed strip; the pill floats on its own surface in the fade, with no solid band of the page's fill
    /// under it.
    #[gpui::test]
    fn a_reader_up_the_thread_sees_the_pill_float_in_the_fade(cx: &mut TestAppContext) {
        let (view, cx) = thread_of(80, false, cx);
        frame(cx);
        frame(cx);
        // A wheel up the thread, as the reader scrolls.
        let at = cx.update(|_, cx| view.read(cx).list.viewport_bounds().center());
        cx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(1600.))), ..Default::default() });
        frame(cx);
        frame(cx);
        assert!(view.read_with(cx, |v, _| v.scrolled_up), "scrolled up for real");
        let pill = cx.debug_bounds("scroll-to-end-pill").expect("the pill");
        assert!(cx.debug_bounds("chat-bottom-solid").is_none(), "no solid band under the pill");
        let fade = cx.debug_bounds("chat-bottom-fade").expect("the fade");
        assert!(fade.top() <= pill.top() && fade.bottom() >= pill.bottom(), "the pill floats in the fade: {pill:?} {fade:?}");
    }

    /// Contract change (was 10 at rest and 24 over a tray): the talk ends 24 over the
    /// box everywhere, so the fade fits in that air.
    #[test]
    fn resting_bubbles_sit_close_to_the_composer_with_a_soft_scrolled_fade() {
        assert_eq!(ThreadView::stack_gap(), nova_kit::units::sp_12, "the talk ends the kit's gap over the composer, tray or not");
        assert!(BOTTOM_FADE < ThreadView::stack_gap(), "at rest the fade lies in the air over the box, never on the last bubble");
    }
}
