//! Turn into tickets (Factory breaks a channel's conversations down into tickets people go build with). The
//! channel's more menu or /tickets asks the Pilot the channel addresses, else the default planning model, to split the
//! conversation into tickets with one worker each (`Api::tickets_propose`); the proposal shows as a card in the channel,
//! over its composer, where titles are edited and rows removed; Create files them (`Api::tickets_file`, which posts one
//! line naming them into the channel) and the card turns into links to each ticket in the Factory.

use std::collections::HashMap;

use gpui::{div, px, AnyElement, App, AppContext, Entity, EntityId, Global, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription, Window};
use nova_data::sequence_core::homeapi::Proposed;
use nova_data::sequence_core::tickets::Worker as CoreWorker;
use nova_kit::controls::card as kcard;
use nova_kit::controls::{hover_mix, hover_state, mix, row_fade_listener, slot_out, spinner, Button, ComposerEvent, TextField};
use nova_kit::icons::Mark;
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};

use super::data::{FactorySource, Status, Worker};
use crate::chat::ThreadView;
use crate::pages::home::ui::{Who, ROW};

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const SPLIT_TITLE_H: f32 = 18.;
const SPLIT_ROW_PAD_L: f32 = PAD - 6.;
const SPLIT_ROW_PAD_R: f32 = 6.;
const SPLIT_LIST_PAD_X: f32 = 6.;

pub const COMMAND: &str = "/tickets";

thread_local! {
    static SCENE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The 508 scene: the sample channel with its proposal card open.
pub fn scene() -> nova_shell::Route {
    SCENE.with(|s| s.set(true));
    nova_shell::Route::Channel("site-launch".into())
}

/// One proposed ticket: its editable title and its one worker.
#[derive(Clone)]
pub struct Row {
    pub title: Entity<TextField>,
    pub worker: CoreWorker,
    pub shown: Worker,
}

#[derive(Clone)]
pub enum State {
    Asking,
    Rows(Vec<Row>),
    /// Filed: each ticket's id and title, opening it in the Factory.
    Filed(Vec<(i64, SharedString)>),
}

#[derive(Default)]
pub struct Splits {
    pub by: HashMap<EntityId, State>,
    subs: HashMap<EntityId, Subscription>,
}

impl Global for Splits {}

pub fn state(view: &Entity<ThreadView>, cx: &App) -> Option<State> {
    cx.try_global::<Splits>().and_then(|s| s.by.get(&view.entity_id()).cloned())
}

/// Drops the subscription and card state of a `ThreadView` that was released.
pub(crate) fn forget(id: EntityId, cx: &mut App) {
    if cx.has_global::<Splits>() {
        let s = cx.global_mut::<Splits>();
        s.subs.remove(&id);
        s.by.remove(&id);
    }
}

fn set(view: &Entity<ThreadView>, s: Option<State>, cx: &mut App) {
    let id = view.entity_id();
    let g = cx.default_global::<Splits>();
    match s {
        Some(s) => g.by.insert(id, s),
        None => g.by.remove(&id),
    };
    cx.refresh_windows();
}

/// What the person sees for a worker the planner named.
fn shown(w: &CoreWorker, cx: &App) -> Worker {
    match w {
        CoreWorker::Pilot { id } => {
            let roster = nova_data::api(cx).and_then(|a| a.teammates_list(None).ok()).unwrap_or_default();
            Worker::Pilot(crate::pages::home::backend::who_of(Some(id), id, &roster))
        }
        CoreWorker::Model { agent, model } if model.is_empty() || model == "default" => Worker::Model(crate::pages::home::backend::model_name(agent)),
        CoreWorker::Model { model, .. } => Worker::Model(crate::pages::home::backend::model_name(model)),
    }
}

fn rows(proposed: Vec<Proposed>, cx: &mut App) -> Vec<Row> {
    proposed
        .into_iter()
        .map(|p| {
            let shown = shown(&p.worker, cx);
            let title = cx.new(|cx| TextField::new("Ticket title", ROW, cx).with_text(p.title));
            Row { title, worker: p.worker, shown }
        })
        .collect()
}

/// The sample channel's split (scenes and sample data): what the site-launch conversation asks for.
fn sample(cx: &mut App) -> Vec<Row> {
    let p = |title: &str, worker: CoreWorker| Proposed { title: title.into(), worker };
    let mut out = rows(
        vec![
            p("Signup form on the homepage", CoreWorker::Pilot { id: "researcher".into() }),
            p("Launch page visits chart", CoreWorker::Model { agent: "claude".into(), model: "claude-sonnet-5-5".into() }),
            p("Cookie banner", CoreWorker::Pilot { id: "scout".into() }),
        ],
        cx,
    );
    out[0].shown = Worker::Pilot(Who::Pilot(Mark::Lead));
    out[2].shown = Worker::Pilot(Who::Pilot(Mark::Scout));
    out
}

/// Asks for the split: the store's Pilot or planning model on the person's data, the sample's rows otherwise.
pub fn start(view: &Entity<ThreadView>, cx: &mut App) {
    let real = view.read(cx).model.real.clone();
    let Some(r) = real else {
        let rows = sample(cx);
        return set(view, Some(State::Rows(rows)), cx);
    };
    let (Some(api), Some(tid)) = (nova_data::api(cx), r.thread_id) else {
        return crate::pages::home::backend::fail("Write something first, then turn it into tickets.", cx);
    };
    set(view, Some(State::Asking), cx);
    let pilot = r.teammate.clone();
    let job = nova_data::seq_shell::rt::spawn(async move { api.tickets_propose(tid, pilot).await });
    let view = view.downgrade();
    cx.spawn(async move |cx| {
        let r = job.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.message));
        cx.update(|cx| {
            let Some(view) = view.upgrade() else { return };
            match r {
                Ok(p) => {
                    let rows = rows(p, cx);
                    set(&view, Some(State::Rows(rows)), cx)
                }
                Err(e) => {
                    set(&view, None, cx);
                    crate::pages::home::backend::fail(e, cx);
                }
            }
        });
    })
    .detach();
}

