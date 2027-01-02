//! What was added at the Studio comes to the Laptop with one press: two real engines, two windows, and what one sees of it.

use std::collections::HashMap;
use std::path::Path;

use iroh::address_lookup::memory::MemoryLookup;
use nova_desk::carry::Is;
use nova_desk::{Added, HERE};
use nova_model::carry::AskCarry;
use nova_model::servers::AskServer;
use nova_model::{Get, Up};
use serde_json::json;
use stencil_ui::{Key, NodeId, PointerButton, ScrollBlock};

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
const KEY: &str = "sk-of-nobody-0123456789";

/// What a row of the question says: its name, what stands beside it, and whether it has a tick. None: it has no box for one.
type Pick = (String, String, Option<bool>);

/// In this part of the question, from top to bottom.
fn rows(s: &Screen, part: &str) -> Vec<NodeId> {
    let ui = &s.window.ui;
    let group = s.all(".yes-group").into_iter().find(|it| ui.text_content(s.part(*it, ".yes-pick-name")) == part);
    let group = group.unwrap_or_else(|| panic!("no {part} in {}", s.says("#yes-picks")));
    ui.query_all_in(group, ".yes-group-in .yes-along").unwrap()
}

fn picks(s: &Screen, part: &str) -> Vec<Pick> {
    let ui = &s.window.ui;
    let one = |it: NodeId| {
        let [name, under] = [".yes-pick-name", ".yes-pick-under"].map(|what| ui.text_content(s.part(it, what)));
        (name, under, ui.attr(it, "aria-checked").and_then(|it| it.text()).map(|it| it == "true"))
    };
    rows(s, part).into_iter().map(one).collect()
}

/// What each of them starts, calls or reads, as it stands there. Empty: nothing stands there.
fn does(s: &Screen, part: &str) -> Vec<String> {
    let ui = &s.window.ui;
    let one = |it: NodeId| ui.query_all_in(it, ".yes-pick-does").unwrap().first().map(|it| ui.text_content(*it));
    rows(s, part).into_iter().map(|it| one(it).unwrap_or_default()).collect()
}

fn pick(name: &str, under: &str, on: bool) -> Pick {
    (name.into(), under.into(), Some(on))
}

/// Opens or shuts this part of it, as somebody does who rolls to it first.
fn folds(s: &mut Screen, part: &str) {
    let ui = &s.window.ui;
    let group =
        s.all(".yes-group").into_iter().find(|it| ui.text_content(s.part(*it, ".yes-pick-name")) == part).unwrap();
    let button = s.part(group, ".yes-group-top .act");
    s.window.ui.scroll_into_view(button, ScrollBlock::Nearest);
    s.run(200.0);
    s.press_with(button, PointerButton::Primary);
    s.run(500.0);
}

/// The line under "Next", and what stands on its buttons.
fn line(s: &Screen) -> (String, Vec<String>) {
    let says = s.each(".shop-over .whole-line");
    assert!(says.len() < 2, "{says:?}");
    (says.into_iter().next().unwrap_or_default(), s.each(".shop-over .act"))
}

/// Comes to the page that says it. What was known before stands there until the Studio has said what it has now.
fn visits(s: &mut Screen, says: &str) {
    s.press("#connections");
    s.until(says, |s| line(s).0 == says);
    s.run(400.0);
}

/// Somewhere else, after one has read what stands there.
fn goes_away(s: &mut Screen) {
    s.run(2_000.0);
    passes_on(s);
}

/// The same without a look at it.
fn passes_on(s: &mut Screen) {
    s.press("#control");
    s.run(400.0);
    assert!(!s.text().contains("From Studio"), "{}", s.text());
}

fn has(s: &Screen, skill: &str) -> bool {
    s.window.nova.data.join(".agents/skills").join(skill).join("SKILL.md").exists()
}

fn is(s: &Screen, setting: &str) -> String {
    s.window.nova.desk.setting(setting).unwrap().now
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
            "may": "Can read and change all websites you visit.", "not": "", "on": true},
            {"key": uuid::Uuid::now_v7(), "name": "Vimium", "may": "Can read and change all websites you visit.", "not": "", "on": false},
            {"key": uuid::Uuid::now_v7(), "name": "Own Hat", "may": "Can't read your pages.", "not": "", "on": true}]);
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

/// The Laptop beside that Studio, where Vimium is no longer at its maker.
fn laptop(a: &mut Screen, book: &MemoryLookup, own: &Path) -> Screen {
    let (mut b, _) = joined(a, book);
    no(&mut b);
    cookbook::put(&b.window.nova.data, "tea", "Make tea as in the shop.");
    hat(&own.join("dark"), "Dark Reader");
    let makers = HashMap::from([("Dark Reader", own.join("dark")), ("Vimium", own.join("nowhere"))]);
    extensions::pretends(&mut b.window.nova, makers);
    b.window.nova.act(|d| d.make_project(0, "Laptop shop", None));
    // Its first page looked already, before all of that was here.
    goes_away(&mut b);
    b
}

