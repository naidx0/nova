//! What only a real screen can show: the person's own key takes a page from an agent before the page gets it, the
//! pointer changes its shape over a button, and a page is drawn where the window wants it.
//!
//! It presses a real key and moves the real pointer, so it runs only when nobody uses the computer, see `ours`, and
//! it presses only while its own window is in front.

#[path = "../../../nova-windows/tests/windows/ours.rs"]
mod ours;

use std::time::{Duration, Instant};

use crate::world::{Room, World};
use nova_pages::*;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn event(key: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let ki = KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

/// Presses keys and lets them go again, the last one first.
fn press(keys: &[VIRTUAL_KEY]) {
    let down = keys.iter().map(|k| event(*k, KEYBD_EVENT_FLAGS::default()));
    let all: Vec<_> = down.chain(keys.iter().rev().map(|k| event(*k, KEYEVENTF_KEYUP))).collect();
    // SAFETY: well formed events, and none stays down.
    ours::in_front(|| _ = unsafe { SendInput(&all, size_of::<INPUT>() as i32) });
    ours::sent();
}

/// Looks at every eighth pixel of every screen for a colour that nothing else has.
fn loud_pixels() -> usize {
    // SAFETY: the picture is as large as the buffer it is read into.
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let picture = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(memory, picture.into());
        let copied = BitBlt(memory, 0, 0, w, h, Some(screen), x, y, SRCCOPY);
        let head = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut about = BITMAPINFO { bmiHeader: head, ..Default::default() };
        let mut pixels = vec![0u32; (w * h) as usize];
        let lines =
            GetDIBits(memory, picture, 0, h as u32, Some(pixels.as_mut_ptr().cast()), &mut about, DIB_RGB_COLORS);
        SelectObject(memory, old);
        let _ = DeleteObject(picture.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        assert!(copied.is_ok() && lines == h, "no picture of the screen");
        pixels.iter().step_by(8).filter(|p| **p & 0xff_ffff == 0xff_00ff).count()
    }
}

/// Puts the window in front of the person and gives it the keyboard. Says where the pointer was.
fn to_the_front(w: &World) -> POINT {
    let mut was = POINT::default();
    ours::alone();
    // Windows lets a program to the front only when it is pressed, so we press our own empty edge, once it is there.
    // SAFETY: our own window; the pointer goes back to where it was at the end.
    unsafe {
        let _ = GetCursorPos(&mut was);
        // The screen at the far left: questions of the system come up on the main one.
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN) + 60, GetSystemMetrics(SM_YVIRTUALSCREEN) + 100);
        // It can take Windows a moment to put it above the others.
        let mut there = HWND::default();
        for _ in 0..20 {
            let _ = SetWindowPos(w.window, Some(HWND_TOPMOST), x, y, 1000, 800, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let mut edge = POINT { x: 15, y: 15 };
            let _ = ClientToScreen(w.window, &mut edge);
            let _ = SetCursorPos(edge.x, edge.y);
            w.wait(Duration::from_millis(200));
            there = WindowFromPoint(edge);
            if there == w.window {
                break;
            }
        }
        if there != w.window {
            let _ = SetCursorPos(was.x, was.y);
            let (mut class, mut at) = ([0; 64], RECT::default());
            let n = GetClassNameW(there, &mut class) as usize;
            let _ = GetWindowRect(w.window, &mut at);
            let (class, shown) = (String::from_utf16_lossy(&class[..n]), IsWindowVisible(w.window).as_bool());
            let top = GetWindowLongPtrW(w.window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
            panic!("NOT RUN: a {class} lies over our window, which is at {at:?}, shown: {shown}, on top: {top}");
        }
        let button = |flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } },
        };
        let both = [button(MOUSEEVENTF_LEFTDOWN), button(MOUSEEVENTF_LEFTUP)];
        ours::at_pointer(|| _ = SendInput(&both, size_of::<INPUT>() as i32));
        ours::sent();
        w.wait(Duration::from_millis(500));
        assert!(GetForegroundWindow() == w.window, "NOT RUN: our window is not in front");
    }
    was
}

