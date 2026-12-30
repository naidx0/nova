//! Real extensions of Chrome in Nova's own pages, by hand: `extends <data> <address> <file or folder> ...`, built with
//! `--features door`. The window comes up on the screen: what lies far from each of them the engine does not draw. Each line on
//! stdin does one thing: `press` its name at the page, `off`, `on`, `gone`. Whoever has the port of `NOVA_PAGES_DOOR` looks into the pages.

#[cfg(windows)]
#[path = "../tests/pages/asks.rs"]
#[allow(dead_code, reason = "each program uses a part of it")]
mod asks;
#[cfg(windows)]
#[path = "../tests/pages/site.rs"]
#[allow(dead_code, reason = "each program uses a part of it")]
mod site;
#[cfg(windows)]
#[path = "../tests/pages/world.rs"]
#[allow(dead_code, reason = "each program uses a part of it")]
mod world;

#[cfg(windows)]
fn main() {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use nova_pages::extension::{door, unpack};
    use nova_pages::{News, Profile};
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    use windows::Win32::UI::WindowsAndMessaging::{
        SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindow,
    };

    // SAFETY: the first thing that this program does.
    _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let words: Vec<_> = std::env::args().skip(1).collect();
    let [data, address, from @ ..] = &*words else { return println!("extends <data> <address> <file or folder> ...") };
    let (w, all) = (world::World::new(Path::new(data)), Path::new(data).join("extensions"));
    // SAFETY: a live window of ours.
    unsafe {
        _ = SetWindowPos(w.window, None, 60, 60, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        _ = ShowWindow(w.window, SW_SHOWNOACTIVATE);
    }
    std::fs::create_dir_all(&all).expect("a folder");
    let mut own = vec![];
    for from in from {
        let it = unpack(Path::new(from), &all.join("new")).expect("an extension");
        std::fs::rename(all.join("new"), all.join(&it.key)).expect("its place");
        println!("{} | {} | {} | {}", door(&it.key), it.name, it.may, it.not);
        own.push((it.key.clone(), all.join(it.key)));
    }
    let on = |all: &[_]| w.pages.extensions(all, |key| println!("{key} does not start"));
    on(&own);
    let (room, begun) = (world::Room::new(w.window), Instant::now());
    let page = w.pages.open(Profile::Mine, address);
    w.until("the page", || w.heard(page, |n| matches!(n, News::Loaded { .. })));
    println!("ready after {} ms", begun.elapsed().as_millis());
    // Two of the four say hello with a page of their maker's site. Without a page in front of somebody that opens nowhere.
    w.wait(Duration::from_secs(2));
    w.pages.place(page, room.place([0, 0, 1000, 800], 1.0, false));
    let (says, lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || std::io::stdin().lines().map_while(Result::ok).try_for_each(|line| says.send(line)));
    loop {
        w.wait(Duration::from_millis(50));
        for (id, news) in w.news.take() {
            if let News::Opened { address, .. } = news {
                println!("beside {}: {address}", id.0);
            }
        }
        match lines.try_recv().as_deref() {
            Ok("press") => own.iter().for_each(|(key, _)| w.pages.press_extension(page, key)),
            Ok("off") => on(&[]),
            Ok("on") => on(&own),
            Ok("gone") => own.iter().for_each(|(key, _)| w.pages.forget_extension(key)),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            _ => {}
        }
    }
}

#[cfg(not(windows))]
fn main() {}
