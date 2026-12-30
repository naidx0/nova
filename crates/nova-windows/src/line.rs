//! Between the thread an agent's program runs on and the one that watches for the person.
//!
//! What both know stands on one board per lent window. Whoever ends a program, a press of the person, the time, the end
//! of the window, answers the agent at once, also when the program's thread is stuck in a program that hangs. That thread
//! finds out before its next step, because every step asks `over` first.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use crate::reach::Picture;
use crate::words::Numbers;
use crate::{Answer, End, Holder, LentId, News, Room, WindowId};

pub type Hear = Arc<dyn Fn(LentId, News) + Send + Sync>;
pub type Done = Box<dyn FnOnce(Answer) + Send>;

/// What the agent is at, for its pointer to show.
#[derive(Clone, Debug, Default)]
pub struct Act {
    /// Counts up each time the pointer is sent somewhere.
    pub n: u64,
    /// The thing on the screen. The pointer stays where it is when there is none.
    pub room: Option<Room>,
    /// It is a field, and what stands in it is what one wants to read.
    pub writes: bool,
    /// Two or three words: "Presses", "Save".
    pub how: &'static str,
    pub what: String,
    /// Counts up with each press.
    pub presses: u64,
}

/// How long the work may wait for what is shown of it. One sees more when the pointer is there before the press, but an
/// agent that is fast stays fast: then the pointer comes a moment after.
#[derive(Default)]
pub struct Pace {
    from: Option<Instant>,
    spent: Duration,
}

impl Pace {
    pub fn begins() -> Self {
        Self { from: Some(Instant::now()), spent: Duration::ZERO }
    }

    /// So much each program may wait, and this part of the time that it takes by itself.
    const ONCE: Duration = Duration::from_millis(130);
    const PART: f64 = 0.03;
    /// Less is not worth it: nobody sees it, and each wait ends a little late.
    const LEAST: Duration = Duration::from_millis(20);

    fn left(&self) -> Duration {
        // It did not begin: nothing moves here, so nothing is waited for.
        let Some(from) = self.from else { return Duration::ZERO };
        let took = from.elapsed().saturating_sub(self.spent);
        let left = (Self::ONCE + took.mul_f64(Self::PART)).saturating_sub(self.spent);
        if left < Self::LEAST { Duration::ZERO } else { left }
    }
}

#[derive(Default)]
pub struct Board {
    /// The program that runs now; 0 is none. Nothing an older one still wants is done.
    pub run: u64,
    pub holder: Holder,
    pub until: Option<Instant>,
    pub done: Option<Done>,
    pub numbers: Numbers,
    /// What was a password once stays hidden, also when the window shows it later.
    pub hidden: HashSet<Vec<i32>>,
    /// What the running program said, and what happened meanwhile.
    pub lines: Vec<String>,
    pub pictures: Vec<String>,
    pub seen: Option<String>,
    pub did: nova_program::Did,
    /// The last press that a page said it got, counted as in `act`.
    #[cfg(windows)]
    pub heard: u64,
    /// Pages that gave no language on the first look. Later looks need not wait for it.
    #[cfg(windows)]
    pub mute: HashSet<Vec<i32>>,
    /// The last one, and the part of the window it was asked for, counted from the window's corner.
    pub picture: Option<(Picture, Option<Room>)>,
    /// What cannot be taken back waits here for three seconds: nobody chose this window by hand.
    pub warns: bool,
    /// What it asks the person's mouse for now, and what they said to it.
    pub asks_mouse: Option<String>,
    pub mouse: Option<bool>,
    pub act: Act,
    /// The last place that the pointer has come to.
    pub there: u64,
    pub pace: Pace,
    /// Where the things in the window were at the last look.
    pub rooms: Vec<Room>,
}