/// A page that nobody sees is closed, or put away when many sleep. The window stays in front, and the page in it keeps
/// the keyboard.
pub fn front() {
    // SAFETY: before any window is made.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let data = tempfile::tempdir().expect("a folder");
    let w = World::new(data.path());
    let room = Room::new(w.window);
    let was = to_the_front(&w);
    let place = || room.place([40, 40, 800, 600], 1.0, false);
    let left = w.open_as(Profile::Mine, "/count");
    w.pages.place(left, place());
    w.pages.keyboard(Some(left));
    w.until("the keyboard", || w.heard(left, |n| *n == News::Focus(true)));
    w.wait(Duration::from_millis(500));
    w.pages.place(left, None);
    let seen = w.open_as(Profile::Mine, "/count");
    w.pages.place(seen, place());
    w.pages.keyboard(Some(seen));
    w.until("the keyboard", || w.heard(seen, |n| *n == News::Focus(true)));
    w.wait(Duration::from_millis(500));
    // As every other window: nothing holds it above the rest.
    // SAFETY: our own window.
    let _ = unsafe { SetWindowPos(w.window, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE) };
    // SAFETY: asks only.
    let is_front = || unsafe { GetForegroundWindow() } == w.window;
    let stays = |time: u64, what: &str| {
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(time) {
            w.breathe();
            if !is_front() {
                println!("LOST: {:?} after {what}", began.elapsed());
                return false;
            }
        }
        true
    };
    assert!(is_front(), "NOT RUN: our window is not in front");
    let mut lost = !stays(18, "the page was left, which sleeps after 15 seconds");
    assert!(w.heard(left, |n| *n == News::Asleep(true)), "it does not sleep");
    if !lost {
        w.pages.close(left);
        lost = !stays(2, "the sleeping page was closed");
    }
    // SAFETY: only moves the pointer back.
    let _ = unsafe { SetCursorPos(was.x, was.y) };
    if lost {
        std::process::exit(1);
    }
    println!("a page fell asleep and was closed, and the window is still in front");
}

