//! What the pill at a lent window, the pointer of its agent and the words beside that look like. In points; `paint` makes
//! dots of them at the scale of the screen.

use windows::core::Result;

use super::paint::{Ink, Paper, Pen, Words};

/// The hand of an agent, and what needs the person. All of them are values of the window, `tokens.css`.
pub const HAND: u32 = 0x25_63d9;
const ASKS: u32 = 0x6e_a4ff;
const GROUND: u32 = 0x24_2424;
const WORDS: u32 = 0xf5_f5f5;
const QUIET: u32 = 0xcd_cdcd;
const ON_WHITE: u32 = 0x0b_0b0b;

const LETTERS: f32 = 13.0;
/// The first line of letters this large begins so far above the middle of what they stand in.
const RISE: f32 = 8.6;

/// What a press on the pill does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    TakeBack,
    /// About one press with the person's own mouse.
    Mouse(bool),
}

pub const PILL: f32 = 36.0;
const BUTTON: f32 = 26.0;
/// No words make it wider than this: they go on in the next line.
const PILL_WIDE: f32 = 640.0;

/// The pill for some words, measured.
pub struct Pill {
    asks: bool,
    words: Words,
    /// From the left: what each does, where it is, and its words.
    buttons: Vec<(Does, [f32; 4], Words)>,
    pub wide: f32,
    pub high: f32,
}

impl Pill {
    /// `asks`: what needs the person's own mouse.
    pub fn new(paper: &Paper, asks: Option<&str>) -> Result<Self> {
        let words = asks.map_or_else(|| "Nova is using this".into(), |what| format!("Needs your mouse {what}"));
        let does = match asks {
            None => &[(Does::TakeBack, "Take over")][..],
            Some(_) => &[(Does::Mouse(false), "Not now"), (Does::Mouse(true), "Allow mouse")][..],
        };
        let names = does.iter().map(|(does, name)| Ok((*does, paper.words(name, LETTERS, 500, PILL_WIDE, false)?)));
        let names: Vec<_> = names.collect::<Result<_>>()?;
        let around: f32 = 30.0 + 14.0 + names.iter().map(|(_, name)| name.wide + 22.0 + 5.0).sum::<f32>();
        let words = paper.words(&words, LETTERS, 500, PILL_WIDE - around, true)?;
        let high = PILL + words.more;
        let (mut at, mut buttons) = (30.0 + words.wide + 14.0, vec![]);
        for (does, name) in names {
            let room = [at, (high - BUTTON) / 2.0, name.wide + 22.0, BUTTON];
            at += room[2] + 5.0;
            buttons.push((does, room, name));
        }
        Ok(Self { asks: asks.is_some(), words, buttons, wide: at, high })
    }

    /// The button at this place, with what is around it.
    pub fn under(&self, (x, y): (f32, f32)) -> Option<Does> {
        let on = |[left, top, wide, high]: [f32; 4]| {
            (left - 2.0..left + wide + 3.0).contains(&x) && (top - 5.0..top + high + 5.0).contains(&y)
        };
        self.buttons.iter().find(|(_, room, _)| on(*room)).map(|(does, ..)| *does)
    }

    pub fn draw(&self, pen: &Pen, over: Option<Does>) -> Result<()> {
        let (middle, round) = (self.high / 2.0, PILL / 2.0);
        pen.plate([0.0, 0.0, self.wide, self.high], round, Ink(GROUND, 1.0))?;
        pen.edge([0.0, 0.0, self.wide, self.high], round, 1.0, Ink(0xff_ffff, 0.12))?;
        pen.disc((18.0, middle), 4.0, Ink(if self.asks { ASKS } else { HAND }, 1.0))?;
        pen.write(&self.words, (30.0, round - RISE), Ink(WORDS, 1.0))?;
        for (does, room, name) in &self.buttons {
            let lit = over == Some(*does);
            let (ground, words) = match does {
                Does::Mouse(false) => (Ink(0xff_ffff, if lit { 0.17 } else { 0.09 }), WORDS),
                _ => (Ink(if lit { 0xff_ffff } else { 0xe9_e9e9 }, 1.0), ON_WHITE),
            };
            pen.plate(*room, BUTTON / 2.0, ground)?;
            pen.write(name, (room[0] + 11.0, middle - RISE), Ink(words, 1.0))?;
        }
        Ok(())
    }
}

/// The sheet of the pointer, and where its tip is on it.
pub const HAND_SHEET: f32 = 40.0;
pub const TIP: f32 = 8.0;
const ARROW: [(f32, f32); 4] = [(0.0, 0.0), (18.7, 7.3), (10.3, 10.3), (7.3, 18.7)];

