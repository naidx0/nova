//! What whoever watches an agent at work sees of its page. A new picture comes when something changed there, on a thread of
//! its own that the agent never waits for. The page itself says that it changed (`nova.stirs`), so while it rests this
//! thread sleeps and nobody asks anything.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::hand::Hand;
use crate::line::{Board, Job, Line, Shared, Step};
use crate::look::{asks_for, evaluate, frames};
use crate::{Holder, News};

/// From one picture to the next it takes so long at the least, and so many times what the last one took.
const LOOKS: Duration = Duration::from_millis(250);
const SHARE: u32 = 5;
/// After so many that are like the one before, what only goes on by itself wakes nobody any more: a film out of sight, a
/// drawing that stands still. And what changes out of sight is looked at no more often than this.
const SAME: u32 = 3;
const UNSEEN: Duration = Duration::from_secs(1);
/// A page whose frames cannot be asked is asked again so often, each time after twice as long. Then it has to change first.
const TRIES: u32 = 5;
/// Nobody has one page in hand for so long.
const LONGEST: Duration = Duration::from_secs(86_400);

/// Begins as `run`, which `Board::eyes` has, and ends when that has another one. False: there is no thread.
pub fn start(shared: Arc<Shared>, run: u64) -> bool {
    let work = move || {
        let line = Line::new(shared.clone(), run, Instant::now() + LONGEST, None);
        let _ = sees(&Hand::new(line));
        shared.note(|board| {
            if board.eyes == run {
                board.eyes = 0;
            }
        });
    };
    std::thread::Builder::new().name("page eyes".into()).spawn(work).is_ok()
}

/// Never while the person has the page, nor before a password that they wrote there is gone.
pub fn may_see(board: &Board) -> bool {
    board.open && matches!(board.holder, Holder::Agent(_)) && !board.unwiped && board.dialog.is_none()
}

fn sees(hand: &Hand) -> Step<()> {
    let line = &hand.line;
    let (mut had, mut same, mut tries) = (String::new(), 0, 0);
    loop {
        line.wait(LONGEST, |board| may_see(board).then_some(()))?;
        let (began, stood) = (Instant::now(), stands(&line.shared.board()));
        let frames = frames(line).unwrap_or_default();
        // First how often each has changed, and then the picture: what comes meanwhile is in the next one.
        let mut asks = HashMap::new();
        for frame in &frames {
            if let Ok(seen) = evaluate(line, &frame.session, frame.context, "nova.stirs(-1)") {
                asks.insert((frame.session.clone(), frame.context), seen);
            }
        }
        match hand.small() {
            Ok((jpeg, size)) if !jpeg.is_empty() && jpeg != had => {
                had.clone_from(&jpeg);
                same = 0;
                line.job(|page, run| Job::Tell { page, run, news: News::Before { jpeg, size } });
            }
            _ => same += 1,
        }
        let least = if same < SAME { LOOKS } else { UNSEEN };
        let next = began + least.max(began.elapsed() * SHARE);
        tries = if asks.is_empty() { tries + 1 } else { 0 };
        let most = if (1..=TRIES).contains(&tries) { LOOKS * (1 << tries) } else { LONGEST };
        let calls: Vec<_> = asks
            .into_iter()
            .map(|((session, context), seen)| {
                let ask = format!("nova.stirs({seen}, {})", json!(same < SAME));
                line.send(&session, "Runtime.evaluate", asks_for(context, &ask))
            })
            .collect();
        let stirred = line.wait(most, |board| {
            (stands(board) != stood || calls.iter().any(|it| board.answers.contains_key(it))).then_some(())
        });
        // The others answer when they are asked again, and nobody waits for that.
        line.shared.note(|board| {
            for it in &calls {
                board.waits.remove(it);
                board.answers.remove(it);
            }
        });
        stirred?;
        line.pause(next.saturating_duration_since(Instant::now()))?;
    }
}

