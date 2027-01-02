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
    s.until("it works at the left", |s| s.all(".session.busy .stands .glyph").len() == 1);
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

/// The arithmetic is that of the drawing the owner chose from, and after a week it is still at the same place.
#[test]
fn the_light_and_the_line_are_those_of_the_drawing() {
    use super::cells::{arc, hexagon, next, points};
    let near = |t: f64, i: usize, is: [f64; 4]| {
        let ([x, y], half, light) = hexagon(t)[i];
        let far = [x, y, half, light].iter().zip(is).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        assert!(far < 1e-3, "cell {i} at {t}: {x} {y} {half} {light}, not {is:?}");
    };
    near(0.0, 0, [0.6725, 0.2012, 0.148, 1.0]);
    near(0.0, 3, [0.3275, 0.7988, 0.148, 0.2835]);
    near(0.0, 6, [0.5, 0.5, 0.148, 0.5]);
    near(0.3, 0, [0.6725, 0.2012, 0.148, 0.6015]);
    near(0.3, 3, [0.3275, 0.7988, 0.148, 0.22]);
    near(0.3, 6, [0.5, 0.5, 0.148, 0.5]);
    near(1.0, 0, [0.6725, 0.2012, 0.148, 0.3011]);
    near(1.0, 3, [0.3275, 0.7988, 0.148, 0.5156]);
    near(1.0, 6, [0.5, 0.5, 0.148, 0.5]);
    near(2.1, 0, [0.6725, 0.2012, 0.148, 0.22]);
    near(2.1, 3, [0.3275, 0.7988, 0.148, 0.6934]);
    near(2.1, 6, [0.5, 0.5, 0.148, 0.5]);
    let near = |t: f64, is: [f64; 2]| {
        let [from, long, _] = arc(t).1[1];
        assert!((from - is[0]).abs() + (long - is[1]).abs() < 1e-3, "the line at {t}: {from} {long}, not {is:?}");
    };
    near(0.0, [-0.4, 0.4]);
    near(0.3, [-0.2421, 0.4821]);
    near(1.0, [0.3295, 0.4705]);
    near(2.1, [1.3813, 0.2987]);
    for (run, is) in [
        ([0.0, 0.02, 1.0], [0.4637, 0.1189]),
        ([0.0, 0.1, 1.0], [0.639, 0.1703]),
        ([0.0, 0.27, 1.0], [0.8551, 0.4634]),
        ([0.0, 0.5, 1.0], [0.58, 0.8638]),
        ([0.0, 0.83, 1.0], [0.1449, 0.3952]),
    ] {
        let [x, y] = points(run)[60];
        assert!((x - is[0]).hypot(y - is[1]) < 1e-3, "after {run:?}: {x} {y}, not {is:?}");
    }
    const WEEK: f64 = 604_800.0;
    for t in [0.0, 0.2, 0.7, 2.4] {
        for (a, b) in hexagon(t).into_iter().zip(hexagon(t + WEEK)) {
            assert!(a.0 == b.0 && (a.2 - b.2).abs() < 1e-6, "{a:?} {b:?}");
        }
        let [a, b] = [t, t + WEEK].map(|t| points(arc(t).1[1]));
        assert!(a.iter().zip(b).all(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6), "after a week");
    }
    // On a screen of 60 and on one of 144 no picture is made twice.
    for (apart, every) in [(1.0 / 30.0, 1.0), (1.0 / 30.0, 3.0), (1.0 / 36.0, 1.0), (1.0 / 36.0, 3.0)] {
        let all: Vec<_> = std::iter::successors(Some(0.0), |at| Some(next(*at, apart, every))).take(200).collect();
        for two in all.windows(2) {
            let same = hexagon(two[0]) == hexagon(two[1]) || arc(two[0]) == arc(two[1]);
            assert!(!same, "{} and {} are the same picture", two[0], two[1]);
        }
    }
}

/// "Hexagon arc in list and the other one into the chat": wherever a session is one of many a line runs round a hexagon, and the
/// seven cells stand over the box of its talk. By what one sees: our own names for the two have misled us before.
#[test]
fn a_line_runs_wherever_a_session_is_one_of_many_and_seven_cells_stand_over_its_box() {
    /// What lies there in the picture, against the ground between the middle and what goes round it.
    fn looks(s: &mut Screen, what: &str) -> &'static str {
        let at = *s.all(what).first().unwrap_or_else(|| panic!("no {what}"));
        let ([left, top, wide, _], scale, image) = (s.rect(at), s.window.ui.scale, s.image());
        let dot = |x: f32, y: f32| {
            let [x, y] = [left + x * wide, top + y * wide].map(|it| (it * scale) as usize);
            i32::from(image.pixels[y * image.width as usize + x].0[1])
        };
        let is = |x, y| (dot(x, y) - dot(0.5, 0.24)).abs() > 12;
        // The line goes over the upper corner. Two of the cells lie at both sides of that, and nothing between them.
        match (is(0.5, 0.115), is(0.6725, 0.2012)) {
            (true, true) => "a line",
            (false, true) => "cells",
            _ => "nothing",
        }
    }
    let begins = |words: &str| {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.say(words);
        let home = s.window.nova.here().unwrap();
        (s, home)
    };
    let mut seen = vec![];
    let (mut s, home) = begins("plan say Swept, say Mopped\nwait");
    s.until("its list", |s| !s.all(&format!("#doing-{home}")).is_empty());
    s.run(600.0);
    for (place, what) in
        [("box", ".talk-does .glyph"), ("list", ".session.busy .stands .glyph"), ("tab", ".tab .sign .glyph")]
    {
        seen.push((place, looks(&mut s, what)));
    }
    s.press(&format!("#doing-{home}"));
    s.run(600.0);
    seen.push(("its own list", looks(&mut s, ".plan-of-list.now .glyph")));
    s.press("#control");
    s.sifts(&["In progress"]);
    s.run(600.0);
    seen.push(("a row of the Inbox", looks(&mut s, ".row-of .glyph")));
    let (mut s, home) = begins(r#"tool plan {"title": "Two", "steps": [{"words": "wait"}, {"words": "say Good"}]}"#);
    s.until("the plan", |s| s.window.nova.desk.plan(home).is_some() && s.window.nova.desk.running().is_empty());
    s.run(64.0);
    s.press(&format!("#change-{home}"));
    s.press("#start-plan");
    s.until("it begins", |s| !s.all(".pl-works .glyph").is_empty());
    s.run(600.0);
    seen.push(("plan", looks(&mut s, ".pl-works .glyph")));
    let should = seen.iter().map(|it| (it.0, if it.0 == "box" { "cells" } else { "a line" })).collect::<Vec<_>>();
    assert_eq!(seen, should);
}

/// "The rotation on the little hexagon spinner is okay but it's a little bit iffy" (31 December). A fifth of a dot was left between
/// two cells, so the six ran into one ring. At 14 points and one dot for each, as on a screen of 1920 x 1080, a whole one stays.
#[test]
fn the_parts_of_a_sign_never_run_together() {
    use super::cells::{WIDE, arc, hexagon, points};
    let cells = hexagon(0.0);
    for (i, ([ax, ay], a, _)) in cells.iter().enumerate() {
        for ([bx, by], b, _) in &cells[i + 1..] {
            // All of them stand upright, so the widest of their three sides says how far they are from each other.
            let sides = [0.0, 1.0, 2.0].map(|it: f64| (it * std::f64::consts::PI / 3.0).sin_cos());
            let far = sides.map(|(sin, cos)| ((ax - bx) * cos + (ay - by) * sin).abs()).into_iter().fold(0.0, f64::max);
            let between = (far - (a + b) * 0.75_f64.sqrt()) * 14.0;
            assert!(between >= 1.0, "{between:.2} of a dot between cell {i} and another");
        }
        assert!([ax, ay].iter().all(|it| (*it - 0.5).abs() + a <= 0.5), "cell {i} is cut off");
    }
    for n in 0..=75 {
        let ((middle, half, _), [_, run]) = arc(f64::from(n) / 30.0);
        for [x, y] in points(run) {
            let between = ((x - middle[0]).hypot(y - middle[1]) - half - WIDE / 2.0) * 14.0;
            assert!(between >= 1.0, "{between:.2} of a dot between the line and the cell, picture {n}");
            assert!([x, y].iter().all(|it| (it - 0.5).abs() + WIDE / 2.0 <= 0.5), "it is cut off, picture {n}");
        }
    }
}

