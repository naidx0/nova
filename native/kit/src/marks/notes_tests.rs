//! The states of our own (docs/pilot-states-plan.md slice 7): asleep and handing off on a body Pilot, the house states on
//! the marks without one.

use super::body::{self, frame, frame_held, view, volume};
use super::notes;
use super::states::State;

fn bounds(polys: &[Vec<(f32, f32)>]) -> (f32, f32, f32, f32) {
    polys.iter().flatten().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, &(x, y)| (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y)))
}

#[test]
fn a_z_and_an_arrow_are_the_shapes_they_say() {
    let z = notes::z((10.0, 10.0), 10.0, 2.0);
    let (x0, y0, x1, y1) = bounds(std::slice::from_ref(&z));
    assert!((x1 - x0 - 8.2).abs() < 1e-3 && (y1 - y0 - 10.0).abs() < 1e-3, "a Z a little narrower than tall");
    // Its two bars run the full width at the top and bottom, the diagonal from top right to bottom left.
    assert!(z.contains(&(5.9, 5.0)) && z.contains(&(14.1, 15.0)));
    let a = notes::arrow((20.0, 10.0), 12.0, 2.0);
    let tip = a.iter().copied().fold((f32::MIN, 0.0), |m, p| if p.0 > m.0 { p } else { m });
    assert_eq!(tip, (26.0, 10.0), "it points right, from its middle");
    let (_, ay0, _, ay1) = bounds(std::slice::from_ref(&a));
    assert!(ay1 - ay0 > 2.0 * 2.0, "its head is wider than its shaft");
}

#[test]
fn asleep_zs_rise_and_grow_and_handing_off_the_arrow_slides_right() {
    let size = 48.0;
    // Follow one Z through a life: it rises and moves right as it goes.
    let first = |t: f32| notes::zs(size, 1.0, t);
    let at = |t: f32| first(t).iter().map(|z| bounds(std::slice::from_ref(z))).collect::<Vec<_>>();
    let (a, b) = (at(0.0), at(0.3));
    assert!((2..=3).contains(&a.len()), "two or three Zs show at once: {}", a.len());
    // The highest Z is the biggest.
    let top = a.iter().min_by(|p, q| p.1.total_cmp(&q.1)).unwrap();
    let low = a.iter().max_by(|p, q| p.1.total_cmp(&q.1)).unwrap();
    assert!(top.3 - top.1 > low.3 - low.1, "the higher Z is the larger");
    assert_ne!(a, b, "they move");
    // The arrow, half way out at clock 0, slides right a moment later.
    let x = |t: f32| bounds(&notes::pass(size, 1.0, t)).2;
    assert!(x(0.2) > x(0.0), "the arrow slides right");
    assert!(notes::zs(size, 0.0, 1.0).is_empty() && notes::pass(size, 0.0, 1.0).is_empty(), "no weight, no note");
}

#[test]
fn every_body_asleep_or_handing_off_keeps_its_note_and_itself_in_the_frame_and_makes_room() {
    for (id, _) in body::GALLERY {
        let b = body::gallery(id).unwrap();
        for size in [20.0f32, 26.0, 48.0] {
            let pad = size * 4.0 / 48.0;
            let v = volume(&b, size);
            let rest = frame(&v, &view(State::Idle, 0.0, 0.0, true, None));
            let (rx0, ry0, rx1, ry1) = bounds(&rest.layers.iter().flat_map(|l| l.0.clone()).collect::<Vec<_>>());
            for st in State::OWN {
                for k in 0..=24 {
                    let t = k as f32 * 125.0;
                    let s = frame(&v, &view(st, t, 0.0, false, None));
                    let all: Vec<(f32, f32)> = s.layers.iter().flat_map(|l| l.0.iter().flatten().copied()).chain(s.marks.iter().flatten().copied()).collect();
                    for (x, y) in all {
                        assert!((-pad..=size + pad).contains(&x) && (-pad..=size + pad).contains(&y), "{id} {st:?} at {size}, t {t}: ({x}, {y}) leaves the motion box");
                    }
                    for (x, y, w, h) in s.eyes {
                        assert!(w > 0.0 && (-pad..=size + pad).contains(&(x - w / 2.0)) && (-pad..=size + pad).contains(&(y - h / 2.0)), "{id} {st:?}: the eyes show, in the box");
                    }
                }
                // The body draws back toward its anchor: asleep down and left, handing off to the left.
                let s = frame(&v, &view(st, 0.0, 0.0, true, None));
                let (x0, y0, x1, _) = bounds(&s.layers.iter().flat_map(|l| l.0.clone()).collect::<Vec<_>>());
                assert!(x1 - x0 < 0.85 * (rx1 - rx0) + 0.5, "{id} {st:?} at {size}: the body makes room");
                assert!(x1 < rx1 - 0.08 * (rx1 - rx0), "{id} {st:?} at {size}: it clears the right side");
                if st == State::Asleep {
                    assert!(y0 > ry0 + 0.08 * (ry1 - ry0), "{id} asleep at {size}: it clears the top");
                }
                // Reduced motion holds a still with its note showing.
                assert!(!s.marks.is_empty(), "{id} {st:?} at {size}: reduced motion still shows the note");
                assert_eq!(s.marks, frame(&v, &view(st, 900.0, 0.0, true, None)).marks, "{id} {st:?}: and holds it");
            }
        }
    }
}

