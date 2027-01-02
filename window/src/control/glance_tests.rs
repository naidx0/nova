//! Connections as one follows it at once, with some of everything: six agents, twelve services, two computers, and three that
//! need the person.

use iroh::address_lookup::memory::MemoryLookup;
use nova_desk::{HERE, services};
use nova_model::servers::{Login, Reach, Tool, Works};
use nova_model::{Down, Row, Server};
use serde_json::json;

use super::places_tests::{joins, no};
use super::roster_tests::with_agents;
use super::tests::{connected, tells};
use crate::devices::tests::{TurnsOff, screen_and_engine, screen_with};
use crate::tests::Screen;

const DAY: i64 = 86_400_000;

/// What a computer says of its agents: signed in, signed out, or not there at all. And no pretended one beside them.
fn agents(data: &std::path::Path, all: &[(&str, &str, Option<bool>)]) {
    let one = |(name, label, signed_in): &(&str, &str, Option<bool>)| json!({"name": name, "label": label, "version": signed_in.map(|_| "1.0.0"), "signed_in": signed_in, "says_who": true, "sign_in": "sleep 20"});
    std::fs::write(data.join("absent"), "").unwrap();
    std::fs::write(data.join("only-those"), "").unwrap();
    tells(data, "agents.json", &json!(all.iter().map(one).collect::<Vec<_>>()));
}

pub fn service(key: &str) -> Server {
    let mut it = crate::plenty::server(services::all().find(|it| it.key == key).unwrap()).unwrap();
    it.tools = vec![Tool { name: "list_things".into(), about: String::new(), reads: true }];
    it.writes = false;
    it
}

/// Its sign-in is over.
pub fn expired(key: &str) -> Server {
    Server {
        login: Some(Login::Expired),
        works: Works::No("Sign in again to use this service.".into()),
        ..service(key)
    }
}

fn mailbox(address: &str) -> Server {
    let args = ["mcp", "mailbox", address, "imap.example.com", "smtp.example.com"].map(String::from).to_vec();
    let reach = Reach::Program { command: "nova".into(), args };
    Server { name: address.into(), reach, login: None, mail: Some(true), ..service("notion") }
}

pub fn has(s: &mut Screen, all: Vec<Server>) {
    let rows = all.into_iter().map(Row::Server).collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 0, rows, anew: false }));
    s.run(300.0);
}

fn was_at(s: &mut Screen, address: &str) {
    let now = s.window.nova.desk.now();
    for ago in [4, 2, 0] {
        crate::pages::was_then(&mut s.window.nova, address, now - ago * DAY);
    }
}