/// "Instead of rotating like today, it'll be the arc" (31 December). The cells stand, and a light goes round the six, one after
/// the other. The last picture of a round goes over into the first, or one sees where it begins.
#[test]
fn the_light_goes_round_and_the_cells_stand() {
    const WIDE: usize = 56;
    let light = super::still::Plays::Hexagon;
    let (times, mut known) = (light.times(), super::still::Covers::new());
    let all: Vec<Vec<u8>> = times[..times.len() - 1]
        .iter()
        .map(|t| light.still(*t, WIDE as f64, [0.0; 2], [WIDE; 2], Rgba::WHITE, &mut known))
        .map(|dots| dots.chunks(4).map(|it| it[3]).collect())
        .collect();
    // The edge of a cell has little of its light, and so more or less by what the light is. But what lies in one is never empty.
    // Of the Comb, which turned, 1574 dots were empty at times.
    let empty = |at: usize| all.iter().any(|it| it[at] > 8) && all.iter().any(|it| it[at] == 0);
    assert_eq!((0..WIDE * WIDE).filter(|at| empty(*at)).count(), 0, "the cells stay where they are");
    let six = |n: usize| -> [u8; 6] {
        std::array::from_fn(|i| {
            let (sin, cos) = ((i as f64 + 0.5) * std::f64::consts::TAU / 6.0).sin_cos();
            let [x, y] = [0.5 + 0.34 * sin, 0.5 - 0.34 * cos].map(|it| (it * WIDE as f64) as usize);
            all[n][y * WIDE + x]
        })
    };
    let mut first: Vec<_> =
        (0..all.len()).map(|n| (0..6).max_by_key(|i| six(n)[*i]).expect("one is the brightest")).collect();
    first.dedup();
    assert_eq!(first[..6], [0, 1, 2, 3, 4, 5], "by the clock: {first:?}");
    for n in 0..all.len() {
        let (now, next) = (six(n), six((n + 1) % all.len()));
        let leap = now.iter().zip(next).map(|(a, b)| a.abs_diff(b)).max();
        assert!(leap < Some(64), "a leap after picture {n} of {}: {now:?}, then {next:?}", all.len());
    }
}

/// What the card of a Mac holds while it plays the sign by itself: one round. There were 115 pictures for six steps of the Comb.
#[test]
fn the_system_gets_one_round_of_the_light() {
    let times = super::still::Plays::Hexagon.times();
    let (from, held) = (std::time::Instant::now(), 32 * 32 * 4 * (times.len() - 1));
    let mut known = super::still::Covers::new();
    for t in &times[..times.len() - 1] {
        std::hint::black_box(super::still::Plays::Hexagon.still(*t, 28.0, [2.0; 2], [32; 2], Rgba::WHITE, &mut known));
    }
    println!("HEXAGON {} pictures, {held} bytes, made in {:?}", times.len() - 1, from.elapsed());
    assert!(times.is_sorted() && times[0] == 0.0 && times[times.len() - 1] == 1.25, "{times:?}");
    assert!(times.len() - 1 <= 115, "{} pictures", times.len() - 1);
    assert_eq!(known.len(), 7, "the cells stand, so each edge is looked at once");
    let (arc, mut known) = (super::still::Plays::Arc, super::still::Covers::new());
    let (times, from) = (arc.times(), std::time::Instant::now());
    for t in &times[..times.len() - 1] {
        std::hint::black_box(arc.still(*t, 28.0, [2.0; 2], [32; 2], Rgba::WHITE, &mut known));
    }
    println!(
        "ARC {} pictures, {} bytes, made in {:?}",
        times.len() - 1,
        32 * 32 * 4 * (times.len() - 1),
        from.elapsed()
    );
    assert!(times.len() - 1 <= 75 && times[times.len() - 1] == 2.5, "two rounds: {times:?}");
}

/// So many of what one of them draws, each in its own row as in the list.
fn sessions_at_work(many: usize, draws: impl Fn(&mut Document, NodeId)) -> Document {
    let mut doc = Document::new();
    doc.set_viewport(400.0, 1100.0, 2.0);
    let body = doc.body();
    for _ in 0..many {
        let row = doc.create(stencil_ui::Tag::Div);
        doc.append(body, row);
        doc.set_style(row, "display: flex; height: 26px");
        draws(&mut doc, row);
    }
    doc
}

/// So many seconds, where nothing wakes the window but what the signs ask for: when it woke, when it drew, and milliseconds
/// for all of that. The three seconds before them are the beginning.
fn asked_for(doc: &mut Document, seconds: f64) -> (Vec<f64>, Vec<f64>, f64) {
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let (mut woke, mut drawn, mut took, mut now) = (vec![], vec![], 0.0, 0.0);
    let (begins, ends) = (3000.0, 3000.0 + seconds * 1000.0);
    doc.update(now);
    doc.scene(&gpu, &mut renderer);
    while let Some(at) = doc.next_timer_due().filter(|at| *at < ends) {
        now = at.max(now + 1000.0 / 120.0);
        let from = std::time::Instant::now();
        doc.update(now);
        let draws = doc.needs_paint();
        if draws {
            doc.scene(&gpu, &mut renderer);
        }
        if now >= begins {
            took += from.elapsed().as_secs_f64() * 1000.0;
            woke.push(now);
            drawn.extend(draws.then_some(now));
        }
    }
    (woke, drawn, took)
}

/// The Comb turned a step and rested, and asked for 127 pictures in ten seconds. The light of the hexagon goes round without a rest
/// and asks for no more than that: there are ten a second and more, evenly. The arc moves, and with ten it would leap by more
/// than it is wide, so it has the thirty that it had over the box. Forty of either ask for as many as one.
#[test]
fn what_says_at_work_never_rests_and_forty_ask_for_as_many_pictures_as_one() {
    type Sign = fn(&mut Document, NodeId) -> NodeId;
    let arc: Sign = |doc, at| one_of_many(doc, at, false);
    for (name, sign, few, still) in [("ARC", arc, 295..=301, 50.0), ("HEXAGON", over_box, 95..=127, 110.0)] {
        let all = [1, 10, 40].map(|many| {
            let mut doc = sessions_at_work(many, |doc, at| _ = sign(doc, at));
            let (woke, drawn, took) = asked_for(&mut doc, 10.0);
            println!("{name} {many} at work, ten seconds: woke {}, drew {}, {took:.1} ms", woke.len(), drawn.len());
            (woke, drawn)
        });
        for (woke, drawn) in &all {
            assert!(few.contains(&drawn.len()), "{name}: {} pictures", drawn.len());
            assert!(woke.len() <= drawn.len() + 1, "{name}: {} wakes for {} pictures", woke.len(), drawn.len());
            let rests = drawn.windows(2).map(|it| it[1] - it[0]).fold(0.0, f64::max);
            assert!(rests < still, "{name}: it stood still for {rests:.0} ms");
            assert_eq!((woke, drawn), (&all[0].0, &all[0].1), "{name}: all of them go together");
        }
    }
}

/// All of them show the same moment, so the line of a picture is made once and only sized and moved for the others. Each made its
/// own, and so forty of them took a tenth of a core where we paint them.
#[test]
fn forty_arcs_make_their_line_once_for_a_picture() {
    use super::cells::EDGES;
    let made = [1, 40].map(|many| {
        let mut doc = sessions_at_work(many, |doc, at| _ = one_of_many(doc, at, false));
        EDGES.set(0);
        let (_, drawn, took) = asked_for(&mut doc, 10.0);
        println!("ARC {many} at work, ten seconds: {} edges, {} pictures, {took:.1} ms", EDGES.get(), drawn.len());
        EDGES.get()
    });
    // Thirteen seconds of thirty pictures, and the whole way.
    assert!(made.iter().all(|it| (380..=395).contains(it)), "{made:?} edges for one and for forty");
}

/// `NOVA_PICTURES=<folder>`: what forty at work in a list cost in ten seconds where we paint them, five times each, and how long a
/// round of theirs takes to make for a system that plays it.
#[test]
#[ignore = "a measurement"]
fn what_forty_at_work_cost() {
    use super::still::{Covers, Plays};
    type Sign = fn(&mut Document, NodeId) -> NodeId;
    let arc: Sign = |doc, at| one_of_many(doc, at, false);
    let mut told = String::new();
    for (name, sign, plays) in [("arc", arc, Plays::Arc), ("hexagon", over_box as Sign, Plays::Hexagon)] {
        for many in [1, 10, 40] {
            let five = [(); 5].map(|()| asked_for(&mut sessions_at_work(many, |doc, at| _ = sign(doc, at)), 10.0));
            let mut took = five.each_ref().map(|it| it.2);
            took.sort_by(f64::total_cmp);
            told += &format!("{name} {many}: {} pictures, {took:.1?} ms\n", five[0].1.len());
        }
        let times = plays.times();
        let mut made = [(); 5].map(|()| {
            let (mut known, from) = (Covers::new(), std::time::Instant::now());
            for t in &times[..times.len() - 1] {
                std::hint::black_box(plays.still(*t, 28.0, [2.0; 2], [32; 2], Rgba::WHITE, &mut known));
            }
            from.elapsed()
        });
        made.sort();
        told += &format!("{name} for the system: {} pictures, made in {made:.1?}\n", times.len() - 1);
    }
    println!("{told}");
    crate::tests::notes("forty-at-work", &told);
}

