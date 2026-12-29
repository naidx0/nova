use nova_desk::Strip;
use nova_model::ThingId;
use nova_pages::News;
use stencil_ui::{Key, Modifiers, PointerButton};

use super::super::tests::{hears, page};
use super::super::{seen, web};
use super::BAR;
use crate::nova::now;
use crate::tests::Screen;

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };

/// A page of the web that came and has this address and name.
fn at(s: &mut Screen, thing: ThingId, address: &str, title: &str) {
    hears(s, thing, News::Address(address.into()));
    hears(s, thing, News::Title(title.into()));
    s.run(64.0);
}

/// These are marked already: the address, the name and the folder.
fn marked(s: &mut Screen, all: &[(&str, &str, &str)]) {
    let known = &mut web(&mut s.window.nova).known;
    for (address, title, folder) in all {
        _ = known.marks(address, title, true);
        _ = known.puts(address, folder);
    }
    s.run(64.0);
}

const SOME: [(&str, &str, &str); 4] = [
    ("https://bread.example/", "Bread", "Recipes"),
    ("https://soup.example/", "Soup", "Recipes"),
    ("https://news.example/", "News", ""),
    ("https://bank.example/", "Bank", ""),
];

fn folder(s: &Screen, address: &str) -> Option<String> {
    seen(&s.window.nova).known.folder(address).map(str::to_owned)
}

#[test]
fn the_star_marks_a_page_and_then_asks_for_its_folder() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let thing = page(&mut s);
    at(&mut s, thing, "https://bread.example/", "Bread");
    let star = format!("#star-{thing}");
    s.press(&star);
    s.run(64.0);
    assert_eq!(folder(&s, "https://bread.example/").as_deref(), Some(""));
    assert_eq!(s.all(".page-star .starred").len(), 1, "one sees that it is marked");
    s.press(&star);
    s.choose("New folder");
    s.run(64.0);
    s.types("Recipes");
    s.key(Key::Enter, PLAIN);
    s.run(64.0);
    assert_eq!(folder(&s, "https://bread.example/").as_deref(), Some("Recipes"));
    s.press(&star);
    s.choose("In no folder");
    s.run(64.0);
    assert_eq!(folder(&s, "https://bread.example/").as_deref(), Some(""));
    s.press(&star);
    s.choose("Remove the bookmark");
    s.run(64.0);
    assert_eq!(folder(&s, "https://bread.example/"), None);
    assert!(s.all(".page-star .starred").is_empty());
}

fn names(s: &Screen) -> Vec<String> {
    let name = |it| s.window.ui.attr(it, "aria-label").and_then(|it| Some(it.text()?.into_owned())).unwrap();
    s.all(".pane.on .site").into_iter().map(name).collect()
}

/// In the row they stand without their folders, and all of them by their folders in the menu at its end.
#[test]
fn a_new_tab_has_the_bookmarks_in_a_row_and_in_their_folders() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    marked(&mut s, &SOME);
    s.window.nova.act(|d| d.new_tab(Strip::Browser));
    s.until("they are there", |s| !names(s).is_empty());
    assert_eq!(names(&s), ["Bank", "Bread", "News", "Soup"]);
    s.run(300.0);
    // The right button has what can be done with it.
    let soup = s.all(".pane.on .site")[3];
    s.press_with(soup, PointerButton::Secondary);
    s.choose("Remove the bookmark");
    s.run(300.0);
    assert_eq!(names(&s), ["Bank", "Bread", "News"]);
    s.press(".pane.on .sites-more");
    s.choose("All bookmarks");
    s.run(300.0);
    s.choose("Recipes");
    s.run(300.0);
    s.choose("Bread");
    s.until("the page", |s| s.says(".pane.on .page-address").starts_with("bread.example"));
}

