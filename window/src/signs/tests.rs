//! The signs against the drawings, and in the window.

use nova_desk::Command;

use super::face::tests::{Said, film};
use super::*;
use crate::tests::Screen;

/// So many times a second these tests look at what moves.
const BEATS: f64 = 20.0;

/// Taken out of `docs/ideas/fifth/face.js`, kind soft, two pixels to a point, 60 pictures a second from second 40
/// on.
#[rustfmt::skip]
const PICTURES: [(f64, &[Said]); 4] = [
    (28.0, &[
        (Mood::Rest, 30, 1.9611, &[[0.0, 0.0, 0.0, 0.0, 27.44, 1.0], [-3.0, -4.0, -3.0, 0.0, 3.0, 1.0], [5.0, -4.0, 5.0, 0.0, 3.0, 1.0]]),
        (Mood::Works, 5, 0.0, &[[0.0, 0.0, 0.0, 0.0, 27.44, 1.0], [-4.3675, -2.2206, -4.3675, 1.1394, 3.0251, 1.0], [3.6325, -2.2206, 3.6325, 1.1394, 3.0251, 1.0]]),
        (Mood::Works, 36, 0.0, &[[0.0, 0.0, 0.0, 0.0, 27.44, 1.0], [-5.5, -0.728, -5.5, 2.064, 3.084, 1.0], [2.5, -0.728, 2.5, 2.064, 3.084, 1.0]]),
        (Mood::Needs, 6, 0.0, &[[0.0, 0.0, 0.0, 0.0, 27.44, 1.0], [-4.5319, -2.7676, -4.5319, 1.1965, 3.0001, 1.0], [3.4681, -2.7676, 3.4681, 1.1965, 3.0001, 1.0], [10.5, -10.5, 10.5, -10.5, 8.5884, 0.5068], [10.5, -10.5, 10.5, -10.5, 6.0684, 0.5068]]),
        (Mood::Needs, 42, 0.0, &[[0.0, 0.0, 0.0, 0.0, 27.44, 1.0], [-4.0, -3.781, -4.0, 0.781, 3.0, 1.0], [4.0, -3.781, 4.0, 0.781, 3.0, 1.0], [10.5, -10.5, 10.5, -10.5, 10.08, 1.0], [10.5, -10.5, 10.5, -10.5, 7.56, 1.0]]),
        (Mood::Works, 90, 0.0, &[[0.0, 0.0, 0.0, 0.0, 27.44, 1.0], [-4.1337, -0.728, -4.1337, 2.064, 3.084, 1.0], [3.8663, -0.728, 3.8663, 2.064, 3.084, 1.0]]),
        (Mood::Done, 9, 0.0, &[[0.0, 0.0, 0.0, 0.0, 27.44, 1.0], [-4.895, -0.5294, -2.325, 3.5005, 3.0006, 1.0], [5.0709, -4.4238, 0.3407, 3.752, 3.0006, 1.0]]),
        (Mood::Done, 48, 0.0, &[[0.0, 0.0, 0.0, 0.0, 27.44, 1.0], [-5.6, 0.84, -1.96, 4.48, 3.0, 1.0], [5.74, -4.2, -1.96, 4.48, 3.0, 1.0]]),
        (Mood::Asleep, 12, 0.0, &[[0.0, 0.0, 0.0, 0.0, 27.44, 0.7314], [-4.8401, 0.6559, -2.9822, 0.4407, 2.6917, 0.9842], [3.2882, 0.1292, 4.2053, 0.2273, 3.6396, 0.9842], [13.4257, -10.6717, 13.4257, -10.6717, 27.44, 1.0]]),
        (Mood::Asleep, 90, LONG, &[[0.0, 0.0, 0.0, 0.0, 27.44, 0.5], [6.552, -5.208, 6.552, -5.208, 27.44, 1.0]]),
        (Mood::Listens, 6, 0.0, &[[0.0, 0.0, 0.0, 0.0, 27.44, 0.6138], [-4.0, -0.8169, -4.0, 1.5516, 3.1466, 0.4327], [4.0, -0.8169, 4.0, 1.5516, 3.1466, 0.4327], [9.9309, -7.8938, 9.9309, -7.8938, 27.44, 1.0]]),
        (Mood::Rest, 540, 2.8382, &[[0.0, 0.0, 0.0, 0.0, 27.44, 1.0], [-3.0, -4.0, -3.0, 0.0, 3.0, 1.0], [5.0, -4.0, 5.0, 0.0, 3.0, 1.0]]),
    ]),
    (20.0, &[
        (Mood::Rest, 30, 1.9611, &[[0.0, 0.0, 0.0, 0.0, 19.6, 1.0], [-2.75, -2.75, -2.75, 0.75, 2.5, 1.0], [3.75, -2.75, 3.75, 0.75, 2.5, 1.0]]),
        (Mood::Thinks, 6, 0.0, &[[0.0, 0.0, 0.0, 0.0, 19.6, 1.0], [-2.1046, -3.4268, -2.1046, -0.3794, 2.5143, 1.0], [4.3954, -3.4268, 4.3954, -0.3794, 2.5143, 1.0]]),
        (Mood::Thinks, 60, 0.0, &[[0.0, 0.0, 0.0, 0.0, 19.6, 1.0], [-1.75, -3.7925, -1.75, -1.0058, 2.5343, 1.0], [4.75, -3.7925, 4.75, -1.0058, 2.5343, 1.0]]),
        (Mood::Thinks, 150, 0.0, &[[0.0, 0.0, 0.0, 0.0, 19.6, 1.0], [-4.75, -3.7925, -4.75, -1.0058, 2.5343, 1.0], [1.75, -3.7925, 1.75, -1.0058, 2.5343, 1.0]]),
        (Mood::Works, 5, 0.0, &[[0.0, 0.0, 0.0, 0.0, 19.6, 1.0], [-4.4765, -2.0393, -4.4765, 0.5702, 2.5523, 1.0], [2.0235, -2.0393, 2.0235, 0.5702, 2.5523, 1.0]]),
        (Mood::Works, 60, 0.0, &[[0.0, 0.0, 0.0, 0.0, 19.6, 1.0], [-4.25, -0.586, -4.25, 1.874, 2.57, 1.0], [2.25, -0.586, 2.25, 1.874, 2.57, 1.0]]),
        (Mood::Needs, 42, 0.0, &[[0.0, 0.0, 0.0, 0.0, 19.6, 1.0], [-3.25, -2.9925, -3.25, 0.9925, 2.5, 1.0], [3.25, -2.9925, 3.25, 0.9925, 2.5, 1.0], [7.5, -7.5, 7.5, -7.5, 7.8, 1.0], [7.5, -7.5, 7.5, -7.5, 5.4, 1.0]]),
        (Mood::Done, 48, 0.4847, &[[0.0, 0.0, 0.0, 0.0, 19.6, 1.0], [-4.0, 0.6, -1.4, 3.2, 2.5, 1.0], [4.1, -3.0, -1.4, 3.2, 2.5, 1.0]]),
        (Mood::Asleep, 90, LONG, &[[0.0, 0.0, 0.0, 0.0, 19.6, 0.5], [4.68, -3.72, 4.68, -3.72, 19.6, 1.0]]),
    ]),
    (56.0, &[
        (Mood::Rest, 30, 1.9611, &[[0.0, 0.0, 0.0, 0.0, 52.7893, 1.0], [-4.0, -6.5, -4.0, 0.0, 4.0, 1.0], [9.0, -6.5, 9.0, 0.0, 4.0, 1.0]]),
        (Mood::Thinks, 6, 0.0, &[[0.0, 0.0, 0.0, 0.0, 52.7893, 1.0], [-2.3864, -9.5333, -2.3864, -3.8387, 4.0229, 1.0], [10.6136, -9.5333, 10.6136, -3.8387, 4.0229, 1.0]]),
        (Mood::Thinks, 60, 0.0, &[[0.0, 0.0, 0.0, 0.0, 52.7893, 1.0], [-1.5, -11.19, -1.5, -5.9572, 4.0549, 1.0], [11.5, -11.19, 11.5, -5.9572, 4.0549, 1.0]]),
        (Mood::Thinks, 150, 0.0, &[[0.0, 0.0, 0.0, 0.0, 52.7893, 1.0], [-11.5, -11.19, -11.5, -5.9572, 4.0549, 1.0], [1.5, -11.19, 1.5, -5.9572, 4.0549, 1.0]]),
        (Mood::Works, 5, 0.0, &[[0.0, 0.0, 0.0, 0.0, 52.7893, 1.0], [-10.953, -4.428, -10.953, 0.4917, 4.0836, 1.0], [2.047, -4.428, 2.047, 0.4917, 4.0836, 1.0]]),
        (Mood::Works, 60, 0.0, &[[0.0, 0.0, 0.0, 0.0, 52.7893, 1.0], [-10.5, 1.174, -10.5, 5.83, 4.112, 1.0], [2.5, 1.174, 2.5, 5.83, 4.112, 1.0]]),
        (Mood::Needs, 42, 0.0, &[[0.0, 0.0, 0.0, 0.0, 52.7893, 1.0], [-6.5, -5.933, -6.5, 1.433, 4.0, 1.0], [6.5, -5.933, 6.5, 1.433, 4.0, 1.0], [20.3467, -20.3467, 20.3467, -20.3467, 18.8533, 1.0], [20.3467, -20.3467, 20.3467, -20.3467, 13.8133, 1.0]]),
        (Mood::Done, 48, 0.4847, &[[0.0, 0.0, 0.0, 0.0, 52.7893, 1.0], [-11.2, 1.68, -3.92, 8.96, 4.0, 1.0], [11.48, -8.4, -3.92, 8.96, 4.0, 1.0]]),
        (Mood::Asleep, 90, LONG, &[[0.0, 0.0, 0.0, 0.0, 52.7893, 0.5], [13.104, -10.416, 13.104, -10.416, 52.7893, 1.0]]),
    ]),
    (96.0, &[
        (Mood::Rest, 30, 1.9611, &[[0.0, 0.0, 0.0, 0.0, 86.4, 1.0], [-6.5, -11.0, -6.5, 0.0, 7.0, 1.0], [15.5, -11.0, 15.5, 0.0, 7.0, 1.0]]),
        (Mood::Thinks, 6, 0.0, &[[0.0, 0.0, 0.0, 0.0, 86.4, 1.0], [-3.9183, -16.5714, -3.9183, -6.9469, 7.04, 1.0], [18.0817, -16.5714, 18.0817, -6.9469, 7.04, 1.0]]),
        (Mood::Thinks, 60, 0.0, &[[0.0, 0.0, 0.0, 0.0, 86.4, 1.0], [-2.5, -19.615, -2.5, -10.7802, 7.096, 1.0], [19.5, -19.615, 19.5, -10.7802, 7.096, 1.0]]),
        (Mood::Thinks, 150, 0.0, &[[0.0, 0.0, 0.0, 0.0, 86.4, 1.0], [-19.5, -19.615, -19.5, -10.7802, 7.096, 1.0], [2.5, -19.615, 2.5, -10.7802, 7.096, 1.0]]),
        (Mood::Works, 5, 0.0, &[[0.0, 0.0, 0.0, 0.0, 86.4, 1.0], [-18.406, -7.7892, -18.406, 0.5101, 7.1463, 1.0], [3.594, -7.7892, 3.594, 0.5101, 7.1463, 1.0]]),
        (Mood::Works, 60, 0.0, &[[0.0, 0.0, 0.0, 0.0, 86.4, 1.0], [-17.5, 2.008, -17.5, 9.856, 7.196, 1.0], [4.5, 2.008, 4.5, 9.856, 7.196, 1.0]]),
        (Mood::Needs, 42, 0.0, &[[0.0, 0.0, 0.0, 0.0, 86.4, 1.0], [-11.0, -10.239, -11.0, 2.239, 7.0, 1.0], [11.0, -10.239, 11.0, 2.239, 7.0, 1.0], [33.6, -33.6, 33.6, -33.6, 29.76, 1.0], [33.6, -33.6, 33.6, -33.6, 21.12, 1.0]]),
        (Mood::Done, 48, 0.4847, &[[0.0, 0.0, 0.0, 0.0, 86.4, 1.0], [-19.2, 2.88, -6.72, 15.36, 7.0, 1.0], [19.68, -14.4, -6.72, 15.36, 7.0, 1.0]]),
        (Mood::Asleep, 90, LONG, &[[0.0, 0.0, 0.0, 0.0, 86.4, 0.5], [22.464, -17.856, 22.464, -17.856, 86.4, 1.0]]),
    ]),
];

