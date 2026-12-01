//! #333: the button press tween and async-feedback ladder on a virtual clock, plus the frozen
//! scene poses the `i-button-states` shots render.

use std::time::{Duration, Instant};

use gpui::{div, px, Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext, Window};
use nova_kit::controls::{Button, ButtonKind, Shot};
use nova_kit::theme::ActiveTheme;
use nova_kit::motion::{button_shake_x, set_virtual_now, ButtonMotion, ButtonPose};

fn at(t0: Instant, ms: u64) {
    set_virtual_now(Some(t0 + Duration::from_millis(ms)));
}

#[test]
fn a_button_press_retargets_without_a_jump() {
    let t0 = Instant::now();
    at(t0, 0);
    let mut m = ButtonMotion::new();
    m.press(false);
    // Half way through the 100 ms press tier (UI-RULES section 10 retuned it from 80).
    at(t0, 50);
    let mid = m.press_amount();
    assert!(mid > 0.3 && mid < 0.9, "mid-press on the 100 ms tier: {mid}");
    m.release(false);
    let at_release = m.press_amount();
    assert!((at_release - mid).abs() < 1e-4, "the release starts from the press pose: {mid} -> {at_release}");
    at(t0, 50 + 150);
    assert!(m.press_amount() < 0.02, "back at rest over the 150 ms hover tier");
    set_virtual_now(None);
}

#[test]
fn the_button_ladder_honours_the_spinner_delay_and_minimum() {
    let t0 = Instant::now();
    at(t0, 0);
    let mut m = ButtonMotion::new();
    assert_eq!(m.next_wake(t0), None, "resting buttons schedule nothing");
    m.begin();
    at(t0, 149);
    assert_eq!(m.pose(t0 + Duration::from_millis(149), false, false), ButtonPose::Pending { spinner: false });
    at(t0, 150);
    assert_eq!(m.pose(t0 + Duration::from_millis(150), false, false), ButtonPose::Pending { spinner: true });
    m.resolve(true, t0 + Duration::from_millis(200));
    at(t0, 549);
    assert_eq!(m.pose(t0 + Duration::from_millis(549), false, false), ButtonPose::Pending { spinner: true }, "the 400 ms minimum is not up yet");
    at(t0, 550);
    assert_eq!(m.pose(t0 + Duration::from_millis(550), false, false), ButtonPose::Success { draw: 0.0 });
    at(t0, 550 + 90);
    match m.pose(t0 + Duration::from_millis(640), false, false) {
        ButtonPose::Success { draw } => assert!(draw > 0.3 && draw < 1.0, "mid draw-in: {draw}"),
        p => panic!("still drawing: {p:?}"),
    }
    at(t0, 550 + 180);
    assert_eq!(m.pose(t0 + Duration::from_millis(730), false, false), ButtonPose::Success { draw: 1.0 });
    at(t0, 550 + 600);
    assert_eq!(m.pose(t0 + Duration::from_millis(1150), false, false), ButtonPose::Idle, "the hold ends and the button rests");
    set_virtual_now(None);
}

#[test]
fn a_fast_answer_skips_the_spinner_and_a_late_one_keeps_the_minimum() {
    let t0 = Instant::now();
    at(t0, 0);
    let mut fast = ButtonMotion::new();
    fast.begin();
    at(t0, 50);
    fast.resolve(true, t0 + Duration::from_millis(50));
    assert!(matches!(fast.pose(t0 + Duration::from_millis(50), false, false), ButtonPose::Success { .. }), "no spinner for a fast answer");
    at(t0, 0);
    let mut late = ButtonMotion::new();
    late.begin();
    at(t0, 300);
    late.resolve(true, t0 + Duration::from_millis(300));
    assert_eq!(late.pose(t0 + Duration::from_millis(549), false, false), ButtonPose::Pending { spinner: true }, "shown at 150, minimum runs to 550");
    assert!(matches!(late.pose(t0 + Duration::from_millis(550), false, false), ButtonPose::Success { .. }));
    set_virtual_now(None);
}

