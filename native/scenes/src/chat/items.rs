//! One renderer per thread item (COMPONENTS C): messages with the doc chip and its link card, the
//! brain quote and the replies row with its thread preview, activity blocks, handoff rows, DM
//! bubbles and pilot lines (citations, question card), the thinking row, the error line with its
//! tooltip, the rate-limit card and `/btw` asides. Geometry is the reference's, in a 720 column.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, px, AnyElement, App, Div, Entity, FontWeight, HighlightStyle, Hsla, InteractiveElement,
    IntoElement, ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled,
    StyledText, Window,
};
use nova_kit::overlays::context::ContextMenuExt;
use nova_kit::controls::composer::Face;
use nova_kit::controls::focus::KeyRing;
use nova_kit::controls::{
    avatar, fade_listener, file_badge, hover_mix, hover_state, mix, popover, shimmer_text, Button,
    ButtonKind,
};
use std::rc::Rc;

use nova_kit::icons::{icon, mark, Mark};
use nova_kit::markdown::{self, Doc, Look};
use nova_kit::typeface::{figures, label, mono, styled, Role};
use nova_kit::units::{
    hair, nav, radius, sp_1, sp_10, sp_11, sp_12, sp_16, sp_2, sp_3, sp_4, sp_5, sp_6, sp_7, sp_8, sp_9,
};
use nova_kit::{live_mark, u, ActiveTheme, Theme};

use super::data::{
    Brain, DocChip, ErrorInfo, Item, Made, Question, RateLimit, Reaction, Replies, Span, Step,
    ThreadModel, Who, Work,
};
use super::view::ThreadView;

/// The face a text element is set in, as its style names it: the family, and "+tnum" with tabular figures.
pub(crate) fn text_face(el: &mut Div) -> String {
    let text = &el.style().text;
    let tnum = text.font_features.as_ref().is_some_and(|f| f.0.iter().any(|(k, v)| k == "tnum" && *v == 1));
    format!("{}{}", text.font_family.clone().unwrap_or_default(), if tnum { "+tnum" } else { "" })
}

/// A message header's time (coordinator, Nov 30: "Use the sans face at the meta size and meta colour, with tabular
/// figures if the kit has them. Keep mono only for code, branches and diff counts"): the kit's figures at the meta
/// size. Its marker (`<sel>:face:<face>`) names the face it is set in, so a test reads what is drawn.
pub(crate) fn header_time(time: SharedString, ink: Hsla, sel: String) -> Div {
    let mut el = figures(time, Role::META, ink);
    let mark = format!("{sel}:face:{}", text_face(&mut el));
    el.debug_selector(move || sel).child(div().absolute().debug_selector(move || mark))
}

// Heights the reference fixes off the 2 px spacing scale, one name per role (#1029: a call site carries no bare
// height literal, and a constant named for its own number does not count as a name).
/// A doc chip: one pill-high row.
pub(crate) const DOC_CHIP_H: f32 = super::refs::FILE_TILE_H;
/// A chip row in a message: as tall as the chip it holds.
/// A replies row: two lines plus the detail gap (#506).
const REPLIES_ROW_H: f32 = 56.;
/// The card kind older first runs stored in the setup guide's chat.
pub(crate) const FIRST_RUN_CARD: &str = "first_run";
/// The tile the card's glyph sits on.
const REPLIES_TILE: f32 = 32.;
/// The "open thread" footer row of a thread preview.
const THREAD_PREVIEW_OPEN_H: f32 = 42.;
/// An error line: icon, text and its Retry.
const ERROR_LINE_H: f32 = 26.;
/// An error card's caption row.
const ERROR_CAPTION_H: f32 = 27.;
/// A peer's line in the thread: at least this tall, grows with its text.
const PEER_LINE_H: f32 = 26.;
/// A row of the status card.
const STATUS_ROW_H: f32 = 26.;
/// An output card's header row.
const OUTPUT_CARD_H: f32 = 34.;
/// An activity row that carries a doc chip.
const ACTIVITY_CHIP_H: f32 = DOC_CHIP_H;
/// An activity row's plain text line.
const ACTIVITY_LINE_H: f32 = 23.;
/// One option card inside the screenshot preview.
const SCREENSHOT_OPTION_H: f32 = 74.;
/// The browser frame of the screenshot preview.
const SCREENSHOT_FRAME_H: f32 = 162.;
/// The red annotation box the person drew on the screenshot preview.
const SCREENSHOT_PEN_H: f32 = 84.;
/// A skeleton text bar in the screenshot preview.
const SKELETON_BAR_H: f32 = 3.;
/// A file attachment chip inside a person's bubble.
const BUBBLE_ATTACHMENT_H: f32 = 29.;
/// One answer option of a question card.
const QUESTION_OPTION_H: f32 = 40.;
/// A several-picks mark's corners (the kit has no 6 token; named here once).
const PICKS_RADIUS: f32 = 6.0;

/// The Ask tray: how far it stands in from each side of the chat box, so its sides land on the
/// box's straight top edge (the box's corner is 22).
pub const TRAY_INSET: f32 = 24.0;
const TRAY_PAD_TOP: f32 = 12.0;
pub(crate) const TRAY_HEAD_H: f32 = 20.0;
const TRAY_HEAD_GAP: f32 = 8.0;
const TRAY_PAD_BOTTOM: f32 = 8.0;
/// The tray's rows scroll past this many.
const TRAY_ROWS: usize = 6;
/// How far the Ask tray rises over the chat box's top edge: its head, one row per choice, its pads. Its own top line
/// is one more, and it tucks that much under the box's line so the two hairlines are one. The list's bottom inset takes
/// this so the last message never sits under the tray.
pub fn dock_height(choices: usize) -> f32 {
    TRAY_PAD_TOP + TRAY_HEAD_H + TRAY_HEAD_GAP + choices.min(TRAY_ROWS) as f32 * nova_kit::controls::card::ROW_H + TRAY_PAD_BOTTOM
}
/// The air between a goal tray and the Ask tray under it.
pub const DOCK_GAP: f32 = 8.0;
/// One citation row under a message.
const CITATION_ROW_H: f32 = 30.;
/// The reply line of an aside.
const ASIDE_LINE_H: f32 = 23.;
/// The channel Pilot model-ask card: matches `model_menu`'s two-column Model | Reasoning layout.
const MODEL_CARD_LIST_W: f32 = 272.0;
const MODEL_CARD_REASON_W: f32 = 168.0;
const MODEL_CARD_W: f32 = MODEL_CARD_LIST_W + MODEL_CARD_REASON_W;
const MODEL_CARD_SOLO_W: f32 = 340.0;
const MODEL_CARD_HEAD_H: f32 = 40.0;
const MODEL_CARD_PAD: f32 = 6.0;
const MODEL_CARD_MAX_H: f32 = 7.0 * nova_kit::controls::menu::ROW_H + 2.0 * MODEL_CARD_PAD;

/// Where hover popovers anchor: bounds of a chip (kind 0) or a replies label (kind 1) per item,
/// recorded when the item paints (list measuring passes do not paint), read by the thread view,
/// which draws the popover once above the list.
pub type Anchors = std::rc::Rc<
    std::cell::RefCell<std::collections::HashMap<(u8, usize), gpui::Bounds<gpui::Pixels>>>,
>;

/// The [`Anchors`] key of the chat box's dock: a thread's composer column (the box and what stands on it), or New's
/// whole start (its switch row, the box and the line under it). The model picker opens clear of it.
pub const DOCK: (u8, usize) = (252, 0);

pub fn probe(anchors: &Anchors, key: (u8, usize)) -> AnyElement {
    let a = anchors.clone();
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, _, _| {
            a.borrow_mut().insert(key, bounds);
        },
    )
    .absolute()
    .left_0()
    .top_0()
    .size_full()
    .into_any_element()
}

/// Per-item view state the renderer needs.
#[derive(Clone, Default)]
pub struct ItemUi {
    pub anchors: Anchors,
    /// The Ask tray draws inside the thread's own render, where the view cannot be read: it hands its pager focus along.
    pub pager: Option<gpui::FocusHandle>,
    /// A form's several-picks field: the choices picked so far.
    pub said: Vec<String>,
    /// A form's short-text field: the chat box holds no words yet.
    pub box_empty: bool,
    pub ix: usize,
    pub gap: f32,
    pub option_hover: Option<usize>,
    pub answer: Option<usize>,
    pub open: bool,
    pub page: Option<(usize, usize)>,
    pub error_hover: bool,
    /// The item's error is behind the newest agent line: it draws collapsed and quiet (462, [`recovered`]).
    pub recovered: bool,
    pub dm: bool,
    /// A group chat (people and Pilots as one direct thread, 394): a sender's name sits over the first
    /// bubble of each run.
    pub group: bool,
    /// Two Pilots' talk watched beside a chat ([`super::thread_panel::Talk`]): each run wears its face and name once,
    /// on a line over its first bubble.
    pub watch: bool,
    /// The thread draws as turns ([`super::view::ThreadView::turns`]): the person's bubble on the right, the answer
    /// unnamed across the column.
    pub turns: bool,
    /// The first of a speaker's run of lines (a group names its sender there): [`same_speaker`] of the row before.
    pub head: bool,
    /// A peer's item, nested under the Pilot reporting this turn ([`nested`]).
    pub nested: bool,
    /// A nested report's details are open ([`report_summary`]).
    pub report_open: bool,
    /// A Pilot's line right under that Pilot's own post: the post names it, so a card-only line draws no second face.
    pub under_post: bool,
    /// A Pilot chat: its live line wears the Pilot's face, once per turn. A chat with a coding agent wears none.
    pub pilot_chat: bool,
    /// A channel or a group chat: a Pilot posts only its report here, and its name opens its own chat ([`own_chat`]).
    pub room: bool,
    /// A Pilot's own chat: its Pilot. Another Pilot's line in it (a peer's answer) wears that Pilot's face and name.
    pub host: Option<Mark>,
    /// A report in a room: its run in its Pilot's own chat, where the Pilot's name and face open it.
    pub own_run: Option<nova_data::sequence_core::groupchat::OwnRun>,
    /// A report in a room: the coding threads its run handed work to, one card each under it ([`coding_cards`]).
    pub coding_rows: Vec<nova_data::sequence_core::sessions::SessionRow>,
    /// The last of a speaker's run of bubbles in a direct thread: its mark sits beside this one only (Grok Bot's DM).
    pub tail: bool,
    /// A report's products a peer of its turn also carried: one Output card each ([`outputs`]).
    pub outputs: Vec<usize>,
    /// A peer's product the report shows as Output: its line drops the chip ([`reported`]).
    pub reported: bool,
    /// A scene holds the message's hover (its add-reaction button out).
    pub react_hover: bool,
    /// The thread takes reactions: pills, the add button and its picker (not a DM with one Pilot, 686).
    pub reacts: bool,
    /// The first run's thread: a line shows no hover actions (no Copy, Call and Share on Nova's greeting).
    pub setup: bool,
    /// A coding thread (BRAND.md 9 and 10): a run is one closed line, its chevron opens the steps, commands in mono.
    pub coding: bool,
    /// One Pilot speaks in the thread ([`one_voice`]): a coding thread reads as a 1:1 chat, its replies with no name line.
    pub solo: bool,
    /// 102u: the pill held with its tooltip open (826).
    pub status_tip: Option<usize>,
    /// The reaction picker is open on this message: the person's recent emoji.
    pub picker: Option<Vec<SharedString>>,
    /// The picker is fading out at this opacity: an overlay opened over it. `None` while it is open.
    pub picker_out: Option<f32>,
    /// The first row of a nested block (its handoff, else its first peer): the one that carries the thread-open
    /// glyph (once per block, not on every nested row).
    pub thread_open: bool,
    /// The same speaker's post right after their last, within a few minutes ([`continues`]): no name and time again.
    pub continued: bool,
    /// A handoff row's product, named by its task ([`handed_product`]).
    pub handed: Option<DocChip>,
    /// The first row of a channel turn's hand-off chain ([`chain`]): the one trace line that stands for it, and
    /// whether the chain is open under it.
    pub trace: Option<(Trace, bool)>,
    /// This work row is its turn's one live track ([`track_of`]): the turn's Thinking row folds into it, its mark and
    /// state with it.
    pub live: Option<(Mark, nova_kit::MarkState)>,
    /// This row's run still goes ([`super::view::ThreadView::run_going`]): its turn's live row stands under it, waiting
    /// on the person or not, or one of its steps runs.
    pub running: bool,
    /// The person opened (`true`) or closed this coding run by hand: it keeps that ([`run_open`]).
    pub held: Option<bool>,
}

impl ItemUi {
    /// Whether a run's steps start open here, under the "Steps of a run" setting. A DM or group chat is never a coding
    /// thread, even with a folder, so its "Worked for" steps start closed under the default (audit ui-r1 #35).
    pub fn steps_open(&self) -> bool {
        crate::pages::settings::appearance::steps_open(self.coding && !self.dm)
    }

    /// Whether this row's run draws its steps open, its stored flag `collapsed` ([`run_open`]).
    pub fn run_open(&self, collapsed: bool) -> bool {
        run_open(collapsed, self.held, self.coding && !self.dm, self.running)
    }
}

/// Whether a run draws its steps open. Contract change (open while it works, as T3 Code draws it,
/// and closed as soon as it is done): a coding thread's run (`code`) stands open
/// while it goes and folds once it ends; a press the person made (`held`) keeps its choice through both; every other
/// run, and a coding run at rest, is its stored flag under the "Steps of a run" setting.
pub fn run_open(collapsed: bool, held: Option<bool>, code: bool, going: bool) -> bool {
    held.unwrap_or_else(|| (code && going) || collapsed == crate::pages::settings::appearance::steps_open(code))
}

/// How many minutes apart two posts by one speaker still read as one run.
pub const RUN_MINUTES: i32 = 5;

/// Whether `next` continues `prev`'s run: the same person's or Pilot's post right after
/// theirs, at most [`RUN_MINUTES`] later by their time labels, so one name and time sit over the run.
pub fn continues(prev: &Item, next: &Item) -> bool {
    match (prev, next) {
        (
            Item::Message {
                who: a,
                time: ta,
                error: None,
                rate_limit: None,
                ..
            },
            Item::Message {
                who: b,
                time: tb,
                joined: false,
                ..
            },
        ) if a == b => {
            ta == tb
                || minutes(ta)
                    .zip(minutes(tb))
                    .is_some_and(|(x, y)| (0..=RUN_MINUTES).contains(&(y - x)))
        }
        _ => false,
    }
}

/// Whether `b` says the same speaker as `a` (a Pilot by its mark, a person by name): a run of one sender's
/// lines in a direct thread.
/// Whether at most one Pilot speaks in `items`: a coding thread with one agent is a 1:1 chat (T3 Code, Reason), so
/// its replies need no name; a second Pilot brought in names them all again.
pub fn one_voice(items: &[Item]) -> bool {
    let mut seen: Option<Mark> = None;
    for i in items {
        let m = match i {
            Item::Message { who: Who::Pilot(m), .. } | Item::PilotLine { mark: m, .. } => *m,
            _ => continue,
        };
        match seen {
            Some(s) if s != m => return false,
            _ => seen = Some(m),
        }
    }
    true
}

pub fn same_speaker(a: &Item, b: &Item) -> bool {
    match (a, b) {
        (Item::PilotLine { mark: x, .. }, Item::PilotLine { mark: y, .. }) => x == y,
        (
            Item::Message {
                who: Who::Person { name: x, .. },
                ..
            },
            Item::Message {
                who: Who::Person { name: y, .. },
                ..
            },
        ) => x == y,
        // A run of the person's own bubbles, or of one Pilot's bubbles in a direct thread (Instagram and X DMs).
        (Item::Bubble { .. }, Item::Bubble { .. }) => true,
        (Item::Message { who: Who::Pilot(x), .. }, Item::Message { who: Who::Pilot(y), .. }) => x == y,
        _ => false,
    }
}

/// A time label's minute of the day: "5:34 PM", "17:34", "12:05 AM".
fn minutes(label: &str) -> Option<i32> {
    let (h, rest) = label.trim().split_once(':')?;
    let (h, m): (i32, i32) = (h.trim().parse().ok()?, rest.get(..2)?.parse().ok()?);
    let h = match (rest.contains("AM"), rest.contains("PM")) {
        (true, _) if h == 12 => 0,
        (_, true) if h < 12 => h + 12,
        _ => h,
    };
    Some(h * 60 + m)
}

/// A direct thread's Pilot bubbles start this far in, past the mark's column.
pub const BUBBLE_INDENT: f32 = 40.0;
/// A group's face column beside its bubbles: the person disc (28) and its 8 gap.
pub const GROUP_FACE_COL: f32 = 28. + 8.;

/// A Pilot's mark beside its bubbles in a direct or group chat (686 measures Pilots side by side at it;
/// it was still small next to a person disc, out to 30).
pub const DM_MARK: f32 = 30.0;
/// A Pilot's mark beside its post in a channel, live or done (20 read small beside 15 px prose;
/// 24 was still small, out to 28).
pub const POST_MARK: f32 = 28.0;

// The x a card or question hangs at under a post: its text column.
const TEXT_X: f32 = 47.;
// The mark column width a joined or nested block clears.
pub(crate) const MARK_COL: f32 = 36.;
// A card reaches this far left over the mark column (its edge lands on the indent line).
const CARD_PULL: f32 = 11.;
/// A bubble's width cap: 80% of the reading column (UI-RULES 6; was a flat 440, which left a wide column empty beside it).
pub const BUBBLE_MAX: f32 = nova_kit::units::CONTENT_COLUMN * 0.8;
/// A Pilot's reply bubble at most this wide (wider, it read raw and unstructured; Grok Bot's reads at about
/// 560): a long answer keeps a line a reader can follow, not the column-wide slab.
pub const PILOT_MEASURE: f32 = 600.0;

/// A direct thread's inks (Good Company BRAND.md 16, Nov 19 2026): both sides are the one grey, told apart by side and
/// by the 6 px corner; words in text-1, and secondary words (the quoted line, Seen) in text-2, which holds 4.5:1 on the
/// grey and the page in both themes (text-3 does not).
pub struct DmInk {
    pub mine: Hsla,
    pub pilot: Hsla,
    pub text: Hsla,
    pub secondary: Hsla,
}

pub fn dm_ink(t: &Theme) -> DmInk {
    DmInk {
        mine: t.fill,
        pilot: t.fill,
        text: t.text1,
        secondary: t.text2,
    }
}

/// How much of its Pilot's colour the person's bubble takes in that Pilot's DM (BRAND.md 3: 10%).
pub const MINE_TINT: f32 = 0.10;

/// The person's bubble in a direct thread (DECISIONS, Pilot chat: "the user's bubble tinted in the Pilot's colour"):
/// in a Pilot's own DM the page with a tenth of that Pilot's ink, which in dark is the hue's dark step (its dark ink
/// over the dark page); elsewhere the one grey.
pub fn mine_fill(host: Option<Mark>, t: &Theme) -> Hsla {
    match host {
        Some(m) => bubble_tint(m.color(t), t),
        None => dm_ink(t).mine,
    }
}

/// The page with [`MINE_TINT`] of a Pilot's `ink`.
pub fn bubble_tint(ink: Hsla, t: &Theme) -> Hsla {
    nova_kit::controls::mix(t.bg, ink, MINE_TINT)
}

/// A Pilot's face at the head of a pane or a fresh DM (BRAND, Details pane: the face is 56; Reason's teammate details
/// and Grok Bot's hero make the face the head): the face itself fills its `face` box, moving while the Pilot works,
/// never the inset mark a row wears. `key` names it for tests (`{key}-drawn-{face}`).
pub fn head_face(key: &'static str, m: Mark, state: nova_kit::MarkState, face: f32, window: &mut Window, cx: &App) -> AnyElement {
    let t = cx.theme().clone();
    div()
        .flex_none()
        .size(u(face))
        .debug_selector(move || format!("{key}-drawn-{}", face.round() as u32))
        .child(nova_kit::icons::live_face(m, state, face, t.bg, window, cx))
        .into_any_element()
}

/// A Pilot's words with their mentions (BRAND.md 10: "NEVER leave a mention as plain @text"): plain words are read
/// again against the names "@" offers, as the person's own sent line is ([`super::data::spans_with`]).
pub(crate) fn with_mentions(body: &[Span], view: &Entity<ThreadView>, cx: &App) -> Vec<Span> {
    let plain = body.iter().all(|s| matches!(s, Span::Text(_)));
    if !plain || !body.iter().any(|s| matches!(s, Span::Text(t) if t.contains('@'))) {
        return body.to_vec();
    }
    let known: Vec<(SharedString, Option<Mark>)> = view
        .read(cx)
        .composer
        .read(cx)
        .config
        .mentions
        .iter()
        .map(|m| (m.name.clone(), match m.face { Face::Mark(k) => Some(k), _ => None }))
        .collect();
    super::data::spans_with(&spans_text(body), &known)
}

/// A bubble's corners are the kit's bubble radius with one smaller corner on the sender's side at the bottom.
pub const BUBBLE_R: f32 = nova_kit::units::radius::BUBBLE;
pub const BUBBLE_TAIL_R: f32 = nova_kit::units::radius::BUBBLE_TAIL;
/// A bubble's padding: the kit's thread tokens.
pub const BUBBLE_PAD_Y: f32 = nova_kit::units::thread::BUBBLE_PAD_Y;
pub const BUBBLE_PAD_X: f32 = nova_kit::units::thread::BUBBLE_PAD_X;
/// BRAND.md 16: 8 between two bubbles of one speaker; 24 between turns, 12 under a working line.
pub const BUBBLE_GAP: f32 = 8.0;
/// BRAND.md "People chat run": 2 between one sender's bubbles in a people chat, so the joined corners read.
pub const RUN_GAP: f32 = 2.0;
pub const TURN_GAP: f32 = nova_kit::units::TURN_GAP;
pub const WORK_TO_ANSWER: f32 = 12.0;

/// A bubble: corners 20, the bottom corner on the sender's side 6 (`mine`: the person's, on the right), at most [`BUBBLE_MAX`] wide.
pub(crate) fn bubble_box(mine: bool) -> Div {
    let (r, tail) = (u(BUBBLE_R), u(BUBBLE_TAIL_R));
    div()
        .max_w(u(BUBBLE_MAX))
        .rounded_tl(r)
        .rounded_tr(r)
        .rounded_br(if mine { tail } else { r })
        .rounded_bl(if mine { r } else { tail })
}

/// Whether `items[ix]` is a peer's, nested under the Pilot reporting this turn (the person talks to
/// one Pilot, which hands work to the others and reports back; their work sits under its message, not beside it).
/// A turn starts after a person's message; its first Pilot to speak reports.
pub fn nested(items: &[Item], ix: usize) -> bool {
    let speaker = |i: &Item| match i {
        Item::Message {
            who: Who::Pilot(m), ..
        }
        | Item::Activity { mark: m, .. }
        | Item::PilotLine { mark: m, .. }
        | Item::Thinking { mark: m, .. } => Some(*m),
        _ => None,
    };
    let start = items[..ix]
        .iter()
        .rposition(|i| {
            matches!(
                i,
                Item::Message {
                    who: Who::Person { .. },
                    ..
                } | Item::Bubble { .. }
            )
        })
        .map_or(0, |p| p + 1);
    let Some(reporter) = items[start..ix].iter().find_map(speaker) else {
        return false;
    };
    match &items[ix] {
        Item::Handoff { .. } => true,
        // Contract change (a Pilot told to do something delegates, and everything it started reads under it in order
        // and in the sub-thread): a sub-thread hangs on the tree under the Pilot that started it; it was a loose card.
        Item::Session { .. } => true,
        i => speaker(i).is_some_and(|m| m != reporter),
    }
}

/// Whether the turn holding `items[ix]` handed work on before it: a handoff row since the person's line.
/// Where a run whose first stored row is `from` starts among `items`: its first row with an id at or after `from`, or
/// the room line just above it ("#site-launch").
pub fn run_start(items: &[Item], from: i64) -> Option<usize> {
    let ix = items.iter().position(|i| match i {
        Item::Message { id: Some(k), .. } | Item::Bubble { id: Some(k), .. } | Item::PilotLine { id: Some(k), .. } => *k >= from,
        _ => false,
    })?;
    Some(match ix.checked_sub(1).map(|p| &items[p]) {
        Some(Item::System(_)) => ix - 1,
        _ => ix,
    })
}

pub fn handed(items: &[Item], ix: usize) -> bool {
    items[..ix]
        .iter()
        .rev()
        .take_while(|i| !matches!(i, Item::Message { who: Who::Person { .. }, .. } | Item::Bubble { .. }))
        .any(|i| matches!(i, Item::Handoff { .. }))
}

/// Whether `items[ix]` opens its nested block (its handoff row, else its first peer): the one row that carries the
/// thread-open glyph (once per block, never on every nested row).
pub fn opens_thread(items: &[Item], ix: usize) -> bool {
    nested(items, ix) && !(ix > 0 && nested(items, ix - 1))
}

/// Whether `item`'s speaker is working now: its line shimmers and its mark moves (anything active).
pub fn working(item: &Item) -> bool {
    match item {
        Item::Message { work: Some(w), .. } => w.steps.iter().any(|s| s.running),
        Item::Activity { steps, .. } => steps.iter().any(|s| s.running),
        Item::Thinking { .. } => true,
        _ => false,
    }
}

/// A Pilot's face: its mark, moving while it works (the live mark draws on the thread's stage). In the chat body it
/// is the bare glyph at its own size (no disc behind a mark in the body; the tile is the header's only).
fn face_of(m: Mark, size: f32, live: bool, window: &mut Window, cx: &App) -> AnyElement {
    let t = cx.theme();
    let state = if live {
        nova_kit::MarkState::Working
    } else {
        nova_kit::MarkState::Idle
    };
    if live {
        live_mark(m, state, size, t.bg, window, cx)
    } else {
        mark(m, size, t).into_any_element()
    }
}

/// The mark's share of its tile.
pub use nova_kit::icons::TILE_SHARE;

/// A tile's fill: a light tint of the Pilot's own ink over the page, so each Pilot reads by colour too.
pub fn tile_tint(m: Mark, t: &Theme) -> Hsla {
    nova_kit::icons::tile_tint(m, t)
}

/// A Pilot's face on the same round tile as a person's initials (council 104r and 105w, Nov 6 2026: bare glyphs beside
/// initials discs read unfinished): the shared kit tile.
pub fn mark_tile(
    m: Mark,
    size: f32,
    state: nova_kit::MarkState,
    tag: impl Into<SharedString>,
    t: &Theme,
) -> AnyElement {
    nova_kit::icons::pilot_tile(m, size, state, tag, t)
}

/// A Pilot's mark resting on `surface` (a card, a popover, the goal tray, a hover fill): its eyes are painted against
/// that fill, not the page behind it (`icons::mark` always reads `t.bg`, so marks lost contrast on cards).
pub fn mark_on(m: Mark, size: f32, surface: Hsla, t: &Theme) -> AnyElement {
    #[cfg(test)]
    DRAWN_ON.with(|d| d.borrow_mut().push((m, surface)));
    let (spec, ink) = nova_kit::icons::look(m, t);
    match spec {
        Some(spec) => div()
            .flex_none()
            .size(u(size))
            .child(nova_kit::marks::paint::bot_face(
                &spec,
                size,
                nova_kit::MarkState::Idle,
                ink,
                surface,
            ))
            .into_any_element(),
        None => mark(m, size, t).into_any_element(),
    }
}

// Every `mark_on` this thread drew since the last take, with its surface (tests read where marks sat).
#[cfg(test)]
thread_local! {
    pub static DRAWN_ON: std::cell::RefCell<Vec<(Mark, Hsla)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The turn `ix` is in: after the person's last message before it, up to their next one.
fn turn(items: &[Item], ix: usize) -> std::ops::Range<usize> {
    let person = |i: &Item| {
        matches!(
            i,
            Item::Message {
                who: Who::Person { .. },
                ..
            } | Item::Bubble { .. }
        )
    };
    let start = items[..ix].iter().rposition(person).map_or(0, |p| p + 1);
    let end = items[ix + 1..]
        .iter()
        .position(person)
        .map_or(items.len(), |p| ix + 1 + p);
    start..end
}

/// The live row right under its own Pilot's streaming words folds away (the words are the live line, the
/// box's stop says it runs); a step after them brings it back, and a row waiting on the person stays.
pub fn trails_reply(items: &[Item], ix: usize) -> bool {
    let Some(Item::Thinking { mark, state, .. }) = items.get(ix) else {
        return false;
    };
    *state != nova_kit::MarkState::Waiting
        && ix.checked_sub(1).and_then(|p| items.get(p)).is_some_and(|p| {
            matches!(p, Item::PilotLine { mark: m, question: None, .. } | Item::Message { who: Who::Pilot(m), .. } if m == mark)
        })
}

/// A live turn is one track, never a doubled working row, as
/// T3 Code draws it. The Thinking row at `ix` folds into the work row its speaker's turn already has (a run's row, or a
/// post's work), which reads "Working for" until the turn ends. A row waiting on the person stays its own.
pub fn track_of(items: &[Item], ix: usize) -> Option<usize> {
    match items.get(ix) {
        Some(Item::Thinking { state, .. }) if *state != nova_kit::MarkState::Waiting => run_of(items, ix),
        _ => None,
    }
}

/// The work row of the turn whose live row is `ix`, waiting on the person or not: that run still goes.
pub fn run_of(items: &[Item], ix: usize) -> Option<usize> {
    let Some(Item::Thinking { mark, .. }) = items.get(ix) else {
        return None;
    };
    (turn(items, ix).start..ix).rev().find(|&i| {
        matches!(&items[i], Item::Activity { mark: m, .. } | Item::Message { who: Who::Pilot(m), work: Some(_), .. } if m == mark)
    })
}

/// The keys of what an item carries (its chip and products, an activity's closing chip).
fn made(item: &Item) -> Vec<&str> {
    match item {
        Item::Message { chip, products, .. } => chip
            .iter()
            .chain(products)
            .map(|c| c.open.as_ref())
            .collect(),
        Item::Activity {
            closing: Some((_, Some(c))),
            ..
        } => vec![c.open.as_ref()],
        _ => vec![],
    }
}

/// The products of the report at `ix` that a peer of its turn carried too: shown once, as the report's Output card
/// (one Output card, not the same checklist twice).
pub fn outputs(items: &[Item], ix: usize) -> Vec<usize> {
    let Item::Message {
        who: Who::Pilot(_),
        products,
        ..
    } = &items[ix]
    else {
        return vec![];
    };
    if nested(items, ix) {
        return vec![];
    }
    let peers: Vec<&str> = turn(items, ix)
        .filter(|&i| i < ix && nested(items, i))
        .flat_map(|i| made(&items[i]))
        .collect();
    products
        .iter()
        .enumerate()
        .filter(|(_, c)| peers.contains(&c.open.as_ref()))
        .map(|(i, _)| i)
        .collect()
}

/// The error at `ix` is behind the newest agent line (462): a turn that went on after it, or one
/// that failed again — the newer node carries the state, so this one draws collapsed and quiet.
/// A person asking something, or the transient Thinking row, does not recover it.
pub fn recovered(items: &[Item], ix: usize) -> bool {
    items[ix + 1..].iter().any(|i| {
        matches!(
            i,
            Item::Message {
                who: Who::Pilot(_),
                ..
            } | Item::PilotLine { .. }
                | Item::Activity { .. }
                | Item::Handoff { .. }
        )
    })
}

/// Whether the peer item at `ix` made what its turn's report shows as Output (its line then drops the chip).
pub fn reported(items: &[Item], ix: usize) -> bool {
    let mine = made(&items[ix]);
    !mine.is_empty() && nested(items, ix) && turn(items, ix).any(|i| i > ix && outputs(items, i).iter().any(|&p| matches!(&items[i], Item::Message { products, .. } if mine.contains(&products[p].open.as_ref()))))
}

/// The expander on a handoff or a peer's row: opens the thread the models talked in, beside the chat (the side-thread
/// opening), where the person can post too. Only where that thread exists to open: the sample's reference thread, and on
/// the person's data the handoff's stored thread (`child`).
/// S1b: a stored side thread (a handoff's talk, a `/btw`) opens in the reply panel beside the conversation, under the
/// row `ix` that started it; with none stored, `link` leads where it did (the sample's reference thread).
fn side_thread(
    ix: usize,
    child: Option<i64>,
    link: Link<'static>,
    host: &gpui::WeakEntity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) {
    match (child, host.upgrade()) {
        (Some(c), Some(v)) => v.update(cx, |v, cx| v.open_thread_panel(ix, Some(c), window, cx)),
        _ => open_link(link, host, window, cx),
    }
}

fn expander(
    id: String,
    ix: usize,
    child: Option<i64>,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if child.is_none() && !matches!(nova_data::source(cx), nova_data::Source::Sample) {
        return None;
    }
    let t = cx.theme().clone();
    let eid = gpui::ElementId::Name(id.clone().into());
    let hs = hover_state(eid.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let host = view.downgrade();
    Some(
        div()
            .id(eid)
            .debug_selector(move || id)
            .ml(u(6.))
            .size(u(22.))
            .flex_none()
            .rounded(u(5.))
            .flex()
            .items_center()
            .justify_center()
            .bg(mix(gpui::transparent_black(), t.hover, h))
            .cursor_pointer()
            .on_hover(fade_listener(hs))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                side_thread(ix, child, Link::Replies(child), &host, window, cx)
            })
            .child(icon("thread-open", 12., mix(t.text3, t.text1, h)))
            .into_any_element(),
    )
}

pub fn questions(items: &[Item], ix: usize) -> Option<std::ops::Range<usize>> {
    let q = |i: &Item| {
        matches!(
            i,
            Item::PilotLine {
                question: Some(_),
                ..
            }
        )
    };
    if !items.get(ix).is_some_and(q) {
        return None;
    }
    let start = items[..ix].iter().rposition(|i| !q(i)).map_or(0, |p| p + 1);
    let end = items[ix + 1..]
        .iter()
        .position(|i| !q(i))
        .map_or(items.len(), |p| ix + 1 + p);
    (end - start > 1).then_some(start..end)
}

pub fn echoes_answer(items: &[Item], ix: usize) -> bool {
    let said: String = match items.get(ix) {
        Some(Item::Bubble {
            text,
            attachment: None,
            reactions,
            quote: None,
            ..
        }) if reactions.is_empty() => text.to_string(),
        Some(Item::Message {
            who: Who::Person { .. },
            body,
            chip: None,
            reactions,
            quote: None,
            ..
        }) if reactions.is_empty() => body
            .iter()
            .map(|s| {
                if let Span::Text(t) = s {
                    t.as_ref()
                } else {
                    "@"
                }
            })
            .collect(),
        _ => return false,
    };
    matches!(ix.checked_sub(1).and_then(|p| items.get(p)), Some(Item::PilotLine { question: Some(q), .. }) if q.picked.and_then(|p| q.options.get(p)).is_some_and(|o| o.0.as_ref() == said.trim()))
}

/// Space above `next` when it follows `prev` (measured on 102, 104, 105, 106).
/// The gap between two message groups: BRAND.md 6's 16 between turns, so a channel's posts sit as far apart as a
/// coding thread's turns (one spacing; a channel kept the older 24).
pub const MESSAGE_GAP: f32 = TURN_GAP;

pub fn gap(prev: &Item, next: &Item) -> f32 {
    use Item::*;
    match (prev, next) {
        (_, Activity { .. }) if matches!(prev, Handoff { .. }) => 16.0,
        (_, Activity { .. }) => 27.5,
        (Activity { .. }, Handoff { .. }) => 11.5,
        (_, Handoff { .. }) => 14.0,
        (_, Session { .. }) => SESSION_LINE_GAP,
        (Session { .. }, _) => SESSION_LINE_GAP,
        // A question card under the post that asks it belongs to that post.
        (
            Message { .. },
            PilotLine {
                question: Some(_),
                text,
                ..
            },
        ) if text.is_empty() => 0.0,
        (
            PilotLine {
                question: Some(_), ..
            },
            PilotLine {
                question: Some(_),
                text,
                ..
            },
        ) if text.is_empty() => 0.0,
        (_, Seen { .. }) => 6.0,
        (Day(_) | Switch(_), _) => 14.0,
        (_, Day(_) | Switch(_)) => 30.0,
        (_, ModelPick(_)) => 16.0,
        // BRAND.md 6 and 16: one bubble per thought, 8 apart within a speaker's run; 12 from the working line to the
        // answer under it; 24 between turns.
        (Bubble { .. }, Bubble { .. }) => BUBBLE_GAP,
        (PilotLine { .. }, PilotLine { .. }) => BUBBLE_GAP,
        (Thinking { .. } | Activity { .. }, PilotLine { .. }) => WORK_TO_ANSWER,
        (Bubble { .. }, PilotLine { .. }) => TURN_GAP,
        (_, Thinking { .. }) => TURN_GAP,
        (_, Bubble { .. }) => TURN_GAP,
        (_, Aside { .. }) => 16.0,
        (_, Verified { .. }) => 10.0,
        (_, Receipt(_)) => 4.0,
        // Contract change (T58): 16 from a group's last line to the next author row.
        (Message { .. }, Message { .. }) => MESSAGE_GAP,
        _ => 24.0,
    }
}

/// What hangs under a post (a side thread's card, a peer's line) hangs off the hand-off arrow in a column this wide
/// (hierarchy lines carry arrows; a rule alone did not say who answers to whom).
pub const HANG_W: f32 = sp_10;

/// The hand-off line (a line reads better than arrows, and more fluid): one
/// stroke that comes down from what it answers and turns, on a round corner, into the first line of what hangs off
/// it, in place of the corner-arrow glyph. It starts `ELBOW_X` into the column, rises `ELBOW_REACH` above its row
/// (into the gap under the post) and stops `ELBOW_GAP` short of the content.
pub const ELBOW_X: f32 = 5.0;
pub const ELBOW_REACH: f32 = 10.0;
pub const ELBOW_GAP: f32 = 4.0;
pub const ELBOW_R: f32 = 8.0;
pub const ELBOW_STROKE: f32 = 1.5;

/// The hand-off column, `w` wide and `line` tall (the first line of what hangs off it), with the elbow line in it.
/// `sel` names the column; `{sel}-line` the stroke.
pub(crate) fn elbow(sel: String, w: f32, line: f32, t: &Theme) -> Div {
    let stroke = format!("{sel}-line");
    // The stroke runs from its reach above the row down to the middle of the first line, where it turns.
    let (across, down) = (w - ELBOW_X - ELBOW_GAP, ELBOW_REACH + line / 2.0);
    div()
        .flex_none()
        .relative()
        .w(u(w))
        .h(u(line))
        .debug_selector(move || sel)
        .child(
            div()
                .debug_selector(move || stroke)
                .absolute()
                .left(u(ELBOW_X))
                .top(u(-ELBOW_REACH))
                .w(u(across))
                .h(u(down))
                .border_l(u(ELBOW_STROKE))
                .border_b(u(ELBOW_STROKE))
                .rounded_bl(u(ELBOW_R))
                .border_color(elbow_ink(t)),
        )
}

/// The elbow's ink: the third text, a little quieter, so the line sits under the words it joins.
pub fn elbow_ink(t: &Theme) -> Hsla {
    t.text3.opacity(0.6)
}

/// `content` beside the hand-off line, the line turning into a first line `line` tall. `arrow` false keeps the column
/// and leaves it empty (a hand-off row carries its own arrow).
fn hang(sel: String, line: f32, arrow: bool, content: impl IntoElement, t: &Theme) -> Div {
    let column = if arrow {
        elbow(sel, HANG_W, line, t)
    } else {
        div().flex_none().w(u(HANG_W)).h(u(line))
    };
    div()
        .flex()
        .items_start()
        .child(column)
        .child(div().flex_1().min_w(px(0.)).child(content))
}

/// The message column's width: a coding thread's is wider, every other thread's is the reading column.
pub fn column_w(ui: &ItemUi) -> f32 {
    nova_kit::units::chat_column(ui.coding)
}

fn column(ui: &ItemUi, arrow: Option<f32>, content: impl IntoElement, t: &Theme) -> AnyElement {
    // A peer's item sits under the reporting Pilot's text, on the hand-off arrow.
    let (content, gap): (AnyElement, f32) = if ui.nested {
        let ix = ui.ix;
        (
            div()
                .debug_selector(move || format!("nested-{ix}"))
                // In a DM the line drops from under the bubble's words, as from under a post's words in a channel.
                .ml(u(if ui.dm { BUBBLE_PAD_X } else { TEXT_X }))
                .pt(u(ui.gap))
                .child(hang(
                    format!("nested-arrow-{ix}"),
                    arrow.unwrap_or(sp_10),
                    arrow.is_some(),
                    content,
                    t,
                ))
                .into_any_element(),
            0.,
        )
    } else {
        (content.into_any_element(), ui.gap)
    };
    div()
        .w_full()
        .flex()
        .justify_center()
        .px(u(sp_8))
        .child(
            div()
                .w_full()
                .max_w(u(column_w(ui)))
                .pt(u(gap))
                .child(content),
        )
        .into_any_element()
}

pub fn render(
    item: &Item,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if shelf_only(item) {
        return div().into_any_element();
    }
    let t0 = cx.theme().clone();
    let el = match item {
        // A direct thread with a person: their messages are bubbles on the left, under their face.
        // Never the person's own: a stored message of theirs drew here on the left, the side flip in the walk (Nov 17).
        // A group chat is the same bubbles (BRAND.md 10, Instagram and X groups): the sender's name over their run's first.
        Item::Message {
            who: who @ Who::Person { name, initials, fill },
            body,
            ..
        } if ui.dm && !is_me(who) => {
            peer_bubble(name, initials, *fill, body, ui, view, window, cx)
        }
        // In a DM the person's own words sit on the right and never flip sides between a bubble and
        // a stored message. Good Company BRAND.md 10 (Nov 19 2026): a channel is rows, not bubbles, the person's own
        // post too. Only a post that carries more than words (a chip, work, replies) keeps the message layout.
        Item::Message {
            who,
            body,
            chip: None,
            brain: None,
            replies: None,
            error: None,
            rate_limit: None,
            work: None,
            products,
            reactions,
            quote,
            ..
        } if (ui.dm || ui.coding || ui.turns) && products.is_empty() && (is_me(who) || guest(who, ui).is_some()) && !body.is_empty() => {
            let text: SharedString = spans_text(body).into();
            let bubble = bubble_of(
                &text,
                Some(body),
                None,
                false,
                quote.as_ref(),
                reactions,
                ui,
                view,
                window,
                cx,
            );
            match guest(who, ui) {
                Some(name) => super::guest::named(name, bubble, cx),
                None => bubble,
            }
        }
        // BRAND.md 10: a Pilot's reply in its own thread is its working line, then a grey bubble on the left.
        Item::Message {
            who: Who::Pilot(m),
            body,
            chip: None,
            brain: None,
            replies: None,
            error: None,
            rate_limit: None,
            work,
            products,
            reactions,
            ..
        } if ui.dm && !body.is_empty() => {
            let said = spans_text(body);
            let bubble = fits(joined(bubble_box(false), false, ui.head), &said, window);
            // BRAND.md 10: a mention in the Pilot's own words draws as its chip, as in the person's (never plain @text).
            let spans = with_mentions(body, view, cx);
            // Words with any Markdown (a list, a heading, code, a link, emphasis) draw as the chat's Markdown inside the
            // bubble, never their marks.
            let doc = super::markdown::doc(&said);
            let ix = ui.ix;
            let words: AnyElement = match super::refs::inline_mention(&spans) {
                true => super::refs::flow(ui.ix, &spans, view, window, cx),
                false if doc.0.iter().any(|b| !matches!(b, markdown::Block::Paragraph(_))) || doc.text().trim() != said.trim() => div()
                    .debug_selector(move || format!("bubble-md-{ix}"))
                    .child(doc_view_made(&format!("bubble-{ix}"), ix, &doc, body_look(&t0), &[], view, window, cx))
                    .into_any_element(),
                false => body_text(SharedString::from(said), &t0).into_any_element(),
            };
            let bubble = bubble
                .bg(dm_ink(&t0).pilot)
                .px(u(BUBBLE_PAD_X))
                .py(u(BUBBLE_PAD_Y))
                .child(wraps(words));
            // In a group several Pilots talk: each wears its name over its run's first bubble and its mark beside the
            // last; in its own thread the top bar already says who this is.
            let (bubble, face) = match ui.group {
                true if ui.watch => (run_head(*m, bubble.into_any_element(), ui, &t0), None),
                true => (
                    named(m.name().into(), Some(*m), bubble.into_any_element(), ui, &t0),
                    // The person disc's column (28 and its 8 gap), so every sender's bubble starts on one edge.
                    Some(div().w(u(GROUP_FACE_COL)).flex_none().when(ui.tail, |d| d.child(mark_on(*m, DM_MARK, t0.bg, &t0))).into_any_element()),
                ),
                false => (bubble.into_any_element(), None),
            };
            let said = reactable_bubble(
                bubble,
                face,
                false,
                reactions,
                ui,
                view,
                window,
                cx,
            );
            // A message's dropped files always sit under it: its
            // files right under the bubble, from its edge, in its block.
            let said = match bubble_files(products, ui, view, window, cx) {
                Some(row) => div().flex().flex_col().child(said).child(row).into_any_element(),
                None => said,
            };
            match work {
                Some(w) => div()
                    .flex()
                    .flex_col()
                    .child(work_row(
                        ui.ix,
                        &w.duration,
                        &w.steps,
                        !ui.run_open(w.collapsed),
                        ui.coding,
                        ui.live.is_some(),
                        &Track::of(view),
                        window,
                        cx,
                    ))
                    .child(div().mt(u(WORK_TO_ANSWER)).child(said))
                    .into_any_element(),
                None => said,
            }
        }
        Item::Message {
            who,
            time,
            body,
            chip,
            brain,
            replies,
            error,
            rate_limit,
            work,
            products,
            joined,
            reactions,
            quote,
            ..
        } => {
            let more = Extra {
                brain: brain.as_ref(),
                replies: replies.as_ref(),
                error: error.as_ref(),
                limit: rate_limit.as_ref(),
                work: work.as_ref(),
                products,
                joined: *joined,
                reactions,
                quote: quote.as_ref(),
            };
            message(who, time, body, chip.as_ref(), more, ui, view, window, cx)
        }
        Item::Activity {
            mark: m,
            duration,
            steps,
            collapsed,
            ..
        } if ui.dm && !ui.group => dm_work(
            ui.ix,
            duration,
            steps,
            !ui.run_open(*collapsed),
            ui,
            view,
            window,
            cx,
        ),
        Item::Activity {
            mark: m,
            verb,
            duration,
            steps,
            closing,
            collapsed,
            ..
        } => activity(
            *m,
            verb,
            duration,
            steps,
            closing.as_ref(),
            *collapsed,
            ui,
            view,
            window,
            cx,
        ),
        Item::Handoff {
            from,
            to,
            task,
            thread,
            made,
        } => handoff(*from, *to, task, *thread, made.as_ref(), ui, view, window, cx),
        Item::Relay { out, pilots, .. } => relay(*out, pilots, ui, view, window, cx),
        Item::Session {
            who,
            title,
            status,
            files,
            thread,
            on,
            place,
            used,
            ..
        } => session_line(
            *who,
            title,
            *status,
            *files,
            *thread,
            on.clone().map(|n| (n, place.unwrap_or("laptop"))),
            used.clone(),
            ui,
            view,
            window,
            cx,
        ),
        Item::Bubble {
            text,
            attachment,
            screenshot,
            reactions,
            quote,
            spans,
            ..
        } => bubble(
            text,
            spans,
            attachment.as_ref(),
            *screenshot,
            quote.as_ref(),
            reactions,
            ui,
            view,
            window,
            cx,
        ),
        Item::PilotLine {
            mark: m,
            text,
            citations,
            question,
            reactions,
            ..
        } => pilot_line(
            *m,
            text,
            citations,
            question.as_ref(),
            reactions,
            ui,
            view,
            window,
            cx,
        ),
        Item::Thinking {
            mark: m,
            state,
            label: l,
            subs,
        } => thinking(*m, *state, l, subs, ui.ix, ui, view, window, cx),
        Item::Aside {
            mark: m,
            question,
            answer,
            thread,
        } => aside(
            *m,
            question,
            answer.as_ref(),
            *thread,
            ui.ix,
            view,
            window,
            cx,
        ),
        Item::Verified { ok, text } => verified(*ok, text, cx),
        Item::Receipt(text) => receipt(text, ui.dm && !ui.group, cx),
        Item::Day(text) => div()
            .h(u(sp_10))
            .flex()
            .justify_center()
            .items_center()
            // The first run's talk keeps to its three roles: its stamp is the secondary line.
            .child(label(text.clone(), if ui.setup { Role::SECONDARY } else { Role::META }, t0.text3))
            .into_any_element(),
        Item::Seen { mine } => seen(*mine, ui, cx),
        Item::ModelPick(c) => model_card(c, ui.ix, view, window, cx),
        Item::System(text) => div()
            .h(u(sp_10))
            .flex()
            .justify_center()
            .items_center()
            .child(label(text.clone(), Role::META, t0.text3))
            .into_any_element(),
        Item::Switch(s) => {
            let again = super::switch::last_turn(&view.read(cx).model.items, ui.ix);
            super::switch::row(ui.ix, s, again, view, window, cx)
        }
        Item::Status(rows) => status_card(rows, ui.dm, cx),
        Item::Denied { what, why, link } => denied_card(what, why, link, ui.dm, cx),
        Item::Connect { connector, name } => connect_card(connector, name, ui.dm, cx),
        // A step card an older first run left in the setup guide's chat: the steps are no chat any more, so it draws nothing.
        Item::Card { kind, .. } if kind.as_ref() == FIRST_RUN_CARD => div().into_any_element(),
        Item::Card { kind, data } => shown_card(ui.ix, kind, data, ui.dm, &view.downgrade(), window, cx),
        Item::Ticket {
            title,
            body,
            status,
            ..
        } => ticket_card(title, body, status, cx),
    };
    let el = match &ui.trace {
        // Folded: the one line, then what each Pilot reported. The steps are a press away.
        Some((tr, false)) => {
            let posts = trace_said(ui.ix, tr, view, window, cx);
            let inset = if posts.is_some() { POST_COL } else { 0. };
            div()
                .flex()
                .flex_col()
                .children(posts)
                .child(
                    div()
                        .pl(u(inset))
                        .when(inset > 0., |d| d.mt(u(sp_3)))
                        .child(trace_line(ui.ix, tr, false, true, view, window, cx)),
                )
                .into_any_element()
        }
        Some((tr, true)) => div()
            .flex()
            .flex_col()
            .child(trace_line(ui.ix, tr, true, false, view, window, cx))
            .child(div().mt(u(sp_3)).child(el))
            .into_any_element(),
        None => el,
    };
    let t = cx.theme().clone();
    // The arrow sits on the item's first line: a folded peer's line, a hand-off row (which has its own arrow), else a name line.
    let arrow = match item {
        Item::Handoff { .. } => None,
        Item::Activity {
            collapsed: true, ..
        } => Some(PEER_LINE_H),
        Item::Session { .. } => Some(SESSION_LINE_H),
        _ => Some(sp_10),
    };
    column(ui, arrow, el, &t)
}

/// A file a chip names that is gone (T86, owner image-6: the toast read only "C:/Users/.../Temp/claud..."): one
/// plain line naming the file, the full path only in the hover detail.
pub fn missing_file(path: &std::path::Path) -> nova_kit::overlays::Toast {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "That file".into());
    nova_kit::overlays::Toast::error(format!("Could not open {name}: it is not there any more."))
        .detail(path.display().to_string())
}

/// A warning glyph and one line (a thread that could not be read), or a check and its line. META in text-2, aligned with
/// the reply text.
fn verified(ok: bool, text: &SharedString, cx: &App) -> AnyElement {
    let t = cx.theme();
    div()
        .ml(u(sp_16))
        .min_h(u(sp_10))
        .flex()
        .items_center()
        .child(div().flex_none().child(icon(
            if ok { "check" } else { "alert-triangle" },
            12.,
            if ok { t.ok } else { t.warn },
        )))
        .child(
            div()
                .ml(u(6.))
                .flex_1()
                .min_w(px(0.))
                .text_size(u(Role::META.size))
                .line_height(u(18.))
                .text_color(t.text2)
                .child(text.clone()),
        )
        .into_any_element()
}

/// The run receipt under a finished turn: one muted line, no box. In a channel it starts at the post's text column;
/// in a Pilot DM, where the reply is a bubble with no face beside it, at the bubble's words (it once hung a
/// face column in, under nothing).
pub const DM_RECEIPT_X: f32 = BUBBLE_PAD_X;
fn receipt(text: &SharedString, direct: bool, cx: &App) -> AnyElement {
    let t = cx.theme();
    div()
        .ml(u(if direct { DM_RECEIPT_X } else { sp_16 }))
        .min_h(u(sp_10))
        .flex()
        .items_center()
        .debug_selector(|| "run-receipt".into())
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_size(u(Role::META.size))
                .line_height(u(18.))
                .text_color(t.text3)
                .child(text.clone()),
        )
        .into_any_element()
}

/// The prose look of a message body: the kit's message role (14/20, Reason R1) in text-1.
fn body_look(t: &Theme) -> Look {
    Look {
        // The person's text size reaches the prose as it reaches every label (BRAND 5: Small, Default, Large draw every
        // role); it did not, so on Small the sidebar shrank and the chat did not.
        size: nova_kit::typeface::scaled(Role::MESSAGE.size),
        line: nova_kit::typeface::line_px(Role::MESSAGE),
        color: t.text1,
    }
}

/// A message body as Markdown, with mentions as `rich` colours them: "@Shipper" in the pilot's colour, people and
/// the Lead in text-1.
pub fn message_doc(spans: &[Span], t: &Theme) -> Rc<Doc> {
    let mut text = String::new();
    let mut colored = Vec::new();
    for s in spans {
        match s {
            Span::Text(x) => text.push_str(x),
            Span::Mention { name, pilot } => {
                text.push('@');
                text.push_str(name);
                if let Some(m) = pilot.filter(|m| *m != Mark::Lead) {
                    colored.push((format!("@{name}"), m.color(t)));
                }
            }
        }
    }
    let doc = super::markdown::doc(&text);
    if colored.is_empty() {
        return doc;
    }
    let mut d = (*doc).clone();
    for (needle, color) in colored {
        d.highlight(&needle, color);
    }
    Rc::new(d)
}

/// Body text with mentions: "@Shipper" in the pilot's colour, people and the Lead in text-1.
pub fn rich(spans: &[Span], color: Hsla, t: &Theme) -> StyledText {
    let mut text = String::new();
    let mut runs = Vec::new();
    for s in spans {
        match s {
            Span::Text(x) => text.push_str(x),
            Span::Mention { name, pilot } => {
                let start = text.len();
                text.push('@');
                text.push_str(name);
                if let Some(m) = pilot.filter(|m| *m != Mark::Lead) {
                    runs.push((
                        start..text.len(),
                        HighlightStyle {
                            color: Some(m.color(t)),
                            ..Default::default()
                        },
                    ));
                }
            }
        }
    }
    let _ = color;
    StyledText::new(text).with_highlights(runs)
}

pub(crate) fn body_text(content: impl IntoElement, t: &Theme) -> Div {
    nova_kit::typeface::seen(Role::MESSAGE);
    div()
        .text_size(u(nova_kit::typeface::scaled(Role::MESSAGE.size)))
        .line_height(u(nova_kit::typeface::line_px(Role::MESSAGE)))
        .text_color(t.text1)
        .child(content)
}

/// The running spinner: one turn a second, still under reduced motion (the kit's).
pub fn spinner(size: f32, color: Hsla, window: &mut Window, cx: &App) -> AnyElement {
    nova_kit::controls::spinner(size, color, window, cx)
}

/// What a link in a thread opens: on the person's data the store thread's own surfaces and threads, the reference
/// thread only on samples (`--scene`), nothing on an empty run or a thread not stored yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Link<'a> {
    /// A doc or file chip: "canvas" (the channel's) or a pane key ("file/docs/launch-plan.md", "changes").
    Chip(&'a str),
    /// A replies row or its preview: the reply thread.
    Replies(Option<i64>),
    /// A `/btw` answer: its side thread.
    Aside(Option<i64>),
}

/// Where `link` in `model` leads (pure, tested). `sample`: the screens run on the scene fixtures.
pub fn link_route(link: Link, model: &ThreadModel, sample: bool) -> Option<nova_shell::Route> {
    use crate::pages::surfaces::{real_route, thread_route, Open};
    use crate::real::thread_key;
    use nova_shell::Route;
    if let Some(r) = model.real.as_ref() {
        let id = r.thread_id?;
        return match link {
            Link::Chip(key) => Some(real_route(id, &Open::parse(key).unwrap_or(Open::Changes))),
            Link::Replies(child) | Link::Aside(child) => Some(Route::Thread(
                thread_key(id).into(),
                thread_key(child?).into(),
            )),
        };
    }
    if !sample {
        return None;
    }
    match link {
        Link::Chip("canvas") => Some(Route::Surface(
            Box::new(Route::Channel(model.name.clone())),
            "canvas".into(),
        )),
        // A file opens beside the channel it was posted in, the chat kept on the left (files open
        // side by side within the thread), as on the person's data.
        Link::Chip(key) if key.starts_with("file/") && !model.kind.direct() => Some(
            Route::Surface(Box::new(Route::Channel(model.name.clone())), key.into()),
        ),
        Link::Chip(key) => Some(thread_route(&Open::parse(key).unwrap_or(Open::Changes))),
        Link::Replies(_) => Some(thread_route(&Open::Changes)),
        Link::Aside(_) => None,
    }
}

/// Opens `link` of the thread in `view` (read on click, not while it draws: it may be mid-update then).
pub fn open_link(
    link: Link,
    view: &gpui::WeakEntity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(view) = view.upgrade() else { return };
    let meant = match link {
        Link::Chip(key) => run_file(key, &view, cx),
        _ => None,
    };
    let link = match (&meant, link) {
        (Some(k), Link::Chip(_)) => Link::Chip(k),
        _ => link,
    };
    if let Link::Chip(key) = link {
        // Every conversation keeps itself: a Page opens in its own side pane (pages-share-plan slice 3:
        // a DM, a channel and a chat alike). A coding thread opens its folder's pages in its Preview.
        if !view.read(cx).coding && super::page_panel::open(&view, key, cx) {
            return;
        }
        let model = view.read(cx).model.clone();
        if open_product(key, &model, &view, window, cx) {
            return;
        }
    }
    let sample = matches!(nova_data::source(cx), nova_data::Source::Sample);
    if let Some(route) = link_route(link, &view.read(cx).model, sample) {
        crate::pages::surfaces::go(route, window, cx);
    }
}

/// The folder thread `id` works in: its worktree's, else its project's.
fn thread_folder(api: &nova_data::Api, id: i64) -> Option<std::path::PathBuf> {
    let thread = api.store.lock().ok().and_then(|s| s.thread(id).ok().flatten())?;
    thread.worktree.map(|w| w.path).filter(|p| !p.is_empty()).or(thread.project).filter(|p| !p.is_empty()).map(std::path::PathBuf::from)
}

/// Chip `key` (`file/<name>`) at the file the thread's runs meant, when its folder does not hold that name: a file of
/// that name a run read or wrote, or that name beside one, else one a thread of its project or a side thread it started
/// wrote (the newest write). `None` keeps the key as it is.
fn run_file(key: &str, view: &Entity<ThreadView>, cx: &App) -> Option<String> {
    let rel = key.strip_prefix("file/")?;
    let id = view.read(cx).model.real.as_ref().and_then(|r| r.thread_id)?;
    let api = nova_data::api(cx)?;
    let folder = thread_folder(&api, id);
    let (touched, shared) = {
        let s = api.store.lock().ok()?;
        let mut t = super::products::touched_paths(&s.messages(id, 0, 5000).ok()?);
        t.extend(s.artifacts(id).ok().unwrap_or_default().into_iter().map(|a| a.path).filter(|p| !p.is_empty()));
        // The work around it: the threads of its project and the side threads it started, never a thread elsewhere.
        let project = s.thread(id).ok().flatten().and_then(|t| t.project).filter(|p| !p.is_empty());
        let mut shared: Vec<(i64, String)> = s
            .threads()
            .ok()
            .unwrap_or_default()
            .into_iter()
            .filter(|t| t.id != id && (t.parent_id == Some(id) || (project.is_some() && t.project == project)))
            .filter_map(|t| s.messages(t.id, 0, 5000).ok())
            .flat_map(|rows| super::products::written_paths(&rows))
            .collect();
        nova_data::sequence_core::sort::by_key(&mut shared, |(at, _)| *at);
        (t, shared.into_iter().map(|(_, p)| p).collect::<Vec<_>>())
    };
    let found = super::products::resolve(rel, folder.as_deref(), &touched, &shared)?;
    Some(format!("file/{}", nova_data::seq_clis::strip_verbatim(&found).to_string_lossy().replace('\\', "/")))
}

/// A page on disk in thread `thread`'s Preview: stored as its newest page, then shown; the system browser off the
/// person's data.
fn show_page(path: &str, thread: Option<i64>, window: &mut Window, cx: &mut App) {
    use crate::pages::surfaces::{go, real_route, Open, PreviewOf};
    let p = std::path::PathBuf::from(path);
    let Some(real) = super::page_panel::canonical_page(&p) else {
        nova_kit::overlays::toast(missing_file(&p), cx);
        return;
    };
    let html = match nova_data::sequence_core::fsx::read_capped(&real, nova_data::sequence_core::artifacts::MAX_BYTES) {
        nova_data::sequence_core::fsx::Capped::Bytes(bytes) => String::from_utf8(bytes).ok().filter(|h| !h.trim().is_empty()),
        _ => None,
    };
    let (Some(html), nova_data::Source::Real(api), Some(id)) = (html, nova_data::source(cx), thread) else {
        nova_kit::overlays::toast(missing_file(&p), cx);
        return;
    };
    // The pane previews a thread's html artifacts: the page on disk is stored as the newest one (keyed by its path, as
    // the run's own write of it), then shown. A page never falls back to the outside browser.
    let shown = real.to_string_lossy().into_owned();
    let name = real
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stored = api.store.lock().ok().is_some_and(|s| {
        s.add_artifact(id, &shown, &name, &shown, "html", "html", &html)
            .is_ok()
    });
    if stored {
        go(
            real_route(id, &Open::Preview(PreviewOf::Desktop)),
            window,
            cx,
        );
    } else {
        nova_kit::overlays::toast(
            nova_kit::overlays::Toast::error("That page could not be kept in this thread."),
            cx,
        );
    }
}

/// A chip on the person's data opens where its product shows (`products::target`): the thread's pane, the system app
/// for what the pane cannot show, a published artifact in the preview (html) or written out for the system app.
/// False off the person's data or before the thread is stored (the routes above apply).
fn open_product(key: &str, model: &ThreadModel, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> bool {
    use super::products::{artifact_ext, target, write_out, Target};
    use crate::pages::surfaces::{go, real_route, Open, PreviewOf};
    let nova_data::Source::Real(api) = nova_data::source(cx) else {
        return false;
    };
    let Some(id) = model.real.as_ref().and_then(|r| r.thread_id) else {
        return false;
    };
    let folder = thread_folder(&api, id);
    // A file opens in the thread's own pane whenever the pane can show it; only what it cannot show (a spreadsheet, a Word file) goes to the system app.
    let open_file = |path: std::path::PathBuf, window: &mut Window, cx: &mut App| {
        if !path.exists() {
            nova_kit::overlays::toast(missing_file(&path), cx);
        } else if super::products::shows_in_pane(&path) {
            let whole = nova_data::seq_clis::strip_verbatim(&path).to_string_lossy().replace('\\', "/");
            go(real_route(id, &Open::File(whole.into())), window, cx);
        } else {
            cx.open_with_system(&path);
        }
    };
    match target(key, folder.as_deref()) {
        Target::Pane(k) => go(
            real_route(id, &Open::parse(&k).unwrap_or(Open::Changes)),
            window,
            cx,
        ),
        // A page outside the folder opens beside the chat too, never in the outside browser (P7).
        Target::System(_) if super::page_panel::open(view, key, cx) => {}
        Target::System(path) => open_file(path, window, cx),
        Target::Page(path) => show_page(&path.to_string_lossy(), Some(id), window, cx),
        Target::Artifact(k) => {
            let a = api
                .store
                .lock()
                .ok()
                .and_then(|s| s.artifacts(id).ok())
                .and_then(|v| v.into_iter().rev().find(|a| a.key == k));
            match a {
                Some(a) if a.kind == "html" || a.kind == "page" => go(
                    real_route(id, &Open::Preview(PreviewOf::Desktop)),
                    window,
                    cx,
                ),
                Some(a) => {
                    match write_out(id, &a.key, artifact_ext(&a.kind, &a.language), &a.content) {
                        Ok(path) => open_file(path, window, cx),
                        Err(e) => crate::pages::home::backend::fail(e.to_string(), cx),
                    }
                }
                None => nova_kit::overlays::toast(
                    nova_kit::overlays::Toast::error(
                        "That artifact is not in this thread any more.",
                    ),
                    cx,
                ),
            }
        }
    }
    true
}

fn doc_chip(
    id: String,
    chip: &DocChip,
    view: &Entity<ThreadView>,
    // Where a scene's staged card anchors (the probe beside the chip); a hover no longer opens one.
    _anchor: Option<(u8, usize)>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    doc_chip_in(id, chip, view, false, window, cx)
}

/// [`doc_chip`] as one of a message's files: `grid` when it is one of several images (a square tile).
fn doc_chip_in(id: String, chip: &DocChip, view: &Entity<ThreadView>, grid: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    // The view is read on click, not while it draws (it may be mid-update then).
    let (open, host) = (chip.open.clone(), view.downgrade());
    let ring_id = gpui::ElementId::Name(id.clone().into());
    // Every chat draws a file as the kit's one attachment card, its kind on the line under the
    // name; an image on disk is its thumbnail.
    let a = nova_kit::controls::Attachment { glyph: chip.glyph, name: chip_words(chip).concat().into(), meta: chip.kind.clone(), thumb: chip_thumb(chip), grid };
    nova_kit::controls::attachment(id, &a, dm_ink(&t).pilot, window, cx)
        // Hover shows the doc's preview, a click puts the doc side by side.
        .on_click(move |_, window, cx| {
            if let Some(v) = host.upgrade() {
                v.update(cx, |v, cx| {
                    v.peek_at = None;
                    v.hover_at = None;
                    v.hover_pop = false;
                    cx.notify();
                });
            }
            open_link(Link::Chip(&open), &host, window, cx)
        })
        .map(|d| {
            KeyRing::new(&ring_id, None, window, cx).on(
                d,
                DOC_CHIP_R,
                nova_kit::units::hair(0.5),
                &t,
            )
        })
        // Send to (panes-plan slice 5): a right-click sends the file or doc to a Pilot's DM or a group chat.
        .on_context_menu({
            let (open, host) = (chip.open.clone(), view.downgrade());
            move |at, window, cx| {
                let Some(thread) = host.upgrade().and_then(|v| v.read(cx).model.real.as_ref().and_then(|r| r.thread_id)) else { return };
                if let Some(what) = super::send_to::chip_payload(thread, &open, cx) {
                    super::send_to::open_at(what, at, window, cx);
                }
            }
        })
        .into_any_element()
}

/// An image chip's picture when its file is on disk at an absolute path: the card draws it as a thumbnail. A path
/// relative to the thread's folder keeps the file card (the folder is the view's, not read while it draws).
fn chip_thumb(chip: &DocChip) -> Option<std::sync::Arc<gpui::RenderImage>> {
    let p = std::path::Path::new(chip.open.strip_prefix("file/")?);
    (chip.kind.as_ref() == "Image" && p.is_absolute()).then(|| super::shots::file_thumb(p)).flatten()
}

/// The chip says each thing once: a doc's name line is its name alone, cut to [`DOC_NAME_MAX`]; its kind sits on the
/// card's quiet line under it, never beside the name.
pub fn chip_words(chip: &DocChip) -> Vec<SharedString> {
    vec![chip.name.clone()]
}

/// The widest a doc chip's name draws before it ends in dots.
pub const DOC_NAME_MAX: f32 = 220.;

/// COMPONENTS C "Link card popover" (102): one line beside the chip — kind, editor and Open on its row
/// (the 380 x 196 card with a skeleton well sat over the thread's text; the doc itself opens
/// in the pane on click, so the hover card keeps only what is real; audit r5: two rows' worth of card
/// covered the next message's header, so the same words stand on one line). It had too much shadow and
/// a very big pill: over its chip it is the chip grown longer, the chip's height and corners with no shadow, and Open
/// is a quiet word, not a second pill.
pub const LINK_CARD_W: f32 = 430.;
/// The room a link card keeps from the window's edge.
pub const LINK_CARD_MARGIN: f32 = 24.;
pub const LINK_CARD_H: f32 = DOC_CHIP_H;
/// The chip's corner, which the card over it keeps: one chip look in a column, BRAND's File.
pub(crate) const DOC_CHIP_R: f32 = super::refs::FILE_TILE_R;

/// A doc card's one meta line: its pages, then who edited it ("4 pages  Priya, edited 1h ago"); the kind word ("Doc, ")
/// is left to the glyph.
pub fn card_meta_line(chip: &DocChip, card: &super::data::LinkCard) -> String {
    let kind = format!("{}, ", chip.kind);
    let pages = card.meta.strip_prefix(kind.as_str()).unwrap_or(&card.meta);
    [pages, card.edited.as_ref()].iter().filter(|w| !w.is_empty()).copied().collect::<Vec<_>>().join("  ")
}

/// `over_chip`: the card opens over its doc chip or Output card (the chip grown longer: flat, the chip's corners);
/// beside any other chip it floats, with the one shadow. `h` is its height: its anchor's, when it opens over one.
pub fn link_card(
    chip: &DocChip,
    over_chip: bool,
    w: f32,
    h: f32,
    view: &Entity<ThreadView>,
    cx: &App,
) -> AnyElement {
    let t = cx.theme();
    let Some(card) = chip.card.clone() else {
        return div().into_any_element();
    };
    let v = view.clone();
    let (open, host) = (chip.open.clone(), view.downgrade());
    let open = div()
        .id("link-open")
        .debug_selector(|| "link-open".into())
        .flex_none()
        .flex()
        .items_center()
        .gap(u(4.))
        .cursor_pointer()
        .hover(|s| s.opacity(0.7))
        .on_click(move |_, window, cx| open_link(Link::Chip(&open), &host, window, cx))
        .child(icon("external", 12., t.text2))
        .child(label("Open", Role::CONTROL, t.text1));
    let panel = popover(cx)
        .when(over_chip, |d| {
            d.rounded(u(DOC_CHIP_R))
                .shadow(Vec::new())
                .border_color(t.border_control)
        })
        .id("link-card")
        .debug_selector(|| "link-card".into())
        .w(u(w))
        .h(u(h))
        .overflow_hidden()
        .occlude()
        .on_hover(move |hovered, _, cx| {
            let hovered = *hovered;
            v.update(cx, |v, cx| {
                v.hover_pop = hovered;
                cx.notify();
            })
        })
        .child(
            // The chip's own inset, glyph and words, so the card reads as the chip it covers.
            div()
                .h_full()
                .px(u(sp_5))
                .flex()
                .items_center()
                .child(icon(chip.glyph, 14., t.text2).mr(u(sp_4)))
                .child(
                    label(card.title.clone(), Role::SECONDARY, t.text1)
                        .flex_shrink(1.)
                        .min_w_0()
                        .text_ellipsis()
                        .overflow_hidden(),
                )
                // Audit ui-r3 #15: the pages and the editor are one line that never wraps ("4 / pages" split when the
                // two labels wrapped apart), without the kind word the glyph already says.
                .child(
                    label(card_meta_line(chip, &card), Role::META, t.text3)
                        .ml(u(8.))
                        .flex_shrink(1.)
                        .min_w_0()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .overflow_hidden()
                        .debug_selector(|| "link-meta".into()),
                )
                .child(div().flex_1().min_w(u(12.)))
                .child(open),
        );
    panel.into_any_element()
}

/// The doc preview a hover on its chip opens (a hover opens the preview, a click opens the doc side by side; the real
/// doc, not a skeleton): COMPONENTS C's 380 x 196 card, a well with the
/// doc's own first lines (`surfaces::doc_preview`), then the kind, the editor and Open, which puts the doc side by side.
pub const PEEK_W: f32 = 380.;
pub const PEEK_H: f32 = 196.;
const PEEK_WELL_H: f32 = 150.;
/// The lines the well has room for under the title.
pub const PEEK_LINES: usize = 6;

/// The folder a chip's doc is read from: the thread's on the person's data, the sample's (None) on sample data;
/// no preview at all (None) on empty data or before the thread is stored.
pub fn doc_folder(model: &ThreadModel, cx: &App) -> Option<Option<std::path::PathBuf>> {
    match nova_data::source(cx) {
        nova_data::Source::Sample => Some(None),
        nova_data::Source::Empty => None,
        nova_data::Source::Real(api) => {
            let id = model.real.as_ref().and_then(|r| r.thread_id)?;
            let t = api
                .store
                .lock()
                .ok()
                .and_then(|s| s.thread(id).ok().flatten())?;
            t.worktree
                .map(|w| w.path)
                .filter(|p| !p.is_empty())
                .or(t.project)
                .filter(|p| !p.is_empty())
                .map(|p| Some(std::path::PathBuf::from(p)))
        }
    }
}

pub fn doc_peek(
    chip: &DocChip,
    lines: &[crate::pages::surfaces::PreviewLine],
    view: &Entity<ThreadView>,
    cx: &App,
) -> AnyElement {
    use crate::pages::surfaces::PreviewLine;
    let t = cx.theme();
    let Some(card) = chip.card.clone() else {
        return div().into_any_element();
    };
    let close = view.downgrade();
    let v = view.clone();
    // The doc's own title heads the well when its first line is a heading; the chip's name otherwise.
    let (title, body) = match lines.first() {
        Some(PreviewLine::Heading(h)) => (SharedString::from(h.clone()), &lines[1..]),
        _ => (card.title.clone(), lines),
    };
    let line = |(i, l): (usize, &PreviewLine)| {
        let row = div()
            .debug_selector(move || format!("doc-peek-line-{i}"))
            .h(u(sp_10))
            .flex()
            .items_center()
            .min_w_0()
            .overflow_hidden();
        match l {
            PreviewLine::Heading(s) => row
                .mt(u(sp_3))
                .child(label(s.clone(), Role::NAME, t.text1).text_ellipsis()),
            PreviewLine::Text(s) => {
                row.child(label(s.clone(), Role::SECONDARY, t.text2).text_ellipsis())
            }
            PreviewLine::Bullet(s) => row
                .child(
                    div()
                        .flex_none()
                        .size(u(sp_2))
                        .rounded_full()
                        .bg(t.text3)
                        .mr(u(sp_4)),
                )
                .child(label(s.clone(), Role::SECONDARY, t.text2).text_ellipsis()),
        }
    };
    popover(cx)
        .id("doc-peek")
        .debug_selector(|| "doc-peek".into())
        .w(u(PEEK_W))
        .h(u(PEEK_H))
        .overflow_hidden()
        .occlude()
        .on_hover(move |hovered, _, cx| {
            let hovered = *hovered;
            v.update(cx, |v, cx| {
                v.hover_pop = hovered;
                cx.notify();
            })
        })
        .on_mouse_down_out(move |_, _, cx| {
            if let Some(v) = close.upgrade() {
                v.update(cx, |v, cx| {
                    v.peek_at = None;
                    cx.notify();
                });
            }
        })
        .child(
            div()
                .id("doc-peek-well")
                .debug_selector(|| "doc-peek-well".into())
                .h(u(PEEK_WELL_H))
                .bg(t.fill)
                .px(u(sp_9))
                .pt(u(sp_7))
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(div().h(u(sp_12)).flex().items_center().child(label(
                    title,
                    Role::NAME,
                    t.text1,
                )))
                .children(body.iter().enumerate().map(line)),
        )
        .child(
            div()
                .h(u(PEEK_H - PEEK_WELL_H))
                .pl(u(sp_8))
                .pr(u(sp_7))
                .flex()
                .items_center()
                .child(icon(chip.glyph, 14., t.text2).mr(u(sp_4)))
                .child(label(card.meta.clone(), Role::SECONDARY, t.text1))
                .child(div().flex_1())
                .child(label(card.edited.clone(), Role::SECONDARY, t.text3).mr(u(sp_5)))
                .child({
                    let (open, host) = (chip.open.clone(), view.downgrade());
                    div().debug_selector(|| "doc-peek-open".into()).child(
                        Button::frequent("doc-peek-open", "Open", ButtonKind::Secondary)
                            .icon("external")
                            .on_click(move |_, window, cx| {
                                if let Some(v) = host.upgrade() {
                                    v.update(cx, |v, cx| {
                                        v.peek_at = None;
                                        v.hover_at = None;
                                        v.hover_pop = false;
                                        cx.notify();
                                    });
                                }
                                open_link(Link::Chip(&open), &host, window, cx)
                            }),
                    )
                }),
        )
        .into_any_element()
}

/// What a turn read from the person's memory (T51), drawn as one of the turn's steps (the line read
/// too prominent and thick, so it folds in with the tool calls; the coding thread's step rows are the look): the search
/// glyph, [`RECALL_WORDS`] and the note's date, folded by default. A click on it unfolds the note on the
/// steps' rule, and a click on the note opens its source, the memory notes (Settings > Memory).
/// The brain line did not always pull from the brain, so it shows the work it did: the recall reads as the step it
/// was, a search of the notes, in a step's words and glyph.
/// It named the brain, with the brain glyph.
pub const RECALL_WORDS: &str = "Searched notes";
pub const RECALL_GLYPH: &str = "search";

fn brain_quote(b: &Brain, ix: usize, view: &Entity<ThreadView>, t: &Theme, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let v = view.clone();
    let k = nova_kit::controls::turn_mix(gpui::ElementId::Name(format!("brain-turn-{ix}").into()), b.open, window, cx);
    let header = div()
        .id(gpui::ElementId::Name(format!("brain-head-{ix}").into()))
        .debug_selector(move || format!("brain-head-{ix}"))
        .cursor_pointer()
        .on_click(move |_, _, cx| v.update(cx, |v, cx| v.toggle_brain(ix, cx)))
        .h(u(WORK_LINE_H))
        .flex()
        .items_center()
        .child(
            div()
                .w(u(STEP_GLYPH))
                .flex_none()
                .flex()
                .justify_center()
                .debug_selector(move || format!("brain-glyph-{ix}"))
                .child(icon(RECALL_GLYPH, STEP_GLYPH, t.text3)),
        )
        .child(
            label(RECALL_WORDS, STEP_WORDS, t.text3)
                .ml(u(8.))
                .debug_selector(move || format!("brain-words-{ix}")),
        )
        // No date after the words ("Searched notes Oct 23"); the note itself says when.
        .child(
            div()
                .ml(u(4.))
                .flex()
                .debug_selector(move || format!("brain-chev-{ix}"))
                .child(nova_kit::icons::turned(icon("chevron-right", 12., t.text3), 90. * k)),
        );
    let card = div()
        .id(gpui::ElementId::Name(format!("brain-{ix}").into()))
        .debug_selector(move || format!("brain-{ix}"))
        .mt(u(sp_2))
        .mb(u(sp_2))
        .flex()
        .flex_col()
        .child(header);
    if !b.open {
        return card;
    }
    // One line on the steps' rule: a long note ends with an ellipsis at the column's edge.
    let note = div()
        .id(gpui::ElementId::Name(format!("brain-note-{ix}").into()))
        .debug_selector(move || format!("brain-note-{ix}"))
        .cursor_pointer()
        .on_click(|_, window, cx| {
            crate::pages::surfaces::go(nova_shell::Route::Page("memory".into()), window, cx)
        })
        .h(u(WORK_LINE_H))
        .flex()
        .items_center()
        .child(
            label(b.quote.clone(), Role::SECONDARY, t.text1)
                .flex_1()
                .min_w(px(0.))
                .text_ellipsis(),
        )
        .into_any_element();
    card.child(drop_rows([note], t))
}

/// A side thread under its message: a small card with the thread's name, its agents' marks and
/// how many replies, that opens the thread beside. Hovering shows its preview.
fn replies_row(
    r: &Replies,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let ix = ui.ix;
    let v = view.clone();
    let id = gpui::ElementId::Name(format!("replies-{ix}").into());
    let hs = hover_state(id.clone(), window, cx);
    let h = if replies_held() { 1.0 } else { hover_mix(&hs, window, cx) };
    let fade = fade_listener(hs);
    // Who works in it, each logo in the theme's one tint (logos follow the theme, as the landing page).
    let mut marks = div().flex().items_center().gap(u(4.));
    for e in r.entries.iter().take(3) {
        marks = marks.child(match nova_kit::logos::logo(e.glyph, 14., &t) {
            Some(logo) => logo,
            None => icon(e.glyph, 12., t.text2),
        });
    }
    let ring_id = id.clone();
    let card = div()
        .id(id)
        .debug_selector(move || format!("replies-{ix}"))
        .relative()
        .w(u(420.))
        .max_w_full()
        // A two-line row (#506): one grid step over the old 52, for the detail gap.
        .h(u(REPLIES_ROW_H))
        .pl(u(sp_5))
        .pr(u(sp_6))
        .flex()
        .items_center()
        .rounded(u(radius::ROW))
        .border(nova_kit::units::hair(0.5))
        .border_color(replies_frame(&t, h).1)
        .bg(replies_frame(&t, h).0)
        .cursor_pointer()
        .map(|d| {
            KeyRing::new(&ring_id, None, window, cx).on(d, 10., nova_kit::units::hair(0.5), &t)
        })
        .on_click({
            let (child, host) = (r.thread, view.downgrade());
            move |_, window, cx| side_thread(ix, child, Link::Replies(child), &host, window, cx)
        })
        .on_hover(move |hovered, window, cx| {
            fade(hovered, window, cx);
            let hovered = *hovered;
            v.update(cx, |v, cx| {
                if hovered {
                    v.hover_at = Some((1, ix));
                    v.last_at = Some((1, ix));
                } else if v.hover_at == Some((1, ix)) {
                    v.hover_at = None;
                }
                cx.notify();
            })
        })
        // The thread's glyph on a soft tile, so the card reads as one thing to open.
        .child(
            div()
                .flex_none()
                .size(u(REPLIES_TILE))
                .rounded(u(8.))
                // It deepens as the row takes its hover fill, so the tile never melts into it.
                .bg(mix(t.hover, t.selected, h))
                .flex()
                .items_center()
                .justify_center()
                .debug_selector(move || format!("replies-tile-{ix}"))
                .child(icon("code", 14., t.text2)),
        )
        .child(
            nova_kit::controls::card::title_detail(
                label(r.title.clone(), Role::BODY, t.text1).text_ellipsis(),
                Some(
                    div()
                        .flex()
                        .items_center()
                        .child(marks)
                        .child(label(r.count.clone(), Role::META, super::refs::mention_ink(&t)).ml(u(6.)))
                        // Under the pointer the last reply's time gives way to where the row goes (Slack's "View thread").
                        .children(replies_tail(&r.last, h).map(|(words, ink)| {
                            label(words, Role::META, if ink { t.text1 } else { t.text3 })
                                .ml(u(sp_4))
                                .debug_selector(move || format!("replies-last-{ix}"))
                        })),
                ),
            )
            .ml(u(sp_5))
            .flex_1()
            .min_w(px(0.)),
        )
        // Like Slack's "View thread", the way in shows with the box, under the pointer.
        .child(icon("chevron-right", 12., t.text1.opacity(h)))
        .child(probe(&ui.anchors, (1, ix)));
    // It hangs off the post that started it, on the hand-off arrow.
    hang(format!("replies-arrow-{ix}"), REPLIES_ROW_H, true, card, &t)
        .mt(u(10.))
        .into_any_element()
}

/// Channels like Slack: a post's replies row rests as a plain line under it (its faces, the count
/// in the link colour, the last reply) and takes its box only under the pointer, as Slack's "View thread" bar does.
/// Returns the fill and the hairline at hover mix `h`.
pub fn replies_frame(t: &Theme, h: f32) -> (Hsla, Hsla) {
    (mix(t.bg, t.hover, h), t.border_card.opacity(h))
}

thread_local! {
    /// Scene 102rh holds the replies row under the pointer.
    static REPLIES_HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Scene 102rh: the replies row as the pointer finds it.
pub fn stage_replies_hover(on: bool) {
    REPLIES_HELD.with(|c| c.set(on));
}

fn replies_held() -> bool {
    REPLIES_HELD.with(|c| c.get())
}

/// What follows the count at hover mix `h`: at rest the last reply's time in the quiet ink; past half way "View
/// thread" in the text ink (Slack). The bool is whether it takes the text ink.
pub fn replies_tail(last: &SharedString, h: f32) -> Option<(SharedString, bool)> {
    if h >= 0.5 {
        Some(("View thread".into(), true))
    } else {
        (!last.is_empty()).then(|| (last.clone(), false))
    }
}

/// COMPONENTS C "Thread preview popover" (103): 360 wide anchored to the replies row. Its height is
/// the content's (every side thread lists): title band, one two-line row per entry, the
/// divider and the Open row.
pub const THREAD_PREVIEW_W: f32 = 360.;
pub fn thread_preview_h(entries: usize) -> f32 {
    sp_6 + sp_10
        + sp_4
        + entries as f32 * nova_kit::controls::card::TWO_LINE_ROW_H
        + 4.
        + 1.
        + THREAD_PREVIEW_OPEN_H
}

pub fn thread_preview(r: &Replies, ix: usize, view: &Entity<ThreadView>, cx: &App) -> AnyElement {
    let t = cx.theme();
    let v = view.clone();
    let mut entries = div().flex().flex_col().mt(u(sp_4));
    for (i, e) in r.entries.iter().enumerate() {
        entries = entries.child(
            div()
                .h(u(nova_kit::controls::card::TWO_LINE_ROW_H))
                .px(u(sp_8))
                .flex()
                .items_center()
                .when(i > 0, |d| d.mt(u(0.)))
                .child(icon(e.glyph, 14., t.text1).mr(u(12.)))
                // A long reply ran past the card's right edge: each line ends at the card's padding, cut with an
                // ellipsis.
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .child(div().h(u(sp_8)).flex().items_center().child(label(
                            e.meta.clone(),
                            Role::META,
                            t.text3,
                        ).flex_1().min_w(px(0.)).text_ellipsis()))
                        .child(div().h(u(sp_8)).flex().items_center().child(label(
                            e.text.clone(),
                            Role::SECONDARY,
                            t.text1,
                        ).flex_1().min_w(px(0.)).text_ellipsis().debug_selector(move || format!("thread-preview-entry-{i}-text")))),
                ),
        );
    }
    let panel = popover(cx)
        .id("thread-preview")
        .debug_selector(|| "thread-preview".into())
        .w(u(THREAD_PREVIEW_W))
        .h(u(thread_preview_h(r.entries.len())))
        .occlude()
        .cursor_pointer()
        .on_hover(move |hovered, _, cx| {
            let hovered = *hovered;
            v.update(cx, |v, cx| {
                v.hover_pop = hovered;
                cx.notify();
            })
        })
        .child(
            div()
                .h(u(sp_10))
                .mt(u(sp_6))
                .px(u(sp_8))
                .flex()
                .items_center()
                .child(label(r.title.clone(), Role::SECONDARY, t.text3).flex_1().min_w(px(0.)).text_ellipsis().debug_selector(|| "thread-preview-title".into())),
        )
        .child(entries)
        .child(div().mx(u(16.)).mt(u(4.)).h(hair(1.)).bg(t.hairline))
        .child(
            div()
                .id("thread-preview-open")
                .on_click({
                    let (child, host) = (r.thread, view.downgrade());
                    move |_, window, cx| {
                        side_thread(ix, child, Link::Replies(child), &host, window, cx)
                    }
                })
                .h(u(THREAD_PREVIEW_OPEN_H))
                .px(u(sp_8))
                .flex()
                .items_center()
                .child(icon("message", 14., t.text1).mr(u(10.)))
                .child(label("Open thread", Role::SECONDARY, t.text1))
                .child(div().flex_1())
                .child(icon("return", 12., t.text3)),
        );
    panel.into_any_element()
}

/// The key a card in item `ix` goes by in the view's folded and closed sets (`what`: "error", "code0", "code1" ...).
pub fn card_key(ix: usize, what: &str) -> SharedString {
    format!("{ix}:{what}").into()
}

/// A card's two controls (error and code cards minimisable and closable): a chevron and an x that closes
/// it for this person (the stored event stays). On a code card the chevron folds it to one line and opens it again; on
/// an error card it pins the raw detail open and shut (ux-08).
/// How long a code card's Copy shows its check (shared with message copy via `motion::feedback::COPIED_HOLD`).
pub const CODE_COPIED_MS: u64 = nova_kit::motion::feedback::COPIED_HOLD.as_millis() as u64;
/// The copy button's tooltip, and what it says once the code is on the clipboard.
pub const COPY_CODE: &str = "Copy code";
pub const CODE_COPIED: &str = "Copied";
thread_local! {
    static CODE_COPIED_AT: std::cell::RefCell<Option<(SharedString, std::time::Instant)>> = const { std::cell::RefCell::new(None) };
}

/// Whether card `key`'s code was just copied (its button shows the check).
pub fn code_just_copied(key: &str) -> bool {
    CODE_COPIED_AT.with(|c| {
        c.borrow().as_ref().is_some_and(|(k, at)| k.as_ref() == key && at.elapsed().as_millis() < u128::from(CODE_COPIED_MS))
    })
}

/// Copy on a code card's header (T3 Code's MarkdownCodeBlock copy, MIT, T3 Tools Inc.): the code without its last
/// newline to the clipboard, and a check for a moment after.
fn copy_code_button(key: SharedString, code: SharedString, _window: &mut Window) -> gpui::Stateful<gpui::Div> {
    let done = code_just_copied(&key);
    let sel = format!("card-copy-{key}");
    let id = gpui::ElementId::Name(format!("card-copy-{key}").into());
    div()
        .id(gpui::ElementId::Name(format!("card-copy-tip-{key}").into()))
        .flex_none()
        .debug_selector(move || sel.clone())
        .tooltip(nova_kit::overlays::Tooltip::text(if done { CODE_COPIED } else { COPY_CODE }))
        .child(Button::icon_only(id, if done { "check" } else { "copy" }).icon_size(12.).on_click(move |_, window, cx| {
            cx.stop_propagation();
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(code.to_string()));
            CODE_COPIED_AT.with(|c| *c.borrow_mut() = Some((key.clone(), std::time::Instant::now())));
            window.refresh();
            let w = window.window_handle();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(CODE_COPIED_MS + 50)).await;
                let _ = w.update(cx, |_, window, _| window.refresh());
            })
            .detach();
        }))
}

fn card_controls(key: SharedString, folded: bool, view: &Entity<ThreadView>) -> gpui::Div {
    let button = |what: &'static str, glyph: &'static str| {
        let id = gpui::ElementId::Name(format!("card-{what}-{key}").into());
        let (v, k) = (view.clone(), key.clone());
        let sel = format!("card-{what}-{key}");
        div().debug_selector(move || sel.clone()).child(
            Button::icon_only(id, glyph)
                .icon_size(12.)
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    v.update(cx, |v, cx| {
                        if what == "fold" {
                            v.toggle_card(k.clone(), cx)
                        } else {
                            v.close_card(k.clone(), cx)
                        }
                    });
                }),
        )
    };
    let fold = button(
        "fold",
        if folded {
            "chevron-right"
        } else {
            "chevron-down"
        },
    );
    let close = button("close", "x");
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(u(2.))
        .child(fold)
        .child(close)
}

/// The message a selectable run's key belongs to: `<view>:msg-<ix>…` or `<view>:line-<ix>…` ([`doc_view`]).
pub fn message_ix(key: &str) -> Option<usize> {
    let rest = key.split_once(':')?.1;
    let rest = rest.strip_prefix("msg-").or_else(|| rest.strip_prefix("line-"))?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// A person's words: a tool, skill or file the composer linked sits inline in the text as a chip;
/// a body with Markdown and a mention keeps the chip in its plain paragraphs.
fn person_text(ix: usize, body: &[Span], view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let doc = message_doc(body, &t);
    if super::refs::has_refs(body) || super::refs::inline_mention(body) {
        div().child(super::refs::flow(ix, body, view, window, cx))
    } else if body.iter().any(|s| matches!(s, Span::Mention { .. })) {
        // Markdown and a mention in one body: each plain paragraph that names someone shows the chip; the others
        // (a list, a heading, code) keep the document renderer.
        let mut col = div().flex().flex_col().gap(u(sp_4)).debug_selector(move || format!("msg-paragraphs-{ix}"));
        for (pi, par) in super::refs::paragraphs(body).iter().enumerate() {
            col = col.child(if super::refs::inline_mention(par) {
                div().child(super::refs::flow(ix, par, view, window, cx))
            } else {
                doc_view(
                    &format!("msg-{}-p{pi}", ix),
                    ix,
                    &super::markdown::doc(&super::refs::source(par)),
                    body_look(&t),
                    view,
                    window,
                    cx,
                )
            });
        }
        col
    } else {
        doc_view(
            &format!("msg-{}", ix),
            ix,
            &doc,
            body_look(&t),
            view,
            window,
            cx,
        )
    }
}

/// Every reply's one renderer; `made` are the reply's own chips, not drawn again.
pub(crate) fn reply_text(
    ix: usize,
    id: &str,
    body: &[Span],
    made: &[SharedString],
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let t = cx.theme().clone();
    let linked = super::refs::has_refs(body) || body.iter().any(|s| matches!(s, Span::Mention { .. }));
    if !linked {
        let key = format!("{}:{id}", view.entity_id());
        let doc = faded_reply(&key, reply_doc(body, &t), body_look(&t).color, window, cx);
        return doc_view_made(id, ix, &doc, body_look(&t), made, view, window, cx);
    }
    let pars = super::refs::paragraphs(body);
    if pars.len() == 1 && super::refs::inline_plain(&pars[0]) {
        return div().child(super::refs::flow(ix, body, view, window, cx));
    }
    let mut col = div().flex().flex_col().gap(u(sp_4)).debug_selector(move || format!("msg-paragraphs-{ix}"));
    for (pi, par) in pars.iter().enumerate() {
        col = col.child(if super::refs::inline_plain(par) {
            div().child(super::refs::flow(ix, par, view, window, cx))
        } else {
            let words = nova_data::sequence_core::groupchat::plain_refs(&super::refs::run_text(&super::refs::source(par)));
            let words = answer_markdown(&words).unwrap_or(words);
            let key = format!("{}:{id}-p{pi}", view.entity_id());
            let doc = faded_reply(&key, super::markdown::doc(&words), body_look(&t).color, window, cx);
            doc_view_made(&format!("{id}-p{pi}"), ix, &doc, body_look(&t), made, view, window, cx)
        });
    }
    col
}

/// A streaming reply as it draws (streaming text motion): the characters that arrived
/// in the last [`nova_kit::motion::ease::STREAM`] fade in at the body's colour, so the reply's edge is soft instead of
/// each slice popping in. A reply first drawn, or at rest, is the doc itself; reduced motion never fades.
pub(crate) fn faded_reply(key: &str, doc: Rc<Doc>, color: Hsla, window: &mut Window, cx: &App) -> Rc<Doc> {
    let tail = nova_kit::motion::present::stream_tail(key, &doc.text(), window, cx);
    if tail.is_empty() {
        return doc;
    }
    let mut d = (*doc).clone();
    d.fade_tail(&tail, color);
    Rc::new(d)
}

/// A reply's Markdown: an answer in the prompt's shape reads as prose and a list, any other reply as it was written.
pub(crate) fn reply_doc(body: &[Span], t: &Theme) -> Rc<Doc> {
    let plain = body.iter().all(|s| matches!(s, Span::Text(_))).then(|| body.iter().map(|s| match s {
        Span::Text(x) => x.as_ref(),
        Span::Mention { .. } => "",
    }).collect::<String>());
    match plain.as_deref().and_then(answer_markdown) {
        Some(md) => super::markdown::doc(&md),
        None => message_doc(body, t),
    }
}

/// A Pilot's answer in the prompt's shape (core `ANSWER_HOW`) as Markdown: the
/// verdict and what it did as paragraphs, each output a list item by its name, the next step its own paragraph. Read
/// raw, "Next:" fell into the last item and a long path filled the column.
pub(crate) fn answer_markdown(text: &str) -> Option<String> {
    use nova_data::sequence_core::groupchat::{answer_of, OutputKind};
    let a = answer_of(text)?;
    let mut md = vec![a.verdict];
    md.extend(a.did.filter(|d| !d.is_empty()).map(|d| sentence(&d)));
    let item = |(kind, out): &(OutputKind, String)| match kind {
        OutputKind::Link => {
            let name = out.split_once("://").map_or(out.as_str(), |(_, r)| r).trim_end_matches('/');
            format!("- [{name}]({out})")
        }
        OutputKind::Command if out.contains(char::is_whitespace) => format!("- `{out}`"),
        OutputKind::Note => format!("- {out}"),
        _ => format!("- `{}`", output_name(out)),
    };
    md.push(a.outputs.iter().map(item).collect::<Vec<_>>().join("\n"));
    md.extend(a.next.filter(|n| !n.is_empty()).map(|n| format!("**Next:** {n}")));
    Some(md.join("\n\n"))
}

/// A path as an answer lists it: whole when short, else its last folder or file, never a cut middle.
pub(crate) fn output_name(path: &str) -> &str {
    const WHOLE: usize = 40;
    if path.chars().count() <= WHOLE {
        return path;
    }
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or(path)
}

/// A message's Markdown, with each code block as a card of its own (foldable and closable); a body without code draws
/// as one document, as before.
#[allow(clippy::too_many_arguments)]
fn doc_view(
    id: &str,
    ix: usize,
    doc: &markdown::Doc,
    look: Look,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Div {
    doc_view_made(id, ix, doc, look, &[], view, window, cx)
}

#[allow(clippy::too_many_arguments)]
fn doc_view_made(
    id: &str,
    ix: usize,
    doc: &markdown::Doc,
    look: Look,
    made: &[SharedString],
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Div {
    // A file the words name in code opens where it stands.
    let linked = file_links(doc, view, cx);
    let doc = linked.as_ref().unwrap_or(doc);
    let body = doc_body(id, ix, doc, look, view, window, cx);
    // A page or file the words name that Markdown cannot open (a link to a local path, a page's name in code) is a chip
    // under them that opens it in Nova.
    let refs = super::products::refs_not_made(doc, made);
    let chips = refs.iter().enumerate().map(|(n, c)| doc_chip(format!("page-ref-{ix}-{n}"), c, view, None, window, cx));
    let chips = (!refs.is_empty()).then(|| div().debug_selector(move || format!("page-refs-{ix}")).flex().flex_wrap().gap(u(sp_4)).children(chips));
    wraps(body).gap(u(sp_4)).children(chips)
}

thread_local! {
    /// The thread views a [`file_links`] link opens in, by entity id (a link's text carries its view's id).
    static LINK_VIEWS: std::cell::RefCell<std::collections::HashMap<u64, gpui::WeakEntity<ThreadView>>> = Default::default();
}

/// The file an answer names in code, so a preview or a file can be clicked: a path or
/// a file name with a known extension, `src/lib.rs`, `README.md`, `/Users/me/site/notes.md`. Never a command, an
/// identifier (`ui.coding`), a version (`1.2.3`), a glob or a web address; a page keeps its chip
/// ([`super::products::page_refs`]).
pub fn named_file(text: &str) -> Option<String> {
    const CODE: &[&str] = &[
        "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "go", "rb", "java", "kt", "swift", "c", "h", "cc", "cpp", "hpp",
        "cs", "css", "scss", "toml", "yaml", "yml", "lock", "sh", "sql", "xml", "ini", "cfg", "conf", "vue", "svelte",
        "lua", "zig", "php", "log",
    ];
    let t = text.trim();
    if t.is_empty() || t.contains("://") || t.contains(['*', '?', '<', '>', '|', '\u{22}', '`', '$', '(', ')', '{', '}', '[', ']', '=']) {
        return None;
    }
    if t.contains(char::is_whitespace) && !t.starts_with('/') {
        return None;
    }
    let name = t.rsplit('/').next()?;
    let (stem, ext) = name.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    let known = CODE.contains(&ext.as_str()) || super::products::kind_of(name).is_some();
    if stem.is_empty() || !known || matches!(super::products::kind_of(name), Some((_, "Page"))) {
        return None;
    }
    Some(t.trim_start_matches("./").to_string())
}


/// Whether `url` is a provider artifact page Nova opens in its own Browser tab rather than the outside browser.
pub fn provider_artifact_url(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    u.starts_with("https://claude.ai/artifacts/") || u.starts_with("https://claude.ai/code/artifact")
}

/// `doc` with each file named in code made a link that opens it in `view` (None when it names none).
fn file_links(doc: &markdown::Doc, view: &Entity<ThreadView>, cx: &mut App) -> Option<markdown::Doc> {
    use markdown::{Block, Run};
    fn runs(rs: &mut [Run], host: u64) -> bool {
        let mut hit = false;
        for r in rs.iter_mut() {
            if r.style.code && r.style.link.is_none() {
                if let Some(path) = named_file(&r.text) {
                    r.style.link = Some(format!("{}{host}|file/{path}", markdown::LOCAL_LINK).into());
                    r.style.file = Some(super::products::kind_of(&path).map_or("code", |k| k.0));
                    hit = true;
                }
            } else if r.style.link.as_deref().is_some_and(provider_artifact_url) {
                let url = r.style.link.clone().unwrap();
                if !url.contains('|') {
                    r.style.link = Some(format!("{}{host}|web/{url}", markdown::LOCAL_LINK).into());
                    hit = true;
                }
            }
        }
        hit
    }
    fn blocks(bs: &mut [Block], host: u64) -> bool {
        let mut hit = false;
        for b in bs {
            hit |= match b {
                Block::Paragraph(r) | Block::Heading(_, r) => runs(r, host),
                Block::List { items, .. } => items.iter_mut().fold(false, |h, i| blocks(i, host) | h),
                Block::Quote(i) => blocks(i, host),
                Block::Table { head, rows } => {
                    head.iter_mut().fold(false, |h, c| runs(c, host) | h) | rows.iter_mut().flatten().fold(false, |h, c| runs(c, host) | h)
                }
                Block::Code { .. } | Block::Rule => false,
            };
        }
        hit
    }
    // Drawn every frame: look before copying.
    fn names(bs: &[Block]) -> bool {
        let rs = |r: &[Run]| {
            r.iter().any(|r| {
                (r.style.code && r.style.link.is_none() && named_file(&r.text).is_some())
                    || r.style.link.as_deref().is_some_and(provider_artifact_url)
            })
        };
        bs.iter().any(|b| match b {
            Block::Paragraph(r) | Block::Heading(_, r) => rs(r),
            Block::List { items, .. } => items.iter().any(|i| names(i)),
            Block::Quote(i) => names(i),
            Block::Table { head, rows } => head.iter().any(|c| rs(c)) || rows.iter().flatten().any(|c| rs(c)),
            Block::Code { .. } | Block::Rule => false,
        })
    }
    if !names(&doc.0) {
        return None;
    }
    let host = view.entity_id().as_u64();
    let mut out = doc.clone();
    if !blocks(&mut out.0, host) {
        return None;
    }
    LINK_VIEWS.with(|m| m.borrow_mut().insert(host, view.downgrade()));
    if !cx.has_global::<markdown::LocalOpen>() {
        cx.set_global(markdown::LocalOpen(Rc::new(|target, window, cx| {
            let Some((host, key)) = target.split_once('|') else { return };
            let view = host.parse::<u64>().ok().and_then(|h| LINK_VIEWS.with(|m| m.borrow().get(&h).cloned()));
            if let Some(view) = view {
                open_link(Link::Chip(key), &view, window, cx);
            }
        })));
    }
    Some(out)
}

/// Words in a bubble or a column wrap at its width (a Pilot's bubble without a
/// page chip was once cut mid-word). A stretched column item takes its width from the column, so the text is never sized
/// by a max-content probe, which gpui answers from whatever width the text was last laid out at.
pub(crate) fn wraps(words: impl IntoElement) -> Div {
    div().w_full().min_w(px(0.)).flex().flex_col().child(words)
}

/// A bubble as wide as its words' widest line, at most [`BUBBLE_MAX`], and never wider than its column. A definite
/// width: gpui answers a width probe from the width the words were last laid out at, so a bubble sized by its words
/// alone kept a narrow first layout and drew one letter a line on the Mac (Pointcast 08, 10, 11).
pub(crate) fn fits(bubble: Div, text: &str, window: &Window) -> Div {
    fits_in(bubble, text, BUBBLE_MAX, window)
}

/// [`fits`] at most `max` wide.
pub(crate) fn fits_in(bubble: Div, text: &str, max: f32, window: &Window) -> Div {
    let widest = text.lines().map(|l| nova_kit::typeface::text_width(l, Role::MESSAGE, window)).fold(0., f32::max);
    bubble.w(u((widest.ceil() + 1. + 2. * BUBBLE_PAD_X).min(max))).min_w(px(0.)).max_w(gpui::relative(1.))
}

thread_local! {
    /// The view whose runs a message draws, when it is drawn outside its own thread view (the post on top of a reply
    /// thread, [`with_run_owner`]).
    static RUN_OWNER: std::cell::Cell<Option<gpui::EntityId>> = const { std::cell::Cell::new(None) };
}

/// Draws with `owner` leading every selectable run's key: the same message drawn twice (a reply thread's post beside
/// its conversation) never shares a run, so a press in one copy is not cleared by the other.
pub fn with_run_owner<R>(owner: gpui::EntityId, f: impl FnOnce() -> R) -> R {
    let was = RUN_OWNER.with(|o| o.replace(Some(owner)));
    let out = f();
    RUN_OWNER.with(|o| o.set(was));
    out
}

fn doc_body(
    id: &str,
    ix: usize,
    doc: &markdown::Doc,
    look: Look,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Div {
    // The view's own id leads, so two thread views showing the same message (a side thread beside its channel) never
    // share a selectable run's key ([`message_ix`] reads the message back from it).
    let id = &format!("{}:{id}", RUN_OWNER.with(|o| o.get()).unwrap_or(view.entity_id()));
    if !doc
        .0
        .iter()
        .any(|b| matches!(b, markdown::Block::Code { .. }))
    {
        return markdown::view(id, doc, look, cx);
    }
    let mut col = div().w_full().min_w(px(0.)).flex().flex_col().gap(u(8.));
    let mut run: Vec<markdown::Block> = Vec::new();
    let (mut part, mut n) = (0, 0);
    for b in doc.0.iter() {
        if let markdown::Block::Code { lang, text } = b {
            if !run.is_empty() {
                col = col.child(markdown::view(
                    &format!("{id}-{part}"),
                    &markdown::Doc(std::mem::take(&mut run)),
                    look,
                    cx,
                ));
                part += 1;
            }
            col = col.children(code_card(ix, n, lang.as_deref(), text, view, window, cx));
            n += 1;
        } else {
            run.push(b.clone());
        }
    }
    if !run.is_empty() {
        col = col.child(markdown::view(
            &format!("{id}-{part}"),
            &markdown::Doc(run),
            look,
            cx,
        ));
    }
    col
}

/// A code card is never taller than this share of the thread's body.
pub const CODE_CAP: f32 = 0.6;

/// The tallest a code card's body grows in a thread body `body_h` high.
pub fn code_cap(body_h: f32) -> f32 {
    (body_h * CODE_CAP).floor()
}

/// A code block's text as its card draws it: tabs as spaces, no trailing newline, and its first line for the folded
/// header. Built once where the text holds still (the handed text's popover), else on each draw.
#[derive(Clone)]
pub(crate) struct Code {
    pub text: SharedString,
    pub first: SharedString,
}

impl Code {
    pub(crate) fn of(text: &str) -> Code {
        #[cfg(test)]
        CODES.with(|n| n.set(n.get() + 1));
        let text = text.trim_end_matches('\n').replace('\t', "    ");
        let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().to_string().into();
        Code { text: text.into(), first }
    }
}

#[cfg(test)]
thread_local! {
    static CODES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times a card's code text was built ([`Code::of`]). Counted in the tests alone.
#[cfg(test)]
pub fn codes_built() -> usize {
    CODES.with(std::cell::Cell::get)
}

/// A code block in the chat as a card: its language and the controls on a header row, the code under it; folded, one
/// line with the code's first line; closed, nothing.
pub(crate) fn code_card(
    ix: usize,
    n: usize,
    lang: Option<&str>,
    text: &str,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    code_card_of(ix, n, lang, &Code::of(text), view, window, cx)
}

/// [`code_card`] of a code text already built.
pub(crate) fn code_card_of(
    ix: usize,
    n: usize,
    lang: Option<&str>,
    code: &Code,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let key = card_key(ix, &format!("code{n}"));
    let (folded, closed) = {
        let v = view.read(cx);
        (v.folded_cards.contains(&key), v.closed_cards.contains(&key))
    };
    if closed {
        return None;
    }
    let t = cx.theme().clone();
    let name: SharedString = lang
        .filter(|l| !l.is_empty())
        .unwrap_or("Code")
        .to_string()
        .into();
    let sel = format!("code-card-{ix}-{n}");
    let head = div()
        .h(u(sp_16))
        .pl(u(sp_6))
        .pr(u(sp_3))
        .flex()
        .items_center()
        .gap(u(10.))
        .child(label(name, Role::META, t.text3).flex_none())
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .when(folded, |d| {
                    d.child(mono(code.first.clone(), 13., t.text2))
                }),
        )
        .child(copy_code_button(key.clone(), code.text.clone(), window))
        .child(card_controls(key.clone(), folded, view));
    // A long output scrolls inside its card (it could not be scrolled before): at most
    // CODE_CAP of the window's height, its own scroll and bar; the wheel is the kit's smooth one.
    let (scroll, body_h) = {
        let v = view.read(cx);
        let h = v
            .card_scrolls
            .borrow_mut()
            .entry(key.clone())
            .or_default()
            .clone();
        // The list is mid-layout while its items render, so its own bounds are not readable here: the window's is.
        (h, f32::from(window.viewport_size().height))
    };
    let cap = code_cap(body_h);
    let body = (!folded).then(|| {
        let (max, at) = (
            f32::from(scroll.max_offset().y),
            -f32::from(scroll.offset().y),
        );
        let shown = f32::from(scroll.bounds().size.height);
        let bar = (max > 0.5 && shown > 0.0).then(|| {
            let thumb = (shown * shown / (shown + max)).max(24.0).min(shown);
            let top = (shown - thumb) * (at / max).clamp(0.0, 1.0);
            div()
                .absolute()
                .top(px(top))
                .right(u(3.))
                .w(u(3.))
                .h(px(thumb))
                .rounded_full()
                .bg(t.border_strong)
                .debug_selector(move || format!("code-bar-{ix}-{n}"))
        });
        // Held shorter than its cap (a popover's room), the code scrolls in what is left.
        div()
            .relative()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .child(
                div()
                    .id(gpui::ElementId::Name(
                        format!("code-scroll-{ix}-{n}").into(),
                    ))
                    .debug_selector(move || format!("code-scroll-{ix}-{n}"))
                    .max_h(px(cap))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .child(
                        div()
                            .px(u(sp_6))
                            .pb(u(sp_5))
                            .text_size(u(Role::CODE.size))
                            .line_height(u(nova_kit::typeface::line_of(Role::CODE)))
                            .font_family(nova_kit::typeface::MONO)
                            .text_color(t.text1)
                            .debug_selector(|| "md-code".into())
                            .child(code.text.clone()),
                    ),
            )
            .children(bar)
    });
    Some(
        div()
            .debug_selector(move || sel.clone())
            .w_full()
            .min_w(px(0.))
            .min_h(px(0.))
            .rounded(u(6.))
            .bg(t.fill)
            .flex()
            .flex_col()
            .child(head)
            .children(body)
            .into_any_element(),
    )
}

/// A turn's failure as one node of the Worked row's hierarchy (462): a header line —
/// the plain reason — whose chevron drops its retry attempts and the raw detail under the hairline.
/// A reply after it collapses it ([`recovered`]): quiet, no Retry, the newest state carries the turn.
fn error_line(
    e: &ErrorInfo,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let ix = ui.ix;
    let key = card_key(ix, "error");
    // The chevron's open state lives with the other cards': the key in `folded_cards` drops the
    // children open (ux-08), the scene's staged hover opens them too.
    let (open, closed) = {
        let v = view.read(cx);
        (
            v.folded_cards.contains(&key) || ui.error_hover,
            v.closed_cards.contains(&key),
        )
    };
    if closed {
        return div().into_any_element();
    }
    let recovered = ui.recovered;
    let id = gpui::ElementId::Name(format!("error-{ix}").into());
    let hs = hover_state(id.clone(), window, cx);
    let h = if ui.error_hover {
        1.0
    } else {
        hover_mix(&hs, window, cx)
    };
    let v = view.clone();
    // A lost sign-in is fixed by signing in, not by a Retry that fails the same way: its action opens that
    // provider's page in Settings, where its Sign in lives.
    let sign_in = e.sign_in.clone().filter(|_| !recovered).map(|kind| {
        div()
            .debug_selector(move || format!("sign-in-{ix}"))
            .flex_none()
            .ml(u(sp_7))
            .child(
                Button::frequent(gpui::ElementId::Name(format!("sign-in-{ix}").into()), "Sign in", ButtonKind::Text)
                    .icon("key")
                    .on_click(move |_, window, cx| {
                        crate::pages::settings::navigate(nova_shell::Route::SettingsPage(format!("providers/{kind}").into()), window, cx)
                    }),
            )
            .into_any_element()
    });
    let retry = (!recovered && sign_in.is_none()).then(|| {
        let v = v.clone();
        div()
            .debug_selector(move || format!("retry-{ix}"))
            .flex_none()
            .ml(u(sp_7))
            .child(
                Button::frequent(
                    gpui::ElementId::Name(format!("retry-{ix}").into()),
                    "Retry",
                    ButtonKind::Text,
                )
                .icon("refresh")
                .on_click(move |_, _, cx| v.update(cx, |v, cx| v.retry(ix, cx))),
            )
            .into_any_element()
    });
    // `!open` reads as "folded" to the shared controls: chevron-right while the children are shut.
    let controls = card_controls(key, !open, view);
    let head = div()
        .id(id)
        .h(u(ERROR_LINE_H))
        .pl(u(sp_1))
        .pr(u(sp_3))
        .flex()
        .flex_none()
        .items_center()
        .self_start()
        .rounded(u(5.))
        .bg(mix(gpui::transparent_black(), t.hover, h))
        .on_hover(fade_listener(hs))
        .max_w_full()
        .when(recovered, |d| {
            d.debug_selector(move || format!("error-recovered-{ix}"))
        })
        .child(icon(
            "alert-triangle",
            12.,
            if recovered { t.text3 } else { t.bad },
        ))
        .child(
            label(
                e.text.clone(),
                Role::SECONDARY,
                if recovered { t.text3 } else { t.text2 },
            )
            .ml(u(6.))
            .flex_shrink(1.)
            .min_w(px(0.))
            .text_ellipsis(),
        )
        .children(retry)
        .children(sign_in)
        .child(controls);
    let mut node = div()
        .ml(u(-CARD_PULL))
        .flex()
        .flex_col()
        .debug_selector(move || format!("error-card-{ix}"))
        .when(!e.attempts.is_empty(), |d| {
            d.child(
                div()
                    .mt(u(10.))
                    .h(u(ERROR_CAPTION_H))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .child(label(e.caption(), Role::META, t.text3).ml(u(sp_1))),
            )
        })
        .child(div().flex().items_center().child(head));
    if open {
        let attempts = e.attempts.iter().enumerate().map(|(n, a)| {
            div()
                .debug_selector(move || format!("error-attempt-{ix}-{n}"))
                .child(step_row(a, false, None, window, cx))
                .into_any_element()
        });
        let detail = e
            .detail
            .lines()
            .map(|l| mono(SharedString::from(l.to_string()), 12., t.text3).into_any_element());
        node = node.child(
            div()
                .debug_selector(move || format!("error-detail-{ix}"))
                .child(drop_rows(attempts.chain(detail), &t)),
        );
    }
    node.into_any_element()
}

/// A turn's rate limit (114, owner pass h1234): a clock, the title and reason as one line, and the one quiet action on
/// the right edge. BRAND.md 20 (a notice is never a bordered white card): it is the shelf the chat box sits
/// on, not a card between the thread's rows; the thread's newest limit only, and an answer clears it.
pub(crate) fn rate_limit_shelf(ix: usize, r: &RateLimit, view: &Entity<ThreadView>, cx: &App) -> AnyElement {
    let line = format!("{}. {}", r.title.trim_end_matches('.'), r.body);
    let actions = if r.switch_to.is_empty() {
        let a = view.clone();
        super::notice_actions().child(div().debug_selector(|| "rate-limit-resume".into()).child(
            Button::secondary_pill("rate-resume", r.resume.clone()).on_click(move |_, _, cx| {
                a.update(cx, |v, cx| v.resolve_rate_limit(ix, false, cx))
            }),
        ))
    } else {
        let b = view.clone();
        super::notice_actions().child(
            div().debug_selector(|| "rate-limit-switch".into()).child(
                Button::secondary_pill("rate-switch", format!("Switch to {}", r.switch_to))
                    .on_click(move |_, _, cx| {
                        b.update(cx, |v, cx| v.resolve_rate_limit(ix, true, cx))
                    }),
            ),
        )
    };
    super::notice("clock", line, "rate-limit-line", actions, cx).debug_selector(|| "rate-limit".into()).into_any_element()
}

/// The newest message's rate limit that still waits for an answer, with its item: the shelf on the chat box.
pub fn waiting_limit(items: &[Item]) -> Option<(usize, &RateLimit)> {
    items.iter().enumerate().rev().find_map(|(i, it)| match it {
        Item::Message { rate_limit: Some(r), .. } => Some((i, r)),
        _ => None,
    })
}

/// A message that carries a rate limit and nothing else: its limit is the shelf on the chat box, so the thread draws
/// no empty post for it.
pub fn shelf_only(item: &Item) -> bool {
    matches!(item, Item::Message { body, chip: None, brain: None, replies: None, error: None, rate_limit: Some(_), work: None, products, .. } if body.is_empty() && products.is_empty())
}

/// What a message carries under its text.
pub struct Extra<'a> {
    pub brain: Option<&'a Brain>,
    pub replies: Option<&'a Replies>,
    pub error: Option<&'a ErrorInfo>,
    pub limit: Option<&'a RateLimit>,
    pub work: Option<&'a Work>,
    pub products: &'a [DocChip],
    /// The speaker's first post since it joined: its first line says so.
    pub joined: bool,
    /// Emoji people put on it.
    pub reactions: &'a [super::data::Reaction],
    /// The message it replies to.
    pub quote: Option<&'a super::data::Quote>,
}

#[allow(clippy::too_many_arguments)]
fn message(
    who: &Who,
    time: &SharedString,
    body: &[Span],
    chip: Option<&DocChip>,
    more: Extra,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Extra {
        brain,
        replies,
        error,
        // The limit is the chat box's shelf ([`rate_limit_shelf`]), never a card in the thread.
        limit: _,
        work,
        products,
        // A join draws no line of its own; the name row already says who speaks.
        joined: _,
        reactions,
        quote,
    } = more;
    let said: String = body
        .iter()
        .map(|s| match s {
            Span::Text(x) => x.to_string(),
            Span::Mention { name, .. } => format!("@{name}"),
        })
        .collect();
    let one_line = said.trim().lines().count() <= 1;
    let folded = match work {
        Some(w) => w.collapsed,
        None => one_line,
    };
    if let (true, Who::Pilot(m)) = (ui.nested && folded, who) {
        let first = said
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default()
            .to_string();
        let running = work
            .and_then(|w| w.steps.iter().find(|s| s.running))
            .map(|s| s.text.clone());
        let chip = if ui.reported {
            None
        } else {
            products.first().or(chip)
        };
        return peer_line(ui, *m, first.into(), running, chip, view, window, cx);
    }
    let t = cx.theme().clone();
    let live = work.is_some_and(|w| w.steps.iter().any(|s| s.running));
    // A coding thread (T3 Code, Cursor): the agent's reply is its name line, its steps and its words across the whole
    // column, with no face column beside it.
    let lean = (ui.coding || ui.turns) && !ui.nested && matches!(who, Who::Pilot(_));
    // A peer nested under the reporting Pilot speaks with a smaller face.
    let (size, col) = if lean {
        (CODING_FACE, 0.)
    } else if ui.nested {
        (20., 31.)
    } else {
        (32., 47.)
    };
    let face: AnyElement = match who {
        Who::Person { initials, fill, .. } => div()
            .mt(u(sp_1))
            .child(nova_kit::marks::person_disc(
                initials.clone(),
                *fill,
                size,
                format!("msg-mark-{}", ui.ix),
            ))
            .into_any_element(),
        Who::Pilot(m) => opens_own_chat_as(format!("pilot-face-{}", ui.ix), face_of(*m, size, live, window, cx), Some(*m), ui),
    };
    let (face, lead): (AnyElement, Option<Div>) = if lean {
        (div().into_any_element(), None)
    } else {
        (face, None)
    };
    // Hovering the message slots out its add-reaction button (Slack-like) and its time.
    let rid = gpui::ElementId::Name(format!("msg-row-{}", ui.ix).into());
    let hs = hover_state(rid.clone(), window, cx);
    let h = if ui.react_hover {
        1.0
    } else {
        hover_mix(&hs, window, cx)
    };
    let ix = ui.ix;
    // A 1:1 coding thread: the reply is its work and its words, no name over them (T3 Code, Reason).
    let unnamed = lean && ui.solo;
    let name_row = div()
        .debug_selector(move || format!("msg-name-{ix}"))
        .h(u(sp_10))
        .flex()
        .items_center()
        .children(lead)
        .child(if lean {
            label(who.name(), Role::SECONDARY, t.text2).into_any_element()
        } else {
            opens_own_chat(label(who.name(), Role::NAME, t.text1), pilot_of(who), ui)
        })
        .children(tags_pilot(who, ui, lean).then(|| pilot_tag(ix, &t)))
        // The time is meta in the UI face with tabular figures, not monospace (xAI: 12/400 at the quiet ink; tabular figures
        // where the kit has them), and only on hover; it fades in with the row.
        .children((h > 0.0).then(|| {
            header_time(time.clone(), t.text3.opacity(h), format!("msg-time-{ix}")).ml(u(12.))
        }));
    let made = super::products::made_names(products);
    // A report back leads with its first paragraph; its details fold behind one quiet word.
    let summary = match who {
        Who::Pilot(_) if ui.nested => report_summary(body),
        _ => None,
    };
    let shown: &[Span] = match &summary {
        Some(short) if !ui.report_open => short,
        _ => body,
    };
    let details = summary.is_some().then(|| report_more(ui.ix, ui.report_open, view, window, cx));
    let text = match who {
        Who::Pilot(_) => reply_text(ui.ix, &format!("msg-{}", ui.ix), shown, &made, view, window, cx),
        Who::Person { .. } => person_text(ui.ix, body, view, window, cx),
    };
    let ix = ui.ix;
    let body_el: AnyElement = match chip {
        // The chip always goes on its own line under the text: a one-line body too (m01: it never stretches the line).
        Some(c) => {
            let chip_el = doc_chip(format!("chip-{ix}"), c, view, Some((0, ix)), window, cx);
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .debug_selector(move || format!("msg-text-{ix}"))
                        .child(text.mt(u(sp_1))),
                )
                .child(
                    div().mt(u(8.)).flex().child(
                        div()
                            .relative()
                            .child(chip_el)
                            .child(probe(&ui.anchors, (0, ix))),
                    ),
                )
                .into_any_element()
        }
        None => text
            .mt(u(sp_1))
            .debug_selector(move || format!("msg-text-{ix}"))
            .into_any_element(),
    };
    // A post that continues its speaker's run shows no name and time again.
    let mut content = div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .when(!ui.continued && !unnamed, |d| d.child(name_row));
    if let Some(q) = quote {
        // The line it replies to, one quiet quoted line over its words.
        content = content.child(quote_line(ui.ix, q, t.text3, &t).mt(u(sp_2)).mb(u(2.)));
    }
    // What the turn read from memory goes with its steps, ahead of its words.
    let brain_el = brain.map(|b| brain_quote(b, ui.ix, view, &t, window, cx));
    {
        if let Some(w) = work {
            content = content.child(div().mt(u(sp_2)).min_w(px(0.)).child(work_row(
                ui.ix,
                &w.duration,
                &w.steps,
                !ui.run_open(w.collapsed),
                ui.coding,
                ui.live.is_some(),
                &Track::of(view),
                window,
                cx,
            )));
        }
        content = content.children(brain_el);
        if !body.is_empty() {
            // BRAND.md 6: 12 between a working line and the answer under it.
            content = content.child(
                div()
                    .when(work.is_some(), |d| d.mt(u(WORK_TO_ANSWER)))
                    .max_w(u(nova_kit::units::reading_measure(ui.coding)))
                    .child(body_el),
            );
        }
        content = content.children(details);
        if let Some(cards) = coding_cards(ui, window, cx) {
            content = content.child(div().mt(u(sp_2)).min_w(px(0.)).child(cards));
        }
    }
    if !products.is_empty() {
        if let Some(files) = product_files(products, &ui.outputs, ui, view, window, cx) {
            content = content.child(files.mt(u(8.)));
        }
        for &i in &ui.outputs {
            content = content.child(output_card(&products[i], ui, view, window, cx));
        }
    }
    if ui.reacts && !reactions.is_empty() {
        content = content.child(super::reactions::pills(
            ui.ix,
            reactions,
            ui.status_tip,
            view,
            window,
            cx,
        ));
    }
    if let Some(r) = replies {
        content = content.child(replies_row(r, ui, view, window, cx));
    }
    if let Some(e) = error {
        content = content.child(error_line(e, ui, view, window, cx));
    }
    // The actions never float over a post's words. A post under its name line shows them
    // on that line; a post that continues its speaker's run has none, so they stand beside it, right of the column.
    let beside = !lean && ui.continued;
    let add = super::reactions::affordance(
        ui.ix,
        if ui.setup { 0. } else { h },
        lean || beside,
        true,
        ui.reacts,
        ui.picker.as_deref().map(|p| (p, ui.picker_out.unwrap_or(1.0))),
        view,
        window,
        cx,
    );
    // A plain answer across the column has no side to hang its buttons on: its row keeps a strip at its foot and they sit
    // there, left, under the last line (they once sat on the prose at the right edge). The strip is
    // in the row, so moving the pointer down to a button keeps the hover.
    let add = match (lean, beside, add) {
        (true, _, Some(a)) => Some(
            div()
                .absolute()
                .left_0()
                .bottom(u(super::reactions::ACTION_H - sp_2))
                .w(px(0.))
                .h(px(0.))
                .child(a)
                .into_any_element(),
        ),
        // The strip beside the column is the row's too: the pointer keeps the hover on its way to a button.
        (false, true, Some(a)) => Some(
            div()
                .id(gpui::ElementId::Name(format!("msg-beside-{ix}").into()))
                .absolute()
                .top_0()
                .left_full()
                .pl(u(super::reactions::ACTION_GAP))
                .w(u(super::reactions::ACTION_GAP + 5. * (super::reactions::ACTION_H + super::reactions::ACTION_GAP)))
                .h(u(super::reactions::ACTION_H))
                .on_hover(fade_listener(hs.clone()))
                .child(div().relative().w(px(0.)).child(a))
                .into_any_element(),
        ),
        (_, _, a) => a,
    };
    let row = div()
        .id(rid)
        .debug_selector(move || format!("msg-row-{ix}"))
        .relative()
        .flex()
        .when(lean, |d| d.pb(u(super::reactions::ACTION_STRIP)))
        .on_hover(fade_listener(hs))
        .children((!lean).then(|| div().w(u(col)).flex_none().child(face)))
        .child(content)
        .children(add);
    row.into_any_element()
}

/// Channels like Slack: in a channel, a Pilot's name carries a quiet "Pilot" tag, as Slack tags an
/// app, so an agent called in never reads as a person. A DM, a group chat, a coding thread and a nested peer line
/// already say who speaks and stay bare.
pub fn tags_pilot(who: &Who, ui: &ItemUi, lean: bool) -> bool {
    matches!(who, Who::Pilot(_)) && !lean && !ui.dm && !ui.group && !ui.nested && !ui.coding && !ui.turns
}

/// The tag's height: inside the 20 px name row, Slack's APP tag size.
const PILOT_TAG_H: f32 = 16.0;

fn pilot_tag(ix: usize, t: &Theme) -> Div {
    div()
        .debug_selector(move || format!("msg-pilot-tag-{ix}"))
        .ml(u(sp_4))
        .h(u(PILOT_TAG_H))
        .px(u(sp_2))
        .flex()
        .items_center()
        .rounded(u(nova_kit::units::radius::PILL_TAG))
        .bg(t.pill)
        .child(label("Pilot", Role::META, t.text2))
}

/// A peer Pilot's contribution inside the reporting Pilot's post, folded to one line: its mark and name, what it is
/// doing now or what it said, its product; a click opens its work.
#[allow(clippy::too_many_arguments)]
fn peer_line(
    ui: &ItemUi,
    m: Mark,
    said: SharedString,
    running: Option<SharedString>,
    chip: Option<&DocChip>,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let v = view.clone();
    let ix = ui.ix;
    let id = gpui::ElementId::Name(format!("peer-{ix}").into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let live = running.is_some();
    let text: AnyElement = match running {
        // The live line reads whole. Its moving face says it is live, so it drops the shimmer, whose
        // stand-in pinned the clipped width it was first laid out at.
        Some(s) => label(s, Role::SECONDARY, t.text2)
            .whitespace_nowrap()
            .text_ellipsis()
            .into_any_element(),
        None => label(said, Role::SECONDARY, t.text2)
            .whitespace_nowrap()
            .text_ellipsis()
            .into_any_element(),
    };
    let more = if ui.thread_open {
        expander(format!("peer-open-{ix}"), ix, None, view, window, cx)
    } else {
        None
    };
    let row = div()
        .id(id)
        .debug_selector(move || format!("peer-{ix}"))
        // The line takes the column's width, so "Watching 4 pages for broken links" reads whole
        // instead of clipping at its intrinsic width.
        .w_full()
        .min_h(u(PEER_LINE_H))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, _, cx| v.update(cx, |v, cx| v.toggle_activity(ix, cx)))
        .child(face_of(m, 16., live, window, cx))
        .child(label(m.name(), Role::NAME, t.text1).ml(u(8.)))
        .child(
            div()
                .ml(u(8.))
                .min_w(px(0.))
                .flex_shrink(1.)
                .debug_selector(move || format!("peer-text-{ix}"))
                .child(text),
        )
        .child(
            nova_kit::centered(10., 10.)
                .ml(u(6.))
                .flex_none()
                .child(icon("chevron-right", 10., mix(t.text3, t.text1, h))),
        )
        .children(more);
    // The doc chip drops to its own line under the name, so the status text keeps the row's width (audit r0-r2: the
    // one line of name + truncated status + chip + chevron read as noise, the chip below like Reason's doc row).
    match chip {
        Some(c) => div()
            .w_full()
            .flex()
            .flex_col()
            .child(row)
            .child(
                // The bar ran the column's whole width and did not say what it was. It says "Output" and
                // hugs its content, as a row.
                div()
                    .ml(u(24.))
                    .mt(u(4.))
                    .flex()
                    .items_center()
                    .gap(u(sp_4))
                    .child(
                        label("Output", Role::META, t.text3)
                            .debug_selector(move || format!("peer-output-label-{ix}")),
                    )
                    .child(
                        div()
                            .relative()
                            .child(doc_chip(
                                format!("peer-chip-{ix}"),
                                c,
                                view,
                                Some((8, ix)),
                                window,
                                cx,
                            ))
                            .child(probe(&ui.anchors, (8, ix))),
                    ),
            )
            .into_any_element(),
        None => row.into_any_element(),
    }
}

/// BRAND.md 9: a finished run's working line says how long it took ("Worked for 6 min"); the steps hold the rest.
pub fn work_summary(duration: &str) -> SharedString {
    // Always the time (a bare "Worked" says nothing): a run too short to measure took a second.
    if duration.is_empty() || duration == "0s" {
        "Worked for 1s".into()
    } else {
        format!("Worked for {duration}").into()
    }
}

/// A finished run's steps counted by kind (T3 Code's collapsed line): "3 searches, 2 reads, 1 edit", web pages opened
/// last. Thinking and plain
/// tool calls are not counted; `None` when nothing is.
pub fn step_tally(steps: &[Step]) -> Option<String> {
    const KINDS: [(&str, &str, &str); 5] = [("search", "search", "searches"), ("file", "read", "reads"), ("code", "edit", "edits"), ("play", "command", "commands"), ("globe", "page", "pages")];
    let parts: Vec<String> = KINDS
        .iter()
        .filter_map(|(glyph, one, many)| {
            let n: usize = steps.iter().filter(|s| s.glyph == *glyph).map(calls).sum();
            (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }))
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// A run still going with its steps open: "Working for 14s" (T3 Code's line), the steps under it say what.
pub fn working_summary(duration: &str) -> SharedString {
    stage_summary("Working", duration)
}

/// The open run's line in its stage's word: "Thinking for 14s" while a thought streams, "Working for 14s" otherwise.
fn stage_summary(stage: &str, duration: &str) -> SharedString {
    if duration.is_empty() || duration == "0s" {
        stage.to_string().into()
    } else {
        format!("{stage} for {duration}").into()
    }
}

/// BRAND.md 5 and 16: the working line is a chevron 14, then 4, then its words in Inter Tight 500 at 14 / 18 in third
/// text (the kit has no 14/500 role yet).
pub const WORK_CHEVRON: f32 = 14.0;
pub const WORK_GAP: f32 = 4.0;
pub const WORK_LINE_H: f32 = 18.0;
pub const WORK_ROLE: Role = Role::WORKING;
/// A run's steps (tool rows, the notes search) sit on the working line's size and grey:
/// 14 in third text, the message's size since Reason's 14 body, so "Worked for", its steps and the
/// body read as one ramp by colour; a step scans at the row role's 18 line. A command keeps BRAND's mono 13.
pub const STEP_WORDS: Role = Role::ROW;
/// BRAND.md 16: a run's steps are a plain list, 8 under the line: a 1 px rule under the chevron, the rows 14 in from
/// it, 6 between them.
const STEPS_TOP: f32 = 8.0;
const STEPS_RULE_X: f32 = 6.0;
const STEPS_IN: f32 = 14.0;
const STEPS_GAP: f32 = 6.0;

/// One working line (BRAND.md 9): the chevron, then the words. `live` words shimmer through the kit's motion (still
/// under reduced motion); `waiting` words stand still. Pressing the line opens or closes the steps under it, or in a
/// room goes to the Pilot's own chat, where the run is.
pub fn working_line(
    id: String,
    words: SharedString,
    live: bool,
    open: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    staged_line(id, words, live, open, false, true, on_click, window, cx)
}

/// [`working_line`] whose first word is its run's stage (a coding run's line): when it changes, the new word `sweeps`
/// in. A line with nothing under it (`opens` off) is its words alone: no chevron, and a press does nothing.
#[allow(clippy::too_many_arguments)]
fn staged_line(
    id: String,
    words: SharedString,
    live: bool,
    open: bool,
    sweeps: bool,
    opens: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let gid = gpui::ElementId::Name(id.clone().into());
    let hs = hover_state(gid.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    // A stage change streams in rather than snapping: a new first word (Thinking to
    // Working) sweeps in letter by letter on the kit's motion under the shimmer; under reduced motion it swaps.
    let stage = words.split_whitespace().next().unwrap_or_default().to_string();
    let sweep = (live && sweeps).then(|| nova_kit::motion::present::relabel(&id, &stage, window, cx)).flatten();
    // Zero-size marks name the stage and the sweep for tests, so no named box crosses the line's words.
    let says = format!("{id}-says-{stage}");
    let swept = sweep.is_some().then(|| format!("{id}-sweep"));
    let marks = [Some(says), swept].into_iter().flatten().map(|sel| div().absolute().size_0().debug_selector(move || sel));
    let words = match live {
        true => nova_kit::controls::shimmer_swept(words, WORK_ROLE, t.text3, t.text1, true, sweep.map(|p| (p, stage.chars().count())), window, cx),
        false => label(words, WORK_ROLE, mix(t.text3, t.text2, h)),
    };
    // The kit's label never shrinks on its own, so long words ran past the row and the window: they sit in a box that
    // shrinks to the row and are cut there with an ellipsis.
    let named = format!("{id}-words");
    let chevron = format!("{id}-chevron");
    let words = div().flex_shrink(1.).min_w(px(0.)).child(words.overflow_hidden().text_ellipsis().debug_selector(move || named));
    let k = nova_kit::controls::turn_mix(gpui::ElementId::Name(format!("{id}-turn").into()), open, window, cx);
    div()
        .id(gid)
        .debug_selector(move || id.clone())
        .h(u(WORK_LINE_H))
        .flex()
        .items_center()
        .gap(u(WORK_GAP))
        .min_w(px(0.))
        .when(opens, |d| {
            d.cursor_pointer().on_hover(fade_listener(hs)).on_click(move |_, window, cx| on_click(window, cx)).child(div().flex_none().debug_selector(move || chevron).child(nova_kit::icons::turned(
                icon("chevron-right", WORK_CHEVRON, mix(t.text3, t.text1, h)),
                90. * k,
            )))
        })
        .child(words)
        .children(marks)
        .into_any_element()
}

/// A work row's words and whether they shimmer: the running step, "Working for 14s" while its turn goes on (`live`,
/// the turn's one track), else "Worked for 14s" and, closed, what it did.
pub fn work_words(duration: &SharedString, steps: &[Step], collapsed: bool, live: bool) -> (SharedString, bool) {
    match steps.iter().find(|s| s.running) {
        // Waiting on a sub-thread is the line's news, open or folded.
        Some(s) if s.text.as_ref() == AWAITED => (step_said(s), true),
        // In a thinking stage the line says Thinking, not Working: open,
        // the running step reads in the list under the line, and the line names the stage it is in.
        Some(s) if !collapsed && s.glyph == THOUGHT => (stage_summary("Thinking", duration), true),
        Some(_) if !collapsed => (working_summary(duration), true),
        Some(s) => (line_said(s), true),
        None if live => (working_summary(duration), true),
        // Closed, a finished run's line also counts what it did; open, the steps say it.
        None => match step_tally(steps).filter(|_| collapsed) {
            Some(tally) => (format!("{}, {tally}", work_summary(duration)).into(), false),
            None => (work_summary(duration), false),
        },
    }
}

/// A running step's words on the folded working line, which is one line: a thought's newest line as it streams, else
/// the step's first line. A thought's paragraphs drew there as a block, over the rows above and below the line.
fn line_said(s: &Step) -> SharedString {
    let said = step_said(s);
    if !said.contains('\n') {
        return said;
    }
    let mut lines = said.lines().map(str::trim).filter(|l| !l.is_empty());
    let line = if s.glyph == THOUGHT { lines.next_back() } else { lines.next() };
    line.unwrap_or_default().to_string().into()
}

/// What a press on a track does.
pub type TrackDo = Rc<dyn Fn(TrackAct, &mut Window, &mut App)>;

/// Whether a track's part is open.
pub type TrackIs = Rc<dyn Fn(TrackOpen, &App) -> bool>;

/// What a run's track asks of whoever draws it: which of its folds, groups and commands stand open, and what a press
/// does. A thread's view answers from its own state ([`Track::of`]); any other surface (a people chat's agent reply)
/// answers from its own, so the same track draws everywhere without a thread's view behind it.
#[derive(Clone)]
pub struct Track {
    pub is: TrackIs,
    pub act: TrackDo,
}

/// An open state a track asks about: a fold or group opened, a command shown whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackOpen {
    Fold(usize, usize),
    Command(usize, usize),
}

/// A press on a track: its line (open or close the steps), a fold or group set open or shut, a command shown or hidden,
/// a step that opens a file (`Ok`, its pane key) or a thread (`Err`, its id).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrackAct {
    Run(usize),
    Fold(usize, usize, bool),
    Command(usize, usize),
    Open(Result<String, i64>),
}

impl Track {
    /// A thread's view's own track: its open sets and its toggles, as it always drew.
    pub fn of(view: &Entity<ThreadView>) -> Self {
        let (read, write) = (view.downgrade(), view.downgrade());
        Track {
            is: Rc::new(move |q, cx| {
                read.upgrade().is_some_and(|v| {
                    let v = v.read(cx);
                    match q {
                        TrackOpen::Fold(ix, from) => v.fold_open.contains(&(ix, from)),
                        TrackOpen::Command(ix, k) => v.cmd_open.contains(&(ix, k)),
                    }
                })
            }),
            act: Rc::new(move |a, window, cx| match a {
                TrackAct::Run(ix) => {
                    write.update(cx, |v, cx| v.toggle_activity(ix, cx)).ok();
                }
                TrackAct::Fold(ix, from, open) => {
                    write.update(cx, |v, cx| v.set_fold(ix, from, open, cx)).ok();
                }
                TrackAct::Command(ix, k) => {
                    write.update(cx, |v, cx| v.toggle_command(ix, k, cx)).ok();
                }
                TrackAct::Open(Ok(key)) => open_link(Link::Chip(&key), &write, window, cx),
                TrackAct::Open(Err(child)) => open_link(Link::Replies(Some(child)), &write, window, cx),
            }),
        }
    }
}

/// A reply's work as one working line (BRAND.md 9): the running step shimmering, else "Worked for 14s"; the chevron
/// opens its steps under it, one line each.
#[allow(clippy::too_many_arguments)]
pub fn work_row(
    ix: usize,
    duration: &SharedString,
    steps: &[Step],
    collapsed: bool,
    coding: bool,
    turn_live: bool,
    track: &Track,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let act = track.act.clone();
    let (words, live) = work_words(duration, steps, collapsed, turn_live);
    let line = staged_line(
        format!("work-row-{ix}"),
        words,
        live,
        !collapsed,
        coding,
        true,
        move |window, cx| act(TrackAct::Run(ix), window, cx),
        window,
        cx,
    );
    // Contract change (no diff in the chat at all): the "N files changed" line under a coding run is
    // gone; the thread's +/- is its panel's (the run card, Details), which opens the Changes pane.
    // A finished run closes its steps at once: the steps fold away on the kit's motion and
    // open the same way, never a jump (at once under reduced motion).
    let sel = format!("work-steps-{ix}");
    // While the turn streams, each new row lands at once: a box that followed its rows on the size spring never rested
    // and drew the whole thread on every frame of the stream.
    let rows = nova_kit::motion::present::fold_live(
        gpui::ElementId::Name(sel.clone().into()),
        !collapsed,
        turn_live,
        |window, cx| drop_rows(work_steps(ix, steps, coding, track, window, cx), &t).into_any_element(),
        window,
        cx,
    )
    .debug_selector(move || sel);
    // The rows must not run past where the answer's words wrap: the run's line and rows end at
    // the message text's measure, a long row cut with an ellipsis and its chevron inside that edge.
    div().flex().flex_col().min_w(px(0.)).max_w(u(nova_kit::units::reading_measure(coding))).child(line).child(rows).into_any_element()
}

/// An open run's rows: each step with the screenshot it took under it, and steps in a row that drove the
/// computer or the browser as one "Used the computer, 3 steps" row that opens on them.
fn work_steps(ix: usize, steps: &[Step], coding: bool, track: &Track, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let mut out = Vec::new();
    let all = pieces(steps, coding);
    let mut p = 0;
    while p < all.len() {
        let piece = all[p].clone();
        p += 1;
        let (head, r) = match piece {
            // Steps one by one: a call made again in the same words is one row with its count, where it first stood.
            // Each call is a step of its own (kept by its id), so a file read, another read and the first read again
            // draw as two rows, as they did when the second read was folded into the first's row.
            Piece::One(k) => {
                let mut ks = vec![k];
                while let Some(Piece::One(j)) = all.get(p) {
                    ks.push(*j);
                    p += 1;
                }
                for (k, s) in merged(steps, ks) {
                    out.push(shot_step(ix, k, &s, coding, track, window, cx));
                }
                continue;
            }
            Piece::Fold(d, r) => {
                let open = (track.is)(TrackOpen::Fold(ix, r.start), cx);
                let words = super::shots::fold_words(d, r.len());
                let glyph = match d {
                    super::data::Drove::Computer => "monitor",
                    super::data::Drove::Browser => super::shots::BROWSER_GLYPH,
                };
                (fold_row(ix, r.start, "fold", glyph, words, &steps[r.clone()], open, track, window, cx), open.then_some(r))
            }
            // As T3 Code draws it: a coding run's tool steps in a row are one group row, "Ran 2
            // commands", closed until pressed. Only a press opens or closes it: a group that stood open while one of its
            // steps ran shut between steps and opened on the next, over and over while the run streamed, and the rows
            // under it jumped each time. The running step shimmers on the closed group's own row instead.
            Piece::Group(r) => {
                let open = (track.is)(TrackOpen::Fold(ix, r.start), cx);
                let group = &steps[r.clone()];
                (fold_row(ix, r.start, "group", group_glyph(group), group_words(group), group, open, track, window, cx), open.then_some(r))
            }
        };
        let Some(r) = r else {
            out.push(head);
            continue;
        };
        // A group's call repeated in the same words anywhere in it is one row with its count, where it first stood.
        let rows: Vec<AnyElement> = merged(steps, r).into_iter().map(|(k, s)| shot_step(ix, k, &s, coding, track, window, cx)).collect();
        let t = cx.theme().clone();
        out.push(div().flex().flex_col().min_w(px(0.)).child(head).child(drop_rows(rows, &t)).into_any_element());
    }
    out
}

/// How an open run's steps draw: one by one, a fold of what drove the computer or the browser, or in a coding thread
/// a group of two or more tool steps in a row (T3 Code's "Ran 2 commands"). A thought stands between the groups.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    One(usize),
    Fold(super::data::Drove, std::ops::Range<usize>),
    Group(std::ops::Range<usize>),
}

pub fn pieces(steps: &[Step], coding: bool) -> Vec<Piece> {
    use super::shots::Run;
    let mut out = Vec::new();
    let mut group: Option<std::ops::Range<usize>> = None;
    // Two calls or more make a group, one row that ran twice included.
    let close = |out: &mut Vec<Piece>, g: Option<std::ops::Range<usize>>| match g {
        Some(r) if steps[r.clone()].iter().map(calls).sum::<usize>() >= 2 => out.push(Piece::Group(r)),
        Some(r) => out.extend(r.map(Piece::One)),
        None => {}
    };
    for run in super::shots::runs(steps) {
        match run {
            Run::One(k) if coding && steps[k].glyph != THOUGHT && super::shots::drove(&steps[k]).is_none() => {
                group = Some(group.map_or(k..k + 1, |r| r.start..k + 1));
            }
            Run::One(k) => {
                close(&mut out, group.take());
                out.push(Piece::One(k));
            }
            Run::Fold(d, r) => {
                close(&mut out, group.take());
                out.push(Piece::Fold(d, r));
            }
        }
    }
    close(&mut out, group.take());
    out
}

/// A thought's glyph: the words the agent said between its steps, or its reasoning as it streams.
pub const THOUGHT: &str = "brain";

/// A group row's words, as T3 Code's: "Ran 2 commands", "Ran 2 commands, used the web 2 times, and performed 1 other
/// action".
pub fn group_words(steps: &[Step]) -> String {
    const KINDS: [(&str, &str, &str, &str); 5] =
        [("play", "ran", "command", "commands"), ("file", "read", "file", "files"), ("code", "edited", "file", "files"), ("search", "searched", "time", "times"), ("globe", "used the web", "time", "times")];
    let count = |n: usize, verb: &str, one: &str, many: &str| format!("{verb} {n} {}", if n == 1 { one } else { many });
    // In the order the run first did each.
    let mut kinds: Vec<&(&str, &str, &str, &str)> = Vec::new();
    for k in steps.iter().filter_map(|s| KINDS.iter().find(|(g, ..)| s.glyph == *g)) {
        if !kinds.contains(&k) {
            kinds.push(k);
        }
    }
    let mut parts: Vec<String> = kinds.into_iter().map(|(glyph, verb, one, many)| count(steps.iter().filter(|s| s.glyph == *glyph).map(calls).sum(), verb, one, many)).collect();
    let other = steps.iter().filter(|s| KINDS.iter().all(|(g, ..)| s.glyph != *g)).map(calls).sum();
    if other > 0 {
        parts.push(count(other, "performed", "other action", "other actions"));
    }
    let said = match parts.len() {
        0 => String::new(),
        1 => parts.remove(0),
        2 => parts.join(" and "),
        n => format!("{}, and {}", parts[..n - 1].join(", "), parts[n - 1]),
    };
    let mut c = said.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// How many calls a step's row stands for: its own and the ones in the same words it took in ([`super::data::Call::again`]).
pub fn calls(s: &Step) -> usize {
    1 + s.call.as_ref().map_or(0, |c| c.again as usize)
}

/// Whether step `b` is step `a` again: the same kind and words, and neither a thought, a step that drove the screen
/// (each keeps its own shot) nor one that opens a thread.
fn repeats(a: &Step, b: &Step) -> bool {
    let plain = |s: &Step| s.glyph != THOUGHT && s.opens.is_none() && super::shots::drove(s).is_none();
    plain(a) && plain(b) && a.glyph == b.glyph && a.text == b.text && a.failed == b.failed
}

/// The rows steps `ks` draw as: a call repeated in the same words anywhere among them is one row, where it first
/// stood, standing for all of them and running while any of them runs.
fn merged(steps: &[Step], ks: impl IntoIterator<Item = usize>) -> Vec<(usize, Step)> {
    let mut out: Vec<(usize, Step)> = Vec::new();
    for k in ks {
        let s = &steps[k];
        let hit = out.iter_mut().find(|(_, o)| repeats(o, s));
        match hit {
            Some((_, o)) => {
                let n = calls(o) + calls(s);
                o.running |= s.running;
                o.call.get_or_insert_with(Default::default).again = (n - 1) as u32;
            }
            None => out.push((k, s.clone())),
        }
    }
    out
}

/// A group row's glyph: a terminal for commands alone (T3 Code's), the steps' own glyph when they are one kind, else
/// the tool.
pub fn group_glyph(steps: &[Step]) -> &'static str {
    match steps.first().map(|s| s.glyph) {
        Some("play") if steps.iter().all(|s| s.glyph == "play") => "terminal",
        Some(g) if steps.iter().all(|s| s.glyph == g) => g,
        _ => "wrench",
    }
}

/// A fold row's chevron, after its words.
const FOLD_CHEVRON: f32 = 12.0;
/// A step row's hover wash rounds as the command rows' do.
const ROW_WASH_R: f32 = 6.0;

/// The fold row (BRAND.md 16, a step row): what it drove and how many steps, or the running step's words shimmering,
/// and a chevron that turns as it opens.
#[allow(clippy::too_many_arguments)]
fn fold_row(ix: usize, from: usize, kind: &'static str, glyph: &'static str, words: String, steps: &[Step], open: bool, track: &Track, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let sel = format!("step-{kind}-{ix}-{from}");
    let id = gpui::ElementId::Name(sel.clone().into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    // A group's row keeps its words, its count going up as its calls come, and shimmers while one of them runs (open,
    // the running row under it shimmers instead); its words never swap for each step's, so the row reads steady. A
    // fold's row says its running step.
    let said = format!("step-{kind}-words-{words}");
    let running = steps.iter().find(|s| s.running);
    let text: AnyElement = match running {
        Some(s) if kind != "group" => shimmer_text(step_said(s), STEP_WORDS, t.text3, t.text1, true, window, cx).whitespace_nowrap().overflow_hidden().text_ellipsis().into_any_element(),
        Some(_) if !open => shimmer_text(words, STEP_WORDS, t.text3, t.text1, true, window, cx).whitespace_nowrap().overflow_hidden().text_ellipsis().debug_selector(move || said).into_any_element(),
        _ => label(words, STEP_WORDS, mix(t.text3, t.text2, h)).whitespace_nowrap().overflow_hidden().text_ellipsis().debug_selector(move || said).into_any_element(),
    };
    let k = nova_kit::controls::turn_mix(gpui::ElementId::Name(format!("{sel}-turn").into()), open, window, cx);
    let act = track.act.clone();
    div()
        .id(id)
        .debug_selector(move || sel)
        .min_h(u(WORK_LINE_H))
        .min_w(px(0.))
        .mx(u(-sp_2))
        .px(u(sp_2))
        .rounded(u(ROW_WASH_R))
        .bg(mix(gpui::transparent_black(), t.hover, h))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, window, cx| act(TrackAct::Fold(ix, from, !open), window, cx))
        .flex()
        .items_center()
        .child(div().w(u(STEP_GLYPH)).flex_none().flex().justify_center().child(nova_kit::controls::state_icon(glyph, STEP_GLYPH, t.text3, window, cx)))
        .child(div().ml(u(sp_4)).flex_shrink(1.).min_w(px(0.)).child(text))
        .child(div().ml(u(WORK_GAP)).flex_none().child(nova_kit::icons::turned(icon("chevron-right", FOLD_CHEVRON, mix(t.text3, t.text2, h)), 90. * k)))
        .into_any_element()
}

/// One step's row, and its screenshot under it when it took one.
fn shot_step(ix: usize, k: usize, s: &Step, coding: bool, track: &Track, window: &mut Window, cx: &mut App) -> AnyElement {
    let row = div().debug_selector(move || format!("step-row-{ix}-{k}")).flex().flex_col().min_w(px(0.)).child(step_row(s, coding, Some((ix, k, track)), window, cx));
    match super::shots::thumb_under(ix, k, s, window, cx) {
        Some(shot) => div().flex().flex_col().min_w(px(0.)).child(row).child(shot).into_any_element(),
        None => row.into_any_element(),
    }
}

/// The children an expandable row drops down (462): a run's steps, an error's attempts and raw detail, as BRAND.md 16's
/// plain list on one rule.
fn drop_rows(children: impl IntoIterator<Item = AnyElement>, t: &Theme) -> Div {
    let mut rows = div()
        .mt(u(STEPS_TOP))
        .ml(u(STEPS_RULE_X))
        .pl(u(STEPS_IN))
        .border_l(u(1.))
        .border_color(t.hairline)
        .flex()
        .flex_col()
        // A long step widened the list past the window; each row cuts at the list's width instead.
        .min_w(px(0.))
        .gap(u(STEPS_GAP));
    for c in children {
        rows = rows.child(c);
    }
    rows
}

/// A direct thread's work is one working line (BRAND.md 9 and 10), steps closed. While the Pilot works its face leads
/// the line and moves (a Pilot thread reads like Grok's and Reason's, the Pilot moving while it
/// thinks); once the run ends the face goes and the line says how long it took. No tool tile at any stage.
#[allow(clippy::too_many_arguments)]
fn dm_work(
    ix: usize,
    duration: &SharedString,
    steps: &[Step],
    collapsed: bool,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    // The face is the turn's, on its live line; a run's row never wears one.
    let row = work_row(ix, duration, steps, collapsed, ui.coding, ui.live.is_some(), &Track::of(view), window, cx);
    match ui.live {
        Some((m, state)) if ui.pilot_chat && !ui.coding && !ui.turns => live_face_row(m, state, ix, row, view, window, cx),
        _ => row,
    }
}

/// BRAND.md 10: in its own thread a working Pilot's face leads the turn's live line and moves, as
/// Grok's and Reason's do. Pressing the face opens the Pilot's status card under it: what it is doing, and Stop.
fn live_face_row(m: Mark, state: nova_kit::MarkState, ix: usize, content: impl IntoElement, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let sv = view.clone();
    let face = div()
        .flex_none()
        .h(u(WORK_LINE_H))
        .flex()
        .items_center()
        .child(
            div()
                .id(gpui::ElementId::Name(format!("dm-thinking-face-{ix}").into()))
                .relative()
                .size(u(THINKING_FACE))
                .debug_selector(move || format!("dm-thinking-face-{ix}"))
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    if nova_kit::overlays::is_open(super::dm::ID, cx) {
                        nova_kit::overlays::close(window, cx);
                    } else {
                        super::dm::open_status(sv.clone(), window, cx);
                    }
                })
                .child(live_mark(m, state, THINKING_FACE, t.bg, window, cx))
                .child(super::dm::trigger(view.entity_id(), cx).probe()),
        );
    div().flex().items_start().gap(u(sp_4)).child(face).child(div().flex_1().min_w(px(0.)).child(content)).into_any_element()
}

/// The face that leads a working line in a Pilot thread.
/// The agent's face on its name line in a coding thread.
pub const CODING_FACE: f32 = 16.0;
pub const THINKING_FACE: f32 = 24.0;

/// BRAND.md 16: a step's icon is 16, in the colour of the words beside it.
pub const STEP_GLYPH: f32 = 16.0;

/// A step of a run (BRAND.md 16): icon 16 and words at 13 / 18 in second text, a result on the right; the running
/// step's words shimmer, with no dot.
/// The file a step read or changed, when its words end in one ("Edited src/signup/SignupForm.tsx"): the pane key that
/// opens it. A read opens the file; an edit opens its diff in Changes (T3 Code's work log, MIT, T3 Tools Inc.). A
/// command, a search and a web page name no file.
pub fn step_file(s: &Step) -> Option<String> {
    let kind = match s.glyph {
        "file" => "file",
        "code" => "diff",
        _ => return None,
    };
    let last = s.text.split_whitespace().last()?;
    let name = last.rsplit('/').next()?;
    (name.contains('.') && !name.starts_with('.') && !last.contains("://"))
        .then(|| format!("{kind}/{last}"))
}

/// A command step in plain words; its raw text waits for the row to open.
/// Words at work, shimmering in third text as a working line's do: the one place outside this file's working line
/// that a row says it works (a sub-thread's row in Details).
pub fn working_words(text: impl Into<SharedString>, role: Role, window: &mut Window, cx: &App) -> Div {
    let t = cx.theme();
    shimmer_text(text, role, t.text3, t.text1, true, window, cx)
}

/// A report's quiet "Show details" (or "Show less" once open) under its summary: the chevron and the words in third
/// text, as a run's working line reads.
fn report_more(ix: usize, open: bool, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let v = view.clone();
    let words: SharedString = if open { "Show less" } else { "Show details" }.into();
    div()
        .mt(u(sp_2))
        .flex()
        .child(working_line(format!("report-more-{ix}"), words, false, open, move |_, cx| v.update(cx, |v, cx| v.toggle_report(ix, cx)), window, cx))
        .into_any_element()
}

/// The step a Pilot's `await` on a sub-thread lands as (`seq-providers`' label for `mcp__seq__await`).
pub const AWAITED: &str = "Waited for a thread";

/// "Waiting on a sub-thread" must not stay with the report already below it (230r): a Pilot's wait on a sub-thread
/// is over once another Pilot's report is in its turn. Whether anything changed.
pub fn settle_waits(items: &mut [Item]) -> bool {
    let waits = |i: &Item| match i {
        Item::Message { work: Some(w), .. } => w.steps.iter().any(|s| s.running && s.text.as_ref() == AWAITED),
        Item::Activity { steps, .. } => steps.iter().any(|s| s.running && s.text.as_ref() == AWAITED),
        _ => false,
    };
    let mut changed = false;
    for ix in 0..items.len() {
        if !waits(&items[ix]) {
            continue;
        }
        let turn_end = (ix + 1..items.len()).find(|&k| matches!(items[k], Item::Message { who: Who::Person { .. }, .. } | Item::Bubble { .. })).unwrap_or(items.len());
        // A sub-thread on the tree is the work waited on, not its report.
        if !(ix + 1..turn_end).any(|k| nested(items, k) && !matches!(items[k], Item::Session { .. })) {
            continue;
        }
        let steps = match &mut items[ix] {
            Item::Message { work: Some(w), .. } => &mut w.steps,
            Item::Activity { steps, .. } => steps,
            _ => continue,
        };
        for s in steps.iter_mut().filter(|s| s.running && s.text.as_ref() == AWAITED) {
            s.running = false;
            changed = true;
        }
    }
    changed
}

/// A report back's first paragraph when more follows it (a wall of text reads worse than a
/// clean explanation): the summary it leads with; the rest folds behind Show details. `None` for one paragraph.
pub fn report_summary(body: &[Span]) -> Option<Vec<Span>> {
    let mut out = Vec::new();
    for (i, s) in body.iter().enumerate() {
        let Span::Text(x) = s else {
            out.push(s.clone());
            continue;
        };
        let lead = x.trim_start_matches('\n');
        let skipped = x.len() - lead.len();
        if let Some(at) = lead.find("\n\n") {
            let rest_here = &lead[at..];
            let more = !rest_here.trim().is_empty() || body[i + 1..].iter().any(|r| match r {
                Span::Text(t) => !t.trim().is_empty(),
                Span::Mention { .. } => true,
            });
            if !more {
                return None;
            }
            let head = x[..skipped + at].trim_end().to_string();
            if !head.is_empty() {
                out.push(Span::Text(head.into()));
            }
            return (!out.is_empty()).then_some(out);
        }
        out.push(s.clone());
    }
    None
}

pub fn step_said(s: &Step) -> SharedString {
    // The wait must not read as stopped: the Pilot's wait on a
    // sub-thread says so in the present while it lasts.
    if s.text.as_ref() == AWAITED {
        return if s.running { "Waiting on a sub-thread" } else { "Waited for a sub-thread" }.into();
    }
    // A tool load says how many, also as stored before `seq-providers` counted ("Loaded tools select:a,b").
    if let Some(n) = tools_loaded(&s.text) {
        return format!("Loaded {n} tool{}", if n == 1 { "" } else { "s" }).into();
    }
    // A tool's raw name ("plugin_management.search_plugins in codex_apps") reads as
    // words; the raw name shows once the row is opened.
    if let Some(tool) = s.text.strip_prefix("Used ").map(|r| r.split(" in ").next().unwrap_or(r)) {
        if tool.contains(['_', '.']) && !tool.contains(char::is_whitespace) {
            let words = tool.rsplit('.').next().unwrap_or(tool).replace(['_', '-'], " ");
            return format!("Used {}", words.trim()).into();
        }
    }
    // A Gmail, Drive or Calendar call through an agent (`seq-providers` words it "Searched Gmail for ... through Claude")
    // says what it is doing while it runs, as a command does.
    let service = [" Gmail", " Google Drive", " Google Calendar"].iter().any(|n| s.text.contains(n)) && s.text.contains(" through ");
    if s.running && service {
        const DOING: [(&str, &str); 8] = [("Searched ", "Searching "), ("Listed ", "Listing "), ("Read ", "Reading "), ("Got ", "Getting "), ("Sent ", "Sending "), ("Created ", "Creating "), ("Updated ", "Updating "), ("Used ", "Using ")];
        if let Some((done, doing)) = DOING.iter().find(|(done, _)| s.text.starts_with(done)) {
            return format!("{doing}{}", &s.text[done.len()..]).into();
        }
    }
    let Some(cmd) = (s.glyph == "play").then(|| s.text.strip_prefix("Ran ")).flatten() else {
        return s.text.clone();
    };
    let (done, doing) = match command_kind(cmd) {
        Some(CommandKind::List) => ("Listed the folder", "Listing the folder"),
        Some(CommandKind::Read) => ("Read a file", "Reading a file"),
        Some(CommandKind::Search) => ("Searched the code", "Searching the code"),
        None => ("Ran a command", "Running a command"),
    };
    if s.running { doing } else { done }.into()
}

/// How many tools a "Loaded" step names: "Loaded 3 tools a, b, c" or the older "Loaded tools select:a,b,c".
fn tools_loaded(text: &str) -> Option<usize> {
    if let Some(list) = text.strip_prefix("Loaded tools select:") {
        return Some(list.split(',').filter(|n| !n.trim().is_empty()).count());
    }
    let rest = text.strip_prefix("Loaded ")?;
    let (n, rest) = rest.split_once(' ')?;
    (rest.starts_with("tool ") || rest.starts_with("tools ") || rest == "tool" || rest == "tools").then(|| n.parse().ok()).flatten()
}

#[derive(Clone, Copy, PartialEq)]
enum CommandKind {
    List,
    Read,
    Search,
}

/// What a shell command certainly did. Anything that may write (a redirect, `sed -i`, `find -delete`, a pipe into
/// another program) or that it cannot read for sure is None: a write named as a read would lie.
fn command_kind(cmd: &str) -> Option<CommandKind> {
    if cmd.trim().contains('\n') || cmd.contains(['>', '<', '`', '$']) {
        return None;
    }
    let program = |w: &str| -> String {
        let w = w.rsplit(['/', '\\']).next().unwrap_or(w);
        w.strip_suffix(".exe").unwrap_or(w).to_ascii_lowercase()
    };
    let mut kind = None;
    for part in cmd.split("&&").flat_map(|c| c.split(';')) {
        let mut pipe = part.split('|');
        let words: Vec<&str> = pipe.next()?.split_whitespace().collect();
        let Some(first) = words.first() else { continue };
        let args = &words[1..];
        let has = |flags: &[&str]| args.iter().any(|a| flags.iter().any(|f| a.starts_with(f)));
        let k = match program(first).as_str() {
            "cd" | "pwd" | "echo" | "true" if pipe.next().is_none() => continue,
            "ls" | "du" => CommandKind::List,
            "tree" if !has(&["-o"]) => CommandKind::List,
            "find" if !has(&["-delete", "-exec", "-ok", "-fprint", "-fls"]) => CommandKind::List,
            "fd" if !has(&["-x", "-X", "--exec"]) => CommandKind::List,
            "cat" | "head" | "tail" | "bat" | "wc" | "nl" => CommandKind::Read,
            "sed" if args.first() == Some(&"-n")
                && args.get(1).is_some_and(|s| s.trim_matches('\'').trim_end_matches('p').chars().all(|c| c.is_ascii_digit() || c == ','))
                && !has(&["-i", "--in-place"]) =>
            {
                CommandKind::Read
            }
            "grep" | "rg" | "ag" | "ack" => CommandKind::Search,
            _ => return None,
        };
        for filter in pipe {
            let f = program(filter.split_whitespace().next()?);
            if !matches!(f.as_str(), "head" | "tail" | "wc" | "grep" | "rg" | "cut") {
                return None;
            }
        }
        if kind.is_some_and(|was| was != k) {
            return None;
        }
        kind = Some(k);
    }
    kind
}

/// A command's whole text as its opened row shows it: at most [`STEP_TIP_LINES`] lines, then how many more.
fn step_full(text: &str) -> SharedString {
    let lines: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    let more = lines.len().saturating_sub(STEP_TIP_LINES);
    let mut full = lines[..lines.len().min(STEP_TIP_LINES)].join("\n");
    if more > 0 {
        full.push_str(&format!("\n+{more} more lines"));
    }
    full.into()
}

/// The most lines of a long step's full text its tooltip holds.
const STEP_TIP_LINES: usize = 12;

/// A step's words on its one line: its first non-blank line, and when it had more, the first [`STEP_TIP_LINES`] of them
/// for a tooltip.
fn step_line(text: &SharedString) -> (SharedString, Option<SharedString>) {
    if !text.contains('\n') {
        return (text.clone(), None);
    }
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.next().unwrap_or_default().to_string();
    let rest: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    if rest.len() < 2 {
        return (first.into(), None);
    }
    let more = rest.len().saturating_sub(STEP_TIP_LINES);
    let mut tip = rest[..rest.len().min(STEP_TIP_LINES)].join("\n");
    if more > 0 {
        tip.push_str(&format!("\n+{more} more lines"));
    }
    (first.into(), Some(tip.into()))
}

/// A step row's glyph and words inks: (glyph, words). Contract change (one set tone; was 462's error ink on
/// the whole row): every row's words are one calm ink, and a failure shows only in its glyph's muted tint.
pub fn step_ink(failed: bool, t: &Theme) -> (gpui::Hsla, gpui::Hsla) {
    let glyph = if failed { mix(t.text3, t.bad, 0.45) } else { t.text3 };
    (glyph, t.text3)
}

/// `at`: in a coding thread, the item, the step's place in it and the thread's view, so a step that names a file
/// opens it in the pane beside the chat (T3 Code, Cursor: the work is the way to the file).
fn step_row(
    s: &Step,
    coding: bool,
    at: Option<(usize, usize, &Track)>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    // As T3 Code draws it: in a coding thread a thought is its own row: streaming, it reads whole as
    // it comes; once said, one line with a chevron that opens it whole.
    if let (Some((ix, k, track)), true) = (at, coding && s.glyph == THOUGHT) {
        return thought_row(ix, k, s, track, window, cx);
    }
    // A command reads as its plain words; a press on its row shows the command itself under it, whole and wrapping.
    if let (Some((ix, k, track)), true) = (at, step_said(s) != s.text) {
        let id = gpui::ElementId::Name(format!("step-press-{ix}-{k}").into());
        let hs = hover_state(id.clone(), window, cx);
        let h = hover_mix(&hs, window, cx);
        let open = (track.is)(TrackOpen::Command(ix, k), cx);
        let act = track.act.clone();
        let row = div()
            .id(id)
            .debug_selector(move || format!("step-press-{ix}-{k}"))
            .min_w(px(0.))
            .mx(u(-sp_2))
            .px(u(sp_2))
            .rounded(u(6.))
            .bg(mix(gpui::transparent_black(), t.hover, h))
            .cursor_pointer()
            .on_hover(fade_listener(hs))
            .on_click(move |_, window, cx| act(TrackAct::Command(ix, k), window, cx))
            .flex()
            .items_center()
            .child(div().flex_1().min_w(px(0.)).child(step_row(s, coding, None, window, cx)))
            // A coding thread's command row ends in the chevron that opens it whole (T3 Code, his 03).
            .children(coding.then(|| row_chevron(format!("step-press-{ix}-{k}"), open, h, window, cx)));
        let cmd = open.then(|| {
            div()
                .debug_selector(move || format!("step-cmd-{ix}-{k}"))
                .mt(u(sp_2))
                .ml(u(STEP_GLYPH + sp_4))
                .min_w(px(0.))
                .overflow_hidden()
                .child(label(step_full(s.text.strip_prefix("Ran ").unwrap_or(&s.text)), Role::MONO, t.text2).whitespace_normal())
        });
        return div().flex().flex_col().min_w(px(0.)).child(row).children(cmd).into_any_element();
    }
    // A step that names a file, or opened a thread, is a row you press: it opens that in Nova.
    let go = coding.then(|| step_file(s)).flatten().map(Ok).or(s.opens.map(Err));
    if let (Some((ix, k, track)), Some(go)) = (at, go) {
        let id = gpui::ElementId::Name(format!("step-open-{ix}-{k}").into());
        let hs = hover_state(id.clone(), window, cx);
        let h = hover_mix(&hs, window, cx);
        let act = track.act.clone();
        return div()
            .id(id)
            .debug_selector({
                let k = s.text.clone();
                move || format!("step-open-{k}")
            })
            .mx(u(-sp_2))
            .px(u(sp_2))
            .rounded(u(6.))
            .bg(mix(gpui::transparent_black(), t.hover, h))
            .cursor_pointer()
            .on_hover(fade_listener(hs))
            .on_click(move |_, window, cx| act(TrackAct::Open(go.clone()), window, cx))
            .child(step_row(s, coding, None, window, cx))
            .into_any_element();
    }
    // As T3 Code draws it: a coding thread's command row is the command itself on one line, in mono
    // with the terminal glyph (BRAND 9: commands in mono); its chevron opens it whole.
    let command = (coding && s.glyph == "play").then(|| s.text.strip_prefix("Ran ")).flatten().map(|c| SharedString::from(c.to_string()));
    let said = if command.is_some() { Role::MONO } else { STEP_WORDS };
    let (glyph_ink, words_ink) = step_ink(s.failed, &t);
    let spent = s.call.as_ref().filter(|_| s.failed).and_then(|c| Some((c.id.clone(), c.out_of_credits.clone()?)));
    let glyph = match command {
        Some(_) => nova_kit::controls::state_icon("terminal", STEP_GLYPH, glyph_ink, window, cx),
        None => nova_kit::controls::state_icon(s.glyph, STEP_GLYPH, glyph_ink, window, cx),
    };
    // A step is one line (a whole HTML heredoc once drew over the messages below its one-line row):
    // a command that holds newlines shows its first line, the rest in the tooltip, never a wall.
    let mono = command.is_some().then(|| format!("step-mono-{}", s.text));
    let (words, rest) = match (command, step_said(s)) {
        (Some(cmd), _) => (step_line(&cmd).0, None),
        (None, w) if w != s.text => (w, None),
        (None, _) => step_line(&s.text),
    };
    let text: AnyElement = if s.running {
        shimmer_text(words, said, t.text3, t.text1, true, window, cx)
            .whitespace_nowrap()
            .overflow_hidden()
            .text_ellipsis()
            .into_any_element()
    } else {
        label(words, said, words_ink)
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .debug_selector({
            let k = s.text.clone();
            move || format!("step-words-{k}")
        })
        .into_any_element()
    };
    let text = match mono {
        Some(sel) => div().min_w(px(0.)).debug_selector(move || sel).child(text).into_any_element(),
        None => text,
    };
    let text = match rest {
        Some(full) => div()
            .id(gpui::ElementId::Name(format!("step-full-{}", {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                s.text.hash(&mut h);
                h.finish()
            }).into()))
            .min_w(px(0.))
            .tooltip(nova_kit::overlays::Tooltip::text(full))
            .child(text)
            .into_any_element(),
        None => text,
    };
    // A long step (a command, a path) ends with an ellipsis before the meta column.
    let row = div()
        .h(u(WORK_LINE_H))
        .min_w(px(0.))
        .flex()
        .items_center()
        .child(
            div()
                .w(u(STEP_GLYPH))
                .flex_none()
                .flex()
                .justify_center()
                .debug_selector({
                    let k = s.text.clone();
                    move || format!("step-glyph-{k}")
                })
                .child(glyph),
        )
        .child(div().ml(u(8.)).flex_shrink(1.).min_w(px(0.)).child(text))
        // A row that stands for a call repeated in the same words says how many ran.
        .children((calls(s) > 1).then(|| {
            let sel = format!("step-times-{}-{}", s.text, calls(s));
            label(format!("\u{00d7}{}", calls(s)), Role::META, t.text3).ml(u(sp_2)).debug_selector(move || sel)
        }))
        .child(div().flex_1())
        .children(s.meta.clone().filter(|_| spent.is_none()).map(|m| label(m, Role::META, t.text3).ml(u(8.))));
    match spent {
        Some((id, said)) => div().flex().flex_col().min_w(px(0.)).child(row).child(credits_end(id, said, &t)).into_any_element(),
        None => row.into_any_element(),
    }
}

/// A step the credits stopped (call `id`), on its own line under the step's words: the sentence that says until when
/// (`said`, whole, wrapping in a narrow window: the chat column at the narrowest window is narrower than it), then its
/// one action, a quiet link with the open arrow, to Settings, Tools, where the Web search row offers what ends it.
fn credits_end(id: SharedString, said: SharedString, t: &Theme) -> Div {
    let at = id.clone();
    let words = said.clone();
    let words = label(said, Role::META, t.text3).whitespace_normal().debug_selector(move || format!("step-credits-words-{words}"));
    let words = div().min_w(px(0.)).max_w_full().debug_selector(move || format!("step-credits-{at}")).child(words);
    let open = Button::quiet_text(gpui::ElementId::Name(format!("step-credits-open-{id}").into()), "Web search settings").arrow().on_click(|_, w, cx| {
        cx.stop_propagation();
        crate::pages::surfaces::go(nova_shell::Route::SettingsPage("tools".into()), w, cx)
    });
    let open = div().flex_none().debug_selector(move || format!("step-credits-open-{id}")).child(open);
    div().ml(u(STEP_GLYPH + 8.)).mt(u(sp_2)).min_w(px(0.)).flex().flex_wrap().items_center().gap_x(u(sp_7)).child(words).child(open)
}

/// A row's chevron at its right end, turning down as the row opens.
fn row_chevron(id: String, open: bool, h: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let k = nova_kit::controls::turn_mix(gpui::ElementId::Name(format!("{id}-turn").into()), open, window, cx);
    div().ml(u(WORK_GAP)).flex_none().child(nova_kit::icons::turned(icon("chevron-right", FOLD_CHEVRON, mix(t.text3, t.text2, h)), 90. * k)).into_any_element()
}

/// A coding run's thought (as T3 Code draws it), a step row like the rest: the brain, then its words on that row in
/// the steps' text. While the agent still reasons the row shows its newest words on [`THOUGHT_LINES`], the oldest
/// going over the top; said, it is one line cut with an ellipsis. Either way its chevron opens it whole in place.
fn thought_row(ix: usize, k: usize, s: &Step, track: &Track, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let sel = format!("step-thought-{ix}-{k}");
    let id = gpui::ElementId::Name(sel.clone().into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let open = (track.is)(TrackOpen::Command(ix, k), cx);
    let act = track.act.clone();
    let ink = mix(t.text3, t.text2, h);
    let glyph = div()
        .debug_selector(move || format!("step-thought-glyph-{ix}-{k}"))
        .w(u(STEP_GLYPH))
        .h(u(WORK_LINE_H))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(nova_kit::controls::state_icon(THOUGHT, STEP_GLYPH, t.text3, window, cx));
    let words: AnyElement = match (open, s.running) {
        (true, _) => label(s.text.clone(), STEP_WORDS, ink)
            .whitespace_normal()
            .debug_selector(move || format!("step-thought-whole-{ix}-{k}"))
            .into_any_element(),
        // The text sits at the foot of a box one line high, so the newest words show and the oldest wrap out over
        // its top, a whole line at a time.
        (false, true) => div()
            .max_h(u(THOUGHT_LINES * WORK_LINE_H))
            .overflow_hidden()
            .flex()
            .flex_col()
            .justify_end()
            .child(
                label(s.text.clone(), STEP_WORDS, ink)
                    .flex_none()
                    .whitespace_normal()
                    .debug_selector(move || format!("step-thought-words-{ix}-{k}")),
            )
            .into_any_element(),
        (false, false) => label(step_line(&s.text).0, STEP_WORDS, ink).whitespace_nowrap().overflow_hidden().text_ellipsis().into_any_element(),
    };
    div()
        .id(id)
        .debug_selector(move || sel)
        .min_w(px(0.))
        .mx(u(-sp_2))
        .px(u(sp_2))
        .rounded(u(ROW_WASH_R))
        .bg(mix(gpui::transparent_black(), t.hover, h))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, window, cx| act(TrackAct::Command(ix, k), window, cx))
        .flex()
        .items_start()
        .child(glyph)
        .child(div().debug_selector(move || format!("step-thought-text-{ix}-{k}")).ml(u(8.)).flex_1().min_w(px(0.)).child(words))
        .child(div().h(u(WORK_LINE_H)).flex().items_center().child(row_chevron(format!("step-thought-{ix}-{k}"), open, h, window, cx)))
        .into_any_element()
}

/// The lines a streaming thought shows in its row, its oldest words going over the top: one, the line it keeps once
/// said. It grew to three while it streamed and dropped to one when the next step came, so every row under it jumped.
pub const THOUGHT_LINES: f32 = 1.0;

#[allow(clippy::too_many_arguments)]
fn activity(
    m: Mark,
    verb: &SharedString,
    duration: &SharedString,
    steps: &[Step],
    closing: Option<&(SharedString, Option<DocChip>)>,
    collapsed: bool,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let ix = ui.ix;
    if ui.nested && collapsed {
        let said: SharedString = closing
            .map(|(text, _)| text.clone())
            .unwrap_or_else(|| verb.clone());
        let chip = closing
            .and_then(|(_, c)| c.as_ref())
            .filter(|_| !ui.reported);
        let running = steps.iter().find(|s| s.running).map(|s| s.text.clone());
        return peer_line(ui, m, said, running, chip, view, window, cx);
    }
    // A coding thread's work is its working line alone: no Pilot face or name line (DECISIONS, the four surfaces).
    if (ui.coding || ui.turns) && !ui.nested {
        return work_row(ix, duration, steps, !ui.run_open(collapsed), ui.coding, ui.live.is_some(), &Track::of(view), window, cx);
    }
    // One message from the Pilot: its name and what it did, its own work row, then its words.
    let (size, col) = if ui.nested { (20., 31.) } else { (32., 47.) };
    let name_row = div()
        .h(u(sp_10))
        .flex()
        .items_center()
        .child(label(m.name(), Role::NAME, t.text1))
        .child(label(verb.clone(), Role::BODY, t.text3).ml(u(8.)));
    let mut content = div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .child(name_row);
    content = content.child(div().mt(u(sp_2)).min_w(px(0.)).child(work_row(
        ix,
        duration,
        steps,
        !ui.run_open(collapsed),
        ui.coding,
        ui.live.is_some(),
        &Track::of(view),
        window,
        cx,
    )));
    if let Some((text, chip)) = closing {
        content = content.child(
            div()
                .mt(u(2.))
                .min_h(u(if chip.is_some() {
                    ACTIVITY_CHIP_H
                } else {
                    ACTIVITY_LINE_H
                }))
                .flex()
                .flex_wrap()
                .items_center()
                .child(label(text.clone(), Role::MESSAGE, t.text1))
                .children(chip.as_ref().map(|c| {
                    div()
                        .ml(u(sp_5))
                        .relative()
                        .child(doc_chip(
                            format!("act-chip-{ix}"),
                            c,
                            view,
                            Some((9, ix)),
                            window,
                            cx,
                        ))
                        .child(probe(&ui.anchors, (9, ix)))
                })),
        );
    }
    let live = steps.iter().any(|s| s.running);
    div()
        .flex()
        .child(
            div()
                .w(u(col))
                .flex_none()
                .child(face_of(m, size, live, window, cx)),
        )
        .child(content)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)] // a builder call site; a params struct would be built once and dropped
/// The other person's message in a direct thread: a bubble on the left under their face.
/// A bubble inside a run (Instagram and X DMs): past the run's first, the corner on the sender's side at the top is the
/// 6 px one too, so the bubbles of one run read as joined.
pub fn joined(d: Div, mine: bool, head: bool) -> Div {
    match (head, mine) {
        (true, _) => d,
        (false, true) => d.rounded_tr(u(BUBBLE_TAIL_R)),
        (false, false) => d.rounded_tl(u(BUBBLE_TAIL_R)),
    }
}

#[allow(clippy::too_many_arguments)]
fn peer_bubble(
    name: &SharedString,
    initials: &SharedString,
    fill: u32,
    body: &[Span],
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let ix = ui.ix;
    let text: String = body
        .iter()
        .map(|s| match s {
            Span::Text(x) => x.to_string(),
            Span::Mention { name, .. } => format!("@{name}"),
        })
        .collect();
    let bubble = fits(joined(bubble_box(false), false, ui.head), &text, window);
    let words: AnyElement = match super::refs::has_refs(body) || super::refs::inline_mention(body) {
        true => super::refs::flow(ix, body, view, window, cx),
        false => body_text(SharedString::from(text), &t).into_any_element(),
    };
    let bubble = bubble
        .bg(dm_ink(&t).pilot)
        .px(u(BUBBLE_PAD_X))
        .py(u(BUBBLE_PAD_Y))
        .child(wraps(words))
        .into_any_element();
    // A one-on-one thread has one other face: the person's messages are grey bubbles, their disc beside the last of
    // each run (Instagram and X DMs); the others keep its column.
    div()
        .flex()
        .items_end()
        .gap(u(8.))
        .child(div().flex_none().w(u(28.)).when(ui.tail, |d| {
            d.child(nova_kit::marks::person_disc(initials.clone(), fill, 28., format!("bubble-mark-{ix}")))
        }))
        .child(if ui.group { named(name.clone(), None, bubble, ui, &t) } else { bubble })
        .into_any_element()
}

/// A face beside a bubble in a direct thread: the person's disc in a one-on-one, a peer Pilot's mark in another's chat.
const PEER_FACE: f32 = 28.0;

/// A watched talk's bubble, kept clean: the run's first carries one line over it, the
/// Pilot's face then its name, so the face sits at the top of its run and every bubble starts on the column's edge.
fn run_head(m: Mark, bubble: AnyElement, ui: &ItemUi, t: &Theme) -> AnyElement {
    if !ui.head {
        return bubble;
    }
    let ix = ui.ix;
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .mb(u(sp_3))
                .flex()
                .items_center()
                .gap(u(sp_3))
                .child(div().flex_none().debug_selector(move || format!("watch-face-{ix}")).child(mark_on(m, RUN_FACE, t.bg, t)))
                .child(label(m.name().to_string(), Role::META, t.text2).debug_selector(move || format!("watch-name-{ix}"))),
        )
        .child(bubble)
        .into_any_element()
}

/// The face on a watched talk's run line.
pub const RUN_FACE: f32 = 20.0;

/// A group's bubble: its sender's name over the first of their run (the values 394 drew it with).
fn named(name: SharedString, pilot: Option<Mark>, bubble: AnyElement, ui: &ItemUi, t: &Theme) -> AnyElement {
    if !ui.head {
        return bubble;
    }
    let ix = ui.ix;
    let name = label(name, Role::META, t.text3).debug_selector(move || format!("group-name-{ix}"));
    div()
        .flex()
        .flex_col()
        .child(div().ml(u(16.)).mb(u(sp_2)).flex().child(opens_own_chat(name, pilot, ui)))
        .child(bubble)
        .into_any_element()
}

/// The route key of a Pilot's own chat: its teammate id on the person's data, a sample Pilot's name in a scene. A
/// coding agent has none.
pub fn own_chat(m: Mark) -> Option<String> {
    match m {
        Mark::Pilot(_) => nova_kit::icons::pilot_id(m).filter(|k| !k.starts_with("agent:")),
        m => Some(m.name().to_string()),
    }
}

fn pilot_of(who: &Who) -> Option<Mark> {
    match who {
        Who::Pilot(m) => Some(*m),
        Who::Person { .. } => None,
    }
}

/// Under a Pilot's report in a room, one card per coding thread its run handed work to, in the doc chip's look: the
/// agent's face, the thread's title, then its model, +N -N and PR when it opened one. A click opens the coding thread.
fn coding_cards(ui: &ItemUi, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if !ui.room || ui.coding_rows.is_empty() {
        return None;
    }
    let t = cx.theme().clone();
    let mut cards = vec![];
    for (k, c) in ui.coding_rows.iter().enumerate() {
        let thread = c.id;
        // The kit's one attachment card: the agent's logo on its tile, the thread's title, then its model,
        // its lines changed and its PR on the line under it ("Sonnet 5.5, +3 -1, PR").
        let mut meta: Vec<String> = vec![];
        if !c.model.is_empty() {
            meta.push(c.model.clone());
        }
        if c.plus + c.minus > 0 {
            meta.push(format!("+{} -{}", c.plus, c.minus));
        }
        if c.pr.is_some() {
            meta.push("PR".into());
        }
        let glyph = nova_kit::catalog::Provider::parse(&c.agent).map_or("code", |p| p.icon());
        let a = nova_kit::controls::Attachment { glyph, name: c.title.clone().into(), meta: meta.join(", ").into(), thumb: None, grid: false };
        let card = nova_kit::controls::attachment(format!("coding-card-{}-{k}", ui.ix), &a, dm_ink(&t).pilot, window, cx).on_click(move |_, window, cx| {
            // As its row in the sidebar opens it: under the Pilot's own chat it started from.
            if let Some(api) = nova_data::api(cx) {
                let parent = super::real::ui_read(&api, |s| s.thread(thread).ok().flatten().and_then(|t| t.parent_id));
                let route = match parent {
                    Some(p) => nova_shell::Route::Thread(crate::real::thread_key(p).into(), crate::real::thread_key(thread).into()),
                    None => crate::real::route_of(&api, thread),
                };
                nova_shell::navigate(route, window, cx);
            }
        });
        cards.push((false, card.into_any_element()));
    }
    Some(nova_kit::controls::attachment::arrange(format!("coding-{}", ui.ix), cards).into_any_element())
}

/// A Pilot's name over its report in a room: its run lives in its own chat, and the name opens it.
fn opens_own_chat(name: Div, pilot: Option<Mark>, ui: &ItemUi) -> AnyElement {
    opens_own_chat_as(format!("pilot-chat-{}", ui.ix), name.into_any_element(), pilot, ui)
}

/// The name or face over a Pilot's report in a room, under `sel`: a press opens its own chat at the report's run
/// ([`super::view::Landing`]), where the run is; the room shows no "Worked for" line of its own (a channel
/// shows no work).
fn opens_own_chat_as(sel: String, el: AnyElement, pilot: Option<Mark>, ui: &ItemUi) -> AnyElement {
    let key = pilot.filter(|_| ui.room && !ui.nested).and_then(own_chat);
    let Some(key) = key else { return el };
    let run = ui.own_run;
    // A wrapper, so the name keeps its own selector ("group-name-3") under this one.
    div()
        .id(gpui::ElementId::Name(sel.clone().into()))
        .debug_selector(move || sel.clone())
        .cursor_pointer()
        .hover(|s| s.underline())
        .on_click(move |_, window, cx| {
            if let Some(run) = run {
                cx.set_global(super::view::Landing { thread: run.thread, from: run.from });
            }
            nova_shell::navigate(nova_shell::Route::Dm(key.clone().into()), window, cx)
        })
        .child(el)
        .into_any_element()
}

/// An agent's face: a plain agent's real logo (the kit's brand helper), else its mark.
pub fn agent_face(
    m: Mark,
    agent: Option<&SharedString>,
    size: f32,
    surface: Hsla,
    t: &Theme,
) -> AnyElement {
    if let Some(l) = agent.and_then(|a| nova_kit::logos::logo(a, size - 2., t)) {
        return l.into_any_element();
    }
    match agent.and_then(|a| nova_kit::catalog::Provider::parse(a)) {
        Some(p) => nova_kit::catalog::provider_icon(p, size - 2., t).into_any_element(),
        None => mark_on(m, size, surface, t),
    }
}

/// "Seen" under the last bubble the person read, on that bubble's side, as in Grok Bot's DM.
/// /status (the old app's StatusCard): a quiet card in the column, one row per fact, the label in text 3.
fn status_card(rows: &[(SharedString, SharedString)], dm: bool, cx: &App) -> AnyElement {
    let t = cx.theme().clone();
    let mut card = div()
        .id("status-card")
        .debug_selector(|| "status-card".into())
        .w_full()
        .max_w(u(SHOWN_W))
        .ml(u(card_x(dm)))
        .p(u(CARD_PAD))
        .rounded(u(CARD_RADIUS))
        .border(hair(CARD_HAIR))
        .border_color(t.border_card)
        .flex()
        .flex_col();
    for (k, v) in rows {
        card = card.child(
            div()
                .min_h(u(STATUS_ROW_H))
                .flex()
                .items_center()
                .child(
                    div()
                        .w(u(92.))
                        .flex_none()
                        .child(label(k.clone(), Role::META, t.text3)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(gpui::px(0.))
                        .overflow_hidden()
                        .child(label(v.clone(), Role::SECONDARY, t.text1)),
                ),
        );
    }
    card.into_any_element()
}

/// Nova MCP slice 3: a ticket a Pilot opened, in the card language: the grid glyph and its title, the body, then
/// its status as a pill tag and its owner.
fn ticket_card(
    title: &SharedString,
    body: &SharedString,
    status: &SharedString,
    cx: &App,
) -> AnyElement {
    let t = cx.theme().clone();
    let mut s = status.to_string();
    if let Some(c) = s.get_mut(0..1) {
        c.make_ascii_uppercase();
    }
    nova_kit::controls::card::frame(cx)
        .id("ticket-card")
        .debug_selector(|| "ticket-card".into())
        .w(u(520.))
        .ml(u(TEXT_X))
        .pb(u(sp_6))
        .child(nova_kit::controls::card::title(
            Some("grid-2x2"),
            title.clone(),
            cx,
        ))
        .children((!body.trim().is_empty()).then(|| {
            div().px(u(nova_kit::controls::card::PAD)).child(
                label(body.clone(), Role::SECONDARY, t.text2)
                    .id("ticket-body")
                    .debug_selector(|| "ticket-body".into())
                    .flex_shrink(1.)
                    .whitespace_normal()
                    .line_height(u(20.))
                    .line_clamp(2)
                    .text_ellipsis(),
            )
        }))
        // The status in plain words, no pill; the owner is the Pilot whose post this is, named above.
        .child(
            div()
                .px(u(nova_kit::controls::card::PAD))
                .pt(u(sp_5))
                .flex()
                .child(label(s, Role::META, t.text3).debug_selector(|| "ticket-status".into())),
        )
        .into_any_element()
}

/// T54: a call the CLI refused, as one plain card: what, why, and "Allow in Settings" to the page that allows it.
fn denied_card(
    what: &SharedString,
    why: &SharedString,
    link: &SharedString,
    dm: bool, cx: &App,
) -> AnyElement {
    let t = cx.theme().clone();
    let slug = link.clone();
    div()
        .id("denied-card")
        .debug_selector(|| "denied-card".into())
        .w_full()
        .max_w(u(SHOWN_W))
        .ml(u(card_x(dm)))
        .p(u(CARD_PAD))
        .rounded(u(CARD_RADIUS))
        .border(hair(CARD_HAIR))
        .border_color(t.border_card)
        .flex()
        .flex_col()
        .gap(u(4.))
        .child(nova_kit::controls::card::title_detail(
            div()
                .flex()
                .items_center()
                .gap(u(8.))
                .child(icon("shield", 14., t.text2))
                .child(label(format!("Denied: {what}"), Role::SECONDARY, t.text1)),
            Some(label(why.clone(), Role::META, t.text3)),
        ))
        .child(div().pt(u(sp_3)).child(
            card_action("denied-allow", "Allow in Settings").on_click(
                move |_, window, cx| {
                    crate::pages::surfaces::go(
                        nova_shell::Route::SettingsPage(slug.clone()),
                        window,
                        cx,
                    )
                },
            ),
        ))
        .into_any_element()
}

/// A connector call whose server wants a sign-in: one card with the connector's name and a Connect that starts the
/// row's own sign-in (`connector_sign_in` opens the browser; each step redraws the card's line, Connected clears it).
/// The frame every card in a thread shares (docs/genui-plan.md slice 2): the kit card's corners, inset and hairline.
const CARD_RADIUS: f32 = nova_kit::controls::card::RADIUS;
const CARD_PAD: f32 = nova_kit::controls::card::PAD;
const CARD_HAIR: f32 = 0.5;
/// Where a card starts: under the bubbles in a direct message, at the text indent beside a face elsewhere.
pub(super) fn card_x(dm: bool) -> f32 {
    if dm {
        0.
    } else {
        TEXT_X
    }
}

/// A shown card's width in the chat: wide enough for a chart or a table, inside the text column.
const SHOWN_W: f32 = 560.;
/// A pop-up decision card's width in the chat and dock: compact enough to read as one ask, centred over the box.
pub const POPUP_CARD_W: f32 = 520.0;

/// A card a Pilot showed, framed like the chat's other cards; its body is the Page block of that kind, or an
/// interactive Settings Gen-UI card for `kind == "setting"`. A block that draws its own frame gets no second one
/// (BRAND: never a box inside a box).
fn shown_card(
    ix: usize,
    kind: &SharedString,
    data: &nova_data::serde_json::Value,
    dm: bool,
    view: &gpui::WeakEntity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if kind.as_ref() == "setting" {
        return setting_card(ix, data, dm, window, cx);
    }
    let t = cx.theme().clone();
    let Some(body) = crate::pages::surfaces::doc::card(kind, data, Some(view.clone()), cx) else {
        return div().into_any_element();
    };
    let action = shown_action(ix, data, view).map(|b| div().mt(u(sp_4)).child(b));
    let card = div()
        .id(gpui::ElementId::Name(format!("shown-card-{ix}").into()))
        .debug_selector(move || format!("shown-card-{ix}"))
        .w_full()
        .max_w(u(SHOWN_W))
        .ml(u(card_x(dm)));
    if crate::pages::surfaces::doc::frames_itself(kind) {
        return card.child(body).children(action).into_any_element();
    }
    card.p(u(CARD_PAD))
        .rounded(u(CARD_RADIUS))
        .border(hair(CARD_HAIR))
        .border_color(t.border_card)
        .child(body)
        .children(action)
        .into_any_element()
}

/// A shown card's one button (genui slice 8, core `artifacts::check_action`): its href opens as a links item does, its
/// say goes out as the person's message. Core checked it in its chat; `Some(0)` stands for that thread here.
fn shown_action(ix: usize, data: &nova_data::serde_json::Value, view: &gpui::WeakEntity<ThreadView>) -> Option<Div> {
    let a = data.get("action").filter(|a| nova_data::sequence_core::artifacts::check_action(a, Some(0)).is_ok())?.clone();
    let v = view.clone();
    let id = format!("shown-action-{ix}");
    let button = Button::decision(gpui::ElementId::Name(id.clone().into()), a["label"].as_str().unwrap_or_default().trim().to_string(), false)
        .on_click(move |_, window, cx| match (a["href"].as_str(), a["say"].as_str()) {
            (Some(href), _) => crate::pages::surfaces::doc::open_href(href, Some(&v), window, cx),
            (_, Some(say)) => {
                let say = say.trim().to_string();
                let _ = v.update(cx, |v, cx| v.real_send(say, vec![], cx));
            }
            _ => {}
        });
    Some(nova_kit::controls::card::decision_row_named(&format!("shown-action-row-{ix}"), std::iter::once((id, button))))
}

/// Human label, Settings page slug, and page name for a setting key referenced by a `setting` Gen-UI card. The page is
/// the one that draws the setting: a new chat's permission on Chats, the runtime limits in General's Runtime card,
/// Internet in Security's sandbox permissions, the monthly cap per workspace, the daily one beside Usage.
pub(crate) fn setting_meta(key: &str) -> (String, &'static str, &'static str) {
    if let Some(tool) = key.strip_prefix("tool.") {
        return (format!("Tool: {tool}"), "tools", "Tools");
    }
    let (label, slug, page) = match key {
        "theme" => ("Theme", "appearance", "Appearance"),
        "accent" => ("Accent", "appearance", "Appearance"),
        "text_size" => ("Text size", "appearance", "Appearance"),
        "compact_sidebar" => ("Compact sidebar", "appearance", "Appearance"),
        "show_marks" => ("Show marks", "appearance", "Appearance"),
        "restore_last" => ("Restore last thread", "general", "General"),
        "language" => ("Language", "general", "General"),
        "default_pilot" => ("Default Pilot", "pilots", "Pilots"),
        "default_model" => ("Default model", "agents/models", "Providers"),
        "sandbox" => ("Sandbox", "sandboxes", "Devices"),
        "permission" => ("Permission", "threads", "Chats"),
        "daily_spend_limit" => ("Daily spend limit", "usage", "Usage"),
        "spend_limit" => ("Monthly spend cap", "workspaces", "Workspaces"),
        "browser" => ("Browser tool", "tools", "Tools"),
        "computer" => ("Computer use", "tools", "Tools"),
        "notify_waiting" => ("Waiting notifications", "notifications", "Notifications"),
        "notify_mentions" => ("Mention notifications", "notifications", "Notifications"),
        "notify_finished" => ("Run finished notifications", "notifications", "Notifications"),
        "notify_failed" => ("Run failed notifications", "notifications", "Notifications"),
        "notify_digest" => ("Notification digest", "notifications", "Notifications"),
        "quiet_hours" => ("Quiet hours", "notifications", "Notifications"),
        "urgent_through" => ("Urgent during quiet hours", "notifications", "Notifications"),
        "delete_after" => ("Auto-delete history", "privacy", "Privacy"),
        "touch_id" => ("Require Touch ID", "privacy", "Privacy"),
        "crash_reports" => ("Crash reports", "privacy", "Privacy"),
        "usage_stats" => ("Usage stats", "privacy", "Privacy"),
        "parallel_runs" => ("Parallel runs", "general", "General"),
        "run_timeout" => ("Run timeout", "general", "General"),
        "internet" => ("Internet access", "privacy", "Security"),
        "start_at_login" => ("Start at login", "general", "General"),
        "keep_awake" => ("Keep awake", "general", "General"),
        other => (other, "general", "Settings"),
    };
    (label.to_string(), slug, page)
}

/// Formats a proposed JSON value for display on a `setting` Gen-UI card.
fn setting_value_words(key: &str, v: &nova_data::serde_json::Value) -> String {
    use nova_data::serde_json::Value;
    match v {
        Value::Null => "Off".into(),
        Value::Bool(true) => "On".into(),
        Value::Bool(false) => "Off".into(),
        Value::Number(n) if matches!(key, "daily_spend_limit" | "spend_limit") => format!("${n}"),
        Value::Number(n) => n.to_string(),
        Value::String(s) => match (key, s.as_str()) {
            ("permission", "full_autonomy") => "Full access".into(),
            ("permission", "act_then_tell") => "Auto".into(),
            ("permission", "ask_first") => "Ask first".into(),
            ("permission", "read_only") => "Read only".into(),
            ("text_size", "default") => "Default".into(),
            ("internet", "approved") => "Approved sites only".into(),
            ("internet", "all") => "Any site".into(),
            ("internet", "none") => "Off".into(),
            _ => {
                let words = s.replace('_', " ");
                let mut c = words.chars();
                c.next()
                    .map(|f| f.to_uppercase().chain(c).collect())
                    .unwrap_or_default()
            }
        },
        _ => v.to_string(),
    }
}

/// Whether `key` is rendered as a live boolean switch inside a `setting` Gen-UI card.
fn is_bool_setting(key: &str) -> bool {
    key.starts_with("tool.")
        || matches!(
            key,
            "compact_sidebar"
                | "show_marks"
                | "restore_last"
                | "browser"
                | "computer"
                | "quiet_hours"
                | "urgent_through"
                | "touch_id"
                | "crash_reports"
                | "usage_stats"
                | "start_at_login"
                | "keep_awake"
        )
}

/// Reads the live boolean state of `key` from Settings state / built-in tool switches.
fn setting_bool_now(ws: &str, key: &str, cx: &mut App) -> bool {
    use crate::pages::settings::state;
    // The browser's one switch: what Tools > Built in and Tools > Browser draw, on by default.
    if key == "browser" {
        return crate::pages::settings::browser::browser_on_in(ws, cx);
    }
    if key == "computer" {
        let ui = state::ui(cx);
        if let Some(sw) = ui.real.as_ref().and_then(|r| r.lists.builtin) {
            return sw.computer;
        }
        return ui.store.get(ws, &format!("tool.{key}")).on();
    }
    state::ui(cx).store.get(ws, key).on()
}

/// Writes a live boolean setting from an inline `setting` Gen-UI card (syncing built-in tool switches too).
#[inline(never)]
fn setting_bool_set(ws: &str, key: &str, on: bool, window: &mut Window, cx: &mut App) {
    use crate::pages::settings::{data::Val, state};
    if key == "browser" {
        return crate::pages::settings::browser::set_browser_on_in(ws, on, window, cx);
    }
    if key == "computer" {
        if let Some(api) = nova_data::api(cx) {
            if let Err(e) = api.tool_switches_set(None, Some(on)) {
                nova_kit::overlays::toast(
                    nova_kit::overlays::Toast::error("Could not save that setting").detail(e),
                    cx,
                );
            }
            let _ = api.store.lock().map(|s| {
                let w = (ws != crate::pages::settings::data::MAIN).then_some(ws);
                let _ = s.app_settings_set(w, &nova_data::serde_json::json!({ "tools_enabled": { key: on } }));
            });
            state::ui(cx);
            cx.global_mut::<state::Ui>().reload();
            window.refresh();
            return;
        }
        state::set_value(ws, &format!("tool.{key}"), Val::On(on), window, cx);
        return;
    }
    state::set_value(ws, key, Val::On(on), window, cx);
}

/// Applies a proposed value for non-toggle settings directly from a `setting` Gen-UI card's Apply button.
fn setting_apply_proposed(
    ws: &str,
    key: &str,
    proposed: &nova_data::serde_json::Value,
    window: &mut Window,
    cx: &mut App,
) {
    use crate::pages::settings::{data, state};
    if is_bool_setting(key) {
        if let Some(on) = proposed.as_bool() {
            setting_bool_set(ws, key, on, window, cx);
        }
        return;
    }
    if key == "daily_spend_limit" {
        if let Some(api) = nova_data::api(cx) {
            let w = (ws != data::MAIN).then_some(ws);
            if let Err(e) = api
                .store
                .lock()
                .unwrap()
                .app_settings_set(w, &nova_data::serde_json::json!({ "daily_spend_limit": proposed }))
            {
                nova_kit::overlays::toast(
                    nova_kit::overlays::Toast::error("Could not save that setting").detail(e.message),
                    cx,
                );
            }
            state::ensure(cx);
            cx.global_mut::<state::Ui>().reload();
            window.refresh();
        }
        return;
    }
    if key == "theme" {
        if let Some(c) = proposed
            .as_str()
            .and_then(crate::pages::foundations::settings::ThemeChoice::parse)
        {
            crate::pages::foundations::settings::choose_theme(c, window, cx);
            state::set_app("theme", data::Val::Text(c.word().into()), window, cx);
        }
        return;
    }
    if key == "text_size" {
        let word = setting_value_words(key, proposed);
        if let Some(sz) = nova_kit::typeface::TextSize::parse(&word) {
            nova_kit::theme::set_text_size(sz, cx);
            state::set_app("text_size", data::Val::Text(sz.word().into()), window, cx);
        }
        return;
    }
    if key == "accent" {
        if let Some(i) = proposed.as_str().and_then(state::accent_index) {
            state::persist("settings.accent", &state::accent_hex(i));
            state::update(window, cx, |s| s.accent = i);
            state::save_accent(i, cx);
        }
        return;
    }
    let words = setting_value_words(key, proposed);
    state::set_value(ws, key, data::Val::Text(words.into()), window, cx);
}

/// Interactive Gen-UI Settings card (`show {kind: "setting"}`): renders live switches, segmented pickers, accent
/// swatches, or Apply actions bound directly to Settings, plus clickable Settings links for quoting any setting.
#[inline(never)]
fn setting_card(
    ix: usize,
    data: &nova_data::serde_json::Value,
    dm: bool, window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    use crate::pages::foundations::settings::{choose_theme, theme_choice, ThemeChoice};
    use crate::pages::settings::{data as sdata, state};
    use nova_kit::controls::{Segmented, Toggle};

    state::ensure(cx);
    let t = cx.theme().clone();
    let title: SharedString = data["title"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Settings")
        .to_string()
        .into();
    let ws: String = data["workspace"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(sdata::MAIN)
        .to_string();
    let items = data["items"].as_array().cloned().unwrap_or_default();
    let first_slug: SharedString = items
        .first()
        .and_then(|it| it["key"].as_str())
        .map(|k| setting_meta(k).1)
        .unwrap_or("general")
        .into();
    let first_page = first_slug.clone();

    let header = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(u(sp_4))
        .pb(u(sp_4))
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(sp_4))
                .child(icon("settings", 14., t.text2))
                .child(label(title, Role::NAME, t.text1)),
        )
        .child(
            Button::frequent(
                gpui::ElementId::Name(format!("setting-open-{ix}").into()),
                "Open in Settings",
                ButtonKind::Quiet,
            )
            .on_click(move |_, w, cx| {
                crate::pages::surfaces::go(
                    nova_shell::Route::SettingsPage(first_slug.clone()),
                    w,
                    cx,
                )
            }),
        );

    let mut card = div()
        .id(gpui::ElementId::Name(format!("setting-card-{ix}").into()))
        .debug_selector(move || format!("setting-card-{ix}"))
        .w_full()
        .max_w(u(SHOWN_W))
        .ml(u(card_x(dm)))
        .p(u(CARD_PAD))
        .rounded(u(CARD_RADIUS))
        .border(hair(CARD_HAIR))
        .border_color(t.border_card)
        .flex()
        .flex_col()
        .child(header);

    for (row_i, item) in items.iter().enumerate() {
        let Some(key) = item["key"].as_str() else {
            continue;
        };
        let (default_label, slug, page_name) = setting_meta(key);
        let row_label: SharedString = item["label"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
            .unwrap_or(default_label)
            .into();
        let note = item["note"].as_str().filter(|s| !s.trim().is_empty());
        let proposed = item.get("proposed").filter(|v| !v.is_null());
        let quoted = item["quote"].as_bool().unwrap_or(false);

        let current_words: String = if is_bool_setting(key) {
            if setting_bool_now(&ws, key, cx) { "On".into() } else { "Off".into() }
        } else if key == "theme" {
            theme_choice(cx).word().into()
        } else if key == "daily_spend_limit" {
            nova_data::api(cx)
                .and_then(|api| api.store.lock().ok().and_then(|s| s.app_settings((ws != sdata::MAIN).then_some(ws.as_str())).ok()))
                .and_then(|a| a.values["daily_spend_limit"].as_f64())
                .map(|n| format!("${n}"))
                .unwrap_or_else(|| "Off".into())
        } else {
            let v = state::ui(cx).store.get(&ws, key).text().to_string();
            if v.is_empty() { "Default".into() } else { v }
        };

        let ctl_id = move |suffix: &str| {
            gpui::ElementId::Name(format!("setting-ctl-{ix}-{row_i}-{suffix}").into())
        };
        let control: AnyElement = if is_bool_setting(key) {
            let on = setting_bool_now(&ws, key, cx);
            let ws_c = ws.clone();
            let key_c = key.to_string();
            div()
                .debug_selector(move || format!("setting-toggle-{ix}-{row_i}"))
                .child(Toggle::new(ctl_id("sw"), on).on_change(move |next, w, cx| {
                    setting_bool_set(&ws_c, &key_c, next, w, cx);
                }))
                .into_any_element()
        } else if key == "theme" {
            let at = theme_choice(cx).index();
            div()
                .debug_selector(move || format!("setting-seg-{ix}-{row_i}"))
                .child(
                    Segmented::view(ctl_id("theme"), ["Light", "Dark", "System"], at)
                        .on_change(|i, w, cx| {
                            let c = ThemeChoice::ALL[i.min(2)];
                            choose_theme(c, w, cx);
                            state::set_app("theme", sdata::Val::Text(c.word().into()), w, cx);
                        }),
                )
                .into_any_element()
        } else if key == "text_size" {
            const SIZES: [&str; 3] = ["Small", "Default", "Large"];
            let cur = state::ui(cx).store.get(sdata::MAIN, "text_size").text();
            let at = SIZES.iter().position(|s| *s == cur.as_ref()).unwrap_or(1);
            div()
                .debug_selector(move || format!("setting-seg-{ix}-{row_i}"))
                .child(
                    Segmented::view(ctl_id("size"), SIZES, at)
                        .on_change(|i, w, cx| {
                            let v = SIZES[i.min(2)].to_string();
                            nova_kit::theme::set_text_size(
                                nova_kit::typeface::TextSize::parse(&v).unwrap_or_default(),
                                cx,
                            );
                            state::set_app("text_size", sdata::Val::Text(v.into()), w, cx);
                        }),
                )
                .into_any_element()
        } else if key == "permission" {
            let cur = state::ui(cx).store.get(&ws, "permission").text();
            let at = sdata::PERMISSIONS
                .iter()
                .position(|p| *p == cur.as_ref())
                .unwrap_or(0);
            let ws_c = ws.clone();
            div()
                .debug_selector(move || format!("setting-seg-{ix}-{row_i}"))
                .child(
                    Segmented::view(ctl_id("perm"), sdata::PERMISSIONS, at)
                        .on_change(move |i, w, cx| {
                            let pick = sdata::PERMISSIONS[i.min(sdata::PERMISSIONS.len() - 1)];
                            state::set_value(&ws_c, "permission", sdata::Val::Text(pick.into()), w, cx);
                        }),
                )
                .into_any_element()
        } else if key == "accent" {
            crate::pages::settings::general::accent_ctl(window, cx).into_any_element()
        } else if key == "internet" {
            const OPTS: [&str; 3] = ["Approved sites only", "Any site", "Off"];
            let cur = state::ui(cx).store.get(sdata::MAIN, "internet").text();
            let at = OPTS.iter().position(|o| *o == cur.as_ref()).unwrap_or(0);
            div()
                .debug_selector(move || format!("setting-seg-{ix}-{row_i}"))
                .child(
                    Segmented::view(ctl_id("net"), ["Approved", "Any", "Off"], at)
                        .on_change(|i, w, cx| {
                            let pick = OPTS[i.min(2)];
                            state::set_app("internet", sdata::Val::Text(pick.into()), w, cx);
                        }),
                )
                .into_any_element()
        } else if let Some(prop) = proposed {
            let want = setting_value_words(key, prop);
            let already = current_words.eq_ignore_ascii_case(&want);
            let ws_c = ws.clone();
            let key_c = key.to_string();
            let prop_c = prop.clone();
            div()
                .flex()
                .items_center()
                .gap(u(sp_4))
                .child(label(current_words.clone(), Role::SECONDARY, t.text2))
                .child(if already {
                    Button::frequent(ctl_id("done"), "Applied", ButtonKind::Secondary)
                        .disabled()
                        .into_any_element()
                } else {
                    Button::frequent(ctl_id("apply"), format!("Set {want}"), ButtonKind::Primary)
                        .on_click(move |_, w, cx| {
                            setting_apply_proposed(&ws_c, &key_c, &prop_c, w, cx);
                        })
                        .into_any_element()
                })
                .into_any_element()
        } else {
            label(current_words.clone(), Role::SECONDARY, t.text1).into_any_element()
        };

        let slug_s: SharedString = slug.into();
        let jump_link = div()
            .id(gpui::ElementId::Name(format!("setting-quote-{ix}-{row_i}").into()))
            .debug_selector(move || format!("setting-quote-{ix}-{row_i}"))
            .cursor_pointer()
            .on_click(move |_, w, cx| {
                crate::pages::surfaces::go(nova_shell::Route::SettingsPage(slug_s.clone()), w, cx)
            })
            .child(label(format!("Settings, {}", crate::pages::surfaces::doc::settings_page_name(slug).unwrap_or(page_name)), Role::META, t.text3));
        // The header already opens the first row's page: only a row from another page names its own.
        let jump_link = (slug != first_page.as_ref()).then_some(jump_link);

        let mut left = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(u(sp_1))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(sp_4))
                    .child(label(row_label, Role::SECONDARY, t.text1))
                    .children(jump_link),
            );
        if let Some(n) = note {
            left = left.child(label(n.to_string(), Role::META, t.text3));
        }
        if let Some(prop) = proposed {
            let want = setting_value_words(key, prop);
            if !current_words.eq_ignore_ascii_case(&want) {
                left = left.child(label(
                    format!("Now {current_words} | Suggested {want}"),
                    Role::META,
                    t.text2,
                ));
            }
        } else if quoted {
            left = left.child(label(format!("Currently {current_words}"), Role::META, t.text3));
        }

        let row = div()
            .w_full()
            .py(u(sp_4))
            .border_t(hair(0.5))
            .border_color(t.hairline)
            .flex()
            .items_center()
            .justify_between()
            .gap(u(sp_6))
            .child(left)
            .child(div().flex_none().child(control));
        card = card.child(row);
    }

    card.into_any_element()
}

fn connect_card(connector: &SharedString, name: &SharedString, dm: bool, cx: &App) -> AnyElement {
    let t = cx.theme().clone();
    let c = connector.to_string();
    let step = CONNECT_STEP.with(|m| m.borrow().get(&c).cloned().flatten());
    let detail = connect_why(step.as_ref()).unwrap_or_else(|| "Needs sign-in".into());
    let id: SharedString = connector.clone();
    let eid = move |s: &str| gpui::ElementId::Name(format!("connect-{s}-{connector}").into());
    let glyph = match nova_kit::logos::logo(&c, sp_12, &t) {
        Some(logo) => logo.into_any_element(),
        None => icon("plug", sp_10, t.text2).into_any_element(),
    };
    let go = Button::popup(eid("go"), "Connect", ButtonKind::Primary)
        .on_click(move |_, w, cx| connect_sign_in(id.to_string(), w, cx));
    let go = if step.is_some_and(|s| !matches!(s, nova_data::seq_shell::providers::Connect::Failed { .. })) {
        go.disabled()
    } else {
        go
    };
    div()
        .id(eid("card"))
        .debug_selector(move || format!("connect-card-{connector}"))
        .w_full()
        .max_w(u(POPUP_CARD_W))
        .ml(u(card_x(dm)))
        .p(u(CARD_PAD))
        .rounded(u(CARD_RADIUS))
        .border(hair(CARD_HAIR))
        .border_color(t.border_card)
        .flex()
        .items_center()
        .gap(u(sp_6))
        .child(div().flex_none().child(glyph))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .child(nova_kit::controls::card::title_detail(
                    label(name.clone(), Role::NAME, t.text1),
                    Some(label(detail, Role::META, t.text3)),
                )),
        )
        .child(div().flex_none().debug_selector(move || format!("connect-action-{connector}")).child(go))
        .into_any_element()
}

/// A card's one action (Allow in Settings, Connect) is the kit's grey pill, not an outline.
fn card_action(id: impl Into<gpui::ElementId>, text: &'static str) -> Button {
    Button::frequent(id, text, ButtonKind::Quiet)
}

/// The Connect card's live sign-in detail: while sign-in is under way or after it failed. At rest the card carries the
/// quiet state "Needs sign-in" instead of repeating its title.
fn connect_why(step: Option<&nova_data::seq_shell::providers::Connect>) -> Option<String> {
    match step? {
        nova_data::seq_shell::providers::Connect::Failed { reason } => Some(reason.clone()),
        s => Some(s.words()),
    }
}

// The sign-in step a card is on, by connector id; Connected clears it and Failed holds the reason for the next try.
thread_local! {
    static CONNECT_STEP: std::cell::RefCell<std::collections::HashMap<String, Option<nova_data::seq_shell::providers::Connect>>> = Default::default();
}

#[derive(Debug, PartialEq, Eq)]
enum ConnectTarget {
    Settings(String),
    SignIn { connector: String, install: Option<String> },
}

/// What a Connect card's id means: a catalogue id may be not installed yet, while a token connector's way in is its
/// Settings row rather than a browser sign-in.
fn connect_target(rows: &[nova_data::seq_shell::connectors::CatalogRow], connector: &str) -> ConnectTarget {
    let known = rows.iter().find(|r| r.known.id == connector || r.connector.as_deref() == Some(connector));
    if let Some(r) = known {
        if r.known.auth == nova_data::seq_shell::connectors::Auth::Token {
            return ConnectTarget::Settings(r.known.id.into());
        }
        if let Some(c) = &r.connector {
            return ConnectTarget::SignIn { connector: c.clone(), install: None };
        }
        return ConnectTarget::SignIn { connector: r.known.id.into(), install: Some(r.known.id.into()) };
    }
    ConnectTarget::SignIn { connector: connector.into(), install: None }
}

pub(crate) fn connect_sign_in(connector: String, window: &mut Window, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else {
        return;
    };
    let catalog = api.tools_catalog().unwrap_or_default();
    let resolved = match connect_target(&catalog, &connector) {
        ConnectTarget::Settings(id) => {
            crate::pages::surfaces::go(nova_shell::Route::SettingsPage(format!("tools/{id}").into()), window, cx);
            return;
        }
        ConnectTarget::SignIn { connector, install } => match install {
            Some(id) => match api.tools_connect(id.clone(), None) {
                Ok(c) => c.id,
                Err(_) => {
                    crate::pages::surfaces::go(nova_shell::Route::SettingsPage(format!("tools/{id}").into()), window, cx);
                    return;
                }
            },
            None => connector,
        },
    };
    let (tx, rx) = nova_data::async_channel::unbounded();
    let for_spawn = resolved.clone();
    nova_data::seq_shell::rt::spawn(async move {
        let on = move |c| {
            let _ = tx.try_send(c);
        };
        let _ = api.connector_sign_in(for_spawn, on).await;
    });
    CONNECT_STEP.with(|m| {
        m.borrow_mut().insert(
            resolved.clone(),
            Some(nova_data::seq_shell::providers::Connect::Starting),
        )
    });
    cx.spawn(async move |cx| {
        while let Ok(step) = rx.recv().await {
            let id = resolved.clone();
            let done = matches!(
                step,
                nova_data::seq_shell::providers::Connect::Connected { .. }
            );
            cx.update(|cx| {
                CONNECT_STEP.with(|m| {
                    let mut m = m.borrow_mut();
                    if done {
                        m.remove(&id);
                    } else {
                        m.insert(id, Some(step.clone()));
                    }
                });
                cx.refresh_windows();
            });
            if done {
                break;
            }
        }
    })
    .detach();
}

/// A bubble's files under it, from the bubble's edge (past a group's face column), opening as the chips under a post
/// do. None without files.
fn bubble_files(products: &[DocChip], ui: &ItemUi, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let ix = ui.ix;
    Some(
        product_files(products, &[], ui, view, window, cx)?
            .debug_selector(move || format!("bubble-files-{ix}"))
            .mt(u(sp_2))
            .when(ui.group, |d| d.pl(u(GROUP_FACE_COL)))
            .into_any_element(),
    )
}

/// A message's products but the ones at `skip` (drawn as Output cards): the kit's arrangement, its images on their own
/// row over its file cards. None when nothing is left.
fn product_files(products: &[DocChip], skip: &[usize], ui: &ItemUi, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Option<gpui::Div> {
    let shown: Vec<(usize, &DocChip)> = products.iter().enumerate().filter(|(i, _)| !skip.contains(i)).collect();
    if shown.is_empty() {
        return None;
    }
    let ix = ui.ix;
    let grid = shown.iter().filter(|(_, c)| chip_thumb(c).is_some()).count() > 1;
    let items = shown
        .into_iter()
        .map(|(i, c)| {
            let image = chip_thumb(c).is_some();
            let el = div()
                .relative()
                .child(doc_chip_in(format!("made-{ix}-{i}"), c, view, grid, window, cx))
                .child(probe(&ui.anchors, (3 + i as u8, ix)))
                .into_any_element();
            (image, el)
        })
        .collect();
    Some(nova_kit::controls::attachment::arrange(format!("made-{ix}"), items))
}

fn seen(mine: bool, ui: &ItemUi, cx: &App) -> AnyElement {
    let t = cx.theme();
    let l = label("Seen", Role::META, dm_ink(t).secondary).debug_selector(|| "seen".into());
    // Flush with the bubble it is under,
    // the person's right edge or the Pilot's left one (past the face column a group draws beside its Pilots).
    if mine {
        div().flex().justify_end().child(l).into_any_element()
    } else {
        div().flex().when(ui.group, |d| d.pl(u(GROUP_FACE_COL))).child(l).into_any_element()
    }
}

/// "Which model should <Pilot> start with?": two-column Model | Reasoning picker matching `model_menu` plus an
/// approval-style `Start` / `Cancel` decision row (or `Open Settings` / `Cancel` when no model is available).
fn model_card(
    c: &super::data::ModelPick,
    ix: usize,
    view: &Entity<ThreadView>,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let card_w = if !c.models.is_empty() && c.efforts.is_empty() {
        MODEL_CARD_SOLO_W
    } else {
        MODEL_CARD_W
    };
    let head = div()
        .flex_none()
        .h(u(MODEL_CARD_HEAD_H))
        .px(u(sp_7))
        .flex()
        .items_center()
        .gap(u(sp_5))
        .border_b(u(1.))
        .border_color(t.hairline)
        .child(agent_face(Mark::Lead, Some(&c.agent), 16., t.card, &t))
        .child(label(
            format!("Which model should {} start with?", c.name),
            Role::NAME,
            t.text1,
        ));
    let mut card = div()
        .debug_selector(move || format!("mp-card-{ix}"))
        .ml(u(MARK_COL))
        .w(u(card_w))
        .max_w_full()
        .rounded(u(nova_kit::units::radius::CARD))
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_card)
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(head);
    if c.models.is_empty() {
        let no = view.clone();
        let cells = vec![
            (
                format!("mp-settings-{ix}"),
                Button::decision(
                    gpui::ElementId::Name(format!("mp-settings-btn-{ix}").into()),
                    "Open Settings",
                    true,
                )
                .on_click(|_, w, cx| {
                    crate::pages::surfaces::go(nova_shell::Route::SettingsPage("models".into()), w, cx)
                }),
            ),
            (
                format!("mp-cancel-{ix}"),
                Button::decision(
                    gpui::ElementId::Name(format!("mp-cancel-btn-{ix}").into()),
                    "Cancel",
                    false,
                )
                .on_click(move |_, _, cx| no.update(cx, |v, cx| v.cancel_card(ix, cx))),
            ),
        ];
        return card
            .child(
                div()
                    .px(u(sp_7))
                    .py(u(sp_6))
                    .child(
                        label(format!("No model is available for {} here.", c.name), Role::BODY, t.text2)
                            .whitespace_normal(),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .border_t(u(1.))
                    .border_color(t.hairline)
                    .px(u(sp_7))
                    .py(u(sp_5))
                    .child(nova_kit::controls::card::decision_row_named(&format!("mp-row-{ix}"), cells)),
            )
            .into_any_element();
    }

    let has_efforts = !c.efforts.is_empty();
    let mut models_col = div()
        .id(gpui::ElementId::Name(format!("mp-models-{ix}").into()))
        .debug_selector(move || format!("mp-models-{ix}"))
        .flex_1()
        .min_w(px(0.))
        .max_h(u(MODEL_CARD_MAX_H))
        .overflow_y_scroll()
        .p(u(MODEL_CARD_PAD))
        .flex()
        .flex_col()
        .when(has_efforts, |d| d.border_r(u(1.)).border_color(t.hairline))
        .child(
            div()
                .flex_none()
                .h(u(nova_kit::controls::menu::ROW_H))
                .px(u(sp_4))
                .flex()
                .items_center()
                .child(label("Model", Role::SECONDARY, t.text3)),
        );
    for (i, (name, _)) in c.models.iter().enumerate() {
        let chosen = c.model == i;
        let v = view.clone();
        let row = nova_kit::controls::menu_row(
            gpui::ElementId::Name(format!("mp-{ix}-{i}").into()),
            name.clone(),
            cx,
        )
        .highlighted(chosen)
        .on_click(move |_, _, cx| v.update(cx, |v, cx| v.pick_card(ix, Some(i), None, cx)));
        let row = if chosen { row.glyph("check", cx) } else { row.leading(div()) };
        let sel = format!("mp-model-{ix}-{i}:{}", if chosen { "on" } else { "off" });
        models_col = models_col.child(div().flex_none().debug_selector(move || sel).child(row));
    }

    let mut body = div().flex().flex_row().child(models_col);
    if has_efforts {
        let selected_model = c.models.get(c.model).map(|m| m.0.clone()).unwrap_or_default();
        let mut reason_col = div()
            .id(gpui::ElementId::Name(format!("mp-reasoning-{ix}").into()))
            .debug_selector(move || format!("mp-reasoning-{ix}"))
            .flex_none()
            .w(u(MODEL_CARD_REASON_W))
            .max_h(u(MODEL_CARD_MAX_H))
            .overflow_y_scroll()
            .p(u(MODEL_CARD_PAD))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .h(u(nova_kit::controls::menu::ROW_H))
                    .px(u(sp_4))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(sp_4))
                    .child(label("Reasoning", Role::SECONDARY, t.text3))
                    .child(
                        nova_kit::typeface::clip_line(
                            label(selected_model, nova_kit::controls::menu::HINT, t.text3),
                            0.,
                        )
                        .w_auto()
                        .min_w_0()
                        .flex_shrink(1.),
                    ),
            );
        for (e, (effort_label, _)) in c.efforts.iter().enumerate() {
            let chosen = e == c.effort;
            let v = view.clone();
            let row = nova_kit::controls::menu_row(
                gpui::ElementId::Name(format!("mp-effort-{ix}-{e}").into()),
                effort_label.clone(),
                cx,
            )
            .highlighted(chosen)
            .on_click(move |_, _, cx| v.update(cx, |v, cx| v.pick_card(ix, None, Some(e), cx)));
            let row = if chosen { row.hint(icon("check", 12., t.text1)) } else { row };
            let sel = format!("mp-effort-{ix}-{e}:{}", if chosen { "on" } else { "off" });
            reason_col = reason_col.child(div().flex_none().debug_selector(move || sel).child(row));
        }
        body = body.child(reason_col);
    }

    let (go, no) = (view.clone(), view.clone());
    let cells = vec![
        (
            format!("mp-start-{ix}"),
            Button::decision(
                gpui::ElementId::Name(format!("mp-start-btn-{ix}").into()),
                "Start",
                true,
            )
            .on_click(move |_, _, cx| go.update(cx, |v, cx| v.start_card(ix, cx))),
        ),
        (
            format!("mp-cancel-{ix}"),
            Button::decision(
                gpui::ElementId::Name(format!("mp-cancel-btn-{ix}").into()),
                "Cancel",
                false,
            )
            .on_click(move |_, _, cx| no.update(cx, |v, cx| v.cancel_card(ix, cx))),
        ),
    ];
    card = card.child(body).child(
        div()
            .flex_none()
            .border_t(u(1.))
            .border_color(t.hairline)
            .px(u(sp_7))
            .py(u(sp_5))
            .child(nova_kit::controls::card::decision_row_named(&format!("mp-row-{ix}"), cells)),
    );
    card.into_any_element()
}

/// A report's product a peer made too, once: a small "Output" card that opens the sheet or doc on
/// click and previews it on hover (the link card, drawn by the thread view above the list).
fn output_card(
    c: &DocChip,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let ix = ui.ix;
    let id = gpui::ElementId::Name(format!("output-{ix}").into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let fade = fade_listener(hs);
    let (open, host) = (c.open.clone(), view.downgrade());
    // One compact row (the card was too long, its second line not clean): the product's
    // glyph in its tint, its title, its kind, and Open; as wide as it reads, at most 360.
    let ink = output_ink(&c.kind, &t);
    let ring_id = id.clone();
    let card = div()
        .id(id)
        .debug_selector(move || format!("output-{ix}"))
        .relative()
        .max_w(u(360.))
        .min_w(px(0.))
        .h(u(OUTPUT_CARD_H))
        .pl(u(sp_5))
        .pr(u(sp_5))
        .flex()
        .items_center()
        .gap(u(8.))
        .rounded(u(8.))
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_card)
        .bg(mix(t.bg, t.hover, h))
        .cursor_pointer()
        .map(|d| KeyRing::new(&ring_id, None, window, cx).on(d, 8., nova_kit::units::hair(0.5), &t))
        .on_click(move |_, window, cx| open_output(&open, &host, window, cx))
        // As a chip: a hover lifts the card, a click opens it.
        .on_hover(move |hovered, window, cx| fade(hovered, window, cx))
        // A sheet reads green, a doc blue: the glyph takes the product's own tint.
        .child(div().flex_none().child(icon("output", 14., ink)))
        .child(
            label(c.name.clone(), Role::BODY, t.text1)
                .min_w(px(0.))
                .text_ellipsis(),
        )
        .child(label(c.kind.clone(), Role::META, t.text3).flex_none())
        .child(
            label("Open", Role::META, mix(t.text2, t.text1, h))
                .flex_none()
                .ml(u(4.)),
        )
        .child(probe(&ui.anchors, (2, ix)));
    div().mt(u(8.)).flex().child(card).into_any_element()
}

/// An Output's ink. Good Company (the eight checks, 3): colour on screen is a Pilot or a person, so a sheet, a doc and
/// a page all draw in the quiet ink; the kind reads from its icon and its word.
pub fn output_ink(_kind: &str, t: &Theme) -> Hsla {
    t.text2
}

/// Where a published artifact opens inside the app (Open opens the sheet or doc in the app, so the
/// person can trace it): a page in the preview, anything else as the file it was written out to, in the thread's pane.
pub fn artifact_route(thread: i64, kind: &str, written: &std::path::Path) -> nova_shell::Route {
    use crate::pages::surfaces::{real_route, Open, PreviewOf};
    if kind == "html" || kind == "page" {
        return real_route(thread, &Open::Preview(PreviewOf::Desktop));
    }
    real_route(
        thread,
        &Open::File(written.to_string_lossy().replace('\\', "/").into()),
    )
}

/// An Output card's Open: inside the app wherever the app can show it (a published artifact in the pane or the
/// preview), the chip's own way otherwise (a file in the pane, a spreadsheet in its app, the sample canvas).
fn open_output(key: &str, view: &gpui::WeakEntity<ThreadView>, window: &mut Window, cx: &mut App) {
    let in_app = (|| {
        let k = key.strip_prefix("artifact/")?;
        let nova_data::Source::Real(api) = nova_data::source(cx) else {
            return None;
        };
        let id = view.upgrade()?.read(cx).model.real.as_ref()?.thread_id?;
        let a = api
            .store
            .lock()
            .ok()?
            .artifacts(id)
            .ok()?
            .into_iter()
            .rev()
            .find(|a| a.key == k)?;
        let path = super::products::artifact_file(
            id,
            &a.key,
            super::products::artifact_ext(&a.kind, &a.language),
            &a.content,
            cx,
        )
        .ok()?;
        Some(artifact_route(id, &a.kind, &path))
    })();
    match in_app {
        Some(route) => crate::pages::surfaces::go(route, window, cx),
        None => open_link(Link::Chip(key), view, window, cx),
    }
}

/// What an Output card's hover shows: the product's own link card, else its name and kind over the preview well.
pub fn output_preview(c: &DocChip) -> DocChip {
    let mut c = c.clone();
    if c.card.is_none() {
        c.card = Some(super::data::LinkCard {
            title: c.name.clone(),
            meta: c.kind.clone(),
            edited: "".into(),
        });
    }
    c
}

/// The handoff row's sizes (council 104r, Nov 6 2026): the from and to marks (bare, owner 03:26Z), the arrow between them,
/// and the handed product's kind glyph.
pub const HANDOFF_MARK: f32 = 18.0;
pub const HANDOFF_ARROW: f32 = 14.0;
pub const HANDOFF_KIND: f32 = 16.0;
/// The handoff block (council 104r, Nov 6 2026): its rows 32 tall, 8 px above and below the block. Its rows start one
/// arrow column in from the post's words (was 12 px in from a hairline), plus the row's 1 px lead.
pub const HANDOFF_ROW: f32 = 32.0;
pub const HANDOFF_GAP: f32 = 8.0;
pub const HANDOFF_INDENT: f32 = HANG_W + HANDOFF_MARK_PULL;
/// The from-mark's last pixel on HANDOFF_INDENT.
pub const HANDOFF_MARK_PULL: f32 = 1.0;
/// The session line: a peer line's height and face on the reply's tree (it was a 40-tall card), at most
/// 520 wide, chevron 10.
pub const SESSION_LINE_H: f32 = PEER_LINE_H;
pub const SESSION_LINE_MAX_W: f32 = 520.0;
pub const SESSION_LINE_MARK: f32 = 16.0;
pub const SESSION_LINE_CHEVRON: f32 = 10.0;
pub const SESSION_LINE_GAP: f32 = 12.0;

/// The product a handoff's task names, carried by a post of its turn (the sheet Shipper builds): the handoff row names
/// its kind ("Sheet") instead of an unlabelled glyph, and a click opens it.
pub fn handed_product(items: &[Item], ix: usize) -> Option<DocChip> {
    let Item::Handoff { task, .. } = &items[ix] else {
        return None;
    };
    turn(items, ix)
        .filter(|&i| i != ix)
        .find_map(|i| match &items[i] {
            Item::Message { chip, products, .. } => chip
                .iter()
                .chain(products)
                .find(|c| c.name == *task)
                .cloned(),
            Item::Activity {
                closing: Some((_, Some(c))),
                ..
            } if c.name == *task => Some(c.clone()),
            _ => None,
        })
}

#[allow(clippy::too_many_arguments)]
/// A channel turn's hand-off chain (the hand-off block took too much room and repeated): the run
/// of consecutive peer work and hand-off rows around `ix`, when it holds a hand-off. It draws as one trace line.
pub fn chain(items: &[Item], ix: usize) -> Option<std::ops::Range<usize>> {
    // A peer's post under the reporting Pilot belongs to the chain too; the reporter's own posts never do.
    let link = |i: usize| {
        matches!(items[i], Item::Activity { .. } | Item::Handoff { .. })
            || (matches!(items[i], Item::Message { .. }) && nested(items, i))
    };
    if ix >= items.len() || !link(ix) {
        return None;
    }
    let start = (0..ix).rev().find(|&i| !link(i)).map_or(0, |p| p + 1);
    let end = (ix..items.len()).find(|&i| !link(i)).unwrap_or(items.len());
    (end - start >= 2
        && items[start..end]
            .iter()
            .any(|i| matches!(i, Item::Handoff { .. })))
    .then_some(start..end)
}

/// Whether a chain still runs: a step of a peer's work or post is live. A live chain draws open under its line, its
/// rows shimmering (folded, a running chain was too condensed to show its work); it folds once done.
pub fn chain_live(rows: &[Item]) -> bool {
    rows.iter().any(|i| match i {
        Item::Activity { steps, .. }
        | Item::Message {
            work: Some(Work { steps, .. }),
            ..
        } => steps.iter().any(|s| s.running),
        _ => false,
    })
}

/// What a folded chain says: who worked (in order), how many hand-offs, the time worked, the step running now and
/// what the chain made.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    pub marks: Vec<Mark>,
    pub handoffs: usize,
    pub seconds: u32,
    pub live: Option<SharedString>,
    pub products: Vec<DocChip>,
    /// Each Pilot's own post in the channel, in order: what it reported, or what it is doing now.
    pub said: Vec<Said>,
    /// R10o: the thread each hand-off opened, by the Pilot it was handed to.
    pub made: Vec<(Mark, Made)>,
}

impl Trace {
    /// The Pilot that leads the chain: the first one it met (the one the person called first, which hands the rest on).
    pub fn lead(&self) -> Option<Mark> {
        self.marks.first().copied()
    }
}

/// One Pilot's post under a folded chain (each Pilot answers in line as its own person; the
/// thinking and the tool calls stay in the sub-thread).
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub mark: Mark,
    /// What it reported when it finished.
    pub text: Option<SharedString>,
    /// What it is doing now, while a step still runs.
    pub live: Option<SharedString>,
    /// What it made.
    pub chip: Option<DocChip>,
}

/// A work duration label's seconds ("1m", "40s", "1m 20s", "2h"); "now" and anything else count 0.
pub fn seconds(label: &str) -> u32 {
    label
        .split_whitespace()
        .filter_map(|w| {
            let (n, unit) = w.split_at(w.find(|c: char| !c.is_ascii_digit())?);
            let n: u32 = n.parse().ok()?;
            Some(match unit {
                "s" => n,
                "m" => n * 60,
                "h" => n * 3600,
                _ => 0,
            })
        })
        .sum()
}

/// "40s", "1m", "1m 40s".
pub fn worked_for(seconds: u32) -> String {
    match (seconds / 60, seconds % 60) {
        (0, s) => format!("{s}s"),
        (m, 0) => format!("{m}m"),
        (m, s) => format!("{m}m {s}s"),
    }
}

pub fn trace(rows: &[Item]) -> Trace {
    let mut tr = Trace {
        marks: vec![],
        handoffs: 0,
        seconds: 0,
        live: None,
        products: vec![],
        said: vec![],
        made: vec![],
    };
    let met = |m: Mark, tr: &mut Trace| {
        if !tr.marks.contains(&m) {
            tr.marks.push(m);
        }
    };
    for i in rows {
        match i {
            Item::Activity {
                mark: m,
                verb,
                duration,
                steps,
                closing,
                ..
            } => {
                met(*m, &mut tr);
                tr.seconds += seconds(duration);
                if let Some(s) = steps.iter().find(|s| s.running) {
                    tr.live = Some(
                        format!(
                            "{} {}",
                            m.name(),
                            if verb.is_empty() {
                                s.text.as_ref()
                            } else {
                                verb.as_ref()
                            }
                        )
                        .into(),
                    );
                }
                if let Some((_, Some(c))) = closing {
                    tr.products.push(c.clone());
                }
                let running = steps.iter().find(|s| s.running).map(|s| {
                    if verb.is_empty() {
                        s.text.clone()
                    } else {
                        verb.clone()
                    }
                });
                let (text, chip) = match closing {
                    Some((text, chip)) => ((!text.is_empty()).then(|| text.clone()), chip.clone()),
                    None => (None, None),
                };
                if text.is_some() || chip.is_some() || running.is_some() {
                    tr.said.push(Said {
                        mark: *m,
                        live: running.filter(|_| text.is_none()),
                        text,
                        chip,
                    });
                }
            }
            Item::Message {
                who: Who::Pilot(m),
                work,
                chip,
                products,
                ..
            } => {
                met(*m, &mut tr);
                if let Some(w) = work {
                    tr.seconds += seconds(&w.duration);
                    if let Some(s) = w.steps.iter().find(|s| s.running) {
                        tr.live = Some(format!("{} {}", m.name(), s.text.to_lowercase()).into());
                    }
                }
                tr.products.extend(chip.iter().chain(products).cloned());
            }
            Item::Handoff { from, to, task, made, .. } => {
                met(*from, &mut tr);
                met(*to, &mut tr);
                if !task.starts_with(SUB_THREAD) {
                    tr.handoffs += 1;
                }
                if let Some(m) = made {
                    tr.made.push((*to, m.clone()));
                }
            }
            _ => {}
        }
    }
    tr
}

/// The face of a Pilot's post and the column its text starts on: a person's disc and column, so a Pilot answers at
/// the size a person does.
pub const POST_FACE: f32 = 32.0;
/// What a forwarded post says beside its Pilot's name.
pub const FROM_THREAD: &str = "From thread";
pub const POST_COL: f32 = 47.0;
/// A forwarded Pilot's face inside the lead's post: the size of a mention's, under the lead's 32.
pub const FORWARD_FACE: f32 = 20.0;

/// A status word as a line of its own: its first letter in upper case ("watching" reads "Watching").
pub fn sentence(text: &str) -> String {
    let mut c = text.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// The posts over a folded chain: one per Pilot, its face at a person's size, its name, then what it reported (and
/// what it made) or, while it still works, what it is doing in a quiet shimmering line.
fn trace_said(
    ix: usize,
    tr: &Trace,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Div> {
    if tr.said.is_empty() {
        return None;
    }
    let t = cx.theme().clone();
    // However many Pilots are called, one leads. The lead (the first Pilot the chain met) posts
    // in the channel as a person does; what the others reported is forwarded inside its post from the side thread they
    // worked in, so a chain takes one post of screen and not one per Pilot.
    let lead = tr.lead().unwrap_or(tr.said[0].mark);
    let busy = tr.said.iter().any(|s| s.mark == lead && s.live.is_some());
    let face = div().flex_none().w(u(POST_COL)).child(
        div()
            .size(u(POST_FACE))
            .debug_selector(move || format!("trace-face-{ix}-lead"))
            .child(face_of(lead, POST_FACE, busy, window, cx)),
    );
    let mut body = div().flex_1().min_w(px(0.)).flex().flex_col().child(
        div()
            .h(u(sp_10))
            .flex()
            .items_center()
            .child(label(lead.name(), Role::NAME, t.text1)),
    );
    for (k, s) in tr.said.iter().enumerate() {
        let mine = s.mark == lead;
        let mut said = div().flex().flex_col().min_w(px(0.));
        if !mine {
            // Slack's "replied in thread": the thread glyph and the words beside the name open that thread.
            let v = view.clone();
            let from = div()
                .id(gpui::ElementId::Name(format!("trace-from-{ix}-{k}").into()))
                .debug_selector(move || format!("trace-from-{ix}-{k}"))
                .ml(u(sp_3))
                .h(u(sp_10))
                .px(u(sp_2))
                .rounded(u(5.))
                .flex()
                .items_center()
                .gap(u(4.))
                .cursor_pointer()
                .hover(|d| d.bg(t.hover))
                .on_click(move |_, _, cx| v.update(cx, |v, cx| v.toggle_trace(ix, cx)))
                // R10o: the thread its hand-off opened names itself with its project's tile; else "From thread".
                .child(match tr.made.iter().find(|(m, _)| *m == s.mark) {
                    Some((_, made)) => made_label(format!("trace-made-{ix}-{k}"), made, Role::META, t.text3).into_any_element(),
                    None => div().flex().items_center().gap(u(4.)).child(icon("thread-open", 12., t.text3)).child(label(FROM_THREAD, Role::META, t.text3)).into_any_element(),
                });
            said = said.child(
                div()
                    .h(u(sp_10))
                    .flex()
                    .items_center()
                    .gap(u(sp_3))
                    .child(
                        div()
                            .flex_none()
                            .size(u(FORWARD_FACE))
                            .debug_selector(move || format!("trace-fwd-face-{ix}-{k}"))
                            .child(face_of(s.mark, FORWARD_FACE, s.live.is_some(), window, cx)),
                    )
                    .child(label(s.mark.name(), Role::NAME, t.text1))
                    .child(from),
            );
        }
        if let Some(text) = &s.text {
            said = said.child(
                label(text.clone(), Role::MESSAGE, t.text1)
                    .line_height(u(nova_kit::typeface::line_px(Role::MESSAGE)))
                    .mt(u(sp_1)),
            );
        }
        if let Some(live) = &s.live {
            said = said.child(
                div()
                    .h(u(nova_kit::typeface::line_px(Role::MESSAGE)))
                    .mt(u(sp_1))
                    .flex()
                    .items_center()
                    .debug_selector(move || format!("trace-doing-{ix}-{k}"))
                    .child(
                        shimmer_text(
                            sentence(live),
                            Role::SECONDARY,
                            t.text3,
                            t.text1,
                            true,
                            window,
                            cx,
                        )
                        .min_w(px(0.))
                        .text_ellipsis(),
                    ),
            );
        }
        if let Some(c) = &s.chip {
            said = said.child(
                div()
                    .mt(u(8.))
                    .flex()
                    .debug_selector(move || format!("trace-made-{ix}-{k}"))
                    .child(doc_chip(
                        format!("said-chip-{ix}-{k}"),
                        c,
                        view,
                        None,
                        window,
                        cx,
                    )),
            );
        }
        body = body.child(if mine {
            said
        } else {
            // A forward hangs off the lead's words on the hand-off line (the rule did not say
            // who answers to whom; the arrow became the fluid line).
            div()
                .mt(u(sp_4))
                .flex()
                .items_start()
                .debug_selector(move || format!("trace-fwd-{ix}-{k}"))
                .child(elbow(format!("trace-fwd-arrow-{ix}-{k}"), sp_10, sp_10, &t))
                .child(said.flex_1())
        });
    }
    Some(
        div()
            .debug_selector(move || format!("trace-said-{ix}"))
            .flex()
            .items_start()
            .child(face)
            .child(body),
    )
}

/// The folded chain's quiet second half: "2 hand-offs" (and how long, once nothing runs).
pub fn trace_meta(tr: &Trace) -> SharedString {
    let n = match tr.handoffs {
        0 => String::new(),
        1 => "1 hand-off".into(),
        n => format!("{n} hand-offs"),
    };
    n.into()
}

/// A finished chain's head: "Worked 1m 40s", or who took part when no time was recorded (never "Worked 0s").
pub fn trace_head(tr: &Trace) -> String {
    if tr.seconds > 0 {
        return format!("Worked {}", worked_for(tr.seconds));
    }
    tr.marks
        .iter()
        .map(|m| m.name().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The size of a Pilot's mark in a trace line, and the space between two.
pub const TRACE_MARK: f32 = 18.0;
pub const TRACE_GAP: f32 = 2.0;

/// One trace line for a chain (condensed, more shimmer): the Pilots' marks stacked, "Worked 1m
/// 40s" (or the running step shimmering, with no dot: BRAND.md 2), "2 hand-offs", what it made as small kind pills, and a
/// chevron that opens the full chain under it.
/// `posted`: the Pilots' posts are drawn with this line (folded), so it does not repeat what they say or made.
fn trace_line(
    ix: usize,
    tr: &Trace,
    open: bool,
    posted: bool,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let posted = posted && !tr.said.is_empty();
    let t = cx.theme().clone();
    let id = gpui::ElementId::Name(format!("trace-{ix}").into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let mut stack = div()
        .flex_none()
        .flex()
        .items_center()
        .debug_selector(move || format!("trace-marks-{ix}"));
    for (k, m) in tr.marks.iter().enumerate() {
        // Bare marks side by side (no square around a Pilot).
        let face = div().flex_none().child(mark(*m, TRACE_MARK, &t));
        stack = stack.child(if k == 0 { face } else { face.ml(u(TRACE_GAP)) });
    }
    let told = posted && tr.said.iter().any(|s| s.live.is_some());
    let meta = trace_meta(tr);
    let head: AnyElement = match tr.live.as_ref().filter(|_| !told) {
        // Under the posts the faces already name who took part: the line says how long, else that the steps are here.
        None if posted => label(
            if tr.seconds > 0 {
                trace_head(tr)
            } else if meta.is_empty() {
                "Steps".into()
            } else {
                String::new()
            },
            Role::SECONDARY,
            mix(t.text2, t.text1, h),
        )
        .flex_none()
        .into_any_element(),
        Some(s) => div()
            .flex()
            .items_center()
            .min_w(px(0.))
            .gap(u(sp_3))
            .debug_selector(move || format!("trace-live-{ix}"))
            .child(
                shimmer_text(
                    s.clone(),
                    Role::SECONDARY,
                    t.text3,
                    t.text1,
                    true,
                    window,
                    cx,
                )
                .min_w(px(0.))
                .text_ellipsis(),
            )
            .into_any_element(),
        None => label(trace_head(tr), Role::SECONDARY, mix(t.text2, t.text1, h))
            .flex_none()
            .into_any_element(),
    };
    let v = view.clone();
    let mut line = div()
        .id(id)
        .debug_selector(move || format!("trace-{ix}"))
        .h(u(sp_12))
        .flex()
        .items_center()
        .gap(u(sp_4))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, _, cx| v.update(cx, |v, cx| v.toggle_trace(ix, cx)))
        .child(stack)
        .child(div().min_w(px(0.)).flex_shrink(1.).child(head));
    if !meta.is_empty() {
        line = line.child(
            label(meta, Role::META, t.text3)
                .flex_none()
                .debug_selector(move || format!("trace-meta-{ix}")),
        );
    }
    for (k, c) in tr
        .products
        .iter()
        .enumerate()
        .filter(|(_, c)| !(posted && tr.said.iter().any(|s| s.chip.as_ref() == Some(*c))))
    {
        let ink = output_ink(&c.kind, &t);
        let host = view.downgrade();
        let key = c.open.clone();
        line = line.child(
            div()
                .id(gpui::ElementId::Name(format!("trace-made-{ix}-{k}").into()))
                .debug_selector(move || format!("trace-made-{ix}-{k}"))
                .flex_none()
                .h(u(sp_10))
                .px(u(sp_2))
                .rounded(u(5.))
                .flex()
                .items_center()
                .gap(u(4.))
                .hover(|d| d.bg(t.hover))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    open_link(Link::Chip(&key), &host, window, cx)
                })
                .child(icon(c.glyph, 14., ink))
                .child(label(c.kind.clone(), Role::META, t.text2)),
        );
    }
    let tk = nova_kit::controls::turn_mix(gpui::ElementId::Name(format!("trace-turn-{ix}").into()), open, window, cx);
    line.child(nova_kit::centered(10., 10.).flex_none().child(nova_kit::icons::turned(
        icon("chevron-right", 10., mix(t.text3, t.text1, h)),
        90. * tk,
    )))
    .into_any_element()
}

/// R10o: the thread a hand-off opened, as its project's tile and its title (a thread with no project draws the thread
/// glyph); `sel` names the words and `{sel}-tile` the tile.
pub const MADE_TILE: f32 = 14.0;
fn made_label(sel: String, m: &Made, role: Role, ink: gpui::Hsla) -> Div {
    let tile_sel = format!("{sel}-tile");
    div()
        .flex()
        .items_center()
        .gap(u(sp_2))
        .min_w_0()
        .debug_selector(move || sel)
        .child(match &m.tile {
            Some(look) => div().flex_none().child(nova_kit::project_tile::tile(tile_sel, look, MADE_TILE)).into_any_element(),
            None => div().flex_none().child(icon("thread-open", 12., ink)).into_any_element(),
        })
        .child(label(m.title.clone(), role, ink).whitespace_nowrap().text_ellipsis().overflow_hidden())
}

/// The task prefix of a handoff row the store writes for a Pilot's own sub-thread (`sequence_core::threadtools`).
pub const SUB_THREAD: &str = "opened Sub-thread:";

#[allow(clippy::too_many_arguments)] // a builder call site; a params struct would be built once and dropped
fn handoff(
    from: Mark,
    to: Mark,
    task: &SharedString,
    thread: Option<i64>,
    made: Option<&Made>,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let ix = ui.ix;
    let more = if ui.thread_open {
        expander(format!("handoff-open-{ix}"), ix, thread, view, window, cx)
    } else {
        None
    };
    let t = cx.theme().clone();
    let kind = ui.handed.as_ref().map(|c| {
        let ink = output_ink(&c.kind, &t);
        let host = view.downgrade();
        let key = c.open.clone();
        div()
            .id(gpui::ElementId::Name(format!("handoff-kind-{ix}").into()))
            .debug_selector(move || format!("handoff-kind-{ix}"))
            .ml(u(8.))
            .h(u(sp_12))
            .px(u(sp_2))
            .rounded(u(5.))
            .flex()
            .items_center()
            .gap(u(4.))
            .cursor_pointer()
            .hover(|d| d.bg(t.hover))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                open_link(Link::Chip(&key), &host, window, cx)
            })
            .child(
                div()
                    .debug_selector(move || format!("handoff-kind-{ix}-glyph"))
                    .child(icon(c.glyph, HANDOFF_KIND, ink)),
            )
            .child(label(c.kind.clone(), Role::META, t.text2))
    });
    // A Pilot's own sub-thread (Nova MCP `thread_child`): "<Pilot> opened a sub-thread  <goal>", one mark, no arrow.
    if let Some(goal) = task.strip_prefix(SUB_THREAD).filter(|_| from == to) {
        return div()
            .debug_selector(move || format!("handoff-row-{ix}"))
            .h(u(HANDOFF_ROW))
            .flex()
            .items_center()
            .child(
                div()
                    .ml(u(HANDOFF_MARK_PULL))
                    .debug_selector(move || format!("handoff-from-{ix}"))
                    .child(mark(from, HANDOFF_MARK, &t)),
            )
            .child(label(from.name(), Role::SECONDARY, t.text2).ml(u(10.)))
            .child(label("opened a sub-thread", Role::SECONDARY, t.text3).ml(u(4.)))
            .child(
                label(
                    SharedString::from(goal.trim().to_string()),
                    Role::META,
                    t.text3,
                )
                .ml(u(10.)),
            )
            .children(more)
            .into_any_element();
    }
    div()
        .debug_selector(move || format!("handoff-row-{ix}"))
        .h(u(HANDOFF_ROW))
        .flex()
        .items_center()
        .child(
            div()
                .ml(u(HANDOFF_MARK_PULL))
                .debug_selector(move || format!("handoff-from-{ix}"))
                .child(mark(from, HANDOFF_MARK, &t)),
        )
        .child(
            div()
                .ml(u(8.))
                .debug_selector(move || format!("handoff-arrow-{ix}"))
                .child(icon("arrow-right", HANDOFF_ARROW, t.text3)),
        )
        .child(
            div()
                .ml(u(8.))
                .debug_selector(move || format!("handoff-to-{ix}"))
                .child(mark(to, HANDOFF_MARK, &t)),
        )
        .child(label(from.name(), Role::SECONDARY, t.text2).ml(u(10.)))
        .child(label("handed off to", Role::SECONDARY, t.text3).ml(u(4.)))
        .child(label(to.name(), Role::SECONDARY, t.text2).ml(u(4.)))
        .child(match made {
            Some(m) => made_label(format!("handoff-made-{ix}"), m, Role::META, t.text2).ml(u(10.)).into_any_element(),
            None => label(task.clone(), Role::META, t.text3).ml(u(10.)).into_any_element(),
        })
        .children(kind)
        .children(more)
        .into_any_element()
}

/// The quiet Pilot-to-Pilot line's height and its faces: as a session line's.
pub const RELAY_H: f32 = SESSION_LINE_H;
pub const RELAY_FACE: f32 = SESSION_LINE_MARK;

/// The width of the menu a line's count opens.
pub const RELAY_MENU_W: f32 = 200.0;

/// The words of a Pilot-to-Pilot line: "Messaged" or "Message from", then who ("Ada", or "3 Pilots").
pub fn relay_words(out: bool, pilots: &[(Mark, Option<i64>)]) -> (&'static str, SharedString) {
    let who: SharedString = match pilots {
        [(m, _)] => m.name().to_string().into(),
        _ => format!("{} Pilots", pilots.len()).into(),
    };
    (if out { "Messaged" } else { "Message from" }, who)
}

/// A Pilot talking to other Pilots, Grok's way: "Messaged" and their faces and who, or "Message from" the one that
/// answered, in the working line's words and grey (as quiet as "Worked for"). Each face opens that pair's talk beside
/// the chat, read-only; the name does too when there is one Pilot.
fn relay(out: bool, pilots: &[(Mark, Option<i64>)], ui: &ItemUi, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let ix = ui.ix;
    let t = cx.theme().clone();
    let open = |k: usize, host: gpui::WeakEntity<ThreadView>| {
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            if let Some(v) = host.upgrade() {
                v.update(cx, |v, cx| v.open_pair(ix, k, cx));
            }
        }
    };
    let faces: Vec<AnyElement> = pilots
        .iter()
        .enumerate()
        .map(|(k, (m, _))| {
            let eid = gpui::ElementId::Name(format!("relay-{ix}-face-{k}").into());
            let hs = hover_state(eid.clone(), window, cx);
            let h = hover_mix(&hs, window, cx);
            div()
                .id(eid)
                .debug_selector(move || format!("relay-{ix}-face-{k}"))
                .rounded_full()
                .cursor_pointer()
                .opacity(1.0 - 0.2 * h)
                .on_hover(fade_listener(hs))
                .tooltip(nova_kit::overlays::Tooltip::text(m.name().to_string()))
                .on_click(open(k, view.downgrade()))
                .child(mark(*m, RELAY_FACE, &t))
                .into_any_element()
        })
        .collect();
    let (word, who) = relay_words(out, pilots);
    // Several Pilots: their count opens a menu of them, each opening its pair's talk.
    let slot = nova_kit::overlays::AnchorSlot::new();
    let (at, host, asked) = (slot.clone(), view.downgrade(), pilots.iter().map(|p| p.0).collect::<Vec<_>>());
    let pick = move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
        cx.stop_propagation();
        let Some(rect) = at.rect(cx) else { return };
        let entries = asked
            .iter()
            .enumerate()
            .map(|(k, m)| {
                let host = host.clone();
                nova_kit::overlays::MenuEntry::Item(nova_kit::overlays::MenuItem::new(format!("relay-{ix}-pick-{k}"), nova_kit::overlays::Lead::Mark(*m), m.name().to_string()).on_select(move |_, cx| {
                    if let Some(v) = host.upgrade() {
                        v.update(cx, |v, cx| v.open_pair(ix, k, cx));
                    }
                }))
            })
            .collect();
        let placement = nova_kit::overlays::Placement::new(nova_kit::overlays::Side::Bottom, nova_kit::overlays::Align::Start).gap(6.);
        nova_kit::overlays::open_menu(format!("relay-{ix}-menu"), rect, placement, RELAY_MENU_W, entries, None, None, window, cx);
    };
    let name = div()
        .id(gpui::ElementId::Name(format!("relay-{ix}-who").into()))
        .debug_selector(move || format!("relay-{ix}-who"))
        .relative()
        .min_w_0()
        .cursor_pointer()
        .map(|d| if pilots.len() == 1 { d.on_click(open(0, view.downgrade())) } else { d.on_click(pick) })
        .child(slot.probe())
        .child(label(who, WORK_ROLE, t.text3).whitespace_nowrap().text_ellipsis().overflow_hidden());
    div()
        .debug_selector(move || format!("relay-{ix}"))
        .h(u(RELAY_H))
        .flex()
        .items_center()
        .gap(u(sp_3))
        .child(label(word, WORK_ROLE, t.text3).flex_none().whitespace_nowrap())
        .child(div().flex_none().debug_selector(move || format!("relay-{ix}-faces")).child(super::member_stack(faces, None, &t)))
        .child(name)
        .into_any_element()
}

/// A session's line in the thread (J3): a hairline card, `who`'s mark, the title, the state's word (no dot: Good
/// Company BRAND.md 2), "3 files", a chevron. The whole line opens the session.
#[allow(clippy::too_many_arguments)] // one positional arg per part of the line
fn session_line(
    who: Mark,
    title: &SharedString,
    status: Option<nova_shell::SessionStatus>,
    files: Option<u32>,
    _thread: Option<i64>,
    on: Option<(SharedString, &'static str)>,
    _used: Option<SharedString>,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let ix = ui.ix;
    let t = cx.theme().clone();
    let eid = gpui::ElementId::Name(format!("session-line-{ix}").into());
    let hs = hover_state(eid.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let host = view.downgrade();
    let word = status.map(|s| {
        let ink = if s == nova_shell::SessionStatus::Working {
            t.text2
        } else {
            s.ink(&t)
        };
        div()
            .debug_selector(move || format!("session-line-{ix}-status"))
            .flex_none()
            .flex()
            .items_center()
            .child(label(s.word(), Role::CAPTION, ink))
    });
    // One compact row on the reply's tree line, as a peer's line (no loose cards).
    div()
        .id(eid)
        .debug_selector(move || format!("session-line-{ix}"))
        .max_w(u(SESSION_LINE_MAX_W))
        .h(u(SESSION_LINE_H))
        .flex()
        .items_center()
        .gap(u(sp_4))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            if let Some(v) = host.upgrade() {
                v.update(cx, |v, cx| v.open_session_panel(ix, window, cx));
            }
        })
        .child(div().flex_none().child(mark(who, SESSION_LINE_MARK, &t)))
        .child(
            label(title.clone(), Role::SECONDARY, t.text1)
                .flex_shrink(1.)
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis(),
        )
        .children(word)
        .children(on.map(|(n, icon)| super::sessions::on_computer(n, icon, format!("session-line-{ix}-on"), cx)))
        .children(
            files.map(|n| {
                label(nova_shell::sidebar::files_text(n), Role::CAPTION, t.text3).flex_none()
            }),
        )
        .child(div().flex_none().child(icon(
            "chevron-right",
            SESSION_LINE_CHEVRON,
            mix(t.text3, t.text1, h),
        )))
        .into_any_element()
}

/// The screenshot preview inside a 110 bubble: a browser frame with three option cards and the red
/// annotation around Early access. It overflows the bubble to the right as the reference draws it.
fn screenshot(t: &Theme) -> AnyElement {
    let plan = |name: &str, price: &str| {
        div()
            .w(u(118.))
            .h(u(SCREENSHOT_OPTION_H))
            .rounded(u(nova_kit::units::radius::CARD))
            .border(nova_kit::units::hair(0.5))
            .border_color(t.border_card)
            .px(u(sp_5))
            .pt(u(sp_5))
            .flex()
            .flex_col()
            .child(label(
                name.to_string(),
                Role::META,
                t.text2,
            ))
            .child(
                label(
                    price.to_string(),
                    Role {
                        size: 17.0,
                        weight: FontWeight::SEMIBOLD,
                        mono: false,
                    },
                    t.text1,
                )
                .mt(u(sp_3)),
            )
            .child(
                div()
                    .mt(u(10.))
                    .w(u(96.))
                    .h(u(SKELETON_BAR_H))
                    .rounded(u(1.5))
                    .bg(t.fill),
            )
            .child(
                div()
                    .mt(u(sp_3))
                    .w(u(64.))
                    .h(u(SKELETON_BAR_H))
                    .rounded(u(1.5))
                    .bg(t.fill),
            )
    };
    div()
        .relative()
        .mt(u(8.))
        .w(u(459.))
        .h(u(SCREENSHOT_FRAME_H))
        .rounded(u(8.))
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_card)
        .bg(t.bg)
        .overflow_hidden()
        .child(
            div()
                .h(u(sp_11))
                .bg(t.fill)
                .px(u(sp_5))
                .flex()
                .items_center()
                .gap(u(4.))
                .child(div().size(u(5.)).rounded_full().bg(t.text3.opacity(0.5)))
                .child(div().size(u(5.)).rounded_full().bg(t.text3.opacity(0.5)))
                .child(
                    label(
                        "staging.example.com/signup",
                        Role::META,
                        t.text3,
                    )
                    .ml(u(14.)),
                ),
        )
        .child(
            div()
                .absolute()
                .left(u(15.))
                .top(u(40.))
                .flex()
                .gap(u(8.))
                .child(plan("Updates", "Weekly"))
                .child(plan("Early access", "Nov 20"))
                .child(plan("Beta", "Spring")),
        )
        // Annotation drawn by the person: the pen is the record red.
        .child(
            div()
                .absolute()
                .left(u(136.))
                .top(u(36.))
                .w(u(130.))
                .h(u(SCREENSHOT_PEN_H))
                .rounded(u(6.))
                .border(u(1.5))
                .border_color(t.record),
        )
        .child(
            div()
                .absolute()
                .left(u(174.))
                .top(u(124.))
                .h(u(sp_9))
                .px(u(sp_4))
                .rounded(u(4.))
                .bg(t.record)
                .flex()
                .items_center()
                .child(label(
                    "Make this the default",
                    Role::META,
                    gpui::white(),
                )),
        )
        .into_any_element()
}

/// A DM bubble that takes reactions (the channel's picker and pills on DM bubbles too): hovering it
/// slots the add-reaction button out beside the bubble (left of the person's, right of a Pilot's), and the pills sit
/// under it on its side. In a DM with one Pilot only Reply slots out (686).
#[allow(clippy::too_many_arguments)]
fn reactable_bubble(
    bubble: AnyElement,
    face: Option<AnyElement>,
    mine: bool,
    reactions: &[Reaction],
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let rid = gpui::ElementId::Name(format!("msg-row-{}", ui.ix).into());
    let hs = hover_state(rid.clone(), window, cx);
    let h = if ui.react_hover {
        1.0
    } else {
        hover_mix(&hs, window, cx)
    };
    // Reply sits beside add-reaction here too (a DM gets Reply too); the picker opens under the bubble,
    // its right edge on the bubble's.
    let add =
        super::reactions::affordance(ui.ix, if ui.setup { 0. } else { h }, !mine, true, ui.reacts, None, view, window, cx);
    let picker = ui
        .picker
        .as_deref()
        .filter(|_| ui.reacts)
        .map(|recent| super::reactions::picker_under(ui.ix, recent, ui.picker_out.unwrap_or(1.0), view, window, cx));
    // A zero-width anchor at the bubble's top edge: the button hangs from it, so the bubble never moves.
    let anchor = div().relative().w(px(0.)).children(add);
    let ix = ui.ix;
    let indented = face.is_some();
    // It gives way to a narrow column (a coding thread beside its pane) and wraps there, never running off the edge.
    let bubble = div()
        .relative()
        .min_w(px(0.))
        .flex_shrink(1.)
        .debug_selector(move || format!("bubble-{ix}"))
        .child(bubble)
        .children(picker);
    let row = if mine {
        div()
            .w_full()
            .flex()
            .justify_end()
            // The button keeps 8 px from the bubble, but the anchor takes no room: a long bubble starts on the column's
            // left edge, the one the replies and their "Worked for" line start on (UI lane, Nov 23: it sat 8 px in).
            .child(anchor.ml(u(-8.)).mr(u(8.)))
            .child(bubble)
    } else {
        div()
            .w_full()
            .flex()
            .items_end()
            .children(face)
            .child(div().flex_1().min_w(px(0.)).flex().child(bubble).child(anchor.ml(u(8.))))
    };
    let pills = (ui.reacts && !reactions.is_empty()).then(|| {
        let p = super::reactions::pills(ui.ix, reactions, ui.status_tip, view, window, cx);
        if mine {
            div().flex().justify_end().child(p)
        } else {
            div().when(indented, |d| d.pl(u(BUBBLE_INDENT))).child(p)
        }
    });
    div()
        .id(rid)
        .debug_selector(move || format!("msg-row-{ix}"))
        .on_hover(fade_listener(hs))
        .flex()
        .flex_col()
        .child(row)
        .children(pills)
        .into_any_element()
}

/// The line a reply answers: one quiet quoted line (a bar, the speaker, the first line of words).
fn quote_line(ix: usize, q: &super::data::Quote, words: Hsla, t: &nova_kit::Theme) -> gpui::Div {
    div()
        .debug_selector(move || format!("quote-{ix}"))
        .h(u(sp_10))
        .flex()
        .items_center()
        .gap(u(sp_4))
        .child(
            div()
                .flex_none()
                .w(u(2.))
                .h(u(sp_8))
                .rounded(u(1.))
                .bg(t.border_control),
        )
        .child(
            label(
                q.name.clone(),
                Role::SECONDARY,
                t.text2,
            )
            .flex_none(),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(label(
                    q.text.clone(),
                    Role::SECONDARY,
                    words,
                )),
        )
}

#[allow(clippy::too_many_arguments)]
/// Whether a message is the signed-in person's own.
/// A guest in a coding thread (T3 Code's guest messages): another person's words, sent as the thread's owner, so they
/// sit on the right like the person's own, under their name.
pub(crate) fn guest<'a>(who: &'a Who, ui: &ItemUi) -> Option<&'a SharedString> {
    match who {
        Who::Person { name, .. } if (ui.coding || ui.turns) && !ui.dm && !is_me(who) => Some(name),
        _ => None,
    }
}

pub fn is_me(who: &Who) -> bool {
    matches!(who, Who::Person { name, .. } if *name == Who::me().name())
}

/// A message's words as one string, a mention as its `@name`.
fn spans_text(body: &[Span]) -> String {
    body.iter()
        .map(|s| match s {
            Span::Text(x) => x.to_string(),
            Span::Mention { name, .. } => format!("@{name}"),
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn bubble(
    text: &SharedString,
    spans: &[Span],
    attachment: Option<&SharedString>,
    shot: bool,
    quote: Option<&super::data::Quote>,
    reactions: &[Reaction],
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    bubble_of(
        text, (!spans.is_empty()).then_some(spans), attachment, shot, quote, reactions, ui, view, window, cx,
    )
}

/// A bubble whose words may carry mentions (`spans`): a Pilot named in them shows its mark inline.
#[allow(clippy::too_many_arguments)]
fn bubble_of(
    text: &SharedString,
    spans: Option<&[Span]>,
    attachment: Option<&SharedString>,
    shot: bool,
    quote: Option<&super::data::Quote>,
    reactions: &[Reaction],
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = cx.theme().clone();
    let t = &theme;
    let ink = dm_ink(t);
    let fill = if ui.group || ui.turns || ui.coding { ink.mine } else { mine_fill(ui.host, t) };
    // Tests read the fill by its hex.
    let hex = { let c = fill.to_rgb(); [c.r, c.g, c.b].iter().fold(0u32, |a, v| (a << 8) | (v * 255.0).round() as u32) };
    let mut b = joined(bubble_box(true), true, ui.head).bg(fill).debug_selector(move || format!("dm-mine-fill-{hex:06x}")).flex().flex_col();
    if let Some(q) = quote {
        // A DM reply (a DM gets Reply too) carries its quoted line at the bubble's top.
        b = b.child(
            quote_line(ui.ix, q, ink.secondary, t)
                .max_w(u(360.))
                .mx(u(16.))
                .mt(u(sp_5))
                .mb(if text.is_empty() { u(sp_5) } else { u(-4.) }),
        );
    }
    if let Some(a) = attachment {
        let kind: SharedString = a
            .rsplit_once('.')
            .map(|(_, e)| e.to_uppercase())
            .unwrap_or_default()
            .into();
        b = b.p(u(sp_4)).child(
            div()
                .h(u(BUBBLE_ATTACHMENT_H))
                .pl(u(sp_3))
                .pr(u(sp_4))
                .gap(u(sp_4))
                .flex()
                .items_center()
                .rounded(u(6.5))
                .bg(t.bg)
                .border(nova_kit::units::hair(0.5))
                .border_color(t.border_control)
                .child(file_badge(kind, cx))
                .child(label(
                    a.clone(),
                    Role::BODY,
                    t.text1,
                )),
        );
    }
    if !text.is_empty() {
        // A tool, skill or file the composer linked draws as its inline chip, never as its raw token.
        let plain = [Span::Text(text.clone())];
        let words: &[Span] = spans.unwrap_or(&plain);
        // The person's own words select and copy as an answer's do: plain text took no drag. The run's key reads back as
        // this message, as an answer's ([`doc_body`]).
        let key = format!("{}:msg-{}.0", RUN_OWNER.with(|o| o.get()).unwrap_or(view.entity_id()), ui.ix);
        let body: AnyElement =
            match super::refs::has_refs(words) || super::refs::inline_mention(words) {
                true => super::refs::flow(ui.ix, words, view, window, cx),
                false => body_text(nova_kit::selectable::selectable(key, StyledText::new(text.clone())), t).into_any_element(),
            };
        b = b.px(u(BUBBLE_PAD_X)).py(u(BUBBLE_PAD_Y)).child(body);
    }
    if shot {
        b = b
            .pb(u(sp_5))
            .child(div().w(u(390.)).overflow_hidden().child(screenshot(t)));
    }
    reactable_bubble(
        b.into_any_element(),
        None,
        true,
        reactions,
        ui,
        view,
        window,
        cx,
    )
}

/// A Pilot asking the person with choices (channel-agent-question-card): the question, its choices as
/// radio rows (the suggested one says so), then Send (the picked choice answers and the turn resumes). An answer in
/// the person's own words is a reply in the thread, from the message's hover.
/// #1079: a choice row's focus handle (a tab stop), kept like the nav rows' so Tab lands on it and a test can drive the keys.
#[derive(Default)]
struct OptFocus {
    rows: std::collections::HashMap<String, gpui::FocusHandle>,
}
impl gpui::Global for OptFocus {}

pub(crate) fn q_opt_focus(sel: &str, cx: &mut App) -> gpui::FocusHandle {
    if let Some(h) = cx.try_global::<OptFocus>().and_then(|f| f.rows.get(sel)) {
        return h.clone();
    }
    let h = cx.focus_handle().tab_stop(true).tab_index(0);
    cx.default_global::<OptFocus>()
        .rows
        .insert(sel.into(), h.clone());
    h
}

pub(crate) fn question_card(
    q: &Question,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let ix = ui.ix;
    let answered = q.picked.filter(|p| *p < q.options.len());
    let glyph = match answered.map(|p| q.options[p].0.as_ref()) {
        Some("Deny") => "x",
        Some(_) => "check",
        None => "queued",
    };
    let mark = icon(glyph, 14., t.text3).debug_selector(move || format!("q-mark-{ix}-{glyph}"));
    let pager = pager(ui, view, &t);
    let mut card = div()
        .id(gpui::ElementId::Name(format!("q-card-{ix}").into()))
        .debug_selector(move || format!("q-card-{ix}"))
        .mt(u(sp_6))
        .max_w(u(POPUP_CARD_W))
        .rounded(u(nova_kit::units::radius::CARD))
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_card)
        .flex()
        .flex_col();
    if ui.page.is_some() {
        let v = view.clone();
        let focus = ui
            .pager
            .clone()
            .unwrap_or_else(|| view.read(cx).pager.clone());
        card = card.track_focus(&focus).on_key_down(move |e, window, cx| {
            if let k @ ("left" | "right") = e.keystroke.key.as_str() {
                cx.stop_propagation();
                v.update(cx, |v, cx| v.page_card(ix, k == "right", window, cx));
            }
        });
    }
    let toggle = view.clone();
    if let (Some(p), false, true) = (answered, ui.open, is_approval(q)) {
        return decided_mark(q, p, pager, ui, view, window, cx);
    }
    if let (Some(p), false) = (answered, ui.open) {
        let id = gpui::ElementId::Name(format!("q-answer-{ix}").into());
        let hs = hover_state(id.clone(), window, cx);
        let h = hover_mix(&hs, window, cx);
        let line = div()
            .h(u(nova_kit::controls::card::TITLE_H))
            .px(u(sp_9))
            .flex()
            .items_center()
            .gap(u(10.));
        return card
            .child(
                line.id(id)
                    .debug_selector(move || format!("q-answer-{ix}"))
                    .cursor_pointer()
                    .on_hover(fade_listener(hs))
                    .on_click(move |_, _, cx| toggle.update(cx, |v, cx| v.open_answer(ix, cx)))
                    .child(mark)
                    .child(
                        label(q.title.clone(), Role::BODY, t.text3)
                            .flex_1()
                            .min_w(px(0.))
                            .text_ellipsis(),
                    )
                    .child(
                        label(q.options[p].0.clone(), Role::BODY, t.text1)
                            .max_w(u(260.))
                            .text_ellipsis(),
                    )
                    .children(pager)
                    .child(icon("chevron-down", 12., mix(t.text3, t.text1, h))),
            )
            .into_any_element();
    }
    if is_approval(q) && answered.is_none() {
        return approval_pills(q, card, mark, pager, ui, view, cx);
    }
    if super::leave::is_card(q) && answered.is_none() {
        return action_pills(q, card, ui, view, window, cx);
    }
    // #1045: one 4 px grid step more under the title (12, was 8) so the title does not crowd the first choice.
    // The suggestion is the standing pick: its radio reads on and Send is armed until the person picks another row.
    // A form's field says its type in its tag: several picks toggle, a short text has no rows (the chat box takes it).
    let kind = q.other.strip_prefix(super::data::FORM_TAG).and_then(|f| f.split(':').nth(1));
    let (multi, typed) = (kind == Some("picks"), kind == Some("text"));
    let picked = if multi { (!ui.said.is_empty()).then_some(0) } else if typed { (!ui.box_empty).then_some(0) } else { ui.answer.or_else(|| suggested(q)) };
    let mut rows = div().mt(u(sp_6)).px(u(sp_4)).flex().flex_col().gap(u(2.));
    for (i, (text, _)) in q.options.iter().enumerate() {
        let id = gpui::ElementId::Name(format!("q-{ix}-{i}").into());
        let hs = hover_state(id.clone(), window, cx);
        let hovered = if ui.option_hover == Some(i) {
            1.0
        } else {
            hover_mix(&hs, window, cx)
        };
        let chosen = if multi && answered.is_none() { ui.said.iter().any(|s| s == text.as_ref()) } else { answered.map_or(picked == Some(i), |p| p == i) };
        let v = view.clone();
        let choice = text.to_string();
        // Round means pick one, everywhere; several picks are rounded squares of the same size, stroke and fill.
        let shape = |d: gpui::Div| if multi { d.rounded(u(PICKS_RADIUS)) } else { d.rounded_full() };
        let radio = if chosen {
            shape(div())
                .debug_selector(move || format!("q-on-{ix}-{i}"))
                .size(u(20.))
                .flex_none()
                .bg(t.text1)
                .flex()
                .items_center()
                .justify_center()
                .child(icon("check", 12., t.bg))
        } else {
            shape(div())
                .size(u(20.))
                .flex_none()
                .border(u(1.))
                .border_color(t.border_strong)
        };
        rows = rows.child(
            div()
                .id(id.clone())
                .debug_selector(move || format!("q-opt-{ix}-{i}"))
                .h(u(QUESTION_OPTION_H))
                .px(u(sp_5))
                .flex()
                .items_center()
                .rounded(u(radius::ROW))
                .bg(mix(
                    gpui::transparent_black(),
                    t.hover,
                    hovered.max(if chosen { 1.0 } else { 0.0 }),
                ))
                .when(answered.is_none(), |d| {
                    // #1079: a choice is a tab stop too — Enter or Space picks it like a click, with the kit ring.
                    let d =
                        d.cursor_pointer()
                            .on_hover(fade_listener(hs))
                            .on_click(move |_, _, cx| {
                                v.update(cx, |v, cx| {
                                    if multi {
                                        return v.form_toggle(ix, choice.clone(), cx);
                                    }
                                    // #1045: clicking the picked choice again clears it (Send goes inert again).
                                    if v.answers.get(&ix) == Some(&i) {
                                        v.answers.remove(&ix);
                                        cx.notify();
                                    } else {
                                        v.answer(ix, i, cx);
                                    }
                                })
                            });
                    let h = q_opt_focus(&id.to_string(), cx);
                    KeyRing::new(&id, Some(h), window, cx).on(d, 10., px(0.), &t)
                })
                .child(radio)
                .child(
                    label(text.clone(), Role::BODY, t.text1)
                        .ml(u(12.))
                        .flex_1()
                        .min_w(px(0.))
                        .text_ellipsis(),
                ),
        );
    }
    let title = label(q.title.clone(), Role::NAME, t.text1)
        .debug_selector(move || format!("q-title-{ix}"))
        .flex_1()
        .min_w(px(0.))
        .text_ellipsis();
    // The glyph stays silent on an open card (audit r5 — the hook decorated the question without saying anything);
    // once answered it carries the pick (check or x).
    let head = div()
        .pt(u(sp_8))
        .flex()
        .items_center()
        .gap(u(10.))
        .children(answered.map(|_| mark))
        .child(title)
        .children(pager)
        .when(answered.is_some(), |d| {
            d.child(
                div()
                    .id(gpui::ElementId::Name(format!("q-fold-{ix}").into()))
                    .debug_selector(move || format!("q-fold-{ix}"))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| toggle.update(cx, |v, cx| v.open_answer(ix, cx)))
                    .child(icon("chevron-up", 12., t.text3)),
            )
        });
    if answered.is_some() {
        return card.child(head).child(rows.mb(u(10.))).into_any_element();
    }
    let send = view.clone();
    // #1045: the decision's own (small) pill, the scale of the 15 px title; the 36 px one dwarfed it.
    let id = gpui::ElementId::Name(format!("q-send-{ix}").into());
    let mut go = if q.other.starts_with(super::data::FORM_TAG) && ui.page.is_some_and(|(k, n)| k < n) {
        Button::decision(id, "Next", true)
    } else {
        Button::decision(id, "Send", true)
    };
    if picked.is_none() {
        // Nothing picked and nothing suggested: drawn inert (no hover, pointer or focus) until a choice is made.
        go = go.disabled();
    }
    card.child(div().px(u(sp_9)).child(head))
        .child(rows)
        .child(
            // The answer stretches to fill the card's row.
            div()
                .debug_selector(move || format!("q-foot-{ix}"))
                .mt(u(12.))
                .mb(u(14.))
                .px(u(sp_9))
                .child(nova_kit::controls::card::decision_row_named(
                    &format!("q-row-{ix}"),
                    [(
                        format!("q-go-{ix}"),
                        go.on_click(move |_, _, cx| send.update(cx, |v, cx| v.send_answer(ix, cx))),
                    )],
                )),
        )
        .into_any_element()
}

/// A tool approval (its choices end in Deny): the person decides, there is nothing to compose.
pub(crate) fn is_approval(q: &Question) -> bool {
    q.options.last().is_some_and(|(o, _)| o.as_ref() == "Deny")
}

/// The option a question suggests: the card shows it picked from the start (audit r0/r1 — an empty radio beside
/// "Suggested" read as a dead end) and Send takes it unless the person picks another. Approvals stand back: nothing
/// runs until a pill is clicked.
/// Whether the approval `id` waiting in the hub is an agent's browser step or its ask to switch the browser on.
fn browser_ask(id: &str, cx: &App) -> bool {
    let Some(api) = nova_data::api(cx) else { return false };
    api.approvals_pending().iter().any(|p| p.id() == id && (p.tool() == "browser" || (p.tool() == "request_tools" && p.input()["tool"] == "browser")))
}

pub(crate) fn suggested(q: &Question) -> Option<usize> {
    q.options.iter().position(|(_, s)| *s)
}

/// Good Company BRAND.md 12 and 16 (Nov 19 2026; was the amber "Needs your OK" eyebrow, shield
/// tile and "..." menu): an approval is a quiet card, ink at 3.5% (white at 5.5% on dark) inside a hairline at corners
/// 20; the needs-you glyph, then the ask in one sentence, what will run in its code well, then Approve (filled ink), Always allow
/// where the ask can keep a rule, and Decline last, on the kit's decision row, 32 high and filling it. One
/// click answers.
pub const APPROVAL_R: f32 = 20.0;
pub const APPROVAL_ICON: f32 = 16.0;
/// The approval card's glyph: Needs you's, in second text (the hand did not fit). No step a
/// Pilot takes draws it (the browser's click is the pointer).
pub const APPROVAL_GLYPH: &str = nova_kit::icons::NEEDS_YOU;
/// The approval card's fill: the light grey with the signal as its hairline, one token with the
/// board's held ticket.
pub fn approval_fill(t: &Theme) -> Hsla {
    t.approval_fill()
}

fn approval_pills(
    q: &Question,
    card: gpui::Stateful<Div>,
    mark: impl IntoElement,
    pager: Option<Div>,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let ix = ui.ix;
    let glyph = div()
        .flex_none()
        .debug_selector(move || format!("q-glyph-{ix}"))
        .child(icon(APPROVAL_GLYPH, APPROVAL_ICON, t.text2));
    let title = label(q.title.clone(), Role::NAME, t.text1)
        .debug_selector(move || format!("q-title-{ix}"))
        .flex_1()
        .min_w(px(0.))
        .text_ellipsis();
    // An agent's browser ask carries a way into the browser's settings (the approval card when an agent first uses
    // it).
    // What its "Always allow" may keep (docs/CORE-API.md, Always allow scopes): a card whose yes covers that call only
    // says so and offers none; one that may keep a rule for its Pilot alone offers that or every Pilot.
    let terms = nova_data::api(cx).and_then(|api| api.approval_terms(&q.other));
    let once = terms.as_ref().and_then(|t| t.once);
    let scope = terms.as_ref().and_then(|t| t.pilot.clone().map(|(_, name)| (name, t.pilot_only)));
    let settings = browser_ask(&q.other, cx).then(|| {
        div().flex_none().debug_selector(move || format!("q-settings-{ix}")).child(
            Button::quiet_text(gpui::ElementId::Name(format!("q-settings-btn-{ix}").into()), "Browser settings").on_click(|_, w, cx| {
                crate::pages::surfaces::go(nova_shell::Route::SettingsPage(crate::pages::settings::browser::PAGE.into()), w, cx)
            }),
        )
    });
    let ask = div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(8.))
                .child(title)
                .children(pager)
                .children(settings),
        )
        .when(!q.detail.is_empty(), |h| {
            // The detail is what will run — mono at full ink so the decision reads every character (audit r3), in a
            // quiet code well so it reads as the command, not a second title.
            h.child(
                div()
                    .debug_selector(move || format!("q-detail-well-{ix}"))
                    .mt(u(sp_4))
                    .px(u(sp_4))
                    .py(u(sp_2))
                    .rounded(u(6.))
                    .bg(t.fill)
                    .max_w_full()
                    .child(
                        label(q.detail.clone(), Role::MONO_META, t.text1)
                            .debug_selector(move || format!("q-detail-{ix}"))
                            .text_ellipsis(),
                    ),
            )
        })
        .when_some(once, |h, why| h.child(div().mt(u(sp_4)).debug_selector(move || format!("q-once-{ix}")).child(label(why, Role::META, t.text2))));
    // The glyph sits on the ask's first line: the title's 20 line centres the 16 glyph.
    let head = div()
        .pt(u(sp_8))
        .px(u(sp_9))
        .flex()
        .items_start()
        .gap(u(sp_4))
        .child(glyph.mt(u(2.)))
        .child(ask);
    let _ = mark;
    let pick = |i: usize| {
        let v = view.clone();
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            v.update(cx, |v, cx| {
                v.answer(ix, i, cx);
                v.send_answer(ix, cx);
            })
        }
    };
    let last = q.options.len().saturating_sub(1);
    let main = suggested(q).filter(|i| *i != last).unwrap_or(0);
    // The decision row's buttons stretch to fill it, 32 high. The rule: Approve
    // (ink) 60 parts, then Always allow where the ask has it, then Decline last, 40 each. An ask with no rule to keep
    // (a Pilot's own card) is Approve and Decline alone.
    let id = |i: usize| gpui::ElementId::Name(format!("q-pill-btn-{ix}-{i}").into());
    let mut cells = vec![(format!("q-pill-{ix}-{main}"), Button::decision(id(main), "Approve", true).on_click(pick(main)))];
    if let Some(i) = (0..last).find(|i| *i != main).filter(|_| once.is_none()) {
        cells.push((format!("q-third-{ix}"), Button::decision(gpui::ElementId::Name(format!("q-third-btn-{ix}").into()), q.options[i].0.clone(), false).on_shelf().on_click(pick(i))));
    }
    // Whom an "Always allow" covers, picked before it is pressed: this Pilot (the default) or every Pilot and agent.
    let scope = scope.filter(|_| once.is_none() && last >= 2).map(|(name, pilot_only)| {
        let (id, v) = (q.other.to_string(), view.clone());
        div()
            .debug_selector(move || format!("q-scope-{ix}"))
            .mt(u(sp_4))
            .flex()
            .items_center()
            .gap(u(sp_4))
            .child(label(ALWAYS_FOR, Role::META, t.text2))
            .child(
                nova_kit::controls::segmented::Segmented::view(gpui::ElementId::Name(format!("q-scope-pick-{ix}").into()), [format!("Only {name}"), EVERY_PILOT.to_string()], if pilot_only { 0 } else { 1 })
                    .on_change(move |i, _, cx| {
                        if let Some(api) = nova_data::api(cx) {
                            api.approval_scope(&id, i == 0);
                        }
                        v.update(cx, |_, cx| cx.notify());
                    }),
            )
    });
    // On the card's grey the quiet answers are the white hairline pill (the grey pill vanished there and
    // Decline read as a bare word).
    cells.push((format!("q-pill-{ix}-{last}"), Button::decision(id(last), "Decline", false).on_shelf().on_click(pick(last))));
    // Pop-up decision cards share one compact width; their pills still stretch to fill the card's row.
    card.w_full()
        .max_w(u(POPUP_CARD_W))
        .rounded(u(APPROVAL_R))
        .border(px(1.))
        .border_color(t.approval_line())
        .bg(approval_fill(&t))
        .child(head)
        .child(
            div()
                .debug_selector(move || format!("q-foot-{ix}"))
                .mt(u(sp_8))
                .mb(u(sp_8))
                .px(u(sp_9))
                .child(nova_kit::controls::card::decision_row_named(&format!("q-row-{ix}"), cells))
                .children(scope),
        )
        .into_any_element()
}

/// The approval card's scope line: what an "Always allow" covers, and the choice for every Pilot and agent.
pub const ALWAYS_FOR: &str = "Always allow for";
pub const EVERY_PILOT: &str = "Every Pilot";

/// A card whose choices are things to do now (a walk-away run's plan and result, `chat::leave`): the approval's quiet
/// card, its title, what it reports in plain lines, then one pill per choice in its own words. The first is the
/// filled one; the pills share the card's width. A last of three (the one that throws work away) sits at the far
/// right, and when it is Discard it is an X with the word in its tooltip (an X reads as less of a
/// penalty than Discard); it still asks before it removes anything. One click acts; there is no
/// Send.
fn action_pills(
    q: &Question,
    card: gpui::Stateful<Div>,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let ix = ui.ix;
    let pick = |i: usize| {
        let v = view.clone();
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            v.update(cx, |v, cx| {
                v.answer(ix, i, cx);
                v.send_answer(ix, cx);
            })
        }
    };
    let mut words = div().flex().flex_col().gap(u(sp_3)).child(
        label(q.title.clone(), Role::NAME, t.text1).debug_selector(move || format!("q-title-{ix}")),
    );
    for (n, line) in q
        .detail
        .split("\n\n")
        .filter(|l| !l.trim().is_empty())
        .enumerate()
    {
        words = words.child(
            label(line.trim().to_string(), Role::SECONDARY, t.text2)
                .whitespace_normal()
                .debug_selector(move || format!("q-say-{ix}-{n}")),
        );
    }
    // The walk-away card's pills are the kit's decision row, 32 high and
    // stretched to fill it, like an approval. The rule weights the first, ink answer 60 to each quiet
    // answer's 40; Discard keeps its X before its word.
    let cells: Vec<(String, Button)> = q
        .options
        .iter()
        .enumerate()
        .map(|(i, (text, _))| {
            let b = Button::decision(gpui::ElementId::Name(format!("q-pill-btn-{ix}-{i}").into()), text.clone(), i == 0).on_click(pick(i));
            let b = if text.as_ref() == super::leave::DISCARD { b.icon("x") } else { b };
            (format!("q-pill-{ix}-{i}"), if i == 0 { b } else { b.on_shelf() })
        })
        .collect();
    // The same compact pop-up width as an approval.
    card.w_full()
        .max_w(u(POPUP_CARD_W))
        .rounded(u(APPROVAL_R))
        .border(px(1.))
        .border_color(t.approval_line())
        .bg(approval_fill(&t))
        .child(div().pt(u(sp_8)).px(u(sp_9)).child(words))
        .child(
            div()
                .debug_selector(move || format!("q-foot-{ix}"))
                .mt(u(sp_8))
                .mb(u(sp_8))
                .px(u(sp_9))
                .child(nova_kit::controls::card::decision_row_named(&format!("q-row-{ix}"), cells)),
        )
        .into_any_element()
}

/// BRAND.md 12 and 16: a decided approval folds into one mark: a grey pill, 30 high, padding 12, its words in 600 at 13,
/// no icon and no dot; who decided sits in its tooltip. Pressing it opens the card's answer again.
pub const DECIDED_H: f32 = 30.0;
const DECIDED_PAD: f32 = 12.0;
const DECIDED_ROLE: Role = Role::MARK;

fn decided_mark(
    q: &Question,
    p: usize,
    pager: Option<Div>,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let ix = ui.ix;
    let last = q.options.len().saturating_sub(1);
    let (words, key): (SharedString, &'static str) = if p == last {
        ("Declined".into(), "declined")
    } else if suggested(q) == Some(p) || (suggested(q).is_none() && p == 0) {
        ("Approved".into(), "approved")
    } else {
        (q.options[p].0.clone(), "other")
    };
    let tip = format!("{words} by you");
    let id = gpui::ElementId::Name(format!("q-answer-{ix}").into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let toggle = view.clone();
    let mark = div()
        .id(id)
        .debug_selector(move || format!("q-answer-{ix}"))
        .flex_none()
        .h(u(DECIDED_H))
        .px(u(DECIDED_PAD))
        .flex()
        .items_center()
        .rounded_full()
        .bg(mix(t.fill, t.hover, h))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .tooltip(nova_kit::overlays::Tooltip::text(tip))
        .on_click(move |_, _, cx| toggle.update(cx, |v, cx| v.open_answer(ix, cx)))
        .child(
            label(words, DECIDED_ROLE, t.text1)
                .debug_selector(move || format!("q-decided-{ix}-{key}")),
        );
    div()
        .id(gpui::ElementId::Name(format!("q-card-{ix}").into()))
        .debug_selector(move || format!("q-card-{ix}"))
        .mt(u(sp_6))
        .self_start()
        .flex()
        .items_center()
        .gap(u(8.))
        .child(mark)
        .children(pager)
        .into_any_element()
}

/// Which of a turn's questions shows, and the steps to the ones beside it: `1/4`.
fn pager(ui: &ItemUi, view: &Entity<ThreadView>, t: &Theme) -> Option<Div> {
    let ix = ui.ix;
    ui.page.map(|(k, n)| {
        let at = div()
            .debug_selector(move || format!("q-page-{ix}"))
            .child(label(format!("{k}/{n}"), Role::SECONDARY, t.text3));
        div()
            .flex()
            .items_center()
            .gap(u(2.))
            .child(page_step(ix, false, k > 1, view))
            .child(at)
            .child(page_step(ix, true, k < n, view))
    })
}

/// The Ask tray: the open question of a Pilot chat or a coding thread, flush on the chat box's top
/// edge. The question and its step when the turn asks several, then one row a choice with its number key. It has no
/// Send of its own: the chat box sends the picked choice, or the person's own words.
pub(crate) fn ask_tray(
    q: &Question,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    use nova_kit::controls::card;
    let t = cx.theme().clone();
    let ix = ui.ix;
    let multi = q.other.strip_prefix(super::data::FORM_TAG).and_then(|f| f.split(':').nth(1)) == Some("picks");
    let picked = ui.answer.or_else(|| suggested(q));
    // A long question wraps (never "..."): the head grows a line and the thread's rows end that much higher.
    let centred = (TRAY_HEAD_H - nova_kit::typeface::line_of(Role::NAME)) / 2.;
    let title = label(q.title.clone(), Role::NAME, t.text1)
        .debug_selector(move || format!("q-title-{ix}"))
        .flex_1()
        .min_w(px(0.))
        .whitespace_normal()
        .py(u(centred));
    let head = div()
        .flex_none()
        .min_h(u(TRAY_HEAD_H))
        .px(u(card::PAD))
        .flex()
        .items_start()
        .gap(u(8.))
        .child(title)
        .children(pager(ui, view, &t).map(|p| p.h(u(TRAY_HEAD_H))));
    let mut rows = div()
        .id(gpui::ElementId::Name(format!("q-rows-{ix}").into()))
        .mt(u(TRAY_HEAD_GAP))
        .px(u(sp_3))
        .max_h(u(TRAY_ROWS as f32 * card::ROW_H))
        .overflow_y_scroll()
        .flex()
        .flex_col();
    for (i, (text, _)) in q.options.iter().enumerate() {
        let id = gpui::ElementId::Name(format!("q-{ix}-{i}").into());
        let chosen = if multi { ui.said.iter().any(|s| s == text.as_ref()) } else { picked == Some(i) };
        let v = view.clone();
        let kind = if multi { card::Pick::Check } else { card::Pick::Radio };
        let row = card::option_row(id.clone(), kind, chosen, text.clone(), None, window, cx)
            .debug_selector(move || format!("q-opt-{ix}-{i}"))
            .when(chosen, |d| d.child(div().absolute().debug_selector(move || format!("q-on-{ix}-{i}"))))
            // The number that picks the row from the keyboard while the chat box is empty.
            .when(i < 9, |d| d.child(div().debug_selector(move || format!("q-key-{ix}-{i}")).child(nova_kit::controls::kbd((i + 1).to_string(), cx))))
            // A mouse pick hands the keys back to the chat box: Enter on the row itself would take the pick off again.
            .on_click(move |e, window, cx| v.update(cx, |v, cx| {
                v.pick_option(ix, i, cx);
                if !e.is_keyboard() {
                    v.composer.update(cx, |c, cx| c.focus(window, cx));
                }
            }));
        // #1079: a choice is a tab stop too: Enter or Space picks it like a click, with the kit ring.
        let h = q_opt_focus(&id.to_string(), cx);
        rows = rows.child(KeyRing::new(&id, Some(h), window, cx).on(row, card::ROW_RADIUS, px(0.), &t));
    }
    let mut tray = div()
        .id(gpui::ElementId::Name(format!("q-card-{ix}").into()))
        .debug_selector(move || format!("q-card-{ix}"))
        .w_full()
        .pt(u(TRAY_PAD_TOP))
        .pb(u(TRAY_PAD_BOTTOM))
        .rounded_t(u(nova_kit::units::radius::GROUP))
        .border_t(nova_kit::units::hair(1.))
        .border_l(nova_kit::units::hair(1.))
        .border_r(nova_kit::units::hair(1.))
        .border_color(t.border_composer)
        .bg(t.composer_box)
        .flex()
        .flex_col();
    if ui.page.is_some() {
        let v = view.clone();
        let focus = ui.pager.clone().unwrap_or_else(|| view.read(cx).pager.clone());
        tray = tray.track_focus(&focus).on_key_down(move |e, window, cx| {
            if let k @ ("left" | "right") = e.keystroke.key.as_str() {
                cx.stop_propagation();
                v.update(cx, |v, cx| v.page_card(ix, k == "right", window, cx));
            }
        });
    }
    tray.child(head).child(rows).into_any_element()
}

fn page_step(ix: usize, forward: bool, on: bool, view: &Entity<ThreadView>) -> AnyElement {
    let name = format!("q-{}-{ix}", if forward { "next" } else { "prev" });
    let id = gpui::ElementId::Name(name.clone().into());
    let v = view.clone();
    let step = Button::icon_only(
        id,
        if forward {
            "chevron-right"
        } else {
            "chevron-left"
        },
    )
    .icon_size(12.);
    let step = if on {
        step.on_click(move |_, window, cx| {
            cx.stop_propagation();
            v.update(cx, |v, cx| v.page_card(ix, forward, window, cx));
        })
    } else {
        step.disabled()
    };
    // An inert arrow still takes the click: it must not fall through to the answered line under it.
    div()
        .id(gpui::ElementId::Name(format!("{name}-hit").into()))
        .debug_selector(move || name)
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(step)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn pilot_line(
    m: Mark,
    text: &SharedString,
    citations: &[(SharedString, SharedString)],
    question: Option<&Question>,
    reactions: &[Reaction],
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let words = with_mentions(&[Span::Text(text.clone())], view, cx);
    let line = |window: &mut Window, cx: &mut App| -> AnyElement {
        wraps(reply_text(ui.ix, &format!("line-{}", ui.ix), &words, &[], view, window, cx)).into_any_element()
    };
    // BRAND.md 10: in a Pilot thread the words are a bubble and what they carry (citations, a card) hangs under it.
    let direct = ui.dm && !ui.group;
    let body = match direct && !text.is_empty() {
        true => div()
            .flex()
            .child(
                fits_in(bubble_box(false), text, PILOT_MEASURE, window)
                    .bg(dm_ink(&t).pilot)
                    .px(u(BUBBLE_PAD_X))
                    .py(u(BUBBLE_PAD_Y))
                    .child(line(window, cx)),
            )
            .into_any_element(),
        false => line(window, cx),
    };
    let mut content = div().flex_1().min_w(px(0.)).flex().flex_col().child(body);
    if !citations.is_empty() {
        let mut list = div().mt(u(sp_5)).ml(u(sp_1)).flex().flex_col().gap(u(4.));
        for (c, src) in citations {
            list = list.child(
                div()
                    .h(u(CITATION_ROW_H))
                    .flex()
                    .items_center()
                    .child(icon("brain", 12., t.text3))
                    .child(label(c.clone(), Role::MESSAGE, t.text1).ml(u(nav::ICON_GAP)))
                    .child(label(src.clone(), Role::META, t.text3).ml(u(10.))),
            );
        }
        content = content.child(list);
    }
    if let Some(q) = question {
        content = content.child(question_card(q, ui, view, window, cx));
    }
    if ui.dm && !ui.group && !text.is_empty() && question.is_none() && citations.is_empty() {
        // BRAND.md 10: a Pilot thread answers in grey bubbles on the left, one per thought, with no face beside them
        // (the top bar's pill already says who this is).
        let bubble = fits_in(bubble_box(false), text, PILOT_MEASURE, window)
            .bg(dm_ink(&t).pilot)
            .px(u(BUBBLE_PAD_X))
            .py(u(BUBBLE_PAD_Y))
            .child(line(window, cx))
            .into_any_element();
        // Another Pilot in this one's own chat (a peer answering it) speaks as a group's member does: its face beside the
        // last bubble of its run and its name over the first.
        let bubble = match ui.host.is_some_and(|h| h != m) {
            true => {
                let ix = ui.ix;
                div()
                    .flex()
                    .items_end()
                    .gap(u(8.))
                    .child(div().flex_none().w(u(PEER_FACE)).when(ui.tail, |d| d.child(div().debug_selector(move || format!("peer-face-{ix}")).child(mark(m, PEER_FACE, &t)))))
                    .child(named(m.name().into(), Some(m), bubble, ui, &t))
                    .into_any_element()
            }
            false => bubble,
        };
        return reactable_bubble(
            bubble,
            None,
            false,
            reactions,
            ui,
            view,
            window,
            cx,
        );
    }
    if !ui.dm && question.is_some() && text.is_empty() && ui.under_post {
        return div().flex().child(div().w(u(MARK_COL)).flex_none()).child(div().flex_1().min_w(px(0.)).pt(u(sp_2)).child(content)).into_any_element();
    }
    if !ui.dm && question.is_some() && text.is_empty() {
        // A card-only line still posts as its Pilot (r5: the unheaded card floated unattributed):
        // the channel post's mark and name lead it, the card hangs in its text column.
        return div()
            .flex()
            .child(
                div().w(u(MARK_COL)).flex_none().child(
                    div()
                        .size(u(POST_MARK))
                        .debug_selector(|| "post-face".into())
                        .child(mark(m, POST_MARK, &t)),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(label(m.name(), Role::NAME, t.text1))
                    .child(content),
            )
            .into_any_element();
    }
    if direct {
        // BRAND.md 10: a DM post that carries a card is its bubble, then the card, with no face beside it.
        return content.into_any_element();
    }
    div()
        .flex()
        .child(
            div().w(u(MARK_COL)).flex_none().child(
                div()
                    .size(u(POST_MARK))
                    .debug_selector(|| "post-face".into())
                    .child(mark(m, POST_MARK, &t)),
            ),
        )
        .child(content)
        .into_any_element()
}

/// The glyph a thinking row wears by what it names: a page, a file, else a command.
pub fn sub_glyph(s: &str) -> &'static str {
    let s = s.trim();
    let first = s.split_whitespace().next().unwrap_or("");
    if s.starts_with("http")
        || (first.contains('.')
            && first.contains('/')
            && !first.starts_with('.')
            && !first.starts_with('/')
            && first.split('/').next().is_some_and(|h| h.contains('.')))
    {
        "globe"
    } else if s.contains(' ') && !first.contains('/') && !first.contains('.') {
        "terminal"
    } else {
        "file"
    }
}

/// Whether an approval or a question card waits unanswered in the thread.
pub(crate) fn card_waits(items: &[Item]) -> bool {
    items.iter().any(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.picked.is_none()))
}

#[allow(clippy::too_many_arguments)]
fn thinking(
    m: Mark,
    state: nova_kit::MarkState,
    l: &SharedString,
    subs: &[SharedString],
    ix: usize,
    ui: &ItemUi,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    // BRAND.md 9: the run is one working line, closed; the chevron opens what it is reading or running as a plain list,
    // each row led by the glyph of what it is (a page, a file, a command).
    let open = view.read(cx).rail_open.contains(&ix);
    let waiting = state == nova_kit::MarkState::Waiting;
    // Audit chats-r3 #6: a card that waits in the thread already says the Pilot needs you; the line keeps its face only.
    let face_only = waiting && card_waits(&view.read(cx).model.items);
    let v = view.clone();
    // Face only: no words and no chevron (there is nothing to open while the card waits).
    // In a room the run is in the Pilot's own chat: its live line opens it there.
    let line = match (face_only, own_chat(m).filter(|_| ui.room)) {
        (true, _) => div().into_any_element(),
        (false, Some(key)) => working_line(format!("thinking-{ix}"), l.clone(), !waiting, false, move |window, cx| nova_shell::navigate(nova_shell::Route::Dm(key.clone().into()), window, cx), window, cx),
        // Nothing is listed under it (the provider sent no reads): its words alone, with no chevron to open onto nothing.
        (false, None) => staged_line(format!("thinking-{ix}"), l.clone(), !waiting, open, false, !subs.is_empty(), move |_, cx| v.update(cx, |v, cx| v.toggle_rail(ix, cx)), window, cx),
    };
    let direct = ui.dm && !ui.group;
    // In a channel the line centres on the Pilot's face beside it.
    let line = div()
        .debug_selector(move || {
            if face_only {
                "waiting-face".into()
            } else if waiting {
                "waiting-label".into()
            } else {
                "live-label".into()
            }
        })
        .flex()
        .items_center()
        .min_w(px(0.))
        .when(!direct, |d| d.h(u(POST_MARK)))
        .child(line);
    let mut content = div().flex_1().min_w(px(0.)).flex().flex_col().child(line);
    if open && !subs.is_empty() {
        content = content.child(
            drop_rows(
                subs.iter().enumerate().map(|(i, s)| {
                    let glyph = sub_glyph(s);
                    div()
                        .debug_selector(move || format!("thinking-sub-{i}-{glyph}"))
                        .h(u(WORK_LINE_H))
                        .flex()
                        .items_center()
                        .gap(u(8.))
                        .child(icon(glyph, STEP_GLYPH, t.text3))
                        // The label never shrinks on its own: it is cut at the row's end in a box that does.
                        .child(
                            div().flex_shrink(1.).min_w(px(0.)).child(
                                label(s.clone(), Role::SECONDARY, t.text2)
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .debug_selector(move || format!("thinking-sub-words-{i}")),
                            ),
                        )
                        .into_any_element()
                }),
                &t,
            )
            .debug_selector(|| "thinking-rail".into()),
        );
    }
    // A coding thread is T3 Code's surface (DECISIONS, the four surfaces): the working line
    // stands on the column's edge with no Pilot face, which belongs to the Pilot chat.
    if ui.coding || ui.turns || (direct && !ui.pilot_chat) {
        return content.into_any_element();
    }
    // Under the Pilot's own post the post names it: no second face.
    if !direct && ui.under_post {
        return div().flex().child(div().w(u(MARK_COL)).flex_none()).child(content).into_any_element();
    }
    if direct {
        return live_face_row(m, state, ix, content, view, window, cx);
    }
    // In a room the live row stands where the Pilot's report will land: its face at a post's size, so the report
    // takes its place without a jump.
    let face = match ui.room {
        true => nova_kit::icons::live_face(m, state, POST_MARK, t.bg, window, cx),
        false => live_mark(m, state, POST_MARK, t.bg, window, cx),
    };
    div()
        .flex()
        .child(
            div().w(u(MARK_COL)).flex_none().child(
                div()
                    .w(u(POST_MARK))
                    .debug_selector(|| "live-face".into())
                    .child(face),
            ),
        )
        .child(content)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn aside(
    m: Mark,
    question: &SharedString,
    answer: Option<&SharedString>,
    thread: Option<i64>,
    ix: usize,
    view: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let reply: AnyElement = match answer {
        // The answer is Markdown like any reply, wrapping in the column; the mark sits on its first line.
        Some(a) => div()
            .flex()
            .items_start()
            .child(div().flex_none().pt(u(sp_2)).child(mark(m, 16., &t)))
            .child(
                div()
                    .ml(u(10.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(markdown::view(
                        &format!("aside-{ix}"),
                        &super::markdown::doc(a),
                        body_look(&t),
                        cx,
                    )),
            )
            .into_any_element(),
        None => div()
            .flex()
            .items_center()
            .child(live_mark(
                m,
                nova_kit::MarkState::Thinking,
                16.,
                t.bg,
                window,
                cx,
            ))
            .child(
                shimmer_text(
                    "Answering on the side",
                    Role::MESSAGE,
                    t.text3,
                    t.text1,
                    true,
                    window,
                    cx,
                )
                .ml(u(10.)),
            )
            .into_any_element(),
    };
    div()
        .ml(u(MARK_COL))
        .pl(u(sp_6))
        .border_l(u(1.))
        .border_color(t.hairline)
        .flex()
        .flex_col()
        .gap(u(8.))
        // The question opens the side thread it was asked in (the person's data only).
        .child(
            div()
                .id(gpui::ElementId::Name(format!("aside-open-{ix}").into()))
                .debug_selector(move || format!("aside-open-{ix}"))
                .when(thread.is_some(), |d| {
                    let host = view.downgrade();
                    // S1b: beside the conversation, in the reply panel.
                    d.cursor_pointer().on_click(move |_, window, cx| {
                        side_thread(ix, thread, Link::Aside(thread), &host, window, cx)
                    })
                })
                .h(u(sp_10))
                .flex()
                .items_center()
                .child(
                    div()
                        .flex_none()
                        .h(u(sp_9))
                        .px(u(sp_3))
                        .rounded(u(4.))
                        .bg(t.fill)
                        .flex()
                        .items_center()
                        .child(mono("/btw", 12., t.text3)),
                )
                .child(
                    label(question.clone(), Role::SECONDARY, t.text2)
                        .ml(u(8.))
                        .flex_1()
                        .min_w(px(0.))
                        .text_ellipsis(),
                ),
        )
        .child(
            div()
                .min_h(u(ASIDE_LINE_H))
                .flex()
                .items_center()
                .child(div().flex_1().min_w(px(0.)).child(reply)),
        )
        .into_any_element()
}

/// A face for goal step owners and mentions, on `surface` (a mark paints its eyes against it).
pub fn face(f: &Face, size: f32, surface: Hsla, t: &Theme) -> AnyElement {
    match f {
        Face::Mark(m) => mark_on(*m, size, surface, t),
        Face::Person { initials, fill } => avatar(initials.clone(), size, *fill).into_any_element(),
        Face::Icon(g) => icon(g, size, t.text3).into_any_element(),
        Face::Device { .. } => icon("laptop", size, t.text3).into_any_element(),
    }
}

/// The empty DM hero's face (Grok Bot's bot hero): the Pilot's face itself at the Details head's size, over its name.
pub const HERO_FACE: f32 = 56.0;

/// The empty DM hero's face with the pilot's live state.
pub fn hero_mark(m: Mark, state: nova_kit::MarkState, window: &mut Window, cx: &App) -> AnyElement {
    head_face("dm-hero-face", m, state, HERO_FACE, window, cx)
}

pub fn label_row(text: impl Into<SharedString>, role: Role, color: Hsla) -> Div {
    styled(role, color).child(text.into())
}

#[cfg(test)]
mod route_tests {
    use super::*;
    use crate::chat::data::{ChatSource, Fixtures, RealRef};
    use crate::pages::surfaces::{real_route, thread_route, Open};
    use nova_shell::Route;

    /// Secondary card actions stay quiet grey pills, while the connect card keeps one
    /// state line; a sign-in under way or a failure still says what happened there.
    #[test]
    fn card_actions_are_quiet_and_connect_keeps_one_state_line() {
        for t in [nova_kit::theme::Theme::light(), nova_kit::theme::Theme::dark()] {
            // Contract change (the pop-ups follow one protocol): the grey pill is the raised hover, so it reads on a
            // dark pop-up too; in light it is the same grey.
            assert_eq!(card_action("a", "Allow in Settings").chrome(&t, 0.), (t.hover_raised, None), "the quiet grey pill");
        }
        assert_eq!(connect_why(None), None, "no live sign-in: the card falls back to its quiet state");
        let failed = nova_data::seq_shell::providers::Connect::Failed { reason: "The browser closed.".into() };
        assert_eq!(connect_why(Some(&failed)).as_deref(), Some("The browser closed."), "a failure says why");
    }

    /// 104: the hand-off block folds to one trace line: who worked, the hand-offs counted once,
    /// the time summed, the running step live, the sheet it made kept; the person's ask is never part of it.
    #[test]
    fn a_hand_off_chain_folds_to_one_trace_with_its_live_step_and_product() {
        let items = crate::chat::data::items_104();
        assert_eq!(chain(&items, 0), None, "the person's ask stays its own row");
        let r = chain(&items, 3).expect("104 hands off");
        assert_eq!(
            r,
            1..items.len(),
            "every peer row and hand-off of the turn is one chain"
        );
        assert!(
            (1..items.len()).all(|i| chain(&items, i) == Some(r.clone())),
            "each row finds the same chain"
        );
        let tr = trace(&items[r]);
        assert_eq!(tr.marks, vec![Mark::Lead, Mark::Shipper, Mark::Scout]);
        assert_eq!((tr.handoffs, tr.seconds), (2, 100));
        assert_eq!(tr.live.as_deref(), Some("Scout watching"));
        assert_eq!(
            tr.products
                .iter()
                .map(|c| c.kind.to_string())
                .collect::<Vec<_>>(),
            ["Sheet"]
        );
        assert_eq!(trace_meta(&tr).as_ref(), "2 hand-offs");
        assert_eq!(
            (
                worked_for(100).as_str(),
                worked_for(40).as_str(),
                worked_for(60).as_str()
            ),
            ("1m 40s", "40s", "1m")
        );
        assert_eq!(
            (seconds("1m 20s"), seconds("now"), seconds("2h")),
            (80, 0, 7200)
        );
        // A lone peer's work with no hand-off is not a chain: its own Worked row stays.
        let lone = vec![items[0].clone(), items[1].clone()];
        assert_eq!(chain(&lone, 1), None);
        // 104r: a hand-off and the peer's post under the reporting Pilot fold; the report after them stays.
        let report = crate::chat::data::items_report();
        assert_eq!(chain(&report, 2), Some(2..4));
        assert_eq!(
            (chain(&report, 1), chain(&report, 4)),
            (None, None),
            "the reporter's own posts stay"
        );
        let tr = trace(&report[2..4]);
        assert_eq!(
            trace_head(&tr),
            "Lead, Shipper",
            "no recorded time: who took part, never Worked 0s"
        );
        assert_eq!(
            (tr.marks, tr.handoffs, tr.products.len()),
            (vec![Mark::Lead, Mark::Shipper], 1, 1)
        );
        // A single hand-off row is already one line: nothing to fold.
        let one = vec![report[0].clone(), report[2].clone()];
        assert_eq!(chain(&one, 1), None);
    }

    /// Reason R5 (Nov 15 2026): a message body reads at the kit's message role (14/20), and the author line's time is
    /// meta in the UI face, never monospace.
    /// The sidebar must not look small beside the chat's fonts. The sidebar's rows draw through the
    /// kit's roles, which follow the person's text size; the chat's prose was set at the bare message size, so on Small
    /// the two drifted apart (a 15 message beside 13.4 rows). One ramp at every size: the message stays 15 to the row's 14.
    #[test]
    fn chat_prose_follows_the_text_size_like_the_sidebar_rows() {
        let t = Theme::light();
        for size in nova_kit::typeface::TextSize::ALL {
            nova_kit::typeface::set_launch_text_size(size);
            let look = body_look(&t);
            let row = nova_kit::typeface::scaled(Role::ROW.size);
            assert_eq!(look.size, nova_kit::typeface::scaled(Role::MESSAGE.size), "{size:?}: the prose is a scaled message role");
            assert_eq!(look.line, nova_kit::typeface::line_px(Role::MESSAGE), "{size:?}: its line is the role's line at that size");
            assert!((look.size / row - Role::MESSAGE.size / Role::ROW.size).abs() < 1e-3, "{size:?}: the message and the sidebar row keep one ratio");
        }
        nova_kit::typeface::set_launch_text_size(nova_kit::typeface::TextSize::Default);
    }

    #[test]
    fn the_message_body_is_the_kit_message_role_and_the_time_is_not_mono() {
        let look = body_look(&nova_kit::Theme::light());
        assert_eq!((look.size, look.line), (Role::MESSAGE.size, nova_kit::typeface::MESSAGE_LINE));
        let src = include_str!("items.rs");
        assert!(
            !src.contains(concat!("mono(time", ".clone()")),
            "the author line's time is not monospace"
        );
        assert!(
            !src.contains(concat!("text_size(u(15.)).line_height(u(", "23.))")),
            "no hand-set 15/23 body left"
        );
    }

    /// A bubble rounds at the kit's bubble radius with its tail corner at the bottom on its sender's side, the person's
    /// on the right, a Pilot's on the left. Contract change: it reads the kit tokens, which carry
    /// Reason's numbers, instead of pinning BRAND's old 20 and 10 by 16 here.
    #[test]
    fn the_bubble_rounds_at_the_kit_bubble_radius() {
        use nova_kit::units::{radius, thread};
        let (r20, r6): (gpui::AbsoluteLength, gpui::AbsoluteLength) = (u(radius::BUBBLE).into(), u(radius::BUBBLE_TAIL).into());
        let mut mine = bubble_box(true);
        let r = mine.style().corner_radii.clone();
        assert_eq!(
            [r.top_left, r.top_right, r.bottom_left, r.bottom_right],
            [Some(r20), Some(r20), Some(r20), Some(r6)],
            "the person's: 6 at the bottom right"
        );
        let mut theirs = bubble_box(false);
        let r = theirs.style().corner_radii.clone();
        assert_eq!(
            [r.top_left, r.top_right, r.bottom_left, r.bottom_right],
            [Some(r20), Some(r20), Some(r6), Some(r20)],
            "a Pilot's: 6 at the bottom left"
        );
        assert_eq!(
            (BUBBLE_PAD_Y, BUBBLE_PAD_X, BUBBLE_GAP, TURN_GAP),
            (thread::BUBBLE_PAD_Y, thread::BUBBLE_PAD_X, 8.0, TURN_GAP),
            "the kit's padding and turn gap, 8 between one speaker's bubbles"
        );
    }

    /// "Hi" at 5:34 PM and the same person's next line at 5:35 PM are one run under one
    /// name and time; a line more than a few minutes later, another speaker's, or a Pilot's first post after joining
    /// starts its own.
    #[test]
    fn a_speakers_posts_within_a_few_minutes_group_under_one_name_and_time() {
        let me = |time: &str| Item::message(Who::me(), time, vec![crate::chat::data::t("hi")]);
        assert!(continues(&me("5:34 PM"), &me("5:35 PM")));
        assert!(continues(&me("17:34"), &me("17:34")));
        assert!(continues(&me("11:58 AM"), &me("12:01 PM")), "across noon");
        assert!(
            !continues(&me("5:34 PM"), &me("5:44 PM")),
            "ten minutes later starts a new run"
        );
        assert!(!continues(&me("5:35 PM"), &me("5:34 PM")));
        assert!(
            !continues(
                &me("5:34 PM"),
                &Item::message(Who::priya(), "5:34 PM", vec![])
            ),
            "another speaker"
        );
        let pilot =
            |time: &str, joined: bool| match Item::message(Who::Pilot(Mark::Scout), time, vec![]) {
                Item::Message {
                    who,
                    time,
                    body,
                    chip,
                    brain,
                    replies,
                    error,
                    rate_limit,
                    work,
                    products,
                    id,
                    reactions,
                    ..
                } => Item::Message {
                    who,
                    time,
                    body,
                    chip,
                    brain,
                    replies,
                    error,
                    rate_limit,
                    work,
                    products,
                    joined,
                    id,
                    reactions,
                    quote: None,
                },
                other => other,
            };
        assert!(continues(&pilot("9:00", false), &pilot("9:02", false)));
        assert!(!continues(&me("9:00"), &pilot("9:00", true)));
    }

    fn stored(id: Option<i64>) -> ThreadModel {
        let mut m = Fixtures.thread("site-launch");
        m.key = "t7".into();
        m.real = Some(RealRef {
            thread_id: id,
            agent: "claude".into(),
            ..Default::default()
        });
        m
    }

    /// The person talks to one Pilot; the work it hands to others sits under its message.
    #[test]
    fn a_peers_work_nests_under_the_reporting_pilot() {
        let n = |items: Vec<Item>| {
            (0..items.len())
                .map(|i| nested(&items, i))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            n(crate::chat::data::items_104()),
            [false, false, true, true, true, true],
            "the handoffs, Shipper and Scout sit under Lead"
        );
        assert_eq!(
            n(crate::chat::data::items_102()),
            [false, false, false, true],
            "Scout's work sits under Lead's reply"
        );
        assert_eq!(
            n(vec![Item::message(
                Who::Pilot(Mark::Scout),
                "10:00",
                vec![]
            )]),
            [false],
            "a lone Pilot reports itself"
        );
    }

    /// Owner's review (Nov 5 2026, 19:57Z): the thread-open glyph is the new one and sits once per nested block (the
    /// handoff row, else the first peer); an Output opens inside the app, a sheet as its file in the thread's pane and
    /// a page in the preview, and the pane reads that route back as the file.
    #[test]
    fn the_thread_glyph_shows_once_per_block_and_an_output_opens_in_the_app() {
        let once = |items: Vec<Item>| {
            (0..items.len())
                .map(|i| opens_thread(&items, i))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            once(crate::chat::data::items_104()),
            [false, false, true, false, false, false],
            "only the first handoff of the block"
        );
        assert_eq!(
            once(crate::chat::data::items_report()),
            [false, false, true, false, false],
            "the handoff, not Shipper's line too"
        );
        assert_eq!(
            once(crate::chat::data::items_102()),
            [false, false, false, true],
            "no handoff: the first peer"
        );
        assert_eq!(
            nova_kit::icons::path_at("thread-open", 12.),
            Some("icons/thread-open.12.svg"),
            "the sharp 12 px master"
        );
        assert!(
            nova_kit::icons::path("output").is_some(),
            "the Output glyph is drawn"
        );
        use crate::pages::surfaces::{Open, PreviewOf};
        use nova_shell::Route;
        let written = std::path::Path::new("C:/tmp/sequence-artifacts/7/launch-checklist.csv");
        let route = artifact_route(7, "csv", written);
        let Route::Surface(host, key) = &route else {
            panic!("{route:?}")
        };
        assert_eq!(
            **host,
            Route::Channel("t7".into()),
            "in the thread, inside the app"
        );
        assert_eq!(
            Open::parse(key),
            Some(Open::File(
                "C:/tmp/sequence-artifacts/7/launch-checklist.csv".into()
            )),
            "the pane opens the sheet"
        );
        let page = artifact_route(7, "html", written);
        assert!(
            matches!(&page, Route::Surface(_, k) if Open::parse(k) == Some(Open::Preview(PreviewOf::Desktop))),
            "{page:?}"
        );
        let t = nova_kit::Theme::light();
        // Rewritten for Good Company (check 3: colour on screen is a Pilot or a person): a sheet read green and a doc
        // blue; every kind is the quiet ink now.
        assert_eq!(
            (
                output_ink("Sheet", &t),
                output_ink("Doc", &t),
                output_ink("Page", &t)
            ),
            (t.text2, t.text2, t.text2)
        );
        assert!(
            output_ink("Sheet", &t) != t.ok && output_ink("Doc", &t) != t.primary,
            "control: the old tints differ from the ink"
        );
    }

    /// Owner's 104r review (Nov 5 2026): anything active shimmers and moves; the product the peer made and the report
    /// carries shows once, as the report's Output card, and the peer's line drops its chip.
    #[test]
    fn a_working_peer_moves_and_the_shared_product_is_one_output_card() {
        let working = crate::chat::data::items_working();
        assert_eq!(
            working.iter().map(super::working).collect::<Vec<_>>(),
            [false, false, false, true],
            "Shipper works: its line shimmers, its mark moves"
        );
        let report = crate::chat::data::items_report();
        assert!(
            !report.iter().any(super::working),
            "a finished turn is still"
        );
        assert_eq!(
            (0..report.len())
                .map(|i| outputs(&report, i))
                .collect::<Vec<_>>(),
            [vec![], vec![], vec![], vec![], vec![0]],
            "the report's sheet is its Output"
        );
        assert_eq!(
            (0..report.len())
                .map(|i| reported(&report, i))
                .collect::<Vec<_>>(),
            [false, false, false, true, false],
            "Shipper's line drops the chip"
        );
        // A product only the report made stays a chip; one only the peer made stays on the peer's line.
        let mut alone = report.clone();
        if let Item::Message { products, .. } = &mut alone[4] {
            products[0].open = "artifact/other".into();
        }
        assert!(outputs(&alone, 4).is_empty() && !reported(&alone, 3));
        // The next turn's report never takes this turn's product.
        let mut next = report.clone();
        next.insert(4, Item::message(Who::me(), "10:52", vec![]));
        assert!(outputs(&next, 5).is_empty() && !reported(&next, 3));
    }

    /// Contract change (Good Company BRAND.md 9, Nov 19 2026; was the owner's Nov 5 "worked 52s, read 4 files"): a
    /// finished run's line says how long it took; what it did is in the steps the chevron opens.
    #[test]
    fn the_work_line_says_how_long_and_what() {
        assert_eq!(work_summary("52s").as_ref(), "Worked for 52s");
        assert_eq!(work_summary("6 min").as_ref(), "Worked for 6 min");
        assert_eq!(work_summary("0s").as_ref(), "Worked for 1s");
    }

    /// Contract change (no diff in the chat at all): a finished coding run no longer says which files
    /// it changed under its line (Round 3's "2 files changed | +30 -5"); the thread's panel carries its +/- instead
    /// (`live_run_fold_tests`). Its words for a group of steps in a row are T3 Code's.
    #[test]
    fn a_group_of_steps_says_what_it_did_in_t3_codes_words() {
        let step = |glyph: &'static str| Step { glyph, text: "x".into(), meta: None, running: false, failed: false, opens: None, call: None };
        assert_eq!(group_words(&[step("play")]), "Ran 1 command");
        assert_eq!(group_words(&[step("play"), step("play")]), "Ran 2 commands");
        assert_eq!(group_words(&[step("play"), step("globe"), step("play"), step("globe"), step("wrench")]), "Ran 2 commands, used the web 2 times, and performed 1 other action");
        assert_eq!(group_words(&[step("file"), step("code")]), "Read 1 file and edited 1 file");
        assert_eq!(group_words(&[step("code"), step("file"), step("code")]), "Edited 2 files and read 1 file", "in the order the run did them");
        assert_eq!(group_glyph(&[step("play"), step("play")]), "terminal", "commands alone wear the terminal");
        assert_eq!(group_glyph(&[step("file"), step("file")]), "file");
        assert_eq!(group_glyph(&[step("play"), step("file")]), "wrench", "a mixed group wears the tool");
        let thought = Step { glyph: THOUGHT, ..step("play") };
        let steps = [step("play"), step("play"), thought.clone(), step("file"), thought, step("play"), step("search")];
        assert_eq!(pieces(&steps, true), [Piece::Group(0..2), Piece::One(2), Piece::One(3), Piece::One(4), Piece::Group(5..7)], "a thought stands between the groups; a lone step is its own row");
        assert_eq!(pieces(&steps, false), (0..7).map(Piece::One).collect::<Vec<_>>(), "only a coding thread groups");
    }

    /// Contract change (Round 3, T3 Code parity): a finished run's closed line also counts what it did, in words after
    /// the time ("Worked for 42s, 3 searches, 2 reads, 1 edit"); thinking and plain tool calls are not counted.
    #[test]
    fn a_closed_work_line_counts_what_the_run_did() {
        let step = |glyph: &'static str| Step { glyph, text: "x".into(), meta: None, running: false, failed: false, opens: None, call: None };
        let steps = [step("search"), step("file"), step("search"), step("code"), step("lightbulb"), step("file"), step("search"), step("wrench")];
        assert_eq!(step_tally(&steps).as_deref(), Some("3 searches, 2 reads, 1 edit"));
        assert_eq!(step_tally(&[step("play")]).as_deref(), Some("1 command"));
        assert_eq!(step_tally(&[step("globe"), step("file"), step("globe")]).as_deref(), Some("1 read, 2 pages"));
        assert_eq!(step_tally(&[step("lightbulb"), step("wrench")]), None, "nothing countable: the time alone");
        assert_eq!(step_tally(&[]), None);
    }

    #[test]
    fn samples_lead_to_the_reference_thread_only_under_scenes() {
        let m = Fixtures.thread("site-launch");
        let thread = thread_route(&Open::Changes);
        assert_eq!(
            link_route(Link::Replies(None), &m, true),
            Some(thread.clone()),
            "replies open the coding thread"
        );
        // A file opens beside the channel it was posted in, not in another thread.
        match link_route(Link::Chip("file/docs/launch-plan.md"), &m, true) {
            Some(Route::Surface(host, key)) => assert_eq!(
                (*host, key.as_ref()),
                (
                    Route::Channel("site-launch".into()),
                    "file/docs/launch-plan.md"
                )
            ),
            r => panic!("a file chip opens the file in the pane beside its channel: {r:?}"),
        }
        assert_eq!(
            link_route(Link::Chip("changes"), &m, true),
            Some(thread.clone()),
            "the coding changes stay the coding thread's"
        );
        assert_eq!(
            link_route(Link::Chip("canvas"), &m, true),
            Some(Route::Surface(
                Box::new(Route::Channel("site-launch".into())),
                "canvas".into()
            ))
        );
        for link in [
            Link::Chip("changes"),
            Link::Chip("canvas"),
            Link::Replies(None),
            Link::Aside(None),
        ] {
            assert_eq!(
                link_route(link, &m, false),
                None,
                "an empty run never opens the reference thread: {link:?}"
            );
        }
    }


    /// A provider artifact link is a Browser-tab web surface inside Nova; other web links stay outside links.
    #[test]
    fn a_provider_artifact_link_opens_as_the_browser_tab_inside_nova() {
        let url = "https://claude.ai/artifacts/0fd2f4f0-example";
        assert!(provider_artifact_url(url));
        assert!(provider_artifact_url("https://claude.ai/code/artifact/abc"));
        assert!(!provider_artifact_url("https://staging.example.com/signup"));
        let key = format!("web/{url}");
        let open = Open::parse(&key).unwrap();
        assert_eq!(open, Open::Web(url.into()));
        assert_eq!(open.key(), key);
        let m = stored(Some(7));
        assert_eq!(
            link_route(Link::Chip(&format!("web/{url}")), &m, false),
            Some(real_route(7, &Open::Web(url.into()))),
            "the transcript link opens the Browser tab inside the app, never outside"
        );
        assert_eq!(Open::parse("web/file:///etc/passwd"), None, "negative control: only http(s)");
    }

    #[test]
    fn a_stored_thread_opens_its_own_surfaces_and_threads() {
        let m = stored(Some(7));
        let file = Open::File("docs/launch-plan.md".into());
        for sample in [true, false] {
            assert_eq!(
                link_route(Link::Chip("file/docs/launch-plan.md"), &m, sample),
                Some(real_route(7, &file))
            );
            assert_eq!(
                link_route(Link::Chip("changes"), &m, sample),
                Some(real_route(7, &Open::Changes))
            );
            assert_eq!(
                link_route(Link::Chip("canvas"), &m, sample),
                Some(real_route(7, &Open::Canvas))
            );
            assert_eq!(
                link_route(Link::Replies(Some(9)), &m, sample),
                Some(Route::Thread("t7".into(), "t9".into()))
            );
            assert_eq!(
                link_route(Link::Aside(Some(12)), &m, sample),
                Some(Route::Thread("t7".into(), "t12".into())),
                "a /btw opens its side thread"
            );
            assert_eq!(link_route(Link::Replies(None), &m, sample), None);
        }
        assert_eq!(
            link_route(Link::Chip("changes"), &stored(None), true),
            None,
            "a new thread has nothing to open yet"
        );
    }
}

#[cfg(test)]
mod replies_hover_tests {
    use super::*;

    /// An answer's "Did" and "Next" lines lost their labels, so each starts as a sentence.
    #[test]
    fn an_answers_lines_start_as_sentences() {
        assert_eq!(sentence("wrote the page"), "Wrote the page");
        assert_eq!(sentence("point it at main."), "Point it at main.");
        assert_eq!(sentence("Already one."), "Already one.");
        assert_eq!(sentence(""), "");
    }

    /// Channels like Slack (Nov 23 2026): at rest a replies row ends on its last reply's time in the quiet ink; under
    /// the pointer it says where it goes, "View thread" in the text ink; with no last reply it rests on the count.
    #[test]
    fn the_replies_row_says_view_thread_under_the_pointer() {
        let last: SharedString = "Last reply 2m ago".into();
        assert_eq!(replies_tail(&last, 0.0), Some((last.clone(), false)));
        assert_eq!(replies_tail(&last, 0.49), Some((last.clone(), false)), "it holds until the hover is half in");
        assert_eq!(replies_tail(&last, 0.5), Some(("View thread".into(), true)));
        assert_eq!(replies_tail(&"".into(), 1.0), Some(("View thread".into(), true)), "the way in shows with no last reply too");
        assert_eq!(replies_tail(&"".into(), 0.0), None);
    }
}

#[cfg(test)]
mod run_tests {
    use super::*;
    use crate::chat::data::t;
    use gpui::{Styled, TestAppContext};

    /// Instagram and X DMs: in a person's DM a sender's lines are one run, their disc beside the run's last bubble only.
    /// Control: a line from the other side between them ends the run, so each keeps its disc.
    #[gpui::test]
    fn a_persons_run_wears_one_disc_beside_its_last_bubble(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Priya Shah".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        let view = vcx.update(|_, cx| crate::chat::thread("dm:Priya Shah", cx));
        let priya = |s: &str| Item::message(Who::priya(), "10:12", vec![t(s)]);
        for (items, want) in [
            (vec![priya("Did the copy land?"), priya("Alex asked."), Item::bubble("Yes.")], [false, true]),
            (vec![priya("Did the copy land?"), Item::bubble("Yes."), priya("Alex asked.")], [true, true]),
        ] {
            let ix_last = if want[0] { 2 } else { 1 };
            view.update(vcx, |v, cx| {
                v.model.items = items;
                cx.notify();
            });
            nova.update(vcx, |_, cx| cx.notify());
            vcx.update(|window, cx| window.draw(cx).clear(cx));
            vcx.run_until_parked();
            let got = [vcx.debug_bounds("bubble-mark-0").is_some(), vcx.debug_bounds(if ix_last == 2 { "bubble-mark-2" } else { "bubble-mark-1" }).is_some()];
            assert_eq!(got, want, "discs on the run's last bubble only");
        }
    }


    /// A Claude artifact URL in Markdown becomes a local Nova link to the Browser-tab surface; an ordinary web URL
    /// keeps Markdown's outside-link behavior.
    #[gpui::test]
    fn a_provider_artifact_markdown_link_is_rewritten_to_nova(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Priya Shah".into()), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        let view = vcx.update(|_, cx| crate::chat::thread("dm:Priya Shah", cx));
        let doc = crate::chat::markdown::doc("See [the artifact](https://claude.ai/artifacts/abc) and [the site](https://example.com/).");
        let linked = vcx.update(|_, cx| file_links(&doc, &view, cx)).expect("the artifact link is rewritten");
        fn links(bs: &[nova_kit::markdown::Block], out: &mut Vec<String>) {
            for b in bs {
                match b {
                    nova_kit::markdown::Block::Paragraph(rs) | nova_kit::markdown::Block::Heading(_, rs) => {
                        out.extend(rs.iter().filter_map(|r| r.style.link.as_ref().map(ToString::to_string)))
                    }
                    nova_kit::markdown::Block::List { items, .. } => items.iter().for_each(|i| links(i, out)),
                    nova_kit::markdown::Block::Quote(i) => links(i, out),
                    nova_kit::markdown::Block::Table { head, rows } => {
                        head.iter().for_each(|c| out.extend(c.iter().filter_map(|r| r.style.link.as_ref().map(ToString::to_string))));
                        rows.iter().flatten().for_each(|c| out.extend(c.iter().filter_map(|r| r.style.link.as_ref().map(ToString::to_string))));
                    }
                    nova_kit::markdown::Block::Code { .. } | nova_kit::markdown::Block::Rule => {}
                }
            }
        }
        let mut got = Vec::new();
        links(&linked.0, &mut got);
        assert!(got.iter().any(|l| l.starts_with(markdown::LOCAL_LINK) && l.contains("|web/https://claude.ai/artifacts/abc")), "{got:?}");
        assert!(got.iter().any(|l| l == "https://example.com/"), "ordinary web links are unchanged: {got:?}");
    }

    /// The person's own run joins too: past its first, a bubble's top right is the 6 px corner.
    #[test]
    fn a_run_of_bubbles_joins_on_the_senders_side() {
        assert!(same_speaker(&Item::bubble("a"), &Item::bubble("b")), "the person's bubbles are one run");
        // Contract change: the corners are the kit's bubble tokens (Reason's 18), not BRAND's old 20.
        let (r20, r6) = (gpui::AbsoluteLength::from(u(nova_kit::units::radius::BUBBLE)), gpui::AbsoluteLength::from(u(nova_kit::units::radius::BUBBLE_TAIL)));
        let mut d = joined(bubble_box(true), true, false);
        let r = d.style().corner_radii.clone();
        assert_eq!([r.top_left, r.top_right, r.bottom_right, r.bottom_left], [Some(r20), Some(r6), Some(r6), Some(r20)]);
        let mut d = joined(bubble_box(false), false, true);
        let r = d.style().corner_radii.clone();
        assert_eq!([r.top_left, r.top_right, r.bottom_right, r.bottom_left], [Some(r20), Some(r20), Some(r20), Some(r6)], "a run's first is a plain bubble");
    }
}

#[cfg(test)]
mod connect_target_tests {
    use super::*;
    use nova_data::seq_shell::connectors::{CatalogRow, ToolState, CATALOG};

    fn rows(installed: Option<&str>) -> Vec<CatalogRow> {
        CATALOG
            .iter()
            .map(|k| CatalogRow {
                known: k.clone(),
                state: ToolState::Available,
                connector: (k.id == "gmail").then(|| installed.map(str::to_string)).flatten(),
                brought_by: None,
                why: None,
            })
            .collect()
    }

    /// A Pilot's card can name the catalogue id before install: Gmail installs then signs in; an installed row signs
    /// in by its connector id; a token connector opens its Settings row; an unknown id keeps the old direct behavior.
    #[test]
    fn a_connect_card_resolves_catalogue_and_installed_connector_ids() {
        let missing = rows(None);
        assert_eq!(
            connect_target(&missing, "gmail"),
            ConnectTarget::SignIn { connector: "gmail".into(), install: Some("gmail".into()) }
        );
        assert_eq!(connect_target(&missing, "github"), ConnectTarget::Settings("github".into()));
        assert_eq!(
            connect_target(&missing, "c-custom"),
            ConnectTarget::SignIn { connector: "c-custom".into(), install: None }
        );

        let installed = rows(Some("c-gmail"));
        assert_eq!(
            connect_target(&installed, "gmail"),
            ConnectTarget::SignIn { connector: "c-gmail".into(), install: None }
        );
        assert_eq!(
            connect_target(&installed, "c-gmail"),
            ConnectTarget::SignIn { connector: "c-gmail".into(), install: None }
        );
    }
}

#[cfg(test)]
mod stream_fade_tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};
    use nova_kit::motion::{ease, set_virtual_now};
    use std::time::{Duration, Instant};

    /// A reply drawn as a thread draws it: [`faded_reply`] from inside a render, in the body's black ink.
    struct Probe {
        text: String,
        out: Option<Rc<Doc>>,
    }

    impl gpui::Render for Probe {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            self.out = Some(faded_reply("stream-fade", super::super::markdown::doc(&self.text), gpui::black(), window, cx));
            div()
        }
    }

    /// The opacity of every run drawn fainter than whole.
    fn faint(d: &Doc) -> Vec<f32> {
        let mut out = vec![];
        for b in &d.0 {
            if let markdown::Block::Paragraph(r) = b {
                out.extend(r.iter().filter_map(|x| x.style.color).map(|c| c.a).filter(|a| *a < 1.0));
            }
        }
        out
    }

    /// Streaming text motion (DECISIONS: "streaming and transitions must be smooth"): a
    /// reply's newest characters fade in over `ease::STREAM` instead of popping in, the words already there stay whole,
    /// and once the fade has run the reply is its own doc again. A reply first drawn never fades, nor does any under
    /// reduced motion.
    #[gpui::test]
    fn a_streaming_reply_fades_its_newest_words_in_and_rests(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (probe, cx) = cx.add_window_view(|_, _| Probe { text: "Good. I'll run".into(), out: None });
        let t0 = Instant::now();
        set_virtual_now(Some(t0));
        let draw = |cx: &mut VisualTestContext, text: &str| {
            let text = text.to_string();
            cx.update(|_, cx| probe.update(cx, |p, cx| {
                p.text = text;
                cx.notify();
            }));
            cx.update(|w, cx| w.draw(cx).clear(cx));
            cx.update(|_, cx| probe.read(cx).out.clone()).expect("the reply drew")
        };
        assert!(faint(&draw(cx, "Good. I'll run")).is_empty(), "a reply first drawn is whole");
        let grown = draw(cx, "Good. I'll run on your plan");
        let a = faint(&grown);
        assert!(!a.is_empty() && a.iter().all(|a| *a < 0.01), "the new words start unseen: {a:?}");
        assert_eq!(grown.text(), "Good. I'll run on your plan\n", "the words are the reply's");
        set_virtual_now(Some(t0 + ease::STREAM.dur / 2));
        let a = faint(&draw(cx, "Good. I'll run on your plan"));
        assert!(!a.is_empty() && a.iter().all(|a| *a > 0.0 && *a < 1.0), "half way in: {a:?}");
        set_virtual_now(Some(t0 + ease::STREAM.dur + Duration::from_millis(1)));
        let done = draw(cx, "Good. I'll run on your plan");
        assert_eq!(*done, *super::super::markdown::doc("Good. I'll run on your plan"), "then it rests as its own doc");
        cx.update(|_, cx| cx.set_reduce_motion(true));
        assert!(faint(&draw(cx, "Good. I'll run on your plan, signed in by you")).is_empty(), "reduced motion: whole at once");
        set_virtual_now(None);
    }
}
