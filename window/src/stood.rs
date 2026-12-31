//! Where the window stood when it was closed, so that it opens there again. It belongs to this computer and its screens,
//! so it lies beside the work and goes to no other one.

use std::fs;
use std::path::{Path, PathBuf};

use nova_desk::Ground;
use serde::{Deserialize, Serialize};
use stencil_window::{Host, Rect, Size, Vec2};

/// As the drawing has it, and the least in which Nova can be used.
pub const COMES: Size = Size::new(1440.0, 900.0);
pub const LEAST: Size = Size::new(480.0, 400.0);
pub const FILE: &str = "window.json";
/// So far beside the window it came from another one opens, as the system does it.
const BESIDE: f32 = 32.0;
/// The bar at the top, by which a window is taken. So much of it has to be on a screen, or nobody gets it back.
const BAR: f32 = 46.0;
const SEEN: f32 = 160.0;
/// Where the first tab is in a window, with the list as wide as it comes.
const FIRST_TAB: (f32, f32) = (272.0, 8.0);

/// In points of the screen. For one that fills its screen: where it goes back to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stood {
    pub x: f32,
    pub y: f32,
    pub wide: f32,
    pub high: f32,
    #[serde(default)]
    pub full: bool,
    /// The look, so that the window has its colour before its first picture. `black` says it to an older Nova.
    #[serde(default)]
    pub black: bool,
    #[serde(default)]
    pub ground: Ground,
}

impl Stood {
    pub fn opens(self) -> (Size, Option<Vec2>, Ground) {
        (Size::new(self.wide, self.high), Some(Vec2::new(self.x, self.y)), self.ground.with(self.black))
    }

    /// A little below and to the right, and smaller where the screen ends there.
    fn beside(self, screen: Rect) -> Self {
        let room = |at: f32, long: f32, end: f32, least: f32| {
            let long = long.min(end - at - BESIDE).max(least);
            ((at + BESIDE).min(end - long), long)
        };
        let (x, wide) = room(self.x, self.wide, screen.x + screen.w, LEAST.w);
        let (y, high) = room(self.y, self.high, screen.y + screen.h, LEAST.h);
        Self { x, y, wide, high, full: false, ..self }
    }

    /// With its first tab there, as far as a screen shows its bar.
    fn at(self, (x, y): (f32, f32), screens: &[Rect]) -> Self {
        Self { x: self.x + x - FIRST_TAB.0, y: self.y + y - FIRST_TAB.1, ..self }.on(screens)
    }

    /// The same place, when one of these screens still shows it. Else, or when it is larger than its screen, in the middle
    /// of that, or of the first one.
    fn on(self, screens: &[Rect]) -> Self {
        let bar = Rect::new(self.x, self.y, self.wide, BAR);
        let shares = |it: &Rect| {
            let wide = (bar.x + bar.w).min(it.x + it.w) - bar.x.max(it.x);
            let high = (bar.y + bar.h).min(it.y + it.h) - bar.y.max(it.y);
            if high >= BAR / 2.0 { wide } else { 0.0 }
        };
        let best = screens.iter().max_by(|a, b| shares(a).total_cmp(&shares(b)));
        let Some(screen) = best.filter(|it| shares(it) >= SEEN).or(screens.first()) else { return self };
        let (wide, high) = (self.wide.min(screen.w), self.high.min(screen.h));
        if (wide, high) == (self.wide, self.high) && shares(screen) >= SEEN {
            return self;
        }
        let (x, y) = (screen.x + (screen.w - wide) / 2.0, screen.y + (screen.h - high) / 2.0);
        Self { x, y, wide, high, ..self }
    }
}

fn read(folder: &Path) -> Option<Stood> {
    let it: Stood = serde_json::from_slice(&fs::read(folder.join(FILE)).ok()?).ok()?;
    let sound = [it.x, it.y, it.wide, it.high].iter().all(|n| n.is_finite() && n.abs() < 100_000.0);
    (sound && it.wide >= LEAST.w && it.high >= LEAST.h).then_some(it)
}

/// How large it opens and where. Nothing says where the first time: the system puts it in the middle.
pub fn opens(folder: Option<PathBuf>) -> (Size, Option<Vec2>, Ground) {
    folder.and_then(|it| read(&it)).map_or((COMES, None, Ground::default()), Stood::opens)
}

/// Where another window opens that comes out of this one.
pub fn beside(host: &Host, ground: Ground) -> Stood {
    let (frame, inside) = (host.window().frame(), host.size());
    let it =
        Stood { x: frame.x, y: frame.y, wide: inside.w, high: inside.h, full: false, black: ground.is_black(), ground };
    let screens: Vec<Rect> = host.displays().iter().map(|it| it.work_area).collect();
    let middle = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
    let on = |it: &&Rect| (it.x..it.x + it.w).contains(&middle.0) && (it.y..it.y + it.h).contains(&middle.1);
    screens.iter().find(on).or(screens.first()).map_or(it, |screen| it.beside(*screen))
}