/// One line says what is new there, one press brings it, and whoever wants to see it first chooses. What came goes again with
/// one press, on the page of that computer also later.
#[test]
fn what_was_added_at_one_computer_comes_to_the_other_with_one_press_and_goes_again_with_one() {
    let (book, own) = (MemoryLookup::new(), tempfile::tempdir().unwrap());
    let site = Orchard::open();
    let mut a = studio(&book, own.path());
    connects(&mut a, &site.link());
    let mut b = laptop(&mut a, &book, own.path());

    visits(&mut b, "8 only on Studio, 1 different");
    assert_eq!(line(&b).1, ["Choose", "Sync"]);
    b.press("#over-choose-0");
    b.run(500.0);
    assert_eq!(b.says("#yes-picks + .yes-ways #yes"), "Sync 8", "of tea both stay, so nothing comes");
    // All of it has no room at once, so one sees what kinds there are and opens the one that matters. Of two that differ one
    // sees both.
    assert_eq!((b.all(".yes-group-in").len(), b.each(".differs .yes-pick-name")), (1, vec!["tea".to_owned()]));
    let many = ["1", "2", "2", "2", "2", "0 of 1", "2"];
    let kinds = ["Different", "Plugins", "Skills", "Extensions", "Settings", "Agent permissions", "Not imported"];
    assert_eq!(b.each(".yes-group-top .yes-pick-name"), kinds);
    assert_eq!(b.each(".yes-group-top .yes-many"), many);
    kinds[1..].iter().for_each(|it| folds(&mut b, it));
    let service = b.window.nova.desk.servers()[0].name.clone();
    let plugins = [pick(&service, "Sign in here afterwards", true), pick("lint", "Helps with lint.", true)];
    assert_eq!(picks(&b, "Plugins"), plugins);
    let skills = [pick("soup", "Cook for many.", true), pick("stock", "Count what is left.", true)];
    assert_eq!(picks(&b, "Skills"), skills);
    // What each of them starts, calls or reads is known before it comes.
    let calls = format!("Connects to {}.", nova_model::sources::host(&site.link()));
    assert_eq!(does(&b, "Plugins"), [&calls, "Runs echo fetch-the-rules in each new session."]);
    assert_eq!(does(&b, "Skills"), ["", ""]);
    assert_eq!(does(&b, "Extensions"), ["Can read and change all websites you visit."; 2]);
    let extensions: Vec<_> = picks(&b, "Extensions").into_iter().map(|it| (it.0, it.2)).collect();
    assert_eq!(extensions, [("Dark Reader".into(), Some(true)), ("Vimium".into(), Some(true))]);
    let settings: Vec<_> = picks(&b, "Settings").into_iter().map(|it| it.0).collect();
    assert_eq!(settings, ["Theme", "Lines per session"]);
    // Nobody brings this by a press for many, and there is none.
    let may = picks(&b, "Agent permissions");
    assert_eq!((may[0].0.as_str(), may[0].2), ("Let agents search your browsing history", Some(false)));
    assert!(!b.each(".yes-group-top [role=checkbox]").iter().any(|it| it.contains("may do")));
    // Why some cannot come, for whoever wants to know.
    let stays: HashMap<_, _> = picks(&b, "Not imported").into_iter().map(|it| (it.0, (it.1, it.2))).collect();
    for (name, why) in [("till", "It contains a key: run.sh"), ("Own Hat", "It was added from a file")] {
        assert!(stays[name].0.contains(why) && stays[name].1.is_none(), "{name}: {stays:?}");
    }
    assert!(!b.text().contains(KEY));
    // One only looks: nothing is here.
    assert!(b.window.nova.desk.plugins.is_empty() && !has(&b, "stock") && extensions::names(&b.window.nova).is_empty());
    assert_eq!((b.window.nova.desk.servers().len(), is(&b, "frame")), (1, "night".into()), "the one of the Studio");

    let soup = b.one("#yes-pick-2-0");
    b.window.ui.scroll_into_view(soup, ScrollBlock::Nearest);
    b.run(200.0);
    b.press_with(soup, PointerButton::Primary);
    b.press("#yes");
    b.until("all of it", |s| line(s).0.contains("Synced"));
    b.run(400.0);
    let says = "Synced 6 items from Studio. Vimium is no longer available from its developer.";
    assert_eq!(line(&b), (says.into(), vec!["Search again".into()]));
    b.until("the plugin", |s| s.window.nova.desk.plugins.len() == 1);
    assert!(has(&b, "stock") && !has(&b, "soup") && !has(&b, "till"));
    let tea = std::fs::read_to_string(b.window.nova.data.join(".agents/skills/tea/SKILL.md")).unwrap();
    assert!(tea.contains("as in the shop"), "what was here stays as it is");
    assert_eq!(extensions::names(&b.window.nova), [("Dark Reader".to_owned(), true)]);
    assert_eq!([is(&b, "frame"), is(&b, "visits")], ["black", "off"]);

    // What came and what was left out is no news. What did not come is still to come.
    goes_away(&mut b);
    visits(&mut b, "From Studio: Vimium");
    assert_eq!(line(&b).1, ["Choose", "Import"]);

    // Away again with one press, from the page of that computer.
    b.press("[id^=computer-]");
    b.run(600.0);
    assert_eq!(b.says("#its-back"), "Undo 6");
    b.press("#its-back");
    let gone = |s: &Screen| s.window.nova.desk.plugins.is_empty() && !has(s, "stock") && s.all("#its-back").is_empty();
    b.until("nothing of it", gone);
    b.run(400.0);
    assert!(extensions::names(&b.window.nova).is_empty() && gone(&b));
    assert_eq!(is(&b, "frame"), "night");
    assert!(has(&b, "tea"), "what was here before stays");
    a.run(16.0);
}

