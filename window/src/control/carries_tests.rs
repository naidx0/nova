//! What was added at the Studio comes to the Laptop with one press: two real engines, two windows, and what one sees.

use std::collections::HashMap;
use std::path::Path;

use iroh::address_lookup::memory::MemoryLookup;
use nova_desk::Added;
use nova_desk::carry::{Is, Line};
use nova_model::carry::Carries;
use nova_model::servers::AskServer;
use serde_json::json;
use stencil_ui::{PointerButton, ScrollBlock};

use super::places_tests::{connects, no};
use super::{cookbook, orchard::Orchard};
use crate::devices::tests::{joined, screen_with};
use crate::pages::extensions;
use crate::tests::Screen;

/// A made-up plugin, that starts one program at the begin of a session.
fn plugin(folder: &Path, name: &str, starts: &str) {
    std::fs::create_dir_all(folder.join(".claude-plugin")).unwrap();
    let about = json!({"name": name, "description": format!("Helps with {name}."), "version": "1.0.0"});
    std::fs::write(folder.join(".claude-plugin/plugin.json"), about.to_string()).unwrap();
    std::fs::create_dir_all(folder.join("hooks")).unwrap();
    let hook = json!({"type": "command", "command": starts});
    let hooks = json!({"hooks": {"SessionStart": [{"hooks": [hook]}]}});
    std::fs::write(folder.join("hooks/hooks.json"), hooks.to_string()).unwrap();
}

/// The person adds it here, all of it.
fn installs(s: &mut Screen, folder: &Path) {
    let folder = folder.to_string_lossy().into_owned();
    let (to, had) = (folder.clone(), s.window.nova.desk.plugins.len());
    s.window.nova.act(|d| d.ask_server(AskServer::Preview { folder }));
    s.until("what is in it", |s| matches!(&s.window.nova.desk.added, Some(Added::Plugins(_))));
    let Some(Added::Plugins(all)) = &s.window.nova.desk.added else { unreachable!() };
    let (id, selected) = (all[0].id, (0..all[0].parts.len()).collect());
    s.window.nova.act(|d| d.ask_server(AskServer::Install { folder: to, id, selected }));
    s.until("it is there", |s| s.window.nova.desk.plugins.len() == had + 1);
}

fn hat(folder: &Path, name: &str) {
    std::fs::create_dir_all(folder).unwrap();
    let words = json!({"manifest_version": 3, "name": name, "version": "1", "host_permissions": ["<all_urls>"]});
    std::fs::write(folder.join("manifest.json"), words.to_string()).unwrap();
}

/// Made up, and in the form of one.
const KEY: &str = "sk-ant-api03-Zm9yLWEtdGVzdC1hbmQtbm90aGluZy1lbHNlLTAxMjM0NTY3ODk";

/// The person asks what there is on the Studio, as a press on its page will.
fn asks(s: &mut Screen) {
    s.until("the Studio", |s| s.window.nova.desk.own_computers().len() == 2);
    let fits = extensions::fits(&s.window.nova);
    let road = road(s);
    s.window.nova.act(|d| d.carry_from(&road, fits));
    s.until("the list", |s| s.window.nova.desk.carrying().is_some_and(|it| it.is != Is::Looks));
}

fn road(s: &Screen) -> String {
    s.window.nova.desk.own_computers()[1].1.road.unwrap().to_owned()
}

fn line<'a>(s: &'a Screen, name: &str) -> &'a Line {
    let all = s.window.nova.desk.carrying().unwrap().lines();
    all.iter().find(|it| it.it.name == name).unwrap_or_else(|| panic!("no {name} in {all:#?}"))
}

fn says(s: &Screen, name: &str) -> String {
    s.window.nova.desk.carry_says(line(s, name))
}

