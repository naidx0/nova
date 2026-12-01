//! 501 Board: five columns 208 wide and 12 apart, centred in the body; ticket cards open the
//! ticket view. COMPONENTS F "Factory column" and "Ticket card".

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::serde_json::json;
use nova_kit::controls::{card, empty_state, slot_out, Button, fade_listener, hover_mix, hover_state, mix, row_fade_listener, shimmer_text, spinner};
use nova_kit::icons::icon;
use nova_kit::overlays::{context, context::ContextMenuExt, Lead, MenuEntry, MenuItem};
use nova_kit::typeface::{clip_line, label, Role, INK_OVERHANG};
use nova_kit::{u, ActiveTheme, Theme};
use nova_kit::units::{sp_2, sp_3, sp_5, sp_7};

use super::data::{columns, crew, later, Column, Line, Status, Ticket, Worker, SAMPLE_NOW};
use super::later::TicketDrag;
use super::FactoryState;
use crate::pages::home::backend;
use crate::pages::home::ui::CARD_TITLE;

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const WORKER_H: f32 = 24.;
const CARD_TITLE_H: f32 = 22.;
const CARD_META_H: f32 = 18.;
const CARD_FOOT_H: f32 = 16.;

/// A card's line heights after the text size: at Large its words are taller than Default's lines (walk r3 TX: the
/// status line's words ran 3 px past its 16 px row).
fn title_line_h() -> f32 {
    nova_kit::typeface::scaled(CARD_TITLE_H).ceil()
}
fn meta_line_h() -> f32 {
    nova_kit::typeface::scaled(CARD_META_H).ceil()
}
fn foot_line_h() -> f32 {
    nova_kit::typeface::scaled(CARD_FOOT_H).ceil()
}
const COLUMN_HEAD_H: f32 = 20.;
const MORE_ROW_H: f32 = 32.;
const COLUMN_BODY_MIN_H: f32 = 40.;
const COLUMN_PAD_X: f32 = 6.;
const COLUMN_PAD_B: f32 = 6.;
const BOARD_HEAD_H: f32 = 36.;
const REVIEW_HEAD_H: f32 = 36.;
const REVIEW_HEAD_PAD_L: f32 = 12.;
const REVIEW_HEAD_PAD_R: f32 = 4.;
const REVIEW_CHIP_H: f32 = 24.;
const REVIEW_CHIP_PAD_X: f32 = 6.;
const REVIEW_LIST_MAX_H: f32 = REVIEW_ROW * REVIEW_ROWS as f32 + 2. * REVIEW_PAD;
const REVIEW_ROW_PAD_X: f32 = 10.;
const BOARD_PAD_T: f32 = 20.;
const GROUP_HEAD_H: f32 = 32.;

/// Context menu ids (tests look for them).
pub const CARD_MENU: &str = "factory-card-menu";
pub const MOVE_MENU: &str = "factory-move-menu";

/// The status a person's move to `c` asks for: the store's word and the sample's status.
pub fn target(c: Column) -> (&'static str, Status) {
    match c {
        Column::Queued => ("queued", Status::Queued),
        Column::Running => ("building", Status::Building),
        Column::Checking => ("checking", Status::Checking),
        Column::Needs => ("needs-person", Status::NeedsPerson),
        Column::Done => ("done", Status::Done),
    }
}

/// Moves ticket `id` to column `c`: through the store's move table on the person's board (a refused
/// move says why), else on the sample.
pub fn move_to(id: i64, c: Column, window: &mut Window, cx: &mut App) {
    let (word, status) = target(c);
    if cx.global::<FactoryState>().real {
        if let Some(b) = backend::back(cx) {
            if let Err(e) = b.call("ticket_move", json!({ "id": id, "to": word })) {
                backend::fail(backend::say(&e), cx);
            }
            super::real::reload(cx);
        }
        return window.refresh();
    }
    super::update(window, cx, |s| {
        if let Some(t) = s.tickets.iter_mut().find(|t| t.id == id) {
            t.status = status;
            t.board = None;
        }
    });
}

/// Close: the ticket is abandoned, the store's `failed` (the board lists it under Done), through the move table.
pub fn close(id: i64, window: &mut Window, cx: &mut App) {
    if cx.global::<FactoryState>().real {
        if let Some(b) = backend::back(cx) {
            if let Err(e) = b.call("ticket_move", json!({ "id": id, "to": "failed" })) {
                backend::fail(backend::say(&e), cx);
            }
            super::real::reload(cx);
        }
        return window.refresh();
    }
    super::update(window, cx, |s| {
        if let Some(t) = s.tickets.iter_mut().find(|t| t.id == id) {
            t.status = Status::Failed;
            t.board = Some(Column::Done);
        }
    });
}

/// The kit question's id (tests look for it).
pub const DELETE_ASK: &str = "factory-delete-ticket";

/// Delete asks first (the ticket and its history go), then removes it through the store or from the sample.
pub fn ask_delete(id: i64, window: &mut Window, cx: &mut App) {
    let name = super::state(cx).ticket(id).map(|t| card_title(t.id, &t.title)).unwrap_or_default();
    context::confirm(DELETE_ASK, format!("Delete {name}?"), Some("Its history goes too.".into()), "Delete", true, move |w, cx| delete(id, w, cx), window, cx);
}

// The meta line's left bearing is a pixel wider than the title's; pull it one.
const META_PULL: f32 = 1.;
/// The by-line's floor on a card that also names a worker: the asker's "by <name>" keeps this much before it
/// ellipsises — the worker's own name reads in full (r8: agent names never truncate).
const ASKED_W: f32 = 28.;
// Room under the last lane so the board scrolls past the dock.
const BOARD_BOTTOM: f32 = 120.;
fn delete(id: i64, window: &mut Window, cx: &mut App) {
    if cx.global::<FactoryState>().real {
        if let Some(b) = backend::back(cx) {
            if let Err(e) = b.call("ticket_delete", json!({ "id": id })) {
                backend::fail(backend::say(&e), cx);
            }
            super::real::reload(cx);
        }
        return window.refresh();
    }
    super::update(window, cx, |s| s.tickets.retain(|t| t.id != id));
}

/// The card's right-click menu: Open, Move to (a second menu at the same spot), the one action the ticket waits for,
/// then Close and Delete.
pub fn open_card_menu(id: i64, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let s = super::state(cx);
    let Some(tk) = s.ticket(id).cloned() else { return };
    let mut entries = vec![MenuEntry::Item(MenuItem::new("open", Lead::Icon("arrow-up-right"), "Open").on_select(move |w, cx| super::open(id, w, cx)))];
    if let Some(from) = tk.column() {
        entries.push(MenuEntry::Item(MenuItem::new("move", Lead::Icon("arrow-right"), "Move to").on_select(move |w, cx| {
            let to: Vec<MenuEntry> = Column::ALL
                .into_iter()
                .filter(|c| *c != from)
                .map(|c| MenuEntry::Item(MenuItem::new(format!("to-{}", target(c).0), Lead::None, c.title()).on_select(move |w, cx| move_to(id, c, w, cx))))
                .collect();
            context::open_at(MOVE_MENU, at, 200., to, w, cx);
        })));
    }
    if tk.status == Status::Later {
        entries.push(MenuEntry::Item(MenuItem::new("start", Lead::Icon("play"), "Start").on_select(move |w, cx| super::act(id, "start", w, cx))));
    }
    if let Some((what, word)) = tk.need.as_ref().and_then(|n| n.action.clone()) {
        let what: &'static str = match what.as_ref() {
            "resume" => "resume",
            "send_back" => "send_back",
            "file_again" => "file_again",
            _ => "",
        };
        if !what.is_empty() {
            entries.push(MenuEntry::Divider);
            entries.push(MenuEntry::Item(MenuItem::new("need", Lead::Icon("check"), word).on_select(move |w, cx| super::act(id, what, w, cx))));
        }
    }
    entries.push(MenuEntry::Divider);
    if !matches!(tk.status, Status::Done | Status::Failed) {
        entries.push(MenuEntry::Item(MenuItem::new("close", Lead::Icon("x"), "Close").on_select(move |w, cx| close(id, w, cx))));
    }
    entries.push(MenuEntry::Item(MenuItem::new("delete", Lead::Icon("trash"), "Delete").on_select(move |w, cx| ask_delete(id, w, cx))));
    context::open_at(CARD_MENU, at, 220., entries, window, cx);
}

const COL_W: f32 = 208.0;
/// #15: stations shrink with the page to this floor, where a card's title still reads; under it the board scrolls
/// sideways and a fade marks the cut edge.
pub const COL_MIN: f32 = 144.0;
const BOARD_PAD_X: f32 = 24.0;
const EDGE_W: f32 = 24.0;
pub const EDGE: &str = "factory-edge";
thread_local! {
    static COL: std::cell::Cell<f32> = const { std::cell::Cell::new(COL_W) };
}
fn col_w() -> f32 {
    COL.with(|c| c.get())
}
fn board_w() -> f32 {
    5. * col_w() + 4. * 12.
}
/// A station's width on a page `body` wide.
pub fn fit(body: f32) -> f32 {
    ((body - 2. * BOARD_PAD_X - 4. * 12.) / 5.).clamp(COL_MIN, COL_W)
}
/// Plan section 13, M4: the line where a card dragged in its column lands, inside the card it is over: its height, its
/// inset from the card's sides, and from the edge it runs along.
const DROP_LINE_H: f32 = 2.0;
const DROP_INSET: f32 = 12.0;
const DROP_EDGE: f32 = 3.0;
/// Plan section 13, M3: a hovered card's grip ends the title's line inside the right padding (clear of the 16 corner),
/// and the title gives it this much room more while it shows.
const GRIP_GAP: f32 = 6.0;
const CARD_H: f32 = 88.0;
/// Five columns 12 apart.
pub const BOARD_W: f32 = 5. * COL_W + 4. * 12.;

/// The icon beside a card's agent or model name sits in a square box this big, centred on the text, this far from it
/// (council run 3, 501): one constant for Pilot marks, provider logos and the Factory's own mark.
pub const WORKER_ICON: f32 = 16.0;
/// The gap between a worker's icon box and its name.
pub const WORKER_GAP: f32 = 8.0;

/// The meta line's one truncation rule (642): a label that needs more room than its row gives it
/// shrinks and ends in an ellipsis, never a hard clip — the worker's name and the asked-by share it.
fn meta_label(d: Div) -> Div {
    d.flex_shrink(1.).min_w_0().whitespace_nowrap().text_ellipsis()
}

