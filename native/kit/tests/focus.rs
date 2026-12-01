//! Keyboard focus (interaction review blocker 1): Tab and Shift+Tab move through the controls in
//! drawing order, an unwired button is not a stop, Enter clicks the focused button, Space flips a
//! focused toggle and arrows step a focused slider.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    div, AppContext, Context, InteractiveElement, IntoElement, KeyUpEvent, Keystroke, ParentElement, Render, Styled, TestAppContext,
    VisualTestContext, Window,
};
use nova_kit::controls::{focus, Button, Slider, Toggle};

type Log = Rc<RefCell<Vec<String>>>;

struct Host {
    log: Log,
    focus: gpui::FocusHandle,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (a, b, t, s) = (self.log.clone(), self.log.clone(), self.log.clone(), self.log.clone());
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(|ev, window, cx| {
                if focus::tab_keys(ev, window, cx) {
                    cx.stop_propagation();
                }
            })
            .flex()
            .flex_col()
            .child(Button::secondary("a", "A").on_click(move |_, _, _| a.borrow_mut().push("a".into())))
            .child(Button::secondary("dead", "Not wired"))
            .child(Button::secondary("b", "B").on_click(move |_, _, _| b.borrow_mut().push("b".into())))
            .child(Toggle::new("t", false).on_change(move |on, _, _| t.borrow_mut().push(format!("toggle {on}"))))
            .child(Slider::new("s", 0.5, 10, 100.).on_change(move |v, _, _| s.borrow_mut().push(format!("slider {v:.1}"))))
    }
}