#[test]
fn it_is_the_face_of_the_picture_at_each_size() {
    PICTURES.iter().for_each(|(size, all)| film(*size, all));
}

#[test]
fn the_cells_are_those_of_the_picture() {
    // Cells 0, 2, 3 and 6 of `cell` in `docs/ideas/signs/second.html`, in a square of 1: middle, half as wide, light.
    #[rustfmt::skip]
    let picture: [(Shape, f64, [[f64; 4]; 4]); 8] = [
        (Shape::Think, 0.30, [[0.5274, 0.2377, 0.1580, 0.7855], [0.2866, 0.3451, 0.1580, 0.7855], [0.5000, 0.5000, 0.1580, 1.0000], [0.4726, 0.7623, 0.1580, 0.7855]]),
        (Shape::Think, 4.40, [[0.6628, 0.2180, 0.1580, 0.5000], [0.3372, 0.2180, 0.1580, 0.5000], [0.5000, 0.5000, 0.1580, 1.0000], [0.3372, 0.7820, 0.1580, 0.5000]]),
        (Shape::Read, 0.70, [[0.3372, 0.2180, 0.1580, 0.2600], [0.1743, 0.5000, 0.1580, 0.7395], [0.5000, 0.5000, 0.1580, 0.7395], [0.6628, 0.7820, 0.1580, 0.7395]]),
        (Shape::Read, 2.30, [[0.3372, 0.2180, 0.1580, 0.2600], [0.1743, 0.5000, 0.1580, 0.2600], [0.5000, 0.5000, 0.1580, 0.2600], [0.6628, 0.7820, 0.1580, 0.8926]]),
        (Shape::Write, 0.45, [[0.3372, 0.2180, 0.1580, 1.0000], [0.1743, 0.5000, 0.1393, 0.4300], [0.5000, 0.5000, 0.1138, 0.2400], [0.6628, 0.7820, 0.1138, 0.2400]]),
        (Shape::Write, 1.90, [[0.3372, 0.2180, 0.1359, 0.6200], [0.1743, 0.5000, 0.1359, 0.6200], [0.5000, 0.5000, 0.1359, 0.6200], [0.6628, 0.7820, 0.1359, 0.6200]]),
        (Shape::Run, 0.70, [[0.3372, 0.2180, 0.1580, 0.4080], [0.1743, 0.5000, 0.1580, 0.8767], [0.5000, 0.5000, 0.1580, 0.2600], [0.6628, 0.7820, 0.1580, 0.4656]]),
        (Shape::Run, 5.15, [[0.3372, 0.2180, 0.1580, 0.2600], [0.1743, 0.5000, 0.1580, 0.9589], [0.5000, 0.5000, 0.1580, 0.2600], [0.6628, 0.7820, 0.1580, 0.5478]]),
    ];
    for (does, t, some) in picture {
        let all = cells::cells(does, t);
        for want in some {
            let off = |([x, y], half, light): &small::Bit| {
                [*x, *y, *half, *light].into_iter().zip(want).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max)
            };
            assert!(all.iter().any(|it| off(it) < 0.0002), "{does:?} at {t}: {all:?} without {want:?}");
        }
    }
}

