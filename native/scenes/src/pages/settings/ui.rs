//! The settings component set every page shares, so 29 pages stay one design: the page column,
//! section cards, rows (COMPONENTS F "Settings row", with a leading glyph, subline, columns and
//! source tag), choice menus, switches, tiles, table heads, key caps and the QR block.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, hsla, AnyElement, App, ClickEvent, Div, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    canvas, Bounds, Corners, Pixels, SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{card, fade_listener, hover_mix, hover_state, mix, row_fade_listener, Button, ButtonKind, Toggle};
use nova_kit::overlays::{self, AnchorSlot};

use crate::pages::home::ui::{open_options, options_width};
use nova_kit::icons::{icon, path};
use nova_kit::typeface::{clip_line, label, line_px, Role, INK_OVERHANG};
use nova_kit::{centered, u, ActiveTheme};
use nova_kit::units::{hair, sp_3};

use super::data::{Source, Val, MAIN};
use super::state::{reset_value, set_value, ui, update};

/// The content column fills the page body (owner, 19:57Z, asked twice: "full size, not a small side frame"), inset
/// [`PAGE_INSET`] each side, up to [`COLUMN_MAX`]; a page that does not reflow yet keeps the reference's 760 as its
/// least width and scrolls sideways below it (#613).
pub const COLUMN: f32 = 760.0;
/// The page's side margin, on the grid (grok-ref 7a: x.ai 104 at 1440, SpaceX 60).
pub const PAGE_INSET: f32 = 48.0;
/// Inside the Settings card a page stands the card's own margin in (a dialog's padding), so a desktop-sized card holds
/// the column its pages need (the Devices map's 658).
pub const SHEET_INSET: f32 = 24.0;

/// The page's side margin where it draws now: [`SHEET_INSET`] in the Settings card, else [`PAGE_INSET`].
pub fn page_inset() -> f32 {
    if super::sheet::avail().is_some() { SHEET_INSET } else { PAGE_INSET }
}
/// The widest the column grows; past it the column is centred in the body, so rows stay readable (grok-ref 7a).
/// The book asks for 736 (BRAND 18); the table and master-detail pages (Devices, Workspaces, Providers) still need
/// a wider cap to hold their columns; 960 since the owner asked for settings "a little bit bigger" (it was 880).
pub const COLUMN_MAX: f32 = 960.0;
/// BRAND 18: a page of plain rows (a name and a line on the left, one control on the right); 800 at most since the owner
/// asked for settings "a little bit bigger" (walk Nov 29 16:22; it was 736).
pub const ROWS_MAX: f32 = 800.0;
/// Between sections on every settings page: space, not rule lines, separates them (grok-ref 7a, 7b).
pub const SECTION_GAP: f32 = 32.0;
/// A section's head sits outside its card, this far above it.
pub const SECTION_HEAD_GAP: f32 = 8.0;
/// A row's text and controls sit this far in from the card's edges.
/// Each section is one hairline group (owner, Nov 19), so text sits in from its edge.
pub const ROW_PAD: f32 = 16.0;
/// The detail column on a list's rows ([`Row::detail_at`]): where Access's emails start, so every Settings list's
/// second column lines up.
pub const DETAIL_X: f32 = 218.0;
/// A divider between rows stops this short of each edge.
pub const RULE_INSET: f32 = 0.0;
/// Under a page's heading (its title row, with the one-line subtitle some pages hang 8 under it), and between each
/// block from there down to the first section (tabs, a filter bar): one step on every page (#956; it was 24, 22, 20,
/// 18 or 14 by page). 24 is the grid step between [`SECTION_HEAD_GAP`] and [`SECTION_GAP`].
pub const TITLE_GAP: f32 = 24.0;
/// A section's head (owner, Nov 17, copying reason-ref/09-settings: "Profile", "Appearance"): the quiet 13/420 label in
/// text3 over its card, no glyph; the card's rows carry the weight.
pub const SECTION_TITLE: Role = Role::SECTION;

/// The section card's outline: the `border_card` hairline in both themes. Contract change (ui-w24, owner): the dark
/// card has no fill, so with no border it vanished into the ground; it keeps a visible, quiet hairline.
pub fn section_border(t: &nova_kit::Theme) -> Hsla {
    // Owner, Nov 19 ("section off settings a little bit better", reason-ref/09-settings): each section's rows sit in
    // one quiet hairline group again. BRAND 18's plain rows stay inside it: one hairline between rows, no fill.
    t.border_card
}

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// An icon by name, or a stand-in while the icon lane's glyph has not landed (TODO icons).
pub fn glyph(name: &'static str, stand_in: &'static str) -> &'static str {
    if path(name).is_some() {
        name
    } else {
        stand_in
    }
}

/// A brand logo (providers, agents, tools, plugins) or a device. Model providers come from the kit
/// catalog in its one treatment (Anthropic coral, Google blue); other brands draw
/// `icons/brand-<name>.svg` where the icon lane has one, devices the shared device glyphs, and
/// the rest a neutral stand-in until their logos land.
/// The phone's ink height over the Apple glyph's, each in a 16 box, measured from their SVGs: the brand's phone
/// (Hugeicons SmartPhone01) runs from 1.667 to 18.333 on its 20 grid plus the 1.25 stroke; the Apple glyph is 13.35.
pub const APPLE_SCALE: f32 = ((18.333 - 1.667 + 1.25) / 20.0 * 16.0) / 13.35;

/// A provider or brand with no mark draws its monogram in a neutral disc, never a default glyph
/// (T346, owner: "unknown provider means monogram or nothing").
fn monogram(name: &str, size: f32) -> AnyElement {
    nova_kit::controls::avatar(nova_kit::marks::initials(name), size, nova_kit::theme::avatar::UNKNOWN).into_any_element()
}

/// The fill of a maker's mark that has no `logo-` file: a device's maker (Apple, Windows) is a device glyph in ink
/// (`None`), any other maker is a vendor and takes the theme's logo gradient, as the `logo-` files do.
fn maker_fill(name: &str, t: &nova_kit::theme::Theme) -> Option<gpui::SvgFill> {
    (!matches!(name, "apple" | "windows")).then(|| nova_kit::logos::fill(t.mode))
}

pub fn brand(name: &str, size: f32, cx: &App) -> AnyElement {
    let t = cx.theme();
    if let Some(l) = nova_kit::logos::logo(name, size, t) {
        return l.into_any_element();
    }
    if let Some(p) = nova_kit::catalog::Provider::parse(name) {
        return nova_kit::catalog::provider_icon(p, size, t).into_any_element();
    }
    if let Some(p) = path(&format!("brand-{name}")) {
        // The Apple glyph's ink is 13.35 tall in its 16 box, the phone's about 14.3: drawn at that height it sits beside
        // Windows and the phone at their size (owner 22:51Z: "the Mac icon scaled like the Windows and iPhone icons").
        let ink = if name == "apple" { APPLE_SCALE } else { 1.0 };
        let glyph = gpui::svg().path(p).flex_none().size(u(size * ink)).text_color(t.text1);
        let glyph = match maker_fill(name, t) {
            Some(fill) => glyph.gradient(fill),
            None => glyph,
        };
        return div().flex_none().size(u(size)).flex().items_center().justify_center().child(glyph).into_any_element();
    }
    let stand_in = match name {
        "laptop" | "server" | "cloud" | "phone" | "windows" | "apple" | "docker" => crate::pages::home::ui::device_glyph(name),
        "hermes" => "agent",
        "notion" => "file-text",
        "gmail" => "mail",
        "calendar" => glyph("calendar", "clock"),
        "slack" | "discord" => "message-square",
        "linear" => "layers",
        "figma" => "layout",
        "vercel" => "arrow-up",
        "drive" => "folder",
        "x" => "x",
        "postgres" => "table",
        "sentry" => "alert-triangle",
        "supabase" => glyph("zap", "play"),
        "local" => "terminal",
        _ => "",
    };
    if stand_in.is_empty() {
        // LM Studio and any brand without a mark: the monogram.
        return monogram(name, size);
    }
    icon(stand_in, size, t.text1).into_any_element()
}

/// The page column: title 28/600 with an optional right slot; children follow.
pub fn column(title: impl Into<SharedString>, right: Option<AnyElement>, cx: &App) -> Div {
    let t = cx.theme();
    // A full-pane page (People, Team, Memory, Skills) has its name in the app header, and the row's action moves
    // to the header's right slot: the column starts at its content, with no title said twice and no lone action row.
    if super::full_pane() {
        if let Some(r) = right {
            super::header_action(r);
        }
        return bare_column();
    }
    let title: SharedString = title.into();
    let said = format!("settings-title:{title}");
    bare_column().child(
        div()
            .h(u(TITLE_ROW))
            .flex()
            .items_center()
            .justify_between()
            // reason-ref/09-settings: the page's name at the settings title role (17), not the 28 hero.
            .child(div().debug_selector(move || said).child(label(title, PAGE_TITLE, t.text1).debug_selector(|| "settings-title".into())))
            .children(right)
            .debug_selector(|| "settings-title-row".into()),
    )
}