/// The ticket's one worker (owner, Nov 5): a Pilot's mark and name, or a model's provider logo and name.
pub fn worker(w: &Worker, id: i64, max: f32, t: &Theme) -> Div {
    let row = div().h(u(WORKER_H)).flex_none().max_w(u(max)).overflow_hidden().flex().items_center().gap(u(WORKER_GAP)).debug_selector(move || format!("ticket-worker-{id}"));
    let boxed = |glyph: AnyElement| div().flex_none().size(u(WORKER_ICON)).flex().items_center().justify_center().debug_selector(move || format!("ticket-worker-icon-{id}")).child(glyph);
    // The agent's name never yields to the by-line (r8): it keeps full width; a truly long name still ellipsises
    // inside the row's cap.
    let name = |words: SharedString| label(words, Role::META, t.text2).flex_none().whitespace_nowrap().text_ellipsis().debug_selector(move || format!("ticket-worker-name-{id}"));
    match w {
        Worker::Pilot(who) => row.child(boxed(who.glyph(WORKER_ICON, t))).child(name(who.name().into())),
        Worker::Model(m) if super::data::provider_of(m).is_some() || nova_kit::catalog::model(m).is_some() => row.child(boxed(crate::pages::home::ui::model_glyph(m, WORKER_ICON, t))).child(name(m.clone())),
        // A role or Unassigned: the Factory's own mark, never a default glyph (B4).
        Worker::Model(m) => row.child(boxed(icon("factory", WORKER_ICON, t.text2).into_any_element())).child(name(m.clone())),
    }
}

/// Amber words and glyphs at 4.5:1 on the card and the alert's amber fill (council, Nov 6): the warn token deepened
/// toward the text ink, so it follows both themes.
pub fn warn_ink(t: &Theme) -> gpui::Hsla {
    mix(t.warn, t.text1, 0.25)
}

/// A card's status line (501): Waiting; spinner Running; "2 of 3 checks"; amber Approve merge;
/// green Merged. Only icons (and the warn and ok lines the reference tints) carry colour.
pub fn status_line(l: Line, hover: &gpui::Entity<nova_kit::motion::Tween>, window: &mut Window, cx: &App) -> Div {
    let t = cx.theme().clone();
    let row = div().min_w_0().flex().items_center().gap(u(6.));
    // A failure rests as a calm ring; the card's hover slots the X out beside its words (owner, 19:57Z).
    let failed = |words: &'static str, window: &mut Window| {
        let x = nova_kit::icons::tick(false, 11., &t);
        div().flex().items_center().gap(u(6.)).child(crate::pages::home::ui::failed_ring(11., &t)).child(label(words, Role::META, t.text2)).child(slot_out(hover, 12., x, window, cx))
    };
    // Good Company BRAND 11: a ticket says its state in words, third text, no dot and no glyph; a live state
    // shimmers, and the one that waits for you is the hand mark.
    let _ = failed;
    match l {
        Line::Waiting => row.child(label("Waiting", Role::META, t.text3)),
        Line::Later => row.child(label("Later", Role::META, t.text3)),
        Line::Running => row.child(div().debug_selector(|| "ticket-shimmer".into()).child(shimmer_text("Building", Role::META, t.text3, t.text1, shimmers(l), window, cx))),
        Line::Checks { passed, total } => row.child(label(format!("{passed} of {total} checks"), Role::META, t.text3)),
        Line::ChecksFailed => row.child(label("Checks failed, back to Build", Role::META, t.text3)),
        Line::ApproveMerge | Line::NeedsYou => row.child(nova_kit::controls::mark(if col_w() < COL_W { "Needs you" } else { "Needs your OK" }, true, cx).debug_selector(|| "ticket-state-words".into())),
        Line::Failed => row.child(label("Failed twice", Role::META, t.text3)),
        Line::Merged => row.child(label("Shipped", Role::META, t.text3)),
    }
}

/// The words of a line that shares its row with the Review pill: they give way with an ellipsis
/// where the card is narrow, never a hard cut under the pill.
fn waits_words(words: &'static str, ink: gpui::Hsla) -> Div {
    label(words, Role::META, ink).flex_shrink(1.).min_w_0().whitespace_nowrap().text_ellipsis().debug_selector(|| "ticket-state-words".into())
}

/// Whether a card's status line shimmers: only work in progress.
pub fn shimmers(l: Line) -> bool {
    matches!(l, Line::Running)
}

fn ticket_card(tk: &Ticket, now: i64, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let t = cx.theme().clone();
    let compact = cx.try_global::<FactoryState>().is_some_and(|s| s.compact);
    let id = ElementId::Name(format!("ticket-card-{}", tk.id).into());
    let hs = hover_state(id.clone(), window, cx);
    let k = hover_mix(&hs, window, cx);
    let tid = tk.id;
    let pad_edge = nova_kit::units::hair(0.5);
    let drag = super::later::drag(tid, tk.title.clone(), tk.column());
    let pad = u(if compact { COMPACT_PAD } else { CARD_PAD }) - pad_edge;
    let grip = nova_kit::controls::grip(format!("ticket-grip-{tid}"), k, &t);
    let meta_two = meta_lines(tk, window) == 2;
    // "by" keeps the person readable on a 208 card where "asked by" ellipsised (audit r2).
    let asked = tk.asked_by.as_ref().map(|a| meta_label(label(format!("by {a}"), Role::META, t.text2)).debug_selector(move || format!("ticket-asked-{tid}")));
    let (inline, below) = if meta_two { (None, asked) } else { (asked, None) };
    let title_w = col_w() - 26. - if grip.is_some() { nova_kit::controls::GRIP + GRIP_GAP } else { 0. };
    let grip = grip.map(|g| div().absolute().right(u(sp_7) - pad_edge).top(pad).h(u(title_line_h())).flex().items_center().child(g));
    // Plan section 13, M4: a card of this column dragged over this one draws a line on the side it will land.
    let col = tk.column();
    let group: SharedString = format!("ticket-drop-{tid}").into();
    let line = super::later::dragging(cx).filter(|(id, from)| *id != tid && from.is_some() && *from == col).map(|(id, _)| {
        let ids: Vec<i64> = cx.try_global::<FactoryState>().map(|s| columns(&s.tickets).into_iter().find(|(c, _)| Some(*c) == col).map(|(_, v)| v.iter().map(|t| t.id).collect()).unwrap_or_default()).unwrap_or_default();
        let below = ids.iter().position(|i| *i == id) < ids.iter().position(|i| *i == tid);
        let c = t.primary;
        let l = div().absolute().left(u(DROP_INSET)).right(u(DROP_INSET)).h(u(DROP_LINE_H)).rounded_full().debug_selector(move || format!("ticket-drop-line-{tid}")).group_drag_over::<TicketDrag>(group.clone(), move |s| s.bg(c));
        if below { l.bottom(u(DROP_EDGE)) } else { l.top(u(DROP_EDGE)) }
    });
    // BRAND 11 and 16: a ticket is a grey card, corners 16, no line; hover deepens it to the selected grey.
    div()
        .id(id)
        .relative()
        .flex_none()
        .w(u(col_w()))
        .h(u(card_h(compact) + mark_extra(tk) + wrap_extra(tk, window)))
        .rounded(u(nova_kit::units::radius::TICKET))
        .overflow_hidden()
        .cursor_pointer()
        // BRAND 11: a shipped ticket is a quiet row without a card; it takes the grey only under the pointer.
        .bg(if tk.column() == Some(Column::Done) { mix(gpui::transparent_black(), t.fill, k) } else { mix(t.fill, t.selected, k) })
        .on_hover(fade_listener(hs.clone()))
        .on_drag(drag.0, drag.1)
        .group(group)
        // gpui gives a drop to the innermost target only, so the card also does what its column does with a card from
        // elsewhere: one from another column moves here, a Later row starts.
        .on_drop(move |d: &TicketDrag, w, cx| match (d.from, col) {
            (Some(from), Some(c)) if from == c => {
                if d.id != tid {
                    super::reorder(d.id, tid, w, cx);
                }
            }
            (Some(_), Some(c)) => move_to(d.id, c, w, cx),
            (Some(_), None) => {}
            (None, _) => super::dropped(d.id, false, w, cx),
        })
        .on_click(move |_, w, cx| super::open(tid, w, cx))
        .on_context_menu(move |at, w, cx| open_card_menu(tid, at, w, cx))
        .debug_selector(move || format!("ticket-card-{tid}"))
        // 14 from the card's edges to its first and last line (council, Nov 6: was about 18).
        .flex()
        .flex_col()
        .gap(u(2.))
        .px(u(sp_7) - pad_edge)
        .py(u(if compact { COMPACT_PAD } else { CARD_PAD }) - pad_edge)
        .child({
            let lines = title_lines(tk, window);
            let two = lines == 2;
            let words = label(card_title(tk.id, &tk.title), CARD_TITLE, t.text1).flex_shrink(1.).min_w_0().text_ellipsis().debug_selector(move || format!("ticket-title-text-{tid}"));
            div()
                .h(u(title_h(lines)))
                .max_w(u(title_w))
                .flex()
                .items_center()
                .overflow_hidden()
                .debug_selector(move || format!("ticket-title-{tid}"))
                .child(if two { words.whitespace_normal().line_height(u(title_line_h())).line_clamp(2) } else { words.whitespace_nowrap() })
        })
        .child(
            div()
                .h(u(meta_line_h()))
                .ml(u(-META_PULL))
                .flex()
                .items_center()
                .overflow_hidden()
                .debug_selector(move || format!("ticket-meta-{tid}"))
                // r8: the worker's name reads in full; the asked-by takes the squeeze.
                .child(worker(&tk.worker, tid, if tk.asked_by.is_some() && !meta_two { col_w() - 26. - ASKED_W - WORKER_GAP } else { col_w() - 26. }, &t))
                .children(inline.map(|a| a.ml(u(8.)))),
        )
        .children(below.map(|a| div().h(u(meta_line_h())).flex().items_center().overflow_hidden().child(a)))
        .child(status_row(tk, now, &hs, window, cx))
        .children(grip)
        .children(line)
}

/// The status line with the time in its column at the right end; past the column's threshold the age turns the warn
/// ink beside a clock, the card's one quiet flag (no fill, no border).
fn status_row(tk: &Ticket, now: i64, hs: &gpui::Entity<nova_kit::motion::Tween>, window: &mut Window, cx: &App) -> Div {
    let t = cx.theme().clone();
    let tid = tk.id;
    let age = tk.age(now).map(|(words, stale)| {
        let ink = if stale { t.text2 } else { t.text3 };
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(u(4.))
            .debug_selector(move || format!("ticket-age-{tid}"))
            // A stuck ticket keeps its clock, in the ink of the words beside it (BRAND 14), never amber.
            .when(stale, |d| d.child(div().debug_selector(move || format!("ticket-stale-{tid}")).child(icon("clock", 16., ink))))
            .child(label(words.clone(), Role::META, ink).debug_selector(move || format!("ticket-age-{tid}-{words}")))
    });
    let state = status_line(tk.line(), hs, window, cx).debug_selector(move || format!("ticket-state-{tid}"));
    // A card that waits on the person carries its way in where the age sits, the Grok card's decision pill on a
    // 208 card that cannot hold state, way in and time (audit r2).
    let waits = matches!(tk.line(), Line::ApproveMerge | Line::NeedsYou);
    // BRAND 11: the hand mark is the ticket's one mark; pressing the card opens it, so no button sits beside it.
    let review: Option<Div> = None;
    let age = if waits { None } else { age };
    div()
        // The hand mark is 30 tall (BRAND 16) and stands on its own line, 4 under the Pilot's.
        .when(waits, |d| d.mt(u(MARK_TOP)))
        .h(u(if waits { nova_kit::controls::MARK_H } else { foot_line_h() }))
        .flex()
        .items_center()
        .gap(u(8.))
        .debug_selector(move || format!("ticket-status-{tid}"))
        .child(div().flex_1().min_w_0().py(u(INK_OVERHANG)).my(u(-INK_OVERHANG)).overflow_hidden().flex().debug_selector(move || format!("ticket-state-clip-{tid}")).child(clip_line(state, 0.).w_auto().flex_shrink(1.).min_w_0()))
        .children(review)
        .children(if waits { None } else { age })
}