/// Whoever wants nothing of it says so once, and is asked again only about what is new since. On the page of that computer one
/// finds it all the same. The other computer is asked once for each time that somebody comes to see it.
#[test]
fn what_one_leaves_is_not_offered_again_and_can_still_be_chosen() {
    let book = MemoryLookup::new();
    let mut a = screen_with("Studio", &book, |data| cookbook::put(data, "stock", "Count what is left."));
    let (mut b, _) = joined(&mut a, &book);
    no(&mut b);
    let looks = |s: &Screen| {
        let looks = |it: &&Up| matches!(it, Up::Get { get: Get::Carry(AskCarry::From { .. }), .. });
        s.window.nova.asked.iter().filter(looks).count()
    };
    goes_away(&mut b);
    let before = looks(&b);
    visits(&mut b, "From Studio: stock");
    b.run(2_000.0);
    assert_eq!(looks(&b), before + 1);
    b.press("#over-choose-0");
    b.run(500.0);
    assert_eq!(b.says("#yes-no"), "Don't import");
    b.press("#yes-no");
    b.run(500.0);
    assert_eq!(line(&b).0, "");
    assert!(b.all(".shop-next").is_empty(), "a head with nothing under it");

    goes_away(&mut b);
    cookbook::put(&a.window.nova.data, "soup", "Cook for many.");
    visits(&mut b, "From Studio: soup");
    assert_eq!(looks(&b), before + 2);
    b.press("#over-0");
    b.until("the soup", |s| line(s).0 == "From Studio: Imported soup");
    assert!(has(&b, "soup") && !has(&b, "stock"));
    b.run(600.0);
    // The press after that takes it back. The second one of a quick double press does not.
    assert_eq!(line(&b).1, ["Undo"]);
    b.press("#over-0");
    b.until("it is gone", |s| !has(s, "soup") && line(s).0.is_empty());
    b.run(600.0);
    assert_eq!(line(&b).0, "");
    assert!(b.all(".shop-next").is_empty(), "a head with nothing under it");

    b.press("[id^=computer-]");
    b.run(600.0);
    assert_eq!(b.says("#its-choose"), "Import");
    // Also where a look that somebody pressed for found nothing new.
    let road = b.window.nova.desk.own_computers().into_iter().filter_map(|it| it.1.road).find(|it| *it != HERE);
    let (road, fits) = (road.unwrap().to_owned(), extensions::fits(&b.window.nova));
    b.window.nova.act(|d| d.carry_from(&road, fits, true));
    let knows = |s: &Screen| s.window.nova.desk.carrying(&road).is_some_and(|it| !it.looks());
    b.until("nothing new", |s| knows(s) && s.says(".whole-line").contains("Nothing new"));
    b.press("#its-choose");
    b.until("what it has", |s| !s.all("#yes-picks").is_empty());
    b.run(400.0);
    assert_eq!(
        picks(&b, "Skills"),
        [pick("soup", "Cook for many.", false), pick("stock", "Count what is left.", false)]
    );
    assert!(!b.all("#yes[disabled]").is_empty() && b.says("#yes-no") == "Cancel");
    b.press("#yes-pick-0-1");
    b.press("#yes");
    b.until("the stock", |s| has(s, "stock") && s.says(".whole-line").contains("Imported stock"));
    b.run(400.0);
    assert!(b.says(".whole-line").contains("Imported stock") && !has(&b, "soup"));
    a.run(16.0);
}

/// A skill came over with a press and was changed over there since. Whoever comes by sees that the two are not the same any
/// more, before any press, and this computer still has its own.
#[test]
fn what_both_have_and_have_differently_is_said_before_the_press() {
    let book = MemoryLookup::new();
    let mut a = screen_with("Studio", &book, |data| cookbook::put(data, "stock", "Count what is left."));
    let (mut b, _) = joined(&mut a, &book);
    no(&mut b);
    goes_away(&mut b);
    visits(&mut b, "From Studio: stock");
    b.press("#over-0");
    b.until("the stock", |s| has(s, "stock") && line(s).0.contains("Imported"));
    goes_away(&mut b);

    cookbook::put(&a.window.nova.data, "stock", "Count it twice.");
    visits(&mut b, "1 different on Studio");
    let here = std::fs::read_to_string(b.window.nova.data.join(".agents/skills/stock/SKILL.md")).unwrap();
    assert!(here.contains("Count what is left."), "nothing of it changed by looking");
    a.run(16.0);
}

