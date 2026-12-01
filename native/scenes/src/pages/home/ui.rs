//! Building blocks the Home and Factory pages share: the centred content column, card rows, status
//! icons (COMPONENTS F "Check row"), the model and pilot glyphs, the select with its menu, and
//! navigation from a page to another route.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, Div, ElementId, Hsla, InteractiveElement, IntoElement,
    ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{avatar, card, hover_mix, hover_state, mix, row_fade_listener, select};
use nova_kit::overlays;
use nova_kit::icons::{icon, mark, path, Mark};
use nova_kit::marks::MarkSpec;
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme, Theme};
use nova_shell::Route;

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const ROW_BORDER_H: f32 = 1.0;
const HOME_ROW_H: f32 = 46.;
const HOME_ROW_PAD_X: f32 = 14.;

/// Home's spacing scale (owner, Nov 6: "very fine squares ... a lot more spacing"): a card's side padding, the gap between
/// cards, and the gap between a row's parts.
/// 24, BRAND 6's step between groups (spacing pass, Nov 23: it was 20, off the scale).
pub const PAD: f32 = 24.0;
pub const CARD_GAP: f32 = 16.0;
/// The page margin either side of the column: every Home tab (Overview, Waiting, Control, Docs, Usage) shares it.
pub const PAGE_SIDE: f32 = 24.0;
// The home page's bottom pad under the last card.
pub const PAGE_BOTTOM: f32 = 40.0;
/// The fixed icon column of every Home list row (a model logo, a Pilot mark or initials, a device glyph), centred in it.
/// Walk 23:21: a Pilot's face is the sidebar's list face here too ("same size in every list that shows a Pilot").
pub const ICON_COL: f32 = nova_kit::icons::LIST_FACE;
/// Where a row's text starts, in every row of every Home card: after the icon column and a 10 px gap.
pub const TEXT_X: f32 = PAD + ICON_COL + 10.0;
/// The icon slot of a card head, so its title sits at [`TEXT_X`] too.
pub const HEAD_SLOT: f32 = ICON_COL + 10.0;
/// The one icon a Home card head wears (BRAND 14): the needs-you glyph, on Needs you, as the approval card's.
pub const NEEDS_GLYPH: &str = crate::chat::items::APPROVAL_GLYPH;

/// A Home card: the kit's card (radius, card fill, 0.5 px hairline in the card border, no shadow).
pub fn home_card(cx: &App) -> Div {
    card(cx)
}

/// A Home card head: the kit's head at Home's padding, named `home-head-{title}` so a section can be found drawn.
pub fn home_head(title: impl Into<SharedString>, glyph: Option<&'static str>, right: Option<AnyElement>, cx: &App) -> Div {
    let title: SharedString = title.into();
    let sel = format!("home-head-{title}");
    nova_kit::controls::card_header_at(title, glyph, right, Role::NAME, PAD, HEAD_SLOT, cx).debug_selector(move || sel)
}

/// A row's lead in the fixed icon column at [`PAD`]: whatever its size, it is centred in 24 px.
pub fn lead(el: AnyElement) -> Div {
    at_x(PAD).child(div().flex_none().size(u(ICON_COL)).flex().items_center().justify_center().child(el))
}

/// Stat values (401 "3", "$9.40"; 402 "$184"): the stat role keeps 22/500 now that the page title is 17/525 (cap 16
/// on the PNGs).
pub const VALUE: Role = Role::STAT;
/// Row text in Home and Factory cards and tables: body (TOKENS 2 "13 vs 13.5" settled at 14 in #533).
pub const ROW: Role = Role::BODY;
/// Ticket card titles (501): the name role is already 14/500.
pub const CARD_TITLE: Role = Role::NAME;

/// `name` when the icon lane has drawn it, else `fallback` (TODO icon lane: eye, shield,
/// refresh-cw, circle, mac-mini, server, git-merge; brand logos come from their owners).
/// Metadata that carries meaning (a status, a model, a time, a count) on Home: text-2, one step up the grey scale
/// from text-3 (council Nov 6, colour 6.8: "light gray metadata, status labels and borders often lack visual
/// strength"). Text-3 stays for placeholders and column heads.
pub fn meta_ink(t: &Theme) -> Hsla {
    t.text2
}

