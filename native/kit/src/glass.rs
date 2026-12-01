//! The homepage's glass (site/src/meadow/meadow.css): what stands on the sky is the ground at part strength with a
//! hairline, the same numbers as the site's. Its one action is a large control, Apple's large size (50 tall with 17 pt
//! text); everything else on it is the app's own controls.

use gpui::prelude::FluentBuilder;
use gpui::{div, App, ClickEvent, ElementId, Hsla, InteractiveElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};

use crate::typeface::{label, Role};
use crate::units::hair;
use crate::{u, ActiveTheme};

/// One mode's glass as the site writes it, RGBA: the panel's fill, its edge line, and the hairline between its rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glass {
    pub fill: u32,
    pub line: u32,
    pub hair: u32,
}

/// On the day sky: paper at 72%, a paper line at 80%, an ink hairline at 10%.
pub const DAY: Glass = Glass { fill: 0xffffffb8, line: 0xffffffcc, hair: 0x1414141a };
/// On the night sky: night at 54%, a paper line at 14%, a paper hairline at 12%.
pub const NIGHT: Glass = Glass { fill: 0x0c0c0c8a, line: 0xffffff24, hair: 0xffffff1f };

/// The glass for the sky on screen.
pub fn of(night: bool) -> Glass {
    if night { NIGHT } else { DAY }
}

/// An RGBA word as a colour.
pub fn colour(rgba: u32) -> Hsla {
    gpui::rgba(rgba).into()
}

/// A panel of glass on the sky: its corner, and its shadow's drop and blur.
pub const PANEL_R: f32 = 20.0;
const SHADOW_Y: f32 = 16.0;
const SHADOW_BLUR: f32 = 48.0;

/// A panel of the glass: the fill, its edge line and corner, and a soft shadow under it (deeper on the night sky).
pub fn panel(night: bool) -> gpui::Div {
    let g = of(night);
    let shadow = gpui::BoxShadow { color: gpui::black().opacity(if night { 0.4 } else { 0.12 }), offset: gpui::point(gpui::px(0.), u(SHADOW_Y)), blur_radius: u(SHADOW_BLUR), spread_radius: gpui::px(0.), inset: false };
    div().rounded(u(PANEL_R)).bg(colour(g.fill)).border(hair(1.)).border_color(colour(g.line)).shadow(vec![shadow])
}

/// The ground of a grouped list on the glass: on the night glass a touch lighter, so its rows read as one group; on the
/// day glass none, the rows stand on the glass with their hairlines.
pub fn well(night: bool) -> Option<Hsla> {
    night.then(|| colour(0xffffff0f))
}

/// The large action: its height and corner (its label is [`Role::ACTION`]).
pub const ACTION_H: f32 = 50.0;
pub const ACTION_R: f32 = 12.0;

/// The step's one action, the width of its panel: ink, with the ground's colour for its words. A disabled one is drawn
/// faint and takes no press.
pub fn action(id: impl Into<SharedString>, text: impl Into<SharedString>, enabled: bool, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, cx: &App) -> gpui::Stateful<gpui::Div> {
    let t = cx.theme();
    let id: SharedString = id.into();
    div()
        .id(ElementId::Name(id))
        .w_full()
        .h(u(ACTION_H))
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(ACTION_R))
        .bg(t.text1)
        .child(label(text.into(), Role::ACTION, t.bg))
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.opacity(0.88)).active(|s| s.opacity(0.76)).on_click(on_click))
        .when(!enabled, |d| d.opacity(0.4))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEADOW: &str = include_str!("../../../site/src/meadow/meadow.css");
    const BRAND: &str = include_str!("../../../site/src/brand/brand.css");

    /// The block of `css` that opens with `head`, to its closing brace.
    fn block<'a>(css: &'a str, head: &str) -> &'a str {
        let at = css.find(head).unwrap_or_else(|| panic!("{head} in meadow.css"));
        let body = &css[at..];
        &body[..body.find('}').unwrap()]
    }

    /// `name`'s `color-mix(in srgb, var(--x) N%, transparent)` in `block`, as RGBA: `--x` read from brand.css.
    fn mixed(block: &str, name: &str) -> u32 {
        let line = block.lines().find(|l| l.trim_start().starts_with(&format!("{name}:"))).unwrap_or_else(|| panic!("{name}"));
        let var = &line[line.find("var(--").unwrap() + 6..];
        let var = &var[..var.find(')').unwrap()];
        let pct: f32 = line[..line.find('%').unwrap()].rsplit(' ').next().unwrap().parse().unwrap();
        let def = BRAND.lines().find(|l| l.trim_start().starts_with(&format!("--{var}:"))).unwrap_or_else(|| panic!("--{var} in brand.css"));
        let hex = &def[def.find('#').unwrap() + 1..][..6];
        (u32::from_str_radix(hex, 16).unwrap() << 8) | (pct / 100. * 255.).round() as u32
    }

    fn site(meadow: &str, head: &str) -> Glass {
        let b = block(meadow, head);
        Glass { fill: mixed(b, "--glass"), line: mixed(b, "--glass-line"), hair: mixed(b, "--glass-hair") }
    }

    /// The app's glass is the site's: every number read from meadow.css and brand.css, day and night.
    #[test]
    fn the_glass_is_the_sites() {
        assert_eq!(site(MEADOW, ".mw {"), DAY, "day");
        assert_eq!(site(MEADOW, ":root[data-mode='dark'] .mw {"), NIGHT, "night");
        // Control: the site's glass planted a point thinner is told apart.
        let planted = MEADOW.replacen("var(--paper) 72%", "var(--paper) 71%", 1);
        assert_ne!(planted, MEADOW, "the control plants into the real file");
        assert_ne!(site(&planted, ".mw {"), DAY, "control: a planted change is caught");
    }
}