/// The words of this skill are so many days old.
fn is_old(data: &Path, skill: &str, days: u64) {
    let file = data.join(".agents/skills").join(skill).join("SKILL.md");
    let at = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86_400 + 60);
    std::fs::File::options().write(true).open(file).unwrap().set_modified(at).unwrap();
}

fn words(s: &Screen, skill: &str) -> String {
    let file = s.window.nova.data.join(".agents/skills").join(skill).join("SKILL.md");
    std::fs::read_to_string(file).unwrap_or_default()
}

/// What stands lit on the sheet, of each that both have.
fn lit(s: &Screen) -> Vec<String> {
    let ui = &s.window.ui;
    let on = |it: NodeId| ui.query_all_in(it, "button.on").unwrap().first().map(|it| ui.text_content(*it));
    s.all(".differs-two").into_iter().map(|it| on(it).unwrap_or_default()).collect()
}

/// A Studio and a Laptop, each with its own soup, tea and lines per session, and a skill that only the Studio has.
fn both_have(book: &MemoryLookup) -> (Screen, Screen) {
    let mut a = screen_with("Studio", book, |data| {
        cookbook::put(data, "stock", "Count what is left.");
        cookbook::put(data, "tea", "Make tea as at home.");
        cookbook::put(data, "soup", "Cook for two.");
        is_old(data, "soup", 3);
    });
    a.window.nova.act(|d| assert!(d.set("lines", "3")));
    a.run(400.0);
    let (mut b, _) = joined(&mut a, book);
    no(&mut b);
    for (skill, about) in [("tea", "Make tea as in the shop."), ("soup", "Cook for many.")] {
        cookbook::put(&b.window.nova.data, skill, about);
    }
    is_old(&b.window.nova.data, "tea", 3);
    b.window.nova.act(|d| assert!(d.set("lines", "1")));
    goes_away(&mut b);
    (a, b)
}

/// The line says how many differ, and one press settles all as it is proposed: the newer one of each stays, here or there. Each
/// computer says what the other one changed, and brings its own back.
#[test]
fn what_differs_is_settled_with_one_press_and_comes_back_on_both_computers() {
    let book = MemoryLookup::new();
    let (mut a, mut b) = both_have(&book);
    visits(&mut b, "1 only on Studio, 3 different");
    assert_eq!(line(&b).1, ["Choose", "Sync"]);
    b.press("#over-0");
    let came = "Synced tea and stock from Studio, and soup to Studio";
    b.until("all of it", |s| line(s).0 == came);
    b.run(600.0);
    assert_eq!(line(&b).1, ["Undo"]);
    assert!(words(&b, "tea").contains("at home") && words(&a, "soup").contains("for many"));
    // Nobody knows which of the two values is newer, so each keeps its own.
    assert_eq!([is(&a, "lines"), is(&b, "lines")], ["3", "1"]);

    // The page stands still once it is there, so its window hears of it first.
    a.until("the word of it", |s| !s.window.nova.desk.carry_changed(false).is_empty());
    // It stands on the page of the pairing still.
    a.press("#connections");
    a.home();
    a.until("what was changed", |s| line(s).0 == "Laptop changed soup");
    assert_eq!(line(&a).1, ["Undo"]);
    a.press("#over-0");
    a.until("its own soup", |s| words(s, "soup").contains("for two") && line(s).0.is_empty());
    b.press("#over-0");
    b.until("its own tea", |s| words(s, "tea").contains("in the shop") && !has(s, "stock"));
    b.run(1_500.0);
    assert!(words(&b, "soup").contains("for many") && words(&a, "tea").contains("at home"));
    goes_away(&mut b);
    b.press("#connections");
    b.run(1_500.0);
    assert_eq!(line(&b).0, "", "they said that each keeps its own");
    // Until one of them is another one.
    goes_away(&mut b);
    cookbook::put(&a.window.nova.data, "tea", "Make tea for ten.");
    visits(&mut b, "1 different on Studio");
    a.run(16.0);
}

