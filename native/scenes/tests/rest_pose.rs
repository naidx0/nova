//! #340: the reduced-motion and rest-pose audit sweep. Every animated surface honours the OS
//! reduced-motion setting — movement is gone and what remains is a fade of at most 120 ms — and
//! the scene rest freeze (`motion::set_rest`, what `overlays::settle` sets for scene renders):
//! a settled page schedules no frames. `decorative_asks`, the staged-loop `renders` counters,
//! `page_renders` and `simulate_next_frame` are the frame counters; a scene that still asks
//! names its offender.
//!
//! Loops repaint their still pose on every draw, so `renders` alone cannot tell motion from a
//! plain repaint: each scene is measured twice, once with the clock held (the quiet pass) and
//! once with it advancing (the ticked pass). A surface at rest asks for no more in the ticked
//! pass than in the quiet one — extra loop renders, still-part renders or page renders there
//! are frames somebody scheduled.

use std::time::Duration;

use gpui::{div, Context, IntoElement, ParentElement, Render, TestAppContext, VisualTestContext, Window};
use nova_kit::{motion, ActiveTheme};
use nova_scenes::{chat, Nova};
use nova_shell::{Chrome, Route};

/// The animated surfaces the sweep covers: live Pilot marks and their loops, the shimmer, the
/// spinner, the recording waveform, the goal tray, arrivals, page and overlay fades, the
/// onboarding steps and the sidebar's selection.
fn scenes() -> Vec<(&'static str, Route, Option<chat::Moment>)> {
    use chat::Moment::*;
    vec![
        ("channel-working", Route::Channel("site-launch".into()), Some(Working104a)),
        ("channel-goal-tray", Route::Channel("site-launch".into()), Some(GoalQueue103)),
        ("channel-thread", Route::Channel("site-launch".into()), Some(Thread102)),
        ("dm-thinking", Route::Dm("Lead".into()), Some(Thinking105)),
        ("dm-voice", Route::Dm("Lead".into()), Some(Voice109)),
        ("dm-hero", Route::Dm("Lead".into()), Some(Hero105h)),
        ("new-thread", Route::NewThread, None),
        ("factory", Route::Factory, None),
        ("settings", Route::Settings, None),
        ("automations", Route::Automations, None),
        ("home", Route::Home, None),
        ("onboarding", Route::Foundation("010"), None),
        ("popovers", Route::Foundation("002"), None),
    ]
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

const PASSES: usize = 16;

/// One measurement pass: `PASSES` draws, the clock advancing between them when `tick` is set.
/// Returns (decorative asks, loop renders, still renders, page renders, next-frame requests).
fn pass(cx: &mut VisualTestContext, tick: bool) -> (usize, usize, usize, usize, usize) {
    let a0 = motion::decorative_asks();
    let (d0, s0) = motion::renders();
    let p0 = nova_scenes::page_renders();
    let mut frames = 0;
    for _ in 0..PASSES {
        if tick {
            cx.executor().advance_clock(motion::DECORATIVE_FRAME + Duration::from_millis(2));
            cx.run_until_parked();
        }
        draw(cx);
        frames += cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    let a = motion::decorative_asks() - a0;
    let (d, s) = motion::renders();
    (a, d - d0, s - s0, nova_scenes::page_renders() - p0, frames)
}

#[derive(Default)]
struct Verdict {
    asks: usize,
    frames: usize,
    draws: usize,
    stills: usize,
    pages: usize,
}

/// Opens `route` (with `moment` staged for chat scenes) in its own window, lets every timed
/// transition finish, then runs the quiet and ticked passes. `reduce` is the OS setting; `rest`
/// is the scene freeze (`overlays::settle`, rest plus frozen overlays and toasts).
fn audit(cx: &mut TestAppContext, route: Route, moment: Option<chat::Moment>, reduce: bool, rest: bool) -> Verdict {
    if let Some(m) = moment {
        chat::stage(m);
    }
    // Frozen far in the past: every transition, tween and loop is already at its rest pose, and
    // decorative loops ask for nothing while the clock is frozen — so nothing scheduled before
    // the audit can drain into it.
    motion::set_virtual_now(Some(std::time::Instant::now() - Duration::from_secs(60)));
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    motion::set_virtual_now(None);
    cx.update(|_, cx| {
        if reduce {
            cx.set_reduce_motion(true);
        }
        if rest {
            nova_kit::overlays::settle(cx);
        }
    });
    // Timed transitions (arrivals, the tray, fades) finish on the real clock; a quiet frame ends it.
    for _ in 0..60 {
        draw(cx);
        let pending = cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.executor().advance_clock(Duration::from_millis(40));
        cx.run_until_parked();
        if pending == 0 {
            break;
        }
    }
    let (qa, qd, qs, qp, qf) = pass(cx, false);
    let (ta, td, ts, tp, tf) = pass(cx, true);
    cx.update(|window, _| window.remove_window());
    if rest {
        motion::set_rest(false);
    }
    Verdict {
        asks: qa + ta,
        frames: qf + tf,
        draws: td.saturating_sub(qd),
        stills: ts.saturating_sub(qs),
        pages: tp.saturating_sub(qp),
    }
}

fn report(v: &Verdict) -> String {
    format!(
        "asks {}, frame requests {}, extra loop renders {}, extra still renders {}, extra page renders {}",
        v.asks, v.frames, v.draws, v.stills, v.pages
    )
}

/// The rest freeze: a settled scene schedules nothing — no decorative loop asks, no extra loop,
/// still or page renders when the clock runs, no animation frame is requested.
#[gpui::test]
fn scenes_at_rest_schedule_no_frames(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(nova_kit::theme::init);
    for (name, route, moment) in scenes() {
        let v = audit(cx, route, moment, false, true);
        assert_eq!((v.asks, v.frames, v.draws, v.stills, v.pages), (0, 0, 0, 0, 0), "{name} at rest: {}", report(&v));
    }
}

/// The OS reduced-motion setting: the same sweep with the setting on. Loops hold their still
/// poses and every transition is a fade of at most 120 ms, so a settled scene is just as quiet.
#[gpui::test]
fn scenes_under_reduced_motion_schedule_no_frames(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(nova_kit::theme::init);
    for (name, route, moment) in scenes() {
        let v = audit(cx, route, moment, true, false);
        assert_eq!((v.asks, v.frames, v.draws, v.stills, v.pages), (0, 0, 0, 0, 0), "{name} under reduced motion: {}", report(&v));
    }
}

/// A bare working Pilot: the kit's own loop with no page around it.
struct Mark;

impl Render for Mark {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let rig = nova_kit::marks::preset("researcher").unwrap().spec.rig();
        div().child(nova_kit::marks::pilot(rig, nova_kit::marks::State::Working, 24., t.text1, t.bg, None))
    }
}

/// Positive control: the counters do see motion — a working mark keeps asking for its loop
/// frames while the clock runs.
#[gpui::test]
fn a_working_mark_keeps_asking_for_frames(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(nova_kit::theme::init);
    let (_mark, cx) = cx.add_window_view(|_, _| Mark);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    let (qa, qd, _, _, _) = pass(cx, false);
    let (ta, td, _, _, tf) = pass(cx, true);
    assert!(
        qa + ta > 0 || td > qd || tf > 0,
        "the counters see a working mark's loop: asks {}, extra renders {}, frame requests {}",
        qa + ta,
        td.saturating_sub(qd),
        tf
    );
}

/// A view whose only job is to tick one transition while it draws; it keeps the progress the last draw read.
struct Tick {
    tr: motion::Transition,
    read: f32,
}

impl Render for Tick {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.read = self.tr.tick(window, cx);
        div()
    }
}

