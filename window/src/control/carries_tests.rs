//! What was added at the Studio comes to the Laptop with one press: two real engines, two windows, and what one sees.

use std::collections::HashMap;
use std::path::Path;

use iroh::address_lookup::memory::MemoryLookup;
use nova_desk::Added;
use nova_desk::carry::Is;
use nova_model::servers::AskServer;
use serde_json::json;
use stencil_ui::{NodeId, ScrollBlock};

use super::places_tests::{connects, no};
use super::{cookbook, orchard::Orchard};
use crate::devices::tests::{joined, screen_with};
use crate::pages::extensions;
use crate::pages::look_tests::{self, Film};
use crate::tests::Screen;

/// A made-up plugin, that starts one program at the begin of a session.
pub fn plugin(folder: &Path, name: &str, starts: &str) {
    std::fs::create_dir_all(folder.join(".claude-plugin")).unwrap();
    let about = json!({"name": name, "description": format!("Helps with {name}."), "version": "1.0.0"});
    std::fs::write(folder.join(".claude-plugin/plugin.json"), about.to_string()).unwrap();
    std::fs::create_dir_all(folder.join("hooks")).unwrap();
    let hook = json!({"type": "command", "command": starts});
    let hooks = json!({"hooks": {"SessionStart": [{"hooks": [hook]}]}});
    std::fs::write(folder.join("hooks/hooks.json"), hooks.to_string()).unwrap();
}

/// The person adds it here, all of it.
pub fn installs(s: &mut Screen, folder: &Path) {
    let folder = folder.to_string_lossy().into_owned();
    let (to, had) = (folder.clone(), s.window.nova.desk.plugins.len());
    s.window.nova.act(|d| d.ask_server(AskServer::Preview { folder }));
    s.until("what is in it", |s| matches!(&s.window.nova.desk.added, Some(Added::Plugins(_))));
    let Some(Added::Plugins(all)) = &s.window.nova.desk.added else { unreachable!() };
    let (id, selected) = (all[0].id, (0..all[0].parts.len()).collect());
    s.window.nova.act(|d| d.ask_server(AskServer::Install { folder: to, id, selected }));
    s.until("it is there", |s| s.window.nova.desk.plugins.len() == had + 1);
}

pub fn hat(folder: &Path, name: &str) {
    std::fs::create_dir_all(folder).unwrap();
    let words = json!({"manifest_version": 3, "name": name, "version": "1", "host_permissions": ["<all_urls>"]});
    std::fs::write(folder.join("manifest.json"), words.to_string()).unwrap();
}

/// Made up, and in the form of one.
const KEY: &str = "sk-ant-api03-Zm9yLWEtdGVzdC1hbmQtbm90aGluZy1lbHNlLTAxMjM0NTY3ODk";

fn page(s: &mut Screen) {
    let node = s.all("#list-connected");
    if node.is_empty() {
        s.press("#settings");
    }
    s.press("#list-connected");
    s.run(400.0);
}

/// Scrolls there and presses it.
pub fn reach(s: &mut Screen, what: &str) {
    let node = s.one(what);
    s.window.ui.scroll_into_view(node, ScrollBlock::Center);
    s.run(200.0);
    s.press(what);
    s.run(400.0);
}

/// The row of the other computer opens, and in it the list.
pub fn opens(s: &mut Screen) {
    if s.all(".carry").is_empty() {
        let at = s.window.nova.desk.own_computers()[1].0;
        reach(s, &format!("#computer-{at} .entry"));
    }
    reach(s, "[data-does=carry]");
    s.until("the list", |s| s.window.nova.desk.carrying().is_some_and(|it| it.is != Is::Looks));
    s.run(500.0);
}

/// Each kind shows its lines.
fn unfolds(s: &mut Screen) {
    while let Some(it) = s.all(".carry-head[aria-expanded=false]").first().copied() {
        s.window.ui.scroll_into_view(it, ScrollBlock::Center);
        s.run(200.0);
        s.press_with(it, stencil_ui::PointerButton::Primary);
        s.run(400.0);
    }
}

