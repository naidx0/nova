//! Draw your own Pilot (docs/pilot-states-plan.md slice 6): the Mark card's Draw opens a pad beside a live preview.
//! A press and drag on the pad adds a stroke; the strokes become a body (`nova_kit::marks::sketch`), shown at once in
//! four of its states, and Wear puts it on the Pilot the way Import does (`Ui::import_body`), so it saves and comes
//! back like any pasted definition.

use std::cell::Cell;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{canvas, div, px, App, Bounds, Div, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, SharedString, Styled, Window};
use nova_kit::controls::Button;
use nova_kit::marks::{body, paint, sketch, states::State};
use nova_kit::overlays::{self, Toast};
use nova_kit::units::{sp_3, sp_4, sp_8};
use nova_kit::{u, ActiveTheme};

use super::marks::ink;
use super::state::{ui, update};
use super::ui::meta;

/// The editing key the Mark card opens the pad under.
pub const EDITING: &str = "body-draw";
/// The pad's side and the preview faces' size, in points; the pen's width.
pub const PAD_PX: f32 = 200.0;
pub const PREVIEW_PX: f32 = 56.0;
const PEN_PX: f32 = 2.0;
/// The states the preview holds, each at a moment that shows it (the dots mid-hop), with its caption.
pub const PREVIEW: [(State, f32, &str); 4] = [(State::Idle, 0.0, "Idle"), (State::Thinking, 250.0, "Thinking"), (State::Waiting, 0.0, "Waiting"), (State::Done, 0.0, "Done")];

thread_local! {
    /// The pad's bounds at its last paint, so a pointer position maps to pad units.
    static PAD: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
    /// Whether the press that is held began on the pad (a drag that began elsewhere draws nothing).
    static PEN: Cell<bool> = const { Cell::new(false) };
}

/// A window position in pad units (0..100 each way), from the pad's last paint.
fn at(p: gpui::Point<Pixels>) -> Option<(f32, f32)> {
    let b = PAD.with(|c| c.get())?;
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    (w > 0.0 && h > 0.0).then(|| (f32::from(p.x - b.origin.x) / w * sketch::PAD, f32::from(p.y - b.origin.y) / h * sketch::PAD))
}

/// The pad: the person's strokes in ink on the card colour; a press starts a stroke, a drag extends it.
fn pad(strokes: Vec<Vec<(f32, f32)>>, cx: &App) -> impl IntoElement {
    let t = cx.theme().clone();
    let pen = t.text1;
    div()
        .id("body-draw-pad")
        .debug_selector(|| "body-draw-pad".into())
        .flex_none()
        .size(u(PAD_PX))
        // An input, so it rounds like one; a hairline and no fill, so it sits on the card like every card (BRAND 6).
        .rounded(u(nova_kit::units::radius::INPUT))
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_card)
        .overflow_hidden()
        .cursor_crosshair()
        .on_mouse_down(MouseButton::Left, |e, w, cx| {
            if let Some(p) = at(e.position) {
                PEN.with(|c| c.set(true));
                update(w, cx, |s| s.sketch.push(vec![p]));
            }
        })
        .on_mouse_move(|e, w, cx| {
            if e.pressed_button != Some(MouseButton::Left) {
                PEN.with(|c| c.set(false));
                return;
            }
            if let (true, Some(p)) = (PEN.with(|c| c.get()), at(e.position)) {
                update(w, cx, |s| {
                    if let Some(last) = s.sketch.last_mut() {
                        last.push(p);
                    }
                });
            }
        })
        .on_mouse_up(MouseButton::Left, |_, _, _| PEN.with(|c| c.set(false)))
        .child(
            canvas(
                |b, _, _| PAD.with(|c| c.set(Some(b))),
                move |b, _, window, _| {
                    let k = f32::from(b.size.width) / sketch::PAD;
                    let to = |p: &(f32, f32)| gpui::point(b.origin.x + px(p.0 * k), b.origin.y + px(p.1 * k));
                    for pts in &strokes {
                        let Some(first) = pts.first() else { continue };
                        let mut path = gpui::PathBuilder::stroke(u(PEN_PX));
                        path.move_to(to(first));
                        // A tap shows as a dot.
                        path.line_to(to(&(first.0 + 0.3, first.1 + 0.3)));
                        for p in &pts[1..] {
                            path.line_to(to(p));
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, pen);
                        }
                    }
                },
            )
            .size_full(),
        )
}