pub struct Shared {
    pub id: LentId,
    pub window: WindowId,
    hear: Hear,
    board: Mutex<Board>,
    bell: Condvar,
    /// A step of ours is under way, so what comes to the front now is not the person's doing.
    stepping: AtomicBool,
    mouse: AtomicU8,
    /// Tells whoever draws that there is something new on the board.
    pub followed: AtomicBool,
    pub stir: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

const FREE: u8 = 0;
const OURS: u8 = 1;
const GIVEN_UP: u8 = 2;

impl Shared {
    pub fn new(id: LentId, window: WindowId, hear: Hear) -> Self {
        Self {
            id,
            window,
            hear,
            board: Mutex::default(),
            bell: Condvar::new(),
            stepping: AtomicBool::new(false),
            followed: AtomicBool::new(false),
            mouse: AtomicU8::new(FREE),
            stir: OnceLock::new(),
        }
    }

    pub fn board(&self) -> MutexGuard<'_, Board> {
        // Nothing panics while it holds this, and if it did the plain values in there would still be whole.
        self.board.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes on the board and rings.
    pub fn note<T>(&self, write: impl FnOnce(&mut Board) -> T) -> T {
        let result = write(&mut self.board());
        self.bell.notify_all();
        result
    }

    /// Changes what the pointer shows, and returns how often it was sent somewhere.
    pub fn acts(&self, change: impl FnOnce(&mut Act)) -> u64 {
        let n = {
            let act = &mut self.board().act;
            change(act);
            act.n
        };
        self.stirs();
        n
    }

    fn stirs(&self) {
        if let Some(stir) = self.stir.get() {
            stir();
        }
    }

    pub fn step(&self, on: bool) {
        self.stepping.store(on, SeqCst);
    }

    pub fn is_stepping(&self) -> bool {
        self.stepping.load(SeqCst)
    }

    /// The person's mouse is ours for one press, or theirs again.
    pub fn use_mouse(&self, on: bool) {
        self.mouse.store(if on { OURS } else { FREE }, SeqCst);
    }

    pub fn has_mouse(&self) -> bool {
        self.mouse.load(SeqCst) == OURS
    }

    /// They moved it: then it is theirs at once.
    pub fn person_moved(&self) {
        let _ = self.mouse.compare_exchange(OURS, GIVEN_UP, SeqCst, SeqCst);
    }

    pub fn tell(&self, news: News) {
        (self.hear)(self.id, news);
    }

    /// Ends the running program and answers for it. The first to say so is the one that counts.
    pub fn finish(&self, run: u64, end: End, words: &str) -> bool {
        let (done, answer) = {
            let mut board = self.board();
            if board.run != run || run == 0 {
                return false;
            }
            board.run = 0;
            board.until = None;
            (board.mouse, board.asks_mouse) = (None, None);
            let mut lines = std::mem::take(&mut board.lines);
            if !words.is_empty() {
                lines.push(words.into());
            }
            let did = std::mem::take(&mut board.did);
            lines.extend(did.words().filter(|_| end != End::Done));
            let answer = Answer {
                end,
                text: lines.join("\n"),
                pictures: std::mem::take(&mut board.pictures),
                seen: board.seen.take(),
            };
            (board.done.take(), answer)
        };
        self.bell.notify_all();
        if let Some(done) = done {
            done(answer);
        }
        true
    }

    /// Now and then, also when its program hangs: ends it when its time is over.
    pub fn beats(&self) {
        let late = |board: &Board| board.until.filter(|until| Instant::now() >= *until).map(|_| board.run);
        let late = late(&self.board());
        late.into_iter().for_each(|run| _ = self.finish(run, End::TimeOver, said(End::TimeOver)));
    }

    /// Hands the window to somebody else, and ends what runs in it. True when that changed something.
    pub fn hold(&self, holder: Holder, end: End) -> bool {
        let (before, run) = self.note(|b| (std::mem::replace(&mut b.holder, holder), b.run));
        if !matches!(holder, Holder::Agent(_)) {
            self.finish(run, end, said(end));
        }
        if before != holder {
            self.stirs();
            self.tell(News::Held(holder));
        }
        before != holder
    }
}

/// What the agent hears.
pub fn said(end: End) -> &'static str {
    match end {
        End::Done | End::Failed => "",
        End::TimeOver => "Stopped here: the time was over.",
        End::Taken => "Stopped here: the person took the window. Wait until they give it back, then look again.",
        End::YourTurn => {
            "Stopped here: the person was asked to go on. Wait until they give the window back, then look again."
        }
        End::Cut => "Stopped here.",
        End::Locked => "Stopped here: the screen is locked. Go on when the person is back.",
        End::Gone => "Stopped here: the window is closed.",
    }
}

