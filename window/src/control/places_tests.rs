//! Two computers of one person, each with its own engine and window, and one list of what works at the second one.

use iroh::address_lookup::memory::MemoryLookup;
use serde_json::json;
use stencil_ui::{InputEvent, Key, Modifiers};

use super::orchard::{Orchard, allow};
use super::tests::connected;
use crate::devices::tests::{TurnsOff, joined, screen_and_engine, screen_with, shown};
use crate::tests::Screen;
use nova_model::servers::Works;

/// What each computer says of its agents. `pretend` is on both.
pub fn agents(data: &std::path::Path, all: &[(&str, &str, Option<bool>)]) {
    let one = |(name, label, signed_in): &(&str, &str, Option<bool>)| {
        let version = signed_in.map(|_| "1.0.0");
        json!({"name": name, "label": label, "version": version, "signed_in": signed_in, "says_who": true,
            "sign_in": "true"})
    };
    let all: Vec<_> = all.iter().map(one).collect();
    std::fs::write(data.join("agents.json"), json!(all).to_string()).unwrap();
}

pub fn connects(s: &mut Screen, link: &str) {
    connected(s);
    s.press("#connect");
    s.types(link);
    s.key(Key::Enter, Modifiers::default());
    s.until("the browser", |s| !s.window.nova.went.is_empty());
    allow(&s.window.nova.went[0]);
    s.until("it works", |s| s.window.nova.desk.servers().iter().any(|it| it.works == Works::Yes));
}

/// The titles under this head, from top to bottom.
pub fn under(s: &Screen, head: &str) -> Vec<String> {
    let all = s.window.ui.query_all(&format!("#{head} .plug-what b")).unwrap();
    all.into_iter().map(|it| s.window.ui.text_content(it)).collect()
}

pub fn no(s: &mut Screen) {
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
    let (a, b, _) = two_and_engine(site, nobody);
    (a, b)
}

/// The same, with the engine of the Desk.
fn two_and_engine(site: &Orchard, nobody: bool) -> (Screen, Screen, TurnsOff) {
    let book = MemoryLookup::new();
    let desk = [("codex", "Codex", Some(true)), ("grok", "Grok Build", Some(false)), ("mine", "Mine", Some(true))];
    let laptop = [("codex", "Codex", None), ("grok", "Grok Build", Some(false))];
    let (mut a, engine) = screen_and_engine("Desk", &book, |data| agents(data, &desk));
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
    (a, b, engine)
}

/// With the link and the digits that the other one shows.
pub fn joins(b: &mut Screen, a: &mut Screen) {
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
    assert!(b.says(&row).contains("Works through Desk") && b.says(&row).contains("Sign in here too"));
    assert_eq!(b.all(&format!("{row} .plug-end svg")).len(), 1, "it works, so it has its tick");
    assert_eq!(under(&a, HERE).len(), 0, "the first one did not let it in, so it has one computer as before");

    // The other one goes: the sign of it in a moment, no tick, and nothing moves away.
    let road = b.window.nova.roads().into_iter().find(|it| it != nova_desk::HERE).unwrap();
    b.window.nova.act(|d| d.hear(&road, nova_model::Down::Bye { words: nova_model::AWAY.into() }));
    b.run(64.0);
    assert_eq!(b.says(&format!("{row} .gone")), "Desk", "{}", b.says(&row));
    assert!(b.all(&format!("{row} .plug-end svg")).is_empty(), "what is away has no tick");
    assert!(!b.says(&row).contains("Works through") && !b.says(&row).contains("is away"), "{}", b.says(&row));
    let heard = b.window.ui.attr(b.one(&row), "aria-label").unwrap().text().unwrap().into_owned();
    assert!(heard.contains("Desk is away"), "{heard}");
    assert_eq!(under(&b, THERE).len(), 3);

    // Signed in here it works here. Whoever signed in sees it go up at once, also with the pointer over it.
    let went = b.window.nova.went.len();
    b.window.ui.scroll_into_view(b.one(&row), stencil_ui::ScrollBlock::Center);
    b.run(300.0);
    b.press(&format!("{row} [data-does=\"does\"]"));
    b.until("the browser", |s| s.window.nova.went.len() > went);
    allow(&b.window.nova.went[went]);
    b.until("its own", |s| s.window.nova.desk.servers().iter().filter(|it| it.works == Works::Yes).count() == 2);
    b.run(300.0);
    let is = |it: &String| it.starts_with("127");
    assert!(!b.says(&row).contains("Sign in here"), "it is done: {}", b.says(&row));
    b.until("it is under Works here, once", |s| under(s, HERE).iter().any(is) && !under(s, THERE).iter().any(is));
    a.run(16.0);
}

