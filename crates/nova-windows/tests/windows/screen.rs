//! On the real screen, with a mouse and keys as a person has them. Only while nobody else uses them:
//! `NOVA_SCREEN=1 python tools/turn.py screen <you> -- cargo test -p nova-windows --test windows -- --ignored screen:: --test-threads 1`

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use nova_windows::News;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ours;
use crate::world::{Specimen, World, hidden, ms, now, until};

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn send(all: &[INPUT]) {
    // SAFETY: plain values. Without the mark of Nova, so they are the person's.
    assert_eq!(unsafe { SendInput(all, size_of::<INPUT>() as i32) } as usize, all.len());
    ours::sent();
}

/// Only over what this test started. A button always comes up again.
fn mouse(what: MOUSE_EVENT_FLAGS) {
    let does = || {
        send(&[INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: what, ..Default::default() } },
        }]);
    };
    if what == MOUSEEVENTF_LEFTUP { does() } else { ours::at_pointer(does) }
}

fn moves(x: i32, y: i32) {
    // SAFETY: plain numbers.
    let (wide, high) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let step = |at: i32, all: i32| ((at * 65_536 + 32_768) / all) & 0xffff;
    let mi = MOUSEINPUT {
        dx: step(x, wide),
        dy: step(y, high),
        dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
        ..Default::default()
    };
    send(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }]);
}

fn front() -> HWND {
    // SAFETY: a question.
    unsafe { GetForegroundWindow() }
}

fn pointer() -> (i32, i32) {
    let mut at = POINT::default();
    // SAFETY: writes one place.
    let _ = unsafe { GetCursorPos(&mut at) };
    (at.x, at.y)
}

fn room(it: HWND) -> RECT {
    let mut room = RECT::default();
    // SAFETY: writes one rectangle.
    let _ = unsafe { GetWindowRect(it, &mut room) };
    room
}

/// Lays one of our own windows over whatever else is open, and gives it nothing else.
fn on_top(it: &Specimen) {
    // SAFETY: only the order of our own window.
    unsafe {
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let _ = SetWindowPos(it.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, how);
        let _ = SetWindowPos(it.hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, how);
    }
}

/// Brings one of our own windows to the front the way a person does, with a press at its lower edge, where nothing is.
fn to_front(it: &Specimen) {
    let r = room(it.hwnd);
    on_top(it);
    moves((r.left + r.right) / 2, r.bottom - 24);
    sleep(50);
    mouse(MOUSEEVENTF_LEFTDOWN);
    mouse(MOUSEEVENTF_LEFTUP);
    until("it is in front", || (front() == it.hwnd).then_some(()));
    sleep(100);
}

/// Looks all the time whether the person's window stays in front and their pointer where it is.
struct Watch(Arc<AtomicBool>, std::thread::JoinHandle<Vec<String>>);

impl Watch {
    fn new(mine: &Specimen) -> Self {
        let (on, mine, at) = (Arc::new(AtomicBool::new(true)), mine.hwnd.0 as isize, pointer());
        let goes = on.clone();
        let thread = std::thread::spawn(move || {
            let mut odd = vec![];
            while goes.load(Relaxed) {
                let now = front();
                if now.0 as isize != mine {
                    odd.push(format!("{now:?} was in front"));
                }
                if pointer() != at {
                    odd.push(format!("the pointer was at {:?}", pointer()));
                }
                sleep(1);
            }
            odd
        });
        Self(on, thread)
    }

    fn end(self) -> Vec<String> {
        self.0.store(false, Relaxed);
        let mut odd = self.1.join().expect("it watched");
        odd.dedup();
        odd
    }
}

fn specimen(kind: &str, more: &[&str]) -> Specimen {
    if ["wpf", "forms", "xaml"].contains(&kind) { Specimen::modern(kind) } else { Specimen::new(kind, more) }
}

