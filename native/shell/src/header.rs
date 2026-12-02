//! The top bar (Good Company BRAND 10 and 16): 56 tall on the page's own ground, no rule under it; the room's name in
//! the centre, in a 36 pill (kind icon, then the name 14 / 500, Reason's pill name); the left stays empty while the sidebar is open; a
//! right slot ending 20 from the window edge on macOS and 150 on Windows, where
//! the caption buttons sit. The header is the window's drag area; controls over it occlude it so
//! they stay clickable.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, Div, FocusHandle, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, WindowControlArea};
use nova_kit::controls::focus::KeyRing;
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::units::HEADER_H;
use nova_kit::{u, ActiveTheme};

use crate::chrome::{caption_buttons, Chrome};

pub enum HeaderTitle {
    Plain(SharedString),
    /// "#nova-pricing": a channel's name on the bar's left as a session's is, the hash against it (owner, Nov 28 22:23).
    Channel(SharedString),
    /// Parent 15/400 text-3, chevron-right 10 text-3, current 15/500 text-1.
    Breadcrumb(SharedString, SharedString),
    /// A breadcrumb whose parent is a link back to `Route` ("Automations >" to the list, a run log
    /// back to its detail, "Factory /" to the board).
    BreadcrumbBack(SharedString, SharedString, crate::Route),
    /// A title the page draws itself (Factory's "Factory / Pricing editor" with a clickable parent;
    /// its clickable parts occlude the drag area themselves).
    Custom(AnyElement),
    /// A room with its kind's icon in the pill (BRAND 10: `laptop`, `cloud`, `chat`). `within` is the width of the
    /// chat column when a pane stands beside it: the name centres over that column, clear of the pane's tabs.
    /// `sub` is the quiet second part of the pill (the channel a coding thread belongs to).
    /// `tile`: a coding thread's project tile, drawn in place of `icon` (plan section 14).
    Room { icon: &'static str, name: SharedString, sub: Option<SharedString>, within: Option<f32>, tile: Option<nova_kit::project_tile::ProjectTile> },
    /// A coding session's title as Reason draws it: plain words on the bar's left, its mark
    /// first, no pill. `within` keeps it inside the chat column when a pane stands beside it.
    Session { icon: &'static str, name: SharedString, sub: Option<SharedString>, within: Option<f32>, tile: Option<nova_kit::project_tile::ProjectTile> },
}

/// The breadcrumb's back link's keyboard focus: one handle, so the app (and a test, a staged shot) can tell when the
/// link has it.
struct BackLink(FocusHandle);
impl gpui::Global for BackLink {}

pub fn back_link(cx: &mut App) -> FocusHandle {
    if let Some(l) = cx.try_global::<BackLink>() {
        return l.0.clone();
    }
    let h = cx.focus_handle().tab_stop(true);
    cx.set_global(BackLink(h.clone()));
    h
}

/// The header title's role: Reason's name in the top-bar pill, 14 / 500 (demo.reasonmachines.com, Nov 27 2026; was
/// the 17 / 500 screen title). A breadcrumb's parent is its regular weight.
pub const TITLE: Role = Role::NAME;
/// The name pill in the centre of the top bar (BRAND 16): 36 tall, 16 of padding, the kind icon 18 then 10.
pub const NAME_PILL_H: f32 = 36.0;

fn name_pill(icon_name: Option<&'static str>, name: SharedString, t: &nova_kit::Theme) -> AnyElement {
    room_pill(icon_name, None, name, None, t)
}

/// The pill's lead glyph, and a project tile drawn the same size in its place.
pub const PILL_GLYPH: f32 = 20.0;

/// The pill's height: [`NAME_PILL_H`], or more when a larger text size makes the name's line and its ink overhang
/// taller than that, so the name's clip stays inside the pill (Large clips nothing).
pub fn pill_h() -> f32 {
    NAME_PILL_H.max(nova_kit::typeface::line_px(TITLE) + 2. * nova_kit::typeface::INK_OVERHANG)
}

fn room_pill(icon_name: Option<&'static str>, tile: Option<nova_kit::project_tile::ProjectTile>, name: SharedString, sub: Option<SharedString>, t: &nova_kit::Theme) -> AnyElement {
    div()
        .debug_selector(|| "header-name-pill".into())
        .flex()
        .items_center()
        .gap(u(8.))
        .h(u(pill_h()))
        .pl(u(if icon_name.is_some() { 10. } else { 16. }))
        .pr(u(16.))
        .min_w_0()
        .rounded_full()
        // The brand's top pill is one hairline on the page's ground, no fill (good-company.html `.tpill`).
        .border(u(1.))
        .border_color(t.border_control)
        .children(match tile {
            Some(tile) => Some(nova_kit::project_tile::tile("header-tile", &tile, PILL_GLYPH).into_any_element()),
            None => icon_name.map(|n| icon(n, PILL_GLYPH, t.text1).into_any_element()),
        })
        // A long name ends in an ellipsis, cut sideways only: the label clipped its own 17 px line box, which took
        // the tail off every g, p and y in the pill.
        .child(nova_kit::typeface::clip_line(label(name, TITLE, t.text1), 0.).w_auto().flex_shrink(1.).min_w_0().debug_selector(|| "header-name-clip".into()))
        .children(sub.map(|s| nova_kit::typeface::parted(s, PARENT, t.text3).flex_none()))
        .into_any_element()
}
const PARENT: Role = Role { weight: gpui::FontWeight::NORMAL, ..TITLE };
/// Reason's session title in the bar: 14 / 400 (NOTES.md, "Thread header title").
pub const SESSION_TITLE: Role = PARENT;
/// The session title's lead mark: Reason's place glyph is 16.
pub const SESSION_GLYPH: f32 = 16.0;

pub fn session_title(icon_name: Option<&'static str>, tile: Option<nova_kit::project_tile::ProjectTile>, name: SharedString, sub: Option<SharedString>, within: Option<f32>, t: &nova_kit::Theme) -> AnyElement {
    div()
        .debug_selector(|| "header-session-title".into())
        .flex()
        .items_center()
        .gap(u(8.))
        .min_w_0()
        .when_some(within, |d, w| d.max_w(u(w - 40.)))
        .children(match tile {
            Some(tile) => Some(nova_kit::project_tile::tile("header-tile", &tile, SESSION_GLYPH).into_any_element()),
            None => icon_name.map(|n| icon(n, SESSION_GLYPH, t.text2).into_any_element()),
        })
        .child(nova_kit::typeface::clip_line(label(name, SESSION_TITLE, t.text1), 0.).w_auto().flex_shrink(1.).min_w_0().debug_selector(|| "header-name-clip".into()))
        .children(sub.map(|s| nova_kit::typeface::parted(s, SESSION_TITLE, t.text3).flex_none()))
        .into_any_element()
}

thread_local! {
    /// The title's fade since it last changed in place (New becoming its thread), on PAGE.
    static TITLE_FADE: std::cell::Cell<Option<nova_kit::motion::Transition>> = const { std::cell::Cell::new(None) };
}

/// The page's title changes in place (Fable decision, Nov 23: New's title pill cross-fades to the thread's on PAGE).
pub fn fade_title() {
    TITLE_FADE.with(|f| f.set(Some(nova_kit::motion::Transition::start(nova_kit::motion::ease::PAGE))));
}

/// How far the title's fade has come (1: at rest).
pub fn title_fade() -> f32 {
    TITLE_FADE.with(|f| f.get()).map_or(1.0, |tr| tr.progress())
}

/// The room a page's own title (`HeaderTitle::Custom`) has in the top bar of a window `window_w` wide: the bar beside
/// the sidebar, less where its row starts (clear of the sidebar button and Back and Forward while the sidebar is shut),
/// the window's controls at its right and the gap before the right slot.
pub fn custom_title_room(window_w: f32, chrome: Chrome) -> f32 {
    let shut = nova_kit::units::sidebar_shut();
    let main = window_w - nova_kit::units::sidebar_w() - if shut { 0. } else { 1. };
    let start = match shut {
        true => crate::sidebar_button_x(chrome == Chrome::Mac) + crate::SIDEBAR_BUTTON + 12. + crate::sidebar::HISTORY_W + 12.,
        false => 20.,
    };
    main - start - chrome.header_right_inset() - 12.
}

pub fn header(title: HeaderTitle, right: Option<AnyElement>, chrome: Chrome, window: &mut Window, cx: &mut App) -> Div {
    cx.set_global(crate::chrome::ActiveChrome(chrome));
    let t = cx.theme().clone();
    // A page that draws its own title (a toolbar such as Mission Control's) keeps it on the left; a room's name centres.
    let custom = matches!(title, HeaderTitle::Custom(_) | HeaderTitle::Room { within: Some(_), .. } | HeaderTitle::Session { .. } | HeaderTitle::Channel(_));
    let title_el: AnyElement = match title {
        HeaderTitle::Session { icon: i, name, sub, within, tile } => session_title(Some(i), tile, name, sub, within, &t),
        HeaderTitle::Room { icon: i, name, sub, within: None, tile } => room_pill(Some(i), tile, name, sub, &t),
        // The bar starts 20 in from the column's edge: 20 less each side keeps the pill on the column's centre.
        HeaderTitle::Room { icon: i, name, sub, within: Some(w), tile } => {
            div().debug_selector(|| "header-room-column".into()).w(u(w - 40.)).min_w_0().flex().justify_center().child(room_pill(Some(i), tile, name, sub, &t)).into_any_element()
        }
        HeaderTitle::Plain(s) => name_pill(None, s, &t),
        HeaderTitle::Channel(s) => session_title(None, None, nova_kit::typeface::channel_name(&s).into(), None, None, &t),
        HeaderTitle::Breadcrumb(parent, current) => div()
            .flex()
            .items_center()
            .gap(u(6.))
            .child(label(parent, PARENT, t.text3))
            .child(icon("chevron-right", 12., t.text3))
            .child(label(current, TITLE, t.text1))
            .into_any_element(),
        HeaderTitle::BreadcrumbBack(parent, current, back) => {
            let hs = nova_kit::controls::hover_state("header-crumb-back", window, cx);
            let h = nova_kit::controls::hover_mix(&hs, window, cx);
            div()
                .flex()
                .items_center()
                .gap(u(6.))
                .child(
                    // A tab stop with the kit's focus ring; Enter follows it (#613: a page shown alone is left from the keyboard).
                    // The header's fill and 4 px each side (2 above and below), kept out of the text's place, so the ring is
                    // a band around the word, clear of its descenders, not a fill under it.
                    div()
                        .id("header-crumb-back")
                        .debug_selector(|| "header-crumb-back".into())
                        .map(|d| KeyRing::new(&"header-crumb-back".into(), Some(back_link(cx)), window, cx).on(d, nova_kit::units::radius::ROW, gpui::px(0.), &t))
                        .bg(t.bg)
                        .px(u(4.))
                        .mx(u(-4.))
                        .py(u(2.))
                        .rounded(u(nova_kit::units::radius::ROW))
                        .occlude()
                        .cursor_pointer()
                        .on_hover(nova_kit::controls::fade_listener(hs))
                        .on_click(move |_, window, cx| crate::navigate(back.clone(), window, cx))
                        .child(label(parent, PARENT, nova_kit::controls::mix(t.text3, t.text1, h))),
                )
                .child(icon("chevron-right", 12., t.text3))
                .child(label(current, TITLE, t.text1))
                .into_any_element()
        }
        HeaderTitle::Custom(e) => e,
    };
    let mut title_el = Some(title_el);
    // How shut the sidebar is drawn (0 open, 1 shut). The frame draws the sidebar button in one place; shut, the title
    // starts clear of it, and that room opens with the slide, so the title moves with the sidebar's edge.
    let room = 1.0 - nova_kit::units::sidebar_drawn();
    let clear = crate::sidebar_button_x(chrome == Chrome::Mac) + crate::SIDEBAR_BUTTON + 12.;
    div()
        .relative()
        .size_full()
        .bg(t.bg)
        .child(crate::chrome::title_strip(div().id("header-drag").absolute().left_0().top_0().size_full().window_control_area(WindowControlArea::Drag), cx))
        // One row of three: an equal flexible column each side and the room's name between them, so the name is
        // centred while there is room and gives way with an ellipsis, never running under the right slot (a 120-character
        // title stays on one line; owner, Nov 6). A page's own toolbar title (Custom) takes the left column instead.
        .child(
            div()
                .absolute()
                // Closed, the sidebar's button sits here, clear of the Mac's window buttons.
                .left(u(20. + (clear - 20.) * room))
                .right(u(chrome.header_right_inset()))
                .top_0()
                .h(u(HEADER_H))
                .flex()
                .items_center()
                .gap(u(12.))
                .when(room > 0.0, |d| {
                    // Reason's focus mode keeps Back and Forward in the top bar, after the frame's one
                    // sidebar button (lane M2): the row starts clear of it, so they never sit under it. Their room opens
                    // and closes with the slide, as the button's does, so the title never jumps.
                    let h = cx.try_global::<crate::History>().cloned().unwrap_or_default();
                    let hover = t.hover;
                    d.child(
                        div()
                            .debug_selector(|| "header-history".into())
                            .flex_none()
                            .w(u(crate::sidebar::HISTORY_W * room))
                            .mr(u(-12. * (1. - room)))
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .gap(u(crate::sidebar::HISTORY_W - 2. * crate::sidebar::HISTORY_BOX))
                            .child(crate::sidebar::history_button("header-back", "chevron-left", "Back", h.back, hover, &t))
                            .child(crate::sidebar::history_button("header-forward", "chevron-right", "Forward", h.forward, hover, &t)),
                    )
                })
                // 6 px left of the title's edge (padded back), so a focus ring on its first word is not clipped.
                .child(
                    div().flex_1().flex_basis(gpui::px(0.)).min_w_0().h_full().ml(u(-6.)).pl(u(6.)).overflow_hidden().flex().items_center().when(custom, |d| {
                        d.debug_selector(|| "header-title".into()).child(title_el.take().unwrap_or_else(|| div().into_any_element()))
                    }),
                )
                .children(title_el.take().map(|e| {
                    let fade = TITLE_FADE.with(|f| f.get()).map_or(1.0, |tr| tr.tick(window, cx));
                    div().flex_shrink(1.).min_w_0().overflow_hidden().flex().items_center().occlude().debug_selector(|| "header-title".into()).opacity(fade).child(e)
                }))
                .child(
                    div().flex_1().flex_basis(gpui::px(0.)).when(custom, |d| d.flex_none()).h_full().flex().items_center().justify_end().children(
                        right.map(|r| div().flex_none().h(u(HEADER_H)).flex().items_center().occlude().debug_selector(|| "header-right".into()).child(r)),
                    ),
                ),
        )
        .when(chrome == Chrome::Win, |d| {
            d.child(div().absolute().right_0().top_0().occlude().child(caption_buttons(window, cx)))
        })
}

#[cfg(test)]
mod tests {
    /// Good Company BRAND 5 and 16 (lighter): the room's name sits at 500 in a 36 pill in the
    /// centre, and no rule runs under the top bar. Contract change: the name is Reason's 14 / 500 pill
    /// name, the kit's name role (was the 17 / 22 screen title).
    #[test]
    fn the_name_is_14_500_in_a_centred_pill_on_one_ground() {
        assert_eq!(super::TITLE, nova_kit::typeface::Role::NAME);
        // Contract change: Reason's top-bar name, 14 / 500 (was 17 / 500).
        assert_eq!((super::TITLE.size, super::TITLE.weight), (14.0, gpui::FontWeight::MEDIUM));
        assert_eq!(super::NAME_PILL_H, 36.0);
        let src = include_str!("header.rs");
        let body = &src[..src.find("#[cfg(test)]").unwrap_or(src.len())];
        assert!(!body.contains(".border_b("), "no line under the header: one ground with the page");
        assert_eq!(body.matches(".flex_1().flex_basis(gpui::px(0.))").count(), 2, "an equal column each side centres the name");
    }

    /// As Reason draws it, a coding session's title is plain words on the bar's left at 14 / 400, its mark 16
    /// first, with no pill around it.
    #[test]
    fn a_session_title_is_plain_words_on_the_left() {
        assert_eq!((super::SESSION_TITLE.size, super::SESSION_TITLE.weight), (14.0, gpui::FontWeight::NORMAL));
        assert_eq!(super::SESSION_GLYPH, 16.0);
        let src = include_str!("header.rs");
        let f = &src[src.find("fn session_title").unwrap()..];
        let f = &f[..f.find("\n}\n").unwrap()];
        assert!(!f.contains(".border(") && !f.contains("rounded_full"), "no pill around a session's title");
        assert!(src.contains("| HeaderTitle::Session { .. } |"), "a session's title takes the bar's left column");
    }

    /// Owner, Nov 28 22:23 (shot 07): a channel's title is a session's, on the bar's left, "#name" with no space.
    #[test]
    fn a_channel_title_sits_left_as_a_sessions_does() {
        let src = include_str!("header.rs");
        assert!(src.contains("| HeaderTitle::Channel(_));"), "a channel's title takes the bar's left column");
        assert!(src.contains("HeaderTitle::Channel(s) => session_title(None, None, nova_kit::typeface::channel_name(&s)"));
    }
}