/// What stands under Bookmarks is not offered over them as well, and what else one goes to has its place.
#[test]
fn a_new_page_says_no_site_twice() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    marked(&mut s, &SOME);
    for (address, title, times) in [("https://bread.example/", "Bread", 5), ("https://maps.example/", "Maps", 1)] {
        (0..times).for_each(|_| super::super::was_at(&mut s.window.nova, address, title));
    }
    s.window.nova.act(|d| d.new_tab(Strip::Browser));
    // The tab before it, for an agent, has the bookmarks too.
    s.run(64.0);
    assert_eq!(names(&s), ["Bank", "Bread", "News", "Soup", "maps.example"]);
    // While one types a bookmark is meant like any other.
    s.window.nova.focus_box();
    s.run(64.0);
    s.types("bre");
    assert_eq!(s.says(".ways .goes.at .goes-first"), "Bread");
}

#[test]
fn the_bar_stands_under_the_address_for_those_who_want_it() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let thing = page(&mut s);
    marked(&mut s, &SOME);
    assert!(s.all(".page-bar").is_empty(), "nobody has it who did not ask");
    let room = s.one(".pane.on .page-room");
    let high = s.rect(room)[1];
    s.window.nova.act(|d| _ = d.set(BAR, "on"));
    s.run(300.0);
    assert_eq!(s.each(".page-bar .page-mark"), ["Recipes", "Bank", "News"]);
    assert_eq!(s.rect(room)[1], high + 34.0, "the page begins below it");
    let recipes = s.all(".page-bar .page-mark")[0];
    s.press_with(recipes, PointerButton::Primary);
    s.choose("Soup");
    s.run(64.0);
    assert!(s.says(".pane.on .page-address").starts_with("soup.example"), "{}", s.says(".pane.on .page-address"));
    let bank = s.all(".page-bar .page-mark")[1];
    s.press_with(bank, PointerButton::Primary);
    s.run(64.0);
    assert!(s.says(".pane.on .page-address").starts_with("bank.example"), "{}", s.says(".pane.on .page-address"));
    let bank = s.all(".page-bar .page-mark")[1];
    s.press_with(bank, PointerButton::Secondary);
    s.choose("Remove the bookmark");
    s.run(64.0);
    assert_eq!(s.each(".page-bar .page-mark"), ["Recipes", "News"]);
    // A page of an agent has nothing of the person's.
    web(&mut s.window.nova).open.get_mut(&thing).unwrap().mine = false;
    s.run(300.0);
    assert!(s.all(".page-bar, .page-star .icon").is_empty());
}

#[test]
fn find_has_the_bookmarks_by_that_word_and_by_their_folder() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    marked(&mut s, &SOME);
    _ = web(&mut s.window.nova).known.came("https://other.example/", "Bookmarks of others", now());
    let names = |words| super::super::visited(&s.window.nova, words, 9).into_iter().map(|it| it.1).collect::<Vec<_>>();
    assert_eq!(names("bookmarks").len(), 4);
    assert_eq!(names("bookmarks soup"), ["Soup"]);
    let mut recipes = names("recipes");
    recipes.sort();
    assert_eq!(recipes, ["Bread", "Soup"]);
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_bookmarks() {
    for frame in ["night", "ultra"] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.window.nova.act(|d| _ = d.set("frame", frame));
        let thing = page(&mut s);
        at(&mut s, thing, "https://bread.example/loaf", "A plain loaf");
        marked(&mut s, &SOME);
        s.window.nova.act(|d| _ = d.set(BAR, "on"));
        let sizes = [(1440.0, 900.0), (900.0, 700.0), (480.0, 700.0)];
        s.shots(&format!("bookmarks-bar-{frame}"), &sizes, 500.0);
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        let star = format!("#star-{thing}");
        s.press(&star);
        s.run(300.0);
        s.press(&star);
        s.run(400.0);
        s.shot(&format!("bookmarks-star-{frame}"));
        s.key(Key::Escape, PLAIN);
        s.window.nova.act(|d| d.new_tab(Strip::Browser));
        s.run(300.0);
        let first = s.all(".bookmarks .goes")[0];
        s.press_with(first, PointerButton::Primary);
        s.over_nothing();
        s.shots(&format!("bookmarks-new-{frame}"), &sizes, 500.0);
    }
}
