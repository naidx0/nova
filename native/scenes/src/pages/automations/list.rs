//! 301 list, 312 table and 310 templates: one header (List / Table switch and + New) over the
//! describe pill and the automations grouped by kind, a table of them, or the template gallery.

use std::cell::RefCell;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, Context, Div, ElementId, Entity, Focusable, Global, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    Point, Render, SharedString, StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{card, chip, fade_listener, hover_mix, hover_state, mix, row_fade_listener, Button, Toggle};
use nova_kit::overlays::{context, context::ContextMenuExt, MenuEntry, MenuItem};
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_3, sp_5, sp_6, sp_7};
use nova_shell::HeaderTitle;

use super::data::{Automation, Group, RunStatus, Runner, TriggerKind, TEMPLATE_FILTERS};
use super::store::Store;
use super::widgets::{column, describe_pill, group_label, ic, runner_label, timed, Dropdown, Lead, ROW_BORDER_H, RUN_ROW_H, RUN_ROW_LAST_H};
use super::{go, Page};

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const LIST_HEAD_H: f32 = 32.;
const LIST_HEAD_PAD_X: f32 = 12.;
const DROP_LINE_H: f32 = 2.;
/// Plan section 13, M3: where a hovered row's grip sits, in the room left of its glyph.
const GRIP_X: f32 = 1.;
const LIST_TAG_H: f32 = 22.;
const LIST_TAG_PAD_X: f32 = 8.;
const LIST_NEW_H: f32 = 28.;
const LIST_COLUMN_HEAD_H: f32 = 33.;
const LIST_EMPTY_H: f32 = 96.;

/// The header's right slot: the primary + New. The table is no second page (owner, Nov 5: one list, the table folds
/// under it), so there is no List / Table switch here.
fn header_right() -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(u(sp_5))
        .child(div().debug_selector(|| "auto-new".into()).child(Button::primary("auto-new", "New").icon("plus").on_click(|_, window, cx| go("describe", window, cx))))
        .into_any_element()
}

fn header() -> (HeaderTitle, Option<AnyElement>) {
    (HeaderTitle::Plain("Routines".into()), Some(header_right()))
}

fn send_describe(store: &Entity<Store>) -> impl Fn(&mut Window, &mut App) + 'static {
    let store = store.clone();
    move |window, cx| {
        let text = store.read(cx).describe.read(cx).text().to_string();
        if store.update(cx, |s, cx| s.start_draft(&text, cx)) {
            go("draft", window, cx);
        } else {
            let f = store.read(cx).describe.clone();
            window.focus(&f.read(cx).focus_handle(cx), cx);
        }
    }
}

/// The row's actions, the same in its more menu and its right-click menu (301 "more").
const ACTIONS: [(&str, &str, &str); 5] =
    [("open", "arrow-up-right", "Open"), ("edit", "pencil", "Edit"), ("run", "play", "Run now"), ("duplicate", "layers", "Duplicate"), ("delete", "trash", "Delete")];

/// Runs action `i` of [`ACTIONS`] on automation `id`; Delete asks once first.
fn pick(store: &Entity<Store>, id: &str, i: usize, window: &mut Window, cx: &mut App) {
    let (s, id) = (store.clone(), id.to_string());
    match i {
        0 => go(&format!("detail/{id}"), window, cx),
        1 => {
            if let Some(kind) = s.update(cx, |s, cx| s.edit(&id, cx)) {
                go(&format!("new/{}", kind.slug()), window, cx);
            }
        }
        2 => {
            s.update(cx, |s, cx| s.run_now(&id, cx));
            go(&format!("detail/{id}"), window, cx);
        }
        3 => s.update(cx, |s, cx| s.duplicate(&id, cx)),
        _ => {
            let name = s.read(cx).item(&id).map(|a| a.name.clone()).unwrap_or_default();
            context::confirm(DELETE, format!("Delete {name}?"), None, "Delete", true, move |_, cx| s.update(cx, |s, cx| s.delete(&id, cx)), window, cx);
        }
    }
}

/// The confirm before a delete.
pub const DELETE: &str = "auto-delete";
/// The row's right-click menu.
pub const ROW_MENU: &str = "auto-row-menu";