/// How often the person's board redraws its ages.
pub const TICK: std::time::Duration = std::time::Duration::from_secs(60);

struct Minute {
    now: i64,
    _tick: gpui::Task<()>,
}

/// The person's board's clock: a minute tick notifies it, so the page column (and only it) draws the ages again.
fn minute(window: &mut Window, cx: &mut App) -> i64 {
    let m = window.use_keyed_state("factory-minute", cx, |_, cx| {
        let _tick = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(TICK).await;
            let tick = |m: &mut Minute, cx: &mut gpui::Context<Minute>| {
                m.now = nova_data::now_ms();
                cx.notify();
            };
            if this.update(cx, tick).is_err() {
                break;
            }
        });
        Minute { now: nova_data::now_ms(), _tick }
    });
    m.read(cx).now
}

/// A card's title on one line; a ticket with no title still reads as itself (owner 03:10Z: never a blank card).
pub fn card_title(id: i64, title: &str) -> String {
    let t = crate::pages::home::ui::one_line(title);
    if t.trim().is_empty() {
        format!("#{id} Untitled")
    } else {
        t
    }
}

/// From the tallest column's last card to the Later strip.
pub const LATER_GAP: f32 = 24.0;

/// The inset from a card's edge to its first and last line; 8 with the Compact view option (1049).
pub const CARD_PAD: f32 = 14.0;
pub const COMPACT_PAD: f32 = 8.0;

/// The gap over a ticket's mark, and how much taller the mark makes its card than a line of state does.
const MARK_TOP: f32 = 4.0;
fn mark_extra(tk: &Ticket) -> f32 {
    if matches!(tk.line(), Line::ApproveMerge | Line::NeedsYou) { MARK_TOP + nova_kit::controls::MARK_H - foot_line_h() } else { 0. }
}

/// Audit r3 finding 8: a title or meta line that outgrows the card's line takes a second one before it ends in "…".
fn title_lines(tk: &Ticket, window: &Window) -> usize {
    if nova_kit::typeface::text_width(&card_title(tk.id, &tk.title), CARD_TITLE, window) > col_w() - 26. { 2 } else { 1 }
}
fn title_h(lines: usize) -> f32 {
    lines as f32 * title_line_h()
}
fn meta_lines(tk: &Ticket, window: &Window) -> usize {
    let Some(a) = &tk.asked_by else { return 1 };
    let name = match &tk.worker {
        super::data::Worker::Pilot(who) => who.name().to_string(),
        super::data::Worker::Model(m) => m.to_string(),
    };
    let w = |s: &str| nova_kit::typeface::text_width(s, Role::META, window);
    if WORKER_ICON + WORKER_GAP + w(&name) + 8. + w(&format!("by {a}")) > col_w() - 26. { 2 } else { 1 }
}
/// How much taller the wrapped lines make a card (the second meta line sits one card gap under the first).
fn wrap_extra(tk: &Ticket, window: &Window) -> f32 {
    (title_lines(tk, window) - 1) as f32 * title_line_h() + (meta_lines(tk, window) - 1) as f32 * (meta_line_h() + 2.)
}

/// The extra height of the marks and wrapped lines among a column's shown cards.
fn marks_h(tickets: &[&Ticket], open: bool, window: &Window) -> f32 {
    let shown = if open { tickets.len() } else { tickets.len().min(CAP) };
    tickets[..shown].iter().map(|t| mark_extra(t) + wrap_extra(t, window)).sum()
}

/// A card's height: the Compact view option takes only the padding off.
fn card_h(compact: bool) -> f32 {
    let grown = title_line_h() - CARD_TITLE_H + meta_line_h() - CARD_META_H + foot_line_h() - CARD_FOOT_H;
    CARD_H + grown - if compact { 2. * (CARD_PAD - COMPACT_PAD) } else { 0. }
}

/// The height of a column's stack: its shown cards 8 apart and the "N more" row.
fn stack_h(n: usize, open: bool, compact: bool) -> f32 {
    let shown = if open { n } else { n.min(CAP) };
    let mut h = shown as f32 * card_h(compact) + shown.saturating_sub(1) as f32 * 8.;
    if n > CAP {
        h += 8. + 32.;
    }
    h
}

/// Cards a column shows before "N more" (owner: 100 cards in Done was a wall).
pub const CAP: usize = 8;

fn column(col: Column, tickets: &[&Ticket], open: bool, tallest: f32, now: i64, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let title = col.title();
    let t = cx.theme().clone();
    let head_sel = format!("factory-head-{}", target(col).0);
    let head = div()
        .h(u(COLUMN_HEAD_H))
        .debug_selector(move || head_sel)
        .flex()
        .items_center()
        .child(label(title.to_string(), Role::META, t.text2))
        // The count hugs its label: at the right edge it read as the next column's prefix (audit r1/r2).
        .child(label(tickets.len().to_string(), Role::META, t.text2).ml(u(6.)));
    let mut cards = div().mt(u(sp_3)).flex().flex_col().gap(u(8.));
    let shown = if open { tickets.len() } else { tickets.len().min(CAP) };
    for tk in &tickets[..shown] {
        cards = cards.child(ticket_card(tk, now, window, cx));
    }
    // The rest of a long column are a click away; the column opens in place and folds back.
    if tickets.len() > CAP {
        let words = if open { "Show fewer".to_string() } else { format!("{} more", tickets.len() - CAP) };
        let id = format!("factory-more-{}", target(col).0);
        let sel = id.clone();
        let more = Button::new(SharedString::from(id), nova_kit::controls::ButtonKind::Text).label(words).on_click(move |_, w, cx| {
            super::update(w, cx, |s| match s.expanded.iter().position(|c| *c == col) {
                Some(i) => {
                    s.expanded.remove(i);
                }
                None => s.expanded.push(col),
            })
        });
        cards = cards.child(div().h(u(MORE_ROW_H)).flex().items_center().justify_center().debug_selector(move || sel).child(more));
    }
    // Columns stretch to the tallest one with nothing outlined; an empty column says so.
    let empty = tickets.is_empty();
    if empty {
        let sel = format!("factory-drop-{}", target(col).0);
        let zone = div()
            .flex_1()
            .min_h(u(COLUMN_BODY_MIN_H))
            .flex()
            .items_center()
            .justify_center()
            .debug_selector(move || sel)
            .child(label("No tickets", Role::META, t.text2));
        cards = cards.flex_1().child(zone);
    } else if stack_h(tickets.len(), open, cx.try_global::<FactoryState>().is_some_and(|s| s.compact)) + marks_h(tickets, open, window) + 8. < tallest {
        cards = cards.flex_1();
    }
    // A card dragged here from another column moves there: the column takes the hover fill while it
    // is over it. Columns reach down the board, so an empty one is a target too.
    let over = t.hover;
    let sel = format!("factory-col-{}", target(col).0);
    div()
        .id(ElementId::Name(format!("factory-col-{}", target(col).0).into()))
        .debug_selector(move || sel)
        .flex_none()
        .relative()
        .w(u(col_w() + 12.))
        .mx(u(-6.))
        .px(u(COLUMN_PAD_X))
        .pb(u(COLUMN_PAD_B))
        .rounded(u(nova_kit::units::radius::CARD))
        .flex()
        .flex_col()
        // BRAND 11: one hairline divides the stations, in the middle of the gap; no station is boxed.
        .when(col != Column::Queued, |d| d.child(div().absolute().left_0().top_0().bottom_0().w(u(1.)).bg(t.hairline).debug_selector(move || format!("factory-rule-{}", target(col).0))))
        .drag_over::<TicketDrag>(move |s, d, _, _| if d.from != Some(col) { s.bg(over) } else { s })
        .on_drop(move |d: &TicketDrag, w, cx| match d.from {
            Some(from) if from == col => {}
            Some(_) => move_to(d.id, col, w, cx),
            // A Later row dropped on a column starts.
            None => super::dropped(d.id, false, w, cx),
        })
        .child(head)
        .child(cards)
}

/// The team at a glance above the columns: who is working and who is idle, and what waits on the person (a click opens
/// the first ticket that needs them). The column heads carry the counts, so the strip does not repeat them (775).
fn overview(s: &FactoryState, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let crew = crew(&s.tickets, &s.pilots);
    let busy = crew.iter().filter(|(_, b)| *b).count();
    let mut faces = div().flex().items_center().gap(u(8.));
    for (i, (w, b)) in crew.iter().take(8).enumerate() {
        let glyph = match w {
            Worker::Pilot(who) => who.glyph(18., &t),
            Worker::Model(m) => crate::pages::home::ui::model_glyph(m, 16., &t),
        };
        // BRAND 2 and 11: no status dot; the words beside the faces say who works, an idle face rests dimmer.
        faces = faces.child(div().relative().size(u(18.)).flex().items_center().justify_center().opacity(if *b { 1. } else { 0.55 }).debug_selector(move || format!("crew-{i}")).child(glyph));
    }
    let team = format!("{busy} working, {} idle", crew.len() - busy);
    let needs: Vec<i64> = s.tickets.iter().filter(|t| t.column() == Some(Column::Needs)).map(|t| t.id).collect();
    let waiting = s.waiting.unwrap_or(needs.len());
    let mut row = div()
        .w(u(board_w()))
        .h(u(BOARD_HEAD_H))
        .flex()
        .items_center()
        .gap(u(14.))
        .debug_selector(|| "factory-overview".into())
        .child(faces)
        .child(div().debug_selector(|| "factory-team".into()).child(label(team, Role::META, t.text2)))
        .child(div().flex_1());
    if waiting > 0 {
        row = row.child(alert(s, &needs, waiting, window, cx));
    }
    row
}