/// How far a cell goes, grows and lights up from one picture to the next, the most of all.
fn leap(before: &[small::Bit; 7], now: &[small::Bit; 7]) -> f64 {
    let far = |(a, b): (&small::Bit, &small::Bit)| {
        let went = (a.0[0] - b.0[0]).hypot(a.0[1] - b.0[1]);
        went.max((a.1 - b.1).abs()).max((a.2 - b.2).abs() / 4.0)
    };
    // Which of them it was is nothing that one sees.
    now.iter().map(|b| before.iter().map(|a| far((a, b))).fold(f64::MAX, f64::min)).fold(0.0, f64::max)
}

#[test]
fn the_cells_go_from_one_kind_of_work_into_the_next_without_a_leap() {
    use Shape::{Helpers, Read, Run, Think, Write};
    // Also after a week, and changed again while they are still on their way.
    for start in [40.0, 604_800.0] {
        let mut cells = Cells::new(Think);
        let mut before = cells.at(start);
        for picture in 1..1200 {
            let clock = start + f64::from(picture) * FRAME;
            if picture % 7 == 0 && picture % 90 < 30 {
                cells.does = [Read, Write, Run, Think, Helpers][picture as usize / 7 % 5];
            }
            let now = cells.at(clock);
            let leap = leap(&before, &now);
            // They start fast, so that a change is seen at once: at most a fifth of the way in the first picture.
            assert!(leap < 0.08, "{leap} at picture {picture}, {:?}", cells.does);
            for ([x, y], half, light) in now {
                assert!([x, y].iter().all(|v| *v >= half && v + half <= 1.0), "{x} {y} {half} leaves its square");
                assert!((0.2..=1.0).contains(&light), "{light}");
            }
            before = now;
        }
    }
    // The control: with less motion it is there in one picture, and that is a leap.
    assert!(leap(&cells::cells(Think, small::STILL), &cells::cells(Write, small::STILL)) > 0.1);
}

