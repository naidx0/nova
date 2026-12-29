//! What the picture of a lent window in Nova looks at. All of the window when that can be read, never larger than it is.
//! Of a large one it goes to where the agent works, dot for dot, and from then on follows it only when it would leave the
//! middle.

use crate::Room;
use crate::motion::{At, Spring};

/// Smaller than this, words cannot be read any more.
const READS: f64 = 0.6;
/// The part of the picture that the work stays in without the eye following.
const CALM: f64 = 0.5;
/// Slower than a hand: one looks, and does not chase.
const SECONDS: f64 = 0.5;

#[derive(Clone, Copy, Debug)]
pub struct Eye {
    x: Spring,
    y: Spring,
    /// As a power of e, so that going closer is as even as going away.
    near: Spring,
    began: bool,
}

impl Default for Eye {
    fn default() -> Self {
        Self { x: Spring::new(0.0), y: Spring::new(0.0), near: Spring::fine(0.0, 0.0005), began: false }
    }
}

/// How large all of it is shown.
fn whole(all: Room, place: Room) -> f64 {
    let fits = (f64::from(place.wide()) / f64::from(all.wide().max(1)))
        .min(f64::from(place.high()) / f64::from(all.high().max(1)));
    fits.clamp(0.01, 1.0)
}

impl Eye {
    /// `all`: the window with its dialogs, `place`: where it is shown, `work`: where the agent is at, as long as it works.
    /// `at_once`: the place itself has changed, and nothing shall lag behind that.
    pub fn aims(&mut self, all: Room, place: Room, work: Option<At>, at_once: bool) {
        let fits = whole(all, place);
        let near = if work.is_some() && fits < READS { 1.0 } else { fits };
        // On its way there it goes to the work itself. Stopping as soon as that is in sight would cut what belongs to it.
        let calm = if !self.began || near.ln() > self.near.to + 0.001 { 0.0 } else { CALM };
        let one = |from: i32, to: i32, room: i32, now: f64, work: Option<f64>| {
            let (from, to, half) = (f64::from(from), f64::from(to), f64::from(room) / near / 2.0);
            let calm = half * calm;
            let wants = work.map_or(now, |work| now.clamp(work - calm, work + calm));
            // Nothing beside the window is looked at while there is more of it.
            if to - from <= half * 2.0 { (from + to) / 2.0 } else { wants.clamp(from + half, to - half) }
        };
        let x = one(all.left, all.right, place.wide(), self.x.to, work.map(|w| w.0));
        let y = one(all.top, all.bottom, place.high(), self.y.to, work.map(|w| w.1));
        if at_once || !self.began {
            self.began = true;
            self.x.jumps(x);
            self.y.jumps(y);
            self.near.jumps(near.ln());
        } else if (x, y, near.ln()) != (self.x.to, self.y.to, self.near.to) {
            self.x.goes(x, SECONDS);
            self.y.goes(y, SECONDS);
            self.near.goes(near.ln(), SECONDS);
        }
    }

    pub fn step(&mut self, seconds: f64) {
        self.x.step(seconds);
        self.y.step(seconds);
        self.near.step(seconds);
    }

    pub fn rests(&self) -> bool {
        self.x.rests() && self.y.rests() && self.near.rests()
    }

    pub fn near(&self) -> f64 {
        self.near.at.exp()
    }

    /// Where a place in the window lies in the picture.
    pub fn sees(&self, (x, y): At, place: Room) -> At {
        let (near, middle) = (self.near(), |from: i32, to: i32| f64::from(from + to) / 2.0);
        (
            middle(place.left, place.right) + (x - self.x.at) * near,
            middle(place.top, place.bottom) + (y - self.y.at) * near,
        )
    }

    pub fn sees_all(&self, room: Room, place: Room) -> [f64; 4] {
        let (left, top) = self.sees((f64::from(room.left), f64::from(room.top)), place);
        [left, top, f64::from(room.wide()) * self.near(), f64::from(room.high()) * self.near()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Room = Room { left: 1000, top: 100, right: 1560, bottom: 800 };

    fn all(wide: i32, high: i32) -> Room {
        Room { left: 0, top: 0, right: wide, bottom: high }
    }

    fn after(eye: &mut Eye) {
        (0..240).for_each(|_| eye.step(1.0 / 120.0));
        assert!(eye.rests());
    }

    #[test]
    fn all_of_a_window_that_can_be_read_is_shown_and_never_larger_than_it_is() {
        let mut eye = Eye::default();
        eye.aims(all(620, 640), PLACE, Some((600.0, 600.0)), false);
        let [left, top, wide, high] = eye.sees_all(all(620, 640), PLACE);
        assert!((left - 1000.0).abs() < 0.5 && (wide - 560.0).abs() < 0.5, "as wide as its place: {left} {wide}");
        assert!((top + high / 2.0 - 450.0).abs() < 0.5, "in the middle");
        eye.aims(all(300, 200), PLACE, None, true);
        assert_eq!(eye.sees_all(all(300, 200), PLACE), [1130.0, 350.0, 300.0, 200.0]);
    }

    /// A form begins at the upper left, with the name of a field before the field.
    #[test]
    fn going_closer_it_goes_to_the_work_and_does_not_stop_at_its_edge() {
        let (mut eye, window) = (Eye::default(), all(1920, 1040));
        eye.aims(window, PLACE, None, false);
        eye.aims(window, PLACE, Some((264.0, 70.0)), false);
        after(&mut eye);
        assert_eq!(eye.sees((0.0, 0.0), PLACE), (1000.0, 100.0), "all from the beginning of the window");
        eye.aims(window, PLACE, None, false);
        eye.aims(window, PLACE, Some((900.0, 600.0)), false);
        after(&mut eye);
        assert_eq!(eye.sees((900.0, 600.0), PLACE), (1280.0, 450.0), "in the middle");
    }

    #[test]
    fn it_goes_to_the_work_in_a_large_window_and_back_without_a_jump() {
        let (mut eye, window) = (Eye::default(), all(1920, 1040));
        eye.aims(window, PLACE, None, false);
        assert!(eye.near() < 0.3);
        eye.aims(window, PLACE, Some((400.0, 300.0)), false);
        let mut before = eye.near();
        for _ in 0..60 {
            eye.step(1.0 / 60.0);
            assert!(eye.near() >= before && eye.near() / before < 1.2, "{before} {}", eye.near());
            before = eye.near();
        }
        after(&mut eye);
        assert!((eye.near() - 1.0).abs() < 1e-6, "dot for dot");
        let (x, y) = eye.sees((400.0, 300.0), PLACE);
        assert!(PLACE.holds((x as i32, y as i32)));
        // A step beside it moves nothing, one far away does, and it stops at the edge of the window.
        let still = eye.sees((0.0, 0.0), PLACE);
        eye.aims(window, PLACE, Some((430.0, 330.0)), false);
        after(&mut eye);
        assert_eq!(eye.sees((0.0, 0.0), PLACE), still);
        eye.aims(window, PLACE, Some((1910.0, 1030.0)), false);
        after(&mut eye);
        let [left, top, wide, high] = eye.sees_all(window, PLACE);
        assert!((left + wide - 1560.0).abs() < 0.5 && (top + high - 800.0).abs() < 0.5, "nothing beside it");
        eye.aims(window, PLACE, None, false);
        after(&mut eye);
        assert!(eye.near() < 0.3);
    }
}