/// What waits on the person, as an alert card in the overview row (owner, 19:57Z: "1 waits on you" was not urgent
/// enough): a hairline row, the amber warning glyph, the first waiting ticket's title, and one action that opens it
/// (the whole card opens it too).
fn alert(s: &FactoryState, needs: &[i64], waiting: usize, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let first = needs.first().copied();
    let open: Rc<dyn Fn(&mut Window, &mut App)> = Rc::new(move |w, cx| match first {
        Some(id) => super::open(id, w, cx),
        // 1048: what waits that is not a ticket is in Mission Control's Needs you.
        None => {
            super::update(w, cx, |s| s.show(super::View::Needs));
            crate::pages::home::ui::go(nova_shell::Route::Factory, w, cx)
        }
    });
    // One reads "<title> needs you"; more keep the first title and name the count, "N need you" (530).
    let (title, meta): (SharedString, String) = match first.and_then(|id| s.ticket(id)) {
        Some(tk) if waiting == 1 => (tk.title.clone(), "needs you".into()),
        Some(tk) => (tk.title.clone(), format!("{waiting} need you")),
        None if waiting == 1 => ("1 needs you".into(), String::new()),
        None => (format!("{waiting} need you").into(), String::new()),
    };
    let tid = first.unwrap_or(0);
    let hs = hover_state("factory-waiting", window, cx);
    let k = hover_mix(&hs, window, cx);
    let o = open.clone();
    let action = Button::secondary("factory-waiting-open", "Review").on_click(move |_, w, cx| o(w, cx));
    div()
        .id("factory-waiting")
        .debug_selector(|| "factory-waiting".into())
        .flex_none()
        .h(u(REVIEW_HEAD_H))
        .pl(u(REVIEW_HEAD_PAD_L))
        .pr(u(REVIEW_HEAD_PAD_R))
        .flex()
        .items_center()
        .gap(u(10.))
        // An approval ask (Good Company BRAND 10 and 16): ink at 3.5% (white 5.5% on dark), one hairline, a full pill
        // here because it is one line; the needs-you glyph before the ask is its only icon.
        .rounded_full()
        .bg(mix(t.approval_fill(), t.selected, k))
        .border(nova_kit::units::hair(1.))
        .border_color(t.hairline)
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, w, cx| open(w, cx))
        .child(icon(nova_kit::icons::NEEDS_YOU, 16., t.text2))
        .child(
            div()
                .max_w(u(240.))
                .overflow_hidden()
                .debug_selector(move || format!("factory-waiting-title-{tid}"))
                .child(label(title, CARD_TITLE, t.text1).min_w_0().whitespace_nowrap().text_ellipsis()),
        )
        .when(!meta.is_empty(), |d| match needs.len() > 1 {
            true => d.child(all_waiting(s, needs, meta.clone(), window, cx)),
            false => d.child(label(meta, Role::META, t.text2)),
        })
        .child(div().debug_selector(|| "factory-waiting-open".into()).child(action))
        .into_any_element()
}

/// The menu's id (tests look for it).
pub const WAITING_MENU: &str = "factory-waiting-menu";

/// "14 need you" with a chevron: a menu of every ticket that waits on the person, one click opens it (owner: a dropdown
/// to see all of them instead of one by one).
fn all_waiting(s: &FactoryState, needs: &[i64], words: String, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let t = cx.theme().clone();
    let hs = hover_state("factory-waiting-all", window, cx);
    let k = hover_mix(&hs, window, cx);
    let slot = nova_kit::overlays::AnchorSlot::new();
    let probe = slot.probe();
    let items: Vec<(i64, SharedString)> = needs.iter().filter_map(|id| s.ticket(*id)).map(|tk| (tk.id, card_title(tk.id, &tk.title).into())).collect();
    div()
        .id("factory-waiting-all")
        .debug_selector(|| "factory-waiting-all".into())
        .relative()
        .h(u(REVIEW_CHIP_H))
        .px(u(REVIEW_CHIP_PAD_X))
        .flex()
        .items_center()
        .gap(u(sp_2))
        .rounded(u(nova_kit::units::radius::CHIP))
        .cursor_pointer()
        .bg(mix(gpui::transparent_black(), t.warn.opacity(0.12), k))
        .on_hover(fade_listener(hs))
        .child(probe)
        .child(label(words, Role::META, warn_ink(&t)))
        .child(icon("chevron-down", 12., warn_ink(&t)))
        .on_click(move |_, w, cx| {
            cx.stop_propagation();
            let Some(anchor) = slot.rect(cx) else { return };
            open_review_list(anchor, items.clone(), w, cx);
        })
}

/// Rows of the review list, 32 tall; the list scrolls inside its own bounds past [`REVIEW_ROWS`] of them.
pub const REVIEW_ROW: f32 = 32.0;
pub const REVIEW_ROWS: usize = 8;
/// The list's width: it stays inside it however long a title runs.
pub const REVIEW_W: f32 = 360.0;
const REVIEW_PAD: f32 = 4.0;

/// Every ticket that waits, as kit rows (owner, Nov 6: "I hate how that looks"): the ticket glyph, a one-line title that ends
/// in an ellipsis, its number as a 13 px meta, 32 tall, in a list that is as wide as the card and scrolls past eight.
fn review_list(items: &[(i64, SharedString)], window: &mut Window, cx: &mut App) -> gpui::Stateful<Div> {
    let t = cx.theme().clone();
    let meta = Role::SECONDARY;
    let mut list = div()
        .id("factory-review-list")
        .debug_selector(|| "factory-review-list".into())
        .w(u(REVIEW_W))
        .max_h(u(REVIEW_LIST_MAX_H))
        .p(u(REVIEW_PAD))
        .overflow_y_scroll()
        .flex()
        .flex_col();
    for (i, (id, title)) in items.iter().enumerate() {
        let id = *id;
        let row_id = ElementId::Name(format!("factory-review-row-{i}").into());
        let hs = hover_state(row_id.clone(), window, cx);
        let k = hover_mix(&hs, window, cx);
        list = list.child(
            div()
                .id(row_id)
                .debug_selector(move || format!("factory-review-row-{i}"))
                .flex_none()
                .h(u(REVIEW_ROW))
                .px(u(REVIEW_ROW_PAD_X))
                .flex()
                .items_center()
                .gap(u(10.))
                .rounded(u(nova_kit::units::radius::ROW))
                .cursor_pointer()
                .bg(mix(gpui::transparent_black(), t.hover, k))
                .on_hover(row_fade_listener(hs))
                .on_click(move |_, w, cx| {
                    nova_kit::overlays::close(w, cx);
                    super::open(id, w, cx);
                })
                .child(div().flex_none().size(u(16.)).debug_selector(move || format!("factory-review-icon-{i}")).child(icon(crate::pages::home::ui::glyph("ticket", "check-square"), 16., t.text2)))
                .child(div().flex_1().min_w_0().overflow_hidden().child(label(title.clone(), crate::pages::home::ui::ROW, t.text1).min_w_0().whitespace_nowrap().text_ellipsis()))
                .child(label(format!("#{id}"), meta, t.text2).flex_none()),
        );
    }
    list
}

fn open_review_list(anchor: nova_kit::overlays::Rect, items: Vec<(i64, SharedString)>, window: &mut Window, cx: &mut App) {
    use nova_kit::overlays::{self, Align, Overlay, Placement, Side};
    let placement = Placement::new(Side::Bottom, Align::End).gap(4.);
    overlays::open(Overlay::popover(WAITING_MENU, anchor, placement, move |w, cx| review_list(&items, w, cx).into_any_element()), window, cx);
}

/// The 005 empty state for the factory: grid icon, "No tickets", New ticket.
fn empty(on_store: bool, cx: &App) -> AnyElement {
    let new = super::new_ticket::button("factory-empty-new", on_store);
    empty_state("grid-2x2", "No tickets", Some(new), cx).into_any_element()
}

/// The board's prompt box (owner, Nov 6: "setting a goal should be in the prompt box", no pop-up card): the kit composer
/// at the bottom. Enter, or Set a goal in its Add menu, files what was typed as a goal in the Queued column.
pub const GOAL_BOX: &str = "factory-goal-box";

struct GoalBox {
    composer: gpui::Entity<nova_kit::controls::Composer>,
    _sub: gpui::Subscription,
}

/// Files `text` as a goal: a queued ticket on the person's board (`ticket_create`), else on the sample. False when
/// there is nothing to file.
pub fn file_goal(text: &str, window: &mut Window, cx: &mut App) -> bool {
    let words = text.trim();
    if words.is_empty() {
        return false;
    }
    let title = crate::pages::home::ui::one_line(words);
    if super::state(cx).real {
        if let Err(e) = super::new_ticket::create(&title, words, cx) {
            backend::fail(e, cx);
            return false;
        }
    } else {
        super::update(window, cx, |s| {
            let id = s.tickets.iter().map(|t| t.id).max().unwrap_or(100) + 1;
            s.tickets.push(super::data::goal(id, &title));
        });
    }
    window.refresh();
    true
}

fn goal_box(window: &mut Window, cx: &mut App) -> AnyElement {
    use gpui::AppContext;
    use nova_kit::controls::{Composer, ComposerConfig, ComposerEvent};
    let state = window.use_keyed_state("factory-goal-box-state", cx, |window, cx| {
        let config = ComposerConfig { placeholder: super::ask::PLACEHOLDER.into(), model_icon: "", model: SharedString::default(), mentions: Rc::default(), commands: Rc::default() };
        let composer = cx.new(|cx| Composer::new("factory-goal-composer", config, cx));
        let _sub = cx.subscribe_in(&composer, window, |_, c, ev: &ComposerEvent, window, cx| match ev {
            ComposerEvent::Send { text, .. } => {
                if super::ask::is_question(text) {
                    super::ask::ask(text, window, cx);
                } else {
                    file_goal(text, window, cx);
                }
            }
            ComposerEvent::SetGoal(text) => {
                if file_goal(text, window, cx) {
                    c.update(cx, |c, cx| c.set_text("", cx));
                }
            }
            _ => {}
        });
        GoalBox { composer, _sub }
    });
    div().w_full().debug_selector(|| GOAL_BOX.into()).child(state.read(cx).composer.clone()).into_any_element()
}

pub fn body(s: &FactoryState, window: &mut Window, cx: &mut App) -> AnyElement {
    let inner = lanes_body(s, window, cx);
    let card = s.ask.as_ref().map(|c| super::ask::answer_card(c, window, cx));
    // The page's width less its gutters, never more than the chat column (at 720 the box was cut).
    let column = div().w_full().max_w(u(nova_kit::units::CHAT_COLUMN)).flex().flex_col().gap(u(8.)).children(card).child(goal_box(window, cx));
    let prompt = div().absolute().left_0().bottom(u(22.)).w_full().px(u(nova_kit::units::sp_12)).flex().justify_center().child(column);
    // What the board makes and filters, in one row over it (the top bar holds the name and the tabs).
    let t = cx.theme().clone();
    let tools = div().flex_none().w_full().h(u(nova_kit::units::sp_16)).px(u(nova_kit::units::sp_12)).flex().justify_center().child(
        div().w_full().max_w(u(BOARD_W)).h_full().flex().items_center().gap(u(nova_kit::units::sp_5)).child(super::new_ticket::button("factory-new", s.real)).child(options(s, &t)),
    );
    div().relative().size_full().flex().flex_col().child(tools).child(div().flex_1().min_h_0().w_full().child(inner)).child(prompt).into_any_element()
}

