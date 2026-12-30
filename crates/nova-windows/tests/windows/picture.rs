//! A picture of the lent window alone.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use nova_windows::*;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

use crate::world::{Specimen, World, hidden, until};

struct Shot {
    wide: usize,
    high: usize,
    dots: Vec<u8>,
}

impl Shot {
    fn of(answer: &Answer, name: &str) -> Self {
        assert_eq!(answer.end, End::Done, "{}", answer.text);
        let png = STANDARD.decode(&answer.pictures[0]).expect("base64");
        if let Some(folder) = std::env::var_os("NOVA_SHOTS") {
            std::fs::write(std::path::Path::new(&folder).join(format!("{name}.png")), &png).expect("a file");
        }
        let mut read = png::Decoder::new(std::io::Cursor::new(png)).read_info().expect("a png");
        let mut dots = vec![0; read.output_buffer_size().expect("a size")];
        let about = read.next_frame(&mut dots).expect("a picture");
        Self { wide: about.width as usize, high: about.height as usize, dots }
    }

    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let n = (y * self.wide + x) * 3;
        [self.dots[n], self.dots[n + 1], self.dots[n + 2]]
    }

    fn share(&self, color: [u8; 3]) -> f64 {
        let near = |dot: &[u8]| dot.iter().zip(color).all(|(a, b)| a.abs_diff(b) < 4);
        self.dots.chunks(3).filter(|dot| near(dot)).count() as f64 / (self.wide * self.high) as f64
    }
}

/// The three greens of the bare window.
const GREENS: [[u8; 3]; 3] = [[0x20, 0x60, 0x00], [0x40, 0x90, 0x20], [0x70, 0xc0, 0x30]];

#[test]
fn covered_or_outside_the_screen_it_is_pictured_alone() {
    if !hidden("picture::covered_or_outside_the_screen_it_is_pictured_alone") {
        return;
    }
    let w = World::new();
    for (name, at) in [("covered", "200,200"), ("outside", "-300,-200"), ("far", "-5000,-5000")] {
        let it = Specimen::new("bare", &["--at", at, "--size", "600,400"]);
        let over = Specimen::new("old", &["--at", at, "--size", "700,500"]);
        let id = w.windows.lend(it.id()).expect("a window to lend");
        let shot = Shot::of(&w.run(id, "picture()"), name);
        println!("{name}: {} x {}", shot.wide, shot.high);
        for green in GREENS {
            assert!(shot.share(green) > 0.25, "{name}: {green:?} is {:.2}", shot.share(green));
        }
        w.windows.end(id);
        drop(over);
    }
}

/// The words that say whether a press did anything are drawn last, and Windows can take a picture before they are there.
#[test]
fn what_a_window_drew_last_is_in_its_picture() {
    if !hidden("picture::what_a_window_drew_last_is_in_its_picture") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).expect("a window to lend");
    // It stands below the buttons, and the frame begins where the picture does.
    let (mut at, mut whole) = (POINT { x: 16, y: 324 }, RECT::default());
    // SAFETY: two questions about our own window.
    unsafe {
        let _ = ClientToScreen(it.hwnd, &mut at);
        GetWindowRect(it.hwnd, &mut whole).unwrap();
    }
    let (x, y) = ((at.x - whole.left) as usize, (at.y - whole.top) as usize);
    let mut seen = vec![];
    for (n, does) in ["", "pause(1.5); ", "", "press('Save'); waitFor('Saved 1'); ", "pause(1.5); "].iter().enumerate()
    {
        let shot = Shot::of(&w.run(id, &format!("{does}picture()")), &format!("last-{n}"));
        let dots = (y..y + 20).flat_map(|y| (x..x + 90).map(move |x| (x, y)));
        seen.push(dots.filter(|(x, y)| shot.at(*x, *y) == [0; 3]).count());
    }
    assert!(seen.iter().all(|letters| *letters > 100), "dots of letters: {seen:?}");
}

#[test]
fn a_password_is_black_in_a_picture() {
    if hidden("picture::a_password_is_black_in_a_picture") {
        black(&["old", "wpf", "forms"]);
    }
}

/// These two are drawn by the graphics card, which does nothing on a desktop that nobody sees.
#[test]
#[ignore = "the real screen"]
fn a_password_is_black_in_a_modern_picture() {
    black(&["xaml", "page"]);
}

/// What Windows keeps of such a window lacks all of it, so it has to come from the other picture.
#[test]
#[ignore = "the real screen"]
fn what_the_graphics_card_drew_is_in_a_picture() {
    let w = World::new();
    for kind in ["xaml", "page"] {
        let it = if kind == "page" { Specimen::new(kind, &[]) } else { Specimen::modern(kind) };
        let id = w.windows.lend(it.id()).expect("a window to lend");
        // It opens empty and draws its form a moment later.
        until("its form", || {
            let shot = Shot::of(&w.run(id, "picture()"), &format!("{kind}-drawn"));
            let (free, dots) = (
                shot.at(shot.wide / 2, shot.high - 40),
                (40..shot.high - 40).flat_map(|y| (8..shot.wide - 40).map(move |x| (x, y))),
            );
            let form = dots.filter(|(x, y)| ![free, [0; 3]].contains(&shot.at(*x, *y))).count();
            println!("{kind}: {form} dots of its form");
            (form > 2000).then_some(())
        });
        w.windows.end(id);
    }
}

fn black(kinds: &[&str]) {
    let w = World::new();
    for kind in kinds.iter().copied() {
        let it = if ["old", "page"].contains(&kind) { Specimen::new(kind, &[]) } else { Specimen::modern(kind) };
        let id = w.windows.lend(it.id()).expect("a window to lend");
        let whole = Shot::of(&w.run(id, "picture()"), &format!("{kind}-whole"));
        let field = Shot::of(&w.run(id, "picture('Password')"), &format!("{kind}-password"));
        let other = Shot::of(&w.run(id, "picture('Name')"), &format!("{kind}-name"));
        println!("{kind}: field {} x {}, black {:.2}", field.wide, field.high, field.share([0, 0, 0]));
        assert_eq!(field.share([0, 0, 0]), 1.0, "{kind}");
        assert!(other.share([0, 0, 0]) < 0.5 && whole.share([0, 0, 0]) < 0.5, "{kind}: only that is black");
        w.windows.end(id);
    }
}

#[test]
fn a_place_in_a_picture_of_a_large_window_is_a_place_in_the_window() {
    if !hidden("picture::a_place_in_a_picture_of_a_large_window_is_a_place_in_the_window") {
        return;
    }
    let w = World::new();
    let it = Specimen::new("bare", &["--at", "0,0", "--size", "2400,900"]);
    let id = w.windows.lend(it.id()).expect("a window to lend");
    let shot = Shot::of(&w.run(id, "picture()"), "large");
    assert!(shot.wide <= 1400 && shot.wide > 1300, "{}", shot.wide);
    assert_eq!(shot.at(shot.wide / 2, shot.high / 2), GREENS[1]);
}
