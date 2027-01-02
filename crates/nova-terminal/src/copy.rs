//! What a window has of a terminal, and what it says to the host. It asks again after every break by itself, and keeps
//! what was typed until the host has it, or until that took too long: see [`Copy::time`].

use nova_model::{
    Ms, RunId,
    terminal::{Cursor, Frame, Ink, Line, Modes, Size, Spot, TerminalDown, TerminalUp},
};
use std::{
    collections::{BTreeMap, VecDeque},
    ops::Range,
    sync::Arc,
};
use uuid::Uuid;

/// The most that is typed in one message. Small, because a line that keeps breaking carries whole messages only: a long
/// paste in one piece would begin again each time and never arrive.
const PART: usize = 2 << 10;
/// So long, in milliseconds, what was typed waits for a line, and before there is a shell for that.
const SOON: Ms = 5_000;
const SHELL: Ms = 30_000;
/// Rows of history that are asked for at once, and how many a window keeps.
const PAGE: u32 = 400;
const ROWS: usize = 6_000;

/// Where the words are that were looked for, the newest first.
pub struct Found {
    pub text: String,
    pub places: Vec<(u64, u16, u16)>,
    pub more: bool,
}

#[derive(Default)]
pub struct Copy {
    size: Size,
    front: bool,
    pen: Uuid,
    /// Typed and not yet with the host. The first of them is byte `at`.
    typed: VecDeque<u8>,
    at: u64,
    /// What time it is on the wall, for a computer that slept too. It stands still for who never says it.
    clock: Ms,
    /// Another computer: its line can be dead before anybody knows.
    far: bool,
    /// When the first of `typed` was typed, or the host last took some of it.
    since: Ms,
    /// Since when the line is broken.
    gone: Option<Ms>,
    /// All of `typed` was said on this line.
    sent: bool,
    /// What waited was dropped. This is where it ended, and until the next whole screen nothing is taken.
    gap: Option<u64>,
    /// A person typed some of `typed`, not only the mouse or the window itself.
    words: bool,
    /// What a person typed was dropped, or not taken.
    dropped: bool,
    refused: bool,
    /// The screen as the host said it last, without the rows.
    pub now: Option<Frame>,
    rows: BTreeMap<u64, Arc<Line>>,
    asked: Option<Spot>,
    /// Goes up with each change of what there is to see.
    pub version: u64,
    /// Where a place that was asked for by line is, once that is known.
    pub landed: Option<(Spot, u64)>,
    pub found: Option<Found>,
}

impl Copy {
    /// `pen` is by chance: nobody else types with it.
    pub fn new(size: Size, front: bool, pen: Uuid) -> Self {
        Self { size, front, pen, ..Self::default() }
    }

    /// First, and after each break. The host then sends the whole screen.
    pub fn open(&mut self) -> TerminalUp {
        self.asked = None;
        // A line can break before it said what arrived. Without asking, a long paste would begin again each time.
        let pen = (!self.typed.is_empty() || self.gap.is_some()).then_some(self.pen);
        TerminalUp::Open { size: self.size, front: self.front, pen }
    }

    pub fn resize(&mut self, size: Size, front: bool) -> Option<TerminalUp> {
        if (self.size, self.front) == (size, front) {
            return None;
        }
        (self.size, self.front) = (size, front);
        Some(TerminalUp::Size { size, front })
    }

    fn run(&self) -> Option<RunId> {
        self.now.as_ref().filter(|now| now.ended.is_none()).map(|now| now.run)
    }

    /// What time it is, before anything else is asked of it. What was typed goes only while the line stands or is back within
    /// a few seconds. After that it is dropped, and so is what is typed until the line is back.
    pub fn time(&mut self, clock: Ms, far: bool) {
        (self.clock, self.far) = (clock, far);
        if self.late() && !self.sent && !self.typed.is_empty() {
            self.gap = Some(self.at + self.typed.len() as u64);
            self.dropped |= std::mem::take(&mut self.words);
            self.typed.clear();
        }
    }

    /// The line broke then.
    pub fn breaks(&mut self, at: Ms) {
        self.gone.get_or_insert(at);
        self.sent = false;
    }

    /// The line is there again. What still waits goes with the next whole screen.
    pub fn returns(&mut self) {
        (self.gone, self.sent) = (None, false);
    }

