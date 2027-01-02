//! What one sees at a window while an agent has it: the fine frame, the pill with the way back, and a pointer of the
//! agent's own that glides to each thing and says beside it what it does. None of it is in the way of a press, only the
//! pill hears one, and the person's own mouse is never touched.
//!
//! All of it lives on the thread that watches and goes by its clock, so it moves also while Nova's window is busy.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result};

use super::frame::{self, AWAY, Frame, GAP, Moves, Screen};
use super::list;
use super::live::Seen;
use super::looks::{self, Does, HAND_SHEET, Pill, RING_SHEET, TAG, Tag};
use super::paint::{Paper, Pen, Sheet};
use crate::Room;
use crate::line::{Act, Shared};
use crate::motion::{self, Glide, Spring, spot};

pub const PILLS: &str = "nova-windows-pill";
/// So many seconds the pointer and its words take to come and go.
const FADES: f64 = 0.16;
/// How long a press shows: the pointer goes in and out, and the ring runs.
const PRESSES: f64 = 0.36;
/// A press that comes before the pointer waits so long for it to be shown.
const LATE: Duration = Duration::from_millis(180);
/// The words go so long after the last step, when no program runs. The pointer stays.
const SAYS: Duration = Duration::from_millis(1400);
/// A question for the mouse stands where "Take back" stood. So soon after it, a press still means that.
const NEW: Duration = Duration::from_millis(500);

/// So many pictures a ring has: about one for each that the screen shows of it.
const RINGS: f64 = 26.0;
/// So many sheets are kept, for what looks the same again. One is about 20 KB.
const KEPT: usize = 40;

/// One of the small windows, and what was drawn for it.
struct Small {
    it: HWND,
    sheets: HashMap<String, Sheet>,
    /// Which of them it shows, and how much of it.
    shown: Option<(String, u8)>,
    size: (i32, i32),
    at: (i32, i32),
}

impl Small {
    fn new(class: &str, name: &str, hears: WNDPROC, through: bool) -> Option<Self> {
        let it = frame::small(&HSTRING::from(class), &HSTRING::from(name), hears, through)?;
        Some(Self { it, sheets: HashMap::new(), shown: None, size: (0, 0), at: (AWAY, AWAY) })
    }

    /// Only what has moved is moved: Windows has every program wait for a moment when one of its windows goes.
    fn goes(&mut self, at: (i32, i32), moves: &mut Moves) {
        if std::mem::replace(&mut self.at, at) != at {
            moves.push((self.it, at));
        }
    }

    fn forgets(&mut self) {
        self.sheets.clear();
        self.shown = None;
    }

    /// Draws it when it was not drawn before.
    fn draws(
        &mut self,
        paper: &Paper,
        name: &str,
        size: (f32, f32),
        scale: f64,
        draw: impl FnOnce(&Pen) -> Result<()>,
    ) {
        if self.sheets.contains_key(name) {
            return;
        }
        if self.sheets.len() >= KEPT {
            self.sheets.clear();
        }
        let dots = |points: f32| (f64::from(points) * scale).ceil() as i32;
        if let Ok(sheet) = paper.draws((dots(size.0), dots(size.1)), scale as f32, draw) {
            self.sheets.insert(name.to_owned(), sheet);
        }
    }

    /// `there`: how much of it, 0 to 1.
    fn shows(&mut self, name: &str, there: f64) {
        let there = (there * 255.0).round() as u8;
        if self.shown.as_ref().is_some_and(|(before, much)| before == name && *much == there) {
            return;
        }
        let Some(sheet) = self.sheets.get(name) else { return };
        self.size = sheet.size;
        self.shown = sheet.shows(self.it, self.at, there).is_ok().then(|| (name.to_owned(), there));
    }
}

impl Drop for Small {
    fn drop(&mut self) {
        // SAFETY: a window of this thread.
        let _ = unsafe { DestroyWindow(self.it) };
    }
}

