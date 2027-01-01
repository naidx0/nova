//! What the line has to carry when somebody looks at this window from another computer: how many pictures a second come, and
//! how much of each is another than in the one before. Remote Desktop sends that, in squares of 64 points.
//!
//! `cargo nextest run --run-ignored all -E 'test(what_a_line_has_to_carry)' --no-capture`

use nova_model::{Body, Down};
use stencil_ui::gfx::Image;
use stencil_ui::{InputEvent, Modifiers, ScrollPhase};

use super::tests::{hears, thing};
use crate::tests::Screen;

const WIDE: usize = 1600;
const HIGH: usize = 1000;
/// Of Remote Desktop: it cuts the screen into squares of so many points, and sends those in which something changed.
const SQUARE: usize = 64;

/// What came in so many seconds.
#[derive(Default)]
struct Sent {
    pictures: usize,
    points: usize,
    squares: usize,
    /// Those squares packed without loss, as one strip for each picture.
    bytes: usize,
    /// The most that one picture took.
    most: usize,
}

impl Sent {
    fn takes(&mut self, was: &Image, is: &Image) {
        let row = |it: &Image, x: usize, y: usize| {
            let from = y * WIDE + x;
            it.pixels[from..from + SQUARE.min(WIDE - x)].to_vec()
        };
        let (mut strip, mut squares) = (vec![], 0);
        for top in (0..HIGH).step_by(SQUARE) {
            for left in (0..WIDE).step_by(SQUARE) {
                let rows = top..(top + SQUARE).min(HIGH);
                let points: usize = rows
                    .clone()
                    .map(|y| row(was, left, y).iter().zip(row(is, left, y)).filter(|(a, b)| a.0 != b.0).count())
                    .sum();
                if points > 0 {
                    self.points += points;
                    squares += 1;
                    for y in top..top + SQUARE {
                        let mut line = if y < HIGH { row(is, left, y) } else { vec![] };
                        line.resize(SQUARE, is.pixels[0]);
                        strip.extend(line);
                    }
                }
            }
        }
        if squares == 0 {
            return;
        }
        let mut packed = vec![];
        stencil_image::encode_png(SQUARE as u32, (squares * SQUARE) as u32, &strip, &mut packed).unwrap();
        self.pictures += 1;
        self.squares += squares;
        self.bytes += packed.len();
        self.most = self.most.max(packed.len());
    }
}

/// So many seconds on a screen of 60, by the clock of the pictures. The one on the wall goes with it: a computer that needs
/// longer for each picture would else see the clocks beside the sessions strike several times in one second of these.
fn sends(s: &mut Screen, seconds: usize, mut does: impl FnMut(&mut Screen, usize)) -> Sent {
    let (mut sent, mut was) = (Sent::default(), s.image());
    let (wall, from) = (crate::nova::now(), s.now);
    for n in 0..seconds * 60 {
        does(s, n);
        let now = s.now + 1000.0 / 60.0;
        crate::nova::WALL.set(Some(wall + (now - from) as nova_model::Ms));
        s.frame_at(now);
        if s.window.ui.needs_paint() {
            let is = s.image();
            sent.takes(&was, &is);
            was = is;
        }
    }
    sent
}

fn says(what: &str, seconds: usize, it: &Sent) {
    let each = |all: usize| all as f64 / seconds as f64;
    println!(
        "SENT {what:<34} {:>5.1} pictures a second, {:>8.0} points, {:>6.1} squares, {:>7.1} KB a second, {:>6.1} KB at most",
        each(it.pictures),
        each(it.points),
        each(it.squares),
        each(it.bytes) / 1024.0,
        it.most as f64 / 1024.0
    );
}