pub fn glyph(name: &'static str, fallback: &'static str) -> &'static str {
    if path(name).is_some() {
        name
    } else {
        fallback
    }
}

/// A device or place glyph ("laptop", "mac-mini", "cloud", "phone", "windows"): polish-a's
/// `device-<name>` icon once it lands, else a stand-in. The one lookup for Home, Factory and
/// Settings.
pub fn device_glyph(kind: &str) -> &'static str {
    let (name, stand_in) = match kind {
        "mac-mini" | "server" => ("device-mac-mini", glyph("mac-mini", "monitor")),
        "cloud" => ("device-cloud", glyph("cloud", "layers")),
        "phone" => ("device-iphone", glyph("smartphone", "monitor")),
        "docker" => ("device-docker", "sandbox"),
        "windows" | "pc" => ("brand-windows", "monitor"),
        "apple" => ("brand-apple", "laptop"),
        _ => ("device-laptop", "laptop"),
    };
    if path(name).is_some() {
        name
    } else {
        stand_in
    }
}

/// Switches the window's root view to `route` (call from event handlers only).
pub fn go(route: Route, window: &mut Window, cx: &mut App) {
    if let Some(Some(nova)) = window.root::<crate::Nova>() {
        nova.update(cx, |v, cx| v.go_to(route, window, cx));
    }
}

/// The page body: a scroller with a `width` column centred in it, `top` below the header. In a
/// window narrower than the column it scrolls sideways rather than cutting the column off.
pub fn column(id: &'static str, width: f32, top: f32, children: Vec<AnyElement>) -> Stateful<Div> {
    div().id(id).size_full().overflow_scroll().child(
        div()
            .w_full()
            .min_w(u(width + 2. * PAGE_SIDE))
            .flex()
            .justify_center()
            .pt(u(top))
            .pb(u(PAGE_BOTTOM))
            .child(div().debug_selector(|| "home-page-column".into()).flex_none().w(u(width)).flex().flex_col().gap(u(CARD_GAP)).children(children)),
    )
}

/// A column `width` wide, or as wide as the page beside the sidebar when that is narrower, down to what the narrowest
/// window leaves (849: a Needs you row the page's scroller cuts off never settles its Allow). `width` until the root
/// has told the layer its size.
pub fn fit(width: f32) -> f32 {
    let beside = |w: f32| w - nova_kit::units::sidebar_w() - 1. - 2. * PAGE_SIDE;
    match nova_kit::overlays::root_size().0 {
        w if w > 0. => beside(w).clamp(beside(nova_kit::units::WINDOW_MIN_W), width),
        _ => width,
    }
}

/// A card row: `h` tall including its bottom hairline (the last row has none and is 1 shorter).
pub fn row(h: f32, last: bool, t: &Theme) -> Div {
    div()
        .relative()
        .w_full()
        .h(u(if last { h - ROW_BORDER_H } else { h }))
        .flex()
        .flex_none()
        .items_center()
        .when(!last, |d| d.border_b(u(1.)).border_color(t.hairline))
}

/// Something placed at `x` from a row's left edge, vertically centred in the row.
pub fn at_x(x: f32) -> Div {
    div().absolute().left(u(x)).top_0().h_full().flex().items_center()
}

/// Something centred on `cy` (a line of text or an icon), placed at `x` inside a relative box.
pub fn line(x: f32, cy: f32, h: f32) -> Div {
    div().absolute().left(u(x)).top(u(cy - h / 2.)).h(u(h)).flex().items_center()
}

/// A pasted body as one row title: its first line with words in it, markdown marks (headings, bullets, quotes,
/// emphasis, code ticks) taken off and runs of space folded, at most 160 characters. The whole text stays the row's
/// detail; a row never draws a second line over the next one.
pub fn one_line(text: &str) -> String {
    let first = text
        .lines()
        .map(|l| {
            let mut l = l.trim();
            loop {
                let before = l;
                l = l.trim_start_matches('#').trim_start_matches('>').trim_start();
                for bullet in ["- ", "* ", "+ "] {
                    l = l.strip_prefix(bullet).unwrap_or(l);
                }
                let digits = l.chars().take_while(|c| c.is_ascii_digit()).count();
                if digits > 0 && l[digits..].starts_with(". ") {
                    l = &l[digits + 2..];
                }
                if l == before {
                    break l;
                }
            }
        })
        .find(|l| l.chars().any(|c| c.is_alphanumeric()))
        .unwrap_or("");
    let plain: String = first.replace("**", "").replace('`', "");
    let folded = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    match folded.char_indices().nth(160) {
        Some((i, _)) => folded[..i].to_string(),
        None => folded,
    }
}