#[test]
fn the_light_goes_through_the_dots_and_they_do_not_blink() {
    // All of its light together, over one round.
    let all = |i: i32| small::dots(f64::from(i) * 0.05, small::SIZE).map(|b| b.2 * b.1 * b.1).sum::<f64>();
    let [dark, bright] = (0..42).map(all).fold([f64::MAX, 0.0], |[a, b], v| [a.min(v), b.max(v)]);
    assert!(dark / bright > 0.75, "{}", dark / bright);
}

#[test]
fn no_dot_jumps_or_leaves_its_square_and_a_week_is_nothing_to_them() {
    for (size, start) in [(13.0, 0.0), (16.0, 0.0), (39.0, 0.0), (16.0, 604_800.0)] {
        let mut before: Vec<small::Bit> = small::dots(start, size).collect();
        let (mut most, mut brightest, mut darkest) = (0f64, 0f64, 1f64);
        for beat in 1..200 {
            let all: Vec<small::Bit> = small::dots(start + f64::from(beat) / BEATS, size).collect();
            for (([x, y], half, light), was) in all.iter().zip(&before) {
                assert!([x, y].iter().all(|v| **v >= *half && **v + half <= size + 0.001), "{size}");
                assert_eq!([*x, *y], was.0, "each stands still");
                most = most.max((light - was.2).abs());
                (brightest, darkest) = (brightest.max(*light), darkest.min(*light));
            }
            before = all;
        }
        assert!((0.05..0.2).contains(&most), "{size} from {start}: {most} in one beat");
        assert!(brightest > 0.98 && darkest < 0.3, "from {darkest} to {brightest}");
    }
}

#[test]
fn nothing_goes_past_its_goal_also_when_that_comes_nearer_on_the_way() {
    for i in 0..2000 {
        let (mut n, rate, turns, near) = ([0.0, 0.0], f64::from(5 + i % 25), 1 + i % 7, f64::from(i % 11) / 10.0);
        for step in 0..40 {
            let goal = if step < turns { 1.0 } else { near };
            let side = n[0] - goal;
            follow(&mut n, goal, rate, 1.0 / 20.0);
            assert!(side * (n[0] - goal) >= 0.0, "way {i}, step {step}: from {side} to {}", n[0] - goal);
        }
    }
}

#[test]
fn a_session_at_work_moves_and_nova_shows_what_it_is_at() {
    let mut s = Screen::new();
    assert_eq!(mood(&s.window.nova).0, Mood::Rest);
    s.say("say Begun\nwait");
    // In the list a light goes round before its time, and on its tab the same one before its name.
    s.until("it works at the left", |s| s.all(".session.busy .end .glyph").len() == 1);
    assert_eq!(["session", "tab"].map(|of| s.all(&format!(".{of} .glyph")).len()), [1, 1], "one sign for one thing");
    s.window.nova.act(|d| d.run(Command::Nova));
    s.window.nova.focus_box();
    s.run(64.0);
    s.types("a thought");
    assert_eq!(mood(&s.window.nova).0, Mood::Listens);
}

#[test]
fn thinking_draws_the_turn_and_sleeps_between_turns() {
    let mut frame = sign_frames(Shape::Think);
    assert!(frame(0.0) && frame(350.0) && frame(540.0));
    assert!(!frame(550.0) && !frame(899.0));
    assert!(frame(901.0));
}

/// Half a point from one to the next is seen by nobody, and each costs a whole picture: an agent at work took 5 % of a core
/// with 60. So it is 30, and 60 only on the way from one kind of work into the next. All cells change in the same ones.
#[test]
fn cells_change_thirty_times_a_second() {
    let drawn = |shape, from: u32| {
        let mut frame = sign_frames(shape);
        let all = (from..from + 180).filter(|i| frame(f64::from(*i) * 1000.0 / 120.0)).collect::<Vec<_>>();
        let (begins, goes): (Vec<_>, Vec<_>) = all.into_iter().partition(|i| *i < from + 40);
        assert!((14..=22).contains(&begins.len()), "it turns into this one smoothly: {begins:?}");
        goes
    };
    let (one, other) = (drawn(Shape::Run, 0), drawn(Shape::Read, 7));
    assert!((34..=36).contains(&one.len()), "{one:?}");
    assert!(other.iter().all(|i| i % 4 == one[0] % 4), "{one:?} {other:?}");
}