pub fn line(s: &Screen, name: &str) -> NodeId {
    let is = |it: &NodeId| {
        s.window.ui.query_all_in(*it, ".carry-name b").unwrap().iter().any(|b| s.window.ui.text_content(*b) == name)
    };
    s.all(".carry-one").into_iter().find(is).unwrap_or_else(|| panic!("{name}: {}", s.says(".carry")))
}

fn says(s: &Screen, name: &str) -> String {
    s.window.ui.text_content(line(s, name))
}

fn ticked(s: &Screen, name: &str) -> Option<String> {
    let all = s.window.ui.query_all_in(line(s, name), ".carry-tick[role=checkbox]").unwrap();
    let ui = &s.window.ui;
    all.first().map(|it| ui.attr(*it, "aria-checked").unwrap().text().unwrap().into_owned())
}

/// All that a person can have added at the Studio, and what of it can never go.
fn studio(book: &MemoryLookup, bundles: &Path) -> Screen {
    let mut a = screen_with("Studio", book, |data| {
        cookbook::put(data, "stock", "Count what is left.");
        cookbook::put(data, "soup", "Cook for many.");
        cookbook::put(data, "till", "Ask the till.");
        std::fs::write(data.join(".agents/skills/till/run.sh"), format!("curl -H 'x: {KEY}'\n")).unwrap();
        cookbook::put(data, "tea", "Make tea as at home.");
        let dark = json!([{"key": uuid::Uuid::now_v7(), "name": "Dark Reader",
            "may": "It reads and changes every page you open.", "not": "", "on": true},
            {"key": uuid::Uuid::now_v7(), "name": "Vimium", "may": "It reads and changes every page you open.", "not": "", "on": false},
            {"key": uuid::Uuid::now_v7(), "name": "Own Hat", "may": "It reads none of your pages.", "not": "", "on": true}]);
        std::fs::create_dir_all(data.join("window")).unwrap();
        std::fs::write(data.join("window/extensions"), dark.to_string()).unwrap();
    });
    let shop = Some(a.folder().to_string_lossy().into_owned());
    a.window.nova.act(|d| d.make_project(0, "Shop", shop));
    plugin(&bundles.join("lint"), "lint", "echo fetch-the-rules");
    installs(&mut a, &bundles.join("lint"));
    a.window.nova.act(|d| assert!(d.set("frame", "black") && d.set("lines", "3") && d.set("visits", "on")));
    a.run(400.0);
    a
}

