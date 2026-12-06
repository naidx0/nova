//! The pill composer as a working control (COMPONENTS C "Pill composer", 101 to 114).
//!
//! A [`TextArea`] in the pill: Enter sends, Shift+Enter breaks the line; past one line (or with a
//! line break) the pill becomes the grown box (radius 20, chip row, up to 6 lines, then scrolls)
//! and returns to the pill when the text fits again. The "+" opens the Add menu and the model chip
//! the app's one model selector (both through hooks, on the overlay layer), the mic the recording
//! bar (109). Typing `@` lists pilots and people; typing `/`
//! at the start lists commands with `/btw` first. Up and Down move through an open list, Enter or
//! Tab picks, Escape closes. Attachments (111) show as chips with a file type badge.
//!
//! The owner subscribes to [`ComposerEvent`]: what to send, which command ran, model changes.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    anchored, deferred, div, point, px, Anchor, AnyElement, App, AppContext, Context, Entity, EventEmitter, FocusHandle,
    Focusable, Font, FontStyle, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, PathPromptOptions,
    Render, SharedString, StatefulInteractiveElement, Styled, Subscription, TextRun, Window,
};


use super::hover::{fade_listener, hover_mix, hover_state, mix};
use super::menu::{menu_divider, menu_label, menu_row};
use super::pick_list::{self, pick_list, Pick, PickRow, PickState};
use super::surface::popover;
use super::tags::file_badge;
use super::text_area::{self, AreaStyle, TextArea, TextAreaEvent};
use crate::icons::{icon, Mark};
use crate::motion;
use crate::motion::present::{self, Appear};
use crate::theme::ActiveTheme;
use crate::typeface::{label, mono, ui_features, Role, UI};
use crate::units::{CHAT_COLUMN, radius, sp_2, sp_3, sp_4, sp_5, sp_6, sp_8, u};

/// Someone `@` can bring in.
#[derive(Clone, Debug, PartialEq)]
pub struct Mention {
    pub name: SharedString,
    /// Right hint: "Pilot", "Working", "Design".
    pub hint: SharedString,
    pub face: Face,
    /// A bot's provider ("claude", "codex"); empty on people and channel calls. Drives the
    /// bot-before-person tie-break and the provider chip on a shared handle (372).
    pub provider: SharedString,
    /// The owner's name on someone else's bot; the owner chip on a shared handle. Empty on your own.
    pub owner: SharedString,
    /// A quiet word after the name (Grok Bot's picker): "Every Friday", "connected", "needs auth", "2 Bots". Empty for none.
    pub detail: SharedString,
    /// What a pick puts in the draft instead of `@name ` (a plugin's or skill's chip token). `None` writes `@name `.
    pub insert: Option<SharedString>,
}

impl Mention {
    /// A bot (`provider` names it) or a person/call (empty).
    pub fn bot(&self) -> bool {
        !self.provider.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Face {
    Mark(Mark),
    Person { initials: SharedString, fill: u32 },
    Icon(&'static str),
    /// One of the person's linked computers: the computer's tile, and while it is online the sidebar's small dot in green
    /// on the row's right (online is just a green status dot).
    Device { online: bool },
}

/// Where a row of the `/` list comes from (T14): the person's skills, then the workspace's commands, then the
/// built-in slash entries, then the thread's agent's own commands (sent to it as written).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CommandKind {
    Skill,
    Command,
    #[default]
    Slash,
    Agent,
}

impl CommandKind {
    /// The label on the row's right.
    pub fn label(self) -> &'static str {
        match self {
            CommandKind::Skill => "Skill",
            CommandKind::Command => "Command",
            CommandKind::Slash => "Slash",
            CommandKind::Agent => "Agent",
        }
    }
}

/// A `/` command: "/btw" "Ask a side question".
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub name: SharedString,
    pub description: SharedString,
    /// Runs on pick without waiting for text ("/stop").
    pub immediate: bool,
    pub kind: CommandKind,
    /// What a pick puts in the text instead of the name (a skill's inline token).
    pub insert: Option<SharedString>,
}

/// `@` matches: the catalogue's order, with a bot ahead of a person on the same handle (372:
/// "a person and a bot sharing a handle offer the bot first").
pub fn mention_matches(mentions: &[Mention], query: &str) -> Vec<Mention> {
    let q = query.to_lowercase();
    let mut out: Vec<Mention> = mentions
        .iter()
        .filter(|m| {
            let n = m.name.to_lowercase();
            n.contains(&q)
                || n.replace(' ', "-").contains(&q)
                || (q.len() >= 3 && m.hint.to_lowercase().contains(&q))
        })
        .cloned()
        .collect();
    out.sort_by(|a, b| {
        let tie = a.name.eq_ignore_ascii_case(&b.name);
        match (tie, a.bot(), b.bot()) {
            (true, false, true) => std::cmp::Ordering::Greater,
            (true, true, false) => std::cmp::Ordering::Less,
            _ => std::cmp::Ordering::Equal,
        }
    });
    out
}

/// More than one row claims this handle: the picker chips provider and owner on every one so a pick
/// is never a guess (372).
pub fn ambiguous(mentions: &[Mention], name: &str) -> bool {
    mentions.iter().filter(|m| m.name.eq_ignore_ascii_case(name)).count() > 1
}

/// Whether `query` is a (case-insensitive) subsequence of `name`: "pl" finds "plan" and "pull-list".
pub fn fuzzy(query: &str, name: &str) -> bool {
    let mut hay = name.trim_start_matches('/').chars().flat_map(char::to_lowercase);
    query.trim_start_matches('/').chars().flat_map(char::to_lowercase).all(|q| hay.any(|h| h == q))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    pub name: SharedString,
    /// The file on disk, when it came from the file dialog (a turn reads it there).
    pub path: Option<std::path::PathBuf>,
}

impl Attachment {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self { name: name.into(), path: None }
    }
    /// "PDF", "PNG", "CSV" from the extension.
    pub fn kind(&self) -> SharedString {
        self.name.rsplit_once('.').map(|(_, e)| e.to_uppercase()).unwrap_or_else(|| "FILE".into()).into()
    }
}

/// Reads the "/" list again each time the slash menu opens, with the title of its agent's group.
pub type FreshCommands = std::rc::Rc<dyn Fn(&mut gpui::App) -> (Rc<Vec<Command>>, SharedString)>;

/// Reads the "@" list again each time the mention menu opens.
pub type FreshMentions = std::rc::Rc<dyn Fn(&mut gpui::App) -> Rc<Vec<Mention>>>;

/// The person's own earlier prompts in this conversation, oldest first: read on the keypress, never per render.
pub type PromptHistory = Rc<dyn Fn(&mut gpui::App) -> Vec<String>>;

/// Where Up/Down has walked the prompt history to: the entry and the text it put in the box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recalled {
    pub index: usize,
    pub text: String,
}

/// One step through the prompt history, after T3 Code's `stepComposerPromptHistory` (MIT, T3 Tools Inc.). Up
/// (`back`) recalls the newest prompt from an empty box, then each earlier one; once the recalled text is edited, or
/// the box holds something of the person's own, Up is a plain caret move (None). Down walks forward from a recalled
/// prompt and past the newest leaves the box empty. The new position and the text to put in the box.
pub fn step_history(entries: &[String], at: Option<&Recalled>, current: &str, back: bool) -> Option<(Option<Recalled>, String)> {
    let active = at.filter(|r| r.text == current && entries.get(r.index) == Some(&r.text)).map(|r| r.index);
    let take = |i: usize| entries.get(i).map(|t| (Some(Recalled { index: i, text: t.clone() }), t.clone()));
    if back {
        return match active {
            None if !current.is_empty() => None,
            None => entries.len().checked_sub(1).and_then(take),
            Some(i) => i.checked_sub(1).and_then(take),
        };
    }
    let i = active?;
    take(i + 1).or(Some((None, String::new())))
}

#[derive(Clone)]
pub struct ComposerConfig {
    pub placeholder: SharedString,
    pub model_icon: &'static str,
    pub model: SharedString,
    pub mentions: Rc<Vec<Mention>>,
    pub commands: Rc<Vec<Command>>,
}

/// How full a thread's context window is, as its agent last said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextUse {
    pub used: u64,
    pub window: u64,
}

impl ContextUse {
    pub fn of(v: &serde_json::Value) -> Option<ContextUse> {
        let (used, window) = (v["context_tokens"].as_u64()?, v["context_window"].as_u64()?);
        (v["type"] == "usage" && used > 0 && window > 0).then_some(ContextUse { used, window })
    }

    pub fn share(self) -> f32 {
        (self.used as f32 / self.window as f32).clamp(0.0, 1.0)
    }

    pub fn percent(self) -> u32 {
        (self.share() * 100.0).round() as u32
    }

    pub fn figure(self) -> String {
        format!("{}%", self.percent())
    }

    pub fn words(self) -> String {
        format!("{} full, {} of {} tokens", self.figure(), grouped(self.used as usize), grouped(self.window as usize))
    }

    pub fn short(self) -> String {
        format!("{} / {}", tokens(self.used), tokens(self.window))
    }
}

pub fn tokens(n: u64) -> String {
    let (v, unit) = if n >= 1_000_000 { (n as f64 / 1_000_000.0, "m") } else if n >= 1_000 { (n as f64 / 1_000.0, "k") } else { return n.to_string() };
    let one = (v * 10.0).round() / 10.0;
    if v >= 100.0 || one.fract() == 0.0 { format!("{}{unit}", v.round()) } else { format!("{one}{unit}") }
}

pub const CONTEXT_WARN: f32 = 0.75;
pub const CONTEXT_HIGH: f32 = 0.90;

pub fn context_tone(share: f32, t: &crate::Theme) -> Hsla {
    mix(t.text3, t.warn, (share - CONTEXT_WARN) / (CONTEXT_HIGH - CONTEXT_WARN))
}

#[derive(Clone, Debug, PartialEq)]
pub enum ComposerEvent {
    Send { text: String, attachments: Vec<Attachment> },
    /// Cmd+Enter while a turn runs: the message goes in now and stops the turn, instead of waiting in the queue.
    Steer { text: String, attachments: Vec<Attachment> },
    /// A command with its argument: "/btw" + the side question.
    Command { name: SharedString, arg: String },
    /// The recording bar's send.
    Voice { seconds: u32 },
    /// The send button while a turn runs and the text is empty.
    Stop,
    /// "Set a goal" in the Add menu, with the text typed so far.
    SetGoal(String),
    /// `ids`: the picked row's agent and model id, when the menu knows them (1102); `None` maps `model` by its name.
    ModelPicked { model: SharedString, effort: usize, ids: Option<(String, String)> },
    /// A send was refused for length, or the draft's overage changed while the refusal shows: the characters over
    /// [`MAX_PROMPT_CHARS`], `None` once it fits. Only a change is sent, so typing in a draft that fits builds nothing.
    TooLong(Option<usize>),
}

/// The most a turn carries (T3 Code's `PROVIDER_SEND_TURN_MAX_INPUT_CHARS`, MIT, T3 Tools Inc.): a longer prompt is
/// refused at send with a line saying by how much, before the provider fails it as "prompt is too long".
pub const MAX_PROMPT_CHARS: usize = 120_000;

/// How many characters `text` (trimmed, as it would be sent) runs over [`MAX_PROMPT_CHARS`]; `None` when it fits.
pub fn prompt_excess(text: &str) -> Option<usize> {
    let n = text.trim().chars().count();
    (n > MAX_PROMPT_CHARS).then(|| n - MAX_PROMPT_CHARS)
}

/// `n` with thousands separators: 120000 reads "120,000".
pub fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// The refusal's words (T3 Code's): "Prompt is 1,204 characters over the 120,000-character limit. Shorten or split it
/// before sending."
pub fn too_long_line(excess: usize) -> String {
    format!(
        "Prompt is {} character{} over the {}-character limit. Shorten or split it before sending.",
        grouped(excess),
        if excess == 1 { "" } else { "s" },
        grouped(MAX_PROMPT_CHARS)
    )
}

/// What the text before the caret asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// `@query` starting at byte `start`.
    Mention { start: usize, query: String },
    /// `/query` at the start of the text.
    Slash { query: String },
}

/// The trigger at `cursor` in `text`, if any (pure, tested).
pub fn trigger(text: &str, cursor: usize) -> Option<Trigger> {
    let cursor = cursor.min(text.len());
    let before = &text[..cursor];
    let token_start = before.rfind(char::is_whitespace).map(|i| i + before[i..].chars().next().map_or(1, |c| c.len_utf8())).unwrap_or(0);
    let token = &before[token_start..];
    if let Some(q) = token.strip_prefix('@') {
        return Some(Trigger::Mention { start: token_start, query: q.to_string() });
    }
    if token_start == 0 {
        if let Some(q) = token.strip_prefix('/') {
            return Some(Trigger::Slash { query: q.to_string() });
        }
    }
    None
}

/// A known command at the start of `text` and its argument ("/btw why?" -> ("/btw", "why?")).
pub fn split_command<'a>(text: &'a str, commands: &[Command]) -> Option<(SharedString, &'a str)> {
    let t = text.trim_start();
    let (head, rest) = t.split_once(char::is_whitespace).unwrap_or((t, ""));
    commands.iter().filter(|c| c.kind == CommandKind::Slash).find(|c| c.name.as_ref() == head).map(|c| (c.name.clone(), rest.trim()))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    None,
    Add,
    Mention { start: usize, query: String },
    Slash { query: String },
}

/// The send axis (docs/design/state-machines.md #7): what the composer's send control does. One
/// field owns it and [`mode_move`] is the only writer, so the old `running` x `recording` pair of
/// loose flags cannot disagree (a run under a voice note keeps its name).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerMode {
    /// Send runs the draft; empty, it does nothing.
    Compose,
    /// A turn is in flight: an empty composer's send is the stop button.
    Running,
    /// The recording bar replaces the pill; its send emits `Voice`. `running` keeps a turn in
    /// flight through the note: recording never stops the run, the stop button comes back.
    Recording { since: Instant, running: bool },
}

/// What moves the send axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerShift {
    /// A turn started (idempotent: the turn code marks every path it takes).
    RunStarted,
    /// The turn ended or was stopped.
    RunEnded,
    /// The mic opened the recording bar.
    Record,
    /// The bar's send or cancel closed it.
    RecordDone,
}

impl ComposerShift {
    fn verb(self) -> &'static str {
        match self {
            ComposerShift::RunStarted => "start a turn",
            ComposerShift::RunEnded => "end a turn",
            ComposerShift::Record => "record",
            ComposerShift::RecordDone => "stop recording",
        }
    }
}

/// A shift the send axis refuses: the composer keeps its mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeRefused {
    pub mode: ComposerMode,
    pub shift: ComposerShift,
}

impl std::fmt::Display for ModeRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let at = match self.mode {
            ComposerMode::Compose => "composing",
            ComposerMode::Running => "a turn is running",
            ComposerMode::Recording { .. } => "recording",
        };
        write!(f, "cannot {} while {at}", self.shift.verb())
    }
}

impl std::error::Error for ModeRefused {}

/// The one transition table for the send axis: `shift` on `mode` at `now`, or a refusal.
pub fn mode_move(mode: ComposerMode, shift: ComposerShift, now: Instant) -> Result<ComposerMode, ModeRefused> {
    use ComposerMode::*;
    use ComposerShift::*;
    let to = match (mode, shift) {
        (Compose, RunStarted) | (Running, RunStarted) => Running,
        (Compose, RunEnded) | (Running, RunEnded) => Compose,
        (Recording { since, .. }, RunStarted) => Recording { since, running: true },
        (Recording { since, .. }, RunEnded) => Recording { since, running: false },
        (Compose, Record) => Recording { since: now, running: false },
        (Running, Record) => Recording { since: now, running: true },
        (Recording { running, .. }, RecordDone) => {
            if running {
                Running
            } else {
                Compose
            }
        }
        (Recording { .. }, Record) | (Compose | Running, RecordDone) => return Err(ModeRefused { mode, shift }),
    };
    Ok(to)
}

/// Opens the shared "+" menu (overlays lane, 002 and 013) at the "+" button's rectangle.
pub type AddHook = Rc<dyn Fn(Option<crate::overlays::Rect>, &mut Window, &mut App)>;

/// What a press on the box's word button does.
pub type AsideHook = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct Composer {
    /// A blank send still sends (empty text): the first run's box sends the answer its chips picked.
    pub blank_sends: bool,
    /// What the send circle says it does, as its tooltip, while the box answers a question (Next, Send).
    pub send_tip: Option<SharedString>,
    /// A quiet word button in the mic's place, before send (the Skip button takes the microphone's
    /// place): the first run's Skip. A short word: its slot is [`ASIDE_W`] wide.
    pub aside: Option<(SharedString, AsideHook)>,
    /// When set, "+" opens the shared overlay menu through it instead of the built-in Add list.
    pub on_add: Option<AddHook>,
    /// The model and effort, or the running work, between the words and send.
    pub tail: Tail,
    /// Opens the running work from [`Tail::Working`]'s rect.
    pub on_working: Option<AddHook>,
    working_slot: crate::overlays::AnchorSlot,
    /// The tail's drawn width with its gap before send, as last laid out: the words stop before it.
    tail_w: std::cell::Cell<f32>,
    tail_shown: std::cell::RefCell<Tail>,
    /// Opens the app's one model selector at the model chip (the overlay layer); the owner picks
    /// with [`Composer::set_model`].
    pub on_model: Option<AddHook>,
    /// Reads the "@" list again each time the mention menu opens, so a Pilot renamed or made since the composer was
    /// built shows under its current name.
    pub fresh_mentions: Option<FreshMentions>,
    /// Reads the "/" list again each time the slash menu opens (the agent reports its own commands as it runs).
    pub fresh_commands: Option<FreshCommands>,
    /// The title of the `/` list's group of [`CommandKind::Agent`] rows: the agent's name.
    pub agent_group: SharedString,
    /// The agent's own mode, said after the model in the tail.
    agent_mode: Option<SharedString>,
    /// The agent whose mode it is ([`Self::set_agent_mode_of`]); `None`: said with no agent.
    mode_agent: Option<SharedString>,
    /// The mode's drawn width as last laid out (0: not drawn).
    mode_w: std::cell::Cell<f32>,
    /// The person's earlier prompts for Up/Down in an empty box (T3 Code's prompt history); none: the keys only move.
    pub history: Option<PromptHistory>,
    /// Where Up/Down has walked to, while the box still holds that prompt.
    recalled: Option<Recalled>,
    /// The icon is the agent's default model, not a pick (363: it draws muted, and the menu checks
    /// "Agent default"); a real pick clears it.
    pub chip_muted: bool,
    /// A coding thread (BRAND.md 10 and 16): the model reads as plain text before the mic, no logo and no chevron; a
    /// press still opens the one model selector.
    pub model_words: bool,
    /// How wide the box may grow: [`CHAT_COLUMN`], or a coding thread's wider column.
    pub column: f32,
    model_slot: crate::overlays::AnchorSlot,
    /// The picked row's runner (the agent that runs the model) and effort, when the menu said.
    pub runner: Option<SharedString>,
    pub effort: Option<usize>,
    /// The prompt stash (T3 Code's composer stash): Cmd+S sets the draft aside; its tab over the box brings it back.
    pub stash: Option<PromptStash>,
    /// A scene opens the stash list once its tab is drawn (the tab's place is known only after a paint).
    pub stash_staged: bool,
    stash_slot: crate::overlays::AnchorSlot,
    box_slot: crate::overlays::AnchorSlot,
    /// The box's drawn width, -1 before its first paint (a folded column draws a 0 box): the pill grows by the room its
    /// words really have.
    box_w: Rc<std::cell::Cell<f32>>,
    plus_slot: crate::overlays::AnchorSlot,
    pub area: Entity<TextArea>,
    pub config: ComposerConfig,
    pub menu: Menu,
    pub highlight: usize,
    /// The open menu's entrance on the shared drop-in ([`present::POP`]: the @ card, the / list and the Add list grow
    /// from the box's corner as every kit menu does), turning back from where it is when closed or reopened mid-flight.
    call_in: Appear,
    /// The open menu's measured size at full scale (GPUI has no transform, so its shell is sized to a share of it).
    menu_size: Rc<std::cell::Cell<Option<gpui::Size<gpui::Pixels>>>>,
    /// The menu drawn last frame, so a close is seen; and the closed one leaving from where it was, with its size.
    shown_menu: Menu,
    menu_out: Option<(Menu, Appear, gpui::Size<gpui::Pixels>)>,
    /// The `/` list's scroll and measured height: the lit row scrolls into view.
    slash: PickState,
    pub attachments: Vec<Attachment>,
    /// The send axis; `shift` is the only writer, `running()`/`recording()` its reads.
    mode: ComposerMode,
    pub collapsed: bool,
    /// Sticky grown state (hysteresis between pill and box).
    grown: bool,
    /// A start page's box (Reason's New): the grown box from the first frame, its words on top and the
    /// + and the tail in a row under them, empty or not.
    tall: bool,
    /// Folded to the one-line pill while the reader is up the thread (scrolled up, the
    /// chat box minimizes to its one line); focus or typing opens it again.
    folded: bool,
    /// The height the box last aimed for, and its move to a new one: it grows on a spring that a wrap mid-move retargets
    /// at the speed it has, at once under reduced motion.
    drawn_h: f32,
    /// Whether the box was drawn folded: a fold or an opening glides on the size spring.
    drawn_folded: bool,
    grow: Option<motion::Sprung>,
    /// The overage of a send refused for length; it follows the draft until the draft fits.
    too_long: Option<usize>,
    /// Eases the box's focus hairline and the send circle's empty-to-ready change on the kit's motion tokens.
    focus_tween: motion::Tween,
    ready_tween: motion::Tween,
    id: SharedString,
    _subs: Vec<Subscription>,
}

gpui::actions!(nova_composer, [OpenModelMenu, StashPrompt]);

/// Ctrl+Shift+M (Cmd+Shift+M on a Mac) opens the model menu while the composer's text has focus; Ctrl+S (Cmd+S)
/// stashes the draft (T3 Code's `composer.stash`, mod+s).
pub fn bind_keys(cx: &mut App) {
    let c = Some(text_area::CONTEXT);
    cx.bind_keys([
        gpui::KeyBinding::new("ctrl-shift-m", OpenModelMenu, c),
        gpui::KeyBinding::new("cmd-shift-m", OpenModelMenu, c),
        gpui::KeyBinding::new("ctrl-s", StashPrompt, c),
        gpui::KeyBinding::new("cmd-s", StashPrompt, c),
    ]);
}

/// Where [`PromptStash`] puts a draft away.
pub type StashPut = Rc<dyn Fn(String, &mut App)>;

/// Where stashed prompts live (the app's store): how many there are, keeping one, and opening the list at the tab.
/// Ported from T3 Code's prompt stash (MIT, T3 Tools Inc.).
#[derive(Clone)]
pub struct PromptStash {
    pub count: Rc<dyn Fn(&App) -> usize>,
    pub put: StashPut,
    pub open: AddHook,
}

/// The stash tab's height, the gap under it to the box, and its words.
pub const STASH_TAB_H: f32 = 24.0;
pub const STASH_TAB_GAP: f32 = 6.0;
pub const STASH_LABEL: &str = "Stash";

/// The draft with a stashed prompt put back: in an empty box it is the prompt; after words of its own it goes under
/// them, a blank line apart (T3 Code's restore).
pub fn with_restored(current: &str, stashed: &str) -> String {
    if current.trim().is_empty() {
        stashed.to_string()
    } else {
        format!("{}\n\n{stashed}", current.trim_end())
    }
}

impl EventEmitter<ComposerEvent> for Composer {}

impl Focusable for Composer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.area.read(cx).focus_handle_ref().clone()
    }
}

/// What the box holds between its words and send (the model picker inside the chat box): the
/// model and its effort as quiet words, a channel's running sub-threads, or nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Tail {
    #[default]
    None,
    Model { name: SharedString, level: Option<SharedString> },
    /// How many sub-threads run; at 0 nothing is drawn.
    Working(usize),
}

/// The model tail's tooltip: "Opus 5.5, High".
pub fn model_tip(name: &str, level: Option<&str>) -> String {
    match level {
        Some(l) if !l.is_empty() => format!("{name}, {l}"),
        _ => name.to_string(),
    }
}

/// [`model_tip`] with the agent's mode last: "Opus 5.5, High, Architect".
pub fn model_tip_with(name: &str, level: Option<&str>, mode: Option<&str>) -> String {
    match mode {
        Some(m) if !m.is_empty() => format!("{}, {m}", model_tip(name, level)),
        _ => model_tip(name, level),
    }
}

/// The words of [`Tail::Working`].
pub fn working_words(n: usize) -> String {
    format!("{n} working")
}

/// Pill geometry (Good Company BRAND 16): a conversation's box at rest and while its words fit one row, and what it
/// folds to while the reader is up the thread; a full pill with one hairline and no shadow, plus on the left, send on
/// the right.
// Thinner, as Reason's: Reason's conversation box, computed: 46 high, a 1px edge and 8 padding round
// 28 buttons (44 with the buttons 8 in before).
pub const PILL_H: f32 = 46.0;
/// The one-line box's round ends.
pub const PILL_R: f32 = PILL_H / 2.0;
/// The room before send: between the tail (or a word button) and the send circle.
pub const MIC_GAP: f32 = 4.0;
/// The tail's words, its side padding, the room between its parts, its chevron and the working dot.
pub const TAIL_WORD: Role = Role::ROW;
pub const TAIL_PAD: f32 = sp_4;
pub const TAIL_GAP: f32 = sp_2;
pub const TAIL_CHEVRON: f32 = 12.0;
pub const TAIL_DOT: f32 = 6.0;
/// The fewest px the words keep beside the tail; under it the tail drops its level.
const TAIL_ROOM: f32 = 200.0;
/// The widest the agent's mode stands in the tail; a longer one is cut with an ellipsis (the tooltip says it whole).
pub const MODE_MAX_W: f32 = 160.0;
/// Under this much room the mode is not drawn at all: a cut that short says nothing.
const MODE_MIN_W: f32 = 40.0;
/// The word button that takes the mic's place ([`Composer::aside`]): as tall as the round buttons, wide enough for a
/// short word.
pub const ASIDE_W: f32 = 56.0;
/// The narrowest box that draws: its plus and send side by side.
pub const FOLDED_W: f32 = 2.0 * (EDGE + SEND_D);
/// The grown box's corners: the round buttons' radius and their inset, so each sits concentric in its corner.
pub const GROWN_R: f32 = EDGE + SEND_D / 2.0;
/// The grown box's bottom bar, under its lines: the + and send sit at its foot.
pub const GROWN_BAR_H: f32 = 56.0;
/// The grown box's room over its first line, and the words' inset from its left edge (Reason's 12 and 12).
pub const GROWN_TOP: f32 = sp_6;
pub const GROWN_LEFT: f32 = sp_6;
/// The two-layer box with one line of words, in its hairline: New's box at rest.
pub const ONE_LINE_H: f32 = GROWN_TOP + crate::controls::text_area::AreaStyle::MESSAGE.line + GROWN_BAR_H + 2.0 * LINE;
/// The coding box's placeholder while a turn runs.
pub const FOLLOW_UP: &str = "Send follow-up";
/// The chat box is thin and clean with some translucency, as Cursor's and Grok's are. Its
/// fill lets the transcript under it show faintly through (0.86 still read as a solid box).
pub const FILL_ALPHA: f32 = 0.74;
/// The + and the right group sit on the pill's centre line; a child's place is measured inside the pill's hairline.
pub const PLUS_TOP: f32 = (PILL_H - SEND_D) / 2.0 - LINE;
/// The pill's hairline.
const LINE: f32 = 1.0;
/// The + and send are round buttons of one size, each as far in from the box's bottom and its end (the plus and
/// send spaced alike, their icons one size; it was 36). On the Pilot box ("the circle should get bigger"; Reason's was
/// 28): 32, one size in every box.
pub const SEND_D: f32 = 32.0;
/// The + glyph: the send arrow's size and cut, so the two read as one pair.
pub const PLUS_GLYPH: f32 = crate::icons::BOX_ICON;
/// The round buttons' inset from the box's edges.
pub const EDGE: f32 = (PILL_H - SEND_D) / 2.0;
/// How far the + glyph moves down inside its button to sit on the pill's centre.
pub const PLUS_DY: f32 = -0.5;
// The bigger buttons give the words 8 after the plus, so a 360 box still holds the short placeholder.
const TEXT_X: f32 = EDGE + SEND_D + 8.0;
const PILL_TEXT_W: f32 = 466.0;
/// Where the words stop with nothing beside send: 10 before it.
const TEXT_RIGHT: f32 = EDGE + SEND_D + 10.0;
/// The words grow the box this much before they fill the pill's line: the measure is the regular weight, the drawn
/// line the UI weight, a little wider.
const WRAP_SLACK: f32 = 4.0;