/// The row's more menu (301 "more"): open, edit, run now, duplicate, delete.
fn more_menu(store: &Entity<Store>, a: &Automation) -> Dropdown {
    let (s, id) = (store.clone(), a.id.clone());
    Dropdown::new(ElementId::Name(format!("auto-more-{}", a.id).into()), "")
        .test_id(format!("auto-more-{}", a.id))
        .icon_only("dots")
        .options(ACTIONS.map(|(_, icon, text)| (Lead::Icon(icon), SharedString::from(text))), None)
        .on_pick(move |i, window, cx| pick(&s, &id, i, window, cx))
}

/// The same actions at the pointer (a right-click on the row).
pub fn open_row_menu(store: &Entity<Store>, id: &str, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let mut entries = Vec::new();
    for (i, (key, icon, text)) in ACTIONS.into_iter().enumerate() {
        if i == ACTIONS.len() - 1 {
            entries.push(MenuEntry::Divider);
        }
        let (s, id) = (store.clone(), id.to_string());
        entries.push(MenuEntry::Item(MenuItem::new(key, nova_kit::overlays::Lead::Icon(icon), text).on_select(move |w, cx| pick(&s, &id, i, w, cx))));
    }
    context::open_at(ROW_MENU, at, 200., entries, window, cx);
}

/// The person's order of automations (by id), kept in local UI settings (`automations.order`).
#[derive(Clone, Default)]
pub struct Order(pub Vec<String>);
impl Global for Order {}

fn order(cx: &mut App) -> Order {
    if !cx.has_global::<Order>() {
        let saved = crate::pages::foundations::settings::get("automations.order").unwrap_or_default();
        cx.set_global(Order(saved.split(',').filter(|s| !s.is_empty()).map(String::from).collect()));
    }
    cx.global::<Order>().clone()
}

/// Lays the order over `items`: known ones in the saved order, new ones first as they came.
pub fn ordered(items: &mut [Automation], o: &Order) {
    if o.0.is_empty() {
        return;
    }
    nova_data::sequence_core::sort::by_key(items, |a| o.0.iter().position(|x| *x == a.id).map(|i| i as i64).unwrap_or(-1));
}

/// A row dragged in its group: the automation and the words its preview shows.
#[derive(Clone, Debug)]
pub struct AutoDrag {
    pub id: String,
    pub group: Group,
    pub name: SharedString,
}

thread_local! {
    static DRAGGING: RefCell<Option<(String, Group)>> = const { RefCell::new(None) };
}

struct RowPreview {
    name: SharedString,
}

impl Render for RowPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        div()
            .h(u(LIST_HEAD_H))
            .px(u(LIST_HEAD_PAD_X))
            .flex()
            .items_center()
            .rounded(u(nova_kit::units::radius::CARD))
            .bg(t.raised)
            .border(u(0.5))
            .border_color(t.border_popover)
            .shadow(t.shadow_popover())
            .opacity(0.94)
            .child(label(self.name.clone(), Role::BODY, t.text1))
    }
}

/// Moves `id` to where `onto` is in their group (after it when moving down, before it when moving
/// up) and keeps the order.
fn reorder(store: &Entity<Store>, id: &str, onto: &str, cx: &mut App) {
    let mut items = store.read(cx).items.clone();
    let o = order(cx);
    ordered(&mut items, &o);
    let (Some(from), Some(to)) = (items.iter().position(|a| a.id == id), items.iter().position(|a| a.id == onto)) else { return };
    let a = items.remove(from);
    items.insert(to, a);
    let ids: Vec<String> = items.iter().map(|a| a.id.clone()).collect();
    crate::pages::foundations::settings::set("automations.order", &ids.join(","));
    cx.set_global(Order(ids));
    store.update(cx, |_, cx| cx.notify());
}

