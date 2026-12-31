//! How often the window shows what moves by itself. Left alone the kit gives words that stream and signs 60 pictures a
//! second and light 30 once nobody pressed anything for a second, and half of that on a battery: 30 and 15. A person sees
//! that as stutter in a light. Here what a person moves gets every picture of the screen, on a battery too. What only shows life, a
//! sign, a light, words that come, gets every n-th, so few that there are still 60 a second and always the same number apart:
//! 72 on a screen of 144. Only who told the system to save power gets what the kit gives.

use std::time::{Duration, Instant};

use nova_first::AtWork;

use crate::signs::cells::EARLY;
use crate::signs::lent::May;
use stencil_ui::anim::{FramePolicy, Pace};
use stencil_ui::{Document, EventKind};
use stencil_window::Host;

/// Milliseconds between two looks at what the system says.
const ASKS: f64 = 2000.0;

/// Pictures a second that are enough for what only shows life.
const ENOUGH: f64 = 60.0;
/// So long after a person did the last thing it may still move because of that. The kit holds it as long.
const HANDS: f64 = 1000.0;

/// Somebody presses, writes, scrolls or only moves the pointer.
struct Hand;

/// When a hand last scrolled, wrote, pressed or dragged. To move the pointer alone is none of that.
struct Busy(f64);

/// So long after that it is still at work.
const AT_WORK: f64 = 300.0;

/// Nobody did for so long that the window rests. Nova's face goes still as late as that.
const RESTS_AFTER: f64 = 30_000.0;
struct Rests;
/// While it does, what was given back goes to the system this often: a minute after nobody looks a talk lets go of its beginning.
const GIVES: f64 = 60_000.0;

/// How far the pictures of what only shows life lie apart, in milliseconds.
struct Apart(f64);

/// Somebody looks at this window from another computer. Each picture is packed and sent there, and what does not fit the line
/// comes late and in a heap. So nothing fades or glides, no light runs, words are whole when they come, and signs go in
/// a few steps. Words keep their 30 steps a second: in a real session they came as evenly as 15, and cost the same.
struct Afar;

/// The owner has not seen this moving yet (#668, entry 26). Until they said yes a session of Remote Desktop is drawn as in
/// 0.0.10, and only the tests know the rest.
const AFAR: bool = false;

/// Milliseconds between two pictures of a sign seen from there.
const SIGNS_AFAR: f64 = 2000.0 / 15.0;

pub fn afar(doc: &Document) -> bool {
    doc.state::<Afar>(doc.root()).is_some()
}

/// Whether what takes another place is there at once: the person wants less motion, or each step on the way had to be sent.
pub fn at_once(doc: &Document) -> bool {
    doc.reduced_motion || afar(doc)
}

/// Milliseconds between two pictures of a sign.
pub fn signs(doc: &Document) -> f64 {
    if afar(doc) { SIGNS_AFAR } else { 2.0 * apart(doc) }
}

/// The clock that signs go by. Seen from afar it stands between two of their pictures: one that comes for something else
/// has the same sign in it, and it is not sent again.
pub fn clock(doc: &Document) -> f64 {
    if !afar(doc) {
        return doc.now;
    }
    let step = signs(doc);
    ((doc.now + EARLY) / step).floor() * step
}

/// A hand moves something over this window that began in another one: the system tells that one alone of the pointer.
pub fn moved(doc: &mut Document) {
    let (root, now) = (doc.root(), doc.now);
    doc.set_state(root, Hand);
    doc.set_state(root, Busy(now));
}

/// Whether a hand is at work, and would see it when a picture comes late.
pub fn busy(doc: &Document) -> bool {
    let just = doc.state::<Busy>(doc.root()).is_some_and(|it| doc.now - it.0 < AT_WORK);
    just || doc.input().pressed().is_some()
}

pub fn listen(doc: &mut Document) {
    use EventKind::*;
    let root = doc.root();
    for what in [PointerDown, PointerMove, PointerUp, Wheel, KeyDown, Input, DragOver, Magnify, Swipe] {
        doc.on_capture_event(root, what, move |doc, _| {
            if what == PointerMove {
                doc.set_state(doc.root(), Hand);
            } else {
                moved(doc);
            }
            // What waits longer at rest is due now.
            if rests(doc) {
                doc.wake_at(doc.now);
            }
        });
    }
}

/// Since when words have come, and when the last ones did.
#[derive(Clone, Copy)]
struct Words(f64, f64);

/// Words come so long before Nova paints the signs itself, and they rest so long before the system has those again.
const FLOWS: f64 = 1000.0;

/// New words come into a talk that somebody sees.
pub fn words(doc: &mut Document) {
    let (root, now) = (doc.root(), doc.now);
    let since = doc.state::<Words>(root).filter(|it| now - it.1 < FLOWS).map_or(now, |it| it.0);
    doc.set_state(root, Words(since, now));
}

