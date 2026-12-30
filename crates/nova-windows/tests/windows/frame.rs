//! The frame, the pill and the pointer lie right above the window, whatever is above or below it, and go with it.

use std::time::{Duration, Instant};

use nova_windows::*;
use windows::Win32::Foundation::{HWND, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HSTRING;

use crate::numbers::middle;
use crate::screen::pill;
use crate::world::{Specimen, World, hidden, until};

/// Those of our windows that show, from the top: `frame`, `pill`, `hand`, `it`, `other`.
fn order(it: &Specimen, other: &Specimen) -> Vec<&'static str> {
    let mut all = vec![];
    // SAFETY: questions about the order of windows. Only our own are looked at any closer.
    unsafe {
        let mut next = GetTopWindow(None);
        while let Ok(at) = next {
            let (mut process, mut class, mut length) = (0, [0; 64], 0);
            GetWindowThreadProcessId(at, Some(&mut process));
            if process == std::process::id() {
                length = GetClassNameW(at, &mut class) as usize;
            }
            let name = match at {
                at if at == it.hwnd => "it",
                at if at == other.hwnd => "other",
                _ => match String::from_utf16_lossy(&class[..length]).as_str() {
                    "nova-windows-frame" => "frame",
                    "nova-windows-pill" => "pill",
                    "nova-windows-hand" => "hand",
                    _ => "",
                },
            };
            if !name.is_empty() && IsWindowVisible(at).as_bool() {
                all.push(name);
            }
            next = GetWindow(at, GW_HWNDNEXT);
        }
    }
    all
}

/// Right above it is the frame, then the pill, then the pointer with its ring and its words, and `last` is the lowest of
/// all.
fn right(order: &[&str], last: &str) -> bool {
    // While windows change places one of them can be passed over.
    let Some(at) = order.iter().position(|it| *it == "it") else { return false };
    let mine = ["hand", "hand", "hand", "pill", "frame", "frame", "frame", "frame"];
    order.len() == 10 && order[..at].ends_with(&mine) && order.last() == Some(&last)
}

/// What happens to one of the two (`true`: the lent one), and which of them is the lowest then.
type Case = (&'static str, bool, Goes, &'static str);

#[derive(Clone, Copy, PartialEq)]
enum Goes {
    Nowhere,
    /// Above all others for good.
    Up,
    /// Over all that are as usual.
    Over,
}

fn go(it: &Specimen, goes: Goes) {
    let after = |place: HWND| {
        // SAFETY: tells our own window, and asks how it is.
        unsafe {
            SendMessageW(it.hwnd, WM_APP + 1, Some(WPARAM(place.0 as usize)), None);
            WINDOW_EX_STYLE(GetWindowLongW(it.hwnd, GWL_EXSTYLE) as u32).contains(WS_EX_TOPMOST)
        }
    };
    if goes != Goes::Nowhere {
        // Windows does not let it up at once from behind others; it does after a step back.
        until("it is always on top", || (after(HWND_TOPMOST) || after(HWND_NOTOPMOST)).then_some(()));
    }
    if goes == Goes::Over {
        after(HWND_NOTOPMOST);
    }
}