/// Where one opens that was pulled out of this one, and let go at this place of it.
pub fn under(host: &Host, ground: Ground, at: (f32, f32)) -> Stood {
    let screens: Vec<Rect> = host.displays().iter().map(|it| it.work_area).collect();
    let (frame, inside) = (host.window().frame(), host.size());
    Stood { x: frame.x, y: frame.y, wide: inside.w, high: inside.h, full: false, black: ground.is_black(), ground }
        .at(at, &screens)
}

/// Where a window that fills its screen goes back to.
#[cfg(windows)]
fn goes_back(host: &Host) -> Option<(Size, Vec2)> {
    use stencil_platform::WindowAnchor::WindowsPixels;
    let (size, WindowsPixels([x, y, ..]), true) = host.windowed_place()? else { return None };
    let points = |n: i32| (f64::from(n) / host.scale()) as f32;
    Some((size.as_size(), Vec2::new(points(x), points(y))))
}

#[cfg(not(windows))]
fn goes_back(host: &Host) -> Option<(Size, Vec2)> {
    host.restored_place()
}

/// Follows the window while it is open.
#[derive(Default)]
pub struct Stands {
    /// Nothing for one that is only looked at.
    folder: Option<PathBuf>,
    now: Option<Stood>,
    kept: Option<Stood>,
    /// The window and its inside, as they were seen last.
    seen: Option<(Rect, Size, Ground)>,
}

impl Stands {
    pub fn of(folder: &Path) -> Self {
        let kept = read(folder);
        Self { folder: Some(folder.into()), now: kept, kept, seen: None }
    }

    /// It is made and not shown yet.
    pub fn begins(&self, host: &mut Host) {
        let Some(it) = self.kept.filter(|_| self.folder.is_some()) else { return };
        let screens: Vec<Rect> = host.displays().iter().map(|it| it.work_area).collect();
        let on = it.on(&screens);
        if on != it {
            // What is kept is the inside, and the system adds an edge around it.
            let (window, inside) = (host.window(), host.size());
            let edge = (window.frame().w - inside.w, window.frame().h - inside.h);
            window.set_frame(Rect::new(on.x, on.y, on.wide + edge.0, on.high + edge.1));
        }
        if it.full {
            host.maximize();
        }
    }

    pub fn sees(&mut self, host: &Host, ground: Ground) {
        let window = host.window();
        // Neither where it hides nor the whole screen is a place to come back to.
        if self.folder.is_none() || !window.is_visible() || host.is_fullscreen() {
            return;
        }
        // Whether it fills the screen takes the system long to say, and it cannot change without the place.
        let (frame, inside) = (window.frame(), host.size());
        if self.seen.replace((frame, inside, ground)) == Some((frame, inside, ground)) {
            return;
        }
        let back = goes_back(host);
        let (size, at) = back.unwrap_or((inside, frame.origin()));
        self.now = Some(Stood {
            x: at.x,
            y: at.y,
            wide: size.w,
            high: size.h,
            full: back.is_some(),
            black: ground.is_black(),
            ground,
        });
    }