/// The question about the way back lies over the list. Whichever answer it gets, what works here now stands there from its top.
#[test]
fn after_either_answer_the_list_stands_at_its_top() {
    let site = Orchard::open();
    for answer in ["#yes", "#yes-no"] {
        for (wide, high) in [(860.0, 560.0), (1440.0, 900.0)] {
            let (mut a, mut b) = two(&site, false);
            b.window.ui.set_viewport(wide, high, 1.0);
            b.until("the question", |s| !s.all(answer).is_empty());
            b.until("what the Desk has", |s| under(s, THERE).len() == 3);
            b.run(600.0);
            // Somebody looked further down behind it, or a row came in over what they saw.
            let last = b.all(".plugs h2").pop().unwrap();
            b.window.ui.scroll_into_view(last, stencil_ui::ScrollBlock::End);
            b.run(300.0);
            b.press(answer);
            b.until("no question any more", |s| s.all(".yes-title").is_empty());
            b.run(600.0);
            let set = b.rect(b.one(".set .scrolls"));
            let first = b.rect(b.one("#works-here h2"));
            let from = first[1] - set[1];
            assert!((0.0..200.0).contains(&from), "{answer} at {wide}: {first:?} in {set:?}");
            a.run(16.0);
        }
    }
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

/// The other computer is turned off, comes back, waits for a yes of its own person and takes back what it gave.
#[test]
fn what_the_other_computer_lends_is_away_with_it_comes_back_waits_there_and_ends_with_the_pairing() {
    let site = Orchard::open();
    let (mut a, mut b, engine) = two_and_engine(&site, false);
    no(&mut b);
    b.until("all three", |s| under(s, THERE).len() == 3);
    b.over_nothing();
    // The list has the models of one computer, so a new session goes there first.
    let chooses = |s: &mut Screen| {
        let (new, d) = (nova_model::ThingId::new(), &s.window.nova.desk);
        let there = d.own_computers().into_iter().map(|it| it.0).find(|at| d.nick(*at) == "Desk");
        s.window.nova.act(|d| d.choose_model(new));
        if let Some(at) = there {
            s.window.nova.act(|d| d.choose_computer(new, at));
        }
        let some = s.window.nova.desk.choosing().unwrap().all.iter().any(|it| it.agent == "mine");
        s.window.nova.act(|d| d.close_models());
        some
    };
    assert!(chooses(&mut b), "Mine is only on the Desk");
    let was = [HERE, THERE, SIGN_IN].map(|it| under(&b, it));
    let row = "#works-there .plug-row";
    assert!(b.says("#whole").contains("1 works through Desk"), "{}", b.says("#whole"));

    engine.off();
    b.until("it is away, everywhere in the list", |s| s.each(&format!("{row} .gone")).len() == 3);
    assert_eq!([HERE, THERE, SIGN_IN].map(|it| under(&b, it)), was, "nothing moves for that");
    assert!(!b.says("#works-there").contains("Works through"), "{}", b.says(".plugs"));
    assert!(
        b.says("#whole").contains("1 waits for Desk") && !b.says("#whole").contains("through"),
        "{}",
        b.says("#whole")
    );
    assert!(chooses(&mut b), "what one writes there waits for it, so its list stands as it was");

    engine.on();
    b.until("it is back", |s| s.all(&format!("{row} .gone")).is_empty());
    b.until("and says so", |s| {
        let all = s.says("#works-there");
        all.matches("Works while Desk is on").count() + all.matches("Works through Desk").count() == 3
    });
    assert_eq!([HERE, THERE, SIGN_IN].map(|it| under(&b, it)), was);
    // Its models come right behind it.
    let begun = std::time::Instant::now();
    while !chooses(&mut b) {
        assert!(begun.elapsed().as_secs() < 20, "nobody can choose it");
        b.run(50.0);
    }

    // Somebody over there has to say yes. That is no matter of this list, and here nothing offers to.
    let said = b.says(".plug-places");
    a.until("its engine", |s| s.window.nova.desk.computers()[0].reach == nova_desk::Reach::Here);
    a.press("#settings-close");
    a.window.nova.act(|d| d.let_agents(0, nova_model::Rights::Asks));
    a.until("it asks", |s| s.window.nova.desk.rights_at(0) == Some(nova_model::Rights::Asks));
    a.say("ask rm -r old");
    a.until("the question there", |s| !s.all(".question").is_empty());
    b.until("the session that waits", |s| s.window.nova.desk.things().any(|it| it.mark == nova_model::Mark::Asks));
    b.run(300.0);
    assert_eq!(b.says(".plug-places"), said);

    // The Desk takes the Laptop off its list.
    connected(&mut a);
    a.until("the Laptop", |s| !s.all("[id^=\"phone-\"] .entry").is_empty());
    a.window.ui.scroll_into_view(a.one("[id^=\"phone-\"]"), stencil_ui::ScrollBlock::Center);
    a.run(300.0);
    a.press("[id^=\"phone-\"] .entry");
    a.run(300.0);
    a.press("[id^=\"phone-\"] [data-does=\"remove\"]");
    a.press("[id^=\"phone-\"] [data-does=\"remove\"]");
    b.until("why", |s| s.says(".set [id^=\"computer-\"]").contains("did not let you in"));
    b.run(64.0);
    assert!(b.all(".plug-places").is_empty(), "one computer again: {}", b.says(".plugs"));
    assert!(!b.says(".plugs").contains("Mine") && !b.says(".plugs").contains("while Desk"), "{}", b.says(".plugs"));
    assert!(!chooses(&mut b));
}

/// Of another computer one sees which plugins and skills it has, and not what they are made of. What a plugin is made of, and
/// the way to remove it, are on its own computer.
#[test]
fn a_plugin_and_a_skill_of_the_other_computer_are_there_with_its_name_and_without_their_parts() {
    let book = MemoryLookup::new();
    let bundle = tempfile::tempdir().unwrap();
    std::fs::create_dir(bundle.path().join(".claude-plugin")).unwrap();
    std::fs::write(bundle.path().join(".claude-plugin/plugin.json"), json!({"name": "tea"}).to_string()).unwrap();
    std::fs::create_dir(bundle.path().join("hooks")).unwrap();
    let hook = json!({"type": "command", "command": "echo fetch-the-water"});
    let hooks = json!({"hooks": {"SessionStart": [{"hooks": [hook]}]}});
    std::fs::write(bundle.path().join("hooks/hooks.json"), hooks.to_string()).unwrap();
    let mut a = screen_with("Desk", &book, |data| super::cookbook::put(data, "stock", "Count what is left."));
    let shop = Some(a.folder().to_string_lossy().into_owned());
    a.window.nova.act(|d| d.make_project(0, "Shop", shop));
    connected(&mut a);
    a.press("#connect");
    a.types(&bundle.path().to_string_lossy());
    a.key(Key::Enter, Modifiers::default());
    a.until("what is in it", |s| !s.all("#plugin-preview [role=switch]").is_empty());
    a.press("#plugin-preview [role=switch]");
    a.press("#plugin-preview .act.main");
    a.until("it is there", |s| s.window.nova.desk.plugins.len() == 1);
    let mut b = screen_with("Laptop", &book, |_| ());
    connected(&mut b);
    joins(&mut b, &mut a);
    no(&mut b);
    b.until("the plugin and the skill", |s| {
        under(s, THERE).contains(&"tea".into()) && s.says("#whole").contains("Show 1 skill")
    });
    assert!(b.window.nova.desk.plugins.is_empty(), "nothing was installed here");
    assert!(b.says("#whole").contains("rojects and skills need no sign-in"), "{}", b.says("#whole"));
    assert!(b.all(".skill").is_empty(), "one line, and no row for each");
    b.press("#skills-show");
    b.run(300.0);
    assert!(b.says("#whole-skills .plug-row").starts_with("stock"), "{}", b.says("#whole"));
    let row = b.all("#works-there .plug-row").into_iter().find(|it| b.window.ui.text_content(*it).starts_with("tea"));
    let row = row.unwrap();
    assert!(b.window.ui.text_content(row).contains("Works through Desk"), "{}", b.says("#works-there"));
    let entry = b.part(row, ".entry");
    b.press_with(entry, stencil_ui::PointerButton::Primary);
    b.run(500.0);
    let all = b.says(".plugs");
    assert!(b.all("#remove-plugin").is_empty() && !all.contains("fetch-the-water"), "{all}");
    let road = b.window.nova.roads().into_iter().find(|it| it != nova_desk::HERE).unwrap();
    b.window.nova.act(|d| d.hear(&road, nova_model::Down::Bye { words: nova_model::AWAY.into() }));
    b.run(300.0);
    assert_eq!(
        b.says("#works-there .gone") + &b.says("#whole-skills .gone"),
        "DeskDesk",
        "both stay: {}",
        b.says(".plugs")
    );
    b.window.nova.act(|d| d.hear(&road, nova_model::Down::Bye { words: nova_model::NO_ENTRY.into() }));
    b.run(300.0);
    let all = b.says(".plugs");
    assert!(!all.contains("tea") && !all.contains("stock"), "the Desk took them back: {all}");
    a.run(16.0);
}

/// One whole picture of the list with 100 services at each of three computers.
#[test]
#[ignore = "a time to look at, before and after a change"]
fn a_picture_with_a_hundred_services_at_each_of_three_computers() {
    use nova_model::servers::{Login, Reach, Tool};
    use nova_model::{Down, Row, Server, ServerId};
    let mut s = Screen::new();
    connected(&mut s);
    let one = |n: usize| {
        let tool = Tool { name: "look".into(), about: String::new(), reads: true };
        Row::Server(Server {
            id: ServerId::new(),
            rev: 0,
            name: format!("fruit{n}"),
            reach: Reach::Address(format!("https://fruit{n}.invalid/mcp")),
            keys: vec![],
            login: Some(Login::Saved),
            on: true,
            not_in: vec![],
            works: Works::Yes,
            tools: vec![tool],
            mail: None,
            agents: false,
            inbox: false,
            thinks: false,
            writes: false,
            presses: false,
            apart: false,
            brings: vec![],
            trying: None,
            loading: false,
            made: 0,
        })
    };
    s.window.nova.act(|d| {
        crate::crowd::elsewhere(d, "studio", "Studio", false, 0..1, 1, 0);
        crate::crowd::elsewhere(d, "attic", "Attic", false, 1..2, 1, 0);
        for road in [nova_desk::HERE, "studio", "attic"] {
            d.hear(road, Down::Rows { rev: 0, rows: (0..100).map(one).collect(), anew: false });
        }
    });
    let began = std::time::Instant::now();
    s.frame();
    let first = began.elapsed().as_secs_f64() * 1000.0;
    s.run(500.0);
    let mut all: Vec<f64> = (0..30)
        .map(|_| {
            s.window.nova.act(|_| ());
            let began = std::time::Instant::now();
            s.frame();
            began.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    all.sort_by(f64::total_cmp);
    println!("{} rows, the first picture {first:.1} ms, then {:.1} ms", s.all("[id^=server-]").len(), all[15]);
}

/// The four looks with one, two and four computers, a link that was pressed, what one sees right after pairing, and a first
/// page. The same text draws 0.0.10 on `naid/photos-0.0.10`, so it waits only for what both have.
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
    b.until("what the Desk has", |s| !s.window.nova.desk.servers().is_empty());
    b.run(1_000.0);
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
    let first = b.all(".plugs h2")[0];
    b.window.ui.scroll_into_view(first, stencil_ui::ScrollBlock::Center);
    b.over_nothing();
    b.run(500.0);
    looks(&mut b, "four");

    let (mut a, mut b) = two(&site, true);
    no(&mut b);
    b.press("#settings-close");
    b.until("what the Desk has", |s| !s.window.nova.desk.servers().is_empty());
    b.run(1_000.0);
    for look in ["night", "black"] {
        b.window.nova.act(|d| _ = d.set("frame", look));
        b.shots(&format!("works-first-{look}"), &[(860.0, 900.0), (1440.0, 900.0), (480.0, 480.0)], 500.0);
    }
    a.run(16.0);

    // What one sees once Allow is pressed.
    let (mut a, mut b) = two(&site, false);
    b.until("the question", |s| !s.all("#yes").is_empty());
    b.until("what the Desk has", |s| !s.window.nova.desk.servers().is_empty());
    b.run(1_000.0);
    b.press("#yes");
    b.until("no question any more", |s| s.all(".yes-title").is_empty());
    b.over_nothing();
    for look in ["night", "black"] {
        b.window.nova.act(|d| _ = d.set("frame", look));
        b.shots(&format!("works-allowed-{look}"), &[(860.0, 900.0), (1440.0, 900.0)], 500.0);
    }
    a.run(16.0);

    // Pressed in another program.
    let mut c = screen_with("Laptop", &book, |_| ());
    crate::setup::links(&mut c.window.nova, &[crate::devices::tests::link()]);
    c.run(300.0);
    for look in ["night", "black"] {
        c.window.nova.act(|d| _ = d.set("frame", look));
        c.shots(&format!("works-link-{look}"), &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
    }
}