/// An answer in the pieces and pauses of a real one. Each call is one picture of 60 a second.
fn writes(s: &mut Screen) -> impl FnMut(&mut Screen, usize) + use<> {
    let begins = "Here it is.\n\n";
    let before = (0..60).map(|n| {
        format!(
            "Paragraph {n} was there before, and it goes on for a line or two so that there is something to scroll.\n\n"
        )
    });
    let begins = before.collect::<String>() + begins;
    hears(s, [Body::Words { text: begins.clone(), done: false }]);
    let thing = thing(s);
    let item = s.window.nova.desk.row(thing, 0).unwrap().id.item;
    let text = "The till adds the parts of a basket up and rounds at the end, and the receipt rounds each line first. "
        .repeat(200);
    let (mut at, mut from, mut due, mut n) = (begins.len() as u64, 0, 0.0, 0);
    move |s, picture| {
        const LETTERS: [usize; 9] = [23, 15, 18, 10, 36, 17, 18, 47, 11];
        const PAUSES: [f64; 7] = [30.0, 90.0, 45.0, 120.0, 60.0, 190.0, 15.0];
        while due <= picture as f64 * 1000.0 / 60.0 {
            let long = LETTERS[n % LETTERS.len()];
            let piece = text[from..from + long].to_owned();
            s.window.nova.hear(nova_desk::HERE, vec![Down::Grow { thing, item, at, text: piece }]);
            s.pictures.invalidate();
            (at, from, due, n) = (at + long as u64, from + long, due + PAUSES[n % PAUSES.len()], n + 1);
        }
    }
}

fn wheels(s: &mut Screen, dy: f32, precise: bool) {
    let (x, y) = s.middle(s.one(".talk-scroll"));
    let (phase, momentum, mods) = (ScrollPhase::default(), ScrollPhase::default(), Modifiers::default());
    s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise, phase, momentum, mods });
}

fn open(works: usize, afar: bool) -> Screen {
    let mut s = Screen::new();
    s.window.rate.far = afar;
    s.window.rate.screen = 60.0;
    s.window.ui.set_viewport(WIDE as f32, HIGH as f32, 1.0);
    for n in 0..works {
        if n > 0 {
            s.press("#new-tab");
        }
        s.say("wait");
        s.until("it works", |s| s.all(".session.busy").len() == n + 1);
    }
    if works == 0 {
        s.say("say Good");
        s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    }
    s.jump(40.0);
    s.run(1000.0);
    s
}

#[test]
#[ignore = "a measurement"]
fn what_a_line_has_to_carry() {
    for afar in [false, true] {
        println!("SENT {}", if afar { "from another computer:" } else { "at the screen itself:" });
        carries(afar);
    }
}

fn carries(afar: bool) {
    let mut s = open(0, afar);
    says("at rest", 6, &sends(&mut s, 6, |_, _| ()));
    let mut s = open(1, afar);
    let mut words = writes(&mut s);
    sends(&mut s, 1, &mut words);
    says("an answer streams", 10, &sends(&mut s, 10, |s, n| words(s, n + 60)));
    let mut s = open(5, afar);
    says("five at work", 10, &sends(&mut s, 10, |_, _| ()));
    let mut words = writes(&mut s);
    sends(&mut s, 1, &mut words);
    says("five at work and an answer streams", 10, &sends(&mut s, 10, |s, n| words(s, n + 60)));
    for (what, precise, by, every) in
        [("a wheel with steps, five a second", false, -100.0, 12), ("a finger that scrolls", true, -12.0, 1)]
    {
        let mut s = open(1, afar);
        writes(&mut s)(&mut s, 0);
        s.run(1000.0);
        let seconds = 3;
        let sent = sends(&mut s, seconds, |s, n| {
            if n % every == 0 {
                wheels(s, by, precise);
            }
        });
        says(what, seconds, &sent);
    }
}

/// For so many seconds, in which nothing else happens: the pictures a second, and the squares in each.
fn each(it: &Sent, seconds: usize) -> (f64, f64) {
    (it.pictures as f64 / seconds as f64, it.squares as f64 / it.pictures.max(1) as f64)
}