/// `text` (a `label`) in a `width` slot: it shrinks to the slot and ends in an ellipsis instead of running into the
/// next column. The kit's one-line clip, so descenders draw whole.
pub fn clipped(text: Div, width: f32) -> Div {
    nova_kit::typeface::clip_line(text, width)
}

/// Something right-aligned `inset` from a row's right edge, vertically centred.
pub fn at_right(inset: f32) -> Div {
    div().absolute().right(u(inset)).top_0().h_full().flex().items_center()
}

/// A clickable row: the hover wash is full the frame the pointer arrives and fades out over 150 ms.
pub fn hover_row(id: impl Into<ElementId>, h: f32, last: bool, pinned: bool, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let id = id.into();
    let t = cx.theme().clone();
    let hs = hover_state(id.clone(), window, cx);
    let k = if pinned { 1.0 } else { hover_mix(&hs, window, cx) };
    // The wash rounds the corners the row shares with its card (Max's walk, 01.png: square fills in rounded cards).
    let wash = nova_kit::controls::edge_wash(format!("{id}-wash"), mix(gpui::transparent_black(), t.hover, k));
    row(h, last, &t).child(wash).id(id).cursor_pointer().on_hover(row_fade_listener(hs))
}

/// The running spinner arc, one turn a second (the kit's: it redraws only while on screen). Holds
/// one angle under reduced motion and in shots.
pub fn spinner(size: f32, color: Hsla, window: &mut Window, cx: &App) -> AnyElement {
    nova_kit::controls::spinner(size, color, window, cx)
}

/// A check's state as the Done when, Run and board rows draw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Passed,
    Running,
    Waiting,
    Failed,
}

/// A failed check at rest: a ring in the failed colour (the X is what a hover reveals beside the row).
pub fn failed_ring(size: f32, t: &Theme) -> AnyElement {
    let d = (size - 2.).max(8.);
    div().size(u(d)).rounded_full().border(u(1.5)).border_color(nova_kit::icons::tick_colour(false, t)).into_any_element()
}

/// COMPONENTS F "Check row" status icon in a `size` box: ok check, spinner, empty circle, red x. Only the icon carries colour.
pub fn status_icon(s: Tick, size: f32, window: &mut Window, cx: &App) -> AnyElement {
    let t = cx.theme();
    let boxed = |e: AnyElement| div().flex_none().size(u(size)).flex().items_center().justify_center().child(e).into_any_element();
    match s {
        Tick::Passed => boxed(nova_kit::icons::tick(true, size, t).into_any_element()),
        // A failed check rests as a calm ring in the failed colour; its X shows only on hover (owner, 19:57Z).
        Tick::Failed => boxed(failed_ring(size, t)),
        Tick::Running => {
            let c = t.text3;
            boxed(spinner(size, c, window, cx))
        }
        Tick::Waiting => {
            let d = (size - 2.).max(8.);
            boxed(div().size(u(d)).rounded_full().border(u(1.)).border_color(t.text3.opacity(0.7)).into_any_element())
        }
    }
}

/// The provider mark in front of a model name (COMPONENTS C "Model picker button"): the kit
/// catalog's one treatment, so pickers, cards and rows draw the same mark.
pub fn model_glyph(model: &str, size: f32, t: &Theme) -> AnyElement {
    // A name the catalog does not list ("claude-opus-5-5", "gpt-6-luna") still draws its provider's logo (B4).
    let mark = match crate::pages::factory::data::provider_of(model) {
        Some(p) => Some(nova_kit::catalog::provider_icon(p, size, t)),
        None => nova_kit::catalog::model_mark(model, size, t),
    };
    div().flex_none().size(u(size)).flex().items_center().justify_center().children(mark).into_any_element()
}

/// One of the person's own pilots: its store id, name and look.
#[derive(Clone, Debug, PartialEq)]
pub struct Mate {
    pub id: SharedString,
    pub name: SharedString,
    pub spec: MarkSpec,
}

