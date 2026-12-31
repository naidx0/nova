//! When no page was open for ten minutes the empty one goes that was made ahead, and the engine with it. Here that takes a moment.

use std::time::{Duration, Instant};

use nova_pages::*;

use crate::world::{ACCOUNT, Room, World};

const SOON: Duration = Duration::from_millis(700);
/// The engine ends within a second after that. It is given far longer than it needs before it counts as one that stays.
const LONG: Duration = Duration::from_secs(6);

fn runs(w: &World) -> bool {
    !w.engine_processes().is_empty()
}

/// The empty page is there, and nothing else.
fn is_ready(w: &World) {
    w.clear();
    w.pages.warm();
    w.until("the empty page", || w.news.borrow().iter().any(|(_, n)| *n == News::Ready));
    assert!(runs(w), "the engine is there to be seen");
}

fn goes(w: &World) {
    w.until("the end of the engine", || !runs(w));
    assert!(w.pages.went_idle() && !w.pages.went_idle(), "it says so once");
}

fn stays(w: &World, why: &str) {
    w.wait(LONG);
    assert!(runs(w) && !w.pages.went_idle(), "{why}");
}

fn sees(w: &World, address: &str) -> String {
    let page = w.pages.open(Profile::Mine, address);
    w.until("the page", || w.heard(page, |n| matches!(n, News::Loaded { .. })));
    let said = w.does(page, r#"return read("css=#who")"#);
    w.pages.close(page);
    said
}

#[test]
fn the_empty_page_goes_with_the_engine_and_the_next_one_finds_everything() {
    let (_data, w) = crate::world();
    let page = w.open_as(Profile::Mine, "/quiet");
    is_ready(&w);
    w.pages.idle_after(SOON);
    stays(&w, "a page is open");
    // It keeps something on the way there that no page of it ever looked at.
    let other = w.pages.open(Profile::Mine, &format!("http://localhost:{}/by-way", w.site.port));
    w.until("the other site", || w.heard(other, |n| matches!(n, News::Address(a) if a.ends_with("/one"))));
    w.pages.warm();
    w.pages.close(other);
    w.pages.close(page);
    goes(&w);
    let way = format!("http://localhost:{}/me", w.site.port);
    assert_eq!(sees(&w, &w.site.at("/me")), "room=8c1", "they are signed in as before");
    assert_eq!(sees(&w, &way), "way=5", "and has what was kept on the way");
    // Whoever points at what opens a page has one ready again, and that one goes too.
    is_ready(&w);
    goes(&w);
}

#[test]
fn the_empty_page_stays_while_a_tab_has_a_page_that_is_not_loaded() {
    let (_data, w) = crate::world();
    w.pages.idle_after(SOON);
    w.pages.stays_ready(true);
    is_ready(&w);
    stays(&w, "a tab has a page");
    w.pages.stays_ready(false);
    goes(&w);
}

#[test]
fn a_page_of_an_agent_that_sleeps_and_one_within_an_answer_keep_the_engine() {
    let (_data, w) = crate::world();
    let its = w.open_as(ACCOUNT, "/count");
    w.pages.idle_after(SOON);
    is_ready(&w);
    w.until("its sleep", || w.heard(its, |n| *n == News::Asleep(true)));
    stays(&w, "an agent has a page");
    let small = w.pages.open(ACCOUNT, &shut_in("<p>Small", "", &[], 640).expect("it is short"));
    w.until("the small page", || w.heard(small, |n| *n == News::Ready));
    w.pages.close(its);
    stays(&w, "one stands in an answer");
    w.pages.close(small);
    goes(&w);
}

#[test]
fn what_comes_down_comes_to_its_end_before_the_engine_goes() {
    let (data, w) = crate::world();
    let page = w.open_as(Profile::Mine, "/huge");
    let has = |so: fn(&Download) -> bool| w.heard(page, |n| matches!(n, News::Download { state, .. } if so(state)));
    w.pages.idle_after(Duration::from_millis(1));
    is_ready(&w);
    w.pages.close(page);
    w.until("half of it", || has(|it| matches!(it, Download::Comes(50..))));
    w.until("its end", || has(|it| matches!(it, Download::Done | Download::Stopped)));
    let file = data.path().join("down").join("huge.bin");
    assert_eq!(std::fs::metadata(file).map(|it| it.len()).ok(), Some(700_000));
    goes(&w);
}

/// From the press to the first picture of a small page: with the empty page there as today, with nothing there and the
/// pointer on it 300 ms before, and with nothing there and a key. It claims nothing.
#[test]
#[ignore = "it only measures"]
fn what_the_first_page_takes_after_a_long_rest() {
    const TIMES: usize = 20;
    // The window begins 20 ms after the pointer came.
    const AHEAD: Duration = Duration::from_millis(280);
    const WAYS: [&str; 3] =
        ["the empty page is there", "nothing there, pointer 300 ms before", "nothing there, by key"];
    let (_data, w) = crate::world();
    let room = Room::new(w.window);
    let cools = || {
        w.pages.idle_after(Duration::from_millis(1));
        w.pages.warm();
        w.until("the end of the engine", || !runs(&w));
        w.pages.idle_after(Duration::from_secs(600));
        w.wait(Duration::from_secs(1));
    };
    cools();
    let mut took: [Vec<[f64; 2]>; 3] = Default::default();
    // The first turn reads the engine from the disk and counts for nobody.
    for turn in 0..=TIMES {
        for way in (0..3).map(|at| (at + turn) % 3) {
            w.clear();
            match way {
                0 => {
                    w.pages.warm();
                    // An engine that is busy says no, and is asked again a quarter of a minute later.
                    let slept = || w.news.borrow().iter().any(|(_, n)| *n == News::Asleep(true));
                    let end = Instant::now() + Duration::from_secs(60);
                    while !slept() && Instant::now() < end {
                        w.breathe();
                    }
                    assert!(slept(), "the empty page never slept");
                }
                1 => {
                    w.pages.warm();
                    w.wait(AHEAD);
                }
                _ => {}
            }
            let began = Instant::now();
            let page = w.pages.open(Profile::Mine, &w.site.at("/count"));
            let held = began.elapsed();
            w.pages.place(page, room.place([0, 0, 1000, 800], 1.0, false));
            w.pages.watch(page, Some(Watch { wide: 400, high: 300, every: Duration::from_millis(16) }));
            w.until("its first picture", || w.heard(page, |n| matches!(n, News::Seen { .. })));
            if turn > 0 {
                took[way].push([began.elapsed(), held].map(|it| it.as_secs_f64() * 1000.0));
            }
            w.pages.close(page);
            cools();
        }
    }
    println!(
        "| before the press | ms to the first picture, middle | quickest | slowest | the window stood still, middle |"
    );
    println!("|---|---:|---:|---:|---:|");
    for (name, all) in WAYS.iter().zip(&took) {
        let sorted = |at: usize| {
            let mut all: Vec<_> = all.iter().map(|it| it[at]).collect();
            all.sort_by(f64::total_cmp);
            all
        };
        let (first, held) = (sorted(0), sorted(1));
        let (middle, last) = (TIMES / 2, TIMES - 1);
        println!("| {name} | {:.0} | {:.0} | {:.0} | {:.0} |", first[middle], first[0], first[last], held[middle]);
        println!("EACH {name}: {:.0?}", all.iter().map(|it| it[0]).collect::<Vec<_>>());
    }
}

/// Now and then a page by key came only after five seconds, right after the engine had gone. Who was still there meanwhile?
#[test]
#[ignore = "it only measures"]
fn what_holds_up_the_first_page_after_the_engine_went() {
    let (data, w) = crate::world();
    let room = Room::new(w.window);
    let cookies = data.path().join("EBWebView").join("WV2Profile_mine").join("Network").join("Cookies");
    let free = || {
        use std::os::windows::fs::OpenOptionsExt;
        let one = std::fs::OpenOptions::new().read(true).share_mode(0).open(&cookies);
        one.map_or_else(|why| format!("{why}"), |_| "free".into())
    };
    for turn in 0..60 {
        w.pages.idle_after(Duration::from_millis(1));
        w.pages.warm();
        w.until("the end of the engine", || !runs(&w));
        w.pages.idle_after(Duration::from_secs(600));
        w.wait(Duration::from_millis([20, 200, 1000][turn % 3]));
        let (was, others) = (free(), w.all_engines());
        w.clear();
        let began = Instant::now();
        let page = w.pages.open(Profile::Mine, &w.site.at("/count"));
        w.pages.place(page, room.place([0, 0, 1000, 800], 1.0, false));
        w.pages.watch(page, Some(Watch { wide: 400, high: 300, every: Duration::from_millis(16) }));
        let (mut lines, mut had, mut heard) = (vec![], (String::new(), vec![]), 0);
        w.until("its first picture", || {
            let at = began.elapsed().as_millis();
            let now = (if at > 600 { free() } else { String::new() }, w.all_engines());
            if now != had {
                lines.push(format!("{at}: {now:?}"));
                had = now;
            }
            for (_, news) in w.news.borrow().iter().skip(heard) {
                heard += 1;
                lines.push(format!("{at}: {}", format!("{news:?}").chars().take(90).collect::<String>()));
            }
            w.heard(page, |n| matches!(n, News::Seen { .. }))
        });
        let took = began.elapsed().as_millis();
        println!("EACH {turn} {took} ms, before: {was} {others:?}");
        if took > 1000 || turn < 2 {
            println!("SLOW {}", lines.join("\nSLOW "));
        }
        w.pages.close(page);
    }
}

/// The first page after a start of Nova, as everybody has it each day: each time a new Nova on the same folder. How often does
/// the engine wait for five seconds, and does it with one of these words less?
#[test]
#[ignore = "it only measures"]
fn how_often_the_first_page_of_a_start_waits() {
    const WAYS: [&str; 5] = [
        "",
        "--no-proxy-server",
        "--disable-gpu",
        "--disable-background-networking",
        "--disable-features=SpareRendererForSitePerProcess",
    ];
    let data = tempfile::tempdir().expect("a folder");
    let mut took: [Vec<u128>; 5] = Default::default();
    for turn in 0..=30 {
        for way in (0..WAYS.len()).map(|at| (at + turn) % WAYS.len()) {
            // SAFETY: this test has its process for itself, and no engine runs now.
            unsafe { std::env::set_var("NOVA_PAGES_SWITCHES", WAYS[way]) };
            let w = World::new(data.path());
            let began = Instant::now();
            let page = w.pages.open(Profile::Mine, &w.site.at("/count"));
            w.until("the page", || w.heard(page, |n| matches!(n, News::Loaded { .. })));
            if turn > 0 {
                took[way].push(began.elapsed().as_millis());
            }
            drop(w);
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    for (way, all) in WAYS.iter().zip(&took) {
        let slow = all.iter().filter(|it| **it > 2_000).count();
        println!("EACH '{way}': {slow} of {} took more than two seconds: {all:?}", all.len());
    }
}
