//! What of an address is written down, on made-up sites: whole where nothing ever stood in a password field of the page that
//! led there, and without its end everywhere else.

use nova_pages::*;

use crate::world::{Data, World};

/// As in `agent.rs`.
#[cfg(target_os = "macos")]
pub const ALL: &[(&str, fn())] = &[
    (
        "the_lines_of_a_search_a_shop_a_forum_and_films_stay_whole",
        the_lines_of_a_search_a_shop_a_forum_and_films_stay_whole,
    ),
    ("what_somebody_opens_stays_whole_also_where_it_leads_on", what_somebody_opens_stays_whole_also_where_it_leads_on),
    (
        "what_stood_in_a_password_field_is_cut_whoever_put_it_there",
        what_stood_in_a_password_field_is_cut_whoever_put_it_there,
    ),
    (
        "a_link_for_a_tab_of_its_own_is_cut_by_the_page_it_stands_on",
        a_link_for_a_tab_of_its_own_is_cut_by_the_page_it_stands_on,
    ),
    (
        "a_cut_address_leads_to_no_whole_one_with_the_same_in_it",
        a_cut_address_leads_to_no_whole_one_with_the_same_in_it,
    ),
    ("a_sign_in_link_is_cut_whoever_opens_it", a_sign_in_link_is_cut_whoever_opens_it),
];

const PASS: &str = "tiger-4711-ada";

fn here() -> (Data, World) {
    let data = Data::new();
    let world = World::new(data.path());
    (data, world)
}

fn at(w: &World, page: PageId) -> String {
    w.pages.at(page).unwrap_or_default()
}

/// The word of the page before can come a moment after the next one is there.
fn is_whole(w: &World, page: PageId, path: &str) {
    let whole = w.site.at(path);
    w.until(&format!("{path} to be there"), || at(w, page) == whole);
    w.until(&format!("{path} to be written whole"), || written(&whole) == whole);
}

/// That moment is over.
fn is_cut(w: &World, page: PageId, part: &str) {
    w.until(&format!("{part} to be there"), || at(w, page).contains(part));
    w.wait(std::time::Duration::from_millis(900));
    let whole = at(w, page);
    assert!(whole.contains(part) && !written(&whole).contains(['?', '#']), "{whole}: {}", written(&whole));
}

#[cfg_attr(windows, test)]
fn the_lines_of_a_search_a_shop_a_forum_and_films_stay_whole() {
    let (_data, w) = here();
    let steps: [(&str, &[(&str, &str)]); 4] = [
        (
            "/find",
            &[
                (r#"type("Search", "red fish"); press("Find")"#, "/found?q=red+fish"),
                (r#"press("Page 2")"#, "/found?q=red+fish&page=2"),
            ],
        ),
        // Its form to sign in stands on every page, and nobody writes in it.
        (
            "/shop",
            &[
                (r#"press("Tea")"#, "/shop?kind=tea"),
                (r#"press("Next page")"#, "/shop?kind=tea&page=2"),
                (r#"press("Reviews")"#, "/shop?kind=tea&page=2#reviews"),
            ],
        ),
        ("/forum", &[(r#"press("Fish")"#, "/topic?f=2&t=9"), (r#"press("Last")"#, "/topic?f=2&t=9&start=40#p17")]),
        // It never loads another page.
        (
            "/films",
            &[(r#"press("One film")"#, "/films?v=abc123"), (r#"press("Another film")"#, "/films?v=def456&t=30")],
        ),
    ];
    for (site, steps) in steps {
        let page = w.open(site);
        for (does, to) in steps {
            w.does(page, does);
            is_whole(&w, page, to);
        }
    }
}

#[cfg_attr(windows, test)]
fn what_somebody_opens_stays_whole_also_where_it_leads_on() {
    let (_data, w) = here();
    for path in ["/words?topic=5", "/words?topic=6#end"] {
        let page = w.open(path);
        is_whole(&w, page, path);
    }
    // In a new tab, and from a page that is there.
    let page = w.open_as(Profile::Mine, &format!("/leads-on?{}", w.site.at("/words?topic=7")));
    is_whole(&w, page, "/words?topic=7");
    w.pages.go(page, &w.site.at(&format!("/leads-on?{}", w.site.at("/words?topic=8"))));
    is_whole(&w, page, "/words?topic=8");
}

#[cfg_attr(windows, test)]
fn what_stood_in_a_password_field_is_cut_whoever_put_it_there() {
    let (_data, w) = here();
    // An agent writes it, and presses.
    let page = w.open("/careless");
    w.does(page, &format!(r#"type("Name", "ada"); type("Password", "{PASS}"); press("Sign in")"#));
    is_cut(&w, page, "p=");
    // The site itself: it fills in and sends, fills in and takes out again, or changes its address and stays.
    for path in ["/fills-itself", "/fills-and-clears", "/fills-and-stays"] {
        let page = w.open(path);
        is_cut(&w, page, PASS);
    }
    // In a frame of another site, that leads the whole page on.
    let page = w.open("/around-a-door");
    w.does(page, &format!(r#"type("Password", "{PASS}"); press("Go in")"#));
    is_cut(&w, page, PASS);
    // In a part of the page that looks shut from outside.
    let page = w.open("/door-in-a-shade");
    is_cut(&w, page, PASS);
}

#[cfg_attr(windows, test)]
fn a_link_for_a_tab_of_its_own_is_cut_by_the_page_it_stands_on() {
    let (_data, w) = here();
    let beside = |path: &str| {
        w.clear();
        let page = w.open(path);
        w.does(page, r#"press("Beside")"#);
        let new = || {
            let all = w.news.borrow();
            all.iter().find_map(|(_, n)| if let News::Opened { page, .. } = n { Some(*page) } else { None })
        };
        w.until("the new page", || new().is_some());
        new().expect("it is there")
    };
    is_whole(&w, beside("/leads?/words?topic=11"), "/words?topic=11");
    is_cut(&w, beside("/door-beside"), PASS);
}

#[cfg_attr(windows, test)]
fn a_cut_address_leads_to_no_whole_one_with_the_same_in_it() {
    let (_data, w) = here();
    let page = w.open("/fills-itself");
    is_cut(&w, page, PASS);
    // This page has no field at all.
    w.does(page, r#"press("Back to all")"#);
    is_cut(&w, page, "/words?back=");
    // What has nothing of it is whole again.
    let page = w.open("/fills-itself");
    is_cut(&w, page, PASS);
    w.does(page, r#"press("Other")"#);
    is_whole(&w, page, "/words?topic=12");
}

#[cfg_attr(windows, test)]
fn a_sign_in_link_is_cut_whoever_opens_it() {
    let (_data, w) = here();
    for path in ["/words?who=ada&token=8c1", "/words?code=8c1#top"] {
        let page = w.open_as(Profile::Mine, path);
        is_cut(&w, page, "8c1");
    }
}
