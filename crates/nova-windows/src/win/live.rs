//! A window as it is right now, in a place of one of ours. Windows draws it there. So Nova never holds a picture of a
//! window that is not lent, and it costs nothing while the window stands still.
//!
//! `Live` is one small picture. `Stage` is the large one of a lent window: with its dialogs, with the pointer of the agent
//! in it, and looking closer at where that works.

use std::cell::Cell;
use std::time::Instant;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::*;

use super::list;
use crate::eye::Eye;
use crate::{Room, WindowId, motion};

pub struct Live {
    it: isize,
    of: HWND,
    /// Windows counts places in a window from its outermost corner, where nothing is drawn, and its size without that.
    margin: Cell<(i32, i32)>,
    lies: Cell<Option<(RECT, RECT, u8)>>,
}

// SAFETY: the numbers of windows are good on every thread, and so are the calls that take them here.
unsafe impl Send for Live {}

impl Live {
    /// `into`: the window of ours that it is drawn in. Nothing is seen before it has a place.
    pub fn new(of: WindowId, into: usize) -> Option<Self> {
        Self::of(list::window(of), into)
    }

    fn of(it: HWND, into: usize) -> Option<Self> {
        // SAFETY: two windows that may be gone, and then there is an error.
        let to = unsafe { DwmRegisterThumbnail(HWND(into as *mut _), it) }.ok()?;
        let live = Self { it: to, of: it, margin: Cell::default(), lies: Cell::default() };
        live.measures();
        Some(live)
    }

    /// Another size can be another margin. While a window is small it has none of its own, and keeps the one before.
    fn measures(&self) {
        let (all, seen) = (list::plain_room(self.of), list::room(self.of));
        // It may be on its way somewhere else between two questions.
        if !list::is_small(self.of) && list::plain_room(self.of) == all {
            self.margin.set((seen.left - all.left, seen.top - all.top));
        }
    }

    /// How large the window is, in real pixels.
    pub fn size(&self) -> Option<(i32, i32)> {
        // SAFETY: it is registered as long as this lives.
        let size = unsafe { DwmQueryThumbnailSourceSize(self.it) }.ok()?;
        (size.cx > 0 && size.cy > 0).then_some((size.cx, size.cy))
    }

    /// `whole`: where all of it lies in our window, in real pixels. `seen`: only what lies in there shows.
    pub fn place(&self, whole: Room, seen: Room) {
        self.measures();
        let at = [whole.left, whole.top, whole.wide(), whole.high()].map(f64::from);
        self.lies(at, self.size(), seen, u8::MAX);
    }

    /// The same between two dots, for something that moves: left, top, width and height. `size`: how large the window is.
    /// `much`: how much of it shows, for Windows leaves out here what a window says of that itself.
    fn lies(&self, at: [f64; 4], size: Option<(i32, i32)>, seen: Room, much: u8) {
        let parts = size.and_then(|size| parts(at, seen, size, self.margin.get()));
        let Some((from, to)) = parts.filter(|_| much > 0) else { return self.hide() };
        // It lies there already.
        if self.lies.replace(Some((from, to, much))) == Some((from, to, much)) {
            return;
        }
        self.set(&DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | DWM_TNP_VISIBLE,
            rcDestination: to,
            rcSource: from,
            opacity: much,
            fVisible: true.into(),
            ..Default::default()
        });
    }

    pub fn hide(&self) {
        self.lies.set(None);
        self.set(&DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE, ..Default::default() });
    }

    fn set(&self, how: &DWM_THUMBNAIL_PROPERTIES) {
        // SAFETY: as above. When a window is gone it does nothing.
        let _ = unsafe { DwmUpdateThumbnailProperties(self.it, how) };
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        // SAFETY: once, at its end.
        let _ = unsafe { DwmUnregisterThumbnail(self.it) };
    }
}