    /// When somebody goes to another program, and when it closes. Whole, or the old one stays.
    pub fn keep(&mut self) {
        let (Some(folder), Some(now)) = (&self.folder, self.now.filter(|_| self.now != self.kept)) else { return };
        let (file, part) = (folder.join(FILE), folder.join("window.json.part"));
        // Nothing is lost with it but a place, so nobody is told.
        if serde_json::to_vec(&now).is_ok_and(|it| fs::write(&part, it).is_ok()) && fs::rename(&part, &file).is_ok() {
            self.kept = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Rect = Rect::new(0.0, 0.0, 1920.0, 1040.0);
    /// At the left of the first one.
    const TWO: Rect = Rect::new(-1280.0, 0.0, 1280.0, 984.0);

    fn at(x: f32, y: f32, wide: f32, high: f32) -> Stood {
        Stood { x, y, wide, high, full: false, black: false, ground: Ground::Night }
    }

    #[test]
    fn it_opens_where_it_stood_and_in_the_middle_when_that_screen_is_gone() {
        let here = at(300.0, 80.0, 1200.0, 700.0);
        assert_eq!(here.on(&[ONE]), here);
        let there = at(-1200.0, 50.0, 1100.0, 800.0);
        assert_eq!(there.on(&[ONE, TWO]), there);
        assert_eq!(there.on(&[ONE]), at(410.0, 120.0, 1100.0, 800.0));
        // Half outside is how somebody put it. With nothing left to take it by, nobody meant it.
        let half = at(1500.0, 200.0, 1200.0, 700.0);
        assert_eq!(half.on(&[ONE]), half);
        assert_eq!(at(1900.0, 200.0, 1200.0, 700.0).on(&[ONE]), at(360.0, 170.0, 1200.0, 700.0));
        assert_eq!(at(300.0, -400.0, 1200.0, 700.0).on(&[ONE]), at(360.0, 170.0, 1200.0, 700.0));
        // A smaller screen than it was closed on.
        assert_eq!(at(0.0, 0.0, 2560.0, 1400.0).on(&[ONE]), at(0.0, 0.0, 1920.0, 1040.0));
        assert_eq!(here.on(&[]), here);
    }

    #[test]
    fn one_that_was_pulled_out_is_under_the_hand_with_its_tab() {
        let here = at(100.0, 80.0, 1000.0, 700.0);
        // Its tab was let go 1100 to the right and 300 down of this corner.
        assert_eq!(here.at((1100.0, 300.0), &[ONE]), at(928.0, 372.0, 1000.0, 700.0));
        assert_eq!(here.at((-900.0, 200.0), &[ONE, TWO]), at(-1072.0, 272.0, 1000.0, 700.0), "on the other screen");
        let low = here.at((400.0, 2000.0), &[ONE]);
        assert!(low.y >= 0.0 && low.y + BAR <= ONE.h, "its bar can be taken: {low:?}");
    }

    #[test]
    fn it_is_kept_between_two_starts_and_what_makes_no_sense_is_not_used() {
        let folder = tempfile::tempdir().unwrap();
        let open = || opens(Some(folder.path().into()));
        assert_eq!(open(), (COMES, None, Ground::Night), "the first time");
        let mut it = Stands::of(folder.path());
        it.now = Some(Stood { full: true, black: true, ground: Ground::Black, ..at(-900.0, 40.0, 1000.0, 640.0) });
        it.keep();
        assert_eq!(open(), (Size::new(1000.0, 640.0), Some(Vec2::new(-900.0, 40.0)), Ground::Black));
        assert!(Stands::of(folder.path()).kept.unwrap().full);
        // The colour of the window before there is a sheet is the one that the sheet has.
        let (tokens, looks) = (include_str!("tokens.css"), include_str!("looks.css"));
        let of =
            |ground: Ground| looks.split('}').find(|it| it.contains(&format!(":root.{}, ", ground.key()))).unwrap();
        for ground in Ground::ALL {
            let (sheet, name) = match ground {
                Ground::Night => (tokens, "navigation"),
                Ground::Ultra => (tokens, "black-frame"),
                own => (of(own), "navigation"),
            };
            let hex = format!("{:02x}", crate::start::first_ground(ground)).repeat(3);
            assert!(sheet.contains(&format!("--{name}: #{hex};")), "{name} of {ground:?} is #{hex}");
        }
        // One that was kept before there was a choice.
        fs::write(folder.path().join(FILE), r#"{"x":0,"y":0,"wide":900,"high":900}"#).unwrap();
        assert_eq!(open().2, Ground::Night);
        // And one from while there were two of them.
        fs::write(folder.path().join(FILE), r#"{"x":0,"y":0,"wide":900,"high":900,"black":true}"#).unwrap();
        assert_eq!(open().2, Ground::Ultra);
        for bad in ["", "{", r#"{"x":0,"y":0,"wide":3,"high":3}"#, r#"{"x":1e30,"y":0,"wide":900,"high":900}"#] {
            fs::write(folder.path().join(FILE), bad).unwrap();
            assert_eq!(open(), (COMES, None, Ground::Night), "{bad}");
        }
    }

    #[test]
    fn a_window_that_comes_out_of_another_stands_beside_it_and_ends_on_its_screen() {
        let small = at(100.0, 80.0, 1200.0, 800.0).beside(ONE);
        assert_eq!((small.x, small.y, small.wide, small.high), (132.0, 112.0, 1200.0, 800.0));
        let whole = Stood { full: true, ..at(0.0, 0.0, 1920.0, 1040.0) }.beside(ONE);
        assert_eq!((whole.x, whole.y, whole.wide, whole.high, whole.full), (32.0, 32.0, 1888.0, 1008.0, false));
        // In the last corner there is no more room below.
        let corner = at(1440.0, 640.0, 480.0, 400.0).beside(ONE);
        assert_eq!((corner.x, corner.y, corner.wide, corner.high), (1440.0, 640.0, 480.0, 400.0));
    }
}
