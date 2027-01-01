//! The graphics card went away: a new driver, or a laptop that changes from one card to the other. The kit draws nothing
//! more in this program then, so Nova opens itself again. Its engine is a program of its own and works on meanwhile.

use std::cell::RefCell;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use stencil_ui::gfx::{GpuInfo, RenderOptions};
use stencil_window::GpuPolicy;
use stencil_window::system::{MessageBox, MessageKind};

use crate::nova::Nova;
use crate::over;

/// When it goes away again so soon, Nova on Windows waits for as long before it opens itself once more: a session that changes
/// between Remote Desktop and the screen can take it twice. The third time in a row a person decides, or it would go on for
/// ever. On a Mac they decide at once.
const SOON: Duration = Duration::from_secs(10);
/// Whoever opened Nova again by hand sees it go away once more within this time as the same trouble.
const MINUTE: Duration = Duration::from_secs(60);

/// The part of one window: what it asks of the card, and that it says when it is gone.
pub struct Lost {
    /// Pictures a second at the most, see `Rate::most`.
    pub most: Option<u32>,
    /// No graphics card draws it, the processor does. A blur is slow there.
    pub software: bool,
}

impl Default for Lost {
    fn default() -> Self {
        // The time runs from the first window of the program.
        CARD.with_borrow(|_| ());
        Self { most: None, software: false }
    }
}

impl GpuPolicy for Lost {
    fn opened(&mut self, card: &GpuInfo) {
        self.software = card.software;
        crate::ribbon::drawn_by(card);
    }

    fn lost(&mut self, _: &GpuInfo, _: Option<&str>) {
        CARD.with_borrow_mut(|it| it.lost(Instant::now()));
    }

    fn render_options(&mut self) -> RenderOptions {
        RenderOptions { max_fps: self.most, fragment_retain_age: KEPT, ..RenderOptions::default() }
    }
}

/// So long the card keeps what is not drawn any more, as it does with its free room. The kit says half a minute, for the panes of a
/// tab that one comes back to. Here they go with their tab, and what stayed were the tab and the row of each session that had
/// worked: a light makes a layer of what it goes over.
const KEPT: Duration = Duration::from_secs(5);

thread_local! {
    static CARD: RefCell<Card> = RefCell::new(Card::new(cfg!(windows), BEFORE.load(Relaxed), BY_HAND.load(Relaxed)));
}

/// What the program does when the card is gone, whichever of its windows are still there. It knows them by their numbers, the
/// one that was in front last at the end.
struct Card {
    /// Whether it waits before it opens itself a second time.
    waits: bool,
    since: Instant,
    /// So many went away one soon after the other, and this Nova opened because of the last.
    before: u32,
    by_hand: bool,
    stage: Stage,
    /// The window in which the question stands.
    asks: Option<u32>,
    /// Every window heard that the card is gone. One that is hidden notices nothing by itself.
    told: bool,
}

/// With how many it is in a row by now.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Here,
    Opens(u32),
    Waits(Instant, u32),
    Asks(u32),
    /// All windows close, and a new Nova may come.
    Ends,
}

/// What a window has to do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// A new Nova opens, with so many in a row.
    Opens(u32),
    /// The question of the system, and whether Nova opens by itself when nobody answers.
    Asks(bool),
}

impl Card {
    fn new(waits: bool, before: u32, by_hand: bool) -> Self {
        Self { waits, since: Instant::now(), before, by_hand, stage: Stage::Here, asks: None, told: false }
    }

    /// All windows lose it at once, and each of them says so.
    fn lost(&mut self, now: Instant) {
        if self.stage != Stage::Here {
            return;
        }
        let again = now - self.since < if self.by_hand { MINUTE } else { SOON };
        self.stage = match self.before + 1 {
            _ if !again => Stage::Opens(1),
            row if self.waits && self.before < MOST => Stage::Waits(now + SOON, row),
            row => Stage::Asks(row),
        };
    }