/// Whoever chooses sees both sides of each, why one of them stays and what is different in the words of a skill. A press takes
/// the other side, and one more on that side leaves both.
#[test]
fn whoever_chooses_sees_both_sides_and_takes_the_other_one() {
    let book = MemoryLookup::new();
    let (mut a, mut b) = both_have(&book);
    visits(&mut b, "1 only on Studio, 3 different");
    b.press("#over-choose-0");
    b.run(500.0);
    assert_eq!((b.says(".yes-title"), b.says("#yes")), ("Sync with Studio".into(), "Sync 3".into()));
    assert_eq!(b.each(".differs-heads > span"), ["Laptop", "Studio"]);
    assert_eq!(b.each(".differs .yes-pick-name"), ["soup", "tea", "Lines per session"]);
    let whys = ["Newer, changed today", "Newer, changed today", "Same age, both stay"];
    assert_eq!(b.each(".differs .yes-pick-under"), whys);
    assert_eq!(lit(&b), ["Changed today", "Changed today", ""]);

    b.press("#side-0-1-see");
    b.until("what is different", |s| !s.all(".differs .ch-code.came").is_empty());
    b.run(400.0);
    let [went, comes] = [".ch-code.went", ".ch-code.came"].map(|it| b.each(&format!("{it} .ch-text")).join(" "));
    assert!(went.contains("as in the shop") && comes.contains("as at home"), "{went} {comes}");
    // The other side stays then, so what goes and what stays change places.
    b.press("#side-0-1-here");
    b.until("the other way round", |s| s.each(".ch-code.came .ch-text").join(" ").contains("as in the shop"));
    assert_eq!(b.each(".differs .yes-pick-under")[1], "Your choice");
    b.press("#side-0-0-here");
    b.run(300.0);
    assert_eq!((lit(&b)[0].as_str(), b.each(".differs .yes-pick-under")[0].as_str()), ("", "Both stay"));
    let reaches = |b: &mut Screen, what: &str| {
        let it = b.one(what);
        b.window.ui.scroll_into_view(it, ScrollBlock::Nearest);
        b.run(200.0);
        b.press_with(it, PointerButton::Primary);
        b.run(300.0);
    };
    assert_eq!(b.says("#yes"), "Sync 2", "tea goes and stock comes");
    // That all stays as it is can be said too, and then no number promises anything.
    reaches(&mut b, "#side-0-1-here");
    reaches(&mut b, "#yes-pick-1-0");
    assert_eq!((b.says("#yes"), b.window.ui.attr(b.one("#yes"), "disabled").is_none()), ("Sync".into(), true));
    reaches(&mut b, "#side-0-1-here");
    reaches(&mut b, "#yes-pick-1-0");
    reaches(&mut b, "#side-0-2-there");
    assert_eq!(b.says("#yes"), "Sync 3");
    b.press("#yes");
    b.until("all of it", |s| line(s).0 == "Synced Lines per session and stock from Studio, and tea to Studio");
    b.until("the setting", |s| is(s, "lines") == "3");
    assert!(words(&a, "tea").contains("in the shop") && words(&b, "soup").contains("for many"));
    assert!(words(&a, "soup").contains("for two"));
    b.run(600.0);
    b.press("#over-0");
    b.until("its own again", |s| is(s, "lines") == "1" && !has(s, "stock"));
    b.until("and over there", |_| words(&a, "tea").contains("at home"));
    a.run(16.0);
}

/// The tea of both has more words than there is room for.
fn too_long(both: [&Screen; 2]) {
    for (s, word) in both.into_iter().zip(["there", "here"]) {
        let tea = s.window.nova.data.join(".agents/skills/tea");
        std::fs::write(tea.join("a.md"), (0..450).map(|n| format!("{word} {n}\n")).collect::<String>()).unwrap();
        std::fs::write(tea.join("z.md"), word).unwrap();
    }
}

/// What does not have room in the sheet is said to be too long, and not to be without words.
#[test]
fn a_file_that_is_too_long_for_the_sheet_says_so() {
    let book = MemoryLookup::new();
    let (mut a, mut b) = both_have(&book);
    too_long([&a, &b]);
    visits(&mut b, "1 only on Studio, 3 different");
    b.press("#over-choose-0");
    b.run(500.0);
    b.press("#side-0-1-see");
    b.until("the files", |s| s.says(".differs-words").contains("z.md"));
    let says = b.says(".differs-words");
    assert!(says.ends_with("z.mdToo long to show here") && !says.contains("shown as text"), "{says}");
    assert!(says.contains("The rest is too long to show here"), "{says}");
    a.run(16.0);
}

/// Of a file with other line ends, and of a line that nobody reads to its end, one is told what there is to know.
#[test]
fn line_ends_and_very_long_lines_say_what_they_are() {
    let book = MemoryLookup::new();
    let (mut a, mut b) = both_have(&book);
    for (s, end, word) in [(&a, "\r\n", "there"), (&b, "\n", "here")] {
        let tea = s.window.nova.data.join(".agents/skills/tea");
        std::fs::write(tea.join("ends.md"), ["Warm the pot.", "Wait.", ""].join(end)).unwrap();
        std::fs::write(tea.join("packed.js"), format!("{word} {}", "x".repeat(300_000))).unwrap();
    }
    std::fs::write(a.window.nova.data.join(".agents/skills/tea/bare.md"), "").unwrap();
    visits(&mut b, "1 only on Studio, 3 different");
    b.press("#over-choose-0");
    b.run(500.0);
    b.press("#side-0-1-see");
    b.until("the files", |s| s.says(".differs-words").contains("packed.js"));
    let says = b.says(".differs-words");
    assert!(says.contains("ends.mdOnly the line endings are different"), "{says}");
    assert!(says.contains("bare.mdThis file is empty"), "{says}");
    let mut more = b.each(".differs-words .ch-after");
    more.sort_unstable();
    assert_eq!(more, ["298005 more characters", "298006 more characters"]);
    assert!(b.each(".differs-words .ch-text").iter().all(|it| it.len() < 2_100), "no more than one reads");
    a.run(16.0);
}

