//! What is told of how a page came, in the engine itself. The same on every system.

use std::time::Duration;

use nova_pages::*;

use crate::world;
use crate::world::World;

/// As in `agent.rs`.
#[cfg(target_os = "macos")]
pub const ALL: &[(&str, fn())] = &[
    ("a_load_says_how_long_one_waited_and_for_what", a_load_says_how_long_one_waited_and_for_what),
    ("a_load_tells_nothing_of_a_door", a_load_tells_nothing_of_a_door),
];

fn took(w: &World, id: PageId) -> Option<Load> {
    let news = w.news.borrow();
    news.iter().rev().find_map(|(page, news)| match news {
        News::Took(load) if *page == id => Some((**load).clone()),
        _ => None,
    })
}

/// It says early that it is there, and goes on behind that: it asks twice for something that comes after 1.2 s, and works
/// 0.6 s between.
#[cfg_attr(windows, test)]
fn a_load_says_how_long_one_waited_and_for_what() {
    let kept = tempfile::tempdir().expect("a folder");
    let net = kept.path().join("net.json");
    // SAFETY: PROBE
    unsafe { std::env::set_var("NOVA_PAGES_NET", &net) };
    let (_data, w) = world();
    nova_pages::probe("world");
    let page = w.open_as(Profile::Mine, "/late-mail?token=8c1");
    nova_pages::probe("opened");
    w.until("it is whole", || took(&w, page).is_some());
    let it = took(&w, page).expect("it is whole");
    let ms = |n| Duration::from_millis(n);
    if it.answer.is_none_or(|answer| answer >= ms(3_000)) {
        drop(w);
        crate::net_tells(&net);
        panic!("PROBE {it:?}");
    }
    assert!(it.whole >= ms(3_000) && it.whole < ms(15_000), "{it:?}");
    assert!(it.answer.is_some_and(|answer| it.engine <= answer && answer < ms(3_000)), "{it:?}");
    assert!(it.spent.net >= ms(1_800) && it.spent.page >= ms(200), "{it:?}");
    assert_eq!(it.spent.nova + it.spent.net + it.spent.page + it.spent.person, it.whole);
    // Where the engine is that of Windows, it asks for the icon by itself.
    assert_eq!(it.requests, if cfg!(windows) { 4 } else { 3 }, "{it:?}");
    assert!(it.busy.is_some_and(|it| (0.0..=1.0).contains(&it)), "{it:?}");
    assert_eq!(it.site, format!("127.0.0.1:{}", w.site.port), "no word of the rest of its address");
    // The next one is one of its own, and its program is there already.
    w.clear();
    w.pages.go(page, &w.site.at("/one"));
    w.until("the next one", || took(&w, page).is_some());
    let it = took(&w, page).expect("the next one");
    assert!(!it.cold && it.whole < ms(3_000), "{it:?}");
}

#[cfg_attr(windows, test)]
fn a_load_tells_nothing_of_a_door() {
    let (_data, w) = world();
    let page = w.open_as(Profile::Mine, "/sign-in");
    w.until("the door", || w.heard(page, |n| matches!(n, News::Loaded { ok: true })));
    w.wait(Duration::from_secs(4));
    assert_eq!(took(&w, page), None);
}