/// Create: files the rows left, posts the line into the channel, and shows the links.
pub fn create(view: &Entity<ThreadView>, cx: &mut App) {
    let Some(State::Rows(rows)) = state(view, cx) else { return };
    let picked: Vec<Proposed> = rows.iter().map(|r| Proposed { title: r.title.read(cx).text().trim().to_string(), worker: r.worker.clone() }).filter(|p| !p.title.is_empty()).collect();
    if picked.is_empty() {
        return crate::pages::home::backend::fail("Keep at least one ticket.", cx);
    }
    let real = view.read(cx).model.real.as_ref().and_then(|r| r.thread_id);
    let filed: Vec<(i64, SharedString)> = match (real, nova_data::api(cx)) {
        (Some(tid), Some(api)) => match api.tickets_file_by(tid, picked, view.read(cx).model.real.as_ref().and_then(|r| r.teammate.clone())) {
            Ok(t) => t.into_iter().map(|t| (t.id, t.title.into())).collect(),
            Err(e) => return crate::pages::home::backend::fail(e.message, cx),
        },
        _ => {
            // The sample: the tickets join the sample board's queue.
            let s = cx.default_global::<super::FactoryState>();
            let first = s.tickets.iter().map(|t| t.id).max().unwrap_or(0) + 1;
            let mut out = Vec::new();
            for (next, (p, r)) in (first..).zip(picked.into_iter().zip(rows.iter())) {
                let mut t = super::data::Fixtures.tickets()[0].clone();
                (t.id, t.title, t.worker, t.status) = (next, p.title.clone().into(), r.shown.clone(), Status::Queued);
                out.push((next, t.title.clone()));
                s.tickets.push(t);
            }
            out
        }
    };
    let names: Vec<String> = filed.iter().map(|(id, t)| format!("{t} (#{id})")).collect();
    let line = match filed.len() {
        1 => format!("Filed 1 ticket in Mission Control: {}", names[0]),
        n => format!("Filed {n} tickets in Mission Control: {}", names.join(", ")),
    };
    view.update(cx, |v, cx| {
        let now = nova_data::now_ms();
        let item = crate::chat::data::Item::message(crate::chat::data::Who::me(), &crate::pages::home::backend::stamp(now, now), crate::chat::data::spans(&line));
        v.push(item, cx);
    });
    if real.is_some() {
        super::real::reload(cx);
    }
    set(view, Some(State::Filed(filed)), cx);
}

