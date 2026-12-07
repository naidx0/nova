//! Idle CPU (PERFORMANCE.md slice B): an idle pilot draws no frames, and a
//! working pilot asks for decorative redraws (at most 30 a second, by timer) instead of a frame on
//! every vsync.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{div, px, Context, InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, TestAppContext, Window};
use nova_kit::controls::{shimmer_text, spinner};
use nova_kit::marks::{pilot, preset, State};
use nova_kit::typeface::{label, Role};
use nova_kit::{motion, ActiveTheme};

struct Host {
    state: State,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let rig = preset("researcher").unwrap().spec.rig();
        div().child(pilot(rig, self.state, 24., gpui::black(), gpui::white(), None))
    }
}

#[gpui::test]
fn idle_marks_draw_nothing_and_working_marks_tick_by_timer(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (view, cx) = cx.add_window_view(|_, _| Host { state: State::Idle });
    let id = view.entity_id();
    let frames = cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.simulate_next_frame(cx)
    });
    assert_eq!(frames, 0, "an idle mark asks for no frame");
    assert!(!motion::decorative_pending(id), "and schedules no redraw");

    view.update(cx, |h, cx| {
        h.state = State::Working;
        cx.notify();
    });
    let (frames, active) = cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        (window.simulate_next_frame(cx), window.is_window_active())
    });
    assert_eq!(frames, 0, "a working mark never asks for a frame on every vsync");
    assert_eq!(motion::decorative_pending(id), active, "it schedules one timed redraw while the window is active");
}

/// A page at rest: static text, a finished shimmer, and a running spinner and a working pilot
/// that are off screen (below the fold of a clipped scroll box, and below the window). With
/// `on_screen` the same spinner and pilot sit in view instead (the positive control).
struct Rest {
    on_screen: bool,
}

impl Render for Rest {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let rig = preset("researcher").unwrap().spec.rig();
        let page = div()
            .size_full()
            .child(label("Nothing moves here", Role::BODY, t.text1))
            .child(shimmer_text("Ran the checks", Role::BODY, t.text3, t.text1, false, window, cx));
        if self.on_screen {
            return page.child(spinner(14., t.text3, window, cx)).child(pilot(rig, State::Working, 24., t.text1, t.bg, None));
        }
        page.child(
            div()
                .id("fold")
                .h(px(40.))
                .overflow_y_scroll()
                .child(div().h(px(400.)))
                .child(spinner(14., t.text3, window, cx))
                .child(pilot(rig.clone(), State::Working, 24., t.text1, t.bg, None)),
        )
        .child(div().absolute().top(px(5000.)).child(spinner(14., t.text3, window, cx)).child(pilot(rig, State::Working, 24., t.text1, t.bg, None)))
    }
}

/// Frames the page asks for over one idle second: redraws it is notified for (decorative timers)
/// plus next-frame callbacks (every-vsync animation), drawing whenever it asked.
fn requests_over_an_idle_second(on_screen: bool, cx: &mut TestAppContext) -> usize {
    cx.update(nova_kit::theme::init);
    let (view, cx) = cx.add_window_view(|_, _| Rest { on_screen });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(cx.update(|window, _| window.is_window_active()), "an active window, where decorative loops run");
    let notified = Rc::new(Cell::new(0usize));
    let n = notified.clone();
    let _watch = cx.update(|_, cx| cx.observe(&view, move |_, _| n.set(n.get() + 1)));
    let mut next_frames = 0;
    for _ in 0..30 {
        next_frames += cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx)
        });
        cx.executor().advance_clock(motion::DECORATIVE_FRAME + Duration::from_millis(1));
        cx.run_until_parked();
    }
    next_frames + notified.get()
}

#[gpui::test]
fn a_page_at_rest_asks_for_no_frames(cx: &mut TestAppContext) {
    assert_eq!(requests_over_an_idle_second(false, cx), 0, "off-screen loops, a finished shimmer and static text draw nothing");
}

#[gpui::test]
fn loops_on_screen_tick_about_thirty_times_a_second(cx: &mut TestAppContext) {
    let n = requests_over_an_idle_second(true, cx);
    assert!((20..=31).contains(&n), "a visible spinner and pilot redraw by timer, about 30 a second: {n}");
}

/// A draw that waits on a layout that never comes (an anchor with no height, a hidden scroller); it counts the frames it
/// asked for.
struct Waits {
    wait: motion::LayoutWait,
    bare: bool,
    asked: usize,
}

impl Render for Waits {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if self.bare {
            window.request_animation_frame();
            self.asked += 1;
        } else if self.wait.retry(window) {
            self.asked += 1;
        }
        div()
    }
}

/// A wait for an anchor's first bounds asked for a frame every frame while the anchor had none: one hidden or 0 high
/// kept the GPU drawing forever. The wait asks for at most `LAYOUT_RETRIES` frames in a row and then rests; a layout
/// that comes gives the next wait all its tries. The control: a bare frame request is still asking after 40 frames.
#[gpui::test]
fn a_wait_for_a_layout_asks_a_few_frames_then_rests(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    // Draws and delivers frames until none is asked for (at most 40); whether the last one asked for another.
    let run = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, _| window.refresh());
        let mut more = 0;
        for _ in 0..40 {
            more = cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                window.simulate_next_frame(cx)
            });
            if more == 0 {
                break;
            }
        }
        more
    };
    let (bare, bcx) = cx.add_window_view(|_, _| Waits { wait: motion::LayoutWait::default(), bare: true, asked: 0 });
    assert!(run(bcx) > 0 && bare.read_with(bcx, |w, _| w.asked) >= 40, "control: a bare wait never stops asking");
    let (view, vcx) = cx.add_window_view(|_, _| Waits { wait: motion::LayoutWait::default(), bare: false, asked: 0 });
    assert_eq!(run(vcx), 0, "a bounded wait comes to rest");
    let max = motion::LAYOUT_RETRIES as usize;
    assert_eq!(view.read_with(vcx, |w, _| w.asked), max, "after asking {max} frames");
    assert_eq!(run(vcx), 0, "spent, a redraw asks for nothing more");
    assert_eq!(view.read_with(vcx, |w, _| w.asked), max, "not one frame more");
    view.update(vcx, |w, _| w.wait.reset());
    run(vcx);
    assert_eq!(view.read_with(vcx, |w, _| w.asked), 2 * max, "a layout that came gives the next wait every try");
}
