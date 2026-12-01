//! Row and list hovers: the wash is full the frame the pointer arrives and fades out over `HOVER`
//! (ui-motion-and-spacing 4.3, DESIGN-INTERACTIONS: pointer sweeps feel fast).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{div, Context, Entity, InteractiveElement, IntoElement, Modifiers, Render, StatefulInteractiveElement, Styled, TestAppContext, Window};
use nova_kit::controls::{hover_state, row_fade_listener};
use nova_kit::motion::{set_virtual_now, Tween};

struct Host {
    tween: Rc<RefCell<Option<Entity<Tween>>>>,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hs = hover_state("probe-row", window, cx);
        *self.tween.borrow_mut() = Some(hs.clone());
        div()
            .id("probe-row")
            .debug_selector(|| "probe-row".into())
            .w(gpui::px(200.))
            .h(gpui::px(32.))
            .on_hover(row_fade_listener(hs))
    }
}

fn probe(cx: &mut gpui::VisualTestContext, slot: &Rc<RefCell<Option<Entity<Tween>>>>) -> (f32, bool) {
    cx.update(|_, cx| {
        let t = slot.borrow().clone().expect("the row drew its hover tween");
        let t = t.read(cx);
        (t.value(), t.active())
    })
}

#[gpui::test]
fn a_row_hover_is_full_on_arrival_and_fades_out_over_hover(cx: &mut TestAppContext) {
    let slot = Rc::new(RefCell::new(None));
    let s = slot.clone();
    let t0 = Instant::now();
    set_virtual_now(Some(t0));
    let (_, cx) = cx.add_window_view(move |_, _| Host { tween: s });
    cx.run_until_parked();

    // The pointer arrives: the wash is already full, no tween running.
    let at = cx.debug_bounds("probe-row").expect("the row drew").center();
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.run_until_parked();
    let (v, active) = probe(cx, &slot);
    assert_eq!(v, 1.0, "hover-in is instant: the wash is full the frame the pointer arrives");
    assert!(!active, "and nothing keeps animating");

    // The pointer leaves: the wash fades out over the 150 ms hover token.
    cx.simulate_mouse_move(gpui::point(gpui::px(600.), gpui::px(400.)), None, Modifiers::none());
    cx.run_until_parked();
    let (v, active) = probe(cx, &slot);
    assert_eq!(v, 1.0, "leaving retargets from full, not from zero");
    assert!(active, "the fade out runs over HOVER");

    set_virtual_now(Some(t0 + Duration::from_millis(75)));
    let (v, active) = probe(cx, &slot);
    assert!(active && v > 0.0 && v < 1.0, "half way out it is between: {v}");

    set_virtual_now(Some(t0 + Duration::from_millis(160)));
    let (v, active) = probe(cx, &slot);
    assert_eq!(v, 0.0, "and it rests clear");
    assert!(!active);
    set_virtual_now(None);
}

/// Round 2, lane M (owner, Nov 27 2026: "it snaps so fast you don't feel like you interact with it"): a clickable list
/// row shows its press on the frame the button goes down, before the click lands, and eases it out over `ease::PRESS`
/// once the button comes up. The click itself is not delayed.
#[gpui::test]
fn a_list_row_acknowledges_a_press_at_once_and_eases_it_out(cx: &mut TestAppContext) {
    use gpui::ParentElement;
    use nova_kit::controls::ListRow;
    struct Rows(Rc<RefCell<u32>>);
    impl Render for Rows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let n = self.0.clone();
            div().w(gpui::px(300.)).child(div().debug_selector(|| "press-row".into()).child(ListRow::new("press-row", "A row").on_click(move |_, _, _| *n.borrow_mut() += 1)))
        }
    }
    cx.update(nova_kit::theme::init);
    let clicks = Rc::new(RefCell::new(0));
    let c = clicks.clone();
    let t0 = Instant::now();
    set_virtual_now(Some(t0));
    let (_, cx) = cx.add_window_view(move |_, _| Rows(c));
    cx.run_until_parked();
    let at = cx.debug_bounds("press-row").expect("the row drew").center();
    assert!(cx.debug_bounds("press-row-pressed").is_none(), "at rest: no press");

    cx.simulate_mouse_down(at, gpui::MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("press-row-pressed").is_some(), "the press shows on the frame the button goes down");
    assert_eq!(*clicks.borrow(), 0, "control: the click lands on release, as before");

    cx.simulate_mouse_up(at, gpui::MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*clicks.borrow(), 1, "the click is not delayed");
    assert!(cx.debug_bounds("press-row-pressed").is_some(), "the press eases out instead of vanishing");
    set_virtual_now(Some(t0 + nova_kit::motion::ease::PRESS.dur + Duration::from_millis(1)));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(cx.debug_bounds("press-row-pressed").is_none(), "and is gone once PRESS has run");
    set_virtual_now(None);
}