pub struct Show {
    root: HWND,
    frame: Frame,
    pill: Small,
    says: Option<(Option<String>, Pill)>,
    over: Option<Does>,
    asked: Option<Instant>,
    /// Where it stands inside the window, when there is no room outside.
    inside: Option<(i32, i32)>,
    ring: Small,
    hand: Small,
    tag: Small,
    /// From the corner of the window, so that it goes with it.
    glide: Option<Glide>,
    act: Act,
    at: Instant,
    /// A press that waits for the pointer, and one that is shown now, and where.
    due: Option<Instant>,
    pressed: Option<(Instant, (f64, f64))>,
    /// How much of the pointer and of its words shows.
    there: Spring,
    speaks: Spring,
    last: Instant,
    /// The corner of the window, how large a point is on its screen, and whether the words have room at the right of the
    /// pointer, as they were when something was different last.
    corner: (i32, i32),
    scale: f64,
    right: bool,
    /// It can be seen on the screen.
    out: bool,
}

impl Show {
    pub fn new(root: HWND, hears: WNDPROC) -> Option<Self> {
        let through = |name| Small::new("nova-windows-hand", name, Some(frame::nothing), true);
        let (ring, hand, tag) = (through("ring")?, through("hand")?, through("tag")?);
        for it in [&ring, &hand, &tag] {
            // SAFETY: windows of this thread. Nothing is drawn on them yet.
            unsafe {
                let _ = ShowWindow(it.it, SW_SHOWNOACTIVATE);
            }
        }
        Some(Self {
            root,
            frame: Frame::new(),
            pill: Small::new(PILLS, "Nova is using this", hears, false)?,
            says: None,
            over: None,
            asked: None,
            inside: None,
            ring,
            hand,
            tag,
            glide: None,
            act: Act::default(),
            at: Instant::now(),
            due: None,
            pressed: None,
            there: Spring::fine(0.0, 0.01),
            speaks: Spring::fine(0.0, 0.01),
            last: Instant::now(),
            corner: (0, 0),
            scale: 1.0,
            right: true,
            out: false,
        })
    }

    pub fn is_pill(&self, it: HWND) -> bool {
        self.pill.it == it
    }

    /// Where the agent is at in the window, for the picture in Nova.
    pub fn work(&self) -> Option<(f64, f64)> {
        self.glide.map(|glide| (glide.x.to, glide.y.to))
    }

    /// Its small windows in the order they lie on each other, and where they are from the corner of the lent one.
    pub fn seen(&self) -> [Seen; 3] {
        let glide = self.glide.unwrap_or_default().at();
        let at = |it: &Small, (x, y): (f64, f64), tip: f64| Seen {
            it: it.it,
            at: (x, y),
            tip: (tip * self.scale, tip * self.scale),
            size: it.size,
            much: it.shown.as_ref().map_or(0, |(_, much)| *much),
        };
        let ring = self.pressed.map_or(glide, |(_, at)| at);
        let tag = Seen { tip: self.beside(), ..at(&self.tag, glide, 0.0) };
        [at(&self.ring, ring, f64::from(RING_SHEET) / 2.0), at(&self.hand, glide, f64::from(looks::TIP)), tag]
    }

    /// The words stand below the pointer at its right, or at its left when the screen ends there.
    fn beside(&self) -> (f64, f64) {
        let across = if self.right { -18.0 * self.scale } else { f64::from(self.tag.size.0) + 4.0 * self.scale };
        (across, -20.0 * self.scale)
    }

    /// The first letters take tens of milliseconds, which would be a gap in the first glide.
    pub fn warms(&mut self, paper: &Paper) {
        self.act.how = "Clicking";
        self.glide = Some(Glide::default());
        self.draws(paper);
        (self.glide, self.act) = (None, Act::default());
    }

