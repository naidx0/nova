//! Placement helpers and the small pieces every surface shares: the sub-toolbar, code rows, the
//! pane tab and a few text roles measured on 201-216.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, Div, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_3, sp_4};

use super::tokens::SurfaceTokens;

/// The pane sub-toolbar (its hairline is the last pixel).
const SUB_TOOLBAR_H: f32 = 40.0;
/// The sub-toolbar's right slot: the bar without its hairline.
const SUB_TOOLBAR_RIGHT_H: f32 = 39.0;
/// A pane tab.
pub const PANE_TAB_H: f32 = 30.0;
/// A pane tab's corner radius.
pub const PANE_TAB_R: f32 = 6.0;
const PANE_TAB_ICON: f32 = 16.0;
/// A code row.
const CODE_ROW_H: f32 = 22.0;

/// A box placed by its top-left corner (CSS px) in its positioned parent.
pub fn at(x: f32, y: f32) -> Div {
    div().absolute().left(u(x)).top(u(y))
}

/// A row `h` tall whose children are centred vertically on `cy`.
pub fn crow(x: f32, cy: f32, h: f32) -> Div {
    at(x, cy - h / 2.0).h(u(h)).flex().flex_row().items_center()
}

pub const fn role(size: f32, weight: FontWeight, mono: bool) -> Role {
    Role { size, weight, mono }
}

/// Rows, labels and paths: 14/400.
pub const TEXT14: Role = role(14.0, FontWeight::NORMAL, false);
pub const TEXT13: Role = role(13.0, FontWeight::NORMAL, false);
pub const TEXT12: Role = role(12.0, FontWeight::NORMAL, false);
pub const MONO13: Role = role(13.0, FontWeight::NORMAL, true);
pub const MONO12: Role = role(12.0, FontWeight::NORMAL, true);

/// COMPONENTS G "Pane sub-toolbar": 40 tall plus a hairline, the pane fill; file-type icon 14
/// text-2 at 16, path 14 text-1 at 37; the right slot ends 12 from the pane edge.
pub fn sub_toolbar(glyph: &'static str, path: impl Into<SharedString>, right: Option<AnyElement>, cx: &App) -> Div {
    let t = cx.theme();
    let s = SurfaceTokens::for_theme(&t);
    div()
        .flex_none()
        .relative()
        .w_full()
        .h(u(SUB_TOOLBAR_H))
        .bg(s.pane)
        .border_b(u(1.))
        .border_color(t.hairline)
        // One row between the pane's edges (walk r4: at Large in a narrow pane the right slot ran past the pane's left
        // edge): the path and the right slot's words give way with an ellipsis, never the pane's edge.
        .child(
            div()
                .absolute()
                .left(u(16.))
                .right(u(17.))
                .top_0()
                .h(u(SUB_TOOLBAR_RIGHT_H))
                .flex()
                .items_center()
                .gap(u(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .child(icon(glyph, 14., t.text2).flex_none())
                        .child(label(path.into(), role(13.5, FontWeight::NORMAL, false), t.text2).ml(u(sp_4)).min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis()),
                )
                .children(right.map(|r| div().flex_shrink(1.).min_w_0().flex().items_center().justify_end().gap(u(8.)).child(r))),
        )
}

/// A pane tab's drawn width, as [`pane_tab`] lays it out with or without its name.
/// Max, 17:39 walk (08: "cramped while there is room"): a tab's sides stand the kit's 8 in (6 before), and the tabs
/// 6 apart (4 before).
pub const PANE_TAB_PAD: f32 = sp_4;
pub const PANE_TABS_GAP: f32 = sp_3;
/// The More menu: wide enough for an icon and "Terminal" with air (09: a tight menu).
pub const PANE_MORE_W: f32 = 200.0;

pub fn pane_tab_w(text: &str, count: Option<usize>, words: bool, window: &Window) -> f32 {
    // Walk-r2 lane L, owner's third walk (Nov 28: "I don't mind the icons, but icons with the text is what I meant"): a
    // tab is its icon and its word; More is its dots.
    let mut w = 2.0 * PANE_TAB_PAD + PANE_TAB_ICON;
    if words && text != "More" {
        w += sp_3 + nova_kit::typeface::text_width(text, TEXT13, window);
    }
    if let Some(n) = count {
        w += sp_3 + nova_kit::typeface::text_width(&n.to_string(), TEXT13, window);
    }
    w
}

/// A pane tab's kit icon by its name (T91, B11; owner, Nov 19 review 4: "some have icons, some don't"): every tab wears
/// one, in the row and in More.
pub fn tab_glyph(text: &str) -> Option<&'static str> {
    match text {
        "Changes" => Some("git-compare"),
        "Files" => Some("folder"),
        "Terminal" => Some("terminal"),
        "Preview" => Some("eye"),
        "Browser" | "Desktop" => Some("globe"),
        "More" => Some("more-horizontal"),
        _ if text.starts_with("PR ") => Some("git-pull-request"),
        _ => None,
    }
}

