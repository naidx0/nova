//! The list, detail and add pattern every set-up page shares (T3 Code's organization for Providers, made
//! universal; Add MCP server takes the same dialog). The structure follows T3 Code's settings (MIT, Copyright
//! (c) 2026 T3 Tools Inc.: `ProviderSettingsPanel`, `ProviderInstanceCard`, `AddProviderInstanceDialog`); the look is
//! ours (tokens, type, Hugeicons, BRAND.md).
//!
//! A page draws [`split`]: a list of [`item`]s with [`add_item`] at its foot, beside the selected item's detail
//! ([`detail_head`], [`heading`], [`field_row`]). Expand-in-place is out: a row selects, the detail answers. Adding is a
//! dialog ([`dialog`]) with a [`stepper`] over its steps (choose, identity, config), [`tile`]s for the choice and
//! [`field_row`]s for the rest, then [`dialog_foot`].

use gpui::{div, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{card, fade_listener, hover_mix, hover_state, mix, row_fade_listener, Button, ButtonKind};
use nova_kit::motion::{ease, Transition};
use nova_kit::icons::icon;
use nova_kit::typeface::{clip_line, label, Role};
use nova_kit::units::{hair, sp_12, sp_16, sp_2, sp_3, sp_4, sp_5, sp_6, sp_8};
use nova_kit::{u, ActiveTheme};

/// The list's width: a logo, a name with its version, a two-line status and the switch (T3 gives it about a third).
pub const LIST_W: f32 = 272.0;
/// A list item's side inset: the kit's list row's.
const ITEM_PAD_X: f32 = nova_kit::controls::item::ITEM_PAD;
/// The logo's box in the detail's head and the add dialog's tiles.
const LOGO: f32 = 20.0;
/// A list item's lead column: the kit's list row's, so a provider's name starts where every list row's title does.
const LEAD: f32 = nova_kit::controls::LEAD;
/// The detail's inset from the divider and the card's edge.
pub const DETAIL_PAD: f32 = sp_12;
/// A field row's inset top and bottom: two lines of words and a 32 control breathe.
const FIELD_PAD_Y: f32 = sp_8;
/// A field row's control column.
pub const CONTROL_W: f32 = 240.0;
/// The least a field row's words take before its control wraps under them.
const WORDS_MIN: f32 = 180.0;
/// The gap between a field row's words and its control.
const FIELD_GAP: f32 = sp_12;
/// A heading's room above it (a new section) and under it.
const HEADING_TOP: f32 = 28.0;
const HEADING_BOTTOM: f32 = sp_2;
/// The add item's height: one line of words.
const ADD_H: f32 = 52.0;
/// A group name's row inside the list column ("Available to add").
const SUBHEAD_H: f32 = 36.0;
/// The detail head's height.
const HEAD_H: f32 = 64.0;
/// A provider tile in the add dialog's grid.
pub const TILE_H: f32 = 48.0;
/// The add dialog's width: two tile columns with room around them.
pub const DIALOG_W: f32 = 640.0;

/// The narrowest column the list and the detail share side by side: the list, and a detail whose field rows keep
/// their words beside a control. Under it the list stacks over the detail ([`split`]'s `stacked`).
pub const SPLIT_MIN: f32 = LIST_W + 360.0;

/// How far a step dialog's body rises into place when its step changes (it fades in over the same [`ease::STEP`]).
const STEP_RISE: f32 = 8.0;
/// How far a detail pane rises into place when another item is opened (it fades in over [`ease::PAGE`]).
const DETAIL_RISE: f32 = 6.0;

thread_local! {
    /// Each step dialog's step as last drawn and the change that moved it there, by stepper id.
    static STEPPED: std::cell::RefCell<std::collections::HashMap<String, (usize, Transition)>> = Default::default();
    /// Each master-detail's open item as last drawn and the change that moved it there, by split id.
    static PICKED: std::cell::RefCell<std::collections::HashMap<String, (String, Transition)>> = Default::default();
    /// How far along the body's step change is (1: at rest), set by the stepper and read by the [`dialog`] drawn next.
    static BODY_IN: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
    /// Each split's width as last laid out, by id: what decides side by side or stacked on the next frame.
    static WIDTHS: std::cell::RefCell<std::collections::HashMap<&'static str, f32>> = Default::default();
}

/// Whether split `id` stacks: its own last width under [`SPLIT_MIN`]; before its first layout, `fallback` (the
/// page column's width as Settings computes it).
pub fn stacks(id: &'static str, fallback: f32) -> bool {
    WIDTHS.with(|w| w.borrow().get(id).copied()).unwrap_or(fallback) < SPLIT_MIN
}

/// [`split`], measuring itself: a frame whose width crosses [`SPLIT_MIN`] asks for one more, laid out the other way.
pub fn measured_split(id: &'static str, fallback: f32, list: impl IntoElement, detail: impl IntoElement, cx: &App) -> Div {
    let stacked = stacks(id, fallback);
    let probe = gpui::canvas(
        move |b, window, _| {
            let w = f32::from(b.size.width);
            WIDTHS.with(|m| m.borrow_mut().insert(id, w));
            if (w < SPLIT_MIN) != stacked {
                window.on_next_frame(|window, _| window.refresh());
            }
        },
        |_, _, _, _| (),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    div().relative().w_full().child(split(id, stacked, list, detail, cx)).child(probe)
}

/// A detail pane's content while item `key` of split `id` is open: when `key` changes it rises and fades in over
/// [`ease::PAGE`]; the first draw is at rest, and reduced motion lands at once. Selector `<id>-detail-body`.
pub fn detail_in(id: &'static str, key: &str, detail: impl IntoElement, window: &mut Window, cx: &App) -> Div {
    let p = PICKED.with(|m| {
        let mut m = m.borrow_mut();
        let e = m.entry(id.to_string()).or_insert_with(|| (key.to_string(), Transition::done(ease::PAGE)));
        if e.0 != key {
            *e = (key.to_string(), Transition::start(ease::PAGE));
        }
        e.1.tick(window, cx)
    });
    div().w_full().relative().top(u((1.0 - p) * DETAIL_RISE)).opacity(p).debug_selector(move || format!("{id}-detail-body")).child(detail)
}

/// The card: the list on the left, a hairline, the detail on the right; `stacked` (a column under [`SPLIT_MIN`]) puts
/// the list over the detail instead, never squeezing the detail. `id` names it (`<id>`, `<id>-list`, `<id>-detail`).
pub fn split(id: &'static str, stacked: bool, list: impl IntoElement, detail: impl IntoElement, cx: &App) -> Div {
    let t = cx.theme();
    let list = div().debug_selector(move || format!("{id}-list")).flex_none().flex().flex_col().border_color(t.hairline).child(list);
    let list = if stacked { list.w_full().border_b(hair(1.)) } else { list.w(u(LIST_W)).border_r(hair(1.)) };
    let card = card(cx).debug_selector(move || id.into()).w_full().flex();
    let card = if stacked { card.flex_col() } else { card };
    card.child(list).child(div().debug_selector(move || format!("{id}-detail")).flex_1().min_w_0().flex().flex_col().child(detail))
}

/// A line's type rank: its role and its ink (never one grey at one size).
pub struct Rank(pub Role, pub fn(&nova_kit::Theme) -> gpui::Hsla);

/// The list's five ranks, each distinct in size, weight or ink: a provider's name, its state, its version, a section's
/// name ("Available to add") and a row action ("Add provider").
pub const NAME_RANK: Rank = Rank(Role::ITEM_NAME, |t| t.text1);
pub const STATE_RANK: Rank = Rank(Role::CAPTION, |t| t.text2);
pub const VERSION_RANK: Rank = Rank(Role::MONO_META, |t| t.text3);
pub const SECTION_RANK: Rank = Rank(Role::BADGE, |t| t.text3);
pub const ACTION_RANK: Rank = Rank(Role::NAME, |t| t.text1);

/// One list item: what it is, how it stands, and its switch.
pub struct Item {
    pub id: String,
    pub lead: AnyElement,
    pub name: SharedString,
    /// A small mono line beside the name (a version).
    pub version: Option<SharedString>,
    /// The status under the name; `warn` draws it in the warning ink (T3's "Unavailable"), never a dot.
    pub status: Option<SharedString>,
    pub warn: bool,
    /// The control at the right (the item's on/off switch).
    pub right: Option<AnyElement>,
    pub selected: bool,
}

/// An item in the list: selected, it takes the selected fill; otherwise the hover fill fades in under the pointer. A
/// click selects it (`on_select`). Selectors: `<id>`, `<id>:selected`, `<id>-status:<words>`, `<id>-version:<v>`.
pub fn item(it: Item, on_select: impl Fn(&mut Window, &mut App) + 'static, last: bool, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let t = cx.theme().clone();
    let eid = ElementId::Name(it.id.clone().into());
    let hs = hover_state(eid.clone(), window, cx);
    // The selected fill fades in and out with the pick instead of snapping (BRAND 19); the first draw is at rest.
    let want = if it.selected { 1.0 } else { 0.0 };
    let picked = window.use_keyed_state(ElementId::Name(format!("{}-picked", it.id).into()), cx, move |_, _| nova_kit::motion::Tween::new(want));
    if picked.read(cx).target() != want {
        let d = nova_kit::motion::fade(ease::HIGHLIGHT.dur, cx.reduce_motion());
        picked.update(cx, |tw, _| tw.to(want, d, ease::HIGHLIGHT.curve));
    }
    if picked.read(cx).active() {
        window.request_animation_frame();
    }
    let sel_k = picked.read(cx).value();
    // The row being picked takes no hover fill (the pointer is on it by definition); the one left keeps its fading out.
    let k = if it.selected { 0. } else { hover_mix(&hs, window, cx) * (1.0 - sel_k) };
    let fill = mix(mix(gpui::transparent_black(), t.hover, k), t.selected, sel_k);
    // The name never cuts (Cursor read "..." beside its long build string): it is line one alone. Line two is
    // the state, then 8, then the version, which gives way first (audit r1 607: it sat on the name line).
    let nsel = format!("{}-name", it.id);
    let name = div().min_w_0().flex().child(div().flex_none().debug_selector(move || nsel).child(label(it.name, NAME_RANK.0, (NAME_RANK.1)(&t)).whitespace_nowrap()));
    let mut words = div().flex_1().min_w_0().flex().flex_col().gap(u(sp_2)).child(name);
    let mut line = div().min_w_0().flex().items_baseline().gap(u(sp_4));
    if let Some(s) = it.status {
        let ssel = format!("{}-status:{s}", it.id);
        // BRAND 2: no status dot; a state that needs the person reads in the warning ink instead (audit r1 607).
        let ink = if it.warn { t.bad_text } else { (STATE_RANK.1)(&t) };
        // A state that needs the person is a glyph and its words, as every list row's state is; never a bare word.
        let glyph = it.warn.then(|| {
            let gsel = format!("{}-status-glyph", it.id);
            div().debug_selector(move || gsel).flex_none().child(icon("alert-circle", nova_kit::controls::STATUS_GLYPH, ink))
        });
        line = line.child(div().debug_selector(move || ssel).flex_none().max_w_full().overflow_hidden().flex().items_center().gap(u(sp_2)).children(glyph).child(clip_line(nova_kit::typeface::parted(s, STATE_RANK.0, ink), 0.).w_auto()));
    }
    if let Some(v) = it.version {
        let vsel = format!("{}-version:{v}", it.id);
        line = line.child(clip_line(version(v, cx), 0.).w_auto().min_w_0().flex_shrink(1.).debug_selector(move || vsel));
    }
    words = words.child(line);
    let (sel, state, lead_sel) = (it.id.clone(), format!("{}:{}", it.id, if it.selected { "selected" } else { "rest" }), format!("{}-lead", it.id));
    // The fill follows the card's rounded corners where the row meets them (it was square).
    let wash = nova_kit::controls::edge_wash(format!("{}-wash", it.id), fill);
    div()
        .id(eid)
        .debug_selector(move || sel)
        .relative()
        .h(u(nova_kit::controls::ITEM_H))
        .px(u(ITEM_PAD_X))
        .flex()
        .items_center()
        .gap(u(nova_kit::controls::item::ITEM_GAP))
        .when_border(!last, &t)
        .cursor_pointer()
        .on_hover(row_fade_listener(hs))
        .on_click(move |_, w, cx| on_select(w, cx))
        .child(wash)
        .child(div().debug_selector(move || state).absolute().top_0().left_0().size(u(1.)))
        .child(div().debug_selector(move || lead_sel).flex_none().w(u(LEAD)).flex().items_center().justify_center().child(it.lead))
        .child(words)
        .children(it.right.map(|r| div().flex_none().child(r)))
}

trait Rule {
    fn when_border(self, on: bool, t: &nova_kit::Theme) -> Self;
}
impl Rule for Stateful<Div> {
    fn when_border(self, on: bool, t: &nova_kit::Theme) -> Self {
        if on {
            self.border_b(hair(1.)).border_color(t.hairline)
        } else {
            self
        }
    }
}

/// The list's foot: a plus and its words, the second ink lifting to the first under the pointer (`<id>`).
pub fn add_item(id: &'static str, text: &'static str, on_click: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let t = cx.theme().clone();
    let eid: ElementId = id.into();
    let hs = hover_state(eid.clone(), window, cx);
    let ink = mix((ACTION_RANK.1)(&t), t.primary, hover_mix(&hs, window, cx));
    div()
        .id(eid)
        .debug_selector(move || id.into())
        .h(u(ADD_H))
        .px(u(ITEM_PAD_X))
        .flex()
        .items_center()
        .gap(u(nova_kit::controls::item::ITEM_GAP))
        .border_t(hair(1.))
        .border_color(t.hairline)
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, w, cx| on_click(w, cx))
        .child(div().flex_none().w(u(LEAD)).flex().items_center().justify_center().child(icon("plus", 14., ink)))
        .child(label(text, ACTION_RANK.0, ink))
}

/// A quiet group name inside the list column ("Available to add"), on a hairline, in line with the items.
pub fn subhead(id: &str, text: &'static str, cx: &App) -> Div {
    let t = cx.theme();
    let sel = format!("{id}-subhead:{text}");
    div()
        .debug_selector(move || sel)
        .h(u(SUBHEAD_H))
        .px(u(ITEM_PAD_X))
        .flex()
        .items_end()
        .pb(u(sp_6))
        .border_t(hair(1.))
        .border_color(t.hairline)
        .child(label(text, SECTION_RANK.0, (SECTION_RANK.1)(t)))
}

/// The detail's head: the logo, the name, and on the right a small mono version and whatever goes with it.
pub fn detail_head(id: &str, lead: AnyElement, name: impl Into<SharedString>, right: Option<AnyElement>, cx: &App) -> Div {
    let t = cx.theme();
    let name: SharedString = name.into();
    let sel = format!("{id}-head:{name}");
    div()
        .debug_selector(move || sel)
        .h(u(HEAD_H))
        .px(u(DETAIL_PAD))
        .flex()
        .items_center()
        .gap(u(sp_5))
        .child(div().flex_none().size(u(LOGO)).flex().items_center().justify_center().child(lead))
        .child(div().flex_1().min_w_0().child(clip_line(label(name, Role::SECTION_HEAD, t.text1), 0.).w_auto()))
        .children(right)
}

/// A small mono version, as the list and the head show it.
pub fn version(v: impl Into<SharedString>, cx: &App) -> Div {
    div().flex_none().child(label(v, VERSION_RANK.0, (VERSION_RANK.1)(cx.theme())))
}

/// A section's plain heading inside the detail (Runtime, Environment, Models): no rule above, room before it.
pub fn heading(id: &str, text: impl Into<SharedString>, right: Option<AnyElement>, cx: &App) -> Div {
    let t = cx.theme();
    let text: SharedString = text.into();
    let sel = format!("{id}-heading:{text}");
    div()
        .debug_selector(move || sel)
        .px(u(DETAIL_PAD))
        .pt(u(HEADING_TOP))
        .pb(u(HEADING_BOTTOM))
        .flex()
        .items_center()
        .justify_between()
        .child(label(text, Role::SECTION_HEAD, t.text1))
        .children(right)
}

/// One setting: its label with a one-line description under it on the left, its control on the right, a hairline
/// under it unless `last` (T3's rows). `id` names it (`<id>`, `<id>-title:<words>`).
pub fn field_row(id: impl Into<SharedString>, title: impl Into<SharedString>, desc: Option<SharedString>, control: Option<AnyElement>, last: bool, cx: &App) -> Div {
    let t = cx.theme();
    let (id, title): (SharedString, SharedString) = (id.into(), title.into());
    let (sel, tsel, dsel) = (id.to_string(), format!("{id}-title:{title}"), format!("{id}-desc"));
    let mut words = div().flex_1().min_w(u(WORDS_MIN)).flex().flex_col().gap(u(sp_2)).child(label(title, Role::NAME, t.text1).debug_selector(move || tsel));
    if let Some(d) = desc {
        // A path has no spaces to wrap at: the line ends in an ellipsis inside its column, never under the control.
        words = words.child(div().debug_selector(move || dsel).w_full().min_w_0().overflow_hidden().child(nova_kit::typeface::parted(d, Role::SECONDARY, t.text3).truncate()));
    }
    // A narrow detail wraps the control under its words instead of squeezing them (spread out, never condense).
    let row = div().debug_selector(move || sel).mx(u(DETAIL_PAD)).py(u(FIELD_PAD_Y)).flex().flex_wrap().items_center().gap(u(FIELD_GAP)).child(words).children(control.map(|c| div().flex_none().flex().justify_end().child(c)));
    if last {
        row
    } else {
        row.border_b(hair(1.)).border_color(t.hairline)
    }
}

/// The control column's box for a text field: an input surface `CONTROL_W` wide.
pub fn field_box(field: impl IntoElement, cx: &App) -> Div {
    let t = cx.theme();
    div().w(u(CONTROL_W)).h(u(sp_16)).px(u(sp_5)).flex().items_center().rounded(u(sp_4)).bg(t.input_bg).border(hair(0.5)).border_color(t.border_input).child(field)
}

/// The add dialog's 1-2-3 cadence, the Pilots flow's own (`steps.rs`): a bar per step, inked up to the current one,
/// each over its number and name. Selectors: `<id>-stepper:<at+1>of<n>`, `<id>-step-<i>:<done|current|todo>`.
pub fn stepper(id: &str, steps: &[&str], at: usize, window: &mut Window, cx: &App) -> Div {
    let t = cx.theme();
    // A step change starts the body's rise and fade (ease::STEP); the first draw of a dialog is at rest, and reduced
    // motion lands at once (`Transition::tick`).
    let p = STEPPED.with(|m| {
        let mut m = m.borrow_mut();
        let e = m.entry(id.to_string()).or_insert((at, Transition::done(ease::STEP)));
        if e.0 != at {
            *e = (at, Transition::start(ease::STEP));
        }
        e.1.tick(window, cx)
    });
    BODY_IN.with(|b| b.set(p));
    let sel = format!("{id}-stepper:{}of{}", at + 1, steps.len());
    let mut bar = div().debug_selector(move || sel).mx(u(DETAIL_PAD)).flex().gap(u(sp_4));
    for (i, s) in steps.iter().enumerate() {
        let state = if i < at { "done" } else if i == at { "current" } else { "todo" };
        let ssel = format!("{id}-step-{i}:{state}");
        let ink = if i == at { t.text1 } else if i < at { t.text2 } else { t.text3 };
        let mark = div().h(u(super::steps::MARK_H)).rounded(u(super::steps::MARK_H)).bg(if i <= at { t.text1 } else { t.hairline });
        let words = div().flex().items_center().gap(u(sp_3)).min_w_0().child(label(format!("{}", i + 1), Role::MONO_META, t.text3)).child(clip_line(label(s.to_string(), Role::CONTROL, ink), 0.).w_auto());
        bar = bar.child(div().debug_selector(move || ssel).flex_1().min_w_0().flex().flex_col().gap(u(sp_4)).child(mark).child(words));
    }
    bar
}

/// A choice tile in the add dialog's grid: logo and name. A picked tile says so the way a choice pill does
/// (DECISIONS): the ink hairline and the selected fill, never a ring or tick, never a change of size. Selectors:
/// `<id>`, `<id>:<on|off>`.
pub fn tile(id: impl Into<SharedString>, lead: AnyElement, name: impl Into<SharedString>, on: bool, on_click: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let t = cx.theme().clone();
    let id: SharedString = id.into();
    let eid = ElementId::Name(id.clone());
    let hs = hover_state(eid.clone(), window, cx);
    let k = hover_mix(&hs, window, cx);
    let (sel, state, nsel) = (id.to_string(), format!("{id}:{}", if on { "on" } else { "off" }), format!("{id}-name"));
    let ring = if on { t.text1 } else { mix(t.border_card, t.border_strong, k) };
    div()
        .id(eid)
        .debug_selector(move || sel)
        .h(u(TILE_H))
        .px(u(sp_8))
        .flex()
        .items_center()
        .gap(u(sp_6))
        .rounded(u(sp_6))
        .border(hair(1.))
        .border_color(ring)
        .bg(if on { t.selected } else { mix(gpui::transparent_black(), t.hover, k) })
        .cursor_pointer()
        .on_hover(row_fade_listener(hs))
        .on_click(move |_, w, cx| on_click(w, cx))
        .child(div().debug_selector(move || state).flex_none().size(u(LOGO)).flex().items_center().justify_center().child(lead))
        .child(div().flex_1().min_w_0().child(clip_line(label(name.into(), Role::NAME, t.text1).debug_selector(move || nsel), 0.).w_auto()))
}

/// Tiles two to a row.
pub fn grid(tiles: Vec<Stateful<Div>>) -> Div {
    let mut g = div().px(u(DETAIL_PAD)).flex().flex_col().gap(u(sp_4));
    let mut it = tiles.into_iter();
    while let Some(a) = it.next() {
        let b = it.next();
        g = g.child(div().flex().gap(u(sp_4)).child(a.flex_1().min_w_0()).child(match b {
            Some(b) => b.flex_1().min_w_0().into_any_element(),
            None => div().flex_1().into_any_element(),
        }));
    }
    g
}

/// The add dialog: the kit's one pop-up shell (`controls::dialog`: surface, head with its line and x) round the
/// stepper, the step's body, then the foot. `id` names it; `close` names its x.
#[allow(clippy::too_many_arguments)]
pub fn dialog(id: &'static str, title: impl Into<SharedString>, sub: Option<SharedString>, close: &'static str, stepper: Div, body: impl IntoElement, foot: Div, cx: &App) -> Div {
    let t = cx.theme();
    let body_in = BODY_IN.with(|b| b.replace(1.0));
    nova_kit::controls::dialog::surface(cx)
        .debug_selector(move || id.into())
        .child(nova_kit::controls::dialog::head(id, title, sub, cx))
        .child(div().pt(u(nova_kit::controls::dialog::GAP)).child(stepper))
        // On a window too short for the dialog (its caller caps the height) only the body gives way and scrolls.
        // Named with an end mark (as `sidebar-scroll`), so a measure cuts what scrolls under the foot to what shows.
        .child(
            div()
                .id(SharedString::from(format!("{id}-body")))
                .debug_selector(|| "dialog-scroll".into())
                .min_h_0()
                .overflow_y_scroll()
                .mt(u(sp_8))
                .pt(u(sp_8))
                .border_t(hair(1.))
                .border_color(t.hairline)
                .child(div().relative().top(u((1.0 - body_in) * STEP_RISE)).opacity(body_in).debug_selector(|| "step-body".into()).child(body))
                .child(div().absolute().debug_selector(|| "dialog-scroll-end".into())),
        )
        .child(foot)
        .child(nova_kit::controls::dialog::close(close))
}

/// A quiet or secondary foot action (`<id>`, `<id>:<words>`): Cancel, Back, Configure manually.
pub fn foot_button(id: &'static str, text: impl Into<SharedString>, kind: ButtonKind, f: impl Fn(&mut Window, &mut App) + 'static) -> FootAct {
    let text: SharedString = text.into();
    let sel = format!("{id}:{text}");
    let b = Button::setting(id, text, kind).large().on_click(move |_, w, cx| f(w, cx));
    FootAct { el: stretched(sel, id, b, card::DECISION_QUIET_WEIGHT), primary: false }
}

/// One action of the foot, and whether it is the foot's primary.
pub struct FootAct {
    el: AnyElement,
    primary: bool,
}

/// A sheet foot's buttons stretch to fill the foot, 8 apart, at the
/// button's one height (32), in the decision row's weights (60 for the primary, 40 for each quiet one).
/// A cell never shrinks under its own label, so "Continue with Antigravity" is not clipped beside "Cancel".
fn stretched(sel: String, id: &'static str, b: Button, weight: f32) -> AnyElement {
    let cell = |d: Div| d.flex_basis(gpui::px(0.)).flex_grow(weight).flex_shrink_0().flex();
    cell(div()).debug_selector(move || sel).child(cell(div()).debug_selector(move || id.into()).child(b.fill())).into_any_element()
}

/// The foot's one primary (`<id>`, `<id>:<words>`); dimmed and inert until `enabled`.
pub fn foot_primary(id: &'static str, text: impl Into<SharedString>, enabled: bool, f: impl Fn(&mut Window, &mut App) + 'static) -> FootAct {
    let text: SharedString = text.into();
    let sel = format!("{id}:{text}");
    let b = card::primary(id, text);
    let b = if enabled { b.on_click(move |_, w, cx| f(w, cx)) } else { b.disabled() };
    FootAct { el: stretched(sel, id, b, card::DECISION_PRIMARY_WEIGHT), primary: true }
}

/// The dialog's foot under a hairline, in the one pop-up order (`controls::dialog::foot`): the primary first, then
/// the quiet actions in the order given (Continue, Cancel, More options; Next, Back; Add, Back).
pub fn dialog_foot(actions: Vec<FootAct>, cx: &App) -> Div {
    let t = cx.theme();
    let (mut first, rest): (Vec<FootAct>, Vec<FootAct>) = actions.into_iter().partition(|a| a.primary);
    first.extend(rest);
    div().mt(u(sp_8)).p(u(nova_kit::controls::dialog::PAD)).border_t(hair(1.)).border_color(t.hairline).flex().items_center().gap(u(nova_kit::controls::card::PILL_GAP)).children(first.into_iter().map(|a| a.el))
}

#[cfg(test)]
mod tests {
    use gpui::{div, px, Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext, Window};

    struct LongPath;

    impl Render for LongPath {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let path = "C:\\Users\\someone\\AppData\\Roaming\\npm\\node_modules\\codex\\bin\\codex.cmd (found automatically)";
            let change = div().debug_selector(|| "probe-change".into()).w(px(72.)).h(px(28.));
            div().w(px(440.)).child(super::field_row("probe-program", "Program path", Some(path.into()), Some(change.into_any_element()), true, cx))
        }
    }

    /// A program path has no spaces to
    /// wrap at, so it ran under Change. A field's description ends before its control, cut with an ellipsis.
    #[gpui::test]
    fn a_long_description_ends_before_its_control(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| LongPath);
        cx.run_until_parked();
        let desc = cx.debug_bounds("probe-program-desc").expect("the description draws");
        let change = cx.debug_bounds("probe-change").expect("the control draws");
        let row = cx.debug_bounds("probe-program").unwrap();
        assert!(desc.right() <= change.left(), "the path {desc:?} runs under Change {change:?}");
        assert!(change.right() <= row.right() + px(0.5), "Change stays in the row");
        // Wrapped, Change would start a line of its own at the words' left, under them.
        assert!(change.left() > desc.left() && change.top() < desc.bottom(), "Change stays beside the words, not wrapped under them: {desc:?} {change:?} {row:?}");
    }
}
