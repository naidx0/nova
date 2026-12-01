//! A file sent in a chat, the one look every chat draws it with (people DMs, Pilot DMs, channels, a watched talk): a
//! card with the bubble's corners and fill, the kind's glyph on a quiet tile, the name, then the kind and size under it
//! ("PDF, 21 KB"). An image is its thumbnail instead. The caller adds the click that opens it.

use std::sync::Arc;

use gpui::{div, img, App, Div, ElementId, Hsla, InteractiveElement, ObjectFit, ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, StyledImage, Window};

use gpui::prelude::FluentBuilder;

use super::hover::{fade_listener, hover_mix, hover_state, mix};
use crate::icons::icon;
use crate::typeface::{clip_fill, label, Role};
use crate::units::radius;
use crate::{u, ActiveTheme};

/// The card's inset around its tile.
pub const ATTACH_PAD: f32 = 8.0;
/// The glyph's quiet tile, and the card's height with its inset.
pub const ATTACH_TILE: f32 = 36.0;
pub const ATTACH_H: f32 = ATTACH_TILE + 2.0 * ATTACH_PAD;
/// The tile's corner, concentric with the card's bubble corner.
pub const ATTACH_TILE_R: f32 = radius::BUBBLE - ATTACH_PAD;
/// The glyph, and the tile to name gap: the file spec a file link in a reply shares.
pub const ATTACH_GLYPH: f32 = crate::markdown::FILE_GLYPH;
pub const ATTACH_GAP: f32 = crate::markdown::FILE_GLYPH_GAP;
/// The card's one width (a phone bubble's measure), so files under a message line up; a narrower column shrinks it.
pub const ATTACH_W: f32 = 280.0;
/// Max, Nov 30 19:28 (1928-02, a thumbnail beside two cards: "this little blob"): images stand on their own row over the
/// cards, as iMessage and Slack show them. One keeps its shape inside this box; several make a grid of two columns of
/// square tiles, an even gap between.
pub const IMAGE_MAX_W: f32 = 320.0;
pub const IMAGE_MAX_H: f32 = 240.0;
pub const IMAGE_GAP: f32 = 8.0;
pub const GRID_TILE: f32 = (IMAGE_MAX_W - IMAGE_GAP) / 2.0;
/// The gap between the image row and the cards, and between cards.
pub const ROW_GAP: f32 = 8.0;

/// What one attachment shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    pub glyph: &'static str,
    pub name: SharedString,
    /// The kind and size line ([`meta`]); empty draws the name alone.
    pub meta: SharedString,
    /// An image, decoded: drawn as its thumbnail.
    pub thumb: Option<Arc<gpui::RenderImage>>,
    /// One of several images: a square grid tile, not its own shape.
    pub grid: bool,
}

/// One image's size: its shape, as large as fits [`IMAGE_MAX_W`] by [`IMAGE_MAX_H`].
pub fn image_box(w: f32, h: f32) -> (f32, f32) {
    let (w, h) = (w.max(1.0), h.max(1.0));
    let k = (IMAGE_MAX_W / w).min(IMAGE_MAX_H / h);
    ((w * k).round(), (h * k).round())
}

/// A message's files as they sit under it: its images first, on their own row (a grid when there are several), then its
/// file cards. Each item is (is an image, its drawn card); `id` names the rows (`{id}-images`, `{id}-cards`).
pub fn arrange(id: impl Into<SharedString>, items: Vec<(bool, gpui::AnyElement)>) -> Div {
    let id: SharedString = id.into();
    let (mut images, mut cards) = (Vec::new(), Vec::new());
    for (image, el) in items {
        if image { images.push(el) } else { cards.push(el) }
    }
    let (isel, csel) = (format!("{id}-images"), format!("{id}-cards"));
    div()
        .flex()
        .flex_col()
        .gap(u(ROW_GAP))
        .when(!images.is_empty(), |d| d.child(div().debug_selector(move || isel).flex().flex_wrap().gap(u(IMAGE_GAP)).max_w(u(IMAGE_MAX_W)).children(images)))
        .when(!cards.is_empty(), |d| d.child(div().debug_selector(move || csel).flex().flex_wrap().gap(u(ROW_GAP)).children(cards)))
}

/// A byte count in words: "512 B", "21 KB", "1.4 MB".
pub fn size_words(bytes: u64) -> String {
    const K: f64 = 1024.0;
    let b = bytes as f64;
    if b < K {
        format!("{bytes} B")
    } else if b < K * K {
        format!("{:.0} KB", b / K)
    } else {
        format!("{:.1} MB", b / (K * K))
    }
}