fn key(cx: &mut VisualTestContext, k: &'static str) {
    cx.simulate_keystrokes(k);
    let ks = Keystroke::parse(k).unwrap();
    cx.update(|window, cx| {
        window.dispatch_event(gpui::PlatformInput::KeyUp(KeyUpEvent { keystroke: ks }), cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

#[gpui::test]
fn tab_moves_focus_and_keys_activate(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let log: Log = Rc::default();
    let l = log.clone();
    let (view, cx) = cx.add_window_view(move |_, cx| Host { log: l, focus: cx.focus_handle() });
    cx.update(|window, cx| {
        let f = view.read(cx).focus.clone();
        window.focus(&f, cx);
        window.draw(cx).clear(cx);
    });
    key(cx, "tab");
    key(cx, "enter");
    key(cx, "tab");
    key(cx, "enter");
    key(cx, "shift-tab");
    key(cx, "space");
    key(cx, "tab");
    key(cx, "tab");
    key(cx, "space");
    key(cx, "tab");
    key(cx, "right");
    assert_eq!(
        *log.borrow(),
        vec!["a", "b", "a", "toggle true", "slider 0.6"],
        "Tab skips the unwired button, Enter and Space click, Space flips the toggle, Right steps the slider"
    );
}

/// #1029: every kit control that takes the keyboard, wired, in a column (each in a host the ring is measured against).
struct Rings {
    focus: gpui::FocusHandle,
    composer: gpui::Entity<nova_kit::controls::Composer>,
}

impl Render for Rings {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        use nova_kit::controls::{chip, ListRow, Segmented};
        use nova_kit::overlays::GlyphButton;
        let host = |name: &'static str, e: gpui::AnyElement| div().debug_selector(move || name.into()).child(e);
        div()
            .size_full()
            .p(gpui::px(20.))
            .track_focus(&self.focus)
            .on_key_down(|ev, window, cx| {
                if focus::tab_keys(ev, window, cx) {
                    cx.stop_propagation();
                }
            })
            .flex()
            .flex_col()
            .items_start()
            .gap(gpui::px(12.))
            .child(host("h-chip", chip("r-chip", "Design").on_click(|_, _, _| {}).into_any_element()))
            .child(host("h-toggle", Toggle::new("r-toggle", false).on_change(|_, _, _| {}).into_any_element()))
            .child(host("h-seg", Segmented::view("r-seg", ["Day", "Week"], 0).on_change(|_, _, _| {}).into_any_element()))
            .child(host("h-row", ListRow::new("r-row", "Inbox").on_click(|_, _, _| {}).into_any_element()).w(gpui::px(200.)))
            .child(host("h-slider", Slider::new("r-slider", 0.5, 10, 100.).on_change(|_, _, _| {}).into_any_element()))
            .child(host("h-glyph", GlyphButton::secondary("r-glyph", "Retry").on_click(|_, _, _| {}).into_any_element()))
            .child(host("h-glyph-pill", GlyphButton::primary("r-glyph-pill", "Start").pill().on_click(|_, _, _| {}).into_any_element()))
            .child(div().w(gpui::px(600.)).child(self.composer.clone()))
    }
}

/// #1029: each focused kit control draws its keyboard ring as its own band (like the button, PR 1264), never the
/// shadow ring GPUI paints as a filled block: no fill, 2 px wide, 2 px outside the control, with the control's own
/// corner radius (the chip a pill, the toggle round, the segmented track 7, a row 12, the slider a pill round its
/// 21 px box, the composer's model chip 6, a glyph button 7 or a pill).
#[gpui::test]
fn every_focused_control_draws_a_thin_ring_on_its_own_shape(cx: &mut TestAppContext) {
    use nova_kit::controls::{Composer, ComposerConfig};
    use nova_kit::motion::ToggleGeometry;
    use nova_kit::units::radius;
    cx.update(nova_kit::init);
    let (view, cx) = cx.add_window_view(|_, cx| {
        let config = ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "claude-sonnet".into(), mentions: Default::default(), commands: Default::default() };
        Rings { focus: cx.focus_handle(), composer: cx.new(|cx| Composer::new("cmp", config, cx)) }
    });
    cx.update(|window, cx| {
        let f = view.read(cx).focus.clone();
        window.focus(&f, cx);
        window.draw(cx).clear(cx);
    });
    // Review 12 section 4 (Max, Nov 24): the chat box holds no model; the picker is the strip's last item, under the
    // box, so the composer has no model ring to reach (contract change: "cmp-model" was the eighth control).
    let want: [(&str, &str, f32); 7] = [
        ("h-chip", "r-chip-focus-ring", 15.0),
        ("h-toggle", "r-toggle-focus-ring", ToggleGeometry::SCREEN.track_radius()),
        // Contract change (walk r4, owner Nov 28, shot 05): the segmented track is a pill, so its ring rounds as one (was 7).
        ("h-seg", "r-seg-focus-ring", nova_kit::controls::segmented_corners().0),
        ("h-row", "r-row-focus-ring", radius::ROW),
        ("h-slider", "r-slider-focus-ring", 10.5),
        ("h-glyph", "r-glyph-focus-ring", radius::BUTTON),
        ("h-glyph-pill", "r-glyph-pill-focus-ring", 14.0),
    ];
    let mut seen = std::collections::BTreeSet::new();
    for k in std::iter::repeat_n("tab", 16).chain(std::iter::repeat_n("shift-tab", 16)) {
        key(cx, k);
        for (host, sel, r) in want {
            let Some(ring) = cx.debug_bounds(sel) else { continue };
            let b = cx.debug_bounds(host).unwrap_or_else(|| panic!("{host} is drawn"));
            let s = focus::drawn_ring(sel).unwrap_or_else(|| panic!("{sel} recorded"));
            assert_eq!(s.fill, None, "{sel}: a band, not a filled block: {s:?}");
            assert_eq!((s.width, s.offset), (2.0, 2.0), "{sel}: 2 px wide, 2 px out: {s:?}");
            assert_eq!(s.radius, r, "{sel}: the control's own corner radius");
            let d = |a: gpui::Pixels, b: gpui::Pixels| f32::from(a) - f32::from(b);
            let out = [d(b.left(), ring.left()), d(ring.right(), b.right()), d(b.top(), ring.top()), d(ring.bottom(), b.bottom())];
            assert!(out.iter().all(|o| (o - 2.0).abs() < 0.01), "{sel} sits 2 px outside {host}: {out:?} ({ring:?} vs {b:?})");
            seen.insert(sel);
        }
    }
    let all: std::collections::BTreeSet<&str> = want.iter().map(|w| w.1).collect();
    assert_eq!(seen, all, "every control draws its ring when the keyboard reaches it");
}

/// Walk r4 lane S, 08 ("what's this blue outline? Reason Machines doesn't do that"): a control the pointer pressed keeps
/// no ring when a shortcut key comes next; only Tab (or Shift+Tab) brings the keyboard ring back.
#[gpui::test]
fn a_shortcut_after_a_click_draws_no_ring_only_tab_does(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let log: Log = Rc::default();
    let l = log.clone();
    let (view, cx) = cx.add_window_view(move |_, cx| Host { log: l, focus: cx.focus_handle() });
    cx.update(|window, cx| {
        let f = view.read(cx).focus.clone();
        window.focus(&f, cx);
        window.draw(cx).clear(cx);
    });
    key(cx, "tab");
    assert!(cx.debug_bounds("a-focus-ring").is_some(), "control: Tab draws the ring on the first button");
    let a = cx.debug_bounds("a-focus-ring").unwrap().center();
    cx.simulate_click(a, gpui::Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(cx.debug_bounds("a-focus-ring").is_none(), "a click shows no ring");
    key(cx, "cmd-k");
    assert!(cx.debug_bounds("a-focus-ring").is_none(), "a shortcut after the click brings no ring back");
    key(cx, "shift-tab");
    key(cx, "tab");
    assert!(cx.debug_bounds("a-focus-ring").is_some(), "Tab brings it back");
}