fn lanes_body(s: &FactoryState, window: &mut Window, cx: &mut App) -> AnyElement {
    let cols = columns(&s.tickets);
    if cols.iter().all(|(_, v)| v.is_empty()) && later(&s.tickets).is_empty() {
        return empty(s.real, cx);
    }
    if s.layout == super::Layout::List {
        return list_body(s, window, cx);
    }
    // The person's board reads the minute clock; the sample its frozen one.
    let now = if s.real { minute(window, cx) } else { SAMPLE_NOW };
    // The root's width, not the viewport's: a shot draws a wide canvas through a smaller window.
    let body = nova_kit::overlays::root_size().0 - nova_kit::units::sidebar_w() - if nova_kit::units::sidebar_shut() { 0. } else { 1. };
    let w = fit(body);
    COL.with(|c| c.set(w));
    // The columns stretch to the tallest one; the Later strip sits 24 under its last card (council, Nov 6). Measured
    // at this width, since a narrower card wraps more lines.
    let tallest = cols.iter().map(|(c, v)| stack_h(v.len(), s.expanded.contains(c), s.compact) + marks_h(v, s.expanded.contains(c), window)).fold(0., f32::max);
    let cut = board_w() + 2. * BOARD_PAD_X > body + 0.5;
    let mut lanes = div().flex_none().flex().gap(u(12.));
    for (c, v) in &cols {
        lanes = lanes.child(column(*c, v, s.expanded.contains(c), tallest, now, window, cx));
    }
    // 501: column heads centre 50 below the header, cards from 65; the five columns are centred.
    let edge = cut.then(|| {
        let t = cx.theme().clone();
        let clear = gpui::Hsla { a: 0.0, ..t.bg };
        div().debug_selector(|| EDGE.into()).absolute().top_0().bottom_0().right_0().w(u(EDGE_W)).bg(gpui::linear_gradient(90., gpui::linear_color_stop(clear, 0.), gpui::linear_color_stop(t.bg, 1.)))
    });
    let board = div()
        .id("factory-board")
        .debug_selector(|| "factory-board".into())
        .size_full()
        .overflow_scroll()
        .child(
            div()
                .debug_selector(|| "factory-lanes".into())
                .w_full()
                .min_w(u(board_w() + 2. * BOARD_PAD_X))
                .flex()
                .flex_col()
                .items_center()
                .pt(u(BOARD_PAD_T))
                .pb(u(BOARD_BOTTOM))
                .child(overview(s, window, cx))
                .child(
                    // A Later row dropped on the board starts.
                    div()
                        .id("factory-lanes")
                        .mt(u(16.))
                        .debug_selector(|| "factory-lanes".into())
                        .on_drop(|d: &TicketDrag, w, cx| super::dropped(d.id, false, w, cx))
                        .child(lanes),
                )
                // The column's 6 of padding under its last card, then 18.
                .child(div().mt(u(LATER_GAP - 6.)).child(super::later::strip(s, board_w(), window, cx))),
        );
    div().relative().size_full().child(board).children(edge).into_any_element()
}

/// The project pill (when the workspace has projects) and the View pill, small hairline pills in the header (1049).
pub fn options(s: &FactoryState, t: &Theme) -> Div {
    let pill = |id: &'static str, words: String, menu: fn(Point<Pixels>, &mut Window, &mut App)| {
        let b = Button::new(id, nova_kit::controls::ButtonKind::Quiet).label(words).on_click(move |e, w, cx| menu(e.position(), w, cx));
        div().debug_selector(move || id.into()).child(b)
    };
    let name = s.projects.iter().find(|(id, _)| Some(id) == s.project.as_ref()).map(|(_, n)| n.clone()).unwrap_or_else(|| "All projects".into());
    // "Board view", not "Board": the Board tab sits beside it.
    let view = format!("{} view{}", if s.layout == super::Layout::List { "List" } else { "Board" }, if s.compact { ", compact" } else { "" });
    // Owner, Nov 17 walk ("where do you select the project?"): the project pill always shows when the workspace has
    // projects, with its folder and a drop-down arrow, and names "All projects" when none is picked.
    let project = (!s.projects.is_empty()).then(|| {
        // The View pill's kit shape and paint, plus the drop-down arrow the kit button has no slot for.
        let quiet = Button::new("factory-project-pill", nova_kit::controls::ButtonKind::Quiet);
        let (fill, line) = quiet.chrome(t, 0.0);
        let hover = quiet.chrome(t, 1.0).0;
        div()
            .id("factory-project-pill")
            .debug_selector(|| "factory-project-pill".into())
            .h(u(quiet.height()))
            .px(u(sp_5))
            .flex()
            .items_center()
            .gap(u(sp_3))
            .rounded(u(quiet.corner_radius()))
            .bg(fill)
            .when_some(line, |d, c| d.border(nova_kit::units::hair(0.5)).border_color(c))
            .cursor_pointer()
            .hover(move |d| d.bg(hover))
            .on_click(move |e, w, cx| project_menu(e.position(), w, cx))
            .child(icon("folder", 14., t.text2))
            .child(label(name, Role::CONTROL, t.text1))
            .child(icon("chevron-down", 12., t.text3))
    });
    div().flex().items_center().gap(u(8.)).children(project).child(pill("factory-view-pill", view, view_menu))
}

fn project_menu(at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let s = super::state(cx);
    let lead = |on: bool| if on { Lead::Icon("check") } else { Lead::Icon("folder") };
    let sample = !s.real;
    let all = sample.then(|| {
        MenuEntry::Item(MenuItem::new("project-all", lead(s.project.is_none()), "All projects").on_select(|w, cx| {
            super::pick_sample_project(None, cx);
            w.refresh();
        }))
    });
    let entries = s.projects.iter().map(|(id, name)| {
        let id = id.clone();
        MenuEntry::Item(MenuItem::new(format!("project-{id}"), lead(s.project.as_ref() == Some(&id)), name.clone()).on_select(move |w, cx| {
            if sample {
                super::pick_sample_project(Some(&id), cx);
            } else {
                super::real::pick_project(&id, cx);
            }
            w.refresh();
        }))
    });
    context::open_at(PROJECT_MENU, at, 200., all.into_iter().chain(entries).collect(), window, cx);
}

fn view_menu(at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let s = super::state(cx);
    let (layout, compact) = (s.layout, s.compact);
    let lead = |on: bool| if on { Lead::Icon("check") } else { Lead::None };
    let item = |id: &'static str, words: &'static str, on: bool, l: super::Layout, c: bool| {
        MenuEntry::Item(MenuItem::new(id, lead(on), words).on_select(move |w, cx| {
            super::set_view(l, c, cx);
            w.refresh();
        }))
    };
    let entries = vec![
        item("view-board", "Board", layout == super::Layout::Board, super::Layout::Board, compact),
        item("view-list", "List", layout == super::Layout::List, super::Layout::List, compact),
        MenuEntry::Divider,
        item("view-compact", "Compact", compact, layout, !compact),
    ];
    context::open_at(VIEW_MENU, at, 180., entries, window, cx);
}

/// The project pill's height: the header's small pill (the View pill beside it).
pub const PROJECT_MENU: &str = "factory-project-menu";
pub const VIEW_MENU: &str = "factory-view-menu";

/// The List view (1049): one hairline row per ticket, grouped by status in board order, then Later; each row is the
/// card's key fields (title, worker, status line) and opens the ticket.
/// A list row's title keeps this much of itself (or all of it, when shorter) before the status column gives way.
const LIST_TITLE_MIN: f32 = 160.0;
/// A list row's worker column is its widest worker, never wider than this.
const LIST_WORKER_MAX: f32 = 160.0;

