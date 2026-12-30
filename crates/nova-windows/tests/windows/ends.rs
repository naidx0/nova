//! How it ends: taken, given back, lent no more, closed, killed, hung. What has to come before what is asked here; how
//! many milliseconds that takes is measured on a quiet computer, by `screen` and by the walk `window`.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use nova_windows::*;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use crate::world::{Specimen, World, hidden, ms, now, until};

const PRESSES: &str = "for (;;) press('Save')";

/// It hung, and is over it.
fn lives(it: &Specimen) -> bool {
    it.log().iter().any(|(_, l)| l == "lives again")
}

/// The window of the thread of this program that watches for the person.
fn watch() -> HWND {
    // SAFETY: two questions about a window that is never shown.
    unsafe {
        let it = FindWindowExW(Some(HWND_MESSAGE), None, w!("nova-windows-watch"), None).expect("who watches");
        let mut process = 0;
        GetWindowThreadProcessId(it, Some(&mut process));
        assert_eq!(process, std::process::id(), "it is our own");
        it
    }
}

/// Asks that thread to stand still, and it goes on once `LATE` is free again.
const STAND: u32 = WM_APP + 700;
static LATE: Mutex<()> = Mutex::new(());
static STANDS: AtomicBool = AtomicBool::new(false);
static OWN: AtomicIsize = AtomicIsize::new(0);

/// Hears for the window of that thread, and lets all else through to its own.
unsafe extern "system" fn stands(hwnd: HWND, says: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if says == STAND {
        STANDS.store(true, SeqCst);
        drop(LATE.lock().unwrap_or_else(PoisonError::into_inner));
        STANDS.store(false, SeqCst);
        return LRESULT(0);
    }
    // SAFETY: what the window had before, kept as it was given.
    unsafe {
        let own = std::mem::transmute::<isize, WNDPROC>(OWN.load(SeqCst));
        CallWindowProcW(own, hwnd, says, w, l)
    }
}

fn saves(it: &Specimen) -> Vec<i64> {
    it.log().into_iter().filter(|(_, l)| l == "save").map(|(t, _)| t).collect()
}

#[test]
fn taken_nothing_more_is_done_until_it_is_given_back() {
    if !hidden("ends::taken_nothing_more_is_done_until_it_is_given_back") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    let answer = w.start(id, PRESSES);
    until("three presses", || (saves(&it).len() > 2).then_some(()));
    let from = now();
    w.windows.take(id);
    let answer = answer.try_recv().expect("it is answered before taking it returns");
    assert_eq!(answer.end, End::Taken);
    assert!(answer.text.contains("the person took the window"), "{}", answer.text);
    std::thread::sleep(Duration::from_millis(600));
    let late: Vec<f64> = saves(&it).into_iter().map(|t| ms(t - from)).filter(|t| *t > 0.0).collect();
    println!("after it: {late:?} ms");
    assert!(late.len() <= 1, "only the step that was on its way may still come: {late:?}");
    assert_eq!(w.windows.holder(id), Some(Holder::Person));

    let count = saves(&it).len();
    let no = w.run(id, "press('Save')");
    assert_eq!((no.end, saves(&it).len()), (End::Taken, count));
    w.windows.give_back(id);
    w.does(id, "press('Save'); waitFor('Saved')");
    assert_eq!(saves(&it).len(), count + 1);
    w.windows.give_back(id);
    assert_eq!(w.windows.holder(id), Some(Holder::Nobody));
    let held: Vec<News> = w.news().into_iter().filter(|n| matches!(n, News::Held(_))).collect();
    let (agent, person, nobody) =
        (News::Held(Holder::Agent(w.agent)), News::Held(Holder::Person), News::Held(Holder::Nobody));
    assert_eq!(held, [agent.clone(), person, nobody.clone(), agent, nobody]);
}