/// Which part of a window goes where in ours. `at`: where all of it lies, `seen`: only what is in there shows, `size` and
/// `margin` as Windows counts them.
fn parts(at: [f64; 4], seen: Room, size: (i32, i32), margin: (i32, i32)) -> Option<(RECT, RECT)> {
    let ([left, top, wide, high], round) = (at, |at: f64| at.round() as i32);
    let whole = Room { left: round(left), top: round(top), right: round(left + wide), bottom: round(top + high) };
    let shown = whole.cut(seen);
    if !shown.any() || wide <= 0.0 || high <= 0.0 {
        return None;
    }
    let one = |at: i32, from: f64, long: f64, all: i32, margin: i32| {
        ((f64::from(at) - from) / long * f64::from(all)).round().clamp(0.0, f64::from(all)) as i32 + margin
    };
    let x = |at| one(at, left, wide, size.0, margin.0);
    let y = |at| one(at, top, high, size.1, margin.1);
    let from = RECT { left: x(shown.left), top: y(shown.top), right: x(shown.right), bottom: y(shown.bottom) };
    Some((from, RECT { left: shown.left, top: shown.top, right: shown.right, bottom: shown.bottom }))
}

/// A small window of ours that belongs to the pointer: where its `tip` is in the lent window, from its corner.
#[derive(Clone, Copy)]
pub struct Seen {
    pub it: HWND,
    pub at: (f64, f64),
    pub tip: (f64, f64),
    pub size: (i32, i32),
    pub much: u8,
}

/// The place of Nova's window where a lent window is shown.
pub struct Stage {
    into: usize,
    root: HWND,
    /// In real pixels of our window: where it has room, and what can be seen of that.
    place: Option<(Room, Room)>,
    /// From the lowest to the one on top, with the numbers of their windows.
    windows: Vec<(isize, Live)>,
    /// Where they are, from the corner of the lent one.
    rooms: Vec<Room>,
    small: Vec<(isize, Live)>,
    /// Where the agent is at, and its pointer, as whoever watches said last.
    work: Option<(f64, f64)>,
    pointer: Option<[Seen; 3]>,
    eye: Eye,
    last: Instant,
}

// SAFETY: the numbers of windows are good on every thread, and so are the calls that take them here.
unsafe impl Send for Stage {}

impl Stage {
    pub fn new(window: WindowId, into: usize) -> Self {
        let (root, windows, rooms, small, eye) = (list::window(window), vec![], vec![], vec![], Eye::default());
        Self { into, root, place: None, windows, rooms, small, work: None, pointer: None, eye, last: Instant::now() }
    }

    /// Another place, or none. That counts at once.
    pub fn goes(&mut self, place: Option<(Room, Room)>) {
        if self.place == place {
            return;
        }
        // Only what can be seen of it changes while it is scrolled or something lies over it.
        let size = |place: Option<(Room, Room)>| place.map(|(room, _)| (room.wide(), room.high()));
        let other = size(self.place) != size(place) && size(place).is_some();
        self.place = place;
        self.looks(other);
    }

    pub fn hears(&mut self, work: Option<(f64, f64)>, pointer: Option<[Seen; 3]>) {
        (self.work, self.pointer) = (work, pointer);
    }

    /// Something is different in the window: its size, a dialog, or where the agent is at.
    pub fn looks(&mut self, at_once: bool) {
        let Some((place, _)) = self.place else {
            self.windows.clear();
            self.small.clear();
            return;
        };
        // While it is small Windows shows it as it was before, but its place is somewhere else, and so is all that the
        // agent does. So the picture stays as it was, without the pointer.
        let small = list::is_small(self.root);
        if self.eye.rests() {
            self.last = Instant::now();
        }
        if small && !self.windows.is_empty() {
            self.eye.aims(self.all(), place, self.work, at_once || !motion::moves());
            self.small.clear();
            return self.draw();
        }
        let mut family = list::family(self.root);
        // It comes with itself first, then the others from the top.
        family[1..].reverse();
        let wanted: Vec<HWND> = self.pointer.iter().flatten().map(|seen| seen.it).filter(|_| !small).collect();
        let is = |all: &[(isize, Live)], wanted: &[HWND]| {
            all.iter().map(|(it, _)| *it).eq(wanted.iter().map(|it| it.0 as isize))
        };
        let into = self.into;
        let live = |all: &[HWND]| -> Vec<_> {
            all.iter().filter_map(|it| Some((it.0 as isize, Live::of(*it, into)?))).collect()
        };
        // What comes later lies over what was there, so with a new dialog all of them come anew. The old ones stay until
        // the new ones are placed.
        let mut before = vec![];
        if !is(&self.windows, &family) {
            before.append(&mut self.small);
            before.append(&mut self.windows);
            self.windows = live(&family);
        }
        if !is(&self.small, &wanted) {
            before.append(&mut self.small);
            self.small = live(&wanted);
        }
        self.windows.iter().for_each(|(_, live)| live.measures());
        let room = |(it, live): &(isize, Live)| match live.size().filter(|_| small) {
            Some((right, bottom)) => Room { left: 0, top: 0, right, bottom },
            None => self.room(HWND(*it as *mut _)),
        };
        self.rooms = self.windows.iter().map(room).collect();
        self.eye.aims(self.all(), place, self.work, at_once || !motion::moves());
        self.draw();
        drop(before);
    }