/// Whether words come and come. Then each picture is drawn for those, and the system would save nothing with the signs.
fn flows(doc: &Document) -> bool {
    doc.state::<Words>(doc.root()).is_some_and(|it| it.1 - it.0 >= FLOWS && doc.now - it.1 < FLOWS)
}

/// Whether nobody touched it for long. What changes by itself then does it in one picture.
pub fn rests(doc: &Document) -> bool {
    doc.state::<Rests>(doc.root()).is_some()
}

/// See `Apart`.
pub fn apart(doc: &Document) -> f64 {
    doc.state::<Apart>(doc.root()).map_or(1000.0 / ENOUGH, |it| it.0)
}

#[cfg(windows)]
fn screen(_: &Host) -> f64 {
    1.0 / crate::beat::apart()
}
#[cfg(target_os = "macos")]
fn screen(host: &Host) -> f64 {
    host.refresh_hz()
}
#[cfg(not(any(windows, target_os = "macos")))]
fn screen(_: &Host) -> f64 {
    0.0
}

/// Of a screen with so many pictures a second, each how-manieth is enough. The system says 59.94 and 143.98 for 60 and 144.
fn nth(screen: f64) -> f64 {
    if screen.is_finite() { (screen / ENOUGH + 0.02).floor().max(1.0) } else { 1.0 }
}

/// Whether the kit's own pace fits this screen: 60 a second for what moves by itself, and 30 for what only gets brighter or
/// darker, as words that come do while an agent writes. On one of 144 its 60 would lie unevenly.
fn even(screen: f64) -> bool {
    let times = screen / ENOUGH;
    times > 0.5 && (times - times.round()).abs() < 0.02
}

/// Pictures that come closer than this belong to something that moves.
const CLOSE: f64 = 100.0;
/// When so many of them came in a row. Two or three clocks that strike together are nothing that moves.
const MANY: u8 = 3;
/// So long after the last of them all is still.
const STILL: f64 = 1000.0;
/// Milliseconds between two looks at whether other windows hide this one.
const LOOKS: f64 = 250.0;

/// While a light crosses the window asks for a picture after so long. The kit draws the light in pictures of its own, which
/// nobody counts here, so those that come for other reasons say nothing about the computer.
const NEXT: f64 = 1000.0 / 60.0;
/// One that comes later than this is one too few, also where the system saves power (30 a second).
const LATE: f64 = 45.0;
/// So many more of them than of the others, and the light rests for so long.
const TOO_MANY: u8 = 6;
const RESTS: f64 = 60_000.0;

#[derive(Default)]
pub struct Rate {
    /// It asked for this picture.
    asks: bool,
    late: u8,
    /// Until then the computer has more to do than it can.
    slow: f64,
    asked: Option<f64>,
    pub saves: bool,
    /// A person sees it from another computer. Then the system would send each step that it plays, so we go on drawing.
    pub far: bool,
    before: f64,
    row: u8,
    moved: f64,
    /// When it looks next whether all is still.
    wakes: f64,
    /// While something moves, also when another window is in front.
    work: Option<AtWork>,
    /// Pictures a second of the screen, where the system says it.
    pub screen: f64,
    measured: Option<Instant>,
    /// When a person did something last.
    hand: Option<f64>,
    /// When the system got back last what nobody uses, since the window rests.
    gave: Option<f64>,
    /// The system's number of this window, where the kit does not say itself that nobody can see it.
    pub window: isize,
    pub covered: Option<fn(isize) -> bool>,
    /// The system can play the small signs in this window.
    pub plays: bool,
    looked: Option<f64>,
    /// When it asked last whether that is so.
    asked_far: Option<f64>,
    /// Others lie over all of it.
    pub behind: bool,
    /// So it is, and nothing is drawn, as something would move.
    hidden: bool,
    /// Something came since the last look.
    pub came: bool,
    /// Something came that no picture has yet.
    news: bool,
}

impl Rate {
    /// Somebody did something since the last picture, if only move the pointer.
    pub fn touched(&self, ui: &Document) -> bool {
        self.hand == Some(ui.now)
    }