/// Who did something: a pilot (mark) or a person (initials avatar).
#[derive(Clone, Debug, PartialEq)]
pub enum Who {
    Pilot(Mark),
    Mate(Mate),
    Person { initials: SharedString, name: SharedString, fill: u32 },
    /// An agent or model that wrote it ("Composer 2").
    Agent(SharedString),
}

impl Who {
    /// The signed-in person (the OS account's name and initials).
    pub fn me() -> Who {
        let (name, initials) = super::platform::me();
        Who::Person { initials, name, fill: crate::people::fill(crate::people::ME) }
    }
    pub fn name(&self) -> SharedString {
        match self {
            Who::Pilot(m) => m.name().into(),
            Who::Mate(Mate { name, .. }) | Who::Person { name, .. } | Who::Agent(name) => name.clone(),
        }
    }
    /// Where a click on it goes: the pilot's direct messages (sample pilots by name, the person's by id).
    pub fn dm(&self) -> Option<Route> {
        match self {
            Who::Pilot(m) => Some(Route::Dm(m.name().into())),
            Who::Mate(m) => Some(Route::Dm(m.id.clone())),
            _ => None,
        }
    }
    /// Mark or avatar in a `size` slot.
    pub fn glyph(&self, size: f32, t: &Theme) -> AnyElement {
        match self {
            Who::Pilot(m) => mark(*m, size, t).into_any_element(),
            Who::Mate(m) => mate_mark(m.spec, size, t),
            Who::Person { initials, fill, .. } => avatar(initials.clone(), size, *fill).into_any_element(),
            Who::Agent(model) => model_glyph(model, size, t),
        }
    }
}

/// A pilot's own bot mark at rest in a `size` slot (bm3): the pair its spec's seed carries, eyes
/// and any worn body on the card's fill.
pub fn mate_mark(spec: MarkSpec, size: f32, t: &Theme) -> AnyElement {
    let ink = nova_kit::icons::spec_ink(&spec, t);
    div().flex_none().size(u(size)).child(nova_kit::marks::paint::bot_face(&spec, size, nova_kit::marks::State::Idle, ink, t.card)).into_any_element()
}

/// A select (COMPONENTS E) that opens its options as a kit overlay menu below it. `open` says
/// whether this menu is the open one; `on_toggle` follows the menu opening and closing; `on_pick`
/// gets the chosen index.
pub struct Menu {
    pub id: &'static str,
    pub value: SharedString,
    pub options: Vec<SharedString>,
    pub selected: usize,
    pub open: bool,
    pub on_toggle: Rc<dyn Fn(bool, &mut Window, &mut App)>,
    pub on_pick: Rc<dyn Fn(usize, &mut Window, &mut App)>,
}

type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type Closed = Rc<dyn Fn(&mut Window, &mut App)>;

/// Opens a select's options as a kit overlay menu under `anchor`, right edges together: Escape
/// closes it, up and down move, Enter picks, a click outside closes, and focus goes back to the
/// trigger's window focus. The current option is highlighted (and checked when options carry no
/// lead). One helper for the Home, Factory, Automations and Settings selects.
#[allow(clippy::too_many_arguments)]
pub fn open_options(
    id: impl Into<SharedString>,
    anchor: overlays::Rect,
    options: Vec<(overlays::Lead, SharedString)>,
    selected: Option<usize>,
    width: f32,
    on_pick: Pick,
    on_close: Option<Closed>,
    window: &mut Window,
    cx: &mut App,
) {
    let id: SharedString = id.into();
    let plain = options.iter().all(|(l, _)| *l == overlays::Lead::None);
    let entries = options
        .into_iter()
        .enumerate()
        .map(|(i, (lead, text))| {
            let lead = if plain && selected == Some(i) { overlays::Lead::Icon("check") } else { lead };
            let pick = on_pick.clone();
            overlays::MenuEntry::Item(overlays::MenuItem::new(format!("opt{i}"), lead, text).on_select(move |w, cx| pick(i, w, cx)))
        })
        .collect();
    let m = cx.new(|_| {
        let mut m = overlays::Menu::new(id.clone(), width, entries);
        m.highlighted = selected;
        m
    });
    let (draw, keys) = (m.clone(), m);
    let mut o = overlays::Overlay::popover(id, anchor, overlays::Placement::MENU,move |window, cx| overlays::menu::render(&draw, window, cx).into_any_element())
        .on_key(move |ev, window, cx| overlays::menu::handle_key(&keys, ev, window, cx));
    if let Some(f) = on_close {
        o = o.on_close(move |w, cx| f(w, cx));
    }
    overlays::open(o, window, cx);
}