/// Another document, one that begins to load or is there, and whose it is: then it looks different, whatever it says.
fn stands(board: &Board) -> (u64, u64, bool, bool) {
    (board.document, board.begun, board.loading, may_see(board))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::sync::{Mutex, mpsc};

    use serde_json::Value;

    use super::*;
    use crate::PageId;
    use crate::line::{Jobs, lock};
    use crate::program::capture::reply_to;

    /// A page that is only how often it changed. It counts what it is asked, and answers as `inside.js` does.
    struct Page {
        shared: Arc<Shared>,
        changed: AtomicUsize,
        /// Something goes on there by itself, and one sees nothing of it.
        moves: AtomicBool,
        asked: AtomicUsize,
        waits: Mutex<Vec<u64>>,
        told: AtomicUsize,
    }

    impl Page {
        fn new() -> Arc<Self> {
            let (wakes, comes) = mpsc::channel();
            let shared = Arc::new(Shared::new(PageId(1), Arc::new(Jobs::new(move || _ = wakes.send(())))));
            shared.note(|board| (board.open, board.holder, board.eyes) = (true, Holder::Agent(uuid::Uuid::nil()), 7));
            let page = Arc::new(Self {
                shared: shared.clone(),
                changed: Default::default(),
                moves: Default::default(),
                asked: Default::default(),
                waits: Default::default(),
                told: Default::default(),
            });
            let it = page.clone();
            std::thread::spawn(move || {
                while comes.recv().is_ok() {
                    match it.shared.jobs().next().expect("a job") {
                        Job::Call { call, method, params, .. } => it.hears(call, method, &params),
                        Job::Tell { news: News::Before { .. }, .. } => _ = it.told.fetch_add(1, SeqCst),
                        _ => panic!("another job"),
                    }
                }
            });
            assert!(start(shared, 7));
            page
        }

        fn answers(&self, call: u64, is: Value) {
            self.shared.note(|board| board.answers.insert(call, Ok(is)));
        }

        fn hears(&self, call: u64, method: &str, params: &Value) {
            self.asked.fetch_add(1, SeqCst);
            let count = || self.changed.load(SeqCst);
            let value = |n: usize| json!({ "result": { "value": n } });
            if let Some(ask) = params["expression"].as_str().and_then(|it| it.strip_prefix("nova.stirs(")) {
                let (seen, all) = ask.trim_end_matches(')').split_once(", ").unwrap_or((ask, "false"));
                let mut waits = lock(&self.waits);
                if seen != count().to_string() || all == "true" && self.moves.load(SeqCst) {
                    return self.answers(call, value(count()));
                }
                return waits.push(call);
            }
            if method == "Page.captureScreenshot" {
                return self.answers(call, json!({ "data": format!("picture {}", count()) }));
            }
            self.answers(call, reply_to(&self.shared, method, params));
        }

        fn changes(&self) {
            let mut waits = lock(&self.waits);
            let n = self.changed.fetch_add(1, SeqCst) + 1;
            waits.drain(..).for_each(|call| self.answers(call, json!({ "result": { "value": n } })));
        }

        /// How many pictures came and how often it was asked in this time.
        fn in_ms(&self, ms: u64) -> (usize, usize) {
            let now = || (self.told.load(SeqCst), self.asked.load(SeqCst));
            let had = now();
            std::thread::sleep(Duration::from_millis(ms));
            (now().0 - had.0, now().1 - had.1)
        }
    }

    #[test]
    fn a_page_is_pictured_while_it_changes_and_asked_nothing_while_it_rests() {
        let page = Page::new();
        page.in_ms(700);
        assert_eq!(page.told.load(SeqCst), 1, "as it stands when somebody comes");
        assert_eq!(page.in_ms(900), (0, 0), "it rests");
        let began = Instant::now();
        for _ in 0..30 {
            page.changes();
            page.in_ms(50);
        }
        let came = page.told.load(SeqCst) - 1;
        // A second and a half, and on a busy machine longer.
        let most = began.elapsed().div_duration_f32(LOOKS) as usize + 2;
        assert!((3..=most).contains(&came), "{came} of at most {most}");
        page.in_ms(700);
        assert_eq!(page.in_ms(900), (0, 0), "it rests again");
        // The person takes it.
        page.shared.note(|board| board.holder = Holder::Person);
        page.changes();
        page.in_ms(400);
        page.changes();
        assert_eq!(page.in_ms(900), (0, 0), "the person has it");
    }

    /// A page that loads again keeps its thread, and one that goes for good has none that would hold it for a day.
    #[test]
    fn a_page_that_goes_for_good_leaves_nobody_who_looks() {
        let page = Page::new();
        page.in_ms(700);
        page.shared.note(|board| (board.open, board.loading) = (false, true));
        page.in_ms(400);
        page.shared.note(|board| (board.open, board.loading) = (true, false));
        page.in_ms(700);
        page.changes();
        assert_eq!(page.in_ms(900).0, 1, "it is there again");
        let held = Arc::strong_count(&page.shared);
        page.shared.note(Board::unwatched);
        page.in_ms(300);
        assert!(held > 1 && Arc::strong_count(&page.shared) == 1, "{held} held it");
    }

    /// A drawing that stands still could move at any time, and nobody can say so. It is looked at some times and then left.
    #[test]
    fn what_goes_on_out_of_sight_wakes_nobody_for_long() {
        let page = Page::new();
        page.moves.store(true, SeqCst);
        page.in_ms(3_500);
        assert_eq!((page.told.load(SeqCst), page.in_ms(1_500)), (1, (0, 0)));
        page.changes();
        assert_eq!(page.in_ms(1_000).0, 1, "and a change is seen all the same");
    }
}