/// Windows says it to the thread that watches. Here the test says it: the screen of whoever is here is not locked for that.
#[test]
fn a_screen_that_is_locked_ends_what_runs_and_nobody_has_the_window() {
    if !hidden("ends::a_screen_that_is_locked_ends_what_runs_and_nobody_has_the_window") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    let answer = w.start(id, PRESSES);
    until("three presses", || (saves(&it).len() > 2).then_some(()));
    let from = now();
    // SAFETY: tells the window of our own thread that watches, and waits until it has heard.
    unsafe { SendMessageW(watch(), WM_WTSSESSION_CHANGE, Some(WPARAM(WTS_SESSION_LOCK as usize)), None) };
    let answer = answer.recv_timeout(Duration::from_secs(1)).expect("it is answered at once");
    assert_eq!(answer.end, End::Locked);
    assert!(answer.text.contains("the screen is locked"), "{}", answer.text);
    assert_eq!(w.windows.holder(id), Some(Holder::Nobody));
    std::thread::sleep(Duration::from_millis(600));
    let late = saves(&it).into_iter().filter(|t| *t > from).count();
    assert!(late <= 1, "only the step that was on its way may still come: {late}");
    // It is still lent: when the person is back the agent goes on.
    w.does(id, "press('Save'); waitFor('Saved')");
}

#[test]
fn a_window_that_closes_or_dies_ends_the_lend() {
    if !hidden("ends::a_window_that_closes_or_dies_ends_the_lend") {
        return;
    }
    let w = World::new();
    for kill in [false, true] {
        for at_work in [true, false] {
            let mut it = Specimen::new("old", &[]);
            let id = w.windows.lend(it.id()).unwrap();
            let answer = at_work.then(|| {
                let answer = w.start(id, PRESSES);
                until("a press", || (!saves(&it).is_empty()).then_some(()));
                answer
            });
            if kill {
                it.kill()
            } else {
                it.close()
            }
            // From when it is really gone: how long that takes is the program's own business.
            // SAFETY: a question about a window that may be gone.
            until("it is closed", || (!unsafe { IsWindow(Some(it.hwnd)) }.as_bool()).then_some(()));
            let from = Instant::now();
            let News::Gone(why) = w.wait_for(|n| matches!(n, News::Gone(_))) else { unreachable!() };
            println!("kill {kill}, at work {at_work}: {:?} {why}", from.elapsed());
            if let Some(answer) = answer {
                let answer = answer.try_recv().expect("the agent heard it before Nova did");
                assert_eq!(answer.end, End::Gone, "{}", answer.text);
            }
            assert_eq!(w.windows.holder(id), None);
            assert_eq!(w.run(id, "press('Save')").end, End::Gone);
        }
    }
}

#[test]
fn nothing_lands_later_in_a_program_that_hangs() {
    if !hidden("ends::nothing_lands_later_in_a_program_that_hangs") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    w.look(id);
    it.hangs(9000);
    let from = Instant::now();
    let said = w.fails(id, "press('Save')");
    println!("{:?} {said}", from.elapsed());
    assert!(said.contains("does not answer") && said.contains("Nothing was done"), "{said}");
    // Taken while it still hangs: the agent hears it at once all the same.
    let answer = w.start(id, "press('Save')");
    std::thread::sleep(Duration::from_millis(300));
    let from = Instant::now();
    w.windows.take(id);
    println!("taken: {:?}", from.elapsed());
    let answer = answer.try_recv().expect("it is answered before taking it returns");
    assert_eq!(answer.end, End::Taken);
    assert!(!lives(&it), "and not only once the program lived again");
    until("it lives again", || lives(&it).then_some(()));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(saves(&it).len(), 0, "{:?}", it.did());
    w.windows.give_back(id);
    w.does(id, "press('Save')");
}

/// On a computer that is full a dialog of Windows takes ten seconds to open, and the program hears nothing meanwhile.
#[test]
fn a_program_that_works_is_waited_for_and_not_said_to_hang() {
    if !hidden("ends::a_program_that_works_is_waited_for_and_not_said_to_hang") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    w.look(id);
    it.works(11_000);
    w.does(id, "press('Save')");
    assert_eq!(saves(&it).len(), 1, "{:?}", it.did());
}

/// One slow look is not all the time that a thing has to come.
#[test]
fn what_comes_soon_after_a_busy_time_is_still_found() {
    if !hidden("ends::what_comes_soon_after_a_busy_time_is_still_found") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    w.look(id);
    it.works(7000);
    let answer = w.start(id, "press('Yes, delete')");
    until("it hears again", || it.did().contains(&"lives again".into()).then_some(()));
    std::thread::sleep(Duration::from_millis(1200));
    it.asks_to_delete();
    let answer = answer.recv_timeout(Duration::from_secs(20)).expect("an answer");
    assert_eq!(answer.end, End::Done, "{}", answer.text);
    assert!(it.did().contains(&"deleted".into()), "{:?}", it.did());
}