/// A select of checked rows ("Shown in the model menu", review 12 §2): a check leads each checked row, a pick flips that
/// row's check in place and the menu stays open, so several rows change in one visit; `on_toggle(i, checked_now)`.
#[allow(clippy::too_many_arguments)]
pub fn open_checklist(
    id: impl Into<SharedString>,
    anchor: overlays::Rect,
    options: Vec<(SharedString, bool)>,
    width: f32,
    on_toggle: Rc<dyn Fn(usize, bool, &mut Window, &mut App)>,
    on_close: Option<Closed>,
    window: &mut Window,
    cx: &mut App,
) {
    let id: SharedString = id.into();
    let m = cx.new(|_| {
        let mut m = overlays::Menu::new(id.clone(), width, checklist_entries(&options));
        m.keep_open = true;
        m
    });
    let menu = m.downgrade();
    m.update(cx, |m, _| {
        for (i, e) in m.entries.iter_mut().enumerate() {
            let (menu, toggle) = (menu.clone(), on_toggle.clone());
            if let overlays::MenuEntry::Item(it) = e {
                it.on_select = Some(Rc::new(move |w, cx| {
                    let Some(menu) = menu.upgrade() else { return };
                    if let Some(now) = menu.update(cx, |m, _| flip_check(&mut m.entries, i)) {
                        toggle(i, now, w, cx);
                    }
                }));
            }
        }
    });
    let (draw, keys) = (m.clone(), m);
    let mut o = overlays::Overlay::popover(id, anchor, overlays::Placement::MENU, move |window, cx| overlays::menu::render(&draw, window, cx).into_any_element())
        .on_key(move |ev, window, cx| overlays::menu::handle_key(&keys, ev, window, cx));
    if let Some(f) = on_close {
        o = o.on_close(move |w, cx| f(w, cx));
    }
    overlays::open(o, window, cx);
}

/// A checklist's rows: a check leads each checked one.
pub fn checklist_entries(options: &[(SharedString, bool)]) -> Vec<overlays::MenuEntry> {
    options
        .iter()
        .enumerate()
        .map(|(i, (text, on))| {
            let lead = if *on { overlays::Lead::Icon("check") } else { overlays::Lead::None };
            overlays::MenuEntry::Item(overlays::MenuItem::new(format!("opt{i}"), lead, text.clone()))
        })
        .collect()
}

/// Flips row `i`'s check; whether it is checked now (`None` past the rows).
pub fn flip_check(entries: &mut [overlays::MenuEntry], i: usize) -> Option<bool> {
    let overlays::MenuEntry::Item(it) = entries.get_mut(i)? else { return None };
    let now = it.lead == overlays::Lead::None;
    it.lead = if now { overlays::Lead::Icon("check") } else { overlays::Lead::None };
    Some(now)
}

/// The width a select's menu takes: wide enough for its longest option.
pub fn options_width(options: &[SharedString]) -> f32 {
    let longest = options.iter().map(|o| o.chars().count()).max().unwrap_or(8) as f32;
    (longest * 7.2 + 62.).clamp(168., 300.)
}

pub fn select_menu(m: Menu, window: &mut Window, cx: &mut App) -> Div {
    let _ = window;
    let slot = overlays::AnchorSlot::new();
    let probe = slot.probe();
    let (toggle, pick) = (m.on_toggle.clone(), m.on_pick.clone());
    let options: Vec<(overlays::Lead, SharedString)> = m.options.iter().map(|o| (overlays::Lead::None, o.clone())).collect();
    let width = options_width(&m.options);
    let (id, selected) = (m.id, m.selected);
    let trigger = select(m.value.clone(), None, false, m.open, cx)
        .relative()
        .id(ElementId::Name(format!("{}-select", m.id).into()))
        .child(probe)
        .on_click(move |_, w, cx| {
            let Some(anchor) = slot.rect(cx) else { return };
            let (opened, closed, pick) = (toggle.clone(), toggle.clone(), pick.clone());
            open_options(format!("menu-{id}"), anchor, options.clone(), Some(selected), width, pick, Some(Rc::new(move |w, cx| closed(false, w, cx))), w, cx);
            opened(true, w, cx);
        });
    let sel = format!("menu-{}", m.id);
    div().relative().flex_none().child(div().debug_selector(move || sel).child(trigger))
}