    fn late(&self) -> bool {
        let over = |since: Ms, most: Ms| (self.clock - since).abs() > most;
        let most = if self.run().is_some() { SOON } else { SHELL };
        self.gone.is_some_and(|at| over(at, SOON))
            || !self.typed.is_empty() && (self.far || !self.sent) && over(self.since, most)
    }

    /// When `time` has to be said at the latest, so that a person hears of it.
    pub fn due(&self) -> Option<Ms> {
        if self.typed.is_empty() || self.sent {
            return None;
        }
        let typed = self.since + if self.run().is_some() { SOON } else { SHELL };
        Some(self.gone.map_or(typed, |at| typed.min(at + SOON)) + 1)
    }

    /// What a person typed did not go there, and nothing that they typed since did.
    pub fn lost(&self) -> bool {
        self.dropped || self.refused
    }

    /// A person typed something that was never taken here.
    pub fn loses(&mut self) {
        self.refused = true;
    }

    /// What a person typed or pasted.
    pub fn types(&mut self, bytes: &[u8]) -> Vec<TerminalUp> {
        let takes = self.takes();
        let ended = self.now.as_ref().is_some_and(|now| now.ended.is_some());
        if takes && !ended {
            (self.words, self.dropped, self.refused) = (true, false, false);
        }
        self.refused |= !takes && !ended;
        self.write(bytes)
    }

    /// What is typed now goes there, or waits for a line that is soon back.
    pub fn takes(&self) -> bool {
        self.gap.is_none() && !self.late()
    }

    /// What the keyboard made. Before the shell is there it waits for it; one that has ended takes nothing.
    pub fn write(&mut self, bytes: &[u8]) -> Vec<TerminalUp> {
        if self.now.as_ref().is_some_and(|now| now.ended.is_some()) || !self.takes() {
            return vec![];
        }
        let from = self.typed.len();
        if from == 0 {
            self.since = self.clock;
        }
        self.typed.extend(bytes);
        if self.sent { self.say(from) } else { vec![] }
    }

    /// What is typed from there on.
    fn say(&self, from: usize) -> Vec<TerminalUp> {
        let Some(run) = self.run() else { return vec![] };
        let bytes: Vec<u8> = self.typed.range(from..).copied().collect();
        let part = |(i, part): (usize, &[u8])| {
            let at = self.at + (from + i * PART) as u64;
            TerminalUp::Type { pen: self.pen, run, at, bytes: part.to_vec() }
        };
        bytes.chunks(PART).enumerate().map(part).collect()
    }

    /// A new shell, when this one has ended.
    pub fn again(&self) -> Option<TerminalUp> {
        let now = self.now.as_ref().filter(|now| now.ended.is_some())?;
        Some(TerminalUp::Again { after: now.run })
    }

    pub fn hear(&mut self, down: TerminalDown) -> Vec<TerminalUp> {
        match down {
            TerminalDown::Frame(frame) => self.frame(*frame),
            TerminalDown::Typed { run, at } => {
                if self.gap.is_some_and(|end| at >= end) {
                    // Only the answer was lost with the line.
                    self.dropped = false;
                } else if self.gap.is_none() && self.run() == Some(run) && at > self.at {
                    let had = ((at - self.at) as usize).min(self.typed.len());
                    self.typed.drain(..had);
                    (self.at, self.since) = (at, self.clock);
                    self.words &= !self.typed.is_empty();
                }
                vec![]
            }
            TerminalDown::Past { asked, era, rows } => {
                if self.asked == Some(asked) {
                    self.asked = None;
                }
                let Some(now) = self.now.as_ref().filter(|now| now.era == era) else { return vec![] };
                if let (Spot::Line { .. }, Some(first)) = (asked, rows.first()) {
                    self.landed = Some((asked, first.n));
                }
                // The screen itself comes only with frames.
                self.rows.extend(rows.into_iter().filter(|r| r.n < now.top).map(|r| (r.n, Arc::new(r))));
                self.version += 1;
                vec![]
            }
            TerminalDown::Found { text, era, places, more } => {
                if self.now.as_ref().is_some_and(|now| now.era == era) {
                    self.found = Some(Found { text, places, more });
                    self.version += 1;
                }
                vec![]
            }
            TerminalDown::Copy { .. } => vec![],
        }
    }