#[test]
fn the_button_error_shakes_holds_and_pauses_while_attentive() {
    let t0 = Instant::now();
    at(t0, 0);
    let mut m = ButtonMotion::new();
    m.begin();
    m.resolve(false, t0);
    at(t0, 60);
    match m.pose(t0 + Duration::from_millis(60), false, false) {
        ButtonPose::Error { shake } => assert!(shake.abs() > 0.5, "early-shake offset: {shake}"),
        p => panic!("shaking: {p:?}"),
    }
    at(t0, 320);
    assert_eq!(m.pose(t0 + Duration::from_millis(320), false, false), ButtonPose::Error { shake: 0.0 }, "the shake lands back at rest");
    at(t0, 4000);
    assert_eq!(m.pose(t0 + Duration::from_millis(4000), true, false), ButtonPose::Error { shake: 0.0 }, "hovered: the hold pauses");
    assert_eq!(m.next_wake(t0 + Duration::from_millis(4000)), None, "a paused hold schedules nothing");
    at(t0, 8000);
    assert_eq!(m.pose(t0 + Duration::from_millis(8000), true, false), ButtonPose::Error { shake: 0.0 }, "still held while hovered");
    at(t0, 8000);
    assert_eq!(m.pose(t0 + Duration::from_millis(8000), false, false), ButtonPose::Error { shake: 0.0 }, "the release resumes the hold");
    // Attention froze the countdown from 4000 to 8000 and the resume adds the 600 ms grace, so
    // the hold ends at 8600.
    at(t0, 8599);
    assert_eq!(m.pose(t0 + Duration::from_millis(8599), false, false), ButtonPose::Error { shake: 0.0 });
    at(t0, 8600);
    assert_eq!(m.pose(t0 + Duration::from_millis(8600), false, false), ButtonPose::Idle);
    set_virtual_now(None);
}

#[test]
fn reduced_motion_keeps_the_states_without_the_movement() {
    let t0 = Instant::now();
    at(t0, 0);
    let mut m = ButtonMotion::new();
    m.press(true);
    at(t0, 100);
    assert_eq!(m.press_amount(), 1.0, "the press value still lands; the render zeroes scale and translate under reduced motion");
    m.begin();
    at(t0, 200);
    m.resolve(true, t0 + Duration::from_millis(200));
    at(t0, 640);
    assert_eq!(m.pose(t0 + Duration::from_millis(640), false, true), ButtonPose::Success { draw: 1.0 }, "the check is simply present");
    let mut e = ButtonMotion::new();
    at(t0, 1000);
    e.begin();
    e.resolve(false, t0 + Duration::from_millis(1000));
    at(t0, 1160);
    assert_eq!(e.pose(t0 + Duration::from_millis(1160), false, true), ButtonPose::Error { shake: 0.0 }, "no shake under reduced motion");
    set_virtual_now(None);
}

#[test]
fn the_shake_keyframes_hit_their_stops() {
    assert_eq!(button_shake_x(0.0), 0.0);
    assert_eq!(button_shake_x(0.2), -3.0);
    assert_eq!(button_shake_x(0.4), 3.0);
    assert_eq!(button_shake_x(0.6), -2.0);
    assert_eq!(button_shake_x(0.8), 2.0);
    assert_eq!(button_shake_x(1.0), 0.0);
    assert!(button_shake_x(0.22) < 0.0, "just past the -3 px stop it is still negative");
}

struct ShotRow;

impl Render for ShotRow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div().debug_selector(|| "rest".into()).child(
                    Button::secondary("shot-rest", "Save").on_async(|_, _, _| async { Ok::<(), std::convert::Infallible>(()) }),
                ),
            )
            .child(
                div().debug_selector(|| "load".into()).child(
                    Button::secondary("shot-load", "Save")
                        .on_async(|_, _, _| async { Ok::<(), std::convert::Infallible>(()) })
                        .pose(Shot::Loading),
                ),
            )
            .child(
                div().debug_selector(|| "press".into()).child(
                    Button::primary("shot-press", "Save").on_click(|_, _, _| {}).pose(Shot::Pressed),
                ),
            )
    }
}