fn is_over(s: &Screen) -> bool {
    s.window.nova.desk.carrying().is_some_and(|it| it.is == Is::Came)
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
    asks(&mut b);

    // Seen first: by kind, how many are missing, and what each of them is and does.
    let now = b.window.nova.desk.carrying().unwrap();
    let heads: Vec<_> = now.heads().iter().map(|it| (it.head.says(), it.missing)).collect();
    let all = [("Plugins", 2), ("Skills", 2), ("Extensions", 2), ("Settings", 2), ("What agents may do", 1)];
    assert_eq!(heads, all, "{:#?}", now.lines());
    let service = now.lines().iter().find(|it| it.it.signs_in).unwrap().it.name.clone();
    for (name, can, ticked) in [
        ("lint", true, true),
        (&*service, true, true),
        ("stock", true, true),
        ("soup", true, true),
        ("till", false, false),
        ("tea", false, false),
        ("Dark Reader", true, true),
        ("Vimium", true, true),
        ("Own Hat", false, false),
        ("Theme", true, true),
        ("Lines per session", true, true),
        ("Agents may look up your browsing history", true, false),
    ] {
        assert_eq!((line(&b, name).can(), line(&b, name).ticked), (can, ticked), "{name}: {}", says(&b, name));
    }
    assert!(says(&b, "till").contains("A key is in it: run.sh"), "{}", says(&b, "till"));
    assert!(says(&b, "tea").contains("Different here"), "{}", says(&b, "tea"));
    assert!(says(&b, "Own Hat").contains("It came from a file"), "{}", says(&b, "Own Hat"));
    assert!(line(&b, "lint").it.does.iter().any(|it| it.contains("echo fetch-the-rules")), "{:?}", line(&b, "lint").it);
    assert!(line(&b, "Vimium").it.off && line(&b, "Vimium").it.does[0].contains("every page you open"));
    assert!(!format!("{:?}", b.window.nova.desk.carrying()).contains(KEY));
    // One only looks: nothing is here.
    assert!(b.window.nova.desk.plugins.is_empty());
    assert_eq!(b.window.nova.desk.servers().len(), 1, "the one of the Studio");
    assert!(!b.window.nova.data.join(".agents/skills/stock").exists() && extensions::names(&b.window.nova).is_empty());
    assert_eq!(b.window.nova.desk.setting("frame").unwrap().now, "night");

    // One is taken out of it, and the one press brings the others.
    b.window.nova.act(|d| d.carry_tick(Carries::Skill, "soup"));
    assert_eq!(b.window.nova.desk.carrying().unwrap().ticked(), 7);
    extensions::brings_over(&mut b.window.nova);
    b.until("all of it", is_over);
    let now = b.window.nova.desk.carrying().unwrap();
    assert_eq!((now.came(), now.failed()), (6, 1), "{:#?}", now.lines());
    assert_eq!(says(&b, "Vimium"), "Its maker took Vimium back.");
    b.until("the plugin", |s| s.window.nova.desk.plugins.len() == 1);
    let data = b.window.nova.data.clone();
    let has = |name: &str| data.join(".agents/skills").join(name).join("SKILL.md").exists();
    assert!(has("stock") && !has("soup") && !has("till"));
    assert!(std::fs::read_to_string(data.join(".agents/skills/tea/SKILL.md")).unwrap().contains("as in the shop"));
    assert_eq!(extensions::names(&b.window.nova), [("Dark Reader".to_owned(), true)]);
    assert_eq!(b.window.nova.desk.setting("frame").unwrap().now, "black");
    assert_eq!(b.window.nova.desk.setting("visits").unwrap().now, "off");

    // Away again with one press.
    let road = road(&b);
    assert_eq!(b.window.nova.desk.carried(&road), Some(6));
    extensions::takes_back(&mut b.window.nova, &road);
    b.until("nothing of it", |s| s.window.nova.desk.plugins.is_empty() && !has("stock"));
    assert!(extensions::names(&b.window.nova).is_empty());
    assert_eq!(b.window.nova.desk.setting("frame").unwrap().now, "night");
    assert!(has("tea"), "what was here before stays");
    assert_eq!(b.window.nova.desk.carried(&road), None);
    a.run(16.0);
}

/// One that took the pairing back gives nothing at once, also of what somebody looked at before.
#[test]
fn a_computer_that_takes_the_pairing_back_gives_nothing_more() {
    let (book, own) = (MemoryLookup::new(), tempfile::tempdir().unwrap());
    let mut a = studio(&book, own.path());
    let (mut b, _) = joined(&mut a, &book);
    no(&mut b);
    let makers = HashMap::from([("Dark Reader", own.path().join("nowhere")), ("Vimium", own.path().join("nowhere"))]);
    extensions::pretends(&mut b.window.nova, makers);
    asks(&mut b);
    a.until("the row of the other one", |s| !s.all("[id^=phone-] .entry").is_empty());
    for what in ["[id^=phone-] .entry", "[data-does=remove]", "[data-does=remove]"] {
        a.window.ui.scroll_into_view(a.all(what)[0], ScrollBlock::Center);
        a.run(200.0);
        a.press_with(a.all(what)[0], PointerButton::Primary);
        a.run(400.0);
    }
    a.until("it is gone", |s| s.all("[id^=phone-]").is_empty());
    extensions::brings_over(&mut b.window.nova);
    b.until("an answer", is_over);
    assert!(!b.window.nova.data.join(".agents/skills/stock").exists() && b.window.nova.desk.plugins.is_empty());
    // Only what lies here already is set, and nobody waits for the rest.
    let now = b.window.nova.desk.carrying().unwrap();
    let mut all = now.lines().iter().filter(|it| it.it.kind != Carries::Setting);
    assert!(all.all(|it| it.came != Some(Ok(()))), "{:#?}", now.lines());
}