/// Time each submitted frame, then read back the same scene outside the timed interval.
#[cfg(feature = "harness")]
#[test]
#[ignore = "NOVA_PLAY points to one recording from NOVA_KEEP"]
fn pictures_while_working() {
    use stencil_window::{FrameState, perf::thread_cpu_ms};
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let data = tempfile::tempdir().unwrap();
    let mut window = crate::start::Window::of(crate::replay::nova(data.path().into()).unwrap());
    window.ui.set_viewport(1440.0, 900.0, 1.0);
    let mut frames = FrameState::default();
    let (mut drawn, mut same, mut cpu) = (0, 0, 0.0);
    let mut last = Vec::new();
    for i in 0..1320 {
        let time = f64::from(i) * 1000.0 / 120.0;
        let start = thread_cpu_ms();
        let tick = frames.begin(&mut window, time, time);
        frames.finish(&mut window, tick);
        let ui = &mut window.ui;
        if !ui.needs_paint() {
            if i >= 120 {
                cpu += thread_cpu_ms() - start;
            }
            continue;
        }
        let ground = ui.canvas_color();
        let (scene, fonts) = ui.frame(&gpu, &mut renderer);
        renderer.render_offscreen(&gpu, scene, fonts, 1440, 900, 1.0, ground);
        if i >= 120 {
            cpu += thread_cpu_ms() - start;
            drawn += 1;
        }
        let image = renderer.render_to_image(&gpu, scene, fonts, 1440, 900, 1.0, ground);
        assert_eq!(image.pixels.len(), 1440 * 900);
        same += usize::from(i >= 120 && last == image.pixels);
        last = image.pixels;
    }
    assert_eq!(window.ui.query_all(".talk-says").unwrap().len(), 1, "one agent must still be working");
    assert!(drawn > same && cpu > 0.0);
    println!("{drawn} drawn, {same} identical, {:.2} ms/s", cpu / 10.0);
}

#[test]
fn writing_rests_between_the_last_cell_and_the_fade() {
    let mut frame = sign_frames(Shape::Write);
    assert!(frame(0.0) && frame(1350.0) && frame(1401.0));
    assert!(!frame(1410.0) && !frame(1799.0));
    assert!(frame(1801.0));
}

/// The kit begins a movement with the picture after the one that draws it, on the last beat of 50 ms before that. Between the
/// two a beat can pass, and one light ran 15 points beside the others.
#[test]
fn a_light_that_is_drawn_just_before_a_beat_runs_with_the_others() {
    let mut s = Screen::new();
    let mut names = vec![];
    for just in [false, true, true] {
        s.run(400.0);
        while (50.0 - s.window.ui.now.rem_euclid(50.0) <= 16.0) != just {
            s.frame();
        }
        let doc = &mut s.window.ui;
        let (name, body) = (doc.create(stencil_ui::Tag::Span), doc.body());
        doc.toggle_class(name, "talk-says", true);
        doc.append_text(name, "Reads");
        doc.append(body, name);
        crate::clock::shine(doc, Some(name), crate::clock::Light::Words);
        names.push(name);
        s.run(32.0);
    }
    let lit = s.window.ui.animations().iter().filter(|it| names.contains(&it.node)).count();
    assert_eq!(lit, 3, "without a light all of them stand alike");
    let at = |id| s.window.ui.node(id).style().computed.get(stencil_ui::css::Property::BackgroundPosition).clone();
    assert!(names.iter().all(|&it| at(it) == at(names[0])), "{:?}", names.iter().map(|&it| at(it)).collect::<Vec<_>>());
}

/// The light is on one cell for an eighth of a second, on the same one in every row, and nobody asks for a picture in between.
#[test]
fn the_ring_of_a_session_goes_round_in_eight_pictures_a_second() {
    use super::cells::{STAYS, ring};
    let brightest = |step| ring(step).iter().position(|it| it.2 == 1.0).unwrap();
    assert_eq!((0..8).map(brightest).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5, 0, 1]);
    // Less motion, or it only waits.
    for (calm, waits) in [(false, false), (true, false), (false, true)] {
        let still = calm || waits;
        let mut doc = Document::new();
        doc.set_viewport(100.0, 100.0, 2.0);
        doc.reduced_motion = calm;
        let body = doc.body();
        for _ in 0..30 {
            // Each in its own row, as in the list.
            let row = doc.create(stencil_ui::Tag::Div);
            doc.append(body, row);
            let sign = super::ring(&mut doc, row, waits);
            doc.set_style(sign, "display: block; width: 13px; height: 2px");
        }
        let gpu = crate::tests::gpu();
        let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
        let mut drawn = 0;
        for at in 0..240 {
            doc.update(f64::from(at) * 1000.0 / 120.0);
            if doc.needs_paint() {
                doc.scene(&gpu, &mut renderer);
                drawn += 1;
            }
        }
        assert!(
            if still { drawn <= 2 } else { (15..=18).contains(&drawn) },
            "{drawn} pictures in two seconds of {STAYS}, still: {still}"
        );
    }
}