/// The line under the name: the kind, then the size when known ("PDF, 21 KB"), never in brackets.
pub fn meta(kind: &str, size: Option<u64>) -> SharedString {
    match size {
        Some(b) if !kind.is_empty() => format!("{kind}, {}", size_words(b)).into(),
        Some(b) => size_words(b).into(),
        None => kind.to_string().into(),
    }
}

/// The card. `id` names it and its parts for tests (`{id}-glyph`, `{id}-name`, `{id}-meta`, `{id}-thumb`); `fill` is
/// the bubble's beside it. Its hover lifts the fill as a chip's does, and it never grows past its column.
pub fn attachment(id: impl Into<SharedString>, a: &Attachment, fill: Hsla, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let t = cx.theme().clone();
    let id: SharedString = id.into();
    let hs = hover_state(ElementId::Name(format!("{id}-hover").into()), window, cx);
    let h = hover_mix(&hs, window, cx);
    let sel = id.clone();
    let card = div()
        .id(ElementId::Name(id.clone()))
        .debug_selector(move || sel.to_string())
        .flex_none()
        .flex_shrink(1.)
        .min_w_0()
        .max_w(gpui::relative(1.))
        .rounded(u(radius::BUBBLE))
        .bg(mix(fill, t.selected, h))
        .overflow_hidden()
        .cursor_pointer()
        .on_hover(fade_listener(hs));
    if let Some(image) = a.thumb.clone() {
        let thumb = format!("{id}-thumb");
        let s = image.size(0);
        let (w, h) = if a.grid { (GRID_TILE, GRID_TILE) } else { image_box(s.width.0 as f32, s.height.0 as f32) };
        return card
            .w(u(w))
            .h(u(h))
            .child(div().size_full().debug_selector(move || thumb).child(img(gpui::ImageSource::Render(image)).size_full().rounded(u(radius::BUBBLE)).object_fit(ObjectFit::Cover)));
    }
    let (glyph, name, meta_sel) = (format!("{id}-glyph"), format!("{id}-name"), format!("{id}-meta"));
    let words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(div().flex().debug_selector(move || name).child(clip_fill(label(a.name.clone(), Role::BODY, t.text1))))
        .when(!a.meta.is_empty(), |d| d.child(div().flex().debug_selector(move || meta_sel).child(clip_fill(label(a.meta.clone(), Role::SECONDARY, t.text2)))));
    card.w(u(ATTACH_W))
        .h(u(ATTACH_H))
        .p(u(ATTACH_PAD))
        .flex()
        .items_center()
        .gap(u(ATTACH_GAP))
        .child(
            div()
                .debug_selector(move || glyph)
                .flex_none()
                .size(u(ATTACH_TILE))
                .rounded(u(ATTACH_TILE_R))
                .bg(t.bg)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(a.glyph, ATTACH_GLYPH, t.text2)),
        )
        .child(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Max, Nov 30 (1842-04: "I hate how this attached looks"): the line under the name is the kind and size with a
    /// comma, never "(21 KB)".
    #[test]
    fn the_meta_line_is_kind_then_size_without_brackets() {
        assert_eq!(meta("PDF", Some(21_000)), "PDF, 21 KB");
        assert_eq!(meta("Sheet", Some(512)), "Sheet, 512 B");
        assert_eq!(meta("Image", Some(3 * 1024 * 1024 / 2)), "Image, 1.5 MB");
        assert_eq!(meta("Doc", None), "Doc");
        assert_eq!(meta("", Some(2048)), "2 KB");
        for (k, s) in [("PDF", Some(1)), ("Doc", None), ("", Some(9_999_999))] {
            let m = meta(k, s);
            assert!(!m.contains('(') && !m.contains(')'), "{m}");
        }
    }

    /// Max, Nov 30 19:28 (1928-02): one image keeps its shape inside 320 by 240; a grid's two tiles and their gap fill
    /// the same width.
    #[test]
    fn an_image_keeps_its_shape_inside_the_bound_and_two_tiles_fill_it() {
        assert_eq!(image_box(1600., 900.), (320., 180.), "wide: the width binds");
        assert_eq!(image_box(600., 900.), (160., 240.), "tall: the height binds");
        assert_eq!(image_box(40., 30.), (320., 240.), "small: it grows to the bound in its shape");
        assert_eq!(2. * GRID_TILE + IMAGE_GAP, IMAGE_MAX_W);
    }

    /// The tile sits inside the card's corner (concentric), and the card's corner is the bubble's.
    #[test]
    fn the_card_takes_the_bubbles_corner_and_its_tile_is_concentric() {
        assert_eq!(ATTACH_TILE_R + ATTACH_PAD, radius::BUBBLE);
        assert_eq!(ATTACH_GAP, crate::markdown::FILE_GLYPH_GAP);
    }
}