pub use nova_program::No;

pub type Step<T> = Result<T, No>;

/// A running program's end of the line.
#[derive(Clone)]
pub struct Line {
    pub shared: Arc<Shared>,
    pub run: u64,
}

impl Line {
    /// Nothing this program does counts any more. Cheap enough to ask all the time.
    pub fn over(&self) -> bool {
        is_over(&self.shared.board(), self.run)
    }

    /// To be asked right before everything that changes something.
    pub fn go(&self) -> Step<()> {
        if self.over() { Err(No::Over) } else { Ok(()) }
    }

    /// Sleeps until `look` finds something on the board. `None` when `most` has passed.
    pub fn wait<T>(&self, most: Duration, mut look: impl FnMut(&mut Board) -> Option<T>) -> Step<Option<T>> {
        let until = Instant::now() + most;
        let mut board = self.shared.board();
        loop {
            if is_over(&board, self.run) {
                return Err(No::Over);
            }
            if let Some(found) = look(&mut board) {
                return Ok(Some(found));
            }
            let left = board.until.map_or(until, |u| until.min(u)).saturating_duration_since(Instant::now());
            if left.is_zero() {
                return if is_over(&board, self.run) { Err(No::Over) } else { Ok(None) };
            }
            board = self.shared.bell.wait_timeout(board, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Waits until the pointer is where it was sent, or for as long as the work may be held up.
    pub fn arrives(&self, n: u64) -> Step<()> {
        // Nobody shows it.
        if self.shared.stir.get().is_none() {
            return Ok(());
        }
        let most = self.shared.board().pace.left();
        if most.is_zero() {
            return Ok(());
        }
        let from = Instant::now();
        self.wait(most, |board| (board.there >= n).then_some(()))?;
        self.shared.board().pace.spent += from.elapsed();
        Ok(())
    }

    /// Types so that one sees it: `put` gets the words piece by piece, each with all until there, as fast as the clock
    /// wants it, and the pointer says what stands there by now. Nothing of a password is ever shown.
    pub fn types(&self, words: &str, secret: bool, mut put: impl FnMut(&str, &str) -> Step<()>) -> Step<()> {
        const LETTER: Duration = Duration::from_millis(28);
        const MOST: Duration = Duration::from_millis(420);
        const PICTURE: Duration = Duration::from_millis(14);
        // The two signs at the end of a line stay together.
        let ends = |at: usize| !(words[..at].ends_with('\r') && words[at..].starts_with('\n'));
        let ends: Vec<usize> = words.char_indices().map(|(at, c)| at + c.len_utf8()).filter(|at| ends(*at)).collect();
        // Half of what is left, so that something stays for the steps after it.
        let time = (LETTER * ends.len().min(1000) as u32).min(MOST).min(self.shared.board().pace.left() / 2);
        let (from, mut done) = (Instant::now(), 0);
        loop {
            let gone = if time.is_zero() { 1.0 } else { (from.elapsed().as_secs_f64() / time.as_secs_f64()).min(1.0) };
            let upto = ends.get((ends.len() as f64 * gone) as usize).copied().filter(|_| gone < 1.0);
            let upto = upto.unwrap_or(words.len());
            if upto > done || words.is_empty() {
                self.go()?;
                put(&words[done..upto], &words[..upto])?;
                done = upto;
                let shown = if secret {
                    "\u{2022}".repeat(words[..upto].chars().count().min(12))
                } else {
                    tail(&words[..upto])
                };
                self.shared.acts(|act| act.what = shown);
            }
            if done == words.len() {
                if !time.is_zero() {
                    self.shared.board().pace.spent += from.elapsed();
                }
                return Ok(());
            }
            self.pause(PICTURE)?;
        }
    }

    /// Whether all of it stands there now. A page that is busy takes it later: as long as the old words are there, or the first
    /// of the new ones, they are on their way.
    pub fn stands(&self, old: &str, all: &str, look: impl Fn() -> String) -> Step<()> {
        const LATE: Duration = Duration::from_secs(3);
        let plain = |s: &str| s.replace("\r\n", "\n").replace('\r', "\n").trim_end().to_owned();
        let (old, all, until) = (plain(old), plain(all), Instant::now() + LATE);
        loop {
            let now = plain(&look());
            if now == all {
                return Ok(());
            }
            if now != old && !all.starts_with(&now) || Instant::now() >= until {
                return Err(crate::words::other_words(&now));
            }
            self.pause(Duration::from_millis(30))?;
        }
    }

    pub fn pause(&self, time: Duration) -> Step<()> {
        self.wait(time, |_| None::<()>).map(|_| ())
    }

    /// Writes on the board what belongs into its answer. When that has gone out, what stands there is the next one's.
    pub fn note(&self, write: impl FnOnce(&mut Board)) {
        self.shared.note(|board| {
            if board.run == self.run {
                write(board);
            }
        });
    }

    pub fn say(&self, words: String) {
        self.note(|board| board.lines.push(words));
    }
}

/// The end of what is typed, which is where one looks.
fn tail(words: &str) -> String {
    const SHOWN: usize = 28;
    let all: Vec<char> = words.trim_end().rsplit('\n').next().unwrap_or_default().chars().collect();
    let cut = if all.len() > SHOWN { "\u{2026}" } else { "" };
    format!("{cut}{}", all[all.len().saturating_sub(SHOWN)..].iter().collect::<String>())
}

fn is_over(board: &Board, run: u64) -> bool {
    board.run != run || board.until.is_some_and(|until| Instant::now() >= until)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rest until fifteen in a hundred is for the drawing itself, which `numbers` measures.
    #[test]
    fn a_program_is_held_up_by_less_than_a_tenth_and_a_short_one_by_a_moment() {
        let held = |ms: u64| {
            let took = Duration::from_millis(ms);
            let mut spent = Duration::ZERO;
            // It asks at each step, and waits for all that it may.
            for step in 1..=20 {
                let from = Instant::now().checked_sub(took * step / 20 + spent);
                spent += Pace { from, spent }.left();
            }
            spent.as_secs_f64() / took.as_secs_f64()
        };
        assert!((0.04..0.09).contains(&held(3_000)), "twenty steps: {}", held(3_000));
        assert!(held(30_000) < 0.04, "a long one: {}", held(30_000));
        let one = Pace { from: Some(Instant::now()), spent: Duration::ZERO }.left();
        assert!((110..160).contains(&one.as_millis()), "one step is seen: {one:?}");
        assert_eq!(Pace::default().left(), Duration::ZERO, "nothing moves here");
    }

    /// Between its last question and its word somebody ends it, and the next program begins. The word would stand in the
    /// answer of that one.
    #[test]
    fn a_program_that_is_over_says_nothing_more() {
        let shared = Arc::new(Shared::new(LentId(crate::Uuid::now_v7()), WindowId(1), Arc::new(|_, _| {})));
        let line = |run| Line { shared: shared.clone(), run };
        let (first, second) = (line(1), line(2));
        shared.note(|b| b.run = 1);
        assert!(first.go().is_ok());
        assert!(shared.finish(1, End::Taken, ""));
        first.say("pressed".into());
        assert_eq!(shared.board().lines, Vec::<String>::new(), "nothing after its answer");
        shared.note(|b| b.run = 2);
        first.say("pressed".into());
        second.say("mine".into());
        assert_eq!(shared.board().lines, ["mine"], "nothing in that of the next one");
    }
}