    /// Each window asks this with each picture and each word. Who acts is chosen now, of those that are there now.
    fn turn(&mut self, me: u32, there: &[u32], now: Instant) -> Option<Turn> {
        if !there.contains(&me) {
            return None;
        }
        self.asks = self.asks.filter(|it| there.contains(it));
        match self.stage {
            Stage::Here | Stage::Ends => return None,
            Stage::Opens(row) => {
                self.stage = Stage::Ends;
                return Some(Turn::Opens(row));
            }
            // The question goes with the window in which it stands.
            Stage::Waits(until, row) if now >= until => {
                return self.asks.is_none_or(|it| it == me).then(|| {
                    self.stage = Stage::Ends;
                    Turn::Opens(row)
                });
            }
            Stage::Waits(..) | Stage::Asks(_) => {}
        }
        // A window whose card is gone draws no line any more, so the system says it.
        (self.asks.is_none() && there.last() == Some(&me)).then(|| {
            self.asks = Some(me);
            Turn::Asks(matches!(self.stage, Stage::Waits(..)))
        })
    }

    /// Nova opens again because a person wants it, with so many in a row. None when it opens already.
    fn by_hand(&mut self) -> Option<u32> {
        match std::mem::replace(&mut self.stage, Stage::Ends) {
            Stage::Waits(_, row) | Stage::Asks(row) => Some(row),
            _ => None,
        }
    }
}

/// What this window does because the card is gone.
pub fn turn(nova: &Nova, now: Instant) -> Option<Turn> {
    if !is_gone() {
        return None;
    }
    if CARD.with_borrow_mut(|it| !std::mem::replace(&mut it.told, true)) {
        over::wakes();
    }
    let (me, there) = over::there(nova);
    CARD.with_borrow_mut(|it| it.turn(me, &there, now))
}

pub fn is_gone() -> bool {
    CARD.with_borrow(|it| it.stage != Stage::Here)
}

/// When the wait is over, for whoever has to be awake then.
pub fn waits() -> Option<Duration> {
    CARD.with_borrow(|it| match it.stage {
        Stage::Waits(until, _) => Some(until.saturating_duration_since(Instant::now())),
        _ => None,
    })
}

/// A person answered: Nova opens again, or it only closes.
pub fn answered(again: bool) {
    if let Some(row) = CARD.with_borrow_mut(Card::by_hand).filter(|_| again) {
        opens(row, true);
    }
}

/// So many in a row, for the Nova that opens because of them.
const ROW: &str = "NOVA_LOST";
/// Behind it, when a person opened that one.
const HAND: &str = " by hand";
const MOST: u32 = 2;
static BEFORE: AtomicU32 = AtomicU32::new(0);
static BY_HAND: AtomicBool = AtomicBool::new(false);

/// The first thing in `main`: how many there were before this Nova.
///
/// # Safety
/// No other thread runs yet.
pub unsafe fn heard() {
    let said = std::env::var(ROW).unwrap_or_default();
    BEFORE.store(said.trim_end_matches(HAND).parse().unwrap_or(0), Relaxed);
    BY_HAND.store(said.ends_with(HAND), Relaxed);
    // What this one starts is not the next Nova.
    // SAFETY: promised by the caller.
    unsafe { std::env::remove_var(ROW) };
}

/// The system draws this one, so it can be seen. `soon`: Nova opens by itself when nobody answers.
pub fn question(soon: bool) -> MessageBox {
    let (message, again) = if soon {
        ("The graphics card stopped responding. Nova will reopen in a moment.", "Open Nova now")
    } else {
        ("Nova can't show its window because the graphics card stopped responding.", "Reopen Nova")
    };
    MessageBox {
        kind: MessageKind::Warning,
        title: Some("Nova".into()),
        message: message.into(),
        detail: Some("Your agents keep working.".into()),
        buttons: vec![again.into(), "Close".into()],
        default: 0,
        cancel: Some(1),
        checkbox: None,
    }
}

thread_local! {
    /// To be started when the last window is gone and all they knew is on the disk.
    static AGAIN: RefCell<Option<Command>> = const { RefCell::new(None) };
}

/// All windows of this program close, and a new one opens them again.
pub fn reopen(nova: &mut Nova) {
    opens(0, false);
    over::larges::all_close(nova);
}