/// The session in front has the arc in the list and the hexagon over its box. Both go by one beat, so the light costs no picture
/// more. In twelve a second of its own it had six that the line did not have.
#[test]
fn the_light_comes_in_the_pictures_of_the_line() {
    let of = |both: bool| {
        let mut doc = sessions_at_work(1, |doc, at| {
            let mut place = || {
                let it = doc.create(stencil_ui::Tag::Div);
                doc.append(at, it);
                doc.set_style(it, "display: flex");
                it
            };
            let places = [place(), place()];
            one_of_many(doc, places[0], false);
            if both {
                over_box(doc, places[1]);
            }
        });
        let (woke, drawn, _) = asked_for(&mut doc, 10.0);
        (woke.len(), drawn.len())
    };
    let (alone, both) = (of(false), of(true));
    assert!(alone.1 > 250, "the line alone: {alone:?}");
    assert_eq!(both, alone, "with the light, and without");
}

/// With less motion it stays in its place, and gets brighter and darker eight times a second. It stood quite still, and looked
/// broken. Still is only one that waits.
#[test]
fn with_less_motion_a_session_at_work_only_gets_brighter_and_darker() {
    for (calm, waits) in [(true, false), (false, true), (true, true)] {
        let mut doc = sessions_at_work(30, |doc, at| _ = one_of_many(doc, at, waits));
        doc.reduced_motion = calm;
        let (woke, drawn, _) = asked_for(&mut doc, 2.0);
        let few = if waits { 0..=0 } else { 15..=17 };
        assert!(few.contains(&drawn.len()), "{} pictures in two seconds, waits: {waits}", drawn.len());
        assert!(woke.len() <= drawn.len(), "{} wakes for {} pictures", woke.len(), drawn.len());
    }
}

/// "All states in one 16 px black-and-white picture, each another shape" (#730). One that waits was the Comb that stands still, and in
/// a glance that is one at work.
#[test]
fn each_state_has_a_shape_of_its_own_at_16_px_without_colour() {
    use nova_desk::Sign;
    const SIDE: f32 = 16.0;
    let all = [
        ("works", Sign::Works(Shape::Read)),
        ("asks", Sign::NeedsYou),
        ("waits", Sign::Waits),
        ("limit", Sign::Limit),
        ("done", Sign::New),
        ("failed", Sign::Stopped),
        ("rests", Sign::Seen),
    ];
    let mut s = Screen::new();
    s.run(300.0);
    let wide = SIDE * all.len() as f32;
    s.window.ui.set_viewport(wide, SIDE, 1.0);
    let doc = &mut s.window.ui;
    let (body, row) = (doc.body(), doc.create(stencil_ui::Tag::Div));
    doc.set_style(
        row,
        "position: fixed; inset: 0; z-index: 999; display: flex; background: #fff; color: #000; --words: #000",
    );
    doc.append(body, row);
    for (_, sign) in all {
        let at = doc.create(stencil_ui::Tag::Div);
        doc.set_style(at, "flex: none; display: grid; place-items: center; width: 16px; height: 16px; color: #000");
        doc.append(row, at);
        match crate::marks::looks(sign).1 {
            Some(it) => _ = crate::marks::picture(doc, at, it),
            None => _ = ui!(retain doc, at => <i:rests style="width: 7px; height: 7px"/>),
        }
    }
    s.shot("states-16");
    // What works moves: it is another shape in each of its pictures.
    let from = s.now;
    let mut least = (f64::MAX, "", "");
    for n in 0..30 {
        s.frame_at(from + f64::from(n) * 100.0);
        let image = s.image();
        assert_eq!((image.width, image.height), (wide as u32, SIDE as u32));
        let ink = |of: usize| {
            let side = SIDE as usize;
            (0..side * side)
                .map(|it| {
                    let [r, g, b, _] = image.pixels[(it / side) * image.width as usize + of * side + it % side].0;
                    assert!(r.abs_diff(g) < 3 && g.abs_diff(b) < 3, "{}: a colour", all[of].0);
                    1.0 - f64::from(g) / 255.0
                })
                .collect::<Vec<_>>()
        };
        let inks: Vec<_> = (0..all.len()).map(ink).collect();
        for a in 0..all.len() {
            assert!(inks[a].iter().sum::<f64>() > 8.0, "{} is to be seen", all[a].0);
            for b in 0..a {
                // So many whole dots differ.
                let off: f64 = inks[a].iter().zip(&inks[b]).map(|(a, b)| (a - b).abs()).sum();
                if off < least.0 {
                    least = (off, all[b].0, all[a].0);
                }
            }
        }
    }
    assert!(least.0 >= 14.0, "{least:?} look alike");
}

/// The system of a Mac shows these pictures in the place of ours, and nobody can tell the two apart.
#[test]
fn what_the_system_plays_looks_as_what_we_paint() {
    use super::still::Plays;
    let ink = Rgba::new(0.9, 0.8, 0.7, 1.0);
    let all = [
        (Plays::Cells(Shape::Think), 16.0),
        (Plays::Cells(Shape::Read), 15.0),
        (Plays::Cells(Shape::Write), 16.0),
        (Plays::Cells(Shape::Run), 15.0),
        (Plays::Arc, 14.0),
        (Plays::Hexagon, 16.0),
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
                Plays::Arc => super::one_of_many(&mut doc, place, false),
                Plays::Hexagon => super::over_box(&mut doc, place),
                Plays::Dots => super::writes(&mut doc, place),
            };
            doc.set_style(node, format!("display: block; width: {size}px; height: {size}px; color: rgb(90% 80% 70%)"));
            let times = plays.times();
            let (many, round) = (times.len() - 1, times[times.len() - 1]);
            // Both are painted for a moment a little later than their picture.
            let early = if matches!(plays, Plays::Arc | Plays::Hexagon) { super::cells::EARLY } else { 0.0 };
            for &t in times[..many].iter().step_by((many / 7).max(1)) {
                // The second round, after they have come into it.
                doc.update((t + round) * 1000.0 + 0.01 - early);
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
                let still = plays.still(
                    t,
                    size,
                    [at[0] - corner[0], at[1] - corner[1]],
                    [wide; 2],
                    ink,
                    &mut Default::default(),
                );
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
                    "{plays:?} {scale} {ground} {t}: {most} at most, {usual} usually"
                );
            }
        }
    }
}

/// While nothing else goes on the system has the signs and we draw nothing for them. Whatever changes brings them back with the
/// same picture: a menu over them, a list that is scrolled, less motion.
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
    assert!(lends.moved.is_empty(), "they stand where they stood");
    assert!(goes(&mut doc, &mut lends, 1000.0) > 20, "they stand still");
    doc.remove(menu);
    goes(&mut doc, &mut lends, 600.0);
    assert_eq!(lent(&doc), [true, true, false]);

    doc.set_scroll(list, 0.0, 6.0);
    goes(&mut doc, &mut lends, 1.0);
    assert_eq!(lent(&doc), [false; 3], "they were scrolled");
    assert!([0, 1].iter().all(|n| lends.moved.contains(&signs[*n])), "they stand elsewhere");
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

