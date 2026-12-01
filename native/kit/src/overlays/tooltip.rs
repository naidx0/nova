//! Tooltips (UI-RULES 5): an ink chip (`text1` fill, `bg` text, [`Role::META`]) with no shadow, shown by GPUI's own
//! tooltip machinery (placement by the pointer, snapped into the window) after [`motion::overlay::TOOLTIP_DELAY`].
//!
//! `div().id("x").kit_tooltip("Search")`, or `.tooltip(Tooltip::text("Search"))` with GPUI's default delay.
//!
//! Like the other surfaces over a page it does not take the pointer: GPUI draws it 1 px down-right of the pointer,
//! over its own control, and a click there belongs to that control (PR 861 round 3). Whatever it is drawn over still
//! counts as covered: `Hitbox::is_covered` reads the window's tooltip (849).
//!
//! It fades in on the shared drop-in ([`present::POP`]), at once under reduced motion. It goes the moment the pointer
//! leaves: GPUI drops the tooltip view then, so there is nothing left to fade out, and a quick leave and return starts
//! GPUI's delay again rather than replaying a half-shown chip. It goes the same way when an overlay opens over its
//! control: GPUI draws a tooltip over everything, the overlay too, so it draws only while its control is
//! uncovered at the pointer, and cannot fade out under the overlay.