    /// The window has moved, or there is something new on the board. `order`: somebody may lie between, too.
    pub fn follow(&mut self, paper: &Paper, shared: &Shared, screen: &Screen, order: bool) {
        let (act, asks, things, runs) = {
            let board = shared.board();
            // What the agent is at now counts more than all that is there.
            let mut things = board.rooms.clone();
            things.extend(std::iter::repeat_n(board.act.room, 50).flatten());
            (board.act.clone(), board.asks_mouse.clone(), things, board.run != 0)
        };
        let room = list::room(self.root);
        if self.scale != screen.scale {
            // The window grows with all that is in it, and the pointer stays at its thing.
            self.glide = self.glide.map(|glide| glide.grown(screen.scale / self.scale));
            self.pressed = None;
            self.scale = screen.scale;
            [&mut self.pill, &mut self.ring, &mut self.hand, &mut self.tag].into_iter().for_each(Small::forgets);
        }
        let mut moves = Moves::new();
        let out = frame::can_be_seen(self.root);
        if out {
            // SAFETY: a question about a window that may be gone.
            let whole = unsafe { IsZoomed(self.root) }.as_bool() || room == screen.whole;
            self.frame.follow(room, whole, screen, &mut moves);
            self.draw_pill(paper, asks);
            self.put_pill(room, screen.free, &things, &mut moves);
        } else if self.out {
            self.frame.windows().iter().copied().chain([self.pill.it]).for_each(frame::hide);
        }
        if list::is_small(self.root) {
            // It is nowhere now, and so are its things.
            self.act = act;
        } else {
            self.goes(act, room, runs);
        }
        let new = out && !self.out;
        self.out = out;
        self.draws(paper);
        self.corner = (room.left, room.top);
        let ends = f64::from(room.left) + self.glide.map_or(0.0, |glide| glide.x.to) + f64::from(self.tag.size.0);
        self.right = ends + 18.0 * self.scale < f64::from(screen.free.right);
        self.place(&mut moves);
        frame::go(&moves);
        if out && (order || new) {
            self.order();
        }
        self.arrived(shared);
    }

    /// Right above the window, and what one has to see above its dialogs, too.
    fn order(&self) {
        let small = [self.pill.it, self.ring.it, self.hand.it, self.tag.it];
        let top = list::highest(self.root);
        if top == self.root {
            let all: Vec<_> = self.frame.windows().iter().copied().chain(small).collect();
            return frame::above(self.root, &all);
        }
        frame::above(self.root, self.frame.windows());
        frame::above(top, &small);
    }

    fn draw_pill(&mut self, paper: &Paper, asks: Option<String>) {
        if self.says.as_ref().is_none_or(|(before, _)| *before != asks) {
            self.asked = asks.is_some().then(Instant::now);
            self.over = None;
            self.says = Pill::new(paper, asks.as_deref()).ok().map(|pill| (asks, pill));
        }
        let Some((asks, pill)) = &self.says else { return };
        let (name, over) = (format!("{asks:?} {:?}", self.over), self.over);
        self.pill.draws(paper, &name, (pill.wide, pill.high), self.scale, |pen| pill.draw(pen, over));
        self.pill.shows(&name, 1.0);
    }

    fn put_pill(&mut self, room: Room, free: Room, things: &[Room], moves: &mut Moves) {
        let gap = (GAP * self.scale).round() as i32;
        let at = frame::spot(room, self.pill.size, free, things, gap, self.inside);
        self.inside = Some(at);
        self.pill.goes(at, moves);
    }

    /// What the agent does now, for the pointer.
    fn goes(&mut self, act: Act, room: Room, runs: bool) {
        let (corner, now) = ((f64::from(room.left), f64::from(room.top)), Instant::now());
        // What begins to move now moves from now on, and not from when something moved last.
        if self.rests() {
            self.last = now;
        }
        if (act.n, act.how, &act.what) != (self.act.n, self.act.how, &self.act.what) {
            self.at = now;
        }
        if act.n != self.act.n
            && let Some(thing) = act.room
        {
            if self.due.take().is_some() {
                self.press(now);
            }
            let place = [thing.left, thing.top, thing.wide(), thing.high()].map(f64::from);
            let (x, y) = spot(place, act.writes, self.scale);
            let to = (x - corner.0, y - corner.1);
            // The first time it comes out of the pill.
            let from = self.inside.map_or(to, |(x, y)| {
                let half = 18.0 * self.scale;
                (f64::from(x) + half - corner.0, f64::from(y) + half - corner.1)
            });
            self.glide.get_or_insert_with(|| Glide::new(from)).goes(to);
            if !motion::moves() {
                self.glide = Some(Glide::new(to));
            }
            self.there.goes(1.0, FADES);
        }
        if act.presses != self.act.presses {
            self.due = Some(now);
        }
        let speaks = !act.how.is_empty() && (runs || now.duration_since(self.at) < SAYS);
        if self.glide.is_some() && self.speaks.to != f64::from(u8::from(speaks)) {
            self.speaks.goes(f64::from(u8::from(speaks)), FADES);
        }
        self.act = act;
    }

    fn press(&mut self, now: Instant) {
        if let Some(glide) = self.glide {
            self.pressed = Some((now, (glide.x.to, glide.y.to)));
        }
    }