/// A page's title row, a sub-page's crumb row too: the title's line with room for a control beside it.
const TITLE_ROW: f32 = 34.0;

/// A sub-page's title row: its parent page's name, a link back to `back_to`, then the page's own name, as the header
/// draws a page under its parent (Tools > Browser, Providers > Add agent; the parent names the lit rail row).
pub fn crumb_column(parent: &'static str, back_to: &'static str, title: &'static str, id: &'static str, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let hs = hover_state(id, window, cx);
    let h = hover_mix(&hs, window, cx);
    let back = div()
        .id(id)
        .debug_selector(move || id.into())
        .map(|d| nova_kit::controls::focus::KeyRing::new(&id.into(), None, window, cx).on(d, nova_kit::units::radius::ROW, gpui::px(0.), &t))
        .rounded(u(nova_kit::units::radius::ROW))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(super::go(back_to))
        .on_key_down(move |e: &gpui::KeyDownEvent, w, cx| {
            if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                super::navigate(nova_shell::Route::SettingsPage(back_to.into()), w, cx);
                cx.stop_propagation();
            }
        })
        .child(div().debug_selector(move || format!("settings-title:{parent}")).child(label(parent, PAGE_TITLE, mix(t.text3, t.text1, h))));
    let title = label(title, PAGE_TITLE, t.text1).debug_selector(|| "settings-title".into());
    let row = div().h(u(TITLE_ROW)).flex().items_center().gap(u(8.)).child(back).child(icon("chevron-right", 12., t.text3)).child(title);
    bare_column().child(row.debug_selector(|| "settings-title-row".into()))
}

/// Something under way (a check, a sign-in, an import): the kit's working mark beside its words, `<id>-busy`. Every
/// settings page's waiting state draws through here, so the kit's motion lane changes the mark in one place.
pub fn busy(id: &str, words: impl Into<SharedString>, window: &mut Window, cx: &App) -> Div {
    let t = cx.theme();
    let sel = format!("{id}-busy");
    div()
        .debug_selector(move || sel)
        .flex_none()
        .flex()
        .items_center()
        .gap(u(sp_3))
        .child(nova_kit::controls::spinner(14., t.text2, window, cx))
        .child(label(words.into(), Role::CAPTION, t.text2))
}

/// The page column without a title row, for a page whose one card carries the name (New Pilot).
pub fn bare_column() -> Div {
    div().debug_selector(|| "settings-column".into()).w_full().flex().flex_col()
}

/// Between cards: [`SECTION_GAP`], so groups breathe (owner, Nov 5: "lots of spacing between things").
pub const CARD_GAP: f32 = SECTION_GAP;

/// A list row with a mark or face lead: the Pilots list. The kit's list row: its height, a 24 px face in its lead
/// column at its inset, the title where every list row's title starts.
pub const LIST_ROW: f32 = nova_kit::controls::ITEM_H;
pub const LIST_PAD: f32 = nova_kit::controls::item::ITEM_PAD;
pub const LIST_TITLE_X: f32 = nova_kit::controls::ITEM_TEXT_X;

/// `e` placed `top` below the previous block (24 under the title, [`CARD_GAP`] between cards).
pub fn gap(top: f32, e: impl IntoElement) -> Div {
    div().mt(u(top)).child(e)
}

/// A block of the page's lead, [`TITLE_GAP`] under the heading or the lead block above it.
pub fn lead(e: impl IntoElement) -> Div {
    gap(TITLE_GAP, e).debug_selector(|| "settings-lead".into())
}

/// The one line some pages hang under their title; it belongs to the heading.
pub fn subtitle(e: impl IntoElement) -> Div {
    gap(8., e).debug_selector(|| "settings-subtitle".into())
}

/// The radii of a row's fill on its card (#956): the kit's, shared by every card.
pub use nova_kit::controls::fill_corners;

/// A section head's height: the 28 px control row when it carries a right slot, else the 15/600 line in a 20 box.
pub const SECTION_HEAD_H: f32 = 20.0;
pub const SECTION_HEAD_H_CONTROLS: f32 = 32.0;

/// A settings section: its 15/600 head (glyph, title, right slot) outside the card, [`SECTION_HEAD_GAP`] above it
/// (grok-ref 7a). It returns the section's Div, so children (the rows) follow the head and land on the card, which is
/// drawn under them from the head's foot down; a debug selector or handler on it names the whole section.
pub fn section(title: impl Into<SharedString>, glyph: Option<&'static str>, right: Option<AnyElement>, cx: &App) -> Div {
    let t = cx.theme();
    // reason-ref/09-settings: a section label carries no glyph; the argument stays for callers and draws nothing.
    let _ = glyph;
    let title: SharedString = title.into();
    let (head_sel, card_sel) = (format!("section-head-{title}"), format!("section-card-{title}"));
    let head_h = if right.is_some() { SECTION_HEAD_H_CONTROLS } else { SECTION_HEAD_H };
    let head = div()
        .debug_selector(move || head_sel)
        .flex_none()
        .h(u(head_h))
        .mb(u(SECTION_HEAD_GAP))
        .flex()
        .items_center()
        .justify_between()
        .gap(u(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(8.))
                .min_w_0()
                .child(label(title, SECTION_TITLE, t.text3).debug_selector(|| "card-head-title".into())),
        )
        .children(right);
    let surface = card(cx)
        .debug_selector(move || card_sel)
        .absolute()
        .top(u(head_h + SECTION_HEAD_GAP))
        .left_0()
        .right_0()
        .bottom_0()
        .border_color(section_border(t));
    // The surface is a kit card, which marks itself for the rows' washes.
    div().relative().flex().flex_col().child(surface).child(head)
}

/// Review 7 (owner, Nov 20 2026): a list that grows (a workspace's projects, its connected tools) is "more like a table
/// view ... doesn't have to have these super soft borders", and its add "can just be ... text with a plus". The rows
/// sit flush on the page under the section's quiet head, a hairline above the first and under each, no card around
/// them; the last thing in it is [`add_row`]. The rows and the add are the children that follow.
pub fn table(title: impl Into<SharedString>, cx: &App) -> Div {
    open_section(title, None, cx)
}

/// The open-row section every settings page uses (Max, Nov 22: "open rows with hairlines, not cards"): a [`table`]
/// whose head can carry a right slot (an add, a filter) like a boxed [`section`] could. Its rows are [`open_line`]s
/// or [`Row::flush`] rows; a block that is not a row (a list, a preview) sits on the page under the hairline.
pub fn open_section(title: impl Into<SharedString>, right: Option<AnyElement>, cx: &App) -> Div {
    grouped(title.into(), right, false, cx)
}

/// An [`open_section`] over a list on a page of its own (Memory's notes): its head is Reason's section name over a list
/// (#2449), 13 / 420 in the head ink, where a settings page keeps its 12 label.
pub fn list_section(title: impl Into<SharedString>, right: Option<AnyElement>, cx: &App) -> Div {
    grouped(title.into(), right, true, cx)
}

/// [`list_section`]'s head alone, no card under it: a list with nothing in it draws no empty card.
pub fn list_head(title: impl Into<SharedString>, right: Option<AnyElement>, cx: &App) -> Div {
    head(title.into(), right, true, cx)
}

fn grouped(title: SharedString, right: Option<AnyElement>, list: bool, cx: &App) -> Div {
    let t = cx.theme();
    let (body_sel, rule_sel) = (format!("table-{title}"), format!("table-{title}-top"));
    let head_h = head_h(right.is_some(), list);
    let head = head(title, right, list, cx);
    // reason-ref/09-settings (Max, Nov 27 walk: "look at their settings, look how clean it is"): the rows sit in one
    // quiet group card under the label, a device-pixel hairline round it and none between them.
    let surface = card(cx)
        .debug_selector(move || rule_sel)
        .absolute()
        .top(u(head_h + SECTION_HEAD_GAP))
        .left_0()
        .right_0()
        .bottom_0()
        .bg(group_fill(t))
        .border(hair(0.5))
        .border_color(section_border(t));
    div().debug_selector(move || body_sel).relative().flex().flex_col().pb(u(GROUP_PAD)).child(surface).child(head.mb(u(SECTION_HEAD_GAP + GROUP_PAD)))
}