#[gpui::test]
fn an_async_button_keeps_its_width_and_draws_the_frozen_poses(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (_v, cx) = cx.add_window_view(|_, _| ShotRow);
    cx.run_until_parked();
    let (rest, load, press) = (cx.debug_bounds("rest").unwrap(), cx.debug_bounds("load").unwrap(), cx.debug_bounds("press").unwrap());
    assert_eq!(rest.size.width, load.size.width, "the spinner takes the reserved slot, not the layout");
    // Contract change (review 14, Max Nov 24 2026): the small button is 28.
    assert_eq!(rest.size.height, px(nova_kit::controls::PillSize::Small.height()));
    assert_eq!(press.size.height, px(nova_kit::controls::PillSize::Small.height()));
}

/// UI-RULES section 4 (batch 2): a role sets the height and padding; every labelled button has the one 10 px radius.
/// Frequent is 28; Popup (dialogs, card footers) is 32, and Hero 40 is retired to 32.
#[test]
fn each_role_sets_its_height_and_padding_at_one_radius() {
    use nova_kit::controls::ButtonRole;
    use nova_kit::units::sp;
    let got = [ButtonRole::Frequent, ButtonRole::Popup, ButtonRole::Hero, ButtonRole::Standalone]
        .map(|r| (r.height(), r.padding(), r.radius(r.height())));
    assert_eq!(
        got,
        [(28.0, sp::sp_6, 14.0), (32.0, sp::sp_10, 16.0), (32.0, sp::sp_10, 16.0), (28.0, sp::sp_7, 14.0)],
        "review 14 (Max, Nov 24 2026): Frequent 28, Popup and Hero 32 with padding 20, Standalone 28; every button a full pill"
    );
}

/// UI-RULES section 4: one constructor per role, and neither the icon nor the kind changes the shape.
#[test]
fn the_role_picks_the_height_not_the_icon() {
    use nova_kit::controls::ButtonRole;
    let new_ticket = Button::frequent("n", "New ticket", ButtonKind::Primary);
    assert_eq!((new_ticket.role(), new_ticket.height(), new_ticket.corner_radius()), (ButtonRole::Frequent, 28.0, 14.0));
    let join = Button::frequent("j", "Join", ButtonKind::Secondary);
    assert_eq!(join.corner_radius(), Button::frequent("j", "Join", ButtonKind::Secondary).icon("plus").corner_radius(), "an icon changes nothing");
    let accept = Button::popup("a", "Accept", ButtonKind::Primary);
    assert_eq!((accept.role(), accept.height(), accept.corner_radius()), (ButtonRole::Popup, 32.0, 16.0));
    let view = Button::standalone("v", "Open", ButtonKind::Secondary).icon("plus");
    assert_eq!((view.role(), view.height(), view.corner_radius()), (ButtonRole::Standalone, 28.0, 14.0));
    for b in [Button::secondary("s", "Save"), Button::primary("p", "Run"), Button::primary("p", "Run").icon("check")] {
        assert_eq!((b.role(), b.corner_radius()), (ButtonRole::Frequent, 14.0));
    }
    assert_eq!(Button::primary_large("h", "Start").height(), nova_kit::controls::card::PILL_H, "review 14: the page's big action is the card pill, 32");
    assert_eq!(Button::secondary("m", "Cancel").large().role(), ButtonRole::Popup, ".large() is the pop-up size");
}

/// UI-RULES section 4: the primary is ink (a `text1` fill, a `bg` label), its hover the same ink at 85%; the secondary,
/// destructive buttons are outlines (no fill, a `border_card` line); quiet is the grey pill; ghost and icon stay borderless.
#[gpui::test]
fn the_primary_is_ink_and_the_secondary_an_outline(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    for mode in [nova_kit::theme::Mode::Light, nova_kit::theme::Mode::Dark] {
        let t = nova_kit::theme::Theme::for_mode(mode);
        let p = Button::primary("p", "Run");
        assert!(p.is_filled(), "the primary is the filled one");
        assert_eq!(p.ink(&t), t.bg, "{mode:?}: a bg label");
        assert_eq!(p.chrome(&t, 0.0), (t.text1, None), "{mode:?}: a text1 fill, no border, never t.primary");
        let (hover, _) = p.chrome(&t, 1.0);
        assert_eq!((hover.h, hover.s, hover.l), (t.text1.h, t.text1.s, t.text1.l), "{mode:?}: the same ink on hover");
        assert!((hover.a - 0.85 * t.text1.a).abs() < 1e-5, "{mode:?}: at 85%: {hover:?}");
        // Contract change (audit r3 #9, BRAND 16): Quiet is the grey pill (tests/grey_pill.rs); the outline stays.
        for kind in [ButtonKind::Secondary, ButtonKind::Destructive] {
            let b = Button::new("s", kind).label("S");
            assert!(!b.is_filled(), "{kind:?} is not filled");
            let (fill, border) = b.chrome(&t, 0.0);
            assert_eq!((fill.a, border), (0.0, Some(t.border_card)), "{mode:?} {kind:?}: no fill, a border_card hairline");
        }
        assert_eq!(Button::secondary("s", "S").ink(&t), t.text1, "the outline's label is text1");
        let (ghost_fill, ghost_border) = Button::new("g", ButtonKind::Text).label("G").chrome(&t, 0.0);
        assert_eq!((ghost_fill.a, ghost_border), (0.0, None), "ghost is unchanged: no fill, no border at rest");
    }
}

