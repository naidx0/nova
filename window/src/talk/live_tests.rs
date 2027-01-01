//! The live picture of a page or a program in a talk: one thin line round it, one left edge, and how often it changes.

use nova_desk::Ground;

use super::sees::{self, Sees};
use super::tests::{says_looks, talk, thing};
use crate::tests::Screen;

/// Made up, and drawn by a browser: what the picture of a page is like.
const PAGES: [(&str, &[u8]); 3] = [
    ("white", include_bytes!("tests/live/white.jpg")),
    ("grey", include_bytes!("tests/live/grey.jpg")),
    ("black", include_bytes!("tests/live/black.jpg")),
];
const WIDTHS: [(f32, f32); 4] = [(360.0, 800.0), (480.0, 800.0), (860.0, 900.0), (1440.0, 900.0)];

/// An agent at work with this page in front of it, and nothing of that beside its talk.
fn live(page: &'static [u8]) -> Screen {
    let mut s = talk("say I look at the orders and write down what is ready on Monday.\nwait");
    s.until("words", |s| s.says(".answer").contains("on Monday."));
    let by = thing(&s);
    says_looks(&mut s, by, None, "Your orders this week", &[""]);
    sees::does(&mut s.window.nova, by, "Reads".into());
    comes(&mut s, page);
    s
}

/// The next picture of it.
fn comes(s: &mut Screen, page: &'static [u8]) {
    let by = thing(s);
    let had = s.window.nova.see::<Sees>().shows(by);
    sees::came(&mut s.window.nova, by, Some([1280.0, 800.0]), move || page.to_vec());
    s.until("the picture", |s| s.window.nova.see::<Sees>().shows(by) != had);
    s.run(400.0);
}

/// Not a check of looks: `NOVA_PICTURES=<folder>` gets the three pages in every look and width.
#[test]
#[ignore = "leaves pictures for somebody to look at"]
fn pictures_of_the_live_view() {
    for (name, page) in PAGES {
        let mut s = live(page);
        for look in Ground::ALL {
            s.window.nova.act(|d| _ = d.set("frame", look.key()));
            for (wide, high) in WIDTHS {
                s.window.ui.set_viewport(wide, high, 2.0);
                s.over_nothing();
                s.run(600.0);
                s.still(&format!("live-{name}-{}-{wide}", look.key()));
            }
        }
    }
}

/// A black page lay on the black ground, and nobody saw where it began. Now one line of one pixel goes round it, on every
/// side, in every look and on every page, and nothing else is drawn beside it (decided 142).
#[test]
fn one_thin_line_goes_round_it_on_every_page_and_in_every_look() {
    let mut wrong = vec![];
    for (name, page) in PAGES {
        let mut s = live(page);
        for look in Ground::ALL {
            s.window.nova.act(|d| _ = d.set("frame", look.key()));
            for scale in [1.0, 2.0] {
                s.window.ui.set_viewport(1000.0, 900.0, scale);
                s.over_nothing();
                s.run(600.0);
                let [x, y, w, h] = s.rect(s.one(".seen-shot")).map(|it| (it * scale).round() as i32);
                let image = s.image();
                let grey = |x: i32, y: i32| {
                    let [r, g, b] = image.pixels[(y * image.width as i32 + x) as usize].rgb().0;
                    (i32::from(r) + i32::from(g) + i32::from(b)) / 3
                };
                // From outside inwards, where the page has one tone.
                let (across, down) = (x + w / 2, y + h * 7 / 8);
                let sides: [(&str, Box<dyn Fn(i32) -> i32>); 3] = [
                    ("left", Box::new(|n| grey(x + n, down))),
                    ("right", Box::new(|n| grey(x + w - 1 - n, down))),
                    ("below", Box::new(|n| grey(across, y + h - 1 - n))),
                ];
                for (side, at) in sides {
                    let (ground, inside, all) = (at(-4), at(6), (-3..6).map(&at).collect::<Vec<_>>());
                    // On a white page its own end is the line.
                    let line = all.iter().filter(|it| **it > ground.max(inside) + 8).count();
                    let steps = all.windows(2).filter(|it| (it[0] - it[1]).abs() > 3).count();
                    if line != usize::from(name != "white") || steps > if name == "black" { 2 } else { 3 } {
                        wrong.push(format!("{name}, {}, {side} at {scale}: {all:?}", look.key()));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Its picture, its head and the line above it begin at one place (decided 64), and its head ends where the picture ends.
#[test]
fn the_picture_its_head_and_the_line_above_begin_at_one_edge() {
    let mut s = live(PAGES[2].1);
    for (wide, high) in WIDTHS {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(600.0);
        let left = |s: &mut Screen, what: &str| s.rect(s.one(what))[0];
        let [x, _, w, _] = s.rect(s.one(".sees .seen-shot"));
        let row = left(&mut s, ".sees");
        let sign = left(&mut s, ".sees .work-line .ico");
        let above = s.all(".talk-row:has(.answer) *").into_iter().map(|it| s.rect(it)).filter(|it| it[2] > 1.0);
        let says = above.map(|it| it[0]).fold(f32::INFINITY, f32::min);
        let over = left(&mut s, ".talk-does");
        for (what, at) in
            [("its row", row), ("its sign", sign), ("the line above", says), ("the line at the box", over)]
        {
            assert!((at - x).abs() <= 1.0, "at {wide} {what} begins at {at}, and the picture at {x}");
        }
        let [a, _, b, _] = s.rect(s.one(".sees-does"));
        assert!(b > 20.0 && a + b <= x + w + 0.5, "at {wide} what it does ends at {}, the picture at {}", a + b, x + w);
    }
}
