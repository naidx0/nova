//! A project's tile (plan section 14, P2; owner, Nov 20 2026: "relate the icon ... with a color as well like T3 Code
//! does"): a rounded square of the project's colour carrying its glyph, or two letters of its name, in the ink that reads
//! on it. A coding thread wears it in the sidebar and in the top bar's pill where the laptop stood.
//!
//! The kit takes the look as drawn values; the app turns a stored look (`sequence_core::project_look`) into them, so the
//! kit stays free of the store.
//!
//! Review 10 (Max, Nov 20 2026: "they don't have to choose a colored background ... just the color of the icon itself"):
//! a plain tile draws the glyph or letters in the project's colour on no fill, in the shade of it that reads on the
//! theme it is drawn in.

use gpui::prelude::FluentBuilder;
use gpui::{div, App, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window};

use crate::icons::icon;
use crate::theme::{ActiveTheme, Mode};
use crate::typeface::{label, Role};
use crate::units::u;

/// What a tile shows: the glyph when the person picked one, else the letters; on `fill`, in `ink`. A plain tile has no
/// fill and draws in `plain`'s shade for a light theme or a dark one.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectTile {
    pub glyph: Option<&'static str>,
    pub letters: SharedString,
    pub fill: Hsla,
    pub ink: Hsla,
    /// The plain style's ink on a light page and on a dark one; `None` is the filled tile.
    pub plain: Option<(Hsla, Hsla)>,
}

/// What `look` paints in `mode`: its fill (`None` for a plain tile) and the ink of its glyph or letters.
pub fn colors(look: &ProjectTile, mode: Mode) -> (Option<Hsla>, Hsla) {
    match look.plain {
        Some((light, dark)) => (None, if mode == Mode::Dark { dark } else { light }),
        None => (Some(look.fill), look.ink),
    }
}

/// The corner as a share of the tile's side: 5 on the sidebar's 18, the squircle of an app icon, never a disc (a disc
/// is a person).
pub const TILE_CORNER: f32 = 0.28;
/// The glyph as a share of the side: 12 on 18, with room around it like a mark in its tile.
pub const TILE_GLYPH: f32 = 0.66;
/// A plain tile's glyph as a share of the side: 16 on 18, the size of the icons beside it, since no tile frames it.
pub const TILE_PLAIN_GLYPH: f32 = 16.0 / 18.0;
/// The letters as a share of the side: 9 on 18, two capitals in bold that still fit side by side.
pub const TILE_LETTERS: f32 = 0.5;

/// The tile at `size`, its selector `sel` (the glyph or letters under `{sel}-face`).
pub fn tile(sel: impl Into<SharedString>, look: &ProjectTile, size: f32) -> Tile {
    Tile { sel: sel.into(), look: look.clone(), size }
}

/// A drawn tile: it reads the theme as it draws, so a plain tile takes its light or dark shade.
#[derive(IntoElement)]
pub struct Tile {
    sel: SharedString,
    look: ProjectTile,
    size: f32,
}