/// With nine at work Nova drew them all again, 30 and 60 times a second.
#[test]
fn the_system_has_the_signs_of_a_long_list_too() {
    use super::lent::{Lends, Lent, May};
    let mut doc = Document::new();
    doc.set_viewport(400.0, 1100.0, 2.0);
    let (root, body) = (doc.root(), doc.body());
    doc.set_state(root, May(true));
    let signs: Vec<_> = (0..40)
        .map(|n| {
            let place = doc.create(stencil_ui::Tag::Div);
            doc.append(body, place);
            let [left, top] = [20 + n % 2 * 100, 20 + n / 2 * 52];
            // As in the app, where a sign lies in a row: by itself it would have no size.
            doc.set_style(place, format!("position: absolute; display: flex; left: {left}px; top: {top}px"));
            if n % 2 == 0 {
                super::one_of_many(&mut doc, place, false)
            } else {
                super::cells(&mut doc, place, Shape::Run, 16)
            }
        })
        .collect();
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let (mut lends, mut drawn) = (Lends::default(), 0);
    for picture in 0..360 {
        doc.update(f64::from(picture) * 1000.0 / 120.0);
        lends.looks(&mut doc);
        if doc.needs_paint() {
            doc.scene(&gpu, &mut renderer);
            drawn += u32::from(picture >= 120);
        }
    }
    assert!(signs.iter().all(|it| doc.state::<Lent>(*it).is_some()), "{} of 40", lends.out.len());
    assert_eq!(drawn, 0, "pictures in two seconds");
}

/// Under the settings a light and a sign went on, and with each of their pictures the graphics blurred that whole glass. Here,
/// as on the screen of a small MacBook Pro, the line of the box comes out a few points beside them.
#[test]
fn what_moves_under_the_settings_holds_still_until_they_are_shut() {
    use crate::clock::{WAY, WIDE, WORDS};
    use stencil_ui::css::{Property, Value};
    let mut s = Screen::new();
    s.window.ui.set_viewport(1512.0, 982.0, 2.0);
    s.say("say Good\nwait");
    s.until("the light", |s| s.says(".answer").contains("Good") && !s.all(".talk-says").is_empty());
    s.run(600.0);
    let (words, line) = (s.one(".talk-says"), s.one(".edge-light"));
    let light = |s: &Screen| {
        let Value::Positions(at) = s.window.ui.node(words).style().computed.get(Property::BackgroundPosition).clone()
        else {
            panic!("no place")
        };
        at[0].x.resolve(&Default::default())
    };
    let [x, y, w, h] = s.rect(words);
    let around = [x - 60.0, y - 20.0, w + 90.0, h + 40.0];
    // In how many of 48 pictures, a whole round, the light, and what one sees there and around it, are others than in the one
    // before, and between which corners. The light is past these few words in half of them.
    let changes = |s: &mut Screen| {
        let (mut all, wide, mut place) = (vec![], (around[2] * 2.0) as usize, [f32::MAX, f32::MAX, 0.0, 0.0]);
        for _ in 0..48 {
            s.run(50.0);
            let shot = s.image();
            all.push((light(s), crate::tests::dots(&shot, around)));
        }
        for two in all.windows(2) {
            for i in (0..two[0].1.len()).filter(|i| two[0].1[*i] != two[1].1[*i]) {
                let [x, y] = [around[0] + (i % wide) as f32 / 2.0, around[1] + (i / wide) as f32 / 2.0];
                place = [place[0].min(x), place[1].min(y), place[2].max(x), place[3].max(y)];
            }
        }
        let count = |other: fn(&[(f32, Vec<_>)]) -> bool| all.windows(2).filter(|it| other(it)).count();
        ([count(|it| it[0].0 != it[1].0), count(|it| it[0].1 != it[1].1)], place)
    };
    let (before, _) = changes(&mut s);
    assert!(before[0] >= 6 && before[1] >= 20, "the light goes on: {before:?}");
    s.general();
    s.run(900.0);
    s.shot("light-under-the-settings");
    let (under, place) = changes(&mut s);
    let held = [words, line].map(|it| s.window.ui.has_class(it, "under-glass"));
    let next = crate::clock::runs(&s.window.ui);
    assert!(held == [true; 2] && next.is_none(), "they hold still: {held:?}, and the next picture comes in {next:?}");
    // The time beside the words is another one with each second.
    assert!(under[0] == 0 && under[1] <= 6, "{under:?} pictures behind the glass are others, between {place:?}");
    let ([left, _, wide, _], [x, _, w, _], tab) = (s.rect(s.one(".sheet")), s.rect(line), s.one(".tab .glyph"));
    assert!(x + w > left + wide, "the line ends at {} and the settings at {}", x + w, left + wide);
    assert!(!super::under::is(&s.window.ui, tab), "what stands beside the glass goes on");

    s.general();
    s.run(700.0);
    let (began, mut off, mut moves) = (crate::clock::began(&s.window.ui).unwrap(), 0.0_f64, 0);
    for _ in 0..60 {
        s.run(50.0);
        let gone = (s.window.ui.now - began).rem_euclid(WORDS);
        // Later it is past these few words and waits for its next round.
        if (60.0..1100.0).contains(&gone) {
            moves += 1;
            off = off.max((f64::from(light(&s)) - (gone * WAY / WORDS - WIDE)).abs());
        }
    }
    assert!(moves > 10 && off < 20.0, "it is {off} points from where the others are, in {moves} pictures");
}

/// The light over a helper and the face of Nova went on under the settings, and that light stood still for good after another
/// desktop.
#[test]
fn every_sign_holds_still_where_nobody_sees_it_and_goes_on_after_it() {
    type Sign = fn(&mut Document, NodeId) -> NodeId;
    let signs: [(&str, Sign); 5] = [
        ("a helper", |doc, at| super::works(doc, at, 0)),
        ("what happens now", |doc, at| now(doc, at, Shape::Run)),
        ("a session in the list", |doc, at| one_of_many(doc, at, false)),
        ("words on their way", writes),
        ("the face of Nova", |doc, at| face(doc, at, Mood::Works, ("white", super::face::Form::Soft), 20)),
    ];
    let gpu = crate::tests::gpu();
    let all = signs.map(|(name, sign)| {
        let mut doc = helpers_at_work(0, false, false);
        let (body, sheet) = (doc.body(), doc.create(stencil_ui::Tag::Div));
        sign(&mut doc, body);
        doc.set_style(sheet, "position: absolute; inset: 0");
        doc.append(body, sheet);
        let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
        let mut drawn = |doc: &mut Document, seconds: std::ops::Range<u32>| {
            let looks = (seconds.start * 120..seconds.end * 120).filter(|i| {
                doc.update(f64::from(*i) * 1000.0 / 120.0);
                doc.needs_paint() && {
                    doc.scene(&gpu, &mut renderer);
                    true
                }
            });
            looks.count()
        };
        let moves = drawn(&mut doc, 0..3) > 10;
        super::under::lies(&mut doc, &[sheet]);
        // The picture that was asked for before that still comes.
        let rests = drawn(&mut doc, 3..4) < 3 && drawn(&mut doc, 4..7) == 0;
        super::under::lies(&mut doc, &[]);
        let goes_on = drawn(&mut doc, 7..10) > 10;
        doc.set_occluded(true);
        drawn(&mut doc, 10..12);
        doc.set_occluded(false);
        super::go_on(&mut doc);
        (name, moves, rests, goes_on, drawn(&mut doc, 12..15) > 10)
    });
    assert_eq!(
        all,
        signs.map(|(name, _)| (name, true, true, true, true)),
        "it moves, rests under it, goes on, and again"
    );
}

/// While the settings stood in front of an agent at work Nova drew every sign of the window itself, for the line of the box
/// that lies partly under them.
#[test]
fn the_system_keeps_the_signs_beside_the_settings() {
    use super::lent::{Lends, Lent, May};
    let mut s = Screen::new();
    s.window.ui.set_viewport(1512.0, 982.0, 2.0);
    let root = s.window.ui.root();
    s.window.ui.set_state(root, May(true));
    s.say("say Good\nwait");
    s.until("the light", |s| s.says(".answer").contains("Good") && !s.all(".talk-says").is_empty());
    let (tab, line, mut lends) = (s.one(".tab .glyph"), s.one(".edge-light"), Lends::default());
    // The light over the titles has just gone by, and comes again in twenty seconds.
    let left = 23_000.0 - s.now % 23_000.0;
    s.jump((left + 3_000.0) / 1000.0);
    let has = |s: &mut Screen, lends: &mut Lends| {
        for picture in 0..240 {
            s.frame();
            lends.looks(&mut s.window.ui);
            // What an agent does is another thing only once that was painted.
            if picture % 20 == 0 {
                s.image();
            }
        }
        [tab, line].map(|it| s.window.ui.state::<Lent>(it).is_some())
    };
    assert_eq!(has(&mut s, &mut lends), [true; 2]);
    s.general();
    assert_eq!(has(&mut s, &mut lends), [true, false], "the sign of the tab, and the line that holds still");
    // Only what the window asks for by itself, as the time that goes on. One sign alone would be 72.
    let mut asked = 0;
    for _ in 0..288 {
        asked += u32::from(s.moment().drawn);
        lends.looks(&mut s.window.ui);
    }
    assert!(asked < 24, "{asked} pictures in 2.4 seconds");
    s.general();
    assert_eq!(has(&mut s, &mut lends), [true; 2], "they are shut again");
}

