//! Max's review 15 (Nov 24: "the + menu lags a little"): building the menu costs about 2 ms (a debug build, 12 opens),
//! so the lag was its timing. The + opened on the release, and every popover was drawn once invisible to be measured,
//! then placed, then faded in. Now the + opens on the press, and a menu (whose size its rows give) is placed and
//! shown on the first frame after it. Other popovers keep the measured path, and tooltips are GPUI's own.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{div, point, px, AppContext as _, Bounds, Context, Entity, IntoElement, InteractiveElement, Modifiers, MouseButton, ParentElement, Pixels, Render, Styled, TestAppContext, VisualTestContext, Window};
use nova_kit::controls::composer::{Composer, ComposerConfig};
use nova_kit::overlays::{self, Align, KitTooltip, MenuEntry, MenuItem, Overlay, Placement, Rect, Side};

struct Root(Entity<Composer>);
impl Render for Root {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .justify_between()
            .child(div().id("tip-target").debug_selector(|| "tip-target".into()).w(px(80.)).h(px(24.)).kit_tooltip("Search"))
            .child(self.0.clone())
            .child(overlays::layer(cx))
    }
}

fn at(t0: Instant, ms: u64) {
    nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
}

/// One frame of the layer, as the app's animation frame draws it (a test window draws only what is refreshed).
fn frame(cx: &mut VisualTestContext) {
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx)
    });
}

fn rect_of(b: Bounds<Pixels>) -> Rect {
    Rect::new(f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height))
}

fn near(a: Rect, b: Rect, tol: f32) -> bool {
    (a.x - b.x).abs() <= tol && (a.y - b.y).abs() <= tol && (a.w - b.w).abs() <= tol && (a.h - b.h).abs() <= tol
}

fn window(w: f32, h: f32, cx: &mut TestAppContext) -> (Entity<Root>, &mut VisualTestContext) {
    cx.update(nova_kit::init);
    let (root, vcx) = cx.add_window_view(|_, cx| {
        let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "Sonnet".into(), mentions: Rc::new(vec![]), commands: Default::default() };
        Root(cx.new(|cx| Composer::new("p", config, cx)))
    });
    vcx.simulate_resize(gpui::size(px(w), px(h)));
    let weak = root.read_with(vcx, |r, _| r.0.downgrade());
    root.update(vcx, |r, cx| {
        r.0.update(cx, |c, _| {
            c.on_add = Some(Rc::new(move |rect, window, cx| {
                nova_scenes::chat::view::open_add_menu(weak.clone(), false, None, rect, window, cx);
            }));
        })
    });
    vcx.run_until_parked();
    frame(vcx);
    frame(vcx);
    (root, vcx)
}

/// The popover on screen now, checked against where it rests: drawn on the first frame (no measuring frame), inside
/// the window, growing from its placed box (scale .9 to 1 since Nov 28 2026, was .94, before that .98), and at rest exactly on it,
/// never re-placed.
/// A menu cut to the window scrolls inside its surface; a headless window does not draw that surface's entrance through
/// (old and new paths alike), so for it only the placing is checked.
fn shows_on_the_first_frame(what: &str, size: (f32, f32), t0: Instant, cx: &mut VisualTestContext) {
    shown(what, size, t0, true, cx);
}

fn shown(what: &str, size: (f32, f32), t0: Instant, settles: bool, cx: &mut VisualTestContext) {
    at(t0, 0);
    frame(cx);
    let (first, side) = cx.update(|_, cx| overlays::placed(cx)).unwrap_or_else(|| panic!("{what} at {size:?}: placed on the first frame after it opened"));
    let drawn = rect_of(cx.debug_bounds("overlay-surface").unwrap_or_else(|| panic!("{what} at {size:?}: its surface is drawn on that frame")));
    assert!(first.x >= 0. && first.y >= 0. && first.x + first.w <= size.0 && first.y + first.h <= size.1, "{what} at {size:?}: inside the window: {first:?}");
    // Contract change (walk r3, Nov 28: menus scale from .9, was .94, so the grow reads and its motion blur has
    // something to smear): the first frame may sit up to the new 10 % from its place.
    assert!(near(drawn, first, first.w.max(first.h) * 0.10 + 1.0), "{what} at {size:?}: the first frame grows from its placed box: {drawn:?} against {first:?}");
    for ms in [16, 48, 96, 200, 400] {
        at(t0, ms);
        frame(cx);
        assert_eq!(cx.update(|_, cx| overlays::placed(cx)), Some((first, side)), "{what} at {size:?}: never re-placed ({ms} ms)");
    }
    let rest = rect_of(cx.debug_bounds("overlay-surface").expect("still open"));
    assert!(!settles || near(rest, first, 0.5), "{what} at {size:?}: at rest on its placed box: {rest:?} against {first:?}");
}

#[gpui::test]
fn the_plus_menu_opens_on_the_press_and_shows_on_the_next_frame(cx: &mut TestAppContext) {
    plus_menu((1280., 800.), cx);
}

#[gpui::test]
fn the_plus_menu_opens_on_the_press_and_shows_on_the_next_frame_at_720(cx: &mut TestAppContext) {
    plus_menu((720., 720.), cx);
}