fn follows(cases: &[Case]) {
    let (w, it, other) = (World::new(), Specimen::new("old", &[]), Specimen::new("old", &["--at", "300,300"]));
    let id = w.windows.lend(it.id()).unwrap();
    let answer = w.start(id, "pause(15)");
    for (what, first, goes, last) in cases {
        go(if *first { &it } else { &other }, *goes);
        let mut seen = vec![];
        // On a busy computer the frame and the pill take more than a second to be drawn for the first time.
        for _ in 0..800 {
            seen = order(&it, &other);
            if right(&seen, last) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        println!("{what}: {seen:?}");
        assert!(right(&seen, last), "{what}: {seen:?}");
    }
    w.windows.take(id);
    assert_eq!(answer.recv().unwrap().end, End::Taken);
    until("they are gone", || (order(&it, &other).len() == 2).then_some(()));
}

#[test]
fn they_lie_right_above_it_and_go_when_it_is_over() {
    if hidden("frame::they_lie_right_above_it_and_go_when_it_is_over") {
        follows(&[("the other one lies over it", true, Goes::Nowhere, "it")]);
    }
}

fn room(it: HWND) -> RECT {
    let mut room = RECT::default();
    // SAFETY: writes one rectangle.
    let _ = unsafe { GetWindowRect(it, &mut room) };
    room
}

/// One of the small windows of this program.
fn small(class: &str, name: &str) -> Option<HWND> {
    let (class, name, mut at) = (HSTRING::from(class), HSTRING::from(name), None);
    // SAFETY: looks through the windows that are there. Another test may have some of the same kind.
    unsafe {
        while let Ok(it) = FindWindowExW(None, at, &class, &name) {
            let mut process = 0;
            GetWindowThreadProcessId(it, Some(&mut process));
            if process == std::process::id() {
                return Some(it);
            }
            at = Some(it);
        }
    }
    None
}

/// Seen at any moment, the pill is where the frame is, and both are at the window a moment after it has moved.
#[test]
fn they_go_with_it_and_never_come_apart() {
    if !hidden("frame::they_go_with_it_and_never_come_apart") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    let answer = w.start(id, "press('Save'); pause(15)");
    let pill = until("the pill shows", pill);
    until("it is pressed", || (it.did() == ["save"]).then_some(()));
    let side = small("nova-windows-frame", "").expect("a frame");
    let apart = |from: HWND, to: HWND| loop {
        let (a, b) = (room(from), room(to));
        // One may move between the two looks.
        if room(from) == a {
            break (b.left - a.left, b.top - a.top);
        }
    };
    let (still, mine) = (apart(pill, side), apart(it.hwnd, side));
    let (from, mut looks, mut took) = (room(it.hwnd), 0, vec![]);
    for n in 1..=40 {
        let goes = Instant::now();
        let how = SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER;
        // SAFETY: moves our own window.
        unsafe { SetWindowPos(it.hwnd, None, from.left + n * 9, from.top + n * 3, 0, 0, how) }.unwrap();
        until("they are at the window", || {
            assert_eq!(apart(pill, side), still, "the pill and the frame came apart");
            looks += 1;
            (apart(it.hwnd, side) == mine).then_some(())
        });
        took.push(goes.elapsed().as_secs_f64() * 1000.0);
    }
    // The slowest of them says more about how busy the computer is.
    let (usual, slowest) = middle(took);
    println!("{looks} looks, at the window {usual:.1} ms after it moved, at most {slowest:.1}");
    assert!(usual < 30.0, "{usual} ms");
    w.windows.take(id);
    assert_eq!(answer.recv().unwrap().end, End::Taken);
}

/// The way of the pointer, dot by dot: out of the pill, to each thing, without a jump.
#[test]
fn the_pointer_glides_to_each_thing() {
    if !hidden("frame::the_pointer_glides_to_each_thing") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    let answer = w.start(id, "press('Save'); pause(0.6); type('Notes', 'Two of each'); pause(0.8)");
    let hand = until("the pointer", || small("nova-windows-hand", "hand"));
    // When it was seen there, where that is, and when it was last seen elsewhere: a look can come late, and it went between both.
    let (mut way, from, mut looked) = (Vec::<(f64, RECT, f64)>::new(), Instant::now(), 0.0);
    while answer.try_recv().is_err() {
        let looks = from.elapsed().as_secs_f64();
        let at = room(hand);
        if way.last().is_none_or(|(_, last, _)| *last != at) {
            way.push((from.elapsed().as_secs_f64(), at, looked));
        }
        looked = looks;
        std::thread::sleep(Duration::from_millis(1));
    }
    let form = room(it.hwnd);
    let there: Vec<_> = way.iter().filter(|(_, at, _)| at.left > form.left - 200).collect();
    let at = |n: usize| (f64::from(there[n].1.left), f64::from(there[n].1.top));
    let ms = |n: usize| (there[n].0 - there[0].0) * 1000.0;
    let all: Vec<_> = (0..there.len()).map(|n| format!("{:.0}:{},{}", ms(n), at(n).0, at(n).1)).collect();
    println!("{}", all.join(" "));
    let (mut longest, mut fastest) = (0.0f64, 0.0f64);
    for n in 1..there.len() {
        let (step, time) = ((at(n).0 - at(n - 1).0).hypot(at(n).1 - at(n - 1).1), there[n].0 - there[n - 1].2);
        longest = longest.max(step);
        fastest = fastest.max(step / time.max(0.004));
    }
    println!("{} places, the longest step {longest:.0} dots, at most {fastest:.0} dots a second", there.len());
    assert!(there.len() > 20, "it was only at {} places", there.len());
    // 560 dots from the pill to the button in 300 ms are at most 6000 a second. A busy computer leaves pictures out, and
    // then the next one is where the clock says.
    assert!(fastest < 14_000.0 && longest < 280.0, "it jumped");
    let (x, y) = at(there.len() - 1);
    let (x, y) = (x - f64::from(form.left), y - f64::from(form.top));
    println!("it ends at {x:.0}, {y:.0} of the window");
    assert!((230.0..300.0).contains(&x) && (100.0..190.0).contains(&y), "at the end of the field for notes: {x} {y}");
    assert_eq!(it.did().first().map(String::as_str), Some("save"));
}

/// The pill says that Nova is using the window. Once the agent has asked the person to go on, that is not so.
#[test]
fn they_go_when_the_agent_asks_the_person_to_go_on() {
    if !hidden("frame::they_go_when_the_agent_asks_the_person_to_go_on") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    let answer = w.start(id, "press('Save'); pause(1); yourTurn('Sign in, please.')");
    until("the pill shows", pill);
    assert_eq!(answer.recv().unwrap().end, End::YourTurn);
    assert_eq!(w.windows.holder(id), Some(Holder::Person));
    until("nothing of ours lies there any more", || (!order(&it, &it).iter().any(|n| *n != "it")).then_some(()));
    // And they come back with the agent.
    w.windows.give_back(id);
    let _answer = w.start(id, "press('Save'); pause(5)");
    until("the pill shows again", pill);
}

/// Made small it takes the frame and the pill along, the agent goes on, and Nova hears why the picture stands still.
#[test]
fn made_small_it_takes_them_along_and_says_so() {
    if !hidden("frame::made_small_it_takes_them_along_and_says_so") {
        return;
    }
    let (w, it) = (World::new(), Specimen::new("old", &[]));
    let id = w.windows.lend(it.id()).unwrap();
    let answer = w.start(id, "for (let n = 0; ; n++) type('Name', 'n' + n)");
    until("the pill shows", pill);
    let shows = |how| {
        // SAFETY: our own window.
        let _ = unsafe { ShowWindowAsync(it.hwnd, how) };
    };
    shows(SW_SHOWMINNOACTIVE);
    w.wait_for(|news| *news == News::Small(true));
    until("they go along", || pill().is_none().then_some(()));
    let done = it.did().len();
    until("the agent goes on", || (it.did().len() > done + 2).then_some(()));
    shows(SW_SHOWNOACTIVATE);
    w.wait_for(|news| *news == News::Small(false));
    until("they are back", pill);
    w.windows.take(id);
    assert_eq!(answer.recv().unwrap().end, End::Taken);
}

/// On a desktop that nobody sees Windows puts nothing always on top.
#[test]
#[ignore = "the real screen"]
fn they_lie_right_above_it_wherever_it_goes() {
    assert!(hidden(""), "NOVA_SCREEN=1");
    follows(&[
        ("the other one lies over it", true, Goes::Nowhere, "it"),
        ("it goes over the other one", true, Goes::Over, "other"),
        ("it is above all others for good", true, Goes::Up, "other"),
        ("it is a window as any again", true, Goes::Over, "other"),
        ("the other one goes over it", false, Goes::Over, "it"),
        ("the other one is above all others for good", false, Goes::Up, "it"),
        ("it is so, too, and over it", true, Goes::Up, "other"),
    ]);
}