/// A group card with no head of its own: Import's, whose page title carries its button.
pub fn group_card(sel: &'static str, cx: &App) -> Div {
    let t = cx.theme();
    let surface = card(cx).absolute().top_0().left_0().right_0().bottom_0().bg(group_fill(t)).border(hair(0.5)).border_color(section_border(t));
    div().debug_selector(move || sel.into()).relative().flex().flex_col().py(u(GROUP_PAD)).child(surface)
}

/// A section's head alone, no card under it: a section with nothing in it yet (Import's setup before anything was
/// found or run) draws no empty card.
pub fn section_head(title: impl Into<SharedString>, right: Option<AnyElement>, cx: &App) -> Div {
    head(title.into(), right, false, cx)
}

/// A head's height: a list's name at a larger text size outgrows the 20 head, so the head stands its line high and the
/// card under it moves down with it.
fn head_h(right: bool, list: bool) -> f32 {
    let h = if right { SECTION_HEAD_H_CONTROLS } else { SECTION_HEAD_H };
    if list {
        h.max(line_px(Role::HEAD))
    } else {
        h
    }
}

/// A section's head: a settings label, or (`list`) Reason's section name over a list.
fn head(title: SharedString, right: Option<AnyElement>, list: bool, cx: &App) -> Div {
    let t = cx.theme();
    let words = if list { label(title.clone(), Role::HEAD, nova_kit::typeface::head_ink(t)) } else { label(title.clone(), SECTION_TITLE, t.text3) };
    let head_sel = format!("section-head-{title}");
    let head_h = head_h(right.is_some(), list);
    div()
        .debug_selector(move || head_sel)
        .flex_none()
        .h(u(head_h))
        .mb(u(SECTION_HEAD_GAP))
        .flex()
        .items_center()
        .justify_between()
        .gap(u(12.))
        // The label gives way to a wide right slot at the narrowest window, as the boxed head's did.
        .child(div().min_w_0().flex().items_center().child(words.debug_selector(|| "card-head-title".into())))
        .children(right)
}

/// Above the first row and under the last inside a group card (reason-ref/09-settings: the card's 8 0 padding).
pub const GROUP_PAD: f32 = nova_kit::units::sp_4;

/// A settings row's own height: one line.
/// Owner, walk Nov 29 17:13 ("more room per row"): 52, was 44.
pub const ONE_LINE_H: f32 = 52.0;

/// A two-line row in a group card (reason-ref/09-settings): the 40 two-line block (13 / 18 over 13 / 18, 4 apart) with
/// Reason's 10 above and under it, on the 4 grid. The kit's 48 left 5 and the rows read tight (Nov 27 walk); 56 held
/// the older 38 block (walk-r2 lane R).
pub const GROUP_TWO_LINE_H: f32 = 68.0;

/// A group card's ground (reason-ref/09-settings: the rows sit on a quiet card that reads against the page): the
/// sidebar's grey in light, the raised grey in dark, where the sidebar's is too near the page to read.
pub fn group_fill(t: &nova_kit::Theme) -> Hsla {
    if t.mode == nova_kit::theme::Mode::Dark { t.raised } else { t.sidebar }
}

/// A row's hover wash inside a group card: the hover made for that ground.
pub fn group_hover(t: &nova_kit::Theme) -> Hsla {
    if t.mode == nova_kit::theme::Mode::Dark { t.hover_raised } else { t.sidebar_hover }
}

/// A row's wash at hover share `h` (0 at rest, 1 under the pointer): `tinted` rows rest on the fill, rows in a group
/// card (`grouped`) wash toward the card's own hover.
pub(crate) fn wash(tinted: bool, grouped: bool, h: f32, t: &nova_kit::Theme) -> Hsla {
    mix(if tinted { t.fill } else { hsla(0., 0., 0., 0.) }, if grouped { group_hover(t) } else { t.hover }, h)
}

/// Where a [`table`] row's title starts: after a 16 px lead and the brand's 10 between an icon and its word.
pub const TABLE_TITLE_X: f32 = 16.0 + nova_kit::units::sp_5;
/// A table's add row: as tall as a one-line row.
pub const ADD_ROW_H: f32 = ONE_LINE_H;
/// The hairline that opens a table, under its title.
pub const TABLE_RULE_H: f32 = 1.0;

/// The add at the foot of a [`table`]: a plus and its words in the second ink, lifting to the first under the pointer.
/// No pill, no fill; it lines up with the rows' leads and titles.
pub fn add_row(id: &'static str, text: &'static str, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let eid: ElementId = id.into();
    let hs = hover_state(eid.clone(), window, cx);
    let ink = mix(t.text2, t.text1, hover_mix(&hs, window, cx));
    let (glyph_sel, text_sel) = (format!("{id}-glyph"), format!("{id}-text"));
    div()
        .id(eid)
        .debug_selector(move || id.into())
        .flex_none()
        .h(u(ADD_ROW_H))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(on_click)
        .pl(u(ROW_PAD))
        .child(centered(16., 16.).debug_selector(move || glyph_sel).child(icon("plus", 14., ink)))
        .child(label(text, Role::BODY, ink).ml(u(TABLE_TITLE_X - 16.)).debug_selector(move || text_sel))
        .into_any_element()
}

/// A borderless "+ Add" style text button for card headers.
pub fn text_button(id: impl Into<ElementId>, icon_name: &'static str, text: &'static str) -> Button {
    Button::new(id, ButtonKind::Text).icon(icon_name).label(text)
}

/// Meta text 12 text-3.
pub fn meta(text: impl Into<SharedString>, cx: &App) -> Div {
    label(text, Role::META, cx.theme().text3)
}

/// Presence in words (Good Company BRAND.md 2: no status dot; a state reads in words): "Online" in the quiet ink, and
/// nothing when it is not, because the row's own second line already says when it was last seen.
pub fn status_dot(on: bool, cx: &App) -> Div {
    let t = cx.theme();
    div().flex_none().children(on.then(|| label("Online", Role::CAPTION, t.text3).whitespace_nowrap()))
}

/// A computer's form icon (icons.json Devices: `laptop`, `monitor`, `phone`, `tablet`, `server`) in its box, in ink.
pub fn device_icon(form: &str, size: f32, cx: &App) -> AnyElement {
    div().flex_none().size(u(size)).flex().items_center().justify_center().child(icon(form, size, cx.theme().text1)).into_any_element()
}

/// The row "more" button (dots).
pub fn more(id: impl Into<ElementId>) -> Button {
    Button::icon_only(id, "dots")
}

/// A pilot's current mark from the generator, in its swatch, eyes cut in `surface`.
pub fn face(slug: &str, size: f32, surface: Hsla, cx: &mut App) -> AnyElement {
    let m = ui(cx).mark_of(slug);
    super::marks::draw_mark(m, size, super::marks::ink(&m, cx), surface)
}

/// A row: leading glyph, title with an optional subline, columns at fixed x, controls on the
/// right (inset [`ROW_PAD`]), an optional chevron; 44 tall, a hairline inset [`RULE_INSET`] at its foot unless it is the last.
#[derive(IntoElement)]
pub struct Row {
    id: ElementId,
    lead: Option<AnyElement>,
    lead_x: f32,
    title: SharedString,
    /// The caller's element in the title's place (a name being edited) ([`Row::title_el`]).
    title_el: Option<AnyElement>,
    /// A press on the title alone, and its handle ([`Row::on_title_click`]).
    title_click: Option<(String, Rc<dyn Fn(&mut Window, &mut App)>)>,
    title_x: f32,
    title_role: Role,
    title_color: Option<Hsla>,
    sub: Option<SharedString>,
    sub_lead: Option<(SharedString, Hsla)>,
    /// The detail line's role: [`ROW_DETAIL`], or the meta role for a value such as a pairing number.
    sub_role: Role,
    after: Option<AnyElement>,
    cols: Vec<(f32, AnyElement)>,
    right: Vec<AnyElement>,
    height: f32,
    tinted: bool,
    last: bool,
    chevron: bool,
    /// The controls take the room the title leaves (and shrink in it) instead of their own width.
    fill: bool,
    /// A [`table`] row: flush with the page, no inset at either end.
    flush: bool,
    edge: bool,
    /// The detail sits on the title's line in a column at this x instead of under it ([`Row::detail_at`]).
    detail_x: Option<f32>,
    /// A detail drawn by the caller (a command in mono), in the same place ([`Row::detail_el_at`]).
    detail_el: Option<AnyElement>,
    on_click: Option<OnClick>,
}