pub fn main() {
    // SAFETY: everything is on this thread.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let data = tempfile::tempdir().expect("a folder");
    let w = World::new(data.path());
    let room = Room::new(w.window);
    let page = w.open_as(Profile::Mine, "/keys");
    w.pages.place(page, room.place([40, 30, 800, 600], 1.0, false));

    // Everybody else waits for the screen meanwhile, so it does not wait long itself.
    let was = to_the_front(&w);
    w.pages.keyboard(Some(page));
    w.until("the keyboard", || w.heard(page, |n| *n == News::Focus(true)));

    // The person's key while an agent types.
    let mut slowest = Duration::ZERO;
    for _ in 0..10 {
        let program = r#"while (true) type("Box", "agent")"#.into();
        let answer = w.start(page, Want::Run { program, folder: None }, Duration::from_secs(10));
        w.wait(Duration::from_millis(400));
        assert_eq!(w.pages.holder(page), Holder::Agent(w.agent));
        // SAFETY: asks only.
        assert!(unsafe { GetForegroundWindow() } == w.window, "stopped: our window is no longer in front");
        let pressed = Instant::now();
        press(&[VK_Z]);
        w.until("the end", || answer.borrow().is_some());
        let (at, answer) = answer.take().expect("an answer");
        assert_eq!((answer.end, w.pages.holder(page)), (End::Taken, Holder::Person));
        slowest = slowest.max(at - pressed);
        w.wait(Duration::from_millis(100));
        w.pages.give_back(page);
        let typed = w.does(page, r#"return read("css=#out")"#);
        // The agent types letters of its own; after the person's nothing of the agent's may follow.
        let last = typed
            .rsplit("+ ")
            .find(|k| !k.trim().is_empty())
            .unwrap_or_default()
            .trim_end_matches('+')
            .trim()
            .to_owned();
        assert_eq!(last, "z", "the last key the page saw: ...{}", &typed[typed.len().saturating_sub(60)..]);
        w.pages.leave(page, w.agent);
    }
    // A chord the window keeps for itself reaches the window, not the page, and takes nothing from the agent.
    let program = "pause(1.5); return read('css=#out')".into();
    let answer = w.start(page, Want::Run { program, folder: None }, Duration::from_secs(5));
    w.wait(Duration::from_millis(300));
    // SAFETY: asks only.
    assert!(unsafe { GetForegroundWindow() } == w.window, "stopped: our window is no longer in front");
    press(&[VK_CONTROL, VK_T]);
    w.until("the end", || answer.borrow().is_some());
    let (_, answer) = answer.take().expect("an answer");
    let heard = w.heard(page, |n| matches!(n, News::Chord { key: 0x54, ctrl: true, .. }));
    assert!(heard && answer.end == End::Done && !answer.text.to_lowercase().ends_with("t+"), "{heard} {answer:?}");
    println!("a chord of the window: heard by the window, not by the page, and the agent goes on");
    println!(
        "the person's key: 10 of 10 stopped the program, slowest {slowest:?}, and it was the last key the page saw"
    );

    // The pointer over a button, and where the page is drawn.
    w.pages.go(page, &w.site.at("/spot"));
    w.until("the button", || w.heard(page, |n| matches!(n, News::Title(t) if t == "/spot")));
    w.wait(Duration::from_millis(500));
    let at = w.does(page, "return read('css=#at')");
    w.pages.leave(page, w.agent);
    let (x, y) = at.split_once(' ').expect("two numbers");
    let (x, y) = (x.parse::<f64>().expect("x") as i32, y.parse::<f64>().expect("y") as i32);
    let mut corner = POINT { x: 40, y: 30 };
    // SAFETY: our own window.
    unsafe {
        let _ = ClientToScreen(w.window, &mut corner);
        let _ = SetCursorPos(corner.x + x, corner.y + y);
    }
    let over = |at| Mouse { does: Does::Move, at, held: [false; 3], ctrl: false, shift: false };
    w.pages.mouse(page, over((x - 3, y)));
    w.pages.mouse(page, over((x, y)));
    w.wait(Duration::from_millis(500));
    let shapes: Vec<_> =
        w.news.borrow().iter().filter_map(|(_, n)| if let News::Cursor(c) = n { Some(*c) } else { None }).collect();
    // SAFETY: as above.
    unsafe {
        let _ = SetCursorPos(was.x, was.y);
    }
    println!("pointer shapes heard: {shapes:?}");
    assert!(shapes.contains(&32649), "no hand over the button");

    let mut frame = RECT::default();
    // SAFETY: as above.
    unsafe {
        let _ = GetWindowRect(w.window, &mut frame);
    }

    // A page that an agent uses out of sight is nowhere on the screen; in the window it is.
    let hidden = w.open("/loud");
    let _working = w.start(hidden, Want::Run { program: "pause(8)".into(), folder: None }, Duration::from_secs(10));
    w.wait(Duration::from_millis(1500));
    let out_of_sight = loud_pixels();
    w.pages.place(page, None);
    w.pages.place(hidden, room.place([40, 30, 800, 600], 1.0, false));
    w.wait(Duration::from_millis(700));
    let in_the_window = loud_pixels();
    println!("pixels of a page out of sight: {out_of_sight}, of the same page in the window: {in_the_window}");
    assert!(out_of_sight == 0 && in_the_window > 100, "a page out of sight shows");
    println!("all good; window at {frame:?}");
    if std::env::args().any(|a| a == "--stay") {
        w.wait(Duration::from_secs(5));
    }
}