    fn frame(&mut self, mut frame: Frame) -> Vec<TerminalUp> {
        let seen = TerminalUp::Seen { n: frame.n };
        let before = self.now.as_ref().map(|now| (now.run, now.top));
        if frame.anew {
            // What was history has the same numbers and words still, so whoever comes back to it reads on.
            let same = self.now.as_ref().filter(|now| now.era == frame.era).map(|now| now.top);
            self.rows.retain(|n, _| same.is_some_and(|top| *n < top));
            self.found.take_if(|_| same.is_none());
            self.asked = None;
        } else if let Some((_, top)) = before
            && top < frame.from
        {
            // They passed by unseen and may not be what they were.
            let unseen: Vec<u64> = self.rows.range(top..frame.from).map(|(n, _)| *n).collect();
            unseen.iter().for_each(|n| _ = self.rows.remove(n));
        }
        self.rows.extend(std::mem::take(&mut frame.rows).into_iter().map(|r| (r.n, Arc::new(r))));
        let (first, end) = (frame.first, frame.top + u64::from(frame.size.rows));
        while self.rows.first_key_value().is_some_and(|(n, _)| *n < first) {
            self.rows.pop_first();
        }
        while self.rows.last_key_value().is_some_and(|(n, _)| *n >= end) {
            self.rows.pop_last();
        }
        let ended = frame.ended.is_some();
        let new = before.is_none_or(|(run, _)| run != frame.run);
        if ended || new && before.is_some() {
            // That was for the shell before.
            self.typed.clear();
            self.words = false;
        }
        if new {
            self.at = 0;
        }
        let first_words = before.is_none() && !ended;
        let anew = frame.anew;
        if (anew || before.is_none()) && self.gone.is_none() {
            self.sent = true;
            if self.gap.take().is_some() {
                // Nobody knows how much of it the host has. With another pen both count from nothing.
                (self.pen, self.at) = (Uuid::now_v7(), 0);
            }
        }
        self.now = Some(frame);
        self.version += 1;
        let mut ups = vec![seen];
        if self.sent && first_words || anew && self.sent && !ended && !self.typed.is_empty() {
            // After a break the host may miss some of it. It leaves out what it has.
            self.since = self.clock;
            ups.extend(self.say(0));
        }
        ups
    }

    /// The same one as long as nothing in it changed.
    pub fn row(&self, n: u64) -> Option<&Arc<Line>> {
        self.rows.get(&n)
    }

    /// Asks for the first of these rows of history that is not there, if it is not already on its way.
    pub fn want(&mut self, rows: Range<u64>) -> Option<TerminalUp> {
        let now = self.now.as_ref()?;
        let mut range = rows.start.max(now.first)..rows.end.min(now.top);
        if self.asked.is_some() {
            return None;
        }
        let missing = range.find(|n| !self.rows.contains_key(n))?;
        // Further up than asked: that is where the person is going.
        let from = missing.saturating_sub(u64::from(PAGE) / 2).max(now.first);
        self.trim(missing);
        let from = Spot::Row { era: self.now.as_ref()?.era, n: from };
        self.asked = Some(from);
        Some(TerminalUp::Past { from, count: PAGE })
    }

    /// Asks where a line is now.
    pub fn land(&mut self, line: u64, col: u32) -> TerminalUp {
        let from = Spot::Line { line, col };
        self.asked = Some(from);
        TerminalUp::Past { from, count: PAGE / 2 }
    }

    /// Nobody looks at it, and `at` is the first row that they come back to. The host has all the others.
    pub fn rests(&mut self, at: u64) {
        let Some(now) = &self.now else { return };
        let end = at + u64::from(now.size.rows);
        self.rows.retain(|n, _| *n >= now.top || (at..=end).contains(n));
    }

    /// Forgets rows that are far from here, where the person reads.
    pub fn trim(&mut self, near: u64) {
        let Some(top) = self.now.as_ref().map(|now| now.top) else { return };
        while self.rows.len() > ROWS {
            let (Some(first), Some(last)) = (self.rows.keys().next(), self.rows.range(..top).next_back()) else {
                return;
            };
            let far = if near.abs_diff(*first) > near.abs_diff(*last.0) { *first } else { *last.0 };
            if far >= top || far == near {
                return;
            }
            self.rows.remove(&far);
        }
    }

    pub fn modes(&self) -> Modes {
        self.now.as_ref().map(|now| now.modes).unwrap_or_default()
    }

    pub fn cursor(&self) -> Option<Cursor> {
        self.now.as_ref()?.cursor
    }

    pub fn inks(&self) -> [Ink; 3] {
        self.now.as_ref().map(|now| now.inks).unwrap_or_default()
    }
}