    /// The window with its dialogs, from its own corner.
    fn all(&self) -> Room {
        let all = |a: Room, b: &Room| Room {
            left: a.left.min(b.left),
            top: a.top.min(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.max(b.bottom),
        };
        self.rooms.iter().copied().reduce(|a, b| all(a, &b)).unwrap_or_default()
    }

    fn room(&self, it: HWND) -> Room {
        let corner = list::room(self.root);
        list::room(it).moved(-corner.left, -corner.top)
    }

    pub fn rests(&self) -> bool {
        self.eye.rests()
    }

    /// How wide the part of each window of the pointer is that is taken, and how wide that lies here.
    #[cfg(test)]
    pub fn wide(&self) -> Vec<(i32, i32)> {
        let lies = self.small.iter().filter_map(|(_, live)| live.lies.get());
        lies.map(|(from, to, _)| (from.right - from.left, to.right - to.left)).collect()
    }

    pub fn step(&mut self) {
        let now = Instant::now();
        self.eye.step(now.duration_since(self.last).as_secs_f64());
        self.last = now;
        self.draw();
    }

    fn draw(&self) {
        let Some((place, port)) = self.place else { return };
        let seen = place.cut(port);
        for ((_, live), room) in self.windows.iter().zip(&self.rooms) {
            live.lies(self.eye.sees_all(*room, place), live.size(), seen, u8::MAX);
        }
        // The pointer and its words are as large as they are, whatever the size of the window is here.
        for ((_, live), small) in self.small.iter().zip(self.pointer.iter().flatten()) {
            let (x, y) = self.eye.sees(small.at, place);
            let (wide, high) = (f64::from(small.size.0), f64::from(small.size.1));
            // Windows itself knows a new size only with its next picture, and until then longer words would be stretched.
            let at = [(x - small.tip.0).round(), (y - small.tip.1).round(), wide, high];
            live.lies(at, Some(small.size), seen, small.much);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window of Windows 11 has seven dots at its left, right and lower side in which nothing is drawn.
    #[test]
    fn a_part_of_a_window_is_counted_from_its_outermost_corner() {
        let (size, margin) = ((606, 633), (7, 0));
        let room = |left, top, right, bottom| Room { left, top, right, bottom };
        let numbers = |r: RECT| [r.left, r.top, r.right, r.bottom];
        let of = |at, seen| parts(at, seen, size, margin).map(|(from, to)| (numbers(from), numbers(to)));
        let all = [100.0, 50.0, 606.0, 633.0];
        assert_eq!(of(all, room(0, 0, 2000, 2000)), Some(([7, 0, 613, 633], [100, 50, 706, 683])), "edge to edge");
        assert_eq!(of(all, room(200, 0, 300, 100)), Some(([107, 0, 207, 50], [200, 50, 300, 100])), "a part of it");
        let half = [100.0, 50.0, 303.0, 316.5];
        assert_eq!(of(half, room(0, 0, 2000, 2000)), Some(([7, 0, 613, 633], [100, 50, 403, 367])), "smaller");
        assert_eq!(of(all, room(800, 0, 900, 100)), None);
    }
}
