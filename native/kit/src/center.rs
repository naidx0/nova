//! Optical centring (README: icons and text are optically centred in every button, chip and box).
//!
//! One helper, [`centered`], is used for every label and icon in the kit. It relies on two facts
//! that the tests below lock:
//! 1. GPUI puts a text line's baseline at `(line_height - ascent - descent) / 2 + ascent`. With the
//!    metrics DirectWrite and CoreText read from Inter (typo metrics, `USE_TYPO_METRICS` set) the cap
//!    band's centre lands exactly on the line box centre, so a flex-centred label is centred on its
//!    caps, which is the optical centre of Inter UI text. The same holds for the mono face.
//! 2. Icon and mark SVGs are drawn in square boxes whose ink is centred in the viewBox, and GPUI snaps
//!    the box to device pixels, so a centred box gives a centred, crisp glyph. [`snap`] and
//!    [`center_offset`] do the same for anything placed by hand.

use gpui::{div, Div, Styled};

use crate::units::u;

/// A `w` x `h` box (CSS px) that centres its children on both axes.
pub fn centered(w: f32, h: f32) -> Div {
    div().flex_none().w(u(w)).h(u(h)).flex().items_center().justify_center()
}

/// Rounds a CSS coordinate to the device pixel grid of a display with `scale` device px per CSS px.
pub fn snap(v: f32, scale: f32) -> f32 {
    (v * scale).round() / scale
}

/// Offset that centres an `inner` box in an `outer` one, snapped to the device grid so the inner
/// box's edges fall on whole device pixels.
pub fn center_offset(outer: f32, inner: f32, scale: f32) -> f32 {
    ((outer - inner) * scale / 2.0).floor() / scale
}

/// Vertical metrics of a font file, in font units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontMetrics {
    pub units_per_em: f32,
    pub ascent: f32,
    pub descent: f32,
    pub cap_height: f32,
    pub x_height: f32,
}

impl FontMetrics {
    /// Reads `head`, `hhea` and `OS/2` from a TrueType/OpenType file. Uses the typo metrics when the
    /// font sets `USE_TYPO_METRICS` (as DirectWrite does), else the hhea metrics (as CoreText does).
    pub fn read(ttf: &[u8]) -> Option<Self> {
        let be16 = |o: usize| -> Option<u16> { Some(u16::from_be_bytes([*ttf.get(o)?, *ttf.get(o + 1)?])) };
        let be32 = |o: usize| -> Option<u32> { Some(u32::from_be_bytes(ttf.get(o..o + 4)?.try_into().ok()?)) };
        let tables = be16(4)? as usize;
        let find = |tag: &[u8; 4]| -> Option<usize> {
            (0..tables).find_map(|i| {
                let rec = 12 + 16 * i;
                (ttf.get(rec..rec + 4)? == tag).then(|| be32(rec + 8).map(|o| o as usize)).flatten()
            })
        };
        let (head, hhea, os2) = (find(b"head")?, find(b"hhea")?, find(b"OS/2")?);
        let upm = be16(head + 18)? as f32;
        let fs_selection = be16(os2 + 62)?;
        let (asc, desc) = if fs_selection & 0x80 != 0 {
            (be16(os2 + 68)? as i16, be16(os2 + 70)? as i16)
        } else {
            (be16(hhea + 4)? as i16, be16(hhea + 6)? as i16)
        };
        Some(Self {
            units_per_em: upm,
            ascent: asc as f32,
            descent: -(desc as f32),
            x_height: be16(os2 + 86)? as i16 as f32,
            cap_height: be16(os2 + 88)? as i16 as f32,
        })
    }

    /// Distance (px, positive = below) from a line box's centre to the cap band's centre, using
    /// GPUI's baseline placement, for text of `size` in a line box `line_height` tall.
    pub fn cap_centre_offset(&self, size: f32, line_height: f32) -> f32 {
        let k = size / self.units_per_em;
        let (a, d, cap) = (self.ascent * k, self.descent * k, self.cap_height * k);
        let baseline = (line_height - (a + d)) / 2.0 + a;
        baseline - cap / 2.0 - line_height / 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typeface::{INTER_TTF, MONO_TTF};
    use gpui::{px, size, Bounds, Context, InteractiveElement, IntoElement, ParentElement, Render, TestAppContext, Window};

    #[test]
    fn inter_caps_sit_on_the_line_box_centre() {
        let m = FontMetrics::read(INTER_TTF).expect("Inter metrics");
        assert_eq!(m.units_per_em, 2048.0);
        for size in [11.5, 12.0, 13.0, 14.0, 15.0, 22.0] {
            for lh in [size, 20.0, 32.0] {
                let off = m.cap_centre_offset(size, lh);
                assert!(off.abs() < 0.01, "Inter {size}/{lh}: caps off centre by {off} px");
            }
        }
    }

    #[test]
    fn mono_caps_sit_on_the_line_box_centre() {
        let m = FontMetrics::read(MONO_TTF).expect("mono metrics");
        let off = m.cap_centre_offset(12.0, 12.0);
        assert!(off.abs() < 0.01, "mono caps off centre by {off} px");
    }

    #[test]
    fn a_font_with_a_low_ascent_is_caught() {
        // Negative control: shift the ascent and the check must fail.
        let mut m = FontMetrics::read(INTER_TTF).unwrap();
        m.ascent -= 200.0;
        assert!(m.cap_centre_offset(14.0, 14.0).abs() > 0.5);
    }

    #[test]
    fn center_offset_snaps_to_device_pixels() {
        assert_eq!(center_offset(32.0, 16.0, 1.0), 8.0);
        assert_eq!(center_offset(51.0, 16.0, 1.0), 17.0);
        assert_eq!(center_offset(51.0, 16.0, 2.0), 17.5);
        assert_eq!(center_offset(28.0, 13.0, 2.0), 7.5);
        assert_eq!(snap(10.26, 2.0), 10.5);
        assert_eq!(snap(10.24, 2.0), 10.0);
    }

    struct Probe;
    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            gpui::div().child(
                centered(46.0, 28.0)
                    .debug_selector(|| "box".into())
                    .child(gpui::div().w(u(16.)).h(u(16.)).debug_selector(|| "icon".into())),
            )
        }
    }

    #[gpui::test]
    fn centered_box_centres_its_child(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Probe);
        cx.run_until_parked();
        let outer: Bounds<_> = cx.debug_bounds("box").expect("box drawn");
        let inner = cx.debug_bounds("icon").expect("icon drawn");
        assert_eq!(outer.size, size(px(46.), px(28.)));
        assert_eq!(outer.center(), inner.center());
    }
}