/// The system of a Mac shows these pictures in the place of ours, and nobody can tell the two apart.
#[cfg(target_os = "macos")]
#[test]
fn what_the_system_plays_looks_as_what_we_paint() {
    use super::still::Plays;
    let ink = Rgba::new(0.9, 0.8, 0.7, 1.0);
    let all = [
        (Plays::Cells(Shape::Think), 16.0),
        (Plays::Cells(Shape::Read), 15.0),
        (Plays::Cells(Shape::Write), 16.0),
        (Plays::Cells(Shape::Run), 15.0),
        (Plays::Ring, 14.0),
        (Plays::Dots, 15.0),
    ];
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    for (plays, size) in all {
        for (scale, ground) in [(1.0, "#000"), (2.0, "#000"), (2.0, "#262626")] {
            let mut doc = Document::new();
            doc.set_viewport(40.0, 40.0, scale);
            let root = doc.root();
            doc.set_state(root, super::lent::May(true));
            let body = doc.body();
            doc.set_style(body, format!("margin: 0; background: {ground}"));
            let place = doc.create(stencil_ui::Tag::Div);
            doc.append(body, place);
            // Not on a whole dot.
            doc.set_style(place, "position: absolute; left: 10.25px; top: 9.5px; --words: rgb(90% 80% 70%)");
            let node = match plays {
                Plays::Cells(does) => super::cells(&mut doc, place, does, size as u32),
                Plays::Ring => super::ring(&mut doc, place, false),
                Plays::Dots => super::writes(&mut doc, place),
            };
            doc.set_style(node, format!("display: block; width: {size}px; height: {size}px; color: rgb(90% 80% 70%)"));
            let (many, each) = plays.round();
            for n in (0..many).step_by((many / 6).max(1)) {
                // The second round, after they have come into it.
                doc.update((n + many) as f64 * each * 1000.0 + 0.01);
                doc.mark_paint(node);
                let ours = crate::tests::drawn(&mut doc, &gpu, &mut renderer);
                let dots = f64::from(scale);
                let (mut layers, mut holes) = (vec![], vec![]);
                doc.native_layers(&mut layers, &mut holes);
                // The same place that the system is told.
                let rect = layers[0].rect.unwrap();
                let at = [rect.x, rect.y].map(|it| f64::from(it) * dots);
                let corner = at.map(|it| it.floor() - 1.0);
                let size = f64::from(rect.w) * dots;
                let wide = size as usize + 4;
                let still = plays.still(n, size, [at[0] - corner[0], at[1] - corner[1]], [wide; 2], ink);
                let under = if ground == "#000" { 0.0 } else { 38.0 };
                let (mut most, mut sum) = (0.0_f64, 0.0);
                for (i, dot) in still.chunks(4).enumerate() {
                    let [x, y] = [corner[0] as usize + i % wide, corner[1] as usize + i / wide];
                    let theirs = f64::from(dot[0]) + under * (1.0 - f64::from(dot[3]) / 255.0);
                    let off = (theirs - f64::from(ours.pixels[y * ours.width as usize + x].0[0])).abs();
                    (most, sum) = (most.max(off), sum + off);
                }
                let usual = sum / (wide * wide) as f64;
                assert!(
                    most <= 26.0 && usual <= 2.0,
                    "{plays:?} {scale} {ground} {n}: {most} at most, {usual} usually"
                );
            }
        }
    }
}

/// While nothing else goes on the system has the signs and we draw nothing for them. Whatever changes brings them back with the
/// same picture: a menu over them, a list that is scrolled, less motion.
#[cfg(target_os = "macos")]
#[test]
fn the_system_has_the_signs_only_while_nothing_about_them_changes() {
    use super::lent::{Lends, Lent, May};
    let mut doc = Document::new();
    doc.set_viewport(300.0, 200.0, 2.0);
    let (root, body) = (doc.root(), doc.body());
    doc.set_state(root, May(true));
    let list = doc.create(stencil_ui::Tag::Div);
    doc.append(body, list);
    doc.set_style(list, "position: absolute; left: 0; top: 0; width: 200px; height: 160px; overflow-y: auto");
    let signs: Vec<_> = (0..3)
        .map(|n| {
            let row = doc.create(stencil_ui::Tag::Div);
            doc.append(list, row);
            doc.set_style(row, format!("display: flex; height: 60px; padding-top: {}px", 20 + 10 * n));
            super::cells(&mut doc, row, Shape::Run, 16)
        })
        .collect();
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let (mut lends, mut at) = (Lends::default(), 0.0);
    let mut goes = |doc: &mut Document, lends: &mut Lends, ms: f64| {
        let (end, mut drawn) = (at + ms, 0);
        while at < end {
            at += 1000.0 / 120.0;
            doc.update(at);
            lends.looks(doc);
            if doc.needs_paint() {
                doc.scene(&gpu, &mut renderer);
                drawn += 1;
            }
        }
        drawn
    };
    let lent = |doc: &Document| signs.iter().map(|it| doc.state::<Lent>(*it).is_some()).collect::<Vec<_>>();
    assert!(goes(&mut doc, &mut lends, 200.0) > 0);
    assert_eq!(lent(&doc), [false; 3], "too early");
    goes(&mut doc, &mut lends, 600.0);
    // The third one is out of sight.
    assert_eq!(lent(&doc), [true, true, false]);
    assert_eq!(goes(&mut doc, &mut lends, 2000.0), 0, "pictures for what the system plays");

    let menu = doc.create(stencil_ui::Tag::Div);
    doc.append(body, menu);
    doc.set_style(menu, "position: absolute; left: 0; top: 0; width: 60px; height: 60px; background: #222");
    assert!(goes(&mut doc, &mut lends, 1.0) > 0);
    assert_eq!(lent(&doc), [false; 3], "a menu lies over one of them");
    assert!(goes(&mut doc, &mut lends, 1000.0) > 20, "they stand still");
    doc.remove(menu);
    goes(&mut doc, &mut lends, 600.0);
    assert_eq!(lent(&doc), [true, true, false]);

    doc.set_scroll(list, 0.0, 6.0);
    goes(&mut doc, &mut lends, 1.0);
    assert_eq!(lent(&doc), [false; 3], "they were scrolled");
    goes(&mut doc, &mut lends, 600.0);
    assert!(lent(&doc)[0]);
    let row = doc.parent(signs[0]).unwrap();
    super::cells(&mut doc, row, Shape::Read, 16);
    goes(&mut doc, &mut lends, 1.0);
    assert_eq!(lent(&doc), [false; 3], "it does something else");
    goes(&mut doc, &mut lends, 900.0);
    assert!(lent(&doc)[0]);
    doc.reduced_motion = true;
    goes(&mut doc, &mut lends, 1.0);
    assert_eq!(lent(&doc), [false; 3], "less motion");
    doc.reduced_motion = false;
    goes(&mut doc, &mut lends, 900.0);
    assert!(lent(&doc)[0]);
    doc.set_state(root, May(false));
    goes(&mut doc, &mut lends, 1.0);
    assert_eq!(lent(&doc), [false; 3], "the computer saves power");
}