/// The ring of a press runs out from the middle of its sheet. `gone`: how far, 0 to 1.
pub const RING_SHEET: f32 = 60.0;

pub fn ring(pen: &Pen, gone: f32) -> Result<()> {
    let (far, left, middle) = (1.0 - (1.0 - gone).powi(3), 1.0 - gone, RING_SHEET / 2.0);
    let radius = 6.0 + 22.0 * far;
    pen.disc((middle, middle), radius, Ink(HAND, 0.24 * left))?;
    pen.edge([middle - radius, middle - radius, radius * 2.0, radius * 2.0], radius, 2.0, Ink(HAND, 0.95 * left))
}

/// `down`: 0 to 1, how far it is pressed in.
pub fn hand(pen: &Pen, down: f32) -> Result<()> {
    let small = 1.0 - 0.18 * down;
    let at = |(dx, dy): (f32, f32)| ARROW.map(|(x, y)| (TIP + 1.6 + x * small + dx, TIP + 1.6 + y * small + dy));
    // A soft shade, then the light edge, then itself: it shows on white, on black and on its own blue.
    for (line, much) in [(9.0, 0.05), (7.0, 0.07), (5.6, 0.10)] {
        pen.shape(&at((0.0, 1.2)), line, Ink(0x00_0000, much))?;
    }
    pen.shape(&at((0.0, 0.0)), 5.0, Ink(0xff_ffff, 1.0))?;
    pen.shape(&at((0.0, 0.0)), 1.8, Ink(HAND, 1.0))
}

pub const TAG: f32 = 26.0;
const TAG_WORDS: f32 = 230.0;

/// What the pointer says it does: how, in a quieter grey, and what.
pub struct Tag {
    how: Words,
    what: Option<Words>,
    pub wide: f32,
}

impl Tag {
    pub fn new(paper: &Paper, how: &str, what: &str) -> Result<Self> {
        let how = paper.words(how, LETTERS, 400, TAG_WORDS, false)?;
        let what = (!what.is_empty()).then(|| paper.words(what, LETTERS, 500, TAG_WORDS, false)).transpose()?;
        let wide = 11.0 + how.wide + what.as_ref().map_or(0.0, |it| 5.0 + it.wide) + 11.0;
        Ok(Self { how, what, wide })
    }

