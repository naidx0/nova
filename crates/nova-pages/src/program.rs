//! Where an agent's program runs: in `nova-program`'s small QuickJS engine, on its own thread.

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::hand::Hand;
use crate::line::{Job, Line, No, Shared};
use crate::look::look;
use crate::reads::reads;
use crate::{Answer, Ask, End, Want};

const HELPERS: &str = "goto back look press drag hover type key choose waitFor read readAll scroll upload picture \
                       answer yourTurn pause log";

/// Does what an agent wants, on a thread of its own. The board and a last job say how it ended. False: there is no thread.
pub fn start(shared: Arc<Shared>, run: u64, ask: Ask, fresh: bool) -> bool {
    let until = Instant::now() + ask.limit;
    let work = move || {
        let folder = match &ask.want {
            Want::Run { folder, .. } => folder.clone(),
            Want::Look { .. } => None,
        };
        let hand = Rc::new(Hand {
            line: Line::new(shared.clone(), run, until, folder),
            fresh: fresh.into(),
            told: Default::default(),
            sought: Default::default(),
        });
        let (end, words) = work(&hand, &ask.want);
        if !words.is_empty() {
            hand.line.record(|board| board.say(words));
        }
        shared.jobs().push(Job::Over { page: shared.page, run, end });
    };
    // The engine's own limit is 1 MB; the thread has room beyond it.
    std::thread::Builder::new().name("page program".into()).stack_size(4 << 20).spawn(work).is_ok()
}

fn work(hand: &Rc<Hand>, want: &Want) -> (End, String) {
    let line = &hand.line;
    // A page that has just been opened or was put to sleep.
    let there = line.wait(Duration::from_secs(20), |board| board.open.then_some(()));
    if there == Ok(None) {
        return (End::Failed, "The page did not open.".into());
    }
    // What loads now is worth a moment.
    let _ = line.wait(Duration::from_secs(10), |b| (!b.loading || b.dialog.is_some()).then_some(()));
    match want {
        Want::Run { program, .. } => run(hand.clone(), program),
        Want::Look { all, picture } => {
            if line.shared.board().dialog.is_some() {
                return (End::Done, String::new());
            }
            hand.does("Reads");
            hand.stays(true);
            let seen = hand.wipe().and_then(|()| look(line, *all)).map(|seen| seen.text);
            if *picture
                && seen.is_ok()
                && let Ok((jpeg, _)) = hand.small()
            {
                line.record(|board| board.shot = Some(jpeg));
            }
            if seen != Err(No::Over) {
                reads(line);
            }
            match seen {
                Ok(text) => {
                    news(line, &text);
                    (End::Done, text)
                }
                Err(No::Why(why)) => (End::Failed, why),
                Err(No::Over) => (line.shared.board().cut.unwrap_or(End::TimeOver), String::new()),
            }
        }
    }
}

/// Ends the run on the board, and what the agent hears of it.
pub fn answer(shared: &Shared, end: End) -> Answer {
    shared.note(|board| {
        board.run = 0;
        // Kept from somewhere in its last moment: whoever wrote it hears that too.
        let end = if end == End::Done && board.left.is_some() { End::Left } else { end };
        board.cut = Some(end);
        let mut text = std::mem::take(&mut board.lines).join("\n");
        if let Some(why) = why(end) {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(why);
        }
        let left = board.left.take();
        if let Some(it) = &left {
            text.push_str(&format!(" It was: {}.", nova_model::left(it)));
        }
        let so_far = board.so_far().filter(|_| end != End::Done);
        if let Some(dialog) = &board.dialog {
            let asks = format!("The page asks: \"{}\"", board.clean(&dialog.words));
            if !text.contains(&asks) {
                text.push_str(&format!("\n{asks} answer(true) or answer(false)."));
            }
        }
        if let Some(so_far) = so_far {
            text.push_str(&format!("\n{so_far}"));
        }
        Answer {
            end,
            text: text.trim().into(),
            now: board.now.take(),
            pictures: std::mem::take(&mut board.pictures),
            seen: board.shot.take(),
            left,
            sign_in: board.sign_in.take(),
            read: std::mem::take(&mut board.read).into_iter().map(|it| it.1).collect(),
        }
    })
}

/// What an agent is told beside what its program said.
fn why(end: End) -> Option<&'static str> {
    Some(match end {
        End::Done | End::Failed => return None,
        End::TimeOver => "Stopped here: the time was over.",
        End::Taken => {
            "Stopped here: the person took the page. End your turn: you hear when they give it back. Then look again, and keep what they changed."
        }
        End::YourTurn => {
            "Stopped here: the person was asked to go on. End your turn: you hear when they give the page back. Then look again."
        }
        End::Signed => "Stopped here: the person is signed in at this site, and is asked whether you may use that.",
        End::Left => {
            "Stopped before a step that goes further than reading: nobody sits here. It was not done, and Nova \
             tells the person so by itself. Look for no other way to it, and go on with the rest."
        }
        End::Maker => crate::signs::MAKER_IS_THEIRS,
        End::Cut => "Stopped here.",
        End::Gone => "Stopped here: the page is gone. If it comes back, look again.",
    })
}