/// The sign and the lit words of what an agent does stood on top of the menu that lay over them. What the system plays is over
/// all that we draw, so it has none of them while anything floats there, in whichever layer.
#[test]
fn the_system_has_no_sign_that_something_floats_over() {
    use super::lent::{Lends, Lent, May};
    use stencil_ui::top_layer::{InputTrap, LayerTier::*};
    crate::pages::tells();
    let gpu = crate::tests::gpu();
    // `None`: it only lies there, above all else.
    let tiers = [StageOverlay, Sheet, Modal, Popover, Menu, Tooltip].map(Some).into_iter().chain([None]);
    let grounds = ["background: #222", "background: #2228; backdrop-filter: blur(20px)", "backdrop-filter: blur(20px)"];
    for (tier, ground) in tiers.flat_map(|tier| grounds.map(|it| (tier, it))) {
        let mut doc = Document::new();
        doc.set_viewport(300.0, 200.0, 2.0);
        let (root, body) = (doc.root(), doc.body());
        doc.set_state(root, May(true));
        // A sign has its size only in a row.
        let row = doc.create(stencil_ui::Tag::Div);
        doc.append(body, row);
        doc.set_style(row, "display: flex; padding: 20px");
        let sign = super::cells(&mut doc, row, Shape::Run, 16);
        let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
        let (mut lends, mut at) = (Lends::default(), 0.0);
        let mut has = |doc: &mut Document, pictures: usize| {
            for _ in 0..pictures {
                at += 1000.0 / 120.0;
                doc.update(at);
                lends.looks(doc);
                if doc.needs_paint() {
                    doc.scene(&gpu, &mut renderer);
                }
            }
            doc.state::<Lent>(sign).is_some()
        };
        assert!(has(&mut doc, 120), "{tier:?} {ground}: nothing lies over it");
        let floats = doc.create(stencil_ui::Tag::Div);
        doc.append(body, floats);
        doc.set_style(floats, format!("position: fixed; left: 0; top: 0; width: 120px; height: 120px; {ground}"));
        tier.into_iter().for_each(|tier| doc.show_top_layer(floats, tier, InputTrap::None));
        assert!(!has(&mut doc, 1), "{tier:?} {ground}: with the first picture");
        assert!(!has(&mut doc, 120), "{tier:?} {ground}: as long as it is there");
        doc.set_style(floats, format!("position: fixed; left: 200px; top: 0; width: 50px; height: 50px; {ground}"));
        assert!(has(&mut doc, 120), "{tier:?} {ground}: it is beside it");
    }
}

/// The same in the window: the menus and lists that open over what moves, each over its own.
#[test]
fn what_moves_is_under_the_menus_of_the_window() {
    use super::lent::{Lends, Lent, May};
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let root = s.window.ui.root();
    s.window.ui.set_state(root, May(true));
    s.say(&format!("say Good\n{}run npm run build\nwait", crate::at_once::helpers(3)));
    s.until("all at work", |s| s.all(".over-signs .gleam").len() == 3 && !s.all(".talk-says").is_empty());
    let (thing, mut lends) = (s.window.nova.here().unwrap(), Lends::default());
    // All that the system has, once it had time to get it.
    let mut plays = |s: &mut Screen| -> Vec<NodeId> {
        for picture in 0..240 {
            s.frame();
            lends.looks(&mut s.window.ui);
            // What an agent does is another thing only once that was painted.
            if picture % 20 == 0 {
                s.image();
            }
        }
        s.window
            .ui
            .native_slots()
            .iter()
            .map(|it| it.node)
            .filter(|it| s.window.ui.state::<Lent>(*it).is_some())
            .collect()
    };
    let has = |s: &Screen, all: &[NodeId], what: &str| {
        all.iter().any(|it| s.window.ui.inclusive_ancestors(*it).any(|it| s.all(what).contains(&it)))
    };
    type Opens = fn(&mut Screen, &str);
    let menu: Opens = |s, what| {
        let sign = s.one(what);
        let [x, y, ..] = s.rect(sign);
        s.press_at(x + 2.0, y + 2.0, stencil_ui::PointerButton::Secondary);
    };
    let plus: Opens = |s, _| {
        let thing = s.window.nova.here().unwrap();
        s.press(&format!("#plus-{thing}"));
    };
    let names: Opens = |s, _| s.types("@");
    for (what, opens, floats) in [
        (".talk-now .talk-says", plus, ".pop"),
        (".talk-now .talk-does .glyph", names, ".names"),
        (".over-signs .gleam", names, ".names"),
        (".session.busy .stands .glyph", menu, ".pop"),
        (".tab .glyph", menu, ".pop"),
    ] {
        let before = plays(&mut s);
        assert!(has(&s, &before, what), "{what}: the system has it while nothing lies there");
        opens(&mut s, what);
        s.until(floats, |s| !s.all(floats).is_empty());
        let after = plays(&mut s);
        let over = s.all(floats)[0];
        let [x, y, w, h] = s.rect(over);
        let mut under = |all: &[NodeId]| {
            let meets = |[a, b, c, d]: [f32; 4]| a < x + w && x < a + c && b < y + h && y < b + d;
            all.iter().copied().filter(|it| meets(s.rect(*it))).collect::<Vec<_>>()
        };
        let (was, is) = (under(&before), under(&after));
        assert!(has(&s, &was, what), "{what}: {floats} lies over it");
        assert!(is.is_empty(), "{what}: {} shine through {floats}", is.len());
        s.key(stencil_ui::Key::Escape, Default::default());
        s.until("it is shut", |s| s.all(floats).is_empty());
        if floats == ".names" {
            s.backspace();
        }
    }
    assert_eq!(s.window.nova.here(), Some(thing));
}

/// The light along the line is the system's too, in the same step, and comes back where it is.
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
    let goes = crate::clock::line(&s.window.ui).unwrap();
    if cfg!(target_os = "macos") {
        assert!(goes > s.now - crate::clock::RUNS, "a Mac is told of each time");
    } else {
        assert_eq!(Some(goes), crate::clock::began(&s.window.ui), "it goes again and again");
    }
    s.window.ui.set_state(root, May(false));
    lends.looks(&mut s.window.ui);
    assert!(s.window.ui.state::<Lent>(line).is_none() && !s.window.ui.has_class(line, "edge-played"));
}

/// A session asks something and goes to the top of the list, and those that stood over it go down by one. In the first picture of
/// that each of them is still where it stood, and on Windows what the system leaves in place of its name lies over the pictures
/// behind that one: by then another row is there, and it has the wrong name for a moment.
#[test]
fn a_title_whose_row_sets_off_leaves_nothing_where_it_stood() {
    use super::lent::{Lends, Lent, May};
    let mut s = Screen::new();
    let root = s.window.ui.root();
    s.window.ui.set_state(root, May(true));
    crate::calm_tests::list_of_a_day(&mut s);
    let mut lends = Lends::default();
    let picture = |s: &mut Screen, lends: &mut Lends| {
        s.frame();
        lends.looks(&mut s.window.ui);
        s.image();
    };
    let title = |s: &Screen, name: &str| {
        let row = crate::calm_tests::row(s, name);
        s.window.ui.query_all_in(row, ".first .name").unwrap()[0]
    };
    let (over, asks, under) = ("Letter to all customers", "Order form on the phone", "Search finds nothing");
    let all = [over, asks, under].map(|it| title(&s, it));
    for _ in 0..240 {
        picture(&mut s, &mut lends);
    }
    let lent = |s: &Screen| all.map(|it| s.window.ui.state::<Lent>(it).is_some());
    let stands = |s: &Screen| all.map(|it| s.window.ui.rect_now(it).raw().y);
    assert_eq!(lent(&s), [true; 3], "the system has them");
    let stood = stands(&s);
    assert!(stood[0] < stood[1] && stood[1] < stood[2], "{stood:?}");

    crate::calm_tests::asks(&mut s, asks, true);
    picture(&mut s, &mut lends);
    assert_eq!(stands(&s), stood, "they set off, and this picture has them where they stood");
    assert_eq!(lent(&s), [false; 3], "the picture has all of them again");
    assert_eq!(
        all.map(|it| lends.moved.contains(&it)),
        [true, true, false],
        "nothing is left where the first two stood"
    );
    picture(&mut s, &mut lends);
    let now = stands(&s);
    assert!(now[0] > stood[0] && now[1] < stood[1] && now[2] == stood[2], "{stood:?}, {now:?}");
}

