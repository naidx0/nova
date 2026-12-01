//! The toggle and slider driven through GPUI's test app with simulated pointer events.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{div, point, Context, InteractiveElement, IntoElement, Modifiers, MouseButton, ParentElement, Render, Styled, TestAppContext, Window};
use nova_kit::controls::{Button, ButtonKind, Slider, Toggle};
use nova_kit::theme::ActiveTheme;
use nova_kit::typeface::Role;
use nova_kit::units::u;

struct Host {
    toggled: Rc<Cell<Option<bool>>>,
    slid: Rc<Cell<Option<f32>>>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (toggled, slid) = (self.toggled.clone(), self.slid.clone());
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap_4()
            .child(div().flex().debug_selector(|| "toggle".into()).child(Toggle::new("t", false).on_change(move |on, _, _| toggled.set(Some(on)))))
            .child(div().flex().debug_selector(|| "slider".into()).child(Slider::new("s", 0.0, 10, 100.).on_change(move |v, _, _| slid.set(Some(v)))))
    }
}

#[allow(clippy::type_complexity)] // one-off test helper tuple
fn host(cx: &mut TestAppContext) -> (Rc<Cell<Option<bool>>>, Rc<Cell<Option<f32>>>, &mut gpui::VisualTestContext) {
    cx.update(nova_kit::theme::init);
    let toggled = Rc::new(Cell::new(None));
    let slid = Rc::new(Cell::new(None));
    let (t, s) = (toggled.clone(), slid.clone());
    let (_, vcx) = cx.add_window_view(move |_, _| Host { toggled: t, slid: s });
    vcx.run_until_parked();
    (toggled, slid, vcx)
}

#[gpui::test]
fn toggle_flips_on_release_and_back(cx: &mut TestAppContext) {
    let (toggled, _, cx) = host(cx);
    let b = cx.debug_bounds("toggle").expect("toggle drawn");
    // Contract change (review 7, Nov 20 2026: "toggles are big, make them fit"): 36 x 20, T3 Code's switch; it was
    // 46 x 28 (Good Company BRAND 16).
    assert_eq!(b.size, gpui::size(gpui::px(36.), gpui::px(20.)), "screen toggle is 36 x 20");
    let c = b.center();
    cx.simulate_mouse_down(c, MouseButton::Left, Modifiers::none());
    assert_eq!(toggled.get(), None, "pressing alone does not flip");
    cx.simulate_mouse_up(c, MouseButton::Left, Modifiers::none());
    assert_eq!(toggled.get(), Some(true));
    cx.run_until_parked();
    cx.simulate_click(c, Modifiers::none());
    assert_eq!(toggled.get(), Some(false));
}

#[gpui::test]
fn slider_snaps_to_the_nearest_step_on_release(cx: &mut TestAppContext) {
    let (_, slid, cx) = host(cx);
    let b = cx.debug_bounds("slider").expect("slider drawn");
    // The track starts 8.5 in (half the 17 px thumb) and is 100 wide.
    let at = |f: f32| point(b.origin.x + gpui::px(8.5 + 100.0 * f), b.center().y);
    cx.simulate_mouse_down(at(0.47), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(at(0.47), MouseButton::Left, Modifiers::none());
    assert!((slid.get().unwrap() - 0.5).abs() < 1e-4, "0.47 snaps to 0.5, got {:?}", slid.get());
    cx.run_until_parked();
    cx.simulate_mouse_down(at(0.2), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at(0.73), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(at(0.73), MouseButton::Left, Modifiers::none());
    assert!((slid.get().unwrap() - 0.7).abs() < 1e-4, "a drag to 0.73 snaps to 0.7, got {:?}", slid.get());
}

/// #1029: the quiet text link (Mark all read, a row's Open, Open Usage) beside its text.
struct QuietHost;

impl Render for QuietHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().p(gpui::px(20.)).flex().items_start().child(div().debug_selector(|| "quiet".into()).child(Button::quiet_text("q", "Open").arrow().on_click(|_, _, _| {})))
    }
}

/// #1029: a quiet text button is meta ink at the meta size, flush (no side padding) in a 24 px clickable box, with the
/// one open arrow trailing when asked; the plain Text kind keeps text-1 ink.
#[gpui::test]
fn a_quiet_text_button_is_meta_small_flush_with_a_trailing_arrow(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (_, cx) = cx.add_window_view(|_, _| QuietHost);
    cx.run_until_parked();
    let (b, l, a) = (cx.debug_bounds("quiet").unwrap(), cx.debug_bounds("q-label").expect("the label"), cx.debug_bounds("q-arrow").expect("the trailing arrow"));
    let px = |v: gpui::Pixels| f32::from(v) / f32::from(u(1.));
    assert_eq!(l.left(), b.left(), "flush: no side padding");
    assert!(a.left() > l.right() && (px(a.right()) - px(b.right())).abs() < 0.5, "the arrow trails the label: {l:?} {a:?} {b:?}");
    assert!((px(l.size.height) - nova_kit::typeface::line_of(Role::META)).abs() < 0.5, "meta size on its 16 line: {l:?}");
    assert!((px(b.size.height) - nova_kit::controls::QUIET_HIT_H).abs() < 0.01, "the 24 px clickable box, not the 28 pill: {b:?}");
    let t = cx.update(|_, cx| cx.theme().clone());
    assert_eq!(Button::quiet_text("q", "Open").ink(&t), t.text3, "meta ink");
    assert_eq!(Button::new("t", ButtonKind::Text).label("Retry").ink(&t), t.text1, "the plain Text kind keeps text-1");
}

struct InlineRowHost;

impl Render for InlineRowHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let meta = div().flex().items_center().gap(u(6.)).child(div().flex_none().w(u(90.)).h(u(18.)).debug_selector(|| "inline-tag".into())).child(div().flex_none().size(u(8.)).debug_selector(|| "inline-dot".into()));
        div().w(u(240.)).h(u(32.)).relative().debug_selector(|| "inline-row".into()).child(
            nova_kit::controls::ListRow::new("inline", "a-channel-name-long-enough-to-crowd-its-meta-off-the-row").label_x(37.).meta(meta).meta_inline(),
        )
    }
}

/// Nov 23 2026 (sidebar after #2095): an inline meta (a whole project tag and its unread dot) keeps its width inside
/// the row and the name ellipsizes first; the dot was pushed past the row's right edge.
#[gpui::test]
fn an_inline_meta_stays_in_its_row_and_the_name_gives_way(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (_, cx) = cx.add_window_view(|_, _| InlineRowHost);
    cx.run_until_parked();
    let (row, tag, dot, name) = (
        cx.debug_bounds("inline-row").unwrap(),
        cx.debug_bounds("inline-tag").expect("the tag"),
        cx.debug_bounds("inline-dot").expect("the dot"),
        cx.debug_bounds("inline-label").expect("the name"),
    );
    assert!(dot.right() <= row.right() && tag.right() <= dot.left(), "the tag and dot sit inside the row: {tag:?} {dot:?} {row:?}");
    assert!((f32::from(tag.size.width) - f32::from(u(90.))).abs() < 0.5, "the tag keeps its whole width: {tag:?}");
    assert!(name.right() <= tag.left(), "the name ends before the tag: {name:?} {tag:?}");
}