#[test]
#[ignore = "the real screen"]
fn the_person_keeps_their_front_window_and_pointer() {
    assert!(hidden(""), "NOVA_SCREEN=1");
    let w = World::new();
    let mut all_odd = vec![];
    for (kind, program) in [
        (
            "old",
            "type('Name', 'Grace'); type('Password', 'x'); press('Remember me'); press('Blue'); choose('Country', 'Norway'); \
             choose('Fruits', 'Fruit 3'); menu('File > Save'); press('Row 2'); scroll('down', 'Fruits'); key('ArrowDown'); \
             press('Save'); press('Delete'); press('Yes, delete'); picture(); return look()",
        ),
        (
            "wpf",
            "menu('File > Save as'); type('Name', 'Grace'); type('Password', 'x'); press('Remember me'); \
             choose('Country', 'Norway'); choose('Fruits', 'Fruit 700'); type('Loud', '40'); scroll('up', 'Fruits'); press('Save'); picture(); return look()",
        ),
        (
            "forms",
            "type('Name', 'Grace'); type('Password', 'x'); press('Remember me'); choose('Country', 'Norway'); \
             menu('File > Save as'); press('Save'); press('Ask'); waitFor('Really do it'); press('Yes'); picture(); return look()",
        ),
        (
            "xaml",
            "type('Name', 'Grace'); type('Password', 'x'); press('Remember me'); choose('Country', 'Norway'); press('Save'); \
             picture(); return look()",
        ),
        (
            "page",
            "type('Name', 'Grace'); type('Password', 'x'); type('Notes', 'one'); press('Remember me'); press('Save'); \
             scroll('down'); press('Last'); picture(); return look()",
        ),
    ] {
        let it = specimen(kind, &[]);
        let mine = Specimen::new("old", &["--at", "900,140", "--size", "620,640"]);
        sleep(800);
        ours::alone();
        to_front(&mine);
        let id = w.windows.lend(it.id()).unwrap();
        let watch = Watch::new(&mine);
        let answer = w.run(id, program);
        sleep(300);
        let odd = watch.end();
        println!("== {kind}: {:?} {}\n{:?}\n{odd:?}", answer.end, answer.text, it.did());
        assert_eq!(mine.did(), Vec::<String>::new(), "nothing went into the person's window");
        if !odd.is_empty() || answer.end != nova_windows::End::Done {
            all_odd.push((kind, answer.text, odd));
        }
        w.windows.end(id);
    }
    assert!(all_odd.is_empty(), "{all_odd:#?}");
}

/// A program that comes to the front all the same is behind the person's window again when the step is over.
#[test]
#[ignore = "the real screen"]
fn a_program_that_pushes_to_the_front_goes_back() {
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let mine = Specimen::new("old", &["--at", "900,140", "--size", "620,640"]);
    let id = w.windows.lend(it.id()).unwrap();
    // SAFETY: tells our own window.
    unsafe { SendMessageW(it.hwnd, WM_APP + 2, None, None) };
    ours::alone();
    to_front(&mine);
    let answer = w.run(id, "press('Save'); return 'saved'");
    println!("{} {:?} {:?}", answer.text, it.log(), front() == mine.hwnd);
    assert_eq!(answer.text, "saved");
    assert!(it.did().contains(&"pushed".into()), "it has to come to the front first: {:?}", it.did());
    until("their window is in front again", || (front() == mine.hwnd).then_some(()));
}

/// The pill that shows now. It is there only while an agent has a window.
pub fn pill() -> Option<HWND> {
    let mut at = None;
    // SAFETY: looks through the windows that are there, and asks our own.
    unsafe {
        while let Ok(it) = FindWindowExW(None, at, windows::core::w!("nova-windows-pill"), None) {
            let mut process = 0;
            GetWindowThreadProcessId(it, Some(&mut process));
            if process == std::process::id() && IsWindowVisible(it).as_bool() {
                return Some(it);
            }
            at = Some(it);
        }
    }
    None
}