use gpui::{
    div, AnyView, App, AppContext, Context, Hsla, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use crate::motion;
use crate::motion::present::{self, Appear};
use crate::theme::{ActiveTheme, Theme};
use crate::typeface::{label, Role};
use crate::units::{radius, u};

/// The chip's text role.
pub const ROLE: Role = Role::META;
/// The chip's height and side padding.
pub const HEIGHT: f32 = 24.0;
pub const PAD_X: f32 = 8.0;

/// The chip's fill and text colour: ink (`text1`) with page (`bg`) text, in either theme.
pub fn colours(t: &Theme) -> (Hsla, Hsla) {
    (t.text1, t.bg)
}

pub struct Tooltip {
    text: SharedString,
    /// Its fade in, from the moment GPUI shows it.
    pose: Appear,
}

impl Tooltip {
    /// A builder for `.tooltip(..)` on any element with an id.
    pub fn text(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let text: SharedString = text.into();
        move |_, cx| {
            let mut pose = Appear::hidden(present::POP);
            pose.show(cx.reduce_motion());
            cx.new(|_| Tooltip { text: text.clone(), pose }).into()
        }
    }
}

/// `.kit_tooltip(text)`: the kit tooltip after the 300 ms motion token.
pub trait KitTooltip: StatefulInteractiveElement + Sized {
    fn kit_tooltip(self, text: impl Into<SharedString>) -> Self {
        self.tooltip(Tooltip::text(text)).tooltip_show_delay(motion::overlay::TOOLTIP_DELAY)
    }
}

impl<E: StatefulInteractiveElement> KitTooltip for E {}

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (fill, ink) = colours(cx.theme());
        self.pose.tick(window);
        // A test finds a shown tooltip by its text.
        let text = self.text.clone();
        div()
            .debug_selector(move || format!("tooltip-{text}"))
            .flex_none()
            .h(u(HEIGHT))
            .px(u(PAD_X))
            .flex()
            .items_center()
            .rounded(u(radius::TOOLTIP))
            .bg(fill)
            .opacity(self.pose.alpha())
            .child(crate::typeface::parted(self.text.clone(), ROLE, ink))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    /// A page with a control carrying `.kit_tooltip`: hovering it shows the chip.
    struct Tip;
    impl Render for Tip {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(div().id("tip-anchor").size_full().kit_tooltip("Copy"))
        }
    }

    /// The chip's fill as last drawn: the quad at the chip's corner.
    fn chip_fill(cx: &mut gpui::VisualTestContext) -> gpui::Background {
        let bubble = cx.debug_bounds("tooltip-Copy").expect("the chip draws");
        let scale = cx.update(|w, _| w.scale_factor());
        let quads = cx.update(|w, _| w.painted_quads());
        quads
            .into_iter()
            .find(|q| (q.bounds.origin.x.0 - f32::from(bubble.origin.x) * scale).abs() < 0.6 && (q.bounds.origin.y.0 - f32::from(bubble.origin.y) * scale).abs() < 0.6)
            .map(|q| q.background)
            .expect("the chip draws a fill")
    }

    /// Hovers the anchor and waits out GPUI's delay: the chip has just shown.
    fn hover_until_shown(cx: &mut gpui::VisualTestContext) {
        cx.run_until_parked();
        cx.simulate_event(gpui::MouseMoveEvent { position: gpui::point(px(10.), px(10.)), ..Default::default() });
        cx.executor().advance_clock(std::time::Duration::from_millis(299));
        cx.run_until_parked();
        assert!(cx.debug_bounds("tooltip-Copy").is_none(), "before 300 ms there is no chip");
        cx.executor().advance_clock(std::time::Duration::from_millis(2));
        cx.run_until_parked();
    }

    /// UI-RULES 5 (PR 1285, finding 4): the drawn chip is ink on ground (a `text1` fill quad over
    /// the page), and it shows only after the 300 ms token, never sooner.
    /// Max ("every state change moves"): it fades in on the shared drop-in rather than popping on, so
    /// the ink is read once it has settled.
    #[gpui::test]
    fn the_rendered_tooltip_is_ink_on_ground_after_300_ms(cx: &mut gpui::TestAppContext) {
        let t0 = std::time::Instant::now();
        motion::set_virtual_now(Some(t0));
        cx.update(crate::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Tip);
        hover_until_shown(cx);
        assert!(cx.debug_bounds("tooltip-Copy").is_some(), "after 300 ms the chip draws");
        motion::set_virtual_now(Some(t0 + std::time::Duration::from_millis(400)));
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert_eq!(chip_fill(cx), gpui::Background::from(Theme::light().text1), "the chip draws the text1 ink fill");
        motion::set_virtual_now(None);
    }

    /// The chip fades in from nothing on the drop-in's fade and asks for frames only while it
    /// does; under reduced motion it is whole on its first frame. The control for the rest check: while it fades, it
    /// asks for frames.
    #[gpui::test]
    fn a_tooltip_fades_in_and_lands_at_once_under_reduced_motion(cx: &mut gpui::TestAppContext) {
        let alpha = |b: gpui::Background| b.as_solid().expect("a solid fill").a;
        let frames = |cx: &mut gpui::VisualTestContext| {
            cx.update(|w, cx| {
                w.simulate_next_frame(cx);
                w.draw(cx).clear(cx);
                w.simulate_next_frame(cx)
            })
        };
        let full = alpha(gpui::Background::from(Theme::light().text1));
        for reduce in [false, true] {
            let t0 = std::time::Instant::now() + std::time::Duration::from_secs(if reduce { 10 } else { 0 });
            motion::set_virtual_now(Some(t0));
            cx.update(|cx| {
                crate::theme::init(cx);
                cx.set_reduce_motion(reduce);
            });
            let (_v, vcx) = cx.add_window_view(|_, _| Tip);
            hover_until_shown(vcx);
            let first = alpha(chip_fill(vcx));
            if reduce {
                assert_eq!(first, full, "reduced motion: whole on its first frame");
            } else {
                assert!(first < full * 0.2, "it shows from nothing, not popped on: {first}");
                assert!(frames(vcx) > 0, "while it fades in it asks for frames");
                motion::set_virtual_now(Some(t0 + std::time::Duration::from_millis(60)));
                vcx.update(|w, cx| w.draw(cx).clear(cx));
                let mid = alpha(chip_fill(vcx));
                assert!(mid > first + 0.2 && mid < full, "part way it is part faded in: {mid}");
            }
            motion::set_virtual_now(Some(t0 + std::time::Duration::from_millis(400)));
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            assert_eq!(alpha(chip_fill(vcx)), full, "settled, it is whole");
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            assert_eq!(frames(vcx), 0, "at rest it asks for no frame");
        }
        cx.update(|cx| cx.set_reduce_motion(false));
        motion::set_virtual_now(None);
    }

    /// Walk r6 (Nov 30): a tooltip showing as an overlay opens is gone from the overlay's first frame, the pointer
    /// still on its control (GPUI kept a tooltip while the pointer was inside its control, covered or not, and draws it
    /// over everything), and stays gone as the pointer moves on the covered control. The control: before the sheet,
    /// the chip draws.
    #[gpui::test]
    fn a_tooltip_goes_as_an_overlay_opens_over_it(cx: &mut gpui::TestAppContext) {
        struct TipUnder;
        impl Render for TipUnder {
            fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                div().size_full().child(div().id("tip-anchor").size_full().kit_tooltip("Copy")).child(super::super::layer(cx))
            }
        }
        let t0 = std::time::Instant::now();
        motion::set_virtual_now(Some(t0));
        cx.update(crate::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| TipUnder);
        hover_until_shown(cx);
        assert!(cx.debug_bounds("tooltip-Copy").is_some(), "the control: the chip draws");
        let content = |_: &mut Window, _: &mut App| div().w(crate::units::u(200.)).h(crate::units::u(80.)).into_any_element();
        cx.update(|w, cx| super::super::open(super::super::Overlay::sheet("tip-sheet", 80., 300., content), w, cx));
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("overlay-sheet").is_some(), "the sheet draws");
        assert!(cx.debug_bounds("tooltip-Copy").is_none(), "the chip is gone from the sheet's first frame");
        cx.simulate_event(gpui::MouseMoveEvent { position: gpui::point(px(12.), px(12.)), ..Default::default() });
        cx.executor().advance_clock(std::time::Duration::from_millis(400));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("tooltip-Copy").is_none(), "moved on the covered control, it shows none");
        motion::set_virtual_now(None);
    }

    /// UI-RULES 5: ink, not a hairline surface — never the page's own fill — META text, 300 ms.
    #[test]
    fn the_tooltip_is_ink_with_page_text() {
        for t in [Theme::light(), Theme::dark()] {
            assert_ne!(colours(&t).0, t.bg, "not the old page-coloured surface");
        }
        assert_eq!(ROLE, Role::META);
        assert_eq!(motion::overlay::TOOLTIP_DELAY, std::time::Duration::from_millis(300));
    }
}