    /// Nothing moves, so nothing has to be drawn.
    pub fn rests(&self) -> bool {
        self.glide.is_none_or(|glide| glide.rests())
            && self.pressed.is_none()
            && self.due.is_none()
            && self.there.rests()
            && self.speaks.rests()
    }

    /// One picture further.
    pub fn step(&mut self, paper: &Paper, shared: &Shared) {
        let now = Instant::now();
        let seconds = now.duration_since(self.last).as_secs_f64();
        self.last = now;
        if let Some(glide) = &mut self.glide {
            glide.step(seconds);
        }
        self.there.step(seconds);
        self.speaks.step(seconds);
        if self
            .due
            .is_some_and(|due| self.glide.is_none_or(|g| g.left() < 5.0 * self.scale) || now.duration_since(due) > LATE)
        {
            self.due = None;
            self.press(now);
        }
        if self.pressed.is_some_and(|(from, _)| now.duration_since(from).as_secs_f64() > PRESSES) {
            self.pressed = None;
        }
        self.draws(paper);
        let mut moves = Moves::new();
        self.place(&mut moves);
        frame::go(&moves);
        self.arrived(shared);
    }

    /// Whoever waits for the pointer hears that it is as good as there. The last dots of its way take as long as all before
    /// them, and it is there when the program shows what the press did.
    fn arrived(&self, shared: &Shared) {
        let near = self.glide.is_none_or(|glide| glide.left() < 28.0 * self.scale);
        if near && shared.board().there != self.act.n {
            shared.note(|board| board.there = self.act.n);
        }
    }

    fn draws(&mut self, paper: &Paper) {
        if self.glide.is_none() {
            return;
        }
        let gone = self.pressed.map(|(from, _)| (from.elapsed().as_secs_f64() / PRESSES).min(1.0));
        // In within a fifth of it, out in the rest, in tenths.
        let down = gone.map_or(0.0, |gone| if gone < 0.2 { gone / 0.2 } else { (1.0 - (gone - 0.2) / 0.5).max(0.0) });
        let down = (down * 10.0).round();
        let hand = down.to_string();
        self.hand.draws(paper, &hand, (HAND_SHEET, HAND_SHEET), self.scale, |pen| looks::hand(pen, down as f32 / 10.0));
        self.hand.shows(&hand, self.there.at);
        let step = gone.map(|gone| (gone * RINGS).round());
        let ring = step.map_or(String::new(), |step| step.to_string());
        self.ring.draws(paper, &ring, (RING_SHEET, RING_SHEET), self.scale, |pen| match step {
            Some(step) => looks::ring(pen, (step / RINGS) as f32),
            None => Ok(()),
        });
        self.ring.shows(&ring, self.there.at);
        let words = format!("{} {}", self.act.how, self.act.what);
        if !self.tag.sheets.contains_key(&words)
            && let Ok(tag) = Tag::new(paper, self.act.how, &self.act.what)
        {
            self.tag.draws(paper, &words, (tag.wide, TAG), self.scale, |pen| tag.draw(pen));
        }
        self.tag.shows(&words, self.speaks.at * self.there.at);
    }

    fn place(&mut self, moves: &mut Moves) {
        if self.glide.is_none() {
            return;
        }
        let (corner, out, seen) = (self.corner, self.out, self.seen());
        let at = |corner: i32, at: f64, tip: f64| (f64::from(corner) + at - tip).round() as i32;
        for (small, seen) in [&mut self.ring, &mut self.hand, &mut self.tag].into_iter().zip(seen) {
            let here = (at(corner.0, seen.at.0, seen.tip.0), at(corner.1, seen.at.1, seen.tip.1));
            small.goes(if out { here } else { (AWAY, AWAY) }, moves);
        }
    }

    /// The person's pointer is over the pill, or not any more. True when the pill looks different.
    pub fn hovers(&mut self, at: Option<(i32, i32)>) -> bool {
        let over = at.and_then(|at| self.under(at));
        std::mem::replace(&mut self.over, over) != over
    }

    fn under(&self, (x, y): (i32, i32)) -> Option<Does> {
        let points = |dots: i32| (f64::from(dots) / self.scale) as f32;
        self.says.as_ref()?.1.under((points(x), points(y)))
    }

    /// What a press at this place of the pill means. While nothing is asked all of it takes back.
    pub fn means(&self, at: (i32, i32)) -> Option<Does> {
        match self.asked {
            Some(asked) if asked.elapsed() > NEW => self.under(at),
            _ => Some(Does::TakeBack),
        }
    }
}