/// A wrapper whose presses stay inside it, so controls in a clickable row never open the row.
fn swallow_clicks() -> Div {
    div()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// A toggle that flips the automation on or off and never opens the row under it.
fn enabled_toggle(store: &Entity<Store>, a: &Automation, scope: &str) -> Div {
    let (s, id) = (store.clone(), a.id.clone());
    let sel = format!("auto-{scope}-on-{}", a.id);
    swallow_clicks()
        .debug_selector(move || sel)
        .child(Toggle::new(ElementId::Name(format!("auto-{scope}-on-{}", a.id).into()), a.enabled).on_change(move |on, _, cx| {
            s.update(cx, |s, cx| s.set_enabled(&id, on, cx));
        }))
}

/// COMPONENTS F "Automation row" (301): 44 tall (the last 43) in its group card. Icon 16 text-2 at
/// 14, name 14 text-1 at 48 over its trigger line 12 text-3, runner at 322, last run 13 text-3 at
/// 505, toggle at 626, more centred at 692. A paused row dims to half.
fn row(store: &Entity<Store>, a: &Automation, last: bool, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let t = cx.theme().clone();
    let rid = ElementId::Name(format!("auto-row-{}", a.id).into());
    let hs = hover_state(rid.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let dim = if a.enabled { 1.0 } else { 0.5 };
    let home = store.read(cx).home_tz.clone();
    let id = a.id.clone();
    let at = |x: f32| div().absolute().left(u(x)).top_0().h_full().flex().items_center();
    let sel = format!("auto-row-{}", a.id);
    // Drag within the group: the drop line runs along the side the row will land on.
    let group: SharedString = format!("auto-drop-{}", a.id).into();
    let line = DRAGGING.with(|d| d.borrow().clone()).filter(|(did, g)| cx.has_active_drag() && *g == a.group && *did != a.id).map(|(did, _)| {
        let items = store.read(cx).items.clone();
        let mut items = items;
        ordered(&mut items, &order(cx));
        let pos = |x: &str| items.iter().position(|i| i.id == x);
        let below = pos(&did) < pos(&a.id);
        let c = t.primary;
        let l = div().absolute().left(u(10.)).right(u(10.)).h(u(DROP_LINE_H)).rounded_full().group_drag_over::<AutoDrag>(group.clone(), move |s| s.bg(c));
        if below { l.bottom(u(-1.)) } else { l.top(u(-1.)) }
    });
    let (menu_store, menu_id, drop_store, onto, g) = (store.clone(), a.id.clone(), store.clone(), a.id.clone(), a.group);
    div()
        .id(rid)
        .debug_selector(move || sel)
        .group(group)
        .relative()
        .h(u(if last { ROW_H - ROW_BORDER_H } else { ROW_H }))
        .when(!last, |d| d.border_b(u(1.)).border_color(t.hairline))
        .bg(mix(gpui::hsla(0., 0., 0., 0.), t.hover, h))
        .cursor_pointer()
        .on_hover(row_fade_listener(hs))
        .on_click(move |_, window, cx| go(&format!("detail/{id}"), window, cx))
        .on_context_menu(move |at, w, cx| open_row_menu(&menu_store, &menu_id, at, w, cx))
        .on_drag(AutoDrag { id: a.id.clone(), group: a.group, name: a.name.clone().into() }, |d, _, _, cx| {
            DRAGGING.with(|x| *x.borrow_mut() = Some((d.id.clone(), d.group)));
            let name = d.name.clone();
            cx.new(|_| RowPreview { name })
        })
        .on_drop(move |d: &AutoDrag, _, cx| {
            DRAGGING.with(|x| *x.borrow_mut() = None);
            if d.group == g && d.id != onto {
                reorder(&drop_store, &d.id, &onto, cx);
            }
        })
        .children(line)
        .children(nova_kit::controls::grip(format!("auto-grip-{}", a.id), h, &t).map(|g| at(GRIP_X).child(g)))
        .child(at(14.).opacity(dim).child(ic(a.icon, 16., t.text2)))
        .child(
            at(48.)
                .opacity(dim)
                .child(card::title_detail(label(a.name.clone(), Role::BODY, t.text1), Some(timed(a.trigger.summary_in(&home), Role::META, t.text3)))),
        )
        .child(at(322.).opacity(dim).child(runner_label(&a.runner, Role::SECONDARY, t.text2, cx)))
        .child(at(505.).opacity(dim).child(last_run(a, window, cx)))
        .child(at(626.).child(enabled_toggle(store, a, "list")))
        .child(at(678.).child(swallow_clicks().child(more_menu(store, a))))
}

/// The row's last run. A git automation whose newest run failed shows a "Check failed" chip that opens that run's log.
fn last_run(a: &Automation, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let failed = a.runs.first().is_some_and(|r| r.status == RunStatus::Failed);
    if !(failed && a.trigger.kind() == TriggerKind::Git) {
        return label(a.last.clone(), Role::META, t.text3).into_any_element();
    }
    let (sel, id) = (format!("auto-check-failed-{}", a.id), a.id.clone());
    let cid = ElementId::Name(sel.clone().into());
    let hs = hover_state(cid.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    div()
        .id(cid)
        .debug_selector(move || sel)
        .h(u(LIST_TAG_H))
        .px(u(LIST_TAG_PAD_X))
        .flex()
        .items_center()
        .gap(u(sp_3))
        .rounded_full()
        .border(u(0.5))
        .border_color(t.border_control)
        .bg(mix(gpui::hsla(0., 0., 0., 0.), t.hover, h))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            go(&format!("run/{id}/0"), window, cx);
        })
        .child(ic("alert-circle", 12., t.bad_text))
        .child(label("Check failed", Role::META, t.bad_text))
        .into_any_element()
}

/// A list row: room for the name and its trigger line with a gap between them (owner 00:54Z: "bunched").
pub const ROW_H: f32 = 60.0;

/// 301: the describe pill, then a card per group with its label and count above it.
/// 301 with 312 folded under it: the list, then "Table view", which opens the table below the list (path "table") and
/// folds it again; the list stays where it is.
pub fn list(store: &Entity<Store>, table_path: bool, window: &mut Window, cx: &mut App) -> Page {
    let table_open = table_path || cx.try_global::<TableOpen>().is_some_and(|t| t.0);
    let mut items = store.read(cx).items.clone();
    let o = order(cx);
    ordered(&mut items, &o);
    if items.is_empty() {
        let new = Button::primary("auto-empty-new", "New routine").icon("plus").on_click(|_, window, cx| go("describe", window, cx));
        let body = nova_kit::controls::empty_state("automation", "No routines", Some(new), cx);
        return Page { title: HeaderTitle::Plain("Routines".into()), right: Some(header_right()), body: body.into_any_element() };
    }
    let describe = store.read(cx).describe.clone();
    let mut children: Vec<AnyElement> = vec![describe_pill(&describe, send_describe(store), cx).into_any_element()];
    for g in Group::ALL {
        let group: Vec<&Automation> = items.iter().filter(|a| a.group == g).collect();
        if group.is_empty() {
            continue;
        }
        let mut c = open_list(cx);
        let n = group.len();
        for (i, a) in group.into_iter().enumerate() {
            c = c.child(row(store, a, i + 1 == n, window, cx));
        }
        children.push(div().mt(u(24.)).child(group_label(g.label(), n, cx)).into_any_element());
        children.push(div().mt(u(10.)).child(c).into_any_element());
    }
    children.push(table_fold(table_open, table_path, cx).into_any_element());
    if table_open {
        let view = cx.try_global::<TableView>().cloned().unwrap_or_default();
        children.push(div().mt(u(8.)).flex().child(pilot_filter(&items, &view, cx)).into_any_element());
        children.push(div().mt(u(8.)).child(table_card(store, &items, window, cx)).into_any_element());
    }
    let (title, right) = header();
    Page { title, right, body: column("auto-list", 720., 19.5, children).into_any_element() }
}

/// Review 9 (Nov 20 2026): lists of things are open tables like Plugins and Tools, not a boxed card; a group's rows
/// and the table under the list sit between two hairlines, each row with its own hairline under it.
fn open_list(cx: &App) -> Div {
    let t = cx.theme();
    div().relative().border_t(nova_kit::units::hair(1.)).border_b(nova_kit::units::hair(1.)).border_color(t.hairline)
}

/// The table under the list is open (the page keeps it; the "table" path opens it too).
#[derive(Default)]
pub struct TableOpen(pub bool);

impl Global for TableOpen {}

/// The quiet fold under the list: a chevron and "Table view"; a click opens or folds the table in place, without
/// leaving the page (so nothing above it moves).
fn table_fold(open: bool, on_path: bool, cx: &mut App) -> impl IntoElement {
    let t = cx.theme().clone();
    div()
        .id("auto-table-toggle")
        .debug_selector(|| "auto-table-toggle".into())
        .mt(u(24.))
        .h(u(LIST_NEW_H))
        .flex()
        .items_center()
        .gap(u(6.))
        .cursor_pointer()
        .text_color(t.text3)
        .hover(|d| d.text_color(t.text1))
        .on_click(move |_, window, cx| {
            cx.set_global(TableOpen(!open));
            if on_path {
                go("", window, cx);
            }
            window.refresh();
        })
        .child(nova_kit::icons::icon(if open { "chevron-down" } else { "chevron-right" }, 12., t.text3))
        .child(label("Table view", Role::META, t.text3))
}

/// R10i (review 10, Nov 20 2026: "more like a database table where you can sort"): the table's columns, in order; a
/// click on a head sorts by it, rising, then falling, then back to the person's own order.
pub const COLS: [(f32, &str); 5] = [(44., "Name"), (254., "Trigger"), (334., "When"), (484., "Pilot"), (584., "Last")];

/// How the table under the list reads: sorted by a column of [`COLS`] (and falling when `desc`), and only the routines
/// one Pilot (by its name) runs. The page keeps it while the app runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableView {
    pub sort: Option<(usize, bool)>,
    pub pilot: Option<String>,
}

