//! Two computers of one person, each with its own engine and window, and one list of what works at the second one.

use iroh::address_lookup::memory::MemoryLookup;
use serde_json::json;
use stencil_ui::{InputEvent, Key, Modifiers};

use super::orchard::{Orchard, allow};
use super::tests::connected;
use crate::devices::tests::{joined, screen_with, shown};
use crate::tests::Screen;
use nova_model::servers::Works;

/// What each computer says of its agents. `pretend` is on both.
fn agents(data: &std::path::Path, all: &[(&str, &str, Option<bool>)]) {
    let one = |(name, label, signed_in): &(&str, &str, Option<bool>)| {
        let version = signed_in.map(|_| "1.0.0");
        json!({"name": name, "label": label, "version": version, "signed_in": signed_in, "says_who": true,
            "sign_in": "true"})
    };
    let all: Vec<_> = all.iter().map(one).collect();
    std::fs::write(data.join("agents.json"), json!(all).to_string()).unwrap();
}

fn connects(s: &mut Screen, link: &str) {
    connected(s);
    s.press("#connect");
    s.types(link);
    s.key(Key::Enter, Modifiers::default());
    s.until("the browser", |s| !s.window.nova.went.is_empty());
    allow(&s.window.nova.went[0]);
    s.until("it works", |s| s.window.nova.desk.servers().iter().any(|it| it.works == Works::Yes));
}

/// The titles under this head, from top to bottom.
fn under(s: &Screen, head: &str) -> Vec<String> {
    let all = s.window.ui.query_all(&format!("#{head} .plug-what b")).unwrap();
    all.into_iter().map(|it| s.window.ui.text_content(it)).collect()
}

fn no(s: &mut Screen) {
    s.until("the question", |s| !s.all("#yes-no").is_empty());
    s.press("#yes-no");
    s.run(500.0);
}

const HERE: &str = "works-here";
const THERE: &str = "works-there";
const SIGN_IN: &str = "wants-sign-in";

/// The Desk with a service and with Codex signed in, and a new Laptop where Grok wants a sign-in and Codex is not.
/// `nobody`: no other agent works on the Laptop.
fn two(site: &Orchard, nobody: bool) -> (Screen, Screen) {
    let book = MemoryLookup::new();
    let desk = [("codex", "Codex", Some(true)), ("grok", "Grok Build", Some(false)), ("mine", "Mine", Some(true))];
    let laptop = [("codex", "Codex", None), ("grok", "Grok Build", Some(false))];
    let mut a = screen_with("Desk", &book, |data| agents(data, &desk));
    connects(&mut a, &site.link());
    let mut b = screen_with("Laptop", &book, |data| {
        agents(data, &laptop);
        if nobody {
            std::fs::write(data.join("absent"), "").unwrap();
        }
    });
    connected(&mut b);
    assert!(b.all(".plug-places").is_empty(), "one computer has nothing to tell apart: {}", b.says(".plugs"));
    let heads = b.says(".plugs h2");
    assert!(heads.contains("Agents") && !heads.contains("Works here"), "{heads}");
    joins(&mut b, &mut a);
    b.until("the other computer", |s| s.window.nova.desk.own_computers().len() == 2);
    (a, b)
}

/// With the link and the digits that the other one shows.
fn joins(b: &mut Screen, a: &mut Screen) {
    let (link, digits) = shown(a);
    b.window.ui.scroll_into_view(b.one("#join"), stencil_ui::ScrollBlock::Center);
    b.run(300.0);
    b.press("#join");
    b.does(InputEvent::Paste(link));
    b.run(64.0);
    b.types(&digits);
}

#[test]
fn after_pairing_one_sees_what_works_here_what_needs_the_other_and_what_wants_a_sign_in() {
    let site = Orchard::open();
    let (mut a, mut b) = two(&site, false);
    no(&mut b);
    b.until("the three heads", |s| [HERE, THERE, SIGN_IN].iter().all(|it| !under(s, it).is_empty()));
    b.until("the service", |s| under(s, THERE).len() == 3);
    b.run(600.0);
    let set = b.rect(b.one(".set .scrolls"));
    let first = b.rect(b.one("#works-here h2"));
    assert!(first[1] >= set[1] && first[1] < set[1] + 200.0, "one sees it from its top: {first:?} in {set:?}");
    assert_eq!(under(&b, THERE)[..2], ["Codex", "Mine"], "{}", b.says(".plugs"));
    assert_eq!(under(&b, SIGN_IN), ["Grok Build"]);
    assert_eq!(b.says("#works-there h2"), "Needs the other computer");
    let codex = b.says("#works-there #program-1");
    assert!(codex.contains("Works while Desk is on") && codex.contains("Install here"), "{codex}");
    let orchard = b.window.nova.desk.servers()[0].id;
    let row = format!("#server-{orchard}");
    assert!(b.says(&row).contains("Works while Desk is on") && b.says(&row).contains("Sign in here too"));
    assert_eq!(b.all(&format!("{row} .plug-end svg")).len(), 1, "it works, so it has its tick");
    assert_eq!(under(&a, HERE).len(), 0, "the first one did not let it in, so it has one computer as before");

    // The other one goes: the sign of it in a moment, no tick, and nothing moves away.
    let road = b.window.nova.roads().into_iter().find(|it| it != nova_desk::HERE).unwrap();
    b.window.nova.act(|d| d.hear(&road, nova_model::Down::Bye { words: nova_model::AWAY.into() }));
    b.run(64.0);
    assert_eq!(b.says(&format!("{row} .gone")), "Desk", "{}", b.says(&row));
    assert!(b.all(&format!("{row} .plug-end svg")).is_empty(), "what is away has no tick");
    assert!(!b.says(&row).contains("Works while") && !b.says(&row).contains("is away"), "{}", b.says(&row));
    let heard = b.window.ui.attr(b.one(&row), "aria-label").unwrap().text().unwrap().into_owned();
    assert!(heard.contains("Desk is away"), "{heard}");
    assert_eq!(under(&b, THERE).len(), 3);

    // Signed in here it works here. The row stays under the pointer until that leaves.
    let went = b.window.nova.went.len();
    b.window.ui.scroll_into_view(b.one(&row), stencil_ui::ScrollBlock::Center);
    b.run(300.0);
    b.press(&format!("{row} [data-does=\"does\"]"));
    b.until("the browser", |s| s.window.nova.went.len() > went);
    allow(&b.window.nova.went[went]);
    b.until("its own", |s| s.window.nova.desk.servers().iter().filter(|it| it.works == Works::Yes).count() == 2);
    b.run(300.0);
    let is = |it: &String| it.starts_with("127");
    assert!(under(&b, THERE).iter().any(is) && !under(&b, HERE).iter().any(is), "{}", b.says(".plugs"));
    assert!(!b.says(&row).contains("Sign in here"), "it is done: {}", b.says(&row));
    b.over_nothing();
    b.until("it is under Works here, once", |s| under(s, HERE).iter().any(is) && !under(s, THERE).iter().any(is));
    a.run(16.0);
}