/// The channel's body with the card over its composer, and /tickets listened for on its composer.
pub fn around(view: &Entity<ThreadView>, body: AnyElement, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = view.entity_id();
    if !cx.default_global::<Splits>().subs.contains_key(&id) {
        let v = view.downgrade();
        let composer = view.read(cx).composer.clone();
        let sub = cx.subscribe(&composer, move |_, ev: &ComposerEvent, cx| {
            if let (ComposerEvent::Command { name, .. }, Some(v)) = (ev, v.upgrade()) {
                if name.as_ref() == COMMAND {
                    start(&v, cx);
                }
            }
        });
        cx.default_global::<Splits>().subs.insert(id, sub);
    }
    if SCENE.with(|s| s.take()) {
        start(view, cx);
    }
    // The card takes its own space over the thread's stack (the tray, an ask, a notice, the chat box): it sits on the
    // stack and the thread's rows end above it.
    let over = state(view, cx).map_or(0.0, |s| card_height(&s) + CARD_GAP);
    let stack = view.update(cx, |v, cx| {
        v.ask_over = over;
        v.stack_height(cx)
    });
    let Some(s) = state(view, cx) else { return body };
    div()
        .size_full()
        .relative()
        .child(body)
        .child(div().absolute().left_0().bottom(u(stack + CARD_GAP)).w_full().px(u(nova_kit::units::sp_8)).flex().justify_center().child(div().w_full().max_w(u(nova_kit::units::CHAT_COLUMN)).child(card_for(view, s, window, cx))))
        .into_any_element()
}

/// The card's shape is the kit's card language (`controls::card`): its corners on a hairline, on the
/// page's fill with no shadow (it takes its own space over the chat box, it does not float), the title after its glyph, rows 36 tall with a numbered badge,
/// then the primary pill and the quiet Cancel.
const PAD: f32 = kcard::PAD;

fn badge(n: usize, t: &nova_kit::Theme) -> gpui::Div {
    div()
        .flex_none()
        .w(u(20.))
        .h(u(SPLIT_TITLE_H))
        .rounded(u(nova_kit::units::radius::CHIP))
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_card)
        .flex()
        .items_center()
        .justify_center()
        .child(label(n.to_string(), Role::META, t.text3))
}

/// One of the card's rows: the kit card's row height and corners, the hover fill on them.
fn card_row(id: String, window: &mut Window, cx: &mut App) -> (gpui::Stateful<gpui::Div>, Entity<nova_kit::motion::Tween>) {
    let t = cx.theme().clone();
    let id = gpui::ElementId::Name(id.into());
    let hs = hover_state(id.clone(), window, cx);
    let k = hover_mix(&hs, window, cx);
    let row = div()
        .id(id)
        .h(u(kcard::ROW_H))
        .pl(u(SPLIT_ROW_PAD_L))
        .pr(u(SPLIT_ROW_PAD_R))
        .rounded(u(kcard::ROW_RADIUS))
        .bg(mix(gpui::transparent_black(), t.hover, k))
        .flex()
        .items_center()
        .gap(u(10.))
        .on_hover(row_fade_listener(hs.clone()));
    (row, hs)
}

/// The card's title says what Create does (council, Nov 6): "Create 3 tickets in #site-launch".
pub fn card_title(s: &State, channel: &str) -> String {
    match s {
        State::Filed(_) => "Filed in Mission Control".into(),
        State::Asking => "Turn into tickets".into(),
        State::Rows(r) => {
            let n = r.len();
            format!("Create {n} ticket{} in #{}", if n == 1 { "" } else { "s" }, channel.trim_start_matches('#'))
        }
    }
}