/// Whether the person wants things to move: a setting of Windows.
pub fn moves() -> bool {
    let mut on = windows::core::BOOL(1);
    // SAFETY: writes one number.
    let asked = unsafe {
        let how = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), how)
    };
    asked.is_err() || !nova_first::less_motion(!on.as_bool())
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Dwm::DwmFlush;

    use std::sync::Arc;

    use super::super::live::Stage;
    use super::*;
    use crate::{LentId, WindowId};

    fn small(name: &str) -> Small {
        Small::new("nova-windows-hand", name, Some(frame::nothing), true).unwrap()
    }

    /// Also the pointer, which was left behind at half of the way: the thing it stands at is twice as far in.
    #[test]
    fn on_a_screen_with_another_scale_all_of_it_grows_with_the_window() {
        let paper = Paper::new(None).unwrap();
        let root = small("a lent one");
        let shared = Shared::new(LentId(uuid::Uuid::now_v7()), WindowId(1), Arc::new(|_, _| ()));
        let mut show = Show::new(root.it, Some(frame::nothing)).unwrap();
        let mut on = |scale: i32, n: Option<u64>| {
            let (left, top) = (AWAY, 200 * scale);
            let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            // SAFETY: a window of this test.
            unsafe { SetWindowPos(root.it, None, left, top, 400 * scale, 300 * scale, how).unwrap() };
            if let Some(n) = n {
                let thing = Room { left: left + 40, top: top + 60, right: left + 100, bottom: top + 80 };
                shared.acts(|act| {
                    *act = Act { n, room: Some(thing), how: "Clicking", what: "Save".into(), ..act.clone() }
                });
            }
            let whole = Room { left: AWAY - 500, top: 0, right: AWAY + 3000, bottom: 2000 };
            show.follow(&paper, &shared, &Screen { whole, free: whole, scale: scale.into() }, true);
            while !show.rests() {
                show.step(&paper, &shared);
            }
            let hand = (show.hand.at.0 - left, show.hand.at.1 - top);
            (
                show.pill.size,
                top - show.pill.at.1,
                show.hand.size,
                hand,
                show.tag.size.1,
                list::plain_room(show.frame.windows()[2]).wide(),
            )
        };
        let (pill, above, hand, at, tag, frame) = on(1, Some(1));
        let twice = |(a, b): (i32, i32)| (a * 2, b * 2);
        let near = |(a, b): (i32, i32), (c, d): (i32, i32)| (a - c).abs() <= 1 && (b - d).abs() <= 1;
        let large = on(2, None);
        assert!(near(large.0, twice(pill)), "the pill: {:?}, and {pill:?} before", large.0);
        assert!(near(large.3, twice(at)), "where the pointer is in the window: {:?}, and {at:?} before", large.3);
        assert_eq!((large.1, large.2, large.4, large.5), (above * 2, twice(hand), tag * 2, frame * 2));
        assert_eq!(on(1, None), (pill, above, hand, at, tag, frame), "and back");
    }

    /// Windows knows the new size of a window only with its next picture. Until then the words in Nova were stretched or
    /// cut.
    #[test]
    fn words_that_get_longer_are_whole_in_nova_at_once() {
        let paper = Paper::new(None).unwrap();
        let (into, root) = (small("a place"), small("a lent one"));
        let mut all = [small("ring"), small("hand"), small("tag")];
        let mut stage = Stage::new(WindowId(root.it.0 as usize), into.it.0 as usize);
        let place = Room { left: 0, top: 0, right: 900, bottom: 600 };
        for wide in [60, 300, 120] {
            for it in &mut all {
                it.draws(&paper, &wide.to_string(), (wide as f32, 24.0), 1.0, |_| Ok(()));
                it.shows(&wide.to_string(), 1.0);
            }
            let seen = |it: &Small| Seen { it: it.it, at: (0.0, 0.0), tip: (0.0, 0.0), size: it.size, much: 255 };
            stage.hears(None, Some([&all[0], &all[1], &all[2]].map(seen)));
            stage.goes(Some((place, place)));
            stage.looks(false);
            assert_eq!(stage.wide(), [(wide, wide); 3], "all that is drawn, as large as it is");
            // SAFETY: waits for the next picture of the screen.
            let _ = unsafe { DwmFlush() };
        }
    }
}