/// The mention picker (460): it opens bigger — the slash menu's width, a 36 px row and one 22 px
/// face slot for a person's disc, a Pilot's tile or an icon. The list scrolls past 6.5 rows.
/// Wide enough for a name, its quiet detail and the kind on one line (Grok Bot's picker).
const MENTION_W: f32 = SLASH_W;
/// The `/` list's width: the mention picker's.
const SLASH_W: f32 = 360.0;
const MENTION_ROW: f32 = super::pick_list::ROW;
const MENTION_FACE: f32 = 16.0;
const MENTION_LIST_H: f32 = super::pick_list::LIST_MAX_H;
/// How far in from the box's left edge the `/` and `@` menus stand, and how far above it.
/// Reason's 13 is the box's hairline and its 8 padding and the words' 4: off the grid on purpose.
const MENU_INSET: f32 = 13.0;
const MENU_ABOVE: f32 = 8.0;

/// The names a pick writes as `@name` (a token pick is its own chip).
fn mention_names(list: &[Mention]) -> Vec<SharedString> {
    list.iter().filter(|m| m.insert.is_none()).map(|m| m.name.clone()).collect()
}

impl Composer {
    pub fn new(id: impl Into<SharedString>, config: ComposerConfig, cx: &mut Context<Self>) -> Self {
        let area = cx.new(|cx| {
            let mut a = TextArea::new(config.placeholder.clone(), AreaStyle::MESSAGE, cx);
            // The box's words read too light a grey; its placeholder reads in the secondary ink.
            a.set_placeholder_secondary(true);
            a
        });
        // A known name the person typed or picked as "@name" reads in the mention ink, as the channels draw it.
        area.update(cx, |a, cx| a.set_mention_names(mention_names(&config.mentions), cx));
        let subs = vec![
            cx.subscribe(&area, |this: &mut Self, _, ev: &TextAreaEvent, cx| this.on_area(ev, cx)),
        ];
        Self {
            blank_sends: false,
            send_tip: None,
            aside: None,
            on_add: None,
            tail: Tail::None,
            on_working: None,
            working_slot: crate::overlays::AnchorSlot::new(),
            tail_w: std::cell::Cell::new(0.0),
            tail_shown: Default::default(),
            fresh_mentions: None,
            fresh_commands: None,
            agent_group: SharedString::default(),
            agent_mode: None,
            mode_agent: None,
            mode_w: std::cell::Cell::new(0.0),
            history: None,
            recalled: None,
            on_model: None,
            chip_muted: false,
            model_words: false,
            column: CHAT_COLUMN,
            model_slot: crate::overlays::AnchorSlot::new(),
            runner: None,
            effort: None,
            stash: None,
            stash_staged: false,
            stash_slot: crate::overlays::AnchorSlot::new(),
            box_slot: crate::overlays::AnchorSlot::new(),
            box_w: Rc::new(std::cell::Cell::new(-1.0)),
            plus_slot: crate::overlays::AnchorSlot::new(),
            area,
            config,
            menu: Menu::None,
            highlight: 0,
            call_in: Appear::shown(present::POP),
            menu_size: Rc::new(std::cell::Cell::new(None)),
            shown_menu: Menu::None,
            menu_out: None,
            slash: PickState::new(),
            attachments: Vec::new(),
            mode: ComposerMode::Compose,
            collapsed: false,
            grown: false,
            // Reason Machines' and Grok's boxes are much thinner. As Reason's,
            // a conversation's box rests as the one row and grows into two layers when its words need the room; only
            // New's box (set tall) is two layers at rest.
            tall: false,
            folded: false,
            drawn_h: -1.0,
            drawn_folded: false,
            grow: None,
            too_long: None,
            focus_tween: motion::Tween::new(0.0),
            ready_tween: motion::Tween::new(0.0),
            id: id.into(),
            _subs: subs,
        }
    }

    pub fn text(&self, cx: &App) -> String {
        self.area.read(cx).text().to_string()
    }

    /// Up (`back`) or Down on the box's first or last row with no menu open: the prompt history's step, if it takes
    /// the key. True when it did (the box now holds the recalled prompt, the caret at its end).
    pub fn step_prompt_history(&mut self, back: bool, cx: &mut Context<Self>) -> bool {
        let Some(source) = self.history.clone() else { return false };
        if !self.area.read(cx).caret_on_edge(back) || !self.attachments.is_empty() {
            return false;
        }
        let current = self.text(cx);
        if back && self.recalled.is_none() && !current.is_empty() {
            return false;
        }
        let entries = source(cx);
        let Some((at, text)) = step_history(&entries, self.recalled.as_ref(), &current, back) else { return false };
        self.set_text(&text, cx);
        self.recalled = at;
        cx.notify();
        true
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.area.update(cx, |a, cx| a.set_text(text, cx));
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        let f = self.area.read(cx).focus_handle_ref().clone();
        window.focus(&f, cx);
    }

    /// Cmd+S: the draft goes to the stash and the box empties. A blank box, or no stash, keeps the key for the app.
    pub fn stash_prompt(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(put) = self.stash.as_ref().map(|s| s.put.clone()) else { return false };
        let text = self.text(cx).trim().to_string();
        if text.is_empty() {
            return false;
        }
        put(text, cx);
        self.set_text("", cx);
        cx.notify();
        true
    }

    /// A stashed prompt back in the box ([`with_restored`]), the caret at its end.
    pub fn restore_stashed(&mut self, words: &str, cx: &mut Context<Self>) {
        let next = with_restored(&self.text(cx), words);
        self.set_text(&next, cx);
        cx.notify();
    }