/// The line on the first page is news for a day. On the page of this computer it goes back for as long as it can.
#[test]
fn what_another_computer_changed_goes_back_from_the_page_of_this_one() {
    let book = MemoryLookup::new();
    let (mut a, mut b) = both_have(&book);
    visits(&mut b, "1 only on Studio, 3 different");
    b.press("#over-0");
    b.until("all of it", |s| line(s).0.contains("and soup to Studio"));
    a.until("the word of it", |s| !s.window.nova.desk.carry_changed(false).is_empty());
    a.press("#connections");
    a.home();
    a.press("#this-computer");
    a.run(600.0);
    assert_eq!(a.says("#open-this-computer .whole-line"), "Laptop changed soup");
    a.press("#kept-0");
    a.until("its own soup", |s| words(s, "soup").contains("for two"));
    a.until("nothing more to go back", |s| s.all("#kept-0").is_empty());
}

/// Whoever presses and goes on with something else reads what came of it when they come back, and after that no more.
#[test]
fn what_came_while_one_was_elsewhere_is_said_when_one_comes_back() {
    let (book, own) = (MemoryLookup::new(), tempfile::tempdir().unwrap());
    let mut a = screen_with("Studio", &book, |data| {
        cookbook::put(data, "stock", "Count what is left.");
        let all = json!([{"key": uuid::Uuid::now_v7(), "name": "Vimium", "may": "", "not": "", "on": true}]);
        std::fs::create_dir_all(data.join("window")).unwrap();
        std::fs::write(data.join("window/extensions"), all.to_string()).unwrap();
    });
    let mut b = laptop(&mut a, &book, own.path());
    visits(&mut b, "From Studio: stock and Vimium");
    b.press("#over-0");
    passes_on(&mut b);
    let came = |s: &Screen| {
        let all = s.window.nova.desk.own_computers().into_iter().filter_map(|it| it.1.road);
        all.filter_map(|road| s.window.nova.desk.carrying(road)).any(|it| it.is == Is::Came)
    };
    b.until("all of it", |s| has(s, "stock") && came(s));
    b.run(3_000.0);
    visits(&mut b, "From Studio: Imported stock. Vimium is no longer available from its developer.");
    b.run(3_000.0);
    assert!(
        line(&b).0.contains("Vimium is no longer available from its developer"),
        "it stands there as long as one looks at it"
    );
    goes_away(&mut b);
    visits(&mut b, "From Studio: Vimium");
    a.run(16.0);
}

/// Where one sets a computer up one can choose as well. The question stands in its place, and when that is answered one is back
/// there and sees what comes of it.
#[test]
fn where_one_sets_a_computer_up_one_can_choose_as_well() {
    let book = MemoryLookup::new();
    let mut a = screen_with("Studio", &book, |data| {
        cookbook::put(data, "soup", "Cook for many.");
        cookbook::put(data, "stock", "Count what is left.");
    });
    let (mut b, _) = joined(&mut a, &book);
    no(&mut b);
    b.adds("#setup-here");
    let offers = |s: &Screen| s.each(".set-two .act") == ["Choose", "Import"];
    b.until("what there is", |s| offers(s) && s.says(".set-two").contains("soup and stock"));
    b.run(400.0);
    b.press("#set-choose-0");
    b.run(500.0);
    assert_eq!(b.says("#yes-picks + .yes-ways #yes"), "Import 2");
    // Whoever thinks better of it is where they were.
    b.key(Key::Escape, Default::default());
    b.until("it is back", |s| s.all("#yes-picks").is_empty() && offers(s));
    b.run(400.0);
    b.press("#set-choose-0");
    b.run(500.0);
    b.press("#yes-pick-0-0");
    b.press("#yes");
    b.until("the stock", |s| has(s, "stock") && s.says("#set-over-0").contains("Imported stock"));
    b.run(400.0);
    assert!(!has(&b, "soup") && b.all("#set-choose-0").is_empty() && b.all("#yes-picks").is_empty());
    a.run(16.0);
}