/// The light along the line is the system's too, in the same step, and comes back where it is.
#[cfg(target_os = "macos")]
#[test]
fn the_light_of_the_line_goes_to_the_system_and_comes_back_where_it_is() {
    use super::lent::{Lends, Lent, May};
    let mut s = Screen::new();
    let root = s.window.ui.root();
    s.window.ui.set_state(root, May(true));
    s.say("say Good\nwait");
    s.until("the light", |s| s.says(".answer").contains("Good") && !s.all(".edge-light").is_empty());
    let (line, mut lends) = (s.one(".edge-light"), Lends::default());
    let mut lent = 0;
    for picture in 0..1200 {
        s.frame();
        lends.looks(&mut s.window.ui);
        // What an agent does is another thing only once that was painted.
        if picture % 20 == 0 {
            s.image();
        }
        s.window.ui.update(s.now);
        if s.window.ui.state::<Lent>(line).is_some() {
            lent += 1;
            assert!(!crate::clock::shoots(&s.window.ui), "we draw it as well");
        }
    }
    let (mut layers, mut holes) = (vec![], vec![]);
    s.window.ui.native_layers(&mut layers, &mut holes);
    let all: Vec<_> = layers
        .iter()
        .map(|it| {
            (
                s.window.ui.parent(it.node).map(|it| s.window.ui.node(it).classes.clone()),
                it,
                &holes[it.occluders.clone()],
            )
        })
        .collect();
    assert!(lent > 600, "the system had it in {lent} pictures of 1200: {all:#?}");
    assert!(crate::clock::next_line(&s.window.ui).is_some_and(|it| it > s.now - crate::clock::RUNS));
    s.window.ui.set_state(root, May(false));
    lends.looks(&mut s.window.ui);
    assert!(s.window.ui.state::<Lent>(line).is_none() && !s.window.ui.has_class(line, "edge-played"));
}

/// "I do like the shimmer things, just make it happen much less often, but a brighter shimmer and slower." Then: "too long,
/// maybe max 2 seconds is good". That is for the whole list and not for each title.
#[test]
fn a_light_goes_over_a_title_seldom_and_nothing_is_drawn_while_it_rests() {
    use stencil_ui::css::Property;
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let mut rest = 0;
    for (calm, away, works) in [(false, true, false), (false, false, true), (true, false, true), (false, true, true)] {
        let mut s = Screen::new();
        s.run(500.0);
        let doc = &mut s.window.ui;
        doc.reduced_motion = calm;
        let names: Vec<_> = (0..6)
            .map(|_| {
                let (body, row, name) =
                    (doc.body(), doc.create(stencil_ui::Tag::Div), doc.create(stencil_ui::Tag::Span));
                doc.toggle_class(row, "session", true);
                doc.toggle_class(row, "busy", works);
                doc.toggle_class(name, "name", true);
                doc.append_text(name, "Why the nightly build is slow");
                doc.append(row, name);
                doc.append(body, row);
                crate::clock::passes(doc, Some(name), works);
                name
            })
            .collect();
        let place = |doc: &Document, it| doc.node(it).style().computed.get(Property::BackgroundPosition).clone();
        if away {
            // What the window says when nobody sees it. It alone has to stop the light: the kit does so only on a Mac.
            let body = doc.body();
            doc.toggle_class(body, "unseen", true);
        }
        for n in 1..=12 {
            doc.update(doc.now + f64::from(n));
        }
        let begins = doc.now;
        let (mut drawn, mut together, mut between) = (0, 0, 0);
        let mut moved = [0; 6];
        let mut before: Vec<_> = names.iter().map(|it| place(doc, *it)).collect();
        // One round, 60 pictures a second.
        for n in 1..=1380 {
            doc.update(begins + f64::from(n) * 1000.0 / 60.0);
            if doc.needs_paint() {
                doc.scene(&gpu, &mut renderer);
                drawn += 1;
                between += 1;
            }
            let now: Vec<_> = names.iter().map(|it| place(doc, *it)).collect();
            let shine: Vec<_> = (0..6).filter(|i| now[*i] != before[*i]).collect();
            shine.iter().for_each(|i| moved[*i] += 1);
            together = together.max(shine.len());
            between -= i32::from(!shine.is_empty());
            before = now;
        }
        if calm || away {
            assert_eq!(moved, [0; 6], "less motion: {calm}, out of sight: {away}");
            // The rest of the window goes on here, Nova's face too, so it is counted without titles that work.
            if !works {
                rest = drawn;
            }
            // One title alone would add 120 pictures. The face blinks when it likes.
            assert!(drawn <= rest + if calm { 3 } else { 40 }, "{drawn} pictures, {rest} without the light");
            continue;
        }
        // 2 s of 23, in every picture of them, and the same 2 s for all.
        assert!(moved.iter().all(|it| (116..=122).contains(it)), "{moved:?}");
        assert_eq!(together, 6, "all at once");
        // Between two passes no more is drawn than without them.
        assert!(between <= rest + 3, "{between} pictures while it rests, {rest} without the light");
        println!("{drawn} pictures in 23 s for six titles, at most {together} together");
    }
}