fn without_keyboard(line: &str) -> String {
    [" (has the keyboard)", "has the keyboard, ", ", has the keyboard"]
        .iter()
        .fold(line.trim().to_owned(), |line, it| line.replace(it, ""))
}

/// What of a look the agent does not know yet. Numbers stay with their things, so what it saw before still holds.
fn news(line: &Line, seen: &str) -> String {
    let mut board = line.shared.board();
    if board.run != line.run {
        return String::new();
    }
    let document = board.document;
    let before = board.known.replace((document, seen.into())).filter(|(of, _)| *of == document);
    let Some((_, before)) = before else { return seen.into() };
    let (was, is): (Vec<_>, Vec<_>) = (before.lines().skip(1).collect(), seen.lines().skip(1).collect());
    // Where the keyboard is now is new. Nothing is gone because the keyboard came or went.
    let less = |of: &[&str], those: &[&str]| -> Vec<String> {
        let those: std::collections::HashSet<_> = those.iter().map(|it| it.trim()).collect();
        of.iter().map(|it| it.trim()).filter(|it| !those.contains(it)).map(Into::into).collect()
    };
    let free: Vec<_> = was.iter().map(|it| without_keyboard(it)).collect();
    let known: Vec<_> = was.iter().copied().chain(free.iter().map(String::as_str)).collect();
    let new = less(&is, &known);
    let mut gone = less(&was, &is);
    gone.retain(|it| !is.iter().any(|is| without_keyboard(is) == without_keyboard(it)));
    if new.len() * 2 > is.len() {
        return seen.into();
    }
    let mut text = seen.lines().next().unwrap_or_default().to_owned();
    if new.is_empty() && gone.is_empty() {
        return text + "\nNothing in sight changed.";
    }
    if !new.is_empty() {
        text += &format!("\nNew or changed since you looked:\n{}", new.join("\n"));
    }
    if !gone.is_empty() {
        const FEW: usize = 8;
        let more = gone.len().saturating_sub(FEW);
        let more = if more > 0 { format!("; and {more} more lines") } else { String::new() };
        text += &format!("\nGone: {}{more}", gone[..gone.len().min(FEW)].join("; "));
    }
    text
}

/// Runs a program to its end. What it said is on the board; this is how it ended, and its last words.
fn run(hand: Rc<Hand>, program: &str) -> (End, String) {
    let (breath, actor) = (hand.clone(), hand.clone());
    let ended = nova_program::run(
        HELPERS,
        move || breath.line.over(),
        move |name, args| {
            actor.step(name, args).map_err(|no| match no {
                No::Why(why) => No::Why(actor.line.shared.board().clean(&why)),
                No::Over => No::Over,
            })
        },
        program,
    );
    if hand.line.over() {
        // Why is on the board, or it is the time.
        let end = hand.line.shared.board().cut.unwrap_or(End::TimeOver);
        return (end, String::new());
    }
    hand.finish();
    let did = hand.line.shared.board().did.words().is_some();
    if did && ended.as_ref().map_or(true, String::is_empty) {
        if ended.is_ok() {
            hand.waits_for_more();
        }
        if let Ok(seen) = look(&hand.line, false) {
            #[cfg(test)]
            capture::after_look(&hand.line);
            let now = news(&hand.line, &seen.text);
            hand.line.record(|board| board.now = Some(now));
            reads(&hand.line);
        }
    }
    if ended.is_ok()
        && hand.line.shared.board().pictures.is_empty()
        && let Ok((jpeg, _)) = hand.small()
    {
        hand.line.record(|board| board.shot = Some(jpeg));
    }
    match ended {
        Ok(words) => (End::Done, words),
        Err(why) => (End::Failed, why),
    }
}

#[cfg(test)]
pub(crate) mod capture;

#[cfg(test)]
#[test]
fn taking_back_during_a_pause_prevents_the_next_save_from_reaching_the_page() {
    use crate::{PageId, line::Jobs};
    let limit = Duration::from_secs(10);
    for take in [false, true] {
        let (tx, rx) = std::sync::mpsc::channel();
        let jobs = Arc::new(Jobs::new(move || tx.send(()).expect("job receiver")));
        let page = Arc::new(Shared::new(PageId(2), jobs.clone()));
        page.note(|b| (b.open, b.run) = (true, 1));
        let program = "say('ready'); pause(1); press('Save')".into();
        let want = Want::Run { program, folder: None };
        assert!(start(page.clone(), 1, Ask { by: uuid::Uuid::nil(), want, limit, alone: None }, false));
        let deadline = Instant::now() + limit;
        while page.board().lines.is_empty() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        if take {
            assert_eq!(answer(&page, End::Taken).end, End::Taken);
        }
        rx.recv_timeout(limit).expect("a page job");
        let first = jobs.next().expect("first job");
        if take {
            assert!(matches!(first, Job::Over { page: PageId(2), .. }));
        } else {
            assert!(matches!(first, Job::Call { page: PageId(2), .. }));
            answer(&page, End::Taken);
            rx.recv_timeout(limit).expect("a page job");
            assert!(matches!(jobs.next(), Some(Job::Over { .. })));
        }
    }
}