/// The Laptop of somebody who has some of everything, with the Desk beside it. The second and the third have to stay.
pub fn plenty() -> (Screen, Screen, TurnsOff) {
    let book = MemoryLookup::new();
    let desk = [("omp", "OMP", Some(true)), ("codex", "Codex", Some(true))];
    let (mut a, engine) = screen_and_engine("Desk", &book, |data| agents(data, &desk));
    let mut b = screen_with("Laptop", &book, |data| {
        let all = [
            ("claude", "Claude Code", Some(true)),
            ("codex", "Codex", Some(true)),
            ("antigravity", "Antigravity", Some(false)),
            ("grok", "Grok Build", Some(false)),
            ("omp", "OMP", None),
            ("devin", "Devin", None),
        ];
        agents(data, &all);
        tells(data, "gh.json", &json!({"does": "well", "data": {}}));
        for name in ["deploy", "stock"] {
            super::cookbook::put(data, name, "What it is for");
        }
        let folder = data.join(".claude/skills/letters");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("SKILL.md"), super::cookbook::skill("letters", "How we write to customers"))
            .unwrap();
    });
    let shop = b.folder().join("shop");
    std::fs::create_dir_all(&shop).unwrap();
    b.window.nova.act(|d| d.make_project(0, "Shop", Some(shop.to_string_lossy().into_owned())));
    connected(&mut b);
    joins(&mut b, &mut a);
    b.until("the other computer", |s| s.window.nova.desk.own_computers().len() == 2);
    no(&mut b);
    has(
        &mut b,
        vec![service("notion"), service("stripe"), service("supabase"), expired("linear"), mailbox("ada@example.com")],
    );
    for site in ["figma.com", "sentry.io"] {
        was_at(&mut b, &format!("https://{site}/somewhere"));
    }
    // What would help is asked when one comes to the page.
    b.press("#new-tab");
    b.run(300.0);
    b.press("#connections");
    b.until("what the Desk has", |s| with_agents(s).contains("OMP"));
    b.until("GitHub", |s| s.text().contains("GitHub"));
    b.over_nothing();
    b.run(1_500.0);
    (b, a, engine)
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: with some of everything, in two looks and three widths.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_connections_at_a_glance() {
    let (mut s, _desk, _engine) = plenty();
    for look in ["night", "black"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        for (wide, high) in [(1440.0, 900.0), (860.0, 900.0), (480.0, 800.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.over_nothing();
            s.run(600.0);
            s.still(&format!("glance-{look}-{wide}"));
            // What would help is the last part of it.
            let side = s.one(".shop-side");
            s.window.ui.scroll_to(side, 0.0, 9_000.0, stencil_ui::ScrollBehavior::Auto);
            s.run(600.0);
            s.still(&format!("glance-end-{look}-{wide}"));
            s.window.ui.set_scroll(side, 0.0, 0.0);
        }
    }
}

/// Where each part of the list begins, by its words.
fn heads(s: &mut Screen) -> Vec<(String, f32)> {
    let all = s.all(".shop-side h3").into_iter().map(|it| (s.window.ui.text_content(it), s.rect(it)[1]));
    all.collect()
}

/// "Connections are a little bit hard to follow". One list, read from top to bottom, and each thing stands there once.
#[test]
fn all_that_one_has_is_one_list_and_each_thing_stands_there_once() {
    let (mut s, _desk, _engine) = plenty();
    for (wide, high) in [(1440.0, 900.0), (860.0, 900.0), (480.0, 800.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.over_nothing();
        s.run(600.0);
        let heads = heads(&mut s);
        let names: Vec<_> = heads.iter().map(|it| &*it.0).collect();
        assert_eq!(names, ["Needs you", "Services", "Computers", "Suggested"], "{wide}");
        // All agents are the one line that comes before what has a head.
        let agents = s.rect(s.one("#to-agents"))[1];
        assert!(heads[0].1 < agents && agents < heads[1].1, "{wide}: {agents} {heads:?}");
        assert!(heads.windows(2).all(|it| it[0].1 < it[1].1), "{wide}: {heads:?}");
        let all = s.each(".shop-side b");
        for name in ["Linear", "Antigravity", "Grok Build", "Notion", "GitHub", "Agents", "Skills", "Desk"] {
            assert_eq!(all.iter().filter(|it| *it == name).count(), 1, "{wide}: {name} in {all:?}");
        }
        assert_eq!(s.each(".shop-needs b"), ["Linear", "Antigravity", "Grok Build"], "{wide}");
        // Every name begins at one edge, and every line ends at one.
        let lefts: Vec<_> = s.all(".shop-side b").into_iter().map(|it| s.rect(it)[0]).collect();
        assert!(lefts.iter().all(|it| (it - lefts[0]).abs() < 0.6), "{wide}: {lefts:?}");
        let page = s.rect(s.one(".shop-side"));
        for it in s.all(".shop-line, .shop-need, .shop-side .act") {
            let [x, _, w, _] = s.rect(it);
            assert!(w > 0.0 && x >= page[0] && x + w <= page[0] + page[2], "{wide}: {}", s.window.ui.text_content(it));
        }
    }
    // What the button says already has no words of its own.
    let text = s.says(".shop-side");
    for no in ["Not signed in", "Sign-in expired", "Works", "Overview", "need you", "What do you work with?"] {
        assert!(!text.contains(no), "{no} in {text}");
    }
    assert!(text.split_whitespace().count() < 60, "{text}");
}

/// What fits next is the last part of the same list, in the form of all others: its sign, its name and one press. So adding it
/// is one press, and nobody has to find the page for that first. What it is good for is under the pointer.
#[test]
fn what_fits_next_is_the_last_part_of_the_list() {
    let (mut s, _desk, _engine) = plenty();
    assert_eq!(s.each(".shop-next b"), ["Skills from Claude Code", "Figma", "Sentry"]);
    assert_eq!(s.each(".shop-next .act"), ["Import", "Connect", "Connect"]);
    assert_eq!(s.all(".shop-next .icon").len(), 3, "each can be sent away");
    let gets = ["Use them with every agent", "Let agents read your designs", "Let agents read your app's errors"];
    for no in gets {
        assert!(!s.says(".shop-next").contains(no), "{}", s.says(".shop-next"));
    }
    let titles = s.all(".shop-next .shop-what");
    let titles = titles.into_iter().map(|it| s.window.ui.attr(it, "title").unwrap().text().unwrap().into_owned());
    assert_eq!(titles.collect::<Vec<_>>(), gets);
    let [next, row] = [".shop-next .shop-need", ".shop-yours .shop-line"].map(|it| s.rect(s.all(it)[0]));
    assert!((next[3] - row[3]).abs() < 0.6, "as high as all others: {next:?} {row:?}");
}

/// A mailbox goes by who keeps it, and whose it is stands at the right.
#[test]
fn a_mailbox_goes_by_its_service_and_its_address_stands_at_the_right() {
    let mut s = Screen::new();
    connected(&mut s);
    has(&mut s, vec![mailbox("ada@gmail.com"), mailbox("ada@example.com")]);
    let all: Vec<_> = s.all(".shop-yours [id^=\"server-\"]");
    let says: Vec<_> = all.iter().map(|it| s.window.ui.text_content(s.part(*it, "b"))).collect();
    assert_eq!(says, ["Email", "Gmail"]);
    for (it, address) in all.into_iter().zip(["ada@example.com", "ada@gmail.com"]) {
        let ([x, _, w, _], [left, _, room, _]) = (s.rect(s.part(it, ".shop-whose")), s.rect(it));
        assert!(s.window.ui.text_content(it).contains(address) && x + w > left + room - 30.0, "{address}");
    }
}

/// One thing alone that needs the person has the one button that is filled. With two of them that is the one for all.
#[test]
fn one_button_is_filled_and_never_two() {
    let mut s = Screen::new();
    connected(&mut s);
    has(&mut s, vec![expired("linear")]);
    s.until("it needs the person", |s| s.each(".shop-needs b") == ["Linear"]);
    assert_eq!(s.each(".shop-side .act.main"), ["Sign in again"]);
    has(&mut s, vec![expired("notion")]);
    s.until("both need the person", |s| s.all(".shop-needs .shop-need").len() == 2);
    assert_eq!(s.each(".shop-side .act.main"), ["Sign in to all"]);
}

/// One thing takes the place of the list. The way back leads to the line that one came from, with a press or Escape.
#[test]
fn what_one_opens_stands_in_the_place_of_the_list_and_back_is_where_one_was() {
    let (mut s, _desk, _engine) = plenty();
    s.window.ui.set_viewport(480.0, 500.0, 1.0);
    s.run(400.0);
    for by_key in [false, true] {
        // Somewhere in the middle of it, and the line in the middle of the page.
        let side = s.one(".shop-side");
        s.window.ui.set_scroll(side, 0.0, 170.0);
        s.run(300.0);
        let row = s.all(".shop-line").into_iter().find(|it| s.rect(*it)[1] > 260.0).unwrap();
        let name = s.window.ui.text_content(s.part(row, "b"));
        let stood = s.rect(row);
        s.press_with(row, stencil_ui::PointerButton::Primary);
        s.run(400.0);
        assert!(s.all(".shop-yours").is_empty() && s.says(".shop-of h2") == name, "{}", s.text());
        // The line that it was at is gone with the list, so nothing waits for it to leave.
        assert!(
            !s.window.nova.see::<super::Links>().0.borrow().connected.still,
            "held for a pointer that is elsewhere"
        );
        let (page, head) = (s.rect(s.one(".shop-side")), s.rect(s.one(".shop-of h2")));
        assert!(head[1] >= page[1] && head[1] < page[1] + 60.0, "from its top: {head:?}");
        if by_key {
            s.key(stencil_ui::Key::Escape, Default::default())
        } else {
            s.press("#shop-shut")
        }
        s.run(400.0);
        assert!(s.says(".shop-line.here").starts_with(&name), "{name}");
        let it = s.rect(s.one(".shop-line.here"));
        assert!((it[1] - stood[1]).abs() < 0.6, "at the same place on the screen: {stood:?} {it:?}");
    }
}

/// All that one can add is one press away, and everything that was behind "Show all" stands there at once.
#[test]
fn what_one_can_add_has_a_page_of_its_own() {
    let (mut s, _desk, _engine) = plenty();
    s.press("#shop-add");
    s.run(400.0);
    assert!(s.all(".shop-yours").is_empty());
    let on = s.window.ui.focused().and_then(|it| Some(s.window.ui.attr(it, "id")?.text()?.into_owned()));
    assert_eq!(on.as_deref(), Some("connect"), "one can type at once");
    for it in [
        "#connect-figma",
        "#connect-sentry",
        "#connect-slack",
        "#add-skills",
        "#add-mailbox",
        "#add-agent",
        "#add-meetings",
        "#setup-here",
    ] {
        assert_eq!(s.all(it).len(), 1, "{it} in {}", s.text());
    }
    // By what they are for, and each says it in a word or two.
    let heads = s.each(".shop-adds h3");
    assert!(
        heads.starts_with(&["Work", "Email and meetings", "Design", "Code", "Business"].map(String::from)),
        "{heads:?}"
    );
    assert!(s.says("#connect-figma").contains("Designs"), "{}", s.says("#connect-figma"));
    let group = s.one(".shop-grid[aria-label=\"Design\"]");
    assert!(s.window.ui.text_content(group).contains("Figma"));
    // The way back stays in sight down there.
    let (side, back) = (s.one(".shop-side"), s.one("#shop-shut"));
    s.window.ui.set_scroll(side, 0.0, 400.0);
    s.run(300.0);
    let ([_, top, _, _], [_, y, _, h]) = (s.rect(side), s.rect(back));
    assert!(y >= top && y + h < top + 60.0, "{y} under {top}");
    s.press("#shop-shut");
    s.run(400.0);
    assert_eq!(s.all(".shop-yours").len(), 1);
}

/// It says there how far it is, so the page does not stay at what one could add.
#[test]
fn what_one_just_added_shows_in_the_list() {
    let site = super::orchard::Orchard::open();
    let (mut s, _desk, _engine) = plenty();
    s.press("#shop-add");
    s.run(400.0);
    super::tests::connects(&mut s, &site.link());
    s.until("the list", |s| !s.all(".shop-yours").is_empty());
}

/// Nobody has a service yet: one line says where the first one comes from.
#[test]
fn without_a_service_the_list_leads_to_the_first_one() {
    let mut s = Screen::new();
    connected(&mut s);
    s.over_nothing();
    s.run(400.0);
    if !s.all("#add-service").is_empty() {
        s.press("#add-service");
        s.run(400.0);
        assert_eq!(s.says(".shop-of h2"), "Add");
        return;
    }
    panic!("{}", s.says(".shop-side"));
}

/// One that fails says why in its line, as far as there is room, and its name and its press are whole. The one with a long name
/// ends softly.
#[test]
fn one_that_fails_and_one_with_a_long_name_keep_their_press_in_sight() {
    let mut s = Screen::new();
    connected(&mut s);
    troubles(&mut s);
    for (wide, high) in [(1440.0, 900.0), (860.0, 900.0), (480.0, 800.0), (380.0, 700.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.over_nothing();
        s.run(600.0);
        let needs = s.all(".shop-needs .shop-need");
        assert_eq!(needs.len(), 2, "{wide}: {}", s.says(".shop-side"));
        for it in needs {
            let ([_, _, name, _], [x, _, w, _]) = (s.rect(s.part(it, "b")), s.rect(s.part(it, ".act")));
            let [left, _, room, _] = s.rect(it);
            let says = s.window.ui.text_content(it);
            assert!(name >= 30.0 && x + w <= left + room + 0.5, "{wide}: {says}");
            assert!(says.contains("It didn't respond within 30 s.") || says.contains("this address"), "{wide}: {says}");
            // What is wrong, and what one can do about it, is read to its end: it goes on in a second line.
            let why = s.part(it, "b + span");
            let [.., tall] = s.rect(why);
            assert!(s.window.ui.scroll_size(why).w <= s.rect(why)[2] + 0.5, "{wide}: cut: {says}");
            assert!(wide > 480.0 || !says.contains("this address") || tall > 30.0, "{wide}: {tall}");
        }
    }
}

/// Without a way out: one service does not answer, and one with a long name is not found.
fn troubles(s: &mut Screen) {
    let fails = |key: &str, name: &str, why: &str| Server {
        name: name.into(),
        login: None,
        works: Works::No(why.into()),
        ..service(key)
    };
    let long = "the-tickets-of-the-whole-company-in-one-place";
    let found = "Can't reach this address. Check your internet connection.";
    let own =
        Server { reach: Reach::Address("https://tickets.example.com/mcp".into()), ..fails("notion", long, found) };
    has(s, vec![fails("sentry", "sentry", "It didn't respond within 30 s."), own, service("stripe")]);
    s.run(300.0);
}

/// The other pages of it, and how the list stands when something is missing. `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_every_other_state_of_connections() {
    let shoots = |s: &mut Screen, name: &str| {
        for look in ["night", "black"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
                s.window.ui.set_viewport(wide, high, 2.0);
                s.over_nothing();
                s.run(600.0);
                s.still(&format!("{name}-{look}-{wide}"));
            }
        }
    };
    let (mut s, _desk, engine) = plenty();
    s.every();
    shoots(&mut s, "add");
    s.home();
    // It was added after one began to count, so that nobody used it yet is known.
    let stripe = s.window.nova.desk.servers().into_iter().find(|it| it.name == "stripe").unwrap().clone();
    let (id, made) = (stripe.id, s.window.nova.desk.now());
    has(&mut s, vec![Server { made, ..stripe }]);
    s.opens(&format!("#server-{id}"));
    shoots(&mut s, "open");
    s.home();
    engine.off();
    s.until("the Desk is away", |s| s.says(".shop-side").contains("Desk is offline"));
    shoots(&mut s, "away");
    let two = || {
        Screen::with(|data| {
            agents(data, &[("claude", "Claude Code", Some(true)), ("codex", "Codex", Some(true))]);
            std::fs::write(data.join("absent"), "").unwrap();
        })
    };
    let mut s = two();
    connected(&mut s);
    troubles(&mut s);
    shoots(&mut s, "fails");
    let mut s = two();
    connected(&mut s);
    shoots(&mut s, "one");
    let mut s = Screen::with(|data| {
        agents(data, &[("claude", "Claude Code", None), ("codex", "Codex", None)]);
        std::fs::write(data.join("absent"), "").unwrap();
    });
    s.press("#connections");
    s.run(3_000.0);
    shoots(&mut s, "empty");
    // Before anybody has said what there is.
    let mut s = Screen::new();
    s.press("#connections");
    shoots(&mut s, "first");
}