/// Twenty times each: from the press until the agent has its answer, and until the last thing that was still done.
#[test]
#[ignore = "the real screen"]
fn one_press_or_key_takes_it_back_at_once() {
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let r = room(it.hwnd);
    let id = w.windows.lend(it.id()).unwrap();
    sleep(500);
    ours::alone();
    let mut slowest = [0.0f64; 2];
    for (name, times) in [("press", 20), ("pill", 20), ("key", 20), ("letter", 5), ("wheel", 3)] {
        for n in 0..times {
            if ["key", "letter"].contains(&name) {
                to_front(&it);
            }
            let done = Arc::new(std::sync::Mutex::new(None));
            let say = done.clone();
            let want = nova_windows::Want::Run { program: "for (let n = 0; ; n++) type('Name', 'n' + n)".into() };
            let ask = nova_windows::Ask { by: w.agent, want, limit: Duration::from_secs(20) };
            w.windows.ask(id, ask, move |answer| *say.lock().expect("alone") = Some((now(), answer)));
            let before = it.did().len();
            until("the agent works", || (it.did().len() > before + 2).then_some(()));
            // A different moment of a step each time.
            sleep(7 * n);
            if name == "pill" {
                let p = room(until("the pill shows", pill));
                assert!(p.bottom <= r.top, "it stands above the window: {p:?} {r:?}");
                moves((p.left + p.right) / 2, (p.top + p.bottom) / 2);
            } else {
                moves((r.left + r.right) / 2, r.bottom - 24);
            }
            sleep(20);
            assert!(done.lock().expect("alone").is_none(), "a pointer that only passes takes nothing");
            let from = now();
            match name {
                "key" => key(VK_A),
                "letter" => letter('x'),
                "wheel" => mouse(MOUSEEVENTF_WHEEL),
                _ => {
                    mouse(MOUSEEVENTF_LEFTDOWN);
                    mouse(MOUSEEVENTF_LEFTUP);
                }
            }
            sleep(400);
            let (at, answer) = done.lock().expect("alone").take().expect("an answer");
            assert_eq!(answer.end, nova_windows::End::Taken, "{name} {n}: {}", answer.text);
            // What the person's own key wrote is not the agent's.
            let agents = |l: &String| l.starts_with("text 101");
            let mut late: Vec<f64> =
                it.log().into_iter().filter(|(t, l)| *t > from && agents(l)).map(|(t, _)| ms(t - from)).collect();
            if ["key", "letter"].contains(&name) {
                late.pop();
            }
            let last = late.last().copied().unwrap_or(0.0);
            println!("{name} {n}: answered after {:.1} ms, last thing done after {last:.1} ms", ms(at - from));
            slowest = [slowest[0].max(ms(at - from)), slowest[1].max(last)];
            assert!(pill().is_none(), "the pill is gone");
            w.windows.give_back(id);
        }
    }
    println!("slowest: answered after {:.1} ms, last thing done after {:.1} ms", slowest[0], slowest[1]);
    assert!(slowest.iter().all(|s| *s < 50.0), "{slowest:?}");
}

fn key(key: VIRTUAL_KEY) {
    let one = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() } },
    };
    ours::in_front(|| send(&[one(KEYBD_EVENT_FLAGS(0)), one(KEYEVENTF_KEYUP)]));
}

/// As the keyboard on the screen, dictation and the picker for signs write: a letter without a key.
fn letter(it: char) {
    let one = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: it as u16, dwFlags: flags, ..Default::default() } },
    };
    ours::in_front(|| send(&[one(KEYEVENTF_UNICODE), one(KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]));
}

/// What a person does beside it takes nothing: other windows, keys that are only held, Alt and Tab.
#[test]
#[ignore = "the real screen"]
fn what_the_person_does_elsewhere_takes_nothing() {
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let mine = Specimen::new("old", &["--at", "900,140"]);
    let id = w.windows.lend(it.id()).unwrap();
    ours::alone();
    to_front(&mine);
    let answer = w.start(id, "for (let n = 0; n < 12; n++) type('Name', 'n' + n); return 'whole'");
    sleep(300);
    key(VK_B);
    mouse(MOUSEEVENTF_LEFTDOWN);
    mouse(MOUSEEVENTF_LEFTUP);
    mouse(MOUSEEVENTF_WHEEL);
    let answer = answer.recv_timeout(Duration::from_secs(20)).expect("an answer");
    assert_eq!((answer.end, answer.text.as_str()), (nova_windows::End::Done, "whole"));
    // Between two programs it is still the agent's, and the press that brings it to the front would take it. Nova gives it
    // up when the turn is over, and so does this.
    w.windows.give_back(id);
    to_front(&it);
    let answer = w.start(id, "for (let n = 0; n < 12; n++) type('Name', 'n' + n); return 'whole'");
    sleep(200);
    [VK_SHIFT, VK_CONTROL].into_iter().for_each(key);
    let answer = answer.recv_timeout(Duration::from_secs(20)).expect("an answer");
    assert_eq!((answer.end, answer.text.as_str()), (nova_windows::End::Done, "whole"));
}