/// An extension that the person took away and added again themselves is theirs, and stays when what came goes again. And whoever
/// presses twice takes back what came last, not what came before that as well.
#[test]
fn what_one_added_oneself_since_stays() {
    let (book, own) = (MemoryLookup::new(), tempfile::tempdir().unwrap());
    let mut a = screen_with("Studio", &book, |data| {
        let dark = json!([{"key": uuid::Uuid::now_v7(), "name": "Dark Reader", "may": "", "not": "", "on": true}]);
        std::fs::create_dir_all(data.join("window")).unwrap();
        std::fs::write(data.join("window/extensions"), dark.to_string()).unwrap();
    });
    let mut b = laptop(&mut a, &book, own.path());
    let brings = |b: &mut Screen, what: &str| {
        visits(b, &format!("From Studio: {what}"));
        b.press("#over-0");
        b.until("it came", |s| line(s).0.contains("Imported"));
        goes_away(b);
    };
    brings(&mut b, "Dark Reader");
    let key = |s: &Screen| extensions::all(&s.window.nova).first().map(|it| it.key.clone());
    let came = key(&b);
    b.press("#connections");
    b.run(400.0);
    for what in [".shop-yours [id^=extension-]", "#open-extension [data-does=remove]"] {
        let node = b.one(what);
        b.window.ui.scroll_into_view(node, ScrollBlock::Center);
        b.run(200.0);
        b.press_with(node, PointerButton::Primary);
        b.run(400.0);
    }
    assert_eq!(key(&b), None);
    extensions::asks(&mut b.window.nova, "Dark Reader");
    b.run(400.0);
    b.press("#yes");
    b.until("it is there again", |s| key(s).is_some());
    assert_ne!(key(&b), came);
    goes_away(&mut b);

    for skill in ["stock", "soup"] {
        cookbook::put(&a.window.nova.data, skill, "Cook for many.");
        brings(&mut b, skill);
    }
    b.press("#connections");
    b.press("[id^=computer-]");
    b.run(600.0);
    b.press("#its-back");
    b.press("#its-back");
    let next = |s: &Screen, skill: &str| !has(s, skill) && !s.all("#its-back").is_empty();
    b.until("the soup is gone", |s| next(s, "soup"));
    b.run(1_000.0);
    assert!(has(&b, "stock"));
    b.press("#its-back");
    b.until("the stock is gone", |s| next(s, "stock"));
    b.run(1_000.0);
    b.press("#its-back");
    b.run(1_000.0);
    assert!(key(&b).is_some() && b.all("#its-back").is_empty());
    a.run(16.0);
}