    /// At the start of every picture. The kit has just set its own.
    pub fn set(&mut self, ui: &mut Document) {
        if self.asked.is_none_or(|at| ui.now - at >= ASKS) {
            self.asked = Some(ui.now);
            // A test does not go by how this computer is set.
            self.saves = if cfg!(test) { self.saves } else { nova_first::saves_power() };
        }
        self.looks_afar(ui);
        let root = ui.root();
        if ui.take_state::<Hand>(root).is_some() {
            self.hand = Some(ui.now);
        }
        if ui.now - self.hand.unwrap_or(0.0) >= RESTS_AFTER {
            ui.set_state(root, Rests);
            if self.gave.is_none_or(|at| ui.now - at >= GIVES) && !flows(ui) {
                self.gave = Some(ui.now);
                #[cfg(not(windows))]
                crate::weighs::gives_back();
            }
        } else {
            self.gave = None;
            ui.take_state::<Rests>(root);
        }
        if self.plays {
            // Also where too few pictures come, and while the system saves power: there it helps most.
            ui.set_state(root, May(!self.far && !self.hidden && !flows(ui)));
        }
        if self.screen > 0.0 {
            ui.set_state(root, Apart(nth(self.screen) * 1000.0 / self.screen));
        }
        let since = ui.now - std::mem::replace(&mut self.before, ui.now);
        self.row = if since < CLOSE { self.row.saturating_add(u8::from(since > 0.0)) } else { 0 };
        if std::mem::take(&mut self.asks) {
            self.late = if since > LATE { self.late + 1 } else { self.late.saturating_sub(1) };
            if self.late >= TOO_MANY {
                (self.late, self.slow) = (0, ui.now + RESTS);
            }
        }
        if !self.hidden && !ui.occluded() && !self.slow(ui.now) && crate::clock::crosses(ui) {
            self.asks = true;
            ui.wake_at(ui.now + NEXT);
        }
        crate::clock::looks(ui);
        let light = if self.hidden || ui.occluded() { None } else { crate::clock::runs(ui) };
        // The kit gives every picture its own pace, which is 30 or 15 a second for a light, and only here it gets another one.
        if !self.saves
            && let Some(left) = light
        {
            // The same moment asked for in many pictures has to be one number.
            ui.wake_at(if left > 0.0 { (ui.now + left).round() } else { ui.now });
        }
        // Fewer pictures go by beats of the kit. Begun on the way, the last beat lay before the last picture, and what slid was
        // seen to go back.
        let slides = crate::glide::under_way(ui);
        if slides {
            ui.wake_at(ui.now);
        }
        let moves = slides || light == Some(0.0) || crate::clock::crosses(ui) || crate::count::rolling(ui);
        let calm = self.saves || even(self.screen) && !moves;
        let pace = if calm { Pace::Ambient } else { Pace::Full };
        ui.set_frame_policy(FramePolicy { pace, ..ui.frame_policy() });
        if self.row >= MANY {
            self.moved = ui.now;
            self.work.get_or_insert_with(nova_first::at_work);
        } else if ui.now - self.moved >= STILL {
            self.work = None;
        }
        // One look at a time. One for each picture would come as close together as those did, count as movement, and never end.
        if self.work.is_some() && self.wakes <= ui.now {
            self.wakes = self.moved + STILL;
            ui.wake_at(self.wakes);
        }
    }

    /// A session of Remote Desktop begins and ends while Nova runs.
    fn looks_afar(&mut self, ui: &mut Document) {
        if self.asked_far.is_none_or(|at| ui.now - at >= LOOKS) {
            self.asked_far = Some(ui.now);
            // A test does not go by how somebody looks at this computer.
            self.far = if cfg!(test) { self.far } else { AFAR && nova_first::remote() };
        }
        let (root, is) = (ui.root(), self.far);
        if is == afar(ui) {
            return;
        }
        if is {
            ui.set_state(root, Afar);
        } else {
            ui.take_state::<Afar>(root);
        }
        ui.toggle_class(root, "afar", is);
        // A step of the wheel is one picture and not ten.
        let mut host = *ui.host_config();
        host.prefs.smooth_scroll = !is;
        ui.set_host_config(host);
    }

    /// Now and then how fast the screen is: a window can go to another one.
    pub fn sees(&mut self, host: &Host) {
        if self.measured.is_none_or(|at| at.elapsed() >= Duration::from_millis(ASKS as u64)) {
            self.measured = Some(Instant::now());
            self.screen = screen(host);
        }
    }

    /// The most pictures a second, as the kit takes it: it leaves out whole ones of the screen. Nothing while a person moves
    /// something. Asked before each picture, when what came since the last one is already known.
    pub fn most(&self, ui: &Document) -> Option<u32> {
        let nth = nth(self.screen);
        // Along the line the light goes 15 points and more from one to the next at 60 a second, and is seen to jump. Over
        // the words it is 5, of a band of 96 without an edge.
        let lights = !self.saves && crate::clock::shoots(ui);
        let moves = lights
            || self.moves(ui)
            || crate::glide::under_way(ui)
            || ui.input().pressed().is_some()
            || self.hand.is_some_and(|at| ui.now - at < HANDS);
        (nth > 1.0 && !moves).then(|| (self.screen / nth - 0.02).ceil() as u32)
    }

    /// Whether a person did something since the last picture.
    pub fn moves(&self, ui: &Document) -> bool {
        ui.state::<Hand>(ui.root()).is_some()
    }