impl RenderOnce for Tile {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Tile { sel, look, size } = self;
        let (fill, ink) = colors(&look, cx.theme().mode);
        let face_sel: SharedString = format!("{sel}-face").into();
        let face = match look.glyph {
            Some(g) => {
                let share = if fill.is_some() { TILE_GLYPH } else { TILE_PLAIN_GLYPH };
                div().debug_selector(move || face_sel.to_string()).child(icon(g, size * share, ink)).into_any_element()
            }
            None => label(look.letters.clone(), Role { size: size * TILE_LETTERS, weight: FontWeight::BOLD, mono: false }, ink)
                // A mark's lettering keeps its share of the fixed tile at every text size: the size and line are
                // the tile's, not the text-size table's (review 12, amendment 5: Large spilled the letters out).
                .text_size(u(size * TILE_LETTERS))
                .line_height(u(size))
                .debug_selector(move || face_sel.to_string())
                .into_any_element(),
        };
        let fill_sel: SharedString = format!("{sel}-fill").into();
        div()
            .debug_selector(move || sel.to_string())
            .flex_none()
            .size(u(size))
            .rounded(u(size * TILE_CORNER))
            .when_some(fill, |d, f| d.bg(f).child(div().debug_selector(move || fill_sel.to_string()).absolute().size_full()))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .child(face)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, Render, TestAppContext, VisualTestContext, Window};

    struct Two(ProjectTile, ProjectTile);
    impl Render for Two {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().flex().gap(u(8.)).child(tile("letters", &self.0, 18.)).child(tile("glyph", &self.1, 24.))
        }
    }

    /// A tile is its size and square; with no glyph it draws the letters, with one it draws the glyph, each centred.
    #[gpui::test]
    fn a_tile_draws_its_letters_or_its_glyph_centred(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let fill = gpui::rgb(0x12a594).into();
        let ink = gpui::rgb(0x141414).into();
        let letters = ProjectTile { glyph: None, letters: "WE".into(), fill, ink, plain: None };
        let glyph = ProjectTile { glyph: Some("globe"), ..letters.clone() };
        let (_v, cx): (_, &mut VisualTestContext) = cx.add_window_view(|_, _| Two(letters, glyph));
        cx.run_until_parked();
        for (sel, size) in [("letters", 18.0f32), ("glyph", 24.0)] {
            let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} draws"));
            assert_eq!((f32::from(b.size.width), f32::from(b.size.height)), (size, size), "{sel} is a square of its size");
            let face = cx.debug_bounds(Box::leak(format!("{sel}-face").into_boxed_str())).unwrap_or_else(|| panic!("{sel}'s face"));
            assert!((f32::from(face.center().x) - f32::from(b.center().x)).abs() <= 1.0, "{sel}'s face is centred: {face:?} in {b:?}");
            assert!(face.size.width < b.size.width, "{sel}'s face sits inside the tile");
        }
    }
}

#[cfg(test)]
mod plain_tests {
    use super::*;
    use gpui::{Context, Render, TestAppContext, VisualTestContext, Window};

    struct One(ProjectTile);
    impl Render for One {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().child(tile("t", &self.0, 18.))
        }
    }

    /// Review 10: a plain tile has no fill and draws in its light shade on a light theme and its dark shade on a dark
    /// one; a filled tile keeps its fill and the ink that reads on it. The fill is a drawn layer the test can see.
    #[gpui::test]
    fn a_plain_tile_draws_no_fill_and_its_themes_shade(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (fill, ink, light, dark): (Hsla, Hsla, Hsla, Hsla) = (gpui::rgb(0x7cc4ff).into(), gpui::rgb(0x141414).into(), gpui::rgb(0x1f6fb0).into(), gpui::rgb(0x7cc4ff).into());
        let filled = ProjectTile { glyph: Some("globe"), letters: "WE".into(), fill, ink, plain: None };
        let plain = ProjectTile { plain: Some((light, dark)), ..filled.clone() };
        assert_eq!(colors(&filled, Mode::Light), (Some(fill), ink));
        assert_eq!(colors(&filled, Mode::Dark), (Some(fill), ink), "a filled tile is the same in both themes");
        assert_eq!(colors(&plain, Mode::Light), (None, light));
        assert_eq!(colors(&plain, Mode::Dark), (None, dark));
        let (_v, vcx): (_, &mut VisualTestContext) = cx.add_window_view(|_, _| One(filled));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("t-fill").is_some(), "a filled tile paints its fill");
        let (_v, vcx): (_, &mut VisualTestContext) = cx.add_window_view(|_, _| One(plain));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("t").is_some() && vcx.debug_bounds("t-face").is_some(), "the plain tile and its glyph draw");
        assert!(vcx.debug_bounds("t-fill").is_none(), "and no fill");
        let face = vcx.debug_bounds("t-face").expect("the glyph");
        assert_eq!(f32::from(face.size.width), 16.0, "a plain glyph is the size of the icons beside it, no tile around it");
    }
}
