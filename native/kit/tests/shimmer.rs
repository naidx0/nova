//! The working shimmer reads as fluid: its band moves on every display frame while it is on screen, and its light is
//! soft from one letter to the next however short the text. Off screen, and under reduced motion, it asks for nothing.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{div, px, Context, Div, InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, TestAppContext, Window};
use nova_kit::controls::shimmer_text;
use nova_kit::typeface::Role;
use nova_kit::{motion, ActiveTheme};

/// The most one letter's brightness may differ from its neighbour's: about a quarter of the way from the text's own
/// colour to the light's.
const STEP: f32 = 0.27;

/// The largest difference in brightness between two neighbouring letters of an `n`-letter text over one loop.
fn largest_step(n: usize) -> f32 {
    let mut worst = 0f32;
    for ms in (0..motion::SHIMMER.as_millis() as u64).step_by(4) {
        let t = Duration::from_millis(ms);
        for i in 1..n {
            worst = worst.max((motion::shimmer_at(i, n, t) - motion::shimmer_at(i - 1, n, t)).abs());
        }
    }
    worst
}

/// On a short word ("Working", seven letters) the band was three letters wide, so the light jumped from letter to
/// letter: one letter stood near full light while its neighbour stayed dark. Neighbours stay within [`STEP`] at every
/// length. Control: the light still reaches full strength on a letter, and the loop starts with the band off the text.
#[test]
fn the_light_is_soft_from_letter_to_letter() {
    for n in 2..=120 {
        let step = largest_step(n);
        assert!(step <= STEP, "{n} letters: neighbours differ by {step}");
    }
    for n in [1, 7, 40] {
        let peak = (0..motion::SHIMMER.as_millis() as u64).step_by(4).map(|ms| motion::shimmer_at(n / 2, n, Duration::from_millis(ms))).fold(0f32, f32::max);
        assert!(peak > 0.95, "{n} letters: the light reaches full strength: {peak}");
        assert_eq!(motion::shimmer_at(n / 2, n, Duration::ZERO), 0.0, "{n} letters: the loop starts with the band off the text");
    }
}

/// The band's place is read from the clock: on a seven-letter word, a frame 16 ms after another draws different light
/// whenever a letter is lit, so a redraw on every display frame moves the band every frame.
#[test]
fn the_band_is_somewhere_new_every_frame() {
    let lights = |ms: u64| -> Vec<f32> { (0..7).map(|i| motion::shimmer_at(i, 7, Duration::from_millis(ms))).collect() };
    let frame = motion::FRAME.as_millis() as u64;
    let mut lit = 0;
    for k in 0..motion::SHIMMER.as_millis() as u64 / frame {
        let (a, b) = (lights(k * frame), lights((k + 1) * frame));
        if a.iter().chain(&b).any(|w| *w > 0.0) {
            lit += 1;
            assert_ne!(a, b, "frame {k}: the band moved");
        }
    }
    assert!(lit > 60, "control: the word is lit for much of the loop: {lit} frames");
}

#[derive(Clone, Copy)]
enum Place {
    InView,
    BelowTheFold,
    OutsideTheWindow,
}

/// One working line, in view or out of it.
struct Line {
    place: Place,
}

impl Render for Line {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let line = shimmer_text("Working", Role::BODY, t.text3, t.text1, true, window, cx);
        let page: Div = div().size_full();
        match self.place {
            Place::InView => page.child(line),
            Place::BelowTheFold => page.child(div().id("fold").h(px(40.)).overflow_y_scroll().child(div().h(px(400.))).child(line)),
            Place::OutsideTheWindow => page.child(div().absolute().top(px(5000.)).child(line)),
        }
    }
}

const FRAMES: usize = 60;

/// Over [`FRAMES`] display frames 16 ms apart: the next frames the line asked for, and the redraws it got.
fn asked(place: Place, reduce: bool, cx: &mut TestAppContext) -> (usize, usize) {
    cx.update(nova_kit::theme::init);
    let (view, cx) = cx.add_window_view(move |_, _| Line { place });
    cx.update(|window, cx| {
        window.activate_window();
        cx.set_reduce_motion(reduce);
    });
    cx.run_until_parked();
    assert!(cx.update(|window, _| window.is_window_active()), "an active window, where loops run");
    let redrawn = Rc::new(Cell::new(0usize));
    let n = redrawn.clone();
    let _watch = cx.update(|_, cx| cx.observe(&view, move |_, _| n.set(n.get() + 1)));
    let mut frames = 0;
    for _ in 0..FRAMES {
        // One display frame: the callbacks asked for run, and a test window a callback marked changed draws itself
        // again as the effects settle. A draw called here as well painted each frame twice, so the line asked twice a
        // frame (120 for 60).
        frames += cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.executor().advance_clock(motion::FRAME);
        cx.run_until_parked();
    }
    (frames, redrawn.get())
}

/// The band moved 30 times a second on a timer, half a display's frames, so it stepped. On screen the line asks for
/// every display frame and is redrawn on each.
#[gpui::test]
fn a_shimmer_on_screen_moves_on_every_display_frame(cx: &mut TestAppContext) {
    let (frames, redrawn) = asked(Place::InView, false, cx);
    assert_eq!(frames, FRAMES, "one next frame asked for on each of {FRAMES} draws");
    assert_eq!(redrawn, FRAMES, "and one redraw for each, none besides");
}

/// Kept: a shimmer scrolled out of view and one outside the window ask for no frame and no redraw.
#[gpui::test]
fn a_shimmer_out_of_view_asks_for_nothing(cx: &mut TestAppContext) {
    assert_eq!(asked(Place::BelowTheFold, false, cx), (0, 0), "below the fold of a clipped box");
    assert_eq!(asked(Place::OutsideTheWindow, false, cx), (0, 0), "outside the window");
}

/// Kept: under reduced motion the words stand still and ask for nothing.
#[gpui::test]
fn a_shimmer_under_reduced_motion_asks_for_nothing(cx: &mut TestAppContext) {
    assert_eq!(asked(Place::InView, true, cx), (0, 0), "still text");
}