/// Goes on until the system has the words, and says how the window looks without them.
fn lends_words(s: &mut Screen, lends: &mut super::lent::Lends, words: NodeId) -> stencil_ui::gfx::Image {
    for _ in 0..180 {
        s.frame();
        lends.looks(&mut s.window.ui);
        let image = s.image();
        if s.window.ui.state::<super::lent::Lent>(words).is_some() {
            return image;
        }
    }
    panic!("the system never got them");
}

/// The system shows these words in the place of ours, with the light where it is, and nobody can tell the two apart. Those that
/// have no room for their end fade there too.
#[test]
fn what_the_system_shows_of_lit_words_looks_as_what_we_paint() {
    use super::lent::{Lends, May};
    use super::{letters, still::lights};
    use crate::clock::{self, WAY, WIDE, WORDS};
    let mut seen = [0; 2];
    for (scale, long) in [(1.0, false), (2.0, false), (2.0, true)] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1100.0, 800.0, scale);
        let root = s.window.ui.root();
        s.window.ui.set_state(root, May(true));
        let does = if long {
            // What a command is for is what this line says of it.
            format!("run npm run till ## {}\nwait", "Check the till and what was paid back, ".repeat(6))
        } else {
            "wait".into()
        };
        s.say(&format!("say Good\n{does}"));
        s.until("the light", |s| {
            // What stops a command comes a moment after it, and takes room from its words.
            let whole = s.all(".talk-does .line-stop").len() == usize::from(long);
            whole && s.says(".answer").contains("Good") && !s.all(".talk-says").is_empty()
        });
        let (words, mut lends) = (s.one(".talk-says"), Lends::default());
        s.run(600.0);
        let bare = lends_words(&mut s, &mut lends, words);
        let looks = lends.out[&words];
        let letters = letters::of(&mut s.window.ui, words, looks).unwrap();
        s.window.ui.set_state(root, May(false));
        assert!(lends.looks(&mut s.window.ui));
        let stood = s.rect(words);
        let (dots, left) = (f64::from(scale), f64::from(stood[0]));
        let colour = |name: &str| s.window.ui.node(words).style().computed.var_color(name).unwrap();
        let (calm, light) = (colour("--calm"), lights(dots, colour("--light")));
        let calm = [calm.r(), calm.g(), calm.b()].map(f64::from);
        let still = &letters.still;
        assert_eq!(still.wide > (WAY * 0.5 * dots) as usize, long);
        assert_eq!(s.window.ui.max_scroll(words).x > 20.0, long, "whether their end is cut");
        let (mut most, mut where_) = (0.0_f64, [0; 2]);
        for _ in 0..16 {
            s.run(150.0);
            assert_eq!(s.rect(words), stood, "they stand elsewhere, and the system would not have them");
            let ours = s.image();
            let gone = (s.window.ui.now - clock::began(&s.window.ui).unwrap()).rem_euclid(WORDS) / WORDS;
            let from = (left - WIDE + WAY * gone) * dots;
            // Between two dots of the light the system takes both, as much of each as it is near.
            let lit = |x: f64, part: usize| {
                let (at, near) = ((x - from).floor(), (x - from).rem_euclid(1.0));
                let of = |at: f64| light.get(4 * at.max(-1.0) as usize + part).map_or(0.0, |it| f64::from(*it) / 255.0);
                let of = |at: f64| if at < 0.0 { 0.0 } else { of(at) };
                of(at) * (1.0 - near) + of(at + 1.0) * near
            };
            for (i, dot) in still.dots.chunks(4).enumerate() {
                let covers = f64::from(dot[3]) / 255.0;
                let [x, y] = [letters.at[0] as usize + i % still.wide, letters.at[1] as usize + i / still.wide];
                // All letters of a line have a place in it, and none is seen past where the line ends.
                if x as f64 >= (left + f64::from(stood[2])) * dots + 1.0 {
                    assert_eq!(dot[3], 0, "a letter at {x}, {y}, past the end of {stood:?}");
                    continue;
                }
                let there = y * ours.width as usize + x;
                for part in 0..3 {
                    let shows = calm[part] * (1.0 - lit(x as f64, 3)) + lit(x as f64, part);
                    let theirs = f64::from(bare.pixels[there].0[part]) * (1.0 - covers) + 255.0 * shows * covers;
                    let off = (theirs - f64::from(ours.pixels[there].0[part])).abs();
                    if off > most {
                        (most, where_) = (off, [x, y]);
                    }
                }
                seen[0] += usize::from(covers > 0.9);
                seen[1] += usize::from(covers > 0.9 && lit(x as f64, 3) > 0.9);
            }
        }
        assert!(most <= 6.0, "{most} of 255 at {where_:?}, at {scale}, words that fade: {long}, {stood:?}");
    }
    assert!(seen[0] > 5000 && seen[1] > 200, "dots of letters, and lit ones: {seen:?}");
}

/// The same for the title of a session that works. A long one fades at its end, and the light goes over all in the same moment.
#[test]
fn what_the_system_shows_of_a_lit_title_looks_as_what_we_paint() {
    use super::lent::{Lends, May};
    use super::{letters, still::over_title};
    use crate::clock::{TITLE_LIGHT, TITLE_WAY, TITLES};
    let mut lit = 0;
    for (scale, long) in [(1.0, false), (1.5, true), (2.0, false)] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1100.0, 800.0, scale);
        let root = s.window.ui.root();
        s.window.ui.set_state(root, May(true));
        s.say(if long { "say Good\nCheck the till and what was paid back this week\nwait" } else { "say Good\nwait" });
        s.until("it works", |s| s.says(".answer").contains("Good") && !s.all(".session.busy .name").is_empty());
        s.press("#new-tab");
        s.window.ui.blur();
        let (title, mut lends) = (s.one(".session.busy .name"), Lends::default());
        // The rows come to their places in pictures that somebody sees.
        for _ in 0..150 {
            s.frame();
            s.image();
        }
        // Right before the light comes.
        s.jump((TITLES - 2600.0 - s.now % TITLES) / 1000.0);
        let bare = lends_words(&mut s, &mut lends, title);
        let looks = lends.out[&title];
        let letters = letters::of(&mut s.window.ui, title, looks).unwrap();
        s.window.ui.set_state(root, May(false));
        assert!(lends.looks(&mut s.window.ui));
        let stood = s.rect(title);
        let (dots, still) = (f64::from(scale), &letters.still);
        let colours = ["--row-works", "--row-shade", "--row-light"]
            .map(|it| s.window.ui.node(title).style().computed.var_color(it).unwrap());
        let (calm, light) =
            ([colours[0].r(), colours[0].g(), colours[0].b()].map(f64::from), over_title(dots, colours));
        let (mut most, mut where_) = (0.0_f64, [0.0; 3]);
        for _ in 0..30 {
            s.run(130.0);
            assert_eq!(s.rect(title), stood, "it stands elsewhere, and the system would not have it");
            let ours = s.image();
            let gone = s.window.ui.now.rem_euclid(TITLES) / TITLES;
            let from = (f64::from(stood[0]) - TITLE_LIGHT + TITLE_WAY * gone) * dots;
            for (i, dot) in still.dots.chunks(4).enumerate() {
                let covers = f64::from(dot[3]) / 255.0;
                let [x, y] = [letters.at[0] as usize + i % still.wide, letters.at[1] as usize + i / still.wide];
                let (at, near) = ((x as f64 - from).floor(), (x as f64 - from).rem_euclid(1.0));
                let there = y * ours.width as usize + x;
                for part in 0..3 {
                    let of = |at: f64| {
                        let is = (at >= 0.0).then(|| light.get(4 * at as usize + part)).flatten();
                        is.map_or(calm[part], |it| f64::from(*it) / 255.0)
                    };
                    let shows = of(at) * (1.0 - near) + of(at + 1.0) * near;
                    let theirs = f64::from(bare.pixels[there].0[part]) * (1.0 - covers) + 255.0 * shows * covers;
                    let off = (theirs - f64::from(ours.pixels[there].0[part])).abs();
                    if off > most {
                        (most, where_) = (off, [x as f64, y as f64, gone]);
                    }
                }
                lit += usize::from(covers > 0.9 && (0.0..light.len() as f64 / 4.0).contains(&at));
            }
        }
        assert!(most <= 6.0, "{most} of 255 at {where_:?}, at {scale}, long: {long}, {stood:?}");
    }
    assert!(lit > 2000, "the light went over {lit} dots of letters");
}

