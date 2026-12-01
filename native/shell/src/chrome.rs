//! Window chrome per platform (TOKENS 9).

use gpui::{
    div, hsla, px, App, ClickEvent, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, Point,
    Stateful, StatefulInteractiveElement, Styled, Window, WindowControlArea,
};
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix};
use nova_kit::theme::chrome::{CAPTION_H, CAPTION_W, LIGHTS_CENTRE, RIGHT_INSET_MAC, RIGHT_INSET_WIN};
use nova_kit::{u, ActiveTheme};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Chrome {
    /// macOS: traffic lights in the sidebar's top row (drawn by macOS).
    Mac,
    /// Windows: caption buttons at the top right over the header.
    Win,
}

/// The chrome the window draws, set by `header` each frame so page content that reaches into the
/// header row (the coding pane's toolbars) can keep clear of the Windows caption buttons.
pub struct ActiveChrome(pub Chrome);

impl gpui::Global for ActiveChrome {}

/// The chrome of the last header drawn (the platform's until one is).
pub fn active(cx: &App) -> Chrome {
    cx.try_global::<ActiveChrome>().map(|c| c.0).unwrap_or_else(Chrome::native)
}

impl Chrome {
    pub fn native() -> Self {
        if cfg!(target_os = "macos") {
            Chrome::Mac
        } else {
            Chrome::Win
        }
    }
    /// Where the header's right-hand controls end, from the window's right edge.
    pub fn header_right_inset(self) -> f32 {
        match self {
            Chrome::Mac => RIGHT_INSET_MAC,
            Chrome::Win => RIGHT_INSET_WIN,
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "mac" => Some(Chrome::Mac),
            "win" => Some(Chrome::Win),
            _ => None,
        }
    }
}

/// `TitlebarOptions::traffic_light_position` for macOS: the close button's frame origin. The
/// buttons are 12 across in a 14 x 16 frame (AppKit); the reference centres the first at (22, 26).
/// TODO verify on a Mac: the frame-to-glyph offset is AppKit's, not measured here.
pub fn traffic_light_position() -> Point<Pixels> {
    gpui::point(px(LIGHTS_CENTRE.0 - 7.0), px(LIGHTS_CENTRE.1 - 8.0))
}

/// macOS: a double click on a title strip does what AppKit's title bar does (System Settings'
/// "double-click a window's title bar" choice, zoom by default) through GPUI's titlebar action.
/// Returns true when it acted. Windows never acts here: its caption handles the double click
/// through the strip's `WindowControlArea::Drag` hit test.
pub fn titlebar_click(ev: &ClickEvent, window: &mut Window, cx: &App) -> bool {
    if !cx.platform_info().is_mac() || ev.click_count() != 2 || !ev.standard_click() {
        return false;
    }
    window.titlebar_double_click();
    true
}

/// A title strip (the header, the sidebar's top row): on macOS it also takes [`titlebar_click`].
pub fn title_strip(strip: Stateful<Div>, cx: &App) -> Stateful<Div> {
    if cx.platform_info().is_mac() {
        strip.on_click(|ev, window, cx| {
            titlebar_click(ev, window, cx);
        })
    } else {
        strip
    }
}

/// Segoe Fluent Icons (Windows 11) code points, as Windows draws its own caption buttons.
const GLYPH_FONT: &str = "Segoe Fluent Icons";
const MINIMIZE: &str = "\u{E921}";
const MAXIMIZE: &str = "\u{E922}";
const RESTORE: &str = "\u{E923}";
const CLOSE: &str = "\u{E8BB}";

fn caption(id: &'static str, glyph: &'static str, area: WindowControlArea, close: bool, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let t = cx.theme().clone();
    let hs = hover_state(ElementId::Name(id.into()), window, cx);
    let h = hover_mix(&hs, window, cx);
    let clear = hsla(0., 0., 0., 0.);
    // Hover fills are the platform's (not drawn in the PNGs): close turns Windows red with a
    // white glyph, minimise and maximise take a faint neutral wash.
    let (bg, fg) = if close {
        (mix(clear, gpui::rgb(0xc42b1c).into(), h), mix(t.text2, gpui::white(), h))
    } else {
        (mix(clear, t.caption_hover, h), t.text2)
    };
    div()
        .id(id)
        .flex_none()
        .w(u(CAPTION_W))
        .h(u(CAPTION_H))
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .window_control_area(area)
        .on_hover(fade_listener(hs))
        .child(
            div()
                .font_family(GLYPH_FONT)
                .text_size(u(10.))
                .line_height(u(10.))
                .text_color(fg)
                .child(glyph),
        )
}

/// Windows caption buttons: minimise, maximise or restore, close; 46 wide, glyphs 10 x 10 in
/// text-2 (TOKENS 9). Hit-tested as HTMINBUTTON / HTMAXBUTTON / HTCLOSE so snap layouts work.
pub fn caption_buttons(window: &mut Window, cx: &mut App) -> Div {
    let max_glyph = if window.is_maximized() { RESTORE } else { MAXIMIZE };
    div()
        .flex()
        .flex_row()
        .child(caption("caption-min", MINIMIZE, WindowControlArea::Min, false, window, cx))
        .child(caption("caption-max", max_glyph, WindowControlArea::Max, false, window, cx))
        .child(caption("caption-close", CLOSE, WindowControlArea::Close, true, window, cx))
}