/// The card's gap to the stack under it.
const CARD_GAP: f32 = 8.0;

/// The card's height: its title, a row a ticket (one while it reads), its footer.
fn card_height(s: &State) -> f32 {
    let rows = match s {
        State::Asking => 1,
        State::Rows(r) => r.len(),
        State::Filed(f) => f.len(),
    };
    kcard::TITLE_H + rows as f32 * kcard::ROW_H + kcard::FOOT_TOP + kcard::PILL_H + kcard::FOOT_BOTTOM
}

fn card_for(view: &Entity<ThreadView>, s: State, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let title = card_title(&s, &view.read(cx).model.name);
    let mut rows = div().px(u(SPLIT_LIST_PAD_X)).flex().flex_col();
    let v = view.clone();
    let close = move |id: &'static str, words: &'static str| {
        let v = v.clone();
        (id.to_string(), kcard::quiet(id, words).on_click(move |_, _, cx| set(&v, None, cx)))
    };
    let cells: Vec<(String, Button)> = match s {
        State::Asking => {
            rows = rows.child(div().h(u(kcard::ROW_H)).pl(u(SPLIT_ROW_PAD_L)).flex().items_center().gap(u(10.)).child(spinner(13., t.text3, window, cx)).child(label("Reading the conversation", ROW, t.text3)));
            vec![("split-create".to_string(), kcard::primary("split-create", "Create tickets").disabled()), close("split-cancel", "Cancel")]
        }
        State::Rows(list) => {
            for (i, r) in list.iter().enumerate() {
                let v = view.clone();
                let remove = Button::icon_only(gpui::ElementId::Name(format!("split-remove-{i}").into()), "x").on_click(move |_, _, cx| {
                    if let Some(State::Rows(mut rows)) = state(&v, cx) {
                        rows.remove(i);
                        let next = if rows.is_empty() { None } else { Some(State::Rows(rows)) };
                        set(&v, next, cx);
                    }
                });
                let (row, hs) = card_row(format!("split-row-{i}"), window, cx);
                // The row's X slots out beside it on hover, never shown at rest.
                let x = div().debug_selector(move || format!("split-remove-{i}")).child(remove);
                rows = rows.child(
                    row.debug_selector(move || format!("split-row-{i}"))
                        .child(badge(i + 1, &t))
                        .child(div().flex_1().min_w(px(0.)).child(r.title.clone()))
                        .child(super::board::worker(&r.shown, -1 - i as i64, 200., &t))
                        .child(slot_out(&hs, 28., x, window, cx)),
                );
            }
            let n = list.len();
            let words = if n == 1 { "Create 1 ticket".to_string() } else { format!("Create {n} tickets") };
            let v2 = view.clone();
            let go = kcard::primary("split-create", words).on_click(move |_, _, cx| create(&v2, cx));
            vec![("split-create".to_string(), go), close("split-cancel", "Cancel")]
        }
        State::Filed(filed) => {
            for (i, (id, title)) in filed.iter().enumerate() {
                let id = *id;
                let (row, _) = card_row(format!("split-filed-{i}"), window, cx);
                rows = rows.child(
                    row.cursor_pointer()
                        .debug_selector(move || format!("split-filed-{i}"))
                        .on_click(move |_, w, cx| super::open(id, w, cx))
                        .child(badge(i + 1, &t))
                        .child(div().flex_1().min_w(px(0.)).child(label(title.clone(), ROW, t.text1)))
                        .child(label(format!("#{id}"), Role::META, t.text3)),
                );
            }
            let v = view.clone();
            let done = kcard::primary("split-done", "Done").on_click(move |_, _, cx| set(&v, None, cx));
            vec![("split-done".to_string(), done)]
        }
    };
    kcard::frame(cx)
        .w_full()
        .bg(t.bg)
        .debug_selector(|| "split-card".into())
        .child(kcard::title(Some("factory"), title, cx))
        .child(rows)
        .child(kcard::decision_footer("split-foot", cells))
        .into_any_element()
}