/// A card header (COMPONENTS F "Card") with a drawn icon instead of a named one.
pub fn card_head(title: impl Into<SharedString>, glyph_el: AnyElement, right: Option<AnyElement>, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .h(u(HOME_ROW_H))
        .px(u(HOME_ROW_PAD_X))
        .flex()
        .items_center()
        .justify_between()
        .border_b(u(1.))
        .border_color(t.hairline)
        .child(div().flex().items_center().child(div().w(u(26.)).child(glyph_el)).child(label(title, Role::NAME, t.text1)))
        .children(right)
}

/// The Done when target (ICONS.md TODO "circle-dot"): a 1.25 px ring with a centre dot, drawn
/// until the icon lane ships the glyph.
pub fn target(size: f32, color: Hsla) -> AnyElement {
    icon(GOAL_ICON, size, color).into_any_element()
}

/// The icon a goal's rows and heads draw (owner, Nov 6: "Done when needs the right goal icon"): the kit's goal glyph
/// the Home cards use, never the circle-dot stand-in.
pub const GOAL_ICON: &str = "goal";

/// Rows a list shows before its quiet "View N more" row (owner, Nov 6: "one two three four five tickets at a time").
pub const LIST_CAP: usize = 5;

/// The quiet row under a capped list: "Show 3 more", or "Show fewer" once it is open. One click toggles.
pub fn view_more_row(id: &'static str, hidden: usize, open: bool, t: &Theme, on_click: impl Fn(&mut Window, &mut App) + 'static) -> Stateful<Div> {
    let words = if open { "Show fewer".to_string() } else { format!("Show {hidden} more") };
    row(36., true, t).id(id).debug_selector(move || id.to_string()).cursor_pointer().on_click(move |_, w, cx| on_click(w, cx)).child(at_x(TEXT_X).child(label(words, ROW, t.text2)))
}

#[cfg(test)]
mod tests {
    use gpui::{div, IntoElement, ParentElement, Styled, TestAppContext};

    /// Good Company BRAND 5 (contract change from 22/500): a big number is Funnel Display 500 at 26, through its own
    /// role, not the screen title's.
    #[test]
    fn home_stat_values_keep_22_500() {
        assert_eq!((super::VALUE.size, super::VALUE.weight), (26.0, gpui::FontWeight::MEDIUM), "a stat value");
        assert_ne!(super::VALUE, nova_kit::typeface::Role::PAGE_TITLE, "not the page title");
    }

    /// T27 (owner, image-5: the thread title ran across the header and over its controls): a 120-character title is one
    /// line, ends before the right slot and fits inside the header's height.
    #[gpui::test]
    fn a_long_title_stays_one_line_inside_the_header(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let long: gpui::SharedString = "Bring my setup from Claude Code and Codex into a workspace ".repeat(3).into();
        assert!(long.chars().count() >= 120);
        let (_v, cx) = cx.add_window_view(move |_, _| LongHeader(long.clone()));
        cx.run_until_parked();
        let (title, right) = (cx.debug_bounds("header-title").expect("the title"), cx.debug_bounds("header-right").expect("the right slot"));
        assert!(title.right() <= right.left(), "the title ends before the controls: {title:?} {right:?}");
        assert!(f32::from(title.size.height) <= nova_kit::units::HEADER_H, "inside the header: {title:?}");
        assert!(title.right() <= cx.update(|w, _| w.viewport_size()).width, "inside the window: {title:?}");
    }

    struct LongHeader(gpui::SharedString);

    impl gpui::Render for LongHeader {
        fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let right = div().w(nova_kit::u(220.)).h(nova_kit::u(24.)).into_any_element();
            div().size_full().child(nova_shell::header::header(nova_shell::HeaderTitle::Channel(self.0.clone()), Some(right), nova_shell::Chrome::Mac, window, cx).h(nova_kit::u(nova_kit::units::HEADER_H + 1.)))
        }
    }
}