/// A setting row's label: 15 / 400, one step over its description (owner, walk Nov 29 16:22: "a little bit bigger", and
/// 17:13: "I can't really tell if it got bigger"; it was
/// Reason's Settings row title, 13 / 400 on 18, from demo.reasonmachines.com, Nov 27 2026; walk-r2
/// lane R, was the 14 / 420 row role). It was 600 (BRAND 16's Settings row) until the owner's review 7 (Nov 20 2026):
/// "font weight ... must not be loud"; Reason keeps it lighter still and lets colour carry the rank.
pub const ROW_LABEL: Role = Role::SETTINGS_ROW;
/// A Settings page's title.
pub const PAGE_TITLE: Role = Role::SETTINGS_PAGE;
/// The line under a setting's label: the 14 / 400 body in second text, a step under the label (same walks; it was
/// Reason's 13 / 400 on 18, and 12 / 400 in third text before that).
pub const ROW_DETAIL: Role = Role::BODY;

pub fn row(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Row {
    Row {
        id: id.into(),
        lead: None,
        lead_x: ROW_PAD,
        title: title.into(),
        title_el: None,
        title_click: None,
        title_x: ROW_PAD,
        title_role: ROW_LABEL,
        title_color: None,
        sub: None,
        sub_lead: None,
        sub_role: ROW_DETAIL,
        after: None,
        cols: Vec::new(),
        right: Vec::new(),
        height: ONE_LINE_H,
        tinted: false,
        last: false,
        chevron: false,
        fill: false,
        flush: false,
        edge: false,
        detail_x: None,
        detail_el: None,
        on_click: None,
    }
}

impl Row {
    /// A leading element centred in a 16 box at `x`; the title moves to `title_x`.
    pub fn lead(mut self, e: impl IntoElement, x: f32, title_x: f32) -> Self {
        self.lead = Some(e.into_any_element());
        self.lead_x = x;
        self.title_x = title_x;
        self
    }
    pub fn role(mut self, r: Role) -> Self {
        self.title_role = r;
        self
    }
    pub fn title_color(mut self, c: Hsla) -> Self {
        self.title_color = Some(c);
        self
    }
    /// The caller's element where the title is drawn (a name being edited in place).
    pub fn title_el(mut self, e: impl IntoElement) -> Self {
        self.title_el = Some(e.into_any_element());
        self
    }
    /// A press on the title itself does `f` and not the row's own press (a name renamed in place); `sel` is its handle.
    pub fn on_title_click(mut self, sel: impl Into<String>, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.title_click = Some((sel.into(), Rc::new(f)));
        self
    }
    pub fn sub(mut self, s: impl Into<SharedString>) -> Self {
        self.sub = Some(s.into());
        self
    }
    /// The detail on the title's line, in a column at `x` from the card's left edge ([`DETAIL_X`] on most lists),
    /// instead of a grey second line under it: a list of things reads as a table (owner, reviews 6 and 7: "fewer grey
    /// second lines", "a list can be a table view"). The row stays one line high, the title ends 12 before the column,
    /// and the detail keeps the second line's style and handle and ends in an ellipsis before the controls.
    pub fn detail_at(mut self, x: f32, s: impl Into<SharedString>) -> Self {
        self.sub = Some(s.into());
        self.detail_x = Some(x);
        self
    }
    /// [`Row::detail_at`] with the caller's own element (a command in mono): in the same column on the title's line, and
    /// cut before the controls as the text detail is. A [`Row::col`] has no right edge, so a long one ran under them.
    pub fn detail_el_at(mut self, x: f32, e: impl IntoElement) -> Self {
        self.detail_el = Some(e.into_any_element());
        self.detail_x = Some(x);
        self
    }
    /// The detail line's first words in their own colour (839: a caution), before `.sub` on the same line.
    /// Draws the detail line at the meta role: a value (a pairing number) rather than a description.
    pub fn sub_meta(mut self) -> Self {
        self.sub_role = Role::META;
        self
    }

    pub fn sub_lead(mut self, s: impl Into<SharedString>, c: Hsla) -> Self {
        self.sub_lead = Some((s.into(), c));
        self
    }
    /// Drawn right after the title, on its line (an agent's version).
    pub fn after(mut self, e: impl IntoElement) -> Self {
        self.after = Some(e.into_any_element());
        self
    }
    /// A column at `x` from the card's left edge (aligned across rows).
    pub fn col(mut self, x: f32, e: impl IntoElement) -> Self {
        self.cols.push((x, e.into_any_element()));
        self
    }
    pub fn right(mut self, e: impl IntoElement) -> Self {
        self.right.push(e.into_any_element());
        self
    }
    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }
    pub fn tinted(mut self, on: bool) -> Self {
        self.tinted = on;
        self
    }
    pub fn last(mut self, on: bool) -> Self {
        self.last = on;
        self
    }
    /// The controls fill the room the title leaves and shrink into it, so a narrow card never cuts the title for
    /// them; a control that should give way carries `flex_1().min_w_0()`.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }
    pub fn chevron(mut self) -> Self {
        self.chevron = true;
        self
    }
    /// A [`table`] row: the title (or a lead set after this) starts at the page's edge and the controls end on it, and
    /// a hairline runs under it whether or not it is the last.
    pub fn flush(mut self) -> Self {
        self.flush = true;
        self.lead_x = 0.0;
        self.title_x = 0.0;
        self
    }
    /// A [`Row::flush`] row outside a group card (a detail pane's list): its lead and controls on the pane's edges and
    /// a hairline under it, as the field rows beside it have.
    pub fn edge(mut self) -> Self {
        self.edge = true;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Row {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme().clone();
        let clickable = self.on_click.is_some();
        // A detail at a column is drawn on the title's line, so the row is one line high.
        let inline = match self.detail_x {
            Some(x) => match (self.sub.take(), self.detail_el.take()) {
                (Some(s), _) => Some((x, Ok(s))),
                (None, Some(e)) => Some((x, Err(e))),
                (None, None) => None,
            },
            None => None,
        };
        let hs = hover_state(self.id.clone(), window, cx);
        let h = if clickable { hover_mix(&hs, window, cx) } else { 0.0 };
        let grouped = self.flush && !self.edge;
        let wash = wash(self.tinted, grouped, h, &t);
        // A two-line row stands one grid step taller (the card rule, ticket 506); in a group card it keeps Reason's air.
        // A row that sets its own height keeps it (a list row is the kit's one height with or without a line).
        // At a larger text size the two lines outgrow those heights: the row keeps a grid step of air above and under
        // them, so one row's ink never reaches the next (walk Nov 29: 15 over 14 at Large filled a 56 row).
        let held = line_px(self.title_role) + card::DETAIL_GAP + line_px(self.sub_role) + 2. * nova_kit::units::sp_2;
        let two = match (grouped, self.height <= ONE_LINE_H) {
            (true, true) => GROUP_TWO_LINE_H.max(held),
            (false, true) => (ONE_LINE_H + 4.).max(held),
            _ => card::TWO_LINE_ROW_H,
        };
        let height = if self.sub.is_some() || self.sub_lead.is_some() { self.height.max(two) } else { self.height };
        let last = self.last && !self.flush;
        let ruled = !last && !grouped;
        let height = if last { height - 1.0 } else { height };
        // A flush row sits on the page, not in a card: its lead (or, with none, its title) starts at the page's edge
        // and the title keeps its distance from the lead, whichever of flush and lead was set first.
        // In an open section's group card it keeps the card's row padding, and its columns move with it.
        if self.flush {
            let inset = if grouped { ROW_PAD } else { 0.0 };
            (self.lead_x, self.title_x) = if self.lead.is_some() { (inset, inset + (self.title_x - self.lead_x).max(0.0)) } else { (inset, inset) };
            for c in &mut self.cols {
                c.0 += inset;
            }
            self.detail_x = self.detail_x.map(|x| x + inset);
        }
        let title_color = self.title_color.unwrap_or(t.text1);
        let sel = self.id.to_string();
        let lead_sel = format!("{sel}-lead");
        let (row_sel, title_sel, detail_sel, right_sel, rule_sel) = (sel.clone(), format!("{sel}-title"), format!("{sel}-detail"), format!("{sel}-right"), format!("{sel}-rule"));
        let (title_label, title_clip, detail_clip, text_sel) = (format!("{sel}-title-label"), format!("{sel}-title-clip"), format!("{sel}-detail-clip"), format!("{sel}-text"));
        // A title longer than the room left of the controls ends in an ellipsis instead of running under them (#613: a
        // narrow card), as the header's title does. Every clip here reaches the ink's overhang above and below the line
        // boxes (`clip_line`), so it cuts only sideways and descenders draw whole.
        let fit = |l: Div| clip_line(l, 0.).w_auto().flex_shrink(1.).min_w_0();
        let inline_x = inline.as_ref().map(|(x, _)| *x);
        let inline = inline.map(|(_, d)| {
            let (said, clip) = (detail_sel.clone(), detail_clip.clone());
            let d = match d {
                Ok(s) => label(s, Role::META, t.text3).debug_selector(move || said),
                Err(e) => div().debug_selector(move || said).child(e),
            };
            div().ml(u(12.)).flex_1().min_w_0().flex().items_center().child(fit(d).debug_selector(move || clip))
        });
        let lead = self.sub_lead.map(|(s, c)| {
            let said = format!("{sel}-detail-lead:{s}");
            label(s, self.sub_role, c).flex_shrink_0().debug_selector(move || said)
        });
        let lines = card::title_detail(
            div()
                .debug_selector(move || title_sel)
                .min_w_0()
                .flex()
                .items_center()
                .gap(u(8.))
                .child(match (self.title_el, self.title_click) {
                    (Some(e), _) => div().flex_none().child(e).into_any_element(),
                    (None, Some((handle, f))) => {
                        let clip = fit(label(self.title, self.title_role, title_color).debug_selector(move || title_label)).debug_selector(move || title_clip);
                        div()
                            .id(ElementId::Name(handle.clone().into()))
                            .debug_selector(move || handle)
                            .min_w_0()
                            .flex_shrink(1.)
                            .cursor_text()
                            .on_click(move |_, w, cx| {
                                cx.stop_propagation();
                                f(w, cx)
                            })
                            .child(clip)
                            .into_any_element()
                    }
                    (None, None) => fit(label(self.title, self.title_role, title_color).debug_selector(move || title_label)).debug_selector(move || title_clip).into_any_element(),
                })
                .children(self.after),
            match (self.sub, lead) {
                (Some(s), lead) => {
                    #[cfg(test)]
                    DRAWN_DETAILS.with(|d| d.borrow_mut().push((detail_sel.clone(), s.to_string(), self.sub_role)));
                    let ink = if self.sub_role == Role::META { t.text3 } else { t.text2 };
                    let rest = fit(label(s, self.sub_role, ink).debug_selector(move || detail_sel)).debug_selector(move || detail_clip);
                    Some(match lead {
                        Some(lead) => div().min_w_0().flex().gap(u(4.)).child(lead).child(rest),
                        None => rest,
                    })
                }
                // A caution lead with nothing after it ("Needs a work folder", walk r6).
                (None, Some(lead)) => Some(div().min_w_0().flex().child(lead)),
                (None, None) => None,
            },
        );
        // The title, and each cell but the last, ends 12 before the next column (a person's long repo name ran under
        // Loads in on Rules at every width, #613).
        let xs: Vec<f32> = self.cols.iter().map(|c| c.0).collect();
        let title = div()
            .debug_selector(move || text_sel)
            .ml(u(self.title_x))
            .when_some(xs.first(), |d, x| d.max_w(u(x - self.title_x - 12.)))
            .flex_shrink(1.)
            .min_w_0()
            // The title keeps the detail's column while there is room, and gives way (to an ellipsis) only once the
            // detail is gone and the controls still need it: a narrow card never pushes them past its edge.
            .when_some(inline_x, |d, x| d.w(u(x - self.title_x - 12.)))
            .py(u(INK_OVERHANG))
            .my(u(-INK_OVERHANG))
            .overflow_hidden()
            .child(lines);
        div()
            .id(self.id)
            .debug_selector(move || row_sel)
            .relative()
            .w_full()
            .h(u(height))
            .flex()
            .items_center()
            // The wash rounds the corners the row shares with its section card.
            // It stops above the row's own rule: the hairline keeps its pixel at rest and under the pointer (Nov 25
            // walk: "the row's hover hides its border").
            .child({
                let washbox = format!("{sel}-washbox");
                div().debug_selector(move || washbox).absolute().top_0().left_0().right_0().bottom(u(if ruled { 1.0 } else { 0.0 })).child(nova_kit::controls::edge_wash(format!("{sel}-wash"), wash))
            })
            // Lines only between rows, stopping short of the card's edges (grok-ref 7a).
            .when(ruled, |d| {
                d.child(div().debug_selector(move || rule_sel).absolute().bottom_0().left(u(RULE_INSET)).right(u(RULE_INSET)).h(u(1.)).bg(t.hairline))
            })
            .when(clickable, |d| d.cursor_pointer().on_hover(row_fade_listener(hs)))
            .when_some(self.on_click, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)))
            .children(self.lead.map(|l| {
                div().debug_selector(move || lead_sel).absolute().left(u(self.lead_x)).top_0().h_full().flex().items_center().child(l)
            }))
            .child(title)
            .children(inline)
            // Each cell named after its row ("rule-0-col-1"), so a layout test reaches every column.
            .children(self.cols.into_iter().enumerate().map(|(k, (x, e))| {
                let cell = format!("{sel}-col-{k}");
                let room = xs.get(k + 1).map(|next| next - x - 12.);
                div().debug_selector(move || cell).absolute().left(u(x)).top_0().h_full().flex().items_center().when_some(room, |d, w| d.max_w(u(w)).overflow_hidden()).child(e)
            }))
            .when(!self.fill && inline_x.is_none(), |d| d.child(div().flex_1()))
            .child(
                div()
                    .debug_selector(move || right_sel)
                    .when(self.fill, |d| d.flex_1().min_w_0().justify_end())
                    .when(!self.fill, |d| d.flex_none())
                    .ml(u(12.))
                    .mr(u(if self.edge { 0.0 } else { ROW_PAD }))
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(u(10.))
                    .children(self.right)
                    .when(self.chevron, |d| d.child(centered(16., 16.).child(icon("chevron-right", 12., t.text2)))),
            )
    }
}