#[test]
fn what_was_added_at_one_computer_comes_to_the_other_with_one_press_and_goes_again_with_one() {
    let (book, own) = (MemoryLookup::new(), tempfile::tempdir().unwrap());
    let site = Orchard::open();
    let mut a = studio(&book, own.path());
    connects(&mut a, &site.link());
    a.window.ui.scroll_into_view(a.one("#add-device"), ScrollBlock::Center);
    a.run(300.0);
    let (mut b, _) = joined(&mut a, &book);
    no(&mut b);
    cookbook::put(&b.window.nova.data, "tea", "Make tea as in the shop.");
    hat(&own.path().join("dark"), "Dark Reader");
    let makers = HashMap::from([("Dark Reader", own.path().join("dark")), ("Vimium", own.path().join("nowhere"))]);
    extensions::pretends(&mut b.window.nova, makers);
    b.window.nova.act(|d| d.make_project(0, "Laptop shop", None));
    page(&mut b);
    b.until("the computer", |s| s.window.nova.desk.own_computers().len() == 2);
    b.run(600.0);
    opens(&mut b);

    // Seen first: by kind, how many are missing and which. All of it is in one sight with the press.
    let all = b.says(".carry");
    assert!(all.contains("Skills2 missing heresoup and stock. 1 is different here. 1 cannot come"), "{all}");
    assert!(b.all(".carry-one").is_empty(), "{all}");
    // And what each of them is and does.
    unfolds(&mut b);
    let all = b.says(".carry");
    for words in ["Plugins", "Skills", "Extensions", "Settings", "missing here"] {
        assert!(all.contains(words), "{words}: {all}");
    }
    let service =
        b.window.nova.desk.carrying().unwrap().lines().iter().find(|it| it.it.signs_in).unwrap().it.name.clone();
    for (name, tick) in [
        ("lint", Some("true")),
        (&*service, Some("true")),
        ("stock", Some("true")),
        ("soup", Some("true")),
        ("till", None),
        ("tea", None),
        ("Dark Reader", Some("true")),
        ("Vimium", Some("true")),
        ("Own Hat", None),
        ("Theme", Some("true")),
        ("Lines per session", Some("true")),
        ("Agents may look up your browsing history", Some("false")),
    ] {
        assert_eq!(ticked(&b, name).as_deref(), tick, "{name}: {all}");
    }
    assert!(says(&b, "till").contains("A key is in it: run.sh"), "{}", says(&b, "till"));
    assert!(says(&b, "tea").contains("Different here"), "{}", says(&b, "tea"));
    assert!(says(&b, "Own Hat").contains("It came from a file"), "{}", says(&b, "Own Hat"));
    assert!(!all.contains("fetch-the-rules"), "one opens a line for that: {all}");
    let lint = b.part(line(&b, "lint"), ".carry-name");
    b.window.ui.scroll_into_view(lint, ScrollBlock::Center);
    b.run(200.0);
    b.press_with(lint, stencil_ui::PointerButton::Primary);
    b.run(500.0);
    assert!(says(&b, "lint").contains("echo fetch-the-rules"), "{}", says(&b, "lint"));
    // One only looks: nothing is here.
    assert!(b.window.nova.desk.plugins.is_empty());
    assert_eq!(b.window.nova.desk.servers().len(), 1, "the one of the Studio");
    assert!(!b.window.nova.data.join(".agents/skills/stock").exists() && extensions::names(&b.window.nova).is_empty());
    assert_eq!(b.window.nova.desk.setting("frame").unwrap().now, "night");
    assert!(!b.text().contains(KEY));

    // One is taken out of it, and the one press brings the others.
    let soup = b.part(line(&b, "soup"), ".carry-tick");
    b.window.ui.scroll_into_view(soup, ScrollBlock::Center);
    b.run(200.0);
    b.press_with(soup, stencil_ui::PointerButton::Primary);
    b.run(100.0);
    assert_eq!(b.says("#carry-yes"), "Bring 7 over");
    reach(&mut b, "#carry-yes");
    b.until("all of it", |s| s.window.nova.desk.carrying().is_some_and(|it| it.is == Is::Came));
    b.run(500.0);
    assert!(b.says(".carry-says").contains("6 came over from Studio, 1 did not"), "{}", b.says(".carry"));
    assert_eq!(b.says("#carry-Skills"), "Skills1 came overstock");
    assert!(says(&b, "Vimium").contains("Its maker took Vimium back."), "{}", says(&b, "Vimium"));
    b.until("the plugin", |s| s.window.nova.desk.plugins.len() == 1);
    let data = b.window.nova.data.clone();
    let has = |name: &str| data.join(".agents/skills").join(name).join("SKILL.md").exists();
    assert!(has("stock") && !has("soup") && !has("till"));
    assert!(std::fs::read_to_string(data.join(".agents/skills/tea/SKILL.md")).unwrap().contains("as in the shop"));
    assert_eq!(extensions::names(&b.window.nova), [("Dark Reader".to_owned(), true)]);
    assert_eq!(b.window.nova.desk.setting("frame").unwrap().now, "black");
    assert_eq!(b.window.nova.desk.setting("visits").unwrap().now, "off");

    // Away again with one press.
    reach(&mut b, "#carry-back");
    b.until("nothing of it", |s| s.window.nova.desk.plugins.is_empty() && !has("stock"));
    assert!(extensions::names(&b.window.nova).is_empty());
    assert_eq!(b.window.nova.desk.setting("frame").unwrap().now, "night");
    assert!(has("tea"), "what was here before stays");
    assert!(b.all("[data-does=carry-back]").is_empty() && b.all("[data-does=carry]").len() == 1);
    a.run(16.0);
}