#[cfg(test)]
pub(crate) fn subs_len(cx: &App) -> usize {
    cx.try_global::<Splits>().map_or(0, |s| s.subs.len())
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use nova_data::serde_json::json;
    use nova_kit::controls::ComposerEvent;
    use nova_shell::{Chrome, Route};

    use super::{state, State};
    use crate::pages::factory;

    fn click(cx: &mut VisualTestContext, sel: &'static str) {
        cx.run_until_parked();
        let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
        cx.simulate_click(b.center(), Modifiers::none());
        cx.run_until_parked();
        // A pane slides and a dialog fades (round 2, lane M): wait out the motion the click started.
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
    }

    /// Chats audit (scene 508): the proposal takes its own space over the chat box. It ends above the goal tray and
    /// the box, and nothing draws under or over it. Contract change (BRAND.md 20: a notice is never a bordered white
    /// card): the rate limit is the shelf the box sits on, so it stands in the stack under the card, not in the thread.
    #[gpui::test]
    fn the_proposal_takes_its_own_space_over_the_chat_box(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::scene(), Chrome::Mac));
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
        }
        let at = |cx: &mut VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
        let (card, stack, notice) = (at(cx, "split-card"), at(cx, "composer-column"), at(cx, "rate-limit"));
        assert!(card.bottom() <= stack.top(), "the card ends above the tray and the box: {card:?} over {stack:?}");
        assert!(notice.top() >= card.bottom() && notice.bottom() <= stack.bottom(), "the limit is the stack's shelf, under the card: {notice:?} {card:?} {stack:?}");
        assert!((card.size.width - stack.size.width).abs() < gpui::px(0.5) && card.left() == stack.left(), "one column, one width: {card:?} {stack:?}");
        assert!((f32::from(stack.top() - card.bottom()) - super::CARD_GAP).abs() < 1.0, "the card sits its gap over the stack: {card:?} over {stack:?}");
    }

    /// The sample channel: the more menu's Turn into tickets shows the proposal as a card in the channel; a removed row
    /// is not filed; Create puts the rest on the board, says so in the channel, and the card's links open each ticket.
    #[gpui::test]
    fn the_more_menu_turns_a_channel_into_tickets_on_the_board(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Channel("site-launch".into()), Chrome::Mac));
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        // The header's more button opens the thread menu (chat::more); Turn into tickets sits after its own rows.
        // Contract change (Good Company BRAND.md 16): the menu is a row in Details, which the bar's pane toggle opens.
        click(cx, "hdr-pane");
        click(cx, "hdr-more");
        assert_eq!(
            cx.update(|_, cx| nova_kit::overlays::open_id(cx).map(|s| s.to_string())).as_deref(),
            Some(crate::pages::foundations::sidebar_menu::THREAD_MENU),
            "the thread menu opens"
        );
        // Frames as the window draws them: the first measures the menu, the next places it at the pointer.
        for _ in 0..2 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
            nova_kit::motion::run_out();
            cx.update(|w, cx| { w.simulate_next_frame(cx); });
            cx.run_until_parked();
        }
        click(cx, "sidebar-thread-menu-tickets");
        assert!(cx.debug_bounds("split-card").is_some(), "the proposal is a card in the channel");
        for sel in ["split-row-0", "split-row-1", "split-row-2"] {
            assert!(cx.debug_bounds(sel).is_some(), "{sel}");
        }
        // The kit card's footer (the reference question card): the primary pill first at the card's inset,
        // the quiet Cancel after it, one height.
        let (card, cancel, go) = (cx.debug_bounds("split-card").unwrap(), cx.debug_bounds("split-cancel").unwrap(), cx.debug_bounds("split-create").unwrap());
        assert!(go.right() <= cancel.left() && go.left() - card.left() <= gpui::px(nova_kit::controls::card::PAD + 1.), "Create, then Cancel, at the left: {cancel:?} {go:?} {card:?}");
        assert_eq!(go.size.height, cancel.size.height, "one height in the footer");
        assert_eq!(go.size.height, gpui::px(nova_kit::controls::card::PILL_H), "the card's pill");
        assert!(cx.debug_bounds("split-close").is_none(), "no x in the header either");
        let before = cx.update(|_, cx| factory::state(cx).tickets.len());
        // The rows' X shows only on hover, beside the row.
        assert!(cx.debug_bounds("split-remove-2").is_none(), "no x at rest");
        let row = cx.debug_bounds("split-row-2").unwrap();
        cx.simulate_mouse_move(row.center(), None, Modifiers::none());
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        assert!(cx.debug_bounds("split-remove-2").is_some_and(|x| x.left() > row.center().x && x.right() <= row.right() + gpui::px(8.)), "it slots out at the row's end (the last 8 px of its slide)");
        click(cx, "split-remove-2");
        assert!(cx.debug_bounds("split-row-2").is_none(), "removed");
        click(cx, "split-create");
        let s = cx.update(|_, cx| factory::state(cx));
        assert_eq!(s.tickets.len(), before + 2, "two filed");
        let filed: Vec<_> = s.tickets[before..].iter().map(|t| (t.title.to_string(), t.worker.words(), t.status)).collect();
        assert_eq!(filed[0], ("Signup form on the homepage".into(), "Pilot Lead".into(), factory::data::Status::Queued));
        assert!(filed[1].1.starts_with("Model "), "{filed:?}");
        let view = cx.update(|_, cx| crate::chat::thread("site-launch", cx));
        let last = cx.update(|_, cx| format!("{:?}", view.read(cx).model.items.last()));
        assert!(last.contains("Filed 2 tickets in Mission Control"), "one line in the channel: {last}");
        click(cx, "split-filed-0");
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), Route::Factory);
        assert_eq!(cx.update(|_, cx| factory::state(cx).view), factory::View::Ticket(s.tickets[before].id), "its link opens the ticket");
    }

    /// Council run 3 (spacing): 24 from a message group's last line to the next author row (the "Request timed out"
    /// group included), and 24 above the "Mobile app" and "Direct" sidebar labels.
    #[gpui::test]
    fn groups_and_sidebar_sections_sit_24_apart(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Channel("site-launch".into()), Chrome::Mac));
        cx.run_until_parked();
        let mut gaps = vec![];
        const ROWS: [&str; 13] = ["msg-row-0", "msg-row-1", "msg-row-2", "msg-row-3", "msg-row-4", "msg-row-5", "msg-row-6", "msg-row-7", "msg-row-8", "msg-row-9", "msg-row-10", "msg-row-11", "msg-row-12"];
        for ix in 0..12 {
            if let (Some(a), Some(b)) = (cx.debug_bounds(ROWS[ix]), cx.debug_bounds(ROWS[ix + 1])) {
                gaps.push((ix, f32::from(b.top() - a.bottom())));
            }
        }
        assert!(gaps.len() >= 3, "several consecutive groups drawn: {gaps:?}");
        let mut errored = false;
        for s in ["error-card-0", "error-card-1", "error-card-2", "error-card-3", "error-card-4", "error-card-5", "error-card-6", "error-card-7", "error-card-8", "error-card-9", "error-card-10", "error-card-11"] {
            errored |= cx.debug_bounds(s).is_some();
        }
        assert!(errored, "the Request timed out group is drawn");
        // Contract change (T58, the spacing): message groups sit 16 apart, not 24.
        for (ix, g) in &gaps {
            assert!((g - crate::chat::items::MESSAGE_GAP).abs() < 0.01, "row {ix} to the next author row is 16, not {g}: {gaps:?}");
        }
        let centre = |cx: &mut gpui::VisualTestContext, s: &'static str| f32::from(cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn")).center().y);
        let bottom = |cx: &mut gpui::VisualTestContext, s: &'static str| f32::from(cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn")).bottom());
        // A label's box is 20 tall: its centre is 10 under its top.
        // Contract change (People sat between Channels and Threads): Threads follows Channels and People comes last.
        assert!((centre(cx, "section-title-1") - 10.0 - bottom(cx, "sb-row-release-notes") - nova_shell::sidebar::GROUP_GAP).abs() < 0.6, "Threads");
        assert!((centre(cx, "direct-title") - 10.0 - bottom(cx, "sb-row-release-checklist") - nova_shell::sidebar::GROUP_GAP).abs() < 0.6, "People");
    }

    /// The person's channel on a throwaway store with the fake CLI: /tickets asks the Pilot the channel addresses (here
    /// the planning default), the card shows its tickets, and Create files them with one worker each, linked to the
    /// channel, with one line in the channel.
    #[gpui::test]
    fn tickets_command_splits_a_stored_channel_with_the_planner(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("split-tickets"), cx);
        });
        let b = cx.update(|cx| crate::pages::home::backend::back(cx).unwrap());
        let tid = {
            let s = b.api.store.lock().unwrap();
            let ada: nova_data::sequence_core::teammates::Teammate =
                nova_data::serde_json::from_value(json!({ "id": "ada", "name": "Ada", "agent": "claude", "model": "sonnet-4.5" })).unwrap();
            s.put_teammate(&ada).unwrap();
            let tid = s.create_thread("launch", "claude", None).unwrap();
            s.add_message(tid, "user", "text", "Add a signup form to the homepage hero").unwrap();
            s.add_message(tid, "user", "text", "Also a pricing page with three tiers").unwrap();
            tid
        };
        let key = crate::real::thread_key(tid);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Channel(key.clone().into()), Chrome::Mac));
        cx.run_until_parked();
        let view = cx.update(|_, cx| crate::chat::thread(&key, cx));
        view.update(cx, |v, cx| v.composer.update(cx, |_, cx| cx.emit(ComposerEvent::Command { name: super::COMMAND.into(), arg: String::new() })));
        let mut rows = 0;
        for _ in 0..400 {
            cx.run_until_parked();
            if let Some(State::Rows(r)) = cx.update(|_, cx| state(&view, cx)) {
                rows = r.len();
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert_eq!(rows, 2, "the planner's two tickets are on the card");
        click(cx, "split-create");
        let board = b.api.factory_board().unwrap();
        let cards: Vec<_> = board.columns.iter().flat_map(|c| c.cards.iter()).collect();
        let titles: Vec<&str> = cards.iter().map(|c| c.ticket.title.as_str()).collect();
        assert_eq!(titles.len(), 2, "{titles:?}");
        assert!(titles.contains(&"Add a signup form to") && titles.contains(&"Also a pricing page with"), "{titles:?}");
        for c in &cards {
            assert_eq!(c.worker, nova_data::sequence_core::tickets::Worker::Pilot { id: "ada".into() }, "one worker each");
            assert_eq!(c.ticket.link("source"), Some(tid.to_string().as_str()), "linked to the channel");
            // T31: attached to the person who asked and the Pilot that planned it, never an account.
            assert_eq!((c.ticket.link("asked_by"), c.ticket.link("planned_by")), (Some("me"), Some("Ada")));
        }
        let shown = cx.update(|_, cx| factory::state(cx)).ticket(cards[0].ticket.id).and_then(|t| t.origin());
        assert_eq!(shown, Some(format!("Asked by {}, planned by Ada", crate::pages::home::ui::Who::me().name())));
        let said = b.api.store.lock().unwrap().text_messages(tid, 10).unwrap();
        assert!(said.last().unwrap().body.starts_with("Filed 2 tickets in "), "{:?}", said.last());
        assert!(matches!(cx.update(|_, cx| state(&view, cx)), Some(State::Filed(f)) if f.len() == 2));
    }

    /// Council, Nov 6 (GPT run): the card's title says what Create does, with the real count and channel.
    #[gpui::test]
    fn the_card_title_names_the_count_and_the_channel(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let rows = cx.update(super::sample);
        let one = vec![rows[0].clone()];
        assert_eq!(super::card_title(&State::Rows(rows), "site-launch"), "Create 3 tickets in #site-launch");
        assert_eq!(super::card_title(&State::Rows(one), "#launch-film"), "Create 1 ticket in #launch-film");
        assert_eq!(super::card_title(&State::Asking, "site-launch"), "Turn into tickets");
    }
}