    pub fn draw(&self, pen: &Pen) -> Result<()> {
        let (middle, around) = (TAG / 2.0, [0.0, 0.0, self.wide, TAG]);
        pen.plate(around, middle, Ink(GROUND, 1.0))?;
        pen.edge(around, middle, 1.0, Ink(0xff_ffff, 0.12))?;
        let quiet = if self.what.is_some() { QUIET } else { WORDS };
        pen.write(&self.how, (11.0, middle - RISE), Ink(quiet, 1.0))?;
        if let Some(what) = &self.what {
            pen.write(what, (11.0 + self.how.wide + 5.0, middle - RISE), Ink(WORDS, 1.0))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const GEIST: &[u8] = include_bytes!("../../../../assets/fonts/Geist.ttf");

    fn save(name: &str, (wide, high): (i32, i32), dots: &[[u8; 4]]) {
        let folder = std::env::var("NOVA_SHOTS").map_or_else(|_| std::env::temp_dir(), Into::into);
        let file = std::fs::File::create(Path::new(&folder).join(name)).expect("a file");
        let mut png = png::Encoder::new(file, wide as u32, high as u32);
        png.set_color(png::ColorType::Rgba);
        png.write_header().and_then(|mut it| it.write_image_data(dots.as_flattened())).expect("a picture");
    }

    fn dots(points: f32, scale: f32) -> i32 {
        (points * scale).ceil() as i32
    }

    #[test]
    #[ignore = "makes pictures to look at"]
    fn how_all_of_it_looks() {
        let paper = Paper::new(Some(GEIST)).expect("paper");
        for scale in [1.0, 1.5, 2.0] {
            let name = |what: &str| format!("look-{what}-{}.png", (scale * 100.0) as i32);
            let long = "to press \"Quartalsabrechnung_2026-Q4_final_v12 mit Anmerkungen der Buchhaltung\"";
            for (what, asks) in [("uses", None), ("asks", Some("to press \"Save\"")), ("long", Some(long))] {
                let pill = Pill::new(&paper, asks).expect("words");
                let size = (dots(pill.wide, scale), dots(pill.high, scale));
                save(
                    &name(what),
                    size,
                    &paper.draws(size, scale, |pen| pill.draw(pen, None)).expect("a sheet").colors(),
                );
            }
            for (what, down) in [("hand", 0.0), ("down", 1.0)] {
                let size = (dots(HAND_SHEET, scale), dots(HAND_SHEET, scale));
                save(&name(what), size, &paper.draws(size, scale, |pen| hand(pen, down)).expect("a sheet").colors());
            }
            for (what, gone) in [("ring-1", 0.1), ("ring-2", 0.4)] {
                let size = (dots(RING_SHEET, scale), dots(RING_SHEET, scale));
                save(&name(what), size, &paper.draws(size, scale, |pen| ring(pen, gone)).expect("a sheet").colors());
            }
            for (what, how, name_of) in [
                ("tag-press", "Clicking", "Save"),
                ("tag-type", "Typing", "Grace Hopper"),
                ("tag-read", "Reading", ""),
                ("tag-long", "Clicking", "Quartalsabrechnung_2026-Q4_final_v12 mit Anmerkungen"),
            ] {
                let tag = Tag::new(&paper, how, name_of).expect("words");
                let size = (dots(tag.wide, scale), dots(TAG, scale));
                save(&name(what), size, &paper.draws(size, scale, |pen| tag.draw(pen)).expect("a sheet").colors());
            }
        }
    }

    /// What stands in other programs is drawn without the window's own sheet of values, so here the two are held together.
    #[test]
    fn its_colors_are_those_of_the_window() {
        let tokens = include_str!("../../../../window/src/tokens.css");
        let value = |name: &str| {
            let (_, after) = tokens.split_once(&format!(" --{name}: #")).expect("it has a value");
            u32::from_str_radix(&after[..6], 16).expect("six figures")
        };
        let names = ["hand", "ask", "surface", "words", "words2", "on-white"];
        assert_eq!([HAND, ASKS, GROUND, WORDS, QUIET, ON_WHITE], names.map(value));
    }

    /// One cannot say yes to words that one cannot read to their end. A name has a hundred letters at most.
    #[test]
    fn the_pill_grows_to_the_words_that_one_decides_on() {
        let paper = Paper::new(Some(GEIST)).expect("paper");
        let pill = |name: &str| Pill::new(&paper, Some(&format!("to press \"{name}\""))).expect("words");
        let (short, more) = (pill("Save"), pill("Save everything now and close"));
        assert!(more.wide > short.wide + 120.0 && more.wide <= PILL_WIDE, "{} {}", short.wide, more.wide);
        assert_eq!((short.high, more.high), (PILL, PILL));
        let two = pill(&"mit Anmerkungen ".repeat(4));
        assert!(two.wide > 560.0 && two.wide <= PILL_WIDE, "{}", two.wide);
        assert!(two.high > PILL + 12.0 && two.high < PILL + 22.0, "two lines: {}", two.high);
        // The longest there is, and one without a gap: nothing is cut, and three lines are enough.
        for name in [&*"mit Anmerkungen ".repeat(6), &"Abrechnung".repeat(10)] {
            let longest = pill(name);
            assert!(
                longest.wide <= PILL_WIDE && longest.high > two.high && longest.high < PILL + 40.0,
                "{}",
                longest.high
            );
        }
        let middle = two.high / 2.0;
        assert_eq!(two.under((two.wide - 20.0, middle)), Some(Does::Mouse(true)));
        let [_, top, _, high] = two.buttons[1].1;
        assert_eq!(top + high / 2.0, middle, "the buttons are in the middle");
    }

    #[test]
    fn the_buttons_of_the_pill_are_where_they_are_drawn() {
        let paper = Paper::new(Some(GEIST)).expect("paper");
        let uses = Pill::new(&paper, None).expect("words");
        assert_eq!(uses.under((uses.wide - 20.0, 18.0)), Some(Does::TakeBack));
        assert_eq!((uses.under((40.0, 18.0)), uses.under((uses.wide - 20.0, 60.0))), (None, None));
        let asks = Pill::new(&paper, Some("to press \"Save\"")).expect("words");
        assert_eq!(asks.under((asks.wide - 20.0, 2.0)), Some(Does::Mouse(true)), "also at its very edge");
        let no = asks.buttons[0].1;
        assert_eq!(asks.under((no[0] + 5.0, 18.0)), Some(Does::Mouse(false)));
        let shown = paper.draws((40, 36), 1.0, |pen| uses.draw(pen, None)).expect("a sheet").colors();
        assert_eq!(
            (shown[0][3], shown[36 / 2 * 40 + 18]),
            (0, [0x25, 0x63, 0xd9, 255]),
            "nothing at its corner, a dot"
        );
    }
}