/// A plain settings row: label left, control right (COMPONENTS F).
pub fn line(id: impl Into<ElementId>, title: impl Into<SharedString>, control: impl IntoElement, last: bool) -> Row {
    row(id, title).right(control).last(last)
}

/// A settings row on an [`open_section`]: [`line`] laid flush on the page with a hairline under it.
pub fn open_line(id: impl Into<ElementId>, title: impl Into<SharedString>, control: impl IntoElement) -> Row {
    row(id, title).right(control).flush()
}

/// The source a workspace's setting comes from, only when it is not Main: "Overrides Main" as quiet
/// meta text with a Reset link that drops the override (604). An inherited row draws nothing.
pub fn source_tag(ws: impl Into<SharedString>, key: impl Into<SharedString>, cx: &mut App) -> Option<AnyElement> {
    let (ws, key): (SharedString, SharedString) = (ws.into(), key.into());
    if ui(cx).store.source(&ws, &key) != Source::Override {
        return None;
    }
    let (tag, reset) = (format!("ws-tag-{key}"), format!("ws-reset-{key}"));
    Some(
        div()
            .debug_selector(move || tag)
            .flex()
            .items_center()
            .gap(u(10.))
            .child(meta("Overrides Main", cx))
            .child(
                div()
                    .debug_selector(move || reset)
                    .child(Button::quiet_text(ElementId::Name(format!("reset-{ws}-{key}").into()), "Reset").on_click(move |_, w, cx| reset_value(&ws, &key, w, cx))),
            )
            .into_any_element(),
    )
}

type OnPick = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
type OnRow = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A select's inside: its padding each side, the gap before the chevron and the chevron's box.
const CHOICE_PAD: f32 = 10.0;
const CHOICE_GAP: f32 = 6.0;
const CHOICE_CHEVRON: f32 = 8.0;

/// COMPONENTS E "Select" that opens its options as a kit overlay menu (one open at a time; Escape,
/// arrows and Enter work; a click outside closes; focus returns). Without options it is a plain
/// select that does nothing, drawn without hover or pointer.
#[derive(IntoElement)]
pub struct Choice {
    id: SharedString,
    value: SharedString,
    options: Vec<SharedString>,
    lead: Option<AnyElement>,
    on_pick: Option<OnPick>,
    width: Option<f32>,
    /// A select that adds to a list ([`Choice::adds`]).
    adds: bool,
    /// A select of checked rows ([`Choice::checks`]): each option's check and what a flip does.
    checks: Option<(Vec<bool>, Rc<dyn Fn(usize, bool, &mut Window, &mut App)>)>,
    /// A star at the end of each checked row ([`Choice::stars`]): which are starred and what a star press does.
    stars: Option<(Vec<bool>, OnRow)>,
    /// The kit's control height (32) instead of a settings row's 28 ([`Choice::tall`]).
    tall: bool,
}