fn list_body(s: &FactoryState, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let now = if s.real { minute(window, cx) } else { SAMPLE_NOW };
    let pad = if s.compact { 4. } else { 8. };
    let mut groups: Vec<(&str, Vec<&Ticket>)> = columns(&s.tickets).into_iter().map(|(c, v)| (c.title(), v)).collect();
    groups.push(("Later", later(&s.tickets)));
    // ui-r4: one title width and one worker column for the whole list, so the worker starts at one x on every row.
    let all = || groups.iter().flat_map(|(_, v)| v.iter());
    let title_min = all().map(|tk| nova_kit::typeface::text_width(&card_title(tk.id, &tk.title), CARD_TITLE, window).min(LIST_TITLE_MIN)).fold(0., f32::max);
    let name_w = |w: &Worker| {
        let name = match w {
            Worker::Pilot(who) => who.name().to_string(),
            Worker::Model(m) => m.to_string(),
        };
        WORKER_ICON + WORKER_GAP + nova_kit::typeface::text_width(&name, Role::META, window)
    };
    let worker_w = all().map(|tk| name_w(&tk.worker)).fold(0., f32::max).min(LIST_WORKER_MAX);
    let mut list = div().w_full().max_w(u(BOARD_W)).flex().flex_col().pt(u(BOARD_PAD_T)).pb(u(BOARD_BOTTOM));
    for (title, v) in groups.into_iter().filter(|(_, v)| !v.is_empty()) {
        list = list.child(div().h(u(GROUP_HEAD_H)).flex().items_center().child(label(format!("{title}  {}", v.len()), Role::META, t.text2)));
        for tk in v {
            let tid = tk.id;
            let hs = hover_state(ElementId::Name(format!("factory-row-{tid}").into()), window, cx);
            let row = div()
                .id(ElementId::Name(format!("factory-row-{tid}").into()))
                .debug_selector(move || format!("factory-row-{tid}"))
                .py(u(pad))
                .flex()
                .items_center()
                .gap(u(12.))
                .border_t(nova_kit::units::hair(0.5))
                .border_color(t.hairline)
                .cursor_pointer()
                .on_click(move |_, w, cx| super::open(tid, w, cx))
                .child(label(card_title(tid, &tk.title), CARD_TITLE, t.text1).debug_selector(move || format!("factory-row-title-{tid}")).flex_1().min_w(u(title_min)).whitespace_nowrap().text_ellipsis())
                .child(div().flex_none().w(u(worker_w)).child(worker(&tk.worker, tid, worker_w, &t)))
                // Audit r4: at 720 the status column gives way before the title does.
                .child(div().w(u(220.)).flex_shrink(1.).min_w_0().child(status_row(tk, now, &hs, window, cx)));
            list = list.child(row);
        }
    }
    div().id("factory-board").debug_selector(|| "factory-list".into()).size_full().overflow_scroll().flex().justify_center().px(u(nova_kit::units::sp_12)).child(list).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::super::data::{columns, Status};
    use super::super::{scene, state, Preset};
    use super::{target, CARD_PAD, LATER_GAP};
    use gpui::{Bounds, Pixels, TestAppContext, VisualTestContext};

    /// 1049: a compact column's stack is measured with compact cards, so the columns stretch to the real tallest one.
    #[test]
    fn a_compact_stack_is_measured_with_compact_cards() {
        let less = 2. * (CARD_PAD - super::COMPACT_PAD);
        assert_eq!(super::stack_h(3, false, false) - super::stack_h(3, false, true), 3. * less);
    }

    fn board(cx: &mut TestAppContext) -> (gpui::Entity<crate::Nova>, &mut VisualTestContext) {
        cx.update(nova_kit::theme::init);
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(scene(Preset::Board), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        (nova, cx)
    }

    fn at(cx: &mut VisualTestContext, sel: String) -> Option<Bounds<Pixels>> {
        cx.debug_bounds(Box::leak(sel.into_boxed_str()))
    }

    fn near(a: Pixels, b: f32, what: &str) {
        assert!((f32::from(a) - b).abs() <= 0.5, "{what}: {a:?}, want {b}");
    }

    /// Council, Nov 6 (501 Spacing 6.1): Later sat at a fixed spot far under the cards; it sits 24 under the tallest
    /// column's last card, and on an empty board under the column heads and their "No tickets".
    #[gpui::test]
    fn later_sits_24_under_the_tallest_columns_last_card(cx: &mut TestAppContext) {
        let (_nova, cx) = board(cx);
        let s = cx.update(|_, cx| state(cx));
        let last = s.tickets.iter().filter(|t| t.column().is_some()).filter_map(|t| at(cx, format!("ticket-card-{}", t.id))).map(|b| b.bottom()).max().expect("cards on the board");
        let later = at(cx, "factory-later".into()).expect("the Later strip");
        near(later.top() - last, LATER_GAP, "Later under the last card");

        cx.update(|w, cx| super::super::update(w, cx, |s| s.tickets.iter_mut().for_each(|t| t.status = Status::Later)));
        cx.run_until_parked();
        let head = at(cx, "factory-head-queued".into()).expect("the column heads stay");
        let zone = at(cx, "factory-drop-queued".into()).expect("No tickets under the head");
        let later = at(cx, "factory-later".into()).expect("the Later strip");
        assert!(zone.top() > head.bottom() && zone.top() - head.bottom() <= gpui::px(6.), "the placeholder under the head: {zone:?} {head:?}");
        near(later.top() - zone.bottom(), LATER_GAP, "Later under the empty columns");
    }

    /// Council, Nov 6: the columns reach as far as the tallest one, a shorter column is not outlined and an empty
    /// one says "No tickets"; a card's lines sit 14 from its top and bottom edges (was about 18).
    #[gpui::test]
    fn columns_reach_the_tallest_and_cards_pad_14(cx: &mut TestAppContext) {
        let (_nova, cx) = board(cx);
        let s = cx.update(|_, cx| state(cx));
        let cols = columns(&s.tickets);
        let bottoms: Vec<Pixels> = cols.iter().map(|(c, _)| at(cx, format!("factory-col-{}", target(*c).0)).expect("the column").bottom()).collect();
        assert!(bottoms.iter().all(|b| *b == bottoms[0]), "every column ends where the tallest does: {bottoms:?}");
        for (c, v) in &cols {
            let zone = at(cx, format!("factory-drop-{}", target(*c).0));
            if v.is_empty() {
                assert!(zone.is_some(), "an empty column says No tickets");
            } else {
                assert!(zone.is_none(), "{c:?}: no dashed drop zone, nothing outlined");
            }
        }
        for t in s.tickets.iter().filter(|t| t.column().is_some()) {
            let card = at(cx, format!("ticket-card-{}", t.id)).unwrap();
            let title = at(cx, format!("ticket-title-{}", t.id)).expect("the title line");
            let status = at(cx, format!("ticket-status-{}", t.id)).expect("the status line");
            near(title.top() - card.top(), CARD_PAD, "title from the top");
            near(card.bottom() - status.bottom(), CARD_PAD, "status from the bottom");
        }
    }

    /// Council, Nov 6 (501: about 40 above "Mobile app" against the rows): every sidebar group sits on one rule, 24 from
    /// the block above to its label's 20-tall box and its rows from 8 under that box, rows touching on their pitch.
    #[gpui::test]
    fn sidebar_groups_sit_on_one_rule(cx: &mut TestAppContext) {
        let (nova, cx) = board(cx);
        let groups: Vec<(String, Vec<String>)> = nova.read_with(cx, |n, _| {
            let m = &n.model;
            // Owner, Nov 15: the Pilots block (the bots) heads the groups under the nav; Direct keeps the rest.
            let rows = |pilots: bool| m.direct.iter().enumerate().filter(|(_, d)| d.is_pilot() == pilots).map(|(i, _)| format!("sb-dm-{i}")).collect::<Vec<_>>();
            let mut out = vec![("pilots-title".to_string(), rows(true))];
            out.extend(m.blocks().into_iter().map(|b| match b {
                Some(si) => (format!("section-title-{si}"), m.sections[si].channels.iter().map(|c| format!("sb-row-{}", c.key)).collect()),
                None => ("direct-title".to_string(), rows(false)),
            }));
            out
        });
        let navs = nova.read_with(cx, |n, _| n.model.nav.len());
        let mut above = at(cx, format!("nav-slot-{}", navs - 1)).expect("the last nav row").bottom();
        assert!(groups.len() >= 3, "two projects and Direct: {groups:?}");
        for (title, rows) in groups {
            let label_c = at(cx, title.clone()).unwrap_or_else(|| panic!("{title} drawn")).center().y;
            near(label_c - above, nova_shell::sidebar::GROUP_GAP + 10., &format!("GROUP_GAP above {title}'s box"));
            // Contract change (walk-r2 lane L, owner's third walk Nov 28, Reason's close groups): rows LABEL_TO_ROW under the box (was 8).
            let mut top = label_c + gpui::px(10. + nova_shell::sidebar::LABEL_TO_ROW);
            for r in &rows {
                let b = at(cx, r.clone()).unwrap_or_else(|| panic!("{r} drawn"));
                near(b.top() - top, 0., &format!("{r} under {title}"));
                top = b.bottom();
            }
            above = top;
        }
    }

    /// Council, Nov 6 (GPT run): the board's secondary words and its amber "Approve merge" and "waits on you" read at
    /// 4.5:1 in both themes, through the kit's text-2 ink and the warn ink, never a hard-coded colour.
    #[test]
    fn secondary_and_amber_words_read_at_4_5_to_1() {
        use nova_kit::controls::mix;
        use nova_kit::marks::palette::contrast;
        let rgb = |c: gpui::Hsla| {
            let r = gpui::Rgba::from(c);
            ((r.r * 255.).round() as u32) << 16 | ((r.g * 255.).round() as u32) << 8 | (r.b * 255.).round() as u32
        };
        for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
            let fill = mix(t.bg, t.warn, 0.15);
            for (what, ink, on) in [("meta on a card", t.text2, t.card), ("meta on the page", t.text2, t.bg), ("amber on a card", super::warn_ink(&t), t.card), ("amber on the alert", super::warn_ink(&t), fill)] {
                let c = contrast(rgb(ink), rgb(on));
                assert!(c >= 4.5, "{what}: {c:.2}");
            }
        }
        for (name, src) in [("board.rs", include_str!("board.rs")), ("later.rs", include_str!("later.rs"))] {
            let code = src.split("#[cfg(test)]").next().unwrap();
            // Contract change (Good Company BRAND 11 and 16): a ticket's state is third text, which the book holds at
            // AA on the grey card (checked below), so only a plain-amber word is refused.
            if let Some(l) = code.lines().find(|l| l.contains("label(") && l.contains("t.warn)")) {
                panic!("{name}: a plain-amber word: {l}");
            }
        }
        for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
            let c = contrast(rgb(t.text3), rgb(t.fill));
            assert!(c >= 4.5, "{:?}: a ticket's state on its grey card reads {c:.2}", t.mode);
        }
    }

    /// Owner 03:10Z: a ticket card never renders blank; one with no title shows its id and Untitled.
    #[gpui::test]
    fn a_ticket_without_a_title_shows_its_id_and_untitled(cx: &mut TestAppContext) {
        assert_eq!(super::card_title(42, "  
 "), "#42 Untitled");
        assert_eq!(super::card_title(42, "Cookie banner"), "Cookie banner");
        let (_nova, cx) = board(cx);
        cx.update(|w, cx| super::super::update(w, cx, |s| s.tickets.iter_mut().filter(|t| t.id == 101).for_each(|t| t.title = "".into())));
        cx.run_until_parked();
        let title = at(cx, "ticket-title-101".into()).expect("the untitled card keeps its title line");
        assert!(title.size.width > gpui::px(40.), "the title line carries words: {title:?}");
    }

    /// T24 (owner, "13 more under review ... I hate how that looks"): the expanded review list is kit rows with their
    /// icons, 32 tall, titles on one line, none wider than the list, and the list is capped at eight rows' height.
    #[gpui::test]
    fn the_review_list_is_icon_rows_inside_its_bounds_and_capped(cx: &mut TestAppContext) {
        let (_nova, cx) = board(cx);
        cx.update(|w, cx| {
            super::super::update(w, cx, |s| {
                let base = s.tickets[0].clone();
                for k in 0..13 {
                    let mut t = base.clone();
                    t.id = 900 + k;
                    t.title = format!("A very long waiting ticket title number {k} that keeps on going well past the width of the list").into();
                    t.status = Status::NeedsPerson;
                    t.board = None;
                    s.tickets.push(t);
                }
                s.waiting = None;
            })
        });
        cx.run_until_parked();
        let n = cx.update(|_, cx| state(cx).tickets.iter().filter(|t| t.column() == Some(super::super::data::Column::Needs)).count());
        assert!(n >= 14, "13 more wait besides the first: {n}");
        let all = at(cx, "factory-waiting-all".into()).expect("and N more");
        cx.simulate_click(all.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        let list = at(cx, "factory-review-list".into()).expect("the review list opens");
        near(list.size.width, super::REVIEW_W, "list width");
        assert!(f32::from(list.size.height) <= super::REVIEW_ROW * super::REVIEW_ROWS as f32 + 8. + 0.5, "capped at eight rows: {list:?}");
        for i in 0..n {
            let row = at(cx, format!("factory-review-row-{i}")).unwrap_or_else(|| panic!("row {i}"));
            near(row.size.height, super::REVIEW_ROW, "row height");
            assert!(row.size.width <= list.size.width && row.left() >= list.left() && row.right() <= list.right() + gpui::px(0.5), "row {i} inside the list: {row:?} {list:?}");
            let icon = at(cx, format!("factory-review-icon-{i}")).unwrap_or_else(|| panic!("row {i} has its icon"));
            near(icon.size.width, 16., "icon");
        }
    }

    /// Council run 3 (501): the icon beside a card's agent or model name is a 16 x 16 box, centred on the text,
    /// 8 px from it, for a model and for a Pilot alike.
    #[gpui::test]
    fn worker_icons_are_16_boxes_8_from_the_name(cx: &mut TestAppContext) {
        use super::super::data::Worker;
        let (_nova, cx) = board(cx);
        let s = cx.update(|_, cx| state(cx));
        let (mut models, mut pilots) = (0, 0);
        for t in s.tickets.iter().filter(|t| t.column().is_some()) {
            match t.worker {
                Worker::Pilot(_) => pilots += 1,
                Worker::Model(_) => models += 1,
            }
            let icon = at(cx, format!("ticket-worker-icon-{}", t.id)).unwrap_or_else(|| panic!("card {} draws its worker icon", t.id));
            let name = at(cx, format!("ticket-worker-name-{}", t.id)).unwrap_or_else(|| panic!("card {} draws its worker name", t.id));
            near(icon.size.width, super::WORKER_ICON, "icon box width");
            near(icon.size.height, super::WORKER_ICON, "icon box height");
            near(name.left() - icon.right(), super::WORKER_GAP, "gap icon to name");
            near((icon.top() + icon.bottom()) / 2., f32::from((name.top() + name.bottom()) / 2.), "icon centred on the text");
        }
        assert!(models > 0 && pilots > 0, "the board has a model card ({models}) and a Pilot card ({pilots})");
    }

    fn running(cx: &mut TestAppContext, real: bool) -> &mut VisualTestContext {
        let (_nova, cx) = board(cx);
        cx.update(|w, cx| super::super::update(w, cx, |s| s.real = real));
        cx.run_until_parked();
        cx
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    /// 775: a card's age is the short form Home uses, from its entered-at time; Done, Later and a ticket with no time
    /// show none, and a clock behind the store reads "now", never a negative age.
    #[test]
    fn a_cards_age_reads_short_and_only_from_a_stored_time() {
        use super::super::data::SAMPLE_NOW;
        let s = super::super::FactoryState::default();
        let mut t = s.ticket(102).expect("the running sample").clone();
        for (m, want) in [(0, "now"), (1, "1m"), (12, "12m"), (59, "59m"), (60, "1h"), (179, "2h"), (180, "3h"), (1439, "23h"), (1440, "1d"), (2 * 1440, "2d")] {
            t.since = Some(SAMPLE_NOW - m * 60_000);
            assert_eq!(t.age(SAMPLE_NOW).map(|a| a.0).as_deref(), Some(want), "{m} minutes in Running");
        }
        t.since = Some(SAMPLE_NOW + 5 * 60_000);
        assert_eq!(t.age(SAMPLE_NOW), Some(("now".to_string(), false)), "a store time ahead of this clock");
        t.since = None;
        assert_eq!(t.age(SAMPLE_NOW), None, "no entered-at time, no age");
        for id in [106, 108] {
            let mut x = s.ticket(id).unwrap().clone();
            x.since = Some(SAMPLE_NOW - 60_000);
            assert_eq!(x.age(SAMPLE_NOW), None, "{id} (Done, Later) shows no age");
        }
    }

    /// 775: a card is flagged once it has sat past its column's threshold, not at it: a run 45 min, a check 1 h 15 min
    /// (the core's stuck rules), the queue and Needs you a day; Done never.
    #[test]
    fn the_stuck_flag_turns_on_just_past_each_columns_threshold() {
        use super::super::data::{Column, SAMPLE_NOW};
        let min = 60_000;
        let s = super::super::FactoryState::default();
        let mut t = s.ticket(102).unwrap().clone();
        for (status, col, limit) in [(Status::Queued, Column::Queued, 1440 * min), (Status::Building, Column::Running, 45 * min), (Status::Checking, Column::Checking, 75 * min), (Status::NeedsPerson, Column::Needs, 1440 * min)] {
            t.status = status;
            assert_eq!(t.column(), Some(col));
            assert_eq!(col.stale_after(), Some(limit), "{col:?}");
            t.since = Some(SAMPLE_NOW - limit);
            assert!(!t.age(SAMPLE_NOW).unwrap().1, "{col:?} at its threshold rests");
            t.since = Some(SAMPLE_NOW - limit - 1);
            assert!(t.age(SAMPLE_NOW).unwrap().1, "{col:?} just past it is flagged");
        }
        assert_eq!(Column::Done.stale_after(), None);
    }

    /// 775, through the board: the sample's run 12 minutes in draws "12m", the one three hours in carries the
    /// clock flag, Done cards draw no age, a card that waits on the person draws Review instead, and a card that
    /// loses its time loses its age.
    #[gpui::test]
    fn the_board_draws_each_cards_age_and_flags_the_stuck_ones(cx: &mut TestAppContext) {
        let (_nova, cx) = board(cx);
        for (id, words) in [(101, "4m"), (102, "12m"), (103, "3h"), (104, "8m")] {
            assert!(at(cx, format!("ticket-age-{id}-{words}")).is_some(), "card {id} reads {words}");
        }
        // Contract change (Good Company BRAND 11): 105 waits on the person, so its one mark is "Needs your OK" with
        // the hand; no Review button beside it (the card is the way in) and no age (the ticket page keeps the time).
        assert!(at(cx, "ticket-state-words".into()).is_some(), "the waiting card draws its hand mark");
        assert!(at(cx, "ticket-review-105".into()).is_none(), "no button beside the mark");
        assert!(at(cx, "ticket-age-105".into()).is_none(), "the mark took the age's slot");
        for id in [106, 107] {
            assert!(at(cx, format!("ticket-age-{id}")).is_none(), "Done card {id} has no age");
        }
        for (id, stuck) in [(101, false), (102, false), (103, true), (104, false)] {
            assert_eq!(at(cx, format!("ticket-stale-{id}")).is_some(), stuck, "card {id} flagged");
        }
        cx.update(|w, cx| super::super::update(w, cx, |s| s.tickets.iter_mut().filter(|t| t.id == 102).for_each(|t| t.since = None)));
        cx.run_until_parked();
        assert!(at(cx, "ticket-age-102".into()).is_none(), "no stored time, no age");
        assert!(at(cx, "ticket-status-102".into()).is_some(), "the status line stays");
    }

    /// 775 bounds: the age's right edge sits inside the card's padding and never meets the status words, at the 1404
    /// reference width and the 720 minimum, and the strip's team words never run into the alert.
    #[gpui::test]
    fn the_age_sits_inside_the_card_beside_its_status_at_1404_and_720(cx: &mut TestAppContext) {
        let (_nova, cx) = board(cx);
        let s = cx.update(|_, cx| state(cx));
        for width in [1404., 720.] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(864.)));
            cx.run_until_parked();
            let mut seen = 0;
            for t in s.tickets.iter().filter(|t| t.column().is_some()) {
                // r2: the line's tail is the card's age — or, when the card waits on the person, its Review way in.
                let Some(tail) = at(cx, format!("ticket-age-{}", t.id)).or_else(|| at(cx, format!("ticket-review-{}", t.id))) else { continue };
                let card = at(cx, format!("ticket-card-{}", t.id)).unwrap();
                let words = at(cx, format!("ticket-state-{}", t.id)).unwrap();
                let row = at(cx, format!("ticket-status-{}", t.id)).unwrap();
                assert!((f32::from(card.right() - tail.right()) - CARD_PAD).abs() <= 1., "{width}: card {} tail at the line's right end, inside the padding: {tail:?} {card:?}", t.id);
                assert!(tail.left() >= words.right() + gpui::px(4.), "{width}: card {} tail clear of its status: {tail:?} {words:?}", t.id);
                if at(cx, format!("ticket-age-{}", t.id)).is_some() {
                    assert!(tail.top() >= row.top() - gpui::px(0.5) && tail.bottom() <= row.bottom() + gpui::px(0.5), "{width}: on the status line");
                }
                seen += 1;
            }
            // The card that waits for you draws its mark alone (BRAND 11), so four of the five carry an age.
            assert_eq!(seen, 4, "{width}: every card that does not wait draws its age");
            let team = at(cx, "factory-team".into()).expect("the team words");
            let alert = at(cx, "factory-waiting".into()).expect("the alert");
            assert!(team.right() < alert.left(), "{width}: the strip's words clear the alert");
        }
    }

    /// 642: a card's text lines share one truncation rule — they shrink and end in an ellipsis
    /// inside the box that clips them, never a hard clip. The shot caught the worker's name cut
    /// mid-letter beside an ellipsised asked-by; the check covers every labelled line on every
    /// card, at the board's reference width and a narrow window.
    #[gpui::test]
    fn card_text_ellipsises_inside_its_clip_at_1404_and_1000(cx: &mut TestAppContext) {
        let (_nova, cx) = board(cx);
        // The shot's squeeze on any account: an asked-by long enough that the meta line must share
        // its row (the OS name the fixtures use varies by machine).
        cx.update(|w, cx| super::super::update(w, cx, |s| {
            for t in s.tickets.iter_mut() {
                if t.asked_by.is_some() {
                    t.asked_by = Some("Jordan Lee".into());
                }
            }
        }));
        cx.run_until_parked();
        let s = cx.update(|_, cx| state(cx));
        for width in [1404., 1000.] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(864.)));
            cx.run_until_parked();
            for t in s.tickets.iter().filter(|t| t.column().is_some()) {
                let id = t.id;
                let b = |cx: &mut VisualTestContext, sel: String| at(cx, sel.clone()).unwrap_or_else(|| panic!("{width}: card {id} {sel} drawn"));
                let inside = |text: Bounds<Pixels>, clip: Bounds<Pixels>, what: &str| {
                    assert!(
                        text.left() >= clip.left() - gpui::px(0.5) && text.right() <= clip.right() + gpui::px(0.5),
                        "{width}: card {id} {what} is clipped without an ellipsis: {text:?} in {clip:?}"
                    );
                };
                let card = b(cx, format!("ticket-card-{id}"));
                let meta = b(cx, format!("ticket-meta-{id}"));
                let row = b(cx, format!("ticket-worker-{id}"));
                let name = b(cx, format!("ticket-worker-name-{id}"));
                inside(name, row, "worker name");
                inside(row, meta, "worker row");
                inside(meta, card, "meta line");
                if let Some(asked) = at(cx, format!("ticket-asked-{id}")) {
                    inside(asked, meta, "by-line");
                }
                inside(b(cx, format!("ticket-title-text-{id}")), b(cx, format!("ticket-title-{id}")), "title");
                inside(b(cx, format!("ticket-state-{id}")), b(cx, format!("ticket-state-clip-{id}")), "status line");
                // uiq: the words inside the status line give way too ("Approve merge" ran under the Review pill
                // with no ellipsis at 1404), and the clip leaves the ink room (it cut "Running" at the descender).
                let (state, clip) = (b(cx, format!("ticket-state-{id}")), b(cx, format!("ticket-state-clip-{id}")));
                if matches!(t.line(), super::super::data::Line::ApproveMerge | super::super::data::Line::NeedsYou) {
                    inside(b(cx, "ticket-state-words".into()), state, "status words");
                }
                assert!(
                    clip.size.height >= state.size.height + gpui::px(2. * nova_kit::typeface::INK_OVERHANG - 0.5),
                    "{width}: card {id} status clip leaves no room for descenders: {clip:?} around {state:?}"
                );
                inside(b(cx, format!("ticket-title-{id}")), card, "title line");
                inside(b(cx, format!("ticket-status-{id}")), card, "status row");
                if let Some(age) = at(cx, format!("ticket-age-{id}")) {
                    inside(age, card, "age");
                }
            }
        }
        // r8 flips the r2 squeeze: the agent's name is the identity and reads in full at both widths;
        // the asked-by line is the context and takes the ellipsis instead.
        let signup = super::super::data::SIGNUP_FORM;
        let name = at(cx, format!("ticket-worker-name-{signup}")).expect("the signup card's worker name");
        let asked = at(cx, format!("ticket-asked-{signup}")).expect("the signup card's asked-by");
        let natural = |cx: &mut VisualTestContext, text: &str| {
            cx.update(|window, _| {
                let font = gpui::Font { family: nova_kit::typeface::UI.into(), features: nova_kit::typeface::ui_features(), fallbacks: None, weight: gpui::FontWeight::NORMAL, style: gpui::FontStyle::Normal };
                let run = gpui::TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None, font_size: None };
                let size = nova_kit::units::u(nova_kit::typeface::scaled(nova_kit::typeface::Role::META.size));
                f32::from(window.text_system().shape_line(text.into(), size, &[run], None).width)
            })
        };
        assert!(natural(cx, "Lead") <= f32::from(name.size.width) + 1., "the worker's name reads in full");
        // The worker is Lead now (it was Researcher): the short name leaves the by-line its room at both widths, so the
        // squeeze shows as its rule and not as a cut on this card. The by-line never takes more than its words, and
        // the name above read in full first.
        assert!(f32::from(asked.size.width) <= natural(cx, "by Jordan Lee") + 1., "the asker never takes more than its words");
    }

    /// 775: the person's board redraws its ages once a minute and not between ticks; the frozen sample never does.
    #[gpui::test]
    fn the_ages_redraw_once_a_minute_and_no_more(cx: &mut TestAppContext) {
        let cx = running(cx, true);
        frame(cx);
        frame(cx);
        let quiet = crate::page_renders();
        cx.executor().advance_clock(super::TICK / 2);
        cx.run_until_parked();
        frame(cx);
        assert_eq!(crate::page_renders(), quiet, "nothing draws the page between ticks");
        for _ in 0..10 {
            cx.executor().advance_clock(super::TICK);
            cx.run_until_parked();
            frame(cx);
            frame(cx);
        }
        let n = crate::page_renders() - quiet;
        assert_eq!(n, 10, "ten minutes, ten redraws of the board: {n}");
    }

    #[gpui::test]
    fn the_sample_board_does_not_tick(cx: &mut TestAppContext) {
        let cx = running(cx, false);
        frame(cx);
        frame(cx);
        let quiet = crate::page_renders();
        for _ in 0..5 {
            cx.executor().advance_clock(super::TICK);
            cx.run_until_parked();
            frame(cx);
        }
        assert_eq!(crate::page_renders(), quiet, "the frozen board draws once");
    }

    /// 1049: List draws every ticket of the board exactly once, one row each, grouped in status order (the columns,
    /// then Later).
    #[gpui::test]
    fn list_shows_every_ticket_once_in_status_order(cx: &mut TestAppContext) {
        let (_nova, cx) = board(cx);
        cx.update(|_, cx| super::super::set_view(super::super::Layout::List, false, cx));
        cx.run_until_parked();
        let s = cx.update(|_, cx| state(cx));
        assert!(at(cx, "factory-list".into()).is_some(), "the list replaces the columns");
        let mut want: Vec<i64> = columns(&s.tickets).into_iter().flat_map(|(_, v)| v.into_iter().map(|t| t.id)).collect();
        want.extend(super::super::data::later(&s.tickets).iter().map(|t| t.id));
        assert_eq!(want.len(), s.tickets.len(), "every ticket is in one group");
        let tops: Vec<Pixels> = want.iter().map(|id| at(cx, format!("factory-row-{id}")).expect("a row per ticket").top()).collect();
        assert!(tops.windows(2).all(|w| w[0] < w[1]), "rows in status order: {tops:?}");
        assert!(at(cx, format!("ticket-card-{}", want[0])).is_none(), "no cards in the list");
    }

    /// 1049: Compact tightens the cards' padding and changes nothing else: the same cards, as wide, the title as far in.
    #[gpui::test]
    fn compact_changes_padding_and_nothing_else(cx: &mut TestAppContext) {
        let (_nova, cx) = board(cx);
        let s = cx.update(|_, cx| state(cx));
        let ids: Vec<i64> = s.tickets.iter().filter(|t| t.column().is_some()).map(|t| t.id).collect();
        let shot = |cx: &mut VisualTestContext| -> Vec<_> {
            ids.iter().map(|id| (at(cx, format!("ticket-card-{id}")).unwrap(), at(cx, format!("ticket-title-{id}")).unwrap())).collect()
        };
        let before = shot(cx);
        assert_eq!(s.layout, super::super::Layout::Board, "Board is the default view");
        cx.update(|_, cx| super::super::set_view(super::super::Layout::Board, true, cx));
        cx.run_until_parked();
        let after = shot(cx);
        for ((c0, t0), (c1, t1)) in before.iter().zip(&after) {
            near(c1.size.width, f32::from(c0.size.width), "as wide");
            near(c0.size.height - c1.size.height, 2. * (CARD_PAD - super::COMPACT_PAD), "only the padding goes");
            near(t1.left() - c1.left(), f32::from(t0.left() - c0.left()), "the title as far in");
            near(t1.top() - c1.top(), f32::from(t0.top() - c0.top()) - (CARD_PAD - super::COMPACT_PAD), "the title's top inset");
        }
    }

    /// Audit r3 finding 8: at 1404 and 720 a card's title and meta line wrap to a second line before they end in "…";
    /// the card grows to hold them, and its status line stays inside its padding.
    #[gpui::test]
    fn card_titles_and_meta_wrap_before_they_clip_at_1404_and_720(cx: &mut TestAppContext) {
        use super::super::data::Worker;
        let (_nova, cx) = board(cx);
        let s = cx.update(|_, cx| state(cx));
        for width in [1404., 720.] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(864.)));
            cx.run_until_parked();
            let (mut wrapped, mut asked) = (0, 0);
            for t in s.tickets.iter().filter(|t| t.column().is_some()) {
                let Some(card) = at(cx, format!("ticket-card-{}", t.id)) else { continue };
                let title = at(cx, format!("ticket-title-text-{}", t.id)).unwrap();
                let whole = cx.update(|w, _| nova_kit::typeface::text_width(&super::card_title(t.id, &t.title), super::CARD_TITLE, w));
                let two = f32::from(title.size.height) >= 2. * super::CARD_TITLE_H - 0.5;
                assert!(two || f32::from(title.size.width) + 0.5 >= whole, "{width}: card {} title is whole ({whole}) or on two lines: {title:?}", t.id);
                wrapped += two as usize;
                let name = match &t.worker {
                    Worker::Pilot(who) => who.name().to_string(),
                    Worker::Model(m) => m.to_string(),
                };
                let n = at(cx, format!("ticket-worker-name-{}", t.id)).unwrap();
                let whole = cx.update(|w, _| nova_kit::typeface::text_width(&name, nova_kit::typeface::Role::META, w));
                assert!(f32::from(n.size.width) + 0.5 >= whole, "{width}: card {} worker name whole: {n:?}", t.id);
                if let Some(a) = &t.asked_by {
                    let b = at(cx, format!("ticket-asked-{}", t.id)).unwrap();
                    let whole = cx.update(|w, _| nova_kit::typeface::text_width(&format!("by {a}"), nova_kit::typeface::Role::META, w));
                    assert!(f32::from(b.size.width) + 0.5 >= whole, "{width}: card {} asked-by whole: {b:?}", t.id);
                    assert!(b.right() <= card.right(), "{width}: card {} asked-by inside the card", t.id);
                    asked += 1;
                }
                let row = at(cx, format!("ticket-status-{}", t.id)).unwrap();
                assert!(row.bottom() <= card.bottom() - gpui::px(CARD_PAD - 1.), "{width}: card {} grows to hold its lines: {row:?} {card:?}", t.id);
            }
            assert!(asked > 0, "{width}: a card carries an asked-by");
            if width == 720. {
                assert!(wrapped > 0, "720: a long title takes two lines");
            }
        }
    }

    /// Audit r4: a shot draws a 1404 canvas through a 702 window; the board's columns are the canvas's, full width,
    /// not the narrow window's 144.
    #[gpui::test]
    fn a_wide_canvas_in_a_small_window_keeps_full_columns(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| {
            let mut n = crate::Nova::new(scene(Preset::Board), nova_shell::Chrome::Mac);
            // UX batch 3: after the 280 sidebar, 1420 is the smallest wide canvas whose body keeps full columns.
            n.canvas = Some(gpui::size(gpui::px(1420.), gpui::px(864.)));
            n
        });
        cx.simulate_resize(gpui::size(gpui::px(702.), gpui::px(864.)));
        cx.run_until_parked();
        let card = at(cx, "ticket-card-101".into()).expect("the first card is drawn");
        near(card.size.width, super::COL_W, "the canvas's column width");
    }

    /// Audit r4: at 720 the list view was a fixed 1088 centred in a 455 body, cut on both sides ("ookie banner").
    /// Every row sits inside the page's 24 gutters and the first title reads whole.
    #[gpui::test]
    fn the_list_fits_the_page_at_720(cx: &mut TestAppContext) {
        let (_nova, cx) = board(cx);
        cx.update(|_, cx| super::super::set_view(super::super::Layout::List, false, cx));
        cx.simulate_resize(gpui::size(gpui::px(720.), gpui::px(864.)));
        cx.run_until_parked();
        let page = at(cx, "factory-list".into()).expect("the list is drawn");
        let s = cx.update(|_, cx| state(cx));
        for t in s.tickets.iter() {
            let Some(row) = at(cx, format!("factory-row-{}", t.id)) else { continue };
            assert!(row.left() >= page.left() + gpui::px(23.5) && row.right() <= page.right() - gpui::px(23.5), "row {} inside the gutters: {row:?} in {page:?}", t.id);
        }
        let title = at(cx, "factory-row-title-101".into()).expect("the first title");
        let whole = cx.update(|w, _| nova_kit::typeface::text_width("Cookie banner", super::CARD_TITLE, w));
        assert!(f32::from(title.size.width) + 0.5 >= whole, "the title reads whole: {title:?}");
    }

    /// ui-r4: at 720 the worker column was ragged, each title keeping its own share. Every row's worker starts at one
    /// x, at 720 and wide.
    #[gpui::test]
    fn the_lists_workers_line_up_at_every_width(cx: &mut TestAppContext) {
        let (_nova, cx) = board(cx);
        cx.update(|_, cx| super::super::set_view(super::super::Layout::List, false, cx));
        let s = cx.update(|_, cx| state(cx));
        for width in [1404., 720.] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(864.)));
            cx.run_until_parked();
            let lefts: Vec<(i64, f32)> = s.tickets.iter().filter_map(|t| at(cx, format!("ticket-worker-{}", t.id)).map(|b| (t.id, f32::from(b.left())))).collect();
            assert!(lefts.len() > 3, "{width}: the list draws its workers: {lefts:?}");
            assert!(lefts.iter().all(|(_, x)| (x - lefts[0].1).abs() < 0.5), "{width}: every worker starts at one x: {lefts:?}");
        }
    }

    /// Open item (c), audit r2: the board's goal box takes the page's width less its 24 gutters, never more than the
    /// chat column, so at the 720 window it is whole.
    #[gpui::test]
    fn the_goal_box_fits_the_page_at_every_width(cx: &mut TestAppContext) {
        let (_nova, cx) = board(cx);
        for width in [1404., 1100., 720.] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(864.)));
            cx.run_until_parked();
            let page = at(cx, "factory-board".into()).expect("the board is drawn");
            let goal = at(cx, super::GOAL_BOX.into()).expect("the goal box is drawn");
            assert!(f32::from(goal.size.width) <= nova_kit::units::CHAT_COLUMN + 0.5, "{width}: never wider than the chat column");
            assert!(goal.left() >= page.left() + gpui::px(23.5) && goal.right() <= page.right() - gpui::px(23.5), "{width}: inside the gutters: {goal:?} in {page:?}");
        }
    }
}