/// The next Nova comes when the windows are closed. The card went away so many times in a row by now.
pub fn opens(row: u32, by_hand: bool) {
    AGAIN.set(std::env::current_exe().ok().map(|me| again(&me, row, by_hand)));
}

fn again(me: &std::path::Path, row: u32, by_hand: bool) -> Command {
    let mut again = Command::new(me);
    again.args(words(std::env::args().skip(1)));
    if row > 0 {
        again.env(ROW, format!("{row}{}", if by_hand { HAND } else { "" }));
    }
    again
}

/// After all that the windows had to keep.
pub fn start() {
    let Some(mut again) = AGAIN.take() else { return };
    // There is only one program for a folder, and that is the new one from now on.
    crate::setup::leaves();
    #[cfg(all(windows, feature = "harness"))]
    crate::setup::report_release("before restart");
    if let Err(why) = nova_first::alone(|| nova_first::lean(&mut again).spawn()) {
        eprintln!("Nova didn't reopen: {why}");
    }
}

/// The first window of this program opened so long ago, after so many in a row.
#[cfg(test)]
pub fn opened_before(ago: Duration, before: u32) {
    CARD.with_borrow_mut(|it| {
        *it = Card { since: Instant::now().checked_sub(ago).unwrap(), ..Card::new(cfg!(windows), before, false) };
    });
}