/// One that took the pairing back gives nothing at once, also of what somebody looked at before.
#[test]
fn a_computer_that_takes_the_pairing_back_gives_nothing_more() {
    let (book, own) = (MemoryLookup::new(), tempfile::tempdir().unwrap());
    let mut a = studio(&book, own.path());
    let mut b = laptop(&mut a, &book, own.path());
    visits(&mut b, "7 only on Studio, 1 different");
    a.home();
    a.until("the row of the other one", |s| !s.all("[id^=phone-]").is_empty());
    for what in ["[id^=phone-]", "[data-does=remove]", "[data-does=remove]"] {
        a.window.ui.scroll_into_view(a.all(what)[0], ScrollBlock::Center);
        a.run(200.0);
        a.press_with(a.all(what)[0], PointerButton::Primary);
        a.run(400.0);
    }
    a.until("it is gone", |s| s.all("[id^=phone-]").is_empty());
    if !b.all("#over-0").is_empty() {
        b.press("#over-0");
    }
    b.until("an answer", |s| !line(s).0.contains("Syncing") && !line(s).1.contains(&"Sync".to_owned()));
    assert!(!has(&b, "stock") && b.window.nova.desk.plugins.is_empty());
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "takes pictures"]
fn pictures_of_what_comes_from_another_computer() {
    const SIZES: [(f32, f32); 3] = [(1440.0, 900.0), (900.0, 900.0), (480.0, 800.0)];
    let (book, own) = (MemoryLookup::new(), tempfile::tempdir().unwrap());
    let site = Orchard::open();
    let mut a = studio(&book, own.path());
    connects(&mut a, &site.link());
    let mut b = laptop(&mut a, &book, own.path());
    let wide = |s: &mut Screen| {
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(400.0);
    };
    let comes = |s: &mut Screen| {
        s.press("#connections");
        s.until("what the Studio has", |s| line(s).0.contains("only on Studio"));
        s.run(600.0);
    };
    for look in ["night", "black"] {
        b.window.nova.act(|d| assert!(d.set("frame", look)));
        b.run(400.0);
        comes(&mut b);
        b.shots(&format!("alike-{look}-1-line"), &SIZES, 400.0);
        wide(&mut b);
        b.press("#over-choose-0");
        b.run(600.0);
        b.shots(&format!("alike-{look}-2-chooses"), &SIZES, 400.0);
        wide(&mut b);
        folds(&mut b, "Plugins");
        folds(&mut b, "Skills");
        folds(&mut b, "Extensions");
        b.shots(&format!("alike-{look}-2-opens"), &SIZES, 400.0);
        wide(&mut b);
        b.key(Key::Escape, Default::default());
        b.run(400.0);
        b.adds("#setup-here");
        b.until("what there is", |s| !s.all("#set-choose-0").is_empty());
        b.run(600.0);
        b.shots(&format!("alike-{look}-2-sets-up"), &SIZES, 400.0);
        wide(&mut b);
        b.key(Key::Escape, Default::default());
        b.run(400.0);
        goes_away(&mut b);
    }
    comes(&mut b);
    b.press("#over-0");
    b.until("all of it", |s| line(s).0.contains("Synced"));
    b.until("the plugin", |s| s.window.nova.desk.plugins.len() == 1);
    b.shots("alike-3-came", &SIZES, 400.0);
    wide(&mut b);
    b.press("[id^=computer-]");
    b.run(600.0);
    b.shots("alike-4-its-page", &SIZES, 400.0);
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "takes pictures"]
fn pictures_of_what_both_have_differently() {
    const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];
    let book = MemoryLookup::new();
    let sites = [Orchard::open(), Orchard::open()];
    let mut a = screen_with("Studio", &book, |data| cookbook::put(data, "rice", "Cook rice."));
    let (mut b, _) = joined(&mut a, &book);
    no(&mut b);
    cookbook::put(&b.window.nova.data, "rice", "Cook rice.");
    connects(&mut b, &sites[0].link());
    b.run(600.0);
    let wide = |s: &mut Screen| {
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(400.0);
    };
    let shots = |s: &mut Screen, name: &str| {
        s.shots(&format!("differs-{name}"), &SIZES, 400.0);
        wide(s);
    };
    wide(&mut a);
    wide(&mut b);
    b.press("#control");
    b.press("#connections");
    b.run(2_000.0);
    shots(&mut b, "night-0-nothing");

    // Two are only there, and two are different.
    goes_away(&mut b);
    for (s, tea) in [(&mut a, "Make tea as at home."), (&mut b, "Make tea as in the shop.")] {
        cookbook::put(&s.window.nova.data, "tea", tea);
    }
    is_old(&b.window.nova.data, "tea", 3);
    cookbook::put(&a.window.nova.data, "stock", "Count what is left.");
    cookbook::put(&a.window.nova.data, "soup", "Cook for many.");
    for (s, lines) in [(&mut a, "3"), (&mut b, "1")] {
        s.window.nova.act(|d| assert!(d.set("lines", lines)));
        s.run(400.0);
    }
    visits(&mut b, "2 only on Studio, 2 different");
    shots(&mut b, "night-1-line");
    goes_away(&mut b);
    a.window.nova.act(|d| d.ask_server(AskServer::Add { text: sites[1].link(), mail: false }));
    a.until("the service of the other one", |s| s.window.nova.desk.servers().iter().any(|it| it.login.is_some()));
    visits(&mut b, "2 only on Studio, 3 different");
    for look in ["night", "black", "dusk"] {
        b.window.nova.act(|d| assert!(d.set("frame", look)));
        b.run(600.0);
        shots(&mut b, &format!("{look}-2-line"));
        b.press("#over-choose-0");
        b.run(600.0);
        shots(&mut b, &format!("{look}-3-chooses"));
        let tea = b.one("#side-0-1-see");
        b.window.ui.scroll_into_view(tea, ScrollBlock::Center);
        b.run(200.0);
        b.press_with(tea, PointerButton::Primary);
        b.until("the words", |s| !s.all(".differs .ch-code").is_empty());
        b.run(600.0);
        shots(&mut b, &format!("{look}-4-words"));
        b.key(Key::Escape, Default::default());
        b.run(400.0);
    }
    b.window.nova.act(|d| assert!(d.set("frame", "night")));
    b.run(400.0);
    b.press("#over-choose-0");
    b.run(500.0);
    b.press("#side-0-2-here");
    b.press("#yes");
    b.until("all of it", |s| line(s).0.contains("Synced"));
    b.run(600.0);
    shots(&mut b, "night-5-came");
    a.until("the word of it", |s| !s.window.nova.desk.carry_changed(false).is_empty());
    a.press("#connections");
    a.home();
    a.until("what was changed", |s| line(s).0 == "Laptop changed Lines per session");
    shots(&mut a, "night-6-over-there");
    b.press("#over-0");
    b.until("its own tea", |s| words(s, "tea").contains("in the shop") && !has(s, "stock"));
    b.run(1_500.0);
    shots(&mut b, "night-7-undone");
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "takes pictures"]
fn pictures_of_what_is_too_long_and_of_the_way_back() {
    const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];
    let book = MemoryLookup::new();
    let (mut a, mut b) = both_have(&book);
    too_long([&a, &b]);
    let shots = |s: &mut Screen, name: &str| {
        for look in ["night", "dusk"] {
            s.window.nova.act(|d| assert!(d.set("frame", look)));
            s.run(600.0);
            s.shots(&format!("differs-{look}-{name}"), &SIZES, 400.0);
        }
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(400.0);
    };
    visits(&mut b, "1 only on Studio, 3 different");
    b.press("#over-choose-0");
    b.run(500.0);
    b.press("#side-0-1-see");
    b.until("the files", |s| s.says(".differs-words").contains("z.md"));
    let last = *b.all(".differs-words .differs-does").last().unwrap();
    // The sheet grows still at the first, and then its end is further down.
    for _ in 0..2 {
        b.window.ui.scroll_into_view(last, ScrollBlock::End);
        b.run(1_000.0);
    }
    shots(&mut b, "8-too-long");
    b.key(Key::Escape, Default::default());
    b.run(400.0);
    b.press("#over-0");
    b.until("all of it", |s| line(s).0.contains("and soup to Studio"));
    a.until("the word of it", |s| !s.window.nova.desk.carry_changed(false).is_empty());
    a.press("#connections");
    a.home();
    a.press("#this-computer");
    a.run(600.0);
    shots(&mut a, "9-this-computer");
}
