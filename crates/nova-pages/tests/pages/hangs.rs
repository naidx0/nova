//! What a page asked for comes, however long it takes and whoever looks at another one meanwhile.

use std::time::{Duration, Instant};

use nova_pages::*;

use crate::world;
use crate::world::World;

/// As in `agent.rs`.
#[cfg(target_os = "macos")]
pub const ALL: &[(&str, fn())] = &[
    ("what_a_page_waits_for_comes_also_when_it_slept", what_a_page_waits_for_comes_also_when_it_slept),
    ("a_site_that_takes_long_comes_also_behind_another_tab", a_site_that_takes_long_comes_also_behind_another_tab),
];

fn hears(w: &World, page: PageId, news: &News) {
    // A page sleeps after 15 s, and later when it still loads.
    let end = Instant::now() + Duration::from_secs(60);
    while !w.heard(page, |n| n == news) {
        assert!(Instant::now() < end, "waited for {news:?}; heard {:?}", w.news.borrow());
        w.wait(Duration::from_millis(50));
    }
}

fn title(w: &World, page: PageId, says: &str) {
    hears(w, page, &News::Title(says.into()));
}

/// The site answers after 25 s, and the page sleeps before that.
#[cfg_attr(windows, test)]
fn what_a_page_waits_for_comes_also_when_it_slept() {
    let (_data, w) = world();
    let page = w.open_as(Profile::Mine, "/holds-on");
    title(&w, page, "has it");
    hears(&w, page, &News::Asleep(true));
    w.looks(page);
    title(&w, page, "it came");
}

/// The same for the first word of a site, behind another tab.
#[cfg_attr(windows, test)]
fn a_site_that_takes_long_comes_also_behind_another_tab() {
    let (_data, w) = world();
    let page = w.pages.open(Profile::Mine, &w.site.at("/late-word"));
    hears(&w, page, &News::Loaded { ok: true });
    title(&w, page, "/late-word");
}