    /// Too few pictures come for a light that moves.
    pub fn slow(&self, now: f64) -> bool {
        now < self.slow
    }

    /// Whether other windows hide all of it while something moves. Then nothing asks for a picture, and four times a second
    /// it looks whether that is still so. Behind others every picture asks: it may be the first that is seen again.
    ///
    /// Once nothing moves, what is new is drawn although nobody sees it. So it is right whenever the others go away, and
    /// nothing has to look for that.
    pub fn hidden(&mut self, ui: &mut Document, works: impl FnOnce() -> bool) -> bool {
        let looks = self.looked.is_none_or(|at| ui.now - at >= LOOKS);
        if looks || self.behind {
            self.behind = self.covers();
        }
        let was = self.hidden;
        self.news |= self.came;
        // Signs are as the last picture had them, so what came since then is drawn before they count.
        let works = |ui: &Document| works() || !self.news && crate::signs::at_work(ui);
        self.hidden =
            self.behind && (self.work.is_some() || if looks || !was { was && self.came || works(ui) } else { true });
        self.news &= self.hidden;
        if looks || self.hidden != was {
            (self.looked, self.came) = (Some(ui.now), false);
            if self.hidden {
                ui.wake_at(ui.now + LOOKS);
            }
        }
        if self.hidden {
            self.work = None;
            ui.set_occluded(true);
        }
        self.hidden
    }

    /// Whether nobody can see the window, as the system has it now.
    pub fn covers(&self) -> bool {
        // For `tests/cost.py`, which has no window that another one could hide: covered while this file is there.
        #[cfg(feature = "harness")]
        if std::env::var_os("NOVA_COVERED").is_some_and(|it| std::path::Path::new(&it).exists()) {
            return true;
        }
        self.covered.unwrap_or(nova_first::covered)(self.window)
    }

    #[cfg(test)]
    pub fn at_work(&self) -> bool {
        self.work.is_some()
    }
}

#[cfg(test)]
mod tests {
    use stencil_ui::anim::FramePolicy;
    use stencil_ui::gfx::Vec2;
    use stencil_ui::{NodeId, ui};

    use crate::glide::{SLIDES, goes};
    use crate::tests::Screen;

    /// The words of a short answer come in two pieces. A second after the first of them, and for as long as the two were apart,
    /// Nova took its signs back from the system.
    #[test]
    fn two_pieces_of_words_are_no_stream() {
        let mut s = Screen::new();
        let (ui, begins) = (&mut s.window.ui, 10_000.0);
        let root = ui.root();
        let mut stream = |comes: &[f64], looks: f64| {
            ui.take_state::<super::Words>(root);
            for at in comes {
                ui.now = begins + at;
                super::words(ui);
            }
            ui.now = begins + looks;
            super::flows(ui)
        };
        assert!(!stream(&[0.0, 300.0], 1100.0), "two pieces");
        let often: Vec<_> = (0..=10).map(|tenth| f64::from(tenth) * 100.0).collect();
        assert!(!stream(&often[..10], 950.0), "not yet for a second");
        assert!(stream(&often, 1050.0) && stream(&often, 1900.0), "they come and come");
        assert!(!stream(&often, 2100.0), "they rest");
    }

    /// For a while after a person did something each picture counts. A line that was on its way when that ended went back once.
    #[test]
    fn nothing_on_its_way_goes_back_when_fewer_pictures_are_enough() {
        for after in 1..9 {
            for beat in 0..4 {
                let mut s = Screen::new();
                s.window.rate.screen = 120.0;
                s.run(1500.0);
                let ui = &mut s.window.ui;
                let (body, mut it) = (ui.body(), NodeId::default());
                ui!(retain ui, body => <div ref={&mut it} style="position: fixed; left: 0; top: 0; width: 40px; height: 40px"></div>);
                let mut last = f32::MAX;
                let mut way = vec![];
                for n in 0..24 {
                    // As the kit does before each picture: for a while after a person did something all of them count.
                    let policy = s.window.ui.frame_policy();
                    s.window.ui.set_frame_policy(FramePolicy { interacting: n < after, ..policy });
                    s.now += if n == 0 { 1000.0 / 120.0 * f64::from(beat) + 3.0 } else { 1000.0 / 120.0 };
                    let now = s.now;
                    s.frame_at(now);
                    if n == 0 {
                        goes(&mut s.window.ui, it, Vec2::new(0.0, 64.0), SLIDES);
                        continue;
                    }
                    let y = s.rect(it)[1];
                    way.push(y);
                    assert!(y <= last + 0.01, "after {after} pictures, {beat}: {way:?}");
                    last = y;
                }
                assert_eq!(last, 0.0, "{way:?}");
            }
        }
    }
}