    /// The stash tab over the box's right shoulder, when anything is stashed; it hangs above the box, so the
    /// composer's height and the thread's inset do not change.
    fn stash_tab(&mut self, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let s = self.stash.as_ref()?;
        let n = (s.count)(cx);
        if n == 0 {
            return None;
        }
        if self.stash_staged {
            if let Some(rect) = self.stash_slot.rect(cx) {
                self.stash_staged = false;
                let open = s.open.clone();
                window.defer(cx, move |w, cx| open(Some(rect), w, cx));
            }
        }
        let t = cx.theme().clone();
        let id = gpui::ElementId::Name(format!("{}-stash", self.id).into());
        let hs = hover_state(id.clone(), window, cx);
        let h = hover_mix(&hs, window, cx);
        let (open, slot) = (s.open.clone(), self.stash_slot.clone());
        let sel = format!("{}-stash", self.id);
        Some(
            div()
                .absolute()
                .right(u(20.))
                .top(u(-(STASH_TAB_H + STASH_TAB_GAP)))
                .child(
                    div()
                        .id(id)
                        .debug_selector(move || sel)
                        .h(u(STASH_TAB_H))
                        .px(u(10.))
                        .flex()
                        .items_center()
                        .gap(u(6.))
                        .rounded(u(STASH_TAB_H / 2.))
                        .border(crate::units::hair(1.))
                        .border_color(t.border_composer)
                        .bg(mix(t.composer, t.hover, h))
                        .cursor_pointer()
                        .on_hover(fade_listener(hs))
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            let rect = slot.rect(cx);
                            open(rect, window, cx);
                        })
                        .child(icon("bookmark", 14., mix(t.text3, t.text1, h)))
                        .child(label(STASH_LABEL, Role::LABEL, mix(t.text2, t.text1, h)))
                        .child(label(n.to_string(), Role::LABEL, t.text3))
                        .child(self.stash_slot.probe()),
                )
                .into_any_element(),
        )
    }

    fn on_area(&mut self, ev: &TextAreaEvent, cx: &mut Context<Self>) {
        match ev {
            TextAreaEvent::Changed => {
                let (text, cursor) = {
                    let a = self.area.read(cx);
                    (a.text().to_string(), a.cursor())
                };
                let next = match trigger(&text, cursor) {
                    Some(Trigger::Mention { start, query }) => Menu::Mention { start, query },
                    Some(Trigger::Slash { query }) => Menu::Slash { query },
                    None if matches!(self.menu, Menu::Mention { .. } | Menu::Slash { .. }) => Menu::None,
                    None => self.menu.clone(),
                };
                if std::mem::discriminant(&next) != std::mem::discriminant(&self.menu) {
                    self.highlight = 0;
                    if let (Menu::Mention { .. }, Some(fresh)) = (&next, self.fresh_mentions.clone()) {
                        self.config.mentions = fresh(cx);
                        let names = mention_names(&self.config.mentions);
                        self.area.update(cx, |a, cx| a.set_mention_names(names, cx));
                    }
                    if let (Menu::Slash { .. }, Some(fresh)) = (&next, self.fresh_commands.clone()) {
                        (self.config.commands, self.agent_group) = fresh(cx);
                    }
                }
                self.menu = next;
                self.folded = false;
                if text.is_empty() && self.attachments.is_empty() {
                    self.grown = false;
                }
                // T3 Code checks again as the draft changes once a send was refused: the count follows the edit and
                // the line goes when it fits.
                if self.too_long.is_some() {
                    self.set_too_long(prompt_excess(&text), cx);
                }
                cx.notify();
            }
            TextAreaEvent::Submit => {
                if self.menu_len(cx) > 0 && matches!(self.menu, Menu::Mention { .. } | Menu::Slash { .. } | Menu::Add) {
                    self.pick(self.highlight, cx);
                } else {
                    self.send(cx);
                }
            }
            TextAreaEvent::SubmitNow => self.send_now(cx),
            // Escape closes an open menu first; with none open it stops a running turn, as in T3 Code and the CLIs.
            TextAreaEvent::Escape => {
                if !matches!(self.menu, Menu::None) {
                    self.menu = Menu::None;
                    cx.notify();
                } else if self.running() {
                    cx.emit(ComposerEvent::Stop);
                }
            }
            TextAreaEvent::Focused => {
                if self.folded {
                    self.folded = false;
                    cx.notify();
                }
            }
        }
    }

    /// Mentions matching the query (name contains it, case-insensitive), in catalogue order with
    /// a bot ahead of a person on the same handle (372).
    pub fn mention_matches(&self, query: &str) -> Vec<Mention> {
        mention_matches(&self.config.mentions, query)
    }

    /// Commands matching the query (prefix), `/btw` first as configured.
    pub fn command_matches(&self, query: &str) -> Vec<Command> {
        self.config.commands.iter().filter(|c| fuzzy(query, &c.name)).cloned().collect()
    }

    const ADD_ITEMS: [(&'static str, &'static str, &'static str); 3] =
        [("attach", "Attach files", ""), ("at", "Mention", "@"), ("goal", "Set a goal", "")];

    fn menu_len(&self, _cx: &App) -> usize {
        match &self.menu {
            Menu::Mention { query, .. } => self.mention_matches(query).len(),
            Menu::Slash { query } => self.command_matches(query).len(),
            Menu::Add => Self::ADD_ITEMS.len(),
            _ => 0,
        }
    }

    pub fn move_highlight(&mut self, delta: i32, cx: &mut Context<Self>) {
        let n = self.menu_len(cx) as i32;
        if n > 0 {
            self.highlight = (self.highlight as i32 + delta).rem_euclid(n) as usize;
            if let Menu::Slash { query } = &self.menu {
                self.slash.reveal(&slash_rows(&self.command_matches(query), &self.agent_group), self.highlight);
            }
            cx.notify();
        }
    }

    /// The `/` list's scroll distance (CSS px) and the height it was drawn at.
    pub fn slash_scroll(&self) -> (f32, f32) {
        (self.slash.scrolled(), self.slash.view_h())
    }

    /// Picks row `i` of the open list.
    pub fn pick(&mut self, i: usize, cx: &mut Context<Self>) {
        match self.menu.clone() {
            Menu::Mention { start, query } => {
                if let Some(m) = self.mention_matches(&query).get(i) {
                    let end = start + 1 + query.len();
                    let with = match &m.insert {
                        Some(token) => format!("{token} "),
                        None => format!("@{} ", m.name),
                    };
                    self.menu = Menu::None;
                    self.area.update(cx, |a, cx| a.replace_range(start..end, &with, cx));
                }
            }
            Menu::Slash { query } => {
                if let Some(c) = self.command_matches(&query).get(i).cloned() {
                    self.menu = Menu::None;
                    if c.immediate {
                        self.area.update(cx, |a, cx| a.clear(cx));
                        cx.emit(ComposerEvent::Command { name: c.name.clone(), arg: String::new() });
                    } else {
                        let end = 1 + query.len();
                        let with = format!("{} ", c.insert.as_ref().unwrap_or(&c.name));
                        self.area.update(cx, |a, cx| a.replace_range(0..end, &with, cx));
                    }
                }
            }
            Menu::Add => {
                self.menu = Menu::None;
                match Self::ADD_ITEMS.get(i).map(|a| a.0) {
                    Some("attach") => self.prompt_attach(cx),
                    Some("at") => self.area.update(cx, |a, cx| a.insert("@", cx)),
                    Some("goal") => {
                        let text = self.text(cx);
                        cx.emit(ComposerEvent::SetGoal(text));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        self.highlight = 0;
        cx.notify();
    }

    /// "Set a goal" from a menu: the text typed so far becomes the goal.
    pub fn set_goal(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        cx.emit(ComposerEvent::SetGoal(text));
    }

    /// "Mention" from a menu: types "@" at the caret, which opens the mention list.
    pub fn start_mention(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.area.update(cx, |a, cx| a.insert("@", cx));
        self.focus(window, cx);
    }





    /// The native file dialog; the picked files become attachment chips.
    pub fn prompt_attach(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                this.update(cx, |c, cx| {
                    for p in paths {
                        if let Some(n) = p.file_name() {
                            let mut a = Attachment::new(n.to_string_lossy().to_string());
                            a.path = Some(p.clone());
                            c.attachments.push(a);
                        }
                    }
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// Cmd+Enter: while a turn runs, the text steers it now (a command still runs as one); otherwise a plain send.
    pub fn send_now(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if self.refuse_long(&text, cx) {
            return;
        }
        let trimmed = text.trim();
        if !self.running() || trimmed.is_empty() || split_command(trimmed, &self.config.commands).is_some() {
            return self.send(cx);
        }
        cx.emit(ComposerEvent::Steer { text: trimmed.to_string(), attachments: std::mem::take(&mut self.attachments) });
        self.attachments.clear();
        self.menu = Menu::None;
        self.grown = false;
        self.area.update(cx, |a, cx| a.clear(cx));
        cx.notify();
    }

    /// Sends the text (or runs the command it starts with) and clears the composer.
    pub fn send(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let trimmed = text.trim();
        if trimmed.is_empty() && self.attachments.is_empty() && self.blank_sends {
            return cx.emit(ComposerEvent::Send { text: String::new(), attachments: vec![] });
        }
        if trimmed.is_empty() && self.attachments.is_empty() {
            if self.running() {
                cx.emit(ComposerEvent::Stop);
            }
            return;
        }
        if self.refuse_long(trimmed, cx) {
            return;
        }
        if let Some((name, arg)) = split_command(trimmed, &self.config.commands) {
            cx.emit(ComposerEvent::Command { name, arg: arg.to_string() });
        } else {
            cx.emit(ComposerEvent::Send { text: trimmed.to_string(), attachments: std::mem::take(&mut self.attachments) });
        }
        self.attachments.clear();
        self.menu = Menu::None;
        self.grown = false;
        self.area.update(cx, |a, cx| a.clear(cx));
        cx.notify();
    }

    /// The characters over [`MAX_PROMPT_CHARS`] of a send it refused, while the draft is still too long.
    pub fn too_long(&self) -> Option<usize> {
        self.too_long
    }

    /// Keeps a draft over [`MAX_PROMPT_CHARS`] in the box and says so; true when it refused.
    fn refuse_long(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let excess = prompt_excess(text);
        if excess.is_some() {
            self.set_too_long(excess, cx);
        }
        excess.is_some()
    }

    fn set_too_long(&mut self, excess: Option<usize>, cx: &mut Context<Self>) {
        if self.too_long != excess {
            self.too_long = excess;
            cx.emit(ComposerEvent::TooLong(excess));
            cx.notify();
        }
    }

    /// The composer's height in CSS px: the pill, or the grown box with its chip row and lines.
    pub fn height(&self, cx: &App) -> f32 {
        if self.recording().is_some() || self.folded || !(self.grown || self.tall) {
            return PILL_H;
        }
        let a = self.area.read(cx);
        let lines = a.rows().clamp(1, a.style.max_lines.max(1)) as f32;
        let chips = if self.attachments.is_empty() { GROWN_TOP } else { 10.5 + 29.0 + 11.0 };
        // Its hairline top and foot are inside the height, as the pill's are, so the box is the height it says.
        chips + lines * a.style.line + GROWN_BAR_H + 2.0 * LINE
    }

    /// The only writer of the send axis: a refused shift keeps the mode and notifies nothing.
    fn shift(&mut self, ev: ComposerShift, cx: &mut Context<Self>) -> Result<ComposerMode, ModeRefused> {
        let to = mode_move(self.mode, ev, motion::now())?;
        self.mode = to;
        cx.notify();
        Ok(to)
    }

    /// A turn is in flight (a recording over the run keeps it).
    pub fn running(&self) -> bool {
        matches!(self.mode, ComposerMode::Running | ComposerMode::Recording { running: true, .. })
    }

    /// The recording bar's start, while it replaces the pill.
    pub fn recording(&self) -> Option<Instant> {
        match self.mode {
            ComposerMode::Recording { since, .. } => Some(since),
            _ => None,
        }
    }

    /// Turn in flight or settled: the empty composer's send button stops the run. `RunStarted` and
    /// `RunEnded` move every state, so this never refuses.
    pub fn set_running(&mut self, on: bool, cx: &mut Context<Self>) {
        let ev = if on { ComposerShift::RunStarted } else { ComposerShift::RunEnded };
        let _ = self.shift(ev, cx);
        self.sync_placeholder(cx);
    }

    /// A coding thread (after Grok's chat box): the model reads as words inside the box, at its right.
    pub fn set_model_words(&mut self, on: bool, cx: &mut Context<Self>) {
        self.model_words = on;
        self.sync_placeholder(cx);
        cx.notify();
    }

    /// [`Self::set_agent_mode`] for agent `.0`'s mode `.1`.
    pub fn set_agent_mode_of(&mut self, mode: Option<(SharedString, SharedString)>, cx: &mut Context<Self>) {
        let (agent, words) = mode.unzip();
        self.set_agent_mode(words, cx);
        self.mode_agent = agent.filter(|_| self.agent_mode.is_some());
    }

    /// The agent's own mode, said after the model in the tail; `None` takes it away.
    pub fn set_agent_mode(&mut self, mode: Option<SharedString>, cx: &mut Context<Self>) {
        let mode = mode.filter(|m| !m.trim().is_empty());
        if self.agent_mode != mode {
            self.agent_mode = mode;
            cx.notify();
        }
    }

    /// The agent's own mode the tail says, when one is set.
    pub fn agent_mode(&self) -> Option<&SharedString> {
        self.agent_mode.as_ref()
    }

    /// The agent's mode the tail drew last, cut or whole (`None` when there was no room or no mode).
    pub fn shown_mode(&self) -> Option<String> {
        self.agent_mode.as_ref().filter(|_| self.mode_w.get() > 0.0).map(|m| m.to_string())
    }

    /// The mode's width in a tail of width `tail_w` (its gap before send included): what is left of its room after the
    /// tail and the words' share, at most [`MODE_MAX_W`]; squeezed under [`MODE_MIN_W`], none. The mode gives way first, so
    /// the tail's own fit (its effort, its version) is never moved by it.
    fn mode_fit(&self, tail_w: f32, window: &Window) -> f32 {
        let Some(mode) = self.agent_mode.as_ref() else { return 0.0 };
        if tail_w <= 0.0 || !matches!(self.tail, Tail::Model { .. }) {
            return 0.0;
        }
        let want = (crate::typeface::text_width(mode, TAIL_WORD, window).ceil() + 1.0).min(MODE_MAX_W);
        let b = self.box_w.get();
        if b <= 0.0 {
            return want;
        }
        let room = if self.tall || self.grown {
            b - 2.0 * (EDGE + SEND_D) - MIC_GAP - tail_w
        } else {
            b - TEXT_X - TEXT_RIGHT - tail_w - TAIL_ROOM
        } - TAIL_GAP;
        // A short mode that fits is drawn whole; a squeezed one keeps at least the minimum or goes.
        if room >= want {
            want
        } else if room < MODE_MIN_W {
            0.0
        } else {
            room
        }
    }

    /// What the box shows between its words and send.
    pub fn set_tail(&mut self, tail: Tail, cx: &mut Context<Self>) {
        if self.tail != tail {
            self.tail = tail;
            cx.notify();
        }
    }

    /// The tail with its level, or without it in a box too narrow for both it and the words.
    fn tail_fit(&self, window: &Window) -> (Tail, f32) {
        let width = |tail: &Tail| -> f32 {
            let w = |s: &str| crate::typeface::text_width(s, TAIL_WORD, window).ceil() + 1.0;
            match tail {
                Tail::None | Tail::Working(0) => 0.0,
                Tail::Model { name, level } => 2.0 * TAIL_PAD + w(name) + level.as_ref().map_or(0.0, |l| TAIL_GAP + w(l)) + TAIL_GAP + TAIL_CHEVRON,
                Tail::Working(n) => 2.0 * TAIL_PAD + TAIL_DOT + sp_3 + w(&working_words(*n)),
            }
        };
        if self.folded {
            return (self.tail.clone(), 0.0);
        }
        let all = |tail: &Tail| {
            let w = width(tail);
            if w > 0.0 { w + MIC_GAP } else { 0.0 }
        };
        let tail = self.tail.clone();
        // The two layers keep the words over the row: the tail has the row between the + and send to itself, and only
        // gives up its effort, then its version, when it does not fit there (the coding thread's box read only "Opus").
        if self.tall || self.grown {
            let row = self.box_w.get() - 2.0 * (EDGE + SEND_D) - MIC_GAP;
            let over = |t: &Tail| self.box_w.get() > 0.0 && all(t) > row;
            let tail = match tail {
                Tail::Model { name, level: Some(_) } if over(&self.tail) => Tail::Model { name, level: None },
                t => t,
            };
            let tail = match tail {
                Tail::Model { name, level: None } if over(&Tail::Model { name: name.clone(), level: None }) && name.contains(' ') => {
                    Tail::Model { name: name.split(' ').next().unwrap_or_default().to_string().into(), level: None }
                }
                t => t,
            };
            let w = all(&tail);
            return (tail, w);
        }
        let room = self.box_w.get() - TEXT_X - TEXT_RIGHT - all(&tail);
        let tight = |t: &Tail| self.box_w.get() > 0.0 && self.box_w.get() - TEXT_X - TEXT_RIGHT - all(t) < TAIL_ROOM;
        let tail = match tail {
            Tail::Model { name, level: Some(_) } if self.box_w.get() > 0.0 && room < TAIL_ROOM => Tail::Model { name, level: None },
            t => t,
        };
        let tail = match tail {
            Tail::Model { name, level: None } if tight(&Tail::Model { name: name.clone(), level: None }) && name.contains(' ') => {
                Tail::Model { name: name.split(' ').next().unwrap_or_default().to_string().into(), level: None }
            }
            t => t,
        };
        let w = all(&tail);
        (tail, w)
    }

    /// The model words the tail drew last, name and level ("" when none).
    pub fn shown_tail_words(&self) -> (String, String) {
        match &*self.tail_shown.borrow() {
            Tail::Model { name, level } => (name.to_string(), level.as_ref().map(|l| l.to_string()).unwrap_or_default()),
            _ => (String::new(), String::new()),
        }
    }

    /// A start page draws the grown box at rest (the `tall` field).
    pub fn set_tall(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.tall != on {
            self.tall = on;
            cx.notify();
        }
    }

    /// Folds the box to its one-line pill (the reader went up the thread) or opens it again (back on the tail).
    pub fn set_folded(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.folded != on {
            self.folded = on;
            cx.notify();
        }
    }

    pub fn folded(&self) -> bool {
        self.folded
    }

    /// The column the box grows to (a coding thread's is wider).
    pub fn set_column(&mut self, w: f32, cx: &mut Context<Self>) {
        self.column = w;
        cx.notify();
    }

    /// A channel (Fable decision, Nov 23): only a coding box holds a model, so a channel's draws none.
    pub fn set_no_model(&mut self, cx: &mut Context<Self>) {
        self.model_words = false;
        self.sync_placeholder(cx);
        cx.notify();
    }

    /// A coding thread's box says "Send follow-up" while a turn runs (Grok's words), its own placeholder otherwise.
    fn sync_placeholder(&mut self, cx: &mut Context<Self>) {
        let want = if self.model_words && self.running() { SharedString::from(FOLLOW_UP) } else { self.config.placeholder.clone() };
        if self.area.read(cx).placeholder() != &want {
            self.area.update(cx, |a, cx| a.set_placeholder(want, cx));
        }
    }

    pub fn start_recording(&mut self, cx: &mut Context<Self>) {
        if self.shift(ComposerShift::Record, cx).is_ok() {
            self.menu = Menu::None;
        }
    }

    /// The recording bar's send or cancel. Done while not recording is the no-op it always was.
    pub fn stop_recording(&mut self, send: bool, cx: &mut Context<Self>) {
        let Some(since) = self.recording() else { return };
        if send {
            let seconds = motion::now().saturating_duration_since(since).as_secs() as u32;
            cx.emit(ComposerEvent::Voice { seconds });
        }
        let _ = self.shift(ComposerShift::RecordDone, cx);
    }

    pub fn toggle_menu(&mut self, m: Menu, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        self.menu = if self.menu == m { Menu::None } else { m };
        self.highlight = 0;
        cx.notify();
    }

    /// The model the person picked in the model selector: the icon follows and the owner hears it.
    pub fn set_model(&mut self, model: SharedString, icon: &'static str, effort: usize, cx: &mut Context<Self>) {
        self.set_model_ids(model, icon, effort, None, cx);
    }

    /// [`Self::set_model`] for a menu row that carries its agent and model id.
    pub fn set_model_ids(&mut self, model: SharedString, icon: &'static str, effort: usize, ids: Option<(String, String)>, cx: &mut Context<Self>) {
        self.config.model = model.clone();
        self.config.model_icon = icon;
        self.effort = Some(effort);
        if let Some((agent, _)) = ids.as_ref() {
            self.runner = Some(agent.clone().into());
            // Another agent's mode is not this one's.
            if self.mode_agent.as_ref().is_some_and(|m| m.as_ref() != agent) {
                self.agent_mode = None;
                self.mode_agent = None;
            }
        }
        self.chip_muted = false;
        cx.emit(ComposerEvent::ModelPicked { model, effort, ids });
        cx.notify();
    }

    /// The icon is the agent's default model, not a pick: it draws muted (the menu checks "Agent default").
    pub fn set_chip_muted(&mut self, muted: bool, cx: &mut Context<Self>) {
        self.chip_muted = muted;
        cx.notify();
    }

    /// The text area's focus, for overlays that hand focus back to the composer.
    pub fn text_focus(&self, cx: &App) -> FocusHandle {
        self.area.read(cx).focus_handle_ref().clone()
    }

    fn text_width(&self, text: &str, window: &Window) -> f32 {
        let line = text.lines().max_by_key(|l| l.len()).unwrap_or("");
        if line.is_empty() {
            return 0.0;
        }
        let font = Font { family: UI.into(), features: ui_features(), fallbacks: None, weight: FontWeight::NORMAL, style: FontStyle::Normal };
        let run = TextRun { len: line.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None, font_size: None };
        let shaped = window.text_system().shape_line(line.to_string().into(), u(15.), &[run], None);
        f32::from(shaped.width) / crate::units::zoom()
    }

    fn chips_width(&self, window: &Window) -> f32 {
        self.attachments.iter().map(|a| self.text_width(&a.name, window) * 14.0 / 15.0 + 70.0).sum()
    }

    /// The room the pill has for its words: [`PILL_TEXT_W`], or less in a box too narrow for that (a thread beside
    /// its open pane), so the words grow the box before they reach the mic.
    fn pill_text_w(&self) -> f32 {
        let w = self.box_w.get();
        if w <= 0.0 {
            return PILL_TEXT_W;
        }
        (w - TEXT_X - self.text_right() - WRAP_SLACK).min(PILL_TEXT_W)
    }

    /// Where the pill's words stop, from the box's right edge: before the tail and a word button.
    fn text_right(&self) -> f32 {
        TEXT_RIGHT + self.tail_w.get() + if self.aside.is_some() { ASIDE_W + MIC_GAP } else { 0.0 }
    }

    /// Whether the composer draws the grown box: a line break, or text wider than the pill.
    fn wants_grown(&mut self, window: &Window, cx: &App) -> bool {
        // As laid out: an inline chip takes its chip's width, not its token's.
        if self.folded {
            self.grown = false;
            return false;
        }
        let text = self.area.read(cx).shown(window);
        let wide = self.tall || text.contains('\n') || self.text_width(&text, window) + self.chips_width(window) > self.pill_text_w();
        if wide {
            self.grown = true;
        } else if self.grown && !wide {
            self.grown = false;
        }
        self.grown
    }
}

/// The slot the box's model words measure themselves into; Cmd+Shift+M and a press open the one model selector at it.
impl Composer {
    pub fn model_slot(&self) -> crate::overlays::AnchorSlot {
        self.model_slot.clone()
    }

    /// The slot the box itself measures into: the input's own place, which what opens beside it never covers.
    pub fn box_slot(&self) -> crate::overlays::AnchorSlot {
        self.box_slot.clone()
    }

    /// Opens the one model selector at the model item, as a press on it does.
    pub fn open_model(this: &Entity<Composer>, window: &mut Window, cx: &mut App) {
        let (hook, slot) = {
            let c = this.read(cx);
            (c.on_model.clone(), c.model_slot.clone())
        };
        if let Some(h) = hook {
            let rect = slot.rect(cx);
            h(rect, window, cx);
        }
    }
}

fn icon_button(id: String, glyph: &'static str, color: Hsla, f: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    icon_button_at(id, glyph, color, 0., false, f, window, cx)
}

/// The chat box's send (BRAND 16): the one filled circle, ink with a ground-colour arrow; the quiet neutral fill
/// while there is nothing to send.
fn accent_send(id: String, empty: bool, f: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    accent_send_blended(id, if empty { 0.0 } else { 1.0 }, f, window, cx)
}

fn accent_send_blended(id: String, ready: f32, f: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let hs = hover_state(gpui::ElementId::Name(id.clone().into()), window, cx);
    let h = hover_mix(&hs, window, cx);
    let sel = id.clone();
    let (e_fill, e_arrow) = send_ink(&t, true, h);
    let (r_fill, r_arrow) = send_ink(&t, false, h);
    let (fill, arrow) = (mix(e_fill, r_fill, ready), mix(e_arrow, r_arrow, ready));
    div()
        .id(gpui::ElementId::Name(id.into()))
        .debug_selector(move || sel)
        .flex_none()
        .size(u(SEND_D))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(fill)
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, w, cx| f(w, cx))
        .child(crate::icons::box_icon("arrow-up", arrow))
        .into_any_element()
}

/// The send circle's fill and arrow at hover mix `h` (BRAND 2 and 16): the ink primary with a ground-colour arrow
/// when there is something to send; empty, a fill one step off the box with a second-text arrow (the solid
/// second-text circle was too dark). The + wears a ring and the mic is bare, so the three still read apart. Never the
/// theme's sky.
/// How far the empty send circle sits from the box toward the ink.
pub const EMPTY_SEND: f32 = 0.08;

pub fn send_ink(t: &crate::Theme, empty: bool, h: f32) -> (Hsla, Hsla) {
    if empty {
        // The faded ink disc's colour looked off, greyed out or not: with nothing to send it is one quiet step off the
        // box with a third-text arrow, the hover a step deeper; ready, the solid ink.
        (mix(t.composer_box, t.text1, EMPTY_SEND + 0.05 * h), t.text3)
    } else {
        (mix(t.text1, gpui::hsla(0., 0., 0.5, 1.), 0.12 * h), t.bg)
    }
}

/// [`icon_button`] with its glyph moved `dy` down (a glyph whose ink sits off its box's centre).
#[allow(clippy::too_many_arguments)]
fn icon_button_at(id: String, glyph: &'static str, color: Hsla, dy: f32, ring: bool, f: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let hs = hover_state(gpui::ElementId::Name(id.clone().into()), window, cx);
    let h = hover_mix(&hs, window, cx);
    let sel = id.clone();
    // After Reason's send bar: the + is a bare quiet glyph; its Nov 26 hairline ring is gone.
    let plus = ring && glyph == "plus";
    div()
        .id(gpui::ElementId::Name(id.into()))
        .debug_selector(move || sel)
        .flex_none()
        // `ring`: a round button of the send circle's size (the + and the mic). No fill at rest: send
        // is the one filled circle, and the + alone wears a hairline. The rest stay the plain 28 icon button.
        .size(u(if ring { SEND_D } else { 28. }))
        .rounded(u(if ring { SEND_D / 2. } else { 6. }))
        .flex()
        .items_center()
        .justify_center()
        .bg(mix(gpui::transparent_black(), if ring && !plus { t.selected } else { t.hover }, h))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, w, cx| f(w, cx))
        // The + draws the send arrow's own cut and size (the icons are one size).
        .child(if ring { crate::icons::box_icon(glyph, color) } else { icon(glyph, PLUS_GLYPH, color) }.relative().top(u(dy)))
        .into_any_element()
}

/// A bar with the chat box's size and look holding one centred action in the body role (the watched
/// talk's Close chat pill takes the chat box's size, for consistency): the box's height, its round ends, its
/// translucent fill, edge and shadow; a hover washes it as the box's buttons do.
pub fn bar(id: impl Into<SharedString>, text: impl Into<SharedString>, on_click: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> gpui::Stateful<gpui::Div> {
    let t = cx.theme().clone();
    let id: SharedString = id.into();
    let hs = hover_state(gpui::ElementId::Name(format!("{id}-hover").into()), window, cx);
    let h = hover_mix(&hs, window, cx);
    let sel = id.clone();
    div()
        .id(gpui::ElementId::Name(id))
        .debug_selector(move || sel.to_string())
        .w_full()
        .h(u(PILL_H))
        .rounded(u(BAR_R))
        .bg(mix(t.composer_box.opacity(FILL_ALPHA), t.hover, h))
        .border(crate::units::hair(if t.mode == crate::theme::Mode::Light { 1.0 } else { 0.5 }))
        .border_color(t.border_composer)
        .shadow(t.shadow_composer())
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, w, cx| on_click(w, cx))
        .child(label(text.into(), Role::BODY, t.text1))
}

/// [`bar`]'s corner: the one-line box's.
pub const BAR_R: f32 = PILL_R;

/// An attachment chip in the composer: type badge, name 14, remove x (111).
fn attachment_chip(id: String, a: &Attachment, on_remove: impl Fn(&mut Window, &mut App) + 'static, cx: &App) -> AnyElement {
    let t = cx.theme();
    div()
        .flex_none()
        .h(u(29.))
        .pl(u(6.))
        .pr(u(8.))
        .gap(u(sp_4))
        .flex()
        .items_center()
        .rounded(u(radius::CHIP))
        .bg(t.bg)
        .border(crate::units::hair(0.5))
        .border_color(t.border_control)
        .child(file_badge(a.kind(), cx))
        .child(label(a.name.clone(), Role::BODY, t.text1))
        .child(
            div()
                .id(gpui::ElementId::Name(id.into()))
                .size(u(14.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(move |_, w, cx| on_remove(w, cx))
                .child(icon("x", 10., t.text1)),
        )
        .into_any_element()
}

impl Composer {
    fn right_group(&self, this: &Entity<Composer>, window: &mut Window, cx: &mut App) -> AnyElement {
        let t = cx.theme().clone();
        let id = self.id.clone();
        let empty = self.area.read(cx).is_empty() && self.attachments.is_empty() && !self.blank_sends;
        let stopping = empty && self.running();
        let send = {
            let e = this.clone();
            if stopping {
                // Stop: the send circle with the box's stop glyph.
                let sid = gpui::ElementId::Name(format!("{id}-stop").into());
                let hs = hover_state(sid.clone(), window, cx);
                let h = hover_mix(&hs, window, cx);
                let sel = format!("{id}-stop");
                div()
                    .id(sid)
                    .debug_selector(move || sel)
                    .flex_none()
                    .size(u(SEND_D))
                    .rounded_full()
                    .bg(mix(t.text1, gpui::hsla(0., 0., 0.5, 1.), 0.12 * h))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_hover(fade_listener(hs))
                    .on_click(move |_, _, cx| e.update(cx, |c, cx| c.send(cx)))
                    .child(crate::icons::box_icon("stop", t.bg))
                    .into_any_element()
            } else {
                let send = accent_send_blended(format!("{id}-send"), self.ready_tween.value(), move |_, cx| e.update(cx, |c, cx| c.send(cx)), window, cx);
                match self.send_tip.clone() {
                    Some(tip) => div().id(gpui::ElementId::Name(format!("{id}-send-tip").into())).tooltip(crate::overlays::Tooltip::text(tip)).child(send).into_any_element(),
                    None => send,
                }
            }
        };
        // Send and stop never swap in one frame: the glyph it becomes fades up from 0.3 on POP_IN, so the slot never blinks empty (docs/brand/MOTION.md).
        let swap = window.use_keyed_state(gpui::ElementId::Name(format!("{id}-swap").into()), cx, |_, _| (stopping, motion::Transition::done(motion::ease::POP_IN)));
        if swap.read(cx).0 != stopping {
            swap.update(cx, |s, _| *s = (stopping, motion::Transition::start(motion::ease::POP_IN)));
        }
        let tr = swap.read(cx).1;
        let send = if !cx.reduce_motion() && tr.active() {
            let sel = format!("{id}-swap");
            div().debug_selector(move || sel).flex_none().opacity(0.3 + 0.7 * tr.tick(window, cx)).child(send).into_any_element()
        } else {
            send
        };
        // A quiet word button before send (the first run's Skip).
        let aside = self.aside.clone().map(|(word, f)| {
            let aid = gpui::ElementId::Name(format!("{id}-aside").into());
            let hs = hover_state(aid.clone(), window, cx);
            let h = hover_mix(&hs, window, cx);
            let sel = format!("{id}-aside");
            div()
                .id(aid)
                .debug_selector(move || sel)
                .flex_none()
                .w(u(ASIDE_W))
                .h(u(SEND_D))
                .mr(u(MIC_GAP))
                .rounded(u(SEND_D / 2.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_hover(fade_listener(hs))
                .on_click(move |_, w, cx| f(w, cx))
                // Quiet: the word darkens on hover, with no grey blob behind it.
                .child(label(word, Role::BUTTON, mix(t.text2, t.text1, h)))
                .into_any_element()
        });
        let (tail, tail_w) = self.tail_fit(window);
        let mode_w = if self.folded { 0.0 } else { self.mode_fit(tail_w, window) };
        self.mode_w.set(mode_w);
        let tail_w = if mode_w > 0.0 { tail_w + TAIL_GAP + mode_w } else { tail_w };
        self.tail_w.set(tail_w);
        *self.tail_shown.borrow_mut() = tail.clone();
        // The folded pill is the words and send alone: the model comes back with the box.
        let tail = if self.folded { None } else { self.tail_part(tail, this, window, cx) };
        let gap = tail.is_some().then(|| div().w(u(MIC_GAP)));
        div()
            .flex()
            .items_center()
            .children(tail)
            .children(gap)
            .children(aside)
            .child(div().debug_selector({
                let s = format!("{id}-send-slot");
                move || s
            }).child(send))
            .into_any_element()
    }

    /// The tail: the model and its effort as quiet words with a chevron and no logo (a press opens the one model
    /// selector), or a channel's "2 working" with the sky dot (a press opens the running sub-threads).
    fn tail_part(&self, tail: Tail, this: &Entity<Composer>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let t = cx.theme().clone();
        let id = self.id.clone();
        let pill = |sel: String, window: &mut Window, cx: &mut App| {
            let hs = hover_state(gpui::ElementId::Name(sel.clone().into()), window, cx);
            let h = hover_mix(&hs, window, cx);
            let s = sel.clone();
            let d = div()
                .id(gpui::ElementId::Name(sel.into()))
                .debug_selector(move || s)
                .relative()
                .flex_none()
                .h(u(SEND_D))
                .px(u(TAIL_PAD))
                .flex()
                .items_center()
                .rounded_full()
                .bg(mix(gpui::transparent_black(), t.hover, h))
                .cursor_pointer()
                .on_hover(fade_listener(hs));
            (d, h)
        };
        match tail {
            Tail::None | Tail::Working(0) => None,
            Tail::Model { name, level } => {
                let (d, h) = pill(format!("{id}-model"), window, cx);
                let e = this.clone();
                // The whole pick on hover, the effort included where the box is too narrow to say it.
                let mode = self.agent_mode.clone().filter(|_| self.mode_w.get() > 0.0);
                let tip = match &self.tail {
                    Tail::Model { name, level } => model_tip_with(name, level.as_deref(), self.agent_mode.as_deref()),
                    _ => name.to_string(),
                };
                let mode_w = self.mode_w.get();
                Some(
                    d.tooltip(crate::overlays::Tooltip::text(tip))
                        .on_click(move |_, w, cx| Composer::open_model(&e, w, cx))
                        .child(label(name, TAIL_WORD, mix(t.text2, t.text1, h)).debug_selector({
                            let s = format!("{id}-model-name");
                            move || s
                        }).whitespace_nowrap())
                        // The name in second text and its effort in third (DECISIONS).
                        .children(level.map(|l| label(l, TAIL_WORD, t.text3).debug_selector({
                            let s = format!("{id}-model-level");
                            move || s
                        }).ml(u(TAIL_GAP)).whitespace_nowrap()))
                        // The agent's own mode, last and quiet; cut to its room with an ellipsis.
                        .children(mode.map(|m| label(m, TAIL_WORD, t.text3).debug_selector({
                            let s = format!("{id}-model-mode");
                            move || s
                        }).flex_none().w(u(mode_w)).ml(u(TAIL_GAP)).overflow_hidden().whitespace_nowrap().text_ellipsis()))
                        .child(div().flex_none().ml(u(TAIL_GAP)).child(icon("chevron-down", TAIL_CHEVRON, t.text2)))
                        .child(self.model_slot.probe())
                        .into_any_element(),
                )
            }
            Tail::Working(n) => {
                let (d, h) = pill(format!("{id}-working"), window, cx);
                let (hook, slot) = (self.on_working.clone(), self.working_slot.clone());
                Some(
                    d.on_click(move |_, w, cx| {
                        if let Some(f) = hook.clone() {
                            f(slot.rect(cx), w, cx)
                        }
                    })
                    .child(div().flex_none().size(u(TAIL_DOT)).rounded_full().bg(t.primary))
                    .child(label(working_words(n), TAIL_WORD, mix(t.text2, t.text1, h)).ml(u(sp_3)).whitespace_nowrap())
                    .child(self.working_slot.probe())
                    .into_any_element(),
                )
            }
        }
    }

    fn plus(&self, this: &Entity<Composer>, window: &mut Window, cx: &mut App) -> AnyElement {
        let t = cx.theme().clone();
        let e = this.clone();
        let slot = self.plus_slot.clone();
        // The + glyph's ink drew 0.5 below the pill's centre (measured on 101 at 2x: its art sits 0.25 low in its box); it sits on the centre.
        let button = icon_button_at(format!("{}-add", self.id), "plus", t.text2, PLUS_DY, true, |_, _| {}, window, cx);
        // The menu opens on the press, as a native menu and T3's do (on the release it lagged the click).
        // A press while it is open lands on the layer's catcher, which closes it.
        div()
            .relative()
            .on_mouse_down(gpui::MouseButton::Left, move |_, w, cx| {
                // The menu takes the keys; the + must not take focus after it (Escape and typing were lost).
                w.prevent_default();
                let hook = e.read(cx).on_add.clone();
                match hook {
                    Some(h) => {
                        let rect = slot.rect(cx);
                        h(rect, w, cx)
                    }
                    None => e.update(cx, |c, cx| c.toggle_menu(Menu::Add, w, cx)),
                }
            })
            .child(button)
            .child(self.plus_slot.probe())
            .into_any_element()
    }

    fn chips(&self, this: &Entity<Composer>, cx: &App) -> Vec<AnyElement> {
        self.attachments
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let e = this.clone();
                attachment_chip(
                    format!("{}-chip-{i}", self.id),
                    a,
                    move |_, cx| e.update(cx, |c, cx| {
                        if i < c.attachments.len() {
                            c.attachments.remove(i);
                        }
                        cx.notify();
                    }),
                    cx,
                )
            })
            .collect()
    }

    fn recording_bar(&self, start: Instant, this: &Entity<Composer>, window: &mut Window, cx: &mut App) -> AnyElement {
        let t = cx.theme().clone();
        let id = self.id.clone();
        let secs = motion::now().saturating_duration_since(start).as_secs_f32();
        // Decorative: the waveform redraws by timer while it is on screen.
        let probe = (!cx.reduce_motion()).then(motion::decorative_probe);
        let shown = secs as u32;
        let timer = format!("{}:{:02}", shown / 60, shown % 60);
        // Live waveform: 2.5 px bars on a 6 px pitch; the recorded part in text-1, the tail dotted.
        // The recorded bars fill up to 45 % of the track, then scroll left; the tail is dotted.
        let bars = 55usize;
        let total = (secs * 6.0) as usize;
        let shown = total.min(bars * 45 / 100).max(1);
        let first = total.saturating_sub(shown);
        let mut wave = div().flex().items_center().gap(u(sp_2)).h(u(24.));
        for i in 0..bars {
            let played = i < shown;
            let h = if played {
                let k = (first + i) as f32;
                let x = (k * 1.7 + k * k * 0.31).sin().abs();
                4.0 + 16.0 * x * if i + 3 > shown { (secs * 9.0).sin().abs() * 0.6 + 0.4 } else { 1.0 }
            } else {
                2.5
            };
            let i = if played { 0 } else { bars };
            wave = wave.child(div().w(u(2.5)).h(u(h)).rounded(u(1.25)).bg(if i < bars { t.text1 } else { t.text3 }));
        }
        let cancel = {
            let e = this.clone();
            icon_button(format!("{id}-rec-cancel"), "x", t.text3, move |_, cx| e.update(cx, |c, cx| c.stop_recording(false, cx)), window, cx)
        };
        let send = {
            let e = this.clone();
            accent_send(format!("{id}-rec-send"), false, move |_, cx| e.update(cx, |c, cx| c.stop_recording(true, cx)), window, cx)
        };
        div()
            .relative()
            .w_full()
            .h(u(PILL_H))
            .rounded(u(PILL_H / 2.))
            .bg(t.composer_box.opacity(FILL_ALPHA))
            .border(crate::units::hair(1.))
            .border_color(t.border_composer)
            .shadow(t.shadow_composer())
            .flex()
            .items_center()
            .pl(u(sp_5))
            .pr(u(8.))
            .child(cancel)
            .child(div().ml(u(sp_8)).size(u(6.)).rounded_full().bg(t.record))
            .child(mono(timer, 12., t.text1).ml(u(8.)))
            .child(div().ml(u(32.)).flex_1().overflow_hidden().child(wave).children(probe))
            .child(div().w(u(10.)))
            .child(send)
            .into_any_element()
    }

    /// What `menu` lists, without its surface: [`Self::menu_overlay`] puts it on the popover shell that grows and shrinks.
    fn menu_content(&self, menu: &Menu, this: &Entity<Composer>, window: &mut Window, cx: &mut App) -> Option<(gpui::Stateful<gpui::Div>, bool)> {
        let t = cx.theme().clone();
        let id = self.id.clone();
        let (panel, at_right): (gpui::Stateful<gpui::Div>, bool) = match menu {
            Menu::None => return None,
            Menu::Add => {
                let mut p = div().id(gpui::ElementId::Name(format!("{id}-add-menu").into())).w(u(250.)).p(u(6.)).occlude();
                p = p.child(menu_label("Add", cx));
                for (i, (glyph, text, hint)) in Self::ADD_ITEMS.iter().enumerate() {
                    if i == 2 {
                        p = p.child(menu_divider(cx));
                    }
                    let e = this.clone();
                    let e2 = this.clone();
                    let mut row = menu_row(gpui::ElementId::Name(format!("{id}-add-{i}").into()), *text, cx)
                        // What the add menu adds wears the painted tool tile, as tools do.
                        .leading(div().debug_selector({ let sel = format!("{id}-add-tile-{i}"); move || sel }).child(crate::icons::tool_tile(glyph, MENU_TILE)))
                        .highlighted(self.highlight == i)
                        .on_enter(move |_, cx| e2.update(cx, |c, cx| {
                            c.highlight = i;
                            cx.notify();
                        }))
                        .on_click(move |_, _, cx| e.update(cx, |c, cx| c.pick(i, cx)));
                    if !hint.is_empty() {
                        row = row.hint(label(*hint, Role::META, t.text3));
                    }
                    p = p.child(row);
                }
                (p, false)
            }
            Menu::Mention { query, .. } => {
                let items = self.mention_matches(query);
                if items.is_empty() {
                    return None;
                }
                let menu_sel = format!("{id}-mention-menu");
                let mut p = div()
                    .id(gpui::ElementId::Name(menu_sel.clone().into()))
                    .debug_selector(move || menu_sel.clone())
                    .w(u(MENTION_W))
                    .p(u(6.))
                    .occlude();
                let mut rows = div().flex().flex_col();
                for (i, m) in items.iter().enumerate() {
                    // Reason's heads: each kind's rows under one head.
                    let group = mention_group(m);
                    if !group.is_empty() && (i == 0 || mention_group(&items[i - 1]) != group) {
                        let head_sel = format!("{id}-mention-head-{group}");
                        rows = rows.child(crate::controls::menu::menu_label(group, cx).debug_selector(move || head_sel.clone()));
                    }
                    let face_sel = format!("{id}-mention-face-{i}");
                    let face: AnyElement = match &m.face {
                        // The Pilot's tile beside the person's disc: one face slot (council 104r).
                        // A Pilot is its bare mark (no shape around a Pilot).
                        Face::Mark(mk) => div().flex_none().size(u(MENTION_FACE)).flex().items_center().justify_center().debug_selector(move || face_sel.clone()).child(crate::icons::mark(*mk, MENTION_FACE - 2., &t)).into_any_element(),
                        Face::Person { initials, fill } => crate::marks::person_disc(initials.clone(), *fill, MENTION_FACE, face_sel.clone()).into_any_element(),
                        Face::Device { .. } => div()
                            .flex_none()
                            .size(u(MENTION_FACE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .debug_selector(move || face_sel.clone())
                            .child(crate::icons::tool_tile("laptop", MENTION_FACE - 2.))
                            .into_any_element(),
                        // A routine, plugin or tool: its painted tool tile.
                        Face::Icon(g) if crate::logos::key(g).is_none() && *g != "at" => div()
                            .flex_none()
                            .size(u(MENTION_FACE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .debug_selector(move || face_sel.clone())
                            .child(crate::icons::tool_tile(g, MENTION_FACE - 2.))
                            .into_any_element(),
                        // An agent's logo in the theme's logo tint, as the Add menu draws it.
                        Face::Icon(g) => div()
                            .flex_none()
                            .size(u(MENTION_FACE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .debug_selector(move || face_sel.clone())
                            .child(crate::logos::logo(g, 16., &t).map(|l| l.into_any_element()).unwrap_or_else(|| icon(g, 16., t.text2).into_any_element()))
                            .into_any_element(),
                    };
                    // A shared handle is never a guess: the ambiguous row chips provider and owner
                    // together beside the hint.
                    let mut hint = div().flex().items_center().gap(u(sp_3));
                    if ambiguous(&self.config.mentions, &m.name) {
                        let provider_sel = format!("{id}-mention-provider-{i}");
                        let owner_sel = format!("{id}-mention-owner-{i}");
                        let chip_sel = format!("{id}-mention-owner-chip-{i}");
                        let logo = crate::logos::logo(&m.provider, 12., &t);
                        if logo.is_some() || !m.owner.is_empty() {
                            let mut chip = div()
                                .flex_none()
                                .h(u(20.))
                                .px(u(sp_3))
                                .gap(u(sp_2))
                                .flex()
                                .items_center()
                                .rounded(u(radius::CHIP))
                                .bg(t.pill)
                                .debug_selector(move || chip_sel.clone());
                            if let Some(l) = logo {
                                chip = chip.child(div().debug_selector(move || provider_sel.clone()).child(l));
                            }
                            if !m.owner.is_empty() {
                                chip = chip.child(label(m.owner.clone(), Role::META, t.text2).debug_selector(move || owner_sel.clone()));
                            }
                            hint = hint.child(chip);
                        }
                    }
                    if m.face == (Face::Device { online: true }) {
                        let dot_sel = format!("{id}-mention-online-{i}");
                        hint = hint.child(crate::controls::signal_dot(t.ok_dot).debug_selector(move || dot_sel.clone()));
                    }
                    // The head names a grouped row's kind, so a row says its hint only when it is more than that kind (a
                    // person's "Away"), or when it has no head.
                    if group.is_empty() || kind_group(&m.hint).is_empty() {
                        let hint_sel = format!("{id}-mention-hint-{i}");
                        hint = hint.child(label(m.hint.clone(), Role::META, t.text3).debug_selector(move || hint_sel.clone()));
                    }
                    let e = this.clone();
                    let e2 = this.clone();
                    let row_sel = format!("{id}-mention-row-{i}");
                    rows = rows.child(
                        div().mb(u(super::pick_list::ROW_GAP)).debug_selector(move || row_sel.clone()).child(
                            menu_row(gpui::ElementId::Name(format!("{id}-mention-{i}").into()), m.name.clone(), cx)
                                .text(mention_text(&m.name, &m.detail, format!("{id}-mention-detail-{i}"), &t, window))
                                .face(face, MENTION_FACE)
                                .height(MENTION_ROW)
                                .hint(hint)
                                .highlighted(self.highlight == i)
                                .on_enter(move |_, cx| e2.update(cx, |c, cx| {
                                    c.highlight = i;
                                    cx.notify();
                                }))
                                .on_click(move |_, _, cx| e.update(cx, |c, cx| c.pick(i, cx))),
                        ),
                    );
                }
                let rows_id = format!("{id}-mention-rows");
                p = p.child(div().id(gpui::ElementId::Name(rows_id.into())).max_h(u(MENTION_LIST_H)).overflow_y_scroll().child(rows));
                (p, false)
            }
            Menu::Slash { query } => {
                let items = self.command_matches(query);
                if items.is_empty() {
                    return None;
                }
                let mut rows = slash_rows(&items, &self.agent_group);
                pick_list::fit_descs(&mut rows, SLASH_W - 2.0 * sp_3, window);
                let (e, e2) = (this.clone(), this.clone());
                let hover: Pick = Rc::new(move |i, _, cx| {
                    e2.update(cx, |c, cx| {
                        if c.highlight != i {
                            c.highlight = i;
                            cx.notify();
                        }
                    })
                });
                let pick: Pick = Rc::new(move |i, _, cx| e.update(cx, |c, cx| c.pick(i, cx)));
                // The list is cut to a share of the window and scrolls inside itself.
                let window_h = f32::from(window.viewport_size().height) / crate::units::zoom();
                let max_h = pick_list::cap(window_h);
                let list = pick_list(&format!("{id}-cmd"), &rows, Some(self.highlight), &self.slash, max_h, hover, pick, cx);
                let p = div().id(gpui::ElementId::Name(format!("{id}-slash-menu").into())).w(u(SLASH_W)).p(u(sp_3)).debug_selector({ let sel = format!("{id}-slash-menu"); move || sel }).occlude().child(list);
                (p, false)
            }
        };
        Some((panel, at_right))
    }

    /// The open menu, and the one just closed while it leaves: each on the popover's surface, grown from the box's corner
    /// as every kit menu grows from its anchor: from the scale of the shared
    /// drop-in ([`present::POP`]) as it fades in, back toward it as it fades out, at once under
    /// reduced motion. GPUI has no transform, so the surface is sized to that share of the menu's measured size and the
    /// menu is pinned to the corner inside it, as the overlay layer's `scaled_frame` does.
    fn menu_overlay(&mut self, this: &Entity<Composer>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let reduce = cx.reduce_motion();
        let kind = std::mem::discriminant(&self.menu);
        if self.menu == Menu::None {
            if self.shown_menu != Menu::None && !reduce {
                if let Some(size) = self.menu_size.get() {
                    let mut pose = self.call_in;
                    pose.hide(reduce);
                    self.menu_out = Some((self.shown_menu.clone(), pose, size));
                }
            }
        } else {
            if kind != std::mem::discriminant(&self.shown_menu) {
                // People open things several times in a row: the menu that just closed, opened
                // again while it leaves (an @ typed, cleared and typed again), turns back in from where it is, with its
                // size; any other comes in fresh.
                match self.menu_out.take() {
                    Some((m, pose, size)) if std::mem::discriminant(&m) == kind => {
                        self.call_in = pose;
                        self.menu_size.set(Some(size));
                    }
                    _ => {
                        self.call_in = Appear::hidden(present::POP);
                        self.menu_size.set(None);
                    }
                }
                self.call_in.show(reduce);
            }
            self.menu_out = None;
        }
        self.shown_menu = self.menu.clone();
        if self.menu_out.as_ref().is_some_and(|(_, pose, _)| pose.gone()) {
            self.menu_out = None;
        }
        let mut layers: Vec<AnyElement> = Vec::new();
        if let Some((menu, pose, size)) = self.menu_out.clone() {
            pose.tick(window);
            if let Some((content, at_right)) = self.menu_content(&menu, this, window, cx) {
                let catcher = div().absolute().left_0().top_0().size_full().occlude();
                let shell = self.menu_shell(content.child(catcher), Some(size), pose.scale(), pose.alpha(), "menu-ghost", cx);
                layers.push(self.place_menu(shell, at_right));
            }
        }
        let live = self.menu.clone();
        if let Some((content, at_right)) = self.menu_content(&live, this, window, cx) {
            let pose = self.call_in;
            pose.tick(window);
            let (s, k) = (if reduce { 1.0 } else { pose.scale() }, pose.alpha());
            let size = self.menu_size.clone();
            let measure = gpui::canvas(move |b, _, _| size.set(Some(b.size)), |_, _, _, _| {}).absolute().left_0().top_0().size_full();
            let close = {
                let e = this.clone();
                move |_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App| e.update(cx, |c, cx| {
                    c.menu = Menu::None;
                    cx.notify();
                })
            };
            let content = content.relative().on_mouse_down_out(close).child(measure);
            let shell = self.menu_shell(content, self.menu_size.get(), s, k, "menu-shell", cx);
            layers.push(self.place_menu(shell, at_right));
        }
        (!layers.is_empty()).then(|| div().absolute().left_0().top(px(0.)).size(px(0.)).children(layers).into_any_element())
    }

    /// The popover's surface for `content` at scale `s` and opacity `a`: sized to `s` of the menu's `size` with the
    /// menu pinned to its bottom-left corner inside (the corner it grows from), or around the menu once whole.
    fn menu_shell(&self, content: gpui::Stateful<gpui::Div>, size: Option<gpui::Size<gpui::Pixels>>, s: f32, a: f32, sel: &str, cx: &App) -> AnyElement {
        let sel = format!("{}-{sel}", self.id);
        let shell = popover(cx).relative().opacity(a).debug_selector(move || sel.clone());
        match size {
            Some(size) if s < 1.0 => {
                let line = f32::from(crate::units::hair(0.5)) * 2.0;
                shell
                    // Whole pixels, so the edge at the corner lands where it does once whole.
                    .w(px((f32::from(size.width) * s + line).round()))
                    .h(px((f32::from(size.height) * s + line).round()))
                    .overflow_hidden()
                    .child(div().absolute().left_0().bottom_0().child(content))
                    .into_any_element()
            }
            _ => shell.child(content).into_any_element(),
        }
    }

    /// A menu's surface where it stands: `MENU_ABOVE` over the box, `MENU_INSET` in from its corner.
    fn place_menu(&self, shell: AnyElement, at_right: bool) -> AnyElement {
        let anchor = if at_right { Anchor::BottomRight } else { Anchor::BottomLeft };
        let x = if at_right { u(self.column - 86.) } else { u(MENU_INSET) };
        // Scene renders stitch window-sized tiles; the deferred/anchored draw anchors in window space
        // and lands once per tile, so a staged scene draws the menu in the canvas flow instead.
        let menu = if INLINE_MENU.with(|c| c.get()) {
            div().absolute().bottom(px(8.)).child(shell).into_any_element()
        } else {
            deferred(anchored().anchor(anchor).offset(point(px(0.), -u(MENU_ABOVE))).child(shell)).with_priority(2).into_any_element()
        };
        div().absolute().left(x).top(px(0.)).size(px(0.)).child(menu).into_any_element()
    }
}

/// The tool tile a menu row leads with.
pub const MENU_TILE: f32 = 20.0;

/// A skill's tile glyph by the words in its name, so a list of skills reads at a glance; the spark when none fit.
fn skill_glyph(name: &str) -> &'static str {
    let n = name.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| n.contains(x));
    if has(&["review", "verify", "check", "test"]) {
        "check"
    } else if has(&["commit", "pr-", "branch", "merge", "git"]) {
        "git-branch"
    } else if has(&["design", "write", "draft", "doc", "notes", "summary"]) {
        "pencil"
    } else if has(&["perf", "budget", "stats", "usage"]) {
        "bar-chart"
    } else if has(&["handoff", "share", "message", "chat"]) {
        "message"
    } else if has(&["migrate", "build", "update", "sync"]) {
        "refresh"
    } else if has(&["run", "deploy", "launch"]) {
        "terminal"
    } else {
        "sparkle"
    }
}

/// The glyph a command's tile wears: a skill the spark, a workspace command the terminal, a built-in by what it does.
pub fn command_glyph(c: &Command) -> &'static str {
    match c.kind {
        CommandKind::Skill => skill_glyph(&c.name),
        CommandKind::Command | CommandKind::Agent => "terminal",
        CommandKind::Slash => match c.name.trim_start_matches('/') {
            "clear" | "new" | "reset" => "refresh",
            "compact" | "summary" => "layers",
            "status" | "usage" | "cost" => "bar-chart",
            "goal" => "goal",
            "model" => "sparkle",
            "help" => "message",
            "files" | "file" => "file",
            _ => "terminal",
        },
    }
}

/// The `/` list's rows: a glyph-less row per command, grouped by what it is (skills, workspace commands, built-ins).
fn slash_rows(items: &[Command], agent: &str) -> Vec<PickRow> {
    items
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let group = match c.kind {
                CommandKind::Skill => "Skills",
                CommandKind::Command => "Commands",
                CommandKind::Slash => "Built in",
                CommandKind::Agent if agent.is_empty() => "Agent",
                CommandKind::Agent => agent,
            };
            // Reason's `/` list, pixel for pixel: a quiet line glyph, no tile.
            PickRow::new(format!("{i}"), c.name.clone()).lead(command_glyph(c)).desc(c.description.clone()).group(group)
        })
        .collect()
}

thread_local! {
    static INLINE_MENU: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Scene renders only: this process's menus draw inline, not deferred (shot tiles stitch one draw).
pub fn inline_menus() {
    INLINE_MENU.with(|c| c.set(true));
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let this = cx.entity();
        // A box folded to nothing opens no menu either: it would float over the pane beside it.
        let folded_away = (0.0..FOLDED_W).contains(&self.box_w.get());
        let overlay = if folded_away { None } else { self.menu_overlay(&this, window, cx) };
        let keys = {
            let up = this.clone();
            let down = this.clone();
            let accept = this.clone();
            let tab = this.clone();
            let open = this.clone();
            let stash = this.clone();
            div()
                .on_action(move |_: &StashPrompt, _, cx| {
                    if !stash.update(cx, |c, cx| c.stash_prompt(cx)) {
                        cx.propagate();
                    }
                })
                .on_action(move |_: &OpenModelMenu, window, cx| {
                    let (hook, slot, shown) = {
                        let c = open.read(cx);
                        (c.on_model.clone(), c.model_slot.clone(), !c.config.model.is_empty())
                    };
                    if let (Some(h), true) = (hook, shown) {
                        let rect = slot.rect(cx);
                        h(rect, window, cx);
                    }
                })
                .capture_action(move |_: &text_area::Up, _, cx| {
                    up.update(cx, |c, cx| {
                        if c.menu_len(cx) > 0 {
                            c.move_highlight(-1, cx);
                            cx.stop_propagation();
                        } else if c.step_prompt_history(true, cx) {
                            cx.stop_propagation();
                        }
                    })
                })
                .capture_action(move |_: &text_area::Down, _, cx| {
                    down.update(cx, |c, cx| {
                        if c.menu_len(cx) > 0 {
                            c.move_highlight(1, cx);
                            cx.stop_propagation();
                        } else if c.step_prompt_history(false, cx) {
                            cx.stop_propagation();
                        }
                    })
                })
                .capture_action(move |_: &text_area::Submit, _, cx| {
                    accept.update(cx, |c, cx| {
                        if c.menu_len(cx) > 0 && matches!(c.menu, Menu::Add | Menu::Mention { .. } | Menu::Slash { .. }) {
                            let i = c.highlight;
                            c.pick(i, cx);
                            cx.stop_propagation();
                        }
                    })
                })
                .capture_action(move |_: &text_area::Tab, _, cx| {
                    tab.update(cx, |c, cx| {
                        if c.menu_len(cx) > 0 {
                            let i = c.highlight;
                            c.pick(i, cx);
                            cx.stop_propagation();
                        }
                    })
                })
        };
        let tab = self.stash_tab(window, cx);
        let box_w = self.box_w.clone();
        // A box drawn at a new width draws once more, so the pill grows by the room it has now.
        let width = gpui::canvas(
            move |b, window, _| {
                let w = f32::from(b.size.width) / crate::units::zoom();
                if (box_w.replace(w) - w).abs() > 0.5 {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        // Centred on its column whatever its own width, never left-aligned.
        let base = keys.relative().w_full().max_w(u(self.column)).mx_auto().children(overlay).child(self.box_slot.probe()).child(width).children(tab);
        if let Some(start) = self.recording() {
            return base.child(self.recording_bar(start, &this, window, cx));
        }
        // A column folded narrower than the plus and send together (a pane beside it at the smallest window) draws no
        // box: its controls would lie over whatever is beside it.
        if (0.0..FOLDED_W).contains(&self.box_w.get()) {
            return base;
        }
        let focus_area = {
            let a = self.area.clone();
            move |_: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
                let f = a.read(cx).focus_handle_ref().clone();
                window.focus(&f, cx);
                // A focusable page under the box (a board) takes no focus from it (the two-layer box's row
                // under the words is box too, and a click there landed on the page).
                window.prevent_default();
            }
        };
        self.tail_w.set(self.tail_fit(window).1);
        let grown = self.wants_grown(window, cx);
        let max_lines = if self.collapsed { 1 } else { 6 };
        if self.area.read(cx).style.max_lines != max_lines {
            self.area.update(cx, |a, _| a.style.max_lines = max_lines);
        }
        let focused = self.area.read(cx).focus_handle_ref().is_focused(window);
        let focus_target = if focused { 1.0 } else { 0.0 };
        if (self.focus_tween.target() - focus_target).abs() > 0.01 {
            self.focus_tween.to(focus_target, motion::fade(motion::ease::RING.dur, cx.reduce_motion()), motion::ease::RING.curve);
        }
        let ready = !(self.area.read(cx).is_empty() && self.attachments.is_empty() && !self.blank_sends);
        let ready_target = if ready { 1.0 } else { 0.0 };
        if (self.ready_tween.target() - ready_target).abs() > 0.01 {
            self.ready_tween.to(ready_target, motion::fade(motion::ease::HOVER.dur, cx.reduce_motion()), motion::ease::HOVER.curve);
        }
        if self.focus_tween.active() || self.ready_tween.active() {
            window.request_animation_frame();
        }
        // Focus is one quiet step, never a bright, thick ring.
        let (a, b, k) = (t.border_composer, t.border_input, self.focus_tween.value());
        let border = gpui::hsla(b.h, b.s, a.l + (b.l - a.l) * k, a.a + (b.a - a.a) * k);
        let chips = self.chips(&this, cx);
        // The box moves to a new height on a spring with a slight overshoot: it grows up as the words wrap, with a
        // little bounce as a chat starts, and a wrap mid-move carries on at the speed it has. It folds and opens with
        // the reader on the size spring, and moves at once under reduced motion.
        let target = if grown { self.height(cx) } else { PILL_H };
        let refolded = std::mem::replace(&mut self.drawn_folded, self.folded) != self.folded;
        if cx.reduce_motion() || self.drawn_h < 0.0 {
            self.grow = None;
        } else if (target - self.drawn_h).abs() > 0.5 {
            let mut h = self.grow.unwrap_or_else(|| motion::Sprung::new(self.drawn_h).resting_within(0.25));
            h.to(target, if refolded { motion::spring::SIZE } else { motion::spring::GROW });
            self.grow = Some(h);
        }
        self.drawn_h = target;
        let moving = self.grow.map(|h| h.value());
        if self.grow.is_some_and(|h| h.active()) {
            window.request_animation_frame();
        } else {
            self.grow = None;
        }
        let shell = div()
            .relative()
            .w_full()
            .bg(t.composer_box.opacity(FILL_ALPHA))
            // Reason's light box wears a 1px edge; dark keeps the device hairline.
            .border(crate::units::hair(if t.mode == crate::theme::Mode::Light { 1.0 } else { 0.5 }))
            .border_color(border)
            .shadow(t.shadow_composer())
            .cursor_text()
            .on_mouse_down(gpui::MouseButton::Left, focus_area)
            .debug_selector({
                let id = format!("{}-box", self.id);
                move || id
            })
            // The whole box takes a dropped file (the text area's own target covers only its lines): it goes in at the
            // caret as the owner's words for it, as a drop on the text does; with no paths hook, nothing happens.
            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                let area = this.area.clone();
                area.update(cx, |a, cx| a.insert_paths(paths.paths(), window, cx));
                let f = area.read(cx).focus_handle_ref().clone();
                window.focus(&f, cx);
            }));
        if !grown {
            // The pill: + 6 in, chips and text from 48, the mic and send ending 6 from the edge.
            let right = self.right_group(&this, window, cx);
            let plus = self.plus(&this, window, cx);
            return base.child(
                shell
                    .h(u(moving.unwrap_or(PILL_H)))
                    .rounded(u(PILL_R))
                    // Held to the foot, so a box folding down to the pill keeps its controls where they stood.
                    .child(div().absolute().left(u(EDGE - LINE)).bottom(u(PLUS_TOP)).child(plus))
                    .child(
                        div()
                            .absolute()
                            .left(u(TEXT_X))
                            .right(u(self.text_right()))
                            .bottom_0()
                            // Inside the hairline, so the typed line sits on the pill's centre (it sat 1 low).
                            .h(u(PILL_H - 2.0 * LINE))
                            .flex()
                            .items_center()
                            .gap(u(6.))
                            // Nothing of the line draws past its slot, behind the mic.
                            .overflow_hidden()
                            .children(chips)
                            .child(div().flex_1().min_w(u(80.)).overflow_hidden().debug_selector({
                                let s = format!("{}-text", self.id);
                                move || s
                            }).child(self.area.clone())),
                    )
                    .child(div().absolute().right(u(EDGE - LINE)).bottom(u(PLUS_TOP)).child(right)),
            );
        }
        // The grown box (111): chip row with the collapse chevron, up to 6 lines, the bottom bar.
        let has_chips = !chips.is_empty();
        let chevron = {
            let e = this.clone();
            icon_button(
                format!("{}-collapse", self.id),
                if self.collapsed { "chevron-up" } else { "chevron-down" },
                t.text2,
                move |_, cx| e.update(cx, |c, cx| {
                    c.collapsed = !c.collapsed;
                    cx.notify();
                }),
                window,
                cx,
            )
        };
        let right = self.right_group(&this, window, cx);
        let plus = self.plus(&this, window, cx);
        let body = div()
                .flex()
                .flex_col()
                .when(has_chips, |d| {
                    d.child(
                        div()
                            .pt(u(sp_5))
                            .pl(u(12.))
                            .pr(u(14.))
                            .flex()
                            .items_center()
                            .child(div().flex_1().flex().flex_wrap().gap(u(6.)).children(chips))
                            .child(chevron),
                    )
                })
                .child(div().pl(u(GROWN_LEFT)).pr(u(16.)).pt(u(GROWN_TOP)).debug_selector({
                    let s = format!("{}-words", self.id);
                    move || s
                }).child(self.area.clone()))
                .child(
                    // The + and send sit in the corners as they do in the pill, EDGE in from both edges, so each round
                    // button is concentric with its GROWN_R corner (14 and 12 in, 9 up).
                    div()
                        .h(u(GROWN_BAR_H))
                        .pb(u(EDGE - LINE))
                        .px(u(EDGE - LINE))
                        .flex()
                        .items_end()
                        .child(plus)
                        .child(div().flex_1())
                        .child(right),
                );
        let shell = shell.rounded(u(GROWN_R));
        // The box is its height of the moment and its body stands on the box's foot, so it grows up as it moves and
        // stands the same at rest.
        base.child(shell.h(u(moving.unwrap_or(target))).overflow_hidden().child(body.absolute().left_0().right_0().bottom_0()))
    }
}

/// Lets screens freeze the composer in a state (scene renders): text, attachments, recording.
impl Composer {
    pub fn stage(&mut self, text: &str, attachments: &[&str], recording_secs: Option<u64>, cx: &mut Context<Self>) {
        self.attachments = attachments.iter().map(|a| Attachment::new(a.to_string())).collect();
        // Scenes freeze the axis outright (a posed state, not a transition); the run flag is kept.
        self.mode = match recording_secs {
            Some(s) => ComposerMode::Recording { since: motion::now() - Duration::from_secs(s), running: self.running() },
            None if self.running() => ComposerMode::Running,
            None => ComposerMode::Compose,
        };
        self.area.update(cx, |a, cx| a.set_text(text, cx));
        self.menu = Menu::None;
        cx.notify();
    }
}

/// Reason's `@` heads: the head a row stands under; a person is under People
/// whatever their hint says (their status or role), and a kind with no head has none.
fn mention_group(m: &Mention) -> &'static str {
    if matches!(m.face, Face::Person { .. }) {
        return "People";
    }
    kind_group(&m.hint)
}

/// The head a kind's word names, or none.
fn kind_group(hint: &str) -> &'static str {
    match hint {
        "Session" => "Sessions",
        "Pilot" | "Agent" => "Pilots",
        "Person" => "People",
        "Routine" => "Routines",
        // Typing @ can link the devices: linked computers.
        "Device" => "Devices",
        "Plugin" => "Plugins",
        "Setting" => "Settings",
        _ => "",
    }
}

/// How much of a mention row's detail stays whole before a long name gives way: a state ("Needs you", "Working", "PR
/// ready") or a short when reads whole; a longer detail keeps this much and ends in an ellipsis.
const MENTION_DETAIL_KEEP: f32 = 96.0;

/// A mention row's words: the name, then its detail in the quiet ink. Both take their natural width when the row has
/// room. When it has not, the name gives way first and ends in an ellipsis, so a short detail reads whole (a
/// session's "Needs you" read "Ne..." beside a long title); a long detail keeps `MENTION_DETAIL_KEEP` and ends in an
/// ellipsis at the row's width, never a letter cut ("Workin").
fn mention_text(name: &SharedString, detail: &SharedString, detail_sel: String, t: &crate::Theme, window: &Window) -> gpui::Div {
    let words = label(name.clone(), crate::controls::menu::TEXT, t.text1).flex_shrink(1.).min_w(px(0.)).overflow_hidden().text_ellipsis();
    let mut d = div().flex_1().flex().items_center().min_w(px(0.)).overflow_hidden().whitespace_nowrap().gap(u(sp_3)).child(words);
    if !detail.is_empty() {
        let keep = crate::typeface::text_width(detail, super::pick_list::DESC, window).min(MENTION_DETAIL_KEEP).ceil();
        d = d.child(label(detail.clone(), super::pick_list::DESC, t.text3).flex_1().min_w(u(keep)).overflow_hidden().whitespace_nowrap().text_ellipsis().debug_selector(move || detail_sel.clone()));
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Typing @ can link the devices: a linked computer stands under
    /// its own Devices head.
    #[test]
    fn a_device_stands_under_devices() {
        assert_eq!(kind_group("Device"), "Devices");
        assert_eq!(kind_group("Pilot"), "Pilots", "control");
    }

    /// Reason's `/` and `@` menus as its live app computes them (demo.reasonmachines.com, Nov 27 2026): 360 wide, 28 px
    /// rows (the kit list's), a 16 px lead, 13 in from the box and 8 above it, at most 320 tall. Contract change (the
    /// kit's menu motion everywhere): it no longer rises Reason's 6 as it fades in;
    /// it grows from the box's corner as every kit menu does.
    #[test]
    fn the_slash_and_mention_menus_are_reasons() {
        const REASON: (f32, f32, f32, f32, f32, f32) = (360.0, 28.0, 16.0, 13.0, 8.0, 320.0);
        assert_eq!((SLASH_W, MENTION_ROW, MENTION_FACE, MENU_INSET, MENU_ABOVE, MENTION_LIST_H), REASON);
        assert_eq!((MENTION_W, MENTION_ROW), (SLASH_W, super::super::pick_list::ROW), "one width and one row for both lists");
    }

    #[test]
    fn the_length_cap_counts_characters_of_the_trimmed_prompt() {
        let at = "a".repeat(MAX_PROMPT_CHARS);
        assert_eq!(prompt_excess(&at), None, "exactly the cap fits");
        assert_eq!(prompt_excess(&format!("  {at}\n\n")), None, "the ends are trimmed, as a send trims them");
        assert_eq!(prompt_excess(&format!("{at}b")), Some(1));
        // Characters, not bytes: an accented letter is one.
        assert_eq!(prompt_excess(&"\u{e9}".repeat(MAX_PROMPT_CHARS)), None);
        assert_eq!(too_long_line(1), "Prompt is 1 character over the 120,000-character limit. Shorten or split it before sending.");
        assert_eq!(too_long_line(1204), "Prompt is 1,204 characters over the 120,000-character limit. Shorten or split it before sending.");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000_000), "1,000,000");
    }

    #[test]
    fn triggers_read_the_token_before_the_caret() {
        assert_eq!(trigger("@Res", 4), Some(Trigger::Mention { start: 0, query: "Res".into() }));
        assert_eq!(trigger("ask @at", 7), Some(Trigger::Mention { start: 4, query: "at".into() }));
        assert_eq!(trigger("ask @atlas now", 14), None);
        assert_eq!(trigger("/bt", 3), Some(Trigger::Slash { query: "bt".into() }));
        assert_eq!(trigger("say /btw", 8), None, "commands only at the start");
        assert_eq!(trigger("", 0), None);
        assert_eq!(trigger("caf\u{e9} @", 7), Some(Trigger::Mention { start: 6, query: String::new() }));
    }

    #[test]
    fn commands_split_from_their_argument() {
        let cmds = vec![
            Command { name: "/btw".into(), description: "Ask a side question".into(), immediate: false, kind: CommandKind::Slash, insert: None },
            Command { name: "/stop".into(), description: "Stop the run".into(), immediate: true, kind: CommandKind::Slash, insert: None },
        ];
        assert_eq!(split_command("/btw why the free tier?", &cmds), Some(("/btw".into(), "why the free tier?")));
        assert_eq!(split_command("/stop", &cmds), Some(("/stop".into(), "")));
        assert_eq!(split_command("/nope x", &cmds), None);
        assert_eq!(split_command("plain text", &cmds), None);
    }

    /// T14: the `/` list filters fuzzily by what follows the slash, and only the built-in slash entries run as commands
    /// (a skill or a workspace command sends as text).
    #[test]
    fn the_slash_list_filters_fuzzily_and_only_slash_entries_run() {
        assert!(fuzzy("pl", "/plan") && fuzzy("/pn", "/plan") && fuzzy("PL", "plan") && fuzzy("", "/x"));
        assert!(!fuzzy("pl", "/queue") && !fuzzy("lp", "/plan"));
        let mut cmds = vec![Command { name: "/ship".into(), description: String::new().into(), immediate: false, kind: CommandKind::Command, insert: None }];
        assert_eq!(split_command("/ship now", &cmds), None, "a workspace command is plain text to the agent");
        cmds[0].kind = CommandKind::Slash;
        assert!(split_command("/ship now", &cmds).is_some());
    }

    #[test]
    fn attachment_kinds_come_from_the_extension() {
        assert_eq!(Attachment::new("pricing-v2.pdf").kind(), "PDF");
        assert_eq!(Attachment::new("plans.csv").kind(), "CSV");
        assert_eq!(Attachment::new("README").kind(), "FILE");
    }

    struct Boxed(Entity<Composer>);

    impl Render for Boxed {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(self.0.clone())
        }
    }

    /// The box at the window's foot, as every chat surface stands it, so its menus open above it.
    struct Low(Entity<Composer>);

    impl Render for Low {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().flex().flex_col().justify_end().child(self.0.clone())
        }
    }

    /// 372: a person and a bot sharing a handle offer the bot first; every ambiguous row is marked so
    /// the picker can chip provider and owner and never guess.
    #[test]
    fn the_mention_list_puts_a_bot_before_a_same_named_person_and_marks_ambiguity() {
        let bot = |provider: &str, owner: &str| Mention { name: "Riley".into(), hint: "Pilot".into(), face: Face::Icon("at"), provider: provider.into(), owner: owner.into(), detail: "".into(), insert: None };
        let person = || Mention { name: "Riley".into(), hint: "Design".into(), face: Face::Icon("at"), provider: "".into(), owner: "".into(), detail: "".into(), insert: None };
        // The catalogue lists the person first; the tie-break still offers the bot first.
        let got = mention_matches(&[person(), bot("codex", "Bo")], "riley");
        assert!(got[0].bot() && got[0].provider == "codex", "the bot wins the tie");
        assert!(ambiguous(&[person(), bot("codex", "Bo")], "Riley") && !ambiguous(&[person(), bot("codex", "Bo")], "Someone"));
        // Two bots on one handle keep catalogue order between themselves.
        let got = mention_matches(&[bot("claude", "Ana"), bot("codex", "Bo")], "");
        assert_eq!((got[0].provider.as_ref(), got[1].provider.as_ref()), ("claude", "codex"));
        // Catalogue order stands when no handles collide.
        let rows = vec![
            Mention { name: "Scout".into(), hint: "Pilot".into(), face: Face::Icon("at"), provider: "claude".into(), owner: "".into(), detail: "".into(), insert: None },
            Mention { name: "Ana".into(), hint: "Design".into(), face: Face::Icon("at"), provider: "".into(), owner: "".into(), detail: "".into(), insert: None },
        ];
        assert_eq!(mention_matches(&rows, "").iter().map(|m| m.name.as_ref()).collect::<Vec<_>>(), ["Scout", "Ana"]);
    }

    /// Contract change (Reason's `/` box pixel for pixel; was the Nov 17 tool tile on `/`
    /// rows): a `/` row leads with Reason's quiet line glyph, chosen by what it does; the add menu keeps its tiles.
    #[gpui::test]
    fn commands_and_the_add_menu_wear_tool_tiles(cx: &mut gpui::TestAppContext) {
        let cmd = |name: &str, kind| Command { name: name.to_string().into(), description: "".into(), immediate: false, kind, insert: None };
        let cmds = [cmd("/clear", CommandKind::Slash), cmd("/goal", CommandKind::Slash), cmd("code-review", CommandKind::Skill), cmd("deploy", CommandKind::Command), cmd("handoff", CommandKind::Skill), cmd("brainstorm", CommandKind::Skill)];
        let rows = slash_rows(&cmds, "");
        assert!(rows.iter().all(|r| !r.tile && r.lead.is_some()), "every command row leads with a bare glyph");
        assert_eq!(rows.iter().map(|r| r.lead.unwrap()).collect::<Vec<_>>(), ["refresh", "goal", "check", "terminal", "message", "sparkle"]);
        for g in ["refresh", "goal", "sparkle", "terminal", "attach", "at", "check", "git-branch", "pencil", "bar-chart", "message"] {
            assert!(crate::icons::path(g).is_some(), "{g} draws");
            assert_ne!(crate::icons::tool_paint(g), crate::icons::tool_paint("unknown-glyph"), "{g} has its own paint");
        }
        cx.update(crate::init);
        inline_menus();
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Rc::new(vec![]), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        root.update(cx, |b, cx| b.0.update(cx, |c, cx| {
            c.menu = Menu::Add;
            cx.notify();
        }));
        for _ in 0..3 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
        for i in 0..Composer::ADD_ITEMS.len() {
            let tile = cx.debug_bounds(Box::leak(format!("cmp-add-tile-{i}").into_boxed_str())).unwrap_or_else(|| panic!("add row {i} wears a tile"));
            assert_eq!(f32::from(tile.size.width), MENU_TILE);
        }
    }

    /// T3 Code's prompt history rule (`stepComposerPromptHistory`): Up from an empty box recalls the newest prompt, then
    /// each earlier one, stopping at the oldest; Down walks back and past the newest empties the box; an edited recall
    /// or text of the person's own keeps the keys for the caret.
    #[test]
    fn prompt_history_steps_like_t3_code() {
        let e: Vec<String> = ["first", "second", "third"].map(String::from).to_vec();
        let at = |i: usize| Recalled { index: i, text: e[i].clone() };
        assert_eq!(step_history(&e, None, "", true), Some((Some(at(2)), "third".into())), "Up from empty: the newest");
        assert_eq!(step_history(&e, Some(&at(2)), "third", true), Some((Some(at(1)), "second".into())));
        assert_eq!(step_history(&e, Some(&at(0)), "first", true), None, "nothing before the oldest");
        assert_eq!(step_history(&e, Some(&at(1)), "second", false), Some((Some(at(2)), "third".into())));
        assert_eq!(step_history(&e, Some(&at(2)), "third", false), Some((None, String::new())), "past the newest: empty");
        assert_eq!(step_history(&e, None, "", false), None, "Down from a fresh box does nothing");
        assert_eq!(step_history(&e, None, "my draft", true), None, "a draft of their own is never replaced");
        assert_eq!(step_history(&e, Some(&at(1)), "second, edited", true), None, "an edited recall is theirs now");
        assert_eq!(step_history(&[], None, "", true), None, "no prompts yet");
    }

    /// The keys themselves: in an empty box Up recalls the newest prompt and Down empties it again; with an open menu
    /// Up stays the menu's; a draft of the person's own is never replaced.
    #[gpui::test]
    fn up_and_down_in_an_empty_box_walk_the_prompt_history(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Rc::new(vec![]), commands: Default::default() };
            Boxed(cx.new(|cx| {
                let mut c = Composer::new("cmp", config, cx);
                c.history = Some(Rc::new(|_| vec!["fix the nightly build".to_string(), "now the docs".to_string()]));
                c
            }))
        });
        let comp = root.read_with(cx, |b, _| b.0.clone());
        cx.update(|w, cx| {
            let f = comp.read(cx).area.read(cx).focus_handle_ref().clone();
            w.focus(&f, cx);
        });
        cx.run_until_parked();
        let text = |cx: &mut gpui::VisualTestContext| comp.read_with(cx, |c, cx| c.text(cx));
        cx.simulate_keystrokes("up");
        assert_eq!(text(cx), "now the docs");
        cx.simulate_keystrokes("up");
        assert_eq!(text(cx), "fix the nightly build");
        cx.simulate_keystrokes("up");
        assert_eq!(text(cx), "fix the nightly build", "the oldest stays");
        cx.simulate_keystrokes("down");
        assert_eq!(text(cx), "now the docs");
        cx.simulate_keystrokes("down");
        assert_eq!(text(cx), "", "past the newest the box is empty again");
        comp.update(cx, |c, cx| c.set_text("my own draft", cx));
        cx.simulate_keystrokes("up");
        assert_eq!(text(cx), "my own draft", "a draft is never replaced");
    }

    /// Round-2 council: Escape stops a running turn once no menu is open; a menu takes the first Escape, and an
    /// idle composer never emits Stop.
    #[gpui::test]
    fn escape_closes_a_menu_first_then_stops_a_running_turn(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Rc::new(vec![]), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let comp = root.read_with(cx, |b, _| b.0.clone());
        let stops = Rc::new(std::cell::Cell::new(0));
        let n = stops.clone();
        cx.update(|_, cx| {
            cx.subscribe(&comp, move |_, ev: &ComposerEvent, _| {
                if matches!(ev, ComposerEvent::Stop) {
                    n.set(n.get() + 1);
                }
            })
            .detach()
        });
        let esc = |cx: &mut gpui::VisualTestContext| comp.update(cx, |c, cx| c.on_area(&TextAreaEvent::Escape, cx));
        esc(cx);
        assert_eq!(stops.get(), 0, "an idle composer has nothing to stop");
        comp.update(cx, |c, cx| {
            c.set_running(true, cx);
            c.menu = Menu::Add;
        });
        esc(cx);
        assert_eq!(stops.get(), 0, "the first Escape closes the menu");
        assert!(comp.read_with(cx, |c, _| matches!(c.menu, Menu::None)));
        esc(cx);
        assert_eq!(stops.get(), 1, "the next Escape stops the turn");
    }

    /// How a screen opens matters (send and stop once swapped in one frame): when a turn starts the stop circle fades
    /// in over the send arrow on `ease::POP_IN`, and when it ends the arrow fades back in; at rest nothing is in
    /// between, and under reduced motion the swap is at once.
    #[gpui::test]
    fn send_and_stop_swap_with_a_fade(cx: &mut gpui::TestAppContext) {
        use std::time::Instant;
        cx.update(crate::init);
        let t0 = Instant::now();
        motion::set_virtual_now(Some(t0));
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Rc::new(vec![]), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let comp = root.read_with(cx, |b, _| b.0.clone());
        let draw = |cx: &mut gpui::VisualTestContext, at: Instant| {
            motion::set_virtual_now(Some(at));
            cx.update(|w, cx| w.draw(cx).clear(cx));
        };
        draw(cx, t0);
        assert!(cx.debug_bounds("cmp-swap").is_none(), "at rest: the send arrow alone");
        let ms = |n: u64| std::time::Duration::from_millis(n);
        for (on, at) in [(true, t0 + ms(1000)), (false, t0 + ms(3000))] {
            motion::set_virtual_now(Some(at));
            comp.update(cx, |c, cx| c.set_running(on, cx));
            draw(cx, at + motion::ease::POP_IN.dur / 4);
            assert!(cx.debug_bounds("cmp-swap").is_some(), "running {on}: the new glyph fades in");
            assert_eq!(cx.debug_bounds("cmp-stop").is_some(), on, "running {on}: the glyph it becomes is the one drawn");
            draw(cx, at + ms(1000));
            assert!(cx.debug_bounds("cmp-swap").is_none(), "running {on}: then it rests");
        }
        cx.update(|_, cx| cx.set_reduce_motion(true));
        let at = t0 + ms(5000);
        motion::set_virtual_now(Some(at));
        comp.update(cx, |c, cx| c.set_running(true, cx));
        draw(cx, at);
        assert!(cx.debug_bounds("cmp-swap").is_none() && cx.debug_bounds("cmp-stop").is_some(), "reduced motion: stop at once");
        motion::set_virtual_now(None);
    }

    /// The box's numbers are BRAND 16's Composer row, read from the book (as details.rs reads its pane).
    /// Rewritten Nov 27 2026: 32 buttons 6 in, the tail's parts, no logo and no mic in the row.
    #[test]
    fn the_box_matches_brand_16() {
        let book = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/brand/concepts/good-company/BRAND.md")).expect("BRAND.md");
        let row = book.lines().find(|l| l.starts_with("| Composer |")).expect("the Composer row");
        let number_after = |key: &str| -> f32 {
            let at = row.find(key).unwrap_or_else(|| panic!("{key:?} in {row}")) + key.len();
            row[at..].trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>().trim_end_matches('.').parse().unwrap()
        };
        assert_eq!(number_after("Height"), PILL_H, "the box's height");
        assert_eq!(number_after("round buttons"), SEND_D, "the round buttons");
        assert_eq!(number_after("buttons 32,"), EDGE, "their inset");
        assert_eq!(number_after("before send by"), MIC_GAP, "the tail to send");
        assert_eq!(number_after("Icons"), crate::icons::BOX_ICON, "the box's icons");
        assert_eq!(number_after("Corners"), GROWN_R, "the box's corners");
        assert_eq!(number_after("a bar"), GROWN_BAR_H, "the row under the words");
        assert_eq!(number_after("padding"), TAIL_PAD, "the tail's padding");
        assert_eq!(number_after("chevron"), TAIL_CHEVRON, "the tail's chevron");
        assert_eq!(number_after("dot"), TAIL_DOT, "the working dot");
        assert_eq!(TEXT_X, EDGE + SEND_D + 8.0, "the words start 8 after the plus");
        // Contract change (the model picker is what stands out, not a logo inside the chat box; the tail was once led
        // by its provider's logo): the tail is words and a chevron again, no logo.
        assert!(row.contains("at stroke 1.5") && row.contains("no logo") && row.contains("no mic"), "the stroke, no logo and no mic: {row}");
        assert!(!row.contains("provider's logo"), "no logo leads the tail: {row}");
    }

    /// A thick edge reads heavy, a much thinner one does not: the box rests on a
    /// hairline in the kit's composer border and focus eases one quiet step to the input border, never the bright
    /// `border_strong` ring.
    #[gpui::test]
    fn the_focused_box_keeps_a_quiet_hairline(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Rc::new(vec![]), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = root.read_with(cx, |b, _| b.0.clone());
        cx.update(|w, cx| {
            let f = composer.read(cx).text_focus(cx);
            w.focus(&f, cx);
        });
        for _ in 0..3 {
            motion::skip_ahead(motion::ease::RING.dur + motion::ease::RING.dur);
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
        assert_eq!(composer.read_with(cx, |c, _| (c.focus_tween.target(), c.focus_tween.value())), (1.0, 1.0), "focused, at rest");
        let boxed = cx.debug_bounds("cmp-box").expect("the box is drawn");
        let scale = cx.update(|w, _| w.scale_factor());
        let quads = cx.update(|w, _| w.painted_quads());
        let outlines: Vec<_> = quads
            .iter()
            .filter(|q| (q.bounds.origin.x.0 - f32::from(boxed.origin.x) * scale).abs() < 0.6 && (q.bounds.origin.y.0 - f32::from(boxed.origin.y) * scale).abs() < 0.6 && q.border_widths.top.0 > 0.0)
            .collect();
        assert!(!outlines.is_empty(), "the box's outline is drawn");
        let t = cx.update(|_, cx| cx.theme().clone());
        for q in outlines {
            assert!(q.border_widths.top.0 <= f32::from(crate::units::hair(0.5)) * scale + 0.01, "a hairline, not a ring: {:?}", q.border_widths.top);
            assert_ne!(q.border_color, t.border_strong, "focus is not the bright ring");
            assert_eq!(q.border_color, t.border_input, "focus is the input border, one quiet step");
        }
    }

    /// The chat box stays darker than the cards around it.
    /// Contract change (the plus reads better with a border around it; Nov 18 had made it a bare
    /// glyph): the + wears one hairline ring again.
    #[gpui::test]
    fn the_plus_is_a_ringed_glyph_on_a_darker_box(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (_root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Rc::new(vec![]), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        for _ in 0..3 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
        let plus = cx.debug_bounds("cmp-add").expect("the + is drawn");
        let scale = cx.update(|w, _| w.scale_factor());
        let quads = cx.update(|w, _| w.painted_quads());
        let rings = quads
            .iter()
            .filter(|q| (q.bounds.origin.x.0 - f32::from(plus.origin.x) * scale).abs() < 0.6 && (q.bounds.origin.y.0 - f32::from(plus.origin.y) * scale).abs() < 0.6 && q.border_widths.top.0 > 0.0)
            .count();
        // Contract change (after Reason's send bar): the + is a bare glyph again, no ring.
        assert_eq!(rings, 0, "the + draws no bordered quad");
        // Contract change (Grok's box): the + is a round button of the send circle's size. Since Nov 26 it
        // has no fill at rest (the_plus_and_mic_are_bare_and_a_box_can_drop_its_mic).
        assert_eq!(f32::from(plus.size.width), SEND_D, "the + is the round buttons' size");
        // Contract change (follow how Reason's send bar sits on its black dark theme): the dark box lifts off the
        // ground, as Reason's does; on Nov 18 it was held no lighter than a card.
        let d = crate::theme::Theme::dark();
        assert!(d.composer.l > d.bg.l + 0.05, "the dark chat box lifts off the ground");
    }

    /// 372, e2e: the person is first in the catalogue, yet the drawn picker offers the bot first and
    /// chips its provider and owner.
    #[gpui::test]
    fn the_picker_offers_the_bot_first_and_chips_ambiguous_rows(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (_root, cx) = cx.add_window_view(|_, cx| {
            let mentions = vec![
                Mention { name: "Riley".into(), hint: "Design".into(), face: Face::Person { initials: "RP".into(), fill: crate::theme::avatar::PRIYA }, provider: "".into(), owner: "".into(), detail: "".into(), insert: None },
                Mention { name: "Riley".into(), hint: "Pilot".into(), face: Face::Icon("at"), provider: "codex".into(), owner: "Bo".into(), detail: "".into(), insert: None },
            ];
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Rc::new(mentions), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = _root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_text("@Riley", cx));
        for _ in 0..3 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
        let open = composer.read_with(cx, |c, _| matches!(c.menu, Menu::Mention { .. }));
        assert!(open, "the @ menu is open");
        assert!(cx.debug_bounds("cmp-mention-provider-0").is_some(), "row 0 is the bot: it carries the provider chip");
        assert!(cx.debug_bounds("cmp-mention-owner-0").is_some(), "row 0 names the owner");
        assert!(cx.debug_bounds("cmp-mention-provider-1").is_none(), "the person's row has no provider chip");
        assert!(cx.debug_bounds("cmp-mention-owner-1").is_none());
    }

    /// Contract change (the kit's menu motion everywhere; the composer's own @, + and
    /// / menus rose 4 px and faded in over `POP_IN` and closed at once): each grows from its anchor (the box's corner) on
    /// the shared drop-in's scale (`POP.scale_from`) over `MENU_IN` as it fades in, shrinks back toward it over `MENU_OUT` as it fades
    /// out, is whole and gone at once under reduced motion, and asks for no frame at rest.
    /// Contract change (people close and open it again): the growth rides the shared drop-in's
    /// spring, which turns back from where it is, so a menu is whole once that spring rests (`spring::POP_IN`, about
    /// 310 ms) rather than when the 160 ms fade ends.
    #[gpui::test]
    fn the_composer_menus_grow_from_their_anchor_on_the_kit_menu_motion(cx: &mut gpui::TestAppContext) {
        use std::time::Duration;
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| menu_specimen(cx));
        let composer = root.read_with(cx, |b, _| b.0.clone());
        let frame = |cx: &mut gpui::VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
        let shell = |cx: &mut gpui::VisualTestContext| cx.debug_bounds("cmp-menu-shell");
        let ghost = |cx: &mut gpui::VisualTestContext| cx.debug_bounds("cmp-menu-ghost");
        let rest_frames = |cx: &mut gpui::VisualTestContext| cx.update(|w, cx| {
            w.simulate_next_frame(cx);
            w.draw(cx).clear(cx);
            w.simulate_next_frame(cx)
        });
        let at = |t0: std::time::Instant, ms: u64| motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
        let (inn, out) = (motion::ease::MENU_IN.dur.as_millis() as u64, motion::ease::MENU_OUT.dur.as_millis() as u64);
        let rest = motion::spring::POP_IN.settle.as_millis() as u64 + 30;
        let from = crate::motion::present::POP.scale_from;
        // Each pass starts a second after the last, so the virtual clock never runs back over a pass's own tweens.
        let base = std::time::Instant::now();
        let mut pass = 0;
        for reduce in [false, true] {
            cx.update(|_, cx| cx.set_reduce_motion(reduce));
            for open in ["mention", "slash", "add"] {
                pass += 1;
                let t0 = base + Duration::from_secs(pass);
                at(t0, 0);
                composer.update_in(cx, |c, w, cx| match open {
                    "mention" => c.set_text("@", cx),
                    "slash" => c.set_text("/", cx),
                    _ => c.toggle_menu(Menu::Add, w, cx),
                });
                frame(cx);
                frame(cx);
                at(t0, 10);
                frame(cx);
                let early = shell(cx).unwrap_or_else(|| panic!("{open}: the menu's shell draws"));
                at(t0, rest);
                frame(cx);
                let full = shell(cx).unwrap_or_else(|| panic!("{open}: the menu's shell draws"));
                let (ew, fw) = (f32::from(early.size.width), f32::from(full.size.width));
                if reduce {
                    assert_eq!(early, full, "{open}, less motion: whole on its first frame");
                } else {
                    assert!(ew < fw && ew >= fw * from - 1.0, "{open}: it starts at POP.scale_from of its width ({ew} of {fw})");
                    assert!(early.size.height < full.size.height, "{open}: and of its height ({early:?} {full:?})");
                    assert_eq!((early.left(), early.bottom()), (full.left(), full.bottom()), "{open}: hung from its anchor, the box's corner");
                    at(t0, inn / 2 + 30);
                    frame(cx);
                    let mid = f32::from(shell(cx).expect("mid").size.width);
                    assert!(mid < fw, "{open}: still growing past the old 120 ms pop's half ({mid} of {fw})");
                }
                at(t0, rest);
                frame(cx);
                assert_eq!(rest_frames(cx), 0, "{open}: an open menu at rest asks for no frame");
                composer.update_in(cx, |c, w, cx| match open {
                    "add" => c.toggle_menu(Menu::Add, w, cx),
                    _ => c.set_text("", cx),
                });
                at(t0, rest);
                frame(cx);
                at(t0, rest + out / 2);
                frame(cx);
                if reduce {
                    assert!(ghost(cx).is_none(), "{open}, less motion: gone at once");
                } else {
                    let g = ghost(cx).unwrap_or_else(|| panic!("{open}: it leaves over MENU_OUT, not at once"));
                    let gw = f32::from(g.size.width);
                    assert!(gw < fw && gw >= fw * from - 1.0, "{open}: shrinking back toward its anchor ({gw} of {fw})");
                    assert_eq!((g.left(), g.bottom()), (full.left(), full.bottom()), "{open}: toward its anchor");
                    assert!(rest_frames(cx) > 0, "{open}: while it leaves it asks for frames (the control for the rest check)");
                }
                at(t0, rest + out + 10);
                frame(cx);
                assert!(ghost(cx).is_none() && shell(cx).is_none(), "{open}: gone after MENU_OUT");
                // Past the send circle's own fade back to empty (HOVER, from the close), which is not the menu's.
                at(t0, rest + out.max(motion::ease::HOVER.dur.as_millis() as u64) + 20);
                frame(cx);
                assert_eq!(rest_frames(cx), 0, "{open}: a closed menu asks for no frame");
            }
        }
        cx.update(|_, cx| cx.set_reduce_motion(false));
        motion::set_virtual_now(None);
    }

    /// A composer low in its window with one mention and one command, for the menu motion tests.
    fn menu_specimen(cx: &mut Context<Low>) -> Low {
        let mentions = vec![Mention { name: "Riley".into(), hint: "Pilot".into(), face: Face::Icon("at"), provider: "".into(), owner: "".into(), detail: "".into(), insert: None }];
        let commands = Rc::new(vec![Command { name: "/plan".into(), description: "".into(), immediate: false, kind: CommandKind::Slash, insert: None }]);
        let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Rc::new(mentions), commands };
        Low(cx.new(|cx| Composer::new("cmp", config, cx)))
    }

    /// People open things several times in a row, or close and open them again: an @ typed,
    /// cleared 40 % into the card's growth and typed again turns back from where it is. Its box never jumps on the way
    /// out and back in, and it is whole and asks for no frame within one settle. The control: a / list opened as the @
    /// card leaves comes in fresh (measured whole on its first frame, then from `POP.scale_from`), and the same check sees it.
    #[gpui::test]
    fn an_at_menu_cleared_and_typed_again_turns_back_from_where_it_is(cx: &mut gpui::TestAppContext) {
        use std::time::{Duration, Instant};
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| menu_specimen(cx));
        let composer = root.read_with(cx, |b, _| b.0.clone());
        let frame = |cx: &mut gpui::VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
        let width = |cx: &mut gpui::VisualTestContext| {
            let b = cx.debug_bounds("cmp-menu-shell").or_else(|| cx.debug_bounds("cmp-menu-ghost")).expect("a menu draws");
            f32::from(b.size.width)
        };
        let at = |t0: Instant, ms: u64| motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
        let set = |cx: &mut gpui::VisualTestContext, text: &'static str| composer.update_in(cx, |c, _, cx| c.set_text(text, cx));
        // @ at 0 (measured on that frame), cleared at 48 ms (40 % of its growth), `again` typed at 88 ms; the widths
        // every 2 ms after.
        let run = |cx: &mut gpui::VisualTestContext, t0: Instant, again: &'static str| {
            at(t0, 0);
            set(cx, "@");
            frame(cx);
            let mut seen = vec![];
            for ms in (2..=88 + 360).step_by(2) {
                at(t0, ms);
                if ms == 48 {
                    set(cx, "");
                }
                if ms == 88 {
                    set(cx, again);
                }
                frame(cx);
                seen.push(width(cx));
            }
            seen
        };
        let biggest_step = |seen: &[f32]| seen.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        let t0 = Instant::now();
        let seen = run(cx, t0, "@");
        let full = *seen.last().expect("samples");
        let i = |ms: usize| ms / 2 - 1;
        assert!(seen[i(48)] < full - 1.0 && seen[i(88)] < full - 1.0, "cleared mid-growth, still leaving when typed again: {} {}", seen[i(48)], seen[i(88)]);
        assert!(biggest_step(&seen) <= 1.0, "the card never jumps through clear and retype: {} px in 2 ms", biggest_step(&seen));
        let rest_frames = cx.update(|w, cx| {
            w.simulate_next_frame(cx);
            w.draw(cx).clear(cx);
            w.simulate_next_frame(cx)
        });
        assert_eq!(rest_frames, 0, "whole and still within one settle");
        set(cx, "");
        at(t0, 2000);
        frame(cx);
        frame(cx);
        let seen = run(cx, t0 + Duration::from_secs(10), "/");
        // Twice the 1 px bound the run above keeps under: the fresh list's first frames step 3 px.
        assert!(biggest_step(&seen) > 2.0, "a fresh menu's entrance is seen as a jump: {}", biggest_step(&seen));
        motion::set_virtual_now(None);
    }

    /// Grok Bot's picker: one @ list for Pilots, routines and plugins; a row shows its quiet
    /// detail after the name and its kind at the right, and a plugin's pick puts its chip token in the draft, not @name.
    #[gpui::test]
    fn a_row_shows_its_detail_and_a_plugin_pick_writes_its_token(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (_root, cx) = cx.add_window_view(|_, cx| {
            let mentions = vec![
                Mention { name: "Weekly digest".into(), hint: "Routine".into(), face: Face::Icon("clock"), provider: "".into(), owner: "".into(), detail: "Every Friday".into(), insert: None },
                Mention { name: "Figma".into(), hint: "Plugin".into(), face: Face::Icon("figma"), provider: "".into(), owner: "".into(), detail: "connected".into(), insert: Some("[[tool:Figma]]".into()) },
            ];
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Rc::new(mentions), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = _root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_text("@", cx));
        for _ in 0..3 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
        assert!(cx.debug_bounds("cmp-mention-detail-0").is_some(), "the routine's when is drawn after its name");
        assert!(cx.debug_bounds("cmp-mention-detail-1").is_some(), "the plugin's state is drawn after its name");
        composer.update(cx, |c, cx| c.pick(1, cx));
        let text = composer.read_with(cx, |c, cx| c.text(cx));
        assert_eq!(text, "[[tool:Figma]] ", "a plugin pick writes its chip token");
        composer.update(cx, |c, cx| c.set_text("@", cx));
        cx.run_until_parked();
        composer.update(cx, |c, cx| c.pick(0, cx));
        assert_eq!(composer.read_with(cx, |c, cx| c.text(cx)), "@Weekly digest ", "a row with no token writes @name");
    }

    /// 460: the picker opens bigger (a 320 panel, 36 rows) and every row draws the same 22 px face
    /// slot — a person's initials disc, a Pilot's mark on its tint tile, an icon centred in the
    /// slot — with the provider and owner riding one chip on an ambiguous handle.
    /// Online is just a green status dot in the style of the blue ones: an online computer's row wears the sidebar's
    /// small dot in green on its right and no word; an offline one has no dot and says Offline.
    #[gpui::test]
    fn an_online_computer_wears_the_green_dot(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let device = |name: &str, online: bool| Mention { name: name.to_string().into(), hint: "Device".into(), face: Face::Device { online }, provider: "".into(), owner: "".into(), detail: if online { "" } else { "Offline" }.into(), insert: None };
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Rc::new(vec![device("Studio Mac", true), device("Home PC", false)]), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_text("@", cx));
        for _ in 0..3 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
        let row = cx.debug_bounds("cmp-mention-row-0").expect("the online row");
        let dot = cx.debug_bounds("cmp-mention-online-0").expect("the online computer's dot");
        assert_eq!(f32::from(dot.size.width), 14.0, "the sidebar's dot and its slot: {dot:?}");
        assert!(dot.left() > row.center().x && dot.right() <= row.right(), "on the row's right: {dot:?} in {row:?}");
        assert!(cx.debug_bounds("cmp-mention-detail-0").is_none(), "no word for online");
        assert!(cx.debug_bounds("cmp-mention-online-1").is_none(), "an offline computer has no dot");
        assert!(cx.debug_bounds("cmp-mention-detail-1").is_some(), "and says Offline");
    }

    #[gpui::test]
    fn the_picker_rows_share_one_face_slot_and_chip_the_owner(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let (_root, cx) = cx.add_window_view(|_, cx| {
            let mentions = vec![
                Mention { name: "Riley".into(), hint: "Design".into(), face: Face::Person { initials: "RP".into(), fill: crate::theme::avatar::PRIYA }, provider: "".into(), owner: "".into(), detail: "".into(), insert: None },
                Mention { name: "Riley".into(), hint: "Pilot".into(), face: Face::Icon("at"), provider: "codex".into(), owner: "Bo".into(), detail: "".into(), insert: None },
                Mention { name: "Shipper".into(), hint: "Pilot".into(), face: Face::Mark(Mark::Shipper), provider: "claude".into(), owner: "".into(), detail: "".into(), insert: None },
            ];
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Rc::new(mentions), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = _root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_text("@", cx));
        for _ in 0..3 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
        let panel = cx.debug_bounds("cmp-mention-menu").expect("the picker panel");
        assert_eq!(f32::from(panel.size.width), MENTION_W, "the panel fits a name, its detail and the kind on one line (Grok Bot's picker)");
        for i in 0..3 {
            let row = cx.debug_bounds(sel(format!("cmp-mention-row-{i}"))).unwrap_or_else(|| panic!("row {i}"));
            // Contract change: Reason's 28 row and 16 lead (were 36 and 22), read from the kit.
            assert_eq!(f32::from(row.size.height), MENTION_ROW, "row {i}: the list's row");
            let face = cx.debug_bounds(sel(format!("cmp-mention-face-{i}"))).unwrap_or_else(|| panic!("face {i}"));
            assert_eq!((f32::from(face.size.width), f32::from(face.size.height)), (MENTION_FACE, MENTION_FACE), "face {i}: one slot for person, Pilot and icon");
            assert_eq!(f32::from(face.origin.x - row.origin.x), super::super::menu::GLYPH_X, "face {i} at the row's leading inset");
            assert_eq!(f32::from(face.origin.y - row.origin.y), (MENTION_ROW - MENTION_FACE) / 2.0, "face {i} centred in its row");
        }
        let chip = cx.debug_bounds("cmp-mention-owner-chip-0").expect("the ambiguous bot's owner chip");
        for s in ["cmp-mention-provider-0", "cmp-mention-owner-0"] {
            let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s}"));
            assert!(
                f32::from(b.origin.x) >= f32::from(chip.origin.x)
                    && f32::from(b.origin.x + b.size.width) <= f32::from(chip.origin.x + chip.size.width) + 0.01,
                "{s} rides inside the owner chip"
            );
        }
        assert!(cx.debug_bounds("cmp-mention-owner-chip-1").is_none(), "the person's row carries no chip");
    }

    /// A `/` list that could not scroll: the `/` list is cut to a share of
    /// the window, scrolls inside itself, and the arrow keys carry the lit row to the last command, scrolled into view.
    #[gpui::test]
    fn the_slash_list_is_bounded_and_the_arrows_reach_the_last_command(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (_root, cx) = cx.add_window_view(|_, cx| {
            let commands: Vec<Command> = (0..40)
                .map(|i| Command { name: format!("/skill-{i}").into(), description: "".into(), immediate: false, kind: CommandKind::Skill, insert: None })
                .collect();
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Default::default(), commands: Rc::new(commands) };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(600.)));
        let composer = _root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_text("/", cx));
        let frames = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                cx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                });
                cx.run_until_parked();
            }
        };
        frames(cx);
        let panel = cx.debug_bounds("cmp-slash-menu").expect("the slash panel");
        assert!(f32::from(panel.size.height) <= pick_list::LIST_MAX_H + 2.0 * sp_3 + 4.0, "the list is bounded, not 40 rows tall: {panel:?}");
        assert!(panel.bottom() <= gpui::px(600.), "and inside the window: {panel:?}");
        for _ in 0..39 {
            composer.update(cx, |c, cx| c.move_highlight(1, cx));
        }
        frames(cx);
        let (scrolled, view) = composer.read_with(cx, |c, _| c.slash_scroll());
        let max = 40.0 * (pick_list::ROW + pick_list::ROW_GAP) - view;
        assert_eq!(composer.read_with(cx, |c, _| c.highlight), 39);
        assert!((scrolled - max).abs() < 1.0, "the last command is scrolled into view: {scrolled} of {max}");
        assert!(cx.debug_bounds("cmp-cmd-39").is_some(), "its row is drawn");
    }

    /// Audit ui-r4 #10 (102c): a `/` row shows its whole line or its name alone, never a description cut mid-word
    /// ("Review the open pull requ…"). A short description stays whole; a long one is dropped, the name kept.
    #[gpui::test]
    fn a_slash_row_shows_its_whole_line_or_its_name_alone(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (_root, cx) = cx.add_window_view(|_, cx| {
            let cmd = |name: &str, d: &str| Command { name: name.to_string().into(), description: d.to_string().into(), immediate: false, kind: CommandKind::Slash, insert: None };
            let commands = vec![
                cmd("/btw", "Ask a side question"),
                cmd("/review", "Review the open pull request and leave a comment on every changed file"),
                cmd("/model", "Choose an agent's model and its reasoning effort for this thread"),
            ];
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Default::default(), commands: Rc::new(commands) };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(600.)));
        let composer = _root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_text("/", cx));
        for _ in 0..3 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
        let mut whole = 0;
        for i in 0..3 {
            let row = cx.debug_bounds(Box::leak(format!("cmp-cmd-{i}").into_boxed_str())).unwrap_or_else(|| panic!("row {i} is drawn"));
            let Some(desc) = cx.debug_bounds(Box::leak(format!("cmp-cmd-{i}-desc").into_boxed_str())) else { continue };
            let text = composer.read_with(cx, |c, _| c.command_matches("")[i].description.clone());
            let natural = cx.update(|w, _| crate::typeface::text_width(&text, Role::META, w));
            assert!(f32::from(desc.size.width) + 0.5 >= natural, "row {i}: \"{text}\" is cut to {:?} of {natural}", desc.size.width);
            assert!(desc.right() <= row.right(), "row {i}: its description ends inside the row");
            whole += 1;
        }
        assert_eq!(whole, 1, "the short description shows whole; the two long ones are dropped, not cut");
    }

    /// Rewritten (Nov 27 2026): voice notes have no back end (the mic only posted a "Voice note" line), so the mic
    /// left the box on every surface until dictation ships; was the_mic_hides_when_voice_is_off.
    #[gpui::test]
    fn no_box_draws_a_mic(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "Sonnet 5.5".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = root.read_with(cx, |b, _| b.0.clone());
        for tail in [Tail::None, Tail::Model { name: "Opus 5.5".into(), level: Some("Medium".into()) }, Tail::Working(2)] {
            composer.update(cx, |c, cx| c.set_tail(tail.clone(), cx));
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
            assert!(cx.debug_bounds("cmp-send-slot").is_some(), "{tail:?}: control: the box is drawn");
            assert!(cx.debug_bounds("cmp-mic").is_none(), "{tail:?}: no mic");
        }
    }

    /// The agent's own commands are a group of their own after Nova's, titled with the agent's name; a typed one is not
    /// Nova's command (it goes to the agent as written). Control: Nova's rows keep their groups.
    #[test]
    fn agent_commands_list_after_nova_own_under_the_agents_name() {
        let cmd = |name: &str, kind| Command { name: name.to_string().into(), description: "".into(), immediate: false, kind, insert: None };
        let cmds = [cmd("/btw", CommandKind::Slash), cmd("ship", CommandKind::Command), cmd("/review", CommandKind::Agent), cmd("/search", CommandKind::Agent)];
        let rows = slash_rows(&cmds, "Gemini CLI");
        assert_eq!(rows.iter().map(|r| r.group.as_ref().map(|g| g.to_string()).unwrap_or_default()).collect::<Vec<_>>(), ["Built in", "Commands", "Gemini CLI", "Gemini CLI"]);
        assert_eq!(rows[2].lead, Some("terminal"), "an agent's command wears the terminal glyph");
        assert_eq!(split_command("/review the branch", &cmds), None, "an agent's command is sent as written");
        assert_eq!(split_command("/btw why?", &cmds).map(|(n, r)| (n.to_string(), r)), Some(("/btw".into(), "why?")), "control: Nova's own");
    }

    /// `/` reads the list again as it opens (an agent reports its commands after the box was built), with the group's
    /// name. Control: no hook keeps the list the box was given.
    #[gpui::test]
    fn the_slash_menu_reads_fresh_commands_when_it_opens(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| menu_specimen(cx));
        let composer = root.read_with(cx, |b, _| b.0.clone());
        let names = |cx: &mut gpui::VisualTestContext| composer.read_with(cx, |c, _| c.command_matches("").iter().map(|c| c.name.to_string()).collect::<Vec<_>>());
        composer.update_in(cx, |c, _, cx| c.set_text("/", cx));
        cx.run_until_parked();
        assert_eq!(names(cx), ["/plan"], "control: no hook, the list it was given");
        composer.update_in(cx, |c, _, cx| {
            c.set_text("", cx);
            c.fresh_commands = Some(Rc::new(|_| {
                let review = Command { name: "/review".into(), description: "Review the branch".into(), immediate: false, kind: CommandKind::Agent, insert: None };
                (Rc::new(vec![review]), "Gemini CLI".into())
            }));
        });
        cx.run_until_parked();
        composer.update_in(cx, |c, _, cx| c.set_text("/", cx));
        cx.run_until_parked();
        assert_eq!(names(cx), ["/review"], "read as the menu opened");
        assert_eq!(composer.read_with(cx, |c, _| c.agent_group.to_string()), "Gemini CLI");
    }

    /// The agent's mode stands after the model in the tail, in third text, and the tooltip says it whole. Control:
    /// no mode, the tail as before.
    #[gpui::test]
    fn the_model_chip_shows_the_agents_mode_after_the_model(cx: &mut gpui::TestAppContext) {
        let (composer, cx) = model_box(cx);
        settle_draw(cx);
        assert!(cx.debug_bounds("cmp-model-mode").is_none(), "control: no mode, none drawn");
        composer.update(cx, |c, cx| c.set_agent_mode(Some("Architect".into()), cx));
        settle_draw(cx);
        let (name, mode, send) = (cx.debug_bounds("cmp-model-name").unwrap(), cx.debug_bounds("cmp-model-mode").expect("the mode"), cx.debug_bounds("cmp-send-slot").unwrap());
        assert!(mode.left() > name.right() && mode.right() < send.left(), "after the model, before send: {name:?} {mode:?} {send:?}");
        assert_eq!(composer.read_with(cx, |c, _| c.shown_mode()), Some("Architect".to_string()));
        assert_eq!(model_tip_with("Opus 5.5", Some("Medium"), Some("Architect")), "Opus 5.5, Medium, Architect");
        composer.update(cx, |c, cx| c.set_agent_mode(None, cx));
        settle_draw(cx);
        assert!(cx.debug_bounds("cmp-model-mode").is_none(), "cleared, gone");
    }

    /// The mode is its agent's: picking a model of another agent takes it away; another model of the same agent keeps it.
    #[gpui::test]
    fn a_switch_to_another_agent_takes_the_mode_away(cx: &mut gpui::TestAppContext) {
        let (composer, cx) = model_box(cx);
        composer.update(cx, |c, cx| c.set_agent_mode_of(Some(("gemini".into(), "Architect".into())), cx));
        composer.update(cx, |c, cx| c.set_model_ids("Gemini 3 Flash".into(), "", 0, Some(("gemini".into(), "flash".into())), cx));
        assert_eq!(composer.read_with(cx, |c, _| c.agent_mode().map(|m| m.to_string())), Some("Architect".into()), "control: the same agent");
        composer.update(cx, |c, cx| c.set_model_ids("Opus 5.5".into(), "", 0, Some(("claude".into(), "opus".into())), cx));
        assert_eq!(composer.read_with(cx, |c, _| c.agent_mode().map(|m| m.to_string())), None, "another agent");
        settle_draw(cx);
        assert!(cx.debug_bounds("cmp-model-mode").is_none(), "none drawn");
    }

    /// A short mode ("Ask", "Code", narrower than the least a squeezed mode keeps) is drawn whole in a box with room;
    /// only a squeezed mode gives way.
    #[gpui::test]
    fn a_short_mode_is_drawn_whole_where_there_is_room(cx: &mut gpui::TestAppContext) {
        let (composer, cx) = model_box(cx);
        for short in ["Ask", "Code"] {
            composer.update(cx, |c, cx| c.set_agent_mode(Some(short.into()), cx));
            settle_draw(cx);
            assert!(cx.debug_bounds("cmp-model-mode").is_some(), "{short}: drawn");
            assert_eq!(composer.read_with(cx, |c, _| c.shown_mode()), Some(short.to_string()));
        }
    }

    /// The smallest box with a long model and a long mode: the mode gives way (cut short with an ellipsis, then gone), so
    /// the tail never reaches send and nothing leaves the box, in one row and in two layers.
    #[gpui::test]
    fn a_long_mode_gives_way_in_the_smallest_box(cx: &mut gpui::TestAppContext) {
        let (composer, cx) = model_box(cx);
        let long_model = "Gemini 3.1 Pro Preview Experimental";
        let long_mode = "Architect with a very long mode name the agent chose";
        composer.update(cx, |c, cx| {
            c.set_tail(Tail::Model { name: long_model.into(), level: Some("High".into()) }, cx);
            c.set_agent_mode(Some(long_mode.into()), cx);
        });
        for (w, tall) in [(1200.0, false), (1200.0, true), (480.0, false), (480.0, true), (360.0, false), (360.0, true)] {
            cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(400.)));
            composer.update(cx, |c, cx| {
                c.set_column(w - 40.0, cx);
                c.set_tall(tall, cx);
            });
            settle_draw(cx);
            motion::skip_ahead(motion::spring::GROW.settle * 2);
            settle_draw(cx);
            let (boxed, tail, send) = (cx.debug_bounds("cmp-box").unwrap(), cx.debug_bounds("cmp-model").expect("the tail"), cx.debug_bounds("cmp-send-slot").unwrap());
            assert!(tail.right() <= send.left(), "{w} {tall}: the tail stops before send: {tail:?} {send:?}");
            assert!(tail.left() >= boxed.left() && send.right() <= boxed.right(), "{w} {tall}: inside the box: {boxed:?} {tail:?} {send:?}");
            if let Some(mode) = cx.debug_bounds("cmp-model-mode") {
                assert!(mode.right() <= tail.right() && f32::from(mode.size.width) <= MODE_MAX_W + 0.5, "{w} {tall}: the mode is cut to its room: {mode:?}");
            }
            if (w, tall) == (360.0, false) {
                assert!(cx.debug_bounds("cmp-model-mode").is_none(), "the narrowest one row: the mode is gone");
                assert_eq!(composer.read_with(cx, |c, _| c.shown_mode()), None);
            }
        }
        // Wide, it shows (cut); the narrowest one row has no room for it.
        cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(400.)));
        composer.update(cx, |c, cx| {
            c.set_column(1160.0, cx);
            c.set_tall(true, cx);
        });
        settle_draw(cx);
        assert!(cx.debug_bounds("cmp-model-mode").is_some(), "control: a wide box shows the mode");
    }

    /// In a narrow box the tail drops its effort first ("Opus 5.5"), never a cut word, and the
    /// dropped effort still shows: the tail's tooltip names the model and its effort at every width.
    #[gpui::test]
    fn a_dropped_effort_is_named_in_the_tails_tooltip(cx: &mut gpui::TestAppContext) {
        use gpui::{px, size};
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Ask for a change".into(), model_icon: "", model: "Opus 5.5".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_tail(Tail::Model { name: "Opus 5.5".into(), level: Some("High".into()) }, cx));
        assert_eq!(model_tip("Opus 5.5", Some("High")), "Opus 5.5, High");
        assert_eq!(model_tip("Opus 5.5", None), "Opus 5.5", "no effort, the name alone");
        for (w, level_shown) in [(1200.0, true), (360.0, false)] {
            cx.simulate_resize(size(px(w), px(400.)));
            for _ in 0..3 {
                cx.update(|window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx)
                });
            }
            assert_eq!(cx.debug_bounds("cmp-model-level").is_some(), level_shown, "{w}: the effort in the tail");
            let tail = cx.debug_bounds("cmp-model").expect("the tail");
            cx.simulate_mouse_move(tail.center(), None, gpui::Modifiers::none());
            cx.executor().advance_clock(std::time::Duration::from_millis(600));
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx)
            });
            assert!(cx.debug_bounds("tooltip-Opus 5.5, High").is_some(), "{w}: the tooltip names model and effort");
            cx.simulate_mouse_move(gpui::point(px(1.), px(1.)), None, gpui::Modifiers::none());
            cx.run_until_parked();
        }
    }

    /// Beside an open pane the Ask placeholder ran on behind the mic: at every width the
    /// line's clip ends before the box's tail (the model words since Nov 27; the mic before), a placeholder that does
    /// not fit gives way to its short form, whole, and typed words that do not fit grow the box, the tail under them.
    #[gpui::test]
    fn the_words_never_draw_behind_the_tail(cx: &mut gpui::TestAppContext) {
        use gpui::{px, size};
        cx.update(crate::init);
        let (whole, short) = ("Type your own answer, or leave this blank to use the selected option", "Type your own answer");
        let _ = whole;
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: whole.into(), model_icon: "", model: "".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_tail(Tail::Model { name: "Opus 5.5".into(), level: Some("Medium".into()) }, cx));
        let area = composer.read_with(cx, |c, _| c.area.clone());
        area.update(cx, |a, cx| a.set_placeholder_short(Some(short.into()), cx));
        let draw = |cx: &mut gpui::VisualTestContext, w: f32| {
            cx.simulate_resize(size(px(w), px(400.)));
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
            let (clip, ink) = area.read_with(cx, |a, _| a.drawn).expect("the line drew");
            (clip, ink, cx.debug_bounds("cmp-model").expect("the model words"))
        };
        // Contract change (Reason Machines' and Grok's boxes are much thinner; the line once ran over the tail's
        // row): at rest the box is Reason's one row, so the line runs
        // beside the tail, its clip ending before it, the placeholder that shows is whole, and a narrow box gives way to
        // the short form.
        for w in [1200.0, 480.0, 360.0] {
            let (clip, ink, tail) = draw(cx, w);
            assert!(clip.right() < tail.left(), "{w}: the line's clip ends before the tail: {clip:?} {tail:?}");
            assert!(ink <= clip.size.width, "{w}: and it is whole: {ink:?} in {clip:?}");
            if w == 360.0 {
                assert_eq!(area.read_with(cx, |a, _| a.placeholder_shown().clone()), short, "{w}: the short form fits");
            }
        }
        // Words the row has room for stay on its line; more than that grows the box up, the tail under the words.
        for (text, grows) in [("Email and name", false), ("Email, name, company and role, in that order, and then the rest of what it asks", true)] {
            composer.update(cx, |c, cx| c.set_text(text, cx));
            let (clip, ink, tail) = draw(cx, 360.0);
            assert_eq!(cx.debug_bounds("cmp-text").is_none(), grows, "{text}: the one row or the grown box");
            assert!(!clip.intersects(&tail), "{text}: no word under the tail: {clip:?} {tail:?}");
            assert!(grows || ink <= clip.size.width, "{text}: the row's line is whole: {ink:?} in {clip:?}");
        }
        // Folded to the pill, the line's clip ends before send (the pill draws no tail).
        composer.update(cx, |c, cx| c.set_text("Email and name", cx));
        cx.run_until_parked();
        composer.update(cx, |c, cx| c.set_folded(true, cx));
        motion::skip_ahead(motion::spring::GROW.settle * 2);
        cx.simulate_resize(size(px(360.), px(400.)));
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let (clip, ink) = area.read_with(cx, |a, _| a.drawn).expect("the line drew");
        let send = cx.debug_bounds("cmp-send").expect("send");
        assert!(clip.right() < send.left() && ink <= clip.size.width, "folded: the line ends whole before send: {clip:?} {send:?}");
    }

    /// As Reason's, a start page's box is the grown box at rest, the words on top and the + and tail in
    /// a row under them.
    /// Contract change (Reason Machines' and Grok's boxes are much thinner; every box had been tall from the start):
    /// as Reason's, a plain box is the one row at rest and only a
    /// box set tall (New's, Reason's home) is two rows while empty.
    #[gpui::test]
    fn a_tall_box_is_two_rows_while_empty(cx: &mut gpui::TestAppContext) {
        use gpui::{px, size};
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = root.read_with(cx, |b, _| b.0.clone());
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.simulate_resize(size(px(800.), px(400.)));
            for _ in 0..2 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        draw(cx);
        assert!(cx.debug_bounds("cmp-text").is_some(), "an empty plain box is the one row");
        assert_eq!(composer.read_with(cx, |c, cx| c.height(cx)), PILL_H, "the one row's height");
        composer.update(cx, |c, cx| c.set_tall(true, cx));
        draw(cx);
        assert!(cx.debug_bounds("cmp-text").is_none(), "an empty tall box is the grown box");
        let h = composer.read_with(cx, |c, cx| c.height(cx));
        assert!(h > PILL_H + 30.0, "its words over the row of controls: {h}");
    }

    /// A loose Skip under the pills; the Skip button takes the microphone's place:
    /// a box given a word button draws it right before send, and a press runs it. Rewritten Nov 27 2026: the box has no
    /// mic for it to replace, so it stands one gap before send.
    #[gpui::test]
    fn a_word_button_stands_before_send(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let pressed = Rc::new(std::cell::Cell::new(0));
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "Sonnet 5.5".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("cmp-aside").is_none(), "control: no word button unless given");
        let p = pressed.clone();
        root.update(cx, |b, cx| b.0.update(cx, |c, cx| {
            c.aside = Some(("Skip".into(), Rc::new(move |_, _| p.set(p.get() + 1))));
            cx.notify();
        }));
        cx.run_until_parked();
        let (aside, send) = (cx.debug_bounds("cmp-aside").expect("the word button"), cx.debug_bounds("cmp-send-slot").expect("send"));
        assert_eq!(f32::from(send.left() - aside.right()), MIC_GAP, "one gap before send");
        assert_eq!((f32::from(aside.size.width), f32::from(aside.size.height)), (ASIDE_W, SEND_D), "as tall as the round buttons");
        // Contract change (Reason Machines' and Grok's boxes are much thinner; the words once stood over its row):
        // at rest the box is Reason's one row, so the words stop
        // before it on that row.
        let text = cx.debug_bounds("cmp-text").expect("the words");
        assert!(text.right() <= aside.left(), "the words stop before it: {text:?} {aside:?}");
        cx.simulate_click(aside.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(pressed.get(), 1, "a press runs it");
    }

    /// Rewritten (no plan mode was ever implemented, so none is shown): a coding
    /// thread's box holds no Plan control; its model tail stands right before send with only the box's gap between.
    /// Was a_plan_switch_stands_before_send_and_says_when_it_is_on. Control: the tail and send are drawn.
    #[gpui::test]
    fn a_coding_box_has_no_plan_control_between_its_tail_and_send(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "Sonnet 5.5".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        root.update(cx, |b, cx| b.0.update(cx, |c, cx| {
            c.set_model_words(true, cx);
            c.set_tail(Tail::Model { name: "Sonnet 5.5".into(), level: Some("High".into()) }, cx);
        }));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let (model, send) = (cx.debug_bounds("cmp-model").expect("the model tail"), cx.debug_bounds("cmp-send-slot").expect("send"));
        assert!(cx.debug_bounds("cmp-plan").is_none(), "no Plan control");
        assert!(f32::from(send.left() - model.right()) <= MIC_GAP + 0.5, "nothing between the tail and send: {model:?} {send:?}");
    }

    /// Rewritten (no plan mode was ever implemented, so none is shown): the box
    /// never names a plan, in its placeholder or a glyph. Was
    /// the_plan_mode_shows_its_glyph_says_what_it_does_and_names_itself_in_the_placeholder. Control: the
    /// box keeps its own placeholder.
    #[gpui::test]
    fn the_box_never_names_a_plan(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message Fix the typo".into(), model_icon: "", model: "Sonnet 5.5".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        root.update(cx, |b, cx| b.0.update(cx, |c, cx| c.set_model_words(true, cx)));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let shown = root.read_with(cx, |b, cx| b.0.read(cx).area.read(cx).placeholder().clone());
        assert_eq!(shown.as_ref(), "Message Fix the typo", "the box's own placeholder");
        assert!(cx.debug_bounds("cmp-plan-glyph").is_none() && cx.debug_bounds("cmp-plan-on").is_none(), "no plan glyph or state");
    }

    /// The test that breaks a flat send axis: a run in flight survives a voice note over it — mic
    /// while running, then cancel, lands back on `Running` (the stop button stays), not `Compose`.
    /// `enum { Compose, Recording, Running }` alone cannot say that; `Recording` carries the run.
    #[gpui::test]
    fn a_turn_survives_a_recording_over_it(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (_root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = _root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| {
            assert!(c.mode == ComposerMode::Compose);
            c.stop_recording(false, cx);
            assert!(c.mode == ComposerMode::Compose, "done while composing is the old no-op");
            c.set_running(true, cx);
            assert!(c.running());
            c.start_recording(cx);
            assert!(c.recording().is_some() && c.running(), "the bar covers the pill while the turn runs");
            c.start_recording(cx);
            assert!(c.recording().is_some(), "a second mic press while recording is refused");
            c.stop_recording(false, cx);
            assert!(c.recording().is_none() && c.running(), "cancel lands back on Running");
            c.set_running(false, cx);
            assert!(!c.running() && c.mode == ComposerMode::Compose);
        });
    }

    /// Chats r3 (105p): the send circle was filled with the theme's sky even while empty. BRAND 2 and 16: ink with a
    /// ground-colour arrow, never sky, in either theme.
    /// Contract change (the send button read too dark; was the solid
    /// second-text ink while empty): with nothing to send the circle is the neutral selected fill with a third-text
    /// arrow, a step off the box and no more; ready, it is the one ink primary (UI-RULES 4).
    #[test]
    fn the_send_circle_is_calm_while_empty_and_ink_when_ready() {
        fn lum(c: Hsla) -> f32 {
            let c = gpui::Rgba::from(c);
            let lin = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
        }
        fn contrast(a: Hsla, b: Hsla) -> f32 {
            let (hi, lo) = if lum(a) > lum(b) { (lum(a), lum(b)) } else { (lum(b), lum(a)) };
            (hi + 0.05) / (lo + 0.05)
        }
        for t in [crate::Theme::light(), crate::Theme::dark()] {
            let (fill, arrow) = send_ink(&t, false, 0.0);
            assert_eq!((fill, arrow), (t.text1, t.bg), "{:?}: ink with a ground-colour arrow", t.mode);
            assert!(contrast(fill, t.composer_box) >= 7.0 && contrast(fill, arrow) >= 7.0, "{:?}: ready reads as the primary", t.mode);
            let (fill, arrow) = send_ink(&t, true, 0.0);
            // Contract change (the faded ink disc's colour looked off and the send button unclean, greyed out or not;
            // empty had been the ink faded toward the box with a ground-colour arrow, 1.5 to 3.2:1 off it): empty is a solid circle
            // one quiet step off the box with a third-text arrow, as Reason's disabled send.
            assert!(fill.a > 0.99 && arrow == t.text3, "{:?}: a solid circle with a third-text arrow", t.mode);
            let off = contrast(fill, t.composer_box);
            assert!((1.04..=1.5).contains(&off), "{:?}: one quiet step off the box: {off}", t.mode);
            assert!(contrast(arrow, fill) >= 3.0, "{:?}: its arrow reads on it: {}", t.mode, contrast(arrow, fill));
            let (hovered, _) = send_ink(&t, true, 1.0);
            assert!(contrast(hovered, t.composer_box) > off, "{:?}: the hover deepens it", t.mode);
            assert_ne!(fill, send_ink(&t, false, 0.0).0, "{:?}: empty still reads apart from ready", t.mode);
            for empty in [true, false] {
                for h in [0.0, 1.0] {
                    assert_ne!(send_ink(&t, empty, h).0, t.primary, "{:?}: never the sky", t.mode);
                }
            }
        }
    }

    /// The text read centred where the icons did not. The plus, the
    /// placeholder, the model's words and send share one centre line at Default and at Large: the words read from their
    /// drawn glyphs (cap to baseline, as the eye reads them; a descender hangs under the line), the plus and send from
    /// the buttons their glyphs are centred in.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_plus_words_model_and_send_share_one_ink_centre() {
        // The test platform's own text system draws no glyphs: the Mac's does, so the ink can be read.
        let mut app = gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, std::sync::Arc::new(gpui_apple::AppleTextSystem::new()));
        let cx = &mut app;
        use crate::typeface::TextSize;
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message Lead".into(), model_icon: "", model: "Sonnet 5.5".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_tail(Tail::Model { name: "Sonnet 5.5".into(), level: None }, cx));
        cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(300.)));
        for size in [TextSize::Default, TextSize::Large] {
            cx.update(|_, cx| crate::theme::set_text_size(size, cx));
            for _ in 0..3 {
                cx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                });
                cx.run_until_parked();
            }
            let scale = cx.update(|w, _| w.scale_factor());
            let ink: Vec<gpui::Bounds<f32>> = cx.update(|w, _| w.painted_glyph_bounds()).into_iter().map(|(b, _)| gpui::Bounds {
                origin: gpui::point(b.origin.x.0 / scale, b.origin.y.0 / scale),
                size: gpui::size(b.size.width.0 / scale, b.size.height.0 / scale),
            }).collect();
            let inside = |cx: &mut gpui::VisualTestContext, sel: &'static str| -> Vec<gpui::Bounds<f32>> {
                let r = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
                let (l, t, rr, bb) = (f32::from(r.left()), f32::from(r.top()), f32::from(r.right()), f32::from(r.bottom()));
                ink.iter().copied().filter(|g| {
                    let (cx_, cy) = (g.origin.x + g.size.width / 2., g.origin.y + g.size.height / 2.);
                    cx_ >= l && cx_ <= rr && cy >= t && cy <= bb
                }).collect()
            };
            // An icon: its button's centre, where the kit centres the glyph's box (the test app has no asset source, so
            // it draws no SVG to read).
            // Words: from the tallest glyph's top to the baseline most glyphs sit on.
            let words_y = |gs: &[gpui::Bounds<f32>]| {
                let top = gs.iter().map(|g| g.origin.y).fold(f32::MAX, f32::min);
                let mut bottoms: Vec<i32> = gs.iter().map(|g| (g.origin.y + g.size.height).round() as i32).collect();
                bottoms.sort();
                let base = bottoms.iter().max_by_key(|b| bottoms.iter().filter(|x| x == b).count()).copied().unwrap_or(0) as f32;
                (top + base) / 2.
            };
            // Contract change (every box is Reason's two layers, the placeholder on its own line
            // over the row): the plus, the model's words and send share the row's centre line.
            let parts = [("cmp-add", true), ("cmp-model-name", false), ("cmp-send", true)];
            let ys: Vec<(&str, f32)> = parts.iter().map(|&(sel, icon)| {
                if icon {
                    return (sel, f32::from(cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn")).center().y));
                }
                let gs = inside(cx, sel);
                assert!(!gs.is_empty(), "{size:?}: {sel} draws ink");
                (sel, words_y(&gs))
            }).collect();
            let (lo, hi) = ys.iter().fold((f32::MAX, f32::MIN), |(lo, hi), (_, y)| (lo.min(*y), hi.max(*y)));
            assert!(hi - lo <= 1.0, "{size:?}: one centre line within 1 px: {ys:?}");
        }
        cx.update(|_, cx| crate::theme::set_text_size(TextSize::Default, cx));
    }

    /// The box's words read too light a grey. The placeholder and the model's name
    /// draw in the kit's secondary text ink, in both themes. Contract change (DECISIONS: "the model name
    /// in second text and its effort in third"; both read #525252): the effort draws in the third text ink.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_boxs_words_read_in_the_secondary_ink_and_the_effort_in_the_third() {
        // The test platform's own text system draws no glyphs: the Mac's does, so the ink can be read.
        let mut app = gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, std::sync::Arc::new(gpui_apple::AppleTextSystem::new()));
        let cx = &mut app;
        cx.update(crate::init);
        for mode in [crate::Mode::Light, crate::Mode::Dark] {
            cx.update(|cx| cx.set_global(crate::Theme::for_mode(mode)));
            let (root, vcx) = cx.add_window_view(|_, cx| {
                let config = ComposerConfig { placeholder: "Message Lead".into(), model_icon: "", model: "Sonnet 5.5".into(), mentions: Default::default(), commands: Default::default() };
                Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
            });
            let composer = root.read_with(vcx, |b, _| b.0.clone());
            composer.update(vcx, |c, cx| c.set_tail(Tail::Model { name: "Sonnet 5.5".into(), level: Some("Medium".into()) }, cx));
            vcx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(300.)));
            for _ in 0..3 {
                vcx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                });
                vcx.run_until_parked();
            }
            let (second, third) = vcx.update(|_, cx| (cx.theme().text2, cx.theme().text3));
            assert_ne!(second, third, "{mode:?}: control, the two inks differ");
            let scale = vcx.update(|w, _| w.scale_factor());
            let glyphs = vcx.update(|w, _| w.painted_glyph_bounds());
            // Contract change (Reason Machines' and Grok's boxes are much thinner): the box rests as the one row again,
            // its words in `cmp-text` (`cmp-words` in the two layers).
            for (sel, want) in [("cmp-text", second), ("cmp-model-name", second), ("cmp-model-level", third)] {
                let r = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{mode:?}: {sel} is drawn"));
                let inks: Vec<gpui::Hsla> = glyphs.iter().filter(|(b, _)| {
                    let c = gpui::point(gpui::px((b.origin.x.0 + b.size.width.0 / 2.) / scale), gpui::px((b.origin.y.0 + b.size.height.0 / 2.) / scale));
                    r.contains(&c)
                }).map(|(_, c)| *c).collect();
                assert!(!inks.is_empty(), "{mode:?}: {sel} draws ink");
                let near = |c: &gpui::Hsla| (c.h - want.h).abs() + (c.s - want.s).abs() + (c.l - want.l).abs() + (c.a - want.a).abs() < 0.01;
                assert!(inks.iter().all(near), "{mode:?}: {sel} in {want:?}: {inks:?}");
            }
        }
    }

    /// The smallest window at Large (a folded column's box laid its model words over the sidebar's footer):
    /// a box narrower than its plus and send draws none of its controls, and draws them again once it has the room.
    #[gpui::test]
    fn a_folded_box_draws_no_controls(cx: &mut gpui::TestAppContext) {
        use gpui::{px, size};
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "Sonnet 5.5".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_tail(Tail::Model { name: "Sonnet 5.5".into(), level: None }, cx));
        let draw = |cx: &mut gpui::VisualTestContext, w: f32| {
            cx.simulate_resize(size(px(w), px(300.)));
            for _ in 0..3 {
                cx.update(|window, cx| window.draw(cx).clear(cx));
                cx.run_until_parked();
            }
            ["cmp-add", "cmp-send", "cmp-model", "cmp-box"].map(|s| cx.debug_bounds(s).is_some())
        };
        assert_eq!(draw(cx, FOLDED_W - 20.0), [false; 4], "folded: nothing of the box");
        // A column folded to no width at all (a channel's side panel at 720, j4c): the box measures 0 there.
        assert_eq!(draw(cx, 0.0), [false; 4], "folded to nothing: nothing of the box");
        assert_eq!(draw(cx, 900.0), [true; 4], "with room: the plus, send, the model and the box");
    }

    /// The chat box and the plus must look settled, as Reason's send bar does on its black dark theme. Reason's box,
    /// measured on its dark focus mode at 2x: 46 high, a full pill, a bare plus centred 23 in, the words from 48, send
    /// a 28 circle 9 in from the end, the model's words at 14, and in dark a fill that reads #2f2f2f over the ground
    /// with an edge one step from it.
    #[gpui::test]
    fn the_send_bar_is_reasons(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (_root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "Sonnet 5.5".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
        let b = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
        let (boxed, plus, send) = (b(cx, "cmp-box"), b(cx, "cmp-add"), b(cx, "cmp-send"));
        // Contract change (Reason Machines' and Grok's boxes are much thinner; every box had rested as the two layers,
        // 93): Reason's conversation box, computed at rest: one row 46
        // high, a 1px edge and 8 padding round 28 buttons, so the plus and send stand 9 in and the plus is centred 23 in.
        assert_eq!(f32::from(boxed.size.height), 46.0, "at rest the box is Reason's 46 row");
        // Contract change (on the Pilot box: "the circle should get bigger"): a 32 circle, 7 in
        // and 7 up, its centre still 23 in (the corners stay concentric).
        assert_eq!((f32::from(send.size.width), f32::from(send.size.height)), (32.0, 32.0), "send is a 32 circle");
        assert_eq!(f32::from(boxed.right() - send.right()), 7.0, "7 in from the end");
        assert_eq!(f32::from(boxed.bottom() - send.bottom()), 7.0, "and 7 up from the foot");
        assert_eq!((f32::from(plus.center().x - boxed.left()), plus.center().y), (23.0, send.center().y), "the plus is centred 23 in, on send's line");
        let area = _root.read_with(cx, |b, cx| b.0.read(cx).area.clone());
        let (clip, _) = area.read_with(cx, |a, _| a.drawn).expect("the line drew");
        assert_eq!(f32::from(clip.left() - plus.right()), 9.0, "the words start after the plus, as Reason's textarea does");
        // Reason's two layers, measured on 09 at 2x and computed: the words 12 in and 12 down, then the row of round
        // buttons, one line making the box 93; New's box stands so at rest (Reason's home).
        _root.update(cx, |b, cx| b.0.update(cx, |c, cx| c.set_tall(true, cx)));
        settle_draw(cx);
        motion::skip_ahead(motion::spring::GROW.settle * 2);
        settle_draw(cx);
        let (boxed, send, words) = (b(cx, "cmp-box"), b(cx, "cmp-send"), b(cx, "cmp-words"));
        assert_eq!(f32::from(boxed.size.height), 93.0, "one line makes the tall box 93");
        assert_eq!((f32::from(boxed.right() - send.right()), f32::from(boxed.bottom() - send.bottom())), (EDGE, EDGE), "its send EDGE in, as the row's (7, the bigger circle)");
        let (clip, _) = area.read_with(cx, |a, _| a.drawn).expect("the line drew");
        assert_eq!(f32::from(words.left() - boxed.left()), 1.0, "the words' slot opens at the hairline");
        assert_eq!(f32::from(clip.left() - boxed.left()), 13.0, "the words start 12 in, inside the hairline");
        assert_eq!(f32::from(clip.top() - boxed.top()), 13.0, "and 12 down");
        _root.update(cx, |b, cx| b.0.update(cx, |c, cx| c.set_tall(false, cx)));
        settle_draw(cx);
        motion::skip_ahead(motion::spring::GROW.settle * 2);
        settle_draw(cx);
        let boxed = b(cx, "cmp-box");
        let scale = cx.update(|w, _| w.scale_factor());
        let quads = cx.update(|w, _| w.painted_quads());
        let at_plus: Vec<_> = quads.iter().filter(|q| (q.bounds.origin.x.0 - f32::from(plus.origin.x) * scale).abs() < 0.6 && (q.bounds.origin.y.0 - f32::from(plus.origin.y) * scale).abs() < 0.6).collect();
        assert!(at_plus.iter().all(|q| q.border_widths.top.0 == 0.0 && !q.background.as_solid().is_some_and(|c| c.a > 0.0)), "the plus is bare at rest: no ring, no fill");
        assert_eq!(TAIL_WORD.size, 14.0, "the model's words are 14");
        // Dark: the fill over the ground reads #1f1f1f (31), and the edge sits within a step of it. Contract change
        // (the dark mode looked too light; it read #242424): Grok's #1f1f1f box on its
        // #121212 ground (07). Contract change (the grey chat box a couple of shades darker): the box is the
        // ground's own #121212 and its edge stands one step over it, as light's white box on its #ebebeb edge.
        let d = crate::theme::Theme::dark();
        let (fill, ground, edge) = (gpui::Rgba::from(d.composer_box), gpui::Rgba::from(d.bg), gpui::Rgba::from(d.border_composer));
        let seen = (fill.r * FILL_ALPHA + ground.r * (1.0 - FILL_ALPHA)) * 255.0;
        assert!((seen - 18.0).abs() <= 1.0, "the dark box reads #121212 over the ground: {seen}");
        assert!(edge.r * 255.0 - seen >= 12.0 && edge.r * 255.0 - seen <= 24.0, "its edge is one quiet step over the fill: {}", edge.r * 255.0);
        // Light: Reason's #ebebeb edge on a white box.
        let l = gpui::Rgba::from(crate::theme::Theme::light().border_composer);
        let l_seen = 255.0 * (1.0 - l.a) + l.r * 255.0 * l.a;
        assert!((l_seen - 235.0).abs() <= 1.5, "the light edge reads #ebebeb: {l_seen}");
        // Ours matches Reason's light box. The box as painted is Reason's: pure white
        // on a 1px edge (computed: #ffffff, 1px solid #ebebeb, no shadow).
        let at_box: Vec<_> = quads.iter().filter(|q| (q.bounds.origin.x.0 - f32::from(boxed.origin.x) * scale).abs() < 0.6 && (q.bounds.origin.y.0 - f32::from(boxed.origin.y) * scale).abs() < 0.6).collect();
        let filled = at_box.iter().find(|q| q.background.as_solid().is_some_and(|c| c.a > 0.0)).expect("the box paints its fill");
        let fill = gpui::Rgba::from(filled.background.as_solid().expect("a solid fill"));
        assert!(fill.r.min(fill.g).min(fill.b) > 0.998 && fill.a > 0.7, "the light box is white: {fill:?}");
        // The kit's lines floor at one device pixel of the window's scale, which the shell keeps as it draws.
        crate::units::set_scale(scale);
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        let quads = cx.update(|w, _| w.painted_quads());
        crate::units::set_scale(1.0);
        let edge = quads.iter().filter(|q| (q.bounds.origin.x.0 - f32::from(boxed.origin.x) * scale).abs() < 0.6 && (q.bounds.origin.y.0 - f32::from(boxed.origin.y) * scale).abs() < 0.6).map(|q| q.border_widths.top.0).fold(0.0, f32::max);
        assert_eq!(edge, scale, "the light box's edge is 1px (2 device px at 2x), as Reason's, not the device hairline");
    }

    /// The plus reads better with a border around it: the + wears a hairline
    /// ring in the control border and still no fill at rest; send wears none. Since Nov 27 2026 the box has no mic and
    /// the ring never carries the context.
    #[gpui::test]
    fn the_plus_wears_a_hairline_ring_and_no_fill(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (_root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "Sonnet 5.5".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
        let scale = cx.update(|w, _| w.scale_factor());
        let quads = cx.update(|w, _| w.painted_quads());
        let line = cx.update(|_, cx| cx.theme().border_control);
        let ringed = |b: gpui::Bounds<gpui::Pixels>| {
            quads.iter().find(|q| {
                (q.bounds.origin.x.0 - f32::from(b.origin.x) * scale).abs() < 0.6
                    && (q.bounds.origin.y.0 - f32::from(b.origin.y) * scale).abs() < 0.6
                    && (q.bounds.size.width.0 - f32::from(b.size.width) * scale).abs() < 0.6
                    && q.border_widths.top.0 > 0.0
            }).map(|q| (q.border_color, q.border_widths.top.0, q.background.as_solid().is_some_and(|c| c.a > 0.0)))
        };
        let (plus, send) = (cx.debug_bounds("cmp-add").expect("the +"), cx.debug_bounds("cmp-send").expect("send"));
        // Contract change (after Reason's send bar, so the plus looks settled): the
        // ring added on Nov 26 is gone again; neither round button wears one.
        let _ = line;
        assert!(ringed(plus).is_none(), "the + wears no ring");
        assert!(ringed(send).is_none(), "send wears no ring");
    }

    /// The + has no fill at rest, so send is the one filled circle. Contract change: the box holds nothing about the
    /// thread's context any more (no mark, no ring, no number to give it), so the part that put a full context on the
    /// box is gone with it; the scenes' test drives a usage event into a thread and finds the box unchanged.
    #[gpui::test]
    fn the_plus_is_bare_and_never_a_context_ring(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "Sonnet 5.5".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        };
        let filled = |cx: &mut gpui::VisualTestContext, b: gpui::Bounds<gpui::Pixels>| {
            let scale = cx.update(|w, _| w.scale_factor());
            let quads = cx.update(|w, _| w.painted_quads());
            quads.iter().any(|q| {
                (q.bounds.origin.x.0 - f32::from(b.origin.x) * scale).abs() < 0.6
                    && (q.bounds.origin.y.0 - f32::from(b.origin.y) * scale).abs() < 0.6
                    && (q.bounds.size.width.0 - f32::from(b.size.width) * scale).abs() < 0.6
                    && q.background.as_solid().is_some_and(|c| c.a > 0.0)
            })
        };
        draw(cx);
        let (plus, send) = (cx.debug_bounds("cmp-add").expect("the +"), cx.debug_bounds("cmp-send").expect("send"));
        // Contract change (keep the circle): send is a filled circle empty or not, the control
        // the + is read against.
        assert!(filled(cx, send), "empty, send is a filled circle");
        let composer = root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_text("Ship it", cx));
        draw(cx);
        let send = cx.debug_bounds("cmp-send").expect("send");
        assert!(filled(cx, send), "control: with words, send is a filled circle");
        assert!(!filled(cx, plus), "the + has no fill at rest");
        assert!(cx.debug_bounds("cmp-context-ring").is_none() && cx.debug_bounds("cmp-context-warn").is_none() && cx.debug_bounds("cmp-context").is_none(), "nothing about context on the box");
        assert_eq!(cx.debug_bounds("cmp-add"), Some(plus), "the + does not change");
    }

    /// Details' Context line reads "229k / 1m".
    #[test]
    fn the_context_reads_short_counts() {
        assert_eq!(ContextUse { used: 229_000, window: 1_000_000 }.short(), "229k / 1m");
        assert_eq!(ContextUse { used: 124_400, window: 200_000 }.short(), "124k / 200k");
        assert_eq!(ContextUse { used: 1_250, window: 1_500_000 }.short(), "1.3k / 1.5m");
        assert_eq!(tokens(640), "640");
    }

    /// The model and its effort sit inside the box as quiet words with a chevron and no logo; a
    /// channel's "N working" stands there only while work runs and a press opens it. Contract change: the warning mark
    /// past three quarters of the context is gone (the box says nothing about context), and its loop with it.
    #[gpui::test]
    fn the_tail_holds_the_model_or_the_work(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "claude", model: "Opus 5.5".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = root.read_with(cx, |b, _| b.0.clone());
        let draw = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..2 {
                cx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                });
                cx.run_until_parked();
            }
        };
        let inside = |a: gpui::Bounds<gpui::Pixels>, b: gpui::Bounds<gpui::Pixels>| a.left() >= b.left() && a.right() <= b.right() && a.top() >= b.top() && a.bottom() <= b.bottom();
        draw(cx);
        assert!(cx.debug_bounds("cmp-model").is_none(), "control: no tail unless given");
        composer.update(cx, |c, cx| c.set_tail(Tail::Model { name: "Opus 5.5".into(), level: Some("Medium".into()) }, cx));
        draw(cx);
        let (boxed, model, send) = (cx.debug_bounds("cmp-box").unwrap(), cx.debug_bounds("cmp-model").expect("the model words"), cx.debug_bounds("cmp-send-slot").unwrap());
        assert!(inside(model, boxed), "the model is inside the box: {model:?} {boxed:?}");
        assert!(model.right() <= send.left() && (f32::from(send.left() - model.right()) - MIC_GAP).abs() < 0.5, "it stands one gap before send");
        assert!(cx.debug_bounds("cmp-model-name").is_some() && cx.debug_bounds("cmp-model-level").is_some(), "the name and the effort");
        let quads_in = |cx: &mut gpui::VisualTestContext, b: gpui::Bounds<gpui::Pixels>| {
            let scale = cx.update(|w, _| w.scale_factor());
            cx.update(|w, _| w.painted_quads()).iter().filter(|q| q.bounds.origin.x.0 >= f32::from(b.left()) * scale - 0.5 && q.bounds.origin.x.0 < f32::from(b.right()) * scale && q.background.as_solid().is_some_and(|c| c.a > 0.0)).count()
        };
        assert_eq!(quads_in(cx, model), 0, "no logo or fill at rest: words and a chevron only");
        let opened = Rc::new(std::cell::Cell::new(0));
        let o = opened.clone();
        composer.update(cx, |c, cx| {
            c.on_working = Some(Rc::new(move |_, _, _| o.set(o.get() + 1)));
            c.set_tail(Tail::Working(0), cx);
        });
        draw(cx);
        assert!(cx.debug_bounds("cmp-working").is_none() && cx.debug_bounds("cmp-model").is_none(), "nothing working: nothing there");
        composer.update(cx, |c, cx| c.set_tail(Tail::Working(2), cx));
        draw(cx);
        let work = cx.debug_bounds("cmp-working").expect("2 working");
        assert!(inside(work, cx.debug_bounds("cmp-box").unwrap()), "inside the box");
        cx.simulate_click(work.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(opened.get(), 1, "a press opens the running work");
    }

    /// The box's focus hairline and send button's empty-to-ready change ease on kit motion tokens
    /// (`ease::RING`, `ease::HOVER`) instead of snapping.
    #[gpui::test]
    fn focus_ring_and_send_button_ease_on_kit_tokens(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        };
        let composer = root.read_with(cx, |b, _| b.0.clone());
        draw(cx);
        assert_eq!(composer.read_with(cx, |c, _| (c.focus_tween.target(), c.ready_tween.target())), (0.0, 0.0));
        cx.update(|w, cx| {
            let f = composer.read(cx).text_focus(cx);
            w.focus(&f, cx);
        });
        composer.update(cx, |c, cx| c.set_text("hello", cx));
        draw(cx);
        assert_eq!(composer.read_with(cx, |c, _| (c.focus_tween.target(), c.ready_tween.target())), (1.0, 1.0));
        assert!(composer.read_with(cx, |c, _| c.focus_tween.active() || c.focus_tween.value() > 0.0), "focus ring eases toward 1");
        assert!(composer.read_with(cx, |c, _| c.ready_tween.active() || c.ready_tween.value() > 0.0), "send button eases toward ready");
        motion::skip_ahead(motion::ease::HOVER.dur + motion::ease::HOVER.dur);
        draw(cx);
        assert_eq!(composer.read_with(cx, |c, _| (c.focus_tween.value(), c.ready_tween.value())), (1.0, 1.0), "both settle at 1");
        assert!(composer.read_with(cx, |c, _| !c.focus_tween.active() && !c.ready_tween.active()), "nothing moves at rest");
    }

    fn model_box(cx: &mut gpui::TestAppContext) -> (Entity<Composer>, &mut gpui::VisualTestContext) {
        cx.update(crate::init);
        let (root, vcx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "Opus 5.5".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = root.read_with(vcx, |b, _| b.0.clone());
        composer.update(vcx, |c, cx| c.set_tail(Tail::Model { name: "Opus 5.5".into(), level: Some("Medium".into()) }, cx));
        vcx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(400.)));
        (composer, vcx)
    }

    fn settle_draw(cx: &mut gpui::VisualTestContext) {
        for _ in 0..3 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
    }

    /// The coding thread's box (the model read only "Opus" where the other boxes say "Opus 5.5
    /// Medium"): in the two-layer box the words stand over the row, so the tail keeps the whole row between the + and
    /// send and says the model and its effort in full at a coding thread's width; the one row still drops the effort,
    /// then the version, where the words need the room.
    #[gpui::test]
    fn a_two_layer_box_says_the_whole_model_at_a_coding_threads_width(cx: &mut gpui::TestAppContext) {
        let (composer, cx) = model_box(cx);
        composer.update(cx, |c, cx| {
            c.set_column(380., cx);
            c.set_tall(true, cx);
        });
        settle_draw(cx);
        motion::skip_ahead(motion::spring::GROW.settle * 2);
        settle_draw(cx);
        let boxed = cx.debug_bounds("cmp-box").expect("the box");
        assert!(f32::from(boxed.size.width) <= 381.0 && f32::from(boxed.size.height) > PILL_H + 30.0, "control: a narrow two-layer box: {boxed:?}");
        let words = composer.read_with(cx, |c, _| c.shown_tail_words());
        assert_eq!(words, ("Opus 5.5".to_string(), "Medium".to_string()), "the whole model and its effort");
        composer.update(cx, |c, cx| c.set_tall(false, cx));
        settle_draw(cx);
        let words = composer.read_with(cx, |c, _| c.shown_tail_words());
        assert_ne!(words, ("Opus 5.5".to_string(), "Medium".to_string()), "control: the one row at that width makes room for the words");
    }

    /// A double-layered chat box as Reason Machines draws it, the same everywhere, minimized to its one line when the
    /// reader scrolls up: every box is two layers at
    /// rest, its words over the row of the plus, the model and send; folded it is the one-line pill of the words and
    /// send, and focus or typing opens it again.
    /// Contract change (Reason Machines' and Grok's boxes are much thinner): as Reason's, the box rests as the one row
    /// and becomes the two layers only when its words need the room.
    #[gpui::test]
    fn a_box_rests_as_one_row_grows_two_layers_and_folds_to_the_one_line_pill(cx: &mut gpui::TestAppContext) {
        let (composer, cx) = model_box(cx);
        settle_draw(cx);
        let b = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
        let (boxed, plus, send, model) = (b(cx, "cmp-box"), b(cx, "cmp-add"), b(cx, "cmp-send"), b(cx, "cmp-model"));
        assert!(cx.debug_bounds("cmp-text").is_some(), "a plain box rests as the one row");
        assert_eq!(f32::from(boxed.size.height), PILL_H, "the row's height");
        for r in [send, model] {
            assert!((f32::from(r.center().y) - f32::from(plus.center().y)).abs() < 0.5, "the plus, the model and send share its line");
        }
        composer.update(cx, |c, cx| c.set_text("one\ntwo", cx));
        settle_draw(cx);
        motion::skip_ahead(motion::spring::GROW.settle * 2);
        settle_draw(cx);
        let (boxed, plus, send, model) = (b(cx, "cmp-box"), b(cx, "cmp-add"), b(cx, "cmp-send"), b(cx, "cmp-model"));
        assert!(cx.debug_bounds("cmp-text").is_none(), "words that need the room make the two layers");
        assert_eq!(f32::from(boxed.size.height), GROWN_TOP + 2.0 * AreaStyle::MESSAGE.line + GROWN_BAR_H + 2.0 * LINE, "two lines over the row, in its hairline");
        assert_eq!(f32::from(boxed.size.height), composer.read_with(cx, |c, cx| c.height(cx)), "the box is the height it says");
        assert!(plus.top() > boxed.top() + px(GROWN_TOP + 10.) && model.top() > boxed.top() + px(GROWN_TOP + 10.), "the plus and the model sit under the words");
        assert!((f32::from(plus.center().y) - f32::from(send.center().y)).abs() < 0.5, "the plus and send share the row");
        composer.update(cx, |c, cx| c.set_folded(true, cx));
        settle_draw(cx);
        // Contract change: the fold glides on the size spring (`a_fold_and_an_opening_glide_...`), so the pill is read
        // once it lands.
        motion::skip_ahead(motion::spring::SIZE.settle * 2);
        settle_draw(cx);
        let folded = b(cx, "cmp-box");
        assert_eq!(f32::from(folded.size.height), PILL_H, "folded: the one-line pill");
        assert!(cx.debug_bounds("cmp-text").is_some() && cx.debug_bounds("cmp-send").is_some(), "its words and send");
        assert!(cx.debug_bounds("cmp-model").is_none(), "no model in the folded pill");
        cx.update(|w, cx| {
            let f = composer.read(cx).text_focus(cx);
            w.focus(&f, cx);
        });
        settle_draw(cx);
        assert!(!composer.read_with(cx, |c, _| c.folded()), "focus opens it");
        cx.update(|w, cx| w.blur(cx));
        composer.update(cx, |c, cx| c.set_folded(true, cx));
        settle_draw(cx);
        composer.update(cx, |c, cx| c.area.update(cx, |a, cx| a.set_text("w", cx)));
        settle_draw(cx);
        assert!(!composer.read_with(cx, |c, _| c.folded()), "typing opens it");
    }

    /// The plus and send are spaced alike and their icons one size: the plus and send are one size and stand the same
    /// distance in from the box's sides and its foot; the corners are concentric with them.
    #[gpui::test]
    fn the_plus_and_send_are_one_size_one_inset(cx: &mut gpui::TestAppContext) {
        let (_composer, cx) = model_box(cx);
        settle_draw(cx);
        let b = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
        let (boxed, plus, send) = (b(cx, "cmp-box"), b(cx, "cmp-add"), b(cx, "cmp-send"));
        let dims = |r: gpui::Bounds<gpui::Pixels>| (f32::from(r.size.width), f32::from(r.size.height));
        assert_eq!(dims(plus), (SEND_D, SEND_D), "the plus is the round button's size");
        assert_eq!(dims(send), (SEND_D, SEND_D), "send is the same size");
        // Contract change ("the circle should get bigger"; Reason's was 28).
        assert_eq!(SEND_D, 32.0, "the bigger circle, 32");
        let (left, right) = (f32::from(plus.left() - boxed.left()), f32::from(boxed.right() - send.right()));
        let (foot_p, foot_s) = (f32::from(boxed.bottom() - plus.bottom()), f32::from(boxed.bottom() - send.bottom()));
        assert!((left - right).abs() < 0.5 && (foot_p - foot_s).abs() < 0.5, "one inset each side and at the foot: {left} {right} {foot_p} {foot_s}");
        assert!((left - EDGE).abs() < 0.5 && (foot_s - EDGE).abs() < 0.5, "EDGE in: {left} {foot_s}");
        assert_eq!(GROWN_R, EDGE + SEND_D / 2.0, "concentric corners");
        assert_eq!(PLUS_GLYPH, crate::icons::BOX_ICON, "the plus glyph is send's size");
    }

    /// A chat box bounces up a little as a chat starts: words that wrap grow
    /// the box up on a spring that passes its new height a little and settles there; under reduced motion it is at its
    /// new height at once.
    #[gpui::test]
    fn the_box_grows_up_with_a_slight_bounce_and_at_once_under_reduced_motion(cx: &mut gpui::TestAppContext) {
        let (composer, cx) = model_box(cx);
        let t0 = std::time::Instant::now();
        motion::set_virtual_now(Some(t0));
        settle_draw(cx);
        let one = f32::from(cx.debug_bounds("cmp-box").expect("the box").size.height);
        composer.update(cx, |c, cx| c.set_text("one\ntwo\nthree", cx));
        settle_draw(cx);
        let target = composer.read_with(cx, |c, cx| c.height(cx));
        assert!(target > one + 40.0, "three lines want more room: {one} {target}");
        let at = |cx: &mut gpui::VisualTestContext, ms: u64| {
            motion::set_virtual_now(Some(t0 + std::time::Duration::from_millis(ms)));
            settle_draw(cx);
            let (b, send) = (cx.debug_bounds("cmp-box").expect("the box"), cx.debug_bounds("cmp-send").expect("send"));
            (f32::from(b.size.height), f32::from(b.bottom() - send.bottom()))
        };
        let (start, _) = at(cx, 0);
        assert!(start < target - 1.0, "it starts from where it stood: {start} {target}");
        let mut peak = 0.0_f32;
        for i in 1..=40 {
            let (h, foot) = at(cx, i * 10);
            assert!((foot - EDGE).abs() < 0.5, "its row stays on the foot while it grows up: {foot}");
            peak = peak.max(h);
        }
        assert!(peak > target + 0.5 && peak < target + 0.15 * (target - one), "a slight bounce past it: {peak} over {target}");
        assert!((at(cx, 900).0 - target).abs() < 0.5, "and settles there");
        cx.update(|_, cx| cx.set_reduce_motion(true));
        composer.update(cx, |c, cx| c.set_text("one", cx));
        let (h, _) = at(cx, 905);
        assert!((h - one).abs() < 0.5, "less motion: at its height at once: {h} {one}");
        cx.update(|_, cx| cx.set_reduce_motion(false));
        motion::set_virtual_now(None);
    }

    /// The box's height and whether it still moves, `ms` into a test clock that starts at `t0`.
    fn box_h_at(cx: &mut gpui::VisualTestContext, t0: std::time::Instant, ms: u64) -> f32 {
        motion::set_virtual_now(Some(t0 + std::time::Duration::from_millis(ms)));
        settle_draw(cx);
        f32::from(cx.debug_bounds("cmp-box").expect("the box").size.height)
    }

    /// A line that wraps while the box still grows (fast typing, a paste landing line by line) carries the box on at the
    /// speed it had: the grow restarted its spring from still on every wrap, so the box stalled and lurched at each one.
    /// The control: a box that grew only once moves at least as fast at the same moment.
    #[gpui::test]
    fn a_wrap_mid_grow_keeps_the_boxs_speed(cx: &mut gpui::TestAppContext) {
        let (composer, cx) = model_box(cx);
        let t0 = std::time::Instant::now();
        motion::set_virtual_now(Some(t0));
        settle_draw(cx);
        composer.update(cx, |c, cx| c.set_text("one\ntwo", cx));
        box_h_at(cx, t0, 0);
        let (h0, h1) = (box_h_at(cx, t0, 32), box_h_at(cx, t0, 40));
        let before = h1 - h0;
        assert!(before > 0.5, "control: the box is on its way up: {h0} {h1}");
        composer.update(cx, |c, cx| c.set_text("one\ntwo\nthree", cx));
        let (r0, r1) = (box_h_at(cx, t0, 40), box_h_at(cx, t0, 48));
        assert!((r0 - h1).abs() < 0.5, "no jump at the wrap: {h1} {r0}");
        assert!(r1 - r0 > 0.6 * before, "it carries on at its speed: {} over 8 ms after the wrap, {before} before", r1 - r0);
        let target = composer.read_with(cx, |c, cx| c.height(cx));
        assert!((box_h_at(cx, t0, 1200) - target).abs() < 0.5, "and settles on the new height");
        motion::set_virtual_now(None);
    }

    /// Contract change (scrolling up the thread snapped the box): a box folding to its one-line pill as the reader goes
    /// up the thread, and opening again on the way back, glides between the two heights on the size spring instead of
    /// cutting; under reduced motion it is the new height at once.
    #[gpui::test]
    fn a_fold_and_an_opening_glide_and_are_at_once_under_reduced_motion(cx: &mut gpui::TestAppContext) {
        let (composer, cx) = model_box(cx);
        let t0 = std::time::Instant::now();
        motion::set_virtual_now(Some(t0));
        composer.update(cx, |c, cx| c.set_text("one\ntwo\nthree", cx));
        // Its lines lay out over a frame or two: the box stands open once they have and it has grown to them.
        box_h_at(cx, t0, 0);
        box_h_at(cx, t0, 1000);
        let open = box_h_at(cx, t0, 2000);
        assert_eq!(open, composer.read_with(cx, |c, cx| c.height(cx)), "control: it stands at its full height");
        assert!(open > PILL_H + 40.0, "control: three lines stand open: {open}");
        composer.update(cx, |c, cx| c.set_folded(true, cx));
        let start = box_h_at(cx, t0, 2000);
        assert!((start - open).abs() < 0.5, "the fold starts from where the box stood: {start} {open}");
        let mid = box_h_at(cx, t0, 2060);
        assert!(mid < open - 1.0 && mid > PILL_H + 1.0, "on its way down: {mid}");
        let settle = motion::spring::SIZE.settle.as_millis() as u64;
        assert_eq!(box_h_at(cx, t0, 2000 + settle + 20), PILL_H, "it rests as the one-line pill");
        motion::set_virtual_now(Some(t0 + std::time::Duration::from_millis(3000)));
        composer.update(cx, |c, cx| c.set_folded(false, cx));
        let back = box_h_at(cx, t0, 3000);
        assert!((back - PILL_H).abs() < 0.5, "opening starts from the pill: {back}");
        let rising = box_h_at(cx, t0, 3060);
        assert!(rising > PILL_H + 1.0 && rising < open - 1.0, "on its way up: {rising}");
        let rest = box_h_at(cx, t0, 3000 + settle + 20);
        assert!((rest - open).abs() < 0.5, "and rests open: {rest} {open}");
        cx.update(|_, cx| cx.set_reduce_motion(true));
        composer.update(cx, |c, cx| c.set_folded(true, cx));
        assert_eq!(box_h_at(cx, t0, 4000), PILL_H, "less motion: folded at once");
        cx.update(|_, cx| cx.set_reduce_motion(false));
        motion::set_virtual_now(None);
    }

    struct OnPage(Entity<Composer>, gpui::FocusHandle);

    impl Render for OnPage {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().track_focus(&self.1).child(self.0.clone())
        }
    }

    /// The factory board's prompt box (a click on the two-layer box's row took no words): a click anywhere on
    /// the box, its row under the words included, gives the words focus, on a page that takes focus itself.
    #[gpui::test]
    fn a_click_on_the_boxs_row_gives_the_words_focus_on_a_focusable_page(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Default::default(), commands: Default::default() };
            OnPage(cx.new(|cx| Composer::new("cmp", config, cx)), cx.focus_handle())
        });
        cx.simulate_resize(gpui::size(px(900.), px(400.)));
        settle_draw(cx);
        let (composer, page) = root.read_with(cx, |p, _| (p.0.clone(), p.1.clone()));
        let (boxed, send) = (cx.debug_bounds("cmp-box").expect("the box"), cx.debug_bounds("cmp-send").expect("send"));
        let in_row = gpui::point(boxed.center().x, send.center().y);
        cx.simulate_click(in_row, gpui::Modifiers::none());
        settle_draw(cx);
        let words = composer.read_with(cx, |c, cx| c.text_focus(cx));
        assert!(cx.update(|w, _| words.is_focused(w)), "the words have focus");
        cx.simulate_click(gpui::point(px(4.), px(4.)), gpui::Modifiers::none());
        settle_draw(cx);
        assert!(cx.update(|w, _| page.is_focused(w)), "control: a click on the page focuses the page");
    }

    fn sample_mentions() -> Vec<Mention> {
        let m = |name: &str, hint: &str, detail: &str| Mention { name: name.to_string().into(), hint: hint.to_string().into(), face: Face::Icon("at"), provider: "".into(), owner: "".into(), detail: detail.to_string().into(), insert: None };
        vec![
            m("Fix the signup form validation", "Session", "Working on the form and its tests"),
            m("Add tests for the launch page", "Session", "PR ready for review"),
            m("Lead", "Pilot", ""),
            m("Scout", "Pilot", ""),
            m("Priya Shah", "Person", ""),
            Mention { name: "Alex Kim".into(), hint: "Design".into(), face: Face::Person { initials: "AK".into(), fill: 0 }, provider: "".into(), owner: "".into(), detail: "".into(), insert: None },
            m("Weekly digest", "Routine", "Every Friday"),
            m("Old notes", "Thread", ""),
        ]
    }

    fn open_mention_menu(cx: &mut gpui::TestAppContext) -> &mut gpui::VisualTestContext {
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Rc::new(sample_mentions()), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        cx.simulate_resize(gpui::size(px(900.), px(900.)));
        let composer = root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_text("@", cx));
        settle_draw(cx);
        cx
    }

    /// Reason's `@` menu heads its kinds: the menu heads each kind's rows once, in
    /// the order they come ("sessions, pilots, people, routines"), and a row under a head draws no kind word of its
    /// own; a kind with no head keeps its word.
    #[gpui::test]
    fn the_mention_menu_heads_each_kind(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let cx = open_mention_menu(cx);
        let top = |cx: &mut gpui::VisualTestContext, s: String| {
            let sel: &'static str = Box::leak(s.into_boxed_str());
            cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn")).top()
        };
        let heads = ["Sessions", "Pilots", "People", "Routines"].map(|h| top(cx, format!("cmp-mention-head-{h}")));
        assert!(heads.windows(2).all(|w| w[0] < w[1]), "the heads in the rows' order: {heads:?}");
        for (head, first) in [(0, 0), (1, 2), (2, 4), (3, 6)] {
            assert!(heads[head] < top(cx, format!("cmp-mention-row-{first}")), "head {head} stands over its first row");
        }
        assert!(top(cx, "cmp-mention-row-1".into()) < heads[1], "the second session stays under Sessions");
        assert!(top(cx, "cmp-mention-row-5".into()) < heads[3], "a person by their face stays under People");
        for i in [0, 1, 2, 3, 4, 6] {
            assert!(cx.debug_bounds(Box::leak(format!("cmp-mention-hint-{i}").into_boxed_str())).is_none(), "row {i}: no kind word under its head");
        }
        assert!(cx.debug_bounds("cmp-mention-hint-5").is_some(), "a person's role is more than their kind: it stays");
        assert!(cx.debug_bounds("cmp-mention-hint-7").is_some(), "control: a kind with no head keeps its word");
    }

    /// Reason's section name, measured on its sidebar and its Search (reason-ref live 02 and 07, 11-dark-search): 13 / 420
    /// on its 18 line.
    const REASON_SECTION_SIZE: f32 = 13.0;
    const REASON_SECTION_NAME: crate::typeface::Role = crate::typeface::Role { size: REASON_SECTION_SIZE, weight: crate::typeface::UI_WEIGHT, mono: false };

    /// One drawn head against Reason's section name: its line box is the 13's and it is as wide as the 13 sets it.
    fn reasons_section_name(name: &str, head: gpui::Bounds<gpui::Pixels>, cx: &mut gpui::VisualTestContext) -> Result<(), String> {
        let line = crate::typeface::line_px(REASON_SECTION_NAME);
        let (h, w) = (f32::from(head.size.height), f32::from(head.size.width));
        if (h - line).abs() > 0.5 {
            return Err(format!("{name}: the head stands on a {h} line, Reason's section name on {line}"));
        }
        let want = cx.update(|win, _| crate::typeface::text_width(name, REASON_SECTION_NAME, win));
        // Layout rounds a line's width up to the pixel: within one of the shaped width (a step of size moves it ~5).
        if (w - want).abs() >= 1.0 {
            return Err(format!("{name}: the head is {w} wide, Reason's section name sets it {want}"));
        }
        Ok(())
    }

    /// The section heads follow Reason Machines, in size as well as colour; DECISIONS, Nov 29: Search and @ "draw one
    /// list: the same rows and section heads" as Reason. Every head the @ menu draws (its kinds, read from the menu's own
    /// grouping) is Reason's section name. Control: a 12-px head fails the check.
    #[gpui::test]
    fn the_mention_menus_heads_are_reasons_section_name(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let cx = open_mention_menu(cx);
        let mut groups: Vec<&'static str> = sample_mentions().iter().map(mention_group).filter(|g| !g.is_empty()).collect();
        groups.dedup();
        assert!(groups.len() >= 3, "{groups:?}");
        for g in &groups {
            let sel: &'static str = Box::leak(format!("menu-head:{g}").into_boxed_str());
            let head = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
            reasons_section_name(g, head, cx).unwrap_or_else(|e| panic!("{e}"));
        }
        let (_, plant) = cx.add_window_view(|_, cx| Plant(cx.theme().text3));
        plant.update(|w, cx| w.draw(cx).clear(cx));
        let planted = plant.debug_bounds("plant-head").expect("the planted head");
        assert!(reasons_section_name("Sessions", planted, plant).is_err(), "control: a 12-px head fails");
    }

    struct Plant(gpui::Hsla);
    impl gpui::Render for Plant {
        fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div().child(label("Sessions", crate::typeface::Role::CAPTION, self.0).debug_selector(|| "plant-head".into()))
        }
    }

    /// A session's state read "Workin", "PR reac": a row's detail that does not fit ends whole
    /// glyphs before the kind's room, with an ellipsis, never a letter cut through.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_mention_rows_detail_ends_in_an_ellipsis_not_a_cut() {
        let mut app = gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, std::sync::Arc::new(gpui_apple::AppleTextSystem::new()));
        app.update(crate::init);
        let cx = open_mention_menu(&mut app);
        let scale = cx.update(|w, _| w.scale_factor());
        let glyphs: Vec<(f32, f32, f32)> = cx.update(|w, _| w.painted_glyph_bounds()).into_iter().map(|(b, _)| (b.origin.x.0 / scale, (b.origin.x.0 + b.size.width.0) / scale, (b.origin.y.0 + b.size.height.0 / 2.) / scale)).collect();
        for i in [0usize, 1] {
            let row = cx.debug_bounds(Box::leak(format!("cmp-mention-row-{i}").into_boxed_str())).expect("the row");
            let detail = cx.debug_bounds(Box::leak(format!("cmp-mention-detail-{i}").into_boxed_str())).expect("its detail");
            let (l, r) = (f32::from(detail.left()), f32::from(detail.right()));
            let (t, b) = (f32::from(row.top()), f32::from(row.bottom()));
            let inside: Vec<_> = glyphs.iter().filter(|g| g.2 > t && g.2 < b && g.0 >= l - 0.5 && g.0 < r).collect();
            assert!(!inside.is_empty(), "row {i}: its detail draws");
            assert!(detail.right() <= row.right(), "row {i}: the detail ends inside its row: {detail:?} {row:?}");
            assert!(inside.iter().all(|g| g.1 <= r + 0.5), "row {i}: no letter is cut at the detail's end ({r}): {inside:?}");
        }
    }

    /// A session's "Needs you" read "Ne..." beside "Rename the plans on the launch page": when the row has no room for
    /// both, the long name gives way and a short detail reads whole; with room, a long detail reads whole too. Control:
    /// a long detail beside a long name keeps its share and ends in its row.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_short_detail_reads_whole_and_a_long_name_gives_way() {
        let mut app = gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, std::sync::Arc::new(gpui_apple::AppleTextSystem::new()));
        app.update(crate::init);
        let m = |name: &str, detail: &str| Mention { name: name.to_string().into(), hint: "Session".into(), face: Face::Icon("at"), provider: "".into(), owner: "".into(), detail: detail.to_string().into(), insert: None };
        let (long, state, said) = ("Rename the plans on the launch page and the pricing table", "Needs you", "Working on the form and its tests");
        let mentions = vec![m(long, state), m("Lead", said), m(long, said)];
        let (root, cx) = app.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Rc::new(mentions), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        cx.simulate_resize(gpui::size(px(900.), px(900.)));
        let composer = root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_text("@", cx));
        settle_draw(cx);
        let at = |cx: &mut gpui::VisualTestContext, s: String| cx.debug_bounds(Box::leak(s.into_boxed_str())).expect("drawn");
        let natural = |cx: &mut gpui::VisualTestContext, s: &str| cx.update(|w, _| crate::typeface::text_width(s, pick_list::DESC, w));
        for (i, detail) in [(0, state), (1, said), (2, said)] {
            let (d, row) = (at(cx, format!("cmp-mention-detail-{i}")), at(cx, format!("cmp-mention-row-{i}")));
            let (w, need) = (f32::from(d.size.width), natural(cx, detail));
            assert!(d.right() <= row.right(), "row {i}: the detail ends inside its row: {d:?} {row:?}");
            if i < 2 {
                assert!(w + 0.5 >= need, "row {i}: {detail:?} reads whole ({need} wide): {d:?}");
            } else {
                assert!(w < need && w + 0.5 >= MENTION_DETAIL_KEEP, "control: a long detail beside a long name keeps {MENTION_DETAIL_KEEP} and ends in an ellipsis: {w} of {need}");
            }
        }
    }

    /// The @ must be centred with the plus and the other icons: in the
    /// one-line pill the typed words and the placeholder sit on the plus's and send's centre line, at Default and Large.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_pills_words_sit_on_the_plus_and_send_line() {
        let mut app = gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, std::sync::Arc::new(gpui_apple::AppleTextSystem::new()));
        let cx = &mut app;
        use crate::typeface::TextSize;
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message Lead".into(), model_icon: "", model: "".into(), mentions: Default::default(), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = root.read_with(cx, |b, _| b.0.clone());
        cx.simulate_resize(gpui::size(px(900.), px(300.)));
        for size in [TextSize::Default, TextSize::Large] {
            for typed in ["", "@", "Hello there"] {
                cx.update(|_, cx| crate::theme::set_text_size(size, cx));
                composer.update(cx, |c, cx| c.set_text(typed, cx));
                cx.run_until_parked();
                composer.update(cx, |c, cx| c.set_folded(true, cx));
                settle_draw(cx);
                let scale = cx.update(|w, _| w.scale_factor());
                let text = cx.debug_bounds("cmp-text").expect("the pill's words");
                let gs: Vec<(f32, f32)> = cx.update(|w, _| w.painted_glyph_bounds()).into_iter().map(|(b, _)| (b.origin.x.0 / scale + b.size.width.0 / scale / 2., b.origin.y.0 / scale)).zip(cx.update(|w, _| w.painted_glyph_bounds()).into_iter().map(|(b, _)| (b.origin.y.0 + b.size.height.0) / scale)).filter(|((x, y), _)| {
                    *x >= f32::from(text.left()) && *x <= f32::from(text.right()) && *y >= f32::from(text.top()) - 4. && *y <= f32::from(text.bottom())
                }).map(|((_, top), bottom)| (top, bottom)).collect();
                assert!(!gs.is_empty(), "{size:?} {typed:?}: the words draw ink");
                // Cap to baseline, as the eye reads a line: the tallest top and the bottom most glyphs sit on.
                let top = gs.iter().map(|g| g.0).fold(f32::MAX, f32::min);
                let mut bottoms: Vec<i32> = gs.iter().map(|g| g.1.round() as i32).collect();
                bottoms.sort();
                let base = bottoms.iter().max_by_key(|b| bottoms.iter().filter(|x| x == b).count()).copied().unwrap_or(0) as f32;
                let words = (top + base) / 2.;
                let plus = f32::from(cx.debug_bounds("cmp-add").expect("the plus").center().y);
                let send = f32::from(cx.debug_bounds("cmp-send").expect("send").center().y);
                assert!((plus - send).abs() <= 0.5, "{size:?}: the plus and send share a line: {plus} {send}");
                assert!((words - plus).abs() <= 1.0, "{size:?} {typed:?}: the words' centre {words} is the plus's and send's {plus}");
            }
        }
        cx.update(|_, cx| crate::theme::set_text_size(TextSize::Default, cx));
    }

    /// Reason Machines' and Grok's boxes are much thinner, and the @ must be centred with the plus and the other icons.
    /// Reason's box in a conversation, computed at rest: one
    /// row 46 high, a 1px edge and 8 padding, the +, the words, the model, the mic and send all centred on one line. A
    /// conversation's box at rest, empty or with one line holding an @mention, is that row, unfolded.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_conversation_box_at_rest_is_reasons_one_row_with_the_mention_on_its_line() {
        let mut app = gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, std::sync::Arc::new(gpui_apple::AppleTextSystem::new()));
        let cx = &mut app;
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message #site-launch".into(), model_icon: "", model: "Opus 5.5".into(), mentions: Rc::new(sample_mentions()), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_tail(Tail::Model { name: "Opus 5.5".into(), level: Some("Medium".into()) }, cx));
        cx.simulate_resize(gpui::size(px(900.), px(300.)));
        for typed in ["", "@Lead can you look at these?"] {
            composer.update(cx, |c, cx| c.set_text(typed, cx));
            settle_draw(cx);
            assert!(!composer.read_with(cx, |c, _| c.folded()), "at rest, not folded");
            let b = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{typed:?}: {s} is drawn"));
            let (boxed, plus, send, model) = (b(cx, "cmp-box"), b(cx, "cmp-add"), b(cx, "cmp-send"), b(cx, "cmp-model"));
            assert_eq!(f32::from(boxed.size.height), 46.0, "{typed:?}: Reason's one row, 46 high");
            // Contract change ("the circle should get bigger"): 32 buttons, so EDGE (7) in.
            assert_eq!(f32::from(plus.left() - boxed.left()), EDGE, "{typed:?}: the plus EDGE in");
            assert_eq!(f32::from(boxed.right() - send.right()), EDGE, "{typed:?}: send EDGE in from the end");
            let plus_y = f32::from(plus.center().y);
            for (what, r) in [("send", send), ("the model", model)] {
                assert!((f32::from(r.center().y) - plus_y).abs() <= 0.5, "{typed:?}: {what} is on the plus's line");
            }
            let text = b(cx, "cmp-text");
            let scale = cx.update(|w, _| w.scale_factor());
            let gs: Vec<(f32, f32)> = cx
                .update(|w, _| w.painted_glyph_bounds())
                .into_iter()
                .map(|(g, _)| (g.origin.x.0 / scale + g.size.width.0 / scale / 2., g.origin.y.0 / scale, (g.origin.y.0 + g.size.height.0) / scale))
                .filter(|(x, top, bottom)| *x >= f32::from(text.left()) && *x <= f32::from(text.right()) && *top >= f32::from(boxed.top()) && *bottom <= f32::from(boxed.bottom()))
                .map(|(_, top, bottom)| (top, bottom))
                .collect();
            assert!(!gs.is_empty(), "{typed:?}: the words draw ink");
            // Cap to baseline, as the eye reads a line: the tallest top and the bottom most glyphs sit on.
            let top = gs.iter().map(|g| g.0).fold(f32::MAX, f32::min);
            let mut bottoms: Vec<i32> = gs.iter().map(|g| g.1.round() as i32).collect();
            bottoms.sort();
            let base = bottoms.iter().max_by_key(|v| bottoms.iter().filter(|x| x == v).count()).copied().unwrap_or(0) as f32;
            let words = (top + base) / 2.;
            assert!((words - plus_y).abs() <= 1.0, "{typed:?}: the words' centre {words} is the plus's {plus_y}");
        }
    }

    /// The smallest window at Large (a channel's box folded to nothing beside its Details pane still
    /// opened its `@` menu, over the pane): a box that draws nothing opens no menu; with room it does.
    #[gpui::test]
    fn a_box_folded_to_nothing_opens_no_menu(cx: &mut gpui::TestAppContext) {
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| {
            let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "".into(), mentions: Rc::new(sample_mentions()), commands: Default::default() };
            Boxed(cx.new(|cx| Composer::new("cmp", config, cx)))
        });
        let composer = root.read_with(cx, |b, _| b.0.clone());
        composer.update(cx, |c, cx| c.set_text("@", cx));
        for (w, open) in [(FOLDED_W - 20.0, false), (0.0, false), (900.0, true)] {
            cx.simulate_resize(gpui::size(px(w), px(900.)));
            settle_draw(cx);
            assert_eq!(cx.debug_bounds("cmp-mention-menu").is_some(), open, "{w} wide: the menu opens {open}");
        }
    }
}