impl Global for TableView {}

/// The next sort a press on column `col`'s head gives: rising, then falling, then none.
pub fn next_sort(now: Option<(usize, bool)>, col: usize) -> Option<(usize, bool)> {
    match now {
        Some((c, false)) if c == col => Some((col, true)),
        Some((c, true)) if c == col => None,
        _ => Some((col, false)),
    }
}

fn kind_word(a: &Automation) -> &'static str {
    if a.group == Group::Briefs { "Briefs" } else { a.trigger.kind().label() }
}

/// The rows the table lists: `items` (already in the person's order) filtered to the picked Pilot and sorted by the
/// picked column; equal keys keep the person's order. Last sorts by when the newest run started (never run is oldest).
pub fn table_rows(items: &[Automation], v: &TableView) -> Vec<Automation> {
    let mut rows: Vec<Automation> = items.iter().filter(|a| v.pilot.as_deref().is_none_or(|p| a.runner.name().as_ref() == p)).cloned().collect();
    if let Some((col, desc)) = v.sort {
        let text = |a: &Automation| -> String {
            match col {
                0 => a.name.to_lowercase(),
                1 => kind_word(a).to_lowercase(),
                2 => a.trigger.summary().to_lowercase(),
                _ => a.runner.name().to_lowercase(),
            }
        };
        let last = |a: &Automation| a.runs.first().map_or(i64::MIN, |r| r.at);
        nova_data::sequence_core::sort::by(&mut rows, &|x, y| {
            let o = if col == 4 { last(x).cmp(&last(y)) } else { text(x).cmp(&text(y)) };
            if desc { o.reverse() } else { o }
        });
    }
    rows
}

