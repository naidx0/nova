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
    s.every();
    s.press("#connect");
    s.types(link);
    s.key(Key::Enter, Modifiers::default());
    s.until("the browser", |s| !s.window.nova.went.is_empty());
    allow(&s.window.nova.went[0]);
    s.until("it works", |s| s.window.nova.desk.servers().iter().any(|it| it.works == Works::Yes));
}

/// Of the services there and the agents on their page, from top to bottom: those that work here, those that need another computer, and
/// those that need the person.
pub fn under(s: &Screen, what: &str) -> Vec<String> {
    let ui = &s.window.ui;
    let name = |it: stencil_ui::NodeId| ui.text_content(s.part(it, "b"));
    if what == SIGN_IN {
        let all = s.all(".shop-needs .shop-need").into_iter();
        return all.filter(|it| ui.query_all_in(*it, ".good").unwrap().is_empty()).map(name).collect();
    }
    let needs = under(s, SIGN_IN);
    let heard = |it| ui.attr(it, "aria-label").and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default();
    let services = s.all(".shop [aria-label=\"Services\"] .shop-line:not(#add-service)").into_iter();
    let all = services
        .map(|it| (name(it), heard(it)))
        .chain(super::roster_tests::lines(s).into_iter().map(|(it, _)| (it.name.clone(), it.heard())));
    let there = |it: &str| ["on Desk", "via ", "while ", " is offline"].iter().any(|words| it.contains(words));
    all.filter(|it| there(&it.1) == (what == THERE)).map(|it| it.0).filter(|it| !needs.contains(it)).collect()
}

pub fn no(s: &mut Screen) {
    s.until("the question", |s| !s.all("#yes-no").is_empty());
    s.press("#yes-no");
    s.run(500.0);
}

pub const HERE: &str = "here";
pub const THERE: &str = "there";
pub const SIGN_IN: &str = "the person";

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
    assert!(under(&b, THERE).is_empty(), "one computer has nothing to tell apart: {}", b.says(".shop"));
    joins(&mut b, &mut a);
    b.until("the other computer", |s| s.window.nova.desk.own_computers().len() == 2);
    (a, b, engine)
}

/// With the link and the digits that the other one shows.
pub fn joins(b: &mut Screen, a: &mut Screen) {
    let (link, digits) = shown(a);
    if b.all(".shop").is_empty() {
        b.press("#connections");
    }
    crate::devices::tests::another(b);
    b.press("#join");
    b.does(InputEvent::Paste(link));
    b.run(64.0);
    b.types(&digits);
    // It says that the other one is there, and the list has it.
    b.until("the other computer", |s| s.window.nova.desk.own_computers().len() > 1);
    b.run(300.0);
}

/// The Laptop has no agent of its own, and the one of the Desk works for it. So none is needed before anything else, and one
/// can still get one here.
#[test]
fn who_has_an_agent_at_the_other_computer_is_not_told_to_get_one_first() {
    let book = MemoryLookup::new();
    let (mut a, _engine) = screen_and_engine("Desk", &book, |data| agents(data, &[("codex", "Codex", Some(true))]));
    connected(&mut a);
    let mut b = screen_with("Laptop", &book, |data| {
        agents(data, &[("codex", "Codex", None), ("grok", "Grok Build", None)]);
        std::fs::write(data.join("absent"), "").unwrap();
    });
    connected(&mut b);
    assert_eq!(b.each(".shop-side h3")[0], "No agents installed yet");
    joins(&mut b, &mut a);
    b.until("the other computer", |s| s.window.nova.desk.own_computers().len() == 2);
    no(&mut b);
    b.until("the one of the Desk", |s| under(s, THERE).iter().any(|it| it == "Codex"));
    b.run(600.0);
    assert!(b.all(".shop-agents").is_empty(), "{}", b.says(".shop-side"));
    b.press("#to-agents");
    b.until("one that can come here", |s| s.each(".roster-name").iter().any(|it| it == "Grok Build"));
}

