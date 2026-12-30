//! How the pointer of an agent and the picture of its window move: by springs that go by the clock, keep their speed when
//! they are sent elsewhere, and never swing past their end.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static STILL: AtomicBool = AtomicBool::new(false);

/// Nothing glides and nothing waits for it, whatever the system says.
pub fn still(on: bool) {
    STILL.store(on, Relaxed);
}

/// Whether the person wants things to move.
pub fn moves() -> bool {
    !STILL.load(Relaxed) && (says_a_test() || crate::sys::moves())
}

/// A computer without a screen has all movement switched off, and nobody would see there whether Nova moves well.
fn says_a_test() -> bool {
    cfg!(debug_assertions) && std::env::var_os("NOVA_MOVES").is_some()
}

/// A place, or half a size, in dots.
pub type At = (f64, f64);

/// How often a spring takes `1 / quick` seconds until it is a five hundredth of its way from the end.
const SETTLES: f64 = 8.5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring {
    pub at: f64,
    pub to: f64,
    /// Dots in a second.
    speed: f64,
    quick: f64,
    /// Nearer than this it is there.
    fine: f64,
}

impl Spring {
    pub fn new(at: f64) -> Self {
        Self::fine(at, 0.2)
    }

    /// For what is not counted in dots.
    pub fn fine(at: f64, fine: f64) -> Self {
        Self { at, to: at, speed: 0.0, quick: 0.0, fine }
    }

    /// Goes there in about so many seconds, from where it is and as fast as it is.
    pub fn goes(&mut self, to: f64, seconds: f64) {
        (self.to, self.quick) = (to, SETTLES / seconds.max(0.001));
        // Any faster it would swing past the end.
        let most = self.quick * (to - self.at).abs();
        self.speed = self.speed.clamp(-most, most);
    }

    pub fn jumps(&mut self, to: f64) {
        *self = Self::fine(to, self.fine);
    }

    pub fn step(&mut self, seconds: f64) {
        let (off, w) = (self.at - self.to, self.quick);
        let (pull, left) = (self.speed + w * off, (-w * seconds).exp());
        self.at = self.to + (off + pull * seconds) * left;
        self.speed = (self.speed - w * pull * seconds) * left;
        if (self.at - self.to).abs() < self.fine && self.speed.abs() < self.fine * 40.0 {
            self.jumps(self.to);
        }
    }

    pub fn rests(&self) -> bool {
        self.at == self.to
    }
}

/// A hand on its way. Up and down it is a little quicker than across, which bends the way as a wrist does.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glide {
    pub x: Spring,
    pub y: Spring,
}

impl Glide {
    pub fn new((x, y): At) -> Self {
        Self { x: Spring::new(x), y: Spring::new(y) }
    }

    /// 200 ms for what is near, 350 for the other end of a screen.
    pub fn goes(&mut self, (x, y): At) {
        let seconds = 0.2 + 0.15 * ((x - self.x.at).hypot(y - self.y.at) / 1000.0).min(1.0);
        self.x.goes(x, seconds);
        self.y.goes(y, seconds * 0.8);
    }

    /// The same way in a window where everything is so many times as large.
    pub fn grown(self, times: f64) -> Self {
        let grown = |it: Spring| Spring { at: it.at * times, to: it.to * times, speed: it.speed * times, ..it };
        Self { x: grown(self.x), y: grown(self.y) }
    }

    pub fn step(&mut self, seconds: f64) {
        self.x.step(seconds);
        self.y.step(seconds);
    }

    pub fn at(&self) -> At {
        (self.x.at, self.y.at)
    }

    /// How far it still has to go.
    pub fn left(&self) -> f64 {
        (self.x.to - self.x.at).hypot(self.y.to - self.y.at)
    }

    pub fn rests(&self) -> bool {
        self.x.rests() && self.y.rests()
    }
}

/// Where in a thing the tip goes: not over the words that one wants to read there. `writes`: into a field, where the words
/// begin at the left.
pub fn spot([left, top, wide, high]: [f64; 4], writes: bool, scale: f64) -> At {
    if writes {
        return (left + wide - (14.0 * scale).min(wide / 2.0), top + (high * 0.6).min(18.0 * scale));
    }
    // A row of a list is much wider than its words.
    (left + (wide * 0.62).min(120.0 * scale), top + (high * 0.62).min(28.0 * scale))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The whole way at 60 pictures a second.
    fn way(glide: &mut Glide) -> Vec<At> {
        let mut all = vec![glide.at()];
        while !glide.rests() {
            glide.step(1.0 / 60.0);
            all.push(glide.at());
            assert!(all.len() < 200, "it never comes to rest");
        }
        all
    }

    #[test]
    fn it_glides_there_without_a_jump_and_never_past_it() {
        for (to, about) in [((30.0, 10.0), 0.2), ((400.0, 300.0), 0.28), ((1900.0, 1000.0), 0.35)] {
            let mut glide = Glide::new((0.0, 0.0));
            glide.goes(to);
            let all = way(&mut glide);
            // As good as there: a hundredth of the way is left. The very last dots nobody sees go.
            let far = |at: &At| (to.0 - at.0).hypot(to.1 - at.1);
            let seconds = all.iter().take_while(|at| far(at) > 0.01 * to.0.hypot(to.1)).count() as f64 / 60.0;
            assert!(seconds > about * 0.6 && seconds <= about, "{to:?} took {seconds:.2} s");
            assert!(all.len() < 36, "it rests after {} pictures", all.len());
            for two in all.windows(2) {
                let step = (two[1].0 - two[0].0).hypot(two[1].1 - two[0].1);
                // The quickest one, at its fastest, does a quarter of its way in one picture.
                assert!(step < 0.27 * to.0.hypot(to.1), "a jump of {step:.0} on the way to {to:?}");
                assert!(two[1].0 >= two[0].0 && two[1].0 <= to.0 && two[1].1 >= two[0].1 && two[1].1 <= to.1);
            }
            assert_eq!(glide.at(), to);
        }
    }

    #[test]
    fn sent_elsewhere_on_its_way_it_keeps_its_speed_and_does_not_swing_past() {
        let mut glide = Glide::new((0.0, 0.0));
        glide.goes((800.0, 0.0));
        (0..3).for_each(|_| glide.step(1.0 / 60.0));
        let before = glide.at().0;
        glide.step(1.0 / 60.0);
        let speed = glide.at().0 - before;
        glide.goes((900.0, 200.0));
        let at = glide.at().0;
        glide.step(1.0 / 60.0);
        assert!((glide.at().0 - at) > speed * 0.6, "it did not stop to think");
        assert!(way(&mut glide).iter().all(|(x, y)| *x <= 900.0 && *y <= 200.0));

        // Much nearer than it was going to: it brakes, and is there without coming back.
        let mut glide = Glide::new((0.0, 0.0));
        glide.goes((1000.0, 0.0));
        (0..4).for_each(|_| glide.step(1.0 / 60.0));
        let to = glide.at().0 + 20.0;
        glide.goes((to, 0.0));
        assert!(way(&mut glide).iter().all(|(x, _)| *x <= to + 0.001));
    }

    #[test]
    fn it_goes_by_the_clock_and_not_by_pictures() {
        let at = |pictures: u32| {
            let mut glide = Glide::new((0.0, 0.0));
            glide.goes((500.0, 100.0));
            (0..pictures).for_each(|_| glide.step(0.1 / f64::from(pictures)));
            glide.at()
        };
        let ((x, y), (a, b)) = (at(6), at(24));
        assert!((x - a).abs() < 0.01 && (y - b).abs() < 0.01, "{x} {a}, {y} {b}");
    }
}