/// The table's Pilot filter: every Pilot that runs a routine, by name, after "All Pilots".
fn pilot_filter(items: &[Automation], v: &TableView, cx: &mut App) -> impl IntoElement {
    let mut names: Vec<(Runner, SharedString)> = Vec::new();
    for a in items {
        let n = a.runner.name();
        if !names.iter().any(|(_, x)| *x == n) {
            names.push((a.runner.clone(), n));
        }
    }
    let picked = v.pilot.as_deref().and_then(|p| names.iter().position(|(_, n)| n.as_ref() == p)).map_or(0, |i| i + 1);
    let label: SharedString = if picked == 0 { "All Pilots".into() } else { names[picked - 1].1.clone() };
    let options = std::iter::once((Lead::None, SharedString::from("All Pilots"))).chain(names.iter().map(|(r, n)| (Lead::Runner(r.clone()), n.clone()))).collect::<Vec<_>>();
    let pick: Vec<Option<String>> = std::iter::once(None).chain(names.iter().map(|(_, n)| Some(n.to_string()))).collect();
    let _ = cx;
    Dropdown::new("auto-table-pilot", label).test_id("auto-table-pilot".into()).options(options, Some(picked)).on_pick(move |i, window, cx| {
        let mut v = cx.try_global::<TableView>().cloned().unwrap_or_default();
        v.pilot = pick.get(i).cloned().flatten();
        cx.set_global(v);
        window.refresh();
    })
}