/// As this one was started. A test that drives this window holds its port until it is gone.
pub fn words(all: impl Iterator<Item = String>) -> Vec<String> {
    // A link was followed when this one opened.
    let mut all = all.filter(|it| !it.starts_with(crate::setup::LINK)).collect::<Vec<_>>();
    if cfg!(feature = "harness")
        && let Some(at) = all.iter().position(|it| it == "--control")
    {
        all.drain(at..all.len().min(at + 2));
    }
    crate::setup::known::on(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: u32 = 1;
    const SECOND: u32 = 2;

    /// The card goes away so many seconds after this Nova opened, and that is the moment which is given back.
    fn lost(waits: bool, before: u32, by_hand: bool, after: u64) -> (Card, Instant) {
        let mut card = Card::new(waits, before, by_hand);
        let now = card.since + Duration::from_secs(after);
        // Each window says it.
        card.lost(now);
        card.lost(now);
        (card, now)
    }

    #[test]
    fn whichever_window_is_there_after_the_wait_opens_nova_again() {
        for (goes, stays) in [(FIRST, SECOND), (SECOND, FIRST)] {
            for in_front in [[goes, stays], [stays, goes]] {
                let (mut card, now) = lost(true, 0, false, 2);
                in_front.iter().for_each(|it| _ = card.turn(*it, &in_front, now));
                assert_eq!(
                    card.turn(stays, &[stays], now + SOON),
                    Some(Turn::Opens(1)),
                    "{goes} of {in_front:?} closed"
                );
                assert_eq!(card.turn(stays, &[stays], now + SOON), None, "it opens once");
            }
        }
    }

    #[test]
    fn a_window_that_opens_during_the_wait_opens_nova_again_when_the_others_are_closed() {
        let (mut card, now) = lost(true, 1, false, 2);
        card.turn(FIRST, &[FIRST], now);
        assert_eq!(card.turn(3, &[3], now + SOON), Some(Turn::Opens(2)));
    }

    #[test]
    fn nova_opens_once_and_not_before_the_wait_is_over_and_never_for_a_window_that_is_closed() {
        let (mut card, now) = lost(true, 0, false, 2);
        let early = now + SOON - Duration::from_millis(1);
        for me in [FIRST, SECOND] {
            assert!(!matches!(card.turn(me, &[FIRST, SECOND], early), Some(Turn::Opens(_))), "{me} is too early");
        }
        // Both are closed, and the word that woke them comes late.
        assert_eq!([FIRST, SECOND].map(|me| card.turn(me, &[], now + SOON)), [None; 2]);
        let all = [FIRST, SECOND].map(|me| card.turn(me, &[FIRST, SECOND], now + SOON));
        assert_eq!(all.iter().flatten().collect::<Vec<_>>(), [&Turn::Opens(1)]);
    }

    /// A window whose card is gone draws nothing any more, no line either.
    #[test]
    fn whoever_waits_is_told_at_once_by_one_window_and_by_another_when_that_one_closes() {
        let (mut card, now) = lost(true, 0, false, 2);
        let mut turns = |there: &[u32]| [FIRST, SECOND].map(|me| card.turn(me, there, now));
        assert_eq!(turns(&[FIRST, SECOND]), [None, Some(Turn::Asks(true))]);
        assert_eq!(turns(&[FIRST, SECOND]), [None; 2], "one question is enough");
        assert_eq!(turns(&[FIRST]), [Some(Turn::Asks(true)), None]);
        assert!(question(true).message.contains("The graphics card stopped responding. Nova will reopen in a moment."));
    }

    #[test]
    fn the_third_time_in_a_row_somebody_is_asked_and_by_another_window_when_that_one_closes() {
        let (mut card, now) = lost(true, 2, false, 2);
        let mut turns = |there: &[u32], now| [FIRST, SECOND].map(|me| card.turn(me, there, now));
        assert_eq!(turns(&[FIRST, SECOND], now), [None, Some(Turn::Asks(false))]);
        assert_eq!(turns(&[FIRST], now), [Some(Turn::Asks(false)), None]);
        assert_eq!(turns(&[FIRST], now + 6 * SOON), [None; 2], "it opens for nobody who did not say so");
    }

    #[test]
    fn who_answers_is_heard_and_the_wait_is_over_with_it() {
        let (mut card, now) = lost(true, 0, false, 2);
        card.turn(FIRST, &[FIRST], now);
        assert_eq!(card.by_hand(), Some(1));
        assert_eq!(card.turn(FIRST, &[FIRST], now + SOON), None, "it opens once, or not at all");
        assert_eq!(card.by_hand(), None);
    }

    #[test]
    fn whoever_opens_nova_by_hand_is_asked_again_when_the_card_goes_away_within_the_same_minute() {
        let (mut card, now) = lost(true, 2, false, 2);
        card.turn(FIRST, &[FIRST], now);
        let row = card.by_hand().unwrap();
        for after in [2, 30, 59] {
            let (mut card, now) = lost(true, row, true, after);
            assert_eq!(card.turn(FIRST, &[FIRST], now), Some(Turn::Asks(false)), "after {after} seconds");
        }
        let (mut card, now) = lost(true, row, true, 60);
        assert_eq!(card.turn(FIRST, &[FIRST], now), Some(Turn::Opens(1)), "that is another trouble");
    }

    #[test]
    fn on_a_mac_the_question_comes_at_once() {
        let (mut card, now) = lost(false, 0, false, 2);
        assert_eq!(card.turn(FIRST, &[FIRST], now), Some(Turn::Asks(false)));
        assert_eq!(card.turn(FIRST, &[FIRST], now + SOON), None);
        let (mut card, now) = lost(false, 0, false, 10);
        assert_eq!(card.turn(FIRST, &[FIRST], now), Some(Turn::Opens(1)));
    }

    /// The engine, an agent or a terminal would hand it on, and a Nova that somebody starts in there begins with a count that
    /// is not its own.
    #[test]
    fn how_often_the_card_went_away_is_told_to_the_next_nova_alone() {
        let told = |it: &Command| it.get_envs().find(|it| it.0 == ROW).and_then(|it| Some(it.1?.to_str()?.to_owned()));
        let me = std::path::Path::new("nova");
        assert_eq!(told(&again(me, 0, false)), None);
        for (row, by_hand) in [(1, false), (2, false), (3, true)] {
            let said = told(&again(me, row, by_hand)).unwrap();
            // SAFETY: a test has a process of its own, and reads nothing else of these at the same time.
            unsafe { std::env::set_var(ROW, said) };
            // SAFETY: as above.
            unsafe { heard() };
            assert_eq!((BEFORE.load(Relaxed), BY_HAND.load(Relaxed)), (row, by_hand));
            assert!(std::env::var_os(ROW).is_none(), "all that this one starts would have it");
        }
    }
}