pub fn choice(id: impl Into<SharedString>, value: impl Into<SharedString>, options: &[&'static str]) -> Choice {
    choice_of(id, value, options.iter().map(|s| SharedString::from(*s)).collect())
}

/// A choice over options built at run time (platform words, clock times, the model list).
pub fn choice_of(id: impl Into<SharedString>, value: impl Into<SharedString>, options: Vec<SharedString>) -> Choice {
    Choice { id: id.into(), value: value.into(), options, lead: None, on_pick: None, width: None, adds: false, checks: None, stars: None, tall: false }
}

/// The room a [`Choice::width`] select of `w` with no lead leaves its value's words.
pub fn value_room(w: f32) -> f32 {
    w - 2. * CHOICE_PAD - CHOICE_GAP - CHOICE_CHEVRON
}

impl Choice {
    pub fn lead(mut self, e: impl IntoElement) -> Self {
        self.lead = Some(e.into_any_element());
        self
    }
    /// A fixed box for the select (603: the members' role dropdowns share one width, so the Owner
    /// label reserves the same column).
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }
    /// The kit's control height, 32 ([`nova_kit::controls::card::PILL_H`]): a select that stands alone on a page, not
    /// inside a settings row's 28.
    pub fn tall(mut self) -> Self {
        self.tall = true;
        self
    }
    pub fn on_pick(mut self, f: impl Fn(SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(f));
        self
    }
    /// A select that adds to a list (the Failover graph's last node): a dashed outline, a plus before its word in
    /// second text and no chevron; its menu lists what can be added and a pick adds it.
    pub fn adds(mut self) -> Self {
        self.adds = true;
        self
    }
    /// A select of checked rows ("Shown in the model menu"): its menu checks the rows in `checked`, a pick flips one
    /// and the menu stays open; `f(i, checked_now)`.
    pub fn checks(mut self, checked: Vec<bool>, f: impl Fn(usize, bool, &mut Window, &mut App) + 'static) -> Self {
        self.checks = Some((checked, Rc::new(f)));
        self
    }
    /// A star at the end of each [`Choice::checks`] row (owner Nov 25: star a favourite in the list or the dropdown);
    /// `f(i)` flips row `i`'s star and the menu stays open.
    pub fn stars(mut self, starred: Vec<bool>, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.stars = Some((starred, Rc::new(f)));
        self
    }
}

/// A choice bound to a setting: the workspace's value, written back on pick.
#[cfg(test)]
thread_local! {
    /// The settings keys a draw put a [`switch`] or [`setting`] on, so a test can ask whether each one reaches the core.
    pub(crate) static DRAWN_KEYS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Each row's second line a draw laid out (its handle, words and role), so a test can ask whether one was cut.
    pub(crate) static DRAWN_DETAILS: std::cell::RefCell<Vec<(String, String, Role)>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn setting(ws: impl Into<SharedString>, key: impl Into<SharedString>, cx: &mut App) -> Choice {
    let (ws, key): (SharedString, SharedString) = (ws.into(), key.into());
    #[cfg(test)]
    DRAWN_KEYS.with(|k| k.borrow_mut().push(key.to_string()));
    let v = ui(cx).store.get(&ws, &key).text();
    let options = ui(cx).options(&key);
    choice_of(format!("{ws}-{key}"), v, options).on_pick(move |v, w, cx| set_value(&ws, &key, Val::Text(v), w, cx))
}

/// A device-level choice (kept in Main).
pub fn app_setting(key: impl Into<SharedString>, cx: &mut App) -> Choice {
    setting(MAIN, key, cx)
}

impl RenderOnce for Choice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme().clone();
        let open = ui(cx).menu.as_ref() == Some(&self.id);
        let eid = ElementId::Name(format!("choice-{}", self.id).into());
        let hs = hover_state(eid.clone(), window, cx);
        let clickable = !self.options.is_empty();
        let h = if clickable { hover_mix(&hs, window, cx) } else { 0.0 };
        let slot = AnchorSlot::new();
        let probe = slot.probe();
        let (id, options, pick, checks, stars) = (self.id.clone(), self.options.clone(), self.on_pick.clone(), self.checks.clone(), self.stars.clone());
        let selected = options.iter().position(|o| *o == self.value);
        div()
            .id(eid)
            .relative()
            .flex_none()
            .h(u(if self.tall { nova_kit::controls::card::PILL_H } else { 28. }))
            .when_some(self.width, |d, w| d.w(u(w)))
            .pl(u(CHOICE_PAD))
            .pr(u(CHOICE_PAD))
            .gap(u(CHOICE_GAP))
            .flex()
            .items_center()
            .rounded(u(nova_kit::units::radius::BUTTON))
            .bg(mix(hsla(0., 0., 0., 0.), t.hover, if open { 1.0 } else { h }))
            .when(!self.adds, |d| {
                let (w, c, _) = nova_kit::controls::select_edge(open, &t);
                d.border(w).border_color(c)
            })
            .when(self.adds, |d| d.border(u(1.)).border_dashed().border_color(t.border_control))
            .when(clickable, |d| {
                d.cursor_pointer().on_hover(fade_listener(hs)).on_click(move |_, w, cx| {
                    if ui(cx).menu.as_ref() == Some(&id) {
                        overlays::close(w, cx);
                        return;
                    }
                    let Some(anchor) = slot.rect(cx) else { return };
                    if let Some((checked, toggle)) = &checks {
                        let rows = options.iter().cloned().zip(checked.iter().copied()).collect();
                        let mine = id.clone();
                        #[allow(clippy::type_complexity)] // one-off signature, an alias would not be reused
                        let on_close: Rc<dyn Fn(&mut Window, &mut App)> = Rc::new(move |w, cx| {
                            update(w, cx, |s| {
                                if s.menu.as_ref() == Some(&mine) {
                                    s.menu = None;
                                }
                            })
                        });
                        match &stars {
                            Some((starred, star)) => open_starred(format!("choice-menu-{id}"), anchor, rows, starred.clone(), toggle.clone(), star.clone(), on_close, w, cx),
                            None => crate::pages::home::ui::open_checklist(format!("choice-menu-{id}"), anchor, rows, options_width(&options), toggle.clone(), Some(on_close), w, cx),
                        }
                        let id = id.clone();
                        update(w, cx, |s| s.menu = Some(id));
                        return;
                    }
                    let items = options.iter().map(|o| (overlays::Lead::None, o.clone())).collect();
                    let (opts, pick) = (options.clone(), pick.clone());
                    #[allow(clippy::type_complexity)] // one-off signature, an alias would not be reused
                    let on_pick: Rc<dyn Fn(usize, &mut Window, &mut App)> = Rc::new(move |i, w, cx| {
                        if let (Some(f), Some(v)) = (&pick, opts.get(i)) {
                            f(v.clone(), w, cx);
                        }
                    });
                    let mine = id.clone();
                    #[allow(clippy::type_complexity)] // one-off signature, an alias would not be reused
                    let on_close: Rc<dyn Fn(&mut Window, &mut App)> = Rc::new(move |w, cx| {
                        update(w, cx, |s| {
                            if s.menu.as_ref() == Some(&mine) {
                                s.menu = None;
                            }
                        })
                    });
                    let width = options_width(&options);
                    open_options(format!("choice-menu-{id}"), anchor, items, selected, width, on_pick, Some(on_close), w, cx);
                    let id = id.clone();
                    update(w, cx, |s| s.menu = Some(id));
                })
            })
            .child(probe)
            .when(self.adds, |d| d.child(icon("plus", 12., t.text2)))
            .children(self.lead)
            .child({
                let sel = format!("choice-{}-value", self.id);
                label(self.value.clone(), Role::SECONDARY, if self.adds { t.text2 } else { t.text1 }).debug_selector(move || sel).when(self.width.is_some(), |d| d.flex_1().min_w_0())
            })
            .when(!self.adds, |d| d.child(centered(CHOICE_CHEVRON, CHOICE_CHEVRON).child(icon("chevron-down", 12., t.text1))))
    }
}

/// The star column's width over a checklist's rows.
const STAR_W: f32 = 24.0;