/// COMPONENTS E "Pane tabs": 30 tall, label 13, padding 8.5, radius 6; selected fill and text-1,
/// others text-3; the count 13 text-3 after the label.
pub fn pane_tab(
    id: impl Into<ElementId>,
    text: &str,
    count: Option<usize>,
    selected: bool,
    words: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let id: ElementId = id.into();
    let t = cx.theme().clone();
    let s = SurfaceTokens::for_theme(&t);
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let clear = gpui::hsla(0., 0., 0., 0.);
    // The open tab's fill is the row's travelling highlight (`frame::tabs`); a tab draws only its hover wash.
    let bg = if selected { clear } else { mix(clear, s.tab_selected, h * 0.7) };
    let fg = if selected { t.text1 } else { mix(t.text3, t.text2, h) };
    let sel = format!("pane-tab-{text}");
    let glyph = tab_glyph(text);
    let folder = glyph.map(|glyph| {
        let sel = format!("pane-tab-{text}-icon");
        div().debug_selector(move || sel).flex_none().child(icon(glyph, PANE_TAB_ICON, fg))
    });
    div()
        .id(id)
        .debug_selector(move || sel)
        .flex_none()
        .h(u(PANE_TAB_H))
        .px(u(PANE_TAB_PAD))
        .gap(u(sp_3))
        .flex()
        .items_center()
        .rounded(u(PANE_TAB_R))
        .bg(bg)
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, w, cx| on_click(w, cx))
        .children(folder)
        // More is its three dots alone: the glyph is the word, and the row stays clear of the pane's buttons.
        // Where the pane is too narrow for every name, each tab is its icon alone (PC audit ui-r1 row 1).
        .when(words && text != "More", |d| d.child(label(text.to_string(), TEXT13, fg)))
        .when_some(count, |d, n| d.child(label(n.to_string(), TEXT13, t.text3)))
}

/// A borderless clickable box with the hover fill (rows, icon buttons).
pub fn hover_box(id: impl Into<ElementId>, hover_fill: Hsla, window: &mut Window, cx: &mut App) -> gpui::Stateful<Div> {
    let id: ElementId = id.into();
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    div()
        .id(id)
        .cursor_pointer()
        .bg(mix(gpui::hsla(0., 0., 0., 0.), hover_fill, h))
        .on_hover(fade_listener(hs))
}

/// A 22 tall code row: gutter number right-aligned to `num_right`, code at `code_x`.
pub fn code_row(n: usize, text: &str, num_color: Hsla, color: Hsla, num_right: f32, code_x: f32) -> Div {
    div()
        .relative()
        .h(u(CODE_ROW_H))
        .w_full()
        .child(
            div()
                .absolute()
                .left_0()
                .w(u(num_right))
                .h(u(CODE_ROW_H))
                .flex()
                .items_center()
                .justify_end()
                .child(label(n.to_string(), MONO13, num_color)),
        )
        .child(
            div()
                .absolute()
                .left(u(code_x))
                .h(u(CODE_ROW_H))
                .flex()
                .items_center()
                .child(label(expand_tabs(text), MONO13, color)),
        )
}

/// Tabs to spaces (the mono face has no tab stops in GPUI text runs).
pub fn expand_tabs(s: &str) -> String {
    s.replace('\t', "    ")
}

/// A message when a file cannot be shown.
pub fn notice(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = cx.theme();
    div().size_full().flex().items_center().justify_center().child(label(text.into(), TEXT14, t.text3))
}