/// A computer that is away gives nothing, and one that took the pairing back nothing at once.
#[test]
fn a_computer_that_takes_the_pairing_back_gives_nothing_more() {
    let (book, own) = (MemoryLookup::new(), tempfile::tempdir().unwrap());
    let mut a = studio(&book, own.path());
    let (mut b, road) = joined(&mut a, &book);
    no(&mut b);
    page(&mut b);
    b.run(400.0);
    opens(&mut b);
    a.until("the row of the other one", |s| !s.all("[id^=phone-] .entry").is_empty());
    let phone = a.all("[id^=phone-] .entry");
    assert_eq!(phone.len(), 1, "{}", a.says(".plugs"));
    a.window.ui.scroll_into_view(phone[0], ScrollBlock::Center);
    a.run(200.0);
    a.press_with(phone[0], stencil_ui::PointerButton::Primary);
    a.run(400.0);
    reach(&mut a, "[data-does=remove]");
    reach(&mut a, "[data-does=remove]");
    a.until("it is gone", |s| s.all("[id^=phone-]").is_empty());
    reach(&mut b, "#carry-yes");
    b.until("an answer", |s| s.window.nova.desk.carrying().is_none_or(|it| it.is == Is::Came));
    assert!(!b.window.nova.data.join(".agents/skills/stock").exists() && b.window.nova.desk.plugins.is_empty());
    b.until("it is away", |s| {
        s.window.nova.desk.own_computers().iter().all(|it| it.1.road != Some(&road))
            || s.all("[data-does=carry]").is_empty()
    });
}

/// The Laptop with the list of the Studio open. The makers of its four extensions are folders here.
fn before_the_press(own: &Path) -> (Screen, Screen) {
    let (a, mut b) = look_tests::studio_and_laptop();
    let names = ["uBlock Origin Lite", "Dark Reader", "Vimium", "Bitwarden Password Manager"];
    let makers = names.map(|it| {
        hat(&own.join(it), it);
        (it, own.join(it))
    });
    extensions::pretends(&mut b.window.nova, HashMap::from(makers));
    page(&mut b);
    b.until("the Studio", |s| s.window.nova.desk.own_computers().len() == 2);
    b.run(800.0);
    opens(&mut b);
    (a, b)
}

/// 40, once the press is done. In 0.0.10 there is none, so it has no picture of that.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_came_over() {
    for look in ["night", "black"] {
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            let own = tempfile::tempdir().unwrap();
            let (mut a, mut b) = before_the_press(own.path());
            b.window.nova.act(|d| _ = d.set("frame", look));
            b.window.ui.set_viewport(wide, high, 2.0);
            b.run(600.0);
            let (many, pressed) = (b.says("#carry-yes"), std::time::Instant::now());
            reach(&mut b, "#carry-yes");
            b.until("all of it", |s| s.window.nova.desk.carrying().is_some_and(|it| it.is == Is::Came));
            eprintln!("{many}: {} ms after the press", pressed.elapsed().as_millis());
            b.over_nothing();
            b.run(700.0);
            b.still(&format!("40-bring-over-4-came-{look}-{wide}"));
            a.run(16.0);
        }
    }
}

#[test]
#[ignore = "a film"]
fn film_of_the_one_press() {
    let own = tempfile::tempdir().unwrap();
    let (mut a, b) = before_the_press(own.path());
    let mut film = Film::new("40-bring-over-film", b);
    let yes = film.s.one("#carry-yes");
    film.s.window.ui.scroll_into_view(yes, ScrollBlock::Center);
    film.rolls(900.0);
    film.taps(yes);
    // The engines work by a real clock, and the film by its own.
    for _ in 0..90 {
        film.rolls(1000.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    film.s.until("all of it", |s| s.window.nova.desk.carrying().is_some_and(|it| it.is == Is::Came));
    film.rolls(1500.0);
    film.ends();
    a.run(16.0);
}