/// A checklist (home's `open_checklist`: its keys, checks and look) with a star over the end of each row; a star press
/// flips that row's star in place (`<id>-star<i>:<starred>`) and never its check.
#[allow(clippy::too_many_arguments)] // the checklist's own arguments plus the stars
fn open_starred(id: String, anchor: overlays::Rect, rows: Vec<(SharedString, bool)>, starred: Vec<bool>, on_toggle: Rc<dyn Fn(usize, bool, &mut Window, &mut App)>, on_star: OnRow, on_close: Rc<dyn Fn(&mut Window, &mut App)>, window: &mut Window, cx: &mut App) {
    use gpui::AppContext as _;
    use overlays::menu::{GLYPH, GLYPH_X, PAD, ROW_H};
    let names: Vec<SharedString> = rows.iter().map(|r| r.0.clone()).collect();
    let m = cx.new(|_| {
        let mut m = overlays::Menu::new(id.clone(), options_width(&names) + STAR_W, crate::pages::home::ui::checklist_entries(&rows));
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
                    if let Some(now) = menu.update(cx, |m, _| crate::pages::home::ui::flip_check(&mut m.entries, i)) {
                        toggle(i, now, w, cx);
                    }
                }));
            }
        }
    });
    let starred = Rc::new(std::cell::RefCell::new(starred));
    let (draw, keys) = (m.clone(), m);
    let o = overlays::Overlay::popover(id.clone(), anchor, overlays::Placement::MENU, move |window, cx| {
        let t = cx.theme().clone();
        let now = starred.borrow().clone();
        let stars: Vec<_> = now
            .into_iter()
            .enumerate()
            .map(|(i, on)| {
                let (starred, on_star) = (starred.clone(), on_star.clone());
                let sel = format!("{id}-star{i}:{on}");
                // The star's glyph sits where a hint ends, its box centred on it.
                div()
                    .id(ElementId::Name(format!("{id}-star{i}").into()))
                    .debug_selector(move || sel)
                    .absolute()
                    .top(u(PAD + i as f32 * ROW_H))
                    .right(u(PAD + GLYPH_X - (STAR_W - GLYPH) / 2.))
                    .w(u(STAR_W))
                    .h(u(ROW_H))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(move |_, w, cx| {
                        cx.stop_propagation();
                        if let Some(s) = starred.borrow_mut().get_mut(i) {
                            *s = !*s;
                        }
                        on_star(i, w, cx);
                        w.refresh();
                    })
                    .child(icon(if on { "star-filled" } else { "star" }, 12., if on { t.text1 } else { t.text3 }))
            })
            .collect();
        div().relative().child(overlays::menu::render(&draw, window, cx)).children(stars).into_any_element()
    })
    .on_key(move |ev, window, cx| overlays::menu::handle_key(&keys, ev, window, cx))
    .on_close(move |w, cx| on_close(w, cx));
    overlays::open(o, window, cx);
}

/// A switch bound to a setting in `ws`; it follows the store when a write or a reset moves the value.
pub fn switch(ws: impl Into<SharedString>, key: impl Into<SharedString>, cx: &mut App) -> Toggle {
    let (ws, key): (SharedString, SharedString) = (ws.into(), key.into());
    #[cfg(test)]
    DRAWN_KEYS.with(|k| k.borrow_mut().push(key.to_string()));
    let s = &ui(cx).store;
    let on = s.get(&ws, &key).on();
    Toggle::new(ElementId::Name(format!("sw-{ws}-{key}").into()), on)
        .on_change(move |on, w, cx| set_value(&ws, &key, Val::On(on), w, cx))
}

/// A device-level switch.
pub fn app_switch(key: impl Into<SharedString>, cx: &mut App) -> Toggle {
    switch(MAIN, key, cx)
}

/// A selectable card tile (skills, tools, plugins, voices): the card radius, no fill, 0.5 outline;
/// selected = 1 px strong outline; hover fill.
pub fn tile(id: impl Into<ElementId>, selected: bool, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    tile_as(id, selected, true, window, cx)
}

/// A tile that is clickable only when `live` (a tool not attached yet is acted on through its own
/// button, so the tile itself draws without hover or pointer).
pub fn tile_as(id: impl Into<ElementId>, selected: bool, live: bool, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let t = cx.theme().clone();
    let id = id.into();
    let hs = hover_state(id.clone(), window, cx);
    let h = if live { hover_mix(&hs, window, cx) } else { 0.0 };
    div()
        .id(id)
        .relative()
        .rounded(u(nova_kit::units::radius::CARD))
        .bg(t.hover.opacity(h * 0.6))
        .border(u(if selected { 1. } else { 0.5 }))
        .border_color(if selected { t.border_strong } else { t.border_card })
        .when(live, |d| d.cursor_pointer().on_hover(fade_listener(hs)))
}