struct RoleRow;

impl Render for RoleRow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        use nova_kit::controls::ButtonKind;
        div()
            .flex()
            .items_start()
            .gap(px(8.))
            .child(div().debug_selector(|| "freq".into()).child(Button::frequent("r-freq", "New ticket", ButtonKind::Primary).on_click(|_, _, _| {})))
            .child(div().debug_selector(|| "pop".into()).child(Button::popup("r-pop", "Accept", ButtonKind::Primary).on_click(|_, _, _| {})))
            .child(div().debug_selector(|| "solo".into()).child(Button::standalone("r-solo", "Open", ButtonKind::Secondary).on_click(|_, _, _| {})))
    }
}

/// #1029: the role's height is the drawn height.
#[gpui::test]
fn a_role_draws_at_its_height(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (_v, cx) = cx.add_window_view(|_, _| RoleRow);
    cx.run_until_parked();
    let h = |cx: &mut gpui::VisualTestContext, s: &'static str| f32::from(cx.debug_bounds(s).unwrap().size.height);
    assert_eq!([h(cx, "freq"), h(cx, "pop"), h(cx, "solo")], [nova_kit::controls::PillSize::Small.height(), nova_kit::controls::card::PILL_H, nova_kit::controls::PillSize::Small.height()]);
}

/// #1029: the focus row of the button-states stage, frozen focused.
struct FocusRow;

impl Render for FocusRow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .p(px(20.))
            .flex()
            .gap(px(12.))
            .items_start()
            .child(div().debug_selector(|| "pill".into()).child(Button::secondary("f-pill", "Cancel").on_click(|_, _, _| {}).pose(Shot::Focused)))
            .child(div().debug_selector(|| "icon".into()).child(Button::icon_only("f-icon", "search").on_click(|_, _, _| {}).pose(Shot::Focused)))
            .child(div().debug_selector(|| "quiet".into()).child(Button::quiet_text("f-quiet", "Open").on_click(|_, _, _| {}).pose(Shot::Focused)))
    }
}