/// The drawn body in each [`PREVIEW`] state, captioned; or, while the drawing cannot be one, what to change.
fn preview(made: &Result<String, String>, empty: bool, cx: &App) -> Div {
    match made.as_ref().ok().and_then(|d| body::validate(d).ok()) {
        Some(b) => faces(Arc::new(b), "body-draw-preview", cx),
        None => {
            let line = if empty { sketch::DRAW_MORE.to_string() } else { made.clone().err().unwrap_or_default() };
            div().debug_selector(|| "body-draw-hint".into()).child(meta(line, cx))
        }
    }
}

/// A body in each [`PREVIEW`] state, captioned, in the Pilot's colour: `prefix` names the row, `prefix-idle` and so on
/// each face. Draw and Describe show what they made this way before Wear.
pub fn faces(b: Arc<body::Body>, prefix: &'static str, cx: &App) -> Div {
    let t = cx.theme().clone();
    let ed = ui_mark(cx);
    let (pen, surface) = (paint::hex(ink(&ed.0, cx)), paint::hex(t.card));
    let mut row = div().flex().gap(u(sp_4)).debug_selector(move || prefix.into());
    for (state, ms, name) in PREVIEW {
        row = row.child(
            div()
                .debug_selector(move || format!("{prefix}-{}", name.to_lowercase()))
                .flex()
                .flex_col()
                .items_center()
                .gap(u(sp_3))
                .child(paint::body_at(b.clone(), ed.1, state, ms, PREVIEW_PX, pen, surface))
                .child(meta(name, cx)),
        );
    }
    row
}

/// The mark the editor shows and its seed (the preview draws in its colour).
fn ui_mark(cx: &App) -> (nova_kit::marks::MarkSpec, u64) {
    let ed = cx.global::<super::state::Ui>().mark;
    (ed.chosen(), ed.seed)
}

/// The Draw row in the Mark card: the pad, the preview beside it, and Clear, Cancel and Wear under the preview.
pub fn row(slug: &SharedString, cx: &mut App) -> Div {
    let strokes = ui(cx).sketch.clone();
    let made = sketch::definition(&strokes, "Drawn");
    let empty = strokes.is_empty();
    let clear = Button::secondary("body-draw-clear", "Clear").on_click(|_, w, cx| update(w, cx, |s| s.sketch.clear())).when(empty, |b| b.disabled());
    let cancel = Button::secondary("body-draw-cancel", "Cancel").on_click(|_, w, cx| {
        update(w, cx, |s| {
            s.editing = None;
            s.sketch.clear();
        })
    });
    let wear = match &made {
        Ok(def) => {
            let (slug, def) = (slug.clone(), def.clone());
            Button::primary("body-draw-wear", "Wear").on_click(move |_, w, cx| {
                let mut res = Ok(());
                update(w, cx, |st| {
                    res = st.import_body(&slug, &def);
                    if res.is_ok() {
                        st.editing = None;
                        st.sketch.clear();
                    }
                });
                if let Err(e) = res {
                    overlays::toast(Toast::error(e), cx);
                }
            })
        }
        Err(_) => Button::primary("body-draw-wear", "Wear").disabled(),
    };
    div()
        .debug_selector(|| "body-draw-row".into())
        .flex()
        .gap(u(sp_8))
        .child(pad(strokes, cx))
        .child(
            div()
                .flex_1()
                .h(u(PAD_PX))
                .flex()
                .flex_col()
                .justify_between()
                .child(preview(&made, empty, cx))
                .child(div().flex().justify_end().gap(u(sp_4)).child(clear).child(div().debug_selector(|| "body-draw-cancel".into()).child(cancel)).child(div().debug_selector(|| "body-draw-wear".into()).child(wear))),
        )
}