fn sign_frames(shape: Shape) -> impl FnMut(f64) -> bool {
    let mut doc = Document::new();
    doc.set_viewport(100.0, 100.0, 2.0);
    let body = doc.body();
    let sign = now(&mut doc, body, shape);
    doc.set_style(sign, "display: block; width: 16px; height: 16px");
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    move |time| {
        doc.update(time);
        let redraw = doc.needs_paint();
        if redraw {
            doc.scene(&gpu, &mut renderer);
        }
        redraw
    }
}

/// So many signs of helpers at work beside each other, and with them the words that have the light when `words`.
fn helpers_at_work(many: usize, works: bool, words: bool) -> Document {
    let mut doc = Document::new();
    doc.add_sheet("look", include_str!("../tokens.css"));
    doc.add_sheet("signs", include_str!("../look.css"));
    doc.set_viewport(1200.0, 800.0, 2.0);
    let body = doc.body();
    if words {
        let says = doc.create(stencil_ui::Tag::Div);
        doc.append_text(says, "Waiting for 20 helpers");
        doc.add_class(says, "talk-says");
        doc.append(body, says);
        crate::clock::shine(&mut doc, Some(says), crate::clock::Light::Words);
    }
    for place in 0..many {
        let row = doc.create(stencil_ui::Tag::Div);
        doc.append(body, row);
        if works {
            super::works(&mut doc, row, place)
        } else {
            who(&mut doc, row, place, false)
        };
    }
    doc
}

/// In one round of the light, at 120 looks a second: in which of them there was a new picture.
fn round_of(doc: &mut Document) -> Vec<u32> {
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let mut drawn = vec![];
    for i in 0..864 {
        doc.update(f64::from(i) * 1000.0 / 120.0);
        if doc.needs_paint() {
            doc.scene(&gpu, &mut renderer);
            // The first two rounds are the beginning.
            drawn.extend((i >= 576).then(|| i - 576));
        }
    }
    drawn
}

/// "Those guys" move while they work. Twenty share one clock: the light goes over them in one wave, and then nothing is drawn
/// for them until the next one.
#[test]
fn the_light_over_twenty_helpers_is_one_wave_and_then_they_rest() {
    let twenty = round_of(&mut helpers_at_work(20, true, false));
    assert!((20..=30).contains(&twenty.len()), "{twenty:?}");
    assert!(twenty.iter().all(|it| *it <= 112), "over after 0.9 s of 2.4: {twenty:?}");
    let one = round_of(&mut helpers_at_work(1, true, false));
    assert!((14..=20).contains(&one.len()), "{one:?}");
    assert_eq!(round_of(&mut helpers_at_work(20, false, false)), [0; 0], "who does not work asks for none");
    let mut calm = helpers_at_work(20, true, false);
    calm.reduced_motion = true;
    assert_eq!(round_of(&mut calm), [0; 0], "nor with less motion");
}

/// The last one, when it is done, and never again.
#[test]
fn the_light_goes_once_more_over_a_helper_that_is_done() {
    use super::gleam::{Goes, OVER, far};
    assert_eq!(far(Goes::Once(1000.0), 0.0, 1000.0 + OVER / 2.0), (Some(0.5), Some(0.0)));
    assert_eq!(far(Goes::Once(1000.0), 0.0, 1000.0 + OVER), (None, None));
    // One at work has it again with the next round, each a little after the one before it.
    assert_eq!(far(Goes::Round(0), 0.0, 0.0).0, Some(0.0));
    assert_eq!(far(Goes::Round(1), 0.0, 0.0), (None, Some(60.0)));
}

/// `cargo test -- --ignored --exact --nocapture signs::tests::what_twenty_helpers_cost`
#[test]
#[ignore = "a measurement"]
fn what_twenty_helpers_cost() {
    use stencil_window::perf::thread_cpu_ms;
    let gpu = crate::tests::gpu();
    for round in 0..3 {
        for (says, many, works, words) in [
            ("the light over the words alone", 0, false, true),
            ("and 20 that stand still", 20, false, true),
            ("and 20 at work", 20, true, true),
            ("20 at work and no words", 20, true, false),
        ] {
            let mut doc = helpers_at_work(many, works, words);
            let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
            let (mut drawn, mut cpu) = (0, 0.0);
            for i in 0..2_880 {
                let from = thread_cpu_ms();
                doc.update(f64::from(i) * 1000.0 / 120.0);
                if doc.needs_paint() {
                    let ground = doc.canvas_color();
                    let (scene, fonts) = doc.frame(&gpu, &mut renderer);
                    renderer.render_offscreen(&gpu, scene, fonts, 2400, 1600, 2.0, ground);
                    drawn += 1;
                }
                cpu += thread_cpu_ms() - from;
            }
            println!(
                "COST {round} {says}: {:.1} pictures a second, {:.2} % of a core",
                f64::from(drawn) / 24.0,
                cpu / 240.0
            );
        }
    }
}
