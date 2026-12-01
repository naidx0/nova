//! The choice pill (the site's `.hl-tiles`; Max, Nov 25 walk): what a talk flow offers under a question. Natural width,
//! a mark and a label. A picked pill says so itself, with an ink hairline and the selected fill: nothing is added to
//! it, so a pick never changes its size or moves its neighbours. One pill serves one-of and any-of questions.

use gpui::{div, AnyElement, App, Div, ElementId, InteractiveElement, ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, Window};

use super::hover::{fade_listener, highlight_mix, hover_mix, hover_state, mix};
use crate::theme::ActiveTheme;
use crate::typeface::{label, Role};
use crate::units::{hair, radius, sp_4, sp_7, sp_8, u};

/// A choice pill's height.
pub const CHOICE_H: f32 = 40.0;
/// Between pills, along a row and between wrapped rows: related controls.
pub const CHOICE_GAP: f32 = sp_4;
/// A pill's mark.
pub const CHOICE_MARK: f32 = 20.0;
/// From the pill's end to its label, and past the label on the right: the full round ends need this much air.
const PAD_TEXT: f32 = sp_8;
/// From the pill's end to a mark: a logo carries air of its own, so it sits a step closer than a word does.
const PAD_MARK: f32 = sp_7;

/// The pill `id` for `name`, picked or not. Its debug selector is `{id}:on` or `{id}:off`.
pub fn choice_pill(id: impl Into<SharedString>, lead: Option<AnyElement>, name: impl Into<SharedString>, on: bool, f: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let t = cx.theme().clone();
    let id: SharedString = id.into();
    let hs = hover_state(ElementId::Name(id.clone()), window, cx);
    let h = hover_mix(&hs, window, cx);
    // Lit the frame it is picked, fading when the pick moves on.
    let s = highlight_mix(ElementId::Name(format!("{id}-picked").into()), on, 0.0, window, cx);
    let sel = format!("{id}:{}", if on { "on" } else { "off" });
    let pressed = t.selected;
    // A tab stop with the kit ring: Enter or Space picks it (walk r2 finding 3: the first run's chips had no keyboard).
    let ring = super::focus::KeyRing::new(&ElementId::Name(id.clone()), None, window, cx);
    let pill = div()
        .id(ElementId::Name(id))
        .debug_selector(move || sel)
        .flex_none()
        .h(u(CHOICE_H))
        .pl(u(if lead.is_some() { PAD_MARK } else { PAD_TEXT }))
        .pr(u(PAD_TEXT))
        .rounded(u(radius::PILL))
        .flex()
        .items_center()
        .gap(u(sp_4))
        .cursor_pointer()
        .bg(mix(mix(t.bg, t.hover, h), t.selected, s))
        .border(hair(1.))
        .border_color(mix(t.border_control, t.text1, s))
        .active(move |d| d.bg(pressed))
        .on_hover(fade_listener(hs))
        .children(lead.map(|l| div().flex_none().size(u(CHOICE_MARK)).flex().items_center().justify_center().child(l)))
        .child(label(name.into(), Role::CONTROL_LARGE, mix(t.text2, t.text1, s)).whitespace_nowrap())
        .on_click(move |_, w, cx| f(w, cx));
    ring.on(pill, CHOICE_H / 2., hair(1.), &t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{IntoElement, TestAppContext};

    struct Row(bool);
    impl gpui::Render for Row {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let me = cx.entity().downgrade();
            div().flex().gap(u(CHOICE_GAP)).child(choice_pill("a", None, "Research", self.0, move |_, cx| {
                let _ = me.update(cx, |r, cx| {
                    r.0 = !r.0;
                    cx.notify();
                });
            }, window, cx)).child(choice_pill("b", None, "Checks", false, |_, _| {}, window, cx))
        }
    }

    /// Max (Nov 25, 03.png and 07.png: "the little dots when you select it in the pills look horrible", "spacing is
    /// off"): a picked pill grew a tick disc and pushed its neighbours along. Picked or not, it is one box.
    #[gpui::test]
    fn a_pick_does_not_change_the_pills_size_or_move_its_neighbour(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_, cx) = cx.add_window_view(|_, _| Row(false));
        let (off, next) = (cx.debug_bounds("a:off").expect("unpicked"), cx.debug_bounds("b:off").expect("its neighbour"));
        cx.simulate_click(off.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let on = cx.debug_bounds("a:on").expect("a press picks it");
        assert_eq!(on, off, "the same box picked and unpicked");
        assert_eq!(cx.debug_bounds("b:off").expect("its neighbour"), next, "the neighbour stays where it was");
        assert_eq!(f32::from(next.left() - on.right()), CHOICE_GAP, "pills sit one related-controls gap apart");
    }
}