/// Somebody looks from another computer: words come in even steps and whole, no light runs, and what works moves in few
/// pictures. Sat down at the screen itself, all is as it was.
#[test]
fn seen_from_another_computer_an_answer_is_a_few_whole_pictures() {
    let mut s = open(5, true);
    let (pictures, squares) = each(&sends(&mut s, 5, |_, _| ()), 5);
    assert!((3.0..=11.0).contains(&pictures), "{pictures} pictures a second for five at work");
    assert!(pictures * squares < 120.0, "{squares} squares in each");
    let mut words = writes(&mut s);
    sends(&mut s, 1, &mut words);
    let (mut came, mut most, mut last) = (vec![], 0.0_f64, s.now);
    let mut long = s.says(".answer").len();
    let sent = sends(&mut s, 6, |s, n| {
        words(s, n + 60);
        let now = s.says(".answer").len();
        if now != long {
            most = most.max(s.now - last);
            came.push(now - long);
            (long, last) = (now, s.now);
        }
        assert!(s.all(".comes").is_empty(), "a word fades in");
    });
    // Thirty, and those of the signs, the caret and the clocks. It was 5,000 squares a second.
    let (pictures, squares) = each(&sent, 6);
    assert!((15.0..=41.0).contains(&pictures), "{pictures} pictures a second while words come");
    assert!(pictures * squares < 700.0, "{squares} squares in each");
    assert!(came.len() >= 6 * 10 && most <= 150.0, "{} steps, {most} ms between two at the most", came.len());
    // The end of the talk is there in each of them, and nothing is on its way to it.
    let scroll = s.one(".talk-scroll");
    s.run(400.0);
    let stood = s.window.ui.node(scroll).scroll.y;
    s.run(300.0);
    assert_eq!(s.window.ui.node(scroll).scroll.y, stood);
    // One notch of a wheel is one picture, and the signs beside it come no more often for it.
    let sent = sends(&mut s, 2, |s, n| {
        if n % 12 == 0 {
            wheels(s, -100.0, false);
        }
    });
    let (pictures, _) = each(&sent, 2);
    assert!(pictures < 20.0, "{pictures} pictures a second for five notches");
    let stood = s.window.ui.node(scroll).scroll.y;
    wheels(&mut s, -100.0, false);
    s.frame();
    let went = stood - s.window.ui.node(scroll).scroll.y;
    s.run(300.0);
    assert!(went > 50.0 && stood - s.window.ui.node(scroll).scroll.y == went, "{went}, and then further");

    s.window.rate.far = false;
    s.run(600.0);
    let (pictures, _) = each(&sends(&mut s, 5, |_, _| ()), 5);
    assert!(pictures > 15.0, "{pictures} pictures a second at the screen itself");
    assert!(s.all(":root.afar").is_empty() && s.window.ui.host_config().prefs.smooth_scroll);
}

/// A menu, a sheet and what unrolls is there in one picture, and not in ten.
#[test]
fn seen_from_another_computer_what_opens_is_there_at_once() {
    for afar in [false, true] {
        let mut s = open(0, afar);
        s.tap("#settings");
        s.frame();
        let seen = crate::float::tests::seen(&s, s.one(".sheet"));
        assert_eq!(seen == 1.0, afar, "so much of it is seen in its first picture: {seen}");
    }
}

/// What a person does is in the next picture, as at the screen itself. Only what moves by itself gives way.
#[test]
fn seen_from_another_computer_a_key_is_in_the_next_picture() {
    let mut s = open(5, true);
    let mut words = writes(&mut s);
    s.press(".pane.on .talk .field");
    for n in 0..40 {
        words(&mut s, n);
        if n % 4 == 0 {
            s.types("n");
        }
        s.frame_at(s.now + 1000.0 / 60.0);
        assert_eq!(s.typed(".pane.on .talk .field").matches('n').count(), n / 4 + 1);
        assert_eq!(s.window.rate.most(&s.window.ui), None, "nothing is held back while somebody writes");
    }
}

/// Somebody connects while an answer comes, and goes again: its words go on in their steps, and none come in a heap.
#[test]
fn who_connects_while_an_answer_comes_sees_no_heap() {
    let mut s = open(1, false);
    let mut words = writes(&mut s);
    sends(&mut s, 2, &mut words);
    let (mut long, mut most) = (s.says(".answer").len(), [0; 3]);
    for n in 0..360 {
        s.window.rate.far = (120..240).contains(&n);
        words(&mut s, n + 120);
        s.frame_at(s.now + 1000.0 / 60.0);
        let now = s.says(".answer").len();
        most[n / 120] = most[n / 120].max(now - long);
        long = now;
    }
    let [before, during, after] = most;
    assert!(during <= before * 3 && after <= before * 2, "{most:?} letters at the most in one picture");
}

/// Nova looks for it only in pictures that come for something else. So a window at rest wakes no more often for it.
#[test]
fn a_window_at_rest_is_not_woken_to_see_whether_somebody_looks_from_another_computer() {
    let woken = [false, true].map(|afar| {
        let mut s = open(0, afar);
        s.jump(60_000.0);
        s.run(2000.0);
        crate::tests::costs(&mut s, false, 10.0)[0]
    });
    assert!(woken[1] <= woken[0], "woken {woken:?} times a second");
}
