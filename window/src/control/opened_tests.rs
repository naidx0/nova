//! One service, one agent opened at the right: who can use it, what it can do, where it works, and the way to take it away.

use std::sync::Arc;

use serde_json::json;
use stencil_ui::Key;

use super::orchard::Orchard;
use super::tests::{allows, connected, connects, tells};
use crate::tests::Screen;

/// Two agents who can answer, one who is signed out, and a service that reads one thing and changes another.
fn orchard() -> (Screen, Arc<Orchard>, String) {
    let site = Orchard::open();
    let mut s = Screen::with(|data| {
        let one = |name: &str, label: &str, signed: bool| json!({"name": name, "label": label, "version": "1.0.0", "signed_in": signed, "says_who": true});
        tells(
            data,
            "agents.json",
            &json!([one("claude", "Claude Code", true), one("codex", "Codex", true), one("devin", "Devin", false)]),
        );
        std::fs::create_dir_all(data.join("shop")).unwrap();
    });
    let shop = s.folder().join("shop").to_string_lossy().into_owned();
    s.window.nova.act(|d| d.make_project(0, "Shop", Some(shop)));
    connected(&mut s);
    connects(&mut s, &site.link());
    allows(&mut s, 1);
    let row = format!("#server-{}", s.window.nova.desk.servers()[0].id);
    s.until("it works", |s| s.works(&row));
    (s, site, row)
}

/// The drawing of 93: who can use it by name, and beside one that cannot why, with the press that mends it.
#[test]
fn an_open_service_names_who_can_use_it_and_beside_one_that_cannot_what_mends_it() {
    let (mut s, _site, row) = orchard();
    let open = s.opens(&row);
    s.until("who can", |s| s.each(&format!("{open} .who-one")) == ["Pretend", "Claude Code", "Codex"]);
    let not = format!("{open} .who-not");
    assert_eq!(s.each(&format!("{not} b")), ["Devin"]);
    assert!(s.says(&not).contains("Not signed in"), "{}", s.says(&not));
    assert_eq!(s.says(&format!("{not} .act")), "Sign in");
    assert_eq!(s.each(&format!("{open} h3")), ["Agents", "What it can do", "Works in"]);
}

/// What it can do stands there in words, and not as its program writes them. What agents may not is said, and nothing else.
#[test]
fn an_open_service_says_what_it_can_do_and_what_of_it_is_closed() {
    let (mut s, _site, row) = orchard();
    let open = s.opens(&row);
    let tools = format!("{open} .can-one");
    assert_eq!(s.each(&tools), ["Count", "PlantClosed"]);
    assert_eq!(s.says(&format!("{open} .can-many")), "1 reads, 1 changes things");
    let id = s.window.nova.desk.servers()[0].id;
    s.press(&format!("#agents-may-{id}"));
    s.until("both are open", |s| s.each(&tools) == ["Count", "Plant"]);
    assert_eq!(s.says(&format!("{open} [role=\"radiogroup\"]")), "Only readChange things");
}

/// Where it works: each project by its name with its switch, and one for all of them.
#[test]
fn an_open_service_is_switched_by_project_and_as_a_whole() {
    let (mut s, _site, row) = orchard();
    let open = s.opens(&row);
    let lines = format!("{open} .works-in .connected-line");
    s.until("where", |s| s.each(&lines) == ["In use", "Shop"]);
    let id = s.window.nova.desk.servers()[0].id;
    s.press(&format!("#switch-{id}"));
    s.until("off as a whole", |s| s.each(&lines) == ["In use"]);
}

/// Since when, and when it was used last and by whom, as with a skill.
#[test]
fn an_open_service_says_when_it_was_used_last() {
    let (mut s, _site, row) = orchard();
    let open = s.opens(&row);
    s.until("that it was not", |s| s.says(&open).contains("Added today. Not used yet"));
    let server = s.window.nova.desk.servers()[0].id;
    s.press("#new-tab");
    s.say("tool find_tool {\"words\":\"count apples\"}\ntool use_tool {\"tool\":\"$found\",\"arguments\":{}}\nsay I counted");
    s.until("an agent used it", |s| s.says(".answer").contains("I counted"));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    s.press("#connections");
    s.until("and says so", |s| s.says(&open).contains("Last used just now by Pretend"));
    assert!(s.window.nova.desk.server(server).is_some());
}

/// "Remove" stands there in sight, takes no question and has its way back.
#[test]
fn an_open_service_is_removed_with_one_press_and_comes_back_with_one() {
    let (mut s, _site, row) = orchard();
    let open = s.opens(&row);
    s.press(&format!("{open} [data-does=\"remove\"]"));
    s.until("it is gone, with its way back", |s| s.all(&row).is_empty() && !s.says(".need-just").is_empty());
    s.key(Key::Char('z'), Default::default());
    s.until("it is back", |s| !s.all(&row).is_empty() && s.all(".need-just").is_empty());
}
