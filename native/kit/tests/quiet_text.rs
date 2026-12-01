//! #1029: the quiet text button (adopted from the PR 1264 review): tab stop, hit box, disabled, ink table, arrow gap.
use std::cell::RefCell;
use std::rc::Rc;

use gpui::{div, point, Context, InteractiveElement, IntoElement, KeyUpEvent, Keystroke, Modifiers, ParentElement, Render, Styled, TestAppContext, VisualTestContext, Window};
use nova_kit::controls::{focus, Button, ButtonKind};
use nova_kit::theme::ActiveTheme;

type Log = Rc<RefCell<Vec<String>>>;

struct Host {
    log: Log,
    focus: gpui::FocusHandle,
}
impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (a, b) = (self.log.clone(), self.log.clone());
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(|ev, window, cx| {
                if focus::tab_keys(ev, window, cx) {
                    cx.stop_propagation();
                }
            })
            .p(gpui::px(40.))
            .flex()
            .flex_col()
            .items_start()
            .gap(gpui::px(40.))
            .child(div().debug_selector(|| "w-mark".into()).child(Button::quiet_text("mark", "Mark all read").on_click(move |_, _, _| a.borrow_mut().push("mark".into()))))
            .child(div().debug_selector(|| "w-dead".into()).child(Button::quiet_text("dead", "Dead").disabled()))
            .child(div().debug_selector(|| "w-open".into()).child(Button::quiet_text("open", "Open").arrow().on_click(move |_, _, _| b.borrow_mut().push("open".into()))))
    }
}

fn key(cx: &mut VisualTestContext, k: &'static str) {
    cx.simulate_keystrokes(k);
    let ks = Keystroke::parse(k).unwrap();
    cx.update(|window, cx| window.dispatch_event(gpui::PlatformInput::KeyUp(KeyUpEvent { keystroke: ks }), cx));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn host(cx: &mut TestAppContext) -> (Log, &mut VisualTestContext) {
    cx.update(nova_kit::theme::init);
    let log: Log = Rc::default();
    let l = log.clone();
    let (view, cx) = cx.add_window_view(move |_, cx| Host { log: l, focus: cx.focus_handle() });
    cx.update(|window, cx| {
        let f = view.read(cx).focus.clone();
        window.focus(&f, cx);
        window.draw(cx).clear(cx);
    });
    (log, cx)
}

fn ref_px(v: gpui::Pixels) -> f32 {
    f32::from(v) / f32::from(nova_kit::units::u(1.))
}

/// Lens 2: Tab reaches a quiet button, skips a disabled one, and Enter clicks it.
#[gpui::test]
fn quiet_is_a_tab_stop_and_enter_clicks(cx: &mut TestAppContext) {
    let (log, cx) = host(cx);
    key(cx, "tab");
    key(cx, "enter");
    key(cx, "tab");
    key(cx, "enter");
    assert_eq!(*log.borrow(), vec!["mark", "open"], "Tab: mark, (skip disabled), open");
}

/// The click lands on the words, and a near miss 4 px above them still lands: the clickable box is
/// [`nova_kit::controls::QUIET_HIT_H`] tall with the words centred in it.
#[gpui::test]
fn quiet_hit_target(cx: &mut TestAppContext) {
    let (log, cx) = host(cx);
    let (m, w) = (cx.debug_bounds("w-mark").unwrap(), cx.debug_bounds("mark-label").unwrap());
    cx.simulate_click(w.center(), Modifiers::none());
    cx.run_until_parked();
    cx.simulate_click(point(w.center().x, w.top() - nova_kit::units::u(4.)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*log.borrow(), vec!["mark", "mark"], "the centre click and the 4 px near miss both land");
    assert!((ref_px(m.size.height) - nova_kit::controls::QUIET_HIT_H).abs() < 0.01, "a 24 px clickable box, got {:.2}", ref_px(m.size.height));
    assert!(((w.top() - m.top()) - (m.bottom() - w.bottom())).abs() < nova_kit::units::u(0.5), "the words centred: {w:?} in {m:?}");
}

/// The open arrow sits [`nova_kit::icons::OPEN_GAP`] after the drawn words.
#[gpui::test]
fn quiet_arrow_is_open_gap_after_the_words(cx: &mut TestAppContext) {
    let (_, cx) = host(cx);
    let (w, a) = (cx.debug_bounds("open-label").unwrap(), cx.debug_bounds("open-arrow").unwrap());
    let gap = ref_px(a.left() - w.right());
    assert!((gap - nova_kit::icons::OPEN_GAP).abs() < 0.01, "arrow gap {gap:.2}, want OPEN_GAP {}", nova_kit::icons::OPEN_GAP);
}

/// The quiet label is painted in meta ink (text-3) at rest and text-1 on full hover: the colour render hands the label
/// and the arrow ([`Button::label_ink`]), not the reported [`Button::ink`].
#[gpui::test]
fn quiet_label_is_painted_in_meta_ink(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let t = cx.update(|cx| cx.theme().clone());
    let q = Button::quiet_text("q", "q");
    assert_eq!(q.label_ink(&t, 0.0), t.text3, "painted text-3 at rest");
    assert_eq!(q.label_ink(&t, 1.0), t.text1, "painted text-1 on hover");
    assert_eq!(Button::new("t", ButtonKind::Text).label("t").label_ink(&t, 0.0), t.text1, "the plain Text kind paints text-1");
}

/// Disabled quiet stays inert under a click.
#[gpui::test]
fn disabled_quiet_is_inert(cx: &mut TestAppContext) {
    let (log, cx) = host(cx);
    let d = cx.debug_bounds("w-dead").unwrap();
    cx.simulate_click(d.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(log.borrow().is_empty());
}

/// Lens 1: `ink()` reproduces the pre-PR per-kind table exactly (origin/main render match arms).
#[gpui::test]
fn ink_matches_the_old_table(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let t = cx.update(|cx| cx.theme().clone());
    let k = |k| Button::new("x", k).label("x").ink(&t);
    assert_eq!(k(ButtonKind::Primary), t.bg, "UI-RULES section 4: the ink primary's label is bg");
    assert_eq!(k(ButtonKind::Secondary), t.text1);
    assert_eq!(k(ButtonKind::Destructive), t.bad_text);
    assert_eq!(k(ButtonKind::Text), t.text1);
    assert_eq!(k(ButtonKind::Icon), t.text3);
    assert_eq!(k(ButtonKind::Send), t.send_glyph);
    assert_eq!(k(ButtonKind::Quiet), t.text1);
    assert_eq!(Button::quiet_text("q", "q").ink(&t), t.text3);
    // .arrow() on a non-quiet button keeps that kind's ink.
    assert_eq!(Button::secondary("s", "s").arrow().ink(&t), t.text1);
}