/// #1029: a focused button draws a thin ring that follows its own shape (no filled square): no fill, the button's
/// corner radius (a full pill, a circle for the icon button, a small radius on the quiet 24 px box), 2 px wide and
/// 2 px outside its edge.
#[gpui::test]
fn the_focus_ring_follows_the_button_shape_with_no_fill(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let t = cx.update(|cx| cx.theme().clone());
    let pill = Button::secondary("f-pill", "Cancel");
    let s = pill.focus_ring_shape(&t);
    assert_eq!(s.fill, None, "the ring is a band, not a filled block: {s:?}");
    assert_eq!((s.width, s.offset), (2.0, 2.0), "2 px wide, 2 px out: {s:?}");
    assert_eq!(s.radius, pill.corner_radius(), "the button's own radius");
    assert_eq!(s.radius, nova_kit::controls::PillSize::Small.height() / 2., "the full pill of the small button (BRAND 6): {s:?}");
    let ic = Button::icon_only("f-icon", "search").focus_ring_shape(&t);
    assert_eq!((ic.fill, ic.radius), (None, 14.0), "a circle round the 28 px icon button: {ic:?}");
    let send = Button::new("f-send", ButtonKind::Send).focus_ring_shape(&t);
    assert_eq!((send.fill, send.radius), (None, 16.0), "a circle round the 32 px send button: {send:?}");
    let q = Button::quiet_text("f-quiet", "Open").focus_ring_shape(&t);
    assert!(q.fill.is_none() && q.radius > 0.0 && q.radius <= nova_kit::units::radius::BUTTON, "the quiet box's small radius: {q:?}");

    let (_v, cx) = cx.add_window_view(|_, _| FocusRow);
    cx.run_until_parked();
    for (host, ring) in [("pill", "f-pill-focus-ring"), ("icon", "f-icon-focus-ring"), ("quiet", "f-quiet-focus-ring")] {
        let b = cx.debug_bounds(host).unwrap();
        let r = cx.debug_bounds(ring).unwrap_or_else(|| panic!("{ring} is drawn"));
        let d = |a: gpui::Pixels, b: gpui::Pixels| f32::from(a) - f32::from(b);
        assert!(
            (d(b.left(), r.left()) - 2.0).abs() < 0.01 && (d(r.right(), b.right()) - 2.0).abs() < 0.01 && (d(b.top(), r.top()) - 2.0).abs() < 0.01 && (d(r.bottom(), b.bottom()) - 2.0).abs() < 0.01,
            "{ring} sits 2 px outside the button: {r:?} vs {b:?}"
        );
    }
}

struct EdgeHost(std::rc::Rc<std::cell::Cell<u32>>);

impl Render for EdgeHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let hits = self.0.clone();
        div().p(px(40.)).child(div().debug_selector(|| "edge".into()).child(Button::secondary("edge", "Save").on_click(move |_, _, _| hits.set(hits.get() + 1))))
    }
}

/// BRAND 19 (Nov 20 2026): a press is a state that lands at once, so it must not move the button's box: a click half
/// a pixel inside its top edge is the button's (the press drop moved the box down a pixel under the pointer, and the
/// release fell outside it).
#[gpui::test]
fn a_press_does_not_move_the_buttons_box_from_under_the_pointer(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let hits = std::rc::Rc::new(std::cell::Cell::new(0));
    let (_v, cx) = cx.add_window_view({
        let hits = hits.clone();
        move |_, _| EdgeHost(hits)
    });
    cx.run_until_parked();
    let b = cx.debug_bounds("edge").expect("the button");
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    assert_eq!(hits.get(), 1, "control: a click in its middle is the button's");
    cx.simulate_click(gpui::point(b.center().x, b.top() + px(0.5)), gpui::Modifiers::none());
    assert_eq!(hits.get(), 2, "a click half a pixel inside its top edge is too");
}

/// Max, Nov 29 2026: "when clicking things getting some sort of click feedback, where that is a bounce on that button
/// shockwave like". The press goes in over the press tier and the release springs back past rest, then settles.
#[test]
fn a_press_springs_back_past_rest_and_settles() {
    let t0 = Instant::now();
    at(t0, 0);
    let mut m = ButtonMotion::new();
    m.press(false);
    at(t0, 100);
    assert_eq!(m.press_amount(), 1.0, "pressed in by the end of the press tier");
    m.release(false);
    let settle = nova_kit::motion::spring::PRESS.settle.as_millis() as u64;
    let low = (0..settle).step_by(5).map(|ms| {
        at(t0, 100 + ms);
        m.press_amount()
    }).fold(f32::MAX, f32::min);
    assert!(low < -0.05 && low > -0.3, "the release bounces a little past rest: {low}");
    at(t0, 100 + settle);
    assert_eq!(m.press_amount(), 0.0, "and settles by the spring's settle time");
    assert!(!m.animating(t0 + Duration::from_millis(100 + settle)), "then nothing moves");
    set_virtual_now(None);
}

struct PressHost(std::rc::Rc<std::cell::Cell<u32>>);

impl Render for PressHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let hits = self.0.clone();
        div().p(px(40.)).child(div().debug_selector(|| "press-save".into()).child(Button::primary("press-save", "Save").on_click(move |_, _, _| hits.set(hits.get() + 1))))
    }
}