#[test]
fn the_time_is_over_also_in_a_program_that_hangs() {
    if !hidden("ends::the_time_is_over_also_in_a_program_that_hangs") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    it.hangs(5000);
    let from = Instant::now();
    let answer = w.ask(id, Want::Run { program: "press('Save')".into() }, Duration::from_millis(700));
    let answer = answer.recv_timeout(Duration::from_secs(20)).expect("an answer");
    println!("{:?} {}", from.elapsed(), answer.text);
    assert_eq!(answer.end, End::TimeOver);
    assert!(!lives(&it), "and not only once the program lived again");
}

/// Whoever reads the window waits for the program itself then, and only the watcher can say that the time is over.
#[test]
fn the_time_is_over_while_a_window_that_hangs_is_read() {
    if !hidden("ends::the_time_is_over_while_a_window_that_hangs_is_read") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    w.look(id);
    let from = Instant::now();
    let answer = w.ask(id, Want::Run { program: "for (;;) look()".into() }, Duration::from_millis(1500));
    std::thread::sleep(Duration::from_millis(500));
    it.hangs(9000);
    let answer = answer.recv_timeout(Duration::from_secs(20)).expect("an answer");
    let took = from.elapsed();
    println!("{took:?} {}", answer.text);
    assert_eq!(answer.end, End::TimeOver);
    assert!(took < Duration::from_millis(2100), "it came {took:?} after the start, and the time was 1.5 s");
}

/// On a computer that is full, who watches for the person may come late. The agent waits for that, and does nothing before.
#[test]
fn nothing_is_done_before_the_person_is_heard_however_late_that_is() {
    if !hidden("ends::nothing_is_done_before_the_person_is_heard_however_late_that_is") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    let watcher = watch();
    // SAFETY: the window is of this program and stays for as long as the test.
    unsafe {
        OWN.store(GetWindowLongPtrW(watcher, GWLP_WNDPROC), SeqCst);
        SetWindowLongPtrW(watcher, GWLP_WNDPROC, stands as *const () as isize);
    }
    // It stands between two messages, where it holds nothing. Stopped from outside it can be just taking memory, and then
    // nobody in this program gets any.
    let late = |by: Duration| {
        let before = saves(&it).len();
        let late = LATE.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: a message to a window of this program.
        unsafe { PostMessageW(Some(watcher), STAND, WPARAM(0), LPARAM(0)) }.expect("it is told");
        until("who watches stands still", || STANDS.load(SeqCst).then_some(()));
        let answer = w.start(id, "press('Save')");
        std::thread::sleep(by);
        assert_eq!(saves(&it).len(), before, "nothing is done while nobody hears");
        drop(late);
        answer.recv_timeout(Duration::from_secs(20)).expect("an answer")
    };
    let answer = late(Duration::from_secs(4));
    assert_eq!((answer.end, saves(&it).len()), (End::Done, 1), "{}", answer.text);
    let answer = late(Duration::from_secs(12));
    assert_eq!((answer.end, saves(&it).len()), (End::Failed, 1), "{}", answer.text);
    assert!(answer.text.contains("could not hear"), "{}", answer.text);
}

#[test]
fn only_what_can_be_lent_is_lent() {
    if !hidden("ends::only_what_can_be_lent_is_lent") {
        return;
    }
    let w = World::new();
    let all: Vec<Specimen> = (0..=MOST).map(|_| Specimen::new("bare", &[])).collect();
    let lent: Vec<_> = all.iter().map(|it| w.windows.lend(it.id())).collect();
    assert!(lent[..MOST].iter().all(Result::is_ok), "{lent:?}");
    assert!(lent[MOST].as_ref().unwrap_err().contains("Take one back first"), "{lent:?}");
    assert!(w.windows.lend(all[0].id()).unwrap_err().contains("lent already"));
    w.windows.end(*lent[0].as_ref().unwrap());
    w.windows.lend(all[MOST].id()).unwrap();
    assert!(w.windows.lend(WindowId(1)).unwrap_err().contains("closed"));
}