/// What only a real mouse can do: with the person's yes, once, at the right place, and everything is where it was after.
#[test]
#[ignore = "the real screen"]
fn a_step_with_the_persons_mouse_needs_their_yes_and_puts_everything_back() {
    let (w, it) = (World::new(), Specimen::new("bare", &["--size", "420,360"]));
    let mine = Specimen::new("old", &["--at", "900,140"]);
    let id = w.windows.lend(it.id()).unwrap();
    ours::alone();
    // Its pill lies right above it, so it has to lie above whatever else is open.
    on_top(&it);
    to_front(&mine);
    let press = "picture(); mouse({ x: 200, y: 200 }); return 'pressed'";
    // The yes is a press on the pill. That is also what lets us bring a window to the front.
    let yes_after = |answer: &std::sync::mpsc::Receiver<nova_windows::Answer>, meanwhile: &dyn Fn()| {
        let done = it.did().len();
        w.wait_for(|n| matches!(n, News::Mouse(Some(_))));
        // Right after it asks, a press still means "Take back", which stood there. Nobody says yes by accident.
        sleep(700);
        meanwhile();
        let p = room(until("the pill shows", pill));
        let press_at = |x: i32| {
            moves(x, (p.top + p.bottom) / 2);
            mouse(MOUSEEVENTF_LEFTDOWN);
            mouse(MOUSEEVENTF_LEFTUP);
            sleep(60);
        };
        press_at(p.left + 60);
        assert!(answer.try_recv().is_err(), "a press on its words is no answer, and takes nothing");
        assert_eq!(it.did().len(), done, "nothing before the yes");
        press_at(p.right - 30);
        pointer()
    };
    let yes = |answer: &std::sync::mpsc::Receiver<nova_windows::Answer>| yes_after(answer, &|| ());
    let said = |answer: std::sync::mpsc::Receiver<nova_windows::Answer>| {
        answer.recv_timeout(Duration::from_secs(20)).expect("an answer")
    };

    // They move it while it is ours: given up at once, and it stays where they have it.
    let answer = w.start(id, "picture(); mouse({ x: 200, y: 200 }, { times: 3 }); return 'pressed'");
    yes(&answer);
    until("it is ours", || {
        let ended = answer.try_recv().map(|a| a.text);
        assert!(ended.is_err(), "it ended before it was ours: {ended:?}");
        (front() == it.hwnd).then_some(())
    });
    moves(700, 700);
    let answer = said(answer);
    let pressed = it.did().len();
    assert!(answer.text.contains("given up"), "{}", answer.text);
    println!("given up after {pressed} of 6: {:?}", it.did());
    sleep(300);
    assert!(pressed < 6 && it.did().len() == pressed, "{:?}", it.did());
    assert_eq!(pointer(), (700, 700));

    // Something else lies over the place: refused.
    let r = room(it.hwnd);
    let at = format!("{},{}", r.left + 120, r.top + 120);
    let over = Specimen::new("old", &["--at", &at, "--size", "300,300"]);
    // SAFETY: only the order of our own window.
    unsafe {
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let _ = SetWindowPos(over.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, how);
    }
    let answer = w.start(id, press);
    yes(&answer);
    let answer = said(answer);
    assert!(answer.text.contains("something else lies over"), "{}", answer.text);
    assert_eq!((it.did().len(), over.did()), (pressed, vec![]));
    drop(over);

    // The window is another size by the time they say yes, so the place is another too: refused.
    let sized = |wide, high| {
        // SAFETY: only the size of our own window.
        let _ = unsafe { SetWindowPos(it.hwnd, None, 0, 0, wide, high, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) };
    };
    let answer = w.start(id, press);
    yes_after(&answer, &|| sized(560, 480));
    let answer = said(answer);
    assert!(answer.text.contains("looks different"), "{}", answer.text);
    assert_eq!(it.did().len(), pressed, "{:?}", it.did());
    sized(r.right - r.left, r.bottom - r.top);

    // And otherwise: one press, there, and the pointer and the front window are back.
    to_front(&mine);
    let answer = w.start(id, press);
    let before = yes(&answer);
    let answer = said(answer);
    sleep(150);
    let did = it.did().split_off(pressed);
    println!("{}: {:?}, the pointer {before:?} then {:?}", answer.text, did, pointer());
    assert_eq!(answer.end, nova_windows::End::Done, "{}", answer.text);
    let [down, up] = &did[..] else { panic!("{did:?}") };
    // SAFETY: a question about our own window.
    let inside = unsafe {
        let mut p = POINT { x: r.left + 200, y: r.top + 200 };
        let _ = windows::Win32::Graphics::Gdi::ScreenToClient(it.hwnd, &mut p);
        p
    };
    let near = |line: &str, kind: &str| {
        let mut parts = line.split(' ');
        let named = parts.next() == Some(kind);
        let [x, y] = [(); 2].map(|()| parts.next().and_then(|n| n.parse::<i32>().ok()).unwrap_or(-99));
        named && (x - inside.x).abs() <= 9 && (y - inside.y).abs() <= 9
    };
    assert!(near(down, "down") && near(up, "up"), "{down} {up}, wanted {inside:?}");
    assert_eq!(pointer(), before);
    assert_eq!(front(), mine.hwnd, "their window is in front again");
}