/// A colour fade on the 220 ms onboarding row, its length passed through `motion::fade` as every kit fade's is.
struct Fade {
    tw: motion::Tween,
}

impl Render for Fade {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.tw.target() < 1.0 {
            self.tw.to(1.0, motion::fade(motion::ease::STEP.dur, cx.reduce_motion()), motion::ease::STEP.curve);
        }
        if self.tw.active() {
            window.request_animation_frame();
        }
        div()
    }
}

fn frames(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, cx| window.simulate_next_frame(cx))
}

/// Spec 6 and BRAND 19, read the way the kit does them. Contract fix: this test claimed a `Transition` keeps a 120 ms
/// fade under reduced motion, but `Transition::tick` lands at once there; it passed only on the frame its first draw,
/// with motion still on, had left pending. Under reduced motion a transition is at rest from its first frame and asks
/// for none, and a colour fade keeps at most `REDUCED_FADE` through `motion::fade`. Controls: the reduced fade is
/// still moving at 100 ms, and without the setting the same transition asks out to its own 220 ms.
#[gpui::test]
fn a_transition_lands_at_once_and_a_fade_keeps_only_120ms_under_reduced_motion(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let t0 = std::time::Instant::now();
    motion::set_virtual_now(Some(t0));
    cx.update(|cx| cx.set_reduce_motion(true));
    let (tick, vcx) = cx.add_window_view(|_, _| Tick { tr: motion::Transition::start(motion::ease::STEP), read: 0.0 });
    vcx.update(|window, _| window.activate_window());
    draw(vcx);
    assert_eq!(tick.read_with(vcx, |t, _| t.read), 1.0, "the transition is at rest from its first frame");
    assert_eq!(frames(vcx), 0, "and asks for no frame");

    let (fade, vcx) = cx.add_window_view(|_, _| Fade { tw: motion::Tween::new(0.0) });
    draw(vcx);
    motion::set_virtual_now(Some(t0 + Duration::from_millis(100)));
    frames(vcx);
    draw(vcx);
    assert!(frames(vcx) > 0, "the fade is still moving at 100 ms");
    motion::set_virtual_now(Some(t0 + Duration::from_millis(130)));
    draw(vcx);
    assert_eq!(fade.read_with(vcx, |f, _| f.tw.value()), 1.0, "the fade has landed by 130 ms");
    // The frame the 100 ms check left pending fires once more; the fade must not ask again after it.
    frames(vcx);
    draw(vcx);
    assert_eq!(frames(vcx), 0, "the 120 ms fade is done though the row runs 220 ms");

    // Control: without the setting the same transition asks out to its own 220 ms.
    cx.update(|cx| cx.set_reduce_motion(false));
    motion::set_virtual_now(Some(t0));
    let (tick, vcx) = cx.add_window_view(|_, _| Tick { tr: motion::Transition::start(motion::ease::STEP), read: 0.0 });
    motion::set_virtual_now(Some(t0 + Duration::from_millis(130)));
    draw(vcx);
    assert!(tick.read_with(vcx, |t, _| t.read) < 1.0, "the unreduced row is on its way at 130 ms");
    assert!(frames(vcx) > 0, "and still asks for frames");
    motion::set_virtual_now(Some(t0 + Duration::from_millis(230)));
    draw(vcx);
    frames(vcx);
    draw(vcx);
    assert_eq!(frames(vcx), 0, "and rests at its own end");
    motion::set_virtual_now(None);
}