#[test]
fn after_pairing_one_sees_what_works_here_what_needs_the_other_and_what_wants_a_sign_in() {
    let site = Orchard::open();
    let (mut a, mut b) = two(&site, false);
    no(&mut b);
    b.until("what stands where", |s| [HERE, THERE, SIGN_IN].iter().all(|it| !under(s, it).is_empty()));
    b.until("the service", |s| under(s, THERE).len() == 3);
    b.run(600.0);
    let set = b.rect(b.one(".shop-side"));
    let first = b.rect(b.one(".shop-needs"));
    assert!(first[1] >= set[1] && first[1] < set[1] + 200.0, "one sees it from its top: {first:?} in {set:?}");
    assert_eq!(under(&b, THERE)[..2], ["127-0-0-1", "Codex"], "{}", b.says(".shop"));
    assert_eq!(under(&b, SIGN_IN), ["Grok Build"]);
    super::roster_tests::page(&mut b);
    assert!(b.says("#program-1").contains("on Desk"), "{}", b.says(".shop"));
    assert_eq!(b.act_says("#program-1"), "Install here");
    b.home();
    let orchard = b.window.nova.desk.servers()[0].id;
    let row = format!("#server-{orchard}");
    assert!(b.says(&row).contains("on Desk"), "{}", b.says(&row));
    assert_eq!(b.act_says(&row), "Sign in here too");
    b.home();
    assert!(b.all(&format!("{row}.off, {row} .wrong")).is_empty(), "it works");
    assert_eq!(under(&a, THERE).len(), 0, "the first one did not let it in, so it has one computer as before");

    // The other one goes: the sign of it in a moment, no tick, and nothing moves away.
    let road = b.window.nova.roads().into_iter().find(|it| it != nova_desk::HERE).unwrap();
    b.window.nova.act(|d| d.hear(&road, nova_model::Down::Bye { words: nova_model::AWAY.into() }));
    b.run(64.0);
    assert!(b.says(&row).contains("Desk is offline"), "{}", b.says(&row));
    assert!(!b.says(&row).contains("on Desk"), "{}", b.says(&row));
    let heard = b.window.ui.attr(b.one(&row), "aria-label").unwrap().text().unwrap().into_owned();
    assert!(heard.contains("Desk is offline"), "{heard}");
    assert_eq!(under(&b, THERE).len(), 3);

    // Signed in here it works here. Whoever signed in sees it go up at once, also with the pointer over it.
    let went = b.window.nova.went.len();
    b.acts(&row);
    b.until("the browser", |s| s.window.nova.went.len() > went);
    allow(&b.window.nova.went[went]);
    b.until("its own", |s| s.window.nova.desk.servers().iter().filter(|it| it.works == Works::Yes).count() == 2);
    b.run(300.0);
    b.home();
    let is = |it: &String| it.starts_with("127");
    assert!(!b.says(&row).contains("Sign in here"), "it is done: {}", b.says(&row));
    b.until("it works here, once", |s| under(s, HERE).iter().any(is) && !under(s, THERE).iter().any(is));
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
            let last = b.all(".shop-side .shop-line").pop().unwrap();
            b.window.ui.scroll_into_view(last, stencil_ui::ScrollBlock::End);
            b.run(300.0);
            b.press(answer);
            b.until("no question any more", |s| s.all(".yes-title").is_empty());
            b.run(600.0);
            let set = b.rect(b.one(".shop-side"));
            let first = b.rect(b.one(".shop-needs"));
            let from = first[1] - set[1];
            assert!((0.0..200.0).contains(&from), "{answer} at {wide}: {first:?} in {set:?}");
            a.run(16.0);
        }
    }
}