fn press_host(cx: &mut TestAppContext, reduce: bool, t0: Instant) -> (std::rc::Rc<std::cell::Cell<u32>>, &mut gpui::VisualTestContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        cx.set_reduce_motion(reduce);
    });
    set_virtual_now(Some(t0));
    let hits = std::rc::Rc::new(std::cell::Cell::new(0));
    let (_v, cx) = cx.add_window_view({
        let hits = hits.clone();
        move |_, _| PressHost(hits)
    });
    cx.run_until_parked();
    (hits, cx)
}

fn redraw_at(cx: &mut gpui::VisualTestContext, t: Instant) {
    set_virtual_now(Some(t));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

/// The press scales the button's chrome in (a paint inset: the box never moves), a ring goes out from its edge and
/// fades, and the click fires once on release, as before. At rest nothing is drawn for it and no frame is asked for.
#[gpui::test]
fn a_press_scales_in_rings_out_and_the_click_fires_once(cx: &mut TestAppContext) {
    let t0 = Instant::now();
    let (hits, cx) = press_host(cx, false, t0);
    let b = cx.debug_bounds("press-save").expect("the button");
    assert!(cx.debug_bounds("press-save-pressed").is_none() && cx.debug_bounds("press-save-wave").is_none(), "at rest: no press");

    cx.simulate_mouse_down(b.center(), gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("press-save-pressed").is_some(), "the press starts on the frame the button goes down");
    assert_eq!(hits.get(), 0, "the click lands on release, as before");

    redraw_at(cx, t0 + nova_kit::motion::ease::PRESS.dur);
    let chrome = cx.debug_bounds("press-save-pressed").expect("pressed in");
    let k = f32::from(chrome.size.width) / f32::from(b.size.width);
    assert!((k - ButtonMotion::PRESS_SCALE).abs() < 0.005, "scaled to {} by the end of the press tier: {k}", ButtonMotion::PRESS_SCALE);
    assert!((f32::from(chrome.center().x) - f32::from(b.center().x)).abs() < 0.5, "about its centre: {chrome:?} in {b:?}");
    assert_eq!(cx.debug_bounds("press-save").unwrap(), b, "the box itself never moves");
    let wave = cx.debug_bounds("press-save-wave").expect("the ring goes out");
    assert!(wave.size.width > b.size.width, "outside the edge: {wave:?} vs {b:?}");
    let moving = cx.update(|window, cx| {
        window.simulate_next_frame(cx);
        window.draw(cx).clear(cx);
        window.simulate_next_frame(cx)
    });
    assert!(moving > 0, "control: while the ring runs the button asks for frames");

    cx.simulate_mouse_up(b.center(), gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(hits.get(), 1, "the click fires once, on release");

    redraw_at(cx, t0 + Duration::from_secs(2));
    assert!(cx.debug_bounds("press-save-pressed").is_none() && cx.debug_bounds("press-save-wave").is_none(), "settled back to rest");
    let frames = cx.update(|window, cx| {
        // The frames the moving draws asked for are delivered first; then a draw at rest asks for none.
        window.simulate_next_frame(cx);
        window.draw(cx).clear(cx);
        window.simulate_next_frame(cx)
    });
    assert_eq!(frames, 0, "at rest the button asks for no frame");
    assert_eq!(hits.get(), 1, "still one click");
    set_virtual_now(None);
}

/// Reduced motion: the press is a tint at once, with no scale and no ring; the click still fires once.
#[gpui::test]
fn reduced_motion_presses_with_a_tint_and_no_scale(cx: &mut TestAppContext) {
    let t0 = Instant::now();
    let (hits, cx) = press_host(cx, true, t0);
    let b = cx.debug_bounds("press-save").expect("the button");
    cx.simulate_mouse_down(b.center(), gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.run_until_parked();
    let chrome = cx.debug_bounds("press-save-pressed").expect("the tint shows at once");
    assert_eq!(chrome, b, "no scale under reduced motion");
    redraw_at(cx, t0 + nova_kit::motion::ease::PRESS.dur);
    assert_eq!(cx.debug_bounds("press-save-pressed"), Some(b), "still no scale");
    assert!(cx.debug_bounds("press-save-wave").is_none(), "and no ring");
    cx.simulate_mouse_up(b.center(), gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(hits.get(), 1, "the click fires once");
    set_virtual_now(None);
}