/// How far a held body may stray from its rest square, as a share of the frame.
const HELD_SLACK: f32 = 0.01;

/// Whether `got` is `rest`, the same square to within [`HELD_SLACK`] of `size`.
fn on_square(got: (f32, f32, f32, f32), rest: (f32, f32, f32, f32), size: f32) -> bool {
    [got.0 - rest.0, got.1 - rest.1, got.2 - rest.2, got.3 - rest.3].iter().all(|d| d.abs() <= HELD_SLACK * size)
}

/// Owner, relayed Nov 29 ("Pilot marks and people avatars share one icon column. Every Pilot mark and every person
/// avatar is centred on the same x in the same square footprint... Shipper's mark is narrower... and Scout's z badge
/// shouldn't move its centre"): held in a list row, a body working, done, asleep or handing off keeps its rest square
/// at every moment (ribbons out, Zs rising, the arrow leaving), and its note is worn as a badge off its top right corner,
/// on no point of the body. Controls: the free frame draws an asleep body back off that square, and a square 2% off
/// fails the check.
#[test]
fn a_held_body_keeps_its_rest_square_in_every_state_and_wears_its_note_as_a_badge() {
    let body_box = |s: &body::Still| bounds(&s.layers.iter().flat_map(|l| l.0.clone()).collect::<Vec<_>>());
    for (id, _) in body::GALLERY {
        let b = body::gallery(id).unwrap();
        for size in [26.0f32, 32.0, 48.0] {
            let v = volume(&b, size);
            let rest = body_box(&frame(&v, &view(State::Idle, 0.0, 0.0, true, None)));
            assert!(on_square(body_box(&frame_held(&v, &view(State::Idle, 0.0, 0.0, true, None))), rest, size), "{id} at {size}: at rest, held is the free frame");
            for st in [State::Working, State::Done, State::Asleep, State::HandingOff] {
                for k in 0..=48 {
                    let t = k as f32 * 250.0;
                    let s = frame_held(&v, &view(st, t, 0.0, false, None));
                    let got = body_box(&s);
                    assert!(on_square(got, rest, size), "{id} {st:?} at {size}, t {t}: held, the body stays on its rest square: {got:?} against {rest:?}");
                    let face = &s.layers.iter().rev().find(|l| l.1).unwrap().0;
                    for (x, y) in s.marks.iter().flatten().filter(|_| matches!(st, State::Asleep | State::HandingOff)) {
                        assert!(!body::inside(face, *x, *y), "{id} {st:?} at {size}, t {t}: the note ({x}, {y}) is on the body");
                    }
                    if matches!(st, State::Asleep | State::HandingOff) && !s.marks.is_empty() {
                        let n = bounds(&s.marks);
                        let (cx, cy) = ((rest.0 + rest.2) / 2.0, (rest.1 + rest.3) / 2.0);
                        assert!((n.0 + n.2) / 2.0 > cx && (n.1 + n.3) / 2.0 < cy, "{id} {st:?} at {size}: the badge hangs off the top right: {n:?}");
                    }
                }
            }
            let free = body_box(&frame(&v, &view(State::Asleep, 0.0, 0.0, true, None)));
            assert!(!on_square(free, rest, size), "{id} at {size}: control, the free frame draws an asleep body back");
        }
    }
    let r = (2.0, 2.0, 30.0, 30.0);
    assert!(on_square(r, r, 32.0) && !on_square((2.64, 2.0, 30.64, 30.0), r, 32.0), "control: a square 2% off fails");
}

#[test]
fn asleep_shuts_the_eyes_and_handing_off_turns_to_the_right() {
    let v = volume(&body::gallery("rocket").unwrap(), 48.0);
    let idle = frame(&v, &view(State::Idle, 0.0, 0.0, true, None));
    let asleep = frame(&v, &view(State::Asleep, 0.0, 0.0, true, None));
    assert!(asleep.eyes[0].3 < 0.25 * idle.eyes[0].3, "asleep, the eyes are shut to lines");
    let pass = view(State::HandingOff, 0.0, 0.0, true, None);
    assert!(pass.yaw > 0.0 && pass.look.0 > 0.5, "handing off faces and looks right");
}

#[test]
fn a_face_without_a_body_shows_the_house_state() {
    assert_eq!((State::Asleep.house(), State::HandingOff.house()), (State::Idle, State::Working));
    for st in State::ALL {
        assert_eq!(st.house(), st, "a house state is its own");
    }
    assert!(State::OWN.iter().all(|s| !State::ALL.contains(s)), "the house states stay the nine the bar mark tells apart");
    // A Pilot whose routines are on and nothing running ("Watching 2") sleeps until a routine's time; paused rests.
    assert_eq!((State::from_status("asleep"), State::from_status("watching"), State::from_status("paused")), (State::Asleep, State::Asleep, State::Idle));
    assert_eq!(super::bot_motion::mood_of(State::Asleep), super::bot_motion::mood_of(State::Idle));
    assert_eq!(super::bot_motion::mood_of(State::HandingOff), super::bot_motion::mood_of(State::Working));
    // Every state has its own name, label and caption.
    let all: Vec<State> = State::ALL.into_iter().chain(State::OWN).collect();
    let names: std::collections::BTreeSet<&str> = all.iter().map(|s| s.name()).collect();
    assert_eq!(names.len(), all.len());
    assert!(all.iter().all(|s| !s.label().is_empty() && !s.caption().is_empty()));
}