/// On a computer where nobody can answer yet, the ones of the other computer stand over the question for a plan.
#[test]
fn a_first_page_offers_who_works_on_the_other_computer() {
    let site = Orchard::open();
    let (mut a, mut b) = two(&site, true);
    no(&mut b);
    b.press("#settings-close");
    b.run(400.0);
    b.until("who works there", |s| !s.all("#lends-codex").is_empty());
    let says = b.says(".minute-lends");
    assert!(says.contains("Codex") && says.contains("Works while Desk is on"), "{says}");
    assert!(!says.contains("Grok"), "nobody is signed in there: {says}");
    assert!(b.says(".minute").contains("Sign in to Grok Build"), "and one can still have it here");
    b.press("#lends-all");
    b.run(300.0);
    assert!(!b.all("#works-here, #works-there").is_empty(), "all of the same list");
    b.press("#settings-close");
    b.run(400.0);
    b.press("#lends-codex");
    b.run(300.0);
    let thing = b.window.nova.desk.front().thing().unwrap();
    assert_eq!(b.window.nova.desk.pick_of(thing).map(|it| it.agent), Some("codex".into()));
    assert_eq!(b.window.nova.desk.paper(thing).computer, Some("Desk"));
    a.run(16.0);
}

/// The four looks with one, two and four computers, what one sees right after pairing, and a first page.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_works_where() {
    let looks = |s: &mut Screen, name: &str| {
        for look in ["night", "black", "dusk", "ultra"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.run(400.0);
            s.shots(&format!("works-{name}-{look}"), &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
        }
    };
    let site = Orchard::open();
    let book = MemoryLookup::new();
    let desk = [("codex", "Codex", Some(true)), ("grok", "Grok Build", Some(false)), ("mine", "Mine", Some(true))];
    let mut a = screen_with("Desk", &book, |data| agents(data, &desk));
    connects(&mut a, &site.link());
    looks(&mut a, "one");
    let laptop = [("codex", "Codex", None), ("grok", "Grok Build", Some(false)), ("claude", "Claude Code", Some(true))];
    let mut b = screen_with("Laptop", &book, |data| agents(data, &laptop));
    connected(&mut b);
    joins(&mut b, &mut a);
    b.until("the question", |s| !s.all("#yes-no").is_empty());
    b.until("what works there", |s| under(s, THERE).len() == 3);
    b.run(500.0);
    looks(&mut b, "paired");
    no(&mut b);
    b.over_nothing();
    looks(&mut b, "two");
    let row = format!("#server-{}", b.window.nova.desk.servers()[0].id);
    b.press(&format!("{row} .entry"));
    b.run(500.0);
    b.shots("works-open", &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
    b.press(&format!("{row} .entry"));
    // Two more, and the first goes away.
    let more = [("omp", "OMP", Some(true)), ("devin", "Devin", Some(false))];
    let mut others = vec![];
    for name in ["Attic", "A computer with quite a long name"] {
        let mut c = screen_with(name, &book, |data| agents(data, &more));
        joins(&mut b, &mut c);
        b.until("the next one", |s| s.window.nova.desk.own_computers().len() == 3 + others.len());
        no(&mut b);
        others.push(c);
    }
    let road = b
        .window
        .nova
        .desk
        .own_computers()
        .iter()
        .find_map(|(_, it)| (it.name == "Desk").then(|| it.road.unwrap().to_owned()));
    b.window.nova.act(|d| d.hear(&road.unwrap(), nova_model::Down::Bye { words: nova_model::AWAY.into() }));
    b.window.ui.scroll_into_view(b.one("#works-here"), stencil_ui::ScrollBlock::Center);
    b.over_nothing();
    b.run(500.0);
    looks(&mut b, "four");

    let (mut a, mut b) = two(&site, true);
    no(&mut b);
    b.press("#settings-close");
    b.until("who works there", |s| !s.all("#lends-codex").is_empty());
    b.shots("works-first", &[(860.0, 900.0), (1440.0, 900.0), (480.0, 480.0)], 500.0);
    a.run(16.0);
}