/// Press, check the `{sel}-pressed` marker shows at once and the click still lands on release, then that it eases out.
fn press_shows_and_eases_out(cx: &mut gpui::VisualTestContext, at_sel: &'static str, pressed: &'static str, clicks: &Rc<RefCell<u32>>, t0: Instant) {
    let at = cx.debug_bounds(at_sel).unwrap_or_else(|| panic!("{at_sel} drew")).center();
    assert!(cx.debug_bounds(pressed).is_none(), "{pressed}: at rest, no press");
    cx.simulate_mouse_down(at, gpui::MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds(pressed).is_some(), "{pressed}: the press shows on the frame the button goes down");
    assert_eq!(*clicks.borrow(), 0, "{pressed}: the click lands on release, as before");
    cx.simulate_mouse_up(at, gpui::MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*clicks.borrow(), 1, "{pressed}: the click is not delayed");
    assert!(cx.debug_bounds(pressed).is_some(), "{pressed}: the press eases out instead of vanishing");
    set_virtual_now(Some(t0 + nova_kit::motion::ease::PRESS.dur + Duration::from_millis(1)));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(cx.debug_bounds(pressed).is_none(), "{pressed}: gone once PRESS has run");
}

#[gpui::test]
fn a_chip_and_a_segment_acknowledge_a_press_at_once_and_ease_it_out(cx: &mut TestAppContext) {
    use gpui::ParentElement;
    use nova_kit::controls::{chip, Segmented};
    struct Both(Rc<RefCell<u32>>, Rc<RefCell<u32>>);
    impl Render for Both {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (a, b) = (self.0.clone(), self.1.clone());
            div()
                .w(gpui::px(400.))
                .flex()
                .flex_col()
                .child(div().debug_selector(|| "press-chip-at".into()).child(chip("press-chip", "Chip").on_click(move |_, _, _| *a.borrow_mut() += 1)))
                .child(Segmented::view("press-seg", ["One", "Two"], 0).on_change(move |_, _, _| *b.borrow_mut() += 1))
        }
    }
    cx.update(nova_kit::theme::init);
    let (chips, segs) = (Rc::new(RefCell::new(0)), Rc::new(RefCell::new(0)));
    let (a, b) = (chips.clone(), segs.clone());
    let t0 = Instant::now();
    set_virtual_now(Some(t0));
    let (_, cx) = cx.add_window_view(move |_, _| Both(a, b));
    cx.run_until_parked();
    press_shows_and_eases_out(cx, "press-chip-at", "press-chip-pressed", &chips, t0);
    let t1 = t0 + Duration::from_secs(1);
    set_virtual_now(Some(t1));
    press_shows_and_eases_out(cx, "press-seg-seg1", "press-seg-seg1-pressed", &segs, t1);
    set_virtual_now(None);
}

/// Max, Nov 29 2026 ("when clicking things getting some sort of click feedback"): a menu row and the overlay's glyph
/// button press like every other row and pill, a tint on the way down that eases out.
#[gpui::test]
fn a_menu_row_and_a_glyph_button_acknowledge_a_press_at_once_and_ease_it_out(cx: &mut TestAppContext) {
    use gpui::ParentElement;
    use nova_kit::controls::menu_row;
    use nova_kit::overlays::GlyphButton;
    struct Both(Rc<RefCell<u32>>, Rc<RefCell<u32>>);
    impl Render for Both {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let (a, b) = (self.0.clone(), self.1.clone());
            div()
                .w(gpui::px(300.))
                .flex()
                .flex_col()
                .child(div().debug_selector(|| "press-menu-at".into()).child(menu_row("press-menu", "Open", cx).on_click(move |_, _, _| *a.borrow_mut() += 1)))
                .child(div().debug_selector(|| "press-glyph-at".into()).child(GlyphButton::primary("press-glyph", "Retry").on_click(move |_, _, _| *b.borrow_mut() += 1)))
        }
    }
    cx.update(nova_kit::theme::init);
    let (menus, glyphs) = (Rc::new(RefCell::new(0)), Rc::new(RefCell::new(0)));
    let (a, b) = (menus.clone(), glyphs.clone());
    let t0 = Instant::now();
    set_virtual_now(Some(t0));
    let (_, cx) = cx.add_window_view(move |_, _| Both(a, b));
    cx.run_until_parked();
    press_shows_and_eases_out(cx, "press-menu-at", "press-menu-pressed", &menus, t0);
    let t1 = t0 + Duration::from_secs(1);
    set_virtual_now(Some(t1));
    press_shows_and_eases_out(cx, "press-glyph-at", "press-glyph-pressed", &glyphs, t1);
    set_virtual_now(None);
}