/// On a computer where nobody can answer yet, a new tab begins on the other one, where somebody does: nobody is asked for a
/// plan, and what was done there stands under the box, also in a narrow window.
#[test]
fn a_first_page_goes_on_with_what_works_on_the_other_computer() {
    let site = Orchard::open();
    let (mut a, mut b) = two(&site, true);
    a.leaves();
    a.say("say Done there");
    a.until("its answer", |s| s.says(".answer").contains("Done there"));
    no(&mut b);
    b.leaves();
    b.until("the session of the Desk", |s| s.says(".pane.on .lasts").contains("Say Done there"));
    b.run(600.0);
    assert!(b.all(".minute").is_empty(), "nobody is asked for a plan: {}", b.says(".pane.on"));
    let here = b.window.nova.desk.front().thing().unwrap();
    assert_eq!(b.window.nova.desk.paper(here).computer, Some("Desk"));
    for wide in [860.0, 1440.0] {
        b.window.ui.set_viewport(wide, 900.0, 1.0);
        b.run(600.0);
        let row = b.rect(b.part(b.one(".pane.on .lasts"), ".goes"));
        assert!(row[1] > 0.0 && row[1] + row[3] <= 860.0, "in sight at {wide}: {row:?}");
        let signs: Vec<_> = b.all(".pane.on button").into_iter().map(|it| b.window.ui.text_content(it)).collect();
        assert!(signs.iter().filter(|it| it.starts_with("Sign in")).count() < 2, "one at a time: {signs:?}");
    }
    // By hand it is this computer. Then the first question is asked, with those of the Desk over it.
    let home = b
        .window
        .nova
        .desk
        .own_computers()
        .into_iter()
        .map(|it| it.0)
        .find(|at| b.window.nova.desk.nick(*at) == "Laptop");
    b.window.nova.act(|d| d.choose_computer(here, home.unwrap()));
    b.until("who works there", |s| !s.all("#lends-codex").is_empty());
    let says = b.says(".minute-lends");
    assert!(says.contains("Codex") && says.contains("Works while Desk is online"), "{says}");
    assert!(!says.contains("Grok"), "nobody is signed in there: {says}");
    assert!(b.says(".minute").contains("Sign in to Grok Build"), "and one can still have it here");
    let signs: Vec<_> = b.all(".pane.on button").into_iter().map(|it| b.window.ui.text_content(it)).collect();
    assert_eq!(signs.iter().filter(|it| it.starts_with("Sign in")).count(), 1, "one at a time: {signs:?}");
    b.run(600.0);
    let (card, row) = (b.rect(b.one("#whole-card")), b.rect(b.all(".minute-lends .minute-plan")[0]));
    assert!(card[1] + card[3] + 20.0 <= row[1], "the card lies over the first row: {card:?} {row:?}");
    assert!(b.all(".minute-ribbon").iter().all(|it| b.rect(*it)[3] == 0.0), "the ribbon lies over the card");
    b.press("#lends-all");
    b.run(300.0);
    assert!(!under(&b, THERE).is_empty(), "all of the same list");
    b.leaves();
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
    let all = super::roster_tests::with_agents;
    assert_eq!(all(&b).matches("on Desk").count(), 3, "{}", all(&b));

    engine.off();
    b.until("it is away, everywhere in the list", |s| all(s).matches("Desk is offline").count() == 3);
    assert_eq!([HERE, THERE, SIGN_IN].map(|it| under(&b, it)), was, "nothing moves for that");
    assert!(!all(&b).contains("on Desk"), "{}", all(&b));
    assert!(chooses(&mut b), "what one writes there waits for it, so its list stands as it was");

    engine.on();
    b.until("it is back", |s| !all(s).contains("Desk is offline"));
    b.until("and says so", |s| {
        let all = all(s);
        all.matches("on Desk").count() == 3
    });
    assert_eq!([HERE, THERE, SIGN_IN].map(|it| under(&b, it)), was);
    // Its models come right behind it.
    let begun = std::time::Instant::now();
    while !chooses(&mut b) {
        assert!(begun.elapsed().as_secs() < 20, "nobody can choose it");
        b.run(50.0);
    }

    // Somebody over there has to say yes. That is no matter of this list, and here nothing offers to.
    b.until("nothing is on its way", |s| !all(s).contains("Connecting"));
    let said = all(&b);
    a.until("its engine", |s| s.window.nova.desk.computers()[0].reach == nova_desk::Reach::Here);
    a.leaves();
    a.window.nova.act(|d| d.let_agents(0, nova_model::Rights::Asks));
    a.until("it asks", |s| s.window.nova.desk.rights_at(0) == Some(nova_model::Rights::Asks));
    a.say("ask rm -r old");
    a.until("the question there", |s| !s.all(".question").is_empty());
    b.until("the session that waits", |s| s.window.nova.desk.things().any(|it| it.mark == nova_model::Mark::Asks));
    b.run(300.0);
    assert_eq!(all(&b), said);

    // The Desk takes the Laptop off its list.
    connected(&mut a);
    a.home();
    a.until("the Laptop", |s| !s.all("[id^=\"phone-\"]").is_empty());
    a.opens("[id^=\"phone-\"]");
    a.run(300.0);
    a.press("[id^=\"open-phone-\"] [data-does=\"remove\"]");
    a.press("[id^=\"open-phone-\"] [data-does=\"remove\"]");
    b.until("why", |s| {
        s.says(".shop [id^=\"computer-\"]").contains("The other computer refused the connection. Ask for a new code.")
    });
    b.run(64.0);
    assert!(under(&b, THERE).is_empty(), "one computer again: {}", b.says(".shop"));
    assert!(!all(&b).contains("Mine") && !all(&b).contains("while Desk"), "{}", b.says(".shop"));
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
    a.every();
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
    b.until("the plugin and the skill", |s| under(s, THERE).contains(&"tea".into()) && s.says("#skills").contains('1'));
    assert!(b.window.nova.desk.plugins.is_empty(), "nothing was installed here");
    assert!(b.all(".skill").is_empty(), "one line, and no row for each");
    b.press("#skills");
    b.run(300.0);
    assert!(b.says(".skill").starts_with("stock"), "{}", b.says(".shop"));
    b.home();
    let row = b.all(".shop-line").into_iter().find(|it| b.window.ui.text_content(*it).starts_with("tea"));
    let row = row.unwrap();
    assert!(b.window.ui.text_content(row).contains("on Desk"), "{}", b.says(".shop"));
    b.press_with(row, stencil_ui::PointerButton::Primary);
    b.run(500.0);
    let all = b.says(".shop");
    assert!(b.all("#remove-plugin").is_empty() && !all.contains("fetch-the-water"), "{all}");
    let road = b.window.nova.roads().into_iter().find(|it| it != nova_desk::HERE).unwrap();
    b.window.nova.act(|d| d.hear(&road, nova_model::Down::Bye { words: nova_model::AWAY.into() }));
    b.run(300.0);
    b.home();
    assert_eq!(under(&b, THERE), ["tea"], "it stays");
    b.press("#skills");
    b.run(300.0);
    assert!(b.says(".skill").contains("Desk"), "and the skill, too: {}", b.says(".shop"));
    b.window.nova.act(|d| d.hear(&road, nova_model::Down::Bye { words: nova_model::NO_ENTRY.into() }));
    b.run(300.0);
    let all = b.says(".shop");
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
    let first = b.all(".shop h2")[0];
    b.window.ui.scroll_into_view(first, stencil_ui::ScrollBlock::Center);
    b.over_nothing();
    b.run(500.0);
    looks(&mut b, "four");

    let (mut a, mut b) = two(&site, true);
    no(&mut b);
    b.leaves();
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

/// "Sign out" at a service, here with a sign-in of its own on each computer, ends both. Or only the one that it was pressed for:
/// the opened row has the one of the other computer too.
#[test]
fn a_service_is_signed_out_on_all_computers() {
    use nova_model::servers::Login;
    let site = Orchard::open();
    for (at, answer, left) in [(0, "#yes", (0, 0)), (0, "#yes-aside", (0, 1)), (1, "#yes-aside", (1, 0))] {
        let (_a, mut b) = two(&site, false);
        no(&mut b);
        b.until("the service", |s| s.window.nova.desk.servers().len() == 1);
        let row = format!("#server-{}", b.window.nova.desk.servers()[0].id);
        b.until("it works through the other one", |s| !s.all(&row).is_empty() && s.says(&row).contains("on Desk"));
        b.run(600.0);
        assert_eq!(b.act_says(&row), "Sign in here too");
        let went = b.window.nova.went.len();
        b.acts(&row);
        b.until("the browser", |s| s.window.nova.went.len() > went);
        allow(&b.window.nova.went[went]);
        let who = |s: &Screen| {
            let all = s.window.nova.desk.servers();
            let is =
                |here: bool| move |it: &&&nova_model::Server| (s.window.nova.desk.host_of(it.id.0) == Some(0)) == here;
            let saved = |here| all.iter().filter(is(here)).filter(|it| it.login == Some(Login::Saved)).count();
            (saved(true), saved(false))
        };
        b.until("one is in on both", |s| who(s) == (1, 1));
        b.run(600.0);
        let of = |s: &Screen, at: usize| {
            let d = &s.window.nova.desk;
            d.servers().iter().find(|it| d.host_of(it.id.0) == Some(at)).unwrap().id
        };
        b.opens(&format!("#server-{}", of(&b, 0)));
        b.press(&format!("#more-server-{}", of(&b, at)));
        b.choose("Sign out");
        b.run(300.0);
        assert_eq!(b.says(".yes-title"), "Sign out of 127-0-0-1 on all computers?");
        assert_eq!(b.says("#yes-aside"), ["Only on Laptop", "Only on Desk"][at]);
        assert_eq!(who(&b), (1, 1), "first comes the answer");
        b.press(answer);
        b.until("one is out", |s| who(s) == left);
        b.run(600.0);
        assert_eq!(who(&b), left, "{at} {answer}");
    }
}