/// COMPONENTS F "Table" (312), folded under the list in its 720 column: header row 32 with labels 12 text-3, rows 44.
/// Columns from the card's left edge: icon 14, Name 44, Trigger 254, When 334, Pilot 484, Last 584, toggle 666; each
/// cell ends in an ellipsis before the next.
fn table_card(store: &Entity<Store>, items: &[Automation], window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let view = cx.try_global::<TableView>().cloned().unwrap_or_default();
    let cell = |e: Div, w: f32| crate::pages::home::ui::clipped(e, w);
    let at = |x: f32| div().absolute().left(u(x)).top_0().h_full().flex().items_center();
    let mut head = div().relative().h(u(LIST_COLUMN_HEAD_H)).border_b(u(1.)).border_color(t.hairline);
    for (col, (x, name)) in COLS.into_iter().enumerate() {
        let sorted = view.sort.filter(|(c, _)| *c == col).map(|(_, desc)| desc);
        let sel = match sorted {
            Some(true) => format!("auto-thead-{name}-desc"),
            Some(false) => format!("auto-thead-{name}-asc"),
            None => format!("auto-thead-{name}"),
        };
        let ink = if sorted.is_some() { t.text1 } else { t.text3 };
        let now = view.sort;
        head = head.child(
            at(x).child(
                div()
                    .id(ElementId::Name(format!("auto-thead-{name}").into()))
                    .debug_selector(move || sel)
                    .flex()
                    .items_center()
                    .gap(u(4.))
                    .cursor_pointer()
                    .hover(|d| d.opacity(0.75))
                    .on_click(move |_, window, cx| {
                        let mut v = cx.try_global::<TableView>().cloned().unwrap_or_default();
                        v.sort = next_sort(now, col);
                        cx.set_global(v);
                        window.refresh();
                    })
                    .child(label(name, Role::META, ink))
                    .children(sorted.map(|desc| nova_kit::icons::icon(if desc { "chevron-down" } else { "chevron-up" }, 12., ink))),
            ),
        );
    }
    let rows = table_rows(items, &view);
    let mut c = open_list(cx).child(head);
    let n = rows.len();
    for (i, a) in rows.iter().enumerate() {
        let rid = ElementId::Name(format!("auto-trow-{}", a.id).into());
        let hs = hover_state(rid.clone(), window, cx);
        let h = hover_mix(&hs, window, cx);
        let id = a.id.clone();
        let group = kind_word(a);
        let sel = format!("auto-trow-{}", a.id);
        let last = i + 1 == n;
        c = c.child(
            div()
                .id(rid)
                .debug_selector(move || sel)
                .relative()
                .h(u(if last { RUN_ROW_LAST_H } else { RUN_ROW_H }))
                .when(i + 1 < n, |d| d.border_b(u(1.)).border_color(t.hairline))
                .bg(mix(gpui::hsla(0., 0., 0., 0.), t.hover, h))
                .cursor_pointer()
                .on_hover(row_fade_listener(hs))
                .on_click(move |_, window, cx| go(&format!("detail/{id}"), window, cx))
                .child(at(14.).child(ic(a.icon, 16., t.text2)))
                .child(at(44.).child(cell(label(a.name.clone(), Role::BODY, t.text1), 198.)))
                .child(at(254.).child(cell(label(group, Role::META, t.text3), 70.)))
                .child(at(334.).child(cell(label(a.trigger.summary(), Role::META, t.text3), 140.)))
                .child(at(484.).child(div().w(u(92.)).overflow_hidden().child(runner_label(&a.runner, Role::BODY, t.text2, cx))))
                .child(at(584.).child(cell(label(a.last.clone(), Role::META, t.text3), 72.)))
                .child(at(666.).child(enabled_toggle(store, a, "table"))),
        );
    }
    c
}