/// A sample drawing for the `i-pilot-draw` stage: a round critter with two ears, drawn by a slightly unsteady hand in
/// two strokes (the pen lifted once).
pub fn sample() -> Vec<Vec<(f32, f32)>> {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let ear = |a: f32, at: f32| 15.0 * (-((a - at) / 0.2).powi(2)).exp();
    let pts: Vec<(f32, f32)> = (0..120)
        .map(|k| {
            let a = k as f32 / 120.0 * TAU - FRAC_PI_2;
            let lift = ear(a, -FRAC_PI_2 - 0.62) + ear(a, -FRAC_PI_2 + 0.62) + ear(a, TAU - FRAC_PI_2 - 0.62);
            let wobble = 0.8 * (k as f32 * 0.45).sin();
            (50.0 + (30.0 + wobble + lift) * a.cos(), 56.0 + (25.0 + wobble + lift) * a.sin())
        })
        .collect();
    let (a, b) = pts.split_at(70);
    vec![a.to_vec(), b.to_vec()]
}

/// The `i-pilot-draw` stage: Scout's mark page with the pad open on the sample drawing.
pub fn stage(w: &mut Window, cx: &mut App) {
    super::stage_gallery(w, cx);
    update(w, cx, |s| {
        s.editing = Some(EDITING);
        s.sketch = sample();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, MouseButton};
    use nova_kit::marks::body;

    /// Scout's mark page in a window tall enough to show the whole Mark card.
    fn mark_page(cx: &mut gpui::TestAppContext) -> gpui::VisualTestContext {
        use gpui::AppContext as _;
        cx.update(nova_kit::theme::init);
        let size = gpui::size(px(1404.0), px(1800.0));
        let opts = gpui::WindowOptions { window_bounds: Some(gpui::WindowBounds::Windowed(Bounds::new(gpui::point(px(0.), px(0.)), size))), ..Default::default() };
        let window = cx.update(|cx| cx.open_window(opts, |_, cx| cx.new(|_| crate::Nova::new(nova_shell::Route::SettingsPage("pilots/scout/mark".into()), nova_shell::Chrome::Mac))).unwrap());
        let vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        vcx
    }

    fn bounds(vcx: &mut gpui::VisualTestContext, sel: &'static str) -> Bounds<Pixels> {
        vcx.run_until_parked();
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"))
    }

    /// A drag round a loop on the pad, as a hand draws: press, move with the button held, release.
    fn drag_loop(vcx: &mut gpui::VisualTestContext, pad: Bounds<Pixels>, from_off_pad: bool) {
        let (c, r) = (pad.center(), f32::from(pad.size.width) * 0.32);
        let at = |k: usize| {
            let a = k as f32 / 40.0 * std::f32::consts::TAU;
            gpui::point(c.x + px(r * a.cos()), c.y + px(r * 0.8 * a.sin()))
        };
        let start = if from_off_pad { gpui::point(pad.origin.x - px(40.), pad.origin.y - px(40.)) } else { at(0) };
        vcx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        for k in 1..=40 {
            vcx.simulate_mouse_move(at(k), MouseButton::Left, Modifiers::none());
        }
        vcx.simulate_mouse_up(at(40), MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
    }

    /// Slice 6's gate: Draw opens the pad with the hint and no preview; a drag on it becomes a body previewed in four
    /// states; Wear puts it on the Pilot, closes the pad, and the save carries the definition back after reopening.
    #[gpui::test]
    fn a_drawing_on_the_pad_is_previewed_then_worn_and_saved(cx: &mut gpui::TestAppContext) {
        let mut vcx = mark_page(cx);
        let open = bounds(&mut vcx, "body-draw-open");
        vcx.simulate_click(open.center(), Modifiers::none());
        let pad = bounds(&mut vcx, "body-draw-pad");
        assert!(vcx.debug_bounds("body-draw-hint").is_some(), "an empty pad says what to draw");
        assert!(vcx.debug_bounds("body-draw-preview").is_none(), "no preview before a drawing");
        let before = vcx.update(|_, cx| body::worn(&ui(cx).mark_of("scout")).map(|b| b.id.clone()));
        // Wear does nothing while the pad is empty.
        let wear = bounds(&mut vcx, "body-draw-wear");
        vcx.simulate_click(wear.center(), Modifiers::none());
        assert_eq!(vcx.update(|_, cx| ui(cx).editing), Some(EDITING), "a disabled Wear leaves the pad open");

        drag_loop(&mut vcx, pad, false);
        let strokes = vcx.update(|_, cx| ui(cx).sketch.clone());
        assert_eq!(strokes.len(), 1, "one press, one stroke");
        assert!(strokes[0].len() >= 40, "every move adds a point: {}", strokes[0].len());
        assert!(strokes[0].iter().all(|&(x, y)| (0.0..=100.0).contains(&x) && (0.0..=100.0).contains(&y)), "points in pad units");
        for state in ["idle", "thinking", "waiting", "done"] {
            let sel: &'static str = Box::leak(format!("body-draw-preview-{state}").into_boxed_str());
            assert!(bounds(&mut vcx, sel).size.width >= px(PREVIEW_PX), "the {state} preview");
        }
        assert!(vcx.debug_bounds("body-draw-hint").is_none(), "the hint gives way to the preview");

        let wear = bounds(&mut vcx, "body-draw-wear");
        vcx.simulate_click(wear.center(), Modifiers::none());
        vcx.run_until_parked();
        let (worn, saved, editing, sketch) = vcx.update(|_, cx| {
            let m = ui(cx).mark_of("scout");
            (body::worn(&m).map(|b| b.id.clone()), body::stored(&m), ui(cx).editing, ui(cx).sketch.len())
        });
        assert!(worn.as_deref().is_some_and(|id| id.starts_with(nova_kit::marks::sketch::ID_PREFIX)), "Scout wears the drawing: {worn:?} (was {before:?})");
        assert_eq!((editing, sketch), (None, 0), "Wear closes and empties the pad");
        assert!(saved.contains("|body={"), "the save carries the definition: {saved}");
        // Reopen: the registry forgets, the saved value is read back as launch reads it.
        let m = vcx.update(|_, cx| ui(cx).mark_of("scout"));
        body::clear(&m);
        let back = body::load(&saved).expect("the save reads back");
        assert_eq!(body::worn(&back).map(|b| b.id.clone()), worn, "the drawing survives save and reopen");
        body::clear(&back);
    }

    /// A press that begins off the pad draws nothing when the drag crosses it; Cancel closes the pad and drops the strokes.
    #[gpui::test]
    fn a_drag_from_off_the_pad_draws_nothing_and_cancel_drops_the_drawing(cx: &mut gpui::TestAppContext) {
        let mut vcx = mark_page(cx);
        let open = bounds(&mut vcx, "body-draw-open");
        vcx.simulate_click(open.center(), Modifiers::none());
        let pad = bounds(&mut vcx, "body-draw-pad");
        drag_loop(&mut vcx, pad, true);
        assert!(vcx.update(|_, cx| ui(cx).sketch.is_empty()), "nothing drawn from a press off the pad");
        drag_loop(&mut vcx, pad, false);
        assert_eq!(vcx.update(|_, cx| ui(cx).sketch.len()), 1, "the control: a press on the pad draws");
        let cancel = bounds(&mut vcx, "body-draw-cancel");
        vcx.simulate_click(cancel.center(), Modifiers::none());
        vcx.run_until_parked();
        assert!(vcx.update(|_, cx| ui(cx).editing.is_none() && ui(cx).sketch.is_empty()), "Cancel closes the pad and drops the drawing");
        assert!(vcx.debug_bounds("body-draw-pad").is_none() && bounds(&mut vcx, "body-draw-open").size.width > px(0.), "back to Draw and Import");
    }

    /// The stage's sample drawing becomes a body (so the scene shows the preview, not the hint), its ears kept.
    #[test]
    fn the_sample_drawing_makes_a_body() {
        let d = sketch::definition(&sample(), "Drawn").expect("the sample is a body");
        let b = body::validate(&d).expect("the validator takes it");
        // The ears: between them, at the top centre, the outline dips; beside them it reaches higher.
        let top = |x: f32| (0..=100).map(|y| y as f32).find(|&y| body::inside(&b.polys, x, y)).unwrap_or(100.0);
        let highest = |xs: std::ops::Range<i32>| xs.map(|x| top(x as f32)).fold(100.0, f32::min);
        let (left, mid, right) = (highest(20..46), top(50.0), highest(55..81));
        assert!(mid > left + 4.0 && mid > right + 4.0, "two ears over a dip: {left} {mid} {right}");
    }
}