/// One app per window size: the overlay layer is the app's one.
fn plus_menu(size: (f32, f32), cx: &mut TestAppContext) {
    {
        let (_root, cx) = window(size.0, size.1, cx);
        let t0 = Instant::now();
        at(t0, 0);
        let plus = cx.debug_bounds("p-add").expect("the + button").center();
        let reads = nova_scenes::pages::foundations::composer::model_reads();
        cx.simulate_mouse_down(plus, MouseButton::Left, Modifiers::none());
        assert_eq!(
            cx.update(|_, cx| overlays::open_id(cx)).as_deref(),
            Some(nova_scenes::pages::foundations::composer::ID),
            "{size:?}: the press opens the + menu (not the release)"
        );
        shows_on_the_first_frame("the + menu", size, t0, cx);
        assert_eq!(nova_scenes::pages::foundations::composer::model_reads() - reads, 1, "{size:?}: one read of the model list per open");
        cx.simulate_mouse_up(plus, MouseButton::Left, Modifiers::none());
        assert!(cx.update(|_, cx| overlays::open_id(cx)).is_some(), "{size:?}: the release keeps it open");
        // A second press on the + closes it, through the layer's catcher.
        cx.simulate_mouse_down(plus, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(plus, MouseButton::Left, Modifiers::none());
        assert!(cx.update(|_, cx| overlays::open_id(cx)).is_none(), "{size:?}: a second press closes it");
        nova_kit::motion::set_virtual_now(None);
    }
}

/// Every menu takes the same path (a select, a row menu); a popover of unknown size is still placed, by its measure.
#[gpui::test]
fn other_menus_show_on_their_first_frame_and_other_popovers_still_measure(cx: &mut TestAppContext) {
    others((1280., 800.), cx);
}

#[gpui::test]
fn other_menus_show_on_their_first_frame_and_other_popovers_still_measure_at_720(cx: &mut TestAppContext) {
    others((720., 720.), cx);
}

fn others(size: (f32, f32), cx: &mut TestAppContext) {
    {
        let (_root, cx) = window(size.0, size.1, cx);
        let t0 = Instant::now();
        let anchor = Rect::new(size.0 - 120., 40., 100., 28.);
        cx.update(|w, cx| {
            overlays::open_select("lang", anchor, ["English", "Deutsch", "Français", "日本語"].map(Into::into).to_vec(), Some(0), |_, _, _| {}, w, cx);
        });
        shows_on_the_first_frame("a select", size, t0, cx);
        cx.update(|w, cx| overlays::close_all(w, cx));
        let entries = (0..30).map(|i| MenuEntry::Item(MenuItem::new(format!("r{i}"), overlays::Lead::None, format!("Row {i}")))).collect();
        let low = Rect::new(20., size.1 - 60., 28., 28.);
        cx.update(|w, cx| {
            overlays::open_menu("long", low, Placement::new(Side::Top, Align::Start), 220., entries, None, None, w, cx);
        });
        shown("a menu taller than the room", size, t0, false, cx);
        cx.update(|w, cx| overlays::close_all(w, cx));

        let plain = Overlay::popover("plain", anchor, Placement::new(Side::Bottom, Align::End), |_, _| div().w(px(200.)).h(px(90.)).into_any_element());
        cx.update(|w, cx| overlays::open(plain, w, cx));
        at(t0, 600);
        frame(cx);
        at(t0, 616);
        frame(cx);
        let (r, _) = cx.update(|_, cx| overlays::placed(cx)).expect("then placed");
        assert!(r.x >= 0. && r.x + r.w <= size.0 && (r.w - 200.).abs() < 2., "{size:?}: placed inside the window at its size: {r:?}");
        cx.update(|w, cx| overlays::close_all(w, cx));
        nova_kit::motion::set_virtual_now(None);

        // Tooltips are GPUI's, not the layer's: still shown after their delay over the control.
        let tip = cx.debug_bounds("tip-target").expect("the tooltip's control").center();
        cx.simulate_mouse_move(tip, None, Modifiers::none());
        cx.executor().advance_clock(Duration::from_millis(600));
        cx.run_until_parked();
        frame(cx);
        let t = cx.debug_bounds("tooltip-Search").expect("the tooltip shows");
        assert!(t.origin.x >= px(0.) && t.origin.x + t.size.width <= px(size.0), "{size:?}: the tooltip is inside the window: {t:?}");
        cx.simulate_mouse_move(point(px(size.0 / 2.), px(size.1 / 2.)), None, Modifiers::none());
    }
}

/// The one draw after a menu opens places it: opened and drawn inside one update, so no second draw (a test window's
/// animation frame) can stand in for the measuring one.
#[gpui::test]
fn a_menu_is_placed_by_the_one_draw_after_it_opens(cx: &mut TestAppContext) {
    let (_root, cx) = window(1280., 800., cx);
    let anchor = Rect::new(1160., 40., 100., 28.);
    let placed = cx.update(|w, cx| {
        overlays::open_select("lang", anchor, ["English", "Deutsch"].map(Into::into).to_vec(), Some(0), |_, _, _| {}, w, cx);
        w.refresh();
        w.draw(cx).clear(cx);
        overlays::placed(cx)
    });
    let (r, _) = placed.expect("placed by the first draw, with no measuring frame before it");
    assert!(r.x >= 0. && r.x + r.w <= 1280. && r.y >= anchor.y + anchor.h, "under its trigger, inside the window: {r:?}");
}