/// Nova draws nothing for the light over what an agent does now while the system has it. It comes back in the same picture in
/// which the words are others.
#[test]
fn the_light_over_words_goes_to_the_system_until_they_are_others() {
    use super::lent::{Lends, Lent, May};
    let mut s = Screen::new();
    s.window.ui.set_viewport(1100.0, 800.0, 2.0);
    let root = s.window.ui.root();
    s.window.ui.set_state(root, May(true));
    s.say("say Good\nwait");
    s.until("the light", |s| s.says(".answer").contains("Good") && !s.all(".talk-says").is_empty());
    let (words, mut lends) = (s.one(".talk-says"), Lends::default());
    let inked = |s: &mut Screen, bare: &stencil_ui::gfx::Image| {
        let [x, y, w, h] = s.rect(words);
        let now = s.image();
        crate::tests::dots(&now, [x, y, w, h]) != crate::tests::dots(bare, [x, y, w, h])
    };
    let bare = lends_words(&mut s, &mut lends, words);
    let mut asks = 0;
    for _ in 0..600 {
        s.frame();
        lends.looks(&mut s.window.ui);
        asks += usize::from(crate::clock::runs(&s.window.ui) == Some(0.0));
    }
    assert_eq!(asks, 0, "pictures for a light that the system plays");
    assert!(s.window.ui.state::<Lent>(words).is_some() && !inked(&mut s, &bare), "it is painted as well");

    s.window.ui.set_text(words, "Reads pay.ts");
    s.frame();
    lends.looks(&mut s.window.ui);
    assert!(s.window.ui.state::<Lent>(words).is_none() && inked(&mut s, &bare), "nobody shows the new words");
    let bare = lends_words(&mut s, &mut lends, words);
    s.window.ui.set_state(root, May(false));
    s.frame();
    lends.looks(&mut s.window.ui);
    assert!(s.window.ui.state::<Lent>(words).is_none() && inked(&mut s, &bare), "the computer saves power");
}