/// The guard of every press on a real screen, tried where nobody is. A press goes to whatever lies at the place, as the
/// real one does.
#[test]
fn a_press_meets_only_what_the_test_started() {
    if !hidden("screen::a_press_meets_only_what_the_test_started") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("bare", &["--at", "100,100", "--size", "420,360"]));
    let id = w.windows.lend(it.id()).unwrap();
    let answer = w.start(id, "picture(); mouse({ x: 200, y: 200 })");
    w.wait_for(|n| matches!(n, News::Mouse(Some(_))));
    let p = room(until("the pill shows", pill));
    let at = ((p.left + p.right) / 2, (p.top + p.bottom) / 2);
    let press = |at: (i32, i32)| {
        ours::at(at, || {
            // SAFETY: a press as a message to one of the two windows of this test, on a desktop of its own.
            unsafe {
                let under = WindowFromPoint(POINT { x: at.0, y: at.1 });
                let mut own = POINT { x: at.0, y: at.1 };
                let _ = windows::Win32::Graphics::Gdi::ScreenToClient(under, &mut own);
                let place = LPARAM((own.y << 16 | own.x & 0xffff) as isize);
                SendMessageW(under, WM_LBUTTONDOWN, None, Some(place));
                SendMessageW(under, WM_LBUTTONUP, None, Some(place));
            }
        });
    };
    let refused = |at| {
        let why = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| press(at))).err();
        why.map(|why| why.downcast_ref::<String>().cloned().unwrap_or_default())
    };
    // What we started ourselves feels it.
    let r = room(it.hwnd);
    assert_eq!(refused(((r.left + r.right) / 2, r.bottom - 40)), None);
    assert_eq!(it.did().len(), 2, "{:?}", it.did());

    // The window of somebody else over the pill.
    let place = format!("{},{}", p.left - 20, p.top - 60);
    let other = Specimen::stranger("bare", &["--at", &place, "--size", "700,300"]);
    // SAFETY: only the order of our own window.
    unsafe {
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let _ = SetWindowPos(other.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, how);
    }
    until("it lies over the pill", || {
        // SAFETY: a question about a place.
        (unsafe { WindowFromPoint(POINT { x: at.0, y: at.1 }) } == other.hwnd).then_some(())
    });
    let why = refused(at);
    assert_eq!(other.did(), Vec::<String>::new(), "a press arrived there");
    let why = why.expect("it refuses");
    assert!(why.contains("specimen.exe lies under the pointer") && !why.contains(&other.title), "{why}");
    assert!(answer.try_recv().is_err(), "nothing of it went on to the pill");

    // Once that is gone, our own pill feels it.
    drop(other);
    until("the pill lies free", || {
        // SAFETY: a question about a place.
        (unsafe { WindowFromPoint(POINT { x: at.0, y: at.1 }) } == until("the pill", pill)).then_some(())
    });
    assert_eq!(refused(at), None);
    // The press itself waits first until the hand of whoever uses this computer rests, ten seconds at most.
    answer.recv_timeout(Duration::from_secs(15)).expect("the pill was pressed");
}