/// COMPONENTS F "Template card" (310): 232 x 96 in three columns 11.5 apart; icon 16 at 16, 17;
/// title 14/500; description 12 text-3.
fn template_card(store: &Entity<Store>, i: usize, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let t = cx.theme().clone();
    let tpl = store.read(cx).templates[i].clone();
    let id = ElementId::Name(format!("auto-tpl-{i}").into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let s = store.clone();
    // BRAND 16 and 20: a grey card, corners 20, no line; hover deepens it to the selected grey.
    div()
        .id(id)
        .debug_selector(move || format!("auto-tpl-{i}"))
        .flex_1()
        .h(u(LIST_EMPTY_H))
        .relative()
        .rounded(u(nova_kit::units::radius::CARD))
        .bg(mix(t.fill, t.selected, h))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, window, cx| {
            let kind = s.update(cx, |s, cx| s.use_template(i, cx));
            go(&format!("new/{}", kind.slug()), window, cx);
        })
        .child(div().absolute().left(u(16.)).top(u(17.)).child(ic(tpl.icon, 16., t.text1)))
        .child(div().absolute().left(u(16.)).top(u(45.)).child(card::title_detail(label(tpl.title, Role::NAME, t.text1), Some(label(tpl.blurb, Role::META, t.text3)))))
}

/// T33: New automation opens the describe box first; the template gallery is one link under it.
pub fn describe(store: &Entity<Store>, _window: &mut Window, cx: &mut App) -> Page {
    let t = cx.theme().clone();
    let field = store.read(cx).describe.clone();
    let children = vec![
        label("Describe the routine", Role::PAGE_HEAD, t.text1).into_any_element(),
        div().mt(u(16.)).child(describe_pill(&field, send_describe(store), cx)).into_any_element(),
        div()
            .mt(u(14.))
            .child(div().debug_selector(|| "auto-from-template".into()).child(Button::new("auto-from-template", nova_kit::controls::ButtonKind::Text).label("Start from a template").on_click(|_, w, cx| go("templates", w, cx))))
            .into_any_element(),
    ];
    let (title, right) = header();
    Page { title, right, body: column("auto-describe-page", 720., 40., children).into_any_element() }
}

/// 310: the describe pill, the category chips and the 3 x 3 template cards.
pub fn templates(store: &Entity<Store>, window: &mut Window, cx: &mut App) -> Page {
    let describe = store.read(cx).describe.clone();
    let filter = store.read(cx).template_filter;
    let mut chips = div().mt(u(16.)).flex().flex_wrap().items_center().gap(u(sp_5));
    for (i, name) in TEMPLATE_FILTERS.iter().enumerate() {
        let s = store.clone();
        chips = chips.child(div().debug_selector(move || format!("auto-tf-{i}")).child(
            chip(ElementId::Name(format!("auto-tf-{i}").into()), *name).selected(i == filter).on_click(move |_, _, cx| {
                s.update(cx, |s, cx| {
                    s.template_filter = i;
                    cx.notify();
                })
            }),
        ));
    }
    let shown: Vec<usize> = {
        let s = store.read(cx);
        (0..s.templates.len()).filter(|&i| filter == 0 || s.templates[i].category == TEMPLATE_FILTERS[filter]).collect()
    };
    // Three across at the reference 720, two when the column is narrower.
    let across = if super::widgets::narrow(720., window) { 2 } else { 3 };
    let mut grid = div().mt(u(sp_7)).flex().flex_col().gap(u(sp_6));
    for chunk in shown.chunks(across) {
        let mut r = div().flex().gap(u(sp_6));
        for &i in chunk {
            r = r.child(template_card(store, i, window, cx));
        }
        for _ in chunk.len()..across {
            r = r.child(div().flex_1());
        }
        grid = grid.child(r);
    }
    let children = vec![describe_pill(&describe, send_describe(store), cx).into_any_element(), chips.into_any_element(), grid.into_any_element()];
    let (title, right) = header();
    Page { title, right, body: column("auto-templates", 720., 19.5, children).into_any_element() }
}