/// The light over the signs of helpers was the last thing for which Nova drew while they are at work. The system moves it,
/// under their drawings as we do, and nobody can tell the two apart. Where something lies over one, that one is ours.
#[test]
fn the_system_has_the_light_over_helpers_and_it_looks_as_what_we_paint() {
    use super::lent::{Lends, Lent, May};
    use super::{Gleam, WHO, gleam, letters, still};
    use crate::clock::WORDS;
    use crate::tests::drawn;
    use stencil_ui::gfx::{Gpu, Renderer};
    fn goes(doc: &mut Document, lends: &mut Lends, gpu: &Gpu, renderer: &mut Renderer, seconds: u32) -> u32 {
        let mut pictures = 0;
        for _ in 0..seconds * 120 {
            doc.update(doc.now + 1000.0 / 120.0);
            lends.looks(doc);
            if doc.needs_paint() {
                doc.scene(gpu, renderer);
                pictures += 1;
            }
        }
        pictures
    }
    /// What a drawing covers where it is painted. It is what the system was given, but for a sample or two: the kit looks at
    /// 16 of each dot, and one at the very edge falls to this side here and to the other there, wherever a sign stands.
    fn painted(
        bare: &stencil_ui::gfx::Image,
        at: [f64; 2],
        ink: [f32; 3],
        read: &letters::Letters,
    ) -> letters::Letters {
        const DRAWN: f64 = 0x15 as f64;
        let part = (0..3).max_by(|a, b| ink[*a].total_cmp(&ink[*b])).unwrap_or(0);
        let ink = f64::from(ink[part]) * 255.0;
        let mut still =
            nova_windows::Still { wide: read.still.wide, high: read.still.high, dots: read.still.dots.clone() };
        for (i, dot) in still.dots.chunks_mut(4).enumerate().filter(|(_, dot)| dot[3] > 0) {
            let [x, y] = [0, 1].map(|k| (still::whole(at[k]) + read.at[k]) as usize);
            let there = (y + i / read.still.wide) * bare.width as usize + x + i % read.still.wide;
            let covers = (ink - f64::from(bare.pixels[there].0[part])) / (ink - DRAWN);
            assert!((covers - f64::from(dot[3]) / 255.0).abs() <= 2.0 / 16.0 + 0.01, "{covers} and {dot:?} at {at:?}");
            dot.fill((covers.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        letters::Letters { still, at: read.at }
    }
    letters::tells();
    let gpu = crate::tests::gpu();
    for scale in [1.0, 2.0] {
        let (mut doc, mut renderer) = (helpers_at_work(0, false, false), Renderer::new(&gpu));
        // The light of one shines into no other, and all of them are in sight.
        let high = 24.25;
        doc.set_viewport(200.0, high * WHO.len() as f32 + 40.0, scale);
        let (root, body, mut lends) = (doc.root(), doc.body(), Lends::default());
        doc.set_state(root, May(true));
        // Not on whole dots.
        doc.set_style(body, "margin: 0; padding: 9.5px 10.25px; background: #000");
        for place in 0..WHO.len() {
            let row = doc.create(stencil_ui::Tag::Div);
            doc.set_style(row, &format!("height: {high}px"));
            doc.append(body, row);
            super::works(&mut doc, row, place);
        }
        let signs = doc.query_all(".gleam").unwrap();
        let ours = |doc: &Document| signs.iter().map(|it| doc.state::<Lent>(*it).is_none()).collect::<Vec<_>>();
        assert!(goes(&mut doc, &mut lends, &gpu, &mut renderer, 5) > 0);
        assert_eq!(ours(&doc), vec![false; WHO.len()], "each has a drawing of its own");
        assert_eq!(goes(&mut doc, &mut lends, &gpu, &mut renderer, 5), 0, "pictures for what the system plays");

        let bare = drawn(&mut doc, &gpu, &mut renderer);
        let drawings: Vec<_> = signs
            .iter()
            .map(|it| {
                let (at, read) = (lends.out[it].at, letters::of(&mut doc, *it, lends.out[it]).expect("a drawing"));
                let ink = doc.node(*it).style().computed.color(stencil_ui::css::Property::Color);
                (at, painted(&bare, [at[0], at[1]], [ink.r(), ink.g(), ink.b()], &read))
            })
            .collect();
        doc.set_state(root, May(false));
        assert!(lends.looks(&mut doc));
        let (mut most, mut sum, mut lit, mut dark) = (0.0_f64, 0.0, 0, 0);
        let round = (doc.now / WORDS).ceil() * WORDS;
        for step in 0..22 {
            doc.update(round + f64::from(step) * 40.0);
            let image = drawn(&mut doc, &gpu, &mut renderer);
            for (sign, ([x, y, wide, _], drawing)) in signs.iter().zip(&drawings) {
                let [x, y, wide] = [*x, *y, *wide];
                let corner = [x, y].map(|it| still::whole(it) - 1.0);
                let (inside, size) = ([x - corner[0], y - corner[1]], [wide as usize + 4; 2]);
                let shows = still::lit(wide, inside, size, drawing);
                let (light, [from, way]) = gleam::passes(wide, inside[1], size[1]);
                let since = doc.painted::<Gleam>(*sign).unwrap().round(&doc).unwrap().1;
                let from = inside[0] + from + way * (doc.now - since).rem_euclid(WORDS) / WORDS;
                for (i, shows) in shows.chunks(4).enumerate() {
                    let [column, row] = [i % size[0], i / size[0]];
                    // Between two dots of the light the system takes both, as much of each as it is near.
                    let at = column as f64 - from;
                    let of = |at: f64| match (0.0..light.wide as f64).contains(&at) {
                        true => f64::from(light.dots[4 * (row * light.wide + at as usize) + 3]) / 255.0,
                        false => 0.0,
                    };
                    let (low, near) = (at.floor(), at - at.floor());
                    let shines = (of(low) * (1.0 - near) + of(low + 1.0) * near) * f64::from(shows[3]) / 255.0;
                    let there = (corner[1] as usize + row) * image.width as usize + corner[0] as usize + column;
                    for part in 0..3 {
                        let theirs = f64::from(bare.pixels[there].0[part]) * (1.0 - shines) + 255.0 * shines;
                        let off = (theirs - f64::from(image.pixels[there].0[part])).abs();
                        (most, sum) = (most.max(off), sum + off);
                    }
                    (lit, dark) = (lit + usize::from(shines > 0.4), dark + usize::from(shines == 0.0));
                }
            }
        }
        let usual = sum / (3 * (lit + dark)) as f64;
        println!("at {scale}: {most} of 255 at most, {usual} usually, {lit} lit dots and {dark} without light");
        assert!(lit > 1_000, "{lit} dots are lit");
        assert!(most <= 26.0 && usual <= 2.0, "at {scale}: {most} of 255 at most, {usual} usually");

        let over = doc.create(stencil_ui::Tag::Div);
        doc.append(body, over);
        doc.set_style(over, "position: absolute; left: 0; top: 0; width: 60px; height: 14px; background: #222");
        doc.set_state(root, May(true));
        goes(&mut doc, &mut lends, &gpu, &mut renderer, 5);
        assert_eq!(ours(&doc).iter().position(|it| *it), Some(0));
        assert_eq!(ours(&doc).iter().filter(|it| **it).count(), 1, "nobody waits for the one that is covered");
        // One light by itself, in two or three rounds.
        let pictures = goes(&mut doc, &mut lends, &gpu, &mut renderer, 5);
        assert!((28..=60).contains(&pictures), "{pictures} pictures in five seconds");
    }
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

/// The signs of helpers move while they work. Twenty share one clock: the light goes over them in one wave, and then nothing is drawn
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
    // This asked for none: whoever wants less motion saw twenty at work that looked as if they had stopped.
    let calm = round_of(&mut calm);
    assert!((18..=21).contains(&calm.len()), "eight a second for all of them: {calm:?}");
}

/// A sign that says that something works and stands quite still looks broken. With less motion it stays in its place and gets
/// brighter and darker, in few pictures, and one that is done asks for none.
#[test]
fn with_less_motion_what_works_gets_brighter_and_darker_in_its_place() {
    type Sign = fn(&mut Document, stencil_ui::NodeId) -> stencil_ui::NodeId;
    let face = |mood| move |doc: &mut Document, at| super::face(doc, at, mood, ("", Form::Soft), 24);
    let signs: [(&str, bool, Box<dyn Fn(&mut Document, stencil_ui::NodeId) -> stencil_ui::NodeId>); 7] = [
        ("dots", true, Box::new(super::writes as Sign)),
        ("over the box", true, Box::new(super::over_box as Sign)),
        ("cells", true, Box::new(|doc, at| super::cells(doc, at, Shape::Run, 16))),
        ("works", true, Box::new(face(Mood::Works))),
        ("thinks", true, Box::new(face(Mood::Thinks))),
        ("rests", false, Box::new(face(Mood::Rest))),
        ("asleep", false, Box::new(face(Mood::Asleep))),
    ];
    for (name, works, draws) in signs {
        let mut doc = Document::new();
        doc.add_sheet("look", include_str!("../tokens.css"));
        doc.add_sheet("signs", include_str!("../look.css"));
        doc.set_viewport(200.0, 200.0, 2.0);
        doc.reduced_motion = true;
        let (body, row) = (doc.body(), doc.create(stencil_ui::Tag::Div));
        doc.append(body, row);
        draws(&mut doc, row);
        let drawn = round_of(&mut doc).len();
        assert!(if works { (18..=21).contains(&drawn) } else { drawn == 0 }, "{name}: {drawn} pictures in 2.4 s");
    }
    let all: Vec<_> = (0..24).map(|n| small::breath(f64::from(n) * 100.0)).collect();
    let (least, most) = all.iter().fold((1.0f64, 0.0f64), |(a, b), it| (a.min(*it), b.max(*it)));
    assert!(least >= 0.3 && most <= 1.0 && most - least > 0.4, "one sees it, and it is never gone: {all:?}");
    let leap = all.windows(2).map(|it| (it[1] - it[0]).abs()).fold(0.0, f64::max);
    assert!(leap < 0.1, "calmly: {leap}");
}

/// `NOVA_PICTURES=<folder>`: each sign that works, 30 pictures a second for two breaths, in each look with less motion and once
/// with all of it. `ffmpeg` makes films of them.
#[test]
#[ignore = "a film to look at"]
fn film_of_what_works_with_less_motion() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    for (name, look, less) in [("less", "", true), ("less-dusk", "dusk", true), ("all", "", false)] {
        let folder = folder.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let mut s = Screen::new();
        s.run(300.0);
        let doc = &mut s.window.ui;
        doc.set_viewport(340.0, 110.0, 4.0);
        let (root, body, all) = (doc.root(), doc.body(), doc.create(stencil_ui::Tag::Div));
        if !look.is_empty() {
            doc.toggle_class(root, look, true);
        }
        doc.reduced_motion = less;
        doc.set_style(all, "position: fixed; inset: 0; z-index: 999; display: flex; align-items: center; justify-content: space-around; background: var(--page); color: var(--words)");
        doc.append(body, all);
        super::one_of_many(doc, all, false);
        super::over_box(doc, all);
        super::now(doc, all, Shape::Run);
        super::now(doc, all, Shape::Think);
        super::writes(doc, all);
        (0..3).for_each(|place| _ = super::works(doc, all, place));
        super::face(doc, all, Mood::Works, ("", Form::Soft), 28);
        super::one_of_many(doc, all, true);
        let from = s.now;
        for n in 0..144 {
            s.frame_at(from + f64::from(n) * 1000.0 / 30.0);
            s.picture(&folder.join(format!("{n:04}.png")));
        }
    }
}

/// `NOVA_PICTURES=<folder>`: a round of the light and of the line in ten pictures, in each look: as they stand in the window at
/// 100, 125, 150 and 200 %, and large beside one that waits and the cells of the talk.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_light_and_the_line() {
    let mut s = Screen::new();
    s.say("wait");
    s.until("it works", |s| !s.all(".session.busy .glyph").is_empty() && !s.all(".talk-does .glyph").is_empty());
    let mut large = None;
    for look in ["night", "dusk", "ultra", "black"] {
        assert!(s.window.nova.act(|d| d.set("frame", look)) || look == "night");
        s.run(600.0);
        for (name, wide, high, scale) in [
            ("list-100", 1200.0, 600.0, 1.0),
            ("list-125", 1200.0, 600.0, 1.25),
            ("list-150", 1200.0, 600.0, 1.5),
            ("list-200", 1200.0, 600.0, 2.0),
            ("large", 340.0, 60.0, 8.0),
        ] {
            s.window.ui.set_viewport(wide, high, scale);
            if name == "large" {
                let doc = &mut s.window.ui;
                let (body, all) = (doc.body(), doc.create(stencil_ui::Tag::Div));
                doc.set_style(all, "position: fixed; inset: 0; z-index: 999; display: flex; align-items: center; justify-content: space-around; background: var(--page); color: var(--words2)");
                doc.append(body, all);
                // Each in a place of its own, or the next one takes that of the one before.
                let mut place = || {
                    let it = doc.create(stencil_ui::Tag::Div);
                    doc.append(all, it);
                    it
                };
                let places: [_; 7] = std::array::from_fn(|_| place());
                super::one_of_many(doc, places[0], false);
                super::one_of_many(doc, places[1], true);
                for (at, does) in [Shape::Think, Shape::Read, Shape::Write, Shape::Run].into_iter().enumerate() {
                    super::now(doc, places[at + 2], does);
                }
                super::over_box(doc, places[6]);
                large = Some(all);
            }
            s.run(400.0);
            // From where the line is shortest, over both of its rounds.
            let from = (s.now / 2500.0).ceil() * 2500.0;
            for ms in (0..10).map(|n| f64::from(n) * 250.0) {
                s.frame_at(from + ms);
                s.shot(&format!("light-{look}-{name}-{ms:04}"));
            }
            if let Some(all) = large.take() {
                s.window.ui.remove(all);
            }
        }
    }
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

/// `cargo test -- --ignored --exact --nocapture signs::tests::what_twenty_helpers_cost`, and `NOVA_HELPERS=36` for so many.
#[test]
#[ignore = "a measurement"]
fn what_twenty_helpers_cost() {
    use stencil_window::perf::thread_cpu_ms;
    let gpu = crate::tests::gpu();
    let all = std::env::var("NOVA_HELPERS").map_or(20, |it| it.parse().expect("a number"));
    for round in 0..3 {
        for (says, many, works, words) in [
            ("the light over the words alone", 0, false, true),
            ("and all that stand still", all, false, true),
            ("and all at work", all, true, true),
            ("all at work and no words", all, true, false),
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
                "COST {round} {many} {says}: {:.1} pictures a second, {:.2} % of a core",
                f64::from(drawn) / 24.0,
                cpu / 240.0
            );
        }
    }
}