/// A table header row (COMPONENTS F "Table"): 32 tall, labels 11.5 text-3 at fixed x.
pub fn table_head(cols: &[(f32, &'static str)], cx: &App) -> Div {
    let t = cx.theme();
    let mut d = div().relative().h(u(33.)).border_b(u(1.)).border_color(t.hairline);
    for (x, s) in cols {
        let cell = format!("table-head-{}", s.to_lowercase().replace(' ', "-"));
        d = d.child(div().absolute().left(u(*x)).top_0().h_full().flex().items_center().child(label(*s, Role::CAPTION, t.text3).debug_selector(move || cell)));
    }
    d
}

/// How wide `s` draws in `role`, for a layout that must know before it is laid out (whether a table's columns fit).
pub fn text_w(s: &str, role: Role, window: &Window) -> f32 {
    use nova_kit::typeface::{scaled, ui_features, MONO, UI};
    if s.is_empty() {
        return 0.0;
    }
    // 827: the shaped width is in zoomed pixels; the callers compare it to card widths in CSS px.
    let font = gpui::Font { family: (if role.mono { MONO } else { UI }).into(), features: ui_features(), fallbacks: None, weight: role.weight, style: gpui::FontStyle::Normal };
    let run = gpui::TextRun { len: s.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None, font_size: None };
    let shaped = window.text_system().shape_line(s.to_string().into(), u(scaled(role.size)), &[run], None);
    f32::from(shaped.width) / nova_kit::units::zoom()
}

/// Key caps for a shortcut: each key in a hairline box, mono 11 text-3.
pub fn keys(caps: &[SharedString], cx: &App) -> Div {
    let t = cx.theme();
    let mut d = div().flex().items_center().gap(u(4.));
    for k in caps {
        d = d.child(
            div()
                .h(u(18.))
                .min_w(u(18.))
                .px(u(sp_3))
                .flex()
                .items_center()
                .justify_center()
                .rounded(u(nova_kit::units::radius::CHIP))
                .border(nova_kit::units::hair(0.5))
                .border_color(t.border_card)
                .child(label(k.clone(), Role::META, t.text3)),
        );
    }
    d
}

#[cfg(test)]
mod tests {
    use gpui::{div, px, Context, IntoElement, ParentElement, Render, Styled, TestAppContext, Window};

    use super::*;

    /// Review 7 (owner, Nov 20 2026): "font weight ... must not be loud". A settings row's label is read to scan, so it
    /// scans at the UI weight, 420 since Max's walk (Nov 22 2026: "everything reads bold"; it was 600, then 500), the
    /// row role the sidebar uses.
    #[test]
    fn a_settings_row_label_scans_at_the_ui_weight() {
        // Contract change (walk-r2 lane R, owner Nov 27 "look at how well Reason Machines does font hierarchies"):
        // Reason's Settings row is 13 / 400 over a 13 / 400 description (was the 14 / 420 row role over 12).
        // Contract change (owner, walk Nov 29 16:22: "Settings is okay, but I'd like it a little bit bigger"): the label
        // steps up to the 14 / 400 body size; its description keeps Reason's 13 / 400, one step under it.
        // Owner, walk Nov 29 17:13: "Settings, I can't really tell if it got bigger": the label rose to 15, its
        // description to the 14 body size, still one step under it.
        const REASON_ROW: (f32, gpui::FontWeight) = (14.0, gpui::FontWeight::NORMAL);
        assert_eq!((ROW_LABEL.size, ROW_LABEL.weight), (15.0, gpui::FontWeight::NORMAL), "a row label is at the body weight, not a name");
        assert_eq!((ROW_DETAIL.size, ROW_DETAIL.weight), REASON_ROW, "its description reads one step under the label");
        assert_eq!(row("r", "Theme").title_role, ROW_LABEL, "a plain row takes it");
    }

    /// Review 7 (owner, Nov 20 2026): one logo fill. A vendor whose mark is a `brand-` file (Discord, Sentry, Stripe,
    /// Supabase) takes the same gradient as the vendors with a `logo-` file; Discord drew in ink beside filled rows.
    #[test]
    fn a_vendor_mark_without_a_logo_file_takes_the_logo_fill() {
        use nova_kit::theme::Theme;
        let icons = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons");
        let mut vendors = 0;
        for e in std::fs::read_dir(&icons).unwrap().flatten() {
            let f = e.file_name().to_string_lossy().into_owned();
            let Some(name) = f.strip_prefix("brand-").and_then(|n| n.strip_suffix(".svg")) else { continue };
            for t in [Theme::light(), Theme::dark()] {
                if matches!(name, "apple" | "windows") {
                    assert_eq!(maker_fill(name, &t), None, "{name} is a device glyph, in ink");
                } else {
                    vendors += 1;
                    assert_eq!(maker_fill(name, &t), Some(nova_kit::logos::fill(t.mode)), "{name}");
                }
            }
        }
        assert!(vendors >= 2, "the scan found vendor marks ({vendors})");
    }

    struct Probe;

    /// The probe frame's inset.
    const PROBE_PAD: f32 = 40.;

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().p(px(PROBE_PAD)).w(px(400.)).child(
                card(cx).child(row("probe-two", "Ollama").sub("http://localhost:11434/v1")).child(row("probe-one", "Single line")),
            )
        }
    }

    /// The two-line card rule (ticket 506): a `.sub` row leaves `card::DETAIL_GAP` between the
    /// title and the detail and stands `card::TWO_LINE_ROW_H` tall; a one-line row keeps 44.
    #[gpui::test]
    fn a_two_line_row_leaves_its_detail_gap_and_stands_taller(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Probe);
        cx.run_until_parked();
        let b = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"));
        // Contract change (owner, walk Nov 29 17:13: "Settings, I can't really tell if it got bigger"; "more room per row"):
        // the one-line row is ONE_LINE_H (52, was 44).
        assert_eq!(b(cx, "probe-two").size.height, px(ONE_LINE_H + 4.), "two-line rows stand one grid step taller");
        assert_eq!(b(cx, "probe-one").size.height, px(ONE_LINE_H), "the one-line row keeps its height");
        assert_eq!(b(cx, "probe-two-detail").top() - b(cx, "probe-two-title").bottom(), px(card::DETAIL_GAP), "the detail on the fixed gap");
    }

    /// Owner, walk Nov 29 ("Settings is okay, but I'd like it a little bit bigger"): rows rose to 52 and their words to
    /// 15 over 14. A two-line row keeps a grid step of air above and under its two lines at every text size, so at Large
    /// one row's ink never reaches the next (text_size_safe found 610's model rows touching at 720).
    #[gpui::test]
    fn a_two_line_row_keeps_air_round_its_lines_at_every_text_size(cx: &mut TestAppContext) {
        use nova_kit::typeface::TextSize;
        cx.update(nova_kit::theme::init);
        for size in [TextSize::Default, TextSize::Large] {
            cx.update(|cx| nova_kit::theme::set_text_size(size, cx));
            let (_v, vcx) = cx.add_window_view(|_, _| Probe);
            vcx.run_until_parked();
            let mut b = |s: &'static str| vcx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"));
            let (row, title, detail) = (b("probe-two"), b("probe-two-title"), b("probe-two-detail"));
            let (above, under) = (f32::from(title.top() - row.top()), f32::from(row.bottom() - detail.bottom()));
            assert!(above >= nova_kit::units::sp_2 - 0.5 && under >= nova_kit::units::sp_2 - 0.5, "{size:?}: {above} above, {under} under");
            if size == TextSize::Default {
                assert_eq!(row.size.height, px(ONE_LINE_H + 4.), "control: Default keeps its height");
            }
        }
        cx.update(|cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    }

    struct TableProbe;

    impl Render for TableProbe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let switch = div().debug_selector(|| "probe-col-switch".into()).w(px(36.)).h(px(20.));
            let long = "Weekdays at 8:00 AM, again at noon, and every hour after that until the evening";
            div().p(px(PROBE_PAD)).w(px(600.)).child(card(cx).child(row("probe-col", "Morning brief").detail_at(DETAIL_X, long).right(switch)))
        }
    }

    /// Reviews 6 and 7 (owner, Nov 20 2026: "fewer grey second lines", "a list can be a table view"): a row whose
    /// detail sits at a column stands one line high, the detail starts at the column on the title's line, and a long
    /// one ends before the row's controls.
    #[gpui::test]
    fn a_detail_at_a_column_keeps_the_row_one_line_and_ends_before_its_controls(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| TableProbe);
        cx.run_until_parked();
        let b = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"));
        let (r, title, detail, clip, switch) = (b(cx, "probe-col"), b(cx, "probe-col-title"), b(cx, "probe-col-detail"), b(cx, "probe-col-detail-clip"), b(cx, "probe-col-switch"));
        // Contract change (owner, walk Nov 29 17:13: "Settings, I can't really tell if it got bigger"; "more room per row"):
        // the one-line row is ONE_LINE_H (52, was 44).
        assert_eq!(r.size.height, px(ONE_LINE_H), "one line high");
        assert!((detail.left() - (r.left() + px(DETAIL_X))).abs() < px(0.5), "the detail at the column: {detail:?} {r:?}");
        assert!((detail.center().y - title.center().y).abs() < px(1.), "on the title's line: {detail:?} {title:?}");
        assert!(title.right() <= r.left() + px(DETAIL_X - 12.) + px(0.5), "the title ends 12 before the column: {title:?}");
        assert!(clip.right() <= switch.left() - px(12.) + px(0.5), "a long detail ends before the controls: {clip:?} {switch:?}");
    }

    struct GroupProbe;

    impl Render for GroupProbe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().p(px(PROBE_PAD)).w(px(600.)).child(
                open_section("Group", None, cx).child(row("group-two", "Ollama").sub("http://localhost:11434/v1").flush()).child(row("group-one", "Single line").flush()),
            )
        }
    }

    /// Nov 27 walk (reason-ref/09-settings, "match it thing for thing"): a two-line row in a group card had 5 above and
    /// under its two lines, tight against its neighbours. It keeps Reason's 8 at least, on the 4 grid; a one-line row
    /// keeps its 44, and a two-line row outside a group card keeps the kit's 48.
    #[gpui::test]
    fn a_two_line_row_in_a_group_card_has_reasons_room(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| GroupProbe);
        cx.run_until_parked();
        let b = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"));
        let (two, title, detail) = (b(cx, "group-two"), b(cx, "group-two-title"), b(cx, "group-two-detail"));
        let (one, one_title) = (b(cx, "group-one"), b(cx, "group-one-title"));
        let (above, under) = (f32::from(title.top() - two.top()), f32::from(two.bottom() - detail.bottom()));
        let one_air = f32::from(one_title.top() - one.top());
        // Reason's rows keep nearly the same air round two lines as round one; ours had 5 against the one-line 13.
        assert!(above >= one_air - 4. && under >= one_air - 4., "two lines keep near the one-line row's {one_air}: {above} above, {under} under");
        assert_eq!(f32::from(two.size.height) % 4., 0., "on the 4 grid");
        // Contract change (owner, walk Nov 29 17:13: "Settings, I can't really tell if it got bigger"; "more room per row"):
        // the one-line row is ONE_LINE_H (52, was 44).
        assert_eq!(b(cx, "group-one").size.height, px(ONE_LINE_H), "the one-line row keeps its height");
    }

    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let l = |c: Hsla| {
            let c = c.to_rgb();
            let f = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
        };
        let (x, y) = (l(a), l(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Nov 27 walk (reason-ref/09-settings: the rows sit on a quiet card that reads against the page): the group card
    /// takes a kit surface that stands off the page in both modes, a row's hover still reads on it, and the text on it
    /// keeps its contrast.
    #[test]
    fn the_group_card_fill_and_its_hover_read_in_both_modes() {
        for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
            let (fill, hover) = (group_fill(&t), group_hover(&t));
            assert!(contrast(fill, t.bg) >= 1.03, "{:?}: the card stands off the page ({:.3}:1)", t.mode, contrast(fill, t.bg));
            assert!(contrast(hover, fill) >= 1.03, "{:?}: a hover reads on the card ({:.3}:1)", t.mode, contrast(hover, fill));
            assert_eq!(wash(false, true, 1.0, &t), hover, "{:?}: a grouped row washes to the card's hover", t.mode);
            assert_eq!(wash(false, false, 1.0, &t), t.hover, "{:?}: control: a row on the page keeps the page's hover", t.mode);
            for (name, ink, floor) in [("text1", t.text1, 7.0), ("text2", t.text2, 4.5), ("text3", t.text3, 3.0)] {
                assert!(contrast(ink, fill) >= floor, "{:?}: {name} on the card is {:.2}:1", t.mode, contrast(ink, fill));
            }
        }
    }

    /// 827: the shots shape text at zoom 2; callers compare `text_w` to card widths in CSS px,
    /// so the answer must not move with the zoom.
    #[gpui::test]
    fn text_w_returns_css_px_under_zoom(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Probe);
        let m = |cx: &mut gpui::VisualTestContext| cx.update(|window, _| text_w("llama-3.2-vision", Role::SECONDARY, window));
        nova_kit::units::set_zoom(1.0);
        let at_1 = m(cx);
        nova_kit::units::set_zoom(2.0);
        let at_2 = m(cx);
        nova_kit::units::set_zoom(1.0);
        assert!((at_1 - at_2).abs() < 0.5, "css px under zoom: {at_1} at 1x, {at_2} at 2x");
    }
}